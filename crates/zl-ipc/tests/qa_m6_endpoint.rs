//! QA 独立对抗向量：端点并发 / 超时 / 关闭回调 / 未知 kind 不断开（M6-02② / M6-04）。
//!
//! 与工程师向量不共享：并发串线用**真实 echo 子进程 + 逆序回包（12 条）**，
//! 未知 kind 用内存字节通道直接注入 `kind=200` 的裸帧，全部为自造向量。

#![forbid(unsafe_code)]

use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use zl_ipc::frame::Frame;
use zl_ipc::transport::{accept_handshake, handshake, PipeTransport, Transport};
use zl_ipc::{Endpoint, Handler, Hello, IpcError, MessageKind, Notification, Request};
use zl_json::{parse as parse_json, Value as Json};

// ── 内存字节通道（自造，用于裸帧注入） ─────────────────────────────────

/// 帧级内存传输：`send` 进通道，`recv` 出通道；`tx: None` 表示只读半句柄。
struct ChannelTransport {
    rx: Arc<Mutex<Receiver<Frame>>>,
    tx: Option<Sender<Frame>>,
}

impl Transport for ChannelTransport {
    fn send(&mut self, frame: &Frame) -> Result<(), IpcError> {
        let sender = self.tx.as_ref().ok_or(IpcError::Closed)?;
        sender.send(frame.clone()).map_err(|_| IpcError::Closed)
    }
    fn recv(&mut self) -> Result<Frame, IpcError> {
        let receiver = self.rx.lock().expect("通道锁不得中毒");
        receiver.recv().map_err(|_| IpcError::Closed)
    }
    fn shutdown(&mut self) {
        self.tx.take();
    }
    fn reader_half(&mut self) -> Option<Box<dyn Transport + Send>> {
        Some(Box::new(ChannelTransport { rx: Arc::clone(&self.rx), tx: None }))
    }
}

/// 记录请求的处理结果供断言。
struct RecordingHandler {
    requests: Vec<(u32, MessageKind)>,
    closed: usize,
}

impl Handler for RecordingHandler {
    fn on_request(&mut self, _conn: u32, req: &Request) -> Result<Json, IpcError> {
        self.requests.push((req.req_id, req.kind));
        Ok(Json::Null)
    }
    fn on_notify(&mut self, _conn: u32, _notification: &Notification) {}
    fn on_closed(&mut self, _conn: u32) {
        self.closed += 1;
    }
}

// ── 真实 echo 子进程 ──────────────────────────────────────────────────

fn spawn_echo(reverse_count: usize) -> Child {
    let mut command = Command::new(env!("CARGO_BIN_EXE_ipc_echo"));
    command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    if reverse_count > 0 {
        command.env("ZL_IPC_ECHO_REVERSE", reverse_count.to_string());
    }
    command.spawn().expect("echo 子进程应当能启动")
}

// ── 1. 十二条并发请求、对端逆序回包：req_id 不得串线 ──────────────────

#[test]
fn 十二条并发请求逆序回包各自拿对应响应() {
    let mut child = spawn_echo(12);
    let mut transport = Box::new(
        PipeTransport::from_child(&mut child).expect("应当能拿到子进程 stdio"),
    );
    let peer = handshake(transport.as_mut(), &Hello::kernel()).expect("握手应当成功");
    assert_eq!(peer.proto_minor, 0, "次版本协商取两端较小值");

    let mut endpoint = Endpoint::new();
    let conn = endpoint.attach(transport);

    // 12 条请求各带唯一标记；对端收满 12 帧后**逆序**回包——
    // 任何 req_id 关联错误都会把标记配错。
    let mut sent = Vec::new();
    for index in 0..12u32 {
        let mut params = Json::object();
        params.insert("qa标记", Json::Int(i64::from(index * 7 + 1)));
        let req_id = endpoint
            .post_request(conn, MessageKind::ScriptEval, params, Duration::from_secs(10))
            .expect("投递请求应当成功");
        assert_ne!(req_id, 0, "req_id 从 1 开始，0 保留给通知");
        assert!(!sent.iter().any(|&(existing, _)| existing == req_id), "req_id 不得重复");
        sent.push((req_id, index));
    }
    assert_eq!(sent[0].0, 1, "首条请求编号应为 1");

    for (req_id, index) in sent {
        let reply = endpoint
            .wait_for(conn, req_id, Duration::from_secs(10))
            .expect("每条请求都应拿到自己的响应");
        let echo = reply.get("echo").expect("echo 子进程应回显负载");
        assert_eq!(
            echo.get("qa标记").and_then(Json::as_i64),
            Some(i64::from(index * 7 + 1)),
            "req_id {req_id} 拿到了别的请求的响应（串线）"
        );
    }
    endpoint.close(conn);
    let _ = child.kill();
    let _ = child.wait();
}

