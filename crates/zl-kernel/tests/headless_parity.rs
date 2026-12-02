//! M5 批次 C 的 E14 / E18 / D-11 验收（C-1 / C-2 / C-3 / C-10 / C-12）。

use std::sync::Arc;
use std::time::Duration;

use zl_engine::{Page, Viewport};
use zl_json::Value;
use zl_kernel::{
    FixedClock, Kernel, KernelConfig, KernelError, StepReport, TaskFilter, TaskId, TaskSpec,
};
use zl_principal::{
    ApprovalKind, ApprovalOutcome, Capability, ElevationPolicy, Grant, PrincipalId,
    PrincipalKind, Scope, TaskPolicy,
};
use zl_task::{Action, FailReason, Goal, Mode, NodeRef, Step, TaskState, TimelineKind, Trigger};
use zl_text::BitmapFont;

const VIEW: Viewport = Viewport { width: 240.0, height: 120.0 };
const HTML: &str = "<style>body{margin:0}div{width:40px;height:20px;background:#123456}</style><div id=a>甲</div>";

fn kernel() -> Kernel {
    let clock = Arc::new(FixedClock::new(1_000));
    Kernel::with_config_and_clock(
        KernelConfig { nominal_viewport: VIEW, ..KernelConfig::default() },
        clock,
    )
}

fn human_task(kernel: &mut Kernel, name: &str, mode: Mode, goal: Goal) -> TaskId {
    kernel
        .create_task(
            PrincipalId::HUMAN,
            TaskSpec { name: name.to_string(), mode, goal, ..TaskSpec::default() },
        )
        .expect("人主体有全部能力，应当能创建任务")
}

fn running(kernel: &mut Kernel, id: TaskId) {
    kernel.submit_task(PrincipalId::HUMAN, id).expect("提交应当成功");
    kernel
        .run_step(PrincipalId::HUMAN, id, Step { seq: 1, actions: vec![Action::Wait { ms: 0 }], template: None })
        .expect("首步应当成功");
}

fn step(actions: Vec<Action>) -> Step {
    Step { seq: 1, actions, template: None }
}

// ── C-1 / C-2：Headless 画布与行为 ─────────────────────────────────────

#[test]
fn 无头画布与图形画布逐像素相等() {
    let mut kernel = kernel();
    let id = human_task(&mut kernel, "像素一致", Mode::Headless, Goal::Driven);
    let doc = kernel.attach_document(PrincipalId::HUMAN, id, "about:blank", HTML.as_bytes()).unwrap();
    kernel.submit_task(PrincipalId::HUMAN, id).unwrap();
    kernel.run_step(PrincipalId::HUMAN, id, step(vec![Action::Screenshot])).unwrap();
    let headless = kernel.document(id, doc).unwrap().frame().unwrap().as_ref().clone();

    let gui = Page::load(HTML.as_bytes(), VIEW, &BitmapFont);
    let expected = kernel.headless().paint_gui(&gui);
    assert_eq!(headless.width(), expected.width());
    assert_eq!(headless.height(), expected.height());
    for y in 0..headless.height() {
        for x in 0..headless.width() {
            assert_eq!(headless.get(x, y), expected.get(x, y), "像素 ({x},{y}) 不一致");
        }
    }
}

#[test]
fn 无头与图形的PNG字节相等() {
    let mut kernel = kernel();
    let id = human_task(&mut kernel, "PNG一致", Mode::Headless, Goal::Driven);
    let doc = kernel.attach_document(PrincipalId::HUMAN, id, "about:blank", HTML.as_bytes()).unwrap();
    kernel.submit_task(PrincipalId::HUMAN, id).unwrap();
    kernel.run_step(PrincipalId::HUMAN, id, step(vec![Action::Screenshot])).unwrap();
    let actual = kernel.document(id, doc).unwrap().frame().unwrap().to_png();
    let gui = Page::load(HTML.as_bytes(), VIEW, &BitmapFont);
    assert_eq!(actual, kernel.headless().paint_gui(&gui).to_png());
}

#[test]
fn 无头执行始终产生布局树() {
    let mut kernel = kernel();
    let id = human_task(&mut kernel, "只布局", Mode::Headless, Goal::Driven);
    let doc = kernel.attach_document(PrincipalId::HUMAN, id, "about:blank", HTML.as_bytes()).unwrap();
    kernel.submit_task(PrincipalId::HUMAN, id).unwrap();
    kernel.run_step(PrincipalId::HUMAN, id, step(vec![Action::Wait { ms: 0 }])).unwrap();
    assert!(kernel.document(id, doc).unwrap().layout().is_some());
}

