//! F03/F04 / M6-03、M6-04：echo 子进程握手、并发无串线、超时、关闭回调。

#![forbid(unsafe_code)]

use std::process::{Child, Command, Stdio};
use std::time::Duration;

use zl_ipc::transport::{handshake, PipeTransport};
use zl_ipc::{Endpoint, Handler, Hello, IpcError, MessageKind, Notification, Request};
use zl_json::Value as Json;

/// 起一个 echo 子进程；`reverse` 非空时它先收满 N 帧再逆序回复。
fn spawn_echo(reverse: Option<usize>) -> Child {
    let mut command = Command::new(env!("CARGO_BIN_EXE_ipc_echo"));
    command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    if let Some(count) = reverse {
        command.env("ZL_IPC_ECHO_REVERSE", count.to_string());
    }
    command.spawn().expect("echo 子进程应当能启动")
}

/// 握完手再挂接到端点。
fn connected(reverse: Option<usize>) -> (Child, Endpoint, u32) {
    let mut child = spawn_echo(reverse);
    let mut transport = Box::new(
        PipeTransport::from_child(&mut child).expect("应当能从子进程拿到 stdio"),
    );
    let peer = handshake(transport.as_mut(), &Hello::kernel()).expect("握手应当成功");
    assert_eq!(peer.proto_major, 1);
    assert_eq!(peer.proto_minor, 0, "次版本取两端较小值");
    let mut endpoint = Endpoint::new();
    let conn = endpoint.attach(transport);
    (child, endpoint, conn)
}

struct NoopHandler {
    closed: usize,
}

impl Handler for NoopHandler {
    fn on_request(&mut self, _conn: u32, _req: &Request) -> Result<Json, IpcError> {
        Ok(Json::Null)
    }
    fn on_notify(&mut self, _conn: u32, _notification: &Notification) {}
    fn on_closed(&mut self, _conn: u32) {
        self.closed += 1;
    }
}

#[test]
fn echo子进程握手并完成一次桩指令往返() {
    let (mut child, mut endpoint, conn) = connected(None);
    let mut params = Json::object();
    params.insert("source", Json::String("STUB:rect".to_string()));
    let reply = endpoint
        .request(conn, MessageKind::ScriptEval, params, Duration::from_secs(3))
        .expect("桩指令应当拿到响应");
    let echo = reply.get("echo").expect("应当带回显负载");
    let source = echo.get("source").and_then(Json::as_str).expect("应当回显请求负载");
    assert_eq!(source, "STUB:rect");
    endpoint.close(conn);
    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn 十条并发请求逆序回包也不串线() {
    let (mut child, mut endpoint, conn) = connected(Some(10));
    let mut ids = Vec::new();
    for index in 0..10u32 {
        let mut params = Json::object();
        params.insert("index", Json::Int(i64::from(index)));
        let id = endpoint
            .post_request(conn, MessageKind::ScriptEval, params, Duration::from_secs(3))
            .expect("应当能投递请求");
        ids.push((id, index));
    }
    for (id, index) in ids {
        let reply = endpoint.wait_for(conn, id, Duration::from_secs(3)).expect("每条请求都应拿到应答");
        let value = reply.get("echo").expect("每条请求都应带回显负载");
        assert_eq!(value.get("index").and_then(Json::as_i64), Some(i64::from(index)));
    }
    endpoint.close(conn);
    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn 对端不回包时返回超时而不是挂起() {
    // 对端要收满 2 帧才回复；这里只发 1 帧。
    let (mut child, mut endpoint, conn) = connected(Some(2));
    let started = std::time::Instant::now();
    let result = endpoint.request(
        conn,
        MessageKind::ScriptEval,
        Json::object(),
        Duration::from_millis(250),
    );
    assert_eq!(result, Err(IpcError::Timeout));
    assert!(started.elapsed() < Duration::from_secs(2), "超时应当按时返回，不得挂起");
    endpoint.close(conn);
    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn 连接关闭只触发一次回调() {
    let (mut child, mut endpoint, conn) = connected(None);
    // 丢弃写句柄 → echo 子进程读到 EOF 退出 → 读线程报告 Closed。
    endpoint.close(conn);
    let mut handler = NoopHandler { closed: 0 };
    let mut total = 0usize;
    for _ in 0..20 {
        total += endpoint.pump(&mut handler, Duration::from_millis(50));
        if handler.closed > 0 {
            break;
        }
    }
    assert!(total > 0, "应当至少处理一个关闭事件");
    assert_eq!(handler.closed, 1, "关闭回调每个连接恰好一次");
    endpoint.pump(&mut handler, Duration::from_millis(20));
    assert_eq!(handler.closed, 1, "重复 pump 不得再次触发关闭回调");
    let _ = child.kill();
    let _ = child.wait();
}
