//! 阻塞式传输端口与握手（裁定 D-16：零 `unsafe`、零平台分支）。
//!
//! `PipeTransport` 用 `std::process::ChildStdin` / `ChildStdout` 或进程自身的
//! `std::io::stdin()` / `stdout()`，全部是标准库提供的安全句柄。
//! `TcpTransport` 基于 `std::net::TcpStream`，协议层完全不因传输不同而改帧格式。

use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::process::Child;

use zl_json::{parse as parse_json, to_vec as json_to_vec};

use crate::endpoint::IpcError;
use crate::frame::{decode, decode_header, encode, Frame, FrameError, HEADER_LEN, MAX_PAYLOAD};
use crate::msg::{hello_from_json, hello_to_json, Hello, HelloAck, MessageKind};

/// 阻塞式传输端口；每条连接由一个读线程独占。
pub trait Transport: Send {
    /// 发送一帧（超限负载直接拒绝，不写半帧）。
    fn send(&mut self, frame: &Frame) -> Result<(), IpcError>;
    /// 阻塞接收一帧；对端关闭返回 `IpcError::Closed`。
    fn recv(&mut self) -> Result<Frame, IpcError>;
    /// 关闭连接并释放底层句柄（可重复调用）。
    fn shutdown(&mut self);
    /// 拆出只读半句柄给读线程，原句柄留在端点侧负责写。
    ///
    /// 默认返回 `None`：自定义传输可覆盖它以获得完整的端点读写分离；
    /// 未覆盖时读线程独占整个传输，写半句柄退化为不可用。
    fn reader_half(&mut self) -> Option<Box<dyn Transport + Send>> {
        None
    }
}

/// 把帧错误映射为端点错误。
fn frame_error(error: FrameError) -> IpcError {
    IpcError::Frame(error)
}

/// 读取固定字节数；对端提前关闭视作连接结束。
fn read_exact_or_closed(reader: &mut dyn Read, buffer: &mut [u8]) -> Result<(), IpcError> {
    match reader.read_exact(buffer) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => Err(IpcError::Closed),
        Err(error) if error.kind() == std::io::ErrorKind::ConnectionAborted => Err(IpcError::Closed),
        Err(error) => Err(IpcError::Io(format!("读取 IPC 帧失败：{error}"))),
    }
}

/// 本机匿名管道：子进程继承的 stdio，或脚本进程自己的 stdio。
///
/// `Option` 使得 `shutdown` 能真正**丢弃**句柄，让对端读到 EOF。
pub struct PipeTransport {
    writer: Option<Box<dyn Write + Send>>,
    reader: Option<Box<dyn Read + Send>>,
}

impl PipeTransport {
    /// 内核侧：从已启动子进程的 stdin/stdout 建管道。
    ///
    /// 子进程必须用 `Stdio::piped()` 设置这两个句柄，否则返回中文错误。
    pub fn from_child(child: &mut Child) -> Result<PipeTransport, IpcError> {
        let stdin = child.stdin.take().ok_or_else(|| {
            IpcError::Io("子进程没有可写的标准输入，无法建立 IPC 管道".to_string())
        })?;
        let stdout = child.stdout.take().ok_or_else(|| {
            IpcError::Io("子进程没有可读的标准输出，无法建立 IPC 管道".to_string())
        })?;
        Ok(PipeTransport { writer: Some(Box::new(stdin)), reader: Some(Box::new(stdout)) })
    }

    /// 脚本进程侧：用本进程的 stdin/stdout 建管道。
    ///
    /// 注意：stdout 是二进制帧流，面向人的日志必须写 stderr。
    pub fn from_stdio() -> Result<PipeTransport, IpcError> {
        Ok(PipeTransport {
            writer: Some(Box::new(std::io::stdout())),
            reader: Some(Box::new(std::io::stdin())),
        })
    }

    /// 测试用：直接注入一对读写句柄（仍是安全 API）。
    pub fn from_io<W: Write + Send + 'static, R: Read + Send + 'static>(
        writer: W,
        reader: R,
    ) -> PipeTransport {
        PipeTransport { writer: Some(Box::new(writer)), reader: Some(Box::new(reader)) }
    }
}

