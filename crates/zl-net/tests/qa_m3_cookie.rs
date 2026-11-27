//! QA 独立验收：Cookie（RFC 6265 口径）。
//!
//! 覆盖：`Set-Cookie` 的全部属性、`Max-Age` 优先于 `Expires`、host-only 语义、
//! 域名匹配（完整标签）、路径匹配（标签边界）、`Secure` 只在 https 发送、
//! 非法 Cookie 直接丢弃、以及 `parse_http_date_ms`。

use zl_net::cookie::{
    build_cookie_header, domain_match, matching, parse_http_date_ms, parse_set_cookie,
    parse_set_cookie_at, path_match, SameSite,
};
use zl_net::url::{parse, Url};

fn url(text: &str) -> Url {
    parse(text).unwrap_or_else(|e| panic!("{text} 应当能解析：{e}"))
}

// ---------------------------------------------------------------------------
// A. 属性解析
// ---------------------------------------------------------------------------

#[test]
fn set_cookie_的全部属性都能解析() {
    let header = "sid=abc; Expires=Wed, 09 Jun 2021 10:18:14 GMT; Max-Age=3600; \
                  Domain=example.com; Path=/app; Secure; HttpOnly; SameSite=Lax";
    let cookie = parse_set_cookie(header, &url("https://www.example.com/app/x")).expect("应当能解析");
    assert_eq!(cookie.name, "sid");
    assert_eq!(cookie.value, "abc");
    assert_eq!(cookie.domain, "example.com");
    assert_eq!(cookie.path, "/app");
    assert_eq!(cookie.max_age, Some(3600));
    assert!(cookie.secure);
    assert!(cookie.http_only);
    assert_eq!(cookie.same_site, SameSite::Lax);
    assert!(!cookie.host_only);
}

#[test]
fn same_site_的三种取值都能识别() {
    for (text, expected) in [
        ("a=1; SameSite=Strict", SameSite::Strict),
        ("a=1; SameSite=Lax", SameSite::Lax),
        ("a=1; SameSite=None", SameSite::None),
        ("a=1; SameSite=STRICT", SameSite::Strict),
        ("a=1; SameSite=weird", SameSite::Unspecified),
        ("a=1", SameSite::Unspecified),
    ] {
        let cookie = parse_set_cookie(text, &url("https://example.com/")).expect("应当能解析");
        assert_eq!(cookie.same_site, expected, "{text}");
    }
}

#[test]
fn secure_与_httponly_是布尔属性() {
    let cookie = parse_set_cookie("a=1; Secure; HttpOnly", &url("https://example.com/"))
        .expect("应当能解析");
    assert!(cookie.secure);
    assert!(cookie.http_only);

    let cookie = parse_set_cookie("a=1", &url("https://example.com/")).expect("应当能解析");
    assert!(!cookie.secure);
    assert!(!cookie.http_only);
}

// ---------------------------------------------------------------------------
// B. Max-Age 优先于 Expires
// ---------------------------------------------------------------------------

#[test]
fn max_age_优先于_expires() {
    let header = "sid=abc; Expires=Wed, 09 Jun 2021 10:18:14 GMT; Max-Age=60";
    let cookie = parse_set_cookie_at(header, &url("https://example.com/"), 1_000_000)
        .expect("应当能解析");
    // Max-Age 生效：1_000_000 + 60_000。
    assert_eq!(cookie.expires_ms, Some(1_060_000));
}

#[test]
fn max_age_为零表示立即过期() {
    let header = "sid=abc; Expires=Wed, 09 Jun 2021 10:18:14 GMT; Max-Age=0";
    let cookie = parse_set_cookie_at(header, &url("https://example.com/"), 1_000_000)
        .expect("应当能解析");
    assert_eq!(cookie.expires_ms, Some(1_000_000));
    assert!(cookie.is_expired_at(1_000_000), "Max-Age=0 必须立即过期");
    assert!(cookie.is_expired_at(1_000_001));
}

#[test]
fn 没有_max_age_时用_expires() {
    let cookie = parse_set_cookie("sid=abc; Expires=Wed, 09 Jun 2021 10:18:14 GMT", &url("https://example.com/"))
        .expect("应当能解析");
    assert_eq!(cookie.expires_ms, Some(1_623_233_894_000));
    assert!(!cookie.is_expired_at(1_623_233_893_999));
    assert!(cookie.is_expired_at(1_623_233_894_000));
}

// ---------------------------------------------------------------------------
// C. 域名匹配
// ---------------------------------------------------------------------------

#[test]
fn host_only_的_cookie_不发给子域() {
    let cookie = parse_set_cookie("a=1", &url("https://www.example.com/")).expect("应当能解析");
    assert!(cookie.host_only);
    assert_eq!(cookie.domain, "www.example.com");
    assert!(matching(&cookie, &url("https://www.example.com/")));
    assert!(!matching(&cookie, &url("https://example.com/")));
    assert!(!matching(&cookie, &url("https://sub.www.example.com/")));
}

#[test]
fn 指定了_domain_的_cookie_会发给子域() {
    let cookie =
        parse_set_cookie("a=1; Domain=example.com", &url("https://www.example.com/")).expect("应当能解析");
    assert!(!cookie.host_only);
    assert!(matching(&cookie, &url("https://www.example.com/")));
    assert!(matching(&cookie, &url("https://sub.example.com/")));
}

#[test]
fn 域名匹配要求完整的标签() {
    // `evilnotexample.com` 不是 `example.com` 的子域。
    assert!(!domain_match("evilnotexample.com", "example.com"));
    assert!(domain_match("sub.example.com", "example.com"));
    assert!(domain_match("example.com", "example.com"));
    // `example.com` 不是 `notexample.com` 的子域。
    assert!(!domain_match("example.com", "notexample.com"));
    // 后缀在后面也不行。
    assert!(!domain_match("example.com.evil.com", "example.com"));
    // 更长的域名仍然是短域名的子域。
    assert!(domain_match("a.b.example.com", "example.com"));
}

