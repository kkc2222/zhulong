//! E03 验收：状态图 18 条边逐边断言目标状态、反例、终态封闭性与纯函数性。
//!
//! 注：设计 §5.3 的 `Trigger` 共 **14** 个变体（含 C-15 新增的 `Reject`），
//! 而 §6.1 A-6 仍写「13 个 Trigger」。这里按类型定义取全集 14 个，
//! 终态测试因此是 4 × 14 = 56 组（是 52 组的严格超集，不放宽任何判据）。

use zl_task::{transition, FailReason, InvalidTransition, TaskState, Trigger};

fn fail() -> FailReason {
    FailReason::Internal("测试失败".to_string())
}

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
        Trigger::Fail(fail()),
        Trigger::Reject(FailReason::GoalUnsupported),
    ]
}

fn assert_edge(from: TaskState, trigger: Trigger, to: TaskState) {
    assert_eq!(transition(from, &trigger), Ok(to), "边 {from:?} → {to:?} 经 {trigger:?}");
}

// ---------------- 18 条合法边，逐边一个用例 ----------------

#[test]
fn 已创建经提交到排队中() {
    assert_edge(TaskState::Created, Trigger::Submit, TaskState::Queued);
}

#[test]
fn 已创建经校验被拒到已拒绝() {
    assert_edge(TaskState::Created, Trigger::Reject(FailReason::GoalUnsupported), TaskState::Rejected);
}

#[test]
fn 排队中经调度到运行中() {
    assert_edge(TaskState::Queued, Trigger::Schedule, TaskState::Running);
}

#[test]
fn 运行中经步进仍在运行中() {
    assert_edge(TaskState::Running, Trigger::StepDone, TaskState::Running);
}

#[test]
fn 运行中经需要输入到等待输入() {
    assert_edge(TaskState::Running, Trigger::NeedInput, TaskState::WaitingForInput);
}

#[test]
fn 运行中经需要审批到待审批() {
    assert_edge(TaskState::Running, Trigger::NeedApproval, TaskState::WaitingApproval);
}

#[test]
fn 运行中经暂停到已暂停() {
    assert_edge(TaskState::Running, Trigger::Pause, TaskState::Paused);
}

#[test]
fn 等待输入经输入完成到运行中() {
    assert_edge(TaskState::WaitingForInput, Trigger::InputGiven, TaskState::Running);
}

#[test]
fn 待审批经审批通过到运行中() {
    assert_edge(TaskState::WaitingApproval, Trigger::ApprovalGranted, TaskState::Running);
}

#[test]
fn 待审批经审批拒绝到已失败() {
    assert_edge(TaskState::WaitingApproval, Trigger::ApprovalRejected, TaskState::Failed);
}

#[test]
fn 已暂停经恢复到排队中() {
    assert_edge(TaskState::Paused, Trigger::Resume, TaskState::Queued);
}

#[test]
fn 运行中经目标达成到已完成() {
    assert_edge(TaskState::Running, Trigger::Succeed, TaskState::Succeeded);
}

#[test]
fn 运行中经失败到已失败() {
    assert_edge(TaskState::Running, Trigger::Fail(fail()), TaskState::Failed);
}

#[test]
fn 排队中经取消到已取消() {
    assert_edge(TaskState::Queued, Trigger::Cancel, TaskState::Cancelled);
}

#[test]
fn 运行中经取消到已取消() {
    assert_edge(TaskState::Running, Trigger::Cancel, TaskState::Cancelled);
}

#[test]
fn 已暂停经取消到已取消() {
    assert_edge(TaskState::Paused, Trigger::Cancel, TaskState::Cancelled);
}

#[test]
fn 等待输入经取消到已取消() {
    assert_edge(TaskState::WaitingForInput, Trigger::Cancel, TaskState::Cancelled);
}

#[test]
fn 待审批经取消到已取消() {
    assert_edge(TaskState::WaitingApproval, Trigger::Cancel, TaskState::Cancelled);
}

// ---------------- 反例（≥ 8 个）----------------

#[test]
fn 至少十二个非法边返回带现场的错误() {
    let cases = [
        (TaskState::Created, Trigger::Schedule),
        (TaskState::Created, Trigger::Succeed),
        (TaskState::Created, Trigger::Cancel),
        (TaskState::Created, Trigger::Resume),
        (TaskState::Queued, Trigger::Submit),
        (TaskState::Queued, Trigger::Succeed),
        (TaskState::Running, Trigger::Submit),
        (TaskState::Running, Trigger::Resume),
        (TaskState::Running, Trigger::Reject(FailReason::GoalUnsupported)),
        (TaskState::WaitingForInput, Trigger::Pause),
        (TaskState::WaitingApproval, Trigger::Submit),
        (TaskState::Paused, Trigger::Succeed),
    ];
    assert!(cases.len() >= 8, "反例数量不足");
    for (from, trigger) in cases {
        assert_eq!(
            transition(from, &trigger),
            Err(InvalidTransition { from, trigger: trigger.clone() }),
            "非法边 {from:?} × {trigger:?} 必须被拒"
        );
    }
}

// ---------------- 终态封闭性 ----------------

#[test]
fn 四个终态对全部触发器都封闭() {
    for terminal in [
        TaskState::Succeeded,
        TaskState::Failed,
        TaskState::Rejected,
        TaskState::Cancelled,
    ] {
        assert!(terminal.is_terminal(), "{terminal:?} 应当是终态");
        for trigger in all_triggers() {
            assert_eq!(
                transition(terminal, &trigger),
                Err(InvalidTransition { from: terminal, trigger: trigger.clone() }),
                "终态 {terminal:?} 不得经 {trigger:?} 迁移"
            );
        }
    }
}

#[test]
fn 只有四个终态() {
    for state in [
        TaskState::Created,
        TaskState::Queued,
        TaskState::Running,
        TaskState::WaitingForInput,
        TaskState::WaitingApproval,
        TaskState::Paused,
    ] {
        assert!(!state.is_terminal(), "{state:?} 不是终态");
    }
}

// ---------------- 纯函数性 ----------------

#[test]
fn 同一输入连续两次结果相同() {
    for from in [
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
    ] {
        for trigger in all_triggers() {
            assert_eq!(transition(from, &trigger), transition(from, &trigger));
        }
    }
}

#[test]
fn 中文状态词覆盖全部状态() {
    let labels: Vec<&str> = [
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
    .iter()
    .map(|state| state.label())
    .collect();
    assert!(labels.iter().all(|label| !label.is_empty()));
    assert_eq!(labels[2], "运行中");
    assert_eq!(labels[4], "待审批");
}
