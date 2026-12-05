#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! Cookie 罐、HTTP 缓存与 HSTS 表。
//!
//! # 隔离
//!
//! 每个存储都是独立的一份数据，两个存储之间**互不可见**。
//! 上层（网络上下文）持有自己的存储实例，实例之间不共享任何 `Arc` 或全局状态，
//! 因此「A 上下文的 Cookie 不会出现在 B 上下文里」是结构上保证的，不是靠约定。
//!
//! # 键是什么
//!
//! Cookie 在罐子里的键是 `(域名, 路径, 名字, 分区)`（架构 §2.7）。
//! 分区是**严格隔离**的：读的时候只返回分区完全相同的 Cookie，
//! 没有分区（`None`）与有分区（`Some(..)`）互不相见。
//!
//! **键里不含 `secure`**：按 RFC 6265 §5.3 第 2 步，Cookie 的替换键是
//! `(name, domain, path)`。所以 `sid=1` 与 `sid=2; Secure` 是**同一条**
//! Cookie，后来的覆盖先来的，不会多出一条同名 Cookie。
//!
//! `secure` 描述的是「这条 Cookie 允许怎么用」，不是「这是谁」，
//! 因此它**只在读取时生效**：只有走加密通道时才会带上这条 Cookie
//! （见 `zl_net::cookie::matching`），它不参与身份。

use zl_net::cookie::{matching, Cookie};
use zl_net::headers::Headers;
use zl_net::url::Url;

/// Cookie 罐。
#[derive(Debug, Clone, Default)]
pub struct CookieStore {
    /// 所有 Cookie，按插入顺序排列。
    entries: Vec<StoredCookie>,
}

/// 罐子里的一条记录。
#[derive(Debug, Clone)]
struct StoredCookie {
    /// Cookie 本体。
    cookie: Cookie,
    /// 分区键；`None` 是默认分区。
    partition: Option<String>,
}

impl CookieStore {
    /// 新建一个空的 Cookie 罐。
    pub fn new() -> CookieStore {
        CookieStore { entries: Vec::new() }
    }

    /// 存入一个 Cookie。
    ///
    /// 键是 `(域名, 路径, 名字, 分区)`；键相同的会被新来的**覆盖**
    /// （RFC 6265 §5.3 第 2 步）。
    pub fn insert(&mut self, cookie: Cookie, partition: Option<String>) {
        let key = CookieKey::of(&cookie, partition.as_deref());
        self.entries.retain(|entry| CookieKey::of(&entry.cookie, entry.partition.as_deref()) != key);
        self.entries.push(StoredCookie { cookie, partition });
    }

    /// 取出与这个 URL 匹配、且分区相同的 Cookie。
    ///
    /// 匹配口径（域名 / 路径 / secure）与 `zl_net::cookie::matching` 一致：
    /// `secure` 在这里才生效——明文通道上不会带出 `secure` 的 Cookie。
    pub fn matching(&self, url: &Url, partition: Option<&str>) -> Vec<Cookie> {
        self.entries
            .iter()
            .filter(|entry| entry.partition.as_deref() == partition)
            .filter(|entry| matching(&entry.cookie, url))
            .map(|entry| entry.cookie.clone())
            .collect()
    }

    /// 按 URL 与名字删掉一个 Cookie，返回是否真的删掉了。
    ///
    /// 删除时不看分区：同名同路径的 Cookie 在各分区里都会被删掉。
    pub fn remove(&mut self, url: &Url, name: &str) -> bool {
        let mut removed = false;
        self.entries.retain(|entry| {
            let hit = entry.cookie.name == name && matching(&entry.cookie, url);
            if hit {
                removed = true;
            }
            !hit
        });
        removed
    }

    /// 清掉已经过期的 Cookie。
    pub fn purge_expired(&mut self, now_ms: u64) {
        self.entries.retain(|entry| !entry.cookie.is_expired_at(now_ms));
    }

    /// 导出所有 Cookie（不区分分区）。
    pub fn snapshot(&self) -> Vec<Cookie> {
        self.entries.iter().map(|entry| entry.cookie.clone()).collect()
    }

    /// 导出全部 Cookie，**连同分区键**。
    ///
    /// 克隆上下文时要用这个：分区键是 Cookie 身份的一部分，
    /// 丢掉它会让克隆出来的 Cookie 掉进默认分区。
    pub fn snapshot_with_partitions(&self) -> Vec<(Cookie, Option<String>)> {
        self.entries
            .iter()
            .map(|entry| (entry.cookie.clone(), entry.partition.clone()))
            .collect()
    }

