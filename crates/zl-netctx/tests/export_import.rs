//! H06-b 验收：网络上下文导出 / 导入往返（D-35 数据面、N-A4 隔离口径）。
//!
//! 口径：
//! - 导出覆盖策略、身份、代理、Cookie（**带分区键**）、缓存、HSTS（带过期时刻）、
//!   流量统计、最终 URL 与事件日志；
//! - 导入还原到**全新上下文**：生命周期状态（id / epoch / 销毁位）不随导出迁移；
//! - 分区键不丢：导入后 Cookie 仍待在原来的分区里（N-A4）。

#![forbid(unsafe_code)]

use std::sync::Arc;

use zl_json::{parse, to_string};
use zl_net::cookie::Cookie;
use zl_net::headers::Headers;
use zl_netctx::context::{ClientIdentity, FixedClock, NetworkContext, PartitionPolicy, ProxyConfig};
use zl_netctx::registry::{NetworkContextRegistry, RegistryError};
use zl_netctx::store::CachedResponse;
use zl_principal::{Principal, PrincipalId, PrincipalKind};

fn 主体(id: u32, name: &str) -> Principal {
    Principal::new(PrincipalId(id), PrincipalKind::Human, name)
}

fn 测试cookie(name: &str, value: &str) -> Cookie {
    Cookie {
        name: name.to_string(),
        value: value.to_string(),
        domain: "example.com".to_string(),
        path: "/".to_string(),
        expires_ms: None,
        max_age: None,
        secure: false,
        http_only: false,
        same_site: zl_net::cookie::SameSite::Lax,
        host_only: true,
    }
}

/// 造一个带全套可导出状态的上下文。
fn 带货上下文(id: u32) -> NetworkContext {
    let mut context = NetworkContext::new(
        zl_netctx::NetworkContextId(id as u64),
        "带货",
        PrincipalId(1),
        zl_netctx::ContextPolicy {
            partition: PartitionPolicy::ByTopLevelSite,
            bindable_by_others: true,
            retention: None,
        },
    );
    context.set_clock(Arc::new(FixedClock::new(9_000)));
    context.set_identity(ClientIdentity {
        user_agent: "Zhulong-测试/0.2".to_string(),
        accept_language: "en-US,en;q=0.8".to_string(),
    });
    context.set_proxy(Some(ProxyConfig {
        scheme: "socks5".to_string(),
        host: "127.0.0.1".to_string(),
        port: 1080,
        bypass: vec!["localhost".to_string()],
    }));
    // 先 clear 产生一条 Cleared 事件（事件日志随导出迁移），再装回全部数据面状态。
    context.clear();
    context.restore_cookies(vec![
        (测试cookie("默认分区", "1"), None),
        (测试cookie("分区内", "2"), Some("example.com".to_string())),
    ]);
    let mut headers = Headers::new();
    headers.append("Content-Type", "text/html");
    headers.append("Cache-Control", "max-age=60");
    let mut response = CachedResponse::new(200, headers, "<html>缓存体</html>".as_bytes().to_vec(), 1_000);
    response.reason = "OK".to_string();
    response.expires_ms = Some(2_000);
    context.restore_cache(vec![("https://example.com/".to_string(), response)]);
    context.restore_hsts(vec![("example.com".to_string(), Some(100_000))]);
    context
}

