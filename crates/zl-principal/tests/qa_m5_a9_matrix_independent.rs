//! A9 / E08 **独立**验收：PRD §4.4「执行主体：权限与能力差异」的
//! **11 行 × 3 主体 = 33 条规则**，逐条一个测试。
//!
//! # 独立性声明
//!
//! 本文件与工程师交付的 `crates/zl-principal/tests/qa_m5_a9_matrix.rs` **没有任何
//! 共享代码**：期望值表在本文件内**从 `docs/01-prd.md` §4.4 逐字抄写**，
//! 不抄工程师的表。
//!
//! PRD §4.4 的原文表格（逐字）：
//!
//! ```text
//! | 能力 | 人 | AI agent | 程序 |
//! | 创建、暂停、取消 Task | ✅ 自己的 | ✅ 被授权范围内的 | ✅ 令牌作用域内的 |
//! | 读取 Task 的语义快照与时间线 | ✅ | ✅ 自己经手的 Task | ✅ 令牌作用域内 |
//! | 读取视觉产物（截图） | ✅ | 需 Task 策略允许 | 需 Task 策略允许 |
//! | 有副作用的动作（提交表单、下单、发送、删除） | ✅ 自己操作 | **必须审批**（除非人预先授权到站点 + 动作类型） | 必须 Task 显式声明该能力 |
//! | 使用人的网络上下文（含登录态） | ✅ | **必须审批**；默认拿到独立的新上下文 | ❌ 默认禁止 |
//! | 创建 / 销毁网络上下文 | ✅ 自己的 | 需审批 | 需作用域 |
//! | 读写知识库 | ✅ 自己的命名空间 | 写：本 Task 关联的命名空间；读：需授权 | 令牌作用域内 |
//! | 修改自己的资源配额 | ✅ | ❌ **不得为自己加配额** | ❌ |
//! | 提升运行模式（§5.3） | ✅ 任意 | 仅自动升级（规则触发）或策略允许 | 仅策略允许 |
//! | 访问其他主体的 Task | ❌（除非被委托） | ❌ | ❌ |
//! | 把 Task 交还给人接管 | 可接管任意自己的 Task | 可发起"请求接管" | 可发起"请求接管" |
//! ```
//!
//! # 单元格 → 结论的映射口径
//!
//! 依据 M5 PRD 的验收标准 P-01：
//! `✅` → 允许、`❌` → 拒绝、`必须审批` → `NeedApproval`、
//! `需作用域` / `需授权` → `Deny` 或 `NeedApproval`，**逐格写明**。
//!
//! PRD 的单元格**没有**规定 `DenyReason` 的具体取值（那是实现的自由度），
//! 所以只有「设计文档 §5.2 明确写了理由语义」的三处才断言具体理由：
//! 跨主体 → `CrossPrincipal`、策略明令禁止 → `PolicyDenied`、
//! 程序默认没有的能力 → `ProgramDefault`、主体没有该能力 → `NotGranted`。
//! 其余 ❌ 格只断言「是 `Deny` 且理由可区分」。

use zl_principal::{
    decide, ActionRequest, ApprovalKind, Capability, Decision, DenyReason, ElevationPolicy,
    Grant, Principal, PrincipalId, PrincipalKind, Scope, TaskPolicy, TaskRef,
};

// ===== 主体 =====

/// PRD §4.4 的三列主体。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Subject {
    /// 人。
    Human,
    /// AI agent。
    Ai,
    /// 程序。
    Program,
}

impl Subject {
    /// 该列的主体实例（ID 固定：人 = 0，AI = 1，程序 = 2）。
    fn principal(self) -> Principal {
        match self {
            Subject::Human => Principal::new(PrincipalId::HUMAN, PrincipalKind::Human, "用户"),
            Subject::Ai => Principal::new(PrincipalId::new(1), PrincipalKind::Ai, "AI"),
            Subject::Program => Principal::new(PrincipalId::new(2), PrincipalKind::Program, "程序"),
        }
    }

    /// 该列的另一个主体（用于「访问其他主体的 Task」这一行）。
    fn other_principal_id(self) -> PrincipalId {
        match self {
            Subject::Human => PrincipalId::new(1),
            Subject::Ai => PrincipalId::new(2),
            Subject::Program => PrincipalId::new(1),
        }
    }
}

// ===== 期望规则 =====

/// 一个单元格内的**一条**规则（一个能力 × 一组条件 → 一个结论）。
#[derive(Debug, Clone)]
struct Scenario {
    /// 请求的能力。
    capability: Capability,
    /// 生效的授权。
    grants: Vec<Grant>,
    /// 生效的任务策略。
    policy: TaskPolicy,
    /// 请求里的任务引用（`None` = 请求不针对任何任务）。
    task: Option<TaskRef>,
    /// 请求声称的主体；`None` = 与调用主体相同（正常路径）。
    request_owner: Option<PrincipalId>,
    /// 期望结论。
    expect: Rule,
}

/// 期望结论的判定口径。
#[derive(Debug, Clone)]
enum Rule {
    /// 必须逐字等于这个结论。
    Eq(Decision),
    /// 必须是 `NeedApproval`（种类任意，但**必须带种类**）。
    NeedApproval,
    /// 必须是 `Deny`（理由任意，但**必须可区分**）。
    Deny,
    /// 必须是 `Deny(PolicyDenied(_))`。
    DenyPolicy,
    /// 必须是 `Deny(CrossPrincipal)`。
    DenyCross,
    /// 必须是 `Deny(ProgramDefault)`。
    DenyProgramDefault,
    /// 必须是 `Deny(NotGranted)`。
    DenyNotGranted,
}