    /// 导出某个分区里的 Cookie。
    pub fn snapshot_partition(&self, partition: Option<&str>) -> Vec<Cookie> {
        self.entries
            .iter()
            .filter(|entry| entry.partition.as_deref() == partition)
            .map(|entry| entry.cookie.clone())
            .collect()
    }

    /// 出现过哪些分区。
    pub fn partitions(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for entry in &self.entries {
            if let Some(partition) = &entry.partition {
                if !out.contains(partition) {
                    out.push(partition.clone());
                }
            }
        }
        out
    }

    /// Cookie 数量。
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// 一个 Cookie 都没有。
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// 清空整个罐子（销毁上下文时用）。
    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

/// Cookie 在罐子里的键。
///
/// 键是 `(域名, 路径, 名字, 分区)`——**不含 `secure`**：
/// RFC 6265 §5.3 第 2 步的替换键是 `(name, domain, path)`，
/// `secure` 只在读取时生效，不参与身份。
#[derive(Debug, Clone, PartialEq, Eq)]
struct CookieKey {
    /// 域名。
    domain: String,
    /// 路径。
    path: String,
    /// 名字。
    name: String,
    /// 分区键。
    partition: Option<String>,
}

impl CookieKey {
    fn of(cookie: &Cookie, partition: Option<&str>) -> CookieKey {
        CookieKey {
            domain: cookie.domain.to_ascii_lowercase(),
            path: cookie.path.clone(),
            name: cookie.name.clone(),
            partition: partition.map(|text| text.to_string()),
        }
    }
}

/// 一条缓存记录。
#[derive(Debug, Clone)]
pub struct CachedResponse {
    /// 状态码。
    pub status: u16,
    /// 原因短语。
    pub reason: String,
    /// 响应头。
    pub headers: Headers,
    /// 响应体。
    pub body: Vec<u8>,
    /// 存入时刻（epoch 毫秒）。
    pub stored_ms: u64,
    /// 过期时刻（epoch 毫秒）；`None` 表示没有过期时间。
    pub expires_ms: Option<u64>,
    /// 有 `Cache-Control: no-cache`：每次用之前都要回源校验。
    pub must_revalidate: bool,
}

impl CachedResponse {
    /// 新建一条缓存记录（`Cache-Control` 由 `put` 解析）。
    pub fn new(status: u16, headers: Headers, body: Vec<u8>, stored_ms: u64) -> CachedResponse {
        CachedResponse {
            status,
            reason: String::new(),
            headers,
            body,
            stored_ms,
            expires_ms: None,
            must_revalidate: false,
        }
    }

    /// 这条记录占多少字节（按响应体长度算）。
    pub fn size(&self) -> usize {
        self.body.len()
    }
}

/// HTTP 缓存。
///
/// 有总字节上限；超出上限时按**最旧**的先淘汰。
#[derive(Debug, Clone)]
pub struct CacheStore {
    /// 缓存条目，按写入顺序排列（最旧的在最前面）。
    entries: Vec<CacheEntry>,
    /// 总字节上限。
    max_bytes: usize,
    /// 当前占用的字节数。
    total_bytes: usize,
}

/// 缓存里的一条记录。
#[derive(Debug, Clone)]
struct CacheEntry {
    /// 键（URL）。
    url: String,
    /// 记录。
    response: CachedResponse,
}

impl CacheStore {
    /// 新建一个缓存，总字节上限是 `max_bytes`。
    pub fn new(max_bytes: usize) -> CacheStore {
        CacheStore { entries: Vec::new(), max_bytes, total_bytes: 0 }
    }

    /// 总字节上限。
    pub fn max_bytes(&self) -> usize {
        self.max_bytes
    }

    /// 取一条缓存。
    ///
    /// `Cache-Control: no-cache` 的条目在这里**取不到**（v1 没有条件请求，
    /// 只能每次回源）。
    pub fn get(&self, url: &str) -> Option<&CachedResponse> {
        let entry = self.entries.iter().find(|entry| entry.url == url)?;
        if entry.response.must_revalidate {
            return None;
        }
        Some(&entry.response)
    }

