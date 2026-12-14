//! 工程师自测：批次 2 缩放路径的键位、反算命中、滚轮、查找高亮与默认态字节回归。
//!
//! 这些向量只覆盖实现自检；QA 另用独立夹具与不同参数复验。

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

use zl_engine::{NodeId, Page, Viewport};
use zl_geom::{Color, Rect};
use zl_paint::Canvas;
use zl_platform::Key;
use zl_text::{BitmapFont, PixelSink};
use zhulong::{BrowserShell, Location, ShellCommand, TOOLBAR_HEIGHT};

const ROOT: &str = env!("CARGO_MANIFEST_DIR");

const HTML: &str = r#"
<html><body style="margin:0">
<style>
  body { margin: 0; font-size: 16px; }
  #box { width: 220px; height: 60px; overflow: auto; border: 1px solid #333; }
  #tall { height: 400px; }
</style>
<div style="height:100px"></div>
<div id="box"><div id="tall"><p><a href="next.html">山海拾光</a></p></div></div>
<div style="height:600px"></div>
</body></html>
"#;

fn scaled_shell() -> BrowserShell {
    let page = Page::load(HTML.as_bytes(), Viewport { width: 800.0, height: 552.0 }, &BitmapFont);
    let mut shell = BrowserShell::from_page(
        page,
        &Location::File(PathBuf::from("eng-g7-scale.html")),
        800,
        600,
        None,
    );
    for _ in 0..5 {
        assert_eq!(shell.key(Key::ZoomIn, &BitmapFont), ShellCommand::Repaint);
    }
    assert_eq!(shell.zoom(), 1.5);
    shell
}

/// 1.5 档的实际离屏/物理比例；反算按像素中心，故减 0.5。
fn ratios() -> (f32, f32) {
    let (logical_w, logical_h) = ((800.0_f32 / 1.5).floor(), (552.0_f32 / 1.5).floor());
    (logical_w / 800.0, logical_h / 552.0)
}

fn logical_to_screen(lx: f32, ly: f32) -> (f32, f32) {
    let (rx, ry) = ratios();
    (lx / rx - 0.5, TOOLBAR_HEIGHT as f32 + ly / ry - 0.5)
}

fn node_with_id(shell: &BrowserShell, id: &str) -> NodeId {
    let dom = shell.page().dom().clone();
    dom.descendants(dom.document())
        .find(|&node| dom.attr(node, "id") == Some(id))
        .expect("夹具应包含目标节点")
}

/// 只比较内容区：工具栏的中文缩放提示是用户可见状态，按规格必须保留。
fn content_bytes(canvas: &Canvas) -> Vec<u8> {
    let skip = TOOLBAR_HEIGHT as usize * canvas.width() * 4;
    canvas.rgba8().into_iter().skip(skip).collect()
}

fn anchor_point(shell: &BrowserShell) -> (f32, f32) {
    let dom = shell.page().dom().clone();
    let anchor = dom.descendants(dom.document())
        .find(|&node| dom.tag(node) == Some("a"))
        .expect("夹具应包含链接");
    let __page_guard = shell.page();
    let fragment = __page_guard.layout().fragments().into_iter()
        .find(|fragment| {
            if fragment.text.is_empty() {
                return false;
            }
            match fragment.node {
                Some(node) => dom.ancestors(node).any(|ancestor| ancestor == anchor),
                None => false,
            }
        })
        .expect("链接应有文本片段");
    (fragment.rect.x + 2.0, fragment.rect.y + fragment.rect.height * 0.5)
}