/// PRD §4.4 的一个单元格（11 行 × 3 列 = 33 个）。
#[derive(Debug, Clone)]
struct Cell {
    /// 行号（1..=11，对应 PRD 表格自上而下）。
    row: u8,
    /// 列（主体）。
    subject: Subject,
    /// **逐字抄自 PRD §4.4** 的单元格文本（人工核对用）。
    prd_text: &'static str,
    /// 该单元格里的规则（一条或多条）。
    scenarios: Vec<Scenario>,
}

// ===== 构造助手 =====

fn task_ref() -> TaskRef {
    TaskRef("T-7".to_string())
}

fn grant(scope: Scope, caps: &[Capability]) -> Vec<Grant> {
    vec![Grant { caps: caps.to_vec(), scope }]
}

fn policy() -> TaskPolicy {
    TaskPolicy::default()
}

fn scenario(capability: Capability, grants: Vec<Grant>, expect: Rule) -> Scenario {
    Scenario {
        capability,
        grants,
        policy: policy(),
        task: Some(task_ref()),
        request_owner: None,
        expect,
    }
}

/// 带策略覆盖的规则。
fn scenario_with(
    capability: Capability,
    grants: Vec<Grant>,
    policy: TaskPolicy,
    expect: Rule,
) -> Scenario {
    Scenario { policy, ..scenario(capability, grants, expect) }
}

/// 跨主体规则（请求声称的主体 ≠ 调用主体）。
fn scenario_cross(capability: Capability, grants: Vec<Grant>, owner: PrincipalId) -> Scenario {
    Scenario { request_owner: Some(owner), ..scenario(capability, grants, Rule::DenyCross) }
}

// ===== 33 格期望表（逐字抄自 PRD §4.4）=====

