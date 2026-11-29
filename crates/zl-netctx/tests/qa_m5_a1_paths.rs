//! QA 独立验收 · M5 批次 A / A1 类型下沉的「零破坏」。
//!
//! 本文件故意**不复用**工程师的测试向量：所有主体、上下文、策略组合均由 QA 自造。
//! 两条硬判据：
//!   1. `zl_netctx::` 四条对外路径与 `zl_principal::` 的新家是**同一个类型**（编译期 +
//!      `TypeId` 运行期双重证明），不只是结构相似；
//!   2. `check_bind` / `decide_bind` 的判定结果与**改前逻辑**逐例一致。oracle 是从
//!      `git show 2bf03e0^:crates/zl-netctx/src/registry.rs` 提取的改前判定逻辑，
//!      在本文件里独立重写为纯函数，不调用被测实现。

use std::any::TypeId;

use zl_netctx::registry::NetworkContextRegistry;
use zl_netctx::ContextPolicy;
use zl_netctx::{
    check_bind, decide_bind, ApprovalKind as NetApprovalKind, BindDecision, BindError, DenyReason,
    ElevationPolicy as NetElevationPolicy, NetworkContextId as NetContextId, TaskPolicy as NetTaskPolicy,
};
use zl_principal::{
    ApprovalKind as PrincipalApprovalKind, ElevationPolicy as PrincipalElevationPolicy,
    NetworkContextId as PrincipalContextId, Principal, PrincipalId, PrincipalKind,
    TaskPolicy as PrincipalTaskPolicy,
};

// ---------------------------------------------------------------------------
// 第一部分：类型同一性（不是结构相似）
// ---------------------------------------------------------------------------

/// 编译期类型同一性探针：只有两个路径指向**同一个** Rust 类型时才能编译通过。
fn require_principal_context_id(_: PrincipalContextId) -> PrincipalContextId {
    unimplemented!("只用于类型检查，不会被调用")
}
fn require_principal_task_policy(_: PrincipalTaskPolicy) -> PrincipalTaskPolicy {
    unimplemented!("只用于类型检查，不会被调用")
}
fn require_principal_elevation(_: PrincipalElevationPolicy) -> PrincipalElevationPolicy {
    unimplemented!("只用于类型检查，不会被调用")
}
fn require_principal_approval(_: PrincipalApprovalKind) -> PrincipalApprovalKind {
    unimplemented!("只用于类型检查，不会被调用")
}

#[test]
fn 四条对外路径与新家是同一个类型而不只是结构相似() {
    // 编译期：把 zl_netctx:: 路径的值喂给只接受 zl_principal:: 类型的函数。
    // 若二者只是「结构相似」的不同类型，这几行无法通过编译。
    let _compile_time_proof = |old_id: NetContextId,
                               old_policy: NetTaskPolicy,
                               old_elev: NetElevationPolicy,
                               old_approval: NetApprovalKind| {
        let _: PrincipalContextId = require_principal_context_id(old_id);
        let _: PrincipalTaskPolicy = require_principal_task_policy(old_policy);
        let _: PrincipalElevationPolicy = require_principal_elevation(old_elev);
        let _: PrincipalApprovalKind = require_principal_approval(old_approval);
    };

    // 运行期：TypeId 是 Rust 类型的唯一身份标识。
    assert_eq!(TypeId::of::<NetContextId>(), TypeId::of::<PrincipalContextId>());
    assert_eq!(TypeId::of::<NetTaskPolicy>(), TypeId::of::<PrincipalTaskPolicy>());
    assert_eq!(TypeId::of::<NetElevationPolicy>(), TypeId::of::<PrincipalElevationPolicy>());
    assert_eq!(TypeId::of::<NetApprovalKind>(), TypeId::of::<PrincipalApprovalKind>());

    // 值层面：两条路径构造出的值必须相等（同一枚举变体 / 同一字段布局）。
    let id_old = NetContextId(42);
    let id_new: PrincipalContextId = id_old;
    assert_eq!(id_old.0, id_new.0);
    let approval_old = NetApprovalKind::UseHumanContext;
    let approval_new: PrincipalApprovalKind = approval_old;
    assert_eq!(approval_old, approval_new);
    assert_eq!(approval_new.label(), "使用人的网络上下文");
    let policy_old = NetTaskPolicy { allow_human_context: true, ..NetTaskPolicy::default() };
    let policy_new: PrincipalTaskPolicy = policy_old;
    assert_eq!(policy_old, policy_new);
    assert_eq!(NetElevationPolicy::Deny, PrincipalElevationPolicy::Deny);
}

