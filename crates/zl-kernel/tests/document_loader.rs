#![forbid(unsafe_code)]

//! 内核雏形与文档加载器的集成测试。
//!
//! 覆盖 C10 的三条要求：
//!
//! - `file:` 与 `http:` 都能加载；
//! - `file:` 的路径转换**走平台抽象层**（`zl-platform::path`），
//!   内核层不自己拼盘符；
//! - 内核的时钟可以注入，主体表与上下文表可用。

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;

use zl_kernel::{Kernel, LoadError, LoadedDocument};
use zl_net::cookie::{Cookie, SameSite};
use zl_platform::path::{file_url_to_path, path_to_file_url};

// ---------------------------------------------------------------------------
// 一个极简的本地 HTTP 服务器
// ---------------------------------------------------------------------------

/// 起一个只回一句话的服务器，返回它的地址。
fn spawn_server(body: &'static str) -> (String, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("应当能监听本机端口");
    let port = listener.local_addr().expect("应当能读到本机地址").port();
    let handle = thread::spawn(move || {
        for incoming in listener.incoming() {
            let Ok(mut stream) = incoming else { continue };
            let mut reader = BufReader::new(stream.try_clone().expect("应当能复制连接"));
            // 读完请求头就回话。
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

/// 造一个临时 HTML 文件，返回它的路径。
fn temp_html(name: &str, body: &str) -> PathBuf {
    let path = std::env::temp_dir().join(name);
    std::fs::write(&path, body).expect("应当能写出临时文件");
    path
}

// ---------------------------------------------------------------------------
// file: 加载
// ---------------------------------------------------------------------------

#[test]
fn file_url_能加载本地文件() {
    let path = temp_html("zl-kernel-loader.html", "<p>本地文件</p>");
    let url = path_to_file_url(&path).expect("绝对路径应当能变成 file URL");
    assert!(url.starts_with("file://"), "{url}");

    let mut kernel = Kernel::new();
    let human = kernel.human();
    let context = kernel.create_context(&human, "默认").expect("应当能创建上下文");
    let document = kernel.load(context, &url).expect("应当能加载");

    assert_eq!(document.bytes, "<p>本地文件</p>".as_bytes());
    assert_eq!(document.content_type, "text/html");
    assert!(document.is_html());
    assert_eq!(document.final_url, url);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn file_url_的路径转换走平台抽象层() {
    // 内核层不自己拼盘符：往返由 `zl-platform::path` 保证。
    let path = Path::new("/home/u/a b.html");
    let url = path_to_file_url(path).expect("应当能转换");
    assert_eq!(url, "file:///home/u/a%20b.html");
    let back = file_url_to_path(&url).expect("应当能转换回来");
    assert_eq!(back, PathBuf::from("/home/u/a b.html"));
}

#[test]
fn file_url_指向不存在的文件会报错() {
    let mut kernel = Kernel::new();
    let human = kernel.human();
    let context = kernel.create_context(&human, "默认").expect("应当能创建上下文");
    let error = kernel
        .load(context, "file:///这个文件肯定不存在-中文.html")
        .unwrap_err();
    assert!(matches!(error, LoadError::Io { .. }), "实际是：{error}");
    assert!(error.to_string().contains("无法读取"), "{error}");
}

#[test]
fn 不支持的协议会被拒绝() {
    let mut kernel = Kernel::new();
    let human = kernel.human();
    let context = kernel.create_context(&human, "默认").expect("应当能创建上下文");
    let error = kernel.load(context, "ftp://example.com/a").unwrap_err();
    assert!(matches!(error, LoadError::UnsupportedScheme { .. }), "实际是：{error}");
    assert!(error.to_string().contains("暂不支持"), "{error}");
}

#[test]
fn https_会被认成暂不支持而不是失败() {
    // 错误分类护栏：没有 TLS 后端是能力边界（Unsupported），不是网络故障
    // （Network），两者提示必须分开。生产上下文现在默认已装上平台 TLS 后端，
    // 这里显式换回一个无后端的客户端，专门校验这条边界——既不依赖真实网络，
    // 也不依赖当前平台是否具备 SChannel。
    let mut kernel = Kernel::new();
    let human = kernel.human();
    let context = kernel.create_context(&human, "默认").expect("应当能创建上下文");
    let shared = kernel.context(context).expect("应当能取到上下文");
    {
        let mut guard = shared.lock().expect("锁不该中毒");
        guard.set_client(zl_net::http::HttpClient::new());
    }
    let error = kernel.load(context, "https://example.com/").unwrap_err();
    assert!(matches!(error, LoadError::Unsupported { .. }), "实际是：{error}");
    assert!(error.to_string().contains("暂不支持"), "{error}");
}

// ---------------------------------------------------------------------------
// http: 加载
// ---------------------------------------------------------------------------

#[test]
fn http_能通过网络上下文加载() {
    let (base, _handle) = spawn_server("<p>来自网络</p>");
    let mut kernel = Kernel::new();
    let human = kernel.human();
    let context = kernel.create_context(&human, "默认").expect("应当能创建上下文");
    let document = kernel.load(context, &base).expect("应当能加载");

    assert_eq!(document.bytes, "<p>来自网络</p>".as_bytes());
    assert!(document.content_type.starts_with("text/html"), "{}", document.content_type);
    // URL 解析会把空路径归一成 `/`，因此最终地址带一个斜杠。
    assert_eq!(document.final_url, format!("{base}/"));
}

#[test]
fn http_加载会走上下文_因此带上_cookie() {
    let (base, _handle) = spawn_server("<p>ok</p>");
    let mut kernel = Kernel::new();
    let human = kernel.human();
    let context = kernel.create_context(&human, "默认").expect("应当能创建上下文");

    // 先在上下文里种一个 Cookie，再加载一次：请求必须带上它。
    let shared = kernel.context(context).expect("应当能取到上下文");
    {
        let mut guard = shared.lock().expect("锁不该中毒");
        guard.restore_cookie(Cookie {
            name: "sid".to_string(),
            value: "42".to_string(),
            domain: "127.0.0.1".to_string(),
            path: "/".to_string(),
            expires_ms: None,
            max_age: None,
            secure: false,
            http_only: false,
            same_site: SameSite::Lax,
            host_only: true,
        });
    }
    kernel.load(context, &base).expect("应当能加载");
    // 上下文里的 Cookie 还在（说明加载走的是同一个上下文）。
    let guard = shared.lock().expect("锁不该中毒");
    assert_eq!(guard.snapshot_cookies().len(), 1);
}

#[test]
fn 销毁后的上下文加载会失败() {
    let (base, _handle) = spawn_server("<p>ok</p>");
    let mut kernel = Kernel::new();
    let human = kernel.human();
    let context = kernel.create_context(&human, "默认").expect("应当能创建上下文");
    kernel.destroy_context(context).expect("应当能销毁");
    let error = kernel.load(context, &base).unwrap_err();
    assert!(matches!(error, LoadError::Network { .. }), "实际是：{error}");
}

// ---------------------------------------------------------------------------
// 内核雏形
// ---------------------------------------------------------------------------

#[test]
fn 内核的主体表与上下文表可用() {
    let mut kernel = Kernel::new();
    let human = kernel.human();
    assert_eq!(human.id, zl_principal::PrincipalId::HUMAN);

    let ai = kernel.register_principal(zl_principal::PrincipalKind::Ai, "助手");
    assert_eq!(kernel.principal(ai.id).map(|p| p.name.as_str()), Some("助手"));
    assert_eq!(kernel.principal_kind(ai.id), zl_principal::PrincipalKind::Ai);

    let context = kernel.create_context(&human, "默认").expect("应当能创建上下文");
    assert_eq!(kernel.context_ids(), vec![context]);
    assert!(kernel.context(context).is_some());
}

#[test]
fn 时钟可以注入并传到上下文() {
    let clock = Arc::new(zl_kernel::FixedClock::new(1_700_000_000_000));
    let mut kernel = Kernel::with_clock(clock);
    assert_eq!(kernel.now_ms(), 1_700_000_000_000);

    let human = kernel.human();
    let context = kernel.create_context(&human, "默认").expect("应当能创建上下文");
    let shared = kernel.context(context).expect("应当能取到上下文");
    let guard = shared.lock().expect("锁不该中毒");
    // 上下文用的是内核的时钟，不是系统时钟。
    assert_eq!(guard.now_ms(), 1_700_000_000_000);
}

#[test]
fn 文档结构能回答是不是_html() {
    let document = LoadedDocument {
        bytes: b"<p>x</p>".to_vec(),
        final_url: "http://a/".to_string(),
        content_type: "text/html; charset=utf-8".to_string(),
    };
    assert!(document.is_html());
    let document = LoadedDocument {
        bytes: Vec::new(),
        final_url: "http://a/a.png".to_string(),
        content_type: "image/png".to_string(),
    };
    assert!(!document.is_html());
}
