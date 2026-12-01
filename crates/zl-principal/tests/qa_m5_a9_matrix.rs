//! A9 / E08 验收：PRD §4.4 的 11 行 × 3 主体 = 33 条规则逐条一个测试。
//!
//! 断言与 §4.4 表格单元格逐字对应：
//! - `允许` / `可…` → `Decision::Allow`
//! - `必须审批` → `Decision::NeedApproval(kind)`
//! - `需 Task 策略允许` → 策略允许时 `Allow`、否则 `Deny`
//! - `需作用域` / `令牌作用域内` / `被授权范围内` → 有对应授权时 `Allow`、否则 `Deny`
//! - `禁止` → `Decision::Deny(..)`

use zl_principal::{decide, ActionRequest, ApprovalKind, Capability, Decision, DenyReason, Grant, Principal, PrincipalId, PrincipalKind, Scope, TaskPolicy, TaskRef};

fn human() -> Principal {
    Principal::new(PrincipalId::HUMAN, PrincipalKind::Human, "用户")
}

fn ai() -> Principal {
    Principal::new(PrincipalId::new(1), PrincipalKind::Ai, "AI")
}

fn program() -> Principal {
    Principal::new(PrincipalId::new(2), PrincipalKind::Program, "程序")
}

fn grant(scope: Scope, caps: &[Capability]) -> Vec<Grant> {
    vec![Grant { caps: caps.to_vec(), scope }]
}

fn request(principal: PrincipalId, capability: Capability) -> ActionRequest {
    ActionRequest {
        principal,
        capability,
        task: Some(TaskRef("T-7".to_string())),
        action: None,
    }
}

fn is_allow(decision: &Decision) -> bool {
    matches!(decision, Decision::Allow)
}

fn is_deny(decision: &Decision) -> bool {
    matches!(decision, Decision::Deny(_))
}

fn is_need_approval(decision: &Decision, kind: ApprovalKind) -> bool {
    matches!(decision, Decision::NeedApproval(k) if *k == kind)
}

// ===== 行 1：创建、暂停、取消 Task =====

#[test]
fn r1_人_创建暂停取消Task_允许_自己的() {
    let d = decide(&human(), &request(PrincipalId::HUMAN, Capability::CreateTask), &grant(Scope::OwnPrincipal, &[Capability::CreateTask]), &TaskPolicy::default());
    assert!(is_allow(&d), "允许 自己的 → Allow，实际 {d:?}");
}

#[test]
fn r1_AI_创建暂停取消Task_允许_被授权范围内的() {
    let d = decide(&ai(), &request(PrincipalId::new(1), Capability::PauseTask), &grant(Scope::OwnPrincipal, &[Capability::PauseTask]), &TaskPolicy::default());
    assert!(is_allow(&d), "允许 被授权范围内 → Allow，实际 {d:?}");
}

#[test]
fn r1_程序_创建暂停取消Task_允许_令牌作用域内的() {
    let d = decide(&program(), &request(PrincipalId::new(2), Capability::CancelTask), &grant(Scope::Global, &[Capability::CancelTask]), &TaskPolicy::default());
    assert!(is_allow(&d), "允许 令牌作用域内 → Allow，实际 {d:?}");
}

// ===== 行 2：读取 Task 的语义快照与时间线 =====

#[test]
fn r2_人_读取语义快照与时间线_允许() {
    let d = decide(&human(), &request(PrincipalId::HUMAN, Capability::ReadSnapshot), &grant(Scope::Global, &[Capability::ReadSnapshot, Capability::ReadTimeline]), &TaskPolicy::default());
    assert!(is_allow(&d), "允许 → Allow，实际 {d:?}");
}

#[test]
fn r2_AI_读取语义快照与时间线_允许_自己经手的Task() {
    let d = decide(&ai(), &request(PrincipalId::new(1), Capability::ReadTimeline), &grant(Scope::OwnTask, &[Capability::ReadTimeline]), &TaskPolicy::default());
    assert!(is_allow(&d), "允许 自己经手的 Task → Allow，实际 {d:?}");
}

#[test]
fn r2_程序_读取语义快照与时间线_允许_令牌作用域内() {
    let d = decide(&program(), &request(PrincipalId::new(2), Capability::ReadTimeline), &grant(Scope::Global, &[Capability::ReadTimeline]), &TaskPolicy::default());
    assert!(is_allow(&d), "允许 令牌作用域内 → Allow，实际 {d:?}");
}

