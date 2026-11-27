//! 验收 D-02：请求行与请求头不允许注入，非法请求一律在建连前被拒绝。
//!
//! 缺陷现象：请求头是拿字符串拼出来的，方法名、路径、请求头的名字与值
//! 里要是能塞进 `\r\n`，就能往一条请求里塞进第二条请求（请求走私）。
//!
//! 期望：下面五类注入**全部**返回 `NetError::InvalidUrl`，而且**一个字节
//! 都不会发到网络上**（不建连、不写请求头）。
//!
//! 顺带验收 `User-Agent` 的优先级：请求里带了就用请求里的，没带才用
//! 客户端的默认值——网络上下文的「客户端身份」靠这个生效。

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::mpsc::{channel, Receiver};
use std::thread;
use std::time::Duration;

use zl_net::http::{HttpClient, NetError, Request};

/// 起一个本地服务器：把收到的请求头送进通道。
fn spawn_server() -> (SocketAddr, Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("应当能监听本地端口");
    let address = listener.local_addr().expect("应当能拿到本地地址");
    let (sender, receiver) = channel::<String>();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            let head = read_head(&mut stream);
            let _ = sender.send(head);
            let response = "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok";
            let _ = stream.write_all(response.as_bytes());
        }
    });
    (address, receiver)
}

/// 读走请求头（到 `\r\n\r\n` 为止），返回原始文本。
fn read_head(stream: &mut TcpStream) -> String {
    let mut buffer: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 1024];
    loop {
        if buffer.windows(4).any(|window| window == b"\r\n\r\n") {
            break;
        }
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(read) => buffer.extend_from_slice(&chunk[..read]),
            Err(_) => break,
        }
    }
    String::from_utf8_lossy(&buffer).into_owned()
}

/// 断言：这个请求被拒绝了，而且**没有**发到网络上。
fn assert_rejected(request: &Request, receiver: &Receiver<String>) {
    let error = HttpClient::new().with_timeout(Duration::from_secs(5)).send(request).unwrap_err();
    assert!(
        matches!(error, NetError::InvalidUrl(_)),
        "应当在建连前被拒绝，实际是：{error}"
    );
    assert!(
        receiver.recv_timeout(Duration::from_millis(300)).is_err(),
        "非法请求不应当发到网络上"
    );
}

#[test]
fn 请求行里不能有_crlf_注入() {
    let (address, receiver) = spawn_server();
    let request = Request::get(&format!("http://{address}/a\r\nX-Injected: 1"))
        .expect("URL 应当能解析");
    assert_rejected(&request, &receiver);
}

#[test]
fn 请求头_的名字_里不能有注入() {
    let (address, receiver) = spawn_server();
    let request = Request::get(&format!("http://{address}/"))
        .expect("URL 应当能解析")
        .with_header("X-Test\r\nX-Injected", "1");
    assert_rejected(&request, &receiver);
}

#[test]
fn 请求头_的值_里不能有_crlf_注入() {
    let (address, receiver) = spawn_server();
    let request = Request::get(&format!("http://{address}/"))
        .expect("URL 应当能解析")
        .with_header("X-Test", "a\r\nX-Injected: 1");
    assert_rejected(&request, &receiver);
}

#[test]
fn 方法名里不能有注入() {
    let (address, receiver) = spawn_server();
    let mut request = Request::get(&format!("http://{address}/")).expect("URL 应当能解析");
    request.method = "GET /x HTTP/1.1\r\nX-Injected: 1".to_string();
    assert_rejected(&request, &receiver);
}

#[test]
fn 路径里有空格会被拒绝() {
    // v1 的 URL 层不做 WHATWG 的百分号编码归一（路径里的空格原样保留），
    // 所以这一层负责挡住它：宁可报错，也不发一个畸形的请求行。
    let (address, receiver) = spawn_server();
    let request = Request::get(&format!("http://{address}/a b")).expect("URL 应当能解析");
    assert_rejected(&request, &receiver);
}

#[test]
fn 路径里有控制字符会被拒绝() {
    let (address, receiver) = spawn_server();
    let request = Request::get(&format!("http://{address}/a\u{0}b")).expect("URL 应当能解析");
    assert_rejected(&request, &receiver);
}

#[test]
fn 路径里有非_ascii_字符会被拒绝() {
    // 请求行必须是 ASCII：非 ASCII 的路径应当先做百分号编码。
    let (address, receiver) = spawn_server();
    let request = Request::get(&format!("http://{address}/中文")).expect("URL 应当能解析");
    assert_rejected(&request, &receiver);
}

#[test]
fn 请求里的_user_agent_优先于客户端默认值() {
    let (address, receiver) = spawn_server();
    let request = Request::get(&format!("http://{address}/"))
        .expect("URL 应当能解析")
        .with_header("User-Agent", "Mine/1.0");
    let client = HttpClient::new().with_user_agent("Default/1.0");
    client.send(&request).expect("请求应当成功");

    let head = receiver.recv_timeout(Duration::from_secs(3)).expect("服务器应当收到请求");
    assert!(head.contains("User-Agent: Mine/1.0\r\n"), "请求里的 UA 应当优先：{head}");
    assert!(!head.contains("Default/1.0"), "客户端默认值不该同时出现：{head}");
    assert_eq!(head.matches("User-Agent:").count(), 1, "UA 只能有一条：{head}");
}

#[test]
fn 请求不带_user_agent_时用客户端默认值() {
    let (address, receiver) = spawn_server();
    let request = Request::get(&format!("http://{address}/")).expect("URL 应当能解析");
    let client = HttpClient::new().with_user_agent("Default/1.0");
    client.send(&request).expect("请求应当成功");

    let head = receiver.recv_timeout(Duration::from_secs(3)).expect("服务器应当收到请求");
    assert!(head.contains("User-Agent: Default/1.0\r\n"), "应当用客户端默认值：{head}");
}