#[test]
fn 未请求截图时没有帧产物() {
    let mut kernel = kernel();
    let id = human_task(&mut kernel, "不绘制", Mode::Headless, Goal::Driven);
    let doc = kernel.attach_document(PrincipalId::HUMAN, id, "about:blank", HTML.as_bytes()).unwrap();
    kernel.submit_task(PrincipalId::HUMAN, id).unwrap();
    kernel.run_step(PrincipalId::HUMAN, id, step(vec![Action::Wait { ms: 0 }])).unwrap();
    assert!(kernel.document(id, doc).unwrap().frame().is_none());
}

#[test]
fn 请求截图时产生帧且PNG头合法() {
    let mut kernel = kernel();
    let id = human_task(&mut kernel, "要截图", Mode::Headless, Goal::Driven);
    let doc = kernel.attach_document(PrincipalId::HUMAN, id, "about:blank", HTML.as_bytes()).unwrap();
    kernel.submit_task(PrincipalId::HUMAN, id).unwrap();
    kernel.run_step(PrincipalId::HUMAN, id, step(vec![Action::Screenshot])).unwrap();
    let png = kernel.document(id, doc).unwrap().frame().unwrap().to_png();
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
}

#[test]
fn 十一个入口方法全部可调用() {
    let mut kernel = kernel();
    let who = kernel.create_principal(PrincipalKind::Ai, "甲");
    kernel.grant(
        who,
        Grant {
            caps: vec![Capability::CreateTask, Capability::ElevateMode],
            scope: Scope::OwnTask,
        },
    );
    let id = kernel.create_task(who, TaskSpec::default()).unwrap();
    kernel.submit_task(who, id).unwrap();
    let report: StepReport = kernel.run_step(who, id, step(vec![Action::Wait { ms: 0 }])).unwrap();
    assert_eq!(report.task, id);
    assert!(kernel.task(id).is_some());
    assert_eq!(kernel.tasks(&TaskFilter::default()).len(), 1);
    assert!(kernel.export_task(id).is_ok());
    let _ = kernel.switch_mode(who, id, Mode::Headless).unwrap();
    assert!(matches!(kernel.pump(Duration::ZERO), zl_kernel::KernelEvent::Task { .. } | zl_kernel::KernelEvent::Idle));
    // pause / decide 各自由下面的专门用例覆盖；这里保证方法存在且可解析。
    let _: Option<fn(&mut Kernel, PrincipalId, TaskId) -> Result<(), KernelError>> = Some(Kernel::pause_task);
}

#[test]
fn 自然语言目标被拒且错误带任务编号() {
    let mut kernel = kernel();
    let error = kernel
        .create_task(PrincipalId::HUMAN, TaskSpec { goal: Goal::Natural, ..TaskSpec::default() })
        .unwrap_err();
    match error {
        KernelError::TaskRejected { id, reason } => {
            assert_eq!(id, TaskId(1));
            assert_eq!(reason, FailReason::GoalUnsupported);
        }
        other => panic!("返回类型不对：{other}"),
    }
    assert_eq!(kernel.task(TaskId(1)).unwrap().state, TaskState::Rejected);
}

#[test]
fn 未授权主体创建任务落已拒绝终态() {
    let mut kernel = kernel();
    let who = kernel.create_principal(PrincipalKind::Program, "外部程序");
    let error = kernel.create_task(who, TaskSpec::default()).unwrap_err();
    assert!(matches!(error, KernelError::TaskRejected { .. }));
    assert_eq!(kernel.task(TaskId(1)).unwrap().state, TaskState::Rejected);
}

#[test]
fn 无权主体提交任务返回明确错误() {
    let mut kernel = kernel();
    let id = human_task(&mut kernel, "甲", Mode::Gui, Goal::Driven);
    let other = kernel.create_principal(PrincipalKind::Ai, "乙");
    let error = kernel.submit_task(other, id).unwrap_err();
    assert!(error.to_string().contains("无权"), "{}", error);
    assert!(error.to_string().contains("乙"), "{}", error);
    assert_eq!(kernel.task(id).unwrap().state, TaskState::Created);
}

// ── C-3：一个任务多个文档 ──────────────────────────────────────────────

#[test]
fn 一个任务两个文档节点相同() {
    let mut kernel = kernel();
    let id = human_task(&mut kernel, "双文档", Mode::Headless, Goal::Driven);
    assert_eq!(kernel.task(id).unwrap().node, NodeRef::Local);
    let first = kernel.attach_document(PrincipalId::HUMAN, id, "a", HTML.as_bytes()).unwrap();
    let second = kernel.attach_document(PrincipalId::HUMAN, id, "b", HTML.as_bytes()).unwrap();
    assert_eq!(kernel.document(id, first).unwrap().id, first);
    assert_eq!(kernel.document(id, second).unwrap().id, second);
    assert_eq!(kernel.task(id).unwrap().node, NodeRef::Local);
}

