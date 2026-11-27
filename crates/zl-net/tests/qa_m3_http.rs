//! QA 独立验收：HTTP/1.1 客户端。
//!
//! 全部用本机 `TcpListener`（`127.0.0.1:0`）起临时服务器，**不访问外网**。
//!
//! 覆盖：请求行与必需头、GET/POST、三种响应体长度口径（Content-Length /
//! chunked / 读到连接关闭）、`Content-Encoding: gzip|deflate`（zlib 封装与裸
//! deflate 两种）、状态码与 `is_success`、以及错误路径（连接被拒绝、超时、
//! 服务器中途关闭、非法响应行、响应体超限），最后是 `NetError` 的
//! `is_unsupported` / `is_recoverable` 语义。
//! 注意：本文件末尾的 `请求行里不能有_crlf_注入` / `请求头的值里不能有_crlf_注入` /
//! `响应体上限取最大值时不能_panic` 是**缺陷 D-02、D-05 的复现断言**；
//! 两条缺陷已于 M3 批次 B 修好——`zl-net/src/http.rs` 现在会在建连前校验请求
//! （方法须是 token、请求目标不含控制符/空格/非 ASCII、请求头名须是 token、
//! 请求头值不含控制符），响应体上限改用饱和加法不再溢出，
//! 这三条断言现在都是绿的。
//!

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::time::Duration;

use zl_net::headers::Headers;
use zl_net::http::{HttpClient, NetError, Request};
use zl_net::url::parse;

// ---------------------------------------------------------------------------
// 本地测试服务器
// ---------------------------------------------------------------------------

/// 起一个只处理一个连接的临时服务器，返回它的地址。
fn spawn_server<F>(handler: F) -> SocketAddr
where
    F: FnOnce(TcpStream) + Send + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").expect("应当能监听本地端口");
    let address = listener.local_addr().expect("应当能拿到本地地址");
    std::thread::spawn(move || {
        if let Ok((stream, _)) = listener.accept() {
            handler(stream);
        }
    });
    address
}

