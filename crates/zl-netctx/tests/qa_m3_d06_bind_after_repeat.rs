//! 验收 D-06 的跨 crate 行为：重复登记「人」主体之后，
//! 网络上下文的绑定判定仍然是「同主体」。
//!
//! 依据：架构 §9.1「主体 ID 的唯一性约定」——`PrincipalId::HUMAN`（0 号）
//! 是「人」的固定 ID，重复登记**视为更新**（只改名字）。上下文归属的是
//! **主体 ID**，所以名字换了、ID 没变，绑定结论就不该跟着变。
//!
//! 期望：重复 `register_human()` 之后 `len()` 不变、ID 仍为 0、名字被更新，
//! 而且 `check_bind` 仍然判为「同主体」（允许绑定）。

use zl_netctx::context::ContextPolicy;
use zl_netctx::registry::{check_bind, NetworkContextRegistry, TaskPolicy};
use zl_principal::{PrincipalId, PrincipalKind, PrincipalRegistry};

#[test]
fn 重复登记人主体后绑定仍然是同主体() {
    let mut principals = PrincipalRegistry::new();
    principals.register_human("我");
    let human = principals.get(PrincipalId::HUMAN).expect("应当能查到人主体").clone();

    let mut registry = NetworkContextRegistry::new();
    let id = registry
        .create(&human, "浏览", ContextPolicy::default())
        .expect("应当能创建上下文");

    // 再登记一次人主体（只是改了名字）。
    principals.register_human("还是我");
    assert_eq!(principals.len(), 1, "重复登记不增加主体");
    let human = principals.get(PrincipalId::HUMAN).expect("应当能查到人主体").clone();
    assert_eq!(human.name, "还是我", "名字应当被更新");
    assert_eq!(human.id, PrincipalId::HUMAN, "ID 不能变");

    // 绑定结论不变：同一个主体 → 允许。
    let policy = TaskPolicy::default();
    assert!(
        check_bind(&registry, &human, id, &policy).is_ok(),
        "同主体应当允许绑定"
    );
}

#[test]
fn 人主体登记多次_ai_的_id_仍然从一开始分配() {
    let mut principals = PrincipalRegistry::new();
    principals.register_human("我");
    principals.register_human("还是我");
    let ai = principals.register(PrincipalKind::Ai, "甲");
    assert_eq!(ai.id, PrincipalId::new(1), "重复登记人主体不该影响 ID 分配");
}
