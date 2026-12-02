#![forbid(unsafe_code)]
#![allow(non_snake_case)]

//! QA5 独立验收：E17 任务中心的 C-6 / C-7 / C-8 / C-9。
//!
//! 判定方式是**解析生成的 HTML DOM**（不是看图），并让窗口事件真正穿过
//! TaskCenterApp::on_event 调用内核，避免「直接调内核再刷新页面」的假闭环。

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use zl_dom::{Dom, NodeId};
use zl_engine::{StyledDocument, Viewport};
use zl_json::Value;
use zl_kernel::{FixedClock, Kernel, TaskId, TaskSpec};
use zl_platform::Event;
use zl_principal::{ApprovalKind, Capability, Grant, PrincipalId, PrincipalKind, Scope};
use zl_task::{Action, Goal, Mode, Step, TaskState, TimelineKind};
use zl_taskcenter::app::VIEWPORT;
use zl_taskcenter::{hit_action, render_html, TaskCenterApp, TaskCenterView, UiAction};
use zl_text::BitmapFont;

fn kernel() -> Kernel {
    Kernel::with_config_and_clock(
        zl_kernel::KernelConfig {
            nominal_viewport: Viewport { width: 260.0, height: 150.0 },
            ..zl_kernel::KernelConfig::default()
        },
        Arc::new(FixedClock::new(7_777)),
    )
}

fn step(actions: Vec<Action>) -> Step {
    Step { seq: 3, actions, template: None }
}

fn node_text(dom: &Dom, node: NodeId) -> String {
    let mut out = String::new();
    if let Some(text) = dom.text(node) {
        out.push_str(text);
    }
    for &child in dom.children(node) {
        out.push_str(&node_text(dom, child));
    }
    out
}

/// QA 自定的八词映射，独立于生产代码里的 state_word。
fn qa5_state_word(state: TaskState) -> &'static str {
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

fn setup_three(kern: &mut Kernel) -> Vec<TaskId> {
    let human = kern
        .create_task(
            PrincipalId::HUMAN,
            TaskSpec { name: "QA5人任务".to_string(), mode: Mode::Gui, ..TaskSpec::default() },
        )
        .unwrap();
    kern.submit_task(PrincipalId::HUMAN, human).unwrap();
    kern.run_step(PrincipalId::HUMAN, human, step(vec![Action::Wait { ms: 0 }])).unwrap();

    let ai = kern.create_principal(PrincipalKind::Ai, "QA5助手");
    kern.grant(ai, Grant { caps: vec![Capability::CreateTask], scope: Scope::OwnTask });
    let ai_task = kern
        .create_task(
            ai,
            TaskSpec {
                name: "QA5AI任务".to_string(),
                mode: Mode::Headless,
                principal: ai,
                ..TaskSpec::default()
            },
        )
        .unwrap();
    kern.submit_task(ai, ai_task).unwrap();

    let program = kern.create_principal(PrincipalKind::Program, "QA5程序");
    kern.grant(program, Grant { caps: vec![Capability::CreateTask], scope: Scope::OwnTask });
    let program_task = kern
        .create_task(
            program,
            TaskSpec {
                name: "QA5程序任务".to_string(),
                mode: Mode::Semantic,
                goal: Goal::Script,
                principal: program,
                ..TaskSpec::default()
            },
        )
        .unwrap();
    kern.request_approval(program, program_task, ApprovalKind::Purchase, "QA5下单").unwrap();
    vec![human, ai_task, program_task]
}

fn waiting_kernel() -> (Kernel, TaskId, zl_principal::ApprovalId) {
    let mut kern = kernel();
    let id = kern
        .create_task(
            PrincipalId::HUMAN,
            TaskSpec { name: "QA5待批".to_string(), ..TaskSpec::default() },
        )
        .unwrap();
    kern.submit_task(PrincipalId::HUMAN, id).unwrap();
    kern.run_step(PrincipalId::HUMAN, id, step(vec![Action::Wait { ms: 0 }])).unwrap();
    let approval = kern
        .request_approval(PrincipalId::HUMAN, id, ApprovalKind::Submit, "QA5提交")
        .unwrap();
    (kern, id, approval)
}

// ── C-6：解析 HTML 逐行核对主体 / 模式 / 状态，顺序稳定 ───────────────

