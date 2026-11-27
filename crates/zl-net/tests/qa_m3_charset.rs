//! QA 独立验收：字符集解码、MIME 类型与 HTTP 头部。
//!
//! 覆盖：UTF-8 容错、UTF-16（BOM / 无 BOM / 代理对 / 落单代理）、
//! windows-1252 高位映射、GB 系解码落地（P05 后由占位转为真解码，架构验收项）、
//! MIME 解析的各种形态、以及头部的大小写不敏感 / 合并 / 折叠 / obs-fold。

use zl_net::charset::{
    content_type_charset, decode, decode_checked, decode_content_type, decode_content_type_checked,
    parse_charset, Charset, CharsetError,
};
use zl_net::headers::{parse_headers, Headers};
use zl_net::mime::MimeType;

// ---------------------------------------------------------------------------
// A. UTF-8
// ---------------------------------------------------------------------------

#[test]
fn utf8_的非法字节会被替换成_replacement_char() {
    let text = decode(&[0x61, 0xff, 0x62], &Charset::Utf8);
    assert_eq!(text, "a\u{fffd}b");
    assert!(text.contains('\u{fffd}'));
}

#[test]
fn utf8_的截断多字节序列不会_panic() {
    // 0xE4 是「中」的第一个字节，但后面缺两个字节。
    let text = decode(&[0xE4, 0xB8], &Charset::Utf8);
    assert!(text.contains('\u{fffd}'));
    // 单独一个续字节。
    let text = decode(&[0x80], &Charset::Utf8);
    assert_eq!(text, "\u{fffd}");
    // 过长的序列。
    let text = decode(&[0xFF, 0xFF, 0xFF, 0xFF], &Charset::Utf8);
    assert!(text.chars().all(|ch| ch == '\u{fffd}'));
}

#[test]
fn utf8_能正确解中文() {
    assert_eq!(decode("烛龙内核".as_bytes(), &Charset::Utf8), "烛龙内核");
}

// ---------------------------------------------------------------------------
// B. UTF-16
// ---------------------------------------------------------------------------

#[test]
fn utf16_带_bom_时按_bom_决定字节序() {
    let mut little = vec![0xffu8, 0xfe];
    little.extend_from_slice(&[0x41, 0x00, 0x42, 0x00]);
    assert_eq!(decode(&little, &Charset::Utf16), "AB");

    let mut big = vec![0xfeu8, 0xff];
    big.extend_from_slice(&[0x00, 0x41, 0x00, 0x42]);
    assert_eq!(decode(&big, &Charset::Utf16), "AB");
}

#[test]
fn utf16_不带_bom_时按小端处理() {
    assert_eq!(decode(&[0x41, 0x00, 0x42, 0x00], &Charset::Utf16), "AB");
    assert_eq!(decode(&[0x41, 0x00, 0x42, 0x00], &Charset::Utf16Le), "AB");
}

#[test]
fn utf16_的代理对能合成一个码点() {
    // U+1F600 的代理对是 D83D DE00。
    assert_eq!(decode(&[0x3d, 0xd8, 0x00, 0xde], &Charset::Utf16Le), "\u{1f600}");
    // 大端写法。
    assert_eq!(decode(&[0xd8, 0x3d, 0xde, 0x00], &Charset::Utf16Be), "\u{1f600}");
}

#[test]
fn utf16_的落单代理不会_panic() {
    // 只有高位代理。
    let text = decode(&[0x3d, 0xd8], &Charset::Utf16Le);
    assert_eq!(text, "\u{fffd}");
    // 只有低位代理。
    let text = decode(&[0x00, 0xde], &Charset::Utf16Le);
    assert_eq!(text, "\u{fffd}");
    // 高位代理后面跟的不是低位代理。
    let text = decode(&[0x3d, 0xd8, 0x41, 0x00], &Charset::Utf16Le);
    assert_eq!(text, "\u{fffd}A");
    // 高位代理后面跟另一个高位代理。
    let text = decode(&[0x3d, 0xd8, 0x3d, 0xd8], &Charset::Utf16Le);
    assert_eq!(text, "\u{fffd}\u{fffd}");
}

#[test]
fn utf16_的奇数长度尾巴不会_panic() {
    let text = decode(&[0x41, 0x00, 0x42], &Charset::Utf16Le);
    assert!(text.starts_with("A"));
    assert!(text.ends_with('\u{fffd}'));
}

#[test]
fn utf16_能解中文() {
    let mut bytes = vec![0xffu8, 0xfe];
    for unit in "烛龙".encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    assert_eq!(decode(&bytes, &Charset::Utf16), "烛龙");
}

// ---------------------------------------------------------------------------
// C. windows-1252
// ---------------------------------------------------------------------------

