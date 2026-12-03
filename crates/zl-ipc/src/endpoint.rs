//! 端点：请求关联、超时、非阻塞分发（M6-04）。
//!
//! 每条连接有一个**独立的读线程**，它只把收到的帧送进 `mpsc`；
//! [`Endpoint::pump`] 在调用方线程分发，绝不碰引擎。写操作由端点持有的写半句柄
//! 同步完成，因此不会因为读线程阻塞在 `recv()` 上而发不出请求。
//!
//! `Endpoint` 内部用 `Arc<Mutex<Core>>`，[`Endpoint::clone_handle`] 得到共享同一
//! 核心的句柄：脚本进程的 `HostContext` 可以在 `pump` 回调内部安全地回内核发请求
//! 并等待应答（内核侧在下一轮 `pump` 中即时回复），不会自锁。

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use zl_json::{parse as parse_json, to_vec as json_to_vec, Value as Json};

use crate::frame::{Frame, FrameError};
use crate::msg::{error_json, ok_json, parse_result, ErrorCode, MessageKind};
use crate::transport::Transport;

/// 连接编号（每个端点从 1 递增）。
pub type ConnId = u32;
/// 请求编号（从 1 递增；0 保留给通知）。
pub type ReqId = u32;

/// 一条请求。
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    /// 请求编号（非零）。
    pub req_id: ReqId,
    /// 消息类型。
    pub kind: MessageKind,
    /// JSON 参数。
    pub params: Json,
}

/// 一条通知（`req_id == 0`，不期待响应）。
#[derive(Debug, Clone, PartialEq)]
pub struct Notification {
    /// 消息类型。
    pub kind: MessageKind,
    /// JSON 参数。
    pub params: Json,
}

/// 端点错误。错误文案一律简体中文并带定位信息。
#[derive(Debug, Clone, PartialEq)]
pub enum IpcError {
    /// 帧级错误（超限、错位、版本不符等）。
    Frame(FrameError),
    /// 输入输出错误，带中文说明。
    Io(String),
    /// 等待响应超时（可恢复）。
    Timeout,
    /// 连接已关闭。
    Closed,
    /// 协议级错误，带中文说明。
    Protocol(String),
}

impl fmt::Display for IpcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            IpcError::Frame(error) => write!(f, "IPC 帧错误：{error}"),
            IpcError::Io(reason) => f.write_str(reason),
            IpcError::Timeout => f.write_str("等待对端响应超时"),
            IpcError::Closed => f.write_str("IPC 连接已关闭"),
            IpcError::Protocol(reason) => f.write_str(reason),
        }
    }
}

impl std::error::Error for IpcError {}

/// 从对端错误码映射端点错误（保留可恢复的超时语义）。
fn remote_error(code: ErrorCode, message: &str) -> IpcError {
    match code {
        ErrorCode::Timeout => IpcError::Timeout,
        _ => IpcError::Protocol(format!("对端返回错误（{}）：{message}", code.label())),
    }
}

/// 连接事件：读线程只往 here 送这三种消息。
#[derive(Debug)]
enum WireEvent {
    /// 收到一帧。
    Frame(ConnId, Frame),
    /// 读线程遇到错误，随后会关闭连接。
    Error(ConnId, IpcError),
    /// 连接关闭（对端退出或本端主动关闭）。
    Closed(ConnId),
}

/// 分发给 `pump` 调用方的事件（`pump` 内部消费响应帧，不外抛）。
#[derive(Debug, Clone, PartialEq)]
pub enum Incoming {
    /// 请求（需要回复）。
    Request(ConnId, Request),
    /// 通知（无需回复）。
    Notification(ConnId, Notification),
    /// 连接关闭。
    Closed(ConnId),
}

/// 应用侧处理器。
pub trait Handler {
    /// 收到请求，返回 JSON 结果或错误；端点负责把它编码成响应帧。
    fn on_request(&mut self, conn: ConnId, req: &Request) -> Result<Json, IpcError>;
    /// 收到通知。
    fn on_notify(&mut self, conn: ConnId, notification: &Notification);
    /// 连接关闭（含对端崩溃）；每个连接只调用一次。
    fn on_closed(&mut self, conn: ConnId);
}

/// 一条连接的写半句柄与状态。
struct ConnState {
    /// 同步写帧用的传输句柄。
    writer: Box<dyn Transport + Send>,
    /// 是否已经向应用报告过关闭。
    closed: bool,
}

