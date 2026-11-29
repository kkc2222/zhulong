#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! 网络上下文：文档发起请求的**唯一入口**。
//!
//! # 编排顺序
//!
//! [`NetworkContext::request`] 的顺序是固定的：
//!
//! **jar（Cookie）→ cache（HTTP 缓存）→ http（真实请求）→ 回写 jar / hsts / 流量计数**。
//!
//! - Cookie 只从本上下文的罐子里取（[`CookieStore::matching`] 是唯一的读取口），
//!   因此两个上下文之间**结构上**互不可见（N-A1）；
//! - 缓存命中时**也要走观察者**，否则流量统计与日志会漏掉这部分；
//! - 响应里的 `Set-Cookie` 会写回罐子，`Strict-Transport-Security` 会写回 HSTS 表。
//!
//! # 重定向
//!
//! 重定向的编排在这里（[`zl_net::http::send`] 本身仍然只发一次请求）：
//! 默认最多跟 5 跳，跳到**别的域名**时不带 Cookie（跨域剥 Cookie），
//! 超过跳数上限返回 [`NetError::Protocol`]。
//!
//! # 隔离与共享
//!
//! 两个上下文没有任何共享存储（N-A1）；同一个上下文被多个任务绑定时共享
//! 罐子（N-A2）——上层用 `Arc<Mutex<NetworkContext>>` 包住它，锁粒度是一次请求。

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use zl_net::cookie::{build_cookie_header, parse_set_cookie_at, Cookie};
use zl_net::headers::Headers;
use zl_net::http::{HttpClient, NetError, Request, Response};
use zl_net::url::Url;
use zl_principal::PrincipalId;

use crate::log::{NetEvent, NetEventLog};
use crate::store::{CacheStore, CachedResponse, CookieStore, HstsStore};

/// 重定向的最大跳数。
pub const MAX_REDIRECTS: usize = 5;

/// 缓存的默认总字节上限。
pub const DEFAULT_CACHE_BYTES: usize = 8 * 1024 * 1024;

/// 网络上下文的标识。
///
/// 由注册表单调分配；持久化文件头要记录它，重启后**不重用**。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NetworkContextId(pub u64);

/// 分区策略。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartitionPolicy {
    /// 不分区：整个上下文共用一个 Cookie 空间。
    None,
    /// 按顶级站点分区：`a.example.com` 与 `b.example.com` 的 Cookie 互不可见。
    ByTopLevelSite,
}

/// 上下文策略。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextPolicy {
    /// 分区策略。
    pub partition: PartitionPolicy,
    /// 允许被别的主体绑定（仍然要走审批流程）。
    pub bindable_by_others: bool,
    /// 保留期；`None` 表示一直保留。
    pub retention: Option<Duration>,
}

impl Default for ContextPolicy {
    fn default() -> ContextPolicy {
        ContextPolicy { partition: PartitionPolicy::None, bindable_by_others: false, retention: None }
    }
}

/// 客户端身份：这个上下文发请求时自称是谁。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientIdentity {
    /// `User-Agent`。
    pub user_agent: String,
    /// `Accept-Language`。
    pub accept_language: String,
}

impl Default for ClientIdentity {
    fn default() -> ClientIdentity {
        ClientIdentity {
            user_agent: "Zhulong/0.1".to_string(),
            accept_language: "zh-CN,zh;q=0.9".to_string(),
        }
    }
}

/// 代理配置。
///
/// **v1 只存数据，不生效**：真正的代理接入留给后续批次。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProxyConfig {
    /// 代理协议（`http` / `https` / `socks5`）。
    pub scheme: String,
    /// 代理主机。
    pub host: String,
    /// 代理端口。
    pub port: u16,
    /// 不走代理的域名列表。
    pub bypass: Vec<String>,
}

