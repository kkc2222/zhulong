//! 任务对象与创建输入（C-12 / C-13 / C-14 / C-23 定稿）。
//!
//! `TaskSpec` 只描述「创建任务时知道了什么」；状态、用量、文档与时间线由内核
//! 在运行期决定。`Task` 的渲染级别是**从模式派生的只读属性**，不存独立字段。

use std::fmt;

use zl_engine::Viewport;
use zl_json::Value;
use zl_principal::{NetworkContextId, PrincipalId, TaskPolicy};

use crate::budget::{Budget, QuotaKind, Usage};
use crate::id::{DocId, TaskId};
use crate::level::{Mode, RenderLevel};
use crate::state::{FailReason, InvalidTransition, TaskState, Trigger};
use crate::timeline::{Timeline, TimelineKind};

/// 任务目标。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Goal {
    /// 由主体逐步提交 `Step`。
    Driven,
    /// 程序一次性给全部步骤，调度器自动执行。
    Script,
    /// 自然语言。**M5 必须被拒**（M7 起才支持）。
    Natural,
}

/// 时间线产物保留策略。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimelinePolicy {
    /// 产物字节上限；超出后新产物只记摘要不存内容。
    pub max_artifact_bytes: u64,
    /// 超出上限时是否丢弃产物内容（保留摘要）。
    pub drop_payload_when_exceeded: bool,
}

impl Default for TimelinePolicy {
    fn default() -> TimelinePolicy {
        TimelinePolicy { max_artifact_bytes: 64 * 1024 * 1024, drop_payload_when_exceeded: true }
    }
}

/// 创建任务时的输入（C-12 定稿）。
///
/// **不含** `state` / `usage` / `documents` / `timeline` / `parent` / `node` / `level`：
/// 这些由内核在运行期决定。
///
/// `Viewport` 含 `f32`，因此这里只能派生 `PartialEq` 而不能派生 `Eq`。
#[derive(Debug, Clone, PartialEq)]
pub struct TaskSpec {
    /// 任务名（人看的）。
    pub name: String,
    /// 目标。
    pub goal: Goal,
    /// 归属主体。
    pub principal: PrincipalId,
    /// 运行模式上限。
    pub mode: Mode,
    /// 绑定的网络上下文（恰好一个）。
    pub network_context: NetworkContextId,
    /// 资源配额。
    pub budget: Budget,
    /// 优先级：数值大者优先，缺省 0（C-13）。
    pub priority: i32,
    /// 标称视口（Semantic 模式的 `vw/vh` 与 `innerWidth/innerHeight` 取它）。
    pub viewport: Viewport,
    /// 主体策略。
    pub policy: TaskPolicy,
    /// 时间线保留策略。
    pub timeline_policy: TimelinePolicy,
}

impl Default for TaskSpec {
    fn default() -> TaskSpec {
        TaskSpec {
            name: "未命名任务".to_string(),
            goal: Goal::Driven,
            principal: PrincipalId::HUMAN,
            mode: Mode::Gui,
            // 0 是「尚未绑定」的哨兵；内核创建网络上下文后从 1 开始分配真实 ID。
            network_context: NetworkContextId(0),
            budget: Budget::default(),
            priority: 0,
            viewport: Viewport { width: 1280.0, height: 800.0 },
            policy: TaskPolicy::default(),
            timeline_policy: TimelinePolicy::default(),
        }
    }
}

/// 执行节点（M5 恒为本地）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NodeRef {
    /// 本地节点。
    Local,
}

/// 任务内的一个文档条目。
///
/// 完整文档对象属于 B5 的 `document.rs`；这里先提供条目类型，
/// B5 落地后改成从 `document` 模块再导出，公开路径 `zl_task::DocumentEntry` 不变。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentEntry {
    /// 文档 ID。
    pub doc_id: DocId,
    /// 文档地址。
    pub url: String,
}

