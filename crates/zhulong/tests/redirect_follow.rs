#![forbid(unsafe_code)]

//! 「地址栏输个网址打不开」的真实成因（2026-12-13 用户复现）：
//!
//! - **HTTP 3xx 由网络上下文跟随**（`zl-netctx`，最多 5 跳），这一层本来就有；
//! - **0 秒 meta 刷新以前不认**：百度对非浏览器 UA 回一页
//!   `<noscript><meta http-equiv="refresh" content="0;url=http://www.baidu.com/"></noscript>`，
//!   不认它就是白页——用户在地址栏输 `baidu` 看到的「打不开」正是这一页。
//!
//! 这条链路不访问外网：本机起一个按路径分发的服务器，把 302 → meta 桩页 → 正文走一遍。

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::thread;

use zl_platform::Key;
use zhulong::{BrowserShell, Location, Session};

const ROOT: &str = env!("CARGO_MANIFEST_DIR");

fn example(name: &str) -> PathBuf {
    Path::new(ROOT).join("../../examples").join(name)
}

/// 本机服务器：按请求路径回 302 / meta 桩页 / 正文 / 死循环重定向。
fn spawn_routes() -> (String, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("应当能监听本机端口");
    let port = listener.local_addr().expect("应当能读到本机地址").port();
    let handle = thread::spawn(move || {
        for incoming in listener.incoming() {
            let Ok(mut stream) = incoming else { continue };
            let mut reader = BufReader::new(stream.try_clone().expect("应当能复制连接"));
            let mut request_line = String::new();
            if reader.read_line(&mut request_line).unwrap_or(0) == 0 {
                continue;
            }
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" || line == "\n" {
                    break;
                }
            }
            let path = request_line.split_whitespace().nth(1).unwrap_or("/").to_string();
            let response = match path.as_str() {
                "/" => "HTTP/1.1 302 Found\r\nLocation: /stub\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    .to_string(),
                "/stub" => {
                    // 与百度真实返回同形：正文只有 meta 刷新，没有任何可见文字。
                    let body = "<html><head></head><body><noscript>\
                                <meta http-equiv=\"refresh\" content=\"0;url=/final\"></noscript></body></html>";
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                }
                "/final" => {
                    let body = "<html><head><title>真页面</title></head><body>终于看到内容了</body></html>";
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                }
                "/loop" => {
                    "HTTP/1.1 302 Found\r\nLocation: /loop\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        .to_string()
                }
                _ => "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string(),
            };
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
        }
    });
    (format!("http://127.0.0.1:{port}"), handle)
}

#[test]
fn 地址栏打开的网址会跟随_302_与零秒meta刷新() {
    let (base, _handle) = spawn_routes();
    let engine = zl_text::BitmapFont;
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
    assert_eq!(
        shell.location(),
        &Location::Url(format!("{base}/final")),
        "落地地址应当是真正加载成功的那个（地址栏、刷新、前进后退都靠它）"
    );
    assert_eq!(shell.page().title(), Some("真页面".to_string()));
}

#[test]
fn 环形重定向有上限且给出中文提示() {
    let (base, _handle) = spawn_routes();
    let engine = zl_text::BitmapFont;
    let mut shell = BrowserShell::open_location(
        &Location::File(example("index.html")),
        900,
        700,
        &engine,
        Some(Session::new()),
    )
    .expect("本地首页应当能打开");

    shell.navigate_to(&Location::Url(format!("{base}/loop")), &engine, true);

    let status = shell.status().expect("环形重定向应当有中文提示");
    assert!(
        status.contains("重定向") && status.contains("上限"),
        "提示应说明跳转次数超限：{status}"
    );
    // 失败不改变当前位置：仍在首页。
    assert!(matches!(shell.location(), Location::File(_)));
}

#[test]
fn 本地文件的零秒meta刷新同样跟随() {
    let dir = std::env::temp_dir().join("zhulong-meta-refresh");
    std::fs::create_dir_all(&dir).expect("应当能建临时目录");
    let stub = dir.join("stub.html");
    let target = dir.join("target.html");
    std::fs::write(&stub, "<html><head><meta http-equiv=\"refresh\" content=\"0; url=target.html\"></head><body></body></html>".as_bytes())
        .expect("应当能写桩页");
    std::fs::write(&target, "<html><head><title>本地真页面</title></head><body>内容</body></html>".as_bytes())
        .expect("应当能写目标页");

    let engine = zl_text::BitmapFont;
    let shell = BrowserShell::open_location(
        &Location::File(stub.clone()),
        900,
        700,
        &engine,
        None,
    )
    .expect("本地桩页应当能打开");

    assert_eq!(shell.page().title(), Some("本地真页面".to_string()));
    assert_eq!(shell.location(), &Location::File(target));
    let _ = std::fs::remove_dir_all(&dir);
}
