//! P06（TLS Provider 抽象 + SChannel）实现侧独立验收：只走 `zl-net` 公开 API。
//!
//! # 独立性口径
//!
//! 不复用工程师的 `tests/tls_unsupported.rs` 假后端向量；这里自己实现
//! `TlsProvider` / `TlsStream`，用不同的响应构造、`Vec` 形式的多达记录，
//! 并从「错误消息透传」「多次连接」「alpn 可读」等工程师没覆盖的角度切入。
//! 全程不访问外网、不需要真的 TLS 后端。
//!
//! # 安全口子说明
//!
//! `provider_for_local_test()` 会关闭证书校验，**仅在** `#[ignore]` 握手测试里调用。
//! 本文件的「默认客户端不含 TLS 后端」用例从公开 `tls_provider_name()` 证明
//! 默认路径不会自动装上任何 provider（更不会是绕过校验的那个）。

use std::io::{self, Cursor, Read, Write};
use std::sync::{Arc, Mutex};

use zl_net::http::{HttpClient, NetError, Request};
use zl_net::tls::{
    TlsError, TlsErrorKind, TlsProvider, TlsStream, UnsupportedTlsProvider,
    schannel as tls_schannel,
};

// -------------------------------------------------------------- 测试替身

/// 记录每次 `connect` 收到的 `(host, port)`；用 `Vec` 以便验证多次连接。
type Seen = Arc<Mutex<Vec<(String, u16)>>>;

/// QA 自己的假加密流：把一段内存字节当 HTTP 响应读回。
struct QaStream {
    response: Cursor<Vec<u8>>,
    alpn: Option<String>,
}

impl Read for QaStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.response.read(buf)
    }
}

impl Write for QaStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl TlsStream for QaStream {
    fn alpn(&self) -> Option<&str> {
        self.alpn.as_deref()
    }
}

/// QA 自己的假后端：记录 host/port，按配置返回成功响应或某种 TLS 错误。
struct QaProvider {
    body: Option<String>,
    fail_kind: Option<TlsErrorKind>,
    /// 错误文案里嵌一个唯一标记，用于验证消息从 provider 透传到 NetError。
    marker: String,
    seen: Seen,
}

impl QaProvider {
    fn ok(body: &str) -> (QaProvider, Seen) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        (
            QaProvider {
                body: Some(body.to_string()),
                fail_kind: None,
                marker: String::new(),
                seen: Arc::clone(&seen),
            },
            seen,
        )
    }

    fn fail(kind: TlsErrorKind, marker: &str) -> (QaProvider, Seen) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        (
            QaProvider {
                body: None,
                fail_kind: Some(kind),
                marker: marker.to_string(),
                seen: Arc::clone(&seen),
            },
            seen,
        )
    }
}

impl TlsProvider for QaProvider {
    fn connect(&self, host: &str, port: u16) -> Result<Box<dyn TlsStream>, TlsError> {
        self.seen.lock().expect("测试锁未毒化").push((host.to_string(), port));
        if let Some(kind) = &self.fail_kind {
            return Err(TlsError::new(kind.clone(), format!("QA标记-{}", self.marker)));
        }
        let body = self.body.as_deref().unwrap_or("");
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        Ok(Box::new(QaStream {
            response: Cursor::new(response.into_bytes()),
            alpn: Some("h2".to_string()),
        }))
    }

    fn name(&self) -> &'static str {
        "QA假后端"
    }
}

// ------------------------------------------------------------ 未注入 provider

