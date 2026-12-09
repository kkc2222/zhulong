#![forbid(unsafe_code)]

//! 滚轮分派：指针在可滚容器上时滚容器，否则滚整页（2026-12-09 可用性）。
//!
//! 这些用例只碰几何与偏移，不验证像素；像素一致性由 `qa_l1_scroll` 覆盖。

use std::path::PathBuf;

use zl_text::BitmapFont;
use zhulong::BrowserShell;

const HTML: &str = "<html><head><style>\
body{margin:0}\
#box{width:200px;height:80px;overflow:scroll;border:1px solid #333}\
#tall{height:200px;background:#ffd}\
#filler{height:600px;background:#eef}\
</style></head><body>\
<div id=\"box\"><div id=\"tall\"></div></div>\
<div id=\"filler\"></div>\
</body></html>";

fn write_page(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("zhulong-wheel-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("index.html");
    std::fs::write(&path, HTML).unwrap();
    path
}

fn node_of(page: &zl_engine::Page, id: &str) -> zl_engine::NodeId {
    let dom = page.dom();
    dom.descendants(dom.document())
        .find(|&n| dom.id(n) == Some(id))
        .unwrap_or_else(|| panic!("没有 #{id}"))
}

#[test]
fn 指针在容器上滚轮只滚容器() {
    let path = write_page("inside");
    let mut shell = BrowserShell::open(&path, 500, 300, &BitmapFont).unwrap();
    let page = shell.page();
    let box_id = node_of(page, "box");
    // 工具栏 48px；容器内容从 y≈49 开始，取容器中部。
    shell.set_pointer(60.0, 48.0 + 40.0);
    assert!(shell.wheel(-120), "容器应当被滚动");
    assert_eq!(shell.page().container_scroll(box_id).1, 120.0);
    assert_eq!(shell.scroll().1, 0.0, "页面不该跟着滚");
    let _ = std::fs::remove_file(path);
}

#[test]
fn 指针在容器外滚轮滚整页() {
    let path = write_page("outside");
    let mut shell = BrowserShell::open(&path, 500, 300, &BitmapFont).unwrap();
    let page = shell.page();
    let box_id = node_of(page, "box");
    // 容器右侧的空白处，y 落在 filler 上。
    shell.set_pointer(420.0, 48.0 + 200.0);
    assert!(shell.wheel(-120));
    assert_eq!(shell.page().container_scroll(box_id), (0.0, 0.0));
    assert_eq!(shell.scroll().1, 120.0, "整页应当滚动（实际 {:?}）", shell.scroll());
    let _ = std::fs::remove_file(path);
}

#[test]
fn 容器滚到底后余量交给页面() {
    let path = write_page("chain");
    let mut shell = BrowserShell::open(&path, 500, 300, &BitmapFont).unwrap();
    let box_id = node_of(shell.page(), "box");
    shell.set_pointer(60.0, 48.0 + 40.0);
    // 先滚到容器底部（内容 200、视口 80，最大偏移 120）。
    assert!(shell.wheel(-120));
    assert_eq!(shell.page().container_scroll(box_id).1, 120.0);
    // 再滚一次：容器到头，余量交给页面。
    assert!(shell.wheel(-120), "容器到底后应当把余量交给页面");
    assert_eq!(shell.page().container_scroll(box_id).1, 120.0);
    assert!(shell.scroll().1 > 0.0, "容器到底后应当链到整页（实际 {:?}）", shell.scroll());
    let _ = std::fs::remove_file(path);
}

#[test]
fn 容器偏移会被夹在可滚范围内() {
    let path = write_page("clamp");
    let mut shell = BrowserShell::open(&path, 500, 300, &BitmapFont).unwrap();
    let box_id = node_of(shell.page(), "box");
    shell.set_pointer(60.0, 48.0 + 40.0);
    assert!(shell.wheel(-1000));
    assert_eq!(shell.page().container_scroll(box_id).1, 120.0, "最大偏移 = 内容高 - 视口高");
    // 反向滚回顶部。
    assert!(shell.wheel(1000));
    assert_eq!(shell.page().container_scroll(box_id).1, 0.0);
    let _ = std::fs::remove_file(path);
}
