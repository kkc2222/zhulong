#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! TLS 抽象（P06）：纯逻辑，零 `unsafe`、零 `extern`、零平台分支。
//!
//! HTTP 层只认识这里的两个 trait：[`TlsProvider`] 负责「把一条 TCP 连接
//! 升级成加密连接」，[`TlsStream`] 是升级后的可读可写字节流。具体后端
//! （Windows 的 SChannel、将来可能的 rustls）都实现这两个 trait，
//! 平台选择集中在后端自己的工厂函数里，本模块不做任何 `#[cfg]` 判断。
//!
//! 错误分成四类（[`TlsErrorKind`]）：`Unsupported` 表示**内核没有可用后端**
//! （例如 Linux 本轮），`Handshake` / `Certificate` / `Io` 表示**尝试过但失败**。
//! 前一类会被 HTTP 层映射成「内核暂不支持」，后一类映射成连接失败或 I/O 错误，
//! 两者不能混为一谈。

use std::fmt;
use std::io::{Read, Write};

pub mod schannel;

pub use schannel::{provider, provider_for_local_test, SchannelTlsProvider};

/// 已经完成握手的加密流：HTTP 层只认它，不认任何具体 TLS 实现。
pub trait TlsStream: Read + Write {
    /// 协商出的 ALPN 协议；后端没有协商 ALPN 时返回 `None`。
    fn alpn(&self) -> Option<&str>;
}

/// TLS 握手的错误分类。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TlsErrorKind {
    /// 当前平台 / 当前构建没有可用的 TLS 后端（例如 Linux 本轮）。
    Unsupported,
    /// 握手失败（协议不匹配、版本不兼容等）。
    Handshake,
    /// 底层 I/O 失败。
    Io,
    /// 证书不被接受（链校验失败、主机名不匹配、自签等）。
    Certificate,
}

impl TlsErrorKind {
    /// 用于错误文案的中文短名。
    pub fn as_str(&self) -> &'static str {
        match self {
            TlsErrorKind::Unsupported => "不支持",
            TlsErrorKind::Handshake => "握手失败",
            TlsErrorKind::Io => "I/O 失败",
            TlsErrorKind::Certificate => "证书错误",
        }
    }
}

/// TLS 错误：分类 + 简体中文说明。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TlsError {
    /// 错误分类。
    pub kind: TlsErrorKind,
    /// 简体中文说明。
    pub message: String,
}

impl TlsError {
    /// 造一个带分类的 TLS 错误。
    pub fn new(kind: TlsErrorKind, message: impl Into<String>) -> TlsError {
        TlsError { kind, message: message.into() }
    }

    /// 造一个「平台不支持」错误；文案固定含「暂不支持 TLS」。
    pub fn unsupported(message: impl Into<String>) -> TlsError {
        TlsError::new(TlsErrorKind::Unsupported, message)
    }
}

impl fmt::Display for TlsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "TLS {}：{}", self.kind.as_str(), self.message)
    }
}

impl std::error::Error for TlsError {}

/// TLS 提供者：注入点。
///
/// Windows 由 `zl-net::tls::schannel` 适配器提供 SChannel 后端；
/// 其它平台 / 未装后端时用 [`UnsupportedTlsProvider`]，对应
/// [`TlsErrorKind::Unsupported`]。
pub trait TlsProvider: Send + Sync {
    /// 与 `host:port` 建立 TLS 连接并完成握手。
    fn connect(&self, host: &str, port: u16) -> Result<Box<dyn TlsStream>, TlsError>;

    /// 后端名字，用于日志与错误提示（如「SChannel」「不支持」）。
    fn name(&self) -> &'static str;
}

/// 空提供者：所有连接都返回 [`TlsErrorKind::Unsupported`]。
///
/// 这是 `HttpClient` 未调用 `set_tls_provider` 时的语义——
/// 「内核没有 TLS 后端」与「连接失败」必须分开报，不能伪装成后者。
#[derive(Debug, Clone, Copy, Default)]
pub struct UnsupportedTlsProvider;

impl TlsProvider for UnsupportedTlsProvider {
    fn connect(&self, _host: &str, _port: u16) -> Result<Box<dyn TlsStream>, TlsError> {
        Err(TlsError::unsupported("当前平台暂不支持 TLS：未安装 TLS 后端"))
    }

    fn name(&self) -> &'static str {
        "不支持"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 空提供者返回不支持且文案可读() {
        let provider = UnsupportedTlsProvider;
        let error = provider.connect("example.com", 443).err().expect("空提供者必须报错");
        assert_eq!(error.kind, TlsErrorKind::Unsupported);
        assert!(error.message.contains("暂不支持 TLS"), "{error}");
        assert!(error.to_string().contains("不支持"), "{error}");
        assert_eq!(provider.name(), "不支持");
    }

    #[test]
    fn 错误分类有各自的中文短名() {
        let kinds = [
            TlsErrorKind::Unsupported,
            TlsErrorKind::Handshake,
            TlsErrorKind::Io,
            TlsErrorKind::Certificate,
        ];
        for kind in kinds {
            assert!(!kind.as_str().is_empty());
            let text = TlsError::new(kind.clone(), "说明").to_string();
            assert!(text.contains("TLS"), "{text}");
            assert!(text.contains("说明"), "{text}");
        }
    }
}