    /// 取一条缓存，并检查过期时间。
    pub fn get_at(&self, url: &str, now_ms: u64) -> Option<&CachedResponse> {
        let entry = self.entries.iter().find(|entry| entry.url == url)?;
        if entry.response.must_revalidate {
            return None;
        }
        if let Some(expires) = entry.response.expires_ms {
            if expires <= now_ms {
                return None;
            }
        }
        Some(&entry.response)
    }

    /// 存一条缓存，返回有没有真的存进去。
    ///
    /// - `Cache-Control: no-store`：**不存**，返回 `false`。
    /// - `Cache-Control: no-cache`：存下来但标记为「每次回源」，`get` 取不到。
    /// - 单条就超过总上限：不存，返回 `false`。
    pub fn put(&mut self, url: &str, response: CachedResponse) -> bool {
        if has_cache_directive(&response.headers, "no-store") {
            return false;
        }
        let size = response.size();
        if size > self.max_bytes {
            return false;
        }
        let must_revalidate = has_cache_directive(&response.headers, "no-cache");
        let mut response = response;
        response.must_revalidate = must_revalidate;

        // 同一个 URL 重新存一次：先删掉旧的。
        self.remove(url);
        self.total_bytes += size;
        self.entries.push(CacheEntry { url: url.to_string(), response });
        // 超限就按最旧的先淘汰。
        while self.total_bytes > self.max_bytes {
            if self.entries.is_empty() {
                break;
            }
            let oldest = self.entries.remove(0);
            self.total_bytes = self.total_bytes.saturating_sub(oldest.response.size());
        }
        true
    }

    /// 导出全部缓存条目（键 + 记录）。
    ///
    /// 克隆上下文时要把缓存一并复制过去；顺序是写入顺序（最旧的在前）。
    pub fn snapshot(&self) -> Vec<(String, CachedResponse)> {
        self.entries
            .iter()
            .map(|entry| (entry.url.clone(), entry.response.clone()))
            .collect()
    }

    /// 删掉某个 URL 的缓存，返回是否真的删掉了。
    pub fn remove(&mut self, url: &str) -> bool {
        let before = self.entries.len();
        self.entries.retain(|entry| entry.url != url);
        self.total_bytes = self.entries.iter().map(|entry| entry.response.size()).sum();
        before != self.entries.len()
    }

    /// 当前占用的字节数。
    pub fn total_bytes(&self) -> usize {
        self.total_bytes
    }

    /// 缓存条数。
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// 一条缓存都没有。
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// 清空缓存。
    pub fn clear(&mut self) {
        self.entries.clear();
        self.total_bytes = 0;
    }
}

/// `Cache-Control` 里有没有某个指令。
fn has_cache_directive(headers: &Headers, directive: &str) -> bool {
    headers.get_all("Cache-Control").iter().any(|value| {
        value.split(',').any(|item| {
            let item = item.trim();
            // `no-cache="field"` 这种带参数的形式也算命中。
            item == directive || item.starts_with(&format!("{directive}="))
        })
    })
}

/// HSTS 主机表。
#[derive(Debug, Clone, Default)]
pub struct HstsStore {
    /// 记录。
    hosts: Vec<HstsEntry>,
}

/// 一条 HSTS 记录。
#[derive(Debug, Clone)]
struct HstsEntry {
    /// 主机名（小写）。
    host: String,
    /// 过期时刻（epoch 毫秒）；`None` 表示不过期。
    expires_ms: Option<u64>,
}

impl HstsStore {
    /// 新建一个空的 HSTS 表。
    pub fn new() -> HstsStore {
        HstsStore { hosts: Vec::new() }
    }

    /// 记录一个主机。
    pub fn add(&mut self, host: &str, expires_ms: Option<u64>) {
        let host = host.trim().to_ascii_lowercase();
        if host.is_empty() {
            return;
        }
        self.hosts.retain(|entry| entry.host != host);
        self.hosts.push(HstsEntry { host, expires_ms });
    }

    /// 这个主机在 HSTS 表里吗（不考虑过期时间）。
    pub fn contains(&self, host: &str) -> bool {
        let host = host.trim().to_ascii_lowercase();
        self.hosts.iter().any(|entry| entry.host == host)
    }

    /// 这个主机在 HSTS 表里吗（考虑过期时间）。
    pub fn contains_at(&self, host: &str, now_ms: u64) -> bool {
        let host = host.trim().to_ascii_lowercase();
        self.hosts.iter().any(|entry| {
            entry.host == host && entry.expires_ms.map(|expires| expires > now_ms).unwrap_or(true)
        })
    }