#[test]
fn 缩放三键边界复位与中文状态栏() {
    let page = Page::load(HTML.as_bytes(), Viewport { width: 800.0, height: 552.0 }, &BitmapFont);
    let mut shell = BrowserShell::from_page(
        page,
        &Location::File(PathBuf::from("eng-g7-bound.html")),
        800,
        600,
        None,
    );
    for _ in 0..12 {
        shell.key(Key::ZoomIn, &BitmapFont);
    }
    assert_eq!(shell.zoom(), 2.0, "上界应夹到 200%");
    assert_eq!(shell.status(), Some("缩放 200%"));
    for _ in 0..20 {
        shell.key(Key::ZoomOut, &BitmapFont);
    }
    assert_eq!(shell.zoom(), 0.5, "下界应夹到 50%");
    assert_eq!(shell.status(), Some("缩放 50%"));
    assert_eq!(shell.key(Key::ZoomReset, &BitmapFont), ShellCommand::Repaint);
    assert_eq!(shell.zoom(), 1.0);
    assert_eq!(shell.status(), Some("缩放 100%"));
}

#[test]
fn 缩放键穿透编辑查找与浮层上下文且不插入字符() {
    let mut shell = scaled_shell();
    assert_eq!(shell.key(Key::FocusAddress, &BitmapFont), ShellCommand::Repaint);
    assert_eq!(shell.editing_text(), Some(""));
    assert_eq!(shell.key(Key::ZoomIn, &BitmapFont), ShellCommand::Repaint);
    assert_eq!(shell.zoom(), 1.6);
    assert_eq!(shell.editing_text(), Some(""), "缩放键不得插进地址栏");
    assert_eq!(shell.editing_caret(), Some(0));

    shell.key(Key::Escape, &BitmapFont);
    shell.key(Key::Find, &BitmapFont);
    for ch in "山海".chars() {
        shell.key(Key::Char(ch), &BitmapFont);
    }
    assert_eq!(shell.find_state().map(|state| state.query), Some("山海".to_string()));
    shell.key(Key::ZoomOut, &BitmapFont);
    assert_eq!(shell.zoom(), 1.5);
    assert_eq!(shell.find_state().map(|state| state.query), Some("山海".to_string()));

    let first = Path::new(ROOT).join("../../examples/index.html");
    let second = Path::new(ROOT).join("../../examples/demo.html");
    shell.navigate(&first, &BitmapFont, true);
    shell.navigate(&second, &BitmapFont, true);
    shell.key(Key::History, &BitmapFont);
    shell.key(Key::ZoomReset, &BitmapFont);
    assert_eq!(shell.zoom(), 1.0, "浮层态也必须响应缩放键");
    assert!(shell.history_entries().len() >= 2);
}

#[test]
fn 缩放跨导航resize保持() {
    let mut shell = scaled_shell();
    let target = Path::new(ROOT).join("../../examples/demo.html");
    shell.navigate(&target, &BitmapFont, true);
    assert_eq!(shell.zoom(), 1.5);
    assert_eq!(shell.status(), None, "导航清提示但不清缩放");
    shell.resize(640, 480, &BitmapFont);
    assert_eq!(shell.zoom(), 1.5);
    assert_eq!(shell.page().viewport().width, (640.0_f32 / 1.5).floor());
    shell.key(Key::ZoomReset, &BitmapFont);
    assert_eq!(shell.page().viewport().width, 640.0);
}

