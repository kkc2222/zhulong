//! QA 独立对抗向量：语义执行器全链、事件归属、拒绝策略与人接管（G08/G09、D-26、D-28、K-A1/A2/A6）。
//!
//! HTML、任务名、API 名与交错顺序均由 QA 自造；不复用工程师的执行器样例。

#![forbid(unsafe_code)]

use std::fs;
use std::path::PathBuf;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use zl_ipc::frame::Frame;
use zl_ipc::transport::{accept_handshake, Transport};
use zl_ipc::{Endpoint, Hello, IpcError, MessageKind};
use zl_json::{to_string as json_string, Value};
use zl_kernel::{
    FixedClock, Kernel, KernelConfig, Mode, SemanticExecutor, TaskId, TaskSpec,
};
use zl_principal::{ElevationPolicy, PrincipalId, TaskPolicy};
use zl_task::{Action, Goal, Step, StepEvent, TaskState, TimelineKind, Trigger};

const QA_HTML: &str = concat!(
    "<title>QA 航班快照</title><main><h1>夜间航班</h1>",
    "<p>这段正文用于验证语义快照的执行器全链与导出产物，长度足够触发规则提取。</p>",
    "<section id='qa-chart'>图表占位</section></main>"
);

/// D-21 的完整文档入口与 Headless 默认解析天然不同； parity 向量改用显式完整文档。
const QA_HTML_FULL: &str = concat!(
    "<html><head><title>QA 航班快照</title></head><body><main><h1>夜间航班</h1>",
    "<p>这段正文用于验证升级后与无头路径的文档逐字节一致。</p>",
    "<section id='qa-chart'>图表占位</section></main></body></html>"
);

fn kernel(data_root: Option<PathBuf>) -> Kernel {
    let cfg = KernelConfig { data_root, ..KernelConfig::default() };
    Kernel::with_config_and_clock(cfg, Arc::new(FixedClock::new(2_070_000)))
}

fn semantic_task(k: &mut Kernel, name: &str) -> TaskId {
    k.create_task(
        PrincipalId::HUMAN,
        TaskSpec { name: name.to_string(), mode: Mode::Semantic, ..TaskSpec::default() },
    )
    .expect("人主体应当能建语义任务")
}

fn categories(k: &Kernel, id: TaskId) -> Vec<String> {
    k.task(id)
        .unwrap()
        .task
        .timeline
        .events()
        .iter()
        .filter(|event| event.kind == TimelineKind::NetEvent)
        .filter_map(|event| event.data.get("category").and_then(Value::as_str).map(str::to_string))
        .collect()
}

fn timeline_events(k: &Kernel, id: TaskId, category: &str) -> Vec<Value> {
    k.task(id)
        .unwrap()
        .task
        .timeline
        .events()
        .iter()
        .filter(|event| event.data.get("category").and_then(Value::as_str) == Some(category))
        .map(|event| event.data.clone())
        .collect()
}

fn isolated_root(label: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("zhulong-qa-m7-exec-{}-{}", std::process::id(), label));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    std::env::set_var("ZHULONG_DATA_DIR", &root);
    root
}

#[test]
fn 步前判定升级执行步末降级全链且升级记录四要素齐备() {
    let mut k = kernel(None);
    let id = semantic_task(&mut k, "QA全链");
    let doc = k.attach_document(PrincipalId::HUMAN, id, "https://qa.example.test/chain", QA_HTML.as_bytes()).unwrap();
    k.submit_task(PrincipalId::HUMAN, id).unwrap();
    k.run_step(
        PrincipalId::HUMAN, id,
        Step { seq: 3, actions: vec![Action::Click { x: 8.0, y: 9.0 }], template: None },
    )
    .unwrap();

    let found = categories(&k, id);
    for category in ["RenderNeed", "Elevation", "SemanticExtract", "Demotion"] {
        assert!(found.contains(&category.to_string()), "缺少事件 {category}：{found:?}");
    }
    let elevation = timeline_events(&k, id, "Elevation");
    assert_eq!(elevation.len(), 1);
    let entry = &elevation[0];
    for field in ["level", "reasons", "by", "elapsed_ms"] {
        assert!(entry.get(field).is_some(), "升级记录缺少 {field}：{entry:?}");
    }
    assert_eq!(entry.get("level").and_then(Value::as_str), Some("布局级"));
    assert_eq!(entry.get("by").and_then(Value::as_str), Some("render_need"));
    let reasons = entry.get("reasons").and_then(Value::as_array).expect("原因应是数组");
    assert!(
        reasons.iter().any(|reason| reason.as_str().is_some_and(|text| text.contains("R-L1-b") && text.contains("click"))),
        "升级记录必须含原因码与触发者：{reasons:?}"
    );

    let extraction = timeline_events(&k, id, "SemanticExtract");
    assert_eq!(extraction.len(), 1);
    let snapshot_id = extraction[0].get("snapshot_id").and_then(Value::as_str).unwrap();
    let revision = k.semantic_snapshot(id, doc).unwrap().doc.revision;
    assert_eq!(snapshot_id, &format!("snap-{}-r{revision}-s3", id.0), "快照编号应可复现");
    assert_eq!(extraction[0].get("viewport").and_then(Value::as_str), Some("1280x800"));

    assert_eq!(k.document(id, doc).unwrap().level(), zl_task::RenderLevel::L0, "步末必须降级");
    let export = k.export_task(id).unwrap();
    let paths: Vec<&str> = export.files.iter().map(|file| file.path.as_str()).collect();
    assert!(paths.iter().any(|path| path.contains("semantic")), "应有语义快照产物：{paths:?}");
    assert!(!paths.iter().any(|path| path.contains("layout.json")), "步末降级后不应导出布局树");
    assert!(!paths.iter().any(|path| path.contains("frame.png")), "步末降级后不应导出帧位图");
}