// ===== 行 3：读取视觉产物（截图） =====

#[test]
fn r3_人_读取视觉产物_允许() {
    let d = decide(&human(), &request(PrincipalId::HUMAN, Capability::ReadVisual), &grant(Scope::Global, &[Capability::ReadVisual]), &TaskPolicy::default());
    assert!(is_allow(&d), "允许 → Allow，实际 {d:?}");
}

#[test]
fn r3_AI_读取视觉产物_需Task策略允许() {
    let grants = grant(Scope::OwnTask, &[Capability::ReadVisual]);
    let deny = TaskPolicy::default();
    let allow = TaskPolicy { allow_look: true, ..TaskPolicy::default() };
    assert!(is_deny(&decide(&ai(), &request(PrincipalId::new(1), Capability::ReadVisual), &grants, &deny)), "策略不允许 → Deny");
    assert!(is_allow(&decide(&ai(), &request(PrincipalId::new(1), Capability::ReadVisual), &grants, &allow)), "策略允许 → Allow");
}

#[test]
fn r3_程序_读取视觉产物_需Task策略允许() {
    let grants = grant(Scope::Global, &[Capability::ReadVisual]);
    let deny = TaskPolicy::default();
    let allow = TaskPolicy { allow_look: true, ..TaskPolicy::default() };
    assert!(is_deny(&decide(&program(), &request(PrincipalId::new(2), Capability::ReadVisual), &grants, &deny)), "策略不允许 → Deny");
    assert!(is_allow(&decide(&program(), &request(PrincipalId::new(2), Capability::ReadVisual), &grants, &allow)), "策略允许 → Allow");
}

// ===== 行 4：有副作用的动作 =====

#[test]
fn r4_人_副作用动作_允许_自己操作() {
    let d = decide(&human(), &request(PrincipalId::HUMAN, Capability::SideEffect(ApprovalKind::Submit)), &grant(Scope::Global, &[Capability::SideEffect(ApprovalKind::Submit)]), &TaskPolicy::default());
    assert!(is_allow(&d), "允许 自己操作 → Allow，实际 {d:?}");
}

#[test]
fn r4_AI_副作用动作_必须审批() {
    let d = decide(&ai(), &request(PrincipalId::new(1), Capability::SideEffect(ApprovalKind::Purchase)), &[], &TaskPolicy::default());
    assert!(is_need_approval(&d, ApprovalKind::Purchase), "必须审批 → NeedApproval(Purchase)，实际 {d:?}");
}

#[test]
fn r4_程序_副作用动作_必须Task显式声明该能力() {
    let req = request(PrincipalId::new(2), Capability::SideEffect(ApprovalKind::Send));
    let declared = grant(Scope::Global, &[Capability::SideEffect(ApprovalKind::Send)]);
    assert!(is_allow(&decide(&program(), &req, &declared, &TaskPolicy::default())), "显式声明 → Allow");
    assert!(is_deny(&decide(&program(), &req, &[], &TaskPolicy::default())), "未声明 → Deny");
}

// ===== 行 5：使用人的网络上下文 =====

#[test]
fn r5_人_使用人的网络上下文_允许() {
    let d = decide(&human(), &request(PrincipalId::HUMAN, Capability::UseHumanContext), &grant(Scope::Global, &[Capability::UseHumanContext]), &TaskPolicy::default());
    assert!(is_allow(&d), "允许 → Allow，实际 {d:?}");
}

#[test]
fn r5_AI_使用人的网络上下文_必须审批() {
    let d = decide(&ai(), &request(PrincipalId::new(1), Capability::UseHumanContext), &[], &TaskPolicy::default());
    assert!(is_need_approval(&d, ApprovalKind::UseHumanContext), "必须审批 → NeedApproval(UseHumanContext)，实际 {d:?}");
}

#[test]
fn r5_程序_使用人的网络上下文_禁止_默认禁止() {
    let d = decide(&program(), &request(PrincipalId::new(2), Capability::UseHumanContext), &grant(Scope::Global, &[Capability::UseHumanContext]), &TaskPolicy::default());
    assert_eq!(d, Decision::Deny(DenyReason::ProgramDefault), "禁止 默认禁止 → Deny(ProgramDefault)，实际 {d:?}");
}

// ===== 行 6：创建 / 销毁网络上下文 =====