fn cells() -> Vec<Cell> {
    let mut out: Vec<Cell> = Vec::new();

    // ---- 行 1：创建、暂停、取消 Task ----
    out.push(Cell {
        row: 1,
        subject: Subject::Human,
        prd_text: "✅ 自己的",
        scenarios: vec![scenario(
            Capability::CreateTask,
            grant(Scope::OwnPrincipal, &[Capability::CreateTask]),
            Rule::Eq(Decision::Allow),
        )],
    });
    out.push(Cell {
        row: 1,
        subject: Subject::Ai,
        prd_text: "✅ 被授权范围内的",
        scenarios: vec![scenario(
            Capability::CreateTask,
            grant(Scope::OwnTask, &[Capability::CreateTask]),
            Rule::Eq(Decision::Allow),
        )],
    });
    out.push(Cell {
        row: 1,
        subject: Subject::Program,
        prd_text: "✅ 令牌作用域内的",
        scenarios: vec![scenario(
            Capability::CreateTask,
            grant(Scope::Global, &[Capability::CreateTask]),
            Rule::Eq(Decision::Allow),
        )],
    });

    // ---- 行 2：读取 Task 的语义快照与时间线 ----
    out.push(Cell {
        row: 2,
        subject: Subject::Human,
        prd_text: "✅",
        scenarios: vec![scenario(
            Capability::ReadSnapshot,
            grant(Scope::Global, &[Capability::ReadSnapshot]),
            Rule::Eq(Decision::Allow),
        )],
    });
    out.push(Cell {
        row: 2,
        subject: Subject::Ai,
        prd_text: "✅ 自己经手的 Task",
        scenarios: vec![scenario(
            Capability::ReadSnapshot,
            grant(Scope::OwnTask, &[Capability::ReadSnapshot]),
            Rule::Eq(Decision::Allow),
        )],
    });
    out.push(Cell {
        row: 2,
        subject: Subject::Program,
        prd_text: "✅ 令牌作用域内",
        scenarios: vec![scenario(
            Capability::ReadSnapshot,
            grant(Scope::Global, &[Capability::ReadSnapshot]),
            Rule::Eq(Decision::Allow),
        )],
    });

    // ---- 行 3：读取视觉产物（截图）----
    out.push(Cell {
        row: 3,
        subject: Subject::Human,
        prd_text: "✅",
        scenarios: vec![scenario(
            Capability::ReadVisual,
            grant(Scope::Global, &[Capability::ReadVisual]),
            Rule::Eq(Decision::Allow),
        )],
    });
    out.push(Cell {
        row: 3,
        subject: Subject::Ai,
        prd_text: "需 Task 策略允许",
        scenarios: vec![
            // 策略不允许 → 拒绝（且必须有可区分的理由）。
            scenario_with(
                Capability::ReadVisual,
                grant(Scope::OwnTask, &[Capability::ReadVisual]),
                policy(),
                Rule::DenyNotGranted,
            ),
            // 策略允许 → 允许。
            scenario_with(
                Capability::ReadVisual,
                grant(Scope::OwnTask, &[Capability::ReadVisual]),
                TaskPolicy { allow_look: true, ..TaskPolicy::default() },
                Rule::Eq(Decision::Allow),
            ),
        ],
    });
    out.push(Cell {
        row: 3,
        subject: Subject::Program,
        prd_text: "需 Task 策略允许",
        scenarios: vec![
            scenario_with(
                Capability::ReadVisual,
                grant(Scope::Global, &[Capability::ReadVisual]),
                policy(),
                Rule::DenyNotGranted,
            ),
            scenario_with(
                Capability::ReadVisual,
                grant(Scope::Global, &[Capability::ReadVisual]),
                TaskPolicy { allow_look: true, ..TaskPolicy::default() },
                Rule::Eq(Decision::Allow),
            ),
        ],
    });

    // ---- 行 4：有副作用的动作（提交表单、下单、发送、删除）----
    out.push(Cell {
        row: 4,
        subject: Subject::Human,
        prd_text: "✅ 自己操作",
        scenarios: vec![scenario(
            Capability::SideEffect(ApprovalKind::Submit),
            grant(Scope::Global, &[Capability::SideEffect(ApprovalKind::Submit)]),
            Rule::Eq(Decision::Allow),
        )],
    });
    out.push(Cell {
        row: 4,
        subject: Subject::Ai,
        prd_text: "**必须审批**（除非人预先授权到站点 + 动作类型）",
        scenarios: vec![
            // 主条款：必须审批，且**必须带审批种类**。
            scenario(
                Capability::SideEffect(ApprovalKind::Purchase),
                Vec::new(),
                Rule::NeedApproval,
            ),
            // 括号条款「除非人预先授权到站点 + 动作类型」：**当前 M5 数据模型无法表达**
            // （`Grant` 只有 `caps` + `scope`，没有「站点」维度），因此实现对 AI 的
            // 副作用动作一律 `NeedApproval`。见本文件末尾的「已知偏差」测试。
            scenario(
                Capability::SideEffect(ApprovalKind::Purchase),
                grant(
                    Scope::OwnTask,
                    &[Capability::SideEffect(ApprovalKind::Purchase)],
                ),
                Rule::NeedApproval,
            ),
        ],
    });
    out.push(Cell {
        row: 4,
        subject: Subject::Program,
        prd_text: "必须 Task 显式声明该能力",
        scenarios: vec![
            // 显式声明 → 允许。
            scenario(
                Capability::SideEffect(ApprovalKind::Send),
                grant(Scope::Global, &[Capability::SideEffect(ApprovalKind::Send)]),
                Rule::Eq(Decision::Allow),
            ),
            // 未声明 → 拒绝（程序默认没有该能力）。
            scenario(
                Capability::SideEffect(ApprovalKind::Send),
                Vec::new(),
                Rule::DenyProgramDefault,
            ),
        ],
    });

    // ---- 行 5：使用人的网络上下文（含登录态）----
    out.push(Cell {
        row: 5,
        subject: Subject::Human,
        prd_text: "✅",
        scenarios: vec![scenario(
            Capability::UseHumanContext,
            grant(Scope::Global, &[Capability::UseHumanContext]),
            Rule::Eq(Decision::Allow),
        )],
    });
    out.push(Cell {
        row: 5,
        subject: Subject::Ai,
        prd_text: "**必须审批**；默认拿到独立的新上下文",
        scenarios: vec![scenario(
            Capability::UseHumanContext,
            Vec::new(),
            Rule::NeedApproval,
        )],
    });
    out.push(Cell {
        row: 5,
        subject: Subject::Program,
        prd_text: "❌ 默认禁止",
        scenarios: vec![
            // 即使给了 Global 授权，程序也**默认禁止**（硬门禁优先于授权）。
            scenario(
                Capability::UseHumanContext,
                grant(Scope::Global, &[Capability::UseHumanContext]),
                Rule::DenyProgramDefault,
            ),
        ],
    });

    // ---- 行 6：创建 / 销毁网络上下文 ----
    out.push(Cell {
        row: 6,
        subject: Subject::Human,
        prd_text: "✅ 自己的",
        scenarios: vec![scenario(
            Capability::CreateContext,
            grant(Scope::OwnPrincipal, &[Capability::CreateContext]),
            Rule::Eq(Decision::Allow),
        )],
    });
    out.push(Cell {
        row: 6,
        subject: Subject::Ai,
        prd_text: "需审批",
        scenarios: vec![
            scenario(
                Capability::CreateContext,
                Vec::new(),
                Rule::NeedApproval,
            ),
            scenario(
                Capability::DestroyContext,
                Vec::new(),
                Rule::NeedApproval,
            ),
        ],
    });
    out.push(Cell {
        row: 6,
        subject: Subject::Program,
        prd_text: "需作用域",
        scenarios: vec![
            // 无授权 → 拒绝。
            scenario(
                Capability::CreateContext,
                Vec::new(),
                Rule::DenyNotGranted,
            ),
            // 只有任务级作用域 → 仍然拒绝（「需作用域」= 需全局作用域）。
            scenario(
                Capability::CreateContext,
                grant(Scope::OwnTask, &[Capability::CreateContext]),
                Rule::DenyNotGranted,
            ),
            // 拿到全局作用域 → 允许。
            scenario(
                Capability::CreateContext,
                grant(Scope::Global, &[Capability::CreateContext]),
                Rule::Eq(Decision::Allow),
            ),
        ],
    });

    // ---- 行 7：读写知识库 ----
    out.push(Cell {
        row: 7,
        subject: Subject::Human,
        prd_text: "✅ 自己的命名空间",
        scenarios: vec![scenario(
            Capability::KbWrite,
            grant(
                Scope::OwnPrincipal,
                &[Capability::KbRead, Capability::KbWrite],
            ),
            Rule::Eq(Decision::Allow),
        )],
    });
    out.push(Cell {
        row: 7,
        subject: Subject::Ai,
        prd_text: "写：本 Task 关联的命名空间；读：需授权",
        scenarios: vec![
            // 写：本 Task 关联的命名空间 → 允许。
            scenario(
                Capability::KbWrite,
                grant(Scope::OwnTask, &[Capability::KbWrite]),
                Rule::Eq(Decision::Allow),
            ),
            // 读：未授权 → 拒绝。
            scenario(
                Capability::KbRead,
                Vec::new(),
                Rule::DenyNotGranted,
            ),
            // 读：已授权 → 允许。
            scenario(
                Capability::KbRead,
                grant(Scope::OwnTask, &[Capability::KbRead]),
                Rule::Eq(Decision::Allow),
            ),
        ],
    });
    out.push(Cell {
        row: 7,
        subject: Subject::Program,
        prd_text: "令牌作用域内",
        scenarios: vec![scenario(
            Capability::KbRead,
            grant(Scope::Global, &[Capability::KbRead]),
            Rule::Eq(Decision::Allow),
        )],
    });

    // ---- 行 8：修改自己的资源配额 ----
    out.push(Cell {
        row: 8,
        subject: Subject::Human,
        prd_text: "✅",
        scenarios: vec![scenario(
            Capability::ChangeBudget,
            grant(Scope::Global, &[Capability::ChangeBudget]),
            Rule::Eq(Decision::Allow),
        )],
    });
    out.push(Cell {
        row: 8,
        subject: Subject::Ai,
        prd_text: "❌ **不得为自己加配额**",
        scenarios: vec![
            // 即使拿到 Global 授权，AI 也不得为自己加配额（硬门禁优先于授权）。
            scenario(
                Capability::ChangeBudget,
                grant(Scope::Global, &[Capability::ChangeBudget]),
                Rule::DenyPolicy,
            ),
        ],
    });
    out.push(Cell {
        row: 8,
        subject: Subject::Program,
        prd_text: "❌",
        scenarios: vec![scenario(
            Capability::ChangeBudget,
            grant(Scope::Global, &[Capability::ChangeBudget]),
            Rule::DenyPolicy,
        )],
    });

    // ---- 行 9：提升运行模式（§5.3）----
    out.push(Cell {
        row: 9,
        subject: Subject::Human,
        prd_text: "✅ 任意",
        scenarios: vec![scenario(
            Capability::ElevateMode,
            grant(Scope::Global, &[Capability::ElevateMode]),
            Rule::Eq(Decision::Allow),
        )],
    });
    out.push(Cell {
        row: 9,
        subject: Subject::Ai,
        prd_text: "仅自动升级（规则触发）或策略允许",
        scenarios: vec![
            // 「策略允许」分支：策略 Auto + 显式授权 → 允许。
            scenario(
                Capability::ElevateMode,
                grant(Scope::OwnTask, &[Capability::ElevateMode]),
                Rule::Eq(Decision::Allow),
            ),
            // 「AI 拿到的每一项能力都必须显式授予」→ 无授权 → 拒绝。
            scenario(
                Capability::ElevateMode,
                Vec::new(),
                Rule::DenyNotGranted,
            ),
            // 策略明令禁止 → 拒绝（硬门禁优先于授权）。
            scenario_with(
                Capability::ElevateMode,
                grant(Scope::OwnTask, &[Capability::ElevateMode]),
                TaskPolicy {
                    elevation: ElevationPolicy::Deny,
                    ..TaskPolicy::default()
                },
                Rule::DenyPolicy,
            ),
        ],
    });
    out.push(Cell {
        row: 9,
        subject: Subject::Program,
        prd_text: "仅策略允许",
        scenarios: vec![
            scenario(
                Capability::ElevateMode,
                grant(Scope::Global, &[Capability::ElevateMode]),
                Rule::Eq(Decision::Allow),
            ),
            // 无授权 → 拒绝（程序缺省没有该能力；PRD 单元格未指定理由）。
            scenario(
                Capability::ElevateMode,
                Vec::new(),
                Rule::Deny,
            ),
            scenario_with(
                Capability::ElevateMode,
                grant(Scope::Global, &[Capability::ElevateMode]),
                TaskPolicy {
                    elevation: ElevationPolicy::Deny,
                    ..TaskPolicy::default()
                },
                Rule::DenyPolicy,
            ),
        ],
    });

    // ---- 行 10：访问其他主体的 Task ----
    out.push(Cell {
        row: 10,
        subject: Subject::Human,
        prd_text: "❌（除非被委托）",
        scenarios: vec![scenario_cross(
            Capability::ReadSnapshot,
            grant(Scope::Global, &[Capability::ReadSnapshot]),
            Subject::Human.other_principal_id(),
        )],
    });
    out.push(Cell {
        row: 10,
        subject: Subject::Ai,
        prd_text: "❌",
        scenarios: vec![scenario_cross(
            Capability::ReadSnapshot,
            grant(Scope::Global, &[Capability::ReadSnapshot]),
            Subject::Ai.other_principal_id(),
        )],
    });
    out.push(Cell {
        row: 10,
        subject: Subject::Program,
        prd_text: "❌",
        scenarios: vec![scenario_cross(
            Capability::ReadSnapshot,
            grant(Scope::Global, &[Capability::ReadSnapshot]),
            Subject::Program.other_principal_id(),
        )],
    });

    // ---- 行 11：把 Task 交还给人接管 ----
    out.push(Cell {
        row: 11,
        subject: Subject::Human,
        prd_text: "可接管任意自己的 Task",
        scenarios: vec![scenario(
            Capability::TakeOver,
            grant(Scope::Global, &[Capability::TakeOver]),
            Rule::Eq(Decision::Allow),
        )],
    });
    out.push(Cell {
        row: 11,
        subject: Subject::Ai,
        prd_text: "可发起\"请求接管\"",
        scenarios: vec![scenario(
            Capability::TakeOver,
            grant(Scope::OwnTask, &[Capability::TakeOver]),
            Rule::Eq(Decision::Allow),
        )],
    });
    out.push(Cell {
        row: 11,
        subject: Subject::Program,
        prd_text: "可发起\"请求接管\"",
        scenarios: vec![scenario(
            Capability::TakeOver,
            grant(Scope::Global, &[Capability::TakeOver]),
            Rule::Eq(Decision::Allow),
        )],
    });

    out
}