/// 任务错误。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskError {
    /// 非法状态迁移。
    InvalidTransition(InvalidTransition),
    /// **不是步边界**，与 `InvalidTransition` 可区分（E04 ②）。
    NotAtStepBoundary,
    /// 文档数超限。
    DocumentLimitExceeded {
        /// 上限。
        limit: u32,
    },
    /// 目标不支持（M5：`Natural`）。
    GoalUnsupported,
    /// 模式非法。
    ModeInvalid,
    /// 权限不足。
    PermissionDenied(String),
    /// 配额超限。
    QuotaExceeded {
        /// 超限项。
        kind: QuotaKind,
        /// 上限的可读表示。
        limit: String,
        /// 实际用量的可读表示。
        used: String,
    },
    /// 审批未通过。
    Denied(String),
}

impl fmt::Display for TaskError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TaskError::InvalidTransition(error) => write!(f, "{error}"),
            TaskError::NotAtStepBoundary => f.write_str("当前正在一步之中，不能在步中切换模式"),
            TaskError::DocumentLimitExceeded { limit } => {
                write!(f, "文档数已达上限（{limit}），无法再挂载文档")
            }
            TaskError::GoalUnsupported => f.write_str("暂不支持这个目标（自然语言目标将在后续里程碑提供）"),
            TaskError::ModeInvalid => f.write_str("运行模式非法"),
            TaskError::PermissionDenied(reason) => write!(f, "权限不足：{reason}"),
            TaskError::QuotaExceeded { kind, limit, used } => {
                write!(f, "配额超限（{}）：上限 {limit}，实际 {used}", kind.label())
            }
            TaskError::Denied(reason) => write!(f, "审批未通过：{reason}"),
        }
    }
}

impl std::error::Error for TaskError {}

/// 运行中的任务状态（PRD §4.1 全部字段）。
#[derive(Debug, Clone, PartialEq)]
pub struct Task {
    /// 任务 ID。
    pub id: TaskId,
    /// 任务名。
    pub name: String,
    /// 目标。
    pub goal: Goal,
    /// 归属主体。
    pub principal: PrincipalId,
    /// 运行模式上限。
    pub mode: Mode,
    /// 绑定的网络上下文。
    pub network_context: NetworkContextId,
    /// 资源配额。
    pub budget: Budget,
    /// 资源用量。
    pub usage: Usage,
    /// 生命周期状态。
    pub state: TaskState,
    /// 主体策略。
    pub policy: TaskPolicy,
    /// 优先级（C-13）。
    pub priority: i32,
    /// 标称视口（D-19）：由 `TaskSpec.viewport` 带入，Semantic 执行器优先用它。
    pub viewport: Viewport,
    /// 是否处于一步之中（C-14）。
    pub step_in_progress: bool,
    /// 内核注入的单调纳秒绝对值（D-06）。默认 0 = 尚未注入（D-07 构造期合法）。
    pub clock_ns: u64,
    /// 文档条目。
    pub documents: Vec<DocumentEntry>,
    /// 时间线。
    pub timeline: Timeline,
    /// 父任务。
    pub parent: Option<TaskId>,
    /// 执行节点。
    pub node: NodeRef,
    /// 连续升级次数（M5 恒为 0，M7 消费）。
    pub consecutive_elevations: u32,
    /// 时间线保留策略。
    pub timeline_policy: TimelinePolicy,
    /// 语义提取器挂载规格（H05；`None` 默认——不带提取器的任务行为与导出字节
    /// 与 M7 完全一致，E-A1 只在有提取器时生效）。
    pub extractor: Option<crate::extractor::ExtractorBinding>,
    /// 创建校验失败的原因；`Some` 表示任务应当被视为 `Rejected`。
    rejection_reason: Option<FailReason>,
}

impl Task {
    /// 按规格构造任务。
    ///
    /// `Goal::Natural` 在 M5 不支持：任务会经 `Trigger::Reject` 落到 **Rejected**
    /// 终态并留下 `StateChange` 时间线条目，`rejection_reason()` 返回具体原因。
    /// 上层 `create_task` 据此返回 `Err(TaskRejected { .. })`（批次 C 实现）。
    pub fn from_spec(id: TaskId, spec: TaskSpec) -> Task {
        let mut task = Task {
            id,
            name: spec.name,
            goal: spec.goal.clone(),
            principal: spec.principal,
            mode: spec.mode,
            network_context: spec.network_context,
            budget: spec.budget,
            usage: Usage::default(),
            state: TaskState::Created,
            policy: spec.policy,
            priority: spec.priority,
            viewport: spec.viewport,
            step_in_progress: false,
            clock_ns: 0,
            documents: Vec::new(),
            timeline: Timeline::new(spec.timeline_policy),
            parent: None,
            node: NodeRef::Local,
            consecutive_elevations: 0,
            timeline_policy: spec.timeline_policy,
            extractor: None,
            rejection_reason: None,
        };
        if spec.goal == Goal::Natural {
            task.rejection_reason = Some(FailReason::GoalUnsupported);
            // apply 是唯一改状态的入口；这里也走它，保证留痕。
            let _ = task.apply(&Trigger::Reject(FailReason::GoalUnsupported));
        }
        task
    }

