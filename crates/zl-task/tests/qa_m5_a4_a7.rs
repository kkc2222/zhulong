//! 独立 QA 验收：M5 批次 A 的 A4–A7（ID/配额、状态机、Task、步与动作）。
//!
//! 本文件的期望表**不复用**工程师用例：
//!   - 状态机合法边逐条抄自 `docs/01-prd.md` §4.3 的 Mermaid 状态图（唯一真相）；
//!   - 配额判定顺序抄自 `docs/05-m5-design.md` §5.3；
//!   - 字段清单抄自 §5.5 / 裁定 C-12、C-13、C-14、C-23；
//!   - 动作分类抄自 §5.4 / A-9。
//! 另外用 `include_str!` 对生产源码做结构性断言（字段数、唯一赋值点、无 export 等）。

use std::any::TypeId;
use std::collections::HashSet;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use zl_engine::Viewport;
use zl_json::Value;
use zl_principal::{ApprovalId as PrincipalApprovalId, NetworkContextId, PrincipalId, TaskPolicy};
use zl_task::{
    classify, transition, Action, ActionClass, ApprovalId, Budget, DocId, DocumentEntry,
    ElevationReason, ExportError, ExtractTemplate, FailReason, Goal, IdAllocator, InvalidTransition,
    Mode, QuotaKind, RenderLevel, Step, StepEvent, Task, TaskError, TaskExport, TaskId, TaskSpec,
    TaskState, TemplateField, Timeline, TimelineEvent, TimelineKind, TimelinePolicy, Trigger, Usage,
};

// =====================================================================
// 独立 oracle：PRD §4.3 的 18 条合法边（含自环 Running → Running）
// ---------------------------------------------------------------------
// [Created]   --Submit----------> Queued
// [Created]   --Reject----------> Rejected          (C-15)
// [Queued]    --Schedule--------> Running
// [Queued]    --Cancel----------> Cancelled
// [Running]   --StepDone--------> Running           (自环)
// [Running]   --NeedInput-------> WaitingForInput
// [Running]   --NeedApproval----> WaitingApproval
// [Running]   --Pause-----------> Paused
// [Running]   --Succeed---------> Succeeded
// [Running]   --Fail------------> Failed
// [Running]   --Cancel----------> Cancelled
// [WaitingForInput]  --InputGiven-----> Running
// [WaitingForInput]  --Cancel--------> Cancelled
// [WaitingApproval]  --ApprovalGranted-> Running
// [WaitingApproval]  --ApprovalRejected> Failed
// [WaitingApproval]  --Cancel--------> Cancelled
// [Paused]    --Resume----------> Queued
// [Paused]    --Cancel----------> Cancelled
// 注意：PRD 中 **没有** Created → Cancelled 边，也没有任何终态出边。
// =====================================================================

fn trigger_tag(trigger: &Trigger) -> &'static str {
    match trigger {
        Trigger::Submit => "Submit",
        Trigger::Schedule => "Schedule",
        Trigger::StepDone => "StepDone",
        Trigger::NeedInput => "NeedInput",
        Trigger::InputGiven => "InputGiven",
        Trigger::NeedApproval => "NeedApproval",
        Trigger::ApprovalGranted => "ApprovalGranted",
        Trigger::ApprovalRejected => "ApprovalRejected",
        Trigger::Pause => "Pause",
        Trigger::Resume => "Resume",
        Trigger::Cancel => "Cancel",
        Trigger::Succeed => "Succeed",
        Trigger::Fail(_) => "Fail",
        Trigger::Reject(_) => "Reject",
    }
}

fn all_states() -> [TaskState; 10] {
    [
        TaskState::Created,
        TaskState::Queued,
        TaskState::Running,
        TaskState::WaitingForInput,
        TaskState::WaitingApproval,
        TaskState::Paused,
        TaskState::Succeeded,
        TaskState::Failed,
        TaskState::Rejected,
        TaskState::Cancelled,
    ]
}

/// 14 个 Trigger 变体（Fail/Reject 用两种不同 FailReason 各代表一类）。
fn all_triggers() -> Vec<Trigger> {
    vec![
        Trigger::Submit,
        Trigger::Schedule,
        Trigger::StepDone,
        Trigger::NeedInput,
        Trigger::InputGiven,
        Trigger::NeedApproval,
        Trigger::ApprovalGranted,
        Trigger::ApprovalRejected,
        Trigger::Pause,
        Trigger::Resume,
        Trigger::Cancel,
        Trigger::Succeed,
        Trigger::Fail(FailReason::StepFailed("qa".to_string())),
        Trigger::Reject(FailReason::GoalUnsupported),
    ]
}

/// 我自己按 PRD §4.3 建立的合法边期望表（与工程师测试无继承关系）。
fn prd_legal_edges() -> Vec<(TaskState, &'static str, TaskState)> {
    use TaskState as S;
    vec![
        (S::Created, "Submit", S::Queued),
        (S::Created, "Reject", S::Rejected),
        (S::Queued, "Schedule", S::Running),
        (S::Queued, "Cancel", S::Cancelled),
        (S::Running, "StepDone", S::Running),
        (S::Running, "NeedInput", S::WaitingForInput),
        (S::Running, "NeedApproval", S::WaitingApproval),
        (S::Running, "Pause", S::Paused),
        (S::Running, "Succeed", S::Succeeded),
        (S::Running, "Fail", S::Failed),
        (S::Running, "Cancel", S::Cancelled),
        (S::WaitingForInput, "InputGiven", S::Running),
        (S::WaitingForInput, "Cancel", S::Cancelled),
        (S::WaitingApproval, "ApprovalGranted", S::Running),
        (S::WaitingApproval, "ApprovalRejected", S::Failed),
        (S::WaitingApproval, "Cancel", S::Cancelled),
        (S::Paused, "Resume", S::Queued),
        (S::Paused, "Cancel", S::Cancelled),
    ]
}