#[test]
fn windows1252_的高位字节映射正确() {
    // WHATWG 的 windows-1252 映射表。
    let cases: [(u8, char); 8] = [
        (0x80, '€'),
        (0x82, '‚'),
        (0x93, '“'),
        (0x94, '”'),
        (0x99, '™'),
        (0x9f, 'Ÿ'),
        (0xe9, 'é'),
        (0xff, 'ÿ'),
    ];
    for (byte, expected) in cases {
        let text = decode(&[byte], &Charset::Windows1252);
        assert_eq!(text, expected.to_string(), "字节 {byte:#04x} 映射不对");
    }
}

#[test]
fn windows1252_的_ascii_部分与_ascii_一致() {
    let text = decode(b"Hello, world!", &Charset::Windows1252);
    assert_eq!(text, "Hello, world!");
}

// ---------------------------------------------------------------------------
// D. GB 系真解码（P05 落地；架构验收项）
// ---------------------------------------------------------------------------

#[test]
fn gb_系的字符集名字认得出来而且现在能解码() {
    for name in ["gb18030", "GB18030", "gbk", "GBK", "gb2312", "cp936", "ms936", "x-gbk"] {
        let charset = parse_charset(name);
        assert!(
            matches!(charset, Charset::Gb18030 | Charset::Gbk),
            "{name} 应当被解析成 GB 系，实际是：{charset:?}"
        );
        assert!(charset.is_recognized(), "{name} 应当被认识");
        // P05 后 GB 系不再是预留位，解码表已落地。
        assert!(!charset.is_reserved(), "{name} 不再是预留位");
        assert!(charset.is_supported(), "{name} 现在应能解码");
    }
}

#[test]
fn gb2312_会被映射成_gbk() {
    assert_eq!(parse_charset("gb2312"), Charset::Gbk);
    assert_eq!(parse_charset("GB18030"), Charset::Gb18030);
}

#[test]
fn decode_checked_对_gb_系直通_未知字符集仍报_unsupported() {
    // P05 后 GB 系 checked 入口成功解码，ASCII 直通。
    for charset in [Charset::Gb18030, Charset::Gbk] {
        assert_eq!(decode_checked(b"abc", &charset).unwrap(), "abc", "{charset:?} 现在应能解码");
    }
    // 完全未知的名字仍报 Unsupported，错误语义不变。
    let error = decode_checked(b"abc", &Charset::Unsupported("shift_jis".to_string())).unwrap_err();
    let CharsetError::Unsupported { charset: name, .. } = &error;
    assert_eq!(name, "shift_jis");
    assert!(error.to_string().contains("暂不支持"), "{error}");
}

#[test]
fn decode_对_gb_系真解码_坏字节容错不panic() {
    let text = decode(&[0x61, 0xff, 0x62], &Charset::Gbk);
    assert_eq!(text, "a\u{fffd}b");
    // P05 后走 GB18030 解码器：用真正的 GBK 字节 D6 D0 CE C4 解出「中文」。
    let text = decode(&[0xd6, 0xd0, 0xce, 0xc4], &Charset::Gb18030);
    assert_eq!(text, "中文");
    // UTF-8 的「中文」字节 E4 B8 AD E6 96 87 按 GB18030 解出确定的乱码串：
    // 三个双字节对 E4 B8→涓(U+6D93)、AD E6→PUA(U+E15F)、96 87→枃(U+6783)；
    // 该串经独立参考（Python gb18030 codec + 独立解析入库表）双向核对。
    // P05 前这条之所以等于「中文」，只是因为预留位回退 UTF-8、根本没解码；
    // 现在精确断言解出的乱码，避免 !is_empty() 这种过弱断言掩盖假绿。
    let text = decode("中文".as_bytes(), &Charset::Gb18030);
    assert_eq!(text, "\u{6d93}\u{e15f}\u{6783}", "UTF-8 字节按 GB18030 的解应精确可预期");
    assert_ne!(text, "中文", "P05 后不再有「回退 UTF-8」造成的假「中文」");
}

#[test]
fn 未知字符集既不被认识也不被支持() {
    let charset = parse_charset("shift_jis");
    assert!(!charset.is_recognized());
    assert!(!charset.is_supported());
    assert!(!charset.is_reserved());
    assert_eq!(charset.name(), "shift_jis");
    assert!(matches!(
        decode_checked(b"abc", &charset),
        Err(CharsetError::Unsupported { .. })
    ));
}

#[test]
fn 按_content_type_取字符集() {
    assert_eq!(content_type_charset("text/html"), Charset::Utf8);
    assert_eq!(content_type_charset("text/html; charset=utf-8"), Charset::Utf8);
    assert_eq!(content_type_charset("text/html; charset=GB2312"), Charset::Gbk);
    assert_eq!(decode_content_type("text/html; charset=utf-8", "烛龙".as_bytes()), "烛龙");
    // P05 后 charset=gb2312 走 GB18030 解码器，checked 入口不再报错。
    assert!(decode_content_type_checked("text/html; charset=gb2312", b"abc").is_ok());
    assert_eq!(decode_content_type_checked("text/html; charset=gb2312", b"abc").unwrap(), "abc");
}

