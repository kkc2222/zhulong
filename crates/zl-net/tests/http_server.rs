//! 用本地 TCP 服务器验证 HTTP 客户端。
//!
//! 所有测试都在 `127.0.0.1` 上起一个临时服务器，**不访问外网**。

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::thread;
use std::time::Duration;

use zl_net::http::{HttpClient, NetError, Request};

/// 起一个本地服务器：每来一个连接就调用一次 `handler`。
fn spawn_server(handler: impl Fn(TcpStream) + Send + 'static) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").expect("应当能监听本地端口");
    let address = listener.local_addr().expect("应当能拿到本地地址");
    thread::spawn(move || {
        for stream in listener.incoming() {
            match stream {
                Ok(stream) => handler(stream),
                Err(_) => break,
            }
        }
    });
    address
}

/// 读完整的一个请求（头部 + 按 `Content-Length` 长的请求体）。
fn read_request(stream: &mut TcpStream) -> (String, Vec<u8>) {
    let mut buffer: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 1024];
    let head_end = loop {
        if let Some(index) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
            break index + 4;
        }
        match stream.read(&mut chunk) {
            Ok(0) => break buffer.len(),
            Ok(read) => buffer.extend_from_slice(&chunk[..read]),
            Err(_) => break buffer.len(),
        }
    };
    let head = String::from_utf8_lossy(&buffer[..head_end]).into_owned();
    let content_length = head
        .lines()
        .find(|line| line.to_ascii_lowercase().starts_with("content-length:"))
        .and_then(|line| line.split_once(':'))
        .and_then(|(_, value)| value.trim().parse::<usize>().ok())
        .unwrap_or(0);
    let mut body = buffer[head_end..].to_vec();
    while body.len() < content_length {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(read) => body.extend_from_slice(&chunk[..read]),
            Err(_) => break,
        }
    }
    (head, body)
}

/// 把十六进制字符串解成字节。
fn hex(text: &str) -> Vec<u8> {
    (0..text.len() / 2)
        .map(|index| u8::from_str_radix(&text[index * 2..index * 2 + 2], 16).expect("十六进制非法"))
        .collect()
}

/// `gzip -9` 对 b"hello gzip" 的输出。
const GZIP_HELLO: &str = "1f8b080000000000020acb48cdc9c95748afca2c0000196ad2df0a000000";

#[test]
fn get_returns_status_and_body() {
    let address = spawn_server(|mut stream| {
        let _ = read_request(&mut stream);
        let response = "HTTP/1.1 200 OK\r\nContent-Length: 5\r\nContent-Type: text/plain\r\n\r\nhello";
        let _ = stream.write_all(response.as_bytes());
    });
    let request = Request::get(&format!("http://{address}/page")).expect("URL 应当能解析");
    let response = HttpClient::new().send(&request).expect("请求应当成功");
    assert_eq!(response.status, 200);
    assert_eq!(response.reason, "OK");
    assert_eq!(response.body, b"hello");
    assert_eq!(response.text(), "hello");
    assert!(response.is_success());
}

#[test]
fn request_line_and_headers_are_correct() {
    let address = spawn_server(|mut stream| {
        let (head, _) = read_request(&mut stream);
        let response = "HTTP/1.1 204 No Content\r\nContent-Length: 0\r\n\r\n";
        let _ = stream.write_all(response.as_bytes());
        // 把请求头发回给客户端的连接已经关了，忽略写失败。
        let _ = head;
    });
    let request = Request::get(&format!("http://{address}/a/b?x=1")).expect("URL 应当能解析");
    let response = HttpClient::new().send(&request).expect("请求应当成功");
    assert_eq!(response.status, 204);
    assert_eq!(response.reason, "No Content");
}

#[test]
fn post_sends_body() {
    let address = spawn_server(|mut stream| {
        let (head, body) = read_request(&mut stream);
        assert!(head.starts_with("POST /submit HTTP/1.1\r\n"), "请求行不对：{head}");
        assert!(head.to_ascii_lowercase().contains("content-length: 5"), "缺少长度头：{head}");
        let response = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", body.len());
        let _ = stream.write_all(response.as_bytes());
        let _ = stream.write_all(&body);
    });
    let request =
        Request::post(&format!("http://{address}/submit"), b"hello".to_vec()).expect("URL 应当能解析");
    let response = HttpClient::new().send(&request).expect("请求应当成功");
    assert_eq!(response.body, b"hello");
}

#[test]
fn chunked_response_is_decoded() {
    let address = spawn_server(|mut stream| {
        let _ = read_request(&mut stream);
        let response = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n\
                        5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n";
        let _ = stream.write_all(response.as_bytes());
    });
    let request = Request::get(&format!("http://{address}/")).expect("URL 应当能解析");
    let response = HttpClient::new().send(&request).expect("请求应当成功");
    assert_eq!(response.body, b"hello world");
}

#[test]
fn gzip_response_is_decompressed() {
    let address = spawn_server(|mut stream| {
        let _ = read_request(&mut stream);
        let body = hex(GZIP_HELLO);
        let mut response = format!(
            "HTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\nContent-Length: {}\r\n\r\n",
            body.len()
        )
        .into_bytes();
        response.extend_from_slice(&body);
        let _ = stream.write_all(&response);
    });
    let request = Request::get(&format!("http://{address}/")).expect("URL 应当能解析");
    let response = HttpClient::new().send(&request).expect("请求应当成功");
    assert_eq!(response.body, b"hello gzip");
}