/// 每条合法边生成一个**独立**测试用例，并顺带校验我自己的期望表项存在。
macro_rules! qa_edge {
    ($name:ident, $from:expr, $trigger:expr, $to:expr) => {
        #[test]
        fn $name() {
            let trigger = $trigger;
            assert!(
                prd_legal_edges().contains(&($from, trigger_tag(&trigger), $to)),
                "QA 期望表自身缺边"
            );
            assert_eq!(
                transition($from, &trigger),
                Ok($to),
                "PRD §4.3 合法边 {:?} --{:?}--> {:?}",
                $from,
                trigger,
                $to
            );
        }
    };
}

qa_edge!(qa_合法边_01_Created_Submit_Queued, TaskState::Created, Trigger::Submit, TaskState::Queued);
qa_edge!(qa_合法边_02_Created_Reject_Rejected, TaskState::Created, Trigger::Reject(FailReason::GoalUnsupported), TaskState::Rejected);
qa_edge!(qa_合法边_03_Queued_Schedule_Running, TaskState::Queued, Trigger::Schedule, TaskState::Running);
qa_edge!(qa_合法边_04_Queued_Cancel_Cancelled, TaskState::Queued, Trigger::Cancel, TaskState::Cancelled);
qa_edge!(qa_合法边_05_Running_StepDone_Running, TaskState::Running, Trigger::StepDone, TaskState::Running);
qa_edge!(qa_合法边_06_Running_NeedInput_WaitingForInput, TaskState::Running, Trigger::NeedInput, TaskState::WaitingForInput);
qa_edge!(qa_合法边_07_Running_NeedApproval_WaitingApproval, TaskState::Running, Trigger::NeedApproval, TaskState::WaitingApproval);
qa_edge!(qa_合法边_08_Running_Pause_Paused, TaskState::Running, Trigger::Pause, TaskState::Paused);
qa_edge!(qa_合法边_09_Running_Succeed_Succeeded, TaskState::Running, Trigger::Succeed, TaskState::Succeeded);
qa_edge!(qa_合法边_10_Running_Fail_Failed, TaskState::Running, Trigger::Fail(FailReason::Internal("qa".to_string())), TaskState::Failed);
qa_edge!(qa_合法边_11_Running_Cancel_Cancelled, TaskState::Running, Trigger::Cancel, TaskState::Cancelled);
qa_edge!(qa_合法边_12_WaitingForInput_InputGiven_Running, TaskState::WaitingForInput, Trigger::InputGiven, TaskState::Running);
qa_edge!(qa_合法边_13_WaitingForInput_Cancel_Cancelled, TaskState::WaitingForInput, Trigger::Cancel, TaskState::Cancelled);
qa_edge!(qa_合法边_14_WaitingApproval_ApprovalGranted_Running, TaskState::WaitingApproval, Trigger::ApprovalGranted, TaskState::Running);
qa_edge!(qa_合法边_15_WaitingApproval_ApprovalRejected_Failed, TaskState::WaitingApproval, Trigger::ApprovalRejected, TaskState::Failed);
qa_edge!(qa_合法边_16_WaitingApproval_Cancel_Cancelled, TaskState::WaitingApproval, Trigger::Cancel, TaskState::Cancelled);
qa_edge!(qa_合法边_17_Paused_Resume_Queued, TaskState::Paused, Trigger::Resume, TaskState::Queued);
qa_edge!(qa_合法边_18_Paused_Cancel_Cancelled, TaskState::Paused, Trigger::Cancel, TaskState::Cancelled);

#[test]
fn qa_状态机_140组全笛卡尔积与PRD期望表逐组一致() {
    let table = prd_legal_edges();
    assert_eq!(table.len(), 18, "PRD §4.3 的合法边数应为 18");
    let (mut legal, mut illegal) = (0, 0);
    for from in all_states() {
        for trigger in all_triggers() {
            let expected = table.iter().find(|(f, t, _)| *f == from && *t == trigger_tag(&trigger));
            let got = transition(from, &trigger);
            match expected {
                Some(&(_, _, to)) => {
                    assert_eq!(got, Ok(to), "合法边 {:?} + {:?}", from, trigger);
                    legal += 1;
                }
                None => {
                    assert_eq!(
                        got.unwrap_err(),
                        InvalidTransition { from, trigger: trigger.clone() },
                        "非法边 {:?} + {:?} 的错误字段必须逐个正确",
                        from,
                        trigger
                    );
                    illegal += 1;
                }
            }
        }
    }
    assert_eq!((legal, illegal), (18, 122), "10 状态 × 14 触发器 = 140 组");
}

#[test]
fn qa_状态机_至少10个非法转移反例字段双断言() {
    let cases: Vec<(TaskState, Trigger)> = vec![
        (TaskState::Created, Trigger::Schedule),
        (TaskState::Created, Trigger::Cancel), // PRD 没有 Created → Cancelled
        (TaskState::Created, Trigger::Fail(FailReason::Internal("x".into()))),
        (TaskState::Queued, Trigger::Submit),
        (TaskState::Queued, Trigger::Succeed),
        (TaskState::Running, Trigger::InputGiven),
        (TaskState::Running, Trigger::Resume),
        (TaskState::Running, Trigger::ApprovalGranted),
        (TaskState::WaitingForInput, Trigger::Submit),
        (TaskState::WaitingApproval, Trigger::NeedInput),
        (TaskState::Paused, Trigger::Schedule),
        (TaskState::Paused, Trigger::Succeed),
    ];
    assert!(cases.len() >= 10);
    for (from, trigger) in cases {
        let err = transition(from, &trigger).unwrap_err();
        assert_eq!(err.from, from, "from 字段错误：{trigger:?}");
        assert_eq!(err.trigger, trigger, "trigger 字段错误：{from:?}");
    }
}