#[test]
fn 导出导入往返后数据面逐项一致() {
    let source = 带货上下文(1);
    let exported = source.export_json();

    // 导出值可序列化、可解析（落盘的就是这段字节）。
    let text = to_string(&exported);
    let reparsed = parse(&text).expect("导出值应当是合法 JSON");
    assert_eq!(reparsed, exported, "导出值序列化后应当逐字节可复现");

    // 导入到全新上下文（模拟 Registry::import_context 的行为）。
    let mut target = NetworkContext::new(
        zl_netctx::NetworkContextId(99),
        "导入",
        PrincipalId(2),
        zl_netctx::ContextPolicy::default(),
    );
    target.import_json(&exported).expect("导入应当成功");

    // 策略、身份、代理逐项一致。
    assert_eq!(target.policy, source.policy, "分区策略应当随导出迁移");
    assert_eq!(target.identity(), source.identity(), "客户端身份应当一致");
    assert_eq!(target.proxy(), source.proxy(), "代理配置应当一致");

    // Cookie 连同分区键逐条一致（N-A4）。
    let source_cookies = source.snapshot_cookies_with_partitions();
    let target_cookies = target.snapshot_cookies_with_partitions();
    assert_eq!(target_cookies.len(), source_cookies.len(), "Cookie 数量应当一致");
    for (index, (cookie, partition)) in source_cookies.iter().enumerate() {
        let (imported, imported_partition) = &target_cookies[index];
        assert_eq!(imported.name, cookie.name);
        assert_eq!(imported.value, cookie.value);
        assert_eq!(imported_partition, partition, "分区键不能丢：{}", cookie.name);
    }

    // 缓存（含响应体与过期时刻）一致。
    let source_cache = source.snapshot_cache();
    let target_cache = target.snapshot_cache();
    assert_eq!(target_cache.len(), source_cache.len(), "缓存条数应当一致");
    for (index, (url, response)) in source_cache.iter().enumerate() {
        let (imported_url, imported) = &target_cache[index];
        assert_eq!(imported_url, url);
        assert_eq!(imported.status, response.status);
        assert_eq!(imported.body, response.body, "响应体（十六进制编码往返）应当一致");
        assert_eq!(imported.expires_ms, response.expires_ms, "过期时刻应当一致");
    }

    // HSTS 带过期时刻往返。
    assert_eq!(target.snapshot_hsts(), source.snapshot_hsts(), "HSTS 表应当一致");

    // 流量统计一致。
    assert_eq!(target.traffic(), source.traffic(), "流量统计应当一致");

    // 事件日志一致（导出前 clear 产生 Cleared 事件）。
    let source_events = source.log();
    let target_events = target.log();
    assert_eq!(target_events.len(), source_events.len(), "事件日志应当随导出迁移");
    assert_eq!(target_events, source_events);
}

#[test]
fn 导入后隔离不削弱() {
    let source = 带货上下文(1);
    let exported = source.export_json();
    let mut target =
        NetworkContext::new(zl_netctx::NetworkContextId(9), "隔离检查", PrincipalId(2), zl_netctx::ContextPolicy::default());
    target.import_json(&exported).expect("导入应当成功");

    // 导入体自证：刚导入立即再导出，Cookie 与首次导出一致。
    assert_eq!(
        target.export_json().get("cookies"),
        exported.get("cookies"),
        "再导出的 Cookie 应当一致"
    );

    // 导入体是全新存储实例：改它的 Cookie 不影响原上下文（N-A1）。
    target.restore_cookie(测试cookie("新加", "3"));
    assert_eq!(target.snapshot_cookies().len(), 3);
    assert_eq!(source.snapshot_cookies().len(), 2, "原上下文不得被导入过程污染");
}

#[test]
fn 注册表导入建新上下文且名字冲突报重名() {
    let mut registry = NetworkContextRegistry::new();
    let human = 主体(1, "人");
    let source = 带货上下文(1);
    let mut exported = source.export_json();

    let first = registry.import_context(&human, &exported).expect("首次导入应当成功");
    assert!(registry.get(first).is_some());
    // 导入的是活上下文，生命周期状态不迁移（源未销毁 → 导入体也未销毁）。
    assert!(registry
        .get(first)
        .expect("应当取得到")
        .lock()
        .expect("锁不该中毒")
        .export_json()
        .get("cookies")
        .and_then(zl_json::Value::as_array)
        .is_some_and(|cookies| cookies.len() == 2));

    // 同名再导入 → DuplicateName。
    let error = registry.import_context(&human, &exported).unwrap_err();
    assert!(matches!(error, RegistryError::DuplicateName(_)), "实际：{error}");
    // 改名后再导入 → 成功，id 单调递增。
    if let zl_json::Value::Object(entries) = &mut exported {
        for entry in entries.iter_mut() {
            if entry.0 == "name" {
                entry.1 = zl_json::Value::String("改名导入".to_string());
            }
        }
    }
    let second = registry.import_context(&human, &exported).expect("改名后导入应当成功");
    assert_eq!(second.0, first.0 + 1, "导入分配新 id，不复用");
}

