//! 审批种类。
//!
//! 从 `zl-netctx` 迁入（裁定 C-19）：审批流（E09）与网络上下文绑定流
//! 必须用**同一个** [`ApprovalKind`]，否则「AI 用人的上下文要审批」
//! 会在权限判定与执行核验两处得到不同的审批种类。
//! 对外路径 `zl_netctx::ApprovalKind` 保持不变。

use std::fmt;

/// 需要哪一类审批。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ApprovalKind {
    /// 提交表单。
    Submit,
    /// 下单 / 购买。
    Purchase,
    /// 发送消息。
    Send,
    /// 删除数据。
    Delete,
    /// 导航到站外地址。
    Navigate,
    /// 使用人的网络上下文（含登录态）。
    UseHumanContext,
}

impl ApprovalKind {
    /// 审批种类的中文说明，用于命令行输出、错误文案与任务中心。
    pub fn label(self) -> &'static str {
        match self {
            ApprovalKind::Submit => "提交表单",
            ApprovalKind::Purchase => "下单",
            ApprovalKind::Send => "发送消息",
            ApprovalKind::Delete => "删除数据",
            ApprovalKind::Navigate => "站外导航",
            ApprovalKind::UseHumanContext => "使用人的网络上下文",
        }
    }
}

impl fmt::Display for ApprovalKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 六种审批种类都有中文说明() {
        let kinds = [
            ApprovalKind::Submit,
            ApprovalKind::Purchase,
            ApprovalKind::Send,
            ApprovalKind::Delete,
            ApprovalKind::Navigate,
            ApprovalKind::UseHumanContext,
        ];
        for kind in kinds {
            assert!(!kind.label().is_empty());
            assert_eq!(kind.to_string(), kind.label());
        }
    }

    #[test]
    fn 人的网络上下文审批文案与旧路径一致() {
        assert_eq!(ApprovalKind::UseHumanContext.label(), "使用人的网络上下文");
    }
}