/// 待响应的请求槽。
struct Pending {
    /// 应答一旦到达就放在这里。
    reply: Option<Result<Json, IpcError>>,
    /// 超时时刻（端点所在进程的单调时钟）。
    deadline: Instant,
}

/// 端点的全部可变状态；用 `Mutex` 包住以支持 clone_handle。
struct EndpointCore {
    /// 连接表。
    conns: BTreeMap<ConnId, ConnState>,
    /// `(连接, 请求) → 应答槽`。
    pending: BTreeMap<(ConnId, ReqId), Pending>,
    /// 读线程投递队列的接收端（所有连接共用一个队列）。
    inbound: Receiver<WireEvent>,
    /// 读线程投递队列的发送端，供每次 `attach` 克隆。
    inbound_tx: Sender<WireEvent>,
    /// 嵌套等待期间暂存、稍后由 `pump` 分发的事件。
    deferred: VecDeque<WireEvent>,
    /// 下一个连接编号。
    next_conn: ConnId,
    /// 每条连接下一个请求编号。
    next_req: BTreeMap<ConnId, ReqId>,
    /// 已经向应用报告过关闭的连接，保证回调只触发一次。
    reported_closed: BTreeSet<ConnId>,
}

impl EndpointCore {
    /// 从 `mpsc` 取一个事件；超时为 0 时严格非阻塞。
    fn next_event(&mut self, wait: Duration) -> Option<WireEvent> {
        if let Some(event) = self.deferred.pop_front() {
            return Some(event);
        }
        if wait.is_zero() {
            match self.inbound.try_recv() {
                Ok(event) => Some(event),
                Err(TryRecvError::Empty) | Err(TryRecvError::Disconnected) => None,
            }
        } else {
            self.inbound.recv_timeout(wait).ok()
        }
    }

    /// 分配请求编号：从 1 开始，回绕时跳过 0。
    fn alloc_req(&mut self, conn: ConnId) -> ReqId {
        let next = self.next_req.entry(conn).or_insert(1);
        if *next == 0 {
            *next = 1;
        }
        let id = *next;
        *next = next.wrapping_add(1);
        if *next == 0 {
            *next = 1;
        }
        id
    }

    /// 同步写一帧（调用方持有核心锁）。
    fn write_frame(&mut self, conn: ConnId, frame: &Frame) -> Result<(), IpcError> {
        let state = self.conns.get_mut(&conn).ok_or(IpcError::Closed)?;
        if state.closed {
            return Err(IpcError::Closed);
        }
        state.writer.send(frame)
    }

    /// 把响应帧放进对应请求槽。
    fn resolve(&mut self, conn: ConnId, frame: &Frame) {
        let params = match std::str::from_utf8(&frame.payload) {
            Ok(text) => match parse_json(text) {
                Ok(value) => value,
                Err(error) => {
                    self.fail_pending(conn, frame.req_id, IpcError::Protocol(format!(
                        "响应负载 JSON 解析失败：{error}"
                    )));
                    return;
                }
            },
            Err(_) => {
                self.fail_pending(conn, frame.req_id, IpcError::Protocol(
                    "响应负载不是合法的 UTF-8 文本".to_string(),
                ));
                return;
            }
        };
        let result = match parse_result(&params) {
            Ok(value) => Ok(value),
            Err((code, message)) => Err(remote_error(code, &message)),
        };
        if let Some(slot) = self.pending.get_mut(&(conn, frame.req_id)) {
            slot.reply = Some(result);
        }
    }

    /// 让某个请求槽立即失败。
    fn fail_pending(&mut self, conn: ConnId, req_id: ReqId, error: IpcError) {
        if let Some(slot) = self.pending.get_mut(&(conn, req_id)) {
            slot.reply = Some(Err(error));
        }
    }

    /// 连接关闭：让该连接全部待响应请求失败。
    fn fail_all_pending(&mut self, conn: ConnId, error: IpcError) {
        let keys: Vec<(ConnId, ReqId)> = self
            .pending
            .keys()
            .filter(|(peer, _)| *peer == conn)
            .copied()
            .collect();
        for key in keys {
            if let Some(slot) = self.pending.get_mut(&key) {
                slot.reply = Some(Err(error.clone()));
            }
        }
    }

    /// 只清理**已超时**的槽；已经收到应答的槽由 `wait_for` 取走，不能在这里丢掉。
    fn sweep_pending(&mut self) {
        let now = Instant::now();
        let expired: Vec<(ConnId, ReqId)> = self
            .pending
            .iter()
            .filter(|(_, slot)| slot.deadline <= now)
            .map(|(key, _)| *key)
            .collect();
        for key in expired {
            self.pending.remove(&key);
        }
    }
}

