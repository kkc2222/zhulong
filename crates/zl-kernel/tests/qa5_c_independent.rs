#![forbid(unsafe_code)]
#![allow(non_snake_case)]

//! QA5 独立验收：M5 批次 C 的 C-1 / C-2 / C-3 / C-10 / C-12、M3 零回退与 D-14。
//!
//! 全部向量由 QA 自行构造，不复用工程师测试里的页面、字体或断言样例。
//! 重点是对抗「无权审批零副作用」「模式切换不改状态」「Headless 与 GUI 同一字体画布相等」。

use std::fs;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use zl_engine::{Page, Viewport};
use zl_json::Value;
use zl_kernel::{FixedClock, Kernel, KernelConfig, TaskId, TaskSpec};
use zl_platform::path::path_to_file_url;
use zl_platform::WindowSet;
use zl_principal::{
    verify_approval, ApprovalId, ApprovalKind, ApprovalLog, ApprovalOutcome, ApprovalRequest,
    Capability, Denied, Grant, PrincipalId, PrincipalKind, Scope, TaskPolicy, TaskRef,
};
use zl_sched::StepContext;
use zl_task::{Action, Goal, Mode, NodeRef, Step, TaskState, TimelineKind};
use zl_text::{TextEngine, TrueTypeFont};

const VIEW: Viewport = Viewport { width: 317.0, height: 191.0 };

