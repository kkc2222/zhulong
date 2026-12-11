//! QA 独立对抗向量：查找态交互状态机与 Ctrl+D 编辑态防漏。
//! 自造 HTML / 临时目录，不复用工程师样例。

#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::sync::Mutex;

use zl_engine::{Page, Viewport};
use zl_platform::{CharDecoder, Key};
use zl_text::BitmapFont;
use zhulong::{BrowserShell, Location, ShellCommand};

static QA_ENV_LOCK: Mutex<()> = Mutex::new(());

fn qa_shell() -> BrowserShell {
    let html = "<html><body><p>甲萤火</p><p>乙萤火</p><p>丙萤火</p><p>无关文本</p></body></html>";
    let page = Page::load(html.as_bytes(), Viewport { width: 760.0, height: 552.0 }, &BitmapFont);
    BrowserShell::from_page(
        page,
        &Location::File(PathBuf::from("qa-yan-find.html")),
        760,
        600,
        None,
    )
}

fn qa_data_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("qa-yan-g4-{}-{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("QA 创建临时数据目录");
    std::env::set_var("ZHULONG_DATA_DIR", &dir);
    dir
}

#[test]
fn 编辑态CtrlF清editor进入查找态_U5() {
    let _guard = QA_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut shell = qa_shell();
    assert_eq!(shell.key(Key::FocusAddress, &BitmapFont), ShellCommand::Repaint);
    assert!(shell.is_editing());
    for ch in "dirty".chars() {
        shell.key(Key::Char(ch), &BitmapFont);
    }
    assert_eq!(shell.editing_text(), Some("dirty"), "前置条件：地址栏处于编辑态且有内容");

    // U5：编辑态按 Ctrl+F 是全局键，不应被 editor 吞掉。
    assert_eq!(shell.key(Key::Find, &BitmapFont), ShellCommand::Repaint);
    assert!(!shell.is_editing(), "Ctrl+F 应清掉地址栏编辑态");
    let state = shell.find_state().expect("应进入查找态");
    assert_eq!(state.query, "", "首次进入查找态，查询串为空，不继承地址栏文本");
    assert_eq!(state.total, 0);
    assert_eq!(shell.status(), Some("请输入查找内容"));
}

#[test]
fn 查询变更重置当前项而插入符移动不重算() {
    let _guard = QA_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut shell = qa_shell();
    shell.key(Key::Find, &BitmapFont);
    for ch in "萤火".chars() {
        shell.key(Key::Char(ch), &BitmapFont);
    }
    assert_eq!(shell.find_state().unwrap().total, 3, "自造夹具应有三处命中");
    assert_eq!(shell.key(Key::Enter, &BitmapFont), ShellCommand::Repaint);
    assert_eq!(shell.find_state().unwrap().current, 1);

    // 退格删掉一个字后仍是三处命中，current 应回到 0。
    assert_eq!(shell.key(Key::Backspace, &BitmapFont), ShellCommand::Repaint);
    assert_eq!(shell.find_state().unwrap().query, "萤");
    assert_eq!(shell.find_state().unwrap().total, 3);
    assert_eq!(shell.find_state().unwrap().current, 0, "查询变更必须重置 current=0");

    // 再次 Enter 移到第 2 项，然后 Left/Right/Home/End 只动插入符，不得重算。
    shell.key(Key::Enter, &BitmapFont);
    assert_eq!(shell.find_state().unwrap().current, 1);
    let total_before = shell.find_state().unwrap().total;
    for key in [Key::Left, Key::Right, Key::Home, Key::End] {
        assert_eq!(shell.key(key, &BitmapFont), ShellCommand::Repaint);
        assert_eq!(shell.find_state().unwrap().current, 1, "插入符移动不应重置当前项");
        assert_eq!(shell.find_state().unwrap().total, total_before);
    }
    assert_eq!(shell.find_state().unwrap().query, "萤", "插入符移动不得改动查询串");
}

#[test]
fn 中文退格在串中间只删一个整字符() {
    let _guard = QA_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut shell = qa_shell();
    shell.key(Key::Find, &BitmapFont);
    for ch in "萤火虫".chars() {
        shell.key(Key::Char(ch), &BitmapFont);
    }
    assert_eq!(shell.find_state().unwrap().query, "萤火虫");
    // 插入符回到「火」和「虫」之间，退格应删掉「火」而不是留下半个码元。
    shell.key(Key::Left, &BitmapFont);
    shell.key(Key::Backspace, &BitmapFont);
    assert_eq!(shell.find_state().unwrap().query, "萤虫", "中文退格必须按整字符删除");
    // Delete 删除插入符后的「虫」。
    shell.key(Key::Delete, &BitmapFont);
    assert_eq!(shell.find_state().unwrap().query, "萤");
}