/// 请求/响应端点。
///
/// 没有脚本会话时内核完全不会构造它，因此 M5 的 `Kernel::pump` 行为逐字节不变。
#[derive(Clone)]
pub struct Endpoint {
    core: Arc<Mutex<EndpointCore>>,
}

impl Endpoint {
    /// 新建空端点。
    pub fn new() -> Endpoint {
        let (sender, receiver) = mpsc::channel();
        Endpoint {
            core: Arc::new(Mutex::new(EndpointCore {
                conns: BTreeMap::new(),
                pending: BTreeMap::new(),
                inbound: receiver,
                inbound_tx: sender,
                deferred: VecDeque::new(),
                next_conn: 1,
                next_req: BTreeMap::new(),
                reported_closed: BTreeSet::new(),
            })),
        }
    }

    /// 拿一个共享同一核心的句柄（供 `HostContext` 在回调内回内核请求）。
    pub fn clone_handle(&self) -> Endpoint {
        Endpoint { core: Arc::clone(&self.core) }
    }

    /// 锁核心；锁中毒时取回内部状态继续（单线程内核不因此崩溃）。
    fn lock(&self) -> MutexGuard<'_, EndpointCore> {
        self.core.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// 挂接一个传输并启动读线程，返回连接编号。
    ///
    /// 读线程只调用 `recv()` 并把帧送 `mpsc`；写操作由端点持有的写半句柄同步完成，
    /// 因此读线程阻塞不会妨碍本端发出请求。
    pub fn attach(&mut self, mut transport: Box<dyn Transport + Send>) -> ConnId {
        let (conn, event_tx) = {
            let mut core = self.lock();
            let id = core.next_conn;
            core.next_conn = core.next_conn.wrapping_add(1);
            if core.next_conn == 0 {
                core.next_conn = 1;
            }
            core.conns.insert(
                id,
                ConnState { writer: Box::new(ClosedTransport), closed: false },
            );
            (id, core.inbound_tx.clone())
        };
        match transport.reader_half() {
            Some(reader) => {
                // 写半句柄留在端点侧；读半句柄交给线程。
                self.lock().conns.get_mut(&conn).expect("刚插入的连接必然存在").writer = transport;
                thread::spawn(move || Self::reader_loop(reader, event_tx, conn));
            }
            None => {
                // 自定义 Transport 未提供拆分：整体交给读线程，写侧明确报错。
                thread::spawn(move || Self::reader_loop(transport, event_tx, conn));
            }
        }
        conn
    }

    /// 读线程主体：只把帧送 `mpsc`，绝不触碰引擎或业务逻辑。
    fn reader_loop(mut reader: Box<dyn Transport + Send>, event_tx: Sender<WireEvent>, conn: ConnId) {
        loop {
            match reader.recv() {
                Ok(frame) => {
                    if event_tx.send(WireEvent::Frame(conn, frame)).is_err() {
                        break;
                    }
                }
                Err(error) => {
                    let _ = event_tx.send(WireEvent::Error(conn, error));
                    let _ = event_tx.send(WireEvent::Closed(conn));
                    break;
                }
            }
        }
    }

    /// 发送一条请求但不等待应答，返回的编号可用 [`Endpoint::try_take_reply`] 取。
    pub fn post_request(
        &mut self,
        conn: ConnId,
        kind: MessageKind,
        params: Json,
        timeout: Duration,
    ) -> Result<ReqId, IpcError> {
        let (req_id, frame) = {
            let mut core = self.lock();
            let req_id = core.alloc_req(conn);
            core.pending.insert(
                (conn, req_id),
                Pending { reply: None, deadline: Instant::now() + timeout },
            );
            (req_id, Frame {
                kind: kind.as_u16(),
                flags: 0,
                req_id,
                payload: json_to_vec(&params),
            })
        };
        let result = self.lock().write_frame(conn, &frame);
        if let Err(error) = result {
            self.lock().fail_pending(conn, req_id, error.clone());
            return Err(error);
        }
        Ok(req_id)
    }

    /// 同步请求：发出后立即在调用方线程收集响应帧，超时返回 [`IpcError::Timeout`]。
    ///
    /// 期间收到的请求/通知会被暂存，稍后由 [`Endpoint::pump`] 分发（不丢事件）。
    pub fn request(
        &mut self,
        conn: ConnId,
        kind: MessageKind,
        params: Json,
        timeout: Duration,
    ) -> Result<Json, IpcError> {
        let req_id = self.post_request(conn, kind, params, timeout)?;
        self.wait_for(conn, req_id, timeout)
    }