// ── 2. 超时：明确 Timeout 而非挂起 ────────────────────────────────────

#[test]
fn 对端不回包时在截止时刻返回明确的超时错误() {
    // 对端要收满 2 帧才回；只发 1 帧，制造永不响应。
    let mut child = spawn_echo(2);
    let mut transport = Box::new(
        PipeTransport::from_child(&mut child).expect("应当能拿到子进程 stdio"),
    );
    handshake(transport.as_mut(), &Hello::kernel()).expect("握手应当成功");
    let mut endpoint = Endpoint::new();
    let conn = endpoint.attach(transport);

    let started = Instant::now();
    let result = endpoint.request(
        conn,
        MessageKind::ScriptEval,
        Json::object(),
        Duration::from_millis(200),
    );
    let elapsed = started.elapsed();
    assert_eq!(result, Err(IpcError::Timeout), "必须返回明确的 Timeout");
    assert!(elapsed >= Duration::from_millis(200), "不得提前放弃");
    assert!(elapsed < Duration::from_secs(2), "不得挂起（实际 {elapsed:?}）");

    // 超时后同一连接仍可用：补发第二帧让对端凑齐并回包。
    let mut params = Json::object();
    params.insert("超时后", Json::Bool(true));
    let reply = endpoint
        .request(conn, MessageKind::ScriptEval, params, Duration::from_secs(5))
        .expect("超时清理后连接应当仍可继续使用");
    assert_eq!(reply.get("echo").and_then(|v| v.get("超时后")).and_then(Json::as_bool), Some(true));
    endpoint.close(conn);
    let _ = child.kill();
    let _ = child.wait();
}

// ── 3. 对端关闭触发回调，且只触发一次 ─────────────────────────────────

#[test]
fn 对端关闭触发一次on_closed回调() {
    let mut child = spawn_echo(0);
    let mut transport = Box::new(
        PipeTransport::from_child(&mut child).expect("应当能拿到子进程 stdio"),
    );
    handshake(transport.as_mut(), &Hello::kernel()).expect("握手应当成功");
    let mut endpoint = Endpoint::new();
    let conn = endpoint.attach(transport);

    // 丢弃写句柄 → echo 子进程读到 EOF 退出 → 读线程报告关闭。
    endpoint.close(conn);
    let mut handler = RecordingHandler { requests: Vec::new(), closed: 0 };
    for _ in 0..40 {
        endpoint.pump(&mut handler, Duration::from_millis(25));
        if handler.closed > 0 {
            break;
        }
    }
    assert_eq!(handler.closed, 1, "每个连接的关闭回调恰好触发一次");
    endpoint.pump(&mut handler, Duration::from_millis(20));
    assert_eq!(handler.closed, 1, "重复 pump 不得重复触发关闭回调");
    let _ = child.wait();
}

// ── 4. pump 非阻塞 ────────────────────────────────────────────────────

#[test]
fn 空端点零超时泵立即返回() {
    let mut endpoint = Endpoint::new();
    let mut handler = RecordingHandler { requests: Vec::new(), closed: 0 };
    let started = Instant::now();
    let processed = endpoint.pump(&mut handler, Duration::ZERO);
    assert_eq!(processed, 0, "空端点不应处理任何事件");
    assert!(started.elapsed() < Duration::from_millis(100), "pump(0) 必须非阻塞");

    // 挂上传输但没有流量时，短暂 pump 也应按时返回。
    let mut child = spawn_echo(0);
    let mut transport = Box::new(
        PipeTransport::from_child(&mut child).expect("应当能拿到子进程 stdio"),
    );
    handshake(transport.as_mut(), &Hello::kernel()).expect("握手应当成功");
    let conn = endpoint.attach(transport);
    let started = Instant::now();
    endpoint.pump(&mut handler, Duration::from_millis(30));
    assert!(
        started.elapsed() < Duration::from_millis(500),
        "无流量的 pump 应在超时后立即返回（实际 {elapsed:?}）",
        elapsed = started.elapsed()
    );
    endpoint.close(conn);
    let _ = child.kill();
    let _ = child.wait();
}

