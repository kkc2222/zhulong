#![forbid(unsafe_code)]

//! 地址栏输入解析：没写协议的域名当网址。
//!
//! 2026-12-08 用户报「在地址栏输入 www.baidu.com 打不开」：地址栏把
//! `www.baidu.com` 当成了本地文件名。这里锁住两条口径：
//! 地址栏里的域名补 `https://`，命令行 `open` 的「没协议就是文件」保持原样。

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::thread;

use zl_platform::Key;
use zhulong::{resolve_address_input, resolve_target, BrowserShell, Location, Session};

const ROOT: &str = env!("CARGO_MANIFEST_DIR");

fn example(name: &str) -> PathBuf {
    Path::new(ROOT).join("../../examples").join(name)
}

/// 起一个只回一句话的本机服务器（不访问外网），返回它的地址。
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
fn 地址栏里的裸域名补上_https() {
    assert_eq!(
        resolve_address_input("www.baidu.com"),
        Location::Url("https://www.baidu.com".to_string())
    );
    assert_eq!(
        resolve_address_input("  example.com/a?b=1  "),
        Location::Url("https://example.com/a?b=1".to_string())
    );
    // 已经写了协议的原样保留
    assert_eq!(
        resolve_address_input("http://example.com/"),
        Location::Url("http://example.com/".to_string())
    );
}

#[test]
fn 地址栏里的本地路径仍按文件处理() {
    assert_eq!(
        resolve_address_input("examples/index.html"),
        Location::File(PathBuf::from("examples/index.html"))
    );
    // 盘符路径不能当成网址；盘符在运行时拼，源码里不写死分隔符。
    let separator = std::path::MAIN_SEPARATOR;
    let drive_path = format!("C{separator}pages{separator}index.html");
    assert_eq!(resolve_address_input(&drive_path), Location::File(PathBuf::from(&drive_path)));
    // 没有目录、但看着像本地文件的，仍按文件处理（不补协议）
    assert_eq!(
        resolve_address_input("demo.html"),
        Location::File(PathBuf::from("demo.html"))
    );
}

#[test]
fn 命令行open_的口径不变() {
    // 命令行仍然「没协议就是文件」——老用户脚本里的相对路径不受影响。
    assert!(matches!(resolve_target("www.baidu.com"), Location::File(_)));
    assert!(matches!(resolve_target("http://example.com/a"), Location::Url(_)));
}

#[test]
fn 本地窗口在地址栏输入网址能打开() {
    let (base, _handle) = spawn_server("<html><head><title>百度替身</title></head><body>你好</body></html>");
    let engine = zl_text::BitmapFont;
    // 本地文件起的窗口：以前没有网络会话，地址栏输入网址只会提示「无法打开」。
    let mut shell = BrowserShell::open_location(
        &Location::File(example("index.html")),
        900,
        700,
        &engine,
        Some(Session::new()),
    )
    .expect("本地首页应当能打开");

    shell.key(Key::FocusAddress, &engine);
    for ch in base.chars() {
        shell.key(Key::Char(ch), &engine);
    }
    shell.key(Key::Enter, &engine);

    assert!(shell.status().is_none(), "不该有错误提示：{:?}", shell.status());
    assert_eq!(shell.location(), &Location::Url(base.clone()));
    assert_eq!(shell.page().title(), Some("百度替身".to_string()));
}