#[test]
fn qa_状态机_4终态乘14触发器56组程序化全拒() {
    let terminals = [TaskState::Succeeded, TaskState::Failed, TaskState::Rejected, TaskState::Cancelled];
    let triggers = all_triggers();
    let mut seen: HashSet<(TaskState, &'static str)> = HashSet::new();
    let mut count = 0usize;
    for from in terminals {
        for trigger in &triggers {
            assert!(seen.insert((from, trigger_tag(trigger))), "重复组合被生成");
            let err = transition(from, trigger).unwrap_err();
            assert_eq!(err.from, from, "终态 {from:?} 收到 {trigger:?} 却未拒绝");
            assert_eq!(err.trigger, trigger.clone());
            count += 1;
        }
    }
    assert_eq!(count, 56, "4 终态 × 14 触发器 = 56 组，一组不能漏");
    for state in terminals {
        assert!(state.is_terminal());
    }
}

#[test]
fn qa_状态机_同输入两次调用完全一致且源码无可变全局() {
    for from in all_states() {
        for trigger in all_triggers() {
            assert_eq!(transition(from, &trigger), transition(from, &trigger), "{from:?}/{trigger:?}");
        }
    }
    let src = include_str!("../src/state.rs");
    for forbidden in ["static mut", "Mutex", "RwLock", "OnceCell", "OnceLock", "RefCell", "Cell<", "thread_local"] {
        assert!(!src.contains(forbidden), "state.rs 出现可变全局状态：{forbidden}");
    }
}

#[test]
fn qa_状态机_Fail两种失败原因都只从Running出发() {
    let reasons = [
        FailReason::Quota(QuotaKind::Documents),
        FailReason::StepFailed("爆炸".to_string()),
        FailReason::ApprovalRejected,
        FailReason::GoalUnsupported,
        FailReason::ModeInvalid,
        FailReason::PermissionDenied,
        FailReason::Internal("i".to_string()),
    ];
    for reason in reasons {
        assert_eq!(transition(TaskState::Running, &Trigger::Fail(reason.clone())), Ok(TaskState::Failed));
        for from in all_states().iter().copied().filter(|s| *s != TaskState::Running) {
            assert_eq!(
                transition(from, &Trigger::Fail(reason.clone())).unwrap_err(),
                InvalidTransition { from, trigger: Trigger::Fail(reason.clone()) },
                "Fail 只能从 Running 出发"
            );
        }
    }
}

#[test]
fn qa_状态机_Reject只允许Created到Rejected_C15() {
    let reasons = [
        FailReason::GoalUnsupported,
        FailReason::PermissionDenied,
        FailReason::ModeInvalid,
        FailReason::StepFailed("x".into()),
    ];
    for reason in reasons {
        assert_eq!(
            transition(TaskState::Created, &Trigger::Reject(reason.clone())),
            Ok(TaskState::Rejected)
        );
        for from in all_states().iter().copied().filter(|s| *s != TaskState::Created) {
            let err = transition(from, &Trigger::Reject(reason.clone())).unwrap_err();
            assert_eq!(err.from, from);
            assert_eq!(err.trigger, Trigger::Reject(reason.clone()));
        }
    }
}

// ==================== A4：ID 与配额 ====================

#[test]
fn qa_A4_TaskId与DocId从1单调且不复用() {
    let mut allocator = IdAllocator::new();
    assert_eq!(allocator.next_task(), TaskId(1));
    assert_eq!(allocator.next_doc(), DocId(1));
    assert_eq!(allocator.next_doc(), DocId(2));
    assert_eq!(allocator.next_task(), TaskId(2));
    assert_eq!(allocator.next_task(), TaskId(3));
    assert_eq!(allocator.next_doc(), DocId(3));
    assert_eq!(allocator.next_task(), TaskId(4), "分配过的 ID 不能复用");
    let mut clone = allocator.clone();
    assert_eq!(clone.next_task(), TaskId(5), "克隆体独立计数");
    assert_eq!(allocator.next_task(), TaskId(5));
}

#[test]
fn qa_A4_审批ID是同一类型而非结构相似_TypeId证明() {
    let a = TypeId::of::<ApprovalId>();
    let b = TypeId::of::<PrincipalApprovalId>();
    assert_eq!(a, b, "zl_task::ApprovalId 必须是 zl_principal::ApprovalId 的 re-export");
    let id: ApprovalId = PrincipalApprovalId(7);
    assert_eq!(id.0, 7);
}

#[test]
fn qa_A4_Budget缺省逐字段等于拍板值() {
    let budget = Budget::default();
    assert_eq!(budget.max_documents, 8);
    assert_eq!(budget.max_memory_bytes, Some(268_435_456));
    assert_eq!(budget.cpu_time, Duration::from_secs(60));
    assert_eq!(budget.wall_time, Duration::from_secs(300));
    assert_eq!(budget.network_bytes, Some(67_108_864));
}

#[test]
fn qa_A4_五项配额各自单独越界返回互不相同QuotaKind() {
    let budget = Budget {
        max_documents: 2,
        max_memory_bytes: Some(100),
        cpu_time: Duration::from_secs(1),
        wall_time: Duration::from_secs(2),
        network_bytes: Some(50),
    };
    let at_limit = Usage {
        documents: 2,
        memory_bytes: 100,
        cpu_time: Duration::from_secs(1),
        wall_time: Duration::from_secs(2),
        network_bytes: 50,
    };
    assert_eq!(at_limit.exceeded(&budget), None, "等值不算超限");
    let mut got = Vec::new();
    let variants = [
        Usage { documents: 3, ..at_limit },
        Usage { memory_bytes: 101, ..at_limit },
        Usage { cpu_time: Duration::from_millis(1001), ..at_limit },
        Usage { wall_time: Duration::from_millis(2001), ..at_limit },
        Usage { network_bytes: 51, ..at_limit },
    ];
    for usage in variants.iter() {
        got.push(usage.exceeded(&budget).expect("这一例恰好越过一项"));
    }
    assert_eq!(got.len(), 5);
    let unique: HashSet<QuotaKind> = got.iter().copied().collect();
    assert_eq!(unique.len(), 5, "五个 QuotaKind 必须互不相同");
    assert_eq!(
        got,
        vec![
            QuotaKind::Documents,
            QuotaKind::Memory,
            QuotaKind::CpuTime,
            QuotaKind::WallTime,
            QuotaKind::NetworkBytes
        ]
    );
}

#[test]
fn qa_A4_多项同时超限返回设计判定顺序的首项() {
    let budget = Budget {
        max_documents: 1,
        max_memory_bytes: Some(10),
        cpu_time: Duration::from_secs(1),
        wall_time: Duration::from_secs(2),
        network_bytes: Some(20),
    };
    let base = Usage {
        documents: 1,
        memory_bytes: 10,
        cpu_time: Duration::from_secs(1),
        wall_time: Duration::from_secs(2),
        network_bytes: 20,
    };
    let order = [
        QuotaKind::Documents,
        QuotaKind::Memory,
        QuotaKind::CpuTime,
        QuotaKind::WallTime,
        QuotaKind::NetworkBytes,
    ];
    // 31 种非空超限子集，逐个验证「文档→内存→CPU→墙钟→网络」的判定顺序。
    for mask in 1u8..=31 {
        let mut usage = base;
        if mask & 0b00001 != 0 {
            usage.documents += 1;
        }
        if mask & 0b00010 != 0 {
            usage.memory_bytes += 1;
        }
        if mask & 0b00100 != 0 {
            usage.cpu_time += Duration::from_nanos(1);
        }
        if mask & 0b01000 != 0 {
            usage.wall_time += Duration::from_nanos(1);
        }
        if mask & 0b10000 != 0 {
            usage.network_bytes += 1;
        }
        let expected = (0..5).find(|i| mask & (1 << i) != 0).unwrap();
        assert_eq!(usage.exceeded(&budget), Some(order[expected]), "mask={mask:05b}");
    }
}

#[test]
fn qa_A4_对抗_u64MAX_DurationMAX_零上限() {
    let unlimited = Budget {
        max_documents: u32::MAX,
        max_memory_bytes: None,
        cpu_time: Duration::MAX,
        wall_time: Duration::MAX,
        network_bytes: None,
    };
    let huge = Usage {
        documents: u32::MAX,
        memory_bytes: u64::MAX,
        cpu_time: Duration::MAX,
        wall_time: Duration::MAX,
        network_bytes: u64::MAX,
    };
    assert_eq!(huge.exceeded(&unlimited), None, "None 上限与 MAX 等值都不触发");

    let zero = Budget {
        max_documents: 0,
        max_memory_bytes: Some(0),
        cpu_time: Duration::ZERO,
        wall_time: Duration::ZERO,
        network_bytes: Some(0),
    };
    assert_eq!(Usage::default().exceeded(&zero), None, "0 用量为等值，不算超");
    let one_by_one = [
        (Usage { documents: 1, ..Usage::default() }, QuotaKind::Documents),
        (Usage { memory_bytes: 1, ..Usage::default() }, QuotaKind::Memory),
        (Usage { cpu_time: Duration::from_nanos(1), ..Usage::default() }, QuotaKind::CpuTime),
        (Usage { wall_time: Duration::from_nanos(1), ..Usage::default() }, QuotaKind::WallTime),
        (Usage { network_bytes: 1, ..Usage::default() }, QuotaKind::NetworkBytes),
    ];
    for (usage, kind) in one_by_one.iter() {
        assert_eq!(usage.exceeded(&zero), Some(*kind), "上限 0 的边界：{kind:?}");
    }
    let finite = Budget::default();
    let maxed = Usage {
        cpu_time: Duration::MAX,
        wall_time: Duration::MAX,
        ..Usage::default()
    };
    assert_eq!(maxed.exceeded(&finite), Some(QuotaKind::CpuTime), "Duration::MAX 必须超 60s");
    let max_bytes = Usage {
        documents: 8,
        memory_bytes: u64::MAX,
        network_bytes: 64 * 1024 * 1024,
        ..Usage::default()
    };
    assert_eq!(max_bytes.exceeded(&finite), Some(QuotaKind::Memory));
}

// ==================== A6：Task 模型 ====================

fn qa_task() -> Task {
    Task::from_spec(TaskId(1), TaskSpec::default())
}

#[test]
fn qa_A6_TaskSpec恰好10字段且不含运行期字段() {
    // ① 编译期证明：完整字段列表逐字构造，任何多/少/改名/改类型都会编译失败。
    let spec = TaskSpec {
        name: "qa".to_string(),
        goal: Goal::Driven,
        principal: PrincipalId::new(9),
        mode: Mode::Semantic,
        network_context: NetworkContextId(3),
        budget: Budget::default(),
        priority: -7,
        viewport: Viewport { width: 640.0, height: 480.0 },
        policy: TaskPolicy::default(),
        timeline_policy: TimelinePolicy::default(),
    };
    assert_eq!(spec.priority, -7);

    // ② 源码结构证明：字段恰好 10 个且逐个核对名字（C-12）。
    let src = include_str!("../src/task.rs");
    let production = src.split("#[cfg(test)]").next().unwrap();
    let body = production
        .split("pub struct TaskSpec {")
        .nth(1)
        .expect("TaskSpec 定义缺失")
        .split("\n}")
        .next()
        .unwrap();
    let fields: Vec<&str> = body
        .lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.starts_with("pub ") && line.contains(':') {
                Some(line.split(':').next().unwrap().trim_start_matches("pub ").trim())
            } else {
                None
            }
        })
        .collect();
    assert_eq!(
        fields,
        vec![
            "name",
            "goal",
            "principal",
            "mode",
            "network_context",
            "budget",
            "priority",
            "viewport",
            "policy",
            "timeline_policy"
        ],
        "TaskSpec 必须恰好 10 字段（C-12）"
    );
    for forbidden in ["state", "usage", "documents", "timeline", "parent", "node", "level"] {
        assert!(!fields.contains(&forbidden), "TaskSpec 不得含运行期字段 {forbidden}");
    }
    assert!(body.contains("pub priority: i32"), "C-13 要求 i32");

    // ③ Task 的 level 必须是方法而不是字段（C-23）。
    let task_body = production
        .split("pub struct Task {")
        .nth(1)
        .expect("Task 定义缺失")
        .split("\n}")
        .next()
        .unwrap();
    assert!(!task_body.lines().any(|l| l.trim().starts_with("pub level:")), "level 不能是字段");
    assert!(production.contains("pub fn level(&self) -> RenderLevel"));
}

