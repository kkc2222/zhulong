//! P05 实现侧验收：GB18030 / GBK 字符集解码。
//!
//! 覆盖：入库表与零依赖生成器逐字节一致、已知字节序列、GB18030 四字节扩展、
//! GB18030 对 GBK 的优先与超集关系、非法字节容错不 panic、
//! 本地 `TcpListener` 响应 `charset=gb2312` 不乱码（架构 §9.9 约定，不访问外网）。

#[path = "support/gb18030_gen.rs"]
#[allow(dead_code)]
mod gen;

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener};
use std::thread;

use zl_net::charset::{
    content_type_charset, decode, decode_checked, decode_content_type, decode_content_type_checked,
    parse_charset, Charset, CharsetError,
};
use zl_net::http::{HttpClient, Request};

/// 入库表文件的内容由 `cargo run -p zl-net --example gen_gb18030_table` 产出。
const TABLE_FILE: &str = include_str!("../src/gb18030_table.rs");

#[test]
fn 入库表与生成器输出逐字节一致() {
    assert_eq!(
        TABLE_FILE.as_bytes(),
        gen::generate().as_bytes(),
        "入库表被改动过，请用 cargo run -p zl-net --example gen_gb18030_table 重新生成"
    );
    // 生成器的校验和应当是稳定的已知值（防止两处同时被改坏）。
    assert_eq!(gen::checksum(), 0xf2a6_e715, "表数据被改动");
}

#[test]
fn gb_系字符集现在支持解码且不再是预留位() {
    for name in ["gb18030", "GB18030", "gbk", "GBK", "gb2312", "cp936", "ms936", "x-gbk"] {
        let charset = parse_charset(name);
        assert!(matches!(charset, Charset::Gb18030 | Charset::Gbk), "{name} 应解析成 GB 系");
        assert!(charset.is_recognized(), "{name} 应被认识");
        assert!(charset.is_supported(), "{name} 现在应能解码");
        assert!(!charset.is_reserved(), "{name} 不再是预留位");
    }
}

#[test]
fn gbk_已知字节序列中文() {
    // 「中文」在 GBK 里是 D6 D0 CE C4。
    let bytes = [0xD6, 0xD0, 0xCE, 0xC4];
    assert_eq!(decode(&bytes, &Charset::Gbk), "中文");
    assert_eq!(decode(&bytes, &Charset::Gb18030), "中文");
    assert_eq!(decode_checked(&bytes, &Charset::Gbk).unwrap(), "中文");
}

#[test]
fn gb18030_四字节扩展能解出汉字与emoji() {
    // 四字节序列来自入库表：U+3400（CJK 扩展 A 首字）、U+9FFF、U+20000、U+1F600。
    let cases: [([u8; 4], char); 4] = [
        ([0x81, 0x39, 0xEE, 0x39], '\u{3400}'),
        ([0x82, 0x35, 0x98, 0x32], '\u{9fff}'),
        ([0x95, 0x32, 0x82, 0x36], '\u{20000}'),
        ([0x94, 0x39, 0xFC, 0x36], '\u{1f600}'),
    ];
    for (bytes, expected) in cases {
        assert_eq!(decode(&bytes, &Charset::Gb18030), expected.to_string(), "四字节序列解码错误");
        // GBK 变体共用同一解码器，也应覆盖四字节扩展。
        assert_eq!(decode(&bytes, &Charset::Gbk), expected.to_string());
    }
}

#[test]
fn gb18030_优先于_gbk_且是_gbk_超集() {
    // charset=gb2312 映射到 Gbk，但解码器按 GB18030 解（含四字节）。
    assert_eq!(parse_charset("gb2312"), Charset::Gbk);
    let four = [0x94, 0x39, 0xFC, 0x36]; // U+1F600，只有 GB18030 四字节才有
    assert_eq!(decode_content_type("text/html; charset=gb2312", &four), "\u{1f600}");
    assert_eq!(decode_content_type("text/html; charset=gbk", &four), "\u{1f600}");
    assert_eq!(decode_content_type("text/html; charset=gb18030", &four), "\u{1f600}");
    // 所有别名共用一个解码结果。
    let two = [0xD6, 0xD0, 0xCE, 0xC4];
    for name in ["gb18030", "gbk", "gb2312", "cp936", "ms936", "x-gbk"] {
        assert_eq!(decode(&two, &parse_charset(name)), "中文", "别名 {name} 解码不一致");
    }
}

