//! 第四组自测：收藏 JSON 往返、精确去重、三种坏数据与坏目录。

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use zl_text::BitmapFont;
use zhulong::bookmarks::{bookmark_path, load_bookmarks, save_bookmarks, toggle_bookmark, Bookmark};
use zhulong::BrowserShell;

/// 环境变量是进程级的，测试之间串行修改，避免相互污染。
static ENV_LOCK: Mutex<()> = Mutex::new(());

fn fresh_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("zhulong-g4-bookmarks-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("创建临时数据目录");
    dir
}

fn use_dir(tag: &str) -> PathBuf {
    let dir = fresh_dir(tag);
    std::env::set_var("ZHULONG_DATA_DIR", &dir);
    dir
}

#[test]
fn 往返一致且写出的字节稳定() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let dir = use_dir("往返");
    let path = bookmark_path().expect("数据目录可用");
    assert_eq!(path, dir.join("bookmarks.json"));
    let items = vec![
        Bookmark { display: "/path/a.html".to_string() },
        Bookmark { display: "https://example.com/".to_string() },
        Bookmark { display: "中文路径/首页.html".to_string() },
    ];
    save_bookmarks(&path, &items).expect("写盘应成功");
    let first = std::fs::read(&path).expect("文件应存在");
    save_bookmarks(&path, &items).expect("重复写盘应成功");
    let second = std::fs::read(&path).expect("文件应存在");
    assert_eq!(first, second, "同一输入写出的字节必须稳定");
    let (loaded, error) = load_bookmarks(&path);
    assert_eq!(error, None);
    assert_eq!(loaded, items, "顺序与 display 逐项一致");
}

#[test]
fn 精确去重按display原文_不做规范化() {
    let mut items = Vec::new();
    assert!(toggle_bookmark(&mut items, "https://EXAMPLE.com/"));
    assert!(toggle_bookmark(&mut items, "https://example.com/"), "大小写不同视为两条");
    assert!(toggle_bookmark(&mut items, "https://example.com"), "尾斜杠不同视为一条新条目");
    assert_eq!(items.len(), 3);
    assert!(!toggle_bookmark(&mut items, "https://example.com/"));
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].display, "https://EXAMPLE.com/");
    assert_eq!(items[1].display, "https://example.com", "移除中间项后其余保持顺序");
}

#[test]
fn 三种坏json都按空列表并给出中文原因() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let dir = use_dir("坏数据");
    let cases = [
        ("非法语法.json", "{not json"),
        ("缺items.json", "{\"version\":1}"),
        ("类型错误.json", "{\"items\":\"不是数组\"}"),
    ];
    for (name, content) in cases {
        let path = dir.join(name);
        std::fs::write(&path, content).expect("写入坏数据夹具");
        let (items, reason) = load_bookmarks(&path);
        assert!(items.is_empty(), "{name} 应按空列表处理");
        let reason = reason.unwrap_or_else(|| panic!("{name} 应给出中文原因"));
        assert!(reason.contains("损坏"), "{name} 的中文原因：{reason}");
        assert!(reason.contains(name), "原因里带路径：{reason}");
    }
}

#[test]
fn 文件不存在按空列表_坏目录写盘返回中文错误() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let dir = use_dir("坏目录");
    let missing = dir.join("不存在.json");
    let (items, reason) = load_bookmarks(&missing);
    assert!(items.is_empty() && reason.is_none(), "文件不存在不是损坏");
    let not_a_dir = dir.join("不是目录");
    std::fs::write(&not_a_dir, "占用这个路径".as_bytes()).expect("写入占位文件");
    let bad = not_a_dir.join("bookmarks.json");
    let error = save_bookmarks(&bad, &[Bookmark { display: "x".to_string() }])
        .err()
        .expect("路径是文件时写盘应失败");
    assert!(error.contains("无法写入收藏"), "{error}");
    assert!(error.contains("bookmarks.json"), "错误带路径：{error}");
}

#[test]
fn 启动时坏收藏文件只提示不崩溃() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let dir = use_dir("启动");
    std::fs::write(dir.join("bookmarks.json"), "{\"items\":\"坏数据\"}".as_bytes()).expect("写入坏 JSON");
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/index.html");
    let shell = BrowserShell::open(&path, 800, 600, &BitmapFont).expect("外壳应照常建立");
    assert!(shell.bookmarks().is_empty());
    assert!(shell.status().is_some_and(|s| s.contains("收藏文件已损坏，已按空列表处理")), "提示：{:?}", shell.status());
}