#[test]
fn 不触发规则的页面只导出语义快照没有任何布局帧产物() {
    let mut k = kernel(None);
    let id = semantic_task(&mut k, "QA无布局");
    k.attach_document(PrincipalId::HUMAN, id, "https://qa.example.test/plain", QA_HTML.as_bytes()).unwrap();
    k.submit_task(PrincipalId::HUMAN, id).unwrap();
    k.run_step(PrincipalId::HUMAN, id, Step { seq: 1, actions: vec![Action::Wait { ms: 0 }], template: None }).unwrap();

    let found = categories(&k, id);
    assert!(!found.iter().any(|category| category == "Elevation"), "不该白做布局");
    let export = k.export_task(id).unwrap();
    let paths: Vec<&str> = export.files.iter().map(|file| file.path.as_str()).collect();
    assert!(!paths.iter().any(|path| path.contains("layout.json") || path.contains("frame.png")));
    assert!(paths.iter().any(|path| path.contains("semantic")));
}

#[test]
fn 升级后与无头执行得到同一个文档快照() {
    let mut semantic = kernel(None);
    let sid = semantic_task(&mut semantic, "QA同源语义");
    let sdoc = semantic.attach_document(PrincipalId::HUMAN, sid, "https://qa.example.test/parity", QA_HTML_FULL.as_bytes()).unwrap();
    semantic.submit_task(PrincipalId::HUMAN, sid).unwrap();
    semantic.run_step(
        PrincipalId::HUMAN, sid, Step { seq: 2, actions: vec![Action::Hover { x: 1.0, y: 2.0 }], template: None },
    ).unwrap();

    let mut headless = kernel(None);
    let hid = headless.create_task(
        PrincipalId::HUMAN,
        TaskSpec { name: "QA同源无头".to_string(), mode: Mode::Headless, ..TaskSpec::default() },
    ).unwrap();
    let hdoc = headless.attach_document(PrincipalId::HUMAN, hid, "https://qa.example.test/parity", QA_HTML_FULL.as_bytes()).unwrap();
    headless.submit_task(PrincipalId::HUMAN, hid).unwrap();
    headless.run_step(
        PrincipalId::HUMAN, hid, Step { seq: 2, actions: vec![Action::Hover { x: 1.0, y: 2.0 }], template: None },
    ).unwrap();

    assert_eq!(
        json_string(&semantic.document(sid, sdoc).unwrap().styled().dom().to_json()),
        json_string(&headless.document(hid, hdoc).unwrap().styled().dom().to_json()),
        "升级后的语义任务文档必须与无头路径逐字节一致"
    );
}

/// QA 自造的内存传输：两端各一个通道，帧按收发方向传递。
struct Wire {
    incoming: Arc<Mutex<mpsc::Receiver<Frame>>>,
    outgoing: Option<Sender<Frame>>,
}