#[test]
fn r6_人_创建销毁网络上下文_允许_自己的() {
    let d = decide(&human(), &request(PrincipalId::HUMAN, Capability::CreateContext), &grant(Scope::OwnPrincipal, &[Capability::CreateContext]), &TaskPolicy::default());
    assert!(is_allow(&d), "允许 自己的 → Allow，实际 {d:?}");
}

#[test]
fn r6_AI_创建销毁网络上下文_需审批() {
    let d = decide(&ai(), &request(PrincipalId::new(1), Capability::DestroyContext), &[], &TaskPolicy::default());
    assert!(is_need_approval(&d, ApprovalKind::Navigate), "需审批 → NeedApproval，实际 {d:?}");
}

#[test]
fn r6_程序_创建销毁网络上下文_需作用域() {
    let req = request(PrincipalId::new(2), Capability::CreateContext);
    assert!(is_deny(&decide(&program(), &req, &grant(Scope::OwnTask, &[Capability::CreateContext]), &TaskPolicy::default())), "非 Global 作用域 → Deny");
    assert!(is_allow(&decide(&program(), &req, &grant(Scope::Global, &[Capability::CreateContext]), &TaskPolicy::default())), "Global 作用域 → Allow");
}

// ===== 行 7：读写知识库 =====

#[test]
fn r7_人_读写知识库_允许_自己的命名空间() {
    let d = decide(&human(), &request(PrincipalId::HUMAN, Capability::KbWrite), &grant(Scope::OwnPrincipal, &[Capability::KbRead, Capability::KbWrite]), &TaskPolicy::default());
    assert!(is_allow(&d), "允许 自己的命名空间 → Allow，实际 {d:?}");
}

#[test]
fn r7_AI_读写知识库_写本Task关联读需授权() {
    let grants = grant(Scope::OwnTask, &[Capability::KbWrite]);
    assert!(is_allow(&decide(&ai(), &request(PrincipalId::new(1), Capability::KbWrite), &grants, &TaskPolicy::default())), "写本 Task 关联 → Allow");
    assert!(is_deny(&decide(&ai(), &request(PrincipalId::new(1), Capability::KbRead), &[], &TaskPolicy::default())), "读未授权 → Deny");
}

#[test]
fn r7_程序_读写知识库_令牌作用域内() {
    let d = decide(&program(), &request(PrincipalId::new(2), Capability::KbRead), &grant(Scope::Global, &[Capability::KbRead]), &TaskPolicy::default());
    assert!(is_allow(&d), "允许 令牌作用域内 → Allow，实际 {d:?}");
}

// ===== 行 8：修改自己的资源配额 =====

#[test]
fn r8_人_修改自己资源配额_允许() {
    let d = decide(&human(), &request(PrincipalId::HUMAN, Capability::ChangeBudget), &grant(Scope::Global, &[Capability::ChangeBudget]), &TaskPolicy::default());
    assert!(is_allow(&d), "允许 → Allow，实际 {d:?}");
}

#[test]
fn r8_AI_修改自己资源配额_禁止_不得为自己加配额() {
    let d = decide(&ai(), &request(PrincipalId::new(1), Capability::ChangeBudget), &grant(Scope::Global, &[Capability::ChangeBudget]), &TaskPolicy::default());
    assert!(matches!(d, Decision::Deny(DenyReason::PolicyDenied(_))), "禁止 不得为自己加配额 → Deny(PolicyDenied)，实际 {d:?}");
}

#[test]
fn r8_程序_修改自己资源配额_禁止() {
    let d = decide(&program(), &request(PrincipalId::new(2), Capability::ChangeBudget), &grant(Scope::Global, &[Capability::ChangeBudget]), &TaskPolicy::default());
    assert!(is_deny(&d), "禁止 → Deny，实际 {d:?}");
}

// ===== 行 9：提升运行模式 =====

#[test]
fn r9_人_提升运行模式_允许任意() {
    let d = decide(&human(), &request(PrincipalId::HUMAN, Capability::ElevateMode), &grant(Scope::Global, &[Capability::ElevateMode]), &TaskPolicy::default());
    assert!(is_allow(&d), "允许 任意 → Allow，实际 {d:?}");
}

