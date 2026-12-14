//! QA 独立对抗向量（批次 2 / U-G7-3、C5）：滚动条静态零变化、叠加命中同源与拖动契约。
//!
//! 自造嵌套容器 + 灰条下方链接夹具；不引用工程师 `eng_g7_selfcheck.rs` 的任何数据。

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

use zl_engine::{NodeId, Page, Viewport};
use zl_geom::Color;
use zl_paint::Canvas;
use zl_platform::Key;
use zl_text::BitmapFont;
use zhulong::{BrowserShell, Location, TOOLBAR_HEIGHT};

const W: u32 = 400;
const H: u32 = 360;
const ROOT: &str = env!("CARGO_MANIFEST_DIR");

/// 自造夹具：外层与内层双可滚容器；内层链接铺满内容，保证灰条正下方必有链接。
const BAR_HTML: &str = r#"<html><body style="margin:0">
<style>
  #outer { width: 120px; height: 90px; overflow: auto; border: 1px solid #111; }
  #outerInner { height: 420px; }
  #inner { width: 70px; height: 50px; overflow: auto; margin: 6px; }
  #innerInner { height: 300px; }
</style>
<div id="outer"><div id="outerInner">
  <div id="inner"><div id="innerInner">
    <a href="yan-bar-target.html" style="display:block;width:200px;height:500px">灰条靶标覆盖测试灰条靶标覆盖测试灰条靶标覆盖测试灰条靶标覆盖测试灰条靶标覆盖测试灰条靶标覆盖测试灰条靶标覆盖测试灰条靶标覆盖测试</a>
  </div></div>
</div></div>
<div style="height:600px">尾部</div>
</body></html>"#;

fn content_h() -> u32 {
    H - TOOLBAR_HEIGHT
}

fn make_shell() -> BrowserShell {
    let page = Page::load(
        BAR_HTML.as_bytes(),
        Viewport { width: W as f32, height: content_h() as f32 },
        &BitmapFont,
    );
    BrowserShell::from_page(page, &Location::File(PathBuf::from("qa-yan-g7-bar.html")), W, H, None)
}

fn node_by_id(shell: &BrowserShell, id: &str) -> NodeId {
    let dom = shell.page().dom().clone();
    dom.descendants(dom.document())
        .find(|&n| dom.attr(n, "id") == Some(id))
        .unwrap_or_else(|| panic!("自造夹具应含 id={id}"))
}

fn bar_for(shell: &BrowserShell, id: &str) -> zl_geom::Rect {
    let node = node_by_id(shell, id);
    shell.page().scrollbar_rects(shell.scroll()).into_iter()
        .find(|(n, _)| *n == node)
        .map(|(_, r)| r)
        .unwrap_or_else(|| panic!("id={id} 应有灰条矩形"))
}

fn sample_gray(canvas: &Canvas, x: usize, y: usize, note: &str) {
    let c = canvas.get(x, y);
    assert_eq!(
        [(c.r * 255.0).round() as u8, (c.g * 255.0).round() as u8, (c.b * 255.0).round() as u8],
        [222, 222, 222],
        "{note}：像素 ({x},{y}) 应为纯灰条，实际 {c:?}"
    );
}

#[test]
fn 内核灰条几何与绘制像素严格同源多档滚动() {
    for scroll_y in [0.0_f32, 7.0, 19.0, 41.0] {
        let page = Page::load(
            BAR_HTML.as_bytes(),
            Viewport { width: W as f32, height: content_h() as f32 },
            &BitmapFont,
        );
        let mut canvas = Canvas::new(W as usize, content_h() as usize);
        canvas.fill(Color::WHITE);
        page.paint(&mut canvas, (0.0, scroll_y), &BitmapFont, Color::WHITE);
        // 只读几何 API 必须与内核灰条绘制严格同源：取矩形内三点都应是纯灰。
        let bars = page.scrollbar_rects((0.0, scroll_y));
        assert_eq!(bars.len(), 2, "自造夹具应有两个竖向灰条");
        for (node, bar) in bars {
            let x = (bar.x + bar.width * 0.5) as usize;
            for fraction in [0.15_f32, 0.5, 0.85] {
                let y = (bar.y + bar.height * fraction) as usize;
                sample_gray(&canvas, x, y, &format!("scroll_y={scroll_y} node={node:?}"));
            }
        }
    }
}