#[test]
fn 未注入provider时_https与wss都报_unsupported且文案含暂不支持_tls() {
    for scheme in ["https", "wss"] {
        let url = format!("{scheme}://example.com/");
        let request = Request::get(&url).expect("URL 应能解析");
        let error = HttpClient::new().send(&request).expect_err("没有后端不能连上");
        assert!(matches!(error, NetError::Unsupported { .. }), "{url} 应报 Unsupported，实际 {error}");
        assert!(error.to_string().contains("暂不支持 TLS"), "{error}");
        assert!(HttpClient::new().tls_provider_name().is_none(), "默认客户端不该装任何后端");
    }
    // 全局 send() 走的也是 HttpClient::new()，同样没有后端。
    let request = Request::get("https://example.com/").expect("URL 应能解析");
    assert!(matches!(zl_net::send(&request), Err(NetError::Unsupported { .. })));
}

// --------------------------------------------------------- host:port 传递

#[test]
fn 假provider注入后_host与port准确传递() {
    let (provider, seen) = QaProvider::ok("加密通道");
    let client = HttpClient::new().set_tls_provider(Box::new(provider));
    assert_eq!(client.tls_provider_name(), Some("QA假后端"));

    // 显式端口。
    let request = Request::get("https://qa.example:9443/secure").expect("URL 应能解析");
    let response = client.send(&request).expect("假后端应返回响应");
    assert!(response.is_success());
    assert_eq!(response.text(), "加密通道");
    assert_eq!(seen.lock().expect("测试锁").as_slice(), &[("qa.example".to_string(), 9443)]);

    // 默认端口 + wss 显式端口：复用同一客户端，应再记录两次。
    let request = Request::get("https://second.example/").expect("URL 应能解析");
    assert!(client.send(&request).is_ok());
    let request = Request::get("wss://chat.example:8443/ws").expect("URL 应能解析");
    assert!(client.send(&request).is_ok());
    assert_eq!(
        seen.lock().expect("测试锁").as_slice(),
        &[
            ("qa.example".to_string(), 9443),
            ("second.example".to_string(), 443),
            ("chat.example".to_string(), 8443),
        ]
    );
}

// ----------------------------------------------------------- 四类错误映射

#[test]
fn 四类tls错误映射成对应网络错误且文案透传() {
    let cases = [
        (TlsErrorKind::Unsupported, "unsupported-marker", "Unsupported"),
        (TlsErrorKind::Io, "io-marker", "Io"),
        (TlsErrorKind::Handshake, "handshake-marker", "Connect"),
        (TlsErrorKind::Certificate, "certificate-marker", "Connect"),
    ];
    for (kind, marker, expected) in cases {
        let (provider, _) = QaProvider::fail(kind.clone(), marker);
        let client = HttpClient::new().set_tls_provider(Box::new(provider));
        let request = Request::get("https://qa.example:7777/").expect("URL 应能解析");
        let error = client.send(&request).expect_err("假后端必须报错");
        let actual = match &error {
            NetError::Unsupported { message } => {
                assert!(message.contains(marker), "文案应透传：{message}");
                "Unsupported"
            }
            NetError::Io { message } => {
                assert!(message.contains(marker), "文案应透传：{message}");
                "Io"
            }
            NetError::Connect { address, message } => {
                assert_eq!(address, "qa.example:7777", "地址应带 host:port");
                assert!(message.contains(marker), "文案应透传：{message}");
                "Connect"
            }
            other => panic!("没想到的错误类型：{other:?}"),
        };
        assert_eq!(actual, expected, "错误分类 {kind:?} 映射不对");
    }
}

// ---------------------------------------------------------------- Clone 保持

#[test]
fn 注入provider后_client_clone仍共享同一后端且可用() {
    let (provider, seen) = QaProvider::ok("克隆通道");
    let original = HttpClient::new().set_tls_provider(Box::new(provider));
    let cloned = original.clone();

    // clone 出来的实例名字一致，Debug 也能读出后端。
    assert_eq!(cloned.tls_provider_name(), original.tls_provider_name());
    let debug = format!("{:?}", cloned);
    assert!(debug.contains("QA假后端"), "{debug}");

    // 两个实例都能发请求，且共享同一后端（seen 记到两次）。
    let request = Request::get("https://qa.example/one").expect("URL 应能解析");
    assert_eq!(original.send(&request).expect("原实例").text(), "克隆通道");
    let request = Request::get("https://qa.example/two").expect("URL 应能解析");
    assert_eq!(cloned.send(&request).expect("克隆实例").text(), "克隆通道");
    assert_eq!(seen.lock().expect("测试锁").len(), 2, "clone 应共享同一后端");
}

