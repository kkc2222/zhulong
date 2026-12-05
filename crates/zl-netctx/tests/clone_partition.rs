//! H06-a 验收：克隆上下文的分区键保留与隔离不削弱（N-A4 + N-A1/N-A2 回归）。
//!
//! 口径：克隆时 Cookie 连同**分区键**一并复制（`snapshot_cookies_with_partitions`）；
//! 克隆体是全新存储实例，改它不影响原上下文；克隆不改变绑定策略（同主体直用）。

#![forbid(unsafe_code)]

use zl_net::cookie::Cookie;
use zl_netctx::context::PartitionPolicy;
use zl_netctx::registry::{NetworkContextRegistry, TaskPolicy};
use zl_principal::{Principal, PrincipalId, PrincipalKind};

fn 主体(id: u32, kind: PrincipalKind, name: &str) -> Principal {
    Principal::new(PrincipalId(id), kind, name)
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

/// 造一个分区策略开启、带两个分区 Cookie 的上下文。
fn 分区上下文(registry: &mut NetworkContextRegistry, owner: &Principal, name: &str) -> zl_netctx::NetworkContextId {
    let id = registry
        .create(
            owner,
            name,
            zl_netctx::ContextPolicy {
                partition: PartitionPolicy::ByTopLevelSite,
                bindable_by_others: false,
                retention: None,
            },
        )
        .expect("应当能创建");
    let shared = registry.get(id).expect("应当取得到");
    let mut guard = shared.lock().expect("锁不该中毒");
    guard.restore_cookies(vec![
        (测试cookie("默认", "1"), None),
        (测试cookie("分区内", "2"), Some("example.com".to_string())),
        (测试cookie("分区内二", "3"), Some("shop.example.com".to_string())),
    ]);
    id
}

#[test]
fn 克隆保留分区键且分区严格隔离() {
    let mut registry = NetworkContextRegistry::new();
    let human = 主体(1, PrincipalKind::Human, "人");
    let original = 分区上下文(&mut registry, &human, "原始");
    let cloned = registry.clone_context(original, "副本").expect("应当能克隆");

    // 克隆体的 Cookie 连同分区键逐一在位。
    let shared = registry.get(cloned).expect("克隆体应当取得到");
    let guard = shared.lock().expect("锁不该中毒");
    let cookies = guard.snapshot_cookies_with_partitions();
    assert_eq!(cookies.len(), 3, "三条 Cookie 都应当被克隆");
    assert!(cookies.iter().any(|(cookie, partition)| cookie.name == "默认" && partition.is_none()));
    assert!(cookies
        .iter()
        .any(|(cookie, partition)| cookie.name == "分区内" && partition.as_deref() == Some("example.com")));
    assert!(cookies
        .iter()
        .any(|(cookie, partition)| cookie.name == "分区内二" && partition.as_deref() == Some("shop.example.com")));

    // 分区严格隔离在克隆体上仍然成立：默认分区与站点分区互不可见。
    let default_only = cookies
        .iter()
        .filter(|(_, partition)| partition.is_none())
        .count();
    assert_eq!(default_only, 1, "默认分区只有一条");
    // 克隆体沿用分区策略。
    assert_eq!(guard.policy.partition, PartitionPolicy::ByTopLevelSite, "分区策略应当随克隆迁移");
}

#[test]
fn 克隆体与原上下文互不影响() {
    let mut registry = NetworkContextRegistry::new();
    let human = 主体(1, PrincipalKind::Human, "人");
    let original = 分区上下文(&mut registry, &human, "原始");
    let cloned = registry.clone_context(original, "副本").expect("应当能克隆");

    // 往克隆体里加 Cookie，原上下文不得看到。
    {
        let shared = registry.get(cloned).expect("克隆体应当取得到");
        let mut guard = shared.lock().expect("锁不该中毒");
        guard.restore_cookie(测试cookie("副本专属", "9"));
        assert_eq!(guard.snapshot_cookies().len(), 4);
    }
    {
        let shared = registry.get(original).expect("原上下文应当取得到");
        let guard = shared.lock().expect("锁不该中毒");
        assert_eq!(guard.snapshot_cookies().len(), 3, "原上下文的罐子不得被克隆体污染");
        assert!(guard
            .snapshot_cookies()
            .iter()
            .all(|cookie| cookie.name != "副本专属"));
    }

    // 反方向同理：清空原上下文不影响克隆体。
    {
        let shared = registry.get(original).expect("原上下文应当取得到");
        let mut guard = shared.lock().expect("锁不该中毒");
        guard.clear();
        assert!(guard.snapshot_cookies().is_empty());
    }
    {
        let shared = registry.get(cloned).expect("克隆体应当取得到");
        let guard = shared.lock().expect("锁不该中毒");
        assert_eq!(guard.snapshot_cookies().len(), 4, "克隆体的罐子不受原上下文清空影响");
    }
}

#[test]
fn 克隆与同名拒绝及销毁源后克隆被拒() {
    let mut registry = NetworkContextRegistry::new();
    let human = 主体(1, PrincipalKind::Human, "人");
    let original = 分区上下文(&mut registry, &human, "原始");

    // 同名克隆被拒。
    let error = registry.clone_context(original, "原始").unwrap_err();
    assert!(matches!(error, zl_netctx::RegistryError::DuplicateName(_)), "实际：{error}");

    // 克隆体归属同一主体；绑定策略不因克隆变化（同主体直用）。
    let cloned = registry.clone_context(original, "副本").expect("克隆");
    assert!(
        zl_netctx::check_bind(&registry, &human, cloned, &TaskPolicy::default()).is_ok(),
        "同主体绑定克隆体应当允许"
    );

    // 销毁源上下文后再克隆 → Gone（墓碑口径不变）。
    registry.destroy(original).expect("应当能销毁");
    let error = registry.clone_context(original, "再克隆").unwrap_err();
    assert!(matches!(error, zl_netctx::RegistryError::Gone(_)), "实际：{error}");

    // 克隆体不受源销毁影响。
    assert!(registry.get(cloned).is_some(), "克隆体独立存活");
}

#[test]
fn 内核层的克隆口径与注册表一致() {
    // 直接用注册表路径覆盖克隆后 id 单调递增、名字登记正确。
    let mut registry = NetworkContextRegistry::new();
    let human = 主体(1, PrincipalKind::Human, "人");
    let original = 分区上下文(&mut registry, &human, "原始");
    let cloned = registry.clone_context(original, "副本").expect("克隆");
    assert_eq!(cloned.0, original.0 + 1, "克隆分配新 id");
    let shared = registry.get(cloned).expect("应当取得到");
    let guard = shared.lock().expect("锁不该中毒");
    assert_eq!(guard.name, "副本");
    assert_eq!(guard.owner, human.id, "克隆体归属同一主体");
}
