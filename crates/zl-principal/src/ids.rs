//! 主体层持有的标识符。
//!
//! 这两个 ID 从 `zl-netctx` 下沉到这里（裁定 C-02 / C-19）：
//! 网络上下文是**主体拥有的资源**，审批记录也归属主体，
//! 因此 ID 的定义应当和 [`PrincipalId`](crate::PrincipalId) 住在同一层。
//! `zl-netctx` 与原调用方仍走 `zl_netctx::NetworkContextId`，对外路径不变。

use std::fmt;

/// 网络上下文 ID。
///
/// 注册表内单调分配，**分配过的 ID 绝不复用**；销毁后留下墓碑。
/// 元组字段保持公开，既有构造点（`NetworkContextId(1)`）零改动。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NetworkContextId(pub u64);

impl fmt::Display for NetworkContextId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "网络上下文#{}", self.0)
    }
}

/// 审批 ID。
///
/// 由审批日志单调分配，从 `1` 开始；`0` 保留给「尚未申请」的语义。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ApprovalId(pub u64);

impl fmt::Display for ApprovalId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "审批#{}", self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 上下文_id_与审批_id_是不同类型() {
        // 两个 newtype 不能互相赋值：这是「禁止裸 u64 跨层传递」的编译期保障。
        let context = NetworkContextId(7);
        let approval = ApprovalId(7);
        assert_eq!(context.0, approval.0);
        assert_eq!(context.to_string(), "网络上下文#7");
        assert_eq!(approval.to_string(), "审批#7");
    }

    #[test]
    fn id_可按数值排序() {
        let mut ids = vec![NetworkContextId(3), NetworkContextId(1), NetworkContextId(2)];
        ids.sort();
        assert_eq!(ids, vec![NetworkContextId(1), NetworkContextId(2), NetworkContextId(3)]);
    }
}
