#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! 调度层：就绪队列、配额判定与步执行器。
//!
//! 本 crate 位于 L4，**只依赖** `zl-task` / `zl-principal` / `zl-platform` /
//! `zl-json` / `zl-text` 五项，不依赖 `zl-kernel` / `zl-netctx`。
//! 步执行器通过自定义 [`StepContext`] trait 拿到任务与用量能力，
//! 因此不存在 L4 → L5 的反向依赖（裁定 D-14）。

pub mod queue;
pub mod quota;
pub mod runner;

pub use queue::{ReadyEntry, ReadyQueue};
pub use quota::{QuotaExceeded, QuotaGuard, ResourceMeter, Stage};
pub use runner::{execute_step, SchedError, StepContext, StepReport};