#[test]
fn domain_与请求主机不匹配时整个_cookie_作废() {
    assert!(parse_set_cookie("a=1; Domain=other.com", &url("https://example.com/")).is_none());
    assert!(parse_set_cookie("a=1; Domain=example.com", &url("https://www.example.com/")).is_some());
    // 前导点会被去掉。
    let cookie =
        parse_set_cookie("a=1; Domain=.example.com", &url("https://www.example.com/")).expect("应当能解析");
    assert_eq!(cookie.domain, "example.com");
}

// ---------------------------------------------------------------------------
// D. 路径匹配
// ---------------------------------------------------------------------------

#[test]
fn 路径匹配要求标签边界() {
    assert!(path_match("/abc", "/abc"));
    assert!(path_match("/abc/d", "/abc"));
    assert!(!path_match("/abcd", "/abc"));
    assert!(path_match("/abc/d", "/abc/"));
    assert!(!path_match("/", "/abc"));
    assert!(path_match("/", "/"));
}

#[test]
fn 没有_path_属性时用默认路径() {
    let cookie =
        parse_set_cookie("a=1", &url("https://example.com/dir/page.html")).expect("应当能解析");
    assert_eq!(cookie.path, "/dir");
    let cookie = parse_set_cookie("a=1", &url("https://example.com/page.html")).expect("应当能解析");
    assert_eq!(cookie.path, "/");
    let cookie = parse_set_cookie("a=1", &url("https://example.com/a/b/c")).expect("应当能解析");
    assert_eq!(cookie.path, "/a/b");
}

#[test]
fn 路径不匹配的_cookie_不会被发送() {
    let cookie =
        parse_set_cookie("a=1; Path=/abc", &url("https://example.com/abc")).expect("应当能解析");
    assert!(matching(&cookie, &url("https://example.com/abc")));
    assert!(matching(&cookie, &url("https://example.com/abc/d")));
    assert!(!matching(&cookie, &url("https://example.com/abcd")));
    assert!(!matching(&cookie, &url("https://example.com/")));
}

// ---------------------------------------------------------------------------
// E. Secure
// ---------------------------------------------------------------------------

#[test]
fn secure_的_cookie_只在_https_上发送() {
    let cookie = parse_set_cookie("a=1; Secure", &url("https://example.com/")).expect("应当能解析");
    assert!(matching(&cookie, &url("https://example.com/")));
    assert!(matching(&cookie, &url("wss://example.com/")));
    assert!(!matching(&cookie, &url("http://example.com/")));
    assert!(!matching(&cookie, &url("ws://example.com/")));
}

// ---------------------------------------------------------------------------
// F. 非法 Cookie
// ---------------------------------------------------------------------------

#[test]
fn 非法的_cookie_会被直接丢弃而不是_panic() {
    for header in [
        "=abc",             // 没有名字
        "no-equals-sign",   // 没有等号
        "a b=1",            // 名字里有空格
        "a=1 2",            // 值里有空格
        "a=1;2",            // 没有等号的属性（这个是合法的，见下）
        "",                 // 空
        "; Domain=x",       // 第一个分段就是空的
    ] {
        let result = parse_set_cookie(header, &url("https://example.com/"));
        if header == "a=1;2" {
            assert!(result.is_some(), "没有等号的属性应当被忽略而不是丢弃整个 Cookie");
            continue;
        }
        assert!(result.is_none(), "{header:?} 应当被丢弃，实际是：{result:?}");
    }
}

#[test]
fn 没有等号的属性会被忽略而不是丢弃整个_cookie() {
    let cookie = parse_set_cookie("a=1; 2; Path=/", &url("https://example.com/")).expect("应当能解析");
    assert_eq!(cookie.name, "a");
    assert_eq!(cookie.value, "1");
    assert_eq!(cookie.path, "/");
}

// ---------------------------------------------------------------------------
// G. HTTP 日期
// ---------------------------------------------------------------------------

#[test]
fn parse_http_date_ms_能解析_rfc1123_格式() {
    assert_eq!(parse_http_date_ms("Wed, 09 Jun 2021 10:18:14 GMT"), Some(1_623_233_894_000));
    assert_eq!(parse_http_date_ms("  Wed, 09 Jun 2021 10:18:14 GMT  "), Some(1_623_233_894_000));
    // 1970 元旦。
    assert_eq!(parse_http_date_ms("Thu, 01 Jan 1970 00:00:00 GMT"), Some(0));
    // 2000 元旦。
    assert_eq!(parse_http_date_ms("Sat, 01 Jan 2000 00:00:00 GMT"), Some(946_684_800_000));
}

#[test]
fn parse_http_date_ms_对不认识的格式返回_none() {
    for text in ["不是日期", "", "Wed, 09 Jun 2021", "Wed, 09 Xxx 2021 10:18:14 GMT", "Wed, 09 Jun 2021 99:18:14 GMT"] {
        assert_eq!(parse_http_date_ms(text), None, "{text:?} 应当解析失败");
    }
}

// ---------------------------------------------------------------------------
// H. 请求头生成
// ---------------------------------------------------------------------------

#[test]
fn cookie_请求头按名字和值拼接() {
    let a = parse_set_cookie("a=1", &url("https://example.com/")).expect("应当能解析");
    let b = parse_set_cookie("b=2", &url("https://example.com/")).expect("应当能解析");
    assert_eq!(build_cookie_header([&a, &b].into_iter()), "a=1; b=2");
    assert_eq!(build_cookie_header(std::iter::empty()), "");
}
