//! QA 独立验收：URL 解析与相对解析。
//!
//! 覆盖：绝对 URL 的各个字段、默认端口、相对解析（`../`、`./`、根相对、
//! 协议相对、空引用、纯片段、纯查询）、RFC 3986 的 `remove_dot_segments` 边界、
//! 百分号编解码、非法输入、以及非 ASCII 主机名的中文错误文案。
//!
//! **不测**路径 ↔ URL 的双向转换：那是批次 B 的 `zl-platform::path`（P04）的职责。
//! 注意：本文件末尾的 `只有协议的_url_应当被拒绝` 是**缺陷 D-01 的复现断言**；
//! 缺陷已于 M3 批次 B 修好——`zl-net/src/url.rs` 现在会拒绝空主机名
//! （`http://`、`http://:80/` 这类），这条断言现在是绿的。
//!

use zl_net::url::{parse, percent_decode, percent_decode_bytes, percent_encode, resolve_relative, EncodeSet, Url, UrlError};

fn url(text: &str) -> Url {
    parse(text).unwrap_or_else(|e| panic!("{text} 应当能解析：{e}"))
}

// ---------------------------------------------------------------------------
// A. 绝对 URL
// ---------------------------------------------------------------------------

#[test]
fn 绝对_url_的每个字段都正确() {
    let parsed = url("https://alice:secret@example.com:8443/a/b/c?x=1&y=2#frag");
    assert_eq!(parsed.scheme, "https");
    assert_eq!(parsed.username, "alice");
    assert_eq!(parsed.password.as_deref(), Some("secret"));
    assert_eq!(parsed.host, "example.com");
    assert_eq!(parsed.port, Some(8443));
    assert_eq!(parsed.path, "/a/b/c");
    assert_eq!(parsed.query.as_deref(), Some("x=1&y=2"));
    assert_eq!(parsed.fragment.as_deref(), Some("frag"));
    assert!(parsed.has_authority);
    assert!(parsed.is_secure());
}

#[test]
fn 协议名与主机名会转成小写() {
    let parsed = url("HTTP://Example.COM/Path");
    assert_eq!(parsed.scheme, "http");
    assert_eq!(parsed.host, "example.com");
    // 路径的大小写必须保留。
    assert_eq!(parsed.path, "/Path");
}

#[test]
fn 默认端口按协议区分() {
    assert_eq!(Url::default_port("http"), Some(80));
    assert_eq!(Url::default_port("https"), Some(443));
    assert_eq!(Url::default_port("ws"), Some(80));
    assert_eq!(Url::default_port("wss"), Some(443));
    assert_eq!(Url::default_port("ftp"), Some(21));
    assert_eq!(Url::default_port("mailto"), None);

    assert_eq!(url("http://example.com/").effective_port(), Some(80));
    assert_eq!(url("https://example.com/").effective_port(), Some(443));
    assert_eq!(url("ftp://example.com/").effective_port(), Some(21));
    assert_eq!(url("mailto:a@example.com").effective_port(), None);
}

#[test]
fn 显式写出的默认端口会被丢掉但有效端口不变() {
    let parsed = url("http://example.com:80/");
    assert_eq!(parsed.port, None, "默认端口应当被归一掉");
    assert_eq!(parsed.effective_port(), Some(80));

    let parsed = url("https://example.com:443/");
    assert_eq!(parsed.port, None);
    assert_eq!(parsed.effective_port(), Some(443));

    // 非默认端口必须保留。
    let parsed = url("http://example.com:8080/");
    assert_eq!(parsed.port, Some(8080));
    assert_eq!(parsed.effective_port(), Some(8080));
}

#[test]
fn 没有密码时密码是_none() {
    let parsed = url("http://alice@example.com/");
    assert_eq!(parsed.username, "alice");
    assert_eq!(parsed.password, None);
}

#[test]
fn ipv6_字面量能解析() {
    let parsed = url("http://[::1]:8080/x");
    assert_eq!(parsed.host, "::1");
    assert_eq!(parsed.port, Some(8080));
    assert_eq!(parsed.host_port(), "[::1]:8080");
    assert_eq!(parsed.to_string(), "http://[::1]:8080/x");
}

#[test]
fn ipv6_字面量不带端口() {
    let parsed = url("http://[2001:db8::1]/x");
    assert_eq!(parsed.host, "2001:db8::1");
    assert_eq!(parsed.port, None);
    assert_eq!(parsed.host_port(), "[2001:db8::1]");
}

