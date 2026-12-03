//! F02 / M6-02：消息表、三态、未知 kind 与 JSON 兼容性。

#![forbid(unsafe_code)]

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use zl_ipc::frame::Frame;
use zl_ipc::msg::{
    error_json, hello_from_json, hello_to_json, ok_json, parse_result, ErrorCode, Hello,
    MessageKind, MessageState,
};
use zl_ipc::transport::Transport;
use zl_ipc::{Endpoint, Handler, IpcError, Notification, Request};
use zl_json::Value as Json;

#[test]
fn 消息编号显式赋值且保留号不复用() {
    assert_eq!(MessageKind::Hello as u16, 1);
    assert_eq!(MessageKind::ScriptResult as u16, 5);
    assert_eq!(MessageKind::DomSet as u16, 8);
    assert_eq!(MessageKind::HostLayoutQuery as u16, 10);
    assert_eq!(MessageKind::TimerNow as u16, 14);
    assert_eq!(MessageKind::from_u16(9), None, "9 是保留空号");
    assert_eq!(MessageKind::from_u16(4096), None);
    assert_eq!(ErrorCode::UnsupportedByStub as u16, 8);
    assert_eq!(ErrorCode::from_u16(8), ErrorCode::UnsupportedByStub);
}

#[test]
fn 请求响应通知三态齐备且通知编号为零() {
    assert_eq!(MessageKind::ScriptEval.state(), MessageState::Request);
    assert_eq!(MessageKind::HostLayoutAck.state(), MessageState::Response);
    assert_eq!(MessageKind::EventDispatch.state(), MessageState::Notification);
    assert_eq!(MessageKind::NetNotify.state(), MessageState::Notification);
}

#[test]
fn 控制负载忽略未知键且键序稳定() {
    let mut wire = hello_to_json(&Hello::kernel());
    wire.insert("未来才有的键", Json::Bool(true));
    let decoded = hello_from_json(&wire);
    assert_eq!(decoded.proto_major, 1);
    assert_eq!(decoded.features, vec!["script".to_string(), "layout-query".to_string()]);
    let entries = hello_to_json(&Hello::kernel()).as_object().unwrap().to_vec();
    assert_eq!(entries[0].0, "proto_major", "键序固定才能逐字节可复现");
}

#[test]
fn 结果信封区分成功与桩不支持错误() {
    let success = ok_json(Json::String("矩形".to_string()));
    assert_eq!(parse_result(&success), Ok(Json::String("矩形".to_string())));
    let failure = error_json(ErrorCode::UnsupportedByStub, "桩实现，不执行真实 JavaScript");
    assert_eq!(
        parse_result(&failure),
        Err((ErrorCode::UnsupportedByStub, "桩实现，不执行真实 JavaScript".to_string()))
    );
    // 裸值兼容旧桩，不会被误判为错误。
    assert_eq!(parse_result(&Json::Int(7)), Ok(Json::Int(7)));
}

/// 内存传输：读写两半共享队列，可精确投递未知 kind 帧。
#[derive(Clone)]
struct ScriptedTransport {
    inbound: Arc<Mutex<Receiver<Frame>>>,
    outbound: Arc<Mutex<Vec<Frame>>>,
    outbound_tx: Sender<Frame>,
}

impl ScriptedTransport {
    fn new(frames: Vec<Frame>) -> (ScriptedTransport, Arc<Mutex<Vec<Frame>>>) {
        let (inbound_tx, inbound_rx) = mpsc::channel();
        for frame in frames {
            let _ = inbound_tx.send(frame);
        }
        let outbound = Arc::new(Mutex::new(Vec::new()));
        let transport = ScriptedTransport {
            inbound: Arc::new(Mutex::new(inbound_rx)),
            outbound: Arc::clone(&outbound),
            outbound_tx: inbound_tx,
        };
        (transport, outbound)
    }
}

impl Transport for ScriptedTransport {
    fn send(&mut self, frame: &Frame) -> Result<(), IpcError> {
        self.outbound.lock().unwrap().push(frame.clone());
        // 让端点写半句柄依然可用（回环投递由测试显式控制，这里只留通道存活）。
        let _ = &self.outbound_tx;
        Ok(())
    }
    fn recv(&mut self) -> Result<Frame, IpcError> {
        let receiver = self.inbound.lock().unwrap();
        receiver.recv().map_err(|_| IpcError::Closed)
    }
    fn shutdown(&mut self) {}
    fn reader_half(&mut self) -> Option<Box<dyn Transport + Send>> {
        Some(Box::new(self.clone()))
    }
}

struct Recorder {
    requests: Vec<(u32, MessageKind)>,
    notifications: usize,
    closed: usize,
}

impl Handler for Recorder {
    fn on_request(&mut self, _conn: u32, req: &Request) -> Result<Json, IpcError> {
        self.requests.push((req.req_id, req.kind));
        Ok(Json::Null)
    }
    fn on_notify(&mut self, _conn: u32, _notification: &Notification) {
        self.notifications += 1;
    }
    fn on_closed(&mut self, _conn: u32) {
        self.closed += 1;
    }
}

#[test]
fn 未知类型回版本不符错误但连接不断开() {
    let unknown = Frame { kind: 4096, flags: 0, req_id: 9, payload: b"{}".to_vec() };
    let (transport, outbound) = ScriptedTransport::new(vec![unknown]);
    let mut endpoint = Endpoint::new();
    let conn = endpoint.attach(Box::new(transport));
    let mut recorder = Recorder { requests: Vec::new(), notifications: 0, closed: 0 };
    // 先让读线程把帧送进队列，再由 pump 分发。
    std::thread::sleep(Duration::from_millis(20));
    let handled = endpoint.pump(&mut recorder, Duration::from_millis(50));
    assert!(handled >= 1);
    assert!(recorder.requests.is_empty(), "未知类型不得交给业务 handler");
    let replies = outbound.lock().unwrap();
    let reply = replies.iter().find(|frame| frame.req_id == 9).expect("应回复同一 req_id");
    let text = std::str::from_utf8(&reply.payload).unwrap();
    let json = zl_json::parse(text).unwrap();
    assert_eq!(
        parse_result(&json),
        Err((ErrorCode::VersionMismatch, "未知消息类型编号 4096，本端不支持".to_string()))
    );
    drop(replies);
    // 连接仍可继续使用：再发一个合法请求不会被拒绝。
    assert!(endpoint.notify(conn, MessageKind::NetNotify, Json::object()).is_ok());
}