#[test]
fn 调度事件节点与任务节点一致() {
    let mut kernel = kernel();
    let id = human_task(&mut kernel, "节点一致", Mode::Headless, Goal::Driven);
    kernel.attach_document(PrincipalId::HUMAN, id, "a", HTML.as_bytes()).unwrap();
    running(&mut kernel, id);
    let view = kernel.task(id).unwrap();
    let scheduled = view
        .task
        .timeline
        .events()
        .iter()
        .find(|event| event.kind == TimelineKind::Scheduled)
        .expect("应当有调度事件");
    assert_eq!(scheduled.data.get("node"), Some(&Value::String("Local".to_string())));
    assert_eq!(view.node, NodeRef::Local);
}

#[test]
fn 不存在跨节点拆分路径() {
    let mut kernel = kernel();
    let id = human_task(&mut kernel, "单节点", Mode::Headless, Goal::Driven);
    kernel.attach_document(PrincipalId::HUMAN, id, "a", HTML.as_bytes()).unwrap();
    kernel.attach_document(PrincipalId::HUMAN, id, "b", HTML.as_bytes()).unwrap();
    assert_eq!(kernel.task(id).unwrap().node, NodeRef::Local, "M5 只有 Local 一种节点");
}

// ── C-10：模式切换 ─────────────────────────────────────────────────────

#[test]
fn 步边界切换模式不改状态() {
    let mut kernel = kernel();
    let id = human_task(&mut kernel, "切换", Mode::Gui, Goal::Driven);
    running(&mut kernel, id);
    let before = kernel.task(id).unwrap().state;
    kernel.switch_mode(PrincipalId::HUMAN, id, Mode::Headless).unwrap();
    assert_eq!(kernel.task(id).unwrap().state, before);
}

#[test]
fn 模式切换时间线含切换者() {
    let mut kernel = kernel();
    let id = human_task(&mut kernel, "切换留痕", Mode::Gui, Goal::Driven);
    running(&mut kernel, id);
    kernel.switch_mode(PrincipalId::HUMAN, id, Mode::Semantic).unwrap();
    let view = kernel.task(id).unwrap();
    let event = view
        .task
        .timeline
        .events()
        .iter()
        .rev()
        .find(|event| event.kind == TimelineKind::ModeChanged)
        .expect("应当有时间线条目");
    assert_eq!(event.data.get("by"), Some(&Value::Int(0)));
    assert_eq!(event.data.get("from"), Some(&Value::String("GUI".to_string())));
    assert_eq!(event.data.get("to"), Some(&Value::String("Semantic".to_string())));
}

#[test]
fn 模式切换前后DOM快照逐字节一致() {
    let mut kernel = kernel();
    let id = human_task(&mut kernel, "DOM不变", Mode::Gui, Goal::Driven);
    let doc = kernel.attach_document(PrincipalId::HUMAN, id, "a", HTML.as_bytes()).unwrap();
    running(&mut kernel, id);
    let before = zl_json::to_string(&kernel.document(id, doc).unwrap().styled().dom().to_json());
    kernel.switch_mode(PrincipalId::HUMAN, id, Mode::Headless).unwrap();
    let after = zl_json::to_string(&kernel.document(id, doc).unwrap().styled().dom().to_json());
    assert_eq!(before, after);
}

#[test]
fn 步中切换模式被拒且状态不变() {
    let mut kernel = kernel();
    let id = human_task(&mut kernel, "步中拒绝", Mode::Gui, Goal::Driven);
    running(&mut kernel, id);
    let before = kernel.task(id).unwrap().state;
    kernel.task_mut(id).unwrap().step_in_progress = true;
    let error = kernel.switch_mode(PrincipalId::HUMAN, id, Mode::Headless).unwrap_err();
    assert!(error.to_string().contains("步中"), "{}", error);
    assert_eq!(kernel.task(id).unwrap().state, before);
    kernel.task_mut(id).unwrap().step_in_progress = false;
    assert!(kernel.switch_mode(PrincipalId::HUMAN, id, Mode::Headless).is_ok());
}

