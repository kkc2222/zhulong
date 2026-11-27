//! 验收 D-02：请求行与请求头不允许注入，非法请求一律在建连前被拒绝。
//!
//! 缺陷现象：请求头是拿字符串拼出来的，方法名、路径、请求头的名字与值
//! 里要是能塞进 `\r\n`，就能往一条请求里塞进第二条请求（请求走私）。
//!
//! 期望：下面五类注入**全部**返回 `NetError::InvalidRequest`，而且**一个字节
//! 都不会发到网络上**（不建连、不写请求头）。
//!
//! 顺带验收 `User-Agent` 的优先级：请求里带了就用请求里的，没带才用
//! 客户端的默认值——网络上下文的「客户端身份」靠这个生效。
//!
//! # 与 URL 层的关系
//!
//! URL 层在**解析阶段**就把路径与查询规范化成了百分号编码（裸的空格与
//! 非 ASCII 字符都变成 `%XX`），所以正常解析出来的请求目标一定是合法的
//! ASCII 串。这一层是**纵深防御**：`Url` 的字段是 `pub` 的，手工构造的
//! `Url` 可能绕过解析器，因此下面四条**路径类**用例都**直接改字段**来构造
//! 非法目标——断言的强度没有降低，反而更明确地钉住了「守卫是最后一道网」。
//!
//! `InvalidRequest` 与 `InvalidUrl` 的分工：`InvalidUrl` 只用于 **URL 本身**
//! 的问题（解析失败、主机为空、端口非法）；「请求本身」不合法一律用
//! `InvalidRequest`（架构 §9.2 的**调用方错误**，重试没有意义）。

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
        matches!(error, NetError::InvalidRequest(_)),
        "应当在建连前被拒绝，实际是：{error}"
    );
    assert!(
        receiver.recv_timeout(Duration::from_millis(300)).is_err(),
        "非法请求不应当发到网络上"
    );
}

/// 绕开 URL 解析器，直接把路径改成非法形态。
///
/// URL 层在解析阶段就会把空格、控制符与非 ASCII 字符编码掉，所以要验
/// 「请求守卫会挡住非法请求目标」，只能绕过解析器——这也正是守卫存在的
/// 理由：`Url` 的字段是 `pub` 的，手工构造的 `Url` 同样必须被挡住。
fn with_raw_path(address: SocketAddr, raw: &str) -> Request {
    let mut request = Request::get(&format!("http://{address}/ok")).expect("URL 应当能解析");
    request.url.path = raw.to_string();
    request
}

#[test]
fn 请求行里不能有_crlf_注入() {
    let (address, receiver) = spawn_server();
    let request = with_raw_path(address, "/a\r\nX-Injected: 1");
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
    // 请求行里不允许出现裸空格。URL 层会把空格编码成 `%20`（所以正常
    // 解析出来的 URL 不会走到这里），但手工构造的 URL 必须在建连前被挡住。
    let (address, receiver) = spawn_server();
    let request = with_raw_path(address, "/a b");
    assert_rejected(&request, &receiver);
}

#[test]
fn 路径里有控制字符会被拒绝() {
    let (address, receiver) = spawn_server();
    let request = with_raw_path(address, "/a\u{0}b");
    assert_rejected(&request, &receiver);
}

#[test]
fn 路径里有非_ascii_字符会被拒绝() {
    // 请求行必须是 ASCII：非 ASCII 的路径应当先做百分号编码。
    let (address, receiver) = spawn_server();
    let request = with_raw_path(address, "/中文");
    assert_rejected(&request, &receiver);
}

#[test]
fn 路径里的空格被_url_层编码后照常发出() {
    // 另一半：URL 层已经做规范化，所以带空格的地址**不再**被拒绝，
    // 而是被编码成 `%20` 后照常发出去（服务器收到的请求行里没有裸空格）。
    let (address, receiver) = spawn_server();
    let request = Request::get(&format!("http://{address}/a b")).expect("URL 应当能解析");
    assert_eq!(request.url.path, "/a%20b");
    HttpClient::new()
        .with_timeout(Duration::from_secs(5))
        .send(&request)
        .expect("编码过的请求应当能发出去");

    let head = receiver.recv_timeout(Duration::from_secs(3)).expect("服务器应当收到请求");
    let request_line = head.lines().next().unwrap_or("");
    assert_eq!(request_line, "GET /a%20b HTTP/1.1", "请求行应当是编码后的形态");
    // 请求**目标**里不能有裸空格（请求行里分隔方法与版本的两个空格不算）。
    let target = request_line
        .strip_prefix("GET ")
        .and_then(|rest| rest.strip_suffix(" HTTP/1.1"))
        .expect("请求行应当能拆出请求目标");
    assert_eq!(target, "/a%20b");
    assert!(!target.contains(' '), "请求目标里不能有裸空格：{target:?}");
    assert!(target.is_ascii(), "请求目标必须是 ASCII：{target:?}");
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