#[test]
fn 路径与查询能拼回请求行() {
    assert_eq!(url("http://example.com/a?b=1").path_and_query(), "/a?b=1");
    assert_eq!(url("http://example.com").path_and_query(), "/");
    assert_eq!(url("http://example.com?b=1").path_and_query(), "/?b=1");
    assert_eq!(url("http://example.com/a#f").path_and_query(), "/a");
}

// ---------------------------------------------------------------------------
// B. 相对解析
// ---------------------------------------------------------------------------

#[test]
fn 相对解析处理各种形态() {
    let base = url("http://example.com/a/b/c?keep=1");

    // 普通相对路径：丢掉基准路径的最后一段。
    assert_eq!(
        resolve_relative(&base, "d").unwrap().to_string(),
        "http://example.com/a/b/d?keep=1"
    );
    // `../` 往上退一级。
    assert_eq!(
        resolve_relative(&base, "../d").unwrap().to_string(),
        "http://example.com/a/d?keep=1"
    );
    // `./` 不改变目录。
    assert_eq!(
        resolve_relative(&base, "./d").unwrap().to_string(),
        "http://example.com/a/b/d?keep=1"
    );
    // 根相对路径：整段丢掉基准路径。
    assert_eq!(
        resolve_relative(&base, "/x").unwrap().to_string(),
        "http://example.com/x?keep=1"
    );
    // 协议相对路径：协议沿用基准。
    assert_eq!(
        resolve_relative(&base, "//other.com/x").unwrap().to_string(),
        "http://other.com/x"
    );
    // 纯查询：路径沿用基准。
    assert_eq!(
        resolve_relative(&base, "?new=2").unwrap().to_string(),
        "http://example.com/a/b/c?new=2"
    );
    // 纯片段：路径与查询都沿用基准。
    assert_eq!(
        resolve_relative(&base, "#top").unwrap().to_string(),
        "http://example.com/a/b/c?keep=1#top"
    );
    // 空引用：等于基准去掉片段。
    assert_eq!(
        resolve_relative(&base, "").unwrap().to_string(),
        "http://example.com/a/b/c?keep=1"
    );
    // 绝对 URL：完全替换。
    assert_eq!(
        resolve_relative(&base, "https://other.com/y").unwrap().to_string(),
        "https://other.com/y"
    );
}

#[test]
fn 相对解析在基准带片段时空引用等于去掉片段() {
    let base = url("http://example.com/a?x=1#top");
    let resolved = resolve_relative(&base, "").unwrap();
    assert_eq!(resolved.fragment, None);
    assert_eq!(resolved.to_string(), "http://example.com/a?x=1");
}

#[test]
fn 相对解析在基准路径以斜杠结尾时不会多吞一段() {
    let base = url("http://example.com/a/b/");
    assert_eq!(
        resolve_relative(&base, "c").unwrap().to_string(),
        "http://example.com/a/b/c"
    );
}

// ---------------------------------------------------------------------------
// C. remove_dot_segments 的边界
// ---------------------------------------------------------------------------

#[test]
fn 点段消解的边界() {
    // `/a/b/../../c` → `/c`
    assert_eq!(url("http://example.com/a/b/../../c").path, "/c");
    // 开头的 `..` 被钳制在根。
    assert_eq!(url("http://example.com/../../x").path, "/x");
    assert_eq!(url("http://example.com/../../../x").path, "/x");
    // 结尾的 `/.` 与 `/..`
    assert_eq!(url("http://example.com/a/b/.").path, "/a/b/");
    assert_eq!(url("http://example.com/a/b/..").path, "/a/");
    // 中间的 `/./`
    assert_eq!(url("http://example.com/a/./b").path, "/a/b");
    // 不带前导斜杠的 `..` 段（相对路径里的）。
    assert_eq!(url("http://example.com/a/b/../c").path, "/a/c");
}

// ---------------------------------------------------------------------------
// D. 百分号编解码
// ---------------------------------------------------------------------------

#[test]
fn 百分号解码能还原中文与空格() {
    assert_eq!(percent_decode("%E4%B8%AD"), "中");
    assert_eq!(percent_decode("%E7%83%9B%E9%BE%99"), "烛龙");
    assert_eq!(percent_decode("a%20b"), "a b");
    assert_eq!(percent_decode("%2F"), "/");
}

#[test]
fn 非法的百分号序列按原样保留而不是报错() {
    // 口径必须一致：不能 panic，也不能悄悄丢字节。
    assert_eq!(percent_decode("%zz"), "%zz");
    assert_eq!(percent_decode("%A"), "%A");
    assert_eq!(percent_decode("100%"), "100%");
    assert_eq!(percent_decode("%"), "%");
    assert_eq!(percent_decode("%2"), "%2");
    assert_eq!(percent_decode("%2g"), "%2g");
    // 解码成字节时长度守恒（除合法的三字节序列外）。
    assert_eq!(percent_decode_bytes("%zz").len(), 3);
    assert_eq!(percent_decode_bytes("%2g").len(), 3);
}

