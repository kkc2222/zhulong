//! QA 独立对抗向量：收藏 JSON 往返、三种坏数据的中文原因、写盘失败回滚。
//! 自造临时目录与 JSON 字节，不复用工程师样例。

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use zl_engine::{Page, Viewport};
use zl_platform::Key;
use zl_text::BitmapFont;
use zhulong::bookmarks::{bookmark_path, load_bookmarks, save_bookmarks, toggle_bookmark, Bookmark};
use zhulong::{BrowserShell, Location, ShellCommand};

static QA_ENV_LOCK: Mutex<()> = Mutex::new(());

fn qa_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("qa-yan-g4-bm-{}-{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("QA 创建临时目录");
    std::env::set_var("ZHULONG_DATA_DIR", &dir);
    dir
}

fn qa_page_shell(name: &str) -> BrowserShell {
    let html = "<html><body><p>QA 收藏夹具页</p></body></html>";
    let page = Page::load(html.as_bytes(), Viewport { width: 640.0, height: 480.0 }, &BitmapFont);
    BrowserShell::from_page(page, &Location::File(PathBuf::from(name)), 640, 520, None)
}

#[test]
fn 自造字节往返一致且写出的JSON结构正确() {
    let _guard = QA_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = qa_dir("roundtrip");
    let path = bookmark_path().expect("路径应可得");
    assert_eq!(path, dir.join("bookmarks.json"));
    let items = vec![
        Bookmark { display: "本地书库/甲.html".to_string() },
        Bookmark { display: "https://zhulong.example/a?b=1".to_string() },
        Bookmark { display: "带空格 与「引号」".to_string() },
    ];
    save_bookmarks(&path, &items).expect("写盘成功");
    let bytes = std::fs::read(&path).expect("文件存在");
    let text = String::from_utf8(bytes).expect("UTF-8 字节");
    assert!(text.contains("\"version\":1"), "结构含 version=1：{text}");
    assert!(text.contains("\"items\""), "结构含 items：{text}");
    assert!(text.contains("带空格 与「引号」"), "中文原文按字节保留：{text}");
    let first = std::fs::read(&path).unwrap();
    save_bookmarks(&path, &items).unwrap();
    assert_eq!(first, std::fs::read(&path).unwrap(), "同一输入写出的字节稳定");
    let (loaded, reason) = load_bookmarks(&path);
    assert_eq!(reason, None);
    assert_eq!(loaded, items, "往返顺序与 display 逐项一致");
}

#[test]
fn 三种自造坏JSON都按空列表并带路径中文原因() {
    let _guard = QA_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = qa_dir("badjson");
    // QA 自造字节：非法语法 / 缺 items / 类型错误（display 为数字）。
    let cases: &[(&str, &str)] = &[
        ("yan-broken.json", "{[ 这不是 JSON"),
        ("yan-no-items.json", "{\"version\":2,\"other\":[]}"),
        ("yan-type-error.json", "{\"items\":[{\"display\":42}]}"),
    ];
    for (name, text) in cases {
        let path = dir.join(name);
        std::fs::write(&path, text.as_bytes()).expect("写坏数据夹具");
        let (items, reason) = load_bookmarks(&path);
        assert!(items.is_empty(), "{name} 必须按空列表处理");
        let reason = reason.unwrap_or_else(|| panic!("{name} 必须给出中文原因"));
        assert!(reason.contains("损坏"), "{name} 原因应含中文语义：{reason}");
        assert!(reason.contains(name), "{name} 原因应带路径：{reason}");
    }
}

#[test]
fn 文件不存在不是损坏而坏目录写盘返回中文错误() {
    let _guard = QA_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = qa_dir("baddir");
    let missing = dir.join("yan-missing.json");
    let (items, reason) = load_bookmarks(&missing);
    assert!(items.is_empty() && reason.is_none(), "文件不存在不是损坏");
    // 把 bookmarks.json 的父路径占成一个普通文件。
    let occupied = dir.join("yan-occupied");
    std::fs::write(&occupied, b"not a directory").unwrap();
    let bad = occupied.join("bookmarks.json");
    let err = save_bookmarks(&bad, &[Bookmark { display: "x".to_string() }])
        .err()
        .expect("父路径是文件时写盘必须失败");
    assert!(err.contains("无法写入收藏"), "错误须中文带上下文：{err}");
    assert!(err.contains("bookmarks.json"), "错误须含路径：{err}");
}

#[test]
fn 精确去重按display原文保持加入顺序() {
    let mut list = Vec::new();
    assert!(toggle_bookmark(&mut list, "https://EXAMPLE.org/"));
    assert!(toggle_bookmark(&mut list, "https://example.org/"), "大小写不同是两条");
    assert!(toggle_bookmark(&mut list, "https://example.org"), "尾斜杠不同是三条");
    assert!(toggle_bookmark(&mut list, "https://example.org/a"));
    assert_eq!(list.len(), 4);
    assert!(!toggle_bookmark(&mut list, "https://example.org"), "移除中间项");
    assert_eq!(list.len(), 3);
    assert_eq!(list[0].display, "https://EXAMPLE.org/");
    assert_eq!(list[1].display, "https://example.org/");
    assert_eq!(list[2].display, "https://example.org/a", "移除后其余保持原序");
}

