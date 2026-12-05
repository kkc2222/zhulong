#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! 语义知识库包骨架（批次 A / T01）。
//!
//! 本批只登记 workspace 依赖与 crate 护栏（零第三方依赖、禁止 `unsafe`）。
//! `Record` / `Schema` / `Namespace` / 追加式存储与查询属于 G12–G14，
//! 由批次 C 的 T04 实现；此处不提前放置占位类型，避免与后续真实现重复。
//!
//! 依赖边界按设计 §3.2：路径解析留在内核与 CLI 侧，统一经
//! `zl_platform::data_dir()`（D-20），本 crate 不直接读环境变量。
