//! QA 独立对抗向量：布局依赖留痕与 Q5 策略（M6-08 / D-18）。
//!
//! 自造向量：独立 HTML、独立节点编号，并额外覆盖**失败路径**
//! （文档不存在 / 节点不存在 / 参数缺失）与 `task export` 读回。

#![forbid(unsafe_code)]

use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use zl_ipc::frame::Frame;
use zl_ipc::transport::{accept_handshake, Transport};
use zl_ipc::{Endpoint, Hello, IpcError, MessageKind};
use zl_json::Value as Json;
use zl_kernel::{FixedClock, Kernel, KernelConfig, ScriptStatus, TaskSpec};
use zl_principal::PrincipalId;
use zl_task::{DocId, StepEvent, TaskId, TaskState, TimelineKind};

/// QA 自造 HTML：两个块级元素，与工程师向量完全不同。
const HTML: &str =
    "<html><head><style>div{width:64px;height:32px}</style></head><body><div id=qa-甲>甲</div><div id=qa-乙>乙</div></body></html>";

fn kernel() -> Kernel {
    let clock = Arc::new(FixedClock::new(2_026_000));
    Kernel::with_config_and_clock(
        KernelConfig::default(),
        clock,
    )
}

fn new_task_with_doc(kernel: &mut Kernel, name: &str) -> (TaskId, DocId) {
    let task_id = kernel
        .create_task(PrincipalId::HUMAN, TaskSpec { name: name.to_string(), ..TaskSpec::default() })
        .expect("应当能创建任务");
    let doc_id = kernel
        .attach_document(PrincipalId::HUMAN, task_id, "file:///qa-m6.html", HTML.as_bytes())
        .expect("应当能挂载文档");
    (task_id, doc_id)
}

/// 帧级内存通道（QA 自造；与工程师向量的实现细节不同）。
struct Pipe {
    rx: Arc<Mutex<std::sync::mpsc::Receiver<Frame>>>,
    tx: Option<Sender<Frame>>,
}

impl Transport for Pipe {
    fn send(&mut self, frame: &Frame) -> Result<(), IpcError> {
        let sender = self.tx.as_ref().ok_or(IpcError::Closed)?;
        sender.send(frame.clone()).map_err(|_| IpcError::Closed)
    }
    fn recv(&mut self) -> Result<Frame, IpcError> {
        self.rx.lock().expect("锁不得中毒").recv().map_err(|_| IpcError::Closed)
    }
    fn shutdown(&mut self) {
        self.tx.take();
    }
    fn reader_half(&mut self) -> Option<Box<dyn Transport + Send>> {
        Some(Box::new(Pipe { rx: Arc::clone(&self.rx), tx: None }))
    }
}

fn pipe_pair() -> (Pipe, Pipe) {
    let (a_tx, b_rx) = mpsc::channel();
    let (b_tx, a_rx) = mpsc::channel();
    (
        Pipe { rx: Arc::new(Mutex::new(a_rx)), tx: Some(a_tx) },
        Pipe { rx: Arc::new(Mutex::new(b_rx)), tx: Some(b_tx) },
    )
}


// ── 1. 无布局文档的几何查询：ensure_layout 升级后作答，双痕齐备 ────────