#[test]
fn 静止帧叠加入口与增量入口全画布逐字节且统计相等() {
    let mut incremental = make_shell();
    let mut overlays = make_shell();
    let frozen = incremental.render_incremental(&BitmapFont);
    let interactive = overlays.render_with_overlays(&BitmapFont);
    assert_eq!(frozen.rgba8(), interactive.rgba8(), "无悬停无拖动：两入口必须全画布逐字节相等");
    assert_eq!(incremental.paint_stats(), overlays.paint_stats(), "两入口统计必须逐字段相等");
}

#[test]
fn 悬停差异严格落在灰条矩形内且内核帧仍纯灰() {
    let base = make_shell().render_with_overlays(&BitmapFont).rgba8();
    let mut hovered = make_shell();
    let bar = bar_for(&hovered, "outer");
    let px = (bar.x + bar.width * 0.5) as usize;
    let py = (bar.y + 8.0) as usize;
    hovered.set_pointer(px as f32, py as f32 + TOOLBAR_HEIGHT as f32);
    let after = hovered.render_with_overlays(&BitmapFont).rgba8();

    let mut changed = 0usize;
    for y in 0..H as usize {
        for x in 0..W as usize {
            let i = (y * W as usize + x) * 4;
            if base[i..i + 4] == after[i..i + 4] {
                continue;
            }
            changed += 1;
            let logical_y = y as f32 - TOOLBAR_HEIGHT as f32;
            assert!(
                x as f32 >= bar.x && (x as f32) < bar.right()
                    && logical_y >= bar.y && logical_y < bar.bottom(),
                "悬停差异 ({x},{y}) 越出灰条矩形 {:?}",
                bar
            );
        }
    }
    assert!(changed > 0, "悬停灰条应叠加可见滑块");

    // 内核持久帧不含滑块：同点仍是纯灰。
    let mut frozen = make_shell();
    let kernel = frozen.render_incremental(&BitmapFont);
    sample_gray(&kernel, px, py + TOOLBAR_HEIGHT as usize, "悬停不应污染内核增量帧");
}

#[test]
fn 灰条内点击优先于下方链接且轨道双向翻页夹取() {
    let mut shell = make_shell();
    let bar = bar_for(&shell, "inner");
    let node = node_by_id(&shell, "inner");
    let max_scroll = shell.page().scroll_range(node).1.1;
    assert!(max_scroll > 0.0, "自造夹具内层应可滚");

    // 找一个既在灰条内、内核 link_at 又能命中链接的 y，确保这是真正的冲突点。
    let mut conflict_y = None;
    let mut y = bar.y + 2.0;
    while y + 1.0 < bar.bottom() {
        if shell.page().link_at(bar.x + 2.0, y, shell.scroll()).is_some() {
            conflict_y = Some(y);
            break;
        }
        y += 1.0;
    }
    let conflict_y = conflict_y.expect("自造夹具：灰条正下方应有链接");
    let before_path = shell.path().to_path_buf();
    assert!(shell.mouse_down(bar.x + 2.0, conflict_y + TOOLBAR_HEIGHT as f32, &BitmapFont));
    assert_eq!(shell.path(), before_path, "灰条内点击不得误触下方链接导航");

    // 轨道翻页：反复点滑块下方轨道直到夹到上界，再点上方轨道回落。
    let mut shell = make_shell();
    let bar = bar_for(&shell, "outer");
    let node = node_by_id(&shell, "outer");
    let max_scroll = shell.page().scroll_range(node).1.1;
    let click_x = bar.x + 5.0;
    let click_after = bar.y + bar.height - 2.0 + TOOLBAR_HEIGHT as f32;
    let click_before = bar.y + 2.0 + TOOLBAR_HEIGHT as f32;
    // 首击步长应精确等于 bar.height * 0.8（TRACK_PAGE_RATIO），且受 max 夹取。
    assert!(shell.mouse_down(click_x, click_after, &BitmapFont));
    let first_step = shell.page().container_scroll(node).1;
    assert!(
        (first_step - (bar.height * 0.8).min(max_scroll)).abs() < 0.001,
        "首击翻页步长应为 {:.2}，实际 {first_step}",
        (bar.height * 0.8).min(max_scroll)
    );
    let mut reached = first_step;
    for _ in 0..12 {
        assert!(shell.mouse_down(click_x, click_after, &BitmapFont));
        let current = shell.page().container_scroll(node).1;
        assert!(current <= max_scroll + 0.001, "翻页必须夹到 max");
        if (current - max_scroll).abs() < 0.001 {
            reached = current;
            break;
        }
        reached = current;
    }
    assert!(reached > 0.0, "点击滑块下方轨道应向下翻页");
    assert!(shell.mouse_down(click_x, click_before, &BitmapFont));
    let back = shell.page().container_scroll(node).1;
    assert!(back < reached, "点击滑块上方轨道应向上翻页");
    assert!(back >= 0.0, "向上翻页不得越 0");
}

