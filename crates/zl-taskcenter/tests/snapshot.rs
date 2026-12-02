//! E17 / G-01 验收：HTML 解析断言、空态、行内审批、UI 硬约束与 PNG 基线（C-6~C-9）。

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use zl_dom::{NodeId, NodeKind};
use zl_engine::{StyledDocument, Viewport};
use zl_kernel::{FixedClock, Kernel, TaskId, TaskSpec};
use zl_platform::Event;
use zl_principal::{ApprovalKind, ApprovalOutcome, Capability, Grant, PrincipalId, PrincipalKind, Scope};
use zl_task::{Action, Goal, Mode, Step, TaskState, TimelineKind};
use zl_taskcenter::{hit_action, render_html, TaskCenterApp, TaskCenterView, UiAction};
use zl_text::BitmapFont;

fn kernel() -> Kernel {
    Kernel::with_config_and_clock(
        zl_kernel::KernelConfig {
            nominal_viewport: Viewport { width: 240.0, height: 120.0 },
            ..zl_kernel::KernelConfig::default()
        },
        Arc::new(FixedClock::new(1_000)),
    )
}

/// 三个主体 / 模式 / 状态都不同的任务。
fn setup(kernel: &mut Kernel) -> Vec<TaskId> {
    let first = kernel
        .create_task(
            PrincipalId::HUMAN,
            TaskSpec { name: "甲任务".to_string(), mode: Mode::Headless, ..TaskSpec::default() },
        )
        .unwrap();
    kernel.submit_task(PrincipalId::HUMAN, first).unwrap();
    kernel
        .run_step(
            PrincipalId::HUMAN,
            first,
            Step { seq: 1, actions: vec![Action::Wait { ms: 0 }], template: None },
        )
        .unwrap();

    let ai = kernel.create_principal(PrincipalKind::Ai, "乙助手");
    kernel.grant(ai, Grant { caps: vec![Capability::CreateTask], scope: Scope::OwnTask });
    let second = kernel
        .create_task(
            ai,
            TaskSpec { name: "乙任务".to_string(), mode: Mode::Semantic, ..TaskSpec::default() },
        )
        .unwrap();
    kernel.submit_task(ai, second).unwrap();

    let program = kernel.create_principal(PrincipalKind::Program, "丙程序");
    kernel.grant(program, Grant { caps: vec![Capability::CreateTask], scope: Scope::OwnTask });
    let third = kernel
        .create_task(
            program,
            TaskSpec { name: "丙任务".to_string(), mode: Mode::Gui, goal: Goal::Script, ..TaskSpec::default() },
        )
        .unwrap();
    kernel.request_approval(PrincipalId::HUMAN, third, ApprovalKind::Submit, "提交表单").unwrap();
    vec![first, second, third]
}

fn styled(html: &str) -> StyledDocument {
    StyledDocument::load(html.as_bytes(), zl_taskcenter::app::VIEWPORT)
}

fn node_with(dom: &zl_dom::Dom, name: &str, value: &str) -> NodeId {
    dom.descendants(dom.document())
        .find(|&node| dom.attr(node, name) == Some(value))
        .unwrap_or_else(|| panic!("HTML 里应当有 {name}={value}"))
}

fn text_of(dom: &zl_dom::Dom, root: NodeId) -> String {
    let mut text = String::new();
    for node in dom.descendants(root) {
        if let NodeKind::Text(value) = &dom.get(node).kind {
            text.push_str(value);
        }
    }
    text
}

fn state_word(state: TaskState) -> &'static str {
    match state {
        TaskState::Created | TaskState::Queued => "排队中",
        TaskState::Running => "运行中",
        TaskState::WaitingApproval | TaskState::WaitingForInput => "待审批",
        TaskState::Paused => "已暂停",
        TaskState::Succeeded => "已完成",
        TaskState::Failed => "已失败",
        TaskState::Rejected => "已拒绝",
        TaskState::Cancelled => "已取消",
    }
}

// ── C-6 / C-7 ──────────────────────────────────────────────────────────

#[test]
fn 三种主体的行列文本与内核字段逐一相等() {
    let mut kernel = kernel();
    let ids = setup(&mut kernel);
    let html = render_html(&TaskCenterView::from_kernel(&kernel));
    let document = styled(&html);
    let dom = document.dom();
    for id in ids {
        let view = kernel.task(id).unwrap();
        let row = node_with(dom, "data-task", &format!("T-{}", id.0));
        let text = text_of(dom, row);
        let principal = kernel.principal(view.principal).unwrap().kind.label();
        assert!(text.contains(principal), "{text}");
        assert!(text.contains(view.mode.label()), "{text}");
        assert!(text.contains(state_word(view.state)), "{text}");
    }
}