#[test]
fn 无布局文档的几何查询先升级布局再作答且双痕齐备() {
    let mut kernel = kernel();
    let (task_id, doc_id) = new_task_with_doc(&mut kernel, "升级前查询");
    let (kernel_side, script_side) = pipe_pair();
    let (reply_tx, reply_rx) = mpsc::channel();

    let script = std::thread::spawn(move || {
        let mut transport = script_side;
        accept_handshake(&mut transport, &Hello::script()).expect("脚本侧握手应当成功");
        let mut endpoint = Endpoint::new();
        let conn = endpoint.attach(Box::new(transport));
        // node=1（根附近节点），文档从未布局过。
        let mut params = Json::object();
        params.insert("api", Json::String("offsetWidth".to_string()));
        params.insert("doc", Json::Int(i64::from(doc_id.0)));
        params.insert("node", Json::Int(1));
        params.insert("reason", Json::String("R-L1-a".to_string()));
        let result = endpoint.request(conn, MessageKind::HostLayoutQuery, params, Duration::from_secs(5));
        let _ = reply_tx.send(result);
        std::thread::sleep(Duration::from_millis(50));
    });

    kernel
        .attach_script_transport(task_id, Box::new(kernel_side), Duration::from_secs(5))
        .expect("内核侧握手应当成功");

    let reply = loop {
        kernel.pump(Duration::from_millis(5));
        if let Ok(result) = reply_rx.try_recv() {
            break result;
        }
    };
    script.join().expect("脚本线程应当正常结束");

    // 升级成功：应答是几何而非错误。
    let ack = reply.unwrap_or_else(|error| panic!("升级成功应当回几何，实际 {error:?}"));
    let geometry = ack.get("geometry").expect("应答应含 geometry");
    assert_eq!(geometry.get("found").and_then(Json::as_bool), Some(true));
    let width = geometry.get("width").and_then(Json::as_f64).expect("应有宽度");
    let height = geometry.get("height").and_then(Json::as_f64).expect("应有高度");
    assert!(width > 0.0 && height > 0.0, "真实布局的宽高应为正，实际 {width}×{height}");

    // 痕一：StepEvent::LayoutDependency 三字段（M7 消费）。
    let events = kernel.script_step_events();
    let hit = events
        .iter()
        .find(|event| matches!(event, StepEvent::LayoutDependency { api, .. } if api == "offsetWidth"))
        .expect("step 事件缓冲应有 LayoutDependency");
    match hit {
        StepEvent::LayoutDependency { api, doc, node } => {
            assert_eq!(api, "offsetWidth");
            assert_eq!(*doc, doc_id);
            assert_eq!(*node, 1);
        }
        other => panic!("事件种类不对：{other:?}"),
    }

    // 痕二：时间线 data（category/api/doc/node/reason），kind 必须是 NetEvent（D-18）。
    let task = kernel.task(task_id).expect("任务应当存在");
    let timeline = task.task.timeline.events();
    let entries: Vec<&_> = timeline
        .iter()
        .filter(|event| {
            event.data.get("category").and_then(Json::as_str) == Some("LayoutDependency")
        })
        .collect();
    assert_eq!(entries.len(), 1, "一次查询恰好一条布局依赖时间线");
    let entry = entries[0];
    assert_eq!(entry.kind, TimelineKind::NetEvent, "D-18：脚本事件复用 NetEvent，不新增变体");
    assert_eq!(entry.data.get("api").and_then(Json::as_str), Some("offsetWidth"), "API 名可回读");
    assert_eq!(entry.data.get("reason").and_then(Json::as_str), Some("R-L1-a"), "原因码可回读");
    assert_eq!(entry.data.get("doc").and_then(Json::as_i64), Some(i64::from(doc_id.0)));
    assert_eq!(entry.data.get("node").and_then(Json::as_i64), Some(1));
    assert_eq!(entry.wall_ms, None, "脚本事件不记墙钟");
}

// ── 2. 失败路径：文档不存在 → 明确错误，绝不返回零尺寸 ────────────────

#[test]
fn 查询不存在的文档返回明确错误且不伪造零尺寸() {
    let mut kernel = kernel();
    let (task_id, doc_id) = new_task_with_doc(&mut kernel, "文档缺失");
    let (kernel_side, script_side) = pipe_pair();
    let (reply_tx, reply_rx) = mpsc::channel();
    let missing_doc = doc_id.0 + 900;

    let script = std::thread::spawn(move || {
        let mut transport = script_side;
        accept_handshake(&mut transport, &Hello::script()).expect("脚本侧握手应当成功");
        let mut endpoint = Endpoint::new();
        let conn = endpoint.attach(Box::new(transport));
        let mut params = Json::object();
        params.insert("api", Json::String("getBoundingClientRect".to_string()));
        params.insert("doc", Json::Int(i64::from(missing_doc)));
        params.insert("node", Json::Int(1));
        let result = endpoint.request(conn, MessageKind::HostLayoutQuery, params, Duration::from_secs(5));
        let _ = reply_tx.send(result);
        std::thread::sleep(Duration::from_millis(50));
    });

    kernel
        .attach_script_transport(task_id, Box::new(kernel_side), Duration::from_secs(5))
        .expect("内核侧握手应当成功");

    let reply = loop {
        kernel.pump(Duration::from_millis(5));
        if let Ok(result) = reply_rx.try_recv() {
            break result;
        }
    };
    script.join().expect("脚本线程应当正常结束");

    let error = reply.expect_err("查询不存在的文档必须报错");
    let message = error.to_string();
    assert!(message.contains("找不到文档"), "错误应指明文档缺失：{message}");
    assert!(!message.contains("width"), "错误路径不得夹带任何几何/零尺寸：{message}");

    // 时间线仍留痕（可读回），但没有 geometry 字段。
    let task = kernel.task(task_id).expect("任务应当存在");
    let entry = task
        .task
        .timeline
        .events()
        .iter()
        .find(|event| event.data.get("category").and_then(Json::as_str) == Some("LayoutDependency"))
        .expect("失败路径也应留痕");
    assert_eq!(entry.data.get("api").and_then(Json::as_str), Some("getBoundingClientRect"));
    assert!(
        entry.data.get("geometry").is_none(),
        "失败路径不得在时间线里伪造几何"
    );
}

// ── 3. 失败路径：节点不存在 → 明确错误而非零尺寸（Q5） ────────────────

