#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! 网络层：URL / MIME / 字符集 / 头部 / Cookie 解析，以及 HTTP/1.1 客户端。
//!
//! 这一层刻意分成两半：
//!
//! - **纯函数部分**（`url`、`mime`、`charset`、`headers`、`cookie`）：没有 I/O，
//!   没有全局状态，纯粹是「字符串进、结构出」，便于写大量单测，也便于将来
//!   放进别的宿主环境里复用。
//! - **有 I/O 的部分**（`http`、`tls`）：`http` 只依赖 `std::net` 与注入的
//!   [`TlsProvider`]，每个请求新建一条连接；`tls` 是零 `unsafe`、零平台
//!   分支的 trait 抽象（P06），SChannel 实现在 `zl-platform` 平台层。
//!
//! 压缩解码复用自研的 `zl-inflate`（零第三方依赖），见 [`zl_inflate`]。
//!
//! `file:` URL 与本地路径的双向转换不在本层：那一层需要知道当前平台的
//! 路径形态（Windows 的盘符与 POSIX 的根目录差别很大），属于平台抽象层
//! `zl-platform::path`（批次 B 的 P04）的职责。本层只负责解析，并把
//! `scheme` / `host` / `path` 三段信息分开保存，不拼成单一字符串。

pub mod charset;
mod gb18030;
pub mod cookie;
pub mod headers;
pub mod http;
pub mod mime;
pub mod tls;
pub mod url;

pub use charset::{
    content_type_charset, decode, decode_checked, decode_content_type, decode_content_type_checked,
    parse_charset, Charset, CharsetError,
};
pub use cookie::{
    build_cookie_header, matching, parse_set_cookie, parse_set_cookie_at, Cookie, SameSite, SetCookie,
};
pub use headers::{parse_headers, Headers};
pub use http::{send, HttpClient, NetError, Request, Response};
pub use mime::MimeType;
pub use tls::{TlsError, TlsErrorKind, TlsProvider, TlsStream, UnsupportedTlsProvider};
pub use url::{parse, resolve_relative, Url, UrlError};