    /// 等待 `post_request` 投递的请求，直到拿到应答或超时。
    pub fn wait_for(&mut self, conn: ConnId, req_id: ReqId, timeout: Duration) -> Result<Json, IpcError> {
        let deadline = Instant::now() + timeout;
        loop {
            {
                let mut core = self.lock();
                if let Some(slot) = core.pending.get_mut(&(conn, req_id)) {
                    if let Some(reply) = slot.reply.take() {
                        core.pending.remove(&(conn, req_id));
                        return reply;
                    }
                }
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                self.lock().pending.remove(&(conn, req_id));
                return Err(IpcError::Timeout);
            }
            let event = {
                let mut core = self.lock();
                core.next_event(remaining.min(Duration::from_millis(5)))
            };
            match event {
                Some(WireEvent::Frame(peer, frame)) => {
                    if frame.kind == MessageKind::Hello.as_u16()
                        || frame.kind == MessageKind::ScriptEval.as_u16()
                        || frame.kind == MessageKind::ScriptCall.as_u16()
                        || frame.kind == MessageKind::DomGet.as_u16()
                        || frame.kind == MessageKind::DomSet.as_u16()
                        || frame.kind == MessageKind::HostLayoutQuery.as_u16()
                        || frame.kind == MessageKind::NetFetch.as_u16()
                        || frame.kind == MessageKind::TimerNow.as_u16()
                    {
                        let mut core = self.lock();
                        core.deferred.push_back(WireEvent::Frame(peer, frame));
                    } else {
                        self.lock().resolve(peer, &frame);
                    }
                }
                Some(WireEvent::Error(peer, error)) => {
                    let mut core = self.lock();
                    core.fail_all_pending(peer, error);
                }
                Some(WireEvent::Closed(peer)) => {
                    let mut core = self.lock();
                    core.fail_all_pending(peer, IpcError::Closed);
                    core.sweep_pending();
                }
                None => {}
            }
        }
    }

    /// 非阻塞取回一个已投递请求的应答。
    pub fn try_take_reply(&mut self, conn: ConnId, req_id: ReqId) -> Option<Result<Json, IpcError>> {
        let mut core = self.lock();
        let reply = core.pending.get_mut(&(conn, req_id)).and_then(|slot| slot.reply.take());
        if reply.is_some() {
            core.pending.remove(&(conn, req_id));
        }
        reply
    }

    /// 发送一条通知（`req_id == 0`）。
    pub fn notify(&mut self, conn: ConnId, kind: MessageKind, params: Json) -> Result<(), IpcError> {
        let frame = Frame {
            kind: kind.as_u16(),
            flags: 0,
            req_id: 0,
            payload: json_to_vec(&params),
        };
        self.lock().write_frame(conn, &frame)
    }

    /// 主动关闭连接：丢弃写句柄让对端读到 EOF，读线程随后报告关闭回调。
    pub fn close(&mut self, conn: ConnId) {
        let mut core = self.lock();
        if let Some(state) = core.conns.get_mut(&conn) {
            // 替换即丢弃真正的 ChildStdin / TcpStream，对端读到 EOF 后退出。
            state.writer = Box::new(ClosedTransport);
            state.closed = true;
        }
        core.fail_all_pending(conn, IpcError::Closed);
        core.sweep_pending();
    }