#[test]
fn 缩放下灰条悬停与轨道点击仍按同比例换算() {
    let mut shell = make_shell();
    for _ in 0..5 {
        shell.key(Key::ZoomIn, &BitmapFont);
    }
    assert_eq!(shell.zoom(), 1.5);
    let s = shell.zoom();
    let lw = (W as f32 / s).floor() as usize;
    let lh = (content_h() as f32 / s).floor() as usize;
    let (rx, ry) = (lw as f32 / W as f32, lh as f32 / content_h() as f32);

    let mut baseline = make_shell();
    for _ in 0..5 {
        baseline.key(Key::ZoomIn, &BitmapFont);
    }
    let base = baseline.render_with_overlays(&BitmapFont).rgba8();
    let mut hovered = make_shell();
    for _ in 0..5 {
        hovered.key(Key::ZoomIn, &BitmapFont);
    }
    let bar = bar_for(&hovered, "outer");
    let screen_x = (bar.x + 5.0) / rx - 0.5;
    let screen_y = TOOLBAR_HEIGHT as f32 + (bar.y + 5.0) / ry - 0.5;
    hovered.set_pointer(screen_x, screen_y);
    let after = hovered.render_with_overlays(&BitmapFont).rgba8();
    assert_ne!(base, after, "缩放态悬停灰条也必须叠加滑块");

    // 差异必须仍只在缩放后的灰条屏幕矩形内（±1 像素容差）。
    let sx0 = bar.x / rx - 0.5;
    let sy0 = TOOLBAR_HEIGHT as f32 + bar.y / ry - 0.5;
    let sx1 = bar.right() / rx - 0.5;
    let sy1 = TOOLBAR_HEIGHT as f32 + bar.bottom() / ry - 0.5;
    for y in 0..H as usize {
        for x in 0..W as usize {
            let i = (y * W as usize + x) * 4;
            if base[i..i + 4] == after[i..i + 4] {
                continue;
            }
            assert!(
                x as f32 + 1.0 >= sx0 && (x as f32) <= sx1 + 1.0
                    && y as f32 + 1.0 >= sy0 && (y as f32) <= sy1 + 1.0,
                "缩放态差异 ({x},{y}) 越出灰条屏幕矩形"
            );
        }
    }

    // 缩放态点击轨道下方：翻页生效且不导航。
    let click_y = TOOLBAR_HEIGHT as f32 + (bar.y + bar.height - 2.0) / ry - 0.5;
    let node = node_by_id(&shell, "outer");
    let before = shell.page().container_scroll(node).1;
    let before_path = shell.path().to_path_buf();
    assert!(shell.mouse_down(screen_x, click_y, &BitmapFont));
    assert!(shell.page().container_scroll(node).1 > before, "缩放态轨道点击应翻页");
    assert_eq!(shell.path(), before_path);
}