#[test]
fn c6_解析HTML逐行核对三项字段且顺序稳定() {
    let mut kern = kernel();
    let ids = setup_three(&mut kern);

    let app = TaskCenterApp::new(&kern);
    let styled = StyledDocument::load(app.html().as_bytes(), VIEWPORT);
    let dom = styled.dom();
    let rows: Vec<NodeId> = dom
        .descendants(dom.document())
        .filter(|&node| dom.has_class(node, "row") && dom.attr(node, "data-task").is_some())
        .collect();
    assert_eq!(rows.len(), 3, "应当有三行任务");

    let mut parsed = Vec::new();
    for row in rows {
        let attr = dom.attr(row, "data-task").unwrap();
        let id = attr.strip_prefix("T-").unwrap().parse::<u64>().unwrap();
        parsed.push(id);
        let view = kern.task(TaskId(id)).unwrap_or_else(|| panic!("HTML 行 {attr} 无对应任务"));
        let text = node_text(dom, row);
        let principal_label = kern.principal(view.principal).unwrap().kind.label();
        assert!(text.contains(&format!("主体：{principal_label}")), "行文本缺少主体：{text}");
        assert!(text.contains(&format!("模式：{}", view.mode.label())), "行文本缺少模式：{text}");
        assert!(
            text.contains(&format!("状态：{}", qa5_state_word(view.state))),
            "行文本缺少状态：{text}"
        );
    }
    assert_eq!(parsed, ids.iter().map(|id| id.0).collect::<Vec<_>>(), "行顺序应当按任务编号升序");
    assert_eq!(parsed, { let mut sorted = parsed.clone(); sorted.sort(); sorted });

    let second = TaskCenterApp::new(&kern).html().to_string();
    assert_eq!(app.html(), second, "两次渲染必须逐字节一致");
}

// ── C-7：语义空态、无语义产物、无升级变体 ────────────────────────────

#[test]
fn c7_语义面板有明确空态文案() {
    let mut kern = kernel();
    setup_three(&mut kern);
    let view = TaskCenterView::from_kernel(&kern);
    let message = match &view.semantic_panel {
        zl_taskcenter::SemanticPanelState::Empty { message } => message.clone(),
    };
    assert!(message.chars().count() >= 8, "空态文案不能是空白或过短：{message}");
    let html = render_html(&view);
    assert!(html.contains(&message), "空态文案必须实际渲染出来");
    assert!(!html.contains("语义快照"), "M5 不应渲染语义产物");
}

#[test]
fn c7_导出事件清单没有语义产物且时间线无升级变体() {
    let mut kern = kernel();
    let ids = setup_three(&mut kern);
    for id in ids {
        let manifest = kern.export_task(id).unwrap().manifest;
        let events = manifest.get("events").and_then(Value::as_array).unwrap();
        assert!(!events.is_empty());
        for event in events {
            let text = zl_json::to_string(event).to_ascii_lowercase();
            assert!(!text.contains("semantic"), "导出了语义产物：{text}");
            assert!(!text.contains("升级"), "导出了升级记录：{text}");
        }
    }

    let kinds = [
        (TimelineKind::StateChange, "StateChange"),
        (TimelineKind::Scheduled, "Scheduled"),
        (TimelineKind::StepStarted, "StepStarted"),
        (TimelineKind::StepFinished, "StepFinished"),
        (TimelineKind::Artifact, "Artifact"),
        (TimelineKind::ModeChanged, "ModeChanged"),
        (TimelineKind::ApprovalRequested, "ApprovalRequested"),
        (TimelineKind::ApprovalDecided, "ApprovalDecided"),
        (TimelineKind::QuotaChecked, "QuotaChecked"),
        (TimelineKind::Finished, "Finished"),
        (TimelineKind::NetEvent, "NetEvent"),
    ];
    for (kind, expected) in kinds {
        assert_eq!(kind.name(), expected);
        let name = expected.to_ascii_lowercase();
        assert!(!name.contains("elevat") && !name.contains("demot"), "M5 出现升级变体：{expected}");
    }
}

// ── C-8：行内批准 / 拒绝必须走完命中 → 动作 → 内核 → 整页重生成 ──────

#[test]
fn c8_命中批准按钮经控制器调用内核并转运行中() {
    let (mut kern, id, approval) = waiting_kernel();
    let mut app = TaskCenterApp::new(&kern);
    let styled = StyledDocument::load(app.html().as_bytes(), VIEWPORT);
    let dom = styled.dom();
    let row = dom
        .descendants(dom.document())
        .find(|&node| dom.has_class(node, "row") && dom.attr(node, "data-task") == Some("T-1"))
        .expect("应当解析出任务行");
    let _row_text = node_text(dom, row);
    let approve = dom
        .descendants(row)
        .find(|&node| dom.attr(node, "data-action") == Some("approve"))
        .expect("待审批行必须有批准按钮");
    let reject = dom
        .descendants(row)
        .find(|&node| dom.attr(node, "data-action") == Some("reject"))
        .expect("待审批行必须有拒绝按钮");
    assert_eq!(dom.attr(approve, "data-approval"), Some("A-1"));
    assert_eq!(dom.attr(reject, "data-approval"), Some("A-1"));
    assert_eq!(dom.attr(approve, "data-task"), Some("T-1"));
    assert_eq!(hit_action(dom, approve), Some(UiAction::Approve { approval }));

    let before = app.html().to_string();
    let (x, y) = app.action_center("approve").expect("应当能算出批准按钮中心");
    let action = app.on_event(&mut kern, &Event::MouseDown { x, y });
    assert_eq!(action, Some(UiAction::Approve { approval }));
    assert_eq!(kern.task(id).unwrap().state, TaskState::Running);
    assert_ne!(before, app.html(), "无论成败都要整页重生成");
    assert!(app.view().detail.is_none(), "行内审批全程不应进入详情面板");
    assert!(app.html().contains("没有选中任务，详情暂不可用"));
    assert!(!app.html().contains("data-action=\"approve\""), "状态已改，按钮应消失");
}

