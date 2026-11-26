//! 浏览器外壳：工具栏、历史栈、快捷键与可复用画布的测试。
//! `WRITE_BROWSER_SHOT=1` 时把首页外壳写到 `output/browser.png`，便于在对话里展示。

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

use zl_text::BitmapFont;
use zhulong::{default_home, resolve_link, BrowserShell, Resolved, ToolbarButton, TOOLBAR_HEIGHT};

const ROOT: &str = env!("CARGO_MANIFEST_DIR");

fn example(name: &str) -> PathBuf {
    Path::new(ROOT).join("../../examples").join(name)
}

fn close(a: zl_geom::Color, b: zl_geom::Color) -> bool {
    (a.r - b.r).abs() < 2.0 / 255.0 && (a.g - b.g).abs() < 2.0 / 255.0 && (a.b - b.b).abs() < 2.0 / 255.0
}

#[test]
fn shell_renders_toolbar_and_content_into_one_canvas() {
    // 截图要给人看，优先用系统字体；没有系统字体时回退点阵字体也不影响断言
    let choice = zhulong::resolve_text_engine(None).expect("字体总能解析");
    let engine: &dyn zl_text::TextEngine = choice.engine.as_ref();
    let shell = BrowserShell::open(&example("index.html"), 800, 600, engine).expect("打开首页");
    assert!(shell.title().starts_with("烛龙浏览器 — "), "{}", shell.title());
    assert_eq!(shell.page().viewport().height as u32, 600 - TOOLBAR_HEIGHT, "网页视口要扣掉工具栏");
    let canvas = shell.render(engine);
    assert_eq!((canvas.width(), canvas.height()), (800, 600));
    assert!(close(canvas.get(400, 2), zl_geom::Color::rgb8(242, 242, 242)), "工具栏底色");
    assert!(close(canvas.get(400, TOOLBAR_HEIGHT as usize - 1), zl_geom::Color::rgb8(170, 170, 170)), "分隔线");
    // 工具栏下面紧接着就是网页内容（首页页头是深蓝色，不是工具栏底色）
    let content_pixel = canvas.get(400, TOOLBAR_HEIGHT as usize + 2);
    assert!(!close(content_pixel, zl_geom::Color::rgb8(242, 242, 242)), "内容区从工具栏下方开始：{content_pixel:?}");
    // 按钮与地址栏
    let reload = ToolbarButton::Reload.rect();
    assert!(close(canvas.get(reload.x as usize + 3, 11), zl_geom::Color::rgb8(226, 226, 226)), "按钮底色：{:?}", canvas.get(reload.x as usize + 3, 11));
    assert!(close(canvas.get(400, 20), zl_geom::Color::WHITE));

    if std::env::var("WRITE_BROWSER_SHOT").as_deref() == Ok("1") {
        let out = Path::new(ROOT).join("../../output/browser.png");
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent).expect("创建 output 目录");
        }
        canvas.save_png(&out).expect("写出浏览器截图");
        eprintln!("已写出 {}", out.display());
    }
}

#[test]
fn history_navigation_and_shortcuts() {
    let engine = BitmapFont;
    let mut shell = BrowserShell::open(&example("index.html"), 700, 500, &engine).expect("打开首页");
    assert_eq!(shell.history_flags(), (false, false));
    shell.navigate(&example("demo.html"), &engine, true);
    assert_eq!(shell.path(), example("demo.html"));
    assert_eq!(shell.history_flags(), (true, false));
    shell.navigate(&example("hello.html"), &engine, true);
    shell.go_back(&engine);
    assert_eq!(shell.path(), example("demo.html"));
    shell.go_forward(&engine);
    assert_eq!(shell.path(), example("hello.html"));
    shell.reload(&engine);
    assert_eq!(shell.path(), example("hello.html"));
    shell.home(&engine);
    assert_eq!(shell.path(), default_home());
    assert_eq!(shell.history_flags(), (true, false));

    // 鼠标点工具栏按钮
    let r = ToolbarButton::Back.rect();
    assert!(shell.mouse_down(r.x + 4.0, r.y + 4.0, &engine), "点按钮要重绘");
    assert_eq!(shell.path(), example("hello.html"));
    let r = ToolbarButton::Home.rect();
    shell.mouse_down(r.x + 4.0, r.y + 4.0, &engine);
    assert_eq!(shell.path(), default_home());

    // 指针形状
    assert!(shell.is_hand_cursor(20.0, 20.0), "按钮上用手形");
    assert!(!shell.is_hand_cursor(20.0, 300.0));
    assert_eq!(shell.key(zl_platform::Key::Escape, &engine), zhulong::ShellCommand::Quit);
}

#[test]
fn resize_and_scroll_stay_within_content() {
    let engine = BitmapFont;
    let mut shell = BrowserShell::open(&example("cjk.html"), 400, 300, &engine).expect("打开 CJK 页");
    shell.resize(600, 400, &engine);
    assert_eq!(shell.page().viewport().width as u32, 600);
    assert_eq!(shell.page().viewport().height as u32, 400 - TOOLBAR_HEIGHT);
    shell.wheel(-10_000);
    let (_, y) = shell.scroll();
    let (_, max_y) = shell.page().clamp_scroll((0.0, f32::INFINITY));
    assert!((y - max_y).abs() < 0.01, "滚轮滚动被 clamp 约束：{y} vs {max_y}");
    shell.key(zl_platform::Key::Home, &engine);
    assert_eq!(shell.scroll().1, 0.0);
}

#[test]
fn link_resolution_is_local_only() {
    let current = example("index.html");
    match resolve_link(&current, "demo.html") {
        Resolved::Local(path) => assert_eq!(path, example("demo.html")),
        Resolved::Remote => panic!("本地链接不应被当成远程"),
    }
    assert!(matches!(resolve_link(&current, "https://example.com/"), Resolved::Remote));
}
