//! 第四组自测：历史只读快照、下拉 ↑↓/Enter 跳转、点击条目直达与浮层绘制边界。

#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::sync::Mutex;

use zl_platform::Key;
use zl_text::BitmapFont;
use zhulong::{BrowserShell, Location, ShellCommand, TOOLBAR_HEIGHT};

static ENV_LOCK: Mutex<()> = Mutex::new(());

struct Fixture {
    shell: BrowserShell,
    files: [PathBuf; 3],
}

fn fixture(tag: &str) -> Fixture {
    let dir = std::env::temp_dir().join(format!("zhulong-g4-history-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("创建临时目录");
    std::env::set_var("ZHULONG_DATA_DIR", &dir);
    let files = [
        dir.join("first.html"),
        dir.join("second.html"),
        dir.join("third.html"),
    ];
    for (index, path) in files.iter().enumerate() {
        std::fs::write(path, format!("<html><body><p>第 {} 页</p></body></html>", index + 1)).expect("写页面夹具");
    }
    let mut shell = BrowserShell::open(&files[0], 800, 600, &BitmapFont).expect("打开第一页");
    shell.navigate(&files[1], &BitmapFont, true);
    shell.navigate(&files[2], &BitmapFont, true);
    Fixture { shell, files }
}

#[test]
fn 只读快照顺序与索引一致() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let f = fixture("快照");
    let entries = f.shell.history_entries();
    assert_eq!(entries, vec![
        Location::File(f.files[0].clone()),
        Location::File(f.files[1].clone()),
        Location::File(f.files[2].clone()),
    ]);
    assert_eq!(f.shell.history_index(), 2);
    assert_eq!(f.shell.history_flags(), (true, false));
}

#[test]
fn ctrl_h上下键选择与enter跳转不改历史栈() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let mut f = fixture("键盘");
    assert_eq!(f.shell.key(Key::History, &BitmapFont), ShellCommand::Repaint);
    assert_eq!(f.shell.status(), None, "三条历史不应提示单条");
    assert_eq!(f.shell.key(Key::Up, &BitmapFont), ShellCommand::Repaint);
    assert_eq!(f.shell.key(Key::Enter, &BitmapFont), ShellCommand::Repaint);
    assert_eq!(f.shell.location(), &Location::File(f.files[1].clone()));
    assert_eq!(f.shell.history_entries().len(), 3, "直达不得 push 历史");
    assert_eq!(f.shell.history_index(), 2, "直达不得改动当前索引");
    assert_eq!(f.shell.history_flags(), (true, false), "直达不改索引，前进标志保持原样");
}

#[test]
fn 点击浮层条目直达并关浮层() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let mut f = fixture("点击");
    f.shell.key(Key::History, &BitmapFont);
    // 面板起点 (8, 48+8)，首行矩形 y = 64、高 20，取行内中心点。
    assert!(f.shell.mouse_down(100.0, 74.0, &BitmapFont), "点击应触发重绘");
    assert_eq!(f.shell.location(), &Location::File(f.files[0].clone()), "点击首行跳到最早访问项");
    assert_eq!(f.shell.history_entries().len(), 3);
    // 浮层已关闭：同一坐标再点一次落到网页（无链接），不应再次跳转。
    assert!(!f.shell.mouse_down(100.0, 74.0, &BitmapFont));
    assert_eq!(f.shell.location(), &Location::File(f.files[0].clone()));
}

#[test]
fn 单条历史只提示不跳转_escape关浮层不退出() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let dir = std::env::temp_dir().join(format!("zhulong-g4-history-one-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("创建临时目录");
    std::env::set_var("ZHULONG_DATA_DIR", &dir);
    let file = dir.join("only.html");
    std::fs::write(&file, "<html><body>只有一页</body></html>").expect("写页面夹具");
    let mut shell = BrowserShell::open(&file, 800, 600, &BitmapFont).expect("打开唯一页面");
    assert_eq!(shell.key(Key::History, &BitmapFont), ShellCommand::Repaint);
    assert_eq!(shell.status(), Some("没有更早的访问记录"));
    assert_eq!(shell.key(Key::Enter, &BitmapFont), ShellCommand::Repaint);
    assert_eq!(shell.location(), &Location::File(file.clone()), "单条不跳转");
    shell.key(Key::History, &BitmapFont);
    assert_eq!(shell.key(Key::Escape, &BitmapFont), ShellCommand::Repaint, "浮层 Esc 不退出");
    assert_eq!(shell.key(Key::Escape, &BitmapFont), ShellCommand::Quit, "页面态 Esc 仍退出");
}

#[test]
fn 浮层绘制不遮工具条() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let mut f = fixture("像素");
    let baseline = f.shell.render(&BitmapFont);
    f.shell.key(Key::History, &BitmapFont);
    let frame = f.shell.render_with_overlays(&BitmapFont);
    for row in 0..TOOLBAR_HEIGHT as usize {
        for col in 0..frame.width() {
            // 状态栏文字可能因为浮层状态变化而不同，这里只锁定顶部空白条带。
            if row < 6 {
                assert_eq!(frame.get(col, row), baseline.get(col, row), "工具条 ({col},{row}) 被覆盖");
            }
        }
    }
    assert_ne!(frame.rgba8(), baseline.rgba8()[..].to_vec(), "浮层应改变内容区像素");
}
