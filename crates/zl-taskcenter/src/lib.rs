#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! 任务中心（E17）：Rust 控制器模型的最小版。
//!
//! 页面由内核状态生成 HTML，再由内核自己的解析器 / 布局 / 绘制链路渲染；
//! 页面里没有脚本，所有动作都经 [`actions::hit_action`] 映射成 [`UiAction`]，
//! 再由 [`app::TaskCenterApp`] 调用内核。M5 不接增量 API，每次事件整页重排。

pub mod actions;
pub mod app;
pub mod html;
pub mod semantic;
pub mod view;

pub use actions::{hit_action, UiAction};
pub use app::TaskCenterApp;
pub use html::{render_html, render_html_with_snapshots};
pub use semantic::{PanelGroup, PanelRow, SemanticPanelSnapshot, SourceView};
pub use view::{
    FooterAction, SemanticPanelState, TaskCenterView, TaskDetail, TaskRow, TimelineRow,
};
