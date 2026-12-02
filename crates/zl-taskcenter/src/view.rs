//! 任务中心视图模型（从内核状态生成，不含 HTML）。

use zl_kernel::{Kernel, TaskFilter, TaskState};
use zl_principal::{ApprovalId, PrincipalId};
use zl_task::{TaskId, TimelineKind};

/// 时间线面板的一行。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimelineRow {
    /// 事件序号。
    pub seq: u64,
    /// 事件类型的中文名。
    pub kind: String,
    /// 相对时刻的可读描述。
    pub at: String,
    /// 事件摘要。
    pub summary: String,
}

/// 详情面板（M5 只展示文字，不含语义产物）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskDetail {
    /// 任务标识。
    pub task_id: TaskId,
    /// 任务名。
    pub name: String,
    /// 网络上下文说明。
    pub context_line: String,
    /// 时间线行。
    pub timeline: Vec<TimelineRow>,
}

/// 语义面板状态（M5 只有明确的空态）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SemanticPanelState {
    /// 空态：必须有可读文案，不能留白。
    Empty {
        /// 空态说明。
        message: String,
    },
}

/// 底部操作按钮。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FooterAction {
    /// 对应的界面动作名。
    pub action: String,
    /// 中文按钮文案。
    pub label: String,
    /// 目标任务（导出全部时为空）。
    pub task: Option<TaskId>,
    /// 是否禁用。
    pub disabled: bool,
    /// 禁用原因（启用时为空）。
    pub disabled_reason: String,
}

/// 任务列表的一行。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskRow {
    /// 任务标识。
    pub task_id: TaskId,
    /// 「人」/「AI」/「程序」。
    pub principal_label: String,
    /// 「GUI」/「Headless」/「Semantic」。
    pub mode_label: String,
    /// 固定八词之一。
    pub state_label: String,
    /// 任务名。
    pub name: String,
    /// 进度描述。
    pub progress: String,
    /// 仅待审批行有审批 ID。
    pub approval: Option<ApprovalId>,
}

/// 任务中心整页视图模型。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskCenterView {
    /// 任务列表。
    pub rows: Vec<TaskRow>,
    /// 详情（没有选中任务时为 `None`）。
    pub detail: Option<TaskDetail>,
    /// 当前过滤条件。
    pub filter: TaskFilter,
    /// 语义面板（M5 恒为空态）。
    pub semantic_panel: SemanticPanelState,
    /// 时间线行。
    pub timeline: Vec<TimelineRow>,
    /// 底部操作。
    pub footer: Vec<FooterAction>,
}

impl TaskCenterView {
    /// 从内核状态生成视图；行顺序固定为任务 ID 升序。
    pub fn from_kernel(kernel: &Kernel) -> TaskCenterView {
        let summaries = kernel.tasks(&TaskFilter::default());
        let rows: Vec<TaskRow> = summaries
            .iter()
            .map(|summary| {
                let approval = kernel.pending_approval(summary.id);
                let progress = kernel
                    .task(summary.id)
                    .map(|view| format!("{} 条事件", view.task.timeline.len()))
                    .unwrap_or_else(|| "0 条事件".to_string());
                TaskRow {
                    task_id: summary.id,
                    principal_label: kernel
                        .principal(summary.principal)
                        .map(|principal| principal.kind.label().to_string())
                        .unwrap_or_else(|| "人".to_string()),
                    mode_label: summary.mode.label().to_string(),
                    state_label: state_word(summary.state).to_string(),
                    name: summary.name.clone(),
                    progress,
                    approval,
                }
            })
            .collect();
        // 行内审批必须在列表里闭环：默认不进入详情面板，也不展开时间线。
        let detail = None;
        let timeline = Vec::new();
        let footer = rows.first().map(footer_for).unwrap_or_default();
        TaskCenterView {
            rows,
            detail,
            filter: TaskFilter::default(),
            semantic_panel: SemanticPanelState::Empty {
                message: "语义结果将在后续里程碑提供，当前没有可显示的内容。".to_string(),
            },
            timeline,
            footer,
        }
    }

    /// 选中一行，重算详情与时间线（不改变任务状态）。
    pub fn select(&mut self, kernel: &Kernel, id: TaskId) {
        let Some(detail) = self.rows.iter().find(|row| row.task_id == id) else { return };
        self.detail = Some(build_detail(kernel, id));
        self.timeline = self.detail.as_ref().map(|item| item.timeline.clone()).unwrap_or_default();
        self.footer = footer_for(detail);
    }

    /// 按条件过滤任务行（内核状态的只读投影，不改内核）。
    pub fn filter(&mut self, kernel: &Kernel, filter: TaskFilter) {
        self.filter = filter.clone();
        let summaries = kernel.tasks(&filter);
        self.rows = summaries
            .iter()
            .map(|summary| TaskRow {
                task_id: summary.id,
                principal_label: kernel
                    .principal(summary.principal)
                    .map(|principal| principal.kind.label().to_string())
                    .unwrap_or_else(|| "人".to_string()),
                mode_label: summary.mode.label().to_string(),
                state_label: state_word(summary.state).to_string(),
                name: summary.name.clone(),
                progress: kernel
                    .task(summary.id)
                    .map(|view| format!("{} 条事件", view.task.timeline.len()))
                    .unwrap_or_else(|| "0 条事件".to_string()),
                approval: kernel.pending_approval(summary.id),
            })
            .collect();
        self.detail = self.rows.first().map(|row| build_detail(kernel, row.task_id));
        self.timeline = self.detail.as_ref().map(|item| item.timeline.clone()).unwrap_or_default();
        self.footer = self.rows.first().map(footer_for).unwrap_or_default();
    }