    /// 删掉一个主机，返回是否真的删掉了。
    pub fn remove(&mut self, host: &str) -> bool {
        let host = host.trim().to_ascii_lowercase();
        let before = self.hosts.len();
        self.hosts.retain(|entry| entry.host != host);
        before != self.hosts.len()
    }

    /// 清掉过期的记录。
    pub fn purge_expired(&mut self, now_ms: u64) {
        self.hosts
            .retain(|entry| entry.expires_ms.map(|expires| expires > now_ms).unwrap_or(true));
    }

    /// 表里的主机名。
    pub fn hosts(&self) -> Vec<&str> {
        self.hosts.iter().map(|entry| entry.host.as_str()).collect()
    }

    /// 导出全部记录（主机名 + 过期时刻），顺序与写入顺序一致。
    ///
    /// 导出上下文（H06-b）要用它：只导主机名会把过期时间丢掉，
    /// 导入后 `contains_at` 的口径就对不上了。
    pub fn snapshot(&self) -> Vec<(String, Option<u64>)> {
        self.hosts.iter().map(|entry| (entry.host.clone(), entry.expires_ms)).collect()
    }

    /// 记录条数。
    pub fn len(&self) -> usize {
        self.hosts.len()
    }

    /// 一条记录都没有。
    pub fn is_empty(&self) -> bool {
        self.hosts.is_empty()
    }