    /// 非阻塞分发一圈：响应唤醒等待方，请求/通知交给 `handler`，返回处理事件数。
    ///
    /// `timeout == 0` 时只处理已到达的事件；否则最多等一个事件这么久。
    pub fn pump(&mut self, handler: &mut dyn Handler, timeout: Duration) -> usize {
        let deadline = Instant::now() + timeout;
        let mut processed = 0usize;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            let event = {
                let mut core = self.lock();
                core.next_event(remaining)
            };
            let Some(event) = event else { break };
            processed += 1;
            match event {
                WireEvent::Frame(conn, frame) => {
                    let kind = MessageKind::from_u16(frame.kind);
                    if frame.req_id == 0 {
                        let params = Self::payload_json(&frame);
                        let notification = Notification {
                            kind: kind.unwrap_or(MessageKind::EventDispatch),
                            params,
                        };
                        handler.on_notify(conn, &notification);
                        continue;
                    }
                    let is_response = kind.is_some_and(|value| {
                        value.state() == crate::msg::MessageState::Response
                    });
                    if is_response {
                        self.lock().resolve(conn, &frame);
                        continue;
                    }
                    let Some(kind) = kind else {
                        // 未知 kind：返回 `ErrorCode::VersionMismatch`，但**不断开连接**（M6-02②）。
                        self.respond_with_code(
                            conn,
                            frame.req_id,
                            MessageKind::ScriptResult,
                            ErrorCode::VersionMismatch,
                            format!("未知消息类型编号 {}，本端不支持", frame.kind),
                        );
                        continue;
                    };
                    let response_kind = Self::response_kind(kind);
                    let params = Self::payload_json(&frame);
                    let request = Request { req_id: frame.req_id, kind, params };
                    let result = handler.on_request(conn, &request);
                    self.respond(conn, frame.req_id, response_kind, result);
                }
                WireEvent::Error(conn, error) => {
                    self.lock().fail_all_pending(conn, error);
                }
                WireEvent::Closed(conn) => {
                    let first_report = {
                        let mut core = self.lock();
                        if let Some(state) = core.conns.get_mut(&conn) {
                            state.closed = true;
                        }
                        core.reported_closed.insert(conn)
                    };
                    if first_report {
                        self.lock().fail_all_pending(conn, IpcError::Closed);
                        self.lock().sweep_pending();
                        handler.on_closed(conn);
                    }
                }
            }
        }
        self.lock().sweep_pending();
        processed
    }

    /// 按请求类型推导响应类型：握手回 `HelloAck`，布局查询回 `HostLayoutAck`，其余回 `ScriptResult`。
    fn response_kind(kind: MessageKind) -> MessageKind {
        match kind {
            MessageKind::Hello => MessageKind::HelloAck,
            MessageKind::HostLayoutQuery => MessageKind::HostLayoutAck,
            _ => MessageKind::ScriptResult,
        }
    }

    /// 回一个响应帧；错误用错误信封表达，连接不断开。
    fn respond(
        &mut self,
        conn: ConnId,
        req_id: ReqId,
        kind: MessageKind,
        result: Result<Json, IpcError>,
    ) {
        let payload = match result {
            Ok(value) => ok_json(value),
            Err(IpcError::Timeout) => error_json(ErrorCode::Timeout, "等待对端响应超时"),
            Err(error) => error_json(ErrorCode::Internal, error.to_string()),
        };
        let frame = Frame {
            kind: kind.as_u16(),
            flags: 0,
            req_id,
            payload: json_to_vec(&payload),
        };
        let _ = self.lock().write_frame(conn, &frame);
    }

    /// 用指定错误码回一帧（`Ok` 之外都视作错误信封）。
    fn respond_with_code(
        &mut self,
        conn: ConnId,
        req_id: ReqId,
        kind: MessageKind,
        code: ErrorCode,
        message: String,
    ) {
        let payload = if code == ErrorCode::Ok {
            ok_json(Json::Null)
        } else {
            error_json(code, message)
        };
        let frame = Frame {
            kind: kind.as_u16(),
            flags: 0,
            req_id,
            payload: json_to_vec(&payload),
        };
        let _ = self.lock().write_frame(conn, &frame);
    }

    /// 把帧负载解析为 JSON；非法负载按 `Null` 处理，不让畸形帧打垮分发循环。
    fn payload_json(frame: &Frame) -> Json {
        std::str::from_utf8(&frame.payload)
            .ok()
            .and_then(|text| parse_json(text).ok())
            .unwrap_or(Json::Null)
    }
}

impl fmt::Debug for Endpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let core = self.lock();
        f.debug_struct("Endpoint")
            .field("conns", &core.conns.keys().collect::<Vec<_>>())
            .field("pending", &core.pending.len())
            .finish_non_exhaustive()
    }
}

/// 当自定义传输没有实现 `reader_half` 时占据写半句柄位置；调用即失败。
struct ClosedTransport;

impl Transport for ClosedTransport {
    fn send(&mut self, _frame: &Frame) -> Result<(), IpcError> {
        Err(IpcError::Protocol("自定义传输未提供可写半句柄，无法通过该端点发送".to_string()))
    }
    fn recv(&mut self) -> Result<Frame, IpcError> {
        Err(IpcError::Closed)
    }
    fn shutdown(&mut self) {}
}

impl Default for Endpoint {
    fn default() -> Endpoint {
        Endpoint::new()
    }
}
