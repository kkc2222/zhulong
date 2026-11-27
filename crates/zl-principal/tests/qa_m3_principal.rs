//! QA 独立验收：主体身份（人 / AI / 程序）与 ID 分配。
//!
//! 覆盖：ID 单调、不重复、从 1 开始、0 号保留不分配，
//! 以及 `PrincipalRegistry` 的 register / get / contains / len / iter 一致性。

use zl_principal::{Principal, PrincipalAllocator, PrincipalId, PrincipalKind, PrincipalRegistry};

#[test]
fn 分配的_id_从_1_开始() {
    let mut registry = PrincipalRegistry::new();
    assert_eq!(registry.register(PrincipalKind::Ai, "甲").id, PrincipalId::new(1));
    assert_eq!(registry.register(PrincipalKind::Ai, "乙").id, PrincipalId::new(2));
    assert_eq!(registry.register(PrincipalKind::Program, "丙").id, PrincipalId::new(3));
}

#[test]
fn 分配的_id_单调递增() {
    let mut registry = PrincipalRegistry::new();
    let mut previous = 0u32;
    for index in 0..200 {
        let id = registry.register(PrincipalKind::Program, format!("程序{index}")).id;
        assert!(id.get() > previous, "ID 必须严格递增：{previous} → {id}");
        previous = id.get();
    }
}

#[test]
fn 分配的_id_不重复() {
    let mut registry = PrincipalRegistry::new();
    let mut ids = Vec::new();
    for index in 0..500 {
        ids.push(registry.register(PrincipalKind::Ai, format!("主体{index}")).id);
    }
    let mut sorted = ids.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), ids.len(), "ID 不能重复");
}

#[test]
fn 零号保留给人不参与分配() {
    let mut registry = PrincipalRegistry::new();
    let human = registry.register_human("我");
    assert_eq!(human.id, PrincipalId::HUMAN);
    assert_eq!(human.id.get(), 0);
    assert_eq!(human.kind, PrincipalKind::Human);
    // 分配器不会用到 0 号。
    assert_eq!(registry.register(PrincipalKind::Ai, "甲").id, PrincipalId::new(1));
    assert_eq!(registry.register(PrincipalKind::Ai, "乙").id, PrincipalId::new(2));
}

#[test]
fn 分配器本身从_1_开始且不复用() {
    let mut allocator = PrincipalAllocator::new();
    assert_eq!(allocator.peek_next(), PrincipalId::new(1));
    // peek 不消耗。
    assert_eq!(allocator.peek_next(), PrincipalId::new(1));
    let first = allocator.allocate();
    assert_eq!(first, PrincipalId::new(1));
    assert_eq!(allocator.peek_next(), PrincipalId::new(2));
    let mut seen = vec![first];
    for _ in 0..1000 {
        let id = allocator.allocate();
        assert!(!seen.contains(&id), "ID 不能重复");
        seen.push(id);
    }
}

#[test]
fn 主体表的查询接口一致() {
    let mut registry = PrincipalRegistry::new();
    let first = registry.register(PrincipalKind::Ai, "甲");
    let second = registry.register(PrincipalKind::Program, "乙");
    assert_eq!(registry.len(), 2);
    assert!(!registry.is_empty());

    let found = registry.get(first.id).expect("应当能查到");
    assert_eq!(found.name, "甲");
    assert_eq!(found.kind, PrincipalKind::Ai);
    assert!(registry.contains(first.id));
    assert!(registry.contains(second.id));
    assert!(registry.get(PrincipalId::new(999)).is_none());
    assert!(!registry.contains(PrincipalId::new(999)));

    let listed: Vec<&Principal> = registry.iter().collect();
    assert_eq!(listed.len(), 2);
    assert_eq!(listed[0].id, first.id);
    assert_eq!(listed[1].id, second.id);
}

#[test]
fn 主体表是空的时接口不炸() {
    let registry = PrincipalRegistry::new();
    assert!(registry.is_empty());
    assert_eq!(registry.len(), 0);
    assert_eq!(registry.iter().count(), 0);
    assert!(registry.get(PrincipalId::new(1)).is_none());
}

#[test]
fn 种类有中文标签() {
    assert_eq!(PrincipalKind::Human.label(), "人");
    assert_eq!(PrincipalKind::Ai.label(), "AI");
    assert_eq!(PrincipalKind::Program.label(), "程序");
    assert_eq!(PrincipalKind::Human.to_string(), "人");
}

#[test]
fn 主体与_id_的可读表示() {
    let principal = Principal::new(PrincipalId::new(7), PrincipalKind::Program, "抓取器");
    assert_eq!(principal.id.get(), 7);
    assert!(principal.to_string().contains("抓取器"));
    assert!(principal.to_string().contains("程序"));
    assert_eq!(PrincipalId::new(7).to_string(), "主体#7");
}
