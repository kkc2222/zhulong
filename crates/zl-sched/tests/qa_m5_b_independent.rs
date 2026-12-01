//! M5 批次 B 独立验收向量（QA 严过关 / software-qa-engineer-4）。
//!
//! 本文件**不复用**工程师测试里的样例数值：配额上限、优先级、时间预算、
//! 步内容全部另造。覆盖 B-2（降级判定）、B-4（五项配额逐项）、
//! B-6（队列 ≥8 条独立向量）、B-7（步执行器的单调时钟与产物隔离）。

use std::collections::HashMap;
use std::time::Duration;

use zl_netctx::{Clock, SystemClock};
use zl_sched::{
    execute_step, QuotaExceeded, QuotaGuard, ReadyEntry, ReadyQueue, ResourceMeter, SchedError,
    Stage, StepContext,
};
use zl_task::{
    Action, Budget, FailReason, Goal, QuotaKind, Step, Task, TaskId, TaskSpec, TimelineKind,
    Trigger, Usage,
};

// ---------------------------------------------------------------- B-4 / B-2

/// 独立计量器：五个字段逐个独立设置（与工程师的 Meter 数值体系不同）。
#[derive(Debug, Clone, Copy)]
struct AdversarialMeter {
    cpu: Duration,
    memory: u64,
    wall: Duration,
    documents: u32,
    network: u64,
}

impl AdversarialMeter {
    fn new() -> AdversarialMeter {
        AdversarialMeter {
            cpu: Duration::ZERO,
            memory: 0,
            wall: Duration::ZERO,
            documents: 0,
            network: 0,
        }
    }
}

impl ResourceMeter for AdversarialMeter {
    fn cpu_time(&self) -> Duration {
        self.cpu
    }
    fn memory_bytes(&self) -> u64 {
        self.memory
    }
    fn wall_time(&self) -> Duration {
        self.wall
    }
    fn documents(&self) -> u32 {
        self.documents
    }
    fn network_bytes(&self) -> u64 {
        self.network
    }
}

/// 降级计量器：只给墙钟与文档数，其余走 trait 默认值（B-2）。
struct WallDocOnlyMeter {
    wall: Duration,
    documents: u32,
}

impl ResourceMeter for WallDocOnlyMeter {
    fn wall_time(&self) -> Duration {
        self.wall
    }
    fn documents(&self) -> u32 {
        self.documents
    }
}

fn adversarial_budget() -> Budget {
    Budget {
        max_documents: 4,
        max_memory_bytes: Some(200),
        cpu_time: Duration::from_millis(250),
        wall_time: Duration::from_millis(350),
        network_bytes: Some(75),
    }
}

#[test]
fn qa_b4_five_quota_items_each_fire_with_distinct_kind() {
    // 五组独立向量：每项恰好比上限多一点点，其余项全部为 0。
    let cases = [
        (AdversarialMeter { documents: 5, ..AdversarialMeter::new() }, QuotaKind::Documents),
        (AdversarialMeter { memory: 201, ..AdversarialMeter::new() }, QuotaKind::Memory),
        (
            AdversarialMeter { cpu: Duration::from_millis(251), ..AdversarialMeter::new() },
            QuotaKind::CpuTime,
        ),
        (
            AdversarialMeter { wall: Duration::from_millis(351), ..AdversarialMeter::new() },
            QuotaKind::WallTime,
        ),
        (AdversarialMeter { network: 76, ..AdversarialMeter::new() }, QuotaKind::NetworkBytes),
    ];
    let mut kinds = Vec::new();
    for (meter, expected) in cases {
        let mut guard = QuotaGuard::new(adversarial_budget());
        let err: QuotaExceeded = guard
            .checkpoint(&meter, Stage::Layout)
            .expect_err("每项各自越界必须触发");
        assert_eq!(err.kind, expected);
        assert!(err.limit.contains(expected.label()), "上限文案须含项名：{}", err.limit);
        assert!(err.used.contains(expected.label()), "用量文案须含项名：{}", err.used);
        kinds.push(err.kind);
    }
    kinds.sort_by_key(|k| format!("{k:?}"));
    let mut unique = kinds.clone();
    unique.dedup();
    assert_eq!(unique.len(), 5, "五项的 QuotaKind 必须互不相同");
}

