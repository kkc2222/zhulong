#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! M7 语义层：快照 v1 的数据模型与 DOM 回链定位。
//!
//! 本批（T01）只交付基础类型：九分组快照、固定键序的 [`SemanticSnapshot::to_json`]、
//! 以及 [`NodeLocator`] 定位。规则提取、模板与模型闸门属于后续批次，
//! 但它们需要的字段在本版快照中已全部预留，避免 v1 数据结构漂移。
//!
//! # 约定
//!
//! - 零第三方依赖，JSON 一律走 `zl_json::Value` 的插入序对象；
//! - 所有条目都带定位与隐藏标注（D-22），标题另带 `title_locator`（D-27）；
//! - 纯数据层不读时钟、不读环境变量、不做 I/O。

pub mod locator;
pub mod snapshot;

pub use locator::{locate, NodeLocator, PathStep};
pub use snapshot::{
    Block, BlockKind, DocRef, ExtraRecord, Field, Form, Heading, HiddenReason, Image, Landmark, Link, Provenance,
    SemanticSnapshot, Source, Table, Visibility,
};
