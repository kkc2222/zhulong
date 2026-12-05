//! 行式传输端口（H03 / D-32 / 歧义 A 定稿）。
//!
//! 形态对齐 `zl-ipc::Transport`（阻塞、Send、可关停），但按「一行一个 JSON」
//! 收发，**不复用** 13 字节帧头（歧义 A 定稿）。两种实现：
//!
//! - [`StdioLineTransport`]：`std::io::stdin` / `stdout`（本地服务与 MCP）；
//! - [`TcpLineTransport`]：**只**从绑定 [`LOCAL_BIND`]（127.0.0.1）的
//!   listener accept（D-32 源码级约束，R6）。
//!
//! 本文件不碰 `zl-ipc` 的任何类型与文件（红线）。

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream, Shutdown};

use zl_platform::PlatformError;

/// TCP 只允许绑定本机回环（D-32：源码级常量 + 断言测试，R6）。
pub const LOCAL_BIND: &str = "127.0.0.1";

/// 本地服务的错误：全部简体中文。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerError {
    /// 系统调用失败（bind / accept / 读写）。
    Io(String),
    /// 对端关闭连接（读循环的正常结束信号）。
    Closed,
}

impl std::fmt::Display for ServerError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ServerError::Io(message) => write!(formatter, "本地服务系统调用失败：{message}"),
            ServerError::Closed => write!(formatter, "对端已关闭连接"),
        }
    }
}

impl std::error::Error for ServerError {}

impl From<std::io::Error> for ServerError {
    fn from(error: std::io::Error) -> ServerError {
        ServerError::Io(error.to_string())
    }
}

impl From<PlatformError> for ServerError {
    fn from(error: PlatformError) -> ServerError {
        ServerError::Io(error.to_string())
    }
}

/// 行式传输端口：阻塞、Send、可关停（形态对齐 zl-ipc::Transport）。
pub trait LineTransport: Send {
    /// 读一行（含换行符剥除）；对端关闭返回 [`ServerError::Closed`]。
    fn read_line(&mut self) -> Result<String, ServerError>;

    /// 写一行（自动补换行并 flush）。
    fn write_line(&mut self, line: &str) -> Result<(), ServerError>;

    /// 关闭连接（可重复调用）。
    fn shutdown(&mut self);
}

/// stdio 行式传输：`std::io::stdin` 读、`stdout` 写（本地服务与 MCP 共用）。
#[derive(Debug, Default)]
pub struct StdioLineTransport;

impl StdioLineTransport {
    /// 构造（stdin / stdout 由标准库持有，无状态）。
    pub fn new() -> StdioLineTransport {
        StdioLineTransport
    }
}

impl LineTransport for StdioLineTransport {
    fn read_line(&mut self) -> Result<String, ServerError> {
        let mut line = String::new();
        let read = std::io::stdin().read_line(&mut line)?;
        if read == 0 {
            // EOF：stdin 关闭，循环正常结束。
            return Err(ServerError::Closed);
        }
        Ok(line.trim_end_matches(['\n', '\r']).to_string())
    }

    fn write_line(&mut self, line: &str) -> Result<(), ServerError> {
        let mut out = std::io::stdout().lock();
        out.write_all(line.as_bytes())?;
        out.write_all(b"\n")?;
        out.flush()?;
        Ok(())
    }

    fn shutdown(&mut self) {
        // stdio 不支持也不需要关停：EOF 由调用方关闭 stdin 触发。
    }
}

/// TCP 行式传输：包裹一条**已 accept** 的连接流。
///
/// 只能从绑定 [`LOCAL_BIND`] 的 listener accept（D-32）；本类型不做任何
/// 监听，监听与 accept 由 [`crate::local_server`] 收口。
#[derive(Debug)]
pub struct TcpLineTransport {
    stream: Option<TcpStream>,
}

impl TcpLineTransport {
    /// 从一条已 accept 的连接流构造（流必须来自绑定 LOCAL_BIND 的 listener）。
    pub fn new(stream: TcpStream) -> TcpLineTransport {
        // Windows 上 accept 出来的流会继承 listener 的非阻塞模式；本传输层
        // 的读写契约是阻塞式，这里显式恢复（非阻塞 listener 只用于 accept
        // 层面的确定性收尾，不影响连接内的阻塞读写）。
        let _ = TcpStream::set_nonblocking(&stream, false);
        TcpLineTransport { stream: Some(stream) }
    }

    /// 当前连接的对端地址（测试与日志用）。
    pub fn peer_addr(&self) -> Result<std::net::SocketAddr, ServerError> {
        self.stream
            .as_ref()
            .and_then(|stream| stream.peer_addr().ok())
            .ok_or(ServerError::Closed)
    }
}

