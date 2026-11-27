#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! 文档加载器：把一个 URL 变成一份文档。
//!
//! # 支持的协议
//!
//! - **`file:`**：本地文件。路径转换走平台抽象层 [`zl_platform::path`]，
//!   内核层**不自己拼盘符**（架构 §7.10 的 P04）。
//! - **`http:`**：明文 HTTP。请求**必须**经过一个网络上下文
//!   （[`zl_netctx::context::NetworkContext`]），这样 Cookie、缓存、
//!   重定向与流量统计都在上下文里编排，不会绕过隔离。
//!
//! # 错误分类
//!
//! [`LoadError`] 把「不支持」与「失败」分开：
//!
//! - [`LoadError::UnsupportedScheme`]：协议内核根本不认；
//! - [`LoadError::Unsupported`]：协议认识，但当前内核没有对应实现
//!   （例如还没有 TLS 时的 `https:`）；
//! - [`LoadError::Io`]：本地文件读不到；
//! - [`LoadError::Network`]：请求发出去了但失败了。

use std::path::{Path, PathBuf};

use zl_net::http::{HttpClient, NetError, Request};
use zl_netctx::context::{NetworkContext, NullObserver};

use zl_platform::path::{file_url_to_path, path_to_file_url};

/// 加载出来的一份文档。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedDocument {
    /// 文档的字节内容。
    pub bytes: Vec<u8>,
    /// 最终地址：跟随过重定向时是重定向之后的那个。
    pub final_url: String,
    /// 内容类型（`text/html` 之类）。
    pub content_type: String,
}

impl LoadedDocument {
    /// 文档是不是 HTML。
    pub fn is_html(&self) -> bool {
        self.content_type.starts_with("text/html")
            || self.content_type.starts_with("application/xhtml+xml")
    }
}

/// 加载失败的原因。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadError {
    /// 内核不认识的协议。
    UnsupportedScheme {
        /// 协议名。
        scheme: String,
        /// 原始地址。
        url: String,
    },
    /// 协议认识，但当前内核没有对应的实现（例如还没有 TLS）。
    Unsupported {
        /// 原始地址。
        url: String,
        /// 原因。
        message: String,
    },
    /// 本地文件读不到。
    Io {
        /// 文件路径。
        path: PathBuf,
        /// 原因。
        message: String,
    },
    /// 网络请求失败。
    Network {
        /// 原始地址。
        url: String,
        /// 原因。
        message: String,
    },
}

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnsupportedScheme { scheme, url } => {
                write!(f, "暂不支持的协议：{scheme}（{url}）")
            }
            Self::Unsupported { url, message } => {
                write!(f, "暂不支持加载 {url}：{message}")
            }
            Self::Io { path, message } => {
                write!(f, "无法读取 {}：{message}", path.display())
            }
            Self::Network { url, message } => {
                write!(f, "无法加载 {url}：{message}")
            }
        }
    }
}

impl std::error::Error for LoadError {}

/// 文档加载器。
///
/// 加载器本身**不持有**任何会话状态：Cookie 与缓存都在调用方给的那个
/// [`NetworkContext`] 里，因此「谁发的请求」决定了「带不带 Cookie」。
#[derive(Debug, Clone, Default)]
pub struct DocumentLoader {
    /// HTTP 客户端（由网络上下文实际使用，这里只作为默认值的来源）。
    client: HttpClient,
}

impl DocumentLoader {
    /// 新建一个加载器。
    pub fn new() -> DocumentLoader {
        DocumentLoader { client: HttpClient::new() }
    }

    /// 用自己的 HTTP 客户端。
    ///
    /// 注意：**网络请求仍然由网络上下文发出**，这里的客户端只影响
    /// 没有上下文的场合（例如将来直接探测服务器）。
    pub fn with_client(client: HttpClient) -> DocumentLoader {
        DocumentLoader { client }
    }

    /// 加载器自带的 HTTP 客户端。
    pub fn client(&self) -> &HttpClient {
        &self.client
    }

    /// 加载一个 URL。
    ///
    /// `file:` 不需要网络上下文（本地文件不走网络）；
    /// `http:` **必须**经过上下文，这样 Cookie 与缓存的隔离才成立。
    pub fn load(
        &self,
        context: &mut NetworkContext,
        url: &str,
    ) -> Result<LoadedDocument, LoadError> {
        let scheme = scheme_of(url);
        match scheme.as_str() {
            "file" => self.load_file(url),
            "http" | "https" => self.load_http(context, url),
            other => Err(LoadError::UnsupportedScheme { scheme: other.to_string(), url: url.to_string() }),
        }
    }

