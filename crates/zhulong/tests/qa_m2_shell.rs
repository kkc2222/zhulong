//! QA 独立验收 M2 浏览器外壳与绘制/命中集成。
//!
//! 断言按 PRD/架构 §7.2 的**期望行为**写，不从当前实现反抄结果。
//! `WRITE_BROWSER_SHOT=1` 时另写 `output/browser.png` 供人工检查。

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

use zl_engine::{Page, Viewport};
use zl_geom::Color;
use zl_paint::Canvas;
use zl_platform::Key;
use zl_text::BitmapFont;
use zhulong::{default_home, resolve_link, BrowserShell, Resolved, ShellCommand, ToolbarButton, TOOLBAR_HEIGHT};

const ROOT: &str = env!("CARGO_MANIFEST_DIR");

fn example(name: &str) -> PathBuf {
    Path::new(ROOT).join("../../examples").join(name)
}

fn near(a: Color, b: Color) -> bool {
    (a.r - b.r).abs() < 2.0 / 255.0 && (a.g - b.g).abs() < 2.0 / 255.0 && (a.b - b.b).abs() < 2.0 / 255.0
}

fn page(html: &str) -> Page {
    Page::load(html.as_bytes(), Viewport { width: 200.0, height: 100.0 }, &BitmapFont)
}

fn painted(p: &Page, scroll: (f32, f32)) -> Canvas {
    let mut c = Canvas::new(200, 100);
    c.fill(Color::WHITE);
    p.paint(&mut c, scroll, &BitmapFont, Color::WHITE);
    c
}

/// 找到首个 href 为指定值的 <a>，返回它边框盒中心（文档坐标）。
fn link_center(p: &Page, href: &str) -> (f32, f32) {
    let dom = p.dom();
    let link = dom
        .descendants(dom.document())
        .find(|&n| dom.tag(n) == Some("a") && dom.attr(n, "href") == Some(href))
        .unwrap_or_else(|| panic!("页面里没有 href={href} 的链接"));
    let frag = p
        .layout()
        .fragments()
        .into_iter()
        .find(|f| f.node == Some(link))
        .unwrap_or_else(|| panic!("链接 {href} 没有生成片段\n{}", p.layout()));
    (frag.rect.x + frag.rect.width / 2.0, frag.rect.y + frag.rect.height / 2.0)
}

// ---------------------------------------------------------------- 工具栏像素

#[test]
fn qa_toolbar_pixels_and_content_start_below_it() {
    let shell = BrowserShell::open(&example("index.html"), 800, 600, &BitmapFont).unwrap();
    let c = shell.render(&BitmapFont);
    assert_eq!((c.width(), c.height()), (800, 600));
    assert!(near(c.get(400, 2), Color::rgb8(242, 242, 242)), "工具栏底色：{:?}", c.get(400, 2));
    assert!(near(c.get(400, TOOLBAR_HEIGHT as usize - 1), Color::rgb8(170, 170, 170)), "分隔线");
    let (can_back, can_forward) = shell.history_flags();
    assert!(!can_back && !can_forward, "新打开的历史栈不能后退/前进");
    // 禁用与启用按钮底色必须可区分
    let back = ToolbarButton::Back.rect();
    let reload = ToolbarButton::Reload.rect();
    assert!(near(c.get(back.x as usize + 4, 12), Color::rgb8(206, 206, 206)), "禁用按钮：{:?}", c.get(back.x as usize + 4, 12));
    assert!(near(c.get(reload.x as usize + 4, 12), Color::rgb8(226, 226, 226)), "启用按钮：{:?}", c.get(reload.x as usize + 4, 12));
    assert!(near(c.get(400, 20), Color::WHITE), "地址栏底色");
    // 首页页头是深蓝色，内容必须从工具栏下方开始
    let content = c.get(400, TOOLBAR_HEIGHT as usize + 2);
    assert!(!near(content, Color::rgb8(242, 242, 242)), "内容区从工具栏下方开始：{content:?}");
    assert_eq!(shell.page().viewport().height as u32, 600 - TOOLBAR_HEIGHT);
    assert!(shell.title().starts_with("烛龙浏览器 — "), "{}", shell.title());
}

#[test]
fn qa_shell_canvas_public_api_matches_render() {
    let shell = BrowserShell::open(&example("demo.html"), 640, 480, &BitmapFont).unwrap();
    let a = shell.render(&BitmapFont).rgba8();
    let b = zhulong::shell_canvas(
        &shell.page(),
        shell.path(),
        shell.scroll(),
        640,
        480,
        &BitmapFont,
        shell.status(),
        shell.history_flags(),
        None,
    )
    .rgba8();
    assert_eq!(a, b, "render() 应等价于公共 shell_canvas()");
}