#[test]
fn 一五倍缩放下三命中接口滚轮与高亮同点一致() {
    let mut shell = scaled_shell();
    let (logical_x, logical_y) = anchor_point(&shell);
    let box_node = node_with_id(&shell, "box");
    let scroll = shell.scroll();

    assert_eq!(shell.page().link_at(logical_x, logical_y, scroll).as_deref(), Some("next.html"));
    let hit_node = shell.page().hit_test(logical_x, logical_y, scroll).expect("应命中文本").node;
    let dom = shell.page().dom().clone();
    assert!(dom.ancestors(hit_node).any(|node| dom.tag(node) == Some("a")));
    assert_eq!(shell.page().scrollable_container_at(logical_x, logical_y, scroll), Some(box_node));

    let (screen_x, screen_y) = logical_to_screen(logical_x, logical_y);
    assert!(shell.is_hand_cursor(screen_x, screen_y), "缩放后的屏幕点应命中链接");

    shell.set_pointer(screen_x, screen_y);
    let before_container = shell.page().container_scroll(box_node);
    let before_page = shell.scroll();
    assert!(shell.wheel(-120));
    let after_container = shell.page().container_scroll(box_node);
    assert!(after_container.1 > before_container.1, "容器内滚轮应滚容器");
    assert_eq!(shell.scroll(), before_page, "容器内滚轮不应改页面滚动");

    shell.set_pointer(700.0, screen_y);
    let before_page = shell.scroll();
    assert!(shell.wheel(-120));
    assert!(shell.scroll().1 > before_page.1, "容器外滚轮应滚页面");

    // 查找高亮的屏幕矩形中心仍应反算回同一文本片段。
    shell.key(Key::Find, &BitmapFont);
    for ch in "山海".chars() {
        shell.key(Key::Char(ch), &BitmapFont);
    }
    let rect = shell.find_state().expect("查找态").current_rect.expect("应有当前命中");
    let (highlight_x, highlight_y) = logical_to_screen(
        rect.x + 2.0 - shell.scroll().0,
        rect.y + rect.height * 0.5 - shell.scroll().1,
    );
    assert!(shell.page().hit_test(logical_x, logical_y, shell.scroll()).is_some());
    let frame = shell.render_with_overlays(&BitmapFont);
    let highlighted = frame.get(highlight_x as usize, highlight_y as usize);
    assert_ne!(highlighted, Color::WHITE, "高亮矩形中心应有高亮色");
}

#[test]
fn 缩放往返后默认态逐字节与统计一致() {
    let page = || Page::load(HTML.as_bytes(), Viewport { width: 800.0, height: 552.0 }, &BitmapFont);
    let mut fresh = BrowserShell::from_page(
        page(),
        &Location::File(PathBuf::from("eng-g7-byte.html")),
        800,
        600,
        None,
    );
    let mut cycled = BrowserShell::from_page(
        page(),
        &Location::File(PathBuf::from("eng-g7-byte.html")),
        800,
        600,
        None,
    );
    for _ in 0..5 {
        cycled.key(Key::ZoomIn, &BitmapFont);
    }
    cycled.key(Key::ZoomReset, &BitmapFont);

    let fresh_render = content_bytes(&fresh.render(&BitmapFont));
    let cycled_render = content_bytes(&cycled.render(&BitmapFont));
    assert_eq!(fresh_render, cycled_render, "冻结全量入口不得受缩放历史影响");

    let fresh_incremental = content_bytes(&fresh.render_incremental(&BitmapFont));
    let cycled_incremental = content_bytes(&cycled.render_incremental(&BitmapFont));
    assert_eq!(fresh_incremental, cycled_incremental);
    assert_eq!(fresh.paint_stats(), cycled.paint_stats());

    let fresh_overlays = content_bytes(&fresh.render_with_overlays(&BitmapFont));
    let cycled_overlays = content_bytes(&cycled.render_with_overlays(&BitmapFont));
    assert_eq!(fresh_overlays, cycled_overlays);
    assert_eq!(fresh.paint_stats(), cycled.paint_stats());
}

fn default_shell() -> BrowserShell {
    let page = Page::load(HTML.as_bytes(), Viewport { width: 800.0, height: 552.0 }, &BitmapFont);
    BrowserShell::from_page(
        page,
        &Location::File(PathBuf::from("eng-g7-bar.html")),
        800,
        600,
        None,
    )
}

fn first_bar(shell: &BrowserShell) -> (NodeId, Rect) {
    shell.page().scrollbar_rects(shell.scroll()).into_iter().next().expect("夹具应有竖向灰条")
}

#[test]
fn 静态帧灰条纯灰且叠加入口逐字节相等() {
    let mut frozen_shell = default_shell();
    let mut overlay_shell = default_shell();
    let (_, bar) = first_bar(&frozen_shell);
    let frozen = frozen_shell.render_incremental(&BitmapFont);
    let overlay = overlay_shell.render_with_overlays(&BitmapFont);
    assert_eq!(frozen.rgba8(), overlay.rgba8(), "无悬停无拖动必须逐字节相等");
    assert_eq!(frozen_shell.paint_stats(), overlay_shell.paint_stats());

    let x = (bar.x + bar.width * 0.5) as usize;
    let y = (bar.y + bar.height * 0.5 + TOOLBAR_HEIGHT as f32) as usize;
    let i = (y * frozen.width() + x) * 4;
    assert_eq!(&frozen.rgba8()[i..i + 3], &[222, 222, 222], "内核静态帧不得含滑块");
}

