//! 第四组自测：查找态键位、Escape 双语义、Ctrl+D 编辑态不插字符、浮层互斥与只读快照。

#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::sync::Mutex;

use zl_engine::{Page, Viewport};
use zl_platform::{CharDecoder, Key};
use zl_text::BitmapFont;
use zhulong::{address_bar_rect, BrowserShell, Location, ShellCommand};

static ENV_LOCK: Mutex<()> = Mutex::new(());

fn fixture() -> BrowserShell {
    let html = "<html><body><p>烛龙甲</p><p>烛龙乙</p><p>普通文本</p></body></html>";
    let page = Page::load(html.as_bytes(), Viewport { width: 800.0, height: 552.0 }, &BitmapFont);
    BrowserShell::from_page(
        page,
        &Location::File(PathBuf::from("fixture.html")),
        800,
        600,
        None,
    )
}

#[test]
fn ctrl_f进入查找态_中文退格与escape只关上下文() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let mut shell = fixture();
    assert!(shell.find_state().is_none());
    assert_eq!(shell.key(Key::Find, &BitmapFont), ShellCommand::Repaint);
    let state = shell.find_state().expect("应进入查找态");
    assert_eq!(state.query, "");
    assert_eq!(state.total, 0);
    assert_eq!(shell.status(), Some("请输入查找内容"));

    for ch in "烛龙".chars() {
        assert_eq!(shell.key(Key::Char(ch), &BitmapFont), ShellCommand::Repaint);
    }
    let state = shell.find_state().expect("仍在查找态");
    assert_eq!(state.query, "烛龙");
    assert_eq!(state.total, 2, "两处文本片段各命中一次");
    assert!(shell.status().is_some_and(|s| s.contains("第 1/2 项")));
    assert!(!shell.is_editing(), "查找框不是地址栏编辑态");

    assert_eq!(shell.key(Key::Backspace, &BitmapFont), ShellCommand::Repaint);
    assert_eq!(shell.find_state().expect("仍在查找态").query, "烛", "中文退格整字符");
    assert_eq!(shell.key(Key::Escape, &BitmapFont), ShellCommand::Repaint, "查找态 Esc 不退出");
    assert!(shell.find_state().is_none());
    assert!(!shell.is_editing());
}

#[test]
fn enter循环_超长不重算_页面态escape仍退出() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let mut shell = fixture();
    shell.key(Key::Find, &BitmapFont);
    for ch in "烛龙".chars() {
        shell.key(Key::Char(ch), &BitmapFont);
    }
    assert_eq!(shell.key(Key::Enter, &BitmapFont), ShellCommand::Repaint);
    assert_eq!(shell.find_state().expect("仍在查找").current, 1);
    assert_eq!(shell.status(), Some("第 2/2 项"));
    shell.key(Key::Enter, &BitmapFont);
    assert_eq!(shell.find_state().expect("仍在查找").current, 0, "末尾回绕");

    // 查找态 Ctrl+F = 下一个 + 保留查询串。
    assert_eq!(shell.key(Key::Find, &BitmapFont), ShellCommand::Repaint);
    assert!(shell.find_state().is_some());
    assert_eq!(shell.find_state().unwrap().query, "烛龙");
    assert_eq!(shell.find_state().unwrap().current, 1);

    for _ in 0..257 {
        shell.key(Key::Char('a'), &BitmapFont);
    }
    assert!(shell.status().is_some_and(|s| s.contains("查找内容过长")));
    assert!(shell.find_state().is_some(), "超长不退出查找态、不崩溃");
    // 逐字符注入时中间串本就无命中；“超长保留原命中集”由 qa_g4_find 直接构造状态验证。

    shell.key(Key::Escape, &BitmapFont);
    assert_eq!(shell.key(Key::Escape, &BitmapFont), ShellCommand::Quit, "页面态 Esc 冻结为退出");
}

