#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! 网络层：URL / MIME / 字符集 / 头部 / Cookie 解析，以及 HTTP/1.1 客户端。
//!
//! 这一层刻意分成两半：
//!
//! - **纯函数部分**（`url`、`mime`、`charset`、`headers`、`cookie`）：没有 I/O，
//!   没有全局状态，纯粹是「字符串进、结构出」，便于写大量单测，也便于将来
//!   放进别的宿主环境里复用。
//! - **有 I/O 的部分**（`http`）：只依赖 `std::net`，每个请求新建一条连接。
//!
//! 压缩解码复用自研的 `zl-inflate`（零第三方依赖），见 [`zl_inflate`]。

pub mod charset;
pub mod cookie;
pub mod headers;
pub mod http;
pub mod mime;
pub mod url;

pub use charset::{decode, decode_content_type, parse_charset, Charset};
pub use cookie::{
    build_cookie_header, matching, parse_set_cookie, parse_set_cookie_at, Cookie, SameSite, SetCookie,
};
pub use headers::{parse_headers, Headers};
pub use http::{send, HttpClient, NetError, Request, Response};
pub use mime::MimeType;
pub use url::{parse, resolve_relative, Url, UrlError};