impl LineTransport for TcpLineTransport {
    fn read_line(&mut self) -> Result<String, ServerError> {
        let Some(stream) = self.stream.as_mut() else {
            return Err(ServerError::Closed);
        };
        // 超限丢弃上限：恶意对端不发换行时最多丢 8 MiB 就断开，不无限读。
        const DISCARD_LIMIT: usize = 8 * 1024 * 1024;
        let mut line: Vec<u8> = Vec::new();
        let mut discarded: usize = 0;
        let mut overlong = false;
        let mut byte = [0u8; 1];
        loop {
            let read = stream.read(&mut byte)?;
            if read == 0 {
                if line.is_empty() && discarded == 0 {
                    // 未读到任何字节就 EOF：对端关闭。
                    return Err(ServerError::Closed);
                }
                break;
            }
            if byte[0] == b'\n' {
                break;
            }
            if line.len() <= crate::envelope::MAX_LINE_BYTES {
                // 内容封顶在 MAX+1：既保留「确实超长」的证据，又不吃掉内存。
                line.push(byte[0]);
            } else {
                overlong = true;
            }
            if overlong {
                discarded += 1;
                if discarded > DISCARD_LIMIT {
                    return Err(ServerError::Io(
                        "单行超过上限且一直未遇到换行，已断开".to_string(),
                    ));
                }
            }
        }
        while matches!(line.last(), Some(b'\r')) {
            line.pop();
        }
        // 超长行把封顶内容原样交回：服务层检测到长度超过上限后按 D-32
        // 回 `E_INVALID_PARAMS` 并断开（§5.4 纪律 ②）。用 lossy 转换：
        // 封顶可能切断多字节 UTF-8 字符（截断尾部 ≤2 字节 → 一个 3 字节
        // U+FFFD），转换后长度仍 ≥ 封顶长度，超长判定不受影响；普通长度
        // 的非 UTF-8 行也会在 JSON 解析层回错，而不是直接断连。
        Ok(String::from_utf8_lossy(&line).into_owned())
    }

    fn write_line(&mut self, line: &str) -> Result<(), ServerError> {
        let Some(stream) = self.stream.as_mut() else {
            return Err(ServerError::Closed);
        };
        stream.write_all(line.as_bytes())?;
        stream.write_all(b"\n")?;
        stream.flush()?;
        Ok(())
    }

    fn shutdown(&mut self) {
        if let Some(stream) = self.stream.take() {
            // 半关闭写方向即可，读方向随 drop 关闭；重复调用是空操作。
            let _ = stream.shutdown(Shutdown::Both);
        }
    }
}

/// 绑定本机回环地址（D-32：唯一允许的监听入口；端口 0 由系统分配）。
pub fn bind_local(port: u16) -> Result<TcpListener, ServerError> {
    let listener = TcpListener::bind((LOCAL_BIND, port))?;
    // 源码级断言：绑定的地址必须是本机回环（R6 / D-32）。
    let bound = listener.local_addr()?;
    debug_assert_eq!(bound.ip().to_string(), LOCAL_BIND, "TCP 只允许绑定 127.0.0.1");
    Ok(listener)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 本地回环常量必须是_127_0_0_1() {
        // D-32 / R6：源码级常量断言，防止有人把监听地址改成通配。
        assert_eq!(LOCAL_BIND, "127.0.0.1");
    }

    #[test]
    fn 绑定地址总是回环且端口可指定为零() {
        let listener = bind_local(0).expect("回环绑定不应当失败");
        let addr = listener.local_addr().expect("应当能读出绑定地址");
        assert_eq!(addr.ip().to_string(), "127.0.0.1", "绑定地址必须回环");
        assert!(addr.port() > 0, "端口 0 应当由系统分配出实际端口");
    }

    #[test]
    fn tcp_传输的行读写往返一致() {
        let listener = bind_local(0).expect("应当能绑定");
        let port = listener.local_addr().expect("应当能读地址").port();
        let server_thread = std::thread::spawn(move || {
            let (stream, _peer) = listener.accept().expect("应当能 accept");
            let mut transport = TcpLineTransport::new(stream);
            let line = transport.read_line().expect("应当能读一行");
            transport.write_line(&format!("回显：{line}")).expect("应当能写回");
            transport.shutdown();
        });
        let mut client = TcpLineTransport::new(
            std::net::TcpStream::connect(("127.0.0.1", port)).expect("应当能连上"),
        );
        client.write_line("你好").expect("应当能写");
        let line = client.read_line().expect("应当能读回");
        assert_eq!(line, "回显：你好");
        server_thread.join().expect("服务线程不应当 panic");
    }

    #[test]
    fn 对端关闭后读返回_closed() {
        let listener = bind_local(0).expect("应当能绑定");
        let port = listener.local_addr().expect("应当能读地址").port();
        let server_thread = std::thread::spawn(move || {
            let (stream, _peer) = listener.accept().expect("应当能 accept");
            let mut transport = TcpLineTransport::new(stream);
            transport.read_line().expect_err("对端关闭应当返回 Closed");
        });
        let client = std::net::TcpStream::connect(("127.0.0.1", port)).expect("应当能连上");
        drop(client);
        server_thread.join().expect("服务线程不应当 panic");
    }
}
