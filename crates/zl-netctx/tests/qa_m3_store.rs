//! QA 独立验收：网络上下文的存储层（Cookie 罐 / HTTP 缓存 / HSTS 表）。
//!
//! 覆盖：N-A1（存储之间互不可见）、N-A2（同一个存储被共用时共享）、
//! 分区隔离、缓存的字节上限与最旧淘汰、`no-store` / `no-cache`、
//! 过期清理、以及 HSTS 的过期判断。

use zl_net::cookie::parse_set_cookie;
use zl_net::headers::Headers;
use zl_net::url::{parse, Url};
use zl_netctx::store::{CacheStore, CachedResponse, CookieStore, HstsStore};

fn url(text: &str) -> Url {
    parse(text).unwrap_or_else(|e| panic!("{text} 应当能解析：{e}"))
}

fn cookie(header: &str, request: &str) -> zl_net::cookie::Cookie {
    parse_set_cookie(header, &url(request)).expect("Cookie 应当能解析")
}

fn response(body: &[u8]) -> CachedResponse {
    CachedResponse::new(200, Headers::new(), body.to_vec(), 0)
}

// ---------------------------------------------------------------------------
// A. N-A1：存储之间互不可见
// ---------------------------------------------------------------------------

#[test]
fn 两个_cookie_罐互不可见() {
    let mut first = CookieStore::new();
    let second = CookieStore::new();
    first.insert(cookie("a=1", "https://example.com/"), None);
    assert_eq!(first.len(), 1);
    assert_eq!(second.len(), 0, "另一个罐子必须看不到数据");
    assert!(second.matching(&url("https://example.com/"), None).is_empty());
    assert_eq!(second.snapshot().len(), 0);
    assert!(second.is_empty());
}

#[test]
fn 两个缓存互不可见() {
    let mut first = CacheStore::new(1024);
    let second = CacheStore::new(1024);
    assert!(first.put("https://example.com/", response(b"body")));
    assert!(second.get("https://example.com/").is_none(), "另一个缓存必须看不到数据");
    assert_eq!(first.total_bytes(), 4);
    assert_eq!(second.total_bytes(), 0);
    assert!(second.is_empty());
}

#[test]
fn 两个_hsts_表互不可见() {
    let mut first = HstsStore::new();
    let second = HstsStore::new();
    first.add("example.com", Some(10_000));
    assert!(first.contains("example.com"));
    assert!(!second.contains("example.com"));
    assert_eq!(second.hosts().len(), 0);
}

// ---------------------------------------------------------------------------
// B. N-A2：同一个存储被共用时共享
// ---------------------------------------------------------------------------

#[test]
fn 同一个_cookie_罐被两个使用者共用时共享数据() {
    let mut store = CookieStore::new();
    // 第一个「使用者」写入。
    store.insert(cookie("a=1", "https://example.com/"), None);
    // 第二个「使用者」（同一个罐子）能看到并继续写。
    let seen = store.matching(&url("https://example.com/"), None);
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].value, "1");
    store.insert(cookie("b=2", "https://example.com/"), None);
    assert_eq!(store.len(), 2);
    assert_eq!(store.matching(&url("https://example.com/"), None).len(), 2);
}

#[test]
fn 同一个缓存被共用时共享数据() {
    let mut store = CacheStore::new(1024);
    assert!(store.put("https://example.com/a", response(b"first")));
    assert!(store.get("https://example.com/a").is_some());
    assert!(store.put("https://example.com/b", response(b"second")));
    assert_eq!(store.len(), 2);
    assert_eq!(store.total_bytes(), 11);
}

// ---------------------------------------------------------------------------
// C. 分区隔离
// ---------------------------------------------------------------------------

#[test]
fn 分区是严格隔离的() {
    let mut store = CookieStore::new();
    store.insert(cookie("a=1", "https://example.com/"), None);
    store.insert(cookie("b=2", "https://example.com/"), Some("分区一".to_string()));
    store.insert(cookie("c=3", "https://example.com/"), Some("分区二".to_string()));

    // 同 host / path / 名字，但分区不同 → 各自独立。
    assert_eq!(store.matching(&url("https://example.com/"), None).len(), 1);
    assert_eq!(store.matching(&url("https://example.com/"), Some("分区一")).len(), 1);
    assert_eq!(store.matching(&url("https://example.com/"), Some("分区二")).len(), 1);
    // 不存在的分区什么都看不到。
    assert!(store.matching(&url("https://example.com/"), Some("分区三")).is_empty());
    assert_eq!(store.partitions(), vec!["分区一".to_string(), "分区二".to_string()]);
}

#[test]
fn 同一个分区里同名_cookie_会互相覆盖() {
    let mut store = CookieStore::new();
    store.insert(cookie("a=1", "https://example.com/"), Some("分区一".to_string()));
    store.insert(cookie("a=2", "https://example.com/"), Some("分区一".to_string()));
    assert_eq!(store.len(), 1);
    let matched = store.matching(&url("https://example.com/"), Some("分区一"));
    assert_eq!(matched[0].value, "2");
}

#[test]
fn 不同分区里同名_cookie_互不覆盖() {
    let mut store = CookieStore::new();
    store.insert(cookie("a=1", "https://example.com/"), None);
    store.insert(cookie("a=2", "https://example.com/"), Some("分区一".to_string()));
    assert_eq!(store.len(), 2, "不同分区里的同名 Cookie 应当各自保留");
}

