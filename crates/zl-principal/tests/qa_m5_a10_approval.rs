//! A10 / E09 验收：无审批不执行、拒绝后不可执行、批准只执行一次、记录含审批人与时间戳、纯函数核验。

use zl_principal::{
    verify_approval, ApprovalId, ApprovalKind, ApprovalLog, ApprovalOutcome, ApprovalRequest,
    Denied, PrincipalId, TaskRef,
};

fn request(action: &str) -> ApprovalRequest {
    ApprovalRequest {
        id: ApprovalId(0),
        task: TaskRef("T-7".to_string()),
        kind: ApprovalKind::Purchase,
        action: action.to_string(),
        requested_by: PrincipalId::new(1),
    }
}

#[test]
fn 无审批记录执行被拒且记录为空() {
    let log = ApprovalLog::default();
    let task = TaskRef("T-7".to_string());
    let result = verify_approval(&log, &task, "下单", &[]);
    assert_eq!(result.err(), Some(Denied::NoApproval), "无记录 → Denied，动作不应发生");
    assert!(log.records().is_empty(), "未审批不产生记录");
}

#[test]
fn 人拒绝后同一动作再也不能执行() {
    let mut log = ApprovalLog::default();
    let id = log.request(request("下单"));
    let human = PrincipalId::HUMAN;
    log.decide(id, ApprovalOutcome::Rejected, human, 1_700_000_000_000)
        .expect("首次裁决成功");
    let task = TaskRef("T-7".to_string());
    assert_eq!(verify_approval(&log, &task, "下单", &[]).err(), Some(Denied::Rejected));
    // 再请求一次同一动作，仍被拒（拒绝优先）。
    let id2 = log.request(request("下单"));
    log.decide(id2, ApprovalOutcome::Rejected, human, 1_700_000_001_000)
        .expect("第二次裁决成功");
    assert_eq!(verify_approval(&log, &task, "下单", &[]).err(), Some(Denied::Rejected));
}

#[test]
fn 审批记录含审批人主体ID与时间戳() {
    let mut log = ApprovalLog::default();
    let id = log.request(request("下单"));
    let approver = PrincipalId::new(42);
    let at_ms = 1_700_000_012_345;
    log.decide(id, ApprovalOutcome::Approved, approver, at_ms)
        .expect("裁决成功");
    let record = log.record(id).expect("记录存在");
    assert_eq!(record.decided_by, approver, "必须含审批人主体 ID");
    assert_eq!(record.decided_at_ms, at_ms, "必须含时间戳");
    assert_eq!(record.outcome, ApprovalOutcome::Approved);
}

#[test]
fn 批准后动作只执行一次() {
    let mut log = ApprovalLog::default();
    let id = log.request(request("下单"));
    log.decide(id, ApprovalOutcome::Approved, PrincipalId::HUMAN, 1_700_000_000_000)
        .expect("裁决成功");
    let task = TaskRef("T-7".to_string());

    // 第一次：executed 为空 → 允许执行。
    assert!(verify_approval(&log, &task, "下单", &[]).is_ok());
    // 执行后记入 executed；第二次 → AlreadyExecuted。
    let executed = vec!["下单".to_string()];
    assert_eq!(
        verify_approval(&log, &task, "下单", &executed).err(),
        Some(Denied::AlreadyExecuted)
    );
}

#[test]
fn verify_approval是纯函数() {
    let mut log = ApprovalLog::default();
    let id = log.request(request("下单"));
    log.decide(id, ApprovalOutcome::Approved, PrincipalId::HUMAN, 1_700_000_000_000)
        .expect("裁决成功");
    let task = TaskRef("T-7".to_string());
    let a = verify_approval(&log, &task, "下单", &[]).map(|record| record.decided_at_ms);
    let b = verify_approval(&log, &task, "下单", &[]).map(|record| record.decided_at_ms);
    assert_eq!(a, b, "同一日志两次调用结论必须相同");
    assert_eq!(a, Ok(1_700_000_000_000));
}

#[test]
fn 重复裁决同一ID被拒() {
    let mut log = ApprovalLog::default();
    let id = log.request(request("下单"));
    assert!(log.decide(id, ApprovalOutcome::Approved, PrincipalId::HUMAN, 1).is_ok());
    assert!(log.decide(id, ApprovalOutcome::Rejected, PrincipalId::HUMAN, 2).is_err());
}

#[test]
fn 审批ID从1单调分配() {
    let mut log = ApprovalLog::default();
    assert_eq!(log.request(request("a")), ApprovalId(1));
    assert_eq!(log.request(request("b")), ApprovalId(2));
}