    /// 创建校验失败的原因；`None` 表示任务创建成功。
    pub fn rejection_reason(&self) -> Option<&FailReason> {
        self.rejection_reason.as_ref()
    }

    /// 注入内核单调时间（D-06）：`zl-kernel` 在每次 `apply` / `switch_mode` 前调用。
    ///
    /// `ns` 是 `Clock::monotonic_ns()` 的**绝对值**（D-05）；`Task` 本身不依赖
    /// `Clock` trait。默认 0 表示内核尚未注入（D-07 构造期合法）。
    pub fn set_clock_ns(&mut self, ns: u64) {
        self.clock_ns = ns;
    }

    /// 任务的渲染级别上限，由 `mode` 派生，不是独立字段（C-23）。
    pub fn level(&self) -> RenderLevel {
        self.mode.level_upper_bound()
    }

    /// 挂一个文档；达到 `max_documents` 时返回错误且不改变文档列表长度。
    pub fn attach_document(&mut self, entry: DocumentEntry) -> Result<(), TaskError> {
        if self.documents.len() as u32 >= self.budget.max_documents {
            return Err(TaskError::DocumentLimitExceeded { limit: self.budget.max_documents });
        }
        self.documents.push(entry);
        Ok(())
    }

    /// **唯一改状态的入口**：调 `state::transition`，成功则写时间线
    /// `StateChange { from, to, trigger }`。
    pub fn apply(&mut self, trigger: &Trigger) -> Result<TaskState, TaskError> {
        let from = self.state;
        let to = crate::state::transition(from, trigger).map_err(TaskError::InvalidTransition)?;
        self.state = to;
        let mut data = Value::object();
        data.insert("from", Value::String(format!("{from:?}")));
        data.insert("to", Value::String(format!("{to:?}")));
        data.insert("trigger", Value::String(format!("{trigger:?}")));
        // D-05 / D-06：用内核注入的绝对单调纳秒；构造期未注入时为 0（D-07 合法）。
        let monotonic = self.clock_ns;
        self.timeline.push(TimelineKind::StateChange, data, monotonic, None);
        Ok(to)
    }

    /// 切换运行模式。**只允许在步边界**（`step_in_progress == false`）；
    /// **不改状态**；写时间线 `ModeChanged { from, to, by }`。
    pub fn switch_mode(&mut self, to: Mode, by: PrincipalId) -> Result<Mode, TaskError> {
        if self.step_in_progress {
            return Err(TaskError::NotAtStepBoundary);
        }
        let from = self.mode;
        self.mode = to;
        let mut data = Value::object();
        data.insert("from", Value::String(from.label().to_string()));
        data.insert("to", Value::String(to.label().to_string()));
        data.insert("by", Value::Int(by.get() as i64));
        let monotonic = self.clock_ns;
        self.timeline.push(TimelineKind::ModeChanged, data, monotonic, None);
        Ok(to)
    }

    /// **进入一步**：置 `step_in_progress = true`，返回 RAII 守卫。
    /// 守卫 drop 时置回 `false`，保证正常返回 / `Err` / panic 各条出口都复位。
    pub fn begin_step(&mut self) -> StepGuard<'_> {
        self.step_in_progress = true;
        StepGuard { task: self }
    }
}

/// 步守卫（C-14）：离开作用域时复位 `step_in_progress`。
pub struct StepGuard<'a> {
    /// 被守卫的任务。
    task: &'a mut Task,
}

impl StepGuard<'_> {
    /// 取得被守卫任务的可变引用，供步执行器在守卫期间推进任务。
    pub fn task(&mut self) -> &mut Task {
        self.task
    }
}