/// 流量统计。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TrafficStats {
    /// 发出的请求数。
    pub requests: u64,
    /// 收到的响应数。
    pub responses: u64,
    /// 发出的字节数（估算值）。
    pub bytes_sent: u64,
    /// 收到的字节数。
    pub bytes_received: u64,
    /// 缓存命中的次数。
    pub cache_hits: u64,
}

/// 请求观察者：内核用它把流量记到任务，并在超限时中止。
pub trait RequestObserver {
    /// 请求头已经发出。
    fn on_request_headers(&mut self, bytes: usize);

    /// 收到一段响应体；返回错误会中止这次请求。
    fn on_body_chunk(&mut self, bytes: usize) -> Result<(), NetError>;
}

/// 什么都不做的观察者（测试与命令行用）。
#[derive(Debug, Default, Clone, Copy)]
pub struct NullObserver;

impl RequestObserver for NullObserver {
    fn on_request_headers(&mut self, _bytes: usize) {}

    fn on_body_chunk(&mut self, _bytes: usize) -> Result<(), NetError> {
        Ok(())
    }
}

/// 时钟：可注入，便于测试。
///
/// # 全仓只有这一个
///
/// 架构 §9.3 规定全局只有一个 `Clock`：**内核层**（`zl-kernel`）与
/// **存储层**（本 crate）用的是同一个 trait、同一份实现，中间没有适配层。
/// `zl_kernel::Clock` 只是本 trait 的原样转出。
///
/// 必须 `Send + Sync`：上下文会被 `Arc<Mutex<_>>` 包住，在多个任务之间共享
/// （N-A2）；内核层则用 `Arc<dyn Clock>` 持有**同一个**时钟对象。
pub trait Clock: std::fmt::Debug + Send + Sync {
    /// 现在的时刻（epoch 毫秒，**墙钟**）。
    ///
    /// 墙钟会被 NTP 校正**跳变**，所以它只适合回答「现在是几点」，
    /// **不适合**拿来算「过了多久」。
    fn now_ms(&self) -> u64;

    /// 从**进程起点**算起的单调纳秒数。
    ///
    /// 单调时钟不受校时影响、只增不减，所以「过了多久」（时间预算、
    /// 时间线事件的 `t_mono_ns`）一律用它。
    fn monotonic_ns(&self) -> u64;
}

/// 真实时钟。
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemClock;

impl SystemClock {
    /// 进程起点（进程内第一次用到时确定，之后一直不变）。
    ///
    /// 用 `OnceLock` 存，所以 `SystemClock` 仍然是**单元结构体**，
    /// 仍然可以 `Copy`。
    fn baseline() -> &'static Instant {
        static BASELINE: OnceLock<Instant> = OnceLock::new();
        BASELINE.get_or_init(Instant::now)
    }
}

impl Clock for SystemClock {
    fn now_ms(&self) -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|since| since.as_millis() as u64)
            .unwrap_or(0)
    }

    fn monotonic_ns(&self) -> u64 {
        Self::baseline().elapsed().as_nanos() as u64
    }
}

/// 固定时钟：测试用，可以手动推进。
#[derive(Debug, Clone, Copy)]
pub struct FixedClock {
    /// 当前时刻（epoch 毫秒）。
    now_ms: u64,
    /// 当前的单调时刻（纳秒）。
    monotonic_ns: u64,
}

impl FixedClock {
    /// 新建一个固定在 `now_ms` 的时钟。
    ///
    /// 单调时刻跟着 `now_ms` 一起定（毫秒换算成纳秒），这样测试里
    /// 「推进 1 毫秒」在两个时钟上是同一件事，断言也简单。
    pub fn new(now_ms: u64) -> FixedClock {
        FixedClock { now_ms, monotonic_ns: now_ms.saturating_mul(1_000_000) }
    }

    /// 推进 `millis` 毫秒（两个时钟一起推进）。
    pub fn advance(&mut self, millis: u64) {
        self.now_ms = self.now_ms.saturating_add(millis);
        self.monotonic_ns = self.monotonic_ns.saturating_add(millis.saturating_mul(1_000_000));
    }

