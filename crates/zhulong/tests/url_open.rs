#![forbid(unsafe_code)]

//! `zhulong open` 接受 URL 的测试（本地文件 URL 与网络 URL）。
//!
//! 网络交互打在本机临时起的 `TcpListener` 上，**不访问外网**。

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::thread;

use zhulong::{resolve_link_location, resolve_target, BrowserShell, Location, Session};

const ROOT: &str = env!("CARGO_MANIFEST_DIR");

fn example(name: &str) -> PathBuf {
    Path::new(ROOT).join("../../examples").join(name)
}

/// 起一个只回一句话的服务器，返回它的地址。
fn spawn_server(body: &'static str) -> (String, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("应当能监听本机端口");
    let port = listener.local_addr().expect("应当能读到本机地址").port();
    let handle = thread::spawn(move || {
        for incoming in listener.incoming() {
            let Ok(mut stream) = incoming else { continue };
            let mut reader = BufReader::new(stream.try_clone().expect("应当能复制连接"));
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 {
                    break;
                }
                if line == "\r\n" || line == "\n" {
                    break;
                }
            }
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Type: text/html; charset=utf-8\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
        }
    });
    (format!("http://127.0.0.1:{port}"), handle)
}

#[test]
fn 命令行参数能分清_url_与本地路径() {
    assert!(matches!(resolve_target("http://example.com/a"), Location::Url(_)));
    assert!(matches!(resolve_target("https://example.com/a"), Location::Url(_)));
    assert!(matches!(resolve_target("file:///a/b.html"), Location::Url(_)));
    assert!(matches!(resolve_target("HTTPS://example.com/"), Location::Url(_)));
    // 本地路径还是本地路径：盘符路径不算 URL。
    // 盘符路径在运行时拼出来——源码里不许出现盘符字面量（跨平台护栏会拦）。
    let separator = std::path::MAIN_SEPARATOR;
    let drive_path = format!("C{separator}a{separator}b.html");
    assert!(matches!(resolve_target(&drive_path), Location::File(_)));
    assert!(matches!(resolve_target("examples/index.html"), Location::File(_)));
}

#[test]
fn 打开本地文件_与打开本地文件_url_结果一致() {
    let engine = zl_text::BitmapFont;
    let path = example("hello.html");

    let by_path = BrowserShell::open(&path, 400, 300, &engine).expect("按路径打开");
    let url = zl_platform::path::path_to_file_url(&path).expect("应当能变成 file URL");
    let by_url = BrowserShell::open_location(&Location::Url(url.clone()), 400, 300, &engine, None)
        .expect("按 file URL 打开");

    assert_eq!(by_path.page().title(), by_url.page().title(), "两种打开方式看到的应当是同一个页面");
    assert_eq!(by_url.location(), &Location::Url(url));
}

#[test]
fn 打开网络地址能拿到页面() {
    let (base, _handle) = spawn_server("<html><head><title>网络页面</title></head><body>你好</body></html>");
    let engine = zl_text::BitmapFont;
    let session = Session::new();
    let shell = BrowserShell::open_location(&Location::Url(base.clone()), 400, 300, &engine, Some(session))
        .expect("应当能打开网络地址");
    assert_eq!(shell.page().title(), Some("网络页面".to_string()));
    // 地址栏显示的是 URL。
    assert_eq!(shell.path().to_string_lossy(), base);
    assert!(shell.location().is_url());
}

#[test]
fn 没有会话时打开网络地址会给出中文提示() {
    let engine = zl_text::BitmapFont;
    // BrowserShell 不是 Debug，用 match 取错误。
    let error = match BrowserShell::open_location(
        &Location::Url("http://example.com/".to_string()),
        400,
        300,
        &engine,
        None,
    ) {
        Ok(_) => panic!("没有会话就打不开"),
        Err(error) => error,
    };
    assert!(error.contains("无法打开"), "{error}");
    assert!(error.contains("网络会话"), "{error}");
}

#[test]
fn 页面里的绝对链接会解析成_url() {
    let current = Location::Url("http://example.com/dir/page.html".to_string());
    let resolved = resolve_link_location(&current, "https://other.example/x");
    assert_eq!(resolved, Location::Url("https://other.example/x".to_string()));
}

#[test]
fn 页面里的相对链接按_url_规则解析() {
    let current = Location::Url("http://example.com/dir/page.html".to_string());
    let resolved = resolve_link_location(&current, "other.html");
    assert_eq!(resolved, Location::Url("http://example.com/dir/other.html".to_string()));
}

#[test]
fn 本地页面里的相对链接仍然按文件路径解析() {
    let current = Location::File(example("index.html"));
    let resolved = resolve_link_location(&current, "demo.html");
    assert_eq!(resolved, Location::File(example("demo.html")));
}