#[test]
fn 百分号编码用对了字符集合() {
    // 路径不编码 `/`。
    assert_eq!(percent_encode("a/b", EncodeSet::Path), "a/b");
    // 查询不编码 `&` 与 `=`。
    assert_eq!(percent_encode("a=1&b=2", EncodeSet::Query), "a=1&b=2");
    // 查询里的空格与 `#` 要编码。
    assert_eq!(percent_encode("a b", EncodeSet::Query), "a%20b");
    assert_eq!(percent_encode("a#b", EncodeSet::Query), "a%23b");
    // 非 ASCII 一律按 UTF-8 编码。
    assert_eq!(percent_encode("中", EncodeSet::Path), "%E4%B8%AD");
    assert_eq!(percent_encode("中", EncodeSet::Query), "%E4%B8%AD");
    // 用户信息里的 `/` 与 `:` 要编码。
    assert_eq!(percent_encode("a/b", EncodeSet::Userinfo), "a%2Fb");
    assert_eq!(percent_encode("a:b", EncodeSet::Userinfo), "a%3Ab");
    // 片段里的 `#` 是分隔符，不编码。
    assert_eq!(percent_encode("a#b", EncodeSet::Fragment), "a#b");
}

#[test]
fn 编码解码可以往返() {
    let text = "中文 with spaces & symbols=/?";
    let encoded = percent_encode(text, EncodeSet::Path);
    assert_eq!(percent_decode(&encoded), text);
}

// ---------------------------------------------------------------------------
// E. 非法输入
// ---------------------------------------------------------------------------

#[test]
fn 空字符串与没有协议会被拒绝() {
    assert!(matches!(parse(""), Err(UrlError::MissingScheme)));
    assert!(matches!(parse("example.com/x"), Err(UrlError::MissingScheme)));
    assert!(matches!(parse("//example.com/x"), Err(UrlError::MissingScheme)));
    assert!(matches!(parse("/just/a/path"), Err(UrlError::MissingScheme)));
}

#[test]
fn 非法端口会被拒绝() {
    assert!(matches!(parse("http://example.com:abc/"), Err(UrlError::InvalidPort(_))));
    assert!(matches!(parse("http://example.com:99999/"), Err(UrlError::InvalidPort(_))));
    assert!(matches!(parse("http://example.com:-1/"), Err(UrlError::InvalidPort(_))));
    assert!(matches!(parse("http://example.com:65536/"), Err(UrlError::InvalidPort(_))));
    // 边界值 65535 是合法的。
    assert_eq!(url("http://example.com:65535/").port, Some(65535));
}

#[test]
fn 主机名里的非法字符会被拒绝() {
    for text in [
        "http://exa mple.com/",
        "http://exam<ple.com/",
        "http://ex%00ample.com/",
    ] {
        let result = parse(text);
        assert!(result.is_err(), "{text} 应当被拒绝，实际是：{result:?}");
    }
}

#[test]
fn 路径里的空格会被百分号编码成_20() {
    // WHATWG 口径：路径里的空格编码成 %20。
    // 解析阶段就规范化好了，所以 `path` 拿到的已经是编码形态。
    let parsed = url("http://example.com/a b");
    assert_eq!(parsed.path, "/a%20b");
    assert_eq!(parsed.decoded_path(), "/a b", "解码后应当还原成原来的形态");
}

#[test]
fn 已经百分号编码过的串不会被二次编码() {
    // `%` 不在编码集里，所以 `%20` 不会被变成 `%2520`。
    let parsed = url("http://example.com/a%20b");
    assert_eq!(parsed.path, "/a%20b");
    assert_eq!(parsed.decoded_path(), "/a b");
}

#[test]
fn 路径里的非_ascii_字符会按_utf8_百分号编码() {
    // 裸的中文按 UTF-8 编码成 %XX——这样请求行才是合法的 ASCII。
    let parsed = url("http://example.com/中文");
    assert_eq!(parsed.path, "/%E4%B8%AD%E6%96%87");
    assert_eq!(parsed.decoded_path(), "/中文");
}

#[test]
fn 百分号编码是幂等的() {
    // 同一个资源的两种写法（`/中文` 与 `/%E4%B8%AD%E6%96%87`）得到同一个串，
    // 编码后的串再 parse 一次还是同一个——往返幂等。
    let raw = url("http://example.com/中文");
    let encoded = url("http://example.com/%E4%B8%AD%E6%96%87");
    assert_eq!(raw.to_string(), encoded.to_string());
    let again = url(&raw.to_string());
    assert_eq!(again.to_string(), raw.to_string());
}