#[test]
fn 非法字节与截断序列按替换字符处理不_panic() {
    // 截断的双字节：只有首字节。
    assert_eq!(decode(&[0xD6], &Charset::Gbk), "\u{fffd}");
    // 截断的四字节：首字节 + 一个 0x30..0x39 的第二字节。
    assert_eq!(decode(&[0x81, 0x39], &Charset::Gb18030), "\u{fffd}");
    assert_eq!(decode(&[0x81, 0x39, 0xEE], &Charset::Gb18030), "\u{fffd}");
    // 孤立的尾字节 0x80（合法 lead 从 0x81 起）与截断的合法首字节 0xFE。
    // 注意 0x40 在 GB18030 里就是 ASCII '@'，不是孤立尾字节。
    assert_eq!(decode(&[0x80], &Charset::Gbk), "\u{fffd}");
    assert_eq!(decode(&[0xfe], &Charset::Gbk), "\u{fffd}");
    // 合法首字节 + 非法尾字节：首字节替换，尾字节继续处理。
    let text = decode(&[0xD6, 0x7F, 0x41], &Charset::Gbk);
    assert!(text.contains('\u{fffd}'));
    assert!(text.contains('A'));
    // 四字节线性索引落在非法区间：第一字节 0x81、第二字节合法但第三字节 0x81、
    // 第四字节 0x30 的组合若不在区间表里，解码成替换字符（不 panic）。
    let garbage = decode(&[0x81, 0x39, 0x81, 0x30], &Charset::Gb18030);
    assert!(!garbage.is_empty());
    // 混合 ASCII 与坏字节，结果仍是可读字符串。
    let text = decode(&[b'a', 0xFF, b'b', 0xD6], &Charset::Gbk);
    assert!(text.starts_with('a'));
    assert!(text.contains('\u{fffd}'));
    assert!(text.contains('b'));
}

#[test]
fn checked_入口对_gb_系不再报_unsupported() {
    for charset in [Charset::Gb18030, Charset::Gbk] {
        assert!(decode_checked(b"abc", &charset).is_ok(), "{charset:?} 应解码成功");
    }
    assert_eq!(decode_content_type_checked("text/html; charset=gb2312", &[0xD6, 0xD0]).unwrap(), "中");
    assert_eq!(content_type_charset("text/html; charset=GBK"), Charset::Gbk);
    // 未知字符集仍报 Unsupported（保留原有错误语义）。
    assert!(matches!(
        decode_checked(b"abc", &Charset::Unsupported("shift_jis".to_string())),
        Err(CharsetError::Unsupported { .. })
    ));
}

/// 起一个本地服务器：响应体是 GBK 编码的「中文」，Content-Type 声明 gb2312。
fn spawn_gbk_server() -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").expect("应当能监听本地端口");
    let address = listener.local_addr().expect("应当能拿到本地地址");
    thread::spawn(move || {
        let Ok((mut stream, _)) = listener.accept() else {
            return;
        };
        let mut buffer = [0u8; 1024];
        let _ = stream.read(&mut buffer);
        let body = [0xD6u8, 0xD0, 0xCE, 0xC4]; // 中文
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=gb2312\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        let _ = stream.write_all(response.as_bytes());
        let _ = stream.write_all(&body);
        let _ = stream.flush();
    });
    address
}

#[test]
fn charset_gb2312_的_http_响应不乱码() {
    let address = spawn_gbk_server();
    let request = Request::get(&format!("http://{address}/")).expect("请求 URL 合法");
    let response = HttpClient::new().send(&request).expect("本地服务器应可访问");
    assert!(response.is_success());
    assert_eq!(response.text(), "中文", "gb2312 响应应按 GB18030 解码成中文");
}

#[test]
fn charset_gb18030_四字节_http_响应不乱码() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("应当能监听本地端口");
    let address = listener.local_addr().expect("应当能拿到本地地址");
    thread::spawn(move || {
        let Ok((mut stream, _)) = listener.accept() else { return };
        let mut buffer = [0u8; 1024];
        let _ = stream.read(&mut buffer);
        let body = [0x81u8, 0x39, 0xEE, 0x39]; // U+3400
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=gb18030\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        let _ = stream.write_all(response.as_bytes());
        let _ = stream.write_all(&body);
        let _ = stream.flush();
    });
    let request = Request::get(&format!("http://{address}/")).expect("请求 URL 合法");
    let response = HttpClient::new().send(&request).expect("本地服务器应可访问");
    assert_eq!(response.text(), "\u{3400}", "gb18030 四字节响应应解码成 U+3400");
}