    /// 把时刻设成 `now_ms`（单调时刻一起设）。
    pub fn set(&mut self, now_ms: u64) {
        self.now_ms = now_ms;
        self.monotonic_ns = now_ms.saturating_mul(1_000_000);
    }
}

impl Clock for FixedClock {
    fn now_ms(&self) -> u64 {
        self.now_ms
    }

    fn monotonic_ns(&self) -> u64 {
        self.monotonic_ns
    }
}

/// 一个网络上下文。
///
/// 上下文是「一个主体在一个站点上的浏览身份」：它有自己的 Cookie 罐、
/// 自己的缓存、自己的 HSTS 表。两个上下文之间没有任何共享存储。
#[derive(Debug)]
pub struct NetworkContext {
    /// 标识。
    pub id: NetworkContextId,
    /// 名字（主体内唯一）。
    pub name: String,
    /// 归属主体。
    pub owner: PrincipalId,
    /// 策略。
    pub policy: ContextPolicy,
    /// 销毁代数：销毁时递增，迟到的请求据此失败。
    pub epoch: u64,
    /// Cookie 罐。
    jar: CookieStore,
    /// HTTP 缓存。
    cache: CacheStore,
    /// HSTS 表。
    hsts: HstsStore,
    /// 客户端身份。
    identity: ClientIdentity,
    /// 代理配置（v1 不生效）。
    proxy: Option<ProxyConfig>,
    /// 事件日志。
    log: NetEventLog,
    /// 流量统计。
    traffic: TrafficStats,
    /// 时钟。
    clock: Arc<dyn Clock>,
    /// HTTP 客户端。
    client: HttpClient,
    /// 原始 URL → 最终 URL（跟随过重定向时才有）。
    final_urls: HashMap<String, String>,
    /// 是不是已经销毁。
    destroyed: bool,
}

impl NetworkContext {
    /// 新建一个上下文。
    pub fn new(
        id: NetworkContextId,
        name: impl Into<String>,
        owner: PrincipalId,
        policy: ContextPolicy,
    ) -> NetworkContext {
        NetworkContext {
            id,
            name: name.into(),
            owner,
            policy,
            epoch: 0,
            jar: CookieStore::new(),
            cache: CacheStore::new(DEFAULT_CACHE_BYTES),
            hsts: HstsStore::new(),
            identity: ClientIdentity::default(),
            proxy: None,
            log: NetEventLog::default(),
            traffic: TrafficStats::default(),
            clock: Arc::new(SystemClock),
            // 生产请求走的就是这个 client：显式装上平台默认的 TLS 后端
            // （Windows 为 SChannel，按系统信任链校验服务器证书），否则 https
            // 一律报 Unsupported。这里显式注入，不改变 HttpClient::new()
            // 默认「无后端」的语义；非 Windows 上后端是恒返回 Unsupported 的桩。
            client: HttpClient::new().set_tls_provider(zl_net::tls::provider()),
            final_urls: HashMap::new(),
            destroyed: false,
        }
    }

    /// 现在的时刻（epoch 毫秒），取自注入的时钟。
    pub fn now_ms(&self) -> u64 {
        self.clock.now_ms()
    }

    /// 从进程起点算起的单调纳秒数，取自注入的时钟。
    pub fn monotonic_ns(&self) -> u64 {
        self.clock.monotonic_ns()
    }

    /// 换掉时钟（测试用）。
    ///
    /// 传的是 `Arc`，所以内核层可以把**同一个时钟对象**共享给上下文，
    /// 不需要再做一层适配。
    pub fn set_clock(&mut self, clock: Arc<dyn Clock>) {
        self.clock = clock;
    }

    /// 换掉 HTTP 客户端（测试用）。
    pub fn set_client(&mut self, client: HttpClient) {
        self.client = client;
    }

    /// 客户端身份。
    pub fn identity(&self) -> &ClientIdentity {
        &self.identity
    }

