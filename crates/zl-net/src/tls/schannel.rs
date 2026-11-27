#![forbid(unsafe_code)]
//! SChannel 适配器：零 `unsafe`、零 `extern`，只做类型转换与错误映射。
//!
//! 真正的 FFI 在平台实现层 `zl_platform::schannel`；这里不碰任何系统调用，
//! 因此本文件**不在** `unsafe` 白名单里，也不得出现 `extern` 块。
//! 非 Windows 目标下后端是安全 stub，连接会返回 `Unsupported`。

use std::fmt;
use std::io::{Read, Write};

use zl_platform::schannel::{SchannelProvider, SchannelStream as PlatformStream};
use zl_platform::traits::PlatformError;

use super::{TlsError, TlsErrorKind, TlsProvider, TlsStream};

/// Windows 的 SChannel 提供者。
#[derive(Debug, Clone, Copy)]
pub struct SchannelTlsProvider {
    inner: SchannelProvider,
}

impl SchannelTlsProvider {
    /// 生产入口：由 SChannel 按系统信任链校验服务器证书。
    pub fn new() -> SchannelTlsProvider {
        SchannelTlsProvider { inner: SchannelProvider::new() }
    }

    /// **仅供本地自签证书握手验收**：关闭服务器证书链校验。
    ///
    /// 只给 `#[ignore]` 的手工测试用；生产路径必须走 [`Self::new`]。
    pub fn for_local_test() -> SchannelTlsProvider {
        SchannelTlsProvider { inner: SchannelProvider::for_local_test() }
    }

    /// 把平台错误映射成 TLS 错误分类。
    fn map_error(error: PlatformError) -> TlsError {
        match error {
            PlatformError::Unsupported(message) => TlsError::unsupported(message),
            PlatformError::PermissionDenied(message) => {
                TlsError::new(TlsErrorKind::Handshake, format!("系统拒绝 TLS 连接：{message}"))
            }
            PlatformError::Io(message) => TlsError::new(TlsErrorKind::Io, message),
            PlatformError::Other(message) => {
                let kind = if message.contains("证书") {
                    TlsErrorKind::Certificate
                } else if message.contains("TLS") || message.contains("状态码") {
                    TlsErrorKind::Handshake
                } else {
                    TlsErrorKind::Io
                };
                TlsError::new(kind, message)
            }
        }
    }
}

impl Default for SchannelTlsProvider {
    fn default() -> SchannelTlsProvider {
        SchannelTlsProvider::new()
    }
}

impl TlsProvider for SchannelTlsProvider {
    fn connect(&self, host: &str, port: u16) -> Result<Box<dyn TlsStream>, TlsError> {
        let stream = self.inner.connect(host, port).map_err(Self::map_error)?;
        Ok(Box::new(AdapterStream { inner: stream }))
    }

    fn name(&self) -> &'static str {
        self.inner.name()
    }
}

/// 把平台层的加密流包成网络层的 `TlsStream`。
struct AdapterStream {
    inner: PlatformStream,
}

impl Read for AdapterStream {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.inner.read(buf)
    }
}

impl Write for AdapterStream {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.inner.write(buf)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

impl TlsStream for AdapterStream {
    fn alpn(&self) -> Option<&str> {
        self.inner.alpn()
    }
}

impl fmt::Debug for AdapterStream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SChannelTlsStream")
    }
}

/// 造一个可直接注入 `HttpClient` 的 SChannel 提供者。
pub fn provider() -> Box<dyn TlsProvider> {
    Box::new(SchannelTlsProvider::new())
}

/// 仅供本地自签握手验收，生产路径不要用。
pub fn provider_for_local_test() -> Box<dyn TlsProvider> {
    Box::new(SchannelTlsProvider::for_local_test())
}
