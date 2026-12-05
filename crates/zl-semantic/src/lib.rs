#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! M7 语义层：快照 v1、规则提取、模板与模型闸门。
//!
//! 规则路径（`extract`）是纯函数：不读时钟、不读环境变量、不做 I/O；
//! 只有显式注入模型时经 [`ModelGate`] 调用 [`LanguageModel`](model::LanguageModel)。
//! 所有条目都带定位与隐藏标注（D-22），标题另带 `title_locator`（D-27）。
//!
//! # 约定
//!
//! - 零第三方依赖，JSON 一律走 `zl_json::Value` 的插入序对象；
//! - `extract` 对畸形 DOM/样式/URL 一律容错，不 panic、不返回 `Err`；
//! - `apply_template` 的 `ExtractError` 只是「需要布局」的升级信号（D-23），不是运行错误；
//! - `NoModel` 下三个模型调用点零请求、零时间线（D-24）。

pub mod extract;
pub mod locator;
pub mod model;
pub mod snapshot;

pub use extract::{
    apply_template, apply_template_report, apply_template_with, extract, extract_with_context,
    extract_with_model, from_task_template, ExtractError, ExtractOptions, ExtractTemplate, FieldAttr,
    FieldKind, TemplateField,
};
pub use locator::{locate, NodeLocator, PathStep};
pub use model::{
    FakeModel, ModelError, ModelGate, ModelOutcome, ModelPurpose, ModelRequest, ModelResponse, NoModel,
};
pub use snapshot::{
    Block, BlockKind, DocRef, ExtraRecord, Field, Form, Heading, HiddenReason, Image, Landmark, Link, Provenance,
    SemanticSnapshot, Source, Table, Visibility,
};