    /// 设置客户端身份。
    pub fn set_identity(&mut self, identity: ClientIdentity) {
        self.identity = identity;
    }

    /// 代理配置（v1 不生效，只是数据）。
    pub fn proxy(&self) -> Option<&ProxyConfig> {
        self.proxy.as_ref()
    }

    /// 设置代理配置。
    pub fn set_proxy(&mut self, proxy: Option<ProxyConfig>) {
        self.proxy = proxy;
    }

    /// 流量统计。
    pub fn traffic(&self) -> TrafficStats {
        self.traffic
    }

    /// 事件日志。
    pub fn log(&self) -> Vec<NetEvent> {
        self.log.events()
    }

    /// 导出事件日志（JSON 文本）。
    pub fn export_log(&self) -> String {
        self.log.export()
    }

    /// 是不是已经销毁。
    pub fn is_destroyed(&self) -> bool {
        self.destroyed
    }

    /// 导出 Cookie 罐（给「导出上下文」用）。
    pub fn snapshot_cookies(&self) -> Vec<Cookie> {
        self.jar.snapshot()
    }

    /// 导出 Cookie 罐，**连同分区键**。
    ///
    /// 克隆上下文时要用这个：分区键是 Cookie 身份的一部分，
    /// 丢掉它会让克隆出来的 Cookie 掉进默认分区。
    pub fn snapshot_cookies_with_partitions(&self) -> Vec<(Cookie, Option<String>)> {
        self.jar.snapshot_with_partitions()
    }

    /// 把一个 Cookie 放回罐子（默认分区）。
    pub fn restore_cookie(&mut self, cookie: Cookie) {
        self.jar.insert(cookie, None);
    }

    /// 把一份带分区键的 Cookie 快照放回罐子。
    pub fn restore_cookies(&mut self, cookies: Vec<(Cookie, Option<String>)>) {
        for (cookie, partition) in cookies {
            self.jar.insert(cookie, partition);
        }
    }

    /// 导出缓存（键 + 记录）。
    pub fn snapshot_cache(&self) -> Vec<(String, CachedResponse)> {
        self.cache.snapshot()
    }

    /// 把一份缓存快照放回缓存。
    pub fn restore_cache(&mut self, entries: Vec<(String, CachedResponse)>) {
        for (key, response) in entries {
            self.cache.put(&key, response);
        }
    }

    /// 缓存占用的字节数。
    pub fn cache_bytes(&self) -> usize {
        self.cache.total_bytes()
    }

    /// HSTS 表里的主机。
    pub fn hsts_hosts(&self) -> Vec<String> {
        self.hsts.hosts().into_iter().map(|host| host.to_string()).collect()
    }

    /// 这个 URL 的分区键。
    ///
    /// [`PartitionPolicy::None`] 时恒为 `None`（不分区）；
    /// [`PartitionPolicy::ByTopLevelSite`] 时是顶级站点名。
    pub fn partition_key(&self, url: &Url) -> Option<String> {
        match self.policy.partition {
            PartitionPolicy::None => None,
            PartitionPolicy::ByTopLevelSite => Some(top_level_site(&url.host)),
        }
    }

    /// 清空存储：Cookie 罐、缓存、HSTS 表都清掉（N-A5）。
    ///
    /// 上下文本身还在，还能继续用；只是**换了一个身份**重新开始。
    pub fn clear(&mut self) {
        self.jar.clear();
        self.cache.clear();
        self.hsts.clear();
        self.final_urls.clear();
        self.log.push(NetEvent::Cleared);
    }

    /// 销毁上下文：清空存储、代数递增、之后迟到的请求都会失败。
    pub fn destroy(&mut self) {
        self.jar.clear();
        self.cache.clear();
        self.hsts.clear();
        self.final_urls.clear();
        self.epoch = self.epoch.wrapping_add(1);
        self.destroyed = true;
        self.log.push(NetEvent::Destroyed);
    }