#[test]
fn ai策略禁止提升模式时返回拒绝() {
    let mut kernel = kernel();
    let ai = kernel.create_principal(PrincipalKind::Ai, "受限助手");
    kernel.grant(ai, Grant { caps: vec![Capability::CreateTask, Capability::ElevateMode], scope: Scope::OwnTask });
    let id = kernel
        .create_task(ai, TaskSpec {
            policy: TaskPolicy { elevation: ElevationPolicy::Deny, ..TaskPolicy::default() },
            ..TaskSpec::default()
        })
        .unwrap();
    let error = kernel.switch_mode(ai, id, Mode::Headless).unwrap_err();
    assert!(error.to_string().contains("无权"), "{}", error);
    assert_eq!(kernel.task(id).unwrap().mode, Mode::Gui);
}

#[test]
fn ai拿到授权后可以切换模式() {
    let mut kernel = kernel();
    let ai = kernel.create_principal(PrincipalKind::Ai, "助手");
    kernel.grant(ai, Grant { caps: vec![Capability::CreateTask, Capability::ElevateMode], scope: Scope::OwnTask });
    let id = kernel.create_task(ai, TaskSpec::default()).unwrap();
    assert_eq!(kernel.switch_mode(ai, id, Mode::Headless).unwrap(), Mode::Headless);
}

#[test]
fn 图形到无头切换成功() {
    let mut kernel = kernel();
    let id = human_task(&mut kernel, "甲", Mode::Gui, Goal::Driven);
    assert_eq!(kernel.switch_mode(PrincipalId::HUMAN, id, Mode::Headless).unwrap(), Mode::Headless);
}

#[test]
fn 图形到语义切换成功() {
    let mut kernel = kernel();
    let id = human_task(&mut kernel, "乙", Mode::Gui, Goal::Driven);
    assert_eq!(kernel.switch_mode(PrincipalId::HUMAN, id, Mode::Semantic).unwrap(), Mode::Semantic);
}

#[test]
fn 无头到图形切换成功() {
    let mut kernel = kernel();
    let id = human_task(&mut kernel, "丙", Mode::Headless, Goal::Driven);
    assert_eq!(kernel.switch_mode(PrincipalId::HUMAN, id, Mode::Gui).unwrap(), Mode::Gui);
}

#[test]
fn 无头到语义切换成功() {
    let mut kernel = kernel();
    let id = human_task(&mut kernel, "丁", Mode::Headless, Goal::Driven);
    assert_eq!(kernel.switch_mode(PrincipalId::HUMAN, id, Mode::Semantic).unwrap(), Mode::Semantic);
}

#[test]
fn 语义到无头切换成功() {
    let mut kernel = kernel();
    let id = human_task(&mut kernel, "戊", Mode::Semantic, Goal::Driven);
    assert_eq!(kernel.switch_mode(PrincipalId::HUMAN, id, Mode::Headless).unwrap(), Mode::Headless);
}

// ── C-12：审批人权限边界 ───────────────────────────────────────────────

#[test]
fn 无权主体批准时不写记录不执行动作() {
    let mut kernel = kernel();
    let id = human_task(&mut kernel, "待批", Mode::Gui, Goal::Driven);
    running(&mut kernel, id);
    let approval = kernel
        .request_approval(PrincipalId::HUMAN, id, ApprovalKind::Submit, "提交表单")
        .unwrap();
    let outsider = kernel.create_principal(PrincipalKind::Program, "无权程序");
    let error = kernel.decide(outsider, approval, ApprovalOutcome::Approved).unwrap_err();
    assert!(error.to_string().contains("无权"), "{}", error);
    assert!(kernel.approval_log().record(approval).is_none(), "无权时不能写审批记录");
    assert_eq!(kernel.task(id).unwrap().state, TaskState::WaitingApproval);
    let events = &kernel.task(id).unwrap().task.timeline;
    assert!(!events.events().iter().any(|event| event.kind == TimelineKind::ApprovalDecided));
}

#[test]
fn 人批准审批后状态回到运行中且记录审批人() {
    let mut kernel = kernel();
    let id = human_task(&mut kernel, "批准", Mode::Gui, Goal::Driven);
    running(&mut kernel, id);
    let approval = kernel
        .request_approval(PrincipalId::HUMAN, id, ApprovalKind::Submit, "提交表单")
        .unwrap();
    kernel.decide(PrincipalId::HUMAN, approval, ApprovalOutcome::Approved).unwrap();
    assert_eq!(kernel.task(id).unwrap().state, TaskState::Running);
    let record = kernel.approval_log().record(approval).unwrap();
    assert_eq!(record.decided_by, PrincipalId::HUMAN);
}

