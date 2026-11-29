#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! 网络上下文：存储层 + 上下文对象 + 注册表。
//!
//! 这一层回答三个问题：
//!
//! - **数据存在哪**：Cookie 罐、HTTP 缓存、HSTS 表（[`store`]）——
//!   三者都是**每个网络上下文一份**，彼此之间没有任何共享状态
//!   （架构 §2.7 的 N-A1 隔离要求）。
//! - **请求怎么发**：[`context::NetworkContext`] 是文档发起请求的**唯一入口**，
//!   按「jar → cache → http → 回写」的顺序编排，并负责重定向、流量统计与事件日志。
//! - **谁能用哪个上下文**：[`registry::NetworkContextRegistry`] 管创建 / 销毁 / 克隆，
//!   [`registry::check_bind`] 决定某个主体能不能绑定某个上下文。
//!
//! # 主体层类型的对外路径（裁定 C-02 / C-03 / C-19）
//!
//! [`NetworkContextId`]、[`TaskPolicy`]、[`ElevationPolicy`] 与 [`ApprovalKind`]
//! 的定义已下沉到 `zl-principal`。本文件与 [`context`] / [`registry`] 逐项再导出，
//! 所以这四条对外路径以及 [`check_bind`] / [`decide_bind`] 的签名**完全不变**。

pub mod context;
pub mod log;
pub mod registry;
pub mod store;

pub use context::{
    ClientIdentity, Clock, ContextPolicy, FixedClock, NetworkContext, NetworkContextId, NullObserver,
    PartitionPolicy, ProxyConfig, RequestObserver, SystemClock, TrafficStats, MAX_REDIRECTS,
};
pub use log::{NetEvent, NetEventLog};
pub use registry::{
    check_bind, decide_bind, ApprovalKind, BindDecision, BindError, DenyReason, ElevationPolicy,
    NetworkContextRegistry, RegistryError, TaskPolicy,
};
pub use store::{CacheStore, CachedResponse, CookieStore, HstsStore};
