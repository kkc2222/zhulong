#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! 语义知识库（G12–G14）：schema 校验、追加式 JSONL、索引重建、查询与鉴权。
//!
//! 依赖边界按设计 §3.2：`zl-kb → zl-semantic → zl-task`。`Source` 直接复用
//! `zl_semantic::Source`，保证语义快照与知识库记录共用同一份回链口径（U-02）。
//! 数据根由调用方经 `zl_platform::data_dir()`（D-20）解析后传进来，本 crate
//! 自己不读环境变量，便于测试把数据写到隔离目录。

pub mod error;
pub mod index;
pub mod namespace;
pub mod query;
pub mod record;
pub mod schema;
pub mod store;

pub use error::KbError;
pub use index::Index;
pub use namespace::{authorize, export_dir, jsonl_path, valid_name, KbCap, Namespace};
pub use query::{Query, QueryOp, QueryPredicate};
pub use record::{Record, RecordId, RecordInput, RecordState};
pub use schema::{validate, FieldKind, FieldSpec, Migration, MigrationFn, MigrationReport, Schema};
pub use store::{fields_of, KnowledgeBase};
