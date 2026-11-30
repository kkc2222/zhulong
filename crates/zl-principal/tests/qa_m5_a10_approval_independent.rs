//! A10 / E09 **独立**验收：审批流（无审批不执行 / 拒绝后不可执行 / 记录含审批人与
//! 时间戳 / 批准只执行一次 / `verify_approval` 是纯函数）。
//!
//! # 独立性声明
//!
//! 本文件与工程师交付的 `crates/zl-principal/tests/qa_m5_a10_approval.rs` 无共享
//! 代码：向量、断言口径、对抗用例全部独立构造。
//!
//! 依据：M5 PRD 验收标准 **A-12**（E09）与设计文档 §5.2 `ApprovalLog` /
//! `verify_approval` 的签名。
//!
//! # 一条必须说清的 API 事实
//!
//! `verify_approval(log, task, action, executed)` 的签名里**没有**「审批人主体」
//! 参数，也**没有**策略/授权参数，因此「审批人主体无权时不得放行」这条**在当前
//! API 形状下无法由 `verify_approval` 表达**。见本文件末尾的
//! `已知缺口_审批人主体无权时verify_approval无法拦下` —— 该测试钉住当前行为并
//! 记录缺口，供架构/内核批次裁决。

use zl_principal::{
    verify_approval, ApprovalId, ApprovalKind, ApprovalLog, ApprovalOutcome, ApprovalRecord,
    ApprovalRequest, Denied, PrincipalId, TaskRef,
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

fn request_for(task: &str, action: &str) -> ApprovalRequest {
    ApprovalRequest {
        task: TaskRef(task.to_string()),
        ..request(action)
    }
}

// ===== A-12 ①：无审批记录执行 → Denied 且动作未发生 =====

#[test]
fn A12_1_无审批记录执行被拒() {
    let log = ApprovalLog::default();
    let task = TaskRef("T-7".to_string());
    let result = verify_approval(&log, &task, "下单", &[]);
    assert_eq!(result.err(), Some(Denied::NoApproval), "无审批记录必须被拒");
}

#[test]
fn A12_1_无审批记录时日志不含任何裁决记录且核验不改日志() {
    let mut log = ApprovalLog::default();
    // 只「登记」请求（尚未裁决）——登记**不产生**裁决记录。
    let id = log.request(request("下单"));
    assert!(log.records().is_empty(), "仅登记请求不得产生裁决记录");
    assert!(log.record(id).is_none(), "尚未裁决的请求取不到记录");

    let task = TaskRef("T-7".to_string());
    let before = log.records().to_vec();
    assert_eq!(
        verify_approval(&log, &task, "下单", &[]).err(),
        Some(Denied::NoApproval),
        "只有登记、没有裁决 → 仍然不得执行"
    );
    assert_eq!(log.records(), before, "核验必须是纯函数，不得改动日志");
}

#[test]
fn A12_1_已登记未裁决的请求不得放行() {
    let mut log = ApprovalLog::default();
    let _id = log.request(request("下单"));
    let task = TaskRef("T-7".to_string());
    assert_eq!(
        verify_approval(&log, &task, "下单", &[]).err(),
        Some(Denied::NoApproval)
    );
}

// ===== A-12 ②：拒绝后同一动作再也不能执行 =====

#[test]
fn A12_2_拒绝后同一动作再也不能执行() {
    let mut log = ApprovalLog::default();
    let id = log.request(request("下单"));
    log.decide(id, ApprovalOutcome::Rejected, PrincipalId::HUMAN, 1_700_000_000_000)
        .expect("首次裁决应当成功");
    let task = TaskRef("T-7".to_string());
    assert_eq!(
        verify_approval(&log, &task, "下单", &[]).err(),
        Some(Denied::Rejected),
        "被拒绝的动作不得再执行"
    );
}

#[test]
fn A12_2_拒绝优先于后来追加的批准记录() {
    let mut log = ApprovalLog::default();
    let first = log.request(request("下单"));
    log.decide(first, ApprovalOutcome::Rejected, PrincipalId::HUMAN, 1_700_000_000_000)
        .expect("首次裁决应当成功");

    // 再登记一次并**批准**同一动作。
    let second = log.request(request("下单"));
    log.decide(second, ApprovalOutcome::Approved, PrincipalId::HUMAN, 1_700_000_001_000)
        .expect("第二次裁决应当成功");
    assert_eq!(log.records().len(), 2, "两条裁决记录都在");

    let task = TaskRef("T-7".to_string());
    assert_eq!(
        verify_approval(&log, &task, "下单", &[]).err(),
        Some(Denied::Rejected),
        "拒绝优先：一旦被拒，同一动作再也不能执行"
    );
}

#[test]
fn A12_2_拒绝一个动作不影响同任务的其他动作() {
    let mut log = ApprovalLog::default();
    let id = log.request(request("下单"));
    log.decide(id, ApprovalOutcome::Rejected, PrincipalId::HUMAN, 1_700_000_000_000)
        .expect("裁决应当成功");

    let task = TaskRef("T-7".to_string());
    assert_eq!(
        verify_approval(&log, &task, "支付", &[]).err(),
        Some(Denied::NoApproval),
        "「下单」被拒不应牵连「支付」（但「支付」也没有审批，仍不得执行）"
    );
}

#[test]
fn A12_2_拒绝一个任务不影响其他任务() {
    let mut log = ApprovalLog::default();
    let id = log.request(request_for("T-7", "下单"));
    log.decide(id, ApprovalOutcome::Rejected, PrincipalId::HUMAN, 1_700_000_000_000)
        .expect("裁决应当成功");

    assert_eq!(
        verify_approval(&log, &TaskRef("T-8".to_string()), "下单", &[]).err(),
        Some(Denied::NoApproval),
        "另一个任务没有自己的审批记录 → 不得执行"
    );
}

// ===== A-12 ③：审批记录含审批人主体 ID 与时间戳 =====

#[test]
fn A12_3_审批记录含审批人主体ID与时间戳() {
    let mut log = ApprovalLog::default();
    let id = log.request(request("下单"));
    let approver = PrincipalId::new(42);
    let at_ms = 1_700_000_012_345;
    log.decide(id, ApprovalOutcome::Approved, approver, at_ms)
        .expect("裁决应当成功");

    let record: &ApprovalRecord = log.record(id).expect("记录必须存在");
    assert_eq!(record.decided_by, approver, "必须含审批人主体 ID");
    assert_eq!(record.decided_at_ms, at_ms, "必须含时间戳");
    assert_eq!(record.outcome, ApprovalOutcome::Approved);
    assert_eq!(record.request.id, id, "记录里的请求 ID 必须与登记 ID 一致");
    assert_eq!(record.request.kind, ApprovalKind::Purchase);
    assert_eq!(record.request.action, "下单");
    assert_eq!(record.request.requested_by, PrincipalId::new(1));
    assert_eq!(record.request.task, TaskRef("T-7".to_string()));
}

#[test]
fn A12_3_不同审批人不同时间戳各自独立记录() {
    let mut log = ApprovalLog::default();
    let first = log.request(request("下单"));
    let second = log.request(request("支付"));
    log.decide(first, ApprovalOutcome::Approved, PrincipalId::new(7), 1_000)
        .expect("裁决应当成功");
    log.decide(second, ApprovalOutcome::Approved, PrincipalId::new(9), 2_000)
        .expect("裁决应当成功");

    assert_eq!(log.record(first).expect("记录").decided_by, PrincipalId::new(7));
    assert_eq!(log.record(first).expect("记录").decided_at_ms, 1_000);
    assert_eq!(log.record(second).expect("记录").decided_by, PrincipalId::new(9));
    assert_eq!(log.record(second).expect("记录").decided_at_ms, 2_000);
}

// ===== A-12 ④：批准后动作只执行一次 =====

#[test]
fn A12_4_批准后动作只执行一次() {
    let mut log = ApprovalLog::default();
    let id = log.request(request("下单"));
    log.decide(id, ApprovalOutcome::Approved, PrincipalId::HUMAN, 1_700_000_000_000)
        .expect("裁决应当成功");
    let task = TaskRef("T-7".to_string());

    // 第一次：还没执行过 → 放行。
    assert!(verify_approval(&log, &task, "下单", &[]).is_ok(), "批准后第一次应当放行");
    // 执行后记入「已执行动作摘要」→ 第二次必须被拒。
    let executed = vec!["下单".to_string()];
    assert_eq!(
        verify_approval(&log, &task, "下单", &executed).err(),
        Some(Denied::AlreadyExecuted),
        "批准只生效一次"
    );
}

#[test]
fn A12_4_已执行清单不影响其他动作() {
    let mut log = ApprovalLog::default();
    let id = log.request(request("下单"));
    log.decide(id, ApprovalOutcome::Approved, PrincipalId::HUMAN, 1_700_000_000_000)
        .expect("裁决应当成功");
    let task = TaskRef("T-7".to_string());
    let executed = vec!["下单".to_string()];
    assert!(
        verify_approval(&log, &task, "支付", &executed).is_err(),
        "「支付」既没有审批也不该被执行过"
    );
}

// ===== A-12 ⑤：`verify_approval` 是纯函数 =====

#[test]
fn A12_5_verify_approval是纯函数两次调用结论相同() {
    let mut log = ApprovalLog::default();
    let id = log.request(request("下单"));
    log.decide(id, ApprovalOutcome::Approved, PrincipalId::HUMAN, 1_700_000_000_000)
        .expect("裁决应当成功");
    let task = TaskRef("T-7".to_string());

    let first = verify_approval(&log, &task, "下单", &[]).map(|record| (record.decided_by, record.decided_at_ms));
    let second = verify_approval(&log, &task, "下单", &[]).map(|record| (record.decided_by, record.decided_at_ms));
    let third = verify_approval(&log, &task, "下单", &[]).map(|record| (record.decided_by, record.decided_at_ms));
    assert_eq!(first, second, "两次调用结论必须相同");
    assert_eq!(second, third, "三次调用结论必须相同");
    assert_eq!(
        first,
        Ok((PrincipalId::HUMAN, 1_700_000_000_000)),
        "结论内容必须是那条审批记录"
    );
}

#[test]
fn A12_5_verify_approval不修改日志也不消耗审批() {
    let mut log = ApprovalLog::default();
    let id = log.request(request("下单"));
    log.decide(id, ApprovalOutcome::Approved, PrincipalId::HUMAN, 1_700_000_000_000)
        .expect("裁决应当成功");
    let task = TaskRef("T-7".to_string());
    let snapshot = log.records().to_vec();
    let pending_before = log.request(request("另一个动作"));
    let _ = pending_before;

    for _ in 0..5 {
        assert!(verify_approval(&log, &task, "下单", &[]).is_ok());
    }
    assert_eq!(log.records(), snapshot, "核验不得改动已裁决记录");
}

// ===== 对抗向量 =====

#[test]
fn 对抗_属于另一个任务的审批记录不得放行() {
    let mut log = ApprovalLog::default();
    let id = log.request(request_for("T-8", "下单"));
    log.decide(id, ApprovalOutcome::Approved, PrincipalId::HUMAN, 1_700_000_000_000)
        .expect("裁决应当成功");

    assert_eq!(
        verify_approval(&log, &TaskRef("T-7".to_string()), "下单", &[]).err(),
        Some(Denied::NoApproval),
        "T-8 的批准不得放行 T-7 的同一动作"
    );
    assert!(
        verify_approval(&log, &TaskRef("T-8".to_string()), "下单", &[]).is_ok(),
        "T-8 自己的批准对 T-8 有效"
    );
}

#[test]
fn 对抗_动作摘要不同不得放行() {
    let mut log = ApprovalLog::default();
    let id = log.request(request("下单"));
    log.decide(id, ApprovalOutcome::Approved, PrincipalId::HUMAN, 1_700_000_000_000)
        .expect("裁决应当成功");
    let task = TaskRef("T-7".to_string());
    assert_eq!(
        verify_approval(&log, &task, "退款", &[]).err(),
        Some(Denied::NoApproval),
        "批准的是「下单」，不得放行「退款」"
    );
}

#[test]
fn 对抗_重复裁决同一审批ID被拒() {
    let mut log = ApprovalLog::default();
    let id = log.request(request("下单"));
    assert!(log.decide(id, ApprovalOutcome::Approved, PrincipalId::HUMAN, 1).is_ok());
    assert!(
        log.decide(id, ApprovalOutcome::Rejected, PrincipalId::HUMAN, 2).is_err(),
        "同一条审批不得被裁决两次"
    );
    assert_eq!(log.records().len(), 1, "只能留下一条记录");
    assert_eq!(
        log.record(id).expect("记录").outcome,
        ApprovalOutcome::Approved,
        "第一次裁决的结论必须保留"
    );
}

#[test]
fn 对抗_裁决不存在的审批ID被拒() {
    let mut log = ApprovalLog::default();
    assert!(log.decide(ApprovalId(99), ApprovalOutcome::Approved, PrincipalId::HUMAN, 1).is_err());
    assert!(log.records().is_empty());
}

#[test]
fn 对抗_审批ID从1开始单调分配且不复用() {
    let mut log = ApprovalLog::default();
    let first = log.request(request("a"));
    let second = log.request(request("b"));
    let third = log.request(request("c"));
    assert_eq!(first, ApprovalId(1));
    assert_eq!(second, ApprovalId(2));
    assert_eq!(third, ApprovalId(3));
    assert!(first < second && second < third, "ID 必须单调");
}

#[test]
fn 对抗_登记时给的ID被覆盖为日志分配的单调ID() {
    let mut log = ApprovalLog::default();
    let mut req = request("下单");
    req.id = ApprovalId(999);
    let id = log.request(req);
    assert_eq!(id, ApprovalId(1), "登记时必须以日志分配的 ID 为准");
    log.decide(id, ApprovalOutcome::Approved, PrincipalId::HUMAN, 1)
        .expect("裁决应当成功");
    assert_eq!(
        log.record(id).expect("记录").request.id,
        ApprovalId(1),
        "记录里的请求 ID 必须是日志分配的 ID，而不是调用方乱填的值"
    );
}

// ===== 已知缺口：审批人主体无权时 `verify_approval` 无法拦下 =====

#[test]
fn 已知缺口_审批人主体无权时verify_approval无法拦下() {
    // `verify_approval(log, task, action, executed)` 的签名里**没有**审批人主体，
    // 也没有策略/授权参数；`ApprovalLog::decide(id, outcome, by, at_ms)` 同样
    // **不校验** `by` 是否有权审批。
    //
    // 因此「审批人主体无权时不得放行」这条在当前 API 形状下**不可判定**：
    // 任何 `by` 都能写出一条 `Approved` 记录并被放行。
    //
    // 独立判定：这是**设计层缺口**（不是实现 bug）——设计文档 §5.2 固定了
    // `decide` / `verify_approval` 的签名，缺口应由内核层（批次 B/C）在写入
    // 审批记录**之前**用 `decide()` 判定审批人是否有权来补齐。
    //
    // 本测试钉住当前行为，便于后续补齐时立刻发现变化。
    let mut log = ApprovalLog::default();
    let id = log.request(request("下单"));
    // 一个「无权」的主体（比如一个 AI）被写成了审批人。
    log.decide(id, ApprovalOutcome::Approved, PrincipalId::new(1), 1_700_000_000_000)
        .expect("裁决应当成功");
    let task = TaskRef("T-7".to_string());
    assert!(
        verify_approval(&log, &task, "下单", &[]).is_ok(),
        "当前实现不校验审批人是否有权，因此会被放行（缺口已记录）"
    );
}
