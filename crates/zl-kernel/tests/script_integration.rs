//! M6-10 / M6-11 / D-18：内核侧脚本会话集成（工程师自测向量）。
//!
//! QA 套件使用 `qa_m6_` 前缀与本文件不共享测试向量；这里用内存传输对
//! 驱动真实的 `Endpoint` / `ScriptDispatcher`，不依赖具体引擎。

#![forbid(unsafe_code)]

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use zl_ipc::frame::Frame;
use zl_ipc::transport::{accept_handshake, Transport};
use zl_ipc::{Endpoint, Hello, IpcError, MessageKind};
use zl_json::Value as Json;
use zl_kernel::{Kernel, ScriptStatus, TaskSpec, TaskState, TimelineKind};
use zl_principal::PrincipalId;
use zl_task::StepEvent;

/// 一对内存传输：A 发送的内容由 B 收到，反之亦然。
#[derive(Clone)]
struct MemoryTransport {
    rx: Arc<Mutex<Receiver<Frame>>>,
    /// 只读半句柄没有发送端；这样对端退出时 `recv` 能及时返回 EOF。
    tx: Option<Sender<Frame>>,
}

impl Transport for MemoryTransport {
    fn send(&mut self, frame: &Frame) -> Result<(), IpcError> {
        let sender = self.tx.as_ref().ok_or(IpcError::Closed)?;
        sender.send(frame.clone()).map_err(|_| IpcError::Closed)
    }
    fn recv(&mut self) -> Result<Frame, IpcError> {
        let receiver = self.rx.lock().unwrap();
        receiver.recv().map_err(|_| IpcError::Closed)
    }
    fn shutdown(&mut self) {
        self.tx.take();
    }
    fn reader_half(&mut self) -> Option<Box<dyn Transport + Send>> {
        Some(Box::new(MemoryTransport { rx: Arc::clone(&self.rx), tx: None }))
    }
}

fn transport_pair() -> (MemoryTransport, MemoryTransport) {
    let (a_tx, b_rx) = mpsc::channel();
    let (b_tx, a_rx) = mpsc::channel();
    (
        MemoryTransport { rx: Arc::new(Mutex::new(a_rx)), tx: Some(a_tx) },
        MemoryTransport { rx: Arc::new(Mutex::new(b_rx)), tx: Some(b_tx) },
    )
}

const HTML: &str = "<html><body><p>布局依赖测试</p></body></html>";

fn new_task(kernel: &mut Kernel, name: &str) -> (zl_task::TaskId, zl_task::DocId) {
    let who = PrincipalId::HUMAN;
    let spec = TaskSpec { name: name.to_string(), ..TaskSpec::default() };
    let task_id = kernel.create_task(who, spec).expect("应当能创建任务");
    let doc_id = kernel
        .attach_document(who, task_id, "file:///layout.html", HTML.as_bytes())
        .expect("应当能挂载文档");
    (task_id, doc_id)
}

#[test]
fn 几何查询产生布局依赖双痕且可读回() {
    let mut kernel = Kernel::new();
    let (task_id, doc_id) = new_task(&mut kernel, "布局依赖");
    let (kernel_side, script_side) = transport_pair();
    let (result_tx, result_rx) = mpsc::channel();

    let script = thread::spawn(move || {
        let mut transport = script_side;
        accept_handshake(&mut transport, &Hello::script()).expect("脚本侧握手应当成功");
        let mut endpoint = Endpoint::new();
        let conn = endpoint.attach(Box::new(transport));
        let mut params = Json::object();
        params.insert("api", Json::String("getBoundingClientRect".to_string()));
        params.insert("doc", Json::Int(i64::from(doc_id.0)));
        params.insert("node", Json::Int(1));
        params.insert("reason", Json::String("R-L1-a".to_string()));
        let result = endpoint.request(
            conn,
            MessageKind::HostLayoutQuery,
            params,
            Duration::from_secs(2),
        );
        let _ = result_tx.send(result);
        thread::sleep(Duration::from_millis(30));
    });

    kernel
        .attach_script_transport(task_id, Box::new(kernel_side), Duration::from_secs(3))
        .expect("内核侧握手应当成功");

    let mut result = None;
    for _ in 0..300 {
        kernel.pump(Duration::from_millis(5));
        if let Ok(reply) = result_rx.try_recv() {
            result = Some(reply);
            break;
        }
    }
    let reply = result.expect("内核应当在 pump 中即时回复布局查询");
    assert!(reply.is_ok(), "布局升级成功时应当回几何：{reply:?}");
    script.join().expect("脚本线程应当正常结束");

    let events = kernel.script_step_events();
    let dependency = events.iter().find_map(|event| match event {
        StepEvent::LayoutDependency { api, doc, node } => Some((api, doc, node)),
        _ => None,
    });
    assert!(dependency.is_some(), "必须同时产出三字段 StepEvent 供 M7 消费");
    let (api, doc, node) = dependency.unwrap();
    assert_eq!(api, "getBoundingClientRect");
    assert_eq!(*doc, doc_id);
    assert_eq!(*node, 1);

    let task = kernel.task(task_id).expect("任务应当存在");
    let script_events: Vec<_> = task
        .task
        .timeline
        .events()
        .iter()
        .filter(|event| event.kind == TimelineKind::NetEvent)
        .collect();
    assert!(!script_events.is_empty(), "时间线应当有脚本事件");
    let layout = script_events
        .iter()
        .find(|event| event.data.get("category").and_then(Json::as_str) == Some("LayoutDependency"))
        .expect("时间线应当有 LayoutDependency 条目");
    assert_eq!(
        layout.data.get("api").and_then(Json::as_str),
        Some("getBoundingClientRect"),
        "API 名必须可回读"
    );
    assert_eq!(
        layout.data.get("reason").and_then(Json::as_str),
        Some("R-L1-a"),
        "原因码必须可回读"
    );
    assert_eq!(layout.wall_ms, None, "脚本事件不记墙钟");
}

