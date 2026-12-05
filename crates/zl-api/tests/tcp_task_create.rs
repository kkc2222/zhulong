//! H03 / D-32 验收：经 TCP 调用 `task.create` 成功；只绑 127.0.0.1；
//! 无令牌一律 `E_NO_SCOPE`；令牌缺少作用域也被拒。

use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use zl_api::{bind_local, serve_connection, Kernel, TokenRegistry, LOCAL_BIND};

/// 服务端线程：绑定端口 0 的 listener，串行服务（D-39），测试结束后退出。
struct TestServer {
    port: u16,
    token_hex: String,
    stop: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl TestServer {
    fn start() -> TestServer {
        let listener = bind_local(0).expect("回环绑定不应当失败");
        let port = listener.local_addr().expect("应当能读地址").port();
        let mut kernel = Kernel::new();
        let mut tokens = TokenRegistry::new();
        // 测试令牌固定作用域集；请求侧据此构造合法 / 越权请求。
        let scopes = ["auth", "task:create", "task:read"]
            .iter()
            .map(|scope| scope.to_string())
            .collect::<Vec<_>>();
        let (hex, _) = tokens
            .create(&mut kernel, "TCP 测试", &scopes)
            .expect("应当能创建令牌");
        // 非阻塞 accept 轮询 + 停机旗标：Drop 时可确定性收尾（阻塞 accept
        // 会把 join 卡死，listener 已被 move 进线程无法关停）。
        listener.set_nonblocking(true).expect("应当能设为非阻塞");
        let stop = Arc::new(AtomicBool::new(false));
        let stop_for_thread = stop.clone();
        let handle = std::thread::spawn(move || loop {
            match listener.accept() {
                Ok((stream, _peer)) => {
                    let _ = serve_connection(&mut kernel, &tokens, stream);
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    if stop_for_thread.load(Ordering::SeqCst) {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(2));
                }
                Err(_) => break,
            }
        });
        TestServer { port, token_hex: hex, stop, handle: Some(handle) }
    }

    fn token(&self) -> String {
        // 令牌随实例存储而非进程级环境变量：并行测试共享环境会竞态。
        self.token_hex.clone()
    }

    fn send(&self, payload: &str) -> String {
        let mut stream = TcpStream::connect(("127.0.0.1", self.port)).expect("应当能连上");
        stream.write_all(payload.as_bytes()).expect("应当能写");
        stream.write_all(b"\n").expect("应当能写换行");
        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        reader.read_line(&mut line).expect("应当能读到应答");
        line
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        // 置停机旗标后 join：服务线程在下一轮 accept 轮询里看到旗标即退出。
        self.stop.store(true, Ordering::SeqCst);
        self.handle
            .take()
            .expect("服务线程应当还在")
            .join()
            .expect("服务线程不应当 panic");
    }
}

#[test]
fn 绑定地址常量与监听地址都是回环() {
    // D-32 / R6：源码级常量 + 监听地址断言。
    assert_eq!(LOCAL_BIND, "127.0.0.1");
    let listener = bind_local(0).expect("应当能绑定");
    let addr = listener.local_addr().expect("应当能读地址");
    assert_eq!(addr.ip().to_string(), "127.0.0.1", "TCP 只允许绑定 127.0.0.1");
}

#[test]
fn 经_tcp_调用_task_create_成功() {
    let server = TestServer::start();
    let token = server.token();
    let response = server.send(&format!(
        r#"{{"id":1,"token":"{token}","method":"task.create","params":{{"name":"TCP 任务"}}}}"#
    ));
    assert!(response.contains(r#""ok":true"#), "实际应答：{response}");
    assert!(response.contains(r#""task_id":"T-1""#), "实际应答：{response}");
    assert!(response.contains(r#""state":"已创建""#), "实际应答：{response}");
}

#[test]
fn 无令牌请求一律_no_scope() {
    let server = TestServer::start();
    let response = server.send(r#"{"id":2,"method":"task.create","params":{"name":"无令牌"}}"#);
    assert!(response.contains(r#""code":"E_NO_SCOPE""#), "实际应答：{response}");
    // 请求携带 token 字段但值错误同样被拒。
    let bad = server.send(r#"{"id":3,"token":"00","method":"task.create","params":{}}"#);
    assert!(bad.contains(r#""code":"E_NO_SCOPE""#), "实际应答：{bad}");
}

#[test]
fn 令牌缺少作用域的方法被拒() {
    let server = TestServer::start();
    let token = server.token();
    // 测试令牌只有 task:create / task:read，没有 task:cancel。
    let response = server.send(&format!(
        r#"{{"id":4,"token":"{token}","method":"task.cancel","params":{{"task_id":"T-1"}}}}"#
    ));
    assert!(response.contains(r#""code":"E_NO_SCOPE""#), "实际应答：{response}");
    assert!(response.contains("task:cancel"), "错误要指出缺的作用域：{response}");
}

#[test]
fn 超长行被拒并断开() {
    let server = TestServer::start();
    let token = server.token();
    let long = format!(
        r#"{{"id":5,"token":"{token}","method":"task.create","params":{{"name":"{}"}}}}"#,
        "长".repeat(zl_api::MAX_LINE_BYTES)
    );
    let mut stream = std::net::TcpStream::connect(("127.0.0.1", server.port)).expect("应当能连上");
    stream.write_all(long.as_bytes()).expect("应当能写");
    stream.write_all(b"\n").expect("应当能写换行");
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).expect("超长行应当收到错误应答");
    assert!(line.contains(r#""code":"E_INVALID_PARAMS""#), "实际应答：{line}");
    // 断开后对端应当关闭：再读应当 EOF。
    let mut again = String::new();
    let read = reader.read_line(&mut again).expect("连接不应异常");
    assert_eq!(read, 0, "超长行之后连接应当被断开");
}
