//! 验收 D-06：主体注册表里的 ID 必须唯一。
//!
//! 缺陷现象：`PrincipalRegistry` 内部是 `Vec` + `iter().find()`，
//! `register_human()` 每次都往表头插一条，于是同一个 0 号 ID 会有多条记录：
//! 两次 `register_human` 之后 `len() == 2`，而 `get(HUMAN)` 只拿到第一条。
//!
//! 期望：
//!
//! - 注册表内 ID 唯一——同一个 ID 不可能查到两条主体；
//! - `PrincipalId::HUMAN`（0 号）是「人」的固定 ID，而「人」是唯一的主体，
//!   所以重复登记人主体视为**更新名字**，主体数量不变。

use zl_principal::{PrincipalId, PrincipalKind, PrincipalRegistry};

#[test]
fn 重复登记人主体是更新而不是新增() {
    let mut registry = PrincipalRegistry::new();
    registry.register_human("我");
    registry.register_human("也是我");

    assert_eq!(registry.len(), 1, "「人」是唯一的主体，重复登记不增加条目");
    let human = registry.get(PrincipalId::HUMAN).expect("应当能查到人主体");
    assert_eq!(human.name, "也是我", "名字应当被更新成后登记的那个");
    assert_eq!(human.kind, PrincipalKind::Human);
    assert_eq!(human.id, PrincipalId::HUMAN);
}

#[test]
fn 反复登记人主体_注册表里也只有一条() {
    let mut registry = PrincipalRegistry::new();
    for index in 0..20 {
        registry.register_human(format!("第{index}次"));
    }
    assert_eq!(registry.len(), 1);
    let ids: Vec<PrincipalId> = registry.iter().map(|principal| principal.id).collect();
    assert_eq!(ids, vec![PrincipalId::HUMAN], "只能遍历到一条：{ids:?}");
}

#[test]
fn 注册表里不会有两条_id_相同的主体() {
    let mut registry = PrincipalRegistry::new();
    registry.register_human("我");
    for index in 0..50 {
        registry.register(PrincipalKind::Ai, format!("甲{index}"));
    }
    // 再登记一次人主体，也不该多出一条。
    registry.register_human("还是我");

    assert_eq!(registry.len(), 51, "1 个人 + 50 个 AI");
    let mut ids: Vec<PrincipalId> = registry.iter().map(|principal| principal.id).collect();
    let count = ids.len();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), count, "注册表里不能有重复的 ID");
}

#[test]
fn 人主体固定排在最前面() {
    let mut registry = PrincipalRegistry::new();
    registry.register(PrincipalKind::Ai, "甲");
    registry.register(PrincipalKind::Program, "乙");
    registry.register_human("我");

    let ids: Vec<PrincipalId> = registry.iter().map(|principal| principal.id).collect();
    assert_eq!(ids[0], PrincipalId::HUMAN, "人主体应当排在最前面：{ids:?}");
    assert_eq!(ids.len(), 3);
}

#[test]
fn 普通分配出来的_id_依然单调且不重复() {
    let mut registry = PrincipalRegistry::new();
    registry.register_human("我");
    let mut previous = 0u32;
    for index in 0..100 {
        let id = registry.register(PrincipalKind::Program, format!("程序{index}")).id;
        assert!(id.get() > previous, "ID 必须严格递增：{previous} → {id}");
        assert_ne!(id, PrincipalId::HUMAN, "0 号是人的固定 ID，不能分给程序");
        previous = id.get();
    }
}

#[test]
fn 默认构造的注册表也从_1_开始分配() {
    // `Default` 与 `new` 必须一致：否则 0 号会分给普通主体，与「人」撞 ID。
    let mut registry = PrincipalRegistry::default();
    assert_eq!(registry.register(PrincipalKind::Ai, "甲").id, PrincipalId::new(1));
    registry.register_human("我");
    assert_eq!(registry.len(), 2);
    assert!(registry.get(PrincipalId::HUMAN).is_some());
}
