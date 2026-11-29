//! 时间线的最小骨架（A6）。
//!
//! 这里只提供**事件类型与追加/查询能力**，让 `Task::apply` 能在每次状态改变时留痕。
//! `export()` 与产物累积策略的完整实现属于 A8，本轮不做。
//! `TimelineKind` 用显式 `u16` 编号，只增不复用（§9.4）。

use zl_json::Value;

use crate::task::TimelinePolicy;

/// 时间线事件类型（显式编号，只增不复用）。
///
/// M5 没有「升级」变体：升级由 M7 的 `render_need` 产生，因此 G-01-3 构造性不可达。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub enum TimelineKind {
    /// 状态改变。
    StateChange = 1,
    /// 调度决策。
    Scheduled = 2,
    /// 步开始。
    StepStarted = 3,
    /// 步结束。
    StepFinished = 4,
    /// 产物落盘。
    Artifact = 5,
    /// 模式切换。
    ModeChanged = 6,
    /// 审批请求。
    ApprovalRequested = 7,
    /// 审批裁决。
    ApprovalDecided = 8,
    // 编号 9 / 10 保留给 M7 的升级与回退事件。裁定 C-16 要求 M5 的类型系统
    // 里**没有**升级变体，所以这里留空号而不是定义 `Elevated` / `Demoted`；
    // 「只增不复用」的编号约定因此不受影响。
    /// 配额检查。
    QuotaChecked = 11,
    /// 任务结束。
    Finished = 12,
    /// 网络事件。
    NetEvent = 13,
}

/// 时间线事件。
#[derive(Debug, Clone, PartialEq)]
pub struct TimelineEvent {
    /// 递增序号。
    pub seq: u64,
    /// 相对 Task 创建的单调纳秒（可复现）。
    pub t_mono_ns: u64,
    /// 墙钟毫秒；冻结时钟下为 `None`（不可复现）。
    pub wall_ms: Option<u64>,
    /// 事件类型。
    pub kind: TimelineKind,
    /// 事件数据（JSON 形态）。
    pub data: Value,
}

/// 时间线。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Timeline {
    /// 事件列表。
    events: Vec<TimelineEvent>,
    /// 产物保留策略。
    policy: TimelinePolicy,
    /// 已累计的产物字节数（A8 消费）。
    artifact_bytes: u64,
}

impl Timeline {
    /// 按给定保留策略新建空时间线。
    pub fn new(policy: TimelinePolicy) -> Timeline {
        Timeline { events: Vec::new(), policy, artifact_bytes: 0 }
    }

    /// 追加一条事件，返回它的序号。
    pub fn push(
        &mut self,
        kind: TimelineKind,
        data: Value,
        t_mono_ns: u64,
        wall_ms: Option<u64>,
    ) -> u64 {
        let seq = self.events.len() as u64;
        self.events.push(TimelineEvent { seq, t_mono_ns, wall_ms, kind, data });
        seq
    }

    /// 全部事件（按追加顺序）。
    pub fn events(&self) -> &[TimelineEvent] {
        &self.events
    }

    /// 事件数量。
    pub fn len(&self) -> usize {
        self.events.len()
    }

    /// 是否没有事件。
    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    /// 当前保留策略。
    pub fn policy(&self) -> TimelinePolicy {
        self.policy
    }

    /// 已累计的产物字节数。
    pub fn artifact_bytes(&self) -> u64 {
        self.artifact_bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 事件按追加顺序编号且数据保序() {
        let mut timeline = Timeline::default();
        let mut data = Value::object();
        data.insert("甲", Value::Int(1));
        data.insert("乙", Value::Int(2));
        assert_eq!(timeline.push(TimelineKind::StateChange, data.clone(), 0, None), 0);
        assert_eq!(timeline.push(TimelineKind::Scheduled, Value::Null, 1, None), 1);
        assert_eq!(timeline.len(), 2);
        assert_eq!(timeline.events()[0].data, data);
        assert_eq!(timeline.events()[1].seq, 1);
        assert_eq!(timeline.events()[1].t_mono_ns, 1);
    }

    #[test]
    fn 事件类型编号显式且不含升级变体() {
        assert_eq!(TimelineKind::StateChange as u16, 1);
        assert_eq!(TimelineKind::ApprovalDecided as u16, 8);
        assert_eq!(TimelineKind::QuotaChecked as u16, 11, "9 / 10 是保留空号");
        assert_eq!(TimelineKind::NetEvent as u16, 13);
        // 编译期事实：C-16 要求 M5 没有升级类变体，这里防回归。
        let names = [
            TimelineKind::StateChange,
            TimelineKind::Scheduled,
            TimelineKind::StepStarted,
            TimelineKind::StepFinished,
            TimelineKind::Artifact,
            TimelineKind::ModeChanged,
            TimelineKind::ApprovalRequested,
            TimelineKind::ApprovalDecided,
            TimelineKind::QuotaChecked,
            TimelineKind::Finished,
            TimelineKind::NetEvent,
        ];
        let dump = format!("{names:?}");
        assert!(!dump.contains("Elevated") && !dump.contains("Demoted"));
        assert_eq!(names.len(), 11, "M5 只有 11 个时间线事件类型");
    }
}
