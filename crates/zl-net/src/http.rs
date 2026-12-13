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
//! **`https` / `wss`**：装了 [`crate::tls::TlsProvider`] 时走注入的加密后端
//! （Windows 的 SChannel）；没装时明确返回 [`NetError::Unsupported`]，
//! 不会伪装成连接失败。**v1 仍不支持**：keep-alive、跟随重定向、代理。
//!
//! # 请求行与请求头在**建连之前**校验
//!
//! 方法名、请求目标（路径加查询）、请求头的名字与值里都不允许出现
//! CR、LF 与其它控制字符；请求目标里还不允许出现空格与非 ASCII 字符。
//! 没有这一层，一个 URL 或一个头值就能塞进第二条请求（请求走私）。
//!
//! URL 层在**解析阶段**就把路径与查询规范化成了百分号编码（裸的空格与
//! 非 ASCII 字符都变成 `%XX`），所以正常解析出来的请求目标一定是合法的
//! ASCII 串。这一层是**纵深防御**：`Url` 的字段是 `pub` 的，手工构造的
//! `Url` 可能绕过解析器，这类请求同样在建连之前被**明确拒绝**，
//! 而不是发出一个畸形的请求行。
//!
//! 这一类错误的变体是 [`NetError::InvalidRequest`]（**调用方错误**，
//! 重试没有意义），不是 [`NetError::InvalidUrl`]——后者只留给 URL 本身
//! 的问题（解析失败、主机为空、端口非法）。
//!
//! # `User-Agent` 的优先级
//!
//! 请求里带了 `User-Agent` 就用请求里的（网络上下文靠这个自定义客户端身份），
//! 没带才用客户端的默认值。
//!
//! # 建立连接这一步是可替换的
//!
//! HTTP 的其余逻辑（写请求、读状态行与头部、按三种口径读体、解压）只关心
//! 「一条可读可写的字节流」，与底下是明文 TCP 还是 TLS 无关。
//! 因此建连被单独抽成 [`HttpClient::open_connection`] 这一个私有入口：
//! P06 已在这里接入 `TlsProvider`——`https` / `wss` 由 provider 建立加密连接，
//! 明文 `http` 仍走 TCP，本模块的其余代码（写请求、读头、读体、解压）不用改。

use std::fmt;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::headers::{parse_headers, Headers};
use crate::tls::{TlsErrorKind, TlsProvider};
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
    ///
    /// 只用于 **URL 本身**的问题：解析失败、主机为空、端口非法。
    /// 「请求本身」不合法（方法名、请求目标、请求头）用
    /// [`NetError::InvalidRequest`]。
    InvalidUrl(String),
    /// 请求本身不合法。
    ///
    /// 属于**调用方错误**：方法名不是 HTTP 记号、请求目标里出现 C0 控制符 /
    /// DEL / 空格 / 非 ASCII 字符、请求头名不是记号、请求头值里出现控制符。
    /// 这类错误**重试没有意义**——换一个地址再试一次，错的地方还是错的。
    InvalidRequest(String),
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
    /// 上下文已经销毁，迟到的请求应当失败。
    Gone {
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
    /// 按架构 §9.2 的口径：错误分三类——**可恢复**（超时，换个时间再试）、
    /// **不可恢复**（I/O、协议、连接失败）、**调用方错误**
    /// （[`NetError::InvalidRequest`]，重试没有意义）。这里只把超时算作
    /// 可恢复。
    pub fn is_recoverable(&self) -> bool {
        matches!(self, NetError::Timeout { .. })
    }

    /// 这个错误是不是「调用方自己写错了请求」。
    ///
    /// 架构 §9.2 的第三类：**调用方错误**。它既不是「网络出问题了」，
    /// 也不是「内核还没这个能力」，所以上层不应当按「换个地址重试」处置——
    /// 该做的是把非法的地方改对。
    pub fn is_caller_error(&self) -> bool {
        matches!(self, NetError::InvalidRequest(_))
    }

    /// 这个错误是不是「内核还没做这个能力」，而不是「尝试了但失败了」。
    ///
    /// 两种错误的处置方式完全不同：前者要换实现或等后续批次，
    /// 后者可以重试或者换个地址。因此这里给出一个明确的判别口径。
    pub fn is_unsupported(&self) -> bool {
        matches!(self, NetError::Unsupported { .. })
    }

    /// 这个错误是不是「上下文已经没了」（迟到的请求）。
    pub fn is_gone(&self) -> bool {
        matches!(self, NetError::Gone { .. })
    }
}