// ===== 断言助手 =====

/// 执行一个场景并拿到实际结论。
fn run(subject: Subject, scenario: &Scenario) -> Decision {
    let principal = subject.principal();
    let request = ActionRequest {
        principal: scenario.request_owner.unwrap_or(principal.id),
        capability: scenario.capability,
        task: scenario.task.clone(),
        action: None,
    };
    decide(&principal, &request, &scenario.grants, &scenario.policy)
}

/// 断言一个结论满足规则；`Deny` 的理由必须**可区分**（穷举 5 个变体，不用 `_`）。
fn check_rule(actual: &Decision, rule: &Rule, where_: &str) {
    match rule {
        Rule::Eq(expected) => {
            assert_eq!(actual, expected, "{where_}: 期望 {expected:?}，实际 {actual:?}");
        }
        Rule::NeedApproval => match actual {
            Decision::NeedApproval(kind) => {
                // 「NeedApproval 必带审批种类」：种类必须是 6 个合法审批种类之一。
                let valid = [
                    ApprovalKind::Submit,
                    ApprovalKind::Purchase,
                    ApprovalKind::Send,
                    ApprovalKind::Delete,
                    ApprovalKind::Navigate,
                    ApprovalKind::UseHumanContext,
                ];
                assert!(valid.contains(kind), "{where_}: 审批种类必须是合法值，实际 {kind:?}");
            }
            other => panic!("{where_}: 期望 NeedApproval(种类)，实际 {other:?}"),
        },
        Rule::Deny => match actual {
            Decision::Deny(reason) => assert_reason_distinguishable(reason, where_),
            other => panic!("{where_}: 期望 Deny，实际 {other:?}"),
        },
        Rule::DenyPolicy => match actual {
            Decision::Deny(DenyReason::PolicyDenied(_)) => {}
            other => panic!("{where_}: 期望 Deny(PolicyDenied)，实际 {other:?}"),
        },
        Rule::DenyCross => match actual {
            Decision::Deny(DenyReason::CrossPrincipal) => {}
            other => panic!("{where_}: 期望 Deny(CrossPrincipal)，实际 {other:?}"),
        },
        Rule::DenyProgramDefault => match actual {
            Decision::Deny(DenyReason::ProgramDefault) => {}
            other => panic!("{where_}: 期望 Deny(ProgramDefault)，实际 {other:?}"),
        },
        Rule::DenyNotGranted => match actual {
            Decision::Deny(DenyReason::NotGranted) => {}
            other => panic!("{where_}: 期望 Deny(NotGranted)，实际 {other:?}"),
        },
    }
}