#[test]
fn 写盘失败回滚已存在列表且保持原序() {
    let _guard = QA_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    // 阶段一：用一个可用目录启动，并预置三条 QA 自造收藏（含中文与 URL）。
    let good = qa_dir("rollback-good");
    let seed = vec![
        Bookmark { display: "https://A.example/".to_string() },
        Bookmark { display: "本地/乙页.html".to_string() },
        Bookmark { display: "https://C.example/".to_string() },
    ];
    save_bookmarks(&good.join("bookmarks.json"), &seed).expect("预置种子收藏");
    let mut shell = qa_page_shell("qa-rollback-target.html");
    assert_eq!(shell.bookmarks(), seed.as_slice(), "启动应读到种子收藏");

    // 阶段二：把数据目录改成一个不存在且不会被自动创建的路径，强制写盘失败。
    let bad = std::env::temp_dir().join(format!("qa-yan-g4-bad-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&bad);
    std::env::set_var("ZHULONG_DATA_DIR", &bad);

    // 情形 A：收藏一个“新增项”，失败后必须回滚（不留下尾部追加）。
    assert_eq!(shell.key(Key::Bookmark, &BitmapFont), ShellCommand::Repaint);
    assert_eq!(shell.bookmarks(), seed.as_slice(), "新增写盘失败必须回滚到原列表");
    assert!(shell.status().is_some_and(|s| s.contains("无法写入收藏")), "提示：{:?}", shell.status());

    // 阶段三：恢复可用目录并写入种子，再切到坏目录测试“移除项”的回滚。
    std::env::set_var("ZHULONG_DATA_DIR", &good);
    let mut shell2 = qa_page_shell("本地/乙页.html");
    assert_eq!(shell2.bookmarks(), seed.as_slice());
    std::env::set_var("ZHULONG_DATA_DIR", &bad);
    assert_eq!(shell2.key(Key::Bookmark, &BitmapFont), ShellCommand::Repaint);
    assert_eq!(shell2.bookmarks(), seed.as_slice(), "移除中间项写盘失败必须按原位置回滚");
    assert!(shell2.status().is_some_and(|s| s.contains("无法写入收藏")));
}

#[test]
fn 启动坏收藏按空列表并写中文提示() {
    let _guard = QA_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = qa_dir("startup");
    std::fs::write(dir.join("bookmarks.json"), b"{\"items\":{bad").expect("写坏 JSON");
    let shell = qa_page_shell("qa-startup.html");
    assert!(shell.bookmarks().is_empty(), "坏数据启动为空列表");
    assert!(
        shell.status().is_some_and(|s| s.contains("收藏文件已损坏，已按空列表处理")),
        "提示：{:?}",
        shell.status()
    );
}

#[test]
fn 路径函数按ZHULONG_DATA_DIR覆盖解析() {
    let _guard = QA_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    // data_dir 对覆盖目录只取值、不探测存在性；路径函数必须忠实拼接 bookmarks.json。
    let dir = qa_dir("unavailable");
    let occupied = dir.join("yan-occupied-file");
    std::fs::write(&occupied, b"x").expect("占位文件");
    // bookmark_path 仍返回路径（data_dir 只做环境变量取值，不探测存在性）。
    let path = bookmark_path().expect("路径函数应返回 PathBuf");
    assert_eq!(path, Path::new(&occupied).parent().unwrap().join("bookmarks.json"));
}

#[test]
fn 数据目录不可用时启动与收藏都给中文提示() {
    let _guard = QA_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    // QA 自造环境：屏蔽覆盖变量并移除 Windows 数据目录变量，令 data_dir() 返回 Err。
    let saved_override = std::env::var_os("ZHULONG_DATA_DIR");
    let saved_local = std::env::var_os("LOCALAPPDATA");
    std::env::remove_var("ZHULONG_DATA_DIR");
    std::env::remove_var("LOCALAPPDATA");

    let path_err = bookmark_path().err().expect("data_dir 缺失时路径函数须返回中文 Err");
    assert!(path_err.contains("无法写入收藏：数据目录不可用"), "路径 Err 须中文带上下文：{path_err}");

    let mut shell = qa_page_shell("qa-no-data-dir.html");
    assert!(shell.status().is_some_and(|s| s.contains("无法写入收藏：数据目录不可用")), "启动提示：{:?}", shell.status());
    let cmd = shell.key(Key::Bookmark, &BitmapFont);
    assert_eq!(cmd, ShellCommand::Repaint);
    assert!(shell.bookmarks().is_empty(), "目录不可用时不得产生内存收藏");
    assert!(shell.status().is_some_and(|s| s.contains("无法写入收藏：数据目录不可用")), "收藏提示：{:?}", shell.status());

    // 恢复环境，避免污染同二进制的其它测试。
    if let Some(value) = saved_override { std::env::set_var("ZHULONG_DATA_DIR", value); }
    if let Some(value) = saved_local { std::env::set_var("LOCALAPPDATA", value); }
}