// ---------------------------------------------------------------- 历史

#[test]
fn qa_history_back_and_forward_twice() {
    let mut shell = BrowserShell::open(&example("index.html"), 700, 500, &BitmapFont).unwrap();
    for name in ["demo.html", "cjk.html"] {
        shell.navigate(&example(name), &BitmapFont, true);
    }
    assert_eq!(shell.path(), example("cjk.html"));
    assert_eq!(shell.history_flags(), (true, false));
    shell.go_back(&BitmapFont);
    shell.go_back(&BitmapFont);
    assert_eq!(shell.path(), example("index.html"));
    assert_eq!(shell.history_flags(), (false, true));
    shell.go_forward(&BitmapFont);
    shell.go_forward(&BitmapFont);
    assert_eq!(shell.path(), example("cjk.html"));
    assert_eq!(shell.history_flags(), (true, false));
}

#[test]
fn qa_navigation_in_middle_truncates_forward_history() {
    let mut shell = BrowserShell::open(&example("index.html"), 700, 500, &BitmapFont).unwrap();
    shell.navigate(&example("demo.html"), &BitmapFont, true);
    shell.navigate(&example("cjk.html"), &BitmapFont, true);
    shell.go_back(&BitmapFont);
    assert_eq!(shell.path(), example("demo.html"));
    shell.navigate(&example("hello.html"), &BitmapFont, true);
    assert_eq!(shell.history_flags(), (true, false), "新链接应截断前进栈");
    shell.go_back(&BitmapFont);
    assert_eq!(shell.path(), example("demo.html"));
    shell.go_back(&BitmapFont);
    assert_eq!(shell.path(), example("index.html"));
    shell.go_back(&BitmapFont);
    assert_eq!(shell.path(), example("index.html"), "到栈底后继续后退应无变化");
}

#[test]
fn qa_history_limit_never_exceeds_one_hundred() {
    let mut shell = BrowserShell::open(&example("demo.html"), 500, 400, &BitmapFont).unwrap();
    for i in 0..150 {
        shell.navigate(&example(if i % 2 == 0 { "hello.html" } else { "demo.html" }), &BitmapFont, true);
    }
    // 100 条上限：最多后退 99 次仍应停在有效页面，且之后不再变化。
    for _ in 0..99 {
        shell.go_back(&BitmapFont);
        assert!(shell.path() == example("hello.html") || shell.path() == example("demo.html"));
    }
    assert_eq!(shell.history_flags(), (false, true));
    let at_bottom = shell.path().to_path_buf();
    shell.go_back(&BitmapFont);
    assert_eq!(shell.path(), at_bottom);
}

#[test]
fn qa_forward_button_with_no_forward_history_is_a_noop() {
    let mut shell = BrowserShell::open(&example("hello.html"), 500, 400, &BitmapFont).unwrap();
    let r = ToolbarButton::Forward.rect();
    assert!(shell.mouse_down(r.x + 4.0, r.y + 4.0, &BitmapFont));
    assert_eq!(shell.path(), example("hello.html"));
    assert_eq!(shell.history_flags(), (false, false));
}

// ---------------------------------------------------------------- 按钮/链接

#[test]
fn qa_four_toolbar_buttons_all_work() {
    let mut shell = BrowserShell::open(&example("demo.html"), 700, 500, &BitmapFont).unwrap();
    shell.navigate(&example("hello.html"), &BitmapFont, true);
    let click = |shell: &mut BrowserShell, b: ToolbarButton| {
        let r = b.rect();
        assert!(shell.mouse_down(r.x + r.width / 2.0, r.y + r.height / 2.0, &BitmapFont));
    };
    click(&mut shell, ToolbarButton::Back);
    assert_eq!(shell.path(), example("demo.html"));
    click(&mut shell, ToolbarButton::Forward);
    assert_eq!(shell.path(), example("hello.html"));
    shell.wheel(-1000);
    click(&mut shell, ToolbarButton::Reload);
    assert_eq!(shell.path(), example("hello.html"));
    assert_eq!(shell.scroll().1, 0.0, "刷新应回到页首");
    click(&mut shell, ToolbarButton::Home);
    assert_eq!(shell.path(), default_home());
    // 工具栏空白区（分隔线下方、地址栏右侧之外）不误触
    assert!(!shell.mouse_down(795.0, TOOLBAR_HEIGHT as f32 - 3.0, &BitmapFont));
    assert_eq!(shell.path(), default_home());
    assert!(shell.button_at(8.0, 8.0).is_some());
    assert!(shell.button_at(8.0, TOOLBAR_HEIGHT as f32).is_none());
}