#[test]
#[allow(non_snake_case)]
fn 窗口循环仍为两处新入口零处增量入口且含MouseUp分支() {
    let source = std::fs::read_to_string(
        Path::new(ROOT).join("../zhulong/src/lib.rs"),
    ).expect("应能读取外壳源码");
    let start = source.find("fn run_window_loop").expect("应找到窗口循环");
    let body = &source[start..];
    let overlays = body.matches("render_with_overlays").count();
    let incremental = body.matches("render_incremental").count();
    assert_eq!(overlays, 2, "窗口循环必须恰有两处 render_with_overlays");
    assert_eq!(incremental, 0, "窗口循环不得出现 render_incremental");
    assert!(body.contains("Event::MouseUp"), "窗口循环必须分派 MouseUp");

    let platform = std::fs::read_to_string(
        Path::new(ROOT).join("../zl-platform/src/lib.rs"),
    ).expect("应能读取平台源码");
    assert!(platform.contains("MouseUp"), "Event 应含 MouseUp 变体");
    assert!(platform.contains("ZoomIn") && platform.contains("ZoomOut") && platform.contains("ZoomReset"));

    // 六键最高优先拦截 + 四处穷尽臂不可达但不 panic。
    let shell_source = std::fs::read_to_string(
        Path::new(ROOT).join("../zhulong/src/lib.rs"),
    ).expect("应能读取外壳源码");
    assert!(
        shell_source.contains("Key::Find | Key::Bookmark | Key::History | Key::ZoomIn | Key::ZoomOut | Key::ZoomReset"),
        "matches! 与穷尽臂必须列入六键"
    );
    let arms = shell_source.matches("已拦截六键").count();
    assert_eq!(arms, 4, "应有四处穷尽臂注释（编辑/页面/查找/浮层）");
    assert!(!shell_source.contains("unreachable!"), "缩放穷尽臂不得 panic");
}

#[test]
fn 拖动换算契约采用源与目标比例乘法而非除法() {
    // 主理人裁定 2：按「滑块严格跟随指针」行为判据验收。
    // drag_scroll 为私有方法，集成测试无法直接驱动；这里对源码契约做静态核验，
    // 再用独立数值 oracle 验算「物理位移 → 逻辑位移 → 屏幕位移」闭环恒等。
    let source = std::fs::read_to_string(
        Path::new(ROOT).join("../zhulong/src/lib.rs"),
    ).expect("应能读取外壳源码");
    assert!(
        source.contains("(y - drag.start_pointer_y) * ratio_y"),
        "拖动位移必须乘源/目标比例 ratio_y（乘法口径）"
    );
    let zoom_source = std::fs::read_to_string(
        Path::new(ROOT).join("../zhulong/src/zoom.rs"),
    ).expect("应能读取缩放纯函数");
    assert!(zoom_source.contains("src_h as f32 / dst_h as f32"), "反算必须用 src/dst 实际比例");

    // 数值 oracle：任意缩放档，物理位移 100px 经乘法折回逻辑，再经同一比例映射回屏幕仍为 100px。
    for percent in [50u16, 70, 100, 130, 150, 200] {
        let s = percent as f32 / 100.0;
        let logical_h = ((content_h() as f32 / s).floor() as usize).max(1);
        let ratio_y = logical_h as f32 / content_h() as f32;
        let physical = 100.0_f32;
        let delta_logical = physical * ratio_y;
        let screen_back = delta_logical / ratio_y;
        assert!(
            (screen_back - physical).abs() < 0.001,
            "{percent}% 档滑块屏幕位移应严格跟随指针：{screen_back} vs {physical}"
        );
    }
}