#[test]
fn qa_b4_exactly_at_limit_never_fires() {
    // 边界：恰好等于上限不超限（独立数值）。
    let meter = AdversarialMeter {
        documents: 4,
        memory: 200,
        cpu: Duration::from_millis(250),
        wall: Duration::from_millis(350),
        network: 75,
    };
    let mut guard = QuotaGuard::new(adversarial_budget());
    assert!(guard.checkpoint(&meter, Stage::Step).is_ok());
}

#[test]
fn qa_b4_multi_overrun_reports_design_order_first() {
    // 多项同时超限：判定顺序 文档数→内存→CPU→墙钟→网络，首项必须是文档数。
    let meter = AdversarialMeter {
        documents: 9,
        memory: 999,
        cpu: Duration::from_secs(9),
        wall: Duration::from_secs(9),
        network: 999,
    };
    let mut guard = QuotaGuard::new(adversarial_budget());
    let err = guard.checkpoint(&meter, Stage::Extract).expect_err("必然超限");
    assert_eq!(err.kind, QuotaKind::Documents);
}

#[test]
fn qa_b2_degraded_meter_still_detects_wall_and_documents() {
    // 降级路径：只有墙钟与文档数可用，两项各自仍能判超限。
    let wall_case = WallDocOnlyMeter { wall: Duration::from_millis(351), documents: 0 };
    let mut guard = QuotaGuard::new(adversarial_budget());
    let err = guard.checkpoint(&wall_case, Stage::Load).expect_err("墙钟应超限");
    assert_eq!(err.kind, QuotaKind::WallTime);
    assert!(err.to_string().contains("墙钟时间"));

    let doc_case = WallDocOnlyMeter { wall: Duration::ZERO, documents: 5 };
    let mut guard = QuotaGuard::new(adversarial_budget());
    let err = guard.checkpoint(&doc_case, Stage::Paint).expect_err("文档数应超限");
    assert_eq!(err.kind, QuotaKind::Documents);
    assert!(err.to_string().contains("并发文档数"));
}

#[test]
fn qa_b2_degraded_meter_defaults_are_not_false_positives() {
    // 降级下 CPU/内存/网络读数缺失（默认 0），不得被误判为超限。
    let meter = WallDocOnlyMeter { wall: Duration::from_millis(100), documents: 2 };
    let mut guard = QuotaGuard::new(adversarial_budget());
    assert!(guard.checkpoint(&meter, Stage::Style).is_ok());
    let usage: Usage = guard.usage();
    assert_eq!(usage.cpu_time, Duration::ZERO);
    assert_eq!(usage.memory_bytes, 0);
    assert_eq!(usage.network_bytes, 0);
}

#[test]
fn qa_b2_unsupported_backend_safe_signatures() {
    // 降级后端的安全签名与中文文案（在 Windows 上也必须能跑）。
    use zl_platform::quota::{JobLimits, JobObject, UnsupportedQuota, QuotaBackend};
    let backend = UnsupportedQuota;
    assert_eq!(backend.thread_cpu_time(), None);
    assert_eq!(backend.process_memory(), None);
    let err = JobObject::from_backend(&backend, JobLimits::default())
        .err()
        .expect("降级后端不支持建作业");
    assert!(err.to_string().contains("不支持"), "文案须为中文：{err}");
    // 安全函数本身可无分支调用。
    let _: Option<Duration> = zl_platform::quota::thread_cpu_time();
    let _ = zl_platform::quota::process_memory();
}

// ---------------------------------------------------------------- B-6 队列

#[test]
fn qa_b6_negative_priorities_sort_descending() {
    // 独立向量：含负优先级，验证排序键是 priority 降序而非绝对值。
    let mut queue = ReadyQueue::new(5);
    for (id, prio) in [(1, -5), (2, 3), (3, 0), (4, -1), (5, 3)] {
        queue.push(TaskId(id), prio);
    }
    let order: Vec<u64> = (0..5)
        .map(|_| queue.pop().expect("名额充足").task.0)
        .collect();
    assert_eq!(order, vec![2, 5, 3, 4, 1]);
}