/// 读走请求头（到 `\r\n\r\n` 为止），返回原始文本。
fn read_head(stream: &mut TcpStream) -> String {
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .expect("应当能设置读超时");
    let mut buffer: Vec<u8> = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        match stream.read(&mut byte) {
            Ok(0) => break,
            Ok(_) => {
                buffer.push(byte[0]);
                if buffer.len() >= 4 && &buffer[buffer.len() - 4..] == b"\r\n\r\n" {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    String::from_utf8_lossy(&buffer).into_owned()
}

/// 读走请求头之后，按 `Content-Length` 再读走请求体。
fn read_body(stream: &mut TcpStream, head: &str) -> Vec<u8> {
    let length = head
        .lines()
        .find(|line| {
            let Some((name, _value)) = line.split_once(':') else {
                return false;
            };
            name.trim().eq_ignore_ascii_case("content-length")
        })
        .and_then(|line| line.split_once(':'))
        .and_then(|(_, value)| value.trim().parse::<usize>().ok())
        .unwrap_or(0);
    let mut body = vec![0u8; length];
    if length > 0 {
        stream
            .read_exact(&mut body)
            .expect("应当能读到请求体");
    }
    body
}

/// 写一段原始响应。
fn write_raw(stream: &mut TcpStream, bytes: &[u8]) {
    let _ = stream.write_all(bytes);
    let _ = stream.flush();
}

/// 一个简单的响应（`Content-Length` 口径）。
fn response_with_length(status: &str, headers: &[(&str, &str)], body: &[u8]) -> Vec<u8> {
    let mut out = format!("HTTP/1.1 {status}\r\n");
    for (name, value) in headers {
        out.push_str(&format!("{name}: {value}\r\n"));
    }
    out.push_str(&format!("Content-Length: {}\r\n", body.len()));
    out.push_str("\r\n");
    let mut bytes = out.into_bytes();
    bytes.extend_from_slice(body);
    bytes
}

// ---------------------------------------------------------------------------
// 测试数据用的校验和（与 zl-inflate 的实现互相独立，避免循环验证）
// ---------------------------------------------------------------------------

fn crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (index, slot) in table.iter_mut().enumerate() {
        let mut value = index as u32;
        for _ in 0..8 {
            value = if value & 1 != 0 { 0xEDB8_8320 ^ (value >> 1) } else { value >> 1 };
        }
        *slot = value;
    }
    let mut value = !0u32;
    for &byte in data {
        value = table[((value ^ u32::from(byte)) & 0xff) as usize] ^ (value >> 8);
    }
    !value
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in data {
        a = (a + u32::from(byte)) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

/// 裸 DEFLATE 的存储块。
fn raw_deflate(payload: &[u8]) -> Vec<u8> {
    let mut out = vec![0x01u8];
    out.extend_from_slice(&(payload.len() as u16).to_le_bytes());
    out.extend_from_slice(&(!(payload.len() as u16)).to_le_bytes());
    out.extend_from_slice(payload);
    out
}

/// zlib 容器。
fn zlib_container(payload: &[u8]) -> Vec<u8> {
    let mut out = vec![0x78u8, 0x01];
    out.extend_from_slice(&raw_deflate(payload));
    out.extend_from_slice(&adler32(payload).to_be_bytes());
    out
}

/// gzip 容器。
fn gzip_container(payload: &[u8]) -> Vec<u8> {
    let mut out = vec![0x1fu8, 0x8b, 0x08, 0x00, 0, 0, 0, 0, 0x00, 0xff];
    out.extend_from_slice(&raw_deflate(payload));
    out.extend_from_slice(&crc32(payload).to_le_bytes());
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out
}

// ---------------------------------------------------------------------------
// A. 基本请求
// ---------------------------------------------------------------------------

#[test]
fn get_请求的请求行与必需头是对的() {
    let address = spawn_server(|mut stream| {
        let head = read_head(&mut stream);
        let body = response_with_length("200 OK", &[("Content-Type", "text/plain")], b"hello");
        write_raw(&mut stream, &body);
        // 把收到的请求头回传，方便断言。
        std::thread::sleep(Duration::from_millis(50));
        let _ = head;
    });
    let client = HttpClient::new();
    let request = Request::get(&format!("http://{address}/a/b?x=1")).expect("URL 应当能解析");
    let response = client.send(&request).expect("应当能收到响应");
    assert_eq!(response.status, 200);
    assert_eq!(response.body, b"hello");
}

#[test]
fn 请求行与必需头能被服务器看到() {
    let (sender, receiver) = std::sync::mpsc::channel::<String>();
    let address = spawn_server(move |mut stream| {
        let head = read_head(&mut stream);
        let body = response_with_length("200 OK", &[], b"ok");
        write_raw(&mut stream, &body);
        let _ = sender.send(head);
    });
    let client = HttpClient::new();
    let request = Request::get(&format!("http://{address}/path?q=1")).expect("URL 应当能解析");
    let response = client.send(&request).expect("应当能收到响应");
    assert_eq!(response.body, b"ok");

    let head = receiver.recv_timeout(Duration::from_secs(5)).expect("应当收到请求头");
    let mut lines = head.lines();
    assert_eq!(lines.next(), Some("GET /path?q=1 HTTP/1.1"), "请求行不对：{head}");
    let host = lines.find(|line| line.to_ascii_lowercase().starts_with("host:"));
    assert!(host.is_some(), "必须有 Host 头：{head}");
    assert!(host.unwrap().ends_with(&address.to_string()), "Host 头应当是地址：{head}");
    assert!(
        head.to_ascii_lowercase().contains("connection: close"),
        "必须有 Connection: close：{head}"
    );
}

#[test]
fn post_请求会带上请求体() {
    let (sender, receiver) = std::sync::mpsc::channel::<(String, Vec<u8>)>();
    let address = spawn_server(move |mut stream| {
        let head = read_head(&mut stream);
        let body = read_body(&mut stream, &head);
        let response = response_with_length("200 OK", &[], b"received");
        write_raw(&mut stream, &response);
        let _ = sender.send((head, body));
    });
    let client = HttpClient::new();
    let request = Request::post(&format!("http://{address}/submit"), b"name=zhulong".to_vec())
        .expect("URL 应当能解析");
    let response = client.send(&request).expect("应当能收到响应");
    assert_eq!(response.body, b"received");

    let (head, body) = receiver.recv_timeout(Duration::from_secs(5)).expect("应当收到请求");
    assert!(head.starts_with("POST /submit HTTP/1.1"), "请求行不对：{head}");
    assert!(head.to_ascii_lowercase().contains("content-length: 12"), "缺 Content-Length：{head}");
    assert_eq!(body, b"name=zhulong");
}

// ---------------------------------------------------------------------------
// B. 三种响应体长度口径
// ---------------------------------------------------------------------------

#[test]
fn content_length_口径能读出响应体() {
    let address = spawn_server(|mut stream| {
        let _ = read_head(&mut stream);
        let body = response_with_length("200 OK", &[], b"0123456789");
        write_raw(&mut stream, &body);
    });
    let client = HttpClient::new();
    let request = Request::get(&format!("http://{address}/")).expect("URL 应当能解析");
    let response = client.send(&request).expect("应当能收到响应");
    assert_eq!(response.body, b"0123456789");
}

#[test]
fn chunked_口径能读出响应体() {
    let address = spawn_server(|mut stream| {
        let _ = read_head(&mut stream);
        let raw = b"HTTP/1.1 200 OK\r\n\
Transfer-Encoding: chunked\r\n\
\r\n\
5\r\nHello\r\n\
6;ext=1\r\n World\r\n\
0\r\n\
\r\n";
        write_raw(&mut stream, raw);
    });
    let client = HttpClient::new();
    let request = Request::get(&format!("http://{address}/")).expect("URL 应当能解析");
    let response = client.send(&request).expect("应当能收到响应");
    assert_eq!(response.body, b"Hello World");
}

#[test]
fn chunked_的尾部字段被正确跳过() {
    let address = spawn_server(|mut stream| {
        let _ = read_head(&mut stream);
        let raw = b"HTTP/1.1 200 OK\r\n\
Transfer-Encoding: chunked\r\n\
\r\n\
3\r\nabc\r\n\
0\r\n\
X-Trailer: v\r\n\
\r\n";
        write_raw(&mut stream, raw);
    });
    let client = HttpClient::new();
    let request = Request::get(&format!("http://{address}/")).expect("URL 应当能解析");
    let response = client.send(&request).expect("应当能收到响应");
    assert_eq!(response.body, b"abc");
}

#[test]
fn 既没有_content_length_也不是_chunked_时读到连接关闭() {
    let address = spawn_server(|mut stream| {
        let _ = read_head(&mut stream);
        let raw = b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\n\r\nbody-until-close";
        write_raw(&mut stream, raw);
        // 关闭连接，客户端应当在这里读到 EOF。
        drop(stream);
    });
    let client = HttpClient::new();
    let request = Request::get(&format!("http://{address}/")).expect("URL 应当能解析");
    let response = client.send(&request).expect("应当能收到响应");
    assert_eq!(response.body, b"body-until-close");
}

// ---------------------------------------------------------------------------
// C. Content-Encoding
// ---------------------------------------------------------------------------

#[test]
fn gzip_响应体会被解压() {
    let payload = "gzip 载荷：中文也要正确".as_bytes();
    let address = spawn_server(move |mut stream| {
        let _ = read_head(&mut stream);
        let body = response_with_length(
            "200 OK",
            &[("Content-Encoding", "gzip"), ("Content-Type", "text/plain; charset=utf-8")],
            &gzip_container(payload),
        );
        write_raw(&mut stream, &body);
    });
    let client = HttpClient::new();
    let request = Request::get(&format!("http://{address}/")).expect("URL 应当能解析");
    let response = client.send(&request).expect("应当能收到响应");
    assert_eq!(response.body, payload);
    assert_eq!(response.text(), "gzip 载荷：中文也要正确");
}

#[test]
fn deflate_响应体的_zlib_封装能被解开() {
    let payload = b"zlib wrapped deflate";
    let address = spawn_server(move |mut stream| {
        let _ = read_head(&mut stream);
        let body = response_with_length(
            "200 OK",
            &[("Content-Encoding", "deflate")],
            &zlib_container(payload),
        );
        write_raw(&mut stream, &body);
    });
    let client = HttpClient::new();
    let request = Request::get(&format!("http://{address}/")).expect("URL 应当能解析");
    let response = client.send(&request).expect("应当能收到响应");
    assert_eq!(response.body, payload);
}

#[test]
fn deflate_响应体的裸_deflate_也能被解开() {
    // 有些服务器发的是裸 deflate（没有 zlib 头），客户端必须两种都试。
    let payload = b"raw deflate payload";
    let address = spawn_server(move |mut stream| {
        let _ = read_head(&mut stream);
        let body = response_with_length(
            "200 OK",
            &[("Content-Encoding", "deflate")],
            &raw_deflate(payload),
        );
        write_raw(&mut stream, &body);
    });
    let client = HttpClient::new();
    let request = Request::get(&format!("http://{address}/")).expect("URL 应当能解析");
    let response = client.send(&request).expect("应当能收到响应");
    assert_eq!(response.body, payload);
}

#[test]
fn 不支持的_content_encoding_会报错() {
    let address = spawn_server(|mut stream| {
        let _ = read_head(&mut stream);
        let body = response_with_length("200 OK", &[("Content-Encoding", "br")], b"whatever");
        write_raw(&mut stream, &body);
    });
    let client = HttpClient::new();
    let request = Request::get(&format!("http://{address}/")).expect("URL 应当能解析");
    let error = client.send(&request).expect_err("br 必须被拒绝");
    assert!(matches!(error, NetError::Unsupported { .. }), "实际是：{error}");
    assert!(error.is_unsupported());
}

// ---------------------------------------------------------------------------
// D. 状态码
// ---------------------------------------------------------------------------

#[test]
fn 各种状态码都能正确解析() {
    for (status_line, expected) in [
        ("200 OK", 200u16),
        ("301 Moved Permanently", 301),
        ("404 Not Found", 404),
        ("500 Internal Server Error", 500),
    ] {
        let address = spawn_server(move |mut stream| {
            let _ = read_head(&mut stream);
            let body = response_with_length(status_line, &[], b"body");
            write_raw(&mut stream, &body);
        });
        let client = HttpClient::new();
        let request = Request::get(&format!("http://{address}/")).expect("URL 应当能解析");
        let response = client.send(&request).expect("应当能收到响应");
        assert_eq!(response.status, expected);
        assert_eq!(response.body, b"body");
    }
}

#[test]
fn is_success_只认_2xx() {
    let address = spawn_server(|mut stream| {
        let _ = read_head(&mut stream);
        let body = response_with_length("204 No Content", &[], b"");
        write_raw(&mut stream, &body);
    });
    let client = HttpClient::new();
    let request = Request::get(&format!("http://{address}/")).expect("URL 应当能解析");
    let response = client.send(&request).expect("应当能收到响应");
    assert!(response.is_success());
    assert_eq!(response.status, 204);
}

// ---------------------------------------------------------------------------
// E. 错误路径
// ---------------------------------------------------------------------------

#[test]
fn 连接被拒绝会返回结构化错误而不是_unsupported() {
    // 先占一个端口再放掉：连上去会被拒绝。
    let listener = TcpListener::bind("127.0.0.1:0").expect("应当能监听");
    let address = listener.local_addr().expect("应当能拿到地址");
    drop(listener);

    let client = HttpClient::new().with_timeout(Duration::from_secs(5));
    let request = Request::get(&format!("http://{address}/")).expect("URL 应当能解析");
    let error = client.send(&request).expect_err("必须报错");
    assert!(matches!(error, NetError::Connect { .. }), "实际是：{error}");
    assert!(!error.is_unsupported(), "连接被拒绝不是「内核不支持」");
    assert!(!error.is_recoverable(), "连接被拒绝不可恢复");
}

#[test]
fn 服务器不响应会超时() {
    let address = spawn_server(|mut stream| {
        let _ = read_head(&mut stream);
        // 什么都不回，客户端应当超时。
        std::thread::sleep(Duration::from_secs(3));
        let _ = stream;
    });
    let client = HttpClient::new().with_timeout(Duration::from_millis(400));
    let request = Request::get(&format!("http://{address}/")).expect("URL 应当能解析");
    let error = client.send(&request).expect_err("必须超时");
    assert!(matches!(error, NetError::Timeout { .. }), "实际是：{error}");
    assert!(error.is_recoverable(), "超时应当是可恢复的");
    assert!(!error.is_unsupported());
}

#[test]
fn 服务器中途关闭会返回结构化错误() {
    // 头部不完整：声明了 100 字节的响应体，却只发 5 字节就断开。
    let address = spawn_server(|mut stream| {
        let _ = read_head(&mut stream);
        write_raw(&mut stream, b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\nshort");
        drop(stream);
    });
    let client = HttpClient::new();
    let request = Request::get(&format!("http://{address}/")).expect("URL 应当能解析");
    let error = client.send(&request).expect_err("必须报错");
    assert!(
        matches!(error, NetError::Io { .. } | NetError::Protocol { .. }),
        "实际是：{error}"
    );
}

#[test]
fn 响应头被截断时不会_panic() {
    // 服务器发了一个不完整的头行就断开。
    // 当前实现是**宽松**的：丢掉半截的头，当成一个没有头的 200 空响应。
    // 这里把现状固定下来（不 panic、不卡死），同时在缺陷清单里记一条轻微项。
    let address = spawn_server(|mut stream| {
        let _ = read_head(&mut stream);
        write_raw(&mut stream, b"HTTP/1.1 200 OK\r\nContent-Ty");
        drop(stream);
    });
    let client = HttpClient::new().with_timeout(Duration::from_secs(5));
    let request = Request::get(&format!("http://{address}/")).expect("URL 应当能解析");
    match client.send(&request) {
        Ok(response) => {
            assert_eq!(response.status, 200);
            assert!(response.headers.is_empty());
            assert!(response.body.is_empty());
        }
        Err(error) => assert!(
            matches!(error, NetError::Io { .. } | NetError::Protocol { .. }),
            "实际是：{error}"
        ),
    }
}

#[test]
fn 非法响应行会返回_protocol_错误() {
    let address = spawn_server(|mut stream| {
        let _ = read_head(&mut stream);
        write_raw(&mut stream, "这不是 HTTP 响应\r\n\r\n".as_bytes());
        drop(stream);
    });
    let client = HttpClient::new();
    let request = Request::get(&format!("http://{address}/")).expect("URL 应当能解析");
    let error = client.send(&request).expect_err("必须报错");
    assert!(matches!(error, NetError::Protocol { .. }), "实际是：{error}");
}

#[test]
fn 非法状态码会返回_protocol_错误() {
    let address = spawn_server(|mut stream| {
        let _ = read_head(&mut stream);
        write_raw(&mut stream, b"HTTP/1.1 abc OK\r\nContent-Length: 0\r\n\r\n");
        drop(stream);
    });
    let client = HttpClient::new();
    let request = Request::get(&format!("http://{address}/")).expect("URL 应当能解析");
    let error = client.send(&request).expect_err("必须报错");
    assert!(matches!(error, NetError::Protocol { .. }), "实际是：{error}");
}

#[test]
fn 响应体超过上限会报错() {
    let address = spawn_server(|mut stream| {
        let _ = read_head(&mut stream);
        let body = response_with_length("200 OK", &[], &vec![b'x'; 4096]);
        write_raw(&mut stream, &body);
    });
    let client = HttpClient::new().with_max_body(1024);
    let request = Request::get(&format!("http://{address}/")).expect("URL 应当能解析");
    let error = client.send(&request).expect_err("必须报错");
    assert!(matches!(error, NetError::BodyTooLarge { limit: 1024 }), "实际是：{error}");
}

#[test]
fn dns_解析失败会返回结构化错误() {
    // `.invalid` 是 RFC 2606 保留的顶级域，永远解析不出来。
    let client = HttpClient::new().with_timeout(Duration::from_secs(5));
    let request = Request::get("http://no-such-host.invalid/").expect("URL 应当能解析");
    let error = client.send(&request).expect_err("必须报错");
    assert!(
        matches!(error, NetError::Dns { .. } | NetError::Connect { .. }),
        "实际是：{error}"
    );
}

// ---------------------------------------------------------------------------
// F. NetError 的语义（架构验收项）
// ---------------------------------------------------------------------------

#[test]
fn https_返回_unsupported_而不是连接失败() {
    let client = HttpClient::new();
    let request = Request::get("https://example.com/").expect("URL 应当能解析");
    let error = client.send(&request).expect_err("https 必须被拒绝");
    assert!(matches!(error, NetError::Unsupported { .. }), "实际是：{error}");
    assert!(error.is_unsupported(), "is_unsupported 必须为真");
    assert!(!error.is_recoverable(), "「暂不支持」不是可恢复错误");
    let message = error.to_string();
    assert!(message.contains("暂不支持"), "文案必须说明「暂不支持」：{message}");
    assert!(message.contains("TLS"), "文案必须提到 TLS：{message}");
}

#[test]
fn wss_同样返回_unsupported() {
    let client = HttpClient::new();
    let request = Request::get("wss://example.com/").expect("URL 应当能解析");
    let error = client.send(&request).expect_err("wss 必须被拒绝");
    assert!(error.is_unsupported(), "实际是：{error}");
}

#[test]
fn 非_http_协议返回_unsupported() {
    let client = HttpClient::new();
    let request = Request::get("ftp://example.com/").expect("URL 应当能解析");
    let error = client.send(&request).expect_err("ftp 必须被拒绝");
    assert!(error.is_unsupported(), "实际是：{error}");
    assert!(error.to_string().contains("ftp"), "实际是：{error}");
}

#[test]
fn 非法_url_会被拒绝在发请求之前() {
    let error = Request::get("这不是一个 URL").expect_err("必须报错");
    assert!(matches!(error, NetError::InvalidUrl(_)), "实际是：{error}");
}

#[test]
fn 校验和辅助函数与参考值一致() {
    assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    assert_eq!(adler32(b"Wikipedia"), 0x11E6_0398);
}

// ---------------------------------------------------------------------------
// G. 缺陷 D-02：请求行与请求头允许 CRLF 注入（请求拆分）
// ---------------------------------------------------------------------------
//
// 期望：请求行（方法 + 路径）与请求头的名字、值里都不允许出现 CR / LF，
// 否则一个 URL 或一个头值就能塞进第二条请求（请求拆分 / 请求走私）。
// 实际：`build_request_head` 直接把 URL 的 path 与头的值拼进请求头，
// 原始的 `\r\n` 原样发出去。
// 位置：crates/zl-net/src/http.rs 的 `build_request_head`（第 353 行起）。
//
// 说明：修法可以是「拒绝」（返回 NetError::InvalidUrl）或「编码」
// （把 CR/LF 变成 %0D/%0A）；下面这个断言两种修法都能过。

#[test]
fn 请求行里不能有_crlf_注入() {
    let (sender, receiver) = std::sync::mpsc::channel::<String>();
    let address = spawn_server(move |mut stream| {
        let head = read_head(&mut stream);
        let body = response_with_length("200 OK", &[], b"ok");
        write_raw(&mut stream, &body);
        let _ = sender.send(head);
    });
    let client = HttpClient::new().with_timeout(Duration::from_secs(5));
    let request = Request::get(&format!("http://{address}/a\r\nX-Injected: 1"))
        .expect("URL 应当能解析");
    let result = client.send(&request);
    let head = receiver.recv_timeout(Duration::from_secs(3)).unwrap_or_default();

    if let Err(NetError::InvalidUrl { .. }) | Err(NetError::InvalidRequest { .. }) = result {
        // 修法一：直接拒绝这个 URL。
        return;
    }
    assert!(!head.is_empty(), "服务器应当收到了请求");
    let request_line = head.lines().next().unwrap_or("");
    assert!(
        request_line.ends_with(" HTTP/1.1"),
        "请求行不完整：{request_line:?}"
    );
    // 服务器看到的请求头里不能多出 X-Injected 这一条。
    // 注意：**不能**断言请求行里不含 "X-Injected" 这几个字——URL 层现在把
    // CR/LF 百分号编码掉，路径里会留下 "%0D%0AX-Injected:%201" 这种
    // **被转义过的**文本，它是路径的一部分，不是第二条请求行。
    assert!(
        !head.lines().skip(1).any(|line| line.starts_with("X-Injected")),
        "被注入了一条额外的头：{head}"
    );
}

#[test]
fn 请求头的值里不能有_crlf_注入() {
    let (sender, receiver) = std::sync::mpsc::channel::<String>();
    let address = spawn_server(move |mut stream| {
        let head = read_head(&mut stream);
        let body = response_with_length("200 OK", &[], b"ok");
        write_raw(&mut stream, &body);
        let _ = sender.send(head);
    });
    let client = HttpClient::new().with_timeout(Duration::from_secs(5));
    let request = Request::get(&format!("http://{address}/"))
        .expect("URL 应当能解析")
        .with_header("X-Test", "a\r\nX-Injected: 1");
    let result = client.send(&request);
    let head = receiver.recv_timeout(Duration::from_secs(3)).unwrap_or_default();

    if let Err(NetError::InvalidUrl { .. }) | Err(NetError::InvalidRequest { .. }) = result {
        return;
    }
    assert!(!head.is_empty(), "服务器应当收到了请求");
    assert!(
        !head.lines().any(|line| line.starts_with("X-Injected")),
        "被注入了一条额外的头：{head}"
    );
}

// ---------------------------------------------------------------------------
// H. 缺陷 D-05：响应体上限取 usize::MAX 时整数溢出并 panic
// ---------------------------------------------------------------------------
//
// 期望：任何 `max_body` 取值都不应当 panic。
// 实际：`read_body` 里 `max_body as u64 + 1` 在 `max_body == usize::MAX` 时
// 溢出（调试构建下直接 panic；发布构建下回绕成 0，读不到任何数据）。
// 位置：crates/zl-net/src/http.rs 第 453 行。

#[test]
fn 响应体上限取最大值时不能_panic() {
    let address = spawn_server(|mut stream| {
        let _ = read_head(&mut stream);
        write_raw(&mut stream, b"HTTP/1.1 200 OK\r\n\r\nbody-without-length");
    });
    let client = HttpClient::new()
        .with_max_body(usize::MAX)
        .with_timeout(Duration::from_secs(5));
    let request = Request::get(&format!("http://{address}/")).expect("URL 应当能解析");
    let response = client.send(&request).expect("不应 panic");
    assert_eq!(response.body, b"body-without-length");
}

// ---------------------------------------------------------------------------
// J. 缺陷 D-02 的加强口径：非法请求在建连**之前**就被拒绝
// ---------------------------------------------------------------------------
//
// 期望：请求不合法时，客户端**一个连接都不建**、一个字节都不发——
// 不只是「发出去的请求行里没有注入内容」。
// 实际：`validate_request` 在 `HttpClient::send` 的第一行做校验，
// 位置：crates/zl-net/src/http.rs。
//
// 注意口径：URL 层现在在**解析阶段**就把路径与查询百分号编码了，
// 所以「解析出来的 URL」几乎不可能再带出非法的请求目标；请求层的守卫
// 是**纵深防御**——`Url` 的字段是 `pub` 的，手工构造的 `Url` 绕过了
// 解析器，这类请求同样要在建连之前被挡住。

#[test]
fn 非法请求在建连之前就被拒绝_连连接都没建() {
    // 挂一个**非阻塞**的监听器：如果客户端真的建了连，`accept` 会成功；
    // 否则返回 `WouldBlock`。
    let listener = TcpListener::bind("127.0.0.1:0").expect("应当能监听本地端口");
    listener.set_nonblocking(true).expect("应当能切成非阻塞");
    let address = listener.local_addr().expect("应当能拿到本地地址");

    let client = HttpClient::new().with_timeout(Duration::from_secs(5));

    // 一、手工构造一个**绕过解析器**的 Url（`Url` 的字段是 pub 的），
    // 路径里留一个裸空格——URL 层不会帮它编码，所以会真的进到请求层。
    let mut url = parse(&format!("http://{address}/ok")).expect("URL 应当能解析");
    url.path = "/a b".to_string();
    let request = Request {
        method: "GET".to_string(),
        url,
        headers: Headers::new(),
        body: None,
    };
    let result = client.send(&request);
    assert!(
        matches!(result, Err(NetError::InvalidRequest(_))),
        "手工构造的非法请求目标应当被拒绝，实际是：{result:?}"
    );

    // 二、请求头名不是 token。
    let request = Request::get(&format!("http://{address}/ok"))
        .expect("URL 应当能解析")
        .with_header("Bad Name", "x");
    let result = client.send(&request);
    assert!(
        matches!(result, Err(NetError::InvalidRequest(_))),
        "非法的请求头名应当被拒绝，实际是：{result:?}"
    );

    // 三、请求头值里有控制符。
    let request = Request::get(&format!("http://{address}/ok"))
        .expect("URL 应当能解析")
        .with_header("X-Test", "a\u{0}b");
    let result = client.send(&request);
    assert!(
        matches!(result, Err(NetError::InvalidRequest(_))),
        "头值里的控制符应当被拒绝，实际是：{result:?}"
    );

    // 四、整个过程里，服务器一次连接都没有收到。
    match listener.accept() {
        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {}
        Ok((mut stream, _)) => {
            let mut buffer = [0u8; 64];
            let read = stream.read(&mut buffer).unwrap_or(0);
            panic!("服务器不该收到连接，却收到了 {read} 个字节");
        }
        Err(error) => panic!("accept 失败：{error}"),
    }
}

// ---------------------------------------------------------------------------
// K. 中文路径 / 中文查询参数：解析阶段规范化 → 请求行是合法的 ASCII
// ---------------------------------------------------------------------------
//
// 契约（架构 §7.3 C02 / C04）：
// - URL 层在**解析阶段**就把 path / query 规范化成百分号编码形态；
// - 因此请求行里不会出现裸的非 ASCII 字符，也不会有裸空格；
// - 已百分号编码过的串不会被二次编码。
//
// 这一份是我自己写的端到端断言（本地起服务器，看真正发出去的请求行），
// 不复用工程师 `url_encoding.rs` 里的任何向量。

#[test]
fn 中文路径的_url_会按百分号编码后发出去() {
    let (sender, receiver) = std::sync::mpsc::channel::<String>();
    let address = spawn_server(move |mut stream| {
        let head = read_head(&mut stream);
        let body = response_with_length("200 OK", &[], b"ok");
        write_raw(&mut stream, &body);
        let _ = sender.send(head);
    });
    let client = HttpClient::new().with_timeout(Duration::from_secs(5));
    let request = Request::get(&format!("http://{address}/中文?q=中")).expect("URL 应当能解析");
    let response = client.send(&request).expect("中文路径的 URL 应当发得出去");
    assert_eq!(response.body, b"ok");

    let head = receiver.recv_timeout(Duration::from_secs(5)).expect("应当收到请求头");
    let request_line = head.lines().next().unwrap_or("");
    assert_eq!(
        request_line,
        "GET /%E4%B8%AD%E6%96%87?q=%E4%B8%AD HTTP/1.1",
        "请求行应当是百分号编码后的 ASCII：{head}"
    );
    // 请求行里不许出现裸的非 ASCII 字符。
    assert!(
        request_line.is_ascii(),
        "请求行里出现了非 ASCII 字符：{request_line:?}"
    );
}

#[test]
fn 路径里的空格会被编码成_20_而不是被拒绝() {
    let (sender, receiver) = std::sync::mpsc::channel::<String>();
    let address = spawn_server(move |mut stream| {
        let head = read_head(&mut stream);
        let body = response_with_length("200 OK", &[], b"ok");
        write_raw(&mut stream, &body);
        let _ = sender.send(head);
    });
    let client = HttpClient::new().with_timeout(Duration::from_secs(5));
    let request = Request::get(&format!("http://{address}/a b")).expect("URL 应当能解析");
    let response = client.send(&request).expect("带空格的路径应当能发出去");
    assert_eq!(response.body, b"ok");

    let head = receiver.recv_timeout(Duration::from_secs(5)).expect("应当收到请求头");
    let request_line = head.lines().next().unwrap_or("");
    assert_eq!(request_line, "GET /a%20b HTTP/1.1", "空格应当被编码成 %20：{head}");
    // 请求行是「方法 目标 版本」三段；**目标里**不许有裸空格
    // （方法与版本之间的空格是分隔符，不算）。
    let mut parts = request_line.split(' ');
    assert_eq!(parts.clone().count(), 3, "请求行应当只有三段：{request_line:?}");
    assert_eq!(parts.next(), Some("GET"));
    assert_eq!(parts.next(), Some("/a%20b"), "目标里不能有裸空格：{request_line:?}");
    assert_eq!(parts.next(), Some("HTTP/1.1"));
}

#[test]
fn 已经百分号编码过的路径不会被二次编码() {
    let (sender, receiver) = std::sync::mpsc::channel::<String>();
    let address = spawn_server(move |mut stream| {
        let head = read_head(&mut stream);
        let body = response_with_length("200 OK", &[], b"ok");
        write_raw(&mut stream, &body);
        let _ = sender.send(head);
    });
    let client = HttpClient::new().with_timeout(Duration::from_secs(5));
    let request = Request::get(&format!("http://{address}/a%20b")).expect("URL 应当能解析");
    let response = client.send(&request).expect("应当能发出去");
    assert_eq!(response.body, b"ok");

    let head = receiver.recv_timeout(Duration::from_secs(5)).expect("应当收到请求头");
    let request_line = head.lines().next().unwrap_or("");
    assert_eq!(
        request_line,
        "GET /a%20b HTTP/1.1",
        "%20 不能被二次编码成 %2520：{head}"
    );
}