#[test]
fn qa_clicking_content_link_opens_the_local_file() {
    let mut shell = BrowserShell::open(&example("index.html"), 800, 600, &BitmapFont).unwrap();
    let (x, y) = link_center(&shell.page(), "demo.html");
    assert!(shell.is_hand_cursor(x, y + TOOLBAR_HEIGHT as f32), "链接上应是手形指针");
    assert!(shell.mouse_down(x, y + TOOLBAR_HEIGHT as f32, &BitmapFont));
    assert_eq!(shell.path(), example("demo.html"));
}

#[test]
fn qa_remote_link_and_bad_path_never_panic() {
    let tmp = std::env::temp_dir().join("zhulong-qa-remote-link.html");
    std::fs::write(&tmp, b"<a href='https://example.com/go'>go</a>").unwrap();
    let mut shell = BrowserShell::open(&tmp, 400, 300, &BitmapFont).unwrap();
    let (x, y) = link_center(&shell.page(), "https://example.com/go");
    assert!(shell.mouse_down(x, y + TOOLBAR_HEIGHT as f32, &BitmapFont));
    let status = shell.status().unwrap_or_default();
    assert!(status.contains("暂不支持网络") && status.contains("https://example.com/go"), "中文提示：{status}");
    assert_eq!(shell.path(), tmp);
    let _ = std::fs::remove_file(&tmp);

    let before = shell.path().to_path_buf();
    shell.navigate(Path::new("C:/不存在的目录/不存在.html"), &BitmapFont, true);
    assert_eq!(shell.path(), before, "坏路径不改变当前页");
    assert!(shell.status().is_some_and(|s| s.contains("无法打开")), "{:?}", shell.status());
    assert!(matches!(resolve_link(&before, "https://x/"), Resolved::Remote));
}

// ---------------------------------------------------------------- 快捷键、滚动、resize

#[test]
fn qa_keyboard_shortcuts_and_legacy_scroll_keys() {
    let mut shell = BrowserShell::open(&example("index.html"), 600, 400, &BitmapFont).unwrap();
    assert_eq!(shell.key(Key::Back, &BitmapFont), ShellCommand::Repaint, "栈底后退也不崩溃");
    shell.navigate(&example("demo.html"), &BitmapFont, true);
    assert_eq!(shell.key(Key::Back, &BitmapFont), ShellCommand::Repaint);
    assert_eq!(shell.path(), example("index.html"));
    assert_eq!(shell.key(Key::Forward, &BitmapFont), ShellCommand::Repaint);
    assert_eq!(shell.path(), example("demo.html"));
    assert_eq!(shell.key(Key::Reload, &BitmapFont), ShellCommand::Repaint);
    assert_eq!(shell.path(), example("demo.html"));
    assert_eq!(shell.key(Key::HomePage, &BitmapFont), ShellCommand::Repaint);
    assert_eq!(shell.path(), default_home());
    assert_eq!(shell.key(Key::Down, &BitmapFont), ShellCommand::Repaint);
    let y = shell.scroll().1;
    assert_eq!(shell.key(Key::Up, &BitmapFont), ShellCommand::Repaint);
    assert!(shell.scroll().1 <= y);
    assert_eq!(shell.key(Key::PageDown, &BitmapFont), ShellCommand::Repaint);
    assert_eq!(shell.key(Key::PageUp, &BitmapFont), ShellCommand::Repaint);
    assert_eq!(shell.key(Key::Home, &BitmapFont), ShellCommand::Repaint);
    assert_eq!(shell.scroll().1, 0.0);
    assert_eq!(shell.key(Key::End, &BitmapFont), ShellCommand::Repaint);
    assert_eq!(shell.scroll().1, shell.page().clamp_scroll((0.0, f32::INFINITY)).1);
    assert_eq!(shell.key(Key::Escape, &BitmapFont), ShellCommand::Quit);
}

