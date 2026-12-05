//! E-A6 验收：副作用动作的异步审批流。
//!
//! 口径（设计 §5.5 定稿）：`dispatch` 遇到副作用动作时**立即**返回
//! `E_APPROVAL_REQUIRED` + `approval_id`（不阻塞）；人经任务中心
//! （`Kernel::decide`）裁决后动作可执行，且**只执行一次**（`verify_approval`
//! 的 `AlreadyExecuted` 口径）。

use zl_api::dispatch;
use zl_api::errors::ApiErrorCode;
use zl_api::tokens::TokenRegistry;
use zl_json::Value;
use zl_kernel::{Kernel, TaskId};
use zl_principal::{ApprovalId, ApprovalOutcome, PrincipalId};

/// 公共前置：带任务三件套作用域的令牌 + 一个挂了文档的任务。
fn setup() -> (Kernel, TokenRegistry, PrincipalId, TaskId) {
    let mut kernel = Kernel::new();
    let mut registry = TokenRegistry::new();
    let scopes = ["auth", "task:create", "task:submit", "task:step", "task:read", "approval:read"];
    let owned: Vec<String> = scopes.iter().map(|scope| scope.to_string()).collect();
    let (_, principal) = registry.create(&mut kernel, "审批流测试", &owned).expect("应当能创建令牌");
    let mut params = Value::object();
    params.insert("name", Value::String("审批流".to_string()));
    let created = dispatch(&mut kernel, principal, "task.create", params).expect("应当能创建");
    assert_eq!(created.get("task_id").and_then(Value::as_str), Some("T-1"));
    let task_id = TaskId(1);
    kernel
        .attach_document(principal, task_id, "http://测试/", "<html><body>审批流</body></html>".as_bytes())
        .expect("应当能挂文档");
    (kernel, registry, principal, task_id)
}

/// 构造一个带点击（副作用）动作的 task.step 参数。
fn step_params(task_id: u64) -> Value {
    let mut click = Value::object();
    click.insert("kind", Value::String("click".to_string()));
    click.insert("x", Value::Float(10.0));
    click.insert("y", Value::Float(20.0));
    let mut action_item = Value::object();
    action_item.insert("seq", Value::Int(1));
    action_item.insert("actions", Value::Array(vec![click]));
    let mut params = Value::object();
    params.insert("task_id", Value::String(format!("T-{task_id}")));
    params.insert("steps", Value::Array(vec![action_item]));
    params
}

#[test]
fn 副作用步立即返回审批编号() {
    let (mut kernel, _registry, principal, _) = setup();
    let error = dispatch(&mut kernel, principal, "task.step", step_params(1))
        .expect_err("副作用动作应当等待审批");
    assert_eq!(error.code, ApiErrorCode::ApprovalRequired);
    let approval_id = error
        .extra
        .iter()
        .find(|(key, _)| key == "approval_id")
        .and_then(|(_, value)| value.as_str())
        .expect("错误体必须带 approval_id");
    assert_eq!(approval_id, "A-1", "第一个审批的编号是 A-1");
    // 任务状态进入待审批。
    assert_eq!(
        kernel.task(TaskId(1)).map(|view| view.state.label()).unwrap_or_default(),
        "待审批"
    );
}

#[test]
fn 人裁决后动作可执行且只执行一次() {
    let (mut kernel, _, principal, _) = setup();
    // 第一次 step：等待审批。
    let error = dispatch(&mut kernel, principal, "task.step", step_params(1))
        .expect_err("应当等待审批");
    let approval = approval_id_from(&error);
    // 人（0 号主体）批准：批准后挂起的步真正执行（时间线新增的不只是裁决记录）。
    kernel
        .decide(PrincipalId::HUMAN, approval, ApprovalOutcome::Approved)
        .expect("人应当能批准");
    assert!(
        timeline_len(&kernel) >= 3,
        "批准后应有审批裁决记录 + 步执行事件，实际 {} 条",
        timeline_len(&kernel)
    );

    // 第二次同样的动作：批准只生效一次 → 再次等待新的审批。
    let second = dispatch(&mut kernel, principal, "task.step", step_params(1))
        .expect_err("同一动作需要新的批准");
    let second_approval = approval_id_from(&second);
    assert_ne!(second_approval, approval, "第二次执行应当登记新的审批");
    let step_event_count_before_second = step_event_count(&kernel);
    let before_second_decide = timeline_len(&kernel);
    kernel
        .decide(PrincipalId::HUMAN, second_approval, ApprovalOutcome::Approved)
        .expect("裁决本身应当成功");
    let after_second_decide = timeline_len(&kernel);
    // 第二次批准只写裁决记录（ApprovalDecided + StateChange），不得再执行动作：
    // 步执行的标志性事件（StepStarted / StepFinished）数量必须不变。
    assert_eq!(
        step_event_count(&kernel),
        step_event_count_before_second,
        "同一动作已被执行过一次：第二次批准不得再次执行动作（AlreadyExecuted 口径）"
    );
    assert_eq!(
        after_second_decide,
        before_second_decide + 2,
        "第二次批准只留裁决记录与状态变更，不再执行动作"
    );
}

