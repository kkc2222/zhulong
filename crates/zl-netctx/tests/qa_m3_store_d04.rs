#![forbid(unsafe_code)]

//! QA 独立验收（缺陷 D-04 收口）：Cookie 罐的键。
//!
//! 架构 §2.7 的裁定：Cookie 在罐子里的键是 **(域名, 路径, 名字, 分区)**，
//! **不含 `secure`**——RFC 6265 §5.3 第 2 步的替换键是 `(name, domain, path)`。
//! `secure` 是**属性**（决定这条 Cookie 什么时候能发出去），不是**身份**。
//!
//! 判据全部照架构裁定写，与实现无关；这一份与工程师自己写的
//! `qa_m3_d04_cookie_key.rs` 相互独立。

use zl_net::cookie::{build_cookie_header, parse_set_cookie};
use zl_net::url::{parse, Url};
use zl_netctx::store::CookieStore;

fn url(text: &str) -> Url {
    parse(text).unwrap_or_else(|e| panic!("{text} 应当能解析：{e}"))
}

fn cookie(header: &str, request: &str) -> zl_net::cookie::Cookie {
    parse_set_cookie(header, &url(request)).expect("Cookie 应当能解析")
}

// ---------------------------------------------------------------------------
// A. 键里不含 secure：同名同域同路径只留一条
// ---------------------------------------------------------------------------

#[test]
fn 同名同域同路径的_cookie_不因_secure_不同而多出一条() {
    let mut store = CookieStore::new();
    store.insert(cookie("sid=1", "https://example.com/"), None);
    store.insert(cookie("sid=2; Secure", "https://example.com/"), None);
    assert_eq!(store.len(), 1, "同名同域同路径的 Cookie 只能有一条：secure 不参与键");
    let matched = store.matching(&url("https://example.com/"), None);
    assert_eq!(matched.len(), 1, "只应当匹配到一条");
    assert_eq!(matched[0].value, "2", "后写进来的覆盖先写进来的");
}

#[test]
fn 快照里也只有一条() {
    let mut store = CookieStore::new();
    store.insert(cookie("sid=1", "https://example.com/"), None);
    store.insert(cookie("sid=2; Secure", "https://example.com/"), None);
    assert_eq!(store.snapshot().len(), 1, "快照里同样不能出现两条同名 Cookie");
}

#[test]
fn cookie_请求头不会出现两条同名_cookie() {
    let mut store = CookieStore::new();
    store.insert(cookie("sid=1", "https://example.com/"), None);
    store.insert(cookie("sid=2; Secure", "https://example.com/"), None);
    let matched = store.matching(&url("https://example.com/"), None);
    let header = build_cookie_header(matched.iter());
    assert_eq!(header, "sid=2", "请求头应当只有后来的那一条");
    assert!(!header.contains("sid=1"), "不能同时带上旧值：{header}");
}

// ---------------------------------------------------------------------------
// B. secure 只在读取时生效
// ---------------------------------------------------------------------------

#[test]
fn secure_只影响能不能发出去_不影响身份() {
    let mut store = CookieStore::new();
    store.insert(cookie("sid=2; Secure", "https://example.com/"), None);
    assert_eq!(store.len(), 1);
    // 明文通道不发 secure 的 Cookie。
    assert!(
        store.matching(&url("http://example.com/"), None).is_empty(),
        "secure 的 Cookie 不能走明文通道"
    );
    // 加密通道才发。
    assert_eq!(store.matching(&url("https://example.com/"), None).len(), 1);
    // 再写一条同名的、不带 Secure 的：还是一条，属性被更新成「可以走明文」。
    store.insert(cookie("sid=3", "https://example.com/"), None);
    assert_eq!(store.len(), 1, "仍然只能有一条");
    let matched = store.matching(&url("http://example.com/"), None);
    assert_eq!(matched.len(), 1, "覆盖之后 secure 属性应当被更新");
    assert_eq!(matched[0].value, "3");
    assert!(!matched[0].secure, "覆盖之后 secure 属性应当变成 false");
}

// ---------------------------------------------------------------------------
// C. 键里仍然要区分域名、路径与分区
// ---------------------------------------------------------------------------

#[test]
fn 域名路径分区不同_仍然算不同的_cookie() {
    let mut store = CookieStore::new();
    // 同域名、不同路径 → 两条。
    store.insert(cookie("sid=1; Path=/a", "https://example.com/a"), None);
    store.insert(cookie("sid=2; Path=/b", "https://example.com/b"), None);
    assert_eq!(store.len(), 2, "路径不同是两条");

    // 同路径、不同域名 → 两条。
    store.insert(cookie("sid=3", "https://example.com/"), None);
    store.insert(cookie("sid=4", "https://other.example/"), None);
    assert_eq!(store.len(), 4, "域名不同是两条");

    // 同域名同路径、不同分区 → 两条。
    store.insert(cookie("sid=1; Path=/a", "https://example.com/a"), Some("分区甲".to_string()));
    assert_eq!(store.len(), 5, "分区不同是两条");

    // 分区之间互不可见。
    let in_partition = store.matching(&url("https://example.com/a"), Some("分区甲"));
    assert_eq!(in_partition.len(), 1, "分区甲里只有自己那一条");
    assert_eq!(in_partition[0].value, "1");
    // 默认分区里的两条（路径 /a 与路径 /）都匹配这个 URL——路径 / 是前缀匹配。
    let in_default = store.matching(&url("https://example.com/a"), None);
    assert_eq!(in_default.len(), 2, "默认分区里路径 /a 与路径 / 的两条都匹配");
    let mut values: Vec<&str> = in_default.iter().map(|cookie| cookie.value.as_str()).collect();
    values.sort_unstable();
    assert_eq!(values, vec!["1", "3"]);
    assert!(store.matching(&url("https://example.com/a"), Some("分区乙")).is_empty(), "别的分区看不到");
}
