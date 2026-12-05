//! 主体侧的任务策略。
//!
//! 从 `zl-netctx` 迁入（裁定 C-03）：`TaskPolicy` 描述的是**主体允许做什么**，
//! 而不是网络上下文的存储语义。留在网络层会让 `Task` 反过来依赖网络栈，
//! 与 `zl-netctx → zl-principal` 形成双向依赖；下沉后两端都从同一处取，无环。
//!
//! 这里的定义**逐字段、逐默认值**保持与旧路径一致，
//! `zl_netctx::TaskPolicy` / `zl_netctx::ElevationPolicy` 仍是同一类型。

/// 权限提升策略。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ElevationPolicy {
    /// 自动判断（规则触发时允许升级）。
    Auto,
    /// 一律拒绝。
    Deny,
}

/// 任务策略。
///
/// `zl-task` 会把这份策略挂在 `Task` 上；`zl-netctx` 的绑定判定也消费同一份，
/// 以免「AI 用人的上下文要审批」在两处得到不同结论。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TaskPolicy {
    /// 允许直接使用人的网络上下文（相当于用户已经批准过）。
    pub allow_human_context: bool,
    /// 允许查看页面内容（视觉产物）。
    pub allow_look: bool,
    /// 允许调用模型。
    pub allow_model: bool,
    /// 提升权限策略。
    pub elevation: ElevationPolicy,
}

impl Default for TaskPolicy {
    fn default() -> TaskPolicy {
        TaskPolicy {
            allow_human_context: false,
            allow_look: false,
            allow_model: false,
            elevation: ElevationPolicy::Auto,
        }
    }
}

// ---- A9 / E08：权限矩阵（PRD §4.4 的 11 行 × 3 主体 = 33 条规则）----

use crate::{Principal, PrincipalKind, PrincipalId};
use crate::approval::ApprovalKind;

/// 能力：主体可以申请执行的操作。
///
/// 设计刻意让 `SideEffect` 携带审批种类，这样「副作用动作必须审批」可以
/// 直接从能力推导出 `NeedApproval(kind)`，不需要另查表。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Capability {
    /// 创建任务。
    CreateTask,
    /// 取消任务。
    CancelTask,
    /// 暂停任务。
    PauseTask,
    /// 恢复任务。
    ResumeTask,
    /// 读语义快照。
    ReadSnapshot,
    /// 读时间线。
    ReadTimeline,
    /// 读视觉产物。
    ReadVisual,
    /// 有副作用的动作，带审批种类。
    SideEffect(ApprovalKind),
    /// 使用人的网络上下文。
    UseHumanContext,
    /// 创建网络上下文。
    CreateContext,
    /// 销毁网络上下文。
    DestroyContext,
    /// 修改资源配额。
    ChangeBudget,
    /// 提升运行模式。
    ElevateMode,
    /// 查看页面。
    Look,
    /// 交还给人接管。
    TakeOver,
    /// 读知识库。
    KbRead,
    /// 写知识库。
    KbWrite,
    /// 驱动任务的步执行（M8 D-40：`task.step` 方法映射用）。
    StepTask,
}

/// 授权作用域。
///
/// **不引用 `TaskId`**：`TaskId` 住在 `zl-task`，而 `zl-task` 依赖 `zl-principal`；
/// 在这里引用它会成环。「只对某个具体任务生效」由 `ActionRequest.task: Option<TaskRef>`
/// 表达（判定时才知道具体 id，不需要进类型）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    /// 仅当前操作所针对的那一个任务。
    OwnTask,
    /// 本主体的全部任务。
    OwnPrincipal,
    /// 全局（仅人主体持有）。
    Global,
}

/// 对任务的引用。**用字符串而不是 `TaskId`**，避免 `zl-principal` 依赖 `zl-task`。
///
/// 形如 `"T-7"`；由 `zl_task::TaskId::as_ref()` 构造。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TaskRef(pub String);

/// 授权：一组能力 + 作用域。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grant {
    /// 授予的能力集合。
    pub caps: Vec<Capability>,
    /// 生效范围。
    pub scope: Scope,
}