// ---------------------------------------------------------------------------
// E. MIME
// ---------------------------------------------------------------------------

#[test]
fn mime_能解析带参数的类型() {
    let parsed = MimeType::parse("text/html; charset=utf-8").expect("应当能解析");
    assert_eq!(parsed.mime, "text/html");
    assert_eq!(parsed.param("charset"), Some("utf-8"));
    assert!(parsed.is_html());
}

#[test]
fn mime_的参数分隔符后可以没有空格() {
    let parsed = MimeType::parse("text/html;charset=\"utf-8\"").expect("应当能解析");
    assert_eq!(parsed.mime, "text/html");
    assert_eq!(parsed.param("charset"), Some("utf-8"));
}

#[test]
fn mime_的参数名大小写不敏感() {
    let parsed = MimeType::parse("TEXT/HTML; Charset=UTF-8").expect("应当能解析");
    assert_eq!(parsed.mime, "text/html");
    assert_eq!(parsed.param("charset"), Some("UTF-8"));
    assert_eq!(parsed.param("CHARSET"), Some("UTF-8"));
}

#[test]
fn mime_的引号参数里可以有分号() {
    let parsed = MimeType::parse("multipart/form-data; boundary=\"a;b\"").expect("应当能解析");
    assert_eq!(parsed.mime, "multipart/form-data");
    assert_eq!(parsed.param("boundary"), Some("a;b"));
}

#[test]
fn mime_没有参数也能解析() {
    let parsed = MimeType::parse("application/json").expect("应当能解析");
    assert_eq!(parsed.mime, "application/json");
    assert!(parsed.params.is_empty());
}

#[test]
fn mime_的多余分号会被忽略() {
    let parsed = MimeType::parse("text/html;; ;charset=utf-8;").expect("应当能解析");
    assert_eq!(parsed.mime, "text/html");
    assert_eq!(parsed.param("charset"), Some("utf-8"));
}

#[test]
fn mime_的不合法形态返回_none() {
    for text in ["", "text", "text/", "/html", "/"] {
        assert!(MimeType::parse(text).is_none(), "{text:?} 应当解析失败");
    }
}

// ---------------------------------------------------------------------------
// F. 头部
// ---------------------------------------------------------------------------

#[test]
fn 头部查找大小写不敏感() {
    let headers = parse_headers("Content-Type: text/html\r\n");
    assert_eq!(headers.get("content-type"), Some("text/html"));
    assert_eq!(headers.get("CONTENT-TYPE"), Some("text/html"));
    assert_eq!(headers.get("Content-Type"), Some("text/html"));
    assert!(headers.contains("cOnTeNt-TyPe"));
    assert!(headers.get("X-Missing").is_none());
}

#[test]
fn 同名头部会被合并() {
    let headers = parse_headers("Set-Cookie: a=1\r\nSet-Cookie: b=2\r\nset-cookie: c=3\r\n");
    assert_eq!(headers.get_all("Set-Cookie"), vec!["a=1", "b=2", "c=3"]);
    // get 返回第一个。
    assert_eq!(headers.get("Set-Cookie"), Some("a=1"));
}

#[test]
fn 头部值里的连续空白会折叠成一个() {
    let headers = parse_headers("X-Test:   a    b \t c  ");
    assert_eq!(headers.get("X-Test"), Some("a b c"));
}

#[test]
fn obs_fold_的行会接到上一行后面() {
    let headers = parse_headers("X-Long: first\r\n  second\r\n\tthird\r\nX-Other: v\r\n");
    assert_eq!(headers.get("X-Long"), Some("first second third"));
    assert_eq!(headers.get("X-Other"), Some("v"));
}

#[test]
fn 头部集合的增删改() {
    let mut headers = Headers::new();
    headers.append("A", "1");
    headers.append("a", "2");
    assert_eq!(headers.len(), 2);
    assert_eq!(headers.get_all("A"), vec!["1", "2"]);
    headers.set("A", "3");
    assert_eq!(headers.get_all("A"), vec!["3"]);
    headers.remove("a");
    assert!(headers.is_empty());
}

#[test]
fn 头部按插入顺序遍历() {
    let headers = parse_headers("A: 1\r\nB: 2\r\nA: 3\r\n");
    let pairs: Vec<(&str, &str)> = headers.iter().collect();
    assert_eq!(pairs, vec![("A", "1"), ("B", "2"), ("A", "3")]);
}