#[test]
fn 脚本进程断开后内核存活任务失败且并行产物一致() {
    let mut kernel = Kernel::new();
    let (crashed_id, _) = new_task(&mut kernel, "会崩溃的任务");
    let (control_id, _) = new_task(&mut kernel, "对照组任务");
    let (kernel_side, script_side) = transport_pair();

    let script = thread::spawn(move || {
        let mut transport = script_side;
        accept_handshake(&mut transport, &Hello::script()).expect("脚本侧握手应当成功");
        // 线程结束即丢弃传输，读线程收到 EOF 并向内核报告关闭。
    });
    kernel
        .attach_script_transport(crashed_id, Box::new(kernel_side), Duration::from_secs(3))
        .expect("内核侧握手应当成功");
    script.join().expect("脚本线程正常结束");

    let mut crashed = false;
    for _ in 0..300 {
        kernel.pump(Duration::from_millis(5));
        if kernel.script_session(crashed_id).is_some_and(|session| session.state == ScriptStatus::Crashed) {
            crashed = true;
            break;
        }
    }
    assert!(crashed, "脚本进程断开后内核应标记会话崩溃");
    assert_eq!(
        kernel.task(crashed_id).map(|view| view.state),
        Some(TaskState::Failed),
        "任务应进入失败态"
    );
    let task = kernel.task(crashed_id).expect("内核仍应能查询任务");
    assert!(
        task.task.timeline.events().iter().any(|event| {
            event.data.get("category").and_then(Json::as_str) == Some("ScriptCrashed")
        }),
        "时间线应留下崩溃事件"
    );

    // 内核未被拖垮：继续调度别的任务。
    let _ = kernel.pump(Duration::from_millis(1));

    // 未挂脚本的并行任务产物与无崩溃对照组逐字节一致（排除各自 manifest）。
    let crashed_export = kernel.export_task(crashed_id).expect("应当能导出崩溃任务");
    let control_export = kernel.export_task(control_id).expect("应当能导出对照组");
    // 两个任务的文档编号不同，文件名带编号；比较的是**产物字节**而不是路径。
    let artifacts = |export: zl_task::TaskExport| -> Vec<Vec<u8>> {
        let mut files: Vec<Vec<u8>> = export
            .files
            .into_iter()
            .filter(|file| file.path != "manifest.json")
            .map(|file| file.bytes)
            .collect();
        files.sort();
        files
    };
    assert_eq!(
        artifacts(crashed_export),
        artifacts(control_export),
        "脚本崩溃不得改变并行 Task 的 DOM/布局产物字节"
    );
}

#[test]
fn 没有脚本进程时内核事件循环保持M5行为() {
    let mut kernel = Kernel::new();
    let (task_id, _) = new_task(&mut kernel, "纯 M5 任务");
    assert!(kernel.script_session(task_id).is_none());
    assert!(kernel.script_step_events().is_empty());
    kernel.submit_task(PrincipalId::HUMAN, task_id).expect("应当能提交任务");
    assert_eq!(kernel.queued_count(), 1);
    let event = kernel.pump(Duration::from_millis(1));
    assert!(matches!(event, zl_kernel::KernelEvent::Task { .. }), "既有的任务调度行为不变");
}
