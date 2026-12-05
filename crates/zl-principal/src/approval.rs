//! 审批种类。
//!
//! 从 `zl-netctx` 迁入（裁定 C-19）：审批流（E09）与网络上下文绑定流
//! 必须用**同一个** [`ApprovalKind`]，否则「AI 用人的上下文要审批」
//! 会在权限判定与执行核验两处得到不同的审批种类。
//! 对外路径 `zl_netctx::ApprovalKind` 保持不变。

use std::fmt;

use crate::{ApprovalId, PrincipalId};
use crate::policy::TaskRef;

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
    /// 导出网络上下文（M8 D-35：导出必须经人确认，N-A3）。
    ExportNetworkContext,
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
            ApprovalKind::ExportNetworkContext => "导出网络上下文",
        }
    }
}

impl fmt::Display for ApprovalKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

// ---- A10 / E09：审批流 ----

/// 审批请求。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApprovalRequest {
    /// 审批 ID（由 [`ApprovalLog`] 单调分配）。
    pub id: ApprovalId,
    /// 目标任务（用 `TaskRef` 避免成环）。
    pub task: TaskRef,
    /// 审批种类。
    pub kind: ApprovalKind,
    /// 动作摘要。
    pub action: String,
    /// 请求发起人。
    pub requested_by: PrincipalId,
}

/// 审批结论。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApprovalOutcome {
    /// 批准。
    Approved,
    /// 拒绝。
    Rejected,
}

/// 审批记录。**必须含审批人主体 ID 与时间戳**（E09 ③）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApprovalRecord {
    /// 原始请求。
    pub request: ApprovalRequest,
    /// 审批结论。
    pub outcome: ApprovalOutcome,
    /// 审批人主体 ID。
    pub decided_by: PrincipalId,
    /// 审批时间（epoch 毫秒，来自注入的时钟）。
    pub decided_at_ms: u64,
}

impl ApprovalRecord {
    /// 这条记录的动作摘要（核验时用）。
    fn action(&self) -> &str {
        &self.request.action
    }
}

/// 审批错误。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApprovalError {
    /// 审批 ID 不存在或已裁决过。
    NotFoundOrDecided(ApprovalId),
}

impl fmt::Display for ApprovalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ApprovalError::NotFoundOrDecided(id) => write!(f, "审批 {id} 不存在或已裁决"),
        }
    }
}

impl std::error::Error for ApprovalError {}

/// 审批日志。
#[derive(Debug, Clone, Default)]
pub struct ApprovalLog {
    /// 已裁决的记录（公开的 `records()` 只返回这部分）。
    records: Vec<ApprovalRecord>,
    /// 待裁决的请求（登记后、裁决前）。
    pending: Vec<ApprovalRequest>,
    /// 下一个审批 ID（从 1 开始；0 保留给「尚未申请」）。
    next_id: u64,
}

impl ApprovalLog {
    /// 登记一个审批请求，返回其 ID。登记不产生裁决记录。
    pub fn request(&mut self, mut request: ApprovalRequest) -> ApprovalId {
        let id = ApprovalId(self.next_id.max(1));
        self.next_id = id.0.saturating_add(1);
        request.id = id;
        self.pending.push(request);
        id
    }

    /// 裁决一个请求。重复裁决同一 ID 返回错误。
    pub fn decide(
        &mut self,
        id: ApprovalId,
        outcome: ApprovalOutcome,
        by: PrincipalId,
        at_ms: u64,
    ) -> Result<(), ApprovalError> {
        // request() 只登记待裁决请求；这里把它提升为带结论的记录。
        let pending = self.pending.iter().find(|request| request.id == id).cloned();
        let Some(request) = pending else {
            return Err(ApprovalError::NotFoundOrDecided(id));
        };
        if self.records.iter().any(|record| record.request.id == id) {
            return Err(ApprovalError::NotFoundOrDecided(id));
        }
        self.records.push(ApprovalRecord { request, outcome, decided_by: by, decided_at_ms: at_ms });
        Ok(())
    }

    /// 取一条已裁决的记录。
    pub fn record(&self, id: ApprovalId) -> Option<&ApprovalRecord> {
        self.records.iter().find(|record| record.request.id == id)
    }

    /// 全部已裁决记录（按裁决顺序）。
    pub fn records(&self) -> &[ApprovalRecord] {
        &self.records
    }
}

/// 拒绝执行的原因（E09 ① 的 `Denied`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Denied {
    /// 没有审批记录。
    NoApproval,
    /// 被拒绝。
    Rejected,
    /// 已批准过，但动作已执行过一次（批准只生效一次）。
    AlreadyExecuted,
}

/// **纯函数**核验：这条动作现在能不能执行。
///
/// 判定过程不修改任何状态；`executed` 由调用方维护「已执行动作摘要」，
/// 用来实现「批准后动作只执行一次」（E09 ④）。
pub fn verify_approval<'a>(
    log: &'a ApprovalLog,
    task: &TaskRef,
    action: &str,
    executed: &[String],
) -> Result<&'a ApprovalRecord, Denied> {
    let records: Vec<&ApprovalRecord> = log
        .records()
        .iter()
        .filter(|record| &record.request.task == task && record.action() == action)
        .collect();
    if records.is_empty() {
        return Err(Denied::NoApproval);
    }
    // 拒绝优先：任一记录拒绝了这条动作，就再也不能执行。
    if records.iter().any(|record| record.outcome == ApprovalOutcome::Rejected) {
        return Err(Denied::Rejected);
    }
    let approved = records
        .iter()
        .find(|record| record.outcome == ApprovalOutcome::Approved)
        .copied()
        .ok_or(Denied::NoApproval)?;
    if executed.iter().any(|done| done == action) {
        return Err(Denied::AlreadyExecuted);
    }
    Ok(approved)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 全部审批种类都有中文说明() {
        let kinds = [
            ApprovalKind::Submit,
            ApprovalKind::Purchase,
            ApprovalKind::Send,
            ApprovalKind::Delete,
            ApprovalKind::Navigate,
            ApprovalKind::UseHumanContext,
            ApprovalKind::ExportNetworkContext,
        ];
        for kind in kinds {
            assert!(!kind.label().is_empty());
            assert_eq!(kind.to_string(), kind.label());
        }
    }

    #[test]
    fn 导出网络上下文的审批文案与裁定一致() {
        // M8 D-35：新增变体的中文 label 以裁定原文为准。
        assert_eq!(ApprovalKind::ExportNetworkContext.label(), "导出网络上下文");
    }

    #[test]
    fn 人的网络上下文审批文案与旧路径一致() {
        assert_eq!(ApprovalKind::UseHumanContext.label(), "使用人的网络上下文");
    }
}