#[test]
fn qa_A6_缺省priority与step标记以及level按mode派生() {
    let spec = TaskSpec::default();
    assert_eq!(spec.priority, 0, "C-13 缺省 0");
    let mut task = Task::from_spec(TaskId(5), spec);
    assert!(!task.step_in_progress, "C-14 缺省 false");
    assert_eq!(task.priority, 0);
    assert_eq!(task.mode, Mode::Gui);
    assert_eq!(task.level(), RenderLevel::L3);
    // 改 mode 后 level 跟随变化，证明不是独立字段。
    assert_eq!(task.switch_mode(Mode::Semantic, PrincipalId::HUMAN), Ok(Mode::Semantic));
    assert_eq!(task.level(), RenderLevel::L0);
    assert_eq!(task.switch_mode(Mode::Headless, PrincipalId::HUMAN), Ok(Mode::Headless));
    assert_eq!(task.level(), RenderLevel::L2);
    assert_eq!(Mode::Semantic.level_upper_bound(), RenderLevel::L0);
    assert_eq!(Mode::Headless.level_upper_bound(), RenderLevel::L2);
    assert_eq!(Mode::Gui.level_upper_bound(), RenderLevel::L3);
}

/// 步中提前 `Err` 返回：守卫必须在函数返回的 unwind-free 出口复位。
fn qa_步中提前Err返回(task: &mut Task) -> Result<(), &'static str> {
    let mut guard = task.begin_step();
    assert!(guard.task().step_in_progress, "进入步后标记必须为 true");
    return Err("模拟执行失败");
}