// ------------------------------------------------------ 公开 trait 可读细节

#[test]
fn 假provider的alpn与name经公开trait可读() {
    let (provider, _) = QaProvider::ok("alpn 探测");
    assert_eq!(provider.name(), "QA假后端");
    let mut stream = provider.connect("qa.example", 443).expect("连接应成功");
    assert_eq!(stream.alpn(), Some("h2"), "alpn 应经 TlsStream 公开 trait 可读");
    // 流可读写。
    assert_eq!(stream.write(b"GET / HTTP/1.1\r\n").expect("写"), 16);
    stream.flush().expect("flush");
}

#[test]
fn tls错误构造与中文短名可读() {
    let error = TlsError::unsupported("QA未安装后端");
    assert_eq!(error.kind, TlsErrorKind::Unsupported);
    assert_eq!(error.message, "QA未安装后端");
    assert!(!error.to_string().contains("暂不支持 TLS"), "自定义消息不该被塞进固定文案");
    assert!(error.to_string().contains("QA未安装后端"));

    for kind in [
        TlsErrorKind::Unsupported,
        TlsErrorKind::Handshake,
        TlsErrorKind::Certificate,
        TlsErrorKind::Io,
    ] {
        assert!(!kind.as_str().is_empty(), "{kind:?} 应有中文短名");
    }
    // 空提供者的公开行为。
    let empty = UnsupportedTlsProvider;
    let error = empty.connect("qa.example", 443).err().expect("空提供者必须报错");
    assert_eq!(error.kind, TlsErrorKind::Unsupported);
    assert!(error.message.contains("暂不支持 TLS"));
}

// ------------------------------------------------------ 平台后端 / 安全口子

#[test]
fn schannel后端在非windows上返回_unsupported() {
    // 不写 #[cfg] 平台分支：按公开 name() 运行时判定，Windows 上跳过连接、
    // 非 Windows 上断言安全 stub 恒报 Unsupported（架构 §9.9）。
    let provider = tls_schannel::provider();
    if provider.name() == "不支持" {
        let error = provider.connect("localhost", 443).err().expect("安全 stub 应恒报错");
        assert_eq!(error.kind, TlsErrorKind::Unsupported, "{error}");
        assert!(error.message.contains("暂不支持 TLS"), "{error}");
    } else {
        assert_eq!(provider.name(), "SChannel", "Windows 上后端名应正确");
        // Windows 上不去连真实主机，只验证构造成功。
    }
}

#[test]
fn 安全口子for_local_test不进入默认provider() {
    // 默认客户端不装任何后端，因此绝不会自动装上「关闭证书校验」的那个。
    let client = HttpClient::new();
    assert!(client.tls_provider_name().is_none(), "默认客户端不该有 provider");
    let request = Request::get("https://qa.example/").expect("URL 应能解析");
    assert!(
        matches!(client.send(&request), Err(NetError::Unsupported { .. })),
        "默认路径必须报 Unsupported，说明没走绕过校验的 provider"
    );

    // 测试口子只会显式构造出 Box，且名字与生产 provider 一致（都是 SChannel 或
    // 非 Windows 的「不支持」）；它不会改变「默认客户端无后端」这一事实。
    let test_provider = tls_schannel::provider_for_local_test();
    let prod_provider = tls_schannel::provider();
    assert_eq!(test_provider.name(), prod_provider.name(), "名字不区分，但仅显式调用才产生");
    let client = HttpClient::new().set_tls_provider(test_provider);
    assert!(client.tls_provider_name().is_some(), "只有显式注入才会装上后端");
}