// ── 5. 未知 kind：回 VersionMismatch 错误码且连接不断开（M6-02②） ────

#[test]
fn 未知kind回版本不符错误且连接保持可用() {
    let (a_tx, b_rx) = mpsc::channel::<Frame>();
    let (b_tx, a_rx) = mpsc::channel::<Frame>();
    let mut endpoint = Endpoint::new();
    let _conn = endpoint.attach(Box::new(ChannelTransport {
        rx: Arc::new(Mutex::new(b_rx)),
        tx: Some(b_tx),
    }));

    // 注入裸帧：kind=200（未登记的编号），req_id=77。
    a_tx
        .send(Frame { kind: 200, flags: 0, req_id: 77, payload: b"{}".to_vec() })
        .expect("注入裸帧应当成功");

    let mut handler = RecordingHandler { requests: Vec::new(), closed: 0 };
    let processed = endpoint.pump(&mut handler, Duration::from_millis(200));
    assert!(processed > 0, "应当处理注入的未知 kind 帧");
    assert!(handler.requests.is_empty(), "未知 kind 不得交给业务 handler");
    assert_eq!(handler.closed, 0, "未知 kind 绝不能断开连接");

    // 读回错误响应：ScriptResult + code=5（VersionMismatch）+ req_id 复用 77。
    let reply = a_rx
        .recv_timeout(Duration::from_secs(2))
        .expect("端点应当回一帧错误响应");
    assert_eq!(reply.kind, MessageKind::ScriptResult.as_u16());
    assert_eq!(reply.req_id, 77, "响应必须复用请求的 req_id");
    let text = String::from_utf8(reply.payload).expect("负载应是 UTF-8 JSON");
    let json = parse_json(&text).expect("负载应是合法 JSON");
    assert_eq!(json.get("ok").and_then(Json::as_bool), Some(false));
    assert_eq!(json.get("code").and_then(Json::as_i64), Some(5), "错误码必须是 VersionMismatch=5");

    // 连接仍然活着：再注入一条合法 ScriptEval 请求，handler 应当收到。
    a_tx
        .send(Frame {
            kind: MessageKind::ScriptEval.as_u16(),
            flags: 0,
            req_id: 78,
            payload: b"{}".to_vec(),
        })
        .expect("连接应当仍然可写");
    endpoint.pump(&mut handler, Duration::from_millis(200));
    assert_eq!(
        handler.requests.iter().find(|&&(req_id, _)| req_id == 78).map(|&(_, kind)| kind),
        Some(MessageKind::ScriptEval),
        "未知 kind 之后连接必须仍然可用"
    );
}

// ── 6. 握手次版本协商（自造向量：双方次版本不对称） ────────────────────

#[test]
fn 握手次版本取两端较小值且主动被动两侧一致() {
    let (a_tx, b_rx) = mpsc::channel::<Frame>();
    let (b_tx, a_rx) = mpsc::channel::<Frame>();
    let side_a = ChannelTransport { rx: Arc::new(Mutex::new(a_rx)), tx: Some(a_tx) };
    let side_b = ChannelTransport { rx: Arc::new(Mutex::new(b_rx)), tx: Some(b_tx) };

    let local = Hello {
        proto_major: 1,
        proto_minor: 5,
        kernel_version: "qa主动端".to_string(),
        features: vec!["qa".to_string()],
    };
    let remote_local = Hello {
        proto_major: 1,
        proto_minor: 2,
        kernel_version: "qa被动端".to_string(),
        features: vec![],
    };

    let b_thread = std::thread::spawn(move || {
        let mut transport = side_b;
        accept_handshake(&mut transport, &remote_local).map(|h| h.proto_minor)
    });
    let mut transport = side_a;
    let negotiated = handshake(&mut transport, &local).expect("握手应当成功");
    let b_minor = b_thread.join().expect("被动端线程应当正常结束").expect("被动握手应当成功");
    assert_eq!(negotiated.proto_minor, 2, "主动端看到的协商次版本应为较小值");
    assert_eq!(b_minor, 2, "被动端看到的协商次版本应为较小值");
}