#[test]
fn 查找态吞掉滚动键且Escape双语义冻结() {
    let _guard = QA_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut shell = qa_shell();
    shell.key(Key::Find, &BitmapFont);
    for ch in "萤火".chars() {
        shell.key(Key::Char(ch), &BitmapFont);
    }
    let frame_before = shell.render_with_overlays(&BitmapFont).rgba8().to_vec();
    for key in [Key::Up, Key::Down, Key::PageUp, Key::PageDown] {
        assert_eq!(shell.key(key, &BitmapFont), ShellCommand::None, "查找态必须吞滚动键");
    }
    let frame_after = shell.render_with_overlays(&BitmapFont).rgba8().to_vec();
    assert_eq!(frame_before, frame_after, "吞掉的滚动键不得改动页面/高亮");

    // 查找态 Escape 只关查找，不退出。
    assert_eq!(shell.key(Key::Escape, &BitmapFont), ShellCommand::Repaint);
    assert!(shell.find_state().is_none());
    // 页面态 Escape 仍是 Quit（既有行为冻结）。
    assert_eq!(shell.key(Key::Escape, &BitmapFont), ShellCommand::Quit);
}

#[test]
fn 无命中与空串给出精确中文提示() {
    let _guard = QA_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut shell = qa_shell();
    shell.key(Key::Find, &BitmapFont);
    assert_eq!(shell.status(), Some("请输入查找内容"));
    for ch in "绝对找不到".chars() {
        shell.key(Key::Char(ch), &BitmapFont);
    }
    assert_eq!(shell.status(), Some("未找到「绝对找不到」"), "无命中提示必须含查询串");
    assert_eq!(shell.find_state().unwrap().total, 0);
    // 全部删掉回到空串提示。
    for _ in 0.."绝对找不到".chars().count() {
        shell.key(Key::Backspace, &BitmapFont);
    }
    assert_eq!(shell.find_state().unwrap().query, "");
    assert_eq!(shell.status(), Some("请输入查找内容"));
}

#[test]
fn ctrl_d在查找态不污染查询串且收藏增项() {
    let _guard = QA_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = qa_data_dir("find-ctrl-d");
    let mut shell = qa_shell();
    shell.key(Key::Find, &BitmapFont);
    for ch in "萤火".chars() {
        shell.key(Key::Char(ch), &BitmapFont);
    }
    let before = shell.find_state().unwrap();
    assert_eq!(before.query, "萤火");

    assert_eq!(shell.key(Key::Bookmark, &BitmapFont), ShellCommand::Repaint);
    let after = shell.find_state().expect("收藏不应关闭查找态");
    assert_eq!(after.query, "萤火", "Ctrl+D 不得在查询串插入 'd'");
    assert_eq!(after.total, before.total);
    assert_eq!(after.current, before.current);
    assert_eq!(shell.bookmarks().len(), 1);
    assert_eq!(shell.bookmarks()[0].display, "qa-yan-find.html");
    assert!(dir.join("bookmarks.json").is_file());
}

#[test]
fn ctrl_d解码器边界与编辑态不插d() {
    let _guard = QA_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    qa_data_dir("decoder");
    let mut decoder = CharDecoder::new();
    assert_eq!(decoder.push(0x0004), None, "Ctrl+D 的 U+0004 必须被丢弃");
    assert_eq!(decoder.push(b'd' as u16), Some('d'), "单键 d 仍可正常输入");
    assert_eq!(decoder.push(0x0000), None, "NUL 控制字符同样丢弃");
    assert_eq!(decoder.push(b'e' as u16), Some('e'));

    let mut shell = qa_shell();
    shell.key(Key::FocusAddress, &BitmapFont);
    for ch in "abc".chars() {
        shell.key(Key::Char(ch), &BitmapFont);
    }
    assert_eq!(shell.editing_text(), Some("abc"));
    shell.key(Key::Bookmark, &BitmapFont);
    assert!(shell.is_editing(), "收藏不得让地址栏失焦");
    assert_eq!(shell.editing_text(), Some("abc"), "编辑态 Ctrl+D 绝不插入 'd'");
}