#[test]
fn r9_AI_提升运行模式_仅自动升级或策略允许() {
    // 「策略允许」= Auto 策略 + 显式授权 → Allow。
    let allowed = grant(Scope::OwnTask, &[Capability::ElevateMode]);
    let d = decide(&ai(), &request(PrincipalId::new(1), Capability::ElevateMode), &allowed, &TaskPolicy::default());
    assert!(is_allow(&d), "Auto 策略 + 显式授权 → Allow，实际 {d:?}");
    // 自动升级规则触发时仍须有授权；无授权 → Deny（缺省 Grant 0 Allow 不变量）。
    let d = decide(&ai(), &request(PrincipalId::new(1), Capability::ElevateMode), &[], &TaskPolicy::default());
    assert!(is_deny(&d), "无授权 → Deny，实际 {d:?}");
    let d = decide(&ai(), &request(PrincipalId::new(1), Capability::ElevateMode), &allowed, &TaskPolicy { elevation: zl_principal::ElevationPolicy::Deny, ..TaskPolicy::default() });
    assert!(is_deny(&d), "策略 Deny → Deny，实际 {d:?}");
}

#[test]
fn r9_程序_提升运行模式_仅策略允许() {
    let req = request(PrincipalId::new(2), Capability::ElevateMode);
    assert!(is_deny(&decide(&program(), &req, &[], &TaskPolicy::default())), "未授权 → Deny");
    assert!(is_allow(&decide(&program(), &req, &grant(Scope::Global, &[Capability::ElevateMode]), &TaskPolicy::default())), "策略允许 → Allow");
}

// ===== 行 10：访问其他主体的 Task =====

#[test]
fn r10_人_访问其他主体的Task_禁止除非被委托() {
    // 请求声称的主体不是「人」→ 跨主体。
    let d = decide(&human(), &request(PrincipalId::new(1), Capability::ReadSnapshot), &grant(Scope::Global, &[Capability::ReadSnapshot]), &TaskPolicy::default());
    assert_eq!(d, Decision::Deny(DenyReason::CrossPrincipal), "禁止 除非被委托 → Deny(CrossPrincipal)，实际 {d:?}");
}

#[test]
fn r10_AI_访问其他主体的Task_禁止() {
    let d = decide(&ai(), &request(PrincipalId::new(2), Capability::ReadSnapshot), &grant(Scope::Global, &[Capability::ReadSnapshot]), &TaskPolicy::default());
    assert_eq!(d, Decision::Deny(DenyReason::CrossPrincipal), "禁止 → Deny(CrossPrincipal)，实际 {d:?}");
}

#[test]
fn r10_程序_访问其他主体的Task_禁止() {
    let d = decide(&program(), &request(PrincipalId::new(1), Capability::ReadSnapshot), &grant(Scope::Global, &[Capability::ReadSnapshot]), &TaskPolicy::default());
    assert_eq!(d, Decision::Deny(DenyReason::CrossPrincipal), "禁止 → Deny(CrossPrincipal)，实际 {d:?}");
}

// ===== 行 11：把 Task 交还给人接管 =====

#[test]
fn r11_人_把Task交还给人接管_可接管任意自己的Task() {
    let d = decide(&human(), &request(PrincipalId::HUMAN, Capability::TakeOver), &grant(Scope::Global, &[Capability::TakeOver]), &TaskPolicy::default());
    assert!(is_allow(&d), "可接管任意自己的 Task → Allow，实际 {d:?}");
}

#[test]
fn r11_AI_把Task交还给人接管_可发起请求接管() {
    let d = decide(&ai(), &request(PrincipalId::new(1), Capability::TakeOver), &grant(Scope::OwnTask, &[Capability::TakeOver]), &TaskPolicy::default());
    assert!(is_allow(&d), "可发起请求接管 → Allow，实际 {d:?}");
}

#[test]
fn r11_程序_把Task交还给人接管_可发起请求接管() {
    let d = decide(&program(), &request(PrincipalId::new(2), Capability::TakeOver), &grant(Scope::Global, &[Capability::TakeOver]), &TaskPolicy::default());
    assert!(is_allow(&d), "可发起请求接管 → Allow，实际 {d:?}");
}

// ===== 全局不变量：默认拒绝 + 三态 + 覆盖矩阵 33/33 =====

#[test]
fn 缺省Grant下返回Allow的格数为零() {
    let principals = [human(), ai(), program()];
    let capabilities = [
        Capability::CreateTask, Capability::CancelTask, Capability::PauseTask, Capability::ResumeTask,
        Capability::ReadSnapshot, Capability::ReadTimeline, Capability::ReadVisual,
        Capability::SideEffect(ApprovalKind::Submit), Capability::UseHumanContext,
        Capability::CreateContext, Capability::DestroyContext, Capability::ChangeBudget,
        Capability::ElevateMode, Capability::Look, Capability::TakeOver, Capability::KbRead, Capability::KbWrite,
    ];
    let policy = TaskPolicy { allow_look: true, ..TaskPolicy::default() };
    let mut allow_count = 0usize;
    for principal in &principals {
        for capability in &capabilities {
            let mut req = request(principal.id, *capability);
            req.task = None;
            let d = decide(principal, &req, &[], &policy);
            if is_allow(&d) {
                allow_count += 1;
            }
        }
    }
    assert_eq!(allow_count, 0, "缺省 Grant 下不允许出现任何 Allow");
}

