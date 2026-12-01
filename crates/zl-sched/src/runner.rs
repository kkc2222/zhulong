//! 步执行器（E13，裁定 D-14）。
//!
//! `execute_step` 是泛型函数，只要求上下文实现 [`StepContext`]：取/改 `Task`、
//! 更新用量。它**不**依赖 `zl-kernel` 的 `KernelState`，也不依赖 `zl-netctx`；
//! 时间由调用方以 `now: &dyn Fn() -> u64` 注入（内核传 `Clock::monotonic_ns`）。
//! 这样 L4 不反向依赖 L5，依赖图仍然无环。

use std::fmt;
use std::time::Duration;

use zl_json::Value;
use zl_principal::ApprovalId;
use zl_task::{
    Action, DocId, FailReason, Step, StepEvent, Task, TaskError, TaskId, TimelineKind, Trigger,
    Usage,
};

use crate::quota::{PlatformMeter, QuotaExceeded, QuotaGuard, Stage};

/// 执行一步所能依赖的上下文能力。
///
/// `task` / `task_mut` 是必需能力；其余方法都有默认实现，测试假实现只需写两行。
/// `with_task` 让执行器在一整个步内持有 `&mut Task`，从而复用
/// [`Task::begin_step`] 的 RAII 守卫，保证任何提前返回都复位步标记。
pub trait StepContext {
    /// 只读查询任务。
    fn task(&self, id: TaskId) -> Option<&Task>;

    /// 可变查询任务。
    fn task_mut(&mut self, id: TaskId) -> Option<&mut Task>;

    /// 更新任务用量；默认直接写回 `Task.usage`，内核可以覆盖成自己的记账。
    fn update_usage(&mut self, id: TaskId, usage: Usage) -> Result<(), SchedError> {
        let task = self.task_mut(id).ok_or(SchedError::TaskNotFound(id))?;
        task.usage = usage;
        Ok(())
    }

    /// 任务入队的单调纳秒，用于计算排队时长；未知时按 0 处理。
    fn queued_ns(&self, _id: TaskId) -> Option<u64> {
        None
    }

    /// 这个动作是否需要审批；M5 默认不需要。
    fn needs_approval(&self, _id: TaskId, _action: &Action) -> bool {
        false
    }

    /// 审批请求标识；默认 0（内核在批次 C 分配真实 ID）。
    fn approval_id(&self, _id: TaskId) -> ApprovalId {
        ApprovalId(0)
    }

    /// 在独占借用任务的期间执行一段逻辑；默认实现直接转调 [`StepContext::task_mut`]。
    fn with_task<R>(&mut self, id: TaskId, work: impl FnOnce(&mut Task) -> R) -> Option<R> {
        self.task_mut(id).map(work)
    }
}

/// 调度器错误。
#[derive(Debug, Clone, PartialEq)]
pub enum SchedError {
    /// 上下文里没有这个任务。
    TaskNotFound(TaskId),
    /// 任务模型层的错误（状态机、审批等）。
    Task(TaskError),
    /// 阶段边界判定超限。
    Quota(QuotaExceeded),
}

impl fmt::Display for SchedError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SchedError::TaskNotFound(id) => write!(f, "任务 T-{}：没有找到这个任务", id.0),
            SchedError::Task(error) => write!(f, "任务执行失败：{error}"),
            SchedError::Quota(error) => write!(f, "任务执行中止：{error}"),
        }
    }
}

impl std::error::Error for SchedError {}

impl From<TaskError> for SchedError {
    fn from(error: TaskError) -> SchedError {
        SchedError::Task(error)
    }
}

impl From<QuotaExceeded> for SchedError {
    fn from(error: QuotaExceeded) -> SchedError {
        SchedError::Quota(error)
    }
}

/// 一步的执行报告。
#[derive(Debug, Clone, PartialEq)]
pub struct StepReport {
    /// 任务标识。
    pub task: TaskId,
    /// 步序号。
    pub seq: u32,
    /// 步内事件（按动作顺序）。
    pub events: Vec<StepEvent>,
    /// 最后一次检查点读到的用量。
    pub usage: Usage,
    /// 等待审批时的审批标识；其它情况为 `None`。
    pub waiting_approval: Option<ApprovalId>,
}