    /// 第一位人主体的 ID；任务中心所有动作都以它的身份调用内核。
    pub fn actor(&self, kernel: &Kernel) -> PrincipalId {
        let _ = self;
        kernel
            .principals()
            .iter()
            .find(|principal| principal.kind == zl_principal::PrincipalKind::Human)
            .map(|principal| principal.id)
            .unwrap_or(PrincipalId::HUMAN)
    }
}

/// M5 任务中心固定使用八个中文状态词。
fn state_word(state: TaskState) -> &'static str {
    match state {
        TaskState::Created | TaskState::Queued => "排队中",
        TaskState::Running => "运行中",
        TaskState::WaitingApproval | TaskState::WaitingForInput => "待审批",
        TaskState::Paused => "已暂停",
        TaskState::Succeeded => "已完成",
        TaskState::Failed => "已失败",
        TaskState::Rejected => "已拒绝",
        TaskState::Cancelled => "已取消",
    }
}

/// 事件类型中文名（M5 没有升级类）。
fn kind_word(kind: TimelineKind) -> &'static str {
    match kind {
        TimelineKind::StateChange => "状态改变",
        TimelineKind::Scheduled => "调度决策",
        TimelineKind::StepStarted => "步开始",
        TimelineKind::StepFinished => "步结束",
        TimelineKind::Artifact => "产物",
        TimelineKind::ModeChanged => "模式切换",
        TimelineKind::ApprovalRequested => "审批申请",
        TimelineKind::ApprovalDecided => "审批裁决",
        TimelineKind::QuotaChecked => "配额检查",
        TimelineKind::Finished => "任务结束",
        TimelineKind::NetEvent => "网络事件",
    }
}

fn build_detail(kernel: &Kernel, id: TaskId) -> TaskDetail {
    let Some(view) = kernel.task(id) else {
        return TaskDetail {
            task_id: id,
            name: "没有选中的任务".to_string(),
            context_line: "网络上下文：无".to_string(),
            timeline: Vec::new(),
        };
    };
    let base = view.task.timeline.events().first().map(|event| event.t_mono_ns).unwrap_or(0);
    let timeline = view
        .task
        .timeline
        .events()
        .iter()
        .map(|event| TimelineRow {
            seq: event.seq,
            kind: kind_word(event.kind).to_string(),
            at: format!("相对 {} 纳秒", event.t_mono_ns.saturating_sub(base)),
            summary: zl_json::to_string(&event.data),
        })
        .collect();
    TaskDetail {
        task_id: id,
        name: view.name.clone(),
        context_line: format!(
            "网络上下文 {}；模式 {}；节点 {}",
            view.task.network_context.0,
            view.mode.label(),
            match view.node { zl_task::NodeRef::Local => "本地" }
        ),
        timeline,
    }
}

fn footer_for(row: &TaskRow) -> Vec<FooterAction> {
    let task = Some(row.task_id);
    let paused = row.state_label == "已暂停";
    let terminal = matches!(row.state_label.as_str(), "已完成" | "已失败" | "已拒绝" | "已取消");
    vec![
        FooterAction {
            action: "pause".to_string(),
            label: "暂停".to_string(),
            task,
            disabled: paused || terminal,
            disabled_reason: if terminal { "任务已结束，无需暂停".to_string() } else { String::new() },
        },
        FooterAction {
            action: "cancel".to_string(),
            label: "取消".to_string(),
            task,
            disabled: terminal,
            disabled_reason: if terminal { "任务已结束，无需取消".to_string() } else { String::new() },
        },
        FooterAction {
            action: "export".to_string(),
            label: "导出".to_string(),
            task,
            disabled: false,
            disabled_reason: String::new(),
        },
        FooterAction {
            action: "takeover".to_string(),
            label: "在窗口中打开".to_string(),
            task,
            disabled: true,
            disabled_reason: "人机接管在 M7 提供".to_string(),
        },
        FooterAction {
            action: "export-all".to_string(),
            label: "导出全部产物".to_string(),
            task: None,
            disabled: false,
            disabled_reason: String::new(),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use zl_task::Mode;

    #[test]
    fn 八种展示词不含符号() {
        let states = [
            TaskState::Created,
            TaskState::Queued,
            TaskState::Running,
            TaskState::WaitingApproval,
            TaskState::Paused,
            TaskState::Succeeded,
            TaskState::Failed,
            TaskState::Rejected,
        ];
        let words: Vec<&str> = states.iter().map(|state| state_word(*state)).collect();
        assert_eq!(words.len(), 8);
        for word in words {
            assert!(word.chars().all(|ch| !matches!(ch, '\u{25A0}'..='\u{25FF}' | '\u{2600}'..='\u{26FF}')));
        }
        assert_eq!(state_word(TaskState::Cancelled), "已取消");
    }

    #[test]
    fn 模式标签与既有公开口径一致() {
        assert_eq!(Mode::Gui.label(), "GUI");
        assert_eq!(Mode::Headless.label(), "Headless");
        assert_eq!(Mode::Semantic.label(), "Semantic");
    }
}