#[test]
fn qa_A6_StepGuard正常drop与Err提前返回都复位() {
    let mut task = qa_task();
    {
        let mut guard = task.begin_step();
        assert!(guard.task().step_in_progress);
    }
    assert!(!task.step_in_progress, "① 正常 drop 必须复位");

    assert_eq!(qa_步中提前Err返回(&mut task), Err("模拟执行失败"));
    assert!(!task.step_in_progress, "② Err 提前 return 必须复位");
    // 复位后应允许切模式。
    assert!(task.switch_mode(Mode::Headless, PrincipalId::HUMAN).is_ok());
}

#[test]
fn qa_A6_StepGuard_panic_unwind复位_共享状态回查() {
    let shared = Arc::new(Mutex::new(qa_task()));
    {
        let clone = Arc::clone(&shared);
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            let mut locked = clone.lock().unwrap_or_else(|e| e.into_inner());
            let mut guard = locked.begin_step();
            assert!(guard.task().step_in_progress, "panic 前处于步中");
            panic!("QA 故意触发的步内 panic");
        }));
        assert!(outcome.is_err(), "闭包应当 panic");
    }
    // 重新拿回 task：panic unwind 后守卫已 drop，标记必须为 false。
    let task = shared.lock().unwrap_or_else(|e| e.into_inner());
    assert!(!task.step_in_progress, "③ panic unwind 出口必须复位 step_in_progress");
    assert_eq!(task.state, TaskState::Created, "panic 不应污染状态");
}

#[test]
fn qa_A6_StepGuard嵌套调用外层退出后最终复位() {
    let mut task = qa_task();
    {
        let mut outer = task.begin_step();
        assert!(outer.task().step_in_progress);
        {
            let mut inner = outer.task().begin_step();
            assert!(inner.task().step_in_progress);
        }
        // 设计 §5.5 明确 StepGuard::drop 直接置 false；内层退出即清除标记，
        // 这里记录该既定期望，最终出口必须复位。
        assert!(!outer.task().step_in_progress, "④a 内层守卫 drop 后标记复位");
    }
    assert!(!task.step_in_progress, "④b 所有守卫退出后标记必须为 false");
}