    /// 文档发起请求的唯一入口。
    ///
    /// 顺序：**jar → cache → http → 回写 jar / hsts / 流量计数**。
    /// 缓存命中时也会调用观察者，流量统计不会漏。
    pub fn request(
        &mut self,
        req: &Request,
        observer: &mut dyn RequestObserver,
    ) -> Result<Response, NetError> {
        if self.destroyed {
            return Err(NetError::Gone {
                message: format!(
                    "网络上下文「{}」（id {}）已经销毁（epoch {}），迟到的请求不再执行",
                    self.name,
                    self.id.0,
                    self.epoch
                ),
            });
        }
        let now_ms = self.clock.now_ms();
        let first_host = req.url.host.clone();
        let original_url = req.url.to_string();
        let mut current = req.url.clone();
        let mut hop = 0usize;

        loop {
            // —— 缓存 ——
            if is_cacheable_method(&req.method) {
                if let Some(response) = self.serve_from_cache(&current, &original_url, now_ms, observer)? {
                    return Ok(response);
                }
            }

            // —— jar：带上属于这个上下文的 Cookie ——
            let mut outgoing = Request {
                method: req.method.clone(),
                url: current.clone(),
                headers: req.headers.clone(),
                body: req.body.clone(),
            };
            // 跨域跳转会剥掉 Cookie：只有还停在最初的域名上才带。
            if current.host == first_host {
                let partition = self.partition_key(&current);
                let cookies = self.jar.matching(&current, partition.as_deref());
                let header = build_cookie_header(cookies.iter());
                if !header.is_empty() {
                    outgoing.headers.set("Cookie", &header);
                }
            }
            outgoing.headers.set("User-Agent", &self.identity.user_agent);
            outgoing.headers.set("Accept-Language", &self.identity.accept_language);

            let head_bytes = request_head_bytes(&outgoing);
            self.traffic.requests += 1;
            self.traffic.bytes_sent += head_bytes as u64;
            self.log.push(NetEvent::Requested {
                method: outgoing.method.clone(),
                url: current.to_string(),
            });
            observer.on_request_headers(head_bytes);

            // —— http ——
            let response = self.client.send(&outgoing)?;

            self.traffic.responses += 1;
            self.traffic.bytes_received += response.body.len() as u64;

            // —— 回写 jar / hsts ——
            self.store_cookies(&response, &current, now_ms);
            self.store_hsts(&response, &current, now_ms);

            // —— 重定向 ——
            if let Some(target) = redirect_target(&response, &current) {
                hop += 1;
                if hop > MAX_REDIRECTS {
                    return Err(NetError::Protocol {
                        message: format!("重定向跳数超过上限（最多 {MAX_REDIRECTS} 跳）"),
                    });
                }
                self.log.push(NetEvent::Redirected {
                    from: current.to_string(),
                    to: target.to_string(),
                });
                current = target;
                continue;
            }

            // —— 回写缓存 ——
            if is_cacheable_method(&req.method) && response.status == 200 {
                let mut cached =
                    CachedResponse::new(response.status, response.headers.clone(), response.body.clone(), now_ms);
                cached.reason = response.reason.clone();
                self.cache.put(&current.to_string(), cached);
                self.final_urls.insert(original_url.clone(), current.to_string());
            }

            observer.on_body_chunk(response.body.len())?;
            self.log.push(NetEvent::Completed {
                url: current.to_string(),
                status: response.status,
                bytes: response.body.len(),
                from_cache: false,
            });
            return Ok(response);
        }
    }

