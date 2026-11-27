#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! 网络上下文的存储层：Cookie、HTTP 缓存与 HSTS。
//!
//! 这三个存储都是**每个网络上下文一份**，彼此之间没有任何共享状态
//! （架构 §2.7 的 N-A1 隔离要求）：Cookie 读写只经过 [`CookieStore`]，
//! 缓存只经过 [`CacheStore`]，两个上下文之间看不到对方的任何数据。

pub mod store;

pub use store::{CacheStore, CachedResponse, CookieStore, HstsStore};