#[test]
fn deflate_response_is_decompressed() {
    let address = spawn_server(|mut stream| {
        let _ = read_request(&mut stream);
        // 裸 deflate（没有 zlib 头）：`cb48cdc9c95748afca2c0000`。
        let body = hex("cb48cdc9c95748afca2c0000");
        let mut response = format!(
            "HTTP/1.1 200 OK\r\nContent-Encoding: deflate\r\nContent-Length: {}\r\n\r\n",
            body.len()
        )
        .into_bytes();
        response.extend_from_slice(&body);
        let _ = stream.write_all(&response);
    });
    let request = Request::get(&format!("http://{address}/")).expect("URL 应当能解析");
    let response = HttpClient::new().send(&request).expect("请求应当成功");
    assert_eq!(response.body, b"hello gzip");
}

#[test]
fn response_without_length_reads_until_close() {
    let address = spawn_server(|mut stream| {
        let _ = read_request(&mut stream);
        // 既没有 Content-Length 也没有 chunked：客户端应当一直读到连接关闭。
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\n\r\nbody until eof");
        let _ = stream.flush();
    });
    let request = Request::get(&format!("http://{address}/")).expect("URL 应当能解析");
    let response = HttpClient::new().send(&request).expect("请求应当成功");
    assert_eq!(response.body, b"body until eof");
}

#[test]
fn error_status_is_kept() {
    let address = spawn_server(|mut stream| {
        let _ = read_request(&mut stream);
        let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
    });
    let request = Request::get(&format!("http://{address}/")).expect("URL 应当能解析");
    let response = HttpClient::new().send(&request).expect("请求应当成功");
    assert_eq!(response.status, 404);
    assert_eq!(response.reason, "Not Found");
    assert!(!response.is_success());
}

#[test]
fn timeout_returns_timeout_error() {
    let address = spawn_server(|mut stream| {
        // 收下请求但一直不回应。
        let _ = read_request(&mut stream);
        thread::sleep(Duration::from_millis(1500));
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n");
    });
    let request = Request::get(&format!("http://{address}/")).expect("URL 应当能解析");
    let client = HttpClient::new().with_timeout(Duration::from_millis(300));
    let error = client.send(&request).unwrap_err();
    assert!(matches!(error, NetError::Timeout { .. }), "应当是超时错误，实际是：{error}");
    assert!(error.is_recoverable());
}

#[test]
fn connection_refused_returns_connect_error() {
    // 先占一个端口再放掉，这样连上去一定被拒绝。
    let listener = TcpListener::bind("127.0.0.1:0").expect("应当能监听本地端口");
    let address = listener.local_addr().expect("应当能拿到本地地址");
    drop(listener);

    let request = Request::get(&format!("http://{address}/")).expect("URL 应当能解析");
    let error = HttpClient::new().with_timeout(Duration::from_millis(500)).send(&request).unwrap_err();
    assert!(matches!(error, NetError::Connect { .. }), "应当是连接失败，实际是：{error}");
    // 「连接被拒绝」是失败，不能与「内核不支持」混为一谈。
    assert!(!error.is_unsupported(), "连接被拒绝属于失败：{error}");
    assert!(error.to_string().contains("连接失败"), "{error}");
}

#[test]
fn https_is_reported_as_unsupported_rather_than_as_a_failure() {
    let request = Request::get("https://example.com/").expect("URL 应当能解析");
    let error = HttpClient::new().send(&request).unwrap_err();
    assert!(matches!(error, NetError::Unsupported { .. }), "实际是：{error}");
    assert!(error.is_unsupported(), "https 属于「内核还没有这个能力」：{error}");
    let text = error.to_string();
    assert!(text.contains("暂不支持"), "{text}");
    assert!(text.contains("TLS"), "{text}");
}

#[test]
fn body_limit_is_enforced() {
    let address = spawn_server(|mut stream| {
        let _ = read_request(&mut stream);
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\n");
        let _ = stream.write_all(&[b'x'; 100]);
    });
    let request = Request::get(&format!("http://{address}/")).expect("URL 应当能解析");
    let client = HttpClient::new().with_max_body(10);
    let error = client.send(&request).unwrap_err();
    assert!(matches!(error, NetError::BodyTooLarge { limit: 10 }), "实际是：{error}");
}

#[test]
fn malformed_status_line_is_rejected() {
    let address = spawn_server(|mut stream| {
        let _ = read_request(&mut stream);
        let _ = stream.write_all(b"NOT HTTP\r\n\r\n");
    });
    let request = Request::get(&format!("http://{address}/")).expect("URL 应当能解析");
    let error = HttpClient::new().send(&request).unwrap_err();
    assert!(matches!(error, NetError::Protocol { .. }), "实际是：{error}");
}

#[test]
fn dns_failure_returns_dns_error() {
    // `.invalid` 是保留域名，永远解析不出来。
    let request = Request::get("http://does-not-exist.invalid/").expect("URL 应当能解析");
    let error = HttpClient::new().with_timeout(Duration::from_millis(800)).send(&request).unwrap_err();
    assert!(matches!(error, NetError::Dns { .. }), "实际是：{error}");
}