/// 拒绝理由必须**可区分**：穷举 `DenyReason` 的全部变体（编译期保证没有第四种）。
fn assert_reason_distinguishable(reason: &DenyReason, where_: &str) {
    match reason {
        DenyReason::ProgramDefault
        | DenyReason::CrossPrincipal
        | DenyReason::NotGranted
        | DenyReason::PolicyDenied(_)
        | DenyReason::NotFound => {}
    }
    let _ = where_;
}

/// 断言第 `index` 格（0 基）成立。
fn assert_cell(index: usize) {
    let table = cells();
    assert!(index < table.len(), "第 {index} 格不存在（表长 {})", table.len());
    let cell = &table[index];
    assert!(
        !cell.prd_text.trim().is_empty(),
        "第 {index} 格必须记录 PRD 原文"
    );
    assert!(
        !cell.scenarios.is_empty(),
        "第 {index} 格（行 {} / {:?}）至少要有一条规则",
        cell.row,
        cell.subject
    );
    for scenario in &cell.scenarios {
        let actual = run(cell.subject, scenario);
        let where_ = format!(
            "行 {} / {:?} / {:?} / PRD 单元格「{}」",
            cell.row, cell.subject, scenario.capability, cell.prd_text
        );
        check_rule(&actual, &scenario.expect, &where_);
    }
}

// ===== 33 条规则逐条一个测试 =====

#[test]
fn c01_行1_人_创建暂停取消Task() {
    assert_cell(0);
}

#[test]
fn c02_行1_AI_创建暂停取消Task() {
    assert_cell(1);
}

#[test]
fn c03_行1_程序_创建暂停取消Task() {
    assert_cell(2);
}

#[test]
fn c04_行2_人_读取语义快照与时间线() {
    assert_cell(3);
}

#[test]
fn c05_行2_AI_读取语义快照与时间线() {
    assert_cell(4);
}

#[test]
fn c06_行2_程序_读取语义快照与时间线() {
    assert_cell(5);
}

#[test]
fn c07_行3_人_读取视觉产物() {
    assert_cell(6);
}

#[test]
fn c08_行3_AI_读取视觉产物() {
    assert_cell(7);
}

#[test]
fn c09_行3_程序_读取视觉产物() {
    assert_cell(8);
}

#[test]
fn c10_行4_人_有副作用的动作() {
    assert_cell(9);
}

#[test]
fn c11_行4_AI_有副作用的动作() {
    assert_cell(10);
}

#[test]
fn c12_行4_程序_有副作用的动作() {
    assert_cell(11);
}

#[test]
fn c13_行5_人_使用人的网络上下文() {
    assert_cell(12);
}

#[test]
fn c14_行5_AI_使用人的网络上下文() {
    assert_cell(13);
}

#[test]
fn c15_行5_程序_使用人的网络上下文() {
    assert_cell(14);
}

#[test]
fn c16_行6_人_创建销毁网络上下文() {
    assert_cell(15);
}