impl Transport for PipeTransport {
    fn send(&mut self, frame: &Frame) -> Result<(), IpcError> {
        if frame.payload.len() > MAX_PAYLOAD {
            return Err(frame_error(FrameError::PayloadTooLarge(frame.payload.len())));
        }
        let writer = self.writer.as_mut().ok_or(IpcError::Closed)?;
        let mut bytes = Vec::with_capacity(HEADER_LEN + frame.payload.len());
        encode(frame, &mut bytes);
        writer.write_all(&bytes).map_err(|error| {
            IpcError::Io(format!("写入 IPC 管道失败：{error}"))
        })?;
        writer.flush().map_err(|error| IpcError::Io(format!("刷新 IPC 管道失败：{error}")))
    }

    fn recv(&mut self) -> Result<Frame, IpcError> {
        let reader = self.reader.as_mut().ok_or(IpcError::Closed)?;
        // 先只读 13 字节头，按 header 中的长度判断上限，**不提前分配大缓冲**。
        let mut header_bytes = [0u8; HEADER_LEN];
        read_exact_or_closed(reader, &mut header_bytes)?;
        let header = decode_header(&header_bytes).map_err(frame_error)?;
        let mut payload = vec![0u8; header.payload_len as usize];
        if !payload.is_empty() {
            read_exact_or_closed(reader, &mut payload)?;
        }
        Ok(Frame {
            kind: header.kind,
            flags: header.flags,
            req_id: header.req_id,
            payload,
        })
    }

    fn shutdown(&mut self) {
        self.writer.take();
        self.reader.take();
    }

    fn reader_half(&mut self) -> Option<Box<dyn Transport + Send>> {
        Some(Box::new(PipeTransport { writer: None, reader: self.reader.take() }))
    }
}

impl std::fmt::Debug for PipeTransport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PipeTransport")
            .field("writer_open", &self.writer.is_some())
            .field("reader_open", &self.reader.is_some())
            .finish()
    }
}

/// TCP 传输骨架（M6-16）：与管道共用同一套帧，不注册远端节点、不做任务迁移。
pub struct TcpTransport {
    stream: TcpStream,
    peer: String,
}

impl TcpTransport {
    /// 主动连接本地地址（如 `127.0.0.1:39017`）。
    pub fn connect(address: &str) -> Result<TcpTransport, IpcError> {
        let stream = TcpStream::connect(address)
            .map_err(|error| IpcError::Io(format!("无法连接 {address}：{error}")))?;
        Ok(TcpTransport { stream, peer: address.to_string() })
    }

    /// 从已接受的 socket 建传输。
    pub fn from_stream(stream: TcpStream) -> TcpTransport {
        let peer = stream
            .peer_addr()
            .map(|address| address.to_string())
            .unwrap_or_else(|_| "未知对端".to_string());
        TcpTransport { stream, peer }
    }

    /// 在监听器上接受一个连接。
    pub fn accept(listener: &TcpListener) -> Result<TcpTransport, IpcError> {
        let (stream, address) = listener.accept().map_err(|error| {
            IpcError::Io(format!("接受 IPC 连接失败：{error}"))
        })?;
        Ok(TcpTransport { stream, peer: address.to_string() })
    }

    /// 对端地址（中文文案里可定位）。
    pub fn peer(&self) -> &str {
        &self.peer
    }

    /// 设置接收超时，便于上层做非阻塞轮询。
    pub fn set_read_timeout(&self, timeout: Option<std::time::Duration>) -> Result<(), IpcError> {
        self.stream.set_read_timeout(timeout).map_err(|error| {
            IpcError::Io(format!("设置 IPC 接收超时失败：{error}"))
        })
    }
}

impl Transport for TcpTransport {
    fn send(&mut self, frame: &Frame) -> Result<(), IpcError> {
        if frame.payload.len() > MAX_PAYLOAD {
            return Err(frame_error(FrameError::PayloadTooLarge(frame.payload.len())));
        }
        let mut bytes = Vec::with_capacity(HEADER_LEN + frame.payload.len());
        encode(frame, &mut bytes);
        self.stream.write_all(&bytes).map_err(|error| {
            IpcError::Io(format!("发往 {} 失败：{error}", self.peer))
        })
    }

    fn recv(&mut self) -> Result<Frame, IpcError> {
        let mut header_bytes = [0u8; HEADER_LEN];
        read_exact_or_closed(&mut self.stream, &mut header_bytes)?;
        let header = decode_header(&header_bytes).map_err(frame_error)?;
        let mut payload = vec![0u8; header.payload_len as usize];
        if !payload.is_empty() {
            read_exact_or_closed(&mut self.stream, &mut payload)?;
        }
        Ok(Frame {
            kind: header.kind,
            flags: header.flags,
            req_id: header.req_id,
            payload,
        })
    }

