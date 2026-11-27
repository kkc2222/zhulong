#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! HTTP/1.1 客户端。
//!
//! v1 的口径：
//!
//! - **每个请求新建一条连接**（请求里带 `Connection: close`），不做 keep-alive。
//! - 必需头：`Host` 与 `Connection: close`；另外默认带 `User-Agent`、`Accept`、
//!   `Accept-Encoding: gzip, deflate`。
//! - 响应体有三种长度口径：`Content-Length`、`chunked`、
//!   **既没有 `Content-Length` 也没有 `chunked`（读到连接关闭为止）**。
//! - `Content-Encoding: gzip` 与 `deflate` 会自动解压（`deflate` 先按 zlib 试，
//!   再按裸 deflate 试，兼容实现不一致的服务器）。
//! - DNS 走 `std::net::ToSocketAddrs`。
//! - 超时、连接被拒绝、协议错误都返回结构化的 [`NetError`]，不会 panic。
//!
//! **v1 不支持**：TLS（`https` 会返回 [`NetError::Unsupported`]）、keep-alive、
//! 自动跟随重定向、代理。

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::time::Duration;

use crate::headers::{parse_headers, Headers};
use crate::url::Url;

/// 默认的连接与读写超时。
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);
/// 默认的响应体上限（解压前）。
pub const DEFAULT_MAX_BODY: usize = 32 * 1024 * 1024;
/// 默认的 `User-Agent`。
pub const DEFAULT_USER_AGENT: &str = "Zhulong/0.1";

/// 网络层错误。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NetError {
    /// URL 非法。
    InvalidUrl(String),
    /// DNS 解析失败。
    Dns {
        /// 主机名。
        host: String,
        /// 原因。
        message: String,
    },
    /// 连接失败。
    Connect {
        /// 目标地址。
        address: String,
        /// 原因。
        message: String,
    },
    /// 超时。
    Timeout {
        /// 说明。
        message: String,
    },
    /// 响应不符合 HTTP/1.1。
    Protocol {
        /// 说明。
        message: String,
    },
    /// I/O 失败。
    Io {
        /// 说明。
        message: String,
    },
    /// 用到了还没实现的能力（例如 `https`）。
    Unsupported {
        /// 说明。
        message: String,
    },
    /// 响应体超过上限。
    BodyTooLarge {
        /// 上限。
        limit: usize,
    },
}

impl NetError {
    /// 这个错误是不是可恢复的。
    ///
    /// 按架构 §9.2 的口径：超时是可恢复的，其余（I/O、协议、连接失败）不可恢复。
    pub fn is_recoverable(&self) -> bool {
        matches!(self, NetError::Timeout { .. })
    }
}

impl std::fmt::Display for NetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidUrl(message) => write!(f, "URL 非法：{message}"),
            Self::Dns { host, message } => write!(f, "无法解析主机 {host}：{message}"),
            Self::Connect { address, message } => write!(f, "无法连接 {address}：{message}"),
            Self::Timeout { message } => write!(f, "网络操作超时：{message}"),
            Self::Protocol { message } => write!(f, "HTTP 响应不合法：{message}"),
            Self::Io { message } => write!(f, "网络 I/O 失败：{message}"),
            Self::Unsupported { message } => write!(f, "暂不支持：{message}"),
            Self::BodyTooLarge { limit } => write!(f, "响应体超过上限 {limit} 字节"),
        }
    }
}

impl std::error::Error for NetError {}

/// 一个 HTTP 请求。
#[derive(Debug, Clone)]
pub struct Request {
    /// 方法名（大写）。
    pub method: String,
    /// 目标 URL。
    pub url: Url,
    /// 请求头。
    pub headers: Headers,
    /// 请求体；`None` 表示没有请求体。
    pub body: Option<Vec<u8>>,
}

impl Request {
    /// 新建一个 GET 请求。
    pub fn get(url: &str) -> Result<Request, NetError> {
        Ok(Request {
            method: "GET".to_string(),
            url: crate::url::parse(url).map_err(|e| NetError::InvalidUrl(e.to_string()))?,
            headers: Headers::new(),
            body: None,
        })
    }

    /// 新建一个 POST 请求。
    pub fn post(url: &str, body: Vec<u8>) -> Result<Request, NetError> {
        Ok(Request {
            method: "POST".to_string(),
            url: crate::url::parse(url).map_err(|e| NetError::InvalidUrl(e.to_string()))?,
            headers: Headers::new(),
            body: Some(body),
        })
    }

    /// 追加一个请求头，返回自身以便链式调用。
    pub fn with_header(mut self, name: &str, value: &str) -> Request {
        self.headers.append(name, value);
        self
    }