impl Transport for Wire {
    fn send(&mut self, frame: &Frame) -> Result<(), IpcError> {
        self.outgoing.as_ref().ok_or(IpcError::Closed)?.send(frame.clone()).map_err(|_| IpcError::Closed)
    }
    fn recv(&mut self) -> Result<Frame, IpcError> {
        self.incoming.lock().map_err(|_| IpcError::Closed)?.recv().map_err(|_| IpcError::Closed)
    }
    fn shutdown(&mut self) {
        self.outgoing.take();
    }
    fn reader_half(&mut self) -> Option<Box<dyn Transport + Send>> {
        Some(Box::new(Wire { incoming: Arc::clone(&self.incoming), outgoing: None }))
    }
}

fn wire_pair() -> (Wire, Wire) {
    let (a_tx, b_rx) = mpsc::channel();
    let (b_tx, a_rx) = mpsc::channel();
    (
        Wire { incoming: Arc::new(Mutex::new(a_rx)), outgoing: Some(a_tx) },
        Wire { incoming: Arc::new(Mutex::new(b_rx)), outgoing: Some(b_tx) },
    )
}

#[test]
fn 两个任务交错的布局依赖事件按任务号归属不串线() {
    let mut k = kernel(None);
    let first = semantic_task(&mut k, "QA归属甲");
    let second = semantic_task(&mut k, "QA归属乙");
    let first_doc = k.attach_document(PrincipalId::HUMAN, first, "https://qa.example.test/one", QA_HTML.as_bytes()).unwrap();
    let second_doc = k.attach_document(PrincipalId::HUMAN, second, "https://qa.example.test/two", QA_HTML.as_bytes()).unwrap();

    // 两端各自握手：脚本线程持有 kernel_side 的写法无法跨线程借用，这里改用同步构造。
    let (k1, s1) = wire_pair();
    let (k2, s2) = wire_pair();
    let (reply1_tx, reply1_rx) = mpsc::channel();
    let (reply2_tx, reply2_rx) = mpsc::channel();
    let t1 = std::thread::spawn(move || {
        let mut transport = s1;
        accept_handshake(&mut transport, &Hello::script()).unwrap();
        let mut endpoint = Endpoint::new();
        let conn = endpoint.attach(Box::new(transport));
        let mut params = Value::object();
        params.insert("api", Value::String("getBoundingClientRect".to_string()));
        params.insert("doc", Value::Int(i64::from(first_doc.0)));
        params.insert("node", Value::Int(3));
        let _ = reply1_tx.send(endpoint.request(conn, MessageKind::HostLayoutQuery, params, Duration::from_secs(5)));
    });
    let t2 = std::thread::spawn(move || {
        let mut transport = s2;
        accept_handshake(&mut transport, &Hello::script()).unwrap();
        let mut endpoint = Endpoint::new();
        let conn = endpoint.attach(Box::new(transport));
        let mut params = Value::object();
        params.insert("api", Value::String("elementFromPoint".to_string()));
        params.insert("doc", Value::Int(i64::from(second_doc.0)));
        params.insert("node", Value::Int(4));
        let _ = reply2_tx.send(endpoint.request(conn, MessageKind::HostLayoutQuery, params, Duration::from_secs(5)));
    });
    k.attach_script_transport(first, Box::new(k1), Duration::from_secs(5)).unwrap();
    k.attach_script_transport(second, Box::new(k2), Duration::from_secs(5)).unwrap();

    let mut got1 = None;
    let mut got2 = None;
    for _ in 0..2000 {
        k.pump(Duration::from_millis(2));
        if got1.is_none() { got1 = reply1_rx.try_recv().ok(); }
        if got2.is_none() { got2 = reply2_rx.try_recv().ok(); }
        if got1.is_some() && got2.is_some() { break; }
    }
    t1.join().unwrap();
    t2.join().unwrap();
    assert!(got1.is_some() && got2.is_some(), "两个几何查询都应被处理");

    let owned_a = k.script_step_events_for(first);
    let owned_b = k.script_step_events_for(second);
    assert_eq!(owned_a.len(), 1, "甲任务只应看到自己的事件：{owned_a:?}");
    assert_eq!(owned_b.len(), 1, "乙任务只应看到自己的事件：{owned_b:?}");
    let api_of = |events: &[StepEvent]| -> String {
        match events.first() {
            Some(StepEvent::LayoutDependency { api, .. }) => api.clone(),
            other => panic!("事件形状不对：{other:?}"),
        }
    };
    assert_eq!(api_of(&owned_a), "getBoundingClientRect");
    assert_eq!(api_of(&owned_b), "elementFromPoint");
    assert_eq!(k.script_step_events().len(), 2, "总体缓冲应保留两条事件");

    // 步前只消费甲的事件；乙的事件必须原样留在缓冲里。
    let need = {
        let mut executor = SemanticExecutor::new(&mut k, 0);
        let need = executor.prepare(first, &Step { seq: 1, actions: Vec::new(), template: None }).unwrap();
        assert_eq!(need.level, zl_task::RenderLevel::L1);
        assert!(need.reasons.iter().any(|reason| matches!(reason,
            zl_task::ElevationReason::RL1a { api } if api == "getBoundingClientRect")));
        need
    };
    assert_eq!(need.level, zl_task::RenderLevel::L1);
    assert!(k.script_step_events_for(first).is_empty(), "甲的事件应被消费");
    assert_eq!(api_of(&k.script_step_events_for(second)), "elementFromPoint", "乙的事件不得被串走");
}