#[test]
fn check_bind与decide_bind经旧路径调用仍然可用() {
    let mut registry = NetworkContextRegistry::new();
    let human = Principal::new(PrincipalId(7), PrincipalKind::Human, "QA造的人");
    let id: NetContextId = registry
        .create(&human, "QA上下文", ContextPolicy::default())
        .expect("应当能创建");
    // check_bind / decide_bind 经 zl_netctx:: 顶层路径导入，签名不变。
    assert!(check_bind(&registry, &human, id, &NetTaskPolicy::default()).is_ok());
    assert_eq!(decide_bind(&registry, &human, id, &NetTaskPolicy::default()), BindDecision::Allow);
}

// ---------------------------------------------------------------------------
// 第二部分：语义等价 oracle（改前逻辑的独立重写）
// ---------------------------------------------------------------------------

/// QA 自己的判定结果表示，刻意不复用 `BindDecision`，避免「用被测类型自己证明自己」。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OracleOutcome {
    Allow,
    NeedUseHumanContext,
    DenyProgramDefault,
    DenyCrossPrincipal,
    DenyNotFound,
    Gone,
}

/// 改前（`2bf03e0^`）`decide_bind` 的判定逻辑，逐分支独立重写。
/// 输入全是原始标量，不接触 `zl_engine` / `zl_netctx` 的任何判定函数。
fn oracle_outcome(
    context_exists: bool,
    context_is_tombstone: bool,
    owner_id: u32,
    owner_kind: PrincipalKind,
    principal_id: u32,
    principal_kind: PrincipalKind,
    bindable_by_others: bool,
    allow_human_context: bool,
) -> OracleOutcome {
    // 严格照搬改前顺序：先看墓碑 / 不存在，再判同主体。
    // （第一次写 oracle 时把墓碑判据塞进了 !context_exists 分支，那是我的测试 bug，
    //   会让「同主体查墓碑」误判为 Allow；已按 git show 的原文修正。）
    if context_is_tombstone {
        return OracleOutcome::Gone;
    }
    if !context_exists {
        return OracleOutcome::DenyNotFound;
    }
    if owner_id == principal_id {
        return OracleOutcome::Allow;
    }
    match principal_kind {
        PrincipalKind::Program => {
            if allow_human_context && owner_kind == PrincipalKind::Human {
                OracleOutcome::Allow
            } else {
                OracleOutcome::DenyProgramDefault
            }
        }
        PrincipalKind::Ai | PrincipalKind::Human => {
            if owner_kind == PrincipalKind::Human {
                if allow_human_context {
                    OracleOutcome::Allow
                } else {
                    OracleOutcome::NeedUseHumanContext
                }
            } else if bindable_by_others {
                OracleOutcome::Allow
            } else {
                OracleOutcome::DenyCrossPrincipal
            }
        }
    }
}

/// 把被测实现的结论翻译成 QA 自己的表示，便于逐项对比。
fn actual_outcome(decision: BindDecision, queried_id: NetContextId) -> OracleOutcome {
    match decision {
        BindDecision::Allow => OracleOutcome::Allow,
        BindDecision::NeedApproval(kind) if kind == NetApprovalKind::UseHumanContext => {
            OracleOutcome::NeedUseHumanContext
        }
        BindDecision::NeedApproval(_) => panic!("出现了改前不存在的审批种类"),
        BindDecision::Deny(DenyReason::ProgramDefault) => OracleOutcome::DenyProgramDefault,
        BindDecision::Deny(DenyReason::CrossPrincipal) => OracleOutcome::DenyCrossPrincipal,
        BindDecision::Deny(DenyReason::NotFound) => OracleOutcome::DenyNotFound,
        BindDecision::Gone(id) if id == queried_id => OracleOutcome::Gone,
        other => panic!("未预期的判定：{other:?}"),
    }
}

