//! P06 抽象层验收：未装 TLS 后端时的 `Unsupported` 语义、注入后的错误映射与
//! `host:port` 传递。全部用假后端完成，不访问外网、不需要 Windows。

use std::io::{self, Cursor, Read, Write};
use std::sync::{Arc, Mutex};

use zl_net::http::{HttpClient, NetError, Request};
use zl_net::tls::{TlsError, TlsErrorKind, TlsProvider, TlsStream, UnsupportedTlsProvider};

/// 假加密流：内存里的一段 HTTP 响应。
struct FakeStream {
    inner: Cursor<Vec<u8>>,
}

impl Read for FakeStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.inner.read(buf)
    }
}

impl Write for FakeStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl TlsStream for FakeStream {
    fn alpn(&self) -> Option<&str> {
        Some("http/1.1")
    }
}

/// 测试里记录 `host:port` 的共享槽位。
type SeenPort = Arc<Mutex<Option<(String, u16)>>>;

/// 假后端：记录 connect 收到的 host/port，并按配置返回结果或错误。
struct FakeProvider {
    outcome: Result<String, TlsErrorKind>,
    seen: SeenPort,
}

impl FakeProvider {
    fn new(outcome: Result<&str, TlsErrorKind>) -> (FakeProvider, SeenPort) {
        let seen = Arc::new(Mutex::new(None));
        let provider = FakeProvider {
            outcome: outcome.map(str::to_string),
            seen: Arc::clone(&seen),
        };
        (provider, seen)
    }
}

impl TlsProvider for FakeProvider {
    fn connect(&self, host: &str, port: u16) -> Result<Box<dyn TlsStream>, TlsError> {
        *self.seen.lock().expect("测试锁不应被毒化") = Some((host.to_string(), port));
        match &self.outcome {
            Ok(body) => {
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                );
                Ok(Box::new(FakeStream { inner: Cursor::new(response.into_bytes()) }))
            }
            Err(kind) => Err(TlsError::new(kind.clone(), "假后端失败")),
        }
    }

    fn name(&self) -> &'static str {
        "假后端"
    }
}

#[test]
fn 空提供者返回不支持且文案含暂不支持_tls() {
    let provider = UnsupportedTlsProvider;
    let error = provider.connect("example.com", 443).err().expect("空提供者必须报错");
    assert_eq!(error.kind, TlsErrorKind::Unsupported);
    assert!(error.message.contains("暂不支持 TLS"), "{}", error.message);
    assert_eq!(provider.name(), "不支持");
}

#[test]
fn 未装后端时_https_报不支持而不是连接失败() {
    let request = Request::get("https://example.com/").expect("URL 应当能解析");
    let error = HttpClient::new().send(&request).expect_err("没有后端不能连上");
    assert!(matches!(error, NetError::Unsupported { .. }), "实际是：{error}");
    assert!(error.to_string().contains("TLS"), "{error}");
    assert!(error.is_unsupported());
    assert!(!error.is_recoverable());
    assert!(HttpClient::new().tls_provider_name().is_none());
}

#[test]
fn 注入后端后_https_走假加密流并传入主机与端口() {
    let (provider, seen) = FakeProvider::new(Ok("加密成功"));
    let client = HttpClient::new().set_tls_provider(Box::new(provider));
    assert_eq!(client.tls_provider_name(), Some("假后端"));
    let request = Request::get("https://example.com/secure").expect("URL 应当能解析");
    let response = client.send(&request).expect("假后端应返回响应");
    assert!(response.is_success());
    assert_eq!(response.text(), "加密成功");
    assert_eq!(seen.lock().expect("测试锁").clone(), Some(("example.com".to_string(), 443)));
}

#[test]
fn 注入后端后_默认端口仍可被显式端口覆盖() {
    let (provider, seen) = FakeProvider::new(Ok("ok"));
    let client = HttpClient::new().set_tls_provider(Box::new(provider));
    let request = Request::get("wss://example.com:8443/chat").expect("URL 应当能解析");
    assert!(client.send(&request).is_ok());
    assert_eq!(seen.lock().expect("测试锁").clone(), Some(("example.com".to_string(), 8443)));
}

#[test]
fn 后端的错误分类映射到对应的网络错误() {
    let cases = [
        (TlsErrorKind::Unsupported, "Unsupported"),
        (TlsErrorKind::Handshake, "Connect"),
        (TlsErrorKind::Certificate, "Connect"),
        (TlsErrorKind::Io, "Io"),
    ];
    for (kind, expected) in cases {
        let (provider, _) = FakeProvider::new(Err(kind.clone()));
        let client = HttpClient::new().set_tls_provider(Box::new(provider));
        let request = Request::get("https://example.com/").expect("URL 应当能解析");
        let error = client.send(&request).expect_err("假后端必须报错");
        let actual = match error {
            NetError::Unsupported { .. } => "Unsupported",
            NetError::Connect { .. } => "Connect",
            NetError::Io { .. } => "Io",
            other => panic!("没想到的错误类型：{other:?}"),
        };
        assert_eq!(actual, expected, "错误分类 {kind:?} 映射不对");
    }
}

#[test]
fn 注入后端后客户端仍可_clone_且_debug_可读() {
    let (provider, _) = FakeProvider::new(Ok("ok"));
    let client = HttpClient::new().set_tls_provider(Box::new(provider)).with_user_agent("测试/1.0");
    let cloned = client.clone();
    let debug = format!("{:?}", cloned);
    assert!(debug.contains("HttpClient"), "{debug}");
    assert!(debug.contains("假后端"), "{debug}");
    assert!(debug.contains("测试/1.0"), "{debug}");
}