#[test]
fn qa_wheel_clamp_and_resize_keep_viewport_consistent() {
    let mut shell = BrowserShell::open(&example("cjk.html"), 400, 300, &BitmapFont).unwrap();
    assert_eq!(shell.page().viewport().width as u32, 400);
    assert_eq!(shell.page().viewport().height as u32, 300 - TOOLBAR_HEIGHT);
    shell.wheel(-10_000);
    assert_eq!(shell.scroll().1, shell.page().clamp_scroll((0.0, f32::INFINITY)).1);
    shell.wheel(10_000);
    assert_eq!(shell.scroll().1, 0.0, "向上滚到顶应停在 0");
    shell.resize(600, 400, &BitmapFont);
    assert_eq!(shell.page().viewport().width as u32, 600);
    assert_eq!(shell.page().viewport().height as u32, 400 - TOOLBAR_HEIGHT);
    // 鼠标坐标换算：resize 后点链接仍应命中同一文件
    let (x, y) = link_center(&shell.page(), "demo.html");
    assert!(shell.mouse_down(x, y + TOOLBAR_HEIGHT as f32, &BitmapFont));
    assert_eq!(shell.path(), example("demo.html"));
    shell.resize(0, 0, &BitmapFont);
    shell.resize(1, TOOLBAR_HEIGHT, &BitmapFont);
    for size in [(320, 240), (1024, 768), (640, 48), (800, 600)] {
        shell.resize(size.0, size.1, &BitmapFont);
        let c = shell.render(&BitmapFont);
        assert_eq!((c.width(), c.height()), (size.0 as usize, size.1 as usize));
    }
}

// ---------------------------------------------------------------- 绘制与命中

#[test]
fn qa_z_index_overrides_tree_order() {
    let html = "<style>body{margin:0}</style>\
        <div style='position:absolute;left:0;top:0;width:40px;height:40px;background:red;z-index:1'></div>\
        <div style='position:absolute;left:10px;top:10px;width:40px;height:40px;background:blue;z-index:2'></div>";
    let c = painted(&page(html), (0.0, 0.0));
    assert!(near(c.get(20, 20), Color::rgb8(0, 0, 255)), "z-index 2 应盖住 z-index 1：{:?}", c.get(20, 20));
    assert!(near(c.get(5, 5), Color::rgb8(255, 0, 0)));
    let html = html.replace("z-index:1", "z-index:3");
    let c = painted(&page(&html), (0.0, 0.0));
    assert!(near(c.get(20, 20), Color::rgb8(255, 0, 0)), "z-index 3 应盖住 z-index 2：{:?}", c.get(20, 20));
}

#[test]
fn qa_positioned_with_auto_z_paints_after_in_flow_blocks() {
    // CSS 绘制顺序：position != static 且 z-index:auto 的盒子在普通流块盒之后绘制，
    // 与它在 DOM 里的先后顺序无关。
    let html = "<style>body{margin:0}</style>\
        <div style='position:absolute;left:0;top:0;width:40px;height:40px;background:red'></div>\
        <div style='width:60px;height:60px;background:blue'></div>";
    let c = painted(&page(html), (0.0, 0.0));
    assert!(near(c.get(10, 10), Color::rgb8(255, 0, 0)), "定位盒应盖住后面的普通流块：{:?}", c.get(10, 10));
}

#[test]
fn qa_hit_test_follows_z_index_paint_order() {
    // 命中测试必须与绘制结果一致：z-index 大的在视觉上方，就应命中它。
    let html = "<style>body{margin:0}</style>\
        <div id='top' style='position:absolute;left:0;top:0;width:40px;height:40px;background:red;z-index:2'></div>\
        <div id='low' style='position:absolute;left:10px;top:10px;width:40px;height:40px;background:blue;z-index:1'></div>";
    let p = page(html);
    let dom = p.dom();
    let top = dom.descendants(dom.document()).find(|&n| dom.attr(n, "id") == Some("top")).unwrap();
    let c = painted(&p, (0.0, 0.0));
    assert!(near(c.get(20, 20), Color::rgb8(255, 0, 0)), "画面上方是红色：{:?}", c.get(20, 20));
    let hit = p.hit_test(20.0, 20.0, (0.0, 0.0)).expect("应命中一个盒子");
    assert_eq!(hit.node, top, "命中测试应与绘制顺序一致：{hit:?}");
}

#[test]
fn qa_visibility_hidden_is_not_painted_nor_hit() {
    let html = "<style>body{margin:0}</style>\
        <div style='width:50px;height:30px;background:red'></div>\
        <div style='position:absolute;left:0;top:0;width:50px;height:30px;background:blue;visibility:hidden'></div>";
    let p = page(html);
    let c = painted(&p, (0.0, 0.0));
    assert!(near(c.get(10, 10), Color::rgb8(255, 0, 0)), "hidden 元素不绘制：{:?}", c.get(10, 10));
    let hidden = p
        .dom()
        .descendants(p.dom().document())
        .find(|&n| p.dom().attr(n, "style").is_some_and(|s| s.contains("visibility:hidden")))
        .unwrap();
    let hit = p.hit_test(10.0, 10.0, (0.0, 0.0)).unwrap();
    assert_ne!(hit.node, hidden, "visibility:hidden 的元素不能被命中");
}