impl Drop for StepGuard<'_> {
    fn drop(&mut self) {
        self.task.step_in_progress = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::TaskState;
    use crate::TimelineKind;

    fn task() -> Task {
        Task::from_spec(TaskId(1), TaskSpec::default())
    }

    fn state_change_count(task: &Task) -> usize {
        task.timeline
            .events()
            .iter()
            .filter(|event| event.kind == TimelineKind::StateChange)
            .count()
    }

    #[test]
    fn 创建规格的缺省值符合拍板() {
        let spec = TaskSpec::default();
        assert_eq!(spec.priority, 0);
        assert_eq!(spec.mode, Mode::Gui);
        assert_eq!(spec.principal, PrincipalId::HUMAN);
        assert_eq!(spec.viewport, Viewport { width: 1280.0, height: 800.0 });
        let task = Task::from_spec(TaskId(1), spec);
        assert!(!task.step_in_progress);
        assert_eq!(task.state, TaskState::Created);
        assert_eq!(task.node, NodeRef::Local);
        assert_eq!(task.consecutive_elevations, 0);
    }

    #[test]
    fn 级别由模式派生不存独立字段() {
        let mut task = task();
        assert_eq!(task.level(), RenderLevel::L3);
        let _ = task.switch_mode(Mode::Semantic, PrincipalId::HUMAN);
        assert_eq!(task.level(), RenderLevel::L0);
        let _ = task.switch_mode(Mode::Headless, PrincipalId::HUMAN);
        assert_eq!(task.level(), RenderLevel::L2);
    }

    #[test]
    fn 文档数达上限时报错且列表长度不变() {
        let mut task = task();
        for index in 0..task.budget.max_documents {
            task.attach_document(DocumentEntry { doc_id: DocId(index + 1), url: format!("https://example.com/{index}") })
                .expect("未达上限应当能挂上");
        }
        let before = task.documents.len();
        let error = task.attach_document(DocumentEntry { doc_id: DocId(999), url: "x".to_string() }).unwrap_err();
        assert_eq!(error, TaskError::DocumentLimitExceeded { limit: 8 });
        assert_eq!(task.documents.len(), before, "失败时不能改变列表长度");
    }

    #[test]
    fn 步中切换模式报非步边界且与非法迁移可区分() {
        let mut task = task();
        let mut guard = task.begin_step();
        let error = guard.task().switch_mode(Mode::Headless, PrincipalId::HUMAN).unwrap_err();
        assert_eq!(error, TaskError::NotAtStepBoundary);
        drop(guard);
        assert!(!task.step_in_progress, "守卫离开作用域必须复位");
        assert!(task.switch_mode(Mode::Headless, PrincipalId::HUMAN).is_ok());
        let error = task.apply(&Trigger::Schedule).unwrap_err();
        assert!(matches!(error, TaskError::InvalidTransition(_)), "两类错误必须可区分");
    }

    #[test]
    fn 早退路径也复位步标记() {
        let mut task = task();
        {
            let mut guard = task.begin_step();
            assert!(guard.task().step_in_progress);
        }
        assert!(!task.step_in_progress);
    }

    #[test]
    fn 每次状态改变都有状态变更时间线条目() {
        let mut task = task();
        let initial = state_change_count(&task);
        let mut expected = initial;
        let cases = [
            (Trigger::Submit, TaskState::Queued),
            (Trigger::Schedule, TaskState::Running),
            // StepDone 是自环（Running → Running），按状态图同样要留一条痕。
            (Trigger::StepDone, TaskState::Running),
            (Trigger::Succeed, TaskState::Succeeded),
        ];
        for (trigger, target) in cases {
            let after = task.apply(&trigger).expect("这些边都合法");
            assert_eq!(after, target);
            expected += 1;
            assert_eq!(state_change_count(&task), expected, "每次状态迁移恰好留一条痕");
        }
        let last = task.timeline.events().last().expect("应当有事件");
        assert_eq!(last.kind, TimelineKind::StateChange);
        assert_eq!(last.data.get("from"), Some(&Value::String("Running".to_string())));
        assert_eq!(last.data.get("to"), Some(&Value::String("Succeeded".to_string())));
        assert_eq!(last.data.get("trigger"), Some(&Value::String("Succeed".to_string())));
    }

    #[test]
    fn 自然语言目标最终是已拒绝且有明确原因() {
        let spec = TaskSpec { goal: Goal::Natural, ..TaskSpec::default() };
        let task = Task::from_spec(TaskId(7), spec);
        assert_eq!(task.state, TaskState::Rejected, "不能停在 Created");
        assert_eq!(task.rejection_reason(), Some(&FailReason::GoalUnsupported));
        assert_eq!(state_change_count(&task), 1);
        let last = task.timeline.events().last().expect("应当有事件");
        assert_eq!(last.data.get("to"), Some(&Value::String("Rejected".to_string())));
    }

    #[test]
    fn 切换模式不改状态且写入模式变更条目() {
        let mut task = task();
        let _ = task.apply(&Trigger::Submit).expect("Created → Queued");
        let state_before = task.state;
        let events_before = task.timeline.len();
        let _ = task.switch_mode(Mode::Headless, PrincipalId::new(3)).expect("应当能切换");
        assert_eq!(task.state, state_before, "M-03：切换不改状态");
        assert_eq!(task.timeline.len(), events_before + 1);
        let last = task.timeline.events().last().expect("应当有事件");
        assert_eq!(last.kind, TimelineKind::ModeChanged);
        assert_eq!(last.data.get("by"), Some(&Value::Int(3)));
    }

    #[test]
    fn 错误文案为中文且含可定位信息() {
        let mut task = task();
        let error = task.apply(&Trigger::Schedule).unwrap_err().to_string();
        assert!(error.contains("任务状态不允许"), "实际：{error}");
        let error = TaskError::QuotaExceeded {
            kind: QuotaKind::WallTime,
            limit: "300s".to_string(),
            used: "301s".to_string(),
        }
        .to_string();
        assert!(error.contains("墙钟时间"), "配额项名必须出现：{error}");
    }

    /// D-04 ① / ②：事件时间是注入的绝对单调纳秒，不是事件序号。
    #[test]
    fn 时间源是注入的绝对单调纳秒而非事件序号() {
        let mut task = task();
        // 模拟 FixedClock::new(1_700_000_000_000)：monotonic_ns = 1.7e18。
        const BASE_NS: u64 = 1_700_000_000_000 * 1_000_000;
        task.set_clock_ns(BASE_NS);
        task.apply(&Trigger::Submit).expect("Created → Queued");
        let first = task.timeline.events().last().expect("应当有事件").t_mono_ns;
        assert!(first > 1_000_000_000_000_000, "绝对值应 > 10^15，实际 {first}");

        // 模拟 FixedClock::advance(7)：7 毫秒 → 7_000_000 ns。
        task.set_clock_ns(BASE_NS + 7_000_000);
        task.apply(&Trigger::Schedule).expect("Queued → Running");
        let second = task.timeline.events().last().expect("应当有事件").t_mono_ns;
        assert_eq!(second - first, 7_000_000, "advance(7ms) 的差必须是 7_000_000 ns");
        assert_ne!(second - first, 1, "绝不可以是事件序号差 1");
        assert_ne!(second - first, 7_000, "也不可以是 7_000 ns（微秒量级，说明刻度用错）");
        // 由**真实 FixedClock** 驱动的端到端向量见
        // crates/zl-kernel/tests/qa_m5_a10_clock_to_task.rs（D-06：zl-task 不得依赖 zl-netctx）。
    }

    /// D-07：构造期 `Goal::Natural` 的拒绝事件时间为 0，合法且可复现。
    #[test]
    fn 构造期拒绝事件时间为零且合法() {
        let spec = TaskSpec { goal: Goal::Natural, ..TaskSpec::default() };
        let a = Task::from_spec(TaskId(7), spec.clone());
        let b = Task::from_spec(TaskId(7), spec);
        assert_eq!(a.state, TaskState::Rejected);
        let first_a = &a.timeline.events()[0];
        let first_b = &b.timeline.events()[0];
        assert_eq!(first_a.t_mono_ns, 0, "构造期未注入时钟，0 合法（D-07）");
        assert_eq!(first_a.t_mono_ns, first_b.t_mono_ns, "构造期时间恒定可复现");
    }
}
