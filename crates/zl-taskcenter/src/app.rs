//! 任务中心应用（Rust 控制器模型）。

use zl_engine::{Canvas, Color, StyledDocument, Viewport};
use zl_kernel::Kernel;
use zl_platform::Event;
use zl_principal::ApprovalOutcome;
use zl_text::TextEngine;

use crate::actions::{hit_action, UiAction};
use crate::html::render_html_with_snapshots;
use crate::semantic::SemanticPanelSnapshot;
use crate::view::TaskCenterView;

/// 任务中心页面固定视口（快照基线也用它）。
pub const VIEWPORT: Viewport = Viewport { width: 1000.0, height: 1400.0 };

/// 任务中心应用控制器。
pub struct TaskCenterApp {
    /// 当前视图模型。
    view: TaskCenterView,
    /// 当前整页 HTML。
    html: String,
    /// 当前整页的解析 + 样式文档（命中测试用）。
    styled: StyledDocument,
    /// 最新语义快照（U-06：私有持有，不改 `TaskCenterView` 形状）。
    snapshots: Vec<SemanticPanelSnapshot>,
}

impl std::fmt::Debug for TaskCenterApp {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("TaskCenterApp")
            .field("view", &self.view)
            .field("html_len", &self.html.len())
            .finish_non_exhaustive()
    }
}

impl TaskCenterApp {
    /// 从内核当前状态构造应用。
    pub fn new(kernel: &Kernel) -> TaskCenterApp {
        let view = TaskCenterView::from_kernel(kernel);
        let snapshots = collect_snapshots(kernel);
        let html = render_html_with_snapshots(&view, &snapshots);
        let styled = StyledDocument::load(html.as_bytes(), VIEWPORT);
        TaskCenterApp { view, html, styled, snapshots }
    }

    /// 当前整页 HTML。
    pub fn html(&self) -> &str {
        &self.html
    }

    /// 当前视图模型（只读）。
    pub fn view(&self) -> &TaskCenterView {
        &self.view
    }

    /// 当前语义面板快照（只读）。
    pub fn snapshots(&self) -> &[SemanticPanelSnapshot] {
        &self.snapshots
    }

    /// 处理一个窗口事件。
    ///
    /// 无论内核调用成败，都**重新生成整页 HTML** 并重新解析、布局，保证画面
    /// 与内核状态一致；M5 不接增量 API。
    pub fn on_event(&mut self, kernel: &mut Kernel, event: &Event) -> Option<UiAction> {
        let Event::MouseDown { x, y } = *event else { return None };
        let actor = self.view.actor(kernel);
        let action = {
            let layout = self.styled.ensure_layout(&zl_text::BitmapFont);
            let hit = self.styled.hit_test(&layout, x, y, (0.0, 0.0))?;
            hit_action(self.styled.dom(), hit.node)?
        };
        match &action {
            UiAction::Approve { approval } => {
                let _ = kernel.decide(actor, *approval, ApprovalOutcome::Approved);
            }
            UiAction::Reject { approval } => {
                let _ = kernel.decide(actor, *approval, ApprovalOutcome::Rejected);
            }
            UiAction::Pause { task } => {
                let _ = kernel.pause_task(actor, *task);
            }
            UiAction::Cancel { task } => {
                let _ = kernel.cancel_task(actor, *task);
            }
            UiAction::Select { task } => {
                self.view.select(kernel, *task);
                self.html = render_html_with_snapshots(&self.view, &self.snapshots);
                self.styled = StyledDocument::load(self.html.as_bytes(), VIEWPORT);
                return Some(action);
            }
            UiAction::Filter { kind, value } => {
                let filter = match kind {
                    crate::actions::FilterKind::State => zl_kernel::TaskFilter {
                        state: parse_state(value),
                        ..zl_kernel::TaskFilter::default()
                    },
                    crate::actions::FilterKind::Principal => zl_kernel::TaskFilter {
                        name: value.clone(),
                        ..zl_kernel::TaskFilter::default()
                    },
                    crate::actions::FilterKind::Mode => zl_kernel::TaskFilter {
                        mode: parse_mode(value),
                        ..zl_kernel::TaskFilter::default()
                    },
                };
                self.view.filter(kernel, filter);
                self.html = render_html_with_snapshots(&self.view, &self.snapshots);
                self.styled = StyledDocument::load(self.html.as_bytes(), VIEWPORT);
                return Some(action);
            }
            UiAction::Export { .. } | UiAction::ExportAll | UiAction::Takeover { .. } => {}
        }
        self.refresh(kernel);
        Some(action)
    }

    /// 按内核当前状态重建整页（全量重排，不用增量）。
    pub fn refresh(&mut self, kernel: &Kernel) {
        self.view = TaskCenterView::from_kernel(kernel);
        self.snapshots = collect_snapshots(kernel);
        self.html = render_html_with_snapshots(&self.view, &self.snapshots);
        self.styled = StyledDocument::load(self.html.as_bytes(), VIEWPORT);
    }

    /// 当前整页的画布（每次调用都是全量布局 + 绘制）。
    pub fn canvas(&self, text: &dyn TextEngine) -> Canvas {
        let layout = self.styled.ensure_layout(text);
        let mut canvas = Canvas::new(VIEWPORT.width as usize, VIEWPORT.height as usize);
        self.styled.paint(
            &layout,
            &mut canvas,
            (0.0, 0.0),
            text,
            Color::WHITE,
        );
        canvas
    }

    /// 找到某个 `data-action` 节点的中心坐标（测试与外壳命中模拟用）。
    pub fn action_center(&self, action: &str) -> Option<(f32, f32)> {
        let layout = self.styled.ensure_layout(&zl_text::BitmapFont);
        let target = self
            .styled
            .dom()
            .descendants(self.styled.dom().document())
            .find(|&node| self.styled.dom().attr(node, "data-action") == Some(action))?;
        let fragments = layout.fragments();
        let fragment = fragments.iter().find(|fragment| fragment.node == Some(target))?;
        Some((fragment.rect.x + fragment.rect.width / 2.0, fragment.rect.y + fragment.rect.height / 2.0))
    }
}

/// 从内核读取全部最新语义快照，投影为面板视图模型。
fn collect_snapshots(kernel: &Kernel) -> Vec<SemanticPanelSnapshot> {
    kernel
        .semantic_snapshots()
        .into_iter()
        .map(|(_, _, snapshot)| SemanticPanelSnapshot::from_snapshot(snapshot))
        .collect()
}

fn parse_state(value: &str) -> Option<zl_task::TaskState> {
    match value {
        "运行中" => Some(zl_task::TaskState::Running),
        "排队中" => Some(zl_task::TaskState::Queued),
        "已完成" => Some(zl_task::TaskState::Succeeded),
        "待审批" => Some(zl_task::TaskState::WaitingApproval),
        "已失败" => Some(zl_task::TaskState::Failed),
        "已暂停" => Some(zl_task::TaskState::Paused),
        "已取消" => Some(zl_task::TaskState::Cancelled),
        "已拒绝" => Some(zl_task::TaskState::Rejected),
        _ => None,
    }
}

fn parse_mode(value: &str) -> Option<zl_task::Mode> {
    match value {
        "GUI" => Some(zl_task::Mode::Gui),
        "Headless" => Some(zl_task::Mode::Headless),
        "Semantic" => Some(zl_task::Mode::Semantic),
        _ => None,
    }
}
