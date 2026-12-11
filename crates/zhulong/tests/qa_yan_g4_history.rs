//! QA 独立对抗向量：历史浮层（≤20 窗口、PgUp/PgDn、点击空白只关、Escape 不跳转）。
//! 自造 25 页历史与临时目录，不复用工程师样例。

#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::sync::Mutex;

use zl_platform::Key;
use zl_text::BitmapFont;
use zhulong::{BrowserShell, Location, ShellCommand};

static QA_ENV_LOCK: Mutex<()> = Mutex::new(());

/// 自造 N 个页面并依次导航，返回 shell 与页面路径列表。
fn qa_history(n: usize, tag: &str) -> (BrowserShell, Vec<PathBuf>) {
    let dir = std::env::temp_dir().join(format!("qa-yan-g4-hist-{}-{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("QA 创建临时目录");
    std::env::set_var("ZHULONG_DATA_DIR", &dir);
    let mut paths = Vec::with_capacity(n);
    for i in 0..n {
        let p = dir.join(format!("qa-{:02}.html", i));
        std::fs::write(&p, format!("<html><body><p>页{}</p></body></html>", i)).expect("写页面夹具");
        paths.push(p);
    }
    let mut shell = BrowserShell::open(&paths[0], 800, 600, &BitmapFont).expect("打开首页");
    for p in &paths[1..] {
        shell.navigate(p, &BitmapFont, true);
    }
    (shell, paths)
}

#[test]
fn 二十五条历史浮层只列最近二十条() {
    let _guard = QA_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut shell, paths) = qa_history(25, "twenty");
    assert_eq!(shell.history_entries().len(), 25, "历史栈上限 100，25 条都在");
    assert_eq!(shell.history_index(), 24);

    assert_eq!(shell.key(Key::History, &BitmapFont), ShellCommand::Repaint);
    // 反复按 Up 到选中第一条；浮层只显示最近 20 条，则应落到第 6 次访问（下标 5）。
    for _ in 0..30 {
        shell.key(Key::Up, &BitmapFont);
    }
    assert_eq!(shell.key(Key::Enter, &BitmapFont), ShellCommand::Repaint);
    assert_eq!(
        shell.location(),
        &Location::File(paths[5].clone()),
        "浮层窗口应是最近 20 条，第一条为下标 5"
    );
    assert_eq!(shell.history_entries().len(), 25, "直达不得 push 历史");
    assert_eq!(shell.history_index(), 24, "直达不得改当前索引");
}

#[test]
fn pgup与pgdn按五步移动选择并跳转() {
    let _guard = QA_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut shell, paths) = qa_history(12, "paging");
    shell.key(Key::History, &BitmapFont);
    // 当前选中下标 11（最近 12 条全在窗口内）；PgUp 减 5 → 6。
    assert_eq!(shell.key(Key::PageUp, &BitmapFont), ShellCommand::Repaint);
    assert_eq!(shell.key(Key::Enter, &BitmapFont), ShellCommand::Repaint);
    assert_eq!(shell.location(), &Location::File(paths[6].clone()));

    // 再开浮层，PgDown 加 5 但应在末尾夹取。
    shell.key(Key::History, &BitmapFont);
    for _ in 0..3 {
        shell.key(Key::PageDown, &BitmapFont);
    }
    assert_eq!(shell.key(Key::Enter, &BitmapFont), ShellCommand::Repaint);
    assert_eq!(shell.location(), &Location::File(paths[11].clone()), "PgDown 夹取到最后一条");
}

#[test]
fn 点击空白只关浮层不跳转() {
    let _guard = QA_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut shell, paths) = qa_history(5, "blank-click");
    shell.key(Key::History, &BitmapFont);
    let before = shell.location().clone();
    // 点击内容区右下角，远离浮层面板与任何行。
    assert!(shell.mouse_down(720.0, 560.0, &BitmapFont), "点空白应触发重绘以关浮层");
    assert_eq!(shell.location(), &before, "点空白只关浮层，不跳转");
    // 再开浮层点首行，验证点击直达仍工作（自造首行中心点）。
    shell.key(Key::History, &BitmapFont);
    assert!(shell.mouse_down(100.0, 74.0, &BitmapFont));
    assert_eq!(shell.location(), &Location::File(paths[0].clone()), "点条目应直达首项");
}

#[test]
fn escape关浮层不跳转且像素恢复() {
    let _guard = QA_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut shell, _paths) = qa_history(4, "escape");
    let base = shell.render_with_overlays(&BitmapFont).rgba8().to_vec();
    shell.key(Key::History, &BitmapFont);
    let opened = shell.render_with_overlays(&BitmapFont).rgba8().to_vec();
    assert_ne!(opened, base, "浮层打开应改变帧");

    let before = shell.location().clone();
    assert_eq!(shell.key(Key::Escape, &BitmapFont), ShellCommand::Repaint, "浮层 Esc 不退出");
    assert_eq!(shell.location(), &before, "Escape 不得跳转");
    let closed = shell.render_with_overlays(&BitmapFont).rgba8().to_vec();
    assert_eq!(closed, base, "Escape 关浮层后像素应回到无浮层基线");
}

#[test]
fn 单条历史提示且不跳转() {
    let _guard = QA_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("qa-yan-g4-hist-one-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("QA 创建目录");
    std::env::set_var("ZHULONG_DATA_DIR", &dir);
    let file = dir.join("qa-only.html");
    std::fs::write(&file, "<html><body>QA 唯一页</body></html>").expect("写页面");
    let mut shell = BrowserShell::open(&file, 800, 600, &BitmapFont).expect("打开");
    assert_eq!(shell.key(Key::History, &BitmapFont), ShellCommand::Repaint);
    assert_eq!(shell.status(), Some("没有更早的访问记录"));
    assert_eq!(shell.key(Key::Enter, &BitmapFont), ShellCommand::Repaint);
    assert_eq!(shell.location(), &Location::File(file), "单条历史不得跳转");
    // 再按 Ctrl+H 关闭浮层。
    assert_eq!(shell.key(Key::History, &BitmapFont), ShellCommand::Repaint);
}

#[test]
fn 后退后快照与索引正确() {
    let _guard = QA_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut shell, paths) = qa_history(6, "snapshot");
    shell.key(Key::Back, &BitmapFont);
    assert_eq!(shell.history_index(), 4);
    assert_eq!(shell.location(), &Location::File(paths[4].clone()));
    let entries = shell.history_entries();
    assert_eq!(entries.len(), 6);
    assert_eq!(entries[0], Location::File(paths[0].clone()));
    assert_eq!(entries[5], Location::File(paths[5].clone()));
    assert_eq!(shell.history_flags(), (true, true), "后退后前进与后退都应可用");
}
