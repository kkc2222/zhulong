//! 任务状态机：纯函数、零可变全局状态。
//!
//! 状态图共 **18 条合法边**（含 C-15 新增的 `Created → Rejected`）。
//! 四个终态一旦进入，任何触发器都不得再改变状态（C-20）。

use std::fmt;

use crate::budget::QuotaKind;

/// 任务状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TaskState {
    /// 已创建，尚未校验提交。
    Created,
    /// 已入就绪队列。
    Queued,
    /// 正在执行步骤。
    Running,
    /// 等人提供输入（登录、验证码、二次确认）。
    WaitingForInput,
    /// 某个副作用动作等待人批准。
    WaitingApproval,
    /// 被暂停。
    Paused,
    /// 终态 1/4：目标达成。
    Succeeded,
    /// 终态 2/4：不可恢复错误或配额耗尽。
    Failed,
    /// 终态 3/4：校验失败。
    Rejected,
    /// 终态 4/4：被取消。
    Cancelled,
}

impl TaskState {
    /// 是不是终态（M5 只有 4 个）。
    pub fn is_terminal(self) -> bool {
        matches!(self, TaskState::Succeeded | TaskState::Failed | TaskState::Rejected | TaskState::Cancelled)
    }

    /// 中文状态词，用于任务中心与命令行输出。
    ///
    /// 任务中心实际展示的 8 个词与 PRD §5.3 一致；`Created` / `WaitingForInput`
    /// 另给中文词，保证任何状态都有可读输出。
    pub fn label(self) -> &'static str {
        match self {
            TaskState::Created => "已创建",
            TaskState::Queued => "排队中",
            TaskState::Running => "运行中",
            TaskState::WaitingForInput => "等待输入",
            TaskState::WaitingApproval => "待审批",
            TaskState::Paused => "已暂停",
            TaskState::Succeeded => "已完成",
            TaskState::Failed => "已失败",
            TaskState::Rejected => "已拒绝",
            TaskState::Cancelled => "已取消",
        }
    }
}

impl fmt::Display for TaskState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// 失败原因。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FailReason {
    /// 配额超限（必须指出具体配额项）。
    Quota(QuotaKind),
    /// 审批被拒。
    ApprovalRejected,
    /// 目标不支持（M5：`Goal::Natural`）。
    GoalUnsupported,
    /// 模式非法。
    ModeInvalid,
    /// 权限不足。
    PermissionDenied,
    /// 步执行失败。
    StepFailed(String),
    /// 内部错误。
    Internal(String),
}

impl FailReason {
    /// 中文说明，错误文案里必须带上它。
    pub fn label(&self) -> String {
        match self {
            FailReason::Quota(kind) => format!("配额超限（{}）", kind.label()),
            FailReason::ApprovalRejected => "审批被拒绝".to_string(),
            FailReason::GoalUnsupported => "暂不支持这个目标".to_string(),
            FailReason::ModeInvalid => "运行模式非法".to_string(),
            FailReason::PermissionDenied => "权限不足".to_string(),
            FailReason::StepFailed(reason) => format!("步执行失败：{reason}"),
            FailReason::Internal(reason) => format!("内部错误：{reason}"),
        }
    }
}

/// 状态迁移的触发器。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trigger {
    /// Created → Queued。
    Submit,
    /// Queued → Running。
    Schedule,
    /// Running → Running（步进）。
    StepDone,
    /// Running → WaitingForInput。
    NeedInput,
    /// WaitingForInput → Running。
    InputGiven,
    /// Running → WaitingApproval。
    NeedApproval,
    /// WaitingApproval → Running。
    ApprovalGranted,
    /// WaitingApproval → Failed。
    ApprovalRejected,
    /// Running → Paused。
    Pause,
    /// Paused → Queued。
    Resume,
    /// 非终态 → Cancelled。
    Cancel,
    /// Running → Succeeded。
    Succeed,
    /// Running → Failed。
    Fail(FailReason),
    /// Created → Rejected（C-15，该边唯一合法触发器）。
    Reject(FailReason),
}

/// 非法迁移。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidTransition {
    /// 迁移前的状态。
    pub from: TaskState,
    /// 被拒绝的触发器。
    pub trigger: Trigger,
}

impl fmt::Display for InvalidTransition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "任务状态不允许从「{}」经 {} 迁移", self.from.label(), format_args!("{:?}", self.trigger))
    }
}

impl std::error::Error for InvalidTransition {}

/// **纯函数**状态机：合法边返回目标状态，非法边返回 [`InvalidTransition`]。
///
/// 同一 `(from, trigger)` 连续两次调用结果必然相同：函数只读入参，不读时钟，
/// 不读写任何全局状态。
pub fn transition(from: TaskState, trigger: &Trigger) -> Result<TaskState, InvalidTransition> {
    let to = match (from, trigger) {
        (TaskState::Created, Trigger::Submit) => TaskState::Queued,
        (TaskState::Created, Trigger::Reject(_)) => TaskState::Rejected,
        (TaskState::Queued, Trigger::Schedule) => TaskState::Running,
        (TaskState::Queued, Trigger::Cancel) => TaskState::Cancelled,
        (TaskState::Running, Trigger::StepDone) => TaskState::Running,
        (TaskState::Running, Trigger::NeedInput) => TaskState::WaitingForInput,
        (TaskState::Running, Trigger::NeedApproval) => TaskState::WaitingApproval,
        (TaskState::Running, Trigger::Pause) => TaskState::Paused,
        (TaskState::Running, Trigger::Succeed) => TaskState::Succeeded,
        (TaskState::Running, Trigger::Fail(_)) => TaskState::Failed,
        (TaskState::Running, Trigger::Cancel) => TaskState::Cancelled,
        (TaskState::WaitingForInput, Trigger::InputGiven) => TaskState::Running,
        (TaskState::WaitingForInput, Trigger::Cancel) => TaskState::Cancelled,
        (TaskState::WaitingApproval, Trigger::ApprovalGranted) => TaskState::Running,
        (TaskState::WaitingApproval, Trigger::ApprovalRejected) => TaskState::Failed,
        (TaskState::WaitingApproval, Trigger::Cancel) => TaskState::Cancelled,
        (TaskState::Paused, Trigger::Resume) => TaskState::Queued,
        (TaskState::Paused, Trigger::Cancel) => TaskState::Cancelled,
        _ => return Err(InvalidTransition { from, trigger: trigger.clone() }),
    };
    Ok(to)
}
