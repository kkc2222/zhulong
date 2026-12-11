//! QA 独立对抗向量：边界与回归扩散（查询预填、浮层态收藏、越界裁剪、混合坏数据）。
//! 自造夹具，不复用工程师样例。

#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::sync::Mutex;

use zl_engine::{Page, Viewport};
use zl_platform::Key;
use zl_text::BitmapFont;
use zhulong::bookmarks::load_bookmarks;
use zhulong::{BrowserShell, Location, ShellCommand, TOOLBAR_HEIGHT};

static QA_ENV_LOCK: Mutex<()> = Mutex::new(());

fn find_shell() -> BrowserShell {
    let html = "<html><body><div style='height:20px'></div><p>山间萤火</p><div style='height:1200px'></div><p>溪畔萤火</p></body></html>";
    let page = Page::load(html.as_bytes(), Viewport { width: 760.0, height: 552.0 }, &BitmapFont);
    BrowserShell::from_page(page, &Location::File(PathBuf::from("qa-edge.html")), 760, 600, None)
}

fn qa_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("qa-yan-g4-edge-{}-{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("QA 创建目录");
    std::env::set_var("ZHULONG_DATA_DIR", &dir);
    dir
}

#[test]
fn 关闭查找后再次CtrlF预填上次查询() {
    let _guard = QA_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut shell = find_shell();
    shell.key(Key::Find, &BitmapFont);
    for ch in "萤火".chars() {
        shell.key(Key::Char(ch), &BitmapFont);
    }
    assert_eq!(shell.find_state().unwrap().total, 2);
    assert_eq!(shell.key(Key::Escape, &BitmapFont), ShellCommand::Repaint);
    assert!(shell.find_state().is_none());

    // 再次 Ctrl+F 应预填上次查询并立即重算命中。
    assert_eq!(shell.key(Key::Find, &BitmapFont), ShellCommand::Repaint);
    let state = shell.find_state().expect("应重新进入查找态");
    assert_eq!(state.query, "萤火", "last_query 应被保留并预填");
    assert_eq!(state.total, 2, "预填后应立即重算命中");
    assert_eq!(shell.status(), Some("第 1/2 项"));
}

#[test]
fn 查找态再按CtrlF推进当前项且查询串不变() {
    let _guard = QA_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut shell = find_shell();
    shell.key(Key::Find, &BitmapFont);
    for ch in "萤火".chars() {
        shell.key(Key::Char(ch), &BitmapFont);
    }
    assert_eq!(shell.find_state().unwrap().current, 0);
    assert_eq!(shell.key(Key::Find, &BitmapFont), ShellCommand::Repaint);
    assert_eq!(shell.find_state().unwrap().current, 1, "查找态 Ctrl+F 等同下一个命中");
    assert_eq!(shell.find_state().unwrap().query, "萤火", "Ctrl+F 不得改动查询串");
    assert_eq!(shell.status(), Some("第 2/2 项"));
    assert_eq!(shell.key(Key::Find, &BitmapFont), ShellCommand::Repaint);
    assert_eq!(shell.find_state().unwrap().current, 0, "末尾回绕首个");
}

#[test]
fn 浮层态CtrlD收藏且浮层不关() {
    let _guard = QA_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = qa_dir("overlay-bookmark");
    let mut shell = find_shell();
    shell.key(Key::History, &BitmapFont);
    let base = shell.render_with_overlays(&BitmapFont).rgba8().to_vec();
    assert_eq!(shell.key(Key::Bookmark, &BitmapFont), ShellCommand::Repaint);
    assert_eq!(shell.bookmarks().len(), 1);
    assert_eq!(shell.bookmarks()[0].display, "qa-edge.html");
    let after = shell.render_with_overlays(&BitmapFont).rgba8().to_vec();
    // 状态栏文字本就会因「已收藏」改变；只锁定内容区（浮层所在），验证浮层未被关闭。
    let offset = TOOLBAR_HEIGHT as usize * 760 * 4;
    assert_eq!(base[offset..], after[offset..], "Ctrl+D 不得关闭历史浮层");
    assert!(base[..offset] != after[..offset], "工具条状态文案应更新为已收藏");
    assert!(dir.join("bookmarks.json").is_file());
}

#[test]
fn 命中矩形完全滚出视口时不落高亮像素() {
    let _guard = QA_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut shell = find_shell();
    shell.key(Key::Find, &BitmapFont);
    for ch in "萤火".chars() {
        shell.key(Key::Char(ch), &BitmapFont);
    }
    let rect = shell.find_state().unwrap().current_rect.expect("应有命中矩形");
    // 指针放在工具条，确保滚整页而不是容器；滚动 300px 让第一处命中完全离开内容区顶部。
    shell.set_pointer(10.0, 10.0);
    for _ in 0..3 {
        shell.wheel(-100);
    }
    let base = shell.render_incremental(&BitmapFont).rgba8().to_vec();
    let over = shell.render_with_overlays(&BitmapFont).rgba8().to_vec();
    let x = rect.x as usize + 2;
    let y = TOOLBAR_HEIGHT as usize + 2;
    assert!(x < 760 && y < 600);
    let offset = (y * 760 + x) * 4;
    assert_eq!(base[offset..offset + 4], over[offset..offset + 4], "越视口命中不得在内容区顶部落笔");
    // 查找框仍应绘制（y=56..86），所以整帧不应完全相等。
    assert_ne!(base, over, "查找框仍应在内容区顶部绘制");
}

#[test]
fn 混合坏数据不得部分加载() {
    let _guard = QA_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = qa_dir("mixed-bad");
    let path = dir.join("yan-mixed.json");
    std::fs::write(&path, b"{\"items\":[{\"display\":\"\\u6709\\u6548\"},{\"display\":123}]}").expect("写混合数据");
    let (items, reason) = load_bookmarks(&path);
    assert!(items.is_empty(), "含坏项的列表不得部分加载");
    assert!(reason.as_ref().is_some_and(|r| r.contains("损坏")), "应给出中文原因：{:?}", reason);
}

#[test]
fn ctrl_l与点地址栏都清空查找和浮层_R3() {
    let _guard = QA_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut shell = find_shell();
    // 查找态 → Ctrl+L：find 清空、进入地址栏编辑态。
    shell.key(Key::Find, &BitmapFont);
    assert!(shell.find_state().is_some());
    assert_eq!(shell.key(Key::FocusAddress, &BitmapFont), ShellCommand::Repaint);
    assert!(shell.find_state().is_none(), "R3：Ctrl+L 应关查找");
    assert!(shell.is_editing());
    shell.key(Key::Escape, &BitmapFont);

    // 浮层态 → 点地址栏：浮层清空、进入地址栏编辑态。
    shell.key(Key::History, &BitmapFont);
    let bar = zhulong::address_bar_rect(760);
    assert!(shell.mouse_down(bar.x + bar.width / 2.0, bar.y + bar.height / 2.0, &BitmapFont));
    assert!(shell.is_editing());
    let closed = shell.render_with_overlays(&BitmapFont).rgba8().to_vec();
    shell.key(Key::Escape, &BitmapFont);
    let baseline = shell.render_with_overlays(&BitmapFont).rgba8().to_vec();
    // 工具条在编辑态/失焦态本就不同；只锁定内容区验证浮层像素已清空。
    let offset = TOOLBAR_HEIGHT as usize * 760 * 4;
    assert_eq!(closed[offset..], baseline[offset..], "R3：点地址栏后不得残留浮层像素");
}
