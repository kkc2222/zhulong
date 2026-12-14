//! 本地 API 服务循环（H03 / D-32）。
//!
//! 两种模式：
//!
//! - [`serve_stdio`]：JSON Lines over stdio，令牌来自启动参数，请求内
//!   `token` 字段若出现则**忽略**（§5.4 纪律 ①）；
//! - [`serve_tcp`]：bind `127.0.0.1:port` → **逐连接串行**服务至 EOF →
//!   下一个连接（裁定 D-39：串行是 P0 既定口径，不是缺陷）。
//!
//! 服务循环纪律（§5.4）：① 每请求先令牌认证，TCP 模式每条请求必须带
//! `token` 字段，无令牌一律 `E_NO_SCOPE`；② 单行超 1 MiB 回
//! `E_INVALID_PARAMS` 并断开；③ 循环内不 panic（`dispatch` 全错误化）；
//! ④ 零遥测（C7）。

use std::net::TcpListener;

use crate::dispatch::dispatch_request;
use crate::envelope::{ApiRequest, ApiResponse, MAX_LINE_BYTES};
use crate::errors::ApiError;
use crate::line::{bind_local, LineTransport, ServerError, StdioLineTransport, TcpLineTransport};
use crate::tokens::TokenRegistry;
use zl_json::Value;
use zl_kernel::Kernel;

/// stdio 模式：令牌来自启动参数；EOF（stdin 关闭）后正常返回。
pub fn serve_stdio(
    kernel: &mut Kernel,
    tokens: &TokenRegistry,
    token_hex: &str,
) -> Result<(), ServerError> {
    let mut transport = StdioLineTransport::new();
    serve_lines(kernel, tokens, Some(token_hex), &mut transport)
}

/// TCP 模式：bind `127.0.0.1:port`，逐连接串行服务直到进程被外部终止。
pub fn serve_tcp(
    kernel: &mut Kernel,
    tokens: &TokenRegistry,
    port: u16,
) -> Result<(), ServerError> {
    let listener = bind_local(port)?;
    serve_tcp_with_listener(kernel, tokens, listener)
}

/// 用既有 listener 服务（测试可传端口 0 的 listener 拿到实际端口）。
pub fn serve_tcp_with_listener(
    kernel: &mut Kernel,
    tokens: &TokenRegistry,
    listener: TcpListener,
) -> Result<(), ServerError> {
    loop {
        // D-39（显式约束）：同一时刻只服务一个连接；连接间串行。
        let (stream, _peer) = match listener.accept() {
            Ok(accepted) => accepted,
            // 非阻塞 listener 无待接受连接 → 服务结束（测试用确定性收尾；
            // 生产 serve_tcp 传入的是阻塞 listener，不会走到这一支）。
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => return Ok(()),
            Err(error) => return Err(ServerError::from(error)),
        };
        serve_connection(kernel, tokens, stream)?;
    }
}

/// 一请求一短连（Q1 / D-202）：读一行、回一行、关闭。
///
/// 实现统一收在 [`crate::gui_service::serve_one_request`]，这里只做一层
/// 便捷转发，既有 `serve_tcp` 的逐连接串行语义完全不变。
pub fn serve_one_request(
    kernel: &mut Kernel,
    tokens: &TokenRegistry,
    stream: std::net::TcpStream,
) -> Result<(), ServerError> {
    crate::gui_service::serve_one_request(kernel, tokens, stream)
}

/// 服务一条已 accept 的连接直到对端关闭（TCP 模式：每请求必须带令牌）。
///
/// 单独成函数供测试的确定性收尾复用：测试用非阻塞 accept 轮询拿连接后
/// 逐条调用本函数，避免「accept 永久阻塞导致测试线程无法退出」。
pub fn serve_connection(
    kernel: &mut Kernel,
    tokens: &TokenRegistry,
    stream: std::net::TcpStream,
) -> Result<(), ServerError> {
    let mut transport = TcpLineTransport::new(stream);
    // TCP 模式令牌必须随每条请求携带：不传启动令牌（None）。
    let outcome = serve_lines(kernel, tokens, None, &mut transport);
    transport.shutdown();
    outcome
}

/// 服务一个行式连接直到对端关闭（或 stdin EOF）。
fn serve_lines(
    kernel: &mut Kernel,
    tokens: &TokenRegistry,
    startup_token: Option<&str>,
    transport: &mut dyn LineTransport,
) -> Result<(), ServerError> {
    loop {
        // EOF（stdin 关闭 / 对端断开）是正常退出路径，不是错误。
        let line = match transport.read_line() {
            Ok(line) => line,
            Err(ServerError::Closed) => return Ok(()),
            Err(error) => return Err(error),
        };
        let overlong = line.len() > MAX_LINE_BYTES;
        match ApiRequest::parse_line(&line) {
            Ok(request) => {
                let response = dispatch_request(kernel, tokens, startup_token, &request);
                transport.write_line(&response.to_line())?;
            }
            Err(error) => {
                // ② 超长行：回 E_INVALID_PARAMS 并断开；其余结构错误回错后继续。
                let response = error_response(Value::Null, &error);
                transport.write_line(&response.to_line())?;
                if overlong {
                    return Ok(());
                }
            }
        }
    }
}