#[test]
fn 缺主机的特殊协议会被拒绝() {
    assert!(matches!(parse("http:/x"), Err(UrlError::InvalidHost(_))));
    assert!(matches!(parse("http:example.com/x"), Err(UrlError::InvalidHost(_))));
}

#[test]
fn 非法协议名会被当成没有协议() {
    // 协议名必须以字母开头。
    assert!(matches!(parse("1http://example.com/"), Err(UrlError::MissingScheme)));
    assert!(matches!(parse("+http://example.com/"), Err(UrlError::MissingScheme)));
}

// ---------------------------------------------------------------------------
// F. 非 ASCII 主机名（验收项：中文文案）
// ---------------------------------------------------------------------------

#[test]
fn 非_ascii_主机名会被拒绝且错误文案是中文() {
    for text in ["http://例え.テスト/", "http://中文域名.com/", "http://xn--fsq.com/"] {
        // 最后一个是纯 ASCII 的 punycode，应当能解析（内核不转写 punycode，
        // 但也不该拒绝纯 ASCII）。
        if text == "http://xn--fsq.com/" {
            assert!(parse(text).is_ok(), "{text} 是纯 ASCII，应当能解析");
            continue;
        }
        let error = parse(text).expect_err("非 ASCII 主机名必须被拒绝");
        assert!(
            matches!(error, UrlError::NonAsciiHost(_)),
            "{text} 实际是：{error:?}"
        );
        let message = error.to_string();
        assert!(
            message.contains("暂不支持国际化域名"),
            "{text} 的错误文案必须提到「暂不支持国际化域名」，实际是：{message}"
        );
    }
}

// ---------------------------------------------------------------------------
// G. file: URL 的解析（只测解析，不测往返）
// ---------------------------------------------------------------------------

#[test]
fn file_url_只解析不转换() {
    // Windows 形态：盘符属于路径段。
    let parsed = url("file:///C:/path/to.html");
    assert_eq!(parsed.scheme, "file");
    assert_eq!(parsed.host, "");
    assert_eq!(parsed.path, "/C:/path/to.html");

    // POSIX 形态。
    let parsed = url("file:///home/u/x.html");
    assert_eq!(parsed.scheme, "file");
    assert_eq!(parsed.host, "");
    assert_eq!(parsed.path, "/home/u/x.html");

    // UNC 共享：主机名留在 host 段。
    let parsed = url("file://server/share/a.html");
    assert_eq!(parsed.scheme, "file");
    assert_eq!(parsed.host, "server");
    assert_eq!(parsed.path, "/share/a.html");

    // localhost 等价于空主机。
    let parsed = url("file://localhost/home/x.html");
    assert_eq!(parsed.host, "");
    assert_eq!(parsed.path, "/home/x.html");
}

// ---------------------------------------------------------------------------
// H. 杂项
// ---------------------------------------------------------------------------

#[test]
fn 首尾空白会被裁掉() {
    assert_eq!(url("  http://example.com/  ").to_string(), "http://example.com/");
}

#[test]
fn 空的查询串会被保留下来() {
    let parsed = url("http://example.com/p?");
    assert_eq!(parsed.query.as_deref(), Some(""));
}

#[test]
fn 特殊协议里反斜杠等价于斜杠() {
    assert_eq!(url("http://example.com\\a\\b").path, "/a/b");
}

#[test]
fn 非特殊协议保留路径原样() {
    let parsed = url("mailto:someone@example.com");
    assert_eq!(parsed.scheme, "mailto");
    assert_eq!(parsed.path, "someone@example.com");
    assert!(!parsed.has_authority);
}

// ---------------------------------------------------------------------------
// I. 缺陷 D-01：空主机的特殊协议 URL 没有被拒绝
// ---------------------------------------------------------------------------
//
// 期望：`http://`（只有协议与 authority 分隔符、没有主机名）应当像
// `http:/x` 一样被拒绝（`UrlError::InvalidHost`）。
// 实际：`parse("http://")` 返回 Ok，host 是空字符串。
// WHATWG URL 标准也把 "http://" 列为解析失败。
// 位置：crates/zl-net/src/url.rs 的 `build`（`has_authority` 为真时没有检查 host 是否为空）。

#[test]
fn 只有协议的_url_应当被拒绝() {
    for text in ["http://", "https://", "http:///", "http://:80/"] {
        let result = parse(text);
        assert!(
            matches!(result, Err(UrlError::InvalidHost(_))),
            "{text:?} 应当被拒绝（空主机），实际是：{result:?}"
        );
    }
}