#[test]
fn c8_命中拒绝按钮经控制器调用内核并转已失败() {
    let (mut kern, id, approval) = waiting_kernel();
    let mut app = TaskCenterApp::new(&kern);
    let (x, y) = app.action_center("reject").expect("应当能算出拒绝按钮中心");
    let action = app.on_event(&mut kern, &Event::MouseDown { x, y });
    assert_eq!(action, Some(UiAction::Reject { approval }));
    assert_eq!(kern.task(id).unwrap().state, TaskState::Failed);
    assert!(app.view().detail.is_none());
    assert!(!app.html().contains("data-action=\"reject\""));
}

// ── C-9：HTML 硬约束 ──────────────────────────────────────────────────

#[test]
fn c9_HTML无脚本外链资源且只用div() {
    let mut kern = kernel();
    let id = kern
        .create_task(
            PrincipalId::HUMAN,
            TaskSpec { name: "QA5<&\"name".to_string(), ..TaskSpec::default() },
        )
        .unwrap();
    kern.submit_task(PrincipalId::HUMAN, id).unwrap();
    let app = TaskCenterApp::new(&kern);
    let html = app.html();
    let lower = html.to_ascii_lowercase();
    assert!(!lower.contains("<script"), "{html}");
    assert!(!lower.contains("<link"), "{html}");
    assert!(!lower.contains("stylesheet"), "{html}");
    assert!(!lower.contains("src="), "{html}");
    assert!(!lower.contains("href="), "{html}");

    let styled = StyledDocument::load(html.as_bytes(), VIEWPORT);
    let dom = styled.dom();
    for node in dom.descendants(dom.document()) {
        let Some(tag) = dom.tag(node) else { continue };
        assert_eq!(tag, "div", "只允许块级 div：{tag}");
        let Some(element) = dom.element(node) else { continue };
        for (name, value) in &element.attrs {
            let value = value.to_ascii_lowercase();
            assert!(!value.contains("data:"), "属性 {name} 含 data: 资源");
            assert!(!value.contains("http:"), "属性 {name} 含 http: 资源");
            assert!(!value.contains("https:"), "属性 {name} 含 https: 资源");
        }
    }
    assert!(html.contains("display:inline-block;vertical-align:top"));
}

#[test]
fn c9_HTML不含禁用符号区段() {
    let mut kern = kernel();
    setup_three(&mut kern);
    let app = TaskCenterApp::new(&kern);
    let html = app.html();
    for ch in html.chars() {
        let code = ch as u32;
        assert!(
            !matches!(code, 0x25A0..=0x25FF | 0x2600..=0x26FF | 0x2713 | 0x2714 | 0x2717),
            "出现禁用符号 U+{code:04X}"
        );
    }
}

#[test]
fn c9_禁用元素不产生动作且不改页面() {
    let (mut kern, _, _) = waiting_kernel();
    let mut app = TaskCenterApp::new(&kern);
    let styled = StyledDocument::load(app.html().as_bytes(), VIEWPORT);
    let dom = styled.dom();
    let takeover = dom
        .descendants(dom.document())
        .find(|&node| dom.attr(node, "data-action") == Some("takeover"))
        .expect("禁用按钮仍应渲染");
    assert_eq!(dom.attr(takeover, "data-disabled"), Some("1"));
    assert_eq!(hit_action(dom, takeover), None);
    assert!(app.html().contains("人机接管在 M7 提供"));

    let before = app.html().to_string();
    let (x, y) = app.action_center("takeover").expect("应当能算出接管按钮中心");
    assert_eq!(app.on_event(&mut kern, &Event::MouseDown { x, y }), None);
    assert_eq!(before, app.html());
    assert_eq!(kern.task(TaskId(1)).unwrap().state, TaskState::WaitingApproval);
}

#[test]
fn c9_PNG基线入库且独立向量下渲染确定() {
    let path: PathBuf = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/snapshots/task_center.png");
    let baseline = fs::read(&path).unwrap_or_else(|_| panic!("PNG 基线缺失：{}", path.display()));
    assert!(baseline.len() > 1_024, "PNG 基线不应为空壳文件");
    assert_eq!(&baseline[..8], b"\x89PNG\r\n\x1a\n");

    let mut kern = kernel();
    setup_three(&mut kern);
    let app = TaskCenterApp::new(&kern);
    let first = app.canvas(&BitmapFont).to_png();
    let second = app.canvas(&BitmapFont).to_png();
    assert_eq!(first, second, "同一内核状态下渲染必须逐字节确定");
    assert_eq!(&first[..8], b"\x89PNG\r\n\x1a\n");
}