/// 阶段检查点顺序（固定，保证时间线条目可复现）。
const STAGES: [Stage; 6] = [
    Stage::Load,
    Stage::Style,
    Stage::Layout,
    Stage::Paint,
    Stage::Extract,
    Stage::Step,
];

/// 执行一步：每个阶段后检查配额，超限即在**阶段边界**转 `Failed`。
///
/// `now` 是纯 `std` 闭包，调用方注入 `Clock::monotonic_ns()`；M5 禁止用墙钟
/// 计算时长，也禁止冻结时钟测量 S-A2 的终止延迟。
pub fn execute_step<S: StepContext>(
    state: &mut S,
    id: TaskId,
    step: Step,
    now: &dyn Fn() -> u64,
) -> Result<StepReport, SchedError> {
    let queued_ns = state.queued_ns(id);
    // 审批判定要在独占借用 Task 之前完成：上下文与任务不能同时被借用。
    let approvals = match state.task(id) {
        Some(_task) => step.actions.iter().map(|action| state.needs_approval(id, action)).collect(),
        None => Vec::new(),
    };
    let approval_id = state.approval_id(id);
    let outcome = state.with_task(id, |task| {
        run_in_task(task, id, step, now, queued_ns, &approvals, approval_id)
    });
    let (result, usage) = outcome.ok_or(SchedError::TaskNotFound(id))?;
    // 让上下文有机会把用量记到别处；默认实现写回同一个 Task，幂等。
    let _ = state.update_usage(id, usage);
    result
}