impl std::fmt::Display for NetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidUrl(message) => write!(f, "URL 非法：{message}"),
            Self::InvalidRequest(message) => write!(f, "请求非法：{message}"),
            Self::Dns { host, message } => write!(f, "无法解析主机 {host}：{message}"),
            Self::Connect { address, message } => write!(f, "连接失败 {address}：{message}"),
            Self::Timeout { message } => write!(f, "网络操作超时：{message}"),
            Self::Protocol { message } => write!(f, "HTTP 响应不合法：{message}"),
            Self::Io { message } => write!(f, "网络 I/O 失败：{message}"),
            Self::Unsupported { message } => write!(f, "内核暂不支持这个能力：{message}"),
            Self::Gone { message } => write!(f, "上下文已经失效：{message}"),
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

/// 一条已经建立好的连接：可读、可写。
///
/// 抽成 trait 而不是直接用 `TcpStream`，是因为 TLS（P06）要在建连这一步
/// 接管「握手 + 流」：TLS 连接同样满足「可读可写」，HTTP 的其余逻辑
/// 因此完全不需要感知底层的差别。
trait Connection: Read + Write {}

impl<T: Read + Write + ?Sized> Connection for T {}

/// HTTP 客户端。
#[derive(Clone)]
pub struct HttpClient {
    /// 连接与读写超时。
    timeout: Duration,
    /// 响应体上限。
    max_body: usize,
    /// `User-Agent`。
    user_agent: String,
    /// 是否声明支持压缩。
    accept_encoding: bool,
    /// P06 注入的 TLS 后端；`None` 时 `https` 明确报 Unsupported。
    tls: Option<Arc<dyn TlsProvider>>,
}

impl fmt::Debug for HttpClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HttpClient")
            .field("timeout", &self.timeout)
            .field("max_body", &self.max_body)
            .field("user_agent", &self.user_agent)
            .field("accept_encoding", &self.accept_encoding)
            .field("tls", &self.tls.as_ref().map(|provider| provider.name()))
            .finish()
    }
}