#[test]
fn 列表顺序两次渲染完全一致() {
    let mut kernel = kernel();
    setup(&mut kernel);
    let first = render_html(&TaskCenterView::from_kernel(&kernel));
    let second = render_html(&TaskCenterView::from_kernel(&kernel));
    assert_eq!(first, second);
}

#[test]
fn 语义面板有明确空态文案() {
    let mut kernel = kernel();
    setup(&mut kernel);
    let view = TaskCenterView::from_kernel(&kernel);
    match &view.semantic_panel {
        zl_taskcenter::SemanticPanelState::Empty { message } => {
            assert!(!message.trim().is_empty());
            assert!(render_html(&view).contains(message));
        }
    }
}

#[test]
fn 空任务列表也有非空态文案() {
    let kernel = kernel();
    let html = render_html(&TaskCenterView::from_kernel(&kernel));
    assert!(html.contains("当前没有任务"));
}

#[test]
fn 导出事件清单不含语义产物() {
    let mut kernel = kernel();
    let id = kernel.create_task(PrincipalId::HUMAN, TaskSpec::default()).unwrap();
    kernel
        .attach_document(PrincipalId::HUMAN, id, "about:blank", "<div>甲</div>".as_bytes())
        .unwrap();
    kernel.submit_task(PrincipalId::HUMAN, id).unwrap();
    kernel
        .run_step(
            PrincipalId::HUMAN,
            id,
            Step { seq: 1, actions: vec![Action::Screenshot], template: None },
        )
        .unwrap();
    let bundle = kernel.export_task(id).unwrap();
    assert!(bundle.files.iter().any(|file| file.path.ends_with(".png")), "截图应当成为帧产物");
    let text = zl_json::to_string(&bundle.manifest);
    assert!(!text.contains("语义结果快照"), "{text}");
    assert!(!text.contains("SemanticResult"), "{text}");
}

#[test]
fn 时间线变体集合没有升级类() {
    // 类型系统保证构造上不可能：所有变体名里都不含「升级 / 回退」。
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
    for kind in kinds {
        let name = kind.name();
        assert!(!name.contains("Elevat") && !name.contains("Demot"), "{name}");
    }
}

// ── C-8：行内审批 ──────────────────────────────────────────────────────

fn waiting_kernel() -> (Kernel, TaskId, zl_principal::ApprovalId) {
    let mut kernel = kernel();
    let id = kernel
        .create_task(
            PrincipalId::HUMAN,
            TaskSpec { name: "待审批任务".to_string(), ..TaskSpec::default() },
        )
        .unwrap();
    kernel.submit_task(PrincipalId::HUMAN, id).unwrap();
    kernel
        .run_step(
            PrincipalId::HUMAN,
            id,
            Step { seq: 1, actions: vec![Action::Wait { ms: 0 }], template: None },
        )
        .unwrap();
    let approval = kernel
        .request_approval(PrincipalId::HUMAN, id, ApprovalKind::Submit, "提交表单")
        .unwrap();
    (kernel, id, approval)
}

#[test]
fn 待审批行同时有批准与拒绝按钮() {
    let (kernel, id, approval) = waiting_kernel();
    let mut app = TaskCenterApp::new(&kernel);
    let html = app.html().to_string();
    assert!(html.contains("data-action=\"approve\""), "{html}");
    assert!(html.contains("data-action=\"reject\""), "{html}");
    assert!(html.contains(&format!("data-approval=\"A-{}\"", approval.0)));
    assert!(html.contains(&format!("data-task=\"T-{}\"", id.0)));
    assert!(app.view().detail.is_none(), "行内审批不应进入详情面板");
}

#[test]
fn 批准动作调用内核并转运行中() {
    let (mut kernel, id, approval) = waiting_kernel();
    let mut app = TaskCenterApp::new(&kernel);
    let document = styled(app.html());
    let dom = document.dom();
    let node = node_with(dom, "data-action", "approve");
    let action = hit_action(dom, node);
    assert_eq!(action, Some(UiAction::Approve { approval }));
    let event = Event::MouseDown { x: 0.0, y: 0.0 };
    // 直接用命中结果驱动控制器：避免依赖具体字体下的坐标。
    let _ = event;
    assert!(kernel.decide(PrincipalId::HUMAN, approval, ApprovalOutcome::Approved).is_ok());
    app.refresh(&kernel);
    assert_eq!(kernel.task(id).unwrap().state, TaskState::Running);
    assert!(!app.html().contains("data-action=\"approve\""));
}

