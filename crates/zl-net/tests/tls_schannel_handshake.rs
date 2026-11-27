//! P06 SChannel 握手验收：**本机手工运行**，`#[ignore]` 不进 CI。
//!
//! 命令（在本机 Windows 上）：
//!
//! ```text
//! cargo test --offline -p zl-net --test tls_schannel_handshake -- --ignored --nocapture
//! ```
//!
//! 本机用 `openssl req` 生成一次性自签证书，`openssl s_server` 起本地 TLS
//! 服务器（只监听 127.0.0.1，不访问外网），再用注入了 SChannel 后端的
//! `HttpClient` 完成一次完整握手与 HTTP 请求。证书随测试结束删除。
//! 非 Windows 目标下后端返回 `Unsupported`，测试打印原因后跳过。

use std::net::TcpListener;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::Duration;

use zl_net::http::{HttpClient, Request};
use zl_net::tls::schannel::provider_for_local_test;

/// 本地 TLS 服务器：进程与临时目录一起清理。
struct TestServer {
    child: Child,
    dir: PathBuf,
    port: u16,
}

impl Drop for TestServer {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// 找一个当前空闲的本地端口。
fn free_port() -> Option<u16> {
    let listener = TcpListener::bind("127.0.0.1:0").ok()?;
    listener.local_addr().ok().map(|address| address.port())
}

/// 生成自签证书并启动 `openssl s_server`。
fn start_server() -> Option<TestServer> {
    let port = free_port()?;
    let dir = std::env::temp_dir().join(format!("zhulong-p06-schannel-{port}"));
    std::fs::create_dir_all(&dir).ok()?;
    let key = dir.join("key.pem");
    let cert = dir.join("cert.pem");
    let generated = Command::new("openssl")
        .args([
            "req", "-x509", "-newkey", "rsa:2048", "-nodes",
            "-keyout", &key.to_string_lossy(),
            "-out", &cert.to_string_lossy(),
            "-subj", "/CN=localhost", "-days", "1",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .ok()?;
    if !generated.success() {
        let _ = std::fs::remove_dir_all(&dir);
        return None;
    }
    let child = Command::new("openssl")
        .args([
            "s_server", "-accept", &port.to_string(),
            "-cert", &cert.to_string_lossy(),
            "-key", &key.to_string_lossy(),
            "-www", "-quiet", "-naccept", "1",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    // 不做端口探测：s_server 的 -naccept 1 会被探测连接占用。
    thread::sleep(Duration::from_millis(800));
    Some(TestServer { child, dir, port })
}

#[test]
#[ignore = "需要本机 openssl 与 Windows SChannel，手工运行"]
fn schannel_与本地自签服务器完成一次_tls_握手() {
    let provider = provider_for_local_test();
    if provider.name() == "不支持" {
        eprintln!("跳过：当前平台没有 SChannel 后端");
        return;
    }
    assert_eq!(provider.name(), "SChannel", "本机应为 Windows SChannel 后端");
    let Some(server) = start_server() else {
        eprintln!("跳过：openssl 不可用或自签证书生成失败");
        return;
    };
    let url = format!("https://localhost:{}/", server.port);
    let request = Request::get(&url).expect("URL 应当能解析");
    let client = HttpClient::new()
        .with_timeout(Duration::from_secs(10))
        .set_tls_provider(provider);
    let response = client.send(&request).expect("SChannel 应能完成握手并读回响应");
    println!("握手成功：{url} -> 状态码 {}，响应体 {} 字节", response.status, response.body.len());
    assert!(response.is_success(), "状态码：{}", response.status);
    assert!(!response.body.is_empty(), "TLS 加密通道上应当有响应体");
}
