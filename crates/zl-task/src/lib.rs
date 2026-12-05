#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! 任务模型：ID、配额、状态机、任务对象、步与动作。
//!
//! 这是「以任务为对象」的内核数据层：一个 [`Task`] 装着一个主体要达成的目标、
//! 绑定的网络上下文、资源配额、状态与时间线。本 crate **不含渲染算法**
//! （裁定 C-04）：所有产物类型一律从 `zl_engine` 取，公共 API 只暴露句柄。
//!
//! # 依赖边界
//!
//! 只依赖 `zl-json` / `zl-principal` / `zl-engine` / `zl-text` 四个 crate。
//! `NetworkContextId` / `TaskPolicy` / `ApprovalId` / `ApprovalKind`
//! 都来自 `zl-principal`，不依赖 `zl-netctx`，避免成环。

pub mod action;
pub mod budget;
pub mod document;
pub mod extractor;
pub mod export;
pub mod id;
pub mod level;
pub mod render_need;
pub mod state;
pub mod step;
pub mod task;
pub mod timeline;

pub use action::{classify, Action, ActionClass};
pub use budget::{Budget, QuotaKind, Usage};
pub use document::{Document, DocumentError, GeometryView, LevelChange};
pub use export::{export_task, Artifact, ArtifactKind, ExportError, ExportFile, TaskExport};
pub use id::{DocId, IdAllocator, TaskId};
pub use level::{ElevationReason, Mode, RenderLevel};
pub use render_need::{render_need, should_suggest_headless, RenderNeed};
pub use state::{transition, FailReason, InvalidTransition, TaskState, Trigger};
pub use step::{ExtractTemplate, Step, StepEvent, TemplateField};
pub use task::{DocumentEntry, Goal, NodeRef, StepGuard, Task, TaskError, TaskSpec, TimelinePolicy};
pub use timeline::{Timeline, TimelineEvent, TimelineKind};

/// 审批 ID 的定义在主体层；这里只做再导出，避免两处同名类型。
pub use zl_principal::ApprovalId;
