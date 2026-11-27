//! 验收 D-04：Cookie 罐的键按 RFC 6265 §5.3 处理。
//!
//! 缺陷现象：`CookieKey` 里带了 `secure`，于是 `sid=1` 与
//! `sid=2; Secure` 被当成**两条**不同的 Cookie，`Cookie:` 请求头变成
//! `sid=1; sid=2`——服务器会把两个同名 Cookie 的行为搞混。
//!
//! 依据：RFC 6265 §5.3 第 2 步，Cookie 的替换键是 `(name, domain, path)`，
//! **不含 `Secure`**。`Secure` 描述的是「这条 Cookie 允许怎么用」，
//! 只在读取时生效（明文通道上不能带），不参与身份。
//!
//! 期望：同名、同域、同路径的 Cookie 无论 `Secure` 与否，都只有一条，
//! 后来者覆盖先来的。

use zl_net::cookie::{build_cookie_header, parse_set_cookie, Cookie};
use zl_net::url::{parse, Url};
use zl_netctx::store::CookieStore;

/// 解析一个 URL。
fn url(text: &str) -> Url {
    parse(text).unwrap_or_else(|e| panic!("{text} 应当能解析：{e}"))
}

/// 按请求 URL 解析一条 `Set-Cookie`。
fn cookie(header: &str, request: &str) -> Cookie {
    parse_set_cookie(header, &url(request)).expect("Cookie 应当能解析")
}

#[test]
fn 同名_cookie_不因_secure_不同而多出一条() {
    let mut store = CookieStore::new();
    store.insert(cookie("sid=1", "https://example.com/"), None);
    store.insert(cookie("sid=2; Secure", "https://example.com/"), None);

    assert_eq!(store.len(), 1, "键里不含 secure，所以同名的是同一条");
    assert!(!store.is_empty(), "罐子里应当有一条 Cookie");
}

#[test]
fn matching_只返回一条且是后来的那条() {
    let mut store = CookieStore::new();
    store.insert(cookie("sid=1", "https://example.com/"), None);
    store.insert(cookie("sid=2; Secure", "https://example.com/"), None);

    let matched = store.matching(&url("https://example.com/"), None);
    assert_eq!(matched.len(), 1, "只能匹配到一条");
    assert_eq!(matched[0].value, "2", "后来的那条覆盖先来的那条");
    assert_eq!(matched[0].name, "sid");
}

#[test]
fn 请求头里不会出现两条同名_cookie() {
    let mut store = CookieStore::new();
    store.insert(cookie("sid=1", "https://example.com/"), None);
    store.insert(cookie("sid=2; Secure", "https://example.com/"), None);

    let matched = store.matching(&url("https://example.com/"), None);
    let header = build_cookie_header(matched.iter());
    assert_eq!(header, "sid=2", "请求头里只能有一条 sid");
    assert!(!header.contains("sid=1"), "请求头里不该再有 sid=1：{header}");
}

#[test]
fn 键不含_secure_但读取时_secure_仍然生效() {
    // 键里没有 secure，但「能不能带出去」仍然看 secure：
    // 明文通道上不能带 `Secure` 的 Cookie。
    let mut store = CookieStore::new();
    store.insert(cookie("sid=2; Secure", "https://example.com/"), None);

    let secure = store.matching(&url("https://example.com/"), None);
    assert_eq!(secure.len(), 1, "加密通道上应当能带出去");

    let plain = store.matching(&url("http://example.com/"), None);
    assert_eq!(plain.len(), 0, "明文通道上不能带 `Secure` 的 Cookie");
}

#[test]
fn 域与路径不同_仍然是不同的_cookie() {
    let mut store = CookieStore::new();
    store.insert(cookie("sid=1", "https://example.com/"), None);
    store.insert(cookie("sid=2", "https://other.example.com/"), None);
    store.insert(cookie("sid=3", "https://example.com/app/"), None);

    // 三条：域名不同、路径不同，各算一条。
    assert_eq!(store.len(), 3);
    assert_eq!(store.matching(&url("https://example.com/"), None).len(), 1);
    assert_eq!(store.matching(&url("https://example.com/app/x"), None).len(), 2);
}

#[test]
fn 分区不同_仍然是不同的_cookie() {
    let mut store = CookieStore::new();
    store.insert(cookie("sid=1", "https://example.com/"), None);
    store.insert(cookie("sid=2; Secure", "https://example.com/"), Some("分区一".to_string()));

    // 分区是键的第四维，所以不同分区里的同名 Cookie 各算一条。
    assert_eq!(store.len(), 2);
    assert_eq!(store.matching(&url("https://example.com/"), None).len(), 1);
    assert_eq!(store.matching(&url("https://example.com/"), Some("分区一")).len(), 1);
}