#[test]
fn 坏数据导入报解析错误且注册表不留半截状态() {
    let mut registry = NetworkContextRegistry::new();
    let human = 主体(1, "人");

    // 缺 cookies 字段 → Parse。
    let mut bad = zl_json::Value::object();
    bad.insert("name", zl_json::Value::String("缺字段".to_string()));
    let error = registry.import_context(&human, &bad).unwrap_err();
    assert!(matches!(error, RegistryError::Parse(_)), "实际：{error}");
    assert!(error.to_string().contains("导入"), "错误文案应可读：{error}");
    assert_eq!(registry.len(), 0, "导入失败不得留下半截上下文");
    assert_eq!(registry.ids().len(), 0);

    // cookies 里有无法识别的形态 → Parse。
    let mut bad2 = zl_json::Value::object();
    bad2.insert("name", zl_json::Value::String("坏cookie".to_string()));
    let mut entry = zl_json::Value::object();
    entry.insert("name", zl_json::Value::String("a".to_string()));
    // 故意缺 value / domain / path / secure 等必需字段。
    bad2.insert("cookies", zl_json::Value::Array(vec![entry]));
    let error = registry.import_context(&human, &bad2).unwrap_err();
    assert!(matches!(error, RegistryError::Parse(_)), "实际：{error}");
    assert_eq!(registry.len(), 0, "半截导入必须回滚");
}

#[test]
fn 人的上下文判定可复用() {
    let mut registry = NetworkContextRegistry::new();
    let human = 主体(1, "人");
    let ai = Principal::new(PrincipalId(2), PrincipalKind::Ai, "助手");
    let mut exported = 带货上下文(1).export_json();

    let human_context = registry.import_context(&human, &exported).expect("导入");
    assert!(
        registry.is_human_context(human_context),
        "归属人的上下文应当判为人的上下文（S-A6 可复用形态）"
    );

    if let zl_json::Value::Object(entries) = &mut exported {
        for entry in entries.iter_mut() {
            if entry.0 == "name" {
                entry.1 = zl_json::Value::String("ai的".to_string());
            }
        }
    }
    let ai_context = registry.import_context(&ai, &exported).expect("导入");
    assert!(!registry.is_human_context(ai_context), "归属 AI 的上下文不是人的上下文");
    assert!(
        !registry.is_human_context(zl_netctx::NetworkContextId(999)),
        "不存在的上下文判 false"
    );
}

#[test]
fn 事件日志_json_lines_逐行合法且可还原() {
    use zl_netctx::log::NetEvent;
    let mut log = zl_netctx::NetEventLog::new(8);
    log.push(NetEvent::Bound { principal: PrincipalId(3) });
    log.push(NetEvent::Requested {
        method: "GET".to_string(),
        url: "https://example.com/\"引号\"".to_string(),
    });
    log.push(NetEvent::Completed {
        url: "https://example.com/".to_string(),
        status: 200,
        bytes: 42,
        from_cache: false,
    });
    log.push(NetEvent::Cleared);

    let lines = log.export_lines();
    let rows: Vec<&str> = lines.lines().collect();
    assert_eq!(rows.len(), 4, "每行一条事件：{lines}");

    // 逐行是合法 JSON 且能还原回原事件（N-A4 的导出口径）。
    let restored: Vec<NetEvent> = rows
        .iter()
        .map(|row| {
            let value = parse(row).unwrap_or_else(|error| panic!("行 {row} 应当是合法 JSON：{error}"));
            NetEvent::from_value(&value).unwrap_or_else(|| panic!("行 {row} 应当能还原事件"))
        })
        .collect();
    assert_eq!(restored, log.events(), "JSON Lines 往返后事件应当一致");

    // 同一份日志连导两次字节相同。
    assert_eq!(lines, log.export_lines());

    // restore 能按环形口径重建。
    let mut fresh = zl_netctx::NetEventLog::new(2);
    fresh.restore(log.events());
    assert_eq!(fresh.len(), 2, "超过上限丢最旧");
    assert_eq!(fresh.events(), log.events()[log.events().len() - 2..]);
}