#[test]
fn 拒绝策略下几何查询不伪造零尺寸且时间线记录策略() {
    let mut k = kernel(None);
    let id = k.create_task(
        PrincipalId::HUMAN,
        TaskSpec {
            name: "QA拒绝升级".to_string(),
            mode: Mode::Semantic,
            policy: TaskPolicy { elevation: ElevationPolicy::Deny, ..TaskPolicy::default() },
            ..TaskSpec::default()
        },
    ).unwrap();
    let doc = k.attach_document(PrincipalId::HUMAN, id, "https://qa.example.test/deny", QA_HTML.as_bytes()).unwrap();
    let (kernel_side, script_side) = wire_pair();
    let (reply_tx, reply_rx) = mpsc::channel();
    let worker = std::thread::spawn(move || {
        let mut transport = script_side;
        accept_handshake(&mut transport, &Hello::script()).unwrap();
        let mut endpoint = Endpoint::new();
        let conn = endpoint.attach(Box::new(transport));
        let mut params = Value::object();
        params.insert("api", Value::String("scrollWidth".to_string()));
        params.insert("doc", Value::Int(i64::from(doc.0)));
        params.insert("node", Value::Int(2));
        let _ = reply_tx.send(endpoint.request(conn, MessageKind::HostLayoutQuery, params, Duration::from_secs(5)));
    });
    k.attach_script_transport(id, Box::new(kernel_side), Duration::from_secs(5)).unwrap();
    let reply = loop {
        k.pump(Duration::from_millis(2));
        if let Ok(result) = reply_rx.try_recv() { break result; }
    };
    worker.join().unwrap();
    let message = reply.expect_err("拒绝策略下几何查询必须报错").to_string();
    assert!(message.contains("伪造零尺寸"), "错误文案应明确拒绝伪造零尺寸：{message}");
    assert!(!message.contains("width"), "错误响应不得夹带几何字段：{message}");

    let dependency = timeline_events(&k, id, "LayoutDependency");
    assert_eq!(dependency.len(), 1);
    assert_eq!(dependency[0].get("policy").and_then(Value::as_str), Some("deny"));
    assert!(dependency[0].get("geometry").is_none());

    {
        let mut executor = SemanticExecutor::new(&mut k, 0);
        let need = executor.prepare(id, &Step { seq: 1, actions: Vec::new(), template: None }).unwrap();
        assert_eq!(need.level, zl_task::RenderLevel::L0, "Deny 下 render_need 级别应归零");
        assert!(!need.reasons.is_empty(), "被拒原因必须保留");
        let change = executor.elevate(id, &need).unwrap();
        assert!(!change.did_layout && !change.did_paint, "Deny 下不得真的布局或绘制");
    }
    assert!(k.document(id, doc).unwrap().layout().is_none(), "不得伪造零尺寸布局树");
    assert!(!categories(&k, id).iter().any(|category| category == "Elevation"), "不得产生升级事件");
    assert_eq!(timeline_events(&k, id, "LayoutDependency").len(), 1, "只有脚本查询时那一条拒绝痕");
}

#[test]
fn 连续五步升级应累计计数并给出改模式建议() {
    let mut k = kernel(None);
    let id = semantic_task(&mut k, "QA连续升级");
    k.attach_document(PrincipalId::HUMAN, id, "https://qa.example.test/streak", QA_HTML.as_bytes()).unwrap();
    k.submit_task(PrincipalId::HUMAN, id).unwrap();
    for seq in 1..=5u32 {
        k.run_step(
            PrincipalId::HUMAN, id,
            Step { seq, actions: vec![Action::Click { x: 1.0, y: 1.0 }], template: None },
        ).unwrap();
    }
    let advice = timeline_events(&k, id, "ElevationSuggestion");
    assert_eq!(advice.len(), 1, "连续五次升级应写一条建议事件：{:?}", categories(&k, id));
    assert_eq!(advice[0].get("consecutive").and_then(Value::as_i64), Some(5));
    assert!(advice[0].get("advice").and_then(Value::as_str).is_some_and(|text| text.contains("Headless")));
    assert_eq!(k.task(id).unwrap().mode, Mode::Semantic, "建议不得自动改模式");
}