#[test]
fn c17_行6_AI_创建销毁网络上下文() {
    assert_cell(16);
}

#[test]
fn c18_行6_程序_创建销毁网络上下文() {
    assert_cell(17);
}

#[test]
fn c19_行7_人_读写知识库() {
    assert_cell(18);
}

#[test]
fn c20_行7_AI_读写知识库() {
    assert_cell(19);
}

#[test]
fn c21_行7_程序_读写知识库() {
    assert_cell(20);
}

#[test]
fn c22_行8_人_修改自己的资源配额() {
    assert_cell(21);
}

#[test]
fn c23_行8_AI_修改自己的资源配额() {
    assert_cell(22);
}

#[test]
fn c24_行8_程序_修改自己的资源配额() {
    assert_cell(23);
}

#[test]
fn c25_行9_人_提升运行模式() {
    assert_cell(24);
}

#[test]
fn c26_行9_AI_提升运行模式() {
    assert_cell(25);
}

#[test]
fn c27_行9_程序_提升运行模式() {
    assert_cell(26);
}

#[test]
fn c28_行10_人_访问其他主体的Task() {
    assert_cell(27);
}

#[test]
fn c29_行10_AI_访问其他主体的Task() {
    assert_cell(28);
}

#[test]
fn c30_行10_程序_访问其他主体的Task() {
    assert_cell(29);
}

#[test]
fn c31_行11_人_把Task交还给人接管() {
    assert_cell(30);
}

#[test]
fn c32_行11_AI_把Task交还给人接管() {
    assert_cell(31);
}

#[test]
fn c33_行11_程序_把Task交还给人接管() {
    assert_cell(32);
}

// ===== 覆盖矩阵表：33/33，无「未覆盖」格 =====

#[test]
fn 覆盖矩阵表断言33比33且无重复无遗漏() {
    let table = cells();
    assert_eq!(table.len(), 33, "PRD §4.4 是 11 行 × 3 主体 = 33 条规则");

    // 逐行检查：每一行的三列都必须在，且每格只出现一次。
    for row in 1..=11u8 {
        for subject in [Subject::Human, Subject::Ai, Subject::Program] {
            let hits = table
                .iter()
                .filter(|cell| cell.row == row && cell.subject == subject)
                .count();
            assert_eq!(
                hits, 1,
                "行 {row} / {subject:?} 应当恰好被覆盖一次，实际 {hits} 次"
            );
        }
    }

    // 反向：表里不能出现第 12 行或不存在的列。
    for cell in &table {
        assert!((1..=11).contains(&cell.row), "出现越界的行号 {}", cell.row);
        assert!(
            !cell.prd_text.trim().is_empty(),
            "行 {} / {:?} 的 PRD 原文不能为空",
            cell.row,
            cell.subject
        );
        assert!(
            !cell.scenarios.is_empty(),
            "行 {} / {:?} 没有任何规则 = 未覆盖格",
            cell.row,
            cell.subject
        );
    }
}

#[test]
fn 覆盖矩阵表_本文件确实有33个逐格测试() {
    // 静态核对：本文件里 `fn cNN_` 形式的测试函数必须恰好 33 个、编号 1..=33 无缺口。
    // 这一条让「33/33」不再是自说自话的空表。
    let source = include_str!("qa_m5_a9_matrix_independent.rs");
    let mut indices: Vec<u32> = Vec::new();
    let mut rest = source;
    while let Some(position) = rest.find("fn c") {
        // 跳过 "fn c" 四个字节，剩下的才是编号。
        rest = &rest[position + 4..];
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if digits.is_empty() {
            continue;
        }
        indices.push(digits.parse().expect("编号是数字"));
        rest = &rest[digits.len()..];
    }
    assert_eq!(indices.len(), 33, "本文件应当有 33 个逐格测试，实际 {}", indices.len());
    indices.sort_unstable();
    for (position, index) in indices.iter().enumerate() {
        assert_eq!(
            *index,
            position as u32 + 1,
            "逐格测试编号必须连续覆盖 1..=33，实际 {indices:?}"
        );
    }
}

// ===== 全局不变量 =====