/// 在独占借用 `Task` 的期间真正推进一步。
fn run_in_task(
    task: &mut Task,
    id: TaskId,
    step: Step,
    now: &dyn Fn() -> u64,
    queued_ns: Option<u64>,
    approvals: &[bool],
    approval_id: ApprovalId,
) -> (Result<StepReport, SchedError>, Usage) {
    let started_ns = now();
    task.set_clock_ns(started_ns);

    // RAII：`_step_guard` 离开作用域时复位 `step_in_progress`，所有提前返回都覆盖。
    let mut step_guard = task.begin_step();
    let task = step_guard.task();

    let wait_ns = queued_ns.map_or(0, |queued| started_ns.saturating_sub(queued));
    let mut scheduled = Value::object();
    scheduled.insert("node", Value::String(format!("{:?}", task.node)));
    scheduled.insert("wait_ns", Value::Int(wait_ns as i64));
    scheduled.insert("reason", Value::String(format!("优先级 {}，按提交序调度", task.priority)));
    scheduled.insert("priority", Value::Int(i64::from(task.priority)));
    task.timeline.push(TimelineKind::Scheduled, scheduled, started_ns, None);

    let mut started = Value::object();
    started.insert("seq", Value::Int(i64::from(step.seq)));
    task.timeline.push(TimelineKind::StepStarted, started, started_ns, None);

    // 动作产生步内事件；`Wait` 真实等待若干毫秒，作为短阶段耗时的可测替身。
    let mut events = Vec::new();
    for action in &step.actions {
        match action {
            Action::Navigate { url } => {
                events.push(StepEvent::NetRequest { url: url.clone(), bytes: 0 });
            }
            Action::Type { text } => {
                events.push(StepEvent::DomMutation {
                    doc: DocId(1),
                    revision: text.len() as u32,
                });
            }
            Action::Wait { ms } => {
                events.push(StepEvent::Timer { at_ms: *ms });
                std::thread::sleep(Duration::from_millis(*ms));
            }
            Action::Look => {
                events.push(StepEvent::ModelCall {
                    purpose: "语义视觉判断".to_string(),
                    input_chars: 0,
                    output_chars: 0,
                });
            }
            _ => {}
        }
    }

    let mut guard = QuotaGuard::with_usage(task.budget, task.usage);
    for stage in STAGES {
        let wall = Duration::from_nanos(now().saturating_sub(started_ns));
        let meter = PlatformMeter::new(wall, task.documents.len() as u32, task.usage.network_bytes);
        match guard.checkpoint(&meter, stage) {
            Ok(()) => {
                let mut data = Value::object();
                data.insert("stage", Value::String(stage.label().to_string()));
                data.insert("result", Value::String("通过".to_string()));
                task.timeline.push(TimelineKind::QuotaChecked, data, now(), None);
            }
            Err(exceeded) => {
                let mut data = Value::object();
                data.insert("stage", Value::String(stage.label().to_string()));
                data.insert("result", Value::String("超限".to_string()));
                data.insert("reason", Value::String(exceeded.kind.label().to_string()));
                data.insert("limit", Value::String(exceeded.limit.clone()));
                data.insert("used", Value::String(exceeded.used.clone()));
                task.timeline.push(TimelineKind::QuotaChecked, data, now(), None);

                task.usage = guard.usage();
                let kind = exceeded.kind;
                let applied = task.apply(&Trigger::Fail(FailReason::Quota(kind)));
                if let Err(error) = applied {
                    return (Err(SchedError::Task(error)), task.usage);
                }
                return (Err(SchedError::Quota(exceeded)), task.usage);
            }
        }
    }

    task.usage = guard.usage();

    // 审批判定放在阶段检查点之后，避免「超限任务还去申请审批」。
    if approvals.iter().any(|needed| *needed) {
        let mut approval_event = Value::object();
        approval_event.insert("approval_id", Value::Int(approval_id.0 as i64));
        approval_event.insert("reason", Value::String("动作需要人批准".to_string()));
        task.timeline.push(TimelineKind::ApprovalRequested, approval_event, now(), None);
        if let Err(error) = task.apply(&Trigger::NeedApproval) {
            return (Err(SchedError::Task(error)), task.usage);
        }
        return (
            Ok(StepReport {
                task: id,
                seq: step.seq,
                events,
                usage: task.usage,
                waiting_approval: Some(approval_id),
            }),
            task.usage,
        );
    }

    let finished_ns = now();
    let mut finished = Value::object();
    finished.insert("seq", Value::Int(i64::from(step.seq)));
    finished.insert("events", Value::Int(events.len() as i64));
    task.timeline.push(TimelineKind::StepFinished, finished, finished_ns, None);
    if let Err(error) = task.apply(&Trigger::StepDone) {
        return (Err(SchedError::Task(error)), task.usage);
    }

    (
        Ok(StepReport {
            task: id,
            seq: step.seq,
            events,
            usage: task.usage,
            waiting_approval: None,
        }),
        task.usage,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use zl_netctx::{Clock, SystemClock};
    use zl_task::{Budget, Goal, QuotaKind, TaskSpec, Trigger};

    /// 测试用上下文：只持有任务表与用量写回记录。
    #[derive(Default)]
    struct FakeState {
        tasks: HashMap<u64, Task>,
        usage_writes: Vec<(TaskId, Usage)>,
        queued: HashMap<u64, u64>,
        approval: bool,
    }

    impl FakeState {
        fn insert(&mut self, task: Task) {
            self.tasks.insert(task.id.0, task);
        }
    }

    impl StepContext for FakeState {
        fn task(&self, id: TaskId) -> Option<&Task> {
            self.tasks.get(&id.0)
        }

        fn task_mut(&mut self, id: TaskId) -> Option<&mut Task> {
            self.tasks.get_mut(&id.0)
        }

        fn update_usage(&mut self, id: TaskId, usage: Usage) -> Result<(), SchedError> {
            self.usage_writes.push((id, usage));
            self.tasks.get_mut(&id.0).ok_or(SchedError::TaskNotFound(id))?.usage = usage;
            Ok(())
        }

        fn queued_ns(&self, id: TaskId) -> Option<u64> {
            self.queued.get(&id.0).copied()
        }

        fn needs_approval(&self, _id: TaskId, _action: &Action) -> bool {
            self.approval
        }

        fn approval_id(&self, _id: TaskId) -> ApprovalId {
            ApprovalId(7)
        }
    }

    fn running(id: u64, budget: Budget, priority: i32) -> Task {
        let spec = TaskSpec {
            name: format!("测试任务 {id}"),
            goal: Goal::Driven,
            budget,
            priority,
            ..TaskSpec::default()
        };
        let mut task = Task::from_spec(TaskId(id), spec);
        task.set_clock_ns(1);
        task.apply(&Trigger::Submit).expect("Created → Queued");
        task.apply(&Trigger::Schedule).expect("Queued → Running");
        task
    }

    fn short_step() -> Step {
        Step { seq: 1, actions: vec![Action::Wait { ms: 1 }], template: None }
    }

    fn over_budget() -> Budget {
        Budget {
            max_documents: 8,
            max_memory_bytes: Some(u64::MAX),
            cpu_time: Duration::from_secs(60),
            wall_time: Duration::from_millis(50),
            network_bytes: Some(u64::MAX),
        }
    }

    fn big_budget() -> Budget {
        Budget {
            wall_time: Duration::from_secs(10),
            cpu_time: Duration::from_secs(10),
            ..Budget::default()
        }
    }

    #[test]
    fn 墙钟预算超限时短阶段后进入失败() {
        let clock = SystemClock;
        let now = || clock.monotonic_ns();
        let mut state = FakeState::default();
        state.insert(running(1, over_budget(), 0));
        let step = Step { seq: 1, actions: vec![Action::Wait { ms: 60 }], template: None };
        let error = execute_step(&mut state, TaskId(1), step, &now).unwrap_err();
        assert!(matches!(error, SchedError::Quota(ref value) if value.kind == QuotaKind::WallTime));
        assert_eq!(state.task(TaskId(1)).map(|task| task.state), Some(zl_task::TaskState::Failed));
    }

    #[test]
    fn 触发到失败的间隔用单调时钟测得小于一秒() {
        let clock = SystemClock;
        let now = || clock.monotonic_ns();
        let mut state = FakeState::default();
        state.insert(running(2, over_budget(), 0));
        let started = clock.monotonic_ns();
        let step = Step { seq: 1, actions: vec![Action::Wait { ms: 60 }], template: None };
        let _ = execute_step(&mut state, TaskId(2), step, &now);
        let elapsed = clock.monotonic_ns().saturating_sub(started);
        assert!(elapsed > 0, "不能冻结时钟：{elapsed}");
        assert!(elapsed < 1_000_000_000, "终止延迟必须小于 1 秒，实际 {elapsed} ns");
    }

    #[test]
    fn 失败原因指明具体配额项名() {
        let clock = SystemClock;
        let now = || clock.monotonic_ns();
        let mut state = FakeState::default();
        state.insert(running(3, over_budget(), 0));
        let step = Step { seq: 1, actions: vec![Action::Wait { ms: 60 }], template: None };
        let text = execute_step(&mut state, TaskId(3), step, &now).unwrap_err().to_string();
        assert!(text.contains("墙钟时间"), "实际文案：{text}");
    }

    #[test]
    fn 时间线末条是失败事件且失败前后都完整() {
        let clock = SystemClock;
        let now = || clock.monotonic_ns();
        let mut state = FakeState::default();
        state.insert(running(4, over_budget(), 0));
        let before = state.task(TaskId(4)).map(|task| task.timeline.len()).unwrap_or(0);
        let step = Step { seq: 1, actions: vec![Action::Wait { ms: 60 }], template: None };
        assert!(execute_step(&mut state, TaskId(4), step, &now).is_err());
        let task = state.task(TaskId(4)).expect("任务应当还在");
        let events = task.timeline.events();
        assert!(events.len() > before + 3, "失败后的时间线应当保留全部前置事件");
        assert!(events.iter().any(|event| event.kind == TimelineKind::Scheduled));
        assert!(events.iter().any(|event| event.kind == TimelineKind::StepStarted));
        assert!(events.iter().any(|event| event.kind == TimelineKind::QuotaChecked));
        let last = events.last().expect("应当有失败事件");
        assert_eq!(last.kind, TimelineKind::StateChange);
        let trigger = last.data.get("trigger").and_then(Value::as_str).unwrap_or("");
        assert!(trigger.contains("Fail") && trigger.contains("Quota"), "末条必须是失败事件：{trigger}");
    }

    #[test]
    fn 另一个任务的产物与无超限对照组逐字节一致() {
        let clock = SystemClock;
        let real_now = || clock.monotonic_ns();
        let fixed_now = || 42_000_000u64;

        let mut experimental = FakeState::default();
        experimental.insert(running(10, over_budget(), 0));
        experimental.insert(running(11, big_budget(), 0));
        let mut control = FakeState::default();
        control.insert(running(10, big_budget(), 0));
        control.insert(running(11, big_budget(), 0));

        let over = Step { seq: 9, actions: vec![Action::Wait { ms: 60 }], template: None };
        let _ = execute_step(&mut experimental, TaskId(10), over.clone(), &real_now);
        let _ = execute_step(&mut control, TaskId(10), over, &fixed_now);

        let report_a = execute_step(&mut experimental, TaskId(11), short_step(), &fixed_now)
            .expect("对照组任务应当成功");
        let report_b = execute_step(&mut control, TaskId(11), short_step(), &fixed_now)
            .expect("对照组任务应当成功");
        assert_eq!(report_a.events, report_b.events);

        let bytes_a = zl_json::to_string(
            &experimental.task(TaskId(11)).expect("任务存在").timeline.export(),
        );
        let bytes_b = zl_json::to_string(&control.task(TaskId(11)).expect("任务存在").timeline.export());
        assert_eq!(bytes_a, bytes_b, "另一个任务的产物必须逐字节一致");
    }

    #[test]
    fn 调度决策写入时间线() {
        let mut state = FakeState::default();
        let mut task = running(12, big_budget(), 7);
        task.set_clock_ns(1);
        state.queued.insert(12, 1);
        state.insert(task);
        let now = || 1_000_000u64;
        execute_step(&mut state, TaskId(12), short_step(), &now).expect("应当成功");
        let scheduled = state
            .task(TaskId(12))
            .expect("任务存在")
            .timeline
            .events()
            .iter()
            .find(|event| event.kind == TimelineKind::Scheduled)
            .expect("应当有调度决策事件");
        assert_eq!(scheduled.data.get("node").and_then(Value::as_str), Some("Local"));
        assert_eq!(scheduled.data.get("wait_ns").and_then(Value::as_i64), Some(999_999));
        let reason = scheduled.data.get("reason").and_then(Value::as_str).unwrap_or("");
        assert!(reason.contains("优先级 7"), "实际原因：{reason}");
    }

    #[test]
    fn 内存超限只在阶段边界判失败且不影响他人() {
        let clock = SystemClock;
        let now = || clock.monotonic_ns();
        let budget = Budget {
            max_memory_bytes: Some(1),
            ..big_budget()
        };
        let mut state = FakeState::default();
        state.insert(running(13, budget, 0));
        state.insert(running(14, big_budget(), 0));
        let error = execute_step(&mut state, TaskId(13), short_step(), &now).unwrap_err();
        assert!(matches!(error, SchedError::Quota(ref value) if value.kind == QuotaKind::Memory));
        assert_eq!(state.task(TaskId(13)).map(|task| task.state), Some(zl_task::TaskState::Failed));
        assert_eq!(state.task(TaskId(14)).map(|task| task.state), Some(zl_task::TaskState::Running));
    }

    #[test]
    fn 未超限时步正常完成并留下检查点() {
        let mut state = FakeState::default();
        state.insert(running(15, big_budget(), 0));
        let now = || 5_000_000u64;
        let report = execute_step(&mut state, TaskId(15), short_step(), &now).expect("应当成功");
        assert_eq!(report.task, TaskId(15));
        assert_eq!(report.seq, 1);
        assert_eq!(report.waiting_approval, None);
        assert_eq!(state.task(TaskId(15)).map(|task| task.state), Some(zl_task::TaskState::Running));
        let checked = state
            .task(TaskId(15))
            .expect("任务存在")
            .timeline
            .events()
            .iter()
            .filter(|event| event.kind == TimelineKind::QuotaChecked)
            .count();
        assert_eq!(checked, 6, "六个阶段各检查一次");
    }

    #[test]
    fn 步执行结束后复位步标记() {
        let mut state = FakeState::default();
        state.insert(running(16, big_budget(), 0));
        let now = || 5_000_000u64;
        let _ = execute_step(&mut state, TaskId(16), short_step(), &now);
        assert!(!state.task(TaskId(16)).expect("任务存在").step_in_progress);
    }

    #[test]
    fn 等待审批时报告审批标识() {
        let mut state = FakeState::default();
        state.approval = true;
        state.insert(running(17, big_budget(), 0));
        let now = || 5_000_000u64;
        let step = Step {
            seq: 2,
            actions: vec![Action::CallApi { name: "订票".to_string(), args: "{}".to_string() }],
            template: None,
        };
        let report = execute_step(&mut state, TaskId(17), step, &now).expect("等待审批不是错误");
        assert_eq!(report.waiting_approval, Some(ApprovalId(7)));
    }

    #[test]
    fn 不存在的任务返回中文错误() {
        let mut state = FakeState::default();
        let now = || 1u64;
        let error = execute_step(&mut state, TaskId(999), short_step(), &now).unwrap_err();
        assert!(error.to_string().contains("任务 T-999"), "实际文案：{error}");
    }
}