    /// 请求体；没有请求体时是空切片。
    pub fn body_bytes(&self) -> &[u8] {
        self.body.as_deref().unwrap_or(&[])
    }
}

/// 一个 HTTP 响应。
#[derive(Debug, Clone)]
pub struct Response {
    /// 状态码。
    pub status: u16,
    /// 原因短语。
    pub reason: String,
    /// 响应头。
    pub headers: Headers,
    /// 响应体（已经按 `Content-Encoding` 解压）。
    pub body: Vec<u8>,
    /// 最终 URL。v1 不跟随重定向，所以就是请求的 URL。
    pub url: Url,
}

impl Response {
    /// 是不是 2xx。
    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }

    /// 按 `Content-Type` 里的字符集把响应体解码成文本。
    pub fn text(&self) -> String {
        let content_type = self.headers.get("Content-Type").unwrap_or("");
        crate::charset::decode_content_type(content_type, &self.body)
    }
}

/// HTTP 客户端。
#[derive(Debug, Clone)]
pub struct HttpClient {
    /// 连接与读写超时。
    timeout: Duration,
    /// 响应体上限。
    max_body: usize,
    /// `User-Agent`。
    user_agent: String,
    /// 是否声明支持压缩。
    accept_encoding: bool,
}

impl Default for HttpClient {
    fn default() -> HttpClient {
        HttpClient {
            timeout: DEFAULT_TIMEOUT,
            max_body: DEFAULT_MAX_BODY,
            user_agent: DEFAULT_USER_AGENT.to_string(),
            accept_encoding: true,
        }
    }
}

impl HttpClient {
    /// 新建一个客户端（默认超时 30 秒，响应体上限 32 MiB）。
    pub fn new() -> HttpClient {
        HttpClient::default()
    }

    /// 设置超时。
    pub fn with_timeout(mut self, timeout: Duration) -> HttpClient {
        self.timeout = timeout;
        self
    }

    /// 设置响应体上限。
    pub fn with_max_body(mut self, max_body: usize) -> HttpClient {
        self.max_body = max_body;
        self
    }

    /// 发送一个请求并读回响应。
    pub fn send(&self, request: &Request) -> Result<Response, NetError> {
        if request.url.scheme == "https" || request.url.scheme == "wss" {
            return Err(NetError::Unsupported {
                message: "https 需要 TLS，M3 批次 C 才会实现".to_string(),
            });
        }
        if request.url.scheme != "http" {
            return Err(NetError::Unsupported {
                message: format!("不支持的协议：{}", request.url.scheme),
            });
        }
        let host = request.url.host.clone();
        if host.is_empty() {
            return Err(NetError::InvalidUrl("缺少主机名".to_string()));
        }
        let port = request.url.effective_port().unwrap_or(80);

        let addresses = resolve(&host, port)?;
        let mut stream = connect(&addresses, self.timeout)?;
        stream
            .set_read_timeout(Some(self.timeout))
            .map_err(|e| io_error("设置读超时", e))?;
        stream
            .set_write_timeout(Some(self.timeout))
            .map_err(|e| io_error("设置写超时", e))?;

        let head = build_request_head(request, &self.user_agent, self.accept_encoding);
        stream
            .write_all(head.as_bytes())
            .map_err(|e| io_error("发送请求头", e))?;
        let body = request.body_bytes();
        if !body.is_empty() {
            stream.write_all(body).map_err(|e| io_error("发送请求体", e))?;
        }
        stream.flush().map_err(|e| io_error("发送请求", e))?;

        let mut reader = BufReader::new(stream);
        let (status, reason, headers) = read_response_head(&mut reader)?;
        let raw_body = read_body(&mut reader, &headers, self.max_body)?;
        let body = decode_body(&headers, raw_body, self.max_body)?;

        Ok(Response { status, reason, headers, body, url: request.url.clone() })
    }
}

/// 用默认客户端发一个请求。
pub fn send(request: &Request) -> Result<Response, NetError> {
    HttpClient::new().send(request)
}

/// 解析主机名。
fn resolve(host: &str, port: u16) -> Result<Vec<SocketAddr>, NetError> {
    let addresses: Vec<SocketAddr> = (host, port)
        .to_socket_addrs()
        .map_err(|e| NetError::Dns { host: host.to_string(), message: e.to_string() })?
        .collect();
    if addresses.is_empty() {
        return Err(NetError::Dns {
            host: host.to_string(),
            message: "没有解析到任何地址".to_string(),
        });
    }
    Ok(addresses)
}