#[test]
fn ctrl_d编辑态不插d_且收藏可来回切换() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let dir = std::env::temp_dir().join(format!("zhulong-g4-ctrl-d-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("创建临时数据目录");
    std::env::set_var("ZHULONG_DATA_DIR", &dir);

    let mut decoder = CharDecoder::new();
    assert_eq!(decoder.push(0x0004), None, "Ctrl+D 的 U+0004 被解码器丢弃");
    assert_eq!(decoder.push(b'd' as u16), Some('d'), "普通 d 仍可输入");

    let mut shell = fixture();
    assert_eq!(shell.key(Key::FocusAddress, &BitmapFont), ShellCommand::Repaint);
    assert_eq!(shell.editing_text(), Some(""));
    assert_eq!(shell.key(Key::Bookmark, &BitmapFont), ShellCommand::Repaint);
    assert!(shell.is_editing(), "收藏不改变地址栏焦点");
    assert_eq!(shell.editing_text(), Some(""), "编辑态按 Ctrl+D 绝不插入 d");
    assert_eq!(shell.bookmarks().len(), 1);
    assert_eq!(shell.bookmarks()[0].display, "fixture.html");
    assert!(shell.status().is_some_and(|s| s.contains("已收藏：fixture.html")));
    assert!(dir.join("bookmarks.json").is_file(), "收藏应真实落盘");

    shell.key(Key::Bookmark, &BitmapFont);
    assert!(shell.bookmarks().is_empty(), "再按一次取消收藏");
    assert_eq!(shell.status(), Some("已取消收藏"));
    assert_eq!(shell.editing_text(), Some(""));
}

#[test]
fn 浮层互斥_r1与r2() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let mut first = fixture();
    first.key(Key::History, &BitmapFont);
    assert_eq!(first.key(Key::Find, &BitmapFont), ShellCommand::Repaint);
    assert!(first.find_state().is_some(), "R1：Ctrl+F 应关掉浮层并进入查找态");

    let mut reference = fixture();
    reference.key(Key::Find, &BitmapFont);
    let a = first.render_with_overlays(&BitmapFont).rgba8();
    let b = reference.render_with_overlays(&BitmapFont).rgba8();
    assert_eq!(a, b, "R1 后不应残留任何浮层像素");

    let mut second = fixture();
    second.key(Key::Find, &BitmapFont);
    assert_eq!(second.key(Key::History, &BitmapFont), ShellCommand::Repaint);
    assert!(second.find_state().is_none(), "R2：Ctrl+H 应关查找清高亮");
    second.key(Key::Char('烛'), &BitmapFont);
    assert_eq!(second.status(), Some("没有更早的访问记录"), "浮层吞掉文本键，不重开查找");

    let mut reference2 = fixture();
    reference2.key(Key::History, &BitmapFont);
    let a = second.render_with_overlays(&BitmapFont).rgba8();
    let b = reference2.render_with_overlays(&BitmapFont).rgba8();
    assert_eq!(a, b, "R2 后不应残留高亮或查找框像素");
}

#[test]
fn ctrl_l关两个浮层_只读快照可用() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let mut shell = fixture();
    shell.key(Key::Find, &BitmapFont);
    shell.key(Key::FocusAddress, &BitmapFont);
    assert!(shell.find_state().is_none(), "R3：Ctrl+L 关查找");
    assert!(shell.is_editing());
    shell.key(Key::Escape, &BitmapFont);
    shell.key(Key::History, &BitmapFont);
    shell.key(Key::FocusAddress, &BitmapFont);
    assert!(shell.is_editing());

    // 历史只读快照与索引。
    // 点地址栏也触发 R3。
    shell.key(Key::Escape, &BitmapFont);
    shell.key(Key::Find, &BitmapFont);
    let bar = address_bar_rect(800);
    assert!(shell.mouse_down(bar.x + bar.width / 2.0, bar.y + bar.height / 2.0, &BitmapFont));
    assert!(shell.is_editing());
    assert!(shell.find_state().is_none(), "R3：点击地址栏应关查找");
    shell.key(Key::Escape, &BitmapFont);
    shell.key(Key::History, &BitmapFont);
    assert!(shell.mouse_down(bar.x + bar.width / 2.0, bar.y + bar.height / 2.0, &BitmapFont));
    assert!(shell.is_editing());
    shell.key(Key::Escape, &BitmapFont);

    let entries = shell.history_entries();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0], Location::File(PathBuf::from("fixture.html")));
    assert_eq!(shell.history_index(), 0);
    assert!(shell.bookmarks().is_empty());
}