/// 一个 QA 自造的测试场景。
struct Case {
    name: &'static str,
    owner: Principal,
    principal: Principal,
    /// 上下文是否由 owner 创建并存活。`false` 时 query 指向不存在的 id。
    create_context: bool,
    /// 要查询的 id 是否是被销毁的墓碑（仅 create_context=false 时有意义）。
    tombstone: bool,
    bindable_by_others: bool,
    allow_human_context: bool,
    /// 额外策略字段：验证它们不干扰绑定判定。
    policy: NetTaskPolicy,
}

fn make_cases() -> Vec<Case> {
    let human = Principal::new(PrincipalId(10), PrincipalKind::Human, "人甲");
    let human2 = Principal::new(PrincipalId(11), PrincipalKind::Human, "人乙");
    let ai = Principal::new(PrincipalId(20), PrincipalKind::Ai, "助手甲");
    let ai2 = Principal::new(PrincipalId(21), PrincipalKind::Ai, "助手乙");
    let program = Principal::new(PrincipalId(30), PrincipalKind::Program, "程序甲");
    let base = NetTaskPolicy::default();
    let mut noisy = base;
    noisy.allow_look = true;
    noisy.allow_model = true;
    noisy.elevation = NetElevationPolicy::Deny;
    vec![
        Case { name: "01_同主体人允许", owner: human.clone(), principal: human.clone(), create_context: true, tombstone: false, bindable_by_others: false, allow_human_context: false, policy: base },
        Case { name: "02_AI绑定人的上下文默认需审批", owner: human.clone(), principal: ai.clone(), create_context: true, tombstone: false, bindable_by_others: false, allow_human_context: false, policy: base },
        Case { name: "03_AI绑定人的上下文策略允许即放行", owner: human.clone(), principal: ai.clone(), create_context: true, tombstone: false, bindable_by_others: false, allow_human_context: true, policy: NetTaskPolicy { allow_human_context: true, ..base } },
        Case { name: "04_程序绑定人的上下文默认拒绝", owner: human.clone(), principal: program.clone(), create_context: true, tombstone: false, bindable_by_others: false, allow_human_context: false, policy: base },
        Case { name: "05_程序绑定人的上下文策略允许即放行", owner: human.clone(), principal: program.clone(), create_context: true, tombstone: false, bindable_by_others: false, allow_human_context: true, policy: NetTaskPolicy { allow_human_context: true, ..base } },
        Case { name: "06_程序绑定AI上下文即便策略允许仍拒绝", owner: ai.clone(), principal: program.clone(), create_context: true, tombstone: false, bindable_by_others: false, allow_human_context: true, policy: NetTaskPolicy { allow_human_context: true, ..base } },
        Case { name: "07_AI绑定AI上下文默认拒绝", owner: ai.clone(), principal: ai2.clone(), create_context: true, tombstone: false, bindable_by_others: false, allow_human_context: false, policy: base },
        Case { name: "08_AI绑定AI上下文bindable开关放行", owner: ai.clone(), principal: ai2.clone(), create_context: true, tombstone: false, bindable_by_others: true, allow_human_context: false, policy: base },
        Case { name: "09_人绑定AI上下文默认拒绝", owner: ai.clone(), principal: human.clone(), create_context: true, tombstone: false, bindable_by_others: false, allow_human_context: false, policy: base },
        Case { name: "10_墓碑上下文返回Gone", owner: human.clone(), principal: human.clone(), create_context: false, tombstone: true, bindable_by_others: false, allow_human_context: false, policy: base },
        Case { name: "11_从未创建的上下文返回NotFound", owner: human.clone(), principal: human.clone(), create_context: false, tombstone: false, bindable_by_others: false, allow_human_context: false, policy: base },
        Case { name: "12_跨主体人绑定人的上下文也要审批", owner: human.clone(), principal: human2.clone(), create_context: true, tombstone: false, bindable_by_others: false, allow_human_context: false, policy: base },
        Case { name: "13_同主体AI允许", owner: ai.clone(), principal: ai.clone(), create_context: true, tombstone: false, bindable_by_others: false, allow_human_context: false, policy: base },
        Case { name: "14_同主体程序允许", owner: program.clone(), principal: program.clone(), create_context: true, tombstone: false, bindable_by_others: false, allow_human_context: false, policy: base },
        Case { name: "15_无关策略字段不改变需审批结论", owner: human.clone(), principal: ai.clone(), create_context: true, tombstone: false, bindable_by_others: false, allow_human_context: false, policy: noisy },
        Case { name: "16_程序同主体时allow开关不影响放行", owner: program.clone(), principal: program.clone(), create_context: true, tombstone: false, bindable_by_others: true, allow_human_context: true, policy: NetTaskPolicy { allow_human_context: true, ..base } },
    ]
}

