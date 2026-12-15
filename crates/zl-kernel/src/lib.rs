#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! Zhulong（烛龙）内核雏形 + M5 任务内核。
//!
//! 这一层是「内核层」的最里圈：它回答三个老问题——谁在用、用什么身份访问
//! 网络、怎么把一个地址变成一份文档；M5 起还回答一个新问题——**任务怎么跑**。
//!
//! # 分层
//!
//! ```text
//! zl-kernel（内核层）
//!   ├── zl-sched / zl-task（L4：步执行器与任务模型）
//!   ├── zl-engine / zl-text（渲染产物与文本引擎）
//!   ├── zl-netctx / zl-net（存储层与纯函数网络层）
//!   ├── zl-principal（主体身份、权限与审批）
//!   └── zl-platform（平台抽象层：路径与 file: URL 的转换）
//! ```
//!
//! 平台差异一律由 [`zl_platform`] 承担；本 crate 里**不出现**任何
//! `cfg(target_os = …)` 分支，也不直接读平台环境变量。

pub mod events;
pub mod headless;
pub mod kb_bridge;
pub mod kernel;
mod r#loop;
pub mod loader;
pub mod page_registry;
pub mod script_host;
pub mod semantic;
pub mod takeover;
pub mod wasm_bridge;

pub use events::KernelEvent;
pub use headless::{HeadlessOutcome, HeadlessRenderer, VisualRequest};
// M7 批次 C：快照入知识库的桥接器。
pub use kb_bridge::{KbAccess, KbBridge};
pub use kernel::{Kernel, KernelConfig, KernelError, TaskFilter, TaskSummary, TaskView};
pub use loader::{resolve_url, DocumentLoader, LoadError, LoadedDocument};
// 一期共享页面：页面句柄、身份、登记簿与「开窗前准备好但未登记」的页面。
pub use kernel::PreparedPage;
pub use page_registry::{
    PageError, PageId, PageIdentity, PageRecord, PageRegistry, SharedPage, SharedPageExt,
};
// M6：脚本会话对外只暴露状态与事件缓冲，内核侧不出现引擎类型。
pub use script_host::{
    push_script_timeline, ScriptDispatcher, ScriptSession, ScriptStatus,
};
// M7：语义快照只读句柄与语义执行器由内核统一转出。
pub use semantic::SemanticExecutor;
pub use zl_semantic::SemanticSnapshot;
// DOM 路径步骤由 zl-dom 定义，这里原样转出，避免上层为调用页面工具多依赖一层。
pub use zl_dom::{NodeId, PathStep};

// 任务内核的常用类型从数据层原样转出，上层不必为了拿一个类型就多依赖一个 crate。
pub use zl_sched::{SchedError, StepContext, StepReport};
pub use zl_task::{
    export_task, Action, DocId, Document, DocumentEntry, FailReason, Goal, Mode, NodeRef, Step,
    StepEvent, Task, TaskExport, TaskId, TaskSpec, TaskState, TimelineKind, Trigger, Usage,
};

// 时钟只有一个定义（在存储层 `zl-netctx`），内核层**原样转出**，
// 这样 `zl_kernel::Clock` 仍然可用，但全仓只有一份 trait 与实现。
pub use zl_netctx::{Clock, FixedClock, NetworkContextId, SystemClock};
// 字符集入口原样转出：上层复用 zl-net 解码器而不新增直接依赖（D-221）。
pub use zl_net::{decode, decode_content_type, parse_charset};
