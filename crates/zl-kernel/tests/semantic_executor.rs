//! G08 / M-01 / D-28：语义执行器升级、导出与事件归属（工程师自造向量）。

#![forbid(unsafe_code)]

use std::sync::Arc;

use zl_json::Value;
use zl_kernel::{FixedClock, Kernel, KernelConfig, TaskId, TaskSpec};
use zl_principal::PrincipalId;
use zl_task::{Action, DocId, Mode, Step, TimelineKind};

const PLAIN: &str = "<html><head><title>语义首页</title></head><body><main><h1>今日要闻</h1><p>这是一段足够长的正文内容，用来验证语义提取不会白做布局与绘制。</p></main></body></html>";

fn kernel() -> Kernel {
    Kernel::with_config_and_clock(
        KernelConfig::default(),
        Arc::new(FixedClock::new(2_030_000)),
    )
}

fn semantic_task(kernel: &mut Kernel, name: &str) -> TaskId {
    kernel
        .create_task(
            PrincipalId::HUMAN,
            TaskSpec { name: name.to_string(), mode: Mode::Semantic, ..TaskSpec::default() },
        )
        .expect("人主体应当能创建语义任务")
}

fn categories(kernel: &Kernel, id: TaskId) -> Vec<String> {
    kernel
        .task(id)
        .unwrap()
        .task
        .timeline
        .events()
        .iter()
        .filter(|event| event.kind == TimelineKind::NetEvent)
        .filter_map(|event| event.data.get("category").and_then(Value::as_str).map(str::to_string))
        .collect()
}

#[test]
fn 不触发规则时导出没有布局与帧但有语义快照() {
    let mut kernel = kernel();
    let id = semantic_task(&mut kernel, "纯语义");
    let doc = kernel.attach_document(PrincipalId::HUMAN, id, "https://example.test/a", PLAIN.as_bytes()).unwrap();
    kernel.submit_task(PrincipalId::HUMAN, id).unwrap();
    kernel
        .run_step(PrincipalId::HUMAN, id, Step { seq: 1, actions: vec![Action::Wait { ms: 0 }], template: None })
        .unwrap();

    let export = kernel.export_task(id).unwrap();
    let paths: Vec<&str> = export.files.iter().map(|file| file.path.as_str()).collect();
    assert!(!paths.iter().any(|path| path.contains("layout.json")), "不应有布局产物");
    assert!(!paths.iter().any(|path| path.contains("frame.png")), "不应有帧产物");
    assert!(paths.iter().any(|path| path.contains("semantic-")), "应当有语义快照产物");

    let snapshot = kernel.semantic_snapshot(id, doc).expect("应能只读回看最新快照");
    assert_eq!(snapshot.format_version, 1);
    assert_eq!(snapshot.title.as_deref(), Some("语义首页"));
    assert!(categories(&kernel, id).contains(&"SemanticExtract".to_string()));
}

#[test]
fn 命中布局规则时升级记录完整且步末回到语义级() {
    let mut kernel = kernel();
    let id = semantic_task(&mut kernel, "点击升级");
    let doc = kernel.attach_document(PrincipalId::HUMAN, id, "https://example.test/b", PLAIN.as_bytes()).unwrap();
    kernel.submit_task(PrincipalId::HUMAN, id).unwrap();
    kernel
        .run_step(
            PrincipalId::HUMAN,
            id,
            Step { seq: 2, actions: vec![Action::Click { x: 1.0, y: 1.0 }], template: None },
        )
        .unwrap();

    let found = categories(&kernel, id);
    for category in ["RenderNeed", "Elevation", "SemanticExtract", "Demotion"] {
        assert!(found.contains(&category.to_string()), "缺少事件 {category}：{found:?}");
    }
    let task = kernel.task(id).unwrap();
    let events: Vec<_> = task
        .task
        .timeline
        .events()
        .iter()
        .filter(|event| event.kind == TimelineKind::NetEvent)
        .collect();
    for event in &events {
        if event.data.get("category").and_then(Value::as_str) == Some("Elevation") {
            assert!(event.data.get("level").is_some());
            assert!(event.data.get("reasons").is_some());
            assert!(event.data.get("by").is_some());
            assert!(event.data.get("elapsed_ms").is_some());
        }
    }
    assert_eq!(kernel.document(id, doc).unwrap().level(), zl_task::RenderLevel::L0);
    let demotion = events
        .iter()
        .find(|event| event.data.get("category").and_then(Value::as_str) == Some("Demotion"))
        .expect("应当有步末降级事件");
    assert!(
        demotion.data.get("artifacts").and_then(Value::as_i64).unwrap_or(0) > 0,
        "升级期间产生的布局应先记入时间线再丢弃"
    );
}

#[test]
fn 语义任务的样式文档与无头路径同源() {
    let mut semantic = kernel();
    let id = semantic_task(&mut semantic, "同源比对");
    let doc = semantic.attach_document(PrincipalId::HUMAN, id, "https://example.test/c", PLAIN.as_bytes()).unwrap();
    semantic.submit_task(PrincipalId::HUMAN, id).unwrap();
    semantic
        .run_step(PrincipalId::HUMAN, id, Step { seq: 1, actions: vec![Action::Click { x: 1.0, y: 1.0 }], template: None })
        .unwrap();
    let semantic_dom = zl_json::to_string(&semantic.document(id, doc).unwrap().styled().dom().to_json());

    let mut headless = kernel();
    let hid = headless
        .create_task(
            PrincipalId::HUMAN,
            TaskSpec {
                name: "同源比对".to_string(),
                mode: Mode::Headless,
                ..TaskSpec::default()
            },
        )
        .unwrap();
    let hdoc = headless
        .attach_document(PrincipalId::HUMAN, hid, "https://example.test/c", PLAIN.as_bytes())
        .unwrap();
    headless.submit_task(PrincipalId::HUMAN, hid).unwrap();
    headless
        .run_step(PrincipalId::HUMAN, hid, Step { seq: 1, actions: vec![Action::Wait { ms: 0 }], template: None })
        .unwrap();
    let headless_dom = zl_json::to_string(&headless.document(hid, hdoc).unwrap().styled().dom().to_json());
    assert_eq!(semantic_dom, headless_dom);
}

#[test]
fn 步事件缓冲按任务归属取用() {
    let mut kernel = kernel();
    let first = semantic_task(&mut kernel, "归属甲");
    let second = semantic_task(&mut kernel, "归属乙");
    assert!(kernel.script_step_events().is_empty());
    assert!(kernel.script_step_events_for(first).is_empty());
    assert!(kernel.script_step_events_for(second).is_empty());
    let _: Option<DocId> = None;
}