impl Default for HttpClient {
    fn default() -> HttpClient {
        HttpClient {
            timeout: DEFAULT_TIMEOUT,
            max_body: DEFAULT_MAX_BODY,
            user_agent: DEFAULT_USER_AGENT.to_string(),
            accept_encoding: true,
            tls: None,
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

    /// 设置默认的 `User-Agent`。
    ///
    /// 请求里自带 `User-Agent` 时以请求里的为准，这个设置只是默认值。
    pub fn with_user_agent(mut self, user_agent: impl Into<String>) -> HttpClient {
        self.user_agent = user_agent.into();
        self
    }

    /// 注入 TLS 后端；`https` / `wss` 会改由它完成握手与加解密。
    ///
    /// 用 `Arc` 内部保存，保留 `HttpClient` 的 `Clone`；`HttpClient::new()`
    /// 的行为不变（仍未安装后端）。
    pub fn set_tls_provider(mut self, provider: Box<dyn TlsProvider>) -> HttpClient {
        self.tls = Some(Arc::from(provider));
        self
    }

    /// 当前注入的 TLS 后端名字；没有后端时为 `None`。
    pub fn tls_provider_name(&self) -> Option<&'static str> {
        self.tls.as_ref().map(|provider| provider.name())
    }

    /// 发送一个请求并读回响应。
    pub fn send(&self, request: &Request) -> Result<Response, NetError> {
        // 先校验：没有这一层，调用方能通过 `\r\n` 塞进额外的头，
        // 甚至多发一条请求（请求走私）。
        validate_request(request)?;
        let mut stream = self.open_connection(&request.url)?;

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

    /// 建立连接的唯一入口。
    ///
    /// `https` / `wss` 走注入的 [`TlsProvider`]，明文 `http` 走 `TcpStream`；
    /// 「内核没有 TLS 后端」与「连接失败 / 握手失败」是不同错误，绝不混报。
    /// 因为 HTTP 的其余逻辑只依赖 [`Connection`]，替换这一步不会影响
    /// 请求格式、响应解析与解压。
    fn open_connection(&self, url: &Url) -> Result<Box<dyn Connection>, NetError> {
        let secure = url.scheme == "https" || url.scheme == "wss";
        if !secure && url.scheme != "http" {
            return Err(NetError::Unsupported {
                message: format!("不支持的协议：{}", url.scheme),
            });
        }
        let host = url.host.clone();
        if host.is_empty() {
            return Err(NetError::InvalidUrl("缺少主机名".to_string()));
        }
        let port = url.effective_port().unwrap_or(if secure { 443 } else { 80 });

        if secure {
            let Some(provider) = self.tls.as_ref() else {
                return Err(NetError::Unsupported {
                    message: format!(
                        "{} 需要 TLS 加密通道，当前平台暂不支持 TLS：未安装 TLS 后端",
                        url.scheme
                    ),
                });
            };
            let stream = provider.connect(&host, port).map_err(|error| match error.kind {
                TlsErrorKind::Unsupported => NetError::Unsupported { message: error.message },
                TlsErrorKind::Io => NetError::Io { message: error.message },
                TlsErrorKind::Handshake | TlsErrorKind::Certificate => NetError::Connect {
                    address: format!("{host}:{port}"),
                    message: error.message,
                },
            })?;
            return Ok(Box::new(stream));
        }

        let addresses = resolve(&host, port)?;
        let stream = connect(&addresses, self.timeout)?;
        stream
            .set_read_timeout(Some(self.timeout))
            .map_err(|e| io_error("设置读超时", e))?;
        stream
            .set_write_timeout(Some(self.timeout))
            .map_err(|e| io_error("设置写超时", e))?;
        Ok(Box::new(stream))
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

/// 单个候选地址最多等多久再判「这个地址不通」。
///
/// 真实站点通常几百毫秒就连上；一个地址等 30 秒只说明它被挡住了。域名常见
/// 2 条 AAAA + 2 条 A，串行等满 30 秒就是两分钟——窗口看着就像死了。
const CONNECT_PER_ADDRESS: Duration = Duration::from_secs(4);

/// 依次尝试每个地址，返回第一个连上的连接。
///
/// - **IPv4 优先**：桌面机器常常没有可用 IPv6 出口，先试 v6 往往白等一轮；
/// - 每个地址最多等 `min(timeout, 4s)`，总时长仍受 `timeout` 约束；
/// - 全部失败时报最后一条错误，与逐个尝试的旧行为一致。
fn connect(addresses: &[SocketAddr], timeout: Duration) -> Result<TcpStream, NetError> {
    let mut ordered: Vec<SocketAddr> = addresses.to_vec();
    ordered.sort_by_key(|address| address.is_ipv6());
    let per_address = timeout.min(CONNECT_PER_ADDRESS);
    let deadline = Instant::now() + timeout;
    let mut last: Option<(SocketAddr, std::io::Error)> = None;
    for address in &ordered {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        match TcpStream::connect_timeout(address, per_address.min(left)) {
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

/// 校验一个请求：方法、请求目标与请求头里都不能有非法字符。
///
/// 没有这一层，调用方就能通过 `\r\n` 往请求里塞进额外的头，
/// 甚至多发一条请求（请求走私）。这里统一在**建连之前**拒绝，
/// 这样不合法的请求根本不会出现在网络上。
///
/// 口径：
///
/// - 方法名必须是 HTTP 记号（token），因此天然不含空格与控制字符。
/// - 请求目标（路径加查询）里不允许 C0 控制符、DEL、空格与非 ASCII 字符：
///   请求行里出现这些字符就是畸形请求。
/// - 请求头的名字必须是记号；值里不允许 C0 控制符与 DEL（值里**可以**有空格）。
fn validate_request(request: &Request) -> Result<(), NetError> {
    if !is_token(&request.method) {
        return Err(NetError::InvalidRequest(format!("请求方法不合法：{}", request.method)));
    }
    let target = request.url.path_and_query();
    if let Some(ch) = find_illegal_target_char(&target) {
        return Err(NetError::InvalidRequest(format!("请求目标里不能出现{}", describe_char(ch))));
    }
    for (name, value) in request.headers.iter() {
        if !is_token(name) {
            return Err(NetError::InvalidRequest(format!("请求头名不合法：{name}")));
        }
        if let Some(ch) = find_illegal_header_char(value) {
            return Err(NetError::InvalidRequest(format!("请求头 {name} 的值里不能出现{}", describe_char(ch))));
        }
    }
    Ok(())
}

/// 请求目标里第一个不允许出现的字符。
///
/// 请求行必须全是 ASCII 的可见字符（空格也不行）。URL 层在**解析阶段**
/// 就把路径与查询规范化成了百分号编码，所以正常解析出来的请求目标一定是
/// 合法的；这里是**纵深防御**——`Url` 的字段是 `pub` 的，手工构造的
/// `Url` 可能绕过解析器，这类请求同样在建连之前被挡住。
fn find_illegal_target_char(target: &str) -> Option<char> {
    target.chars().find(|ch| {
        let code = *ch as u32;
        code <= 0x1f || code >= 0x7f || *ch == ' '
    })
}

/// 请求头的值里第一个不允许出现的字符。
///
/// 值里可以有空格，但不能有控制字符（C0 与 DEL）——否则就能换行塞进新的头。
fn find_illegal_header_char(value: &str) -> Option<char> {
    value.chars().find(|ch| {
        let code = *ch as u32;
        code <= 0x1f || code == 0x7f
    })
}

/// 描述一个不允许出现的字符。
///
/// 控制字符不原样写进错误消息（错误消息本身也可能被打印到日志里），
/// 改成说清楚是哪个码位。
fn describe_char(ch: char) -> String {
    let code = ch as u32;
    if code <= 0x1f {
        return format!("控制字符 0x{code:02X}");
    }
    if code == 0x7f {
        return "控制字符 0x7F".to_string();
    }
    if ch == ' ' {
        return "空格".to_string();
    }
    format!("非 ASCII 字符 U+{code:04X}")
}

/// 是不是合法的 HTTP 记号（token）。
///
/// RFC 7230 §3.2.6：`!#$%&'*+-.^_`|~` + 数字 + 字母。
fn is_token(text: &str) -> bool {
    !text.is_empty()
        && text.bytes().all(|byte| {
            byte.is_ascii_alphanumeric()
                || matches!(
                    byte,
                    b'!' | b'#'
                        | b'$'
                        | b'%'
                        | b'&'
                        | b'\''
                        | b'*'
                        | b'+'
                        | b'-'
                        | b'.'
                        | b'^'
                        | b'_'
                        | b'`'
                        | b'|'
                        | b'~'
                )
        })
}

/// 拼出请求头。
fn build_request_head(request: &Request, user_agent: &str, accept_encoding: bool) -> String {
    let mut head = String::with_capacity(256);
    head.push_str(&request.method);
    head.push(' ');
    head.push_str(&request.url.path_and_query());
    head.push_str(" HTTP/1.1\r\n");
    head.push_str(&format!("Host: {}\r\n", request.url.host_port()));
    // `User-Agent` 的优先级：请求里带了就用请求里的。
    // 这样网络上下文可以自定义「客户端身份」，而没带的时候用客户端默认值。
    match request.headers.get("User-Agent") {
        Some(value) => head.push_str(&format!("User-Agent: {value}\r\n")),
        None => head.push_str(&format!("User-Agent: {user_agent}\r\n")),
    }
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
fn read_response_head<R: Read>(reader: &mut BufReader<R>) -> Result<(u16, String, Headers), NetError> {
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
fn read_body<R: Read>(reader: &mut BufReader<R>, headers: &Headers, max_body: usize) -> Result<Vec<u8>, NetError> {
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
    // 多读一个字节用来判断「超上限」；`max_body` 取 `usize::MAX` 时不能溢出。
    let limit = (max_body as u64).saturating_add(1);
    let read = reader
        .by_ref()
        .take(limit)
        .read_to_end(&mut body)
        .map_err(|e| io_error("读取响应体", e))?;
    if read > max_body {
        return Err(NetError::BodyTooLarge { limit: max_body });
    }
    Ok(body)
}

/// 读 `chunked` 编码的响应体。
fn read_chunked<R: Read>(reader: &mut BufReader<R>, max_body: usize) -> Result<Vec<u8>, NetError> {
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
        // 「暂不支持」与「连接失败」是两种不同的错误。
        assert!(error.is_unsupported());
        assert!(!error.is_recoverable());
    }

    #[test]
    fn unsupported_protocol_is_reported_as_unsupported() {
        let request = Request::get("ftp://example.com/").expect("URL 应当能解析");
        let error = HttpClient::new().send(&request).unwrap_err();
        assert!(matches!(error, NetError::Unsupported { .. }), "实际是：{error}");
        assert!(error.is_unsupported());
        assert!(error.to_string().contains("ftp"), "{error}");
    }

    #[test]
    fn timeout_is_recoverable() {
        assert!(NetError::Timeout { message: "x".into() }.is_recoverable());
        assert!(!NetError::Io { message: "x".into() }.is_recoverable());
    }

    #[test]
    fn request_target_rejects_control_characters() {
        let mut request = Request::get("http://example.com/a").expect("URL 应当能解析");
        // 绕过解析器直接改字段：URL 层会把 CR/LF 编码成 %0D/%0A，
        // 这里要验的是「手工构造的目标同样被挡住」。
        request.url.path = "/a\r\nX-Injected: 1".to_string();
        let error = validate_request(&request).unwrap_err();
        assert!(matches!(error, NetError::InvalidRequest(_)));
        assert!(error.to_string().contains("控制字符"), "{error}");
    }

    #[test]
    fn request_target_rejects_space_and_non_ascii() {
        let mut request = Request::get("http://example.com/a").expect("URL 应当能解析");
        request.url.path = "/a b".to_string();
        let error = validate_request(&request).unwrap_err();
        assert!(matches!(error, NetError::InvalidRequest(_)));
        assert!(error.to_string().contains("空格"), "{error}");

        let mut request = Request::get("http://example.com/a").expect("URL 应当能解析");
        request.url.path = "/中文".to_string();
        let error = validate_request(&request).unwrap_err();
        assert!(matches!(error, NetError::InvalidRequest(_)));
        assert!(error.to_string().contains("非 ASCII"), "{error}");
    }

    #[test]
    fn url_layer_encodes_the_request_target() {
        // URL 层在解析阶段就把空格与非 ASCII 字符编码掉了，
        // 所以正常解析出来的请求目标一定是合法的 ASCII 串。
        let request = Request::get("http://example.com/a b?q=中").expect("URL 应当能解析");
        assert_eq!(request.url.path_and_query(), "/a%20b?q=%E4%B8%AD");
        assert!(validate_request(&request).is_ok(), "编码过的请求目标应当合法");
    }

    #[test]
    fn invalid_request_is_a_caller_error() {
        let error = NetError::InvalidRequest("请求方法不合法：GET /x".to_string());
        assert!(error.is_caller_error());
        assert!(!error.is_recoverable(), "调用方错误不该被当成可恢复");
        assert!(!error.is_unsupported());
        assert!(error.to_string().contains("请求非法"), "{error}");
    }

    #[test]
    fn header_value_rejects_control_characters() {
        let request = Request::get("http://example.com/")
            .expect("URL 应当能解析")
            .with_header("X-Test", "a\r\nX-Injected: 1");
        let error = validate_request(&request).unwrap_err();
        assert!(matches!(error, NetError::InvalidRequest(_)));
        assert!(error.to_string().contains("控制字符"), "{error}");
    }

    #[test]
    fn header_value_may_contain_spaces() {
        let request = Request::get("http://example.com/")
            .expect("URL 应当能解析")
            .with_header("X-Test", "两个 词");
        assert!(validate_request(&request).is_ok(), "头值里可以有空格：{request:?}");
    }

    #[test]
    fn header_name_must_be_a_token() {
        let mut request = Request::get("http://example.com/").expect("URL 应当能解析");
        request.headers.append("X Bad", "1");
        let error = validate_request(&request).unwrap_err();
        assert!(matches!(error, NetError::InvalidRequest(_)));
    }

    #[test]
    fn method_must_be_a_token() {
        let mut request = Request::get("http://example.com/").expect("URL 应当能解析");
        request.method = "GET /x HTTP/1.1\r\nX: 1".to_string();
        let error = validate_request(&request).unwrap_err();
        assert!(matches!(error, NetError::InvalidRequest(_)));
    }

    #[test]
    fn request_user_agent_wins_over_client_default() {
        let request = Request::get("http://example.com/")
            .expect("URL 应当能解析")
            .with_header("User-Agent", "Mine/1.0");
        let head = build_request_head(&request, "Default/1.0", false);
        assert!(head.contains("User-Agent: Mine/1.0\r\n"), "{head}");
        assert_eq!(head.matches("User-Agent:").count(), 1, "不能写两遍：{head}");
    }

    #[test]
    fn client_user_agent_is_used_when_request_has_none() {
        let request = Request::get("http://example.com/").expect("URL 应当能解析");
        let head = build_request_head(&request, "Default/1.0", false);
        assert!(head.contains("User-Agent: Default/1.0\r\n"), "{head}");
    }
}