    fn shutdown(&mut self) {
        let _ = self.stream.shutdown(Shutdown::Both);
    }

    fn reader_half(&mut self) -> Option<Box<dyn Transport + Send>> {
        self.stream.try_clone().ok().map(|stream| {
            Box::new(TcpTransport { stream, peer: self.peer.clone() }) as Box<dyn Transport + Send>
        })
    }
}

impl std::fmt::Debug for TcpTransport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TcpTransport").field("peer", &self.peer).finish_non_exhaustive()
    }
}

/// 构造握手请求帧（`req_id` 由调用方给，内核侧为 1）。
pub fn hello_frame(hello: &Hello, req_id: u32) -> Frame {
    Frame {
        kind: MessageKind::Hello.as_u16(),
        flags: 0,
        req_id,
        payload: json_to_vec(&hello_to_json(hello)),
    }
}

/// 构造握手应答帧。
pub fn handshake_ack_frame(hello: &Hello, req_id: u32) -> Frame {
    Frame {
        kind: MessageKind::HelloAck.as_u16(),
        flags: 0,
        req_id,
        payload: json_to_vec(&hello_to_json(hello)),
    }
}

/// 从握手帧负载解析 Hello，主版本不符时返回需要断开的帧错误。
fn peer_hello(frame: &Frame, expected: MessageKind) -> Result<Hello, IpcError> {
    if frame.kind != expected.as_u16() {
        return Err(IpcError::Protocol(format!(
            "握手顺序错误：期望类型编号 {}，实际收到 {}",
            expected.as_u16(),
            frame.kind
        )));
    }
    let text = std::str::from_utf8(&frame.payload)
        .map_err(|_| IpcError::Protocol("握手负载不是合法的 UTF-8 文本".to_string()))?;
    let json = parse_json(text)
        .map_err(|error| IpcError::Protocol(format!("握手负载 JSON 解析失败：{error}")))?;
    Ok(hello_from_json(&json))
}

fn check_major(local: &Hello, remote: &Hello) -> Result<(), IpcError> {
    if local.proto_major != remote.proto_major {
        return Err(IpcError::Frame(FrameError::VersionMismatch { got: remote.proto_major }));
    }
    Ok(())
}

/// 协商后的次版本：取两端较小值，其余字段保留对端信息。
fn negotiated_remote(local: &Hello, remote: &Hello) -> Hello {
    let mut result = remote.clone();
    result.proto_minor = local.proto_minor.min(remote.proto_minor);
    result
}

/// 主动握手：发出 `Hello`，收 `HelloAck`，返回协商后的对端描述。
pub fn handshake(transport: &mut dyn Transport, local: &Hello) -> Result<HelloAck, IpcError> {
    transport.send(&hello_frame(local, 1))?;
    let frame = transport.recv()?;
    if frame.req_id != 1 {
        return Err(IpcError::Protocol(format!(
            "握手应答的请求编号应为 1，实际为 {}，连接需要重置",
            frame.req_id
        )));
    }
    let remote = peer_hello(&frame, MessageKind::HelloAck)?;
    check_major(local, &remote)?;
    Ok(negotiated_remote(local, &remote))
}

/// 被动握手：收 `Hello`，回 `HelloAck`，返回协商后的对端描述。
pub fn accept_handshake(transport: &mut dyn Transport, local: &Hello) -> Result<Hello, IpcError> {
    let frame = transport.recv()?;
    if frame.req_id == 0 {
        return Err(IpcError::Protocol("握手请求不能是通知（请求编号不得为 0）".to_string()));
    }
    let remote = peer_hello(&frame, MessageKind::Hello)?;
    check_major(local, &remote)?;
    let ack = Hello {
        proto_major: local.proto_major,
        proto_minor: local.proto_minor.min(remote.proto_minor),
        kernel_version: local.kernel_version.clone(),
        features: local.features.clone(),
    };
    transport.send(&handshake_ack_frame(&ack, frame.req_id))?;
    Ok(negotiated_remote(local, &remote))
}

/// 测试辅助：用内存缓冲解码一帧（不产生任何 I/O）。
pub fn decode_frame(bytes: &[u8]) -> Result<(Frame, usize), FrameError> {
    decode(bytes)
}