/// 依次尝试每个地址，返回第一个连上的连接。
fn connect(addresses: &[SocketAddr], timeout: Duration) -> Result<TcpStream, NetError> {
    let mut last: Option<(SocketAddr, std::io::Error)> = None;
    for address in addresses {
        match TcpStream::connect_timeout(address, timeout) {
            Ok(stream) => return Ok(stream),
            Err(error) => last = Some((*address, error)),
        }
    }
    match last {
        Some((address, error)) => Err(NetError::Connect {
            address: address.to_string(),
            message: error.to_string(),
        }),
        None => Err(NetError::Connect {
            address: "（空）".to_string(),
            message: "没有可用的地址".to_string(),
        }),
    }
}

/// 拼出请求头。
fn build_request_head(request: &Request, user_agent: &str, accept_encoding: bool) -> String {
    let mut head = String::with_capacity(256);
    head.push_str(&request.method);
    head.push(' ');
    head.push_str(&request.url.path_and_query());
    head.push_str(" HTTP/1.1\r\n");
    head.push_str(&format!("Host: {}\r\n", request.url.host_port()));
    head.push_str(&format!("User-Agent: {user_agent}\r\n"));
    head.push_str("Accept: */*\r\n");
    if accept_encoding {
        head.push_str("Accept-Encoding: gzip, deflate\r\n");
    }
    // v1 每个请求一条连接。
    head.push_str("Connection: close\r\n");
    for (name, value) in request.headers.iter() {
        if is_managed_header(name) {
            continue;
        }
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    if let Some(body) = &request.body {
        head.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    head.push_str("\r\n");
    head
}

/// 这些头由客户端自己写，不允许调用方覆盖。
fn is_managed_header(name: &str) -> bool {
    name.eq_ignore_ascii_case("host")
        || name.eq_ignore_ascii_case("connection")
        || name.eq_ignore_ascii_case("content-length")
        || name.eq_ignore_ascii_case("user-agent")
        || name.eq_ignore_ascii_case("accept")
        || name.eq_ignore_ascii_case("accept-encoding")
}

/// 读状态行与头部。
fn read_response_head(reader: &mut BufReader<TcpStream>) -> Result<(u16, String, Headers), NetError> {
    let mut status_line = String::new();
    let read = reader.read_line(&mut status_line).map_err(|e| io_error("读取状态行", e))?;
    if read == 0 {
        return Err(NetError::Protocol { message: "连接上没有响应".to_string() });
    }
    let status_line = status_line.trim_end_matches(['\r', '\n']);
    let mut parts = status_line.splitn(3, ' ');
    let version = parts.next().unwrap_or("");
    if !version.starts_with("HTTP/1.") {
        return Err(NetError::Protocol {
            message: format!("不是 HTTP/1.x 响应：{status_line}"),
        });
    }
    let status: u16 = parts
        .next()
        .and_then(|text| text.parse().ok())
        .ok_or_else(|| NetError::Protocol { message: format!("状态码不合法：{status_line}") })?;
    let reason = parts.next().unwrap_or("").trim().to_string();

    let mut head = String::new();
    loop {
        let mut line = String::new();
        let read = reader.read_line(&mut line).map_err(|e| io_error("读取响应头", e))?;
        if read == 0 {
            break;
        }
        let line = line.trim_end_matches(['\r', '\n']);
        if line.is_empty() {
            break;
        }
        head.push_str(line);
        head.push('\n');
    }
    Ok((status, reason, parse_headers(&head)))
}

/// 按三种口径之一读出响应体。
fn read_body(reader: &mut BufReader<TcpStream>, headers: &Headers, max_body: usize) -> Result<Vec<u8>, NetError> {
    let chunked = headers
        .get_all("Transfer-Encoding")
        .iter()
        .any(|value| value.to_ascii_lowercase().contains("chunked"));
    if chunked {
        return read_chunked(reader, max_body);
    }
    if let Some(length) = headers.get("Content-Length") {
        let length: usize = length
            .trim()
            .parse()
            .map_err(|_| NetError::Protocol { message: format!("Content-Length 不合法：{length}") })?;
        if length > max_body {
            return Err(NetError::BodyTooLarge { limit: max_body });
        }
        let mut body = vec![0u8; length];
        reader.read_exact(&mut body).map_err(|e| io_error("读取响应体", e))?;
        return Ok(body);
    }
    // 既没有 Content-Length 也没有 chunked：读到连接关闭为止。
    let mut body = Vec::new();
    let read = reader
        .by_ref()
        .take(max_body as u64 + 1)
        .read_to_end(&mut body)
        .map_err(|e| io_error("读取响应体", e))?;
    if read > max_body {
        return Err(NetError::BodyTooLarge { limit: max_body });
    }
    Ok(body)
}

/// 读 `chunked` 编码的响应体。
fn read_chunked(reader: &mut BufReader<TcpStream>, max_body: usize) -> Result<Vec<u8>, NetError> {
    let mut body = Vec::new();
    loop {
        let mut line = String::new();
        let read = reader.read_line(&mut line).map_err(|e| io_error("读取分块长度", e))?;
        if read == 0 {
            return Err(NetError::Protocol { message: "chunked 响应被截断".to_string() });
        }
        let size_text = line.trim();
        let size_text = size_text.split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(size_text, 16).map_err(|_| NetError::Protocol {
            message: format!("分块长度不合法：{size_text}"),
        })?;
        if size == 0 {
            // 读掉 trailer 部分（通常是空的）。
            loop {
                let mut trailer = String::new();
                let read = reader.read_line(&mut trailer).map_err(|e| io_error("读取分块尾部", e))?;
                if read == 0 || trailer.trim().is_empty() {
                    break;
                }
            }
            return Ok(body);
        }
        if body.len().saturating_add(size) > max_body {
            return Err(NetError::BodyTooLarge { limit: max_body });
        }
        let start = body.len();
        body.resize(start + size, 0);
        reader.read_exact(&mut body[start..]).map_err(|e| io_error("读取分块内容", e))?;
        let mut tail = [0u8; 2];
        reader.read_exact(&mut tail).map_err(|e| io_error("读取分块结尾", e))?;
    }
}

/// 按 `Content-Encoding` 解压响应体。
fn decode_body(headers: &Headers, body: Vec<u8>, max_body: usize) -> Result<Vec<u8>, NetError> {
    let encoding = headers
        .get("Content-Encoding")
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    match encoding.as_str() {
        "" | "identity" => Ok(body),
        "gzip" => zl_inflate::gunzip(&body, max_body)
            .map_err(|e| NetError::Protocol { message: format!("gzip 解压失败：{e}") }),
        "deflate" => {
            // 服务器实现不一致：先按 zlib 封装试，再按裸 deflate 试。
            match zl_inflate::zlib_decompress(&body, max_body) {
                Ok(out) => Ok(out),
                Err(_) => zl_inflate::inflate(&body, max_body).map_err(|e| NetError::Protocol {
                    message: format!("deflate 解压失败：{e}"),
                }),
            }
        }
        other => Err(NetError::Unsupported {
            message: format!("不支持的 Content-Encoding：{other}"),
        }),
    }
}

/// 把 I/O 错误翻译成 [`NetError`]。
fn io_error(context: &str, error: std::io::Error) -> NetError {
    match error.kind() {
        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock => {
            NetError::Timeout { message: format!("{context}：超过了超时时间") }
        }
        _ => NetError::Io { message: format!("{context}：{error}") },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_request_head() {
        let request = Request::get("http://example.com/a?b=1").expect("URL 应当能解析");
        let head = build_request_head(&request, "Test/1.0", true);
        assert!(head.starts_with("GET /a?b=1 HTTP/1.1\r\n"));
        assert!(head.contains("Host: example.com\r\n"));
        assert!(head.contains("Connection: close\r\n"));
        assert!(head.contains("Accept-Encoding: gzip, deflate\r\n"));
        assert!(head.ends_with("\r\n\r\n"));
    }

    #[test]
    fn managed_headers_cannot_be_overridden() {
        let request = Request::get("http://example.com/")
            .expect("URL 应当能解析")
            .with_header("Host", "evil.com")
            .with_header("X-Ok", "1");
        let head = build_request_head(&request, "Test/1.0", false);
        assert_eq!(head.matches("Host:").count(), 1);
        assert!(head.contains("Host: example.com\r\n"));
        assert!(head.contains("X-Ok: 1\r\n"));
    }

    #[test]
    fn post_adds_content_length() {
        let request = Request::post("http://example.com/", b"hi".to_vec()).expect("URL 应当能解析");
        let head = build_request_head(&request, "Test/1.0", false);
        assert!(head.contains("Content-Length: 2\r\n"));
        assert!(head.starts_with("POST / HTTP/1.1\r\n"));
    }

    #[test]
    fn https_is_not_supported_yet() {
        let request = Request::get("https://example.com/").expect("URL 应当能解析");
        let error = HttpClient::new().send(&request).unwrap_err();
        assert!(matches!(error, NetError::Unsupported { .. }));
        assert!(error.to_string().contains("TLS"));
    }

    #[test]
    fn timeout_is_recoverable() {
        assert!(NetError::Timeout { message: "x".into() }.is_recoverable());
        assert!(!NetError::Io { message: "x".into() }.is_recoverable());
    }
}
