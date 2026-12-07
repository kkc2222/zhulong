//! M6-20-b④：DOM 写入闭环端到端夹具（D-50）。
//!
//! 用内存传输驱动真实 `Endpoint` / `ScriptDispatcher`：脚本侧发 `Dom.Set`，
//! 内核侧在 `pump` 中插入节点、递增 `Document::revision` 并留中文时间线；
//! 另用同一内核 `Document` 对照导出 PNG，证明产物可见差异。

#![forbid(unsafe_code)]

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use zl_ipc::frame::Frame;
use zl_ipc::transport::{accept_handshake, Transport};
use zl_ipc::{Endpoint, Hello, IpcError, MessageKind};
use zl_json::Value as Json;
use zl_kernel::{Kernel, TaskSpec};
use zl_principal::PrincipalId;
use zl_task::{DocId, Document, RenderLevel, TimelineKind};
use zl_text::BitmapFont;

/// 双向内存传输：A 发送的帧由 B 收到。
#[derive(Clone)]
struct MemoryTransport {
    rx: Arc<Mutex<Receiver<Frame>>>,
    tx: Option<Sender<Frame>>,
}

impl Transport for MemoryTransport {
    fn send(&mut self, frame: &Frame) -> Result<(), IpcError> {
        let sender = self.tx.as_ref().ok_or(IpcError::Closed)?;
        sender.send(frame.clone()).map_err(|_| IpcError::Closed)
    }

    fn recv(&mut self) -> Result<Frame, IpcError> {
        self.rx.lock().unwrap().recv().map_err(|_| IpcError::Closed)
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

const HTML: &str = "<html><body><p id=\"before\">脚本写入前</p></body></html>";

#[test]
fn 脚本写入节点后内核修订号增加且时间线可回读() {
    let mut kernel = Kernel::new();
    let who = PrincipalId::HUMAN;
    let task_id = kernel
        .create_task(who, TaskSpec { name: "DOM 写入".to_string(), ..TaskSpec::default() })
        .expect("应当能创建任务");
    let doc_id = kernel
        .attach_document(who, task_id, "file:///dom.html", HTML.as_bytes())
        .expect("应当能挂载文档");
    let before = kernel.document(task_id, doc_id).expect("文档应当存在").revision;
    let (kernel_side, script_side) = transport_pair();
    let (result_tx, result_rx) = mpsc::channel();

    let script = thread::spawn(move || {
        let mut transport = script_side;
        accept_handshake(&mut transport, &Hello::script()).expect("脚本侧握手应当成功");
        let mut endpoint = Endpoint::new();
        let conn = endpoint.attach(Box::new(transport));
        let mut params = Json::object();
        params.insert("op".to_string(), Json::String("insert".to_string()));
        params.insert("doc".to_string(), Json::Int(i64::from(doc_id.0)));
        params.insert("parent".to_string(), Json::Int(1));
        params.insert("tag".to_string(), Json::String("p".to_string()));
        params.insert("text".to_string(), Json::String("脚本写入后".to_string()));
        let reply = endpoint.request(conn, MessageKind::DomSet, params, Duration::from_secs(2));
        let _ = result_tx.send(reply);
        thread::sleep(Duration::from_millis(20));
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
    script.join().expect("脚本线程应当正常结束");
    let reply = result.expect("内核应当在 pump 中处理 DOM 写入");
    assert!(reply.is_ok(), "合法的插入请求必须回确认：{reply:?}");
    let ack = reply.unwrap();
    assert_eq!(ack.get("ok").and_then(Json::as_bool), Some(true));

    let after = kernel.document(task_id, doc_id).expect("文档应当存在").revision;
    assert!(after > before, "脚本插入节点后内核修订号必须增加：{before} → {after}");
    let task = kernel.task(task_id).expect("任务应当存在");
    let event = task
        .task
        .timeline
        .events()
        .iter()
        .find(|event| {
            event.kind == TimelineKind::NetEvent
                && event.data.get("category").and_then(Json::as_str) == Some("ScriptDomSet")
        })
        .expect("时间线应当有 ScriptDomSet 中文类别事件");
    assert_eq!(event.data.get("tag").and_then(Json::as_str), Some("p"));
}

#[test]
fn 非法写入请求返回中文错误且不递增修订号() {
    let mut kernel = Kernel::new();
    let who = PrincipalId::HUMAN;
    let task_id = kernel
        .create_task(who, TaskSpec { name: "非法 DOM 写入".to_string(), ..TaskSpec::default() })
        .expect("应当能创建任务");
    let doc_id = kernel
        .attach_document(who, task_id, "file:///dom.html", HTML.as_bytes())
        .expect("应当能挂载文档");
    let before = kernel.document(task_id, doc_id).expect("文档应当存在").revision;
    let (kernel_side, script_side) = transport_pair();
    let (result_tx, result_rx) = mpsc::channel();

    let script = thread::spawn(move || {
        let mut transport = script_side;
        accept_handshake(&mut transport, &Hello::script()).expect("脚本侧握手应当成功");
        let mut endpoint = Endpoint::new();
        let conn = endpoint.attach(Box::new(transport));
        let mut params = Json::object();
        params.insert("op".to_string(), Json::String("insert".to_string()));
        params.insert("doc".to_string(), Json::Int(i64::from(doc_id.0)));
        params.insert("parent".to_string(), Json::Int(9999));
        params.insert("tag".to_string(), Json::String("p".to_string()));
        let reply = endpoint.request(conn, MessageKind::DomSet, params, Duration::from_secs(2));
        let _ = result_tx.send(reply);
        thread::sleep(Duration::from_millis(20));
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
    script.join().expect("脚本线程应当正常结束");
    let error = result.expect("内核应当回复").unwrap_err().to_string();
    assert!(error.contains("找不到可作为父节点的元素"), "错误文案：{error}");
    assert_eq!(kernel.document(task_id, doc_id).expect("文档应当存在").revision, before);
}

#[test]
fn 插入节点后导出图像与对照组逐字节不同() {
    fn png(with_script: bool) -> Vec<u8> {
        let mut document = Document::new(
            DocId(1),
            "file:///dom.html".to_string(),
            HTML.as_bytes(),
            zl_engine::Viewport { width: 240.0, height: 120.0 },
        );
        if with_script {
            let node = {
                let dom = document.dom_mut();
                dom.append_new_paragraph()
            };
            let _ = node;
            document.restyle_after_dom_edit();
        }
        let _ = document.elevate(RenderLevel::L2, &BitmapFont);
        document.frame().expect("应当提升到绘制级").to_png()
    }

    // 不引入额外公开接口：在测试内直接完成等价的最小 DOM 写入。
    trait TestDomEdit {
        fn append_new_paragraph(&mut self) -> u32;
    }
    impl TestDomEdit for zl_engine::Dom {
        fn append_new_paragraph(&mut self) -> u32 {
            use zl_dom::{Element, NodeKind};
            let node = self.alloc(NodeKind::Element(Element {
                tag: "p".to_string(),
                attrs: vec![("id".to_string(), "after".to_string())],
            }));
            let text = self.alloc(NodeKind::Text("脚本写入后".to_string()));
            self.append(node, text);
            self.append(NodeId(1), node);
            node.0
        }
    }
    use zl_dom::NodeId;

    let control = png(false);
    let modified = png(true);
    assert!(!control.is_empty() && !modified.is_empty(), "两组都必须产出 PNG");
    assert_ne!(control, modified, "脚本插入节点后导出 PNG 必须可见差异");
}