    /// 命中缓存时直接返回响应（并照样通知观察者）。
    fn serve_from_cache(
        &mut self,
        url: &Url,
        original_url: &str,
        now_ms: u64,
        observer: &mut dyn RequestObserver,
    ) -> Result<Option<Response>, NetError> {
        let key = url.to_string();
        let Some(cached) = self.cache.get_at(&key, now_ms) else {
            return Ok(None);
        };
        let final_url = self
            .final_urls
            .get(original_url)
            .cloned()
            .unwrap_or_else(|| key.clone());
        let response = Response {
            status: cached.status,
            reason: cached.reason.clone(),
            headers: cached.headers.clone(),
            body: cached.body.clone(),
            url: zl_net::url::parse(&final_url).unwrap_or_else(|_| url.clone()),
        };
        self.traffic.cache_hits += 1;
        self.traffic.responses += 1;
        self.traffic.bytes_received += response.body.len() as u64;
        // 缓存命中没有真正的请求头，但响应体照样要计入流量。
        observer.on_request_headers(0);
        observer.on_body_chunk(response.body.len())?;
        self.log.push(NetEvent::Completed {
            url: response.url.to_string(),
            status: response.status,
            bytes: response.body.len(),
            from_cache: true,
        });
        Ok(Some(response))
    }

    /// 把响应里的 `Set-Cookie` 写回罐子。
    fn store_cookies(&mut self, response: &Response, url: &Url, now_ms: u64) {
        let partition = self.partition_key(url);
        for header in response.headers.get_all("Set-Cookie") {
            if let Some(cookie) = parse_set_cookie_at(header, url, now_ms) {
                self.jar.insert(cookie, partition.clone());
            }
        }
    }

    /// 把响应里的 `Strict-Transport-Security` 写回 HSTS 表。
    fn store_hsts(&mut self, response: &Response, url: &Url, now_ms: u64) {
        let Some(header) = response.headers.get("Strict-Transport-Security") else {
            return;
        };
        let max_age = header
            .split(';')
            .filter_map(|part| part.trim().strip_prefix("max-age="))
            .filter_map(|value| value.trim().parse::<u64>().ok())
            .next();
        let expires = max_age.map(|seconds| now_ms.saturating_add(seconds.saturating_mul(1000)));
        self.hsts.add(&url.host, expires);
    }
}

/// 是不是可以进缓存的方法。
fn is_cacheable_method(method: &str) -> bool {
    method.eq_ignore_ascii_case("GET") || method.eq_ignore_ascii_case("HEAD")
}

/// 估算请求头有多长（用于流量统计）。
fn request_head_bytes(request: &Request) -> usize {
    let mut size = request.method.len() + request.url.path_and_query().len() + " HTTP/1.1\r\n".len();
    for (name, value) in request.headers.iter() {
        size += name.len() + value.len() + 4;
    }
    size + 2
}

/// 响应是不是重定向；是的话给出目标地址。
fn redirect_target(response: &Response, base: &Url) -> Option<Url> {
    if !matches!(response.status, 301 | 302 | 303 | 307 | 308) {
        return None;
    }
    let location = response.headers.get("Location")?.trim();
    if location.is_empty() {
        return None;
    }
    zl_net::url::resolve_relative(base, location).ok()
}

/// 顶级站点名：用来做分区。
///
/// 没有公共后缀表（内核不引入第三方依赖），所以用「最后两段」近似；
/// 已知的两段后缀（`com.cn` 之类）取最后三段。
pub fn top_level_site(host: &str) -> String {
    const TWO_PART_SUFFIXES: &[&str] = &[
        "com.cn", "net.cn", "org.cn", "gov.cn", "edu.cn", "ac.cn", "co.uk", "org.uk", "ac.uk",
        "com.hk", "com.tw", "com.mo", "co.jp", "ne.jp", "or.jp", "com.au", "com.br", "co.kr",
    ];
    let labels: Vec<&str> = host.split('.').filter(|label| !label.is_empty()).collect();
    if labels.len() <= 2 {
        return host.to_string();
    }
    let last_two = labels[labels.len() - 2..].join(".");
    if TWO_PART_SUFFIXES.contains(&last_two.as_str()) && labels.len() >= 3 {
        return labels[labels.len() - 3..].join(".");
    }
    last_two
}

