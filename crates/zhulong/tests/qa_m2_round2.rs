//! Round 2 攻击性验收（绘制/命中/外壳）：针对 `5f55ebf` 的 S5/S10 等修复追加新场景。
#![forbid(unsafe_code)]

use std::path::Path;

use zl_engine::{Page, Viewport};
use zl_geom::Color;
use zl_paint::Canvas;
use zl_platform::Key;
use zl_text::BitmapFont;
use zhulong::{BrowserShell, ToolbarButton, TOOLBAR_HEIGHT};

const ROOT: &str = env!("CARGO_MANIFEST_DIR");

fn near(a: Color, b: Color) -> bool {
    (a.r - b.r).abs() < 2.0 / 255.0 && (a.g - b.g).abs() < 2.0 / 255.0 && (a.b - b.b).abs() < 2.0 / 255.0
}

fn same_rect(a: zl_geom::Rect, b: zl_geom::Rect) -> bool {
    (a.x - b.x).abs() < 0.05 && (a.y - b.y).abs() < 0.05 && (a.width - b.width).abs() < 0.05 && (a.height - b.height).abs() < 0.05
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

// ---------------------------------------------------------- fixed（S5）

#[test]
fn r2_fixed_child_and_relative_descendant_stay_after_scroll() {
    let html = "<style>body{margin:0}</style>\
        <div style='position:fixed;left:0;top:0;width:40px;height:30px;background:red;z-index:10'>\
          <div style='position:relative;left:10px;top:5px;width:20px;height:20px;background:blue'></div>\
        </div>\
        <div style='height:400px;background:#eee'></div>";
    let p = page(html);
    let c0 = painted(&p, (0.0, 0.0));
    assert!(near(c0.get(15, 10), Color::rgb8(0, 0, 255)), "fixed 内的 relative 子盒：{:?}", c0.get(15, 10));
    let c1 = painted(&p, (0.0, 50.0));
    assert!(near(c1.get(15, 10), Color::rgb8(0, 0, 255)), "滚动后 fixed 子树不漂移：{:?}", c1.get(15, 10));
    let hit = p.hit_test(15.0, 10.0, (0.0, 50.0)).unwrap();
    assert!(same_rect(hit.rect, zl_geom::Rect::new(10.0, 5.0, 20.0, 20.0)), "命中与画面一致：{hit:?}");
}

#[test]
fn r2_fixed_inside_overflow_hidden_paint_hit_consistent() {
    let html = "<style>body{margin:0}</style><div style='width:40px;height:20px;overflow:hidden'><div style='position:fixed;left:0;top:0;width:60px;height:60px;background:red;z-index:5'></div></div><div style='height:300px'></div>";
    let p = page(html);
    for scroll in [(0.0, 0.0), (0.0, 30.0)] {
        let c = painted(&p, scroll);
        let painted_red = near(c.get(10, 10), Color::rgb8(255, 0, 0));
        let hit = p.hit_test(10.0, 10.0, scroll).map(|h| p.dom().tag(h.node));
        assert_eq!(painted_red, hit.is_some(), "scroll={scroll:?} 绘制与命中应一致：色={painted_red} 命中={hit:?}");
    }
}

#[test]
fn r2_fixed_position_after_shell_resize() {
    let engine = BitmapFont;
    let mut shell = BrowserShell::open(Path::new(ROOT).join("../../examples/index.html").as_path(), 800, 600, &engine).unwrap();
    shell.resize(600, 500, &engine);
    assert_eq!(shell.page().viewport().height as u32, 500 - TOOLBAR_HEIGHT);
    let c = shell.render(&engine);
    assert_eq!((c.width(), c.height()), (600, 500));
    for _ in 0..5 {
        shell.resize(700, 520, &engine);
        shell.resize(500, 460, &engine);
    }
    let c = shell.render(&engine);
    assert_eq!((c.width(), c.height()), (500, 460), "连续 resize 后画布尺寸正确");
}

// ---------------------------------------------------------- z-index / hit（S10）

#[test]
fn r2_zindex_negative_paints_behind_flow() {
    let html = "<style>body{margin:0}</style>\
        <div style='width:60px;height:60px;background:blue'></div>\
        <div style='position:absolute;left:0;top:0;width:40px;height:40px;background:red;z-index:-1'></div>";
    let p = page(html);
    let c = painted(&p, (0.0, 0.0));
    assert!(near(c.get(10, 10), Color::rgb8(0, 0, 255)), "负 z 应在普通流之后：{:?}", c.get(10, 10));
}

#[test]
fn r2_zindex_equal_uses_tree_order_and_hit_agrees() {
    let html = "<style>body{margin:0}</style>\
        <div id='a' style='position:absolute;left:0;top:0;width:40px;height:40px;background:red;z-index:5'></div>\
        <div id='b' style='position:absolute;left:10px;top:10px;width:40px;height:40px;background:blue;z-index:5'></div>";
    let p = page(html);
    let b = p.dom().descendants(p.dom().document()).find(|&n| p.dom().attr(n, "id") == Some("b")).unwrap();
    let c = painted(&p, (0.0, 0.0));
    assert!(near(c.get(20, 20), Color::rgb8(0, 0, 255)), "同层按树序：{:?}", c.get(20, 20));
    let hit = p.hit_test(20.0, 20.0, (0.0, 0.0)).unwrap();
    assert_eq!(hit.node, b, "命中也应按树序取后者：{hit:?}");
}

#[test]
fn r2_zindex_nested_parent_beats_child_of_lower_parent() {
    let html = "<style>body{margin:0}</style>\
        <div style='position:relative;left:0;top:0;width:60px;height:60px;z-index:1'>\
          <div style='position:absolute;left:0;top:0;width:60px;height:60px;background:red;z-index:99'></div>\
        </div>\
        <div style='position:absolute;left:10px;top:10px;width:40px;height:40px;background:blue;z-index:2'></div>";
    let p = page(html);
    let c = painted(&p, (0.0, 0.0));
    assert!(near(c.get(20, 20), Color::rgb8(0, 0, 255)), "父层 z=1 < 2，子 z=99 不能越级：{:?}", c.get(20, 20));
    let hit = p.hit_test(20.0, 20.0, (0.0, 0.0)).unwrap();
    assert_eq!(p.dom().tag(hit.node), Some("div"));
}

#[test]
fn r2_hit_matches_pixels_after_scroll_for_layered_page() {
    let html = "<style>body{margin:0}</style>\
        <div style='height:60px;background:blue'></div>\
        <div style='position:relative;left:0;top:0;width:50px;height:30px;background:red;z-index:3'>\
          <div style='position:absolute;left:10px;top:5px;width:20px;height:20px;background:green'></div>\
        </div>\
        <div style='height:400px'></div>";
    let p = page(html);
    for scroll in [(0.0, 0.0), (0.0, 20.0), (0.0, 50.0)] {
        let c = painted(&p, scroll);
        for (x, y) in [(15, 10), (40, 20), (100, 10)] {
            let px = c.get(x, y);
            let hit = p.hit_test(x as f32, y as f32, scroll);
            assert!(hit.is_some() == !near(px, Color::WHITE), "scroll={scroll:?} ({x},{y}) 色={px:?} 命中={hit:?}");
        }
    }
}

// ---------------------------------------------------------- clip / 外壳

#[test]
fn r2_overflow_with_relative_and_absolute_children() {
    let html = "<style>body{margin:0}</style>\
        <div style='width:40px;height:20px;overflow:hidden'>\
          <div style='position:relative;left:60px;top:0;width:20px;height:20px;background:red'></div>\
        </div>";
    let p = page(html);
    let c = painted(&p, (0.0, 0.0));
    assert!(near(c.get(70, 10), Color::WHITE), "移到裁剪区外的子元素不绘制：{:?}", c.get(70, 10));
    assert!(p.hit_test(70.0, 10.0, (0.0, 0.0)).is_none(), "裁剪区外不命中");
}

#[test]
fn r2_clip_and_scrollbar_interaction_survive_resize() {
    let engine = BitmapFont;
    let mut shell = BrowserShell::open(Path::new(ROOT).join("../../examples/m2-overflow.html").as_path(), 400, 300, &engine).unwrap();
    for size in [(400, 300), (600, 400), (320, 260)] {
        shell.resize(size.0, size.1, &engine);
        let c = shell.render(&engine);
        assert_eq!((c.width(), c.height()), (size.0 as usize, size.1 as usize));
        shell.wheel(-1000);
        let (_, y) = shell.scroll();
        let (_, max_y) = shell.page().clamp_scroll((0.0, f32::INFINITY));
        assert!(y <= max_y + 0.01, "滚动不能越界：{y} vs {max_y}");
    }
}

#[test]
fn r2_shell_shortcut_after_history_navigation() {
    let engine = BitmapFont;
    let root = Path::new(ROOT).join("../../examples");
    let mut shell = BrowserShell::open(root.join("index.html").as_path(), 700, 500, &engine).unwrap();
    shell.navigate(root.join("demo.html").as_path(), &engine, true);
    assert_eq!(shell.key(Key::Back, &engine), zhulong::ShellCommand::Repaint);
    assert_eq!(shell.path(), root.join("index.html"));
    assert_eq!(shell.key(Key::Forward, &engine), zhulong::ShellCommand::Repaint);
    assert_eq!(shell.path(), root.join("demo.html"));
    let r = ToolbarButton::Home.rect();
    shell.mouse_down(r.x + 4.0, r.y + 4.0, &engine);
    assert!(shell.path().ends_with("index.html"));
    assert_eq!(shell.key(Key::Escape, &engine), zhulong::ShellCommand::Quit);
}
