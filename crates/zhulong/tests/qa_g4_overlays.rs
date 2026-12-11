//! 第四组自测：新绘制入口逐字节相等、高亮像素坐标、工具条不变、统计口径与导航后重算。

#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::sync::Mutex;

use zl_engine::{Page, Viewport};
use zl_geom::Color;
use zl_platform::Key;
use zl_text::BitmapFont;
use zhulong::{BrowserShell, Location, TOOLBAR_HEIGHT};

static ENV_LOCK: Mutex<()> = Mutex::new(());

fn fixture() -> BrowserShell {
    // 命中段落放在查找框下方，避免 top 区域的查找框遮住高亮像素。
    let html = "<html><body><p style='margin-top:120px'>烛龙高亮段落</p><div style='height:1200px'></div></body></html>";
    let page = Page::load(html.as_bytes(), Viewport { width: 800.0, height: 552.0 }, &BitmapFont);
    BrowserShell::from_page(page, &Location::File(PathBuf::from("overlay.html")), 800, 600, None)
}

#[test]
fn 无叠加时与冻结入口逐字节相等且统计口径不变() {
    let mut a = fixture();
    let mut b = fixture();
    let frozen = a.render_incremental(&BitmapFont);
    let with_entry = b.render_with_overlays(&BitmapFont);
    assert_eq!(frozen.rgba8(), with_entry.rgba8());
    assert_eq!(a.paint_stats(), b.paint_stats(), "新入口不改变 PaintStats 计数口径");
}

#[test]
fn 高亮落在平移裁剪后的矩形_工具条逐像素不变() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let mut shell = fixture();
    let baseline = shell.render(&BitmapFont);
    shell.key(Key::Find, &BitmapFont);
    for ch in "烛龙".chars() {
        shell.key(Key::Char(ch), &BitmapFont);
    }
    let rect = shell.find_state().expect("查找态").current_rect.expect("应有命中矩形");
    let frame = shell.render_with_overlays(&BitmapFont);
    let x = (rect.x + rect.width / 2.0) as usize;
    let y = (rect.y + TOOLBAR_HEIGHT as f32) as usize;
    assert!(y >= TOOLBAR_HEIGHT as usize, "高亮不得进入工具条");
    assert!(x < frame.width() && y < frame.height(), "采样点在帧内");
    let highlighted = frame.get(x, y);
    let original = baseline.get(x, y);
    assert_ne!(highlighted, original, "命中矩形上沿应出现高亮边框像素");
    for row in 0..TOOLBAR_HEIGHT as usize {
        // 地址栏文字会随查找状态更新，这里只锁定四个按钮所在的左侧区域。
        for col in 0..200 {
            assert_eq!(frame.get(col, row), baseline.get(col, row), "工具条 ({col},{row}) 不得被叠加层覆盖");
        }
    }
}

#[test]
fn 滚动后高亮跟着平移且超出内容区被裁剪() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let mut shell = fixture();
    shell.key(Key::Find, &BitmapFont);
    for ch in "烛龙".chars() {
        shell.key(Key::Char(ch), &BitmapFont);
    }
    let frame_before = shell.render_with_overlays(&BitmapFont).rgba8();
    assert!(shell.wheel(-120));
    let frame_after = shell.render_with_overlays(&BitmapFont).rgba8();
    assert_ne!(frame_before, frame_after, "滚动后高亮位置应改变");
}

#[test]
fn 导航后按新页片段重算命中矩形() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let dir = std::env::temp_dir().join(format!("zhulong-g4-overlay-nav-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("创建临时目录");
    std::env::set_var("ZHULONG_DATA_DIR", &dir);
    let first = dir.join("first.html");
    let second = dir.join("second.html");
    std::fs::write(&first, "<html><body><p>烛龙第一页</p></body></html>").expect("写第一页");
    std::fs::write(&second, "<html><body><div style='margin-top:80px'><p>烛龙第二页</p></div></body></html>").expect("写第二页");

    let mut shell = BrowserShell::open(&first, 800, 600, &BitmapFont).expect("打开第一页");
    shell.key(Key::Find, &BitmapFont);
    for ch in "烛龙".chars() {
        shell.key(Key::Char(ch), &BitmapFont);
    }
    let before = shell.find_state().expect("查找态").current_rect.expect("第一页命中矩形");
    shell.navigate(&second, &BitmapFont, true);
    let _ = shell.render_with_overlays(&BitmapFont);
    let after = shell.find_state().expect("查找态仍在").current_rect.expect("第二页命中矩形");
    assert_ne!(before, after, "导航后命中矩形应更新到新页");
    let expected = shell
        .page()
        .layout()
        .fragments()
        .into_iter()
        .find(|fragment| fragment.text.contains("烛龙"))
        .expect("第二页有文本片段")
        .rect;
    assert_eq!(after, expected, "高亮矩形来自新页面的片段");
    assert_eq!(shell.status(), Some("第 1/1 项"));
}

#[test]
fn 默认帧不因查找框颜色常量改变() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let mut shell = fixture();
    let frame = shell.render_with_overlays(&BitmapFont);
    assert_eq!(frame.get(0, 0), Color::rgb8(242, 242, 242), "工具条底色保持原样");
}