#[test]
fn qa_A6_apply是唯一改状态入口且每次改变都留痕() {
    let production = include_str!("../src/task.rs").split("#[cfg(test)]").next().unwrap();
    assert_eq!(
        production.matches("self.state = ").count(),
        1,
        "生产代码只允许 apply 中一处 self.state 赋值"
    );
    let apply_body = production
        .split("pub fn apply(")
        .nth(1)
        .expect("apply 缺失")
        .split("\n    }")
        .next()
        .unwrap();
    assert!(apply_body.contains("self.state = to;"), "唯一赋值点必须在 apply 中");
    let other_sources = [
        ("state.rs", include_str!("../src/state.rs")),
        ("action.rs", include_str!("../src/action.rs")),
        ("step.rs", include_str!("../src/step.rs")),
        ("level.rs", include_str!("../src/level.rs")),
        ("timeline.rs", include_str!("../src/timeline.rs")),
        ("budget.rs", include_str!("../src/budget.rs")),
        ("id.rs", include_str!("../src/id.rs")),
    ];
    for (file, text) in other_sources {
        assert!(!text.contains(".state = "), "{file} 不应直接改 task.state");
    }

    // 行为侧：12 次成功 apply（含 2 次自环），事件数严格等于状态改变次数。
    let mut task = qa_task();
    let chain = [
        (Trigger::Submit, TaskState::Queued),
        (Trigger::Schedule, TaskState::Running),
        (Trigger::StepDone, TaskState::Running),
        (Trigger::StepDone, TaskState::Running),
        (Trigger::NeedInput, TaskState::WaitingForInput),
        (Trigger::InputGiven, TaskState::Running),
        (Trigger::Pause, TaskState::Paused),
        (Trigger::Resume, TaskState::Queued),
        (Trigger::Schedule, TaskState::Running),
        (Trigger::NeedApproval, TaskState::WaitingApproval),
        (Trigger::ApprovalGranted, TaskState::Running),
        (Trigger::Succeed, TaskState::Succeeded),
    ];
    for (index, (trigger, target)) in chain.iter().enumerate() {
        let from = task.state;
        assert_eq!(task.apply(trigger), Ok(*target));
        let changes: Vec<_> = task
            .timeline
            .events()
            .iter()
            .filter(|e| e.kind == TimelineKind::StateChange)
            .collect();
        assert_eq!(changes.len(), index + 1, "第 {} 次状态改变恰好一条 StateChange", index + 1);
        let last = changes.last().unwrap();
        assert_eq!(last.data.get("from"), Some(&Value::String(format!("{from:?}"))));
        assert_eq!(last.data.get("to"), Some(&Value::String(format!("{target:?}"))));
        assert_eq!(last.data.get("trigger"), Some(&Value::String(format!("{trigger:?}"))));
    }
    assert_eq!(task.timeline.len(), chain.len());
    let before = task.timeline.len();
    assert!(matches!(task.apply(&Trigger::Submit), Err(TaskError::InvalidTransition(_))));
    assert_eq!(task.timeline.len(), before, "失败的 apply 不得写事件");
}

#[test]
fn qa_A6_switch_mode步中被拒且错误可与InvalidTransition区分() {
    let mut task = qa_task();
    {
        let mut guard = task.begin_step();
        let err = guard.task().switch_mode(Mode::Headless, PrincipalId::HUMAN).unwrap_err();
        assert!(matches!(err, TaskError::NotAtStepBoundary), "实际：{err:?}");
        assert!(!matches!(err, TaskError::InvalidTransition(_)));
    }
    assert!(!task.step_in_progress);
    let err = task.apply(&Trigger::Schedule).unwrap_err();
    assert!(matches!(err, TaskError::InvalidTransition(_)), "实际：{err:?}");
    assert!(!matches!(err, TaskError::NotAtStepBoundary));

    let state_before = task.state;
    let events_before = task.timeline.len();
    let by = PrincipalId::new(42);
    assert_eq!(task.switch_mode(Mode::Semantic, by), Ok(Mode::Semantic));
    assert_eq!(task.state, state_before, "切模式不改状态");
    assert_eq!(task.timeline.len(), events_before + 1, "恰好写一条事件");
    let last = task.timeline.events().last().unwrap();
    assert_eq!(last.kind, TimelineKind::ModeChanged);
    assert_eq!(last.data.get("from"), Some(&Value::String("GUI".to_string())));
    assert_eq!(last.data.get("to"), Some(&Value::String("Semantic".to_string())));
    assert_eq!(last.data.get("by"), Some(&Value::Int(by.get() as i64)), "by 必须是操作人主体");
}

#[test]
fn qa_A6_attach_document达上限报错且列表长度不变() {
    let mut spec = TaskSpec::default();
    spec.budget.max_documents = 2;
    let mut task = Task::from_spec(TaskId(1), spec);
    for i in 0..2 {
        task.attach_document(DocumentEntry { doc_id: DocId(i + 1), url: format!("u{i}") }).unwrap();
    }
    assert_eq!(task.documents.len(), 2);
    let before = task.documents.clone();
    let err = task
        .attach_document(DocumentEntry { doc_id: DocId(99), url: "overflow".to_string() })
        .unwrap_err();
    assert_eq!(err, TaskError::DocumentLimitExceeded { limit: 2 });
    assert_eq!(task.documents.len(), before.len(), "失败后长度不得变化");
    assert_eq!(task.documents, before, "失败后内容也不得变化");

    let mut zero_spec = TaskSpec::default();
    zero_spec.budget.max_documents = 0;
    let mut zero = Task::from_spec(TaskId(2), zero_spec);
    assert_eq!(
        zero.attach_document(DocumentEntry { doc_id: DocId(1), url: "x".into() }).unwrap_err(),
        TaskError::DocumentLimitExceeded { limit: 0 }
    );
    assert!(zero.documents.is_empty());
}

#[test]
fn qa_A6_GoalNatural落到Rejected且原因明确() {
    let spec = TaskSpec { goal: Goal::Natural, ..TaskSpec::default() };
    let task = Task::from_spec(TaskId(9), spec);
    assert_eq!(task.state, TaskState::Rejected, "不能停在 Created");
    assert_eq!(task.rejection_reason(), Some(&FailReason::GoalUnsupported));
    assert_eq!(task.timeline.len(), 1, "拒绝必须留痕");
    let event = &task.timeline.events()[0];
    assert_eq!(event.kind, TimelineKind::StateChange);
    assert_eq!(event.data.get("from"), Some(&Value::String("Created".to_string())));
    assert_eq!(event.data.get("to"), Some(&Value::String("Rejected".to_string())));
    assert_eq!(
        event.data.get("trigger"),
        Some(&Value::String("Reject(GoalUnsupported)".to_string()))
    );

    for goal in [Goal::Driven, Goal::Script] {
        let ok = Task::from_spec(TaskId(10), TaskSpec { goal, ..TaskSpec::default() });
        assert_eq!(ok.state, TaskState::Created);
        assert_eq!(ok.rejection_reason(), None);
    }
}