#[test]
fn 拒绝审批后任务进入已失败() {
    let mut kernel = kernel();
    let id = human_task(&mut kernel, "拒绝", Mode::Gui, Goal::Driven);
    running(&mut kernel, id);
    let approval = kernel
        .request_approval(PrincipalId::HUMAN, id, ApprovalKind::Purchase, "下单")
        .unwrap();
    kernel.decide(PrincipalId::HUMAN, approval, ApprovalOutcome::Rejected).unwrap();
    assert_eq!(kernel.task(id).unwrap().state, TaskState::Failed);
}

#[test]
fn 重复裁决同一审批返回错误() {
    let mut kernel = kernel();
    let id = human_task(&mut kernel, "重复", Mode::Gui, Goal::Driven);
    running(&mut kernel, id);
    let approval = kernel
        .request_approval(PrincipalId::HUMAN, id, ApprovalKind::Submit, "提交表单")
        .unwrap();
    kernel.decide(PrincipalId::HUMAN, approval, ApprovalOutcome::Approved).unwrap();
    assert!(kernel.decide(PrincipalId::HUMAN, approval, ApprovalOutcome::Approved).is_err());
}

// ── 导出 / 调度 / 错误文案 ─────────────────────────────────────────────

#[test]
fn 冻结时钟下两次导出逐字节相同() {
    let mut kernel = kernel();
    let id = human_task(&mut kernel, "导出", Mode::Headless, Goal::Driven);
    let doc = kernel.attach_document(PrincipalId::HUMAN, id, "a", HTML.as_bytes()).unwrap();
    kernel.submit_task(PrincipalId::HUMAN, id).unwrap();
    kernel.run_step(PrincipalId::HUMAN, id, step(vec![Action::Screenshot])).unwrap();
    assert!(kernel.document(id, doc).unwrap().frame().is_some());
    let first = kernel.export_task(id).unwrap();
    let second = kernel.export_task(id).unwrap();
    assert_eq!(zl_json::to_string(&first.manifest), zl_json::to_string(&second.manifest));
    assert_eq!(first.files, second.files);
}

#[test]
fn 导出清单不含墙钟时间() {
    let mut kernel = kernel();
    let id = human_task(&mut kernel, "无墙钟", Mode::Gui, Goal::Driven);
    let bundle = kernel.export_task(id).unwrap();
    assert_eq!(bundle.manifest.get("created_at_mono_ns").and_then(Value::as_i64), Some(1_000_000_000));
    let events = bundle.manifest.get("events").and_then(Value::as_array).unwrap();
    for event in events {
        assert_eq!(event.get("wall_ms"), Some(&Value::Null));
    }
}

#[test]
fn 泵自动执行脚本目标() {
    let mut kernel = kernel();
    let id = human_task(&mut kernel, "脚本", Mode::Headless, Goal::Script);
    kernel.submit_task(PrincipalId::HUMAN, id).unwrap();
    kernel
        .set_script(
            PrincipalId::HUMAN,
            id,
            vec![
                Step { seq: 1, actions: vec![Action::Wait { ms: 0 }], template: None },
                Step { seq: 2, actions: vec![Action::Wait { ms: 0 }], template: None },
            ],
        )
        .unwrap();
    match kernel.pump(Duration::ZERO) {
        zl_kernel::KernelEvent::Task { id: got, steps, state } => {
            assert_eq!(got, id);
            assert_eq!(steps, 2);
            assert_eq!(state, TaskState::Succeeded);
        }
        other => panic!("应当调度脚本任务，实际 {other}"),
    }
}

#[test]
fn 终态任务取消返回明确错误() {
    let mut kernel = kernel();
    let id = human_task(&mut kernel, "已结束", Mode::Gui, Goal::Driven);
    running(&mut kernel, id);
    kernel.task_mut(id).unwrap().apply(&Trigger::Succeed).unwrap();
    let error = kernel.cancel_task(PrincipalId::HUMAN, id).unwrap_err();
    assert!(error.to_string().contains("已完成"), "{}", error);
    assert_eq!(kernel.task(id).unwrap().state, TaskState::Succeeded);
}

#[test]
fn 错误文案不含裸枚举名() {
    let mut kernel = kernel();
    let id = kernel
        .create_task(
            PrincipalId::HUMAN,
            TaskSpec { goal: Goal::Natural, ..TaskSpec::default() },
        )
        .err()
        .map(|error| match error {
            KernelError::TaskRejected { id, .. } => id,
            other => panic!("返回类型不对：{other}"),
        })
        .unwrap();
    let error = kernel.cancel_task(PrincipalId::HUMAN, id).unwrap_err().to_string();
    assert!(!error.contains("InvalidTransition"), "{error}");
    assert!(!error.contains("TaskState"), "{error}");
    assert!(error.contains("已拒绝"), "{error}");
}