#[test]
fn qa_b6_same_priority_strictly_submission_order_with_interleave() {
    // 交错提交：高优先级之间也必须按提交序。
    let mut queue = ReadyQueue::new(4);
    queue.push(TaskId(10), 0);
    queue.push(TaskId(20), 9);
    queue.push(TaskId(30), 9);
    queue.push(TaskId(40), 4);
    let seqs: Vec<(u64, u64)> = (0..4)
        .map(|_| {
            let e = queue.pop().expect("有名额");
            (e.task.0, e.submitted_seq)
        })
        .collect();
    assert_eq!(seqs, vec![(20, 2), (30, 3), (40, 4), (10, 1)]);
}

#[test]
fn qa_b6_no_preemption_even_with_two_high_priority_arrivals() {
    // 不抢占：运行中低优先级不被两个后来高优先级挤掉。
    let mut queue = ReadyQueue::new(1);
    queue.push(TaskId(1), -10);
    let running = queue.pop().expect("低优先级先跑");
    assert_eq!(running.task, TaskId(1));
    queue.push(TaskId(2), 100);
    queue.push(TaskId(3), 100);
    assert!(queue.pop().is_none(), "名额占用时高优先级也只能等");
    assert_eq!(queue.running(), 1);
    queue.finish();
    assert_eq!(queue.pop().map(|e| e.task), Some(TaskId(2)));
    assert!(queue.pop().is_none(), "名额再次占用");
}

#[test]
fn qa_b6_peak_concurrency_never_exceeds_limit() {
    // 峰值并发：max=3，7 个任务，finish 后再出队也不抬高峰值。
    let mut queue = ReadyQueue::new(3);
    for id in 1..=7 {
        queue.push(TaskId(id), 0);
    }
    for expected_running in 1..=3 {
        assert!(queue.pop().is_some());
        assert_eq!(queue.running(), expected_running);
        assert_eq!(queue.max_concurrent(), expected_running, "峰值随出队递增至上限");
    }
    assert!(queue.pop().is_none());
    assert_eq!(queue.len(), 4);
    queue.finish();
    queue.finish();
    assert!(queue.pop().is_some());
    assert_eq!(queue.max_concurrent(), 3, "峰值不能被后续出队抬高");
}

#[test]
fn qa_b6_empty_queue_and_finish_saturating() {
    // 空队列 / 多余 finish 不得让运行数变负。
    let mut queue = ReadyQueue::new(2);
    assert!(queue.pop().is_none());
    assert!(queue.is_empty());
    assert_eq!(queue.len(), 0);
    queue.finish();
    queue.finish();
    queue.finish();
    assert_eq!(queue.running(), 0);
}

#[test]
fn qa_b6_submitted_seq_keeps_increasing_after_finish() {
    // 提交序号跨 finish 不重置，且从 1 起。
    let mut queue = ReadyQueue::new(2);
    queue.push(TaskId(1), 0);
    let first = queue.pop().expect("出队");
    assert_eq!(first.submitted_seq, 1);
    queue.finish();
    queue.push(TaskId(2), 0);
    let second = queue.pop().expect("出队");
    assert_eq!(second.submitted_seq, 2);
}

#[test]
fn qa_b6_default_priority_is_zero_on_task_and_spec() {
    // 缺省优先级 0 有定义：TaskSpec 与 Task 两处都是 0。
    let spec = TaskSpec::default();
    assert_eq!(spec.priority, 0);
    let task = Task::from_spec(TaskId(77), spec);
    assert_eq!(task.priority, 0);
    let mut queue = ReadyQueue::new(1);
    queue.push(task.id, task.priority);
    assert_eq!(queue.pop(), Some(ReadyEntry { task: TaskId(77), priority: 0, submitted_seq: 1 }));
}

#[test]
fn qa_b6_zero_concurrency_treated_as_one() {
    // 独立向量：max=0 按 1 处理，三种优先级仍按序。
    let mut queue = ReadyQueue::new(0);
    queue.push(TaskId(1), -2);
    queue.push(TaskId(2), 5);
    assert_eq!(queue.pop().map(|e| e.task), Some(TaskId(2)));
    assert!(queue.pop().is_none(), "等价于上限 1");
}