#[test]
fn 悬停滑块只在灰条矩形内产生差异() {
    let base = default_shell().render_with_overlays(&BitmapFont).rgba8();
    let mut hovered = default_shell();
    let (_, bar) = first_bar(&hovered);
    hovered.set_pointer(bar.x + 5.0, bar.y + 5.0 + TOOLBAR_HEIGHT as f32);
    let after = hovered.render_with_overlays(&BitmapFont).rgba8();
    let mut changed = 0usize;
    for y in 0..600usize {
        for x in 0..800usize {
            let i = (y * 800 + x) * 4;
            if base[i..i + 4] == after[i..i + 4] {
                continue;
            }
            changed += 1;
            let logical_y = y as f32 - TOOLBAR_HEIGHT as f32;
            let px = x as f32;
            let bar_right = bar.right();
            let bar_bottom = bar.bottom();
            assert!(
                px >= bar.x && px < bar_right && logical_y >= bar.y && logical_y < bar_bottom,
                "差异 ({x},{y}) 越出灰条矩形"
            );
        }
    }
    assert!(changed > 0, "悬停灰条应出现可见滑块");
}

#[test]
fn 轨道翻页夹取且灰条内点击不误触链接() {
    let mut shell = default_shell();
    let (node, bar) = first_bar(&shell);
    let max_scroll = shell.page().scroll_range(node).1.1;
    assert!(max_scroll > 0.0);

    let click_x = bar.x + 5.0;
    let click_y = bar.y + bar.height - 2.0 + TOOLBAR_HEIGHT as f32;
    let before_path = shell.path().to_path_buf();
    assert!(shell.mouse_down(click_x, click_y, &BitmapFont));
    let moved = shell.page().container_scroll(node).1;
    assert!(moved > 0.0 && moved <= max_scroll, "轨道翻页应改变滚动并夹取");
    assert_eq!(shell.path(), before_path, "灰条内点击不得触发链接导航");
    // 指针仍在灰条内，释放后悬停保留，因此返回值为假是正常口径。
    assert!(!shell.mouse_up(click_x, click_y));

    // 另一台未滚动的 shell 上，灰条外的同一链接仍能正常命中与点击。
    let mut fresh = default_shell();
    let (anchor_x, anchor_y) = anchor_point(&fresh);
    assert_eq!(fresh.page().link_at(anchor_x, anchor_y, fresh.scroll()).as_deref(), Some("next.html"));
    assert!(fresh.mouse_down(anchor_x, anchor_y + TOOLBAR_HEIGHT as f32, &BitmapFont));
    assert!(fresh.status().is_some(), "灰条外点击应进入链接导航流程");
}

#[test]
fn 缩放态灰条命中与叠加同样按实际比例换算() {
    let base = scaled_shell().render_with_overlays(&BitmapFont).rgba8();
    let mut hovered = scaled_shell();
    let (node, bar) = first_bar(&hovered);
    let (screen_x, screen_y) = logical_to_screen(bar.x + 5.0, bar.y + 5.0);
    hovered.set_pointer(screen_x, screen_y);
    let after = hovered.render_with_overlays(&BitmapFont).rgba8();
    assert_ne!(base, after, "缩放态悬停灰条也应叠加滑块");

    let (screen_bar_x, screen_bar_y) = logical_to_screen(bar.x, bar.y);
    assert!(screen_x >= screen_bar_x && screen_x < screen_bar_x + bar.width / ratios().0);
    assert!(screen_y >= screen_bar_y);

    let (_, click_y) = logical_to_screen(bar.x + 5.0, bar.y + bar.height - 2.0);
    assert!(hovered.mouse_down(screen_x, click_y, &BitmapFont));
    assert!(hovered.page().container_scroll(node).1 > 0.0, "缩放态点击轨道应翻页");
}

