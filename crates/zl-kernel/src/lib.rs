#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! Zhulong（烛龙）内核雏形。
//!
//! 这一层是「内核层」的最里圈：它不画窗口、不解析 HTML，只回答三个问题——
//!
//! - **谁在用**：主体表（[`kernel::Kernel`] 里的主体表）；
//! - **用什么身份访问网络**：上下文表（网络上下文注册表）；
//! - **怎么把一个地址变成一份文档**：[`loader::DocumentLoader`]。
//!
//! # 分层
//!
//! ```text
//! zl-kernel（内核层）
//!   ├── zl-netctx（存储层：Cookie / 缓存 / HSTS、上下文、注册表）
//!   ├── zl-net（纯函数层：URL / MIME / 字符集 / HTTP 客户端）
//!   ├── zl-principal（主体身份）
//!   └── zl-platform（平台抽象层：路径与 file: URL 的转换）
//! ```
//!
//! 平台差异一律由 [`zl_platform`] 承担；本 crate 里**不出现**任何
//! `cfg(target_os = …)` 分支，也不直接读平台环境变量。

pub mod kernel;
pub mod loader;

pub use kernel::Kernel;
pub use loader::{resolve_url, DocumentLoader, LoadError, LoadedDocument};

// 时钟只有一个定义（在存储层 `zl-netctx`），内核层**原样转出**，
// 这样 `zl_kernel::Clock` 仍然可用，但全仓只有一份 trait 与实现。
//
// 网络上下文 id 由 `zl-netctx` 定义，内核层原样转出，
// 这样上层不必为了拿一个 id 就直接依赖存储层。
pub use zl_netctx::{Clock, FixedClock, NetworkContextId, SystemClock};