#[test]
fn qa_b6_many_scrambled_priorities_come_out_sorted() {
    // 大量乱序优先级：整体有序即排序键正确。
    let mut queue = ReadyQueue::new(20);
    let priorities = [7, -3, 0, 7, 2, -9, 5, 0, 2, -3];
    for (i, prio) in priorities.iter().enumerate() {
        queue.push(TaskId(i as u64 + 1), *prio);
    }
    let mut got: Vec<i32> = (0..priorities.len())
        .map(|_| queue.pop().expect("有名额").priority)
        .collect();
    let mut expected = priorities.to_vec();
    expected.sort_by(|a, b| b.cmp(a));
    assert_eq!(got, expected);
    got.dedup();
    // 同优先级按提交序的间接证据：重复值仍存在（未被去重逻辑吞掉）。
    assert_eq!(got.len(), 6, "不同优先级值应有 6 种");
}

// ---------------------------------------------------------------- B-7 步执行器

/// QA 独立实现的 StepContext 假上下文（与工程师的 FakeState 不同）。
#[derive(Default)]
struct AdversarialCtx {
    tasks: HashMap<u64, Task>,
    queued: HashMap<u64, u64>,
    approval: bool,
    usage_writes: Vec<(TaskId, Usage)>,
}

impl AdversarialCtx {
    fn insert(&mut self, task: Task) {
        self.tasks.insert(task.id.0, task);
    }
}

impl StepContext for AdversarialCtx {
    fn task(&self, id: TaskId) -> Option<&Task> {
        self.tasks.get(&id.0)
    }
    fn task_mut(&mut self, id: TaskId) -> Option<&mut Task> {
        self.tasks.get_mut(&id.0)
    }
    fn update_usage(&mut self, id: TaskId, usage: Usage) -> Result<(), SchedError> {
        self.usage_writes.push((id, usage));
        let task = self.tasks.get_mut(&id.0).ok_or(SchedError::TaskNotFound(id))?;
        task.usage = usage;
        Ok(())
    }
    fn queued_ns(&self, id: TaskId) -> Option<u64> {
        self.queued.get(&id.0).copied()
    }
    fn needs_approval(&self, _id: TaskId, _action: &Action) -> bool {
        self.approval
    }
    fn approval_id(&self, _id: TaskId) -> zl_task::ApprovalId {
        zl_task::ApprovalId(42)
    }
}

