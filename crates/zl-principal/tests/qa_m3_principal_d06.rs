#![forbid(unsafe_code)]

//! QA 独立验收（缺陷 D-06 收口）：主体身份与 ID 分配。
//!
//! 架构 §9.1 的约定：
//! - 主体 ID 在注册表内**唯一**——同一个 `PrincipalId` 至多对应一条记录；
//! - `PrincipalId::HUMAN`（0 号）是「人」的固定 ID，**重复登记视为更新**
//!   （改名字），`len()` 不增长；
//! - AI 与程序按需单调分配，**分配过的 ID 绝不复用**；
//! - 用 `Default` 构造出来的注册表与分配器，也必须**从 1 开始**分配
//!   （0 号是「人」的，不能被普通主体抢走）。
//!
//! 判据全部照架构裁定写，与实现无关；这一份与工程师自己写的
//! `qa_m3_d06_principal_id.rs` 相互独立。

use zl_principal::{PrincipalAllocator, PrincipalId, PrincipalKind, PrincipalRegistry};

#[test]
fn 重复登记人主体是更新而不是新增() {
    let mut registry = PrincipalRegistry::new();
    let first = registry.register_human("我");
    let second = registry.register_human("我改了名字");
    assert_eq!(first.id, PrincipalId::HUMAN);
    assert_eq!(second.id, PrincipalId::HUMAN);
    assert_eq!(registry.len(), 1, "重复登记不能增加主体数量");
    let found = registry.get(PrincipalId::HUMAN).expect("应当能查到人主体");
    assert_eq!(found.name, "我改了名字", "重复登记应当更新名字");
    assert_eq!(found.kind, PrincipalKind::Human);
    assert!(registry.contains(PrincipalId::HUMAN));
}

#[test]
fn 注册表里同一个_id_不会出现两次() {
    let mut registry = PrincipalRegistry::new();
    for index in 0..500 {
        registry.register(PrincipalKind::Ai, format!("主体{index}"));
    }
    registry.register_human("我");
    registry.register_human("还是我");
    let ids: Vec<u32> = registry.iter().map(|principal| principal.id.get()).collect();
    let mut sorted = ids.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), ids.len(), "同一个 ID 不能出现两次：{ids:?}");
    assert_eq!(ids.len(), 501, "500 个 AI + 1 个人");
    assert_eq!(registry.len(), 501, "重复登记人主体不能多算一条");
    assert_eq!(ids.iter().filter(|id| **id == 0).count(), 1, "0 号只能出现一次");
}

#[test]
fn 遍历顺序是稳定的() {
    let mut registry = PrincipalRegistry::new();
    registry.register(PrincipalKind::Ai, "甲");
    registry.register(PrincipalKind::Program, "乙");
    registry.register_human("我");
    let first: Vec<u32> = registry.iter().map(|principal| principal.id.get()).collect();
    let second: Vec<u32> = registry.iter().map(|principal| principal.id.get()).collect();
    assert_eq!(first, second, "两次遍历的顺序必须一致");
    assert_eq!(first.len(), 3);
}

#[test]
fn 默认构造的注册表也从_1_开始分配() {
    let mut registry = PrincipalRegistry::default();
    assert_eq!(registry.register(PrincipalKind::Ai, "甲").id, PrincipalId::new(1));
    assert_eq!(registry.register(PrincipalKind::Ai, "乙").id, PrincipalId::new(2));
}

#[test]
fn 默认构造的注册表不会把_0_号发给普通主体() {
    let mut registry = PrincipalRegistry::default();
    registry.register_human("我");
    let first = registry.register(PrincipalKind::Ai, "甲");
    assert_eq!(first.id, PrincipalId::new(1), "人占了 0 号，AI 应当拿 1 号");
    assert_ne!(first.id, PrincipalId::HUMAN, "0 号是「人」的，不能被普通主体抢走");
    assert_eq!(registry.len(), 2);
}

#[test]
fn 默认构造的分配器也从_1_开始分配() {
    let mut allocator = PrincipalAllocator::default();
    assert_eq!(allocator.peek_next(), PrincipalId::new(1), "Default 构造的分配器不能从 0 开始");
    assert_eq!(allocator.allocate(), PrincipalId::new(1));
    assert_eq!(allocator.allocate(), PrincipalId::new(2));
}
