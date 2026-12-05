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

use zl_json::Value;
use zl_net::cookie::{build_cookie_header, parse_set_cookie_at, Cookie, SameSite};
use zl_net::headers::Headers;
use zl_net::http::{HttpClient, NetError, Request, Response};
use zl_net::url::Url;
use zl_principal::PrincipalId;

// 裁定 C-02：ID 的定义下沉到主体层；这里只做再导出，
// `zl_netctx::NetworkContextId` 这条既有路径对调用方完全不变。
pub use zl_principal::NetworkContextId;

use crate::log::{NetEvent, NetEventLog};
use crate::registry::RegistryError;
use crate::store::{CacheStore, CachedResponse, CookieStore, HstsStore};

/// 重定向的最大跳数。
pub const MAX_REDIRECTS: usize = 5;

/// 缓存的默认总字节上限。
pub const DEFAULT_CACHE_BYTES: usize = 8 * 1024 * 1024;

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

    /// 导出事件日志为 JSON Lines 文本（每行一条事件，N-A4）。
    pub fn event_lines(&self) -> String {
        self.log.export_lines()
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

    /// 把一份 HSTS 快照放回表里（导入上下文用；与 restore_cookies 同口径）。
    pub fn restore_hsts(&mut self, entries: Vec<(String, Option<u64>)>) {
        for (host, expires_ms) in entries {
            self.hsts.add(&host, expires_ms);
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

    /// HSTS 表的完整快照（主机名 + 过期时刻），导出上下文用。
    pub fn snapshot_hsts(&self) -> Vec<(String, Option<u64>)> {
        self.hsts.snapshot()
    }

    /// 整个上下文导出成一个 `zl-json` 值（H06-b / D-35）。
    ///
    /// 内容覆盖：策略、身份、代理、Cookie（**带分区键**）、缓存、HSTS
    /// （带过期时刻）、流量统计、最终 URL 映射与事件日志。落盘由调用方
    /// 负责（Registry 只出数据，D-20：写 `<数据根>/exports/netctx/<id>.json`）。
    pub fn export_json(&self) -> Value {
        let mut root = Value::object();
        root.insert("id", Value::Int(self.id.0 as i64));
        root.insert("name", Value::String(self.name.clone()));
        root.insert("owner", Value::Int(i64::from(self.owner.0)));
        root.insert("epoch", Value::Int(self.epoch as i64));

        let mut policy = Value::object();
        policy.insert(
            "partition",
            Value::String(
                match self.policy.partition {
                    PartitionPolicy::None => "none",
                    PartitionPolicy::ByTopLevelSite => "by_top_level_site",
                }
                .to_string(),
            ),
        );
        policy.insert("bindable_by_others", Value::Bool(self.policy.bindable_by_others));
        policy.insert(
            "retention_ms",
            self.policy
                .retention
                .map_or(Value::Null, |duration| Value::Int(duration.as_millis() as i64)),
        );
        root.insert("policy", policy);

        let mut identity = Value::object();
        identity.insert("user_agent", Value::String(self.identity.user_agent.clone()));
        identity.insert("accept_language", Value::String(self.identity.accept_language.clone()));
        root.insert("identity", identity);

        match &self.proxy {
            None => root.insert("proxy", Value::Null),
            Some(proxy) => {
                let mut proxy_value = Value::object();
                proxy_value.insert("scheme", Value::String(proxy.scheme.clone()));
                proxy_value.insert("host", Value::String(proxy.host.clone()));
                proxy_value.insert("port", Value::Int(i64::from(proxy.port)));
                proxy_value.insert(
                    "bypass",
                    Value::Array(proxy.bypass.iter().map(|host| Value::String(host.clone())).collect()),
                );
                root.insert("proxy", proxy_value);
            }
        }

        let cookies = self
            .jar
            .snapshot_with_partitions()
            .into_iter()
            .map(|(cookie, partition)| cookie_to_value(&cookie, partition.as_deref()))
            .collect();
        root.insert("cookies", Value::Array(cookies));

        let cache = self
            .cache
            .snapshot()
            .into_iter()
            .map(|(url, response)| cached_response_to_value(&url, &response))
            .collect();
        root.insert("cache", Value::Array(cache));

        let hsts = self
            .hsts
            .snapshot()
            .into_iter()
            .map(|(host, expires_ms)| {
                let mut entry = Value::object();
                entry.insert("host", Value::String(host));
                entry.insert(
                    "expires_ms",
                    expires_ms.map_or(Value::Null, |value| Value::Int(value as i64)),
                );
                entry
            })
            .collect();
        root.insert("hsts", Value::Array(hsts));

        let mut traffic = Value::object();
        traffic.insert("requests", Value::Int(self.traffic.requests as i64));
        traffic.insert("responses", Value::Int(self.traffic.responses as i64));
        traffic.insert("bytes_sent", Value::Int(self.traffic.bytes_sent as i64));
        traffic.insert("bytes_received", Value::Int(self.traffic.bytes_received as i64));
        traffic.insert("cache_hits", Value::Int(self.traffic.cache_hits as i64));
        root.insert("traffic", traffic);

        root.insert(
            "final_urls",
            Value::Array(
                self.final_urls
                    .iter()
                    .map(|(original, final_url)| {
                        Value::Array(vec![Value::String(original.clone()), Value::String(final_url.clone())])
                    })
                    .collect(),
            ),
        );

        root.insert("events", self.log.to_value().get("events").cloned().unwrap_or(Value::Array(Vec::new())));
        root.insert("destroyed", Value::Bool(self.destroyed));
        root
    }

    /// 从 [`NetworkContext::export_json`] 的导出值还原状态（H06-b）。
    ///
    /// 只还原**数据面**：策略、身份、代理、Cookie（带分区键）、缓存、HSTS、
    /// 流量、最终 URL 与事件日志。生命周期状态（id / name / owner / epoch /
    /// destroyed）由注册表与调用方决定，不从这里恢复。
    /// 形态不符时返回 [`RegistryError::Parse`]，不改任何已有状态。
    pub fn import_json(&mut self, value: &Value) -> Result<(), RegistryError> {
        let parse_error = |what: &str| RegistryError::Parse(format!("导入数据形态不符：{what}"));

        let policy_value = value.get("policy").ok_or_else(|| parse_error("缺少 policy"))?;
        let partition = match policy_value.get("partition").and_then(Value::as_str) {
            Some("none") => PartitionPolicy::None,
            Some("by_top_level_site") => PartitionPolicy::ByTopLevelSite,
            _ => return Err(parse_error("policy.partition 应当是 none 或 by_top_level_site")),
        };
        let bindable_by_others = policy_value
            .get("bindable_by_others")
            .and_then(Value::as_bool)
            .ok_or_else(|| parse_error("policy.bindable_by_others 应当是布尔值"))?;
        let retention = match policy_value.get("retention_ms") {
            None | Some(Value::Null) => None,
            Some(Value::Int(millis)) if *millis >= 0 => {
                Some(Duration::from_millis(*millis as u64))
            }
            _ => return Err(parse_error("policy.retention_ms 应当是非负整数或 null")),
        };
        // 全部解析成功之前不动任何已有状态：先在局部把要恢复的东西备齐。
        let policy = ContextPolicy { partition, bindable_by_others, retention };

        let identity_value = value.get("identity").ok_or_else(|| parse_error("缺少 identity"))?;
        let identity = ClientIdentity {
            user_agent: identity_value
                .get("user_agent")
                .and_then(Value::as_str)
                .ok_or_else(|| parse_error("identity.user_agent 应当是字符串"))?
                .to_string(),
            accept_language: identity_value
                .get("accept_language")
                .and_then(Value::as_str)
                .ok_or_else(|| parse_error("identity.accept_language 应当是字符串"))?
                .to_string(),
        };

        let proxy = match value.get("proxy") {
            None | Some(Value::Null) => None,
            Some(proxy_value) => Some(ProxyConfig {
                scheme: proxy_value
                    .get("scheme")
                    .and_then(Value::as_str)
                    .ok_or_else(|| parse_error("proxy.scheme 应当是字符串"))?
                    .to_string(),
                host: proxy_value
                    .get("host")
                    .and_then(Value::as_str)
                    .ok_or_else(|| parse_error("proxy.host 应当是字符串"))?
                    .to_string(),
                port: u16::try_from(
                    proxy_value.get("port").and_then(Value::as_i64).ok_or_else(|| parse_error("proxy.port 应当是整数"))?,
                )
                .map_err(|_| parse_error("proxy.port 超出范围"))?,
                bypass: proxy_value
                    .get("bypass")
                    .and_then(Value::as_array)
                    .ok_or_else(|| parse_error("proxy.bypass 应当是数组"))?
                    .iter()
                    .map(|host| {
                        host.as_str().map(str::to_string)
                            .ok_or_else(|| parse_error("proxy.bypass 的元素应当是字符串"))
                    })
                    .collect::<Result<Vec<String>, RegistryError>>()?,
            }),
        };

        let cookies = value
            .get("cookies")
            .and_then(Value::as_array)
            .ok_or_else(|| parse_error("cookies 应当是数组"))?
            .iter()
            .map(cookie_from_value)
            .collect::<Result<Vec<(Cookie, Option<String>)>, RegistryError>>()?;

        let cache = value
            .get("cache")
            .and_then(Value::as_array)
            .ok_or_else(|| parse_error("cache 应当是数组"))?
            .iter()
            .map(cached_response_from_value)
            .collect::<Result<Vec<(String, CachedResponse)>, RegistryError>>()?;

        let hsts = value
            .get("hsts")
            .and_then(Value::as_array)
            .ok_or_else(|| parse_error("hsts 应当是数组"))?
            .iter()
            .map(|entry| {
                let host = entry
                    .get("host")
                    .and_then(Value::as_str)
                    .ok_or_else(|| parse_error("hsts 条目的 host 应当是字符串"))?
                    .to_string();
                let expires_ms = match entry.get("expires_ms") {
                    None | Some(Value::Null) => None,
                    Some(Value::Int(millis)) if *millis >= 0 => Some(*millis as u64),
                    _ => return Err(parse_error("hsts 条目的 expires_ms 应当是非负整数或 null")),
                };
                Ok((host, expires_ms))
            })
            .collect::<Result<Vec<(String, Option<u64>)>, RegistryError>>()?;

        let traffic_value = value.get("traffic").ok_or_else(|| parse_error("缺少 traffic"))?;
        let traffic = TrafficStats {
            requests: read_u64(traffic_value, "requests").ok_or_else(|| parse_error("traffic.requests 应当是非负整数"))?,
            responses: read_u64(traffic_value, "responses").ok_or_else(|| parse_error("traffic.responses 应当是非负整数"))?,
            bytes_sent: read_u64(traffic_value, "bytes_sent").ok_or_else(|| parse_error("traffic.bytes_sent 应当是非负整数"))?,
            bytes_received: read_u64(traffic_value, "bytes_received")
                .ok_or_else(|| parse_error("traffic.bytes_received 应当是非负整数"))?,
            cache_hits: read_u64(traffic_value, "cache_hits").ok_or_else(|| parse_error("traffic.cache_hits 应当是非负整数"))?,
        };

        let final_urls = value
            .get("final_urls")
            .and_then(Value::as_array)
            .ok_or_else(|| parse_error("final_urls 应当是数组"))?
            .iter()
            .map(|pair| {
                let items = pair.as_array().ok_or_else(|| parse_error("final_urls 的元素应当是两元素数组"))?;
                if items.len() != 2 {
                    return Err(parse_error("final_urls 的元素应当是两元素数组"));
                }
                let original = items[0].as_str().ok_or_else(|| parse_error("final_urls 的原始 URL 应当是字符串"))?;
                let final_url = items[1].as_str().ok_or_else(|| parse_error("final_urls 的最终 URL 应当是字符串"))?;
                Ok((original.to_string(), final_url.to_string()))
            })
            .collect::<Result<Vec<(String, String)>, RegistryError>>()?;

        let events = value
            .get("events")
            .and_then(Value::as_array)
            .ok_or_else(|| parse_error("events 应当是数组"))?
            .iter()
            .map(|event| NetEvent::from_value(event).ok_or_else(|| parse_error("events 里有无法识别的事件")))
            .collect::<Result<Vec<NetEvent>, RegistryError>>()?;

        // —— 全部解析成功，开始恢复 ——
        self.policy = policy;
        self.identity = identity;
        self.proxy = proxy;
        self.jar.clear();
        self.restore_cookies(cookies);
        self.cache.clear();
        self.restore_cache(cache);
        self.hsts.clear();
        self.restore_hsts(hsts);
        self.traffic = traffic;
        self.final_urls = final_urls.into_iter().collect();
        self.log.restore(events);
        Ok(())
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

/// Cookie 的 `zl-json` 表示；`partition` 是它的分区键（导出上下文用）。
fn cookie_to_value(cookie: &Cookie, partition: Option<&str>) -> Value {
    let mut root = Value::object();
    root.insert("name", Value::String(cookie.name.clone()));
    root.insert("value", Value::String(cookie.value.clone()));
    root.insert("domain", Value::String(cookie.domain.clone()));
    root.insert("path", Value::String(cookie.path.clone()));
    root.insert(
        "expires_ms",
        cookie.expires_ms.map_or(Value::Null, |value| Value::Int(value as i64)),
    );
    root.insert(
        "max_age",
        cookie.max_age.map_or(Value::Null, Value::Int),
    );
    root.insert("secure", Value::Bool(cookie.secure));
    root.insert("http_only", Value::Bool(cookie.http_only));
    root.insert("same_site", Value::String(same_site_label(cookie.same_site).to_string()));
    root.insert("host_only", Value::Bool(cookie.host_only));
    root.insert("partition", partition.map_or(Value::Null, |text| Value::String(text.to_string())));
    root
}

/// 从导出值还原一条 Cookie（连同分区键）；形态不符返回解析错误。
fn cookie_from_value(value: &Value) -> Result<(Cookie, Option<String>), RegistryError> {
    let parse_error = |what: &str| RegistryError::Parse(format!("导入数据形态不符：{what}"));
    let mut same_site = SameSite::Unspecified;
    if let Some(label) = value.get("same_site").and_then(Value::as_str) {
        same_site = same_site_of_label(label).ok_or_else(|| parse_error("cookie 的 same_site 无法识别"))?;
    }
    let cookie = Cookie {
        name: value.get("name").and_then(Value::as_str).ok_or_else(|| parse_error("cookie 缺少 name"))?.to_string(),
        value: value.get("value").and_then(Value::as_str).ok_or_else(|| parse_error("cookie 缺少 value"))?.to_string(),
        domain: value.get("domain").and_then(Value::as_str).ok_or_else(|| parse_error("cookie 缺少 domain"))?.to_string(),
        path: value.get("path").and_then(Value::as_str).ok_or_else(|| parse_error("cookie 缺少 path"))?.to_string(),
        expires_ms: match value.get("expires_ms") {
            None | Some(Value::Null) => None,
            Some(Value::Int(millis)) if *millis >= 0 => Some(*millis as u64),
            _ => return Err(parse_error("cookie 的 expires_ms 应当是非负整数或 null")),
        },
        max_age: match value.get("max_age") {
            None | Some(Value::Null) => None,
            Some(Value::Int(seconds)) => Some(*seconds),
            _ => return Err(parse_error("cookie 的 max_age 应当是整数或 null")),
        },
        secure: value.get("secure").and_then(Value::as_bool).ok_or_else(|| parse_error("cookie 的 secure 应当是布尔值"))?,
        http_only: value
            .get("http_only")
            .and_then(Value::as_bool)
            .ok_or_else(|| parse_error("cookie 的 http_only 应当是布尔值"))?,
        same_site,
        host_only: value
            .get("host_only")
            .and_then(Value::as_bool)
            .ok_or_else(|| parse_error("cookie 的 host_only 应当是布尔值"))?,
    };
    let partition = match value.get("partition") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) => Some(text.clone()),
        _ => return Err(parse_error("cookie 的 partition 应当是字符串或 null")),
    };
    Ok((cookie, partition))
}

/// 同站标记的稳定标签。
fn same_site_label(same_site: SameSite) -> &'static str {
    match same_site {
        SameSite::Strict => "strict",
        SameSite::Lax => "lax",
        SameSite::None => "none",
        SameSite::Unspecified => "unspecified",
    }
}

/// 稳定标签 → 同站标记；未知标签返回 `None`。
fn same_site_of_label(label: &str) -> Option<SameSite> {
    match label {
        "strict" => Some(SameSite::Strict),
        "lax" => Some(SameSite::Lax),
        "none" => Some(SameSite::None),
        "unspecified" => Some(SameSite::Unspecified),
        _ => None,
    }
}

/// 一条缓存记录的 `zl-json` 表示；响应体用十六进制编码，导出可复现。
fn cached_response_to_value(url: &str, response: &CachedResponse) -> Value {
    let mut root = Value::object();
    root.insert("url", Value::String(url.to_string()));
    root.insert("status", Value::Int(i64::from(response.status)));
    root.insert("reason", Value::String(response.reason.clone()));
    root.insert(
        "headers",
        Value::Array(
            response
                .headers
                .iter()
                .map(|(name, value)| Value::Array(vec![Value::String(name.to_string()), Value::String(value.to_string())]))
                .collect(),
        ),
    );
    root.insert("body_hex", Value::String(hex_encode(&response.body)));
    root.insert("stored_ms", Value::Int(response.stored_ms as i64));
    root.insert(
        "expires_ms",
        response.expires_ms.map_or(Value::Null, |value| Value::Int(value as i64)),
    );
    root.insert("must_revalidate", Value::Bool(response.must_revalidate));
    root
}

/// 从导出值还原一条缓存记录；形态不符返回解析错误。
fn cached_response_from_value(value: &Value) -> Result<(String, CachedResponse), RegistryError> {
    let parse_error = |what: &str| RegistryError::Parse(format!("导入数据形态不符：{what}"));
    let url = value.get("url").and_then(Value::as_str).ok_or_else(|| parse_error("cache 条目缺少 url"))?.to_string();
    let status = u16::try_from(
        value.get("status").and_then(Value::as_i64).ok_or_else(|| parse_error("cache 条目的 status 应当是整数"))?,
    )
    .map_err(|_| parse_error("cache 条目的 status 超出范围"))?;
    let reason = value
        .get("reason")
        .and_then(Value::as_str)
        .ok_or_else(|| parse_error("cache 条目的 reason 应当是字符串"))?
        .to_string();
    let mut headers = Headers::new();
    for pair in value
        .get("headers")
        .and_then(Value::as_array)
        .ok_or_else(|| parse_error("cache 条目的 headers 应当是数组"))?
    {
        let items = pair.as_array().ok_or_else(|| parse_error("cache 的头部应当是两元素数组"))?;
        if items.len() != 2 {
            return Err(parse_error("cache 的头部应当是两元素数组"));
        }
        let name = items[0].as_str().ok_or_else(|| parse_error("cache 的头名应当是字符串"))?;
        let header_value = items[1].as_str().ok_or_else(|| parse_error("cache 的头值应当是字符串"))?;
        headers.append(name, header_value);
    }
    let body_hex = value
        .get("body_hex")
        .and_then(Value::as_str)
        .ok_or_else(|| parse_error("cache 条目缺少 body_hex"))?;
    let body = hex_decode(body_hex).ok_or_else(|| parse_error("cache 条目的 body_hex 不是合法十六进制"))?;
    let stored_ms = read_u64(value, "stored_ms").ok_or_else(|| parse_error("cache 条目的 stored_ms 应当是非负整数"))?;
    let expires_ms = match value.get("expires_ms") {
        None | Some(Value::Null) => None,
        Some(Value::Int(millis)) if *millis >= 0 => Some(*millis as u64),
        _ => return Err(parse_error("cache 条目的 expires_ms 应当是非负整数或 null")),
    };
    let must_revalidate = value
        .get("must_revalidate")
        .and_then(Value::as_bool)
        .ok_or_else(|| parse_error("cache 条目的 must_revalidate 应当是布尔值"))?;
    Ok((
        url,
        CachedResponse { status, reason, headers, body, stored_ms, expires_ms, must_revalidate },
    ))
}

/// 从对象里读一个非负整数字段。
fn read_u64(value: &Value, key: &str) -> Option<u64> {
    match value.get(key) {
        Some(Value::Int(number)) if *number >= 0 => Some(*number as u64),
        _ => None,
    }
}

/// 字节串 → 小写十六进制。
fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

/// 小写十六进制 → 字节串；长度为奇数或含非法字符返回 `None`。
fn hex_decode(text: &str) -> Option<Vec<u8>> {
    let mut bytes = Vec::with_capacity(text.len() / 2);
    let mut chars = text.chars();
    while let (Some(high), Some(low)) = (chars.next(), chars.next()) {
        let high = high.to_digit(16)?;
        let low = low.to_digit(16)?;
        bytes.push((high * 16 + low) as u8);
    }
    if !text.len().is_multiple_of(2) {
        return None;
    }
    Some(bytes)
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
