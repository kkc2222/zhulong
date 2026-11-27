//! 验收：URL 的路径、查询与片段按 RFC 3986 做**规范化百分号编码**。
//!
//! 落点是**解析阶段**（`Url::parse` / `resolve_relative`）：解析出来的
//! `Url` 的 `path` / `query` / `fragment` 就是「已百分号编码」的形态。
//!
//! 为什么必须在解析阶段而不是发送时：网络层拿 `url.to_string()` 当**缓存键**
//! （`zl-netctx` 的缓存与上下文层都用它）。如果只在发送时编码，
//! `/中文` 与 `/%E4%B8%AD` 会占**两条**缓存条目；解析阶段统一规范化之后，
//! 两种写法得到**同一个串**。
//!
//! 顺序按 WHATWG：**先消点段（`..`、`.`），后百分号编码**。
//!
//! 注：Path 编码集**不含** `.`，所以「先编码」也不会把 `..` 编成 `%2E%2E`
//! ——两种顺序在本实现下结果完全相同；按规范顺序是为了与浏览器保持一致、
//! 将来扩展编码集时不引入偏差。
//!
//! 下面的用例是主理人定的硬验收点，最后两条是端到端：真的发一次请求，
//! 看服务器收到的请求行到底是什么。

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::mpsc::{channel, Receiver};
use std::thread;
use std::time::Duration;

use zl_net::http::{HttpClient, NetError, Request};
use zl_net::url::{parse, percent_decode, resolve_relative};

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

/// 从请求行里拆出请求目标（方法与版本之间那一段）。
fn request_target(request_line: &str) -> &str {
    request_line
        .strip_prefix("GET ")
        .and_then(|rest| rest.strip_suffix(" HTTP/1.1"))
        .expect("请求行应当是「方法 目标 版本」的形态")
}

#[test]
fn 路径里的裸_utf8_按_utf8_编码() {
    // 「中」的 UTF-8 编码是 E4 B8 AD，「文」是 E6 96 87。
    let parsed = parse("http://example.com/中").expect("应当能解析");
    assert_eq!(parsed.path, "/%E4%B8%AD");
    assert_eq!(parse("http://example.com/中文").expect("应当能解析").path, "/%E4%B8%AD%E6%96%87");
    // 解码回去能拿回原文。
    assert_eq!(parsed.decoded_path(), "/中");
}

#[test]
fn 查询与片段里的裸_utf8_也按_utf8_编码() {
    let parsed = parse("http://example.com/p?q=中#中").expect("应当能解析");
    assert_eq!(parsed.query.as_deref(), Some("q=%E4%B8%AD"));
    assert_eq!(parsed.fragment.as_deref(), Some("%E4%B8%AD"));
}

#[test]
fn 合法转义原样保留不会被二次编码() {
    // `%` 不在编码集里，所以已经编码过的部分不会被再编码一次。
    let parsed = parse("http://example.com/a%20b?q=%E4%B8%AD").expect("应当能解析");
    assert_eq!(parsed.path, "/a%20b");
    assert_eq!(parsed.query.as_deref(), Some("q=%E4%B8%AD"));
    assert!(!parsed.path.contains("%25"), "不能出现二次编码：{}", parsed.path);
    assert_eq!(parsed.path_and_query(), "/a%20b?q=%E4%B8%AD");
}

#[test]
fn 请求目标里不出现裸空格与裸非_ascii() {
    let parsed = parse("http://example.com/中文?q=中 x").expect("应当能解析");
    let target = parsed.path_and_query();
    assert!(target.is_ascii(), "请求目标必须是 ASCII：{target}");
    assert!(!target.contains(' '), "请求目标里不能有裸空格：{target}");
    assert_eq!(target, "/%E4%B8%AD%E6%96%87?q=%E4%B8%AD%20x");
}

#[test]
fn 序列化再解析得到同一个_url_而且幂等() {
    for text in [
        "http://example.com/中",
        "http://example.com/中文",
        "http://example.com/a%20b",
        "http://example.com/p?q=中#中",
        "http://example.com/a b?q=c d",
        "http://example.com/%E4%B8%AD%E6%96%87",
    ] {
        let first = parse(text).expect("应当能解析");
        let serialized = first.to_string();
        let second = parse(&serialized).expect("序列化之后应当还能解析");
        assert_eq!(first, second, "{text} 往返之后应当不变");
        assert_eq!(serialized, second.to_string(), "{text} 序列化应当幂等");
    }
}