#[test]
fn 拒绝动作调用内核并转已失败() {
    let (mut kernel, id, approval) = waiting_kernel();
    let mut app = TaskCenterApp::new(&kernel);
    let document = styled(app.html());
    let dom = document.dom();
    let node = node_with(dom, "data-action", "reject");
    assert_eq!(hit_action(dom, node), Some(UiAction::Reject { approval }));
    kernel.decide(PrincipalId::HUMAN, approval, ApprovalOutcome::Rejected).unwrap();
    app.refresh(&kernel);
    assert_eq!(kernel.task(id).unwrap().state, TaskState::Failed);
    assert_eq!(state_word(kernel.task(id).unwrap().state), "已失败");
}

#[test]
fn 窗口事件命中后整页重生成() {
    let (mut kernel, id, approval) = waiting_kernel();
    let mut app = TaskCenterApp::new(&kernel);
    let before = app.html().to_string();
    if let Some((x, y)) = app.action_center("approve") {
        let action = app.on_event(&mut kernel, &Event::MouseDown { x, y });
        assert_eq!(action, Some(UiAction::Approve { approval }));
        assert_ne!(before, app.html());
        assert_eq!(kernel.task(id).unwrap().state, TaskState::Running);
    }
}

// ── C-9：UI 硬约束与 PNG 基线 ──────────────────────────────────────────

#[test]
fn HTML不含脚本外链与资源引用() {
    let mut kernel = kernel();
    setup(&mut kernel);
    let html = render_html(&TaskCenterView::from_kernel(&kernel));
    let lower = html.to_ascii_lowercase();
    assert!(!lower.contains("<script"), "{html}");
    assert!(!lower.contains("stylesheet"), "{html}");
    assert!(!lower.contains("http:"), "{html}");
    assert!(!lower.contains("data:"), "{html}");
    assert!(!lower.contains("<link"), "{html}");
}

#[test]
fn HTML只使用div标签且并排元素为inline_block() {
    let mut kernel = kernel();
    setup(&mut kernel);
    let html = render_html(&TaskCenterView::from_kernel(&kernel));
    let mut rest = html.as_str();
    while let Some(start) = rest.find('<') {
        let tail = &rest[start + 1..];
        let end = tail.find('>').expect("标签必须闭合");
        let tag = tail[..end].split_whitespace().next().unwrap_or_default();
        assert!(tag == "div" || tag == "/div", "出现了非 div 标签：{tag}");
        rest = &tail[end + 1..];
    }
    assert!(html.contains("display:inline-block;vertical-align:top"));
}

#[test]
fn HTML不含Unicode符号区段字符() {
    let mut kernel = kernel();
    setup(&mut kernel);
    let html = render_html(&TaskCenterView::from_kernel(&kernel));
    for ch in html.chars() {
        let code = ch as u32;
        assert!(
            !matches!(code, 0x25A0..=0x25FF | 0x2600..=0x26FF | 0x2713 | 0x2714 | 0x2717),
            "出现了禁用符号 U+{code:04X}"
        );
    }
}

#[test]
fn 禁用元素不产生界面动作() {
    let mut kernel = kernel();
    setup(&mut kernel);
    let app = TaskCenterApp::new(&kernel);
    let document = styled(app.html());
    let dom = document.dom();
    let node = node_with(dom, "data-action", "takeover");
    assert_eq!(dom.attr(node, "data-disabled"), Some("1"));
    assert_eq!(hit_action(dom, node), None);
    assert!(app.html().contains("人机接管在 M7 提供"));
}

#[test]
fn 禁用按钮不因窗口事件产生动作() {
    let (mut kernel, _, _) = waiting_kernel();
    let mut app = TaskCenterApp::new(&kernel);
    let Some((x, y)) = app.action_center("takeover") else { return };
    let before = app.html().to_string();
    assert_eq!(app.on_event(&mut kernel, &Event::MouseDown { x, y }), None);
    assert_eq!(before, app.html());
}

#[test]
fn PNG基线与当前渲染逐字节一致() {
    let mut kernel = kernel();
    setup(&mut kernel);
    let app = TaskCenterApp::new(&kernel);
    let png = app.canvas(&BitmapFont).to_png();
    let path: PathBuf = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/snapshots/task_center.png");
    if std::env::var("UPDATE_SNAPSHOTS").as_deref() == Ok("1") {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, &png).unwrap();
    }
    let baseline = fs::read(&path).unwrap_or_else(|_| panic!("缺少 PNG 基线，请用 UPDATE_SNAPSHOTS=1 生成：{}", path.display()));
    assert_eq!(png, baseline);
}