#[test]
fn 默认无模型全链零模型事件而注入假模型后留痕() {
    let mut k = kernel(None);
    let id = semantic_task(&mut k, "QA模型默认");
    k.task_mut(id).unwrap().goal = Goal::Script;
    let doc = k.attach_document(PrincipalId::HUMAN, id, "https://qa.example.test/model", QA_HTML.as_bytes()).unwrap();
    k.submit_task(PrincipalId::HUMAN, id).unwrap();
    k.run_step(PrincipalId::HUMAN, id, Step { seq: 1, actions: vec![Action::Wait { ms: 0 }], template: None }).unwrap();
    assert!(!categories(&k, id).iter().any(|category| category == "ModelCall"));
    assert_eq!(k.semantic_snapshot(id, doc).unwrap().provenance.model, None);
}

#[test]
fn 快照入知识库后来源可回链且取消任务不删除记录() {
    let root = isolated_root("桥接");
    let mut k = kernel(Some(root.clone()));
    let id = semantic_task(&mut k, "QA桥接");
    let doc = k.attach_document(PrincipalId::HUMAN, id, "https://qa.example.test/bridge", QA_HTML.as_bytes()).unwrap();
    k.submit_task(PrincipalId::HUMAN, id).unwrap();
    k.run_step(PrincipalId::HUMAN, id, Step { seq: 2, actions: vec![Action::Wait { ms: 0 }], template: None }).unwrap();

    let count = k.bridge_to_kb(PrincipalId::HUMAN, id, doc, "qa桥接", None).unwrap();
    assert!(count > 0, "快照至少应写入一条记录");
    let kb = zl_kb::KnowledgeBase::open(&root, PrincipalId::HUMAN, "qa桥接").unwrap();
    let records = kb.query(&zl_kb::Query::default());
    assert_eq!(records.len(), count);
    let title = records.iter().find(|record| record.schema == "semantic.title").expect("应有标题记录");
    assert_eq!(title.source.task_id, id, "来源任务必须真实");
    assert_eq!(title.source.url, "https://qa.example.test/bridge");
    assert!(!title.source.node.path.is_empty(), "来源必须带 DOM 路径");
    let snapshot_id = title.source.snapshot_id.as_deref().expect("记录必须能回链到快照");
    assert!(snapshot_id.starts_with(&format!("snap-{}-r", id.0)), "快照编号必须带任务号：{snapshot_id}");

    k.cancel_task(PrincipalId::HUMAN, id).unwrap();
    assert_eq!(k.task(id).unwrap().state, TaskState::Cancelled);
    let reopened = zl_kb::KnowledgeBase::open(&root, PrincipalId::HUMAN, "qa桥接").unwrap();
    assert_eq!(reopened.len(), count, "删/取消任务不得隐式删除知识库记录");
}

#[test]
fn 等待输入的任务只有人主动打开才切模式且快照不变() {
    let mut k = kernel(None);
    let id = semantic_task(&mut k, "QA等待接管");
    let doc = k.attach_document(PrincipalId::HUMAN, id, "https://qa.example.test/wait", QA_HTML.as_bytes()).unwrap();
    k.submit_task(PrincipalId::HUMAN, id).unwrap();
    k.run_step(PrincipalId::HUMAN, id, Step { seq: 1, actions: vec![Action::Wait { ms: 0 }], template: None }).unwrap();
    k.task_mut(id).unwrap().apply(&Trigger::NeedInput).unwrap();

    let before = json_string(&k.document(id, doc).unwrap().styled().dom().to_json());
    let _ = k.pump(Duration::from_millis(1));
    assert_eq!(k.task(id).unwrap().state, TaskState::WaitingForInput);
    assert_eq!(k.task(id).unwrap().mode, Mode::Semantic, "等待输入不得自动升级");

    let (mode, state) = k.open_in_window(PrincipalId::HUMAN, id).unwrap();
    assert_eq!(mode, Mode::Gui);
    assert_eq!(state, TaskState::WaitingForInput);
    assert_eq!(json_string(&k.document(id, doc).unwrap().styled().dom().to_json()), before, "DOM 快照逐字节一致");
}