/// QA 自造页面：非白根底色 + 中英混排 + 嵌套块，刻意不同于工程师样例。
const QA5_HTML: &str = r#"<!doctype html><html><head><meta charset="utf-8"><style>
html{background:#e8eef7}body{margin:9px}
div.qa5-a{width:113px;height:47px;background:#1b3f8c;color:#ffffff}
div.qa5-b{display:inline-block;width:61px;height:29px;background:#c26019}
p.qa5-c{margin:5px;padding:3px;border:1px solid #123456}
</style></head><body><div class="qa5-a">QA5甲</div>
<div class="qa5-b">乙</div><p class="qa5-c">独立向量 Z</p></body></html>"#;

const OTHER_HTML: &str = r#"<html><head><style>html{background:#101820}</style></head>
<body><div style="width:53px;height:31px;background:#e0d0b0">丙</div></body></html>"#;

static NEXT_FILE: AtomicU64 = AtomicU64::new(1);

fn fixture_font() -> Arc<dyn TextEngine> {
    let bytes = include_bytes!("../../zl-text/tests/fixtures/tiny.ttf").to_vec();
    Arc::new(TrueTypeFont::from_bytes(bytes).expect("入库夹具字体应当能加载"))
}

fn kernel() -> Kernel {
    Kernel::with_config_and_clock(
        KernelConfig { nominal_viewport: VIEW, ..KernelConfig::default() },
        Arc::new(FixedClock::new(2_024)),
    )
}

fn step(actions: Vec<Action>) -> Step {
    Step { seq: 91, actions, template: None }
}

fn human_task(kernel: &mut Kernel, name: &str, mode: Mode) -> TaskId {
    kernel
        .create_task(
            PrincipalId::HUMAN,
            TaskSpec { name: name.to_string(), mode, ..TaskSpec::default() },
        )
        .expect("人主体有全部能力")
}

fn dom_snapshot(kernel: &Kernel, id: TaskId, doc: zl_task::DocId) -> String {
    format!("{:?}", kernel.document(id, doc).expect("文档应当存在").styled().dom())
}

// ── C-1：夹具字体 + 非白根底色下的内核画布逐像素相等 ───────────────────

#[test]
fn c1_夹具字体下GUI与Headless内核画布逐像素相等() {
    // Arrange：两条路径共用同一个 tiny.ttf 引擎、同一页面字节、同一视口。
    let font = fixture_font();
    let mut kern = kernel();
    kern.set_text_engine(Arc::clone(&font));
    let id = human_task(&mut kern, "QA5像素对照", Mode::Headless);
    let doc = kern
        .attach_document(PrincipalId::HUMAN, id, "http://qa5.invalid/own", QA5_HTML.as_bytes())
        .expect("挂载页面");
    kern.submit_task(PrincipalId::HUMAN, id).expect("提交");

    // Act：Headless 走 run_step → ensure_layout → paint。
    kern.run_step(PrincipalId::HUMAN, id, step(vec![Action::Screenshot]))
        .expect("截图步应当成功");
    let headless = (**kern.document(id, doc).unwrap().frame().unwrap()).clone();
    // Act：GUI 走 Page::load → Page::paint。
    let page = Page::load(QA5_HTML.as_bytes(), VIEW, font.as_ref());
    let gui = kern.headless().paint_gui(&page);

    // Assert：PNG 字节与每一个像素都相等（容差 0）。
    assert_eq!(headless.width(), VIEW.width as usize);
    assert_eq!(headless.height(), VIEW.height as usize);
    assert_eq!(headless.to_png(), gui.to_png(), "to_png 字节必须相同");
    for y in 0..headless.height() {
        for x in 0..headless.width() {
            assert_eq!(headless.get(x, y), gui.get(x, y), "像素 ({x},{y}) 不一致");
        }
    }
    // 独立向量确实覆盖到了非白底色，避免「两边都是白画布」的假阳性。
    assert_ne!(headless.get(0, 0).r, 1.0, "根底色应当被写入画布");
}

// ── C-2：始终布局、按需绘制、11 个入口 ────────────────────────────────

#[test]
fn c2_两份文档只布局不绘制且导出无帧产物() {
    let mut kern = kernel();
    let id = human_task(&mut kern, "QA5双文档", Mode::Headless);
    let first = kern.attach_document(PrincipalId::HUMAN, id, "a", QA5_HTML.as_bytes()).unwrap();
    let second = kern.attach_document(PrincipalId::HUMAN, id, "b", OTHER_HTML.as_bytes()).unwrap();
    kern.submit_task(PrincipalId::HUMAN, id).unwrap();
    kern.run_step(PrincipalId::HUMAN, id, step(vec![Action::Wait { ms: 0 }]))
        .expect("布局步应当成功");

    for doc in [first, second] {
        let view = kern.document(id, doc).unwrap();
        assert!(view.layout().is_some(), "Headless 始终要有布局树");
        assert!(view.frame().is_none(), "未请求截图不得有帧");
    }
    let bundle = kern.export_task(id).unwrap();
    assert!(
        bundle.files.iter().all(|file| !file.path.contains("frame-")),
        "布局-only 导出不应出现帧产物：{:?}",
        bundle.files.iter().map(|f| &f.path).collect::<Vec<_>>()
    );
    assert!(bundle.files.iter().any(|file| file.path.contains("layout-")));
}

#[test]
fn c2_十一个内核入口全部可调用() {
    let mut kern = kernel();
    let ai = kern.create_principal(PrincipalKind::Ai, "QA5助手");
    kern.grant(
        ai,
        Grant {
            caps: vec![Capability::CreateTask, Capability::ElevateMode],
            scope: Scope::OwnTask,
        },
    );
    let id = kern.create_task(
        ai,
        TaskSpec {
            name: "QA5十一入口".to_string(),
            goal: Goal::Driven,
            principal: ai,
            ..TaskSpec::default()
        },
    )
    .unwrap();
    kern.attach_document(ai, id, "qa5", QA5_HTML.as_bytes()).unwrap();
    kern.submit_task(ai, id).unwrap();
    let report = kern.run_step(ai, id, step(vec![Action::Wait { ms: 0 }])).unwrap();
    assert_eq!(report.task, id);
    // 暂停 / 恢复必须在进入待审批之前做：WaitingApproval 不允许 Pause。
    kern.pause_task(PrincipalId::HUMAN, id).unwrap();
    kern.resume_task(PrincipalId::HUMAN, id).unwrap();
    let approval = kern.request_approval(ai, id, ApprovalKind::Submit, "QA5动作").unwrap();
    // 无权 AI 的裁决必须被拒且不写记录，但入口本身可用。
    assert!(kern.decide(ai, approval, ApprovalOutcome::Approved).is_err());
    assert_eq!(kern.switch_mode(ai, id, Mode::Headless).unwrap(), Mode::Headless);
    assert!(kern.task(id).is_some());
    assert_eq!(kern.tasks(&Default::default()).len(), 1);
    assert!(kern.export_task(id).is_ok());
    assert!(matches!(kern.pump(Duration::ZERO), zl_kernel::KernelEvent::Idle | zl_kernel::KernelEvent::Task { .. }));
}

// ── C-3：一个任务两文档、调度节点一致、无跨节点拆分 ───────────────────

fn node_label(node: NodeRef) -> &'static str {
    // 穷尽匹配：若将来新增 Remote 变体，本测试文件直接编译失败。
    match node {
        NodeRef::Local => "Local",
    }
}

#[test]
fn c3_两个文档共享同一节点且调度记录一致() {
    let mut kern = kernel();
    let id = human_task(&mut kern, "QA5节点", Mode::Headless);
    kern.attach_document(PrincipalId::HUMAN, id, "d1", QA5_HTML.as_bytes()).unwrap();
    kern.attach_document(PrincipalId::HUMAN, id, "d2", OTHER_HTML.as_bytes()).unwrap();
    kern.submit_task(PrincipalId::HUMAN, id).unwrap();
    kern.run_step(PrincipalId::HUMAN, id, step(vec![Action::Wait { ms: 0 }])).unwrap();

    let view = kern.task(id).unwrap();
    let label = node_label(view.node);
    assert_eq!(label, "Local");
    let scheduled: Vec<_> = view
        .task
        .timeline
        .events()
        .iter()
        .filter(|event| event.kind == TimelineKind::Scheduled)
        .collect();
    assert!(!scheduled.is_empty(), "应当有调度事件");
    for event in scheduled {
        assert_eq!(event.data.get("node"), Some(&Value::String(label.to_string())));
    }
    assert_eq!(view.task.documents.len(), 2, "一个任务应当挂住两份文档");
}

// ── C-10：模式切换 ────────────────────────────────────────────────────

#[test]
fn c10_九种有序切换均不改状态且DOM逐字节一致() {
    let pairs = [
        (Mode::Gui, Mode::Headless),
        (Mode::Gui, Mode::Semantic),
        (Mode::Headless, Mode::Gui),
        (Mode::Headless, Mode::Semantic),
        (Mode::Semantic, Mode::Gui),
        (Mode::Semantic, Mode::Headless),
        (Mode::Gui, Mode::Gui),
        (Mode::Headless, Mode::Headless),
        (Mode::Semantic, Mode::Semantic),
    ];
    for (index, (from, to)) in pairs.into_iter().enumerate() {
        let mut kern = kernel();
        let id = human_task(&mut kern, &format!("QA5切换{index}"), from);
        let doc = kern.attach_document(PrincipalId::HUMAN, id, "qa5", QA5_HTML.as_bytes()).unwrap();
        kern.submit_task(PrincipalId::HUMAN, id).unwrap();
        kern.run_step(PrincipalId::HUMAN, id, step(vec![Action::Wait { ms: 0 }])).unwrap();
        let before_state = kern.task(id).unwrap().state;
        let before_dom = dom_snapshot(&kern, id, doc);
        let events_before = kern.task(id).unwrap().task.timeline.len();

        assert_eq!(kern.switch_mode(PrincipalId::HUMAN, id, to).unwrap(), to);

        let view = kern.task(id).unwrap();
        assert_eq!(view.state, before_state, "{from:?}→{to:?} 改变了状态");
        assert_eq!(view.mode, to);
        assert_eq!(dom_snapshot(&kern, id, doc), before_dom, "{from:?}→{to:?} 触碰了 DOM");
        assert_eq!(view.task.timeline.len(), events_before + 1);
        let event = view.task.timeline.events().last().unwrap();
        assert_eq!(event.kind, TimelineKind::ModeChanged);
        assert_eq!(event.data.get("by"), Some(&Value::Int(i64::from(PrincipalId::HUMAN.get()))));
        assert_eq!(event.data.get("from"), Some(&Value::String(from.label().to_string())));
        assert_eq!(event.data.get("to"), Some(&Value::String(to.label().to_string())));
    }
}

#[test]
fn c10_步中切换被拒且不改状态不留痕() {
    let mut kern = kernel();
    let id = human_task(&mut kern, "QA5步中", Mode::Headless);
    let doc = kern.attach_document(PrincipalId::HUMAN, id, "qa5", QA5_HTML.as_bytes()).unwrap();
    kern.submit_task(PrincipalId::HUMAN, id).unwrap();
    kern.run_step(PrincipalId::HUMAN, id, step(vec![Action::Wait { ms: 0 }])).unwrap();

    let before_state = kern.task(id).unwrap().state;
    let before_dom = dom_snapshot(&kern, id, doc);
    let before_events = kern.task(id).unwrap().task.timeline.len();
    kern.task_mut(id).unwrap().step_in_progress = true;
    let error = kern.switch_mode(PrincipalId::HUMAN, id, Mode::Semantic).unwrap_err();
    assert!(error.to_string().contains("步"), "{error}");
    kern.task_mut(id).unwrap().step_in_progress = false;

    let view = kern.task(id).unwrap();
    assert_eq!(view.state, before_state);
    assert_eq!(view.mode, Mode::Headless);
    assert_eq!(dom_snapshot(&kern, id, doc), before_dom);
    assert_eq!(view.task.timeline.len(), before_events, "被拒的切换不该留时间线");
}

#[test]
fn c10_AI与程序的策略允许和拒绝四条路径() {
    // AI：策略 Deny + 有授权 → 拒绝。
    let mut kern = kernel();
    let ai = kern.create_principal(PrincipalKind::Ai, "QA5受限AI");
    kern.grant(
        ai,
        Grant { caps: vec![Capability::CreateTask, Capability::ElevateMode], scope: Scope::OwnTask },
    );
    let denied = kern
        .create_task(
            ai,
            TaskSpec {
                name: "QA5拒绝AI".to_string(),
                principal: ai,
                policy: TaskPolicy { elevation: zl_principal::ElevationPolicy::Deny, ..TaskPolicy::default() },
                ..TaskSpec::default()
            },
        )
        .unwrap();
    let error = kern.switch_mode(ai, denied, Mode::Semantic).unwrap_err();
    assert!(error.to_string().contains("策略") || error.to_string().contains("无权"), "{error}");
    assert_eq!(kern.task(denied).unwrap().mode, Mode::Gui);

    // AI：策略 Auto + 显式授权 → 允许。
    let allowed_ai = kern
        .create_task(ai, TaskSpec { name: "QA5允许AI".to_string(), principal: ai, ..TaskSpec::default() })
        .unwrap();
    assert_eq!(kern.switch_mode(ai, allowed_ai, Mode::Headless).unwrap(), Mode::Headless);

    // 程序：无 ElevateMode 授权 → 拒绝。
    let program = kern.create_principal(PrincipalKind::Program, "QA5裸程序");
    kern.grant(program, Grant { caps: vec![Capability::CreateTask], scope: Scope::OwnTask });
    let denied_program = kern
        .create_task(
            program,
            TaskSpec { name: "QA5拒绝程序".to_string(), principal: program, ..TaskSpec::default() },
        )
        .unwrap();
    assert!(kern.switch_mode(program, denied_program, Mode::Headless).is_err());
    assert_eq!(kern.task(denied_program).unwrap().mode, Mode::Gui);

    // 程序：显式授权 → 允许。
    kern.grant(program, Grant { caps: vec![Capability::ElevateMode], scope: Scope::OwnTask });
    assert_eq!(kern.switch_mode(program, denied_program, Mode::Headless).unwrap(), Mode::Headless);
}

// ── C-12：审批人鉴权在写记录之前，零副作用 ────────────────────────────

fn waiting_task(kern: &mut Kernel, kind: ApprovalKind) -> (TaskId, ApprovalId) {
    let id = human_task(kern, "QA5待审批", Mode::Gui);
    kern.submit_task(PrincipalId::HUMAN, id).unwrap();
    kern.run_step(PrincipalId::HUMAN, id, step(vec![Action::Wait { ms: 0 }])).unwrap();
    let approval = kern.request_approval(PrincipalId::HUMAN, id, kind, "QA5副作用动作").unwrap();
    (id, approval)
}

fn assert_no_side_effect(kern: &Kernel, id: TaskId, approval: ApprovalId, before: &(String, String, String)) {
    assert_eq!(format!("{:?}", kern.approval_log()), before.0, "审批日志被无权调用写入");
    assert_eq!(format!("{:?}", kern.task(id).unwrap().task), before.1, "任务状态或时间线被无权调用改动");
    assert_eq!(
        zl_json::to_string(&kern.export_task(id).unwrap().manifest),
        before.2,
        "导出清单被无权调用改动"
    );
    assert_eq!(kern.pending_approval(id), Some(approval), "待审批被无权调用消费");
    assert_eq!(kern.approvals_of(id), vec![approval]);
    let request = kern.approval_log();
    assert!(verify_approval(request, &TaskRef(format!("T-{}", id.0)), "QA5副作用动作", &[]).is_err());
}

#[test]
fn c12_无权程序批准时审批日志任务状态与导出全量不变() {
    let mut kern = kernel();
    let (id, approval) = waiting_task(&mut kern, ApprovalKind::Purchase);
    let outsider = kern.create_principal(PrincipalKind::Program, "QA5局外程序");
    let before = (
        format!("{:?}", kern.approval_log()),
        format!("{:?}", kern.task(id).unwrap().task),
        zl_json::to_string(&kern.export_task(id).unwrap().manifest),
    );

    let result = catch_unwind(AssertUnwindSafe(|| {
        kern.decide(outsider, approval, ApprovalOutcome::Approved)
    }));
    let error = result.expect("无权审批不得 panic").expect_err("无权审批应当失败");
    let text = error.to_string();
    assert!(text.contains("无权") || text.contains("审批"), "{text}");
    assert!(text.contains("QA5局外程序") || text.contains("主体"), "{text}");
    assert!(!text.contains("DenyReason") && !text.contains("Capability"), "{text}");
    assert_no_side_effect(&kern, id, approval, &before);

    // 有权主体随后批准：记录裁决者、状态转 Running、动作只生效一次。
    kern.decide(PrincipalId::HUMAN, approval, ApprovalOutcome::Approved).unwrap();
    let record = kern.approval_log().record(approval).unwrap();
    assert_eq!(record.decided_by, PrincipalId::HUMAN);
    assert_eq!(kern.task(id).unwrap().state, TaskState::Running);
    assert!(kern.decide(PrincipalId::HUMAN, approval, ApprovalOutcome::Approved).is_err());
}

#[test]
fn c12_只授予另一类副作用能力仍不得批准() {
    let mut kern = kernel();
    let (id, approval) = waiting_task(&mut kern, ApprovalKind::Submit);
    let holder = kern.create_principal(PrincipalKind::Program, "QA5越权程序");
    kern.grant(
        holder,
        Grant {
            caps: vec![Capability::SideEffect(ApprovalKind::Purchase)],
            scope: Scope::OwnTask,
        },
    );
    let before = (
        format!("{:?}", kern.approval_log()),
        format!("{:?}", kern.task(id).unwrap().task),
        zl_json::to_string(&kern.export_task(id).unwrap().manifest),
    );
    let error = kern.decide(holder, approval, ApprovalOutcome::Approved).unwrap_err();
    assert!(error.to_string().contains("无权"), "{}", error);
    assert_no_side_effect(&kern, id, approval, &before);
}

#[test]
fn c12_需要审批的主体也不能直接裁决() {
    let mut kern = kernel();
    let (id, approval) = waiting_task(&mut kern, ApprovalKind::Delete);
    let ai = kern.create_principal(PrincipalKind::Ai, "QA5AI审批员");
    let before = format!("{:?}", kern.approval_log());
    let error = kern.decide(ai, approval, ApprovalOutcome::Approved).unwrap_err();
    assert!(error.to_string().contains("需要审批"), "{error}");
    assert_eq!(format!("{:?}", kern.approval_log()), before);
    assert_eq!(kern.task(id).unwrap().state, TaskState::WaitingApproval);
}

#[test]
fn c12_已验收审批签名保持可用() {
    // A9/A10 零回退：两个签名一字不改，仍可按原形态调用。
    let mut log = ApprovalLog::default();
    let id = log.request(ApprovalRequest {
        id: ApprovalId(0),
        task: TaskRef("T-77".to_string()),
        kind: ApprovalKind::Send,
        action: "QA5动作".to_string(),
        requested_by: PrincipalId::HUMAN,
    });
    log.decide(id, ApprovalOutcome::Approved, PrincipalId::HUMAN, 4_096).unwrap();
    let record = log.record(id).unwrap();
    assert_eq!(record.decided_by, PrincipalId::HUMAN);
    assert_eq!(record.decided_at_ms, 4_096);
    assert!(verify_approval(&log, &TaskRef("T-77".to_string()), "QA5动作", &[]).is_ok());
    assert_eq!(
        verify_approval(&log, &TaskRef("T-77".to_string()), "QA5动作", &["QA5动作".to_string()]),
        Err(Denied::AlreadyExecuted)
    );
    let _ = log;
}

// ── M3 既有 API 零回退 ────────────────────────────────────────────────

#[test]
fn m3_既有主体时钟上下文与加载API仍可用() {
    let mut kern = Kernel::with_clock(Arc::new(FixedClock::new(12_345)));
    assert_eq!(kern.human().id, PrincipalId::HUMAN);
    assert_eq!(kern.now_ms(), 12_345);

    let ai = kern.register_principal(PrincipalKind::Ai, "QA5旧主体");
    assert_eq!(kern.principal(ai.id).unwrap().name, "QA5旧主体");
    assert_eq!(kern.principal_kind(ai.id), PrincipalKind::Ai);

    let mut path = PathBuf::from(std::env::temp_dir());
    path.push(format!("qa5-m3-{}-{}.html", std::process::id(), NEXT_FILE.fetch_add(1, Ordering::Relaxed)));
    let body = "<p>QA5旧加载路径</p>";
    fs::write(&path, body).expect("临时页面应当能写入");
    let url = path_to_file_url(&path).expect("绝对路径应当能转成 file URL");
    let context = kern.create_context(&kern.human(), "QA5上下文").expect("应当能建上下文");
    let loaded = kern.load(context, &url).expect("应当能加载");
    assert_eq!(loaded.bytes, body.as_bytes());
    assert!(loaded.is_html());

    kern.set_clock(Arc::new(FixedClock::new(99_999)));
    assert_eq!(kern.now_ms(), 99_999);
    let shared = kern.context(context).unwrap();
    assert_eq!(shared.lock().unwrap().now_ms(), 99_999);
    drop(shared);

    kern.destroy_context(context).unwrap();
    assert!(kern.context(context).is_none());
    assert!(kern.load(context, &url).is_err());
    let _ = fs::remove_file(&path);
}

// ── D-14：依赖方向不反转 ──────────────────────────────────────────────

fn requires_step_context<T: StepContext>() {}

#[test]
fn d14_Kernel实现StepContext且zl_sched不依赖zl_kernel() {
    requires_step_context::<Kernel>();
    let sched_toml = include_str!("../../zl-sched/Cargo.toml");
    assert!(!sched_toml.contains("zl-kernel"), "zl-sched 不得反向依赖 zl-kernel");
    let kernel_toml = include_str!("../../zl-kernel/Cargo.toml");
    assert!(kernel_toml.contains("zl-sched.workspace = true"));
}

// ── C-11：软验收（需要桌面会话，必须默认忽略） ────────────────────────

#[test]
#[ignore = "需要桌面会话；M5 完成判定不依赖 E15"]
fn c11_多窗口轮询与十六点抽样() {
    let mut kern = kernel();
    let id = human_task(&mut kern, "QA5抽样", Mode::Headless);
    let doc = kern.attach_document(PrincipalId::HUMAN, id, "qa5", QA5_HTML.as_bytes()).unwrap();
    kern.submit_task(PrincipalId::HUMAN, id).unwrap();
    kern.run_step(PrincipalId::HUMAN, id, step(vec![Action::Screenshot])).unwrap();
    let frame = (**kern.document(id, doc).unwrap().frame().unwrap()).clone();

    let mut set = WindowSet::new();
    let Ok(first) = set.open("QA5甲", VIEW.width as u32, VIEW.height as u32) else { return };
    let Ok(second) = set.open("QA5乙", VIEW.width as u32, VIEW.height as u32) else { return };
    assert_eq!(set.len(), 2);
    for key in [first, second] {
        set.window_mut(key).unwrap().present(&frame);
    }
    let samples: [(usize, usize); 16] = [
        (0, 0), (10, 0), (50, 0), (100, 0),
        (0, 10), (30, 10), (60, 10), (150, 10),
        (0, 50), (40, 50), (90, 50), (200, 50),
        (0, 100), (80, 100), (150, 150), (300, 180),
    ];
    for (x, y) in samples {
        if let Some([r, g, b]) = set.window(first).unwrap().read_pixel(x as u32, y as u32) {
            let color = frame.get(x, y);
            assert_eq!(
                [r, g, b],
                [
                    (color.r * 255.0).round() as u8,
                    (color.g * 255.0).round() as u8,
                    (color.b * 255.0).round() as u8,
                ],
                "抽样点 ({x},{y}) 不一致"
            );
        }
    }
    for _ in 0..3 {
        if let Some((key, _event)) = set.poll_any(Duration::from_millis(1)) {
            assert!(key == first || key == second, "事件来源必须是已打开窗口");
        }
    }
    assert!(set.close(first));
    assert!(set.close(second));
}