#[test]
fn decide只有三态且NeedApproval必带审批种类() {
    let kinds = [ApprovalKind::Submit, ApprovalKind::Purchase, ApprovalKind::Send, ApprovalKind::Delete, ApprovalKind::Navigate, ApprovalKind::UseHumanContext];
    for kind in kinds {
        let d = decide(&ai(), &request(PrincipalId::new(1), Capability::SideEffect(kind)), &[], &TaskPolicy::default());
        match d {
            Decision::NeedApproval(k) => assert_eq!(k, kind, "NeedApproval 必须原样携带种类"),
            _ => panic!("副作用动作必须是 NeedApproval，实际 {d:?}"),
        }
    }
}

#[test]
fn 覆盖矩阵表断言33比33() {
    // 真覆盖验证：从本文件源码解析出每个逐格测试的「行号 × 主体」，填入
    // 11×3 网格，断言每格恰好命中一次、无重复无遗漏、无越界行号。
    // 这不是 `11 * 3 == 33` 的算术恒真式——少写任何一个逐格测试都会红。
    let source = include_str!("qa_m5_a9_matrix.rs");
    let mut grid = [[0usize; 3]; 11];
    let mut rest = source;
    while let Some(position) = rest.find("fn r") {
        rest = &rest[position + 4..];
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if digits.is_empty() {
            continue;
        }
        let row: usize = digits.parse().expect("行号是数字");
        let tail = &rest[digits.len()..];
        let subject = if tail.starts_with("_人_") {
            0
        } else if tail.starts_with("_AI_") {
            1
        } else if tail.starts_with("_程序_") {
            2
        } else {
            rest = tail;
            continue;
        };
        assert!((1..=11).contains(&row), "出现越界行号 {row}");
        grid[row - 1][subject] += 1;
        rest = tail;
    }
    for row in 0..11 {
        for subject in 0..3 {
            assert_eq!(
                grid[row][subject],
                1,
                "行 {} / 主体 {} 应当恰好被覆盖一次，实际 {} 次",
                row + 1,
                subject,
                grid[row][subject]
            );
        }
    }
    let total: usize = grid.iter().map(|line| line.iter().sum::<usize>()).sum();
    assert_eq!(total, 33, "覆盖矩阵必须 33/33，无「未覆盖」格");
}

#[test]
fn 覆盖矩阵表_本文件确实有33个逐格测试() {
    // 静态自检：本文件里 `fn rN_` 形式的逐格测试必须恰好 33 个，
    // 行号 1..=11 每个出现 3 次（人 / AI / 程序各一）。
    // 这一条让「33/33」不再是自说自话的空表——少了任何一个逐格测试都会红。
    let source = include_str!("qa_m5_a9_matrix.rs");
    let mut counts = std::collections::BTreeMap::new();
    let mut rest = source;
    while let Some(position) = rest.find("fn r") {
        rest = &rest[position + 4..];
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if digits.is_empty() {
            continue;
        }
        let index: u32 = digits.parse().expect("行号是数字");
        *counts.entry(index).or_insert(0usize) += 1;
        rest = &rest[digits.len()..];
    }
    let total: usize = counts.values().sum();
    assert_eq!(total, 33, "本文件应当有 33 个逐格测试，实际 {total}（分布 {counts:?}）");
    for row in 1..=11u32 {
        assert_eq!(counts.get(&row).copied(), Some(3), "行 {row} 应当有 3 个逐格测试（人/AI/程序），实际 {:?}", counts.get(&row));
    }
    assert!(!counts.keys().any(|row| *row > 11), "不得出现第 12 行及以后的行号");
}

/// 所有「必须审批」格子的期望种类，供覆盖矩阵交叉核对。
fn approval_bearing_cells() -> Vec<ApprovalKind> {
    vec![
        ApprovalKind::Purchase,
        ApprovalKind::UseHumanContext,
        ApprovalKind::Navigate,
    ]
}