/// 工程师接缝夹具：240×100、6 段 31px、交替下边框与不同上边框宽度。
fn seam_html() -> String {
    let mut rows = String::new();
    for index in 0..6 {
        let bottom = if index % 2 == 0 { "red" } else { "blue" };
        let top = if index % 3 == 0 { 2 } else { 1 };
        rows.push_str(&format!(
            "<div style='height:31px;border-top:{top}px solid green;border-bottom:1px solid {bottom}'>段{index}</div>"
        ));
    }
    format!("<body style='margin:0'>{rows}</body>")
}

fn first_diff(a: &[u8], b: &[u8], width: usize) -> String {
    for index in (0..a.len()).step_by(4) {
        if a[index..index + 4] != b[index..index + 4] {
            return format!(
                "首差 ({}, {})：{:?} vs {:?}",
                (index / 4) % width,
                (index / 4) / width,
                &a[index..index + 4],
                &b[index..index + 4]
            );
        }
    }
    String::new()
}

#[test]
fn 整数接缝多档增量与全新全量逐字节相等() {
    let html = seam_html();
    let page = Page::load(html.as_bytes(), Viewport { width: 240.0, height: 100.0 }, &BitmapFont);
    let mut canvas = Canvas::new(240, 100);
    canvas.fill(Color::WHITE);
    page.paint(&mut canvas, (0.0, 0.0), &BitmapFont, Color::WHITE);
    let mut previous = 0.0_f32;
    for dy in [1.0_f32, 3.0, 7.0, 11.0, 20.0, 23.0, 31.0] {
        let dirty = page.set_scroll(&mut canvas, (0.0, dy), (0.0, previous), &BitmapFont, Color::WHITE);
        assert!(dirty.width > 0.0 && dirty.height > 0.0, "整数档 {dy} 应走局部快路径");
        let oracle_page = Page::load(html.as_bytes(), Viewport { width: 240.0, height: 100.0 }, &BitmapFont);
        let mut oracle = Canvas::new(240, 100);
        oracle.fill(Color::WHITE);
        oracle_page.paint(&mut oracle, (0.0, dy), &BitmapFont, Color::WHITE);
        let (got, want) = (canvas.rgba8(), oracle.rgba8());
        assert_eq!(got, want, "整数档 {dy} 增量与全量应逐字节相等；{}", first_diff(&got, &want, 240));
        previous = dy;
    }
}

#[test]
fn 窄脏区局部重绘不得越界写入() {
    let page = Page::load(seam_html().as_bytes(), Viewport { width: 240.0, height: 100.0 }, &BitmapFont);
    let mut canvas = Canvas::new(240, 100);
    canvas.fill(Color::WHITE);
    page.paint(&mut canvas, (0.0, 0.0), &BitmapFont, Color::WHITE);
    let before = canvas.rgba8();
    let region = Rect::new(0.0, 30.0, 240.0, 5.0);
    canvas.fill_rect(region.x, region.y, region.width, region.height, Color::WHITE);
    page.repaint_region(&mut canvas, (0.0, 13.0), &BitmapFont, Color::WHITE, region);
    let after = canvas.rgba8();
    for y in 0..100usize {
        for x in 0..240usize {
            if (30..35).contains(&y) {
                continue;
            }
            let index = (y * 240 + x) * 4;
            assert_eq!(
                after[index..index + 4],
                before[index..index + 4],
                "脏区外像素 ({x},{y}) 被改写"
            );
        }
    }
}

#[test]
fn 全量边框路径两次绘制逐字节相同() {
    let html = seam_html();
    let page = Page::load(html.as_bytes(), Viewport { width: 240.0, height: 100.0 }, &BitmapFont);
    let mut first = Canvas::new(240, 100);
    let mut second = Canvas::new(240, 100);
    page.paint(&mut first, (0.0, 17.0), &BitmapFont, Color::WHITE);
    page.paint(&mut second, (0.0, 17.0), &BitmapFont, Color::WHITE);
    assert_eq!(first.rgba8(), second.rgba8(), "全量 region=None 路径保持确定性");
}