#[test]
fn qa_A6_时间线只有骨架没有A8越界能力() {
    let policy = TimelinePolicy { max_artifact_bytes: 7, drop_payload_when_exceeded: false };
    let mut timeline = Timeline::new(policy);
    assert!(timeline.is_empty());
    assert_eq!(timeline.policy(), policy);
    let mut data = Value::object();
    data.insert("甲", Value::Int(1));
    assert_eq!(timeline.push(TimelineKind::StateChange, data.clone(), 42, None), 0);
    assert_eq!(timeline.push(TimelineKind::Scheduled, Value::Null, 43, Some(7)), 1);
    assert_eq!(timeline.len(), 2);
    assert!(!timeline.is_empty());
    assert_eq!(timeline.events()[0].seq, 0);
    assert_eq!(timeline.events()[0].t_mono_ns, 42);
    assert_eq!(timeline.events()[0].wall_ms, None);
    assert_eq!(timeline.events()[0].data, data);
    assert_eq!(timeline.events()[1].seq, 1);
    assert_eq!(timeline.events()[1].wall_ms, Some(7));
    assert_eq!(timeline.artifact_bytes(), 0, "A6 阶段不应累积产物字节");

    // ——— A6 / A8 能力边界护栏（**与文件布局无关**）———
    //
    // 为什么**不再**用源码子串匹配（QA-3 终验指出旧写法过强，这里记录原因以免改回去）：
    // 旧写法扫 `pub fn export` / `std::fs` 的**源码文本**，断言的其实是
    // 「实现写在哪个文件」，而不是「能力边界」——这两件事不是一回事：
    //   ① Rust 的 inherent impl 可以跨文件（`impl Timeline` 写在 `export.rs` 完全合法，
    //      公开调用路径 `timeline.export()` 不变），A8 一落地就会撞上「某文件里不许出现
    //      export」这种断言；
    //   ② 子串匹配还会对同名私有函数误报；
    //   ③ 结果是**让实现去迁就测试**（A8 把 `export` 挪到 `export.rs` 就是这么发生的），
    //      方向反了——测试应当守能力，不该守文件布局。
    //
    // 现在换成三句**能力口径**的断言，任何文件布局都成立：
    //   ① 编译期 API 形状快照：A6 已验收的 6 个公共方法签名钉死（零回退）。
    //      这些签名里**没有任何**接受路径 / 文件句柄 / `impl Write` 的参数
    //      → `Timeline` 在能力面上没有落盘入口。
    //   ② 落盘能力只由导出层显式提供：`TaskExport::write_to(&Path) -> Result<(), ExportError>`；
    //      `Timeline::export()` 的产物是**内存里的** `Value`，不是文件句柄。
    //   ③ 行为口径：在全新空目录里跑完 `Timeline` 的完整生命周期（含导出），
    //      目录里**不出现任何文件** → 落盘只能经 ② 显式发起。
    type PushFn = fn(&mut Timeline, TimelineKind, Value, u64, Option<u64>) -> u64;
    type EventsFn = fn(&Timeline) -> &[TimelineEvent];
    type LenFn = fn(&Timeline) -> usize;
    type IsEmptyFn = fn(&Timeline) -> bool;
    type PolicyFn = fn(&Timeline) -> TimelinePolicy;
    type ArtifactBytesFn = fn(&Timeline) -> u64;
    let _: PushFn = Timeline::push;
    let _: EventsFn = Timeline::events;
    let _: LenFn = Timeline::len;
    let _: IsEmptyFn = Timeline::is_empty;
    let _: PolicyFn = Timeline::policy;
    let _: ArtifactBytesFn = Timeline::artifact_bytes;
    // ② 导出层：唯一的落盘入口 + 内存态导出。
    type WriteToFn = fn(&TaskExport, &std::path::Path) -> Result<(), ExportError>;
    type ExportFn = fn(&Timeline) -> Value;
    let _: WriteToFn = TaskExport::write_to;
    let _: ExportFn = Timeline::export;

    // ③ 行为口径：Timeline 的完整生命周期不得自行落盘。
    let sandbox = std::env::temp_dir()
        .join(format!("zl-task-qa-a6-{}-{:?}", std::process::id(), std::thread::current().id()));
    let _ = std::fs::remove_dir_all(&sandbox);
    std::fs::create_dir_all(&sandbox).expect("建沙箱目录");
    {
        let mut live = Timeline::new(policy);
        let mut payload = Value::object();
        payload.insert("甲", Value::Int(1));
        live.push(TimelineKind::StateChange, payload, 1, None);
        live.push(TimelineKind::Scheduled, Value::Null, 2, Some(3));
        let exported = live.export();
        assert!(matches!(exported, Value::Array(_)), "导出结果应是内存里的 JSON 数组");
    }
    let produced = std::fs::read_dir(&sandbox).expect("读沙箱目录").count();
    assert_eq!(produced, 0, "Timeline 的生命周期不得自行落盘");
    let _ = std::fs::remove_dir_all(&sandbox);
}

#[test]
fn qa_A6_TimelineKind只有11变体无升级变体_C16() {
    let kinds = [
        TimelineKind::StateChange,
        TimelineKind::Scheduled,
        TimelineKind::StepStarted,
        TimelineKind::StepFinished,
        TimelineKind::Artifact,
        TimelineKind::ModeChanged,
        TimelineKind::ApprovalRequested,
        TimelineKind::ApprovalDecided,
        TimelineKind::QuotaChecked,
        TimelineKind::Finished,
        TimelineKind::NetEvent,
    ];
    let discriminants = [1u16, 2, 3, 4, 5, 6, 7, 8, 11, 12, 13];
    assert_eq!(kinds.len(), 11, "C-16：M5 只有 11 个事件类型");
    for (kind, number) in kinds.iter().zip(discriminants.iter()) {
        assert_eq!(*kind as u16, *number, "显式编号只增不复用");
    }
    let dump = format!("{kinds:?}");
    assert!(!dump.contains("Elevated") && !dump.contains("Demoted"));
    // 源码结构证明：枚举体内恰好 11 个变体，且 9/10 是注释中的保留空号。
    let src = include_str!("../src/timeline.rs");
    let body = src
        .split("pub enum TimelineKind {")
        .nth(1)
        .unwrap()
        .split("\n}")
        .next()
        .unwrap();
    let variants: Vec<&str> = body
        .lines()
        .map(str::trim)
        .filter(|line| {
            !line.is_empty() && !line.starts_with("//") && !line.starts_with("///")
        })
        .collect();
    assert_eq!(variants.len(), 11, "实际变体数必须为 11");
    assert!(body.contains("9 / 10"), "9/10 保留空号须有说明");
    let variant_dump = variants.join("|");
    assert!(
        !variant_dump.contains("Elevated") && !variant_dump.contains("Demoted"),
        "变体声明中不得出现升级类：{variant_dump}"
    );
}