    /// 加载一个 `file:` URL（不需要网络上下文）。
    ///
    /// 路径转换走平台抽象层 [`zl_platform::path`]，内核层不自己拼盘符。
    pub fn load_file_url(&self, url: &str) -> Result<LoadedDocument, LoadError> {
        let path = file_url_to_path(url)
            .map_err(|e| LoadError::Io { path: PathBuf::from(url), message: e.to_string() })?;
        self.load_path(&path)
    }

    /// 加载一个本地文件（`file:` URL 或普通路径）。
    pub fn load_path(&self, path: &Path) -> Result<LoadedDocument, LoadError> {
        let bytes = std::fs::read(path).map_err(|e| LoadError::Io { path: path.to_path_buf(), message: e.to_string() })?;
        let final_url = match path_to_file_url(path) {
            Ok(url) => url,
            // 相对路径变不成 `file:` URL，就退回路径文本本身。
            Err(_) => path.to_string_lossy().into_owned(),
        };
        Ok(LoadedDocument { bytes, final_url, content_type: guess_content_type(path) })
    }

    /// 加载一个 `file:` URL。
    fn load_file(&self, url: &str) -> Result<LoadedDocument, LoadError> {
        self.load_file_url(url)
    }

    /// 加载一个 `http:` / `https:` 地址（经过网络上下文）。
    fn load_http(
        &self,
        context: &mut NetworkContext,
        url: &str,
    ) -> Result<LoadedDocument, LoadError> {
        let request = Request::get(url)
            .map_err(|e| LoadError::Network { url: url.to_string(), message: e.to_string() })?;
        let response = context
            .request(&request, &mut NullObserver)
            .map_err(|error| match error {
                // 「内核还没有这个能力」与「请求失败了」必须分开报。
                NetError::Unsupported { message } => LoadError::Unsupported { url: url.to_string(), message },
                other => LoadError::Network { url: url.to_string(), message: other.to_string() },
            })?;
        let content_type = response
            .headers
            .get("Content-Type")
            .unwrap_or("text/html")
            .to_string();
        Ok(LoadedDocument { bytes: response.body, final_url: response.url.to_string(), content_type })
    }
}

/// 相对链接的解析：把 `href` 相对于 `base` 解析成一个绝对 URL。
///
/// 解析不出来（`base` 不是合法 URL、`href` 是 `javascript:` 之类）时返回 `None`。
pub fn resolve_url(base: &str, href: &str) -> Option<String> {
    let base_url = zl_net::url::parse(base).ok()?;
    let resolved = zl_net::url::resolve_relative(&base_url, href).ok()?;
    Some(resolved.to_string())
}

/// 取出一个 URL 的协议名（小写）。
///
/// 只有符合「字母开头 + 字母数字加号点横线」且**至少两个字符**的才算协议：
/// 单个字母要留给 Windows 盘符，因此 `C:/a/b` 不是协议。
fn scheme_of(url: &str) -> String {
    let Some((scheme, _rest)) = url.split_once(':') else {
        return String::new();
    };
    if scheme.len() < 2 {
        return String::new();
    }
    let mut chars = scheme.chars();
    let first = chars.next();
    let rest_ok = chars.all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '+' | '-' | '.'));
    match first {
        Some(ch) if ch.is_ascii_alphabetic() && rest_ok => scheme.to_ascii_lowercase(),
        _ => String::new(),
    }
}

/// 按扩展名猜内容类型。
///
/// 只覆盖网页与常见静态资源；猜不到就是 `application/octet-stream`。
fn guess_content_type(path: &Path) -> String {
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let mime = match extension.as_str() {
        "html" | "htm" => "text/html",
        "xhtml" => "application/xhtml+xml",
        "css" => "text/css",
        "js" | "mjs" => "text/javascript",
        "json" => "application/json",
        "txt" => "text/plain",
        "md" => "text/markdown",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "pdf" => "application/pdf",
        _ => "application/octet-stream",
    };
    mime.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 协议名能被认出来() {
        assert_eq!(scheme_of("http://a/b"), "http");
        assert_eq!(scheme_of("HTTPS://a/b"), "https");
        assert_eq!(scheme_of("file:///a/b"), "file");
        assert_eq!(scheme_of("/a/b"), "");
        assert_eq!(scheme_of("C:/a/b"), "", "盘符不是协议");
    }

    #[test]
    fn 内容类型按扩展名猜() {
        assert_eq!(guess_content_type(Path::new("a.html")), "text/html");
        assert_eq!(guess_content_type(Path::new("a.HTML")), "text/html");
        assert_eq!(guess_content_type(Path::new("a.css")), "text/css");
        assert_eq!(guess_content_type(Path::new("a.unknown")), "application/octet-stream");
        assert_eq!(guess_content_type(Path::new("a")), "application/octet-stream");
    }
}