#[test]
fn 裸中文与已编码写法得到同一个串_缓存键不分裂() {
    // 缓存键用 `to_string()`：两种写法必须得到同一个串，
    // 否则同一份资源会占两条缓存条目。
    let bare = parse("http://example.com/中文").expect("应当能解析");
    let encoded = parse("http://example.com/%E4%B8%AD%E6%96%87").expect("应当能解析");
    assert_eq!(bare, encoded);
    assert_eq!(bare.to_string(), encoded.to_string());
}

#[test]
fn 相对解析在中文基准路径下正确() {
    let base = parse("http://example.com/中文/x.html").expect("应当能解析");
    let resolved = resolve_relative(&base, "y.html").expect("应当能解析");
    assert_eq!(resolved.path, "/%E4%B8%AD%E6%96%87/y.html");
    assert_eq!(resolved.to_string(), "http://example.com/%E4%B8%AD%E6%96%87/y.html");
    // 再解析一次还是同一个 URL。
    assert_eq!(parse(&resolved.to_string()).expect("应当能解析"), resolved);
}

#[test]
fn 点段在百分号编码之前消解() {
    // 实现顺序按 WHATWG：先消点段，后编码。
    // 注：Path 编码集不含 `.`，所以先编码也不会把 `..` 编成 `%2E%2E`——
    // 两种顺序在本实现下结果相同。这条用例断言的是**实际行为**：
    // 点段被消解，而用户显式写的 `%2E%2E` 不是点段、原样保留。
    let parsed = parse("http://example.com/a/b/../中文").expect("应当能解析");
    assert_eq!(parsed.path, "/a/%E4%B8%AD%E6%96%87");
    // 用户显式编码的 `..` 不是点段，必须原样保留。
    let encoded = parse("http://example.com/a/%2E%2E/b").expect("应当能解析");
    assert_eq!(encoded.path, "/a/%2E%2E/b");
}

#[test]
fn 请求目标里的控制符被编码() {
    let parsed = parse("http://example.com/a\r\nb").expect("应当能解析");
    assert_eq!(parsed.path, "/a%0D%0Ab");
    assert!(!parsed.path.contains('\r'), "路径里不能有裸 CR：{}", parsed.path);
    assert!(!parsed.path.contains('\n'), "路径里不能有裸 LF：{}", parsed.path);
}

#[test]
fn 片段也被规范化() {
    let parsed = parse("http://example.com/p#中 x").expect("应当能解析");
    assert_eq!(parsed.fragment.as_deref(), Some("%E4%B8%AD%20x"));
    assert_eq!(parsed.to_string(), "http://example.com/p#%E4%B8%AD%20x");
}

#[test]
fn 端到端_服务器收到的是编码后的请求行() {
    let (address, receiver) = spawn_server();
    let client = HttpClient::new().with_timeout(Duration::from_secs(5));
    let request = Request::get(&format!("http://{address}/中文?q=中")).expect("URL 应当能解析");
    client.send(&request).expect("请求应当成功");

    let head = receiver.recv_timeout(Duration::from_secs(3)).expect("服务器应当收到请求");
    let request_line = head.lines().next().unwrap_or("");
    assert_eq!(
        request_line, "GET /%E4%B8%AD%E6%96%87?q=%E4%B8%AD HTTP/1.1",
        "服务器收到的请求行应当是编码后的形态"
    );
    // 请求目标本身必须全是 ASCII，且没有裸空格。
    let target = request_target(request_line);
    assert!(target.is_ascii(), "请求目标必须是 ASCII：{target}");
    assert!(!target.contains(' '), "请求目标里不能有裸空格：{target}");
    // 解码回去能拿回原文。
    let (path, query) = target.split_once('?').expect("请求目标应当能拆出路径与查询");
    assert_eq!(percent_decode(path), "/中文");
    assert_eq!(percent_decode(query), "q=中");
}

#[test]
fn 头名不合法时错误是_invalid_request_而不是_invalid_url() {
    let request = Request::get("http://example.com/")
        .expect("URL 应当能解析")
        .with_header("Bad Name", "x");
    let error = HttpClient::new().send(&request).expect_err("应当被拒绝");
    assert!(matches!(error, NetError::InvalidRequest(_)), "实际是：{error}");
    assert!(!matches!(error, NetError::InvalidUrl(_)), "不该是 URL 的问题：{error}");
    assert!(error.is_caller_error(), "这是调用方错误：{error}");
    assert!(error.to_string().contains("请求非法"), "{error}");
}

#[test]
fn url_本身不合法时错误仍然是_invalid_url() {
    let error = Request::get("这不是一个 URL").expect_err("应当被拒绝");
    assert!(matches!(error, NetError::InvalidUrl(_)), "实际是：{error}");
    assert!(!error.is_caller_error(), "这是 URL 的问题，不是调用方错误：{error}");
}