/// 拒绝理由（三态里的「拒绝」必须能区分原因）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DenyReason {
    /// 程序默认没有的能力（PRD §4.4「程序：令牌作用域内」的默认拒绝）。
    ProgramDefault,
    /// 跨主体访问。
    CrossPrincipal,
    /// 主体没有这项能力，也没有对应授权。
    NotGranted,
    /// 策略明令禁止（如 `elevation = Deny`、AI 加配额）。
    PolicyDenied(String),
    /// 目标不存在或已销毁。
    NotFound,
}

/// 判定结论（**严格三态**，不允许第四种）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    /// 允许执行。
    Allow,
    /// 需要审批，必须携带审批种类。
    NeedApproval(ApprovalKind),
    /// 拒绝，必须携带可区分的理由。
    Deny(DenyReason),
}

/// 一次能力请求。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionRequest {
    /// 发起请求的主体 ID。
    pub principal: PrincipalId,
    /// 请求的能力。
    pub capability: Capability,
    /// 受影响的任务（用 `TaskRef` 不用 `TaskId`，见上方裁定）。
    pub task: Option<TaskRef>,
    /// 动作本身（供 `SideEffect` 判定）。
    pub action: Option<String>,
}

/// 授权作用域是否覆盖本次请求。
fn scope_matches(scope: &Scope, request: &ActionRequest) -> bool {
    match scope {
        // 全局授权覆盖一切。
        Scope::Global => true,
        // 主体级授权由内核在授予时绑定到主体；这里按「请求带任务」与「不带任务」都覆盖。
        Scope::OwnPrincipal => true,
        // 任务级授权只对明确指定了任务的请求生效。
        Scope::OwnTask => request.task.is_some(),
    }
}

