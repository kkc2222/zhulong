//! QA 独立对抗向量（批次 2 / U-G7-1、U-G7-2、U-G7-9）：缩放契约、多档命中反算与默认态逐字节。
//!
//! 夹具、窗口尺寸、缩放档位全部自造，不引用工程师 `eng_g7_selfcheck.rs` 的任何数据。
//! 命中反算采用设计 §3.7 的实际 src/dst 比例与像素中心口径独立复算。

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

const ROOT: &str = env!("CARGO_MANIFEST_DIR");

use zl_engine::{NodeId, Page, Viewport};
use zl_paint::Canvas;
use zl_platform::Key;
use zl_text::BitmapFont;
use zhulong::{BrowserShell, Location, ShellCommand, TOOLBAR_HEIGHT};

/// 自造窗口：故意避开工程师的 800×600，使 floor 误差不同。
const W: u32 = 720;
const H: u32 = 540;

/// 自造缩放夹具：链接、可滚容器、普通文本三者位于同一屏幕邻域。
const ZOOM_HTML: &str = r#"<html><body style="margin:0">
<style>
  body { margin: 0; font-size: 13px; }
  #pantry { width: 260px; height: 76px; overflow: auto; border: 1px solid #222; }
  #pantryInner { height: 520px; }
  a { color: #0b3d91; }
</style>
<div style="height:37px">苍梧山</div>
<div id="pantry"><div id="pantryInner">
  <p style="margin:0">云梦泽 <a href="yan-zoom-target.html">烛龙靶标</a></p>
</div></div>
<div style="height:900px">尾段</div>
</body></html>"#;

fn content_h() -> u32 {
    H - TOOLBAR_HEIGHT
}

fn make_shell(html: &str, name: &str) -> BrowserShell {
    let page = Page::load(
        html.as_bytes(),
        Viewport { width: W as f32, height: content_h() as f32 },
        &BitmapFont,
    );
    BrowserShell::from_page(page, &Location::File(PathBuf::from(name)), W, H, None)
}

fn zoom_shell() -> BrowserShell {
    make_shell(ZOOM_HTML, "qa-yan-g7-zoom.html")
}

fn percent(shell: &BrowserShell) -> u16 {
    (shell.zoom() * 100.0).round() as u16
}

/// 逐档走到目标百分比；每档都断言返回重绘，避免一次跳档掩盖步进错误。
fn zoom_to(shell: &mut BrowserShell, target: u16) {
    while percent(&shell) < target {
        assert_eq!(shell.key(Key::ZoomIn, &BitmapFont), ShellCommand::Repaint);
    }
    while percent(&shell) > target {
        assert_eq!(shell.key(Key::ZoomOut, &BitmapFont), ShellCommand::Repaint);
    }
    assert_eq!(percent(&shell), target);
}

/// 设计 §3.7：实际离屏/物理比例，吸收 floor 误差。
fn ratios(shell: &BrowserShell) -> (f32, f32) {
    let s = shell.zoom();
    let lw = ((W as f32 / s).floor() as usize).max(1);
    let lh = ((content_h() as f32 / s).floor() as usize).max(1);
    (lw as f32 / W as f32, lh as f32 / content_h() as f32)
}

/// 逻辑点 → 屏幕点（像素中心互逆：screen_to_logical(x)=(x+0.5)*rx）。
fn to_screen(lx: f32, ly: f32, rx: f32, ry: f32) -> (f32, f32) {
    (lx / rx - 0.5, TOOLBAR_HEIGHT as f32 + ly / ry - 0.5)
}

fn node_by_id(shell: &BrowserShell, id: &str) -> NodeId {
    let dom = shell.page().dom().clone();
    dom.descendants(dom.document())
        .find(|&node| dom.attr(node, "id") == Some(id))
        .unwrap_or_else(|| panic!("自造夹具应含 id={id}"))
}

/// 自造夹具中链接文本片段的逻辑矩形中心。
fn anchor_center(shell: &BrowserShell) -> (f32, f32) {
    let dom = shell.page().dom().clone();
    let anchor = dom.descendants(dom.document())
        .find(|&node| dom.tag(node) == Some("a"))
        .expect("自造夹具应含链接");
    let __page_guard = shell.page();
    let fragment = __page_guard.layout().fragments().into_iter()
        .find(|frag| !frag.text.is_empty() && frag.node.is_some_and(|n| dom.ancestors(n).any(|a| a == anchor)))
        .expect("链接应有文本片段");
    (fragment.rect.x + 3.0, fragment.rect.y + fragment.rect.height * 0.5)
}

/// 只比内容区：状态栏中文「缩放 N%」属用户可见状态，按主理人裁定不算回归。
fn content_bytes(canvas: &Canvas) -> Vec<u8> {
    let skip = TOOLBAR_HEIGHT as usize * canvas.width() * 4;
    canvas.rgba8().into_iter().skip(skip).collect()
}

/// 打印首差，便于失败时定位。
fn first_diff(a: &[u8], b: &[u8], width: usize) -> String {
    for i in (0..a.len()).step_by(4) {
        if a[i..i + 4] != b[i..i + 4] {
            return format!(
                "首差 ({}, {})：{:?} vs {:?}",
                (i / 4) % width,
                (i / 4) / width,
                &a[i..i + 4],
                &b[i..i + 4]
            );
        }
    }
    String::new()
}

#[test]
fn 自造窗口上缩放边界步进复位与中文状态栏() {
    let mut shell = zoom_shell();
    assert_eq!(shell.zoom(), 1.0);
    assert_eq!(shell.status(), None, "默认态不得写状态栏");

    assert_eq!(shell.key(Key::ZoomIn, &BitmapFont), ShellCommand::Repaint);
    assert_eq!(shell.zoom(), 1.1, "步进应为 10%");
    assert_eq!(shell.status(), Some("缩放 110%"));
    assert_eq!(shell.key(Key::ZoomOut, &BitmapFont), ShellCommand::Repaint);
    assert_eq!(percent(&shell), 100);

    for _ in 0..12 {
        shell.key(Key::ZoomIn, &BitmapFont);
    }
    assert_eq!(percent(&shell), 200, "上界应夹到 200%");
    assert_eq!(shell.status(), Some("缩放 200%"));
    shell.key(Key::ZoomIn, &BitmapFont);
    assert_eq!(percent(&shell), 200, "越上界后不得继续增长");

    for _ in 0..20 {
        shell.key(Key::ZoomOut, &BitmapFont);
    }
    assert_eq!(percent(&shell), 50, "下界应夹到 50%");
    assert_eq!(shell.status(), Some("缩放 50%"));
    shell.key(Key::ZoomOut, &BitmapFont);
    assert_eq!(percent(&shell), 50, "越下界后不得继续缩小");

    assert_eq!(shell.key(Key::ZoomReset, &BitmapFont), ShellCommand::Repaint);
    assert_eq!(shell.zoom(), 1.0);
    assert_eq!(shell.status(), Some("缩放 100%"));
    assert_eq!(percent(&shell), 100);
}

#[test]
fn 缩放键穿透编辑查找浮层且不插入自造字符() {
    let mut shell = zoom_shell();
    // 编辑态：自造 ASCII 串，验证字符与插入符零漂移。
    assert_eq!(shell.key(Key::FocusAddress, &BitmapFont), ShellCommand::Repaint);
    for ch in "qY789".chars() {
        shell.key(Key::Char(ch), &BitmapFont);
    }
    assert_eq!(shell.editing_text(), Some("qY789"));
    assert_eq!(shell.editing_caret(), Some(5));
    assert_eq!(shell.key(Key::ZoomIn, &BitmapFont), ShellCommand::Repaint);
    assert_eq!(percent(&shell), 110);
    assert_eq!(shell.editing_text(), Some("qY789"), "缩放键不得插入字符");
    assert_eq!(shell.editing_caret(), Some(5));

    // 查找态：自造中文查询串保持。
    shell.key(Key::Escape, &BitmapFont);
    assert_eq!(shell.key(Key::Find, &BitmapFont), ShellCommand::Repaint);
    for ch in "烛龙".chars() {
        shell.key(Key::Char(ch), &BitmapFont);
    }
    assert_eq!(shell.find_state().map(|s| s.query), Some("烛龙".to_string()));
    assert_eq!(shell.key(Key::ZoomOut, &BitmapFont), ShellCommand::Repaint);
    assert_eq!(percent(&shell), 100);
    assert_eq!(shell.find_state().map(|s| s.query), Some("烛龙".to_string()));

    // 浮层态：两次导航后开历史浮层仍能缩放。
    let first = Path::new(ROOT).join("../../examples/index.html");
    let second = Path::new(ROOT).join("../../examples/demo.html");
    shell.navigate(&first, &BitmapFont, true);
    shell.navigate(&second, &BitmapFont, true);
    assert_eq!(shell.key(Key::History, &BitmapFont), ShellCommand::Repaint);
    assert_eq!(shell.key(Key::ZoomReset, &BitmapFont), ShellCommand::Repaint);
    assert_eq!(percent(&shell), 100);
    assert!(shell.history_entries().len() >= 2);
}

#[test]
fn 缩放跨导航后退前进刷新保持且resize重算逻辑视口() {
    let mut shell = zoom_shell();
    zoom_to(&mut shell, 130);
    let target = Path::new(ROOT).join("../../examples/demo.html");
    shell.navigate(&target, &BitmapFont, true);
    assert_eq!(percent(&shell), 130, "导航不得复位缩放");

    shell.go_back(&BitmapFont);
    assert_eq!(percent(&shell), 130);
    shell.go_forward(&BitmapFont);
    assert_eq!(percent(&shell), 130);
    shell.reload(&BitmapFont);
    assert_eq!(percent(&shell), 130);
    shell.home(&BitmapFont);
    assert_eq!(percent(&shell), 130);

    shell.resize(640, 420, &BitmapFont);
    assert_eq!(percent(&shell), 130);
    assert_eq!(shell.page().viewport().width, (640.0_f32 / 1.3).floor());
    assert_eq!(shell.page().viewport().height, ((420 - TOOLBAR_HEIGHT) as f32 / 1.3).floor());
    shell.key(Key::ZoomReset, &BitmapFont);
    assert_eq!(shell.page().viewport().width, 640.0);
    assert_eq!(shell.page().viewport().height, (420 - TOOLBAR_HEIGHT) as f32);
}

#[test]
fn 三档缩放下链接命中手形指针与命中测试同点一致() {
    for target in [70u16, 150, 200] {
        let mut shell = zoom_shell();
        zoom_to(&mut shell, target);
        let (lx, ly) = anchor_center(&shell);
        let (rx, ry) = ratios(&shell);
        let scroll = shell.scroll();
        let box_node = node_by_id(&shell, "pantry");

        assert_eq!(
            shell.page().link_at(lx, ly, scroll).as_deref(),
            Some("yan-zoom-target.html"),
            "{target}% 档 link_at 应命中自造链接"
        );
        let hit = shell.page().hit_test(lx, ly, scroll).expect("应命中文本");
        let dom = shell.page().dom().clone();
        assert!(dom.ancestors(hit.node).any(|n| dom.tag(n) == Some("a")), "{target}% 档 hit_test 节点错");
        assert_eq!(
            shell.page().scrollable_container_at(lx, ly, scroll),
            Some(box_node),
            "{target}% 档容器分派错"
        );

        let (sx, sy) = to_screen(lx, ly, rx, ry);
        assert!(sx >= 0.0 && sx < W as f32, "{target}% 档屏幕 x 越界");
        assert!(sy >= TOOLBAR_HEIGHT as f32 && sy < H as f32, "{target}% 档屏幕 y 越界");
        assert!(shell.is_hand_cursor(sx, sy), "{target}% 档手形指针与显示不一致");
    }
}

#[test]
fn 三档缩放滚轮按实际比例分派容器与页面且不串扰() {
    for target in [70u16, 150, 200] {
        let mut shell = zoom_shell();
        zoom_to(&mut shell, target);
        let (lx, ly) = anchor_center(&shell);
        let (rx, ry) = ratios(&shell);
        let (sx, sy) = to_screen(lx, ly, rx, ry);
        let box_node = node_by_id(&shell, "pantry");

        // 容器内容上：只滚容器，步长 = delta / s（Y-1 裁定）。
        shell.set_pointer(sx, sy);
        let before_box = shell.page().container_scroll(box_node);
        let before_page = shell.scroll();
        assert!(shell.wheel(-120), "{target}% 档容器内滚轮应返回已滚动");
        let after_box = shell.page().container_scroll(box_node);
        let wanted = 120.0 / shell.zoom();
        assert!(
            (after_box.1 - before_box.1 - wanted).abs() < 0.01,
            "{target}% 档容器滚动量应为 {wanted}，实际 {}",
            after_box.1 - before_box.1
        );
        assert_eq!(shell.scroll(), before_page, "{target}% 档容器内滚轮不得改页面");

        // 容器外：只滚页面，同样按 /s 换算。
        let outside_x = W as f32 - 6.0;
        shell.set_pointer(outside_x, sy);
        assert_eq!(
            shell.page().scrollable_container_at(outside_x / rx - 0.5, ly, shell.scroll()),
            None,
            "自造向量应落在容器外"
        );
        let before_page = shell.scroll().1;
        assert!(shell.wheel(-120), "{target}% 档容器外滚轮应改页面");
        let delta = shell.scroll().1 - before_page;
        assert!((delta - wanted).abs() < 0.01, "{target}% 档页面滚动量应为 {wanted}，实际 {delta}");
        let after_box2 = shell.page().container_scroll(box_node);
        assert_eq!(after_box2.1, after_box.1, "容器外滚轮不得回写容器");
    }
}

#[test]
fn 缩放态查找高亮中心落在内容区且反算仍命中同一文本() {
    let mut shell = zoom_shell();
    zoom_to(&mut shell, 150);
    let (rx, ry) = ratios(&shell);

    // 无查找时的基准帧。
    let base = shell.render_with_overlays(&BitmapFont).rgba8();
    assert_eq!(shell.key(Key::Find, &BitmapFont), ShellCommand::Repaint);
    for ch in "烛龙".chars() {
        shell.key(Key::Char(ch), &BitmapFont);
    }
    let state = shell.find_state().expect("应处于查找态");
    assert_eq!(state.query, "烛龙");
    assert_eq!(state.total, 1, "自造夹具应恰好一处命中");
    let rect = state.current_rect.expect("应有当前命中矩形");

    // 逻辑文档矩形 → 屏幕中心：与实现同一比例口径，但独立复算。
    let scroll = shell.scroll();
    let cx = (rect.x - scroll.0 + rect.width * 0.5) / rx;
    let cy = TOOLBAR_HEIGHT as f32 + (rect.y - scroll.1 + rect.height * 0.5) / ry;
    assert!(cx >= 0.0 && cx < W as f32, "高亮中心应落在内容区 x");
    assert!(cy >= TOOLBAR_HEIGHT as f32 && cy < H as f32, "高亮中心应落在内容区 y");

    let frame = shell.render_with_overlays(&BitmapFont).rgba8();
    let px = cx as usize;
    let py = cy as usize;
    let index = (py * W as usize + px) * 4;
    assert_ne!(&frame[index..index + 4], &base[index..index + 4], "高亮中心像素应改变");

    // 反算回逻辑点后仍命中同一文本片段。
    let lx = (cx + 0.5) * rx;
    let ly = (cy + 0.5 - TOOLBAR_HEIGHT as f32) * ry;
    let hit = shell.page().hit_test(lx, ly, scroll).expect("高亮中心反算应命中文本");
    let dom = shell.page().dom().clone();
    let anchor = dom.descendants(dom.document()).find(|&n| dom.tag(n) == Some("a")).expect("夹具应含链接");
    assert!(
        dom.ancestors(hit.node).any(|n| n == anchor),
        "高亮中心反算应落回同一链接文本"
    );
}

#[test]
fn 页面滚动后的缩放命中反算仍与显示一致() {
    for target in [70u16, 200] {
        let mut shell = zoom_shell();
        zoom_to(&mut shell, target);
        // 先把页面滚到非 0 位置，暴露「document 坐标 + 滚动 + 比例」三者叠加的错算。
        shell.set_pointer(W as f32 - 6.0, TOOLBAR_HEIGHT as f32 + 40.0);
        assert!(shell.wheel(-20), "{target}% 档应能滚动页面");
        let scroll = shell.scroll();
        assert!(scroll.1 > 0.0, "{target}% 档页面应已滚动");

        let (lx_doc, ly_doc) = anchor_center(&shell);
        let (lx, ly) = (lx_doc - scroll.0, ly_doc - scroll.1);
        let (rx, ry) = ratios(&shell);
        let box_node = node_by_id(&shell, "pantry");
        assert_eq!(
            shell.page().link_at(lx, ly, scroll).as_deref(),
            Some("yan-zoom-target.html"),
            "{target}% 滚动档 link_at 应仍命中"
        );
        assert_eq!(shell.page().scrollable_container_at(lx, ly, scroll), Some(box_node));
        let (sx, sy) = to_screen(lx, ly, rx, ry);
        assert!(shell.is_hand_cursor(sx, sy), "{target}% 滚动档手形指针应仍命中");
    }
}

#[test]
fn 页面滚动后缩放查找高亮中心反算仍正确() {
    let mut shell = zoom_shell();
    zoom_to(&mut shell, 200);
    shell.set_pointer(W as f32 - 6.0, TOOLBAR_HEIGHT as f32 + 60.0);
    assert!(shell.wheel(-20));
    let scroll = shell.scroll();
    assert!(scroll.1 > 0.0);

    let (rx, ry) = ratios(&shell);
    assert_eq!(shell.key(Key::Find, &BitmapFont), ShellCommand::Repaint);
    for ch in "烛龙".chars() {
        // 夹具中是「烛龙靶标」，这里用单字查询避免多命中歧义。
        shell.key(Key::Char(ch), &BitmapFont);
    }
    let state = shell.find_state().expect("查找态");
    assert!(state.total >= 1, "夹具应命中查询");
    let rect = state.current_rect.expect("当前命中矩形");
    let cx = (rect.x - scroll.0 + rect.width * 0.5) / rx;
    let cy = TOOLBAR_HEIGHT as f32 + (rect.y - scroll.1 + rect.height * 0.5) / ry;
    assert!(cx >= 0.0 && cx < W as f32 && cy >= TOOLBAR_HEIGHT as f32 && cy < H as f32, "高亮应落在内容区");
    let lx = (cx + 0.5) * rx;
    let ly = (cy + 0.5 - TOOLBAR_HEIGHT as f32) * ry;
    assert!(shell.page().hit_test(lx, ly, scroll).is_some(), "高亮中心反算应命中文本");
}

#[test]
fn 多轮缩放往返后默认态三入口内容逐字节与统计逐字段相等() {
    let fresh = || make_shell(ZOOM_HTML, "qa-yan-g7-byte.html");
    let mut never = fresh();
    let mut cycled = fresh();
    // 多轮往返，比工程师的单轮更狠：包含 50/200 两端。
    for _ in 0..2 {
        zoom_to(&mut cycled, 150);
        zoom_to(&mut cycled, 100);
        zoom_to(&mut cycled, 50);
        zoom_to(&mut cycled, 200);
        zoom_to(&mut cycled, 100);
    }
    assert_eq!(cycled.zoom(), 1.0);

    let a = never.render(&BitmapFont);
    let b = cycled.render(&BitmapFont);
    assert_eq!(content_bytes(&a), content_bytes(&b), "render 内容区逐字相等；{}", first_diff(&content_bytes(&a), &content_bytes(&b), W as usize));
    assert_eq!(never.paint_stats(), cycled.paint_stats());

    let a = never.render_incremental(&BitmapFont);
    let b = cycled.render_incremental(&BitmapFont);
    assert_eq!(content_bytes(&a), content_bytes(&b), "render_incremental 内容区逐字相等");
    assert_eq!(never.paint_stats(), cycled.paint_stats());

    let a = never.render_with_overlays(&BitmapFont);
    let b = cycled.render_with_overlays(&BitmapFont);
    assert_eq!(content_bytes(&a), content_bytes(&b), "render_with_overlays 内容区逐字相等");
    assert_eq!(never.paint_stats(), cycled.paint_stats());
}

#[test]
fn 缩放态走全量路径且统计标记为full_zoom() {
    let mut shell = zoom_shell();
    let before = shell.paint_stats().full_paints;
    zoom_to(&mut shell, 150);
    let frame = shell.render_with_overlays(&BitmapFont);
    let stats = shell.paint_stats();
    assert_eq!(stats.full_paints, before + 1, "缩放帧应走一次全量离屏绘制");
    assert_eq!(stats.last_path, "full_zoom");
    assert_eq!(frame.width(), W as usize);
    assert_eq!(frame.height(), H as usize);
    // 缩放态不得留下半透明空洞。
    assert!(frame.rgba8().chunks_exact(4).any(|p| p[3] == 255), "缩放帧应有实像素");
}