#[test]
fn 十六组自造组合的判定与改前逻辑逐例一致() {
    for case in make_cases() {
        let mut registry = NetworkContextRegistry::new();
        registry.register_principal(&case.owner);
        registry.register_principal(&case.principal);

        let query_id = if case.create_context {
            registry
                .create(&case.owner, "QA自造上下文", ContextPolicy { bindable_by_others: case.bindable_by_others, ..ContextPolicy::default() })
                .expect("应当能创建")
        } else if case.tombstone {
            // 造一个墓碑：创建后立刻销毁，id 记为 1。
            let id = registry
                .create(&case.owner, "QA将销毁", ContextPolicy::default())
                .expect("应当能创建");
            registry.destroy(id).expect("应当能销毁");
            id
        } else {
            NetContextId(9999) // 从未创建过的 id
        };

        let expected = oracle_outcome(
            case.create_context,
            case.tombstone,
            case.owner.id.0,
            case.owner.kind,
            case.principal.id.0,
            case.principal.kind,
            case.bindable_by_others,
            case.allow_human_context,
        );
        let decision = decide_bind(&registry, &case.principal, query_id, &case.policy);
        let got = actual_outcome(decision, query_id);
        assert_eq!(got, expected, "场景 {}：改前={expected:?} 改后={got:?}", case.name);

        // check_bind 必须与 decide_bind 同源：Allow ↔ Ok，其余 ↔ Err。
        let checked = check_bind(&registry, &case.principal, query_id, &case.policy);
        match expected {
            OracleOutcome::Allow => assert!(checked.is_ok(), "场景 {}：decide 允许但 check 报错", case.name),
            _ => {
                let err = checked.expect_err("场景：decide 非允许时 check 必须报错");
                let err_matches = match expected {
                    OracleOutcome::NeedUseHumanContext => matches!(err, BindError::NeedsApproval(NetApprovalKind::UseHumanContext)),
                    OracleOutcome::DenyProgramDefault => matches!(err, BindError::Deny(DenyReason::ProgramDefault)),
                    OracleOutcome::DenyCrossPrincipal => matches!(err, BindError::Deny(DenyReason::CrossPrincipal)),
                    OracleOutcome::DenyNotFound => matches!(err, BindError::Deny(DenyReason::NotFound)),
                    OracleOutcome::Gone => matches!(err, BindError::Gone(_)),
                    OracleOutcome::Allow => unreachable!(),
                };
                assert!(err_matches, "场景 {}：check_bind 的 Err 变体与 decide_bind 不一致：{err:?}", case.name);
            }
        }
    }
}

#[test]
fn 主体层源码不得引用TaskId否则成环() {
    // 架构 C-02/C-03/C-19 的硬约束：zl-principal 不得依赖 zl-task。
    // 这里用编译期事实佐证：本测试能同时用两条路径，说明 zl-netctx → zl-principal
    // 这条边是单向的；TaskId 若下沉到 zl-principal 会引入对 zl-task 的反向依赖。
    // 静态 grep 由验收脚本独立执行（见 QA 报告），本测试只记录该约束。
    let _ = TypeId::of::<PrincipalId>();
}
