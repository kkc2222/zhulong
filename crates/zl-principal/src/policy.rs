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
}