/// 一个不带任何状态的响应头（测试与内部构造用）。
pub fn empty_headers() -> Headers {
    Headers::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn 上下文() -> NetworkContext {
        NetworkContext::new(NetworkContextId(1), "测试", PrincipalId(1), ContextPolicy::default())
    }

    #[test]
    fn 顶级站点名的近似规则() {
        assert_eq!(top_level_site("example.com"), "example.com");
        assert_eq!(top_level_site("a.example.com"), "example.com");
        assert_eq!(top_level_site("a.b.example.com"), "example.com");
        assert_eq!(top_level_site("a.example.com.cn"), "example.com.cn");
        assert_eq!(top_level_site("localhost"), "localhost");
    }

    #[test]
    fn 清空会清掉存储但上下文还在() {
        let mut context = 上下文();
        context.jar.insert(
            Cookie {
                name: "a".to_string(),
                value: "b".to_string(),
                domain: "example.com".to_string(),
                path: "/".to_string(),
                expires_ms: None,
                max_age: None,
                secure: false,
                http_only: false,
                same_site: zl_net::cookie::SameSite::Lax,
                host_only: true,
            },
            None,
        );
        assert_eq!(context.snapshot_cookies().len(), 1);
        context.clear();
        assert!(context.snapshot_cookies().is_empty());
        assert!(!context.is_destroyed());
        assert!(context.log().iter().any(|event| matches!(event, NetEvent::Cleared)));
    }

    #[test]
    fn 销毁后迟到的请求会失败() {
        let mut context = 上下文();
        let epoch = context.epoch;
        context.destroy();
        assert_eq!(context.epoch, epoch + 1);
        assert!(context.is_destroyed());
        let request = Request::get("http://example.com/").expect("URL 应当能解析");
        let error = context.request(&request, &mut NullObserver).unwrap_err();
        assert!(error.is_gone(), "实际是：{error}");
        assert!(error.to_string().contains("销毁"), "{error}");
    }

    #[test]
    fn 分区策略决定分区键() {
        let mut context = 上下文();
        let url = zl_net::url::parse("http://a.example.com/x").expect("应当能解析");
        assert_eq!(context.partition_key(&url), None);
        context.policy.partition = PartitionPolicy::ByTopLevelSite;
        assert_eq!(context.partition_key(&url).as_deref(), Some("example.com"));
    }

    #[test]
    fn 事件日志能导出成_json() {
        let mut context = 上下文();
        context.log.push(NetEvent::Bound { principal: PrincipalId(3) });
        let text = context.export_log();
        assert!(text.contains("\"kind\":\"bound\""), "{text}");
        assert!(text.contains("\"principal\":3"), "{text}");
    }

    #[test]
    fn 固定时钟可以被推进() {
        let mut clock = FixedClock::new(1_000);
        assert_eq!(clock.now_ms(), 1_000);
        clock.advance(500);
        assert_eq!(clock.now_ms(), 1_500);
    }

    #[test]
    fn 固定时钟的单调时刻跟着一起走() {
        let mut clock = FixedClock::new(1_000);
        // 单调时刻跟着 `now_ms` 一起定（毫秒 → 纳秒）。
        assert_eq!(clock.monotonic_ns(), 1_000 * 1_000_000);
        clock.advance(500);
        assert_eq!(clock.monotonic_ns(), 1_500 * 1_000_000);
        clock.set(2_000);
        assert_eq!(clock.monotonic_ns(), 2_000 * 1_000_000);
    }

    #[test]
    fn 真实时钟的单调时刻只增不减() {
        let clock = SystemClock;
        let first = clock.monotonic_ns();
        let second = clock.monotonic_ns();
        // 用 `>=` 而不是 `>`：时钟精度可能让两次取到同一个值。
        assert!(second >= first, "单调时钟不能往回走：{first} → {second}");
    }

    #[test]
    fn 上下文用的是注入进来的时钟() {
        let mut context = 上下文();
        context.set_clock(Arc::new(FixedClock::new(7_000)));
        assert_eq!(context.now_ms(), 7_000);
        assert_eq!(context.monotonic_ns(), 7_000 * 1_000_000);
    }
}