// ==================== A7：步与动作 ====================

fn qa_全部动作() -> Vec<(Action, ActionClass, Option<ElevationReason>)> {
    vec![
        (Action::Navigate { url: "https://example.com/".into() }, ActionClass::None, None),
        (Action::Click { x: 1.0, y: 2.0 }, ActionClass::NeedsLayout, Some(ElevationReason::RL1b { action: "click".into() })),
        (Action::Type { text: "你好".into() }, ActionClass::None, None),
        (Action::Scroll { dx: 0.0, dy: 10.0 }, ActionClass::ScrollOnly, Some(ElevationReason::RL1e)),
        (Action::Extract { template: "t1".into() }, ActionClass::None, None),
        (Action::Wait { ms: 25 }, ActionClass::None, None),
        (Action::Look, ActionClass::NeedsPaint, Some(ElevationReason::RL2a { api: "look".into() })),
        (Action::Screenshot, ActionClass::NeedsPaint, Some(ElevationReason::RL2a { api: "screenshot".into() })),
        (Action::CallApi { name: "api".into(), args: "{}".into() }, ActionClass::None, None),
        (Action::Hover { x: 3.0, y: 4.0 }, ActionClass::NeedsLayout, Some(ElevationReason::RL1b { action: "hover".into() })),
        (Action::Drag { dx: -5.0, dy: 6.5 }, ActionClass::NeedsLayout, Some(ElevationReason::RL1b { action: "drag".into() })),
        (Action::Wheel { dx: 0.0, dy: -120.0 }, ActionClass::NeedsLayout, Some(ElevationReason::RL1b { action: "wheel".into() })),
    ]
}

#[test]
fn qa_A7_全部12动作分类正确且纯函数() {
    let cases = qa_全部动作();
    assert_eq!(cases.len(), 12, "包含 D-02 追加的 Hover/Drag/Wheel 共 12 变体");
    for (action, class, reason) in cases.iter() {
        assert_eq!(classify(action), (*class, reason.clone()), "动作 {action:?}");
        let again = classify(action);
        assert_eq!(again, (*class, reason.clone()), "同一 Action 两次分类必须完全相同");
    }
}

#[test]
fn qa_A7_新增指针动作逐个覆盖RL1b() {
    let pointer = [
        (Action::Hover { x: -1.0, y: 0.0 }, "hover"),
        (Action::Drag { dx: 0.0, dy: 0.0 }, "drag"),
        (Action::Wheel { dx: 12.0, dy: -3.0 }, "wheel"),
        (Action::Click { x: f32::MAX, y: f32::MIN }, "click"),
    ];
    for (action, name) in pointer.iter() {
        assert_eq!(
            classify(action),
            (ActionClass::NeedsLayout, Some(ElevationReason::RL1b { action: name.to_string() }))
        );
    }
    assert_eq!(
        classify(&Action::Scroll { dx: 0.0, dy: 0.0 }),
        (ActionClass::ScrollOnly, Some(ElevationReason::RL1e))
    );
}

#[test]
fn qa_A7_提取模板几何字段与ElevationReason八变体形状() {
    let field = TemplateField {
        name: "title".into(),
        selector: Some("h1".into()),
        requires_geometry: true,
    };
    let template = ExtractTemplate {
        schema: "s1".into(),
        requires_geometry: true,
        fields: vec![field.clone()],
    };
    assert!(template.requires_geometry);
    assert!(template.fields[0].requires_geometry);
    assert_eq!(template.fields[0], field);

    let reasons = [
        ElevationReason::RL1a { api: "rect_of".into() },
        ElevationReason::RL1b { action: "click".into() },
        ElevationReason::RL1c { field: "rect".into() },
        ElevationReason::RL1d,
        ElevationReason::RL1e,
        ElevationReason::RL2a { api: "screenshot".into() },
        ElevationReason::RL2b { selector: ".a".into(), medium: "screen".into() },
        ElevationReason::RL2c,
    ];
    assert_eq!(reasons.len(), 8, "RL1a~e + RL2a~c 共 8 变体");
    assert_eq!(format!("{:?}", reasons[0]), "RL1a { api: \"rect_of\" }");
    assert_eq!(format!("{:?}", reasons[6]), "RL2b { selector: \".a\", medium: \"screen\" }");
}

#[test]
fn qa_A7_Step与StepEvent骨架形状完备() {
    let template = ExtractTemplate {
        schema: "s".into(),
        requires_geometry: false,
        fields: Vec::new(),
    };
    let step = Step {
        seq: 7,
        actions: vec![Action::Wait { ms: 1 }, Action::Look],
        template: Some(template),
    };
    assert_eq!(step.seq, 7);
    assert_eq!(step.actions.len(), 2);
    assert!(step.template.is_some());

    let events = [
        StepEvent::LayoutDependency { api: "hit".into(), doc: DocId(1), node: 2 },
        StepEvent::NetRequest { url: "u".into(), bytes: 3 },
        StepEvent::DomMutation { doc: DocId(2), revision: 4 },
        StepEvent::Timer { at_ms: 5 },
        StepEvent::ModelCall { purpose: "p".into(), input_chars: 6, output_chars: 7 },
    ];
    assert_eq!(events.len(), 5);
}