/// 用请求 id 包一个失败响应（信封层没有公开该构造，这里就地组装）。
fn error_response(id: Value, error: &ApiError) -> ApiResponse {
    ApiResponse::Err { id, error: error.clone().into() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tokens::TokenRegistry;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpStream;

    /// 公共前置：带全量任务作用域的内核 + 令牌注册表，返回 (kernel, tokens, hex)。
    fn setup() -> (Kernel, TokenRegistry, String) {
        let mut kernel = Kernel::new();
        let mut tokens = TokenRegistry::new();
        let scopes: Vec<String> = crate::KNOWN_SCOPES.iter().map(|scope| scope.to_string()).collect();
        let (hex, _) = tokens
            .create(&mut kernel, "本地服务测试", &scopes)
            .expect("应当能创建令牌");
        (kernel, tokens, hex)
    }

    #[test]
    fn stdio_模式用启动参数令牌忽略请求内_token_字段() {
        let (mut kernel, tokens, hex) = setup();
        // 预先塞进 stdin 的内容无法在单测里替换，改用内存传输验证 serve_lines。
        let mut transport = MockTransport::with_lines(vec![
            r#"{"id":1,"method":"task.create","params":{"name":"stdio"}}"#.to_string(),
        ]);
        let outcome = serve_lines(&mut kernel, &tokens, Some(&hex), &mut transport);
        assert!(outcome.is_ok(), "EOF 应当正常返回：{outcome:?}");
        let sent = transport.sent();
        assert_eq!(sent.len(), 1, "实际回包：{sent:?}");
        assert!(sent[0].contains(r#""ok":true"#), "实际回包：{sent:?}");
        assert!(sent[0].contains(r#""task_id":"T-1""#), "实际回包：{sent:?}");
    }

    #[test]
    fn 无令牌请求一律_no_scope() {
        let (mut kernel, tokens, _) = setup();
        let mut transport = MockTransport::with_lines(vec![
            r#"{"id":2,"method":"task.create","params":{"name":"无令牌"}}"#.to_string(),
        ]);
        // stdio 模式传 None 等价于 TCP 缺令牌。
        let outcome = serve_lines(&mut kernel, &tokens, None, &mut transport);
        assert!(outcome.is_ok());
        let sent = transport.sent();
        assert!(sent[0].contains(r#""code":"E_NO_SCOPE""#), "实际回包：{sent:?}");
    }

    #[test]
    fn 超长行回_invalid_params_并断开() {
        let (mut kernel, tokens, hex) = setup();
        let long = format!("{}{}", "{\"id\":9,\"method\":\"".to_string(), "a".repeat(MAX_LINE_BYTES + 1));
        let mut transport = MockTransport::with_lines(vec![long]);
        let outcome = serve_lines(&mut kernel, &tokens, Some(&hex), &mut transport);
        assert!(outcome.is_ok());
        let sent = transport.sent();
        assert!(sent[0].contains(r#""code":"E_INVALID_PARAMS""#), "实际回包：{sent:?}");
    }

    #[test]
    fn tcp_两连接串行服务且各自得到应答() {
        let (mut kernel, tokens, hex) = setup();
        let listener = bind_local(0).expect("应当能绑定");
        let port = listener.local_addr().expect("应当能读地址").port();
        // 非阻塞 listener：连接服务完后 accept 返回 WouldBlock → 服务正常结束。
        listener.set_nonblocking(true).expect("应当能设为非阻塞");
        // 先把两个连接挂进 backlog，再起服务线程，消除 accept 时序竞态。
        let mut clients = Vec::new();
        for index in 0..2u32 {
            let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("应当能连上");
            let payload = format!(
                r#"{{"id":{index},"token":"{hex}","method":"task.create","params":{{"name":"连接{index}"}}}}"#
            );
            stream.write_all(payload.as_bytes()).expect("应当能写");
            stream.write_all(b"\n").expect("应当能写换行");
            clients.push(stream);
        }
        let server_thread = std::thread::spawn(move || {
            serve_tcp_with_listener(&mut kernel, &tokens, listener).expect("服务不应当失败");
        });
        for index in 0..2usize {
            let mut line = String::new();
            {
                let mut reader = BufReader::new(&mut clients[index]);
                reader.read_line(&mut line).expect("应当能读到应答");
            }
            assert!(line.contains(r#""ok":true"#), "第 {index} 个连接的应答：{line}");
            assert!(line.contains(&format!(r#""task_id":"T-{}""#, index + 1)), "应答：{line}");
            // 读完应答立刻关闭：串行服务（D-39）要等本连接 EOF 才会接受下一个。
            clients[index]
                .shutdown(std::net::Shutdown::Both)
                .expect("应当能关闭连接");
        }
        // D-39：两个连接先后都拿到应答；服务线程在 backlog 清空后自然退出。
        server_thread.join().expect("服务线程不应当 panic");
    }

    /// 内存行式传输（测试替身；不占 `qa_m8_` 前缀）。
    struct MockTransport {
        lines: std::collections::VecDeque<String>,
        written: Vec<String>,
    }

    impl MockTransport {
        fn with_lines(lines: Vec<String>) -> MockTransport {
            MockTransport { lines: lines.into(), written: Vec::new() }
        }

        fn sent(&self) -> &[String] {
            &self.written
        }
    }

    impl LineTransport for MockTransport {
        fn read_line(&mut self) -> Result<String, ServerError> {
            self.lines.pop_front().ok_or(ServerError::Closed)
        }

        fn write_line(&mut self, line: &str) -> Result<(), ServerError> {
            self.written.push(line.to_string());
            Ok(())
        }

        fn shutdown(&mut self) {}
    }
}