/// **纯函数**权限判定（PRD §4.4 的 33 条规则）。
///
/// 核心不变量：
/// - **任何 `Allow` 都必须有匹配授权**：缺省 `Grant`（空切片）下返回 `Allow` 的格数为 0；
///   人主体的「默认能力」由内核在创建主体时授予 `Scope::Global` 表达。
/// - 跨主体（请求声称的主体与调用主体不一致）永远 `Deny(CrossPrincipal)`。
/// - AI 不得为自己加配额（`ChangeBudget`）；程序默认禁止用人的上下文。
/// - AI 的副作用动作 / 用人上下文 / 建销上下文 → `NeedApproval(kind)`；
///   程序的副作用动作必须被 Task 显式声明，否则 `Deny(ProgramDefault)`。
pub fn decide(
    principal: &Principal,
    request: &ActionRequest,
    grants: &[Grant],
    policy: &TaskPolicy,
) -> Decision {
    // 跨主体：请求声称的主体与实际调用主体不一致。
    if request.principal != principal.id {
        return Decision::Deny(DenyReason::CrossPrincipal);
    }

    let capability = request.capability;

    // 策略硬门禁：即使有授权也不能越过。
    match capability {
        Capability::ChangeBudget => {
            if principal.kind != PrincipalKind::Human {
                return Decision::Deny(DenyReason::PolicyDenied("AI 与程序不得为自己加配额".to_string()));
            }
        }
        Capability::UseHumanContext => {
            if principal.kind == PrincipalKind::Program {
                return Decision::Deny(DenyReason::ProgramDefault);
            }
        }
        Capability::ElevateMode if policy.elevation == ElevationPolicy::Deny => {
            return Decision::Deny(DenyReason::PolicyDenied("策略禁止提升运行模式".to_string()));
        }
        _ => {}
    }

    // 显式授权核对：任何 Allow 都必须有匹配 grant。
    let granted = grants.iter().any(|grant| {
        grant.caps.contains(&capability) && scope_matches(&grant.scope, request)
    });

    match principal.kind {
        PrincipalKind::Human => {
            if granted {
                Decision::Allow
            } else {
                Decision::Deny(DenyReason::NotGranted)
            }
        }
        PrincipalKind::Ai => match capability {
            Capability::SideEffect(kind) => Decision::NeedApproval(kind),
            Capability::UseHumanContext => Decision::NeedApproval(ApprovalKind::UseHumanContext),
            // 「需审批」的上下文建销按「环境边界变更」归到站外导航类审批。
            Capability::CreateContext | Capability::DestroyContext => {
                Decision::NeedApproval(ApprovalKind::Navigate)
            }
            Capability::ReadVisual | Capability::Look => {
                if policy.allow_look && granted {
                    Decision::Allow
                } else {
                    Decision::Deny(DenyReason::NotGranted)
                }
            }
            Capability::ElevateMode => {
                // 「仅自动升级或策略允许」= 策略 Deny 时上面的硬门禁已拒绝；
                // 策略 Auto 时仍须显式授权（AI 的每项能力都必须显式授予）。
                if granted {
                    Decision::Allow
                } else {
                    Decision::Deny(DenyReason::NotGranted)
                }
            }
            _ => {
                if granted {
                    Decision::Allow
                } else {
                    Decision::Deny(DenyReason::NotGranted)
                }
            }
        },
        PrincipalKind::Program => match capability {
            Capability::SideEffect(_) => {
                if granted {
                    Decision::Allow
                } else {
                    Decision::Deny(DenyReason::ProgramDefault)
                }
            }
            Capability::UseHumanContext => Decision::Deny(DenyReason::ProgramDefault),
            Capability::CreateContext | Capability::DestroyContext => {
                // 「需作用域」：必须拿到 Global 显式授权。
                let has_global = grants.iter().any(|grant| {
                    grant.caps.contains(&capability) && grant.scope == Scope::Global
                });
                if has_global {
                    Decision::Allow
                } else {
                    Decision::Deny(DenyReason::NotGranted)
                }
            }
            Capability::ReadVisual | Capability::Look => {
                if policy.allow_look && granted {
                    Decision::Allow
                } else {
                    Decision::Deny(DenyReason::NotGranted)
                }
            }
            _ => {
                if granted {
                    Decision::Allow
                } else {
                    Decision::Deny(DenyReason::ProgramDefault)
                }
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 缺省策略一律不授权() {
        let policy = TaskPolicy::default();
        assert!(!policy.allow_human_context);
        assert!(!policy.allow_look);
        assert!(!policy.allow_model);
        assert_eq!(policy.elevation, ElevationPolicy::Auto);
    }

    #[test]
    fn 策略可逐字段覆盖() {
        let policy = TaskPolicy { allow_look: true, elevation: ElevationPolicy::Deny, ..TaskPolicy::default() };
        assert!(policy.allow_look);
        assert!(!policy.allow_human_context, "未指定的字段必须保持缺省值");
        assert_eq!(policy.elevation, ElevationPolicy::Deny);
    }

    #[test]
    fn 步任务能力按既有矩阵核对授权() {
        // D-40：新变体不新增矩阵规则，只落到 AI / 程序的既有授权核对分支。
        let mut grants_ai = Vec::new();
        let program = Principal::new(crate::PrincipalId::new(7), PrincipalKind::Program, "步驱动器");
        let request = ActionRequest {
            principal: program.id,
            capability: Capability::StepTask,
            task: None,
            action: Some("task.step".to_string()),
        };
        // 未授权：程序默认拒绝。
        assert_eq!(
            decide(&program, &request, &grants_ai, &TaskPolicy::default()),
            Decision::Deny(DenyReason::ProgramDefault)
        );
        // 显式授权后放行。
        grants_ai.push(Grant { caps: vec![Capability::StepTask], scope: Scope::Global });
        assert_eq!(
            decide(&program, &request, &grants_ai, &TaskPolicy::default()),
            Decision::Allow
        );

        let ai = Principal::new(crate::PrincipalId::new(8), PrincipalKind::Ai, "步助手");
        let ai_request = ActionRequest {
            principal: ai.id,
            capability: Capability::StepTask,
            task: None,
            action: Some("task.step".to_string()),
        };
        assert_eq!(
            decide(&ai, &ai_request, &[], &TaskPolicy::default()),
            Decision::Deny(DenyReason::NotGranted)
        );
        assert_eq!(
            decide(&ai, &ai_request, &grants_ai, &TaskPolicy::default()),
            Decision::Allow
        );
    }
}