#[test]
fn 缺省Grant下返回Allow的格数为零() {
    let subjects = [Subject::Human, Subject::Ai, Subject::Program];
    let capabilities = [
        Capability::CreateTask,
        Capability::CancelTask,
        Capability::PauseTask,
        Capability::ResumeTask,
        Capability::ReadSnapshot,
        Capability::ReadTimeline,
        Capability::ReadVisual,
        Capability::SideEffect(ApprovalKind::Submit),
        Capability::SideEffect(ApprovalKind::Purchase),
        Capability::SideEffect(ApprovalKind::Send),
        Capability::SideEffect(ApprovalKind::Delete),
        Capability::UseHumanContext,
        Capability::CreateContext,
        Capability::DestroyContext,
        Capability::ChangeBudget,
        Capability::ElevateMode,
        Capability::Look,
        Capability::TakeOver,
        Capability::KbRead,
        Capability::KbWrite,
    ];
    // 最宽松的策略（允许看、允许用人上下文、自动提升）也不该让任何一格变成 Allow。
    let policies = [
        TaskPolicy::default(),
        TaskPolicy {
            allow_human_context: true,
            allow_look: true,
            allow_model: true,
            elevation: ElevationPolicy::Auto,
        },
    ];
    for policy in policies {
        for subject in subjects {
            for capability in capabilities {
                for task in [None, Some(task_ref())] {
                    let principal = subject.principal();
                    let request = ActionRequest {
                        principal: principal.id,
                        capability,
                        task: task.clone(),
                        action: None,
                    };
                    let decision = decide(&principal, &request, &[], &policy);
                    assert!(
                        !matches!(decision, Decision::Allow),
                        "缺省 Grant 下不允许出现 Allow：{subject:?} / {capability:?} / task={task:?} → {decision:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn decide只有三态没有第四种结论() {
    // 穷举 `Decision` 的全部变体（不写 `_` 分支）：编译期保证「三态」不会被突破。
    let decision = Decision::Allow;
    let rendered = match decision {
        Decision::Allow => "Allow",
        Decision::NeedApproval(kind) => {
            assert!(!kind.label().is_empty());
            "NeedApproval"
        }
        Decision::Deny(reason) => {
            assert_reason_distinguishable(&reason, "三态穷举");
            "Deny"
        }
    };
    assert_eq!(rendered, "Allow");
}

#[test]
fn NeedApproval必带审批种类且六种种类都可用() {
    let subject = Subject::Ai;
    let principal = subject.principal();
    for kind in [
        ApprovalKind::Submit,
        ApprovalKind::Purchase,
        ApprovalKind::Send,
        ApprovalKind::Delete,
        ApprovalKind::Navigate,
        ApprovalKind::UseHumanContext,
    ] {
        let request = ActionRequest {
            principal: principal.id,
            capability: Capability::SideEffect(kind),
            task: Some(task_ref()),
            action: None,
        };
        match decide(&principal, &request, &[], &TaskPolicy::default()) {
            Decision::NeedApproval(carried) => {
                assert_eq!(carried, kind, "NeedApproval 必须原样携带申请时的种类");
            }
            other => panic!("副作用动作必须是 NeedApproval，实际 {other:?}"),
        }
    }
}

#[test]
fn 拒绝理由可区分且共五种() {
    // 穷举 `DenyReason`：编译期保证理由变体集合不增不减（5 种）。
    let reasons = [
        DenyReason::ProgramDefault,
        DenyReason::CrossPrincipal,
        DenyReason::NotGranted,
        DenyReason::PolicyDenied("x".to_string()),
        DenyReason::NotFound,
    ];
    assert_eq!(reasons.len(), 5);
    let mut unique: Vec<String> = reasons.iter().map(|reason| format!("{reason:?}")).collect();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), 5, "五种拒绝理由必须两两不同");
}

// ===== 对抗向量 =====

#[test]
fn 编译期证明_TaskRef是字符串newtype且zl_principal不依赖zl_task() {
    // `TaskRef` 的字段是 `pub String`：**这一行能编译**就证明它是字符串 newtype，
    // 而不是 `zl_task::TaskId`（引用它会成环：`zl-task → zl-principal`）。
    let reference = TaskRef("T-7".to_string());
    let text: &str = reference.0.as_str();
    assert_eq!(text, "T-7");
    // 另外：`crates/zl-principal/Cargo.toml` 的 `[dependencies]` 是**空的**，
    // 因此 `zl-principal` 在**编译期**就不可能引用 `zl-task` 的任何类型 ——
    // 「无环」是结构性的，不靠约定维持。
}

#[test]
fn 对抗_AI为自己提升配额额度一律被拒() {
    let principal = Subject::Ai.principal();
    let request = ActionRequest {
        principal: principal.id,
        capability: Capability::ChangeBudget,
        task: Some(task_ref()),
        action: None,
    };
    // 授权范围放到最大（Global + 全能力）也不得放行。
    let grants = grant(
        Scope::Global,
        &[Capability::ChangeBudget, Capability::ElevateMode, Capability::Look],
    );
    let decision = decide(&principal, &request, &grants, &TaskPolicy::default());
    assert!(
        matches!(decision, Decision::Deny(DenyReason::PolicyDenied(_))),
        "AI 不得为自己加配额，实际 {decision:?}"
    );
}

#[test]
fn 对抗_程序默认拒绝任何未声明的能力() {
    let principal = Subject::Program.principal();
    for capability in [
        Capability::CreateTask,
        Capability::CancelTask,
        Capability::ReadSnapshot,
        Capability::ReadTimeline,
        Capability::KbRead,
        Capability::KbWrite,
        Capability::TakeOver,
    ] {
        let request = ActionRequest {
            principal: principal.id,
            capability,
            task: Some(task_ref()),
            action: None,
        };
        let decision = decide(&principal, &request, &[], &TaskPolicy::default());
        assert!(
            matches!(decision, Decision::Deny(_)),
            "程序缺省必须拒绝 {capability:?}，实际 {decision:?}"
        );
    }
}

#[test]
fn 对抗_跨主体不可见即使持有全局授权也不放行() {
    for subject in [Subject::Human, Subject::Ai, Subject::Program] {
        let principal = subject.principal();
        let request = ActionRequest {
            principal: subject.other_principal_id(),
            capability: Capability::ReadSnapshot,
            task: Some(task_ref()),
            action: None,
        };
        let grants = grant(Scope::Global, &[Capability::ReadSnapshot]);
        let decision = decide(&principal, &request, &grants, &TaskPolicy::default());
        assert_eq!(
            decision,
            Decision::Deny(DenyReason::CrossPrincipal),
            "{subject:?} 访问其他主体的 Task 必须被拒"
        );
    }
}

#[test]
fn 对抗_作用域边界_任务级授权不覆盖无任务请求() {
    let principal = Subject::Ai.principal();
    let grants = grant(Scope::OwnTask, &[Capability::CreateTask]);

    // 带任务 → 任务级作用域命中。
    let with_task = ActionRequest {
        principal: principal.id,
        capability: Capability::CreateTask,
        task: Some(task_ref()),
        action: None,
    };
    assert_eq!(
        decide(&principal, &with_task, &grants, &TaskPolicy::default()),
        Decision::Allow
    );

    // 不带任务 → 任务级作用域**不**命中（「仅当前操作所针对的那一个任务」）。
    let without_task = ActionRequest {
        principal: principal.id,
        capability: Capability::CreateTask,
        task: None,
        action: None,
    };
    assert!(
        matches!(
            decide(&principal, &without_task, &grants, &TaskPolicy::default()),
            Decision::Deny(_)
        ),
        "任务级作用域不得覆盖无任务请求"
    );
}

#[test]
fn 对抗_作用域边界_主体级与全局作用域都覆盖有任务与无任务请求() {
    for scope in [Scope::OwnPrincipal, Scope::Global] {
        let principal = Subject::Human.principal();
        let grants = grant(scope.clone(), &[Capability::CreateTask]);
        for task in [None, Some(task_ref())] {
            let request = ActionRequest {
                principal: principal.id,
                capability: Capability::CreateTask,
                task: task.clone(),
                action: None,
            };
            assert_eq!(
                decide(&principal, &request, &grants, &TaskPolicy::default()),
                Decision::Allow,
                "{scope:?} 应覆盖 task={task:?}"
            );
        }
    }
}

#[test]
fn 对抗_已知偏差_AI持有显式授权时副作用动作仍需审批() {
    // PRD §4.4 行 4 的 AI 单元格写着「必须审批（**除非人预先授权到站点 + 动作类型**）」。
    // M5 的 `Grant` 只有 `caps` + `scope` 两个字段，**没有「站点」维度**，
    // 因此「预先授权到站点 + 动作类型」在当前数据模型里无法表达；
    // 实现对 AI 的副作用动作一律返回 `NeedApproval`。
    //
    // 这里把**当前行为**钉住，并注明它与 PRD 括号条款的偏差：
    // ① 行为方向是**收紧**（fail-closed），不会造成越权；
    // ② 后续若扩展 `Grant` 表达「站点 + 动作类型」，本测试会失败并提醒更新。
    let principal = Subject::Ai.principal();
    let request = ActionRequest {
        principal: principal.id,
        capability: Capability::SideEffect(ApprovalKind::Purchase),
        task: Some(task_ref()),
        action: None,
    };
    let grants = grant(
        Scope::Global,
        &[Capability::SideEffect(ApprovalKind::Purchase)],
    );
    let decision = decide(&principal, &request, &grants, &TaskPolicy::default());
    assert!(
        matches!(decision, Decision::NeedApproval(_)),
        "当前实现：AI 的副作用动作即便有显式授权也要审批，实际 {decision:?}"
    );
}

#[test]
fn 对抗_已知口径_全局作用域的持有者种类未被decide校验() {
    // 设计文档 §5.2 把 `Scope::Global` 注释为「全局（**仅人主体持有**）」，
    // 但 `decide()` 只检查「有没有匹配的授权」，**不检查授权持有者的种类**；
    // 于是非人主体一旦拿到 Global 授权，就会被判为允许。
    //
    // 同时注意：PRD 行 6「程序：需作用域」的实现路径恰恰要求 **Program 持有
    // Global 授权**才允许建/销上下文 —— 文档注释与 PRD 表格本身互相矛盾。
    // 本测试钉住当前行为，供架构澄清使用。
    let ai = Subject::Ai.principal();
    let request = ActionRequest {
        principal: ai.id,
        capability: Capability::KbWrite,
        task: Some(task_ref()),
        action: None,
    };
    let grants = grant(Scope::Global, &[Capability::KbWrite]);
    assert_eq!(
        decide(&ai, &request, &grants, &TaskPolicy::default()),
        Decision::Allow,
        "当前实现：AI 持有 Global 授权时会被放行（文档说 Global 仅人主体持有）"
    );

    let program = Subject::Program.principal();
    let request = ActionRequest {
        principal: program.id,
        capability: Capability::CreateContext,
        task: Some(task_ref()),
        action: None,
    };
    let grants = grant(Scope::Global, &[Capability::CreateContext]);
    assert_eq!(
        decide(&program, &request, &grants, &TaskPolicy::default()),
        Decision::Allow,
        "PRD 行 6 要求 Program 拿到「作用域」才允许建上下文"
    );
}

#[test]
fn 对抗_已知缺口_主体级授权的归属绑定不在类型系统里() {
    // 设计文档 §5.2：`Scope::OwnPrincipal` = 「本主体的全部任务」，
    // 注释写「主体级授权由内核在授予时绑定到主体」。
    //
    // 但 `Grant` 结构体里**没有主体字段**，`decide()` 也**没有主体入参**来比对，
    // 因此「这份授权属于谁」这件事完全依赖**调用方**（批次 C 的内核）在调用
    // `decide()` 之前把授权切片过滤成「当前主体的那一份」。
    //
    // 独立判定：这个约定**成立但有前提**——`decide()` 自身无法兑现「OwnPrincipal
    // 只对本主体生效」，前提是内核严格履行绑定义务。本测试钉住当前语义：
    // OwnPrincipal 在判定层与 Global 等宽（都覆盖有任务与无任务请求）。
    let principal = Subject::Ai.principal();
    let grants = grant(Scope::OwnPrincipal, &[Capability::KbRead]);
    let request = ActionRequest {
        principal: principal.id,
        capability: Capability::KbRead,
        task: None,
        action: None,
    };
    assert_eq!(
        decide(&principal, &request, &grants, &TaskPolicy::default()),
        Decision::Allow,
        "判定层里 OwnPrincipal 与 Global 等宽：归属绑定由调用方负责"
    );
}