#[test]
fn qa_overflow_hidden_clips_pixels_and_hit_test() {
    let html = "<style>body{margin:0}</style><div style='width:40px;height:20px;overflow:hidden'><div style='width:40px;height:40px;background:red'></div></div>";
    let p = page(html);
    let c = painted(&p, (0.0, 0.0));
    assert!(near(c.get(10, 10), Color::rgb8(255, 0, 0)), "裁剪区内绘制：{:?}", c.get(10, 10));
    assert!(near(c.get(10, 30), Color::WHITE), "裁剪区外不应绘制：{:?}", c.get(10, 30));
    assert!(p.hit_test(10.0, 30.0, (0.0, 0.0)).is_none(), "裁剪区外不命中");
}

#[test]
fn qa_overflow_scroll_paints_a_scrollbar_placeholder() {
    let html = "<style>body{margin:0}</style><div style='width:40px;height:20px;overflow:scroll'><div style='width:40px;height:60px;background:red'></div></div>";
    let c = painted(&page(html), (0.0, 0.0));
    let gray = c.get(35, 10);
    assert!(near(gray, Color::rgb8(222, 222, 222)), "滚动条占位：{gray:?}");
    assert!(near(c.get(10, 10), Color::rgb8(255, 0, 0)));
}

#[test]
fn qa_fixed_element_stays_put_after_scroll() {
    // 固定定位的初始包含块是视口：页面滚动后它仍应停在 (0,0)，绘制与命中都不随滚动移动。
    let html = "<style>body{margin:0}</style>\
        <div id='fixed' style='position:fixed;left:0;top:0;width:40px;height:20px;background:red;z-index:10'></div>\
        <div style='height:400px;background:blue'></div>";
    let p = page(html);
    let c0 = painted(&p, (0.0, 0.0));
    assert!(near(c0.get(10, 10), Color::rgb8(255, 0, 0)), "未滚动时固定盒在左上角：{:?}", c0.get(10, 10));
    let c1 = painted(&p, (0.0, 50.0));
    assert!(near(c1.get(10, 10), Color::rgb8(255, 0, 0)), "滚动 50px 后固定盒仍应在左上角：{:?}", c1.get(10, 10));
    let hit = p.hit_test(10.0, 10.0, (0.0, 50.0)).expect("固定盒应可命中");
    assert_eq!(p.dom().tag(hit.node), Some("div"));
    let expected = zl_geom::Rect::new(0.0, 0.0, 40.0, 20.0);
    assert!(
        (hit.rect.x - expected.x).abs() < 0.05
            && (hit.rect.y - expected.y).abs() < 0.05
            && (hit.rect.width - expected.width).abs() < 0.05
            && (hit.rect.height - expected.height).abs() < 0.05,
        "固定盒命中矩形不应是背景大盒子：{hit:?}"
    );
}

#[test]
fn qa_demo_columns_are_top_aligned_in_real_example() {
    let html = std::fs::read(example("demo.html")).unwrap();
    let p = Page::load(&html, Viewport { width: 800.0, height: 600.0 }, &BitmapFont);
    let dom = p.dom();
    let columns: Vec<_> = dom
        .descendants(dom.document())
        .filter(|&n| dom.has_class(n, "column"))
        .collect();
    assert_eq!(columns.len(), 2, "demo.html 应有两列");
    let rects: Vec<_> = columns
        .iter()
        .map(|&n| p.layout().fragments().into_iter().find(|f| f.node == Some(n)).unwrap().rect)
        .collect();
    assert!((rects[0].y - rects[1].y).abs() < 0.05, "两列顶对齐：{rects:?}");
}

#[test]
fn qa_clip_coordinates_follow_scroll() {
    // 裁剪盒在文档坐标里：滚动后视口里的裁剪窗口应随内容一起平移。
    // 追加足够高的内容，让 100px 视口确实能滚动 30px。
    let html = "<style>body{margin:0}</style><div style='height:30px'></div><div style='width:40px;height:20px;overflow:hidden'><div style='width:40px;height:40px;background:red'></div></div><div style='height:100px'></div>";
    let p = page(html);
    let c = painted(&p, (0.0, 30.0));
    assert!(near(c.get(10, 2), Color::rgb8(255, 0, 0)), "滚动后容器位于视口顶部：{:?}", c.get(10, 2));
    assert!(near(c.get(10, 25), Color::WHITE), "滚动后裁剪下边界随之平移：{:?}", c.get(10, 25));
}