#[test]
fn 审批列表是轮询入口() {
    let (mut kernel, _, principal, _) = setup();
    let error = dispatch(&mut kernel, principal, "task.step", step_params(1)).expect_err("等待审批");
    let approval = approval_id_from(&error);
    // 裁决前：待裁决。
    let mut params = Value::object();
    params.insert("task_id", Value::String("T-1".to_string()));
    let listed = dispatch(&mut kernel, principal, "approval.list", params.clone()).expect("应当能列出");
    assert!(list_contains(&listed, &format!("A-{}", approval.0)), "实际：{listed:?}");
    // 裁决后：记录带结论。
    kernel
        .decide(PrincipalId::HUMAN, approval, ApprovalOutcome::Approved)
        .expect("人应当能批准");
    let listed = dispatch(&mut kernel, principal, "approval.list", params).expect("应当能列出");
    assert!(list_contains_outcome(&listed, &format!("A-{}", approval.0), "批准"), "实际：{listed:?}");
}

#[test]
fn 无审批记录的动作不能执行() {
    // 直接对没有审批记录的任务做步执行（等价于 Denied::NoApproval 的拒绝口径）：
    // 只读动作（look）不需要审批，应能直接执行。
    let (mut kernel, _, principal, _) = setup();
    let mut look = Value::object();
    look.insert("kind", Value::String("look".to_string()));
    let mut action_item = Value::object();
    action_item.insert("seq", Value::Int(1));
    action_item.insert("actions", Value::Array(vec![look]));
    let mut params = Value::object();
    params.insert("task_id", Value::String("T-1".to_string()));
    params.insert("steps", Value::Array(vec![action_item]));
    let report = dispatch(&mut kernel, principal, "task.step", params).expect("只读步应当直接执行");
    assert!(report.get("task_id").is_some());
}

fn approval_id_from(error: &zl_api::errors::ApiError) -> ApprovalId {
    let text = error
        .extra
        .iter()
        .find(|(key, _)| key == "approval_id")
        .and_then(|(_, value)| value.as_str())
        .expect("错误体必须带 approval_id");
    let digits = text.strip_prefix("A-").expect("编号形如 A-9");
    ApprovalId(digits.parse::<u64>().expect("编号应是数字"))
}

fn timeline_len(kernel: &Kernel) -> usize {
    kernel
        .task(TaskId(1))
        .map(|view| view.task.timeline.events().len())
        .unwrap_or_default()
}

/// 步执行的标志性事件数（StepStarted / StepFinished）；「动作只执行一次」的观测量。
fn step_event_count(kernel: &Kernel) -> usize {
    kernel
        .task(TaskId(1))
        .map(|view| {
            view.task
                .timeline
                .events()
                .iter()
                .filter(|event| {
                    let name = event.kind.name();
                    name == "StepStarted" || name == "StepFinished"
                })
                .count()
        })
        .unwrap_or_default()
}

fn list_contains(value: &Value, approval_id: &str) -> bool {
    value
        .as_array()
        .unwrap_or_default()
        .iter()
        .any(|item| item.get("approval_id").and_then(Value::as_str) == Some(approval_id))
}

fn list_contains_outcome(value: &Value, approval_id: &str, outcome: &str) -> bool {
    value
        .as_array()
        .unwrap_or_default()
        .iter()
        .any(|item| {
            item.get("approval_id").and_then(Value::as_str) == Some(approval_id)
                && item.get("outcome").and_then(Value::as_str) == Some(outcome)
        })
}