fn qa_running_task(id: u64, budget: Budget, priority: i32) -> Task {
    let spec = TaskSpec {
        name: format!("QA 独立任务 {id}"),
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

fn qa_tight_wall_budget() -> Budget {
    Budget {
        max_documents: 16,
        max_memory_bytes: Some(u64::MAX),
        cpu_time: Duration::from_secs(30),
        wall_time: Duration::from_millis(40),
        network_bytes: Some(u64::MAX),
    }
}

fn qa_loose_budget() -> Budget {
    Budget {
        wall_time: Duration::from_secs(9),
        cpu_time: Duration::from_secs(9),
        ..Budget::default()
    }
}

/// 独立短阶段：睡 55ms（与工程师的 60ms 不同）。
fn qa_short_overrun_step() -> Step {
    Step { seq: 3, actions: vec![Action::Wait { ms: 55 }], template: None }
}

fn qa_tiny_step() -> Step {
    Step { seq: 5, actions: vec![Action::Wait { ms: 1 }], template: None }
}

#[test]
fn qa_b7_wall_overrun_short_stage_enters_failed() {
    let clock = SystemClock;
    let now = || clock.monotonic_ns();
    let mut ctx = AdversarialCtx::default();
    ctx.insert(qa_running_task(101, qa_tight_wall_budget(), 0));
    let err = execute_step(&mut ctx, TaskId(101), qa_short_overrun_step(), &now)
        .expect_err("墙钟超限应失败");
    assert!(matches!(err, SchedError::Quota(ref q) if q.kind == QuotaKind::WallTime));
    assert_eq!(ctx.task(TaskId(101)).map(|t| t.state), Some(zl_task::TaskState::Failed));
}

#[test]
fn qa_b7_trigger_to_failed_measured_by_monotonic_ns_under_one_second() {
    // 硬口径：不得用墙钟、不得冻结时钟；用 Clock::monotonic_ns() 前后测。
    let clock = SystemClock;
    let now = || clock.monotonic_ns();
    let mut ctx = AdversarialCtx::default();
    ctx.insert(qa_running_task(102, qa_tight_wall_budget(), 0));
    let t0 = clock.monotonic_ns();
    let _ = execute_step(&mut ctx, TaskId(102), qa_short_overrun_step(), &now);
    let elapsed = clock.monotonic_ns().saturating_sub(t0);
    assert!(elapsed >= 40_000_000, "阶段确实耗时（非冻结）：{elapsed} ns");
    assert!(elapsed < 1_000_000_000, "触发→Failed 须 <1s，实际 {elapsed} ns");
}

#[test]
fn qa_b7_failure_reason_names_the_quota_item() {
    let clock = SystemClock;
    let now = || clock.monotonic_ns();
    let mut ctx = AdversarialCtx::default();
    ctx.insert(qa_running_task(103, qa_tight_wall_budget(), 0));
    let err = execute_step(&mut ctx, TaskId(103), qa_short_overrun_step(), &now)
        .expect_err("墙钟超限应失败");
    let text = err.to_string();
    assert!(text.contains("墙钟时间"), "错误文案须含配额项名：{text}");
    // 时间线的失败检查点同样带项名。
    let check = ctx
        .task(TaskId(103))
        .expect("任务存在")
        .timeline
        .events()
        .iter()
        .rev()
        .find(|e| e.kind == TimelineKind::QuotaChecked)
        .expect("须有配额检查点");
    assert_eq!(check.data.get("reason").and_then(zl_json::Value::as_str), Some("墙钟时间"));
    assert!(!check.data.get("limit").and_then(zl_json::Value::as_str).unwrap_or("").is_empty());
    assert!(!check.data.get("used").and_then(zl_json::Value::as_str).unwrap_or("").is_empty());
}

#[test]
fn qa_b7_timeline_last_event_is_failure_with_full_history() {
    let clock = SystemClock;
    let now = || clock.monotonic_ns();
    let mut ctx = AdversarialCtx::default();
    ctx.insert(qa_running_task(104, qa_tight_wall_budget(), 0));
    let before = ctx.task(TaskId(104)).map(|t| t.timeline.len()).unwrap_or(0);
    assert!(execute_step(&mut ctx, TaskId(104), qa_short_overrun_step(), &now).is_err());
    let events = ctx.task(TaskId(104)).expect("任务存在").timeline.events().to_vec();
    assert!(events.len() > before + 3, "失败前后时间线须完整保留");
    assert_eq!(events[before].kind, TimelineKind::Scheduled);
    assert_eq!(events[before + 1].kind, TimelineKind::StepStarted);
    assert!(events.iter().any(|e| e.kind == TimelineKind::QuotaChecked));
    let last = events.last().expect("须有末条");
    assert_eq!(last.kind, TimelineKind::StateChange);
    let trigger = last.data.get("trigger").and_then(zl_json::Value::as_str).unwrap_or("");
    assert!(trigger.contains("Fail") && trigger.contains("Quota"), "末条须是失败事件：{trigger}");
    assert_eq!(last.data.get("to").and_then(zl_json::Value::as_str), Some("Failed"));
}

#[test]
fn qa_b7_concurrent_other_task_artifact_byte_identical() {
    // 实验组：任务 201 墙钟超限；对照组：任务 201 配额宽松。
    // 之后两组各自对任务 202 用同一冻结时钟执行，产物必须逐字节一致。
    let clock = SystemClock;
    let real_now = || clock.monotonic_ns();
    let probe_now = || 314_159_265u64;
    let mut experimental = AdversarialCtx::default();
    experimental.insert(qa_running_task(201, qa_tight_wall_budget(), 0));
    experimental.insert(qa_running_task(202, qa_loose_budget(), 0));
    let mut control = AdversarialCtx::default();
    control.insert(qa_running_task(201, qa_loose_budget(), 0));
    control.insert(qa_running_task(202, qa_loose_budget(), 0));

    let over = qa_short_overrun_step();
    assert!(execute_step(&mut experimental, TaskId(201), over.clone(), &real_now).is_err());
    assert!(execute_step(&mut control, TaskId(201), over, &real_now).is_ok());

    let report_a = execute_step(&mut experimental, TaskId(202), qa_tiny_step(), &probe_now)
        .expect("实验组对照任务应成功");
    let report_b = execute_step(&mut control, TaskId(202), qa_tiny_step(), &probe_now)
        .expect("对照组任务应成功");
    assert_eq!(report_a.events, report_b.events);

    let bytes_a = zl_json::to_string(
        &experimental.task(TaskId(202)).expect("存在").timeline.export(),
    );
    let bytes_b = zl_json::to_string(&control.task(TaskId(202)).expect("存在").timeline.export());
    assert_eq!(bytes_a, bytes_b, "另一个任务的产物必须逐字节一致");
}

#[test]
fn qa_b7_scheduling_decision_written_to_timeline() {
    // 独立向量：入队基准 5000ns，now=9_000_000 → wait=8_995_000ns，优先级 -2。
    let mut ctx = AdversarialCtx::default();
    let mut task = qa_running_task(203, qa_loose_budget(), -2);
    task.set_clock_ns(5000);
    ctx.queued.insert(203, 5000);
    ctx.insert(task);
    let now = || 9_000_000u64;
    execute_step(&mut ctx, TaskId(203), qa_tiny_step(), &now).expect("应成功");
    let scheduled = ctx
        .task(TaskId(203))
        .expect("存在")
        .timeline
        .events()
        .iter()
        .find(|e| e.kind == TimelineKind::Scheduled)
        .expect("须有调度决策事件");
    assert_eq!(scheduled.data.get("node").and_then(zl_json::Value::as_str), Some("Local"));
    assert_eq!(scheduled.data.get("wait_ns").and_then(zl_json::Value::as_i64), Some(8_995_000));
    let reason = scheduled.data.get("reason").and_then(zl_json::Value::as_str).unwrap_or("");
    assert!(reason.contains("优先级 -2"), "原因须写优先级：{reason}");
    assert_eq!(scheduled.data.get("priority").and_then(zl_json::Value::as_i64), Some(-2));
}

#[test]
fn qa_b7_memory_overrun_fails_only_at_stage_boundary() {
    // B-7⑦：内存场景只判阶段边界 Failed(Quota(Memory))，不判「不影响他人」。
    let clock = SystemClock;
    let now = || clock.monotonic_ns();
    let budget = Budget { max_memory_bytes: Some(1), ..qa_loose_budget() };
    let mut ctx = AdversarialCtx::default();
    ctx.insert(qa_running_task(204, budget, 0));
    let err = execute_step(&mut ctx, TaskId(204), qa_tiny_step(), &now).expect_err("内存超限");
    assert!(matches!(err, SchedError::Quota(ref q) if q.kind == QuotaKind::Memory));
    assert_eq!(ctx.task(TaskId(204)).map(|t| t.state), Some(zl_task::TaskState::Failed));
}

#[test]
fn qa_b7_missing_task_and_step_flag_reset() {
    // 错误路径 + RAII 复位（独立向量）。
    let now = || 7_000_000u64;
    let mut ctx = AdversarialCtx::default();
    let err = execute_step(&mut ctx, TaskId(777), qa_tiny_step(), &now).expect_err("任务不存在");
    assert!(err.to_string().contains("T-777"));

    ctx.insert(qa_running_task(205, qa_tight_wall_budget(), 0));
    let clock = SystemClock;
    let real_now = || clock.monotonic_ns();
    let _ = execute_step(&mut ctx, TaskId(205), qa_short_overrun_step(), &real_now);
    assert!(!ctx.task(TaskId(205)).expect("存在").step_in_progress, "失败返回也须复位步标记");
}

#[test]
fn qa_b7_generic_stepcontext_proves_no_kernel_dependency() {
    // 编译期证据：自定义 StepContext 即可驱动 execute_step，无需 KernelState。
    fn accepts_generic<S: StepContext>(_ctx: &mut S) {}
    let mut ctx = AdversarialCtx::default();
    accepts_generic(&mut ctx);
    let now = || 1u64;
    let err = execute_step(&mut ctx, TaskId(999), qa_tiny_step(), &now).unwrap_err();
    assert!(matches!(err, SchedError::TaskNotFound(TaskId(999))));
    // SchedError 定义在 zl-sched：可用 zl_sched::SchedError 类型名直接引用。
    let _: SchedError = err;
    // FailReason 来自 zl-task，确认配额失败走的是 Fail(Quota(..)) 语义而非其它原因。
    let _ = FailReason::Quota(QuotaKind::WallTime);
}
