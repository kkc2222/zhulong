#![forbid(unsafe_code)]

//! QA 独立验收（缺陷 D-06 收口）：主体唯一性对绑定策略的影响。
//!
//! 架构 §9.1 的约定：主体 ID 在注册表内唯一，0 号固定是人；
//! 架构 §9.1 的验收口径：**重复登记人主体之后，`check_bind` 仍判为「同主体」**。
//!
//! 这一份放在 `zl-netctx` 里，因为它同时要用到 `zl_principal`（主体表）
//! 和 `zl_netctx`（上下文注册表与绑定策略）——依赖方向是单向的
//! （`zl-netctx → zl-principal`），不构成环。

use zl_netctx::{
    check_bind, ApprovalKind, BindError, ContextPolicy, NetworkContextRegistry, TaskPolicy,
};
use zl_principal::{PrincipalKind, PrincipalRegistry};

#[test]
fn 重复登记人主体之后_同主体绑定仍然放行() {
    let mut principals = PrincipalRegistry::new();
    let human = principals.register_human("我");
    // 重复登记：按裁定是「更新」，不新增主体。
    let human_again = principals.register_human("还是我");
    assert_eq!(principals.len(), 1, "重复登记不能增加主体数量");
    assert_eq!(human.id, human_again.id);

    let mut registry = NetworkContextRegistry::new();
    registry.register_principal(&human);
    let id = registry.create(&human, "默认", ContextPolicy::default()).expect("应当能创建");

    // 重复登记之后，仍然判为「同主体」→ 放行。
    assert!(
        check_bind(&registry, &human_again, id, &TaskPolicy::default()).is_ok(),
        "同主体应当放行"
    );
}

#[test]
fn 重复登记人主体不会把_ai_变成同主体() {
    let mut principals = PrincipalRegistry::new();
    let human = principals.register_human("我");
    principals.register_human("还是我");
    let ai = principals.register(PrincipalKind::Ai, "助手");

    let mut registry = NetworkContextRegistry::new();
    registry.register_principal(&human);
    let id = registry.create(&human, "默认", ContextPolicy::default()).expect("应当能创建");

    // AI 绑人的上下文仍然要审批——重复登记人主体不能把别的主体「洗白」。
    let error = check_bind(&registry, &ai, id, &TaskPolicy::default()).unwrap_err();
    assert_eq!(error, BindError::NeedsApproval(ApprovalKind::UseHumanContext));
}