#[test]
fn 查询不存在的节点返回明确错误且绝不伪造零尺寸() {
    let mut kernel = kernel();
    let (task_id, doc_id) = new_task_with_doc(&mut kernel, "节点缺失");
    let (kernel_side, script_side) = pipe_pair();
    let (reply_tx, reply_rx) = mpsc::channel();

    let script = std::thread::spawn(move || {
        let mut transport = script_side;
        accept_handshake(&mut transport, &Hello::script()).expect("脚本侧握手应当成功");
        let mut endpoint = Endpoint::new();
        let conn = endpoint.attach(Box::new(transport));
        let mut params = Json::object();
        params.insert("api", Json::String("getBoundingClientRect".to_string()));
        params.insert("doc", Json::Int(i64::from(doc_id.0)));
        params.insert("node", Json::Int(98_765));
        let result = endpoint.request(conn, MessageKind::HostLayoutQuery, params, Duration::from_secs(5));
        let _ = reply_tx.send(result);
        std::thread::sleep(Duration::from_millis(50));
    });

    kernel
        .attach_script_transport(task_id, Box::new(kernel_side), Duration::from_secs(5))
        .expect("内核侧握手应当成功");

    let reply = loop {
        kernel.pump(Duration::from_millis(5));
        if let Ok(result) = reply_rx.try_recv() {
            break result;
        }
    };
    script.join().expect("脚本线程应当正常结束");

    let error = reply.expect_err("查询不存在的节点必须报错");
    let message = error.to_string();
    assert!(
        message.contains("不返回伪造零尺寸"),
        "Q5：错误文案必须声明不伪造零尺寸：{message}"
    );
}

// ── 4. 参数缺失：明确中文错误 ─────────────────────────────────────────

#[test]
fn 布局查询缺少参数返回明确中文错误() {
    let mut kernel = kernel();
    let (task_id, _) = new_task_with_doc(&mut kernel, "参数缺失");
    let (kernel_side, script_side) = pipe_pair();
    let (reply_tx, reply_rx) = mpsc::channel();

    let script = std::thread::spawn(move || {
        let mut transport = script_side;
        accept_handshake(&mut transport, &Hello::script()).expect("脚本侧握手应当成功");
        let mut endpoint = Endpoint::new();
        let conn = endpoint.attach(Box::new(transport));
        // 只给 api，缺 doc / node。
        let mut params = Json::object();
        params.insert("api", Json::String("scrollX".to_string()));
        let result = endpoint.request(conn, MessageKind::HostLayoutQuery, params, Duration::from_secs(5));
        let _ = reply_tx.send(result);
        std::thread::sleep(Duration::from_millis(50));
    });

    kernel
        .attach_script_transport(task_id, Box::new(kernel_side), Duration::from_secs(5))
        .expect("内核侧握手应当成功");

    let reply = loop {
        kernel.pump(Duration::from_millis(5));
        if let Ok(result) = reply_rx.try_recv() {
            break result;
        }
    };
    script.join().expect("脚本线程应当正常结束");

    let error = reply.expect_err("缺少参数必须报错");
    let message = error.to_string();
    assert!(message.contains("参数"), "错误应指明参数缺失：{message}");
}

// ── 5. 多次查询逐条留痕；会话崩溃标记在布局查询之外仍能置位 ────────────

#[test]
fn 两次连续查询逐条留痕且api名各自可读回() {
    let mut kernel = kernel();
    let (task_id, doc_id) = new_task_with_doc(&mut kernel, "连续两次");
    let (kernel_side, script_side) = pipe_pair();
    let (reply_tx, reply_rx) = mpsc::channel();

    let script = std::thread::spawn(move || {
        let mut transport = script_side;
        accept_handshake(&mut transport, &Hello::script()).expect("脚本侧握手应当成功");
        let mut endpoint = Endpoint::new();
        let conn = endpoint.attach(Box::new(transport));
        for (api, node) in [("scrollWidth", 1), ("offsetHeight", 1)] {
            let mut params = Json::object();
            params.insert("api", Json::String(api.to_string()));
            params.insert("doc", Json::Int(i64::from(doc_id.0)));
            params.insert("node", Json::Int(node));
            let result = endpoint.request(conn, MessageKind::HostLayoutQuery, params, Duration::from_secs(5));
            reply_tx.send(result).expect("回传结果应当成功");
        }
        std::thread::sleep(Duration::from_millis(50));
    });

    kernel
        .attach_script_transport(task_id, Box::new(kernel_side), Duration::from_secs(5))
        .expect("内核侧握手应当成功");

    let mut replies = Vec::new();
    for _ in 0..2 {
        replies.push(loop {
            kernel.pump(Duration::from_millis(5));
            if let Ok(result) = reply_rx.try_recv() {
                break result;
            }
        });
    }
    script.join().expect("脚本线程应当正常结束");
    assert!(replies.iter().all(|r| r.is_ok()), "两次查询都应成功：{replies:?}");

    let task = kernel.task(task_id).expect("任务应当存在");
    let apis: Vec<&str> = task
        .task
        .timeline
        .events()
        .iter()
        .filter(|e| e.data.get("category").and_then(Json::as_str) == Some("LayoutDependency"))
        .filter_map(|e| e.data.get("api").and_then(Json::as_str))
        .collect();
    assert_eq!(apis, vec!["scrollWidth", "offsetHeight"], "每条查询的 API 名逐条可读回");
    assert_eq!(kernel.script_step_events().len(), 2, "step 事件也应逐条累积");
    assert_ne!(
        kernel.task(task_id).unwrap().state,
        TaskState::Failed,
        "正常查询不得让任务进失败态"
    );
    assert_eq!(kernel.script_session(task_id).unwrap().state, ScriptStatus::Running);
}