// ---------------------------------------------------------------------------
// D. 缓存的容量与淘汰
// ---------------------------------------------------------------------------

#[test]
fn 缓存超限时按最旧淘汰() {
    let mut cache = CacheStore::new(10);
    assert!(cache.put("https://example.com/a", response(b"12345")));
    assert!(cache.put("https://example.com/b", response(b"12345")));
    assert_eq!(cache.total_bytes(), 10);
    // 再放一条就要淘汰最旧的。
    assert!(cache.put("https://example.com/c", response(b"12345")));
    assert_eq!(cache.total_bytes(), 10);
    assert!(cache.get("https://example.com/a").is_none(), "最旧的应当被淘汰");
    assert!(cache.get("https://example.com/b").is_some());
    assert!(cache.get("https://example.com/c").is_some());
}

#[test]
fn 单条超过总上限的缓存不存() {
    let mut cache = CacheStore::new(4);
    assert!(!cache.put("https://example.com/", response(b"123456")));
    assert!(cache.is_empty());
    assert_eq!(cache.total_bytes(), 0);
}

#[test]
fn 同一个_url_重新缓存会替换旧的() {
    let mut cache = CacheStore::new(1024);
    assert!(cache.put("https://example.com/", response(b"old")));
    assert!(cache.put("https://example.com/", response(b"new")));
    assert_eq!(cache.len(), 1);
    assert_eq!(cache.total_bytes(), 3, "旧条目的字节数必须被扣掉");
    assert_eq!(cache.get("https://example.com/").unwrap().body, b"new");
}

#[test]
fn 缓存遵守_no_store_() {
    let mut cache = CacheStore::new(1024);
    let mut headers = Headers::new();
    headers.append("Cache-Control", "no-store");
    let mut cached = CachedResponse::new(200, headers, b"x".to_vec(), 0);
    cached.expires_ms = None;
    assert!(!cache.put("https://example.com/", cached));
    assert!(cache.is_empty());
}

#[test]
fn 缓存遵守_no_cache_() {
    let mut cache = CacheStore::new(1024);
    let mut headers = Headers::new();
    headers.append("Cache-Control", "no-cache");
    let cached = CachedResponse::new(200, headers, b"x".to_vec(), 0);
    assert!(cache.put("https://example.com/", cached));
    // 每次都要回源，所以取不到。
    assert!(cache.get("https://example.com/").is_none());
    assert!(cache.get_at("https://example.com/", 0).is_none());
}

#[test]
fn 缓存条目会按过期时间失效() {
    let mut cache = CacheStore::new(1024);
    let mut cached = response(b"x");
    cached.expires_ms = Some(1_000);
    assert!(cache.put("https://example.com/", cached));
    assert!(cache.get_at("https://example.com/", 500).is_some());
    assert!(cache.get_at("https://example.com/", 1_000).is_none());
}

// ---------------------------------------------------------------------------
// E. 过期清理
// ---------------------------------------------------------------------------

#[test]
fn purge_expired_会清掉过期的_cookie_并保留没过期的() {
    let mut store = CookieStore::new();
    let mut old = cookie("a=1", "https://example.com/");
    old.expires_ms = Some(1_000);
    let mut fresh = cookie("b=2", "https://example.com/");
    fresh.expires_ms = Some(100_000);
    let mut forever = cookie("c=3", "https://example.com/");
    forever.expires_ms = None;
    store.insert(old, None);
    store.insert(fresh, None);
    store.insert(forever, None);
    store.purge_expired(5_000);
    assert_eq!(store.len(), 2);
    let names: Vec<String> = store.snapshot().into_iter().map(|c| c.name).collect();
    assert!(names.contains(&"b".to_string()));
    assert!(names.contains(&"c".to_string()));
    assert!(!names.contains(&"a".to_string()));
}

#[test]
fn hsts_会按过期时间判断与清理() {
    let mut store = HstsStore::new();
    store.add("a.com", Some(1_000));
    store.add("b.com", None);
    assert!(store.contains_at("a.com", 500));
    assert!(!store.contains_at("a.com", 2_000));
    // `contains` 不看过期时间。
    assert!(store.contains("a.com"));
    store.purge_expired(2_000);
    assert_eq!(store.hosts(), vec!["b.com"]);
}

#[test]
fn hsts_的主机名大小写不敏感() {
    let mut store = HstsStore::new();
    store.add("Example.COM", Some(10_000));
    assert!(store.contains("example.com"));
    assert!(store.contains_at("EXAMPLE.com", 0));
    // 重复添加会覆盖。
    store.add("example.com", Some(20_000));
    assert_eq!(store.len(), 1);
}

// ---------------------------------------------------------------------------
// F. 删除
// ---------------------------------------------------------------------------

#[test]
fn 按_url_与名字删除_cookie() {
    let mut store = CookieStore::new();
    store.insert(cookie("a=1", "https://example.com/"), None);
    assert!(store.remove(&url("https://example.com/"), "a"));
    assert!(store.is_empty());
    assert!(!store.remove(&url("https://example.com/"), "a"));
}

#[test]
fn 从缓存里删除一个_url() {
    let mut cache = CacheStore::new(1024);
    assert!(cache.put("https://example.com/", response(b"x")));
    assert!(cache.remove("https://example.com/"));
    assert!(cache.is_empty());
    assert_eq!(cache.total_bytes(), 0);
    assert!(!cache.remove("https://example.com/"));
}