    /// 清空整张表。
    pub fn clear(&mut self) {
        self.hosts.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zl_net::cookie::parse_set_cookie;
    use zl_net::url::parse;

    fn url(text: &str) -> Url {
        parse(text).expect("URL 应当能解析")
    }

    fn cookie(header: &str, request: &str) -> Cookie {
        parse_set_cookie(header, &url(request)).expect("Cookie 应当能解析")
    }

    #[test]
    fn stores_are_isolated_from_each_other() {
        let mut first = CookieStore::new();
        let second = CookieStore::new();
        first.insert(cookie("a=1", "https://example.com/"), None);
        assert_eq!(first.len(), 1);
        assert_eq!(second.len(), 0, "另一个罐子必须看不到数据");
        assert!(second.matching(&url("https://example.com/"), None).is_empty());
    }

    #[test]
    fn cache_stores_are_isolated_from_each_other() {
        let mut first = CacheStore::new(1024);
        let second = CacheStore::new(1024);
        let response = CachedResponse::new(200, Headers::new(), b"body".to_vec(), 0);
        assert!(first.put("https://example.com/", response));
        assert!(second.get("https://example.com/").is_none(), "另一个缓存必须看不到数据");
        assert_eq!(first.total_bytes(), 4);
        assert_eq!(second.total_bytes(), 0);
    }

    #[test]
    fn matching_filters_by_domain_and_path() {
        let mut store = CookieStore::new();
        store.insert(cookie("a=1; Domain=example.com; Path=/app", "https://www.example.com/app"), None);
        assert_eq!(store.matching(&url("https://www.example.com/app/x"), None).len(), 1);
        assert_eq!(store.matching(&url("https://www.example.com/other"), None).len(), 0);
        assert_eq!(store.matching(&url("https://www.other.com/app"), None).len(), 0);
    }

    #[test]
    fn partitions_are_strictly_isolated() {
        let mut store = CookieStore::new();
        store.insert(cookie("a=1", "https://example.com/"), None);
        store.insert(cookie("b=2", "https://example.com/"), Some("分区一".to_string()));
        assert_eq!(store.matching(&url("https://example.com/"), None).len(), 1);
        assert_eq!(store.matching(&url("https://example.com/"), Some("分区一")).len(), 1);
        assert_eq!(store.matching(&url("https://example.com/"), Some("分区二")).len(), 0);
        assert_eq!(store.partitions(), vec!["分区一".to_string()]);
    }

    #[test]
    fn inserting_same_key_overwrites() {
        let mut store = CookieStore::new();
        store.insert(cookie("a=1", "https://example.com/"), None);
        store.insert(cookie("a=2", "https://example.com/"), None);
        assert_eq!(store.len(), 1);
        let matched = store.matching(&url("https://example.com/"), None);
        assert_eq!(matched[0].value, "2");
    }

    #[test]
    fn 同名_cookie_不因_secure_不同而多出一条() {
        // RFC 6265 §5.3 第 2 步：替换键是 (name, domain, path)，不含 secure。
        let mut store = CookieStore::new();
        store.insert(cookie("sid=1", "https://example.com/"), None);
        store.insert(cookie("sid=2; Secure", "https://example.com/"), None);
        assert_eq!(store.len(), 1, "同名同域同路径的 Cookie 应当只有一条");
        let matched = store.matching(&url("https://example.com/"), None);
        assert_eq!(matched.len(), 1);
        assert_eq!(matched[0].value, "2", "后来的那条覆盖先来的那条");
    }

    #[test]
    fn purge_expired_removes_old_cookies() {
        let mut store = CookieStore::new();
        let mut old = cookie("a=1", "https://example.com/");
        old.expires_ms = Some(1_000);
        let mut fresh = cookie("b=2", "https://example.com/");
        fresh.expires_ms = Some(100_000);
        store.insert(old, None);
        store.insert(fresh, None);
        store.purge_expired(5_000);
        assert_eq!(store.len(), 1);
        assert_eq!(store.snapshot()[0].name, "b");
    }

    #[test]
    fn removing_a_cookie_by_url_and_name() {
        let mut store = CookieStore::new();
        store.insert(cookie("a=1", "https://example.com/"), None);
        assert!(store.remove(&url("https://example.com/"), "a"));
        assert!(store.is_empty());
        assert!(!store.remove(&url("https://example.com/"), "a"));
    }

    #[test]
    fn cache_evicts_oldest_when_over_limit() {
        let mut cache = CacheStore::new(10);
        let make = |text: &str| CachedResponse::new(200, Headers::new(), text.as_bytes().to_vec(), 0);
        assert!(cache.put("https://example.com/a", make("12345")));
        assert!(cache.put("https://example.com/b", make("12345")));
        assert_eq!(cache.total_bytes(), 10);
        // 再放一条就要淘汰最旧的。
        assert!(cache.put("https://example.com/c", make("12345")));
        assert_eq!(cache.total_bytes(), 10);
        assert!(cache.get("https://example.com/a").is_none(), "最旧的应当被淘汰");
        assert!(cache.get("https://example.com/b").is_some());
        assert!(cache.get("https://example.com/c").is_some());
    }

    #[test]
    fn cache_refuses_entry_bigger_than_limit() {
        let mut cache = CacheStore::new(4);
        let response = CachedResponse::new(200, Headers::new(), b"123456".to_vec(), 0);
        assert!(!cache.put("https://example.com/", response));
        assert!(cache.is_empty());
    }

    #[test]
    fn cache_honours_no_store() {
        let mut cache = CacheStore::new(1024);
        let mut headers = Headers::new();
        headers.append("Cache-Control", "no-store");
        let response = CachedResponse::new(200, headers, b"x".to_vec(), 0);
        assert!(!cache.put("https://example.com/", response));
        assert!(cache.is_empty());
    }

    #[test]
    fn cache_honours_no_cache() {
        let mut cache = CacheStore::new(1024);
        let mut headers = Headers::new();
        headers.append("Cache-Control", "no-cache");
        let response = CachedResponse::new(200, headers, b"x".to_vec(), 0);
        assert!(cache.put("https://example.com/", response));
        // 每次都要回源，所以取不到。
        assert!(cache.get("https://example.com/").is_none());
        assert!(cache.get_at("https://example.com/", 0).is_none());
    }

    #[test]
    fn cache_entry_expires() {
        let mut cache = CacheStore::new(1024);
        let mut response = CachedResponse::new(200, Headers::new(), b"x".to_vec(), 0);
        response.expires_ms = Some(1_000);
        assert!(cache.put("https://example.com/", response));
        assert!(cache.get_at("https://example.com/", 500).is_some());
        assert!(cache.get_at("https://example.com/", 1_000).is_none());
    }

    #[test]
    fn hsts_records_hosts() {
        let mut store = HstsStore::new();
        store.add("Example.com", Some(10_000));
        assert!(store.contains("example.com"));
        assert!(store.contains_at("example.com", 5_000));
        assert!(!store.contains_at("example.com", 20_000));
        assert!(store.remove("example.com"));
        assert!(!store.contains("example.com"));
    }

    #[test]
    fn hsts_purges_expired() {
        let mut store = HstsStore::new();
        store.add("a.com", Some(1_000));
        store.add("b.com", None);
        store.purge_expired(2_000);
        assert_eq!(store.hosts(), vec!["b.com"]);
    }
}
