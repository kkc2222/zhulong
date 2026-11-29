//! 时间线：事件、导出与产物累积（A6 骨架 + A8 补全）。
//!
//! `TimelineKind` 用显式 `u16` 编号，只增不复用（§9.4）。时间线只存**可复现**
//! 的数据：`t_mono_ns` 是内核注入的绝对单调纳秒（D-05），`wall_ms` 在 M5 恒为
//! `None`（§8.4）；因此冻结时钟下同一输入的事件时间逐条相等（D-04 ③）。
//!
//! 产物累积遵循 [`TimelinePolicy`]：字节数超过 `max_artifact_bytes` 后，
//! 后续产物只记摘要不存内容。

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
    // 「只增不复用」的编号约定因此不受影响（D-03）。
    /// 配额检查。
    QuotaChecked = 11,
    /// 任务结束。
    Finished = 12,
    /// 网络事件。
    NetEvent = 13,
}

impl TimelineKind {
    /// 事件类型的稳定字符串名（导出用），与变体名逐字一致。
    pub fn name(self) -> &'static str {
        match self {
            TimelineKind::StateChange => "StateChange",
            TimelineKind::Scheduled => "Scheduled",
            TimelineKind::StepStarted => "StepStarted",
            TimelineKind::StepFinished => "StepFinished",
            TimelineKind::Artifact => "Artifact",
            TimelineKind::ModeChanged => "ModeChanged",
            TimelineKind::ApprovalRequested => "ApprovalRequested",
            TimelineKind::ApprovalDecided => "ApprovalDecided",
            TimelineKind::QuotaChecked => "QuotaChecked",
            TimelineKind::Finished => "Finished",
            TimelineKind::NetEvent => "NetEvent",
        }
    }
}

/// 时间线事件。
#[derive(Debug, Clone, PartialEq)]
pub struct TimelineEvent {
    /// 递增序号。
    pub seq: u64,
    /// `Clock::monotonic_ns()` 的**绝对单调纳秒**（D-05，非相对创建）。
    pub t_mono_ns: u64,
    /// 墙钟毫秒；**M5 恒为 `None`**（导出格式 v1 的预留位）。
    pub wall_ms: Option<u64>,
    /// 事件类型。
    pub kind: TimelineKind,
    /// 事件数据（JSON 形态）。
    pub data: Value,
}

/// 产物是否可以保留内容，还是因超限只记摘要。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArtifactDisposition {
    /// 未超限：保留完整内容。
    Keep,
    /// 已超限：只记摘要，不存内容。
    SummaryOnly,
}

/// 时间线。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Timeline {
    /// 事件列表。
    events: Vec<TimelineEvent>,
    /// 产物保留策略。
    policy: TimelinePolicy,
    /// 已累计的产物字节数。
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

    /// 记录一个即将写入的产物字节数，返回其内容处置方式。
    ///
    /// 累计字节数超过 `max_artifact_bytes` 且策略要求丢弃时，返回
    /// [`ArtifactDisposition::SummaryOnly`]；否则返回 [`ArtifactDisposition::Keep`]。
    /// 判定是**纯的累计**：同一序列调用两次得到相同结论。
    pub fn note_artifact(&mut self, bytes: u64) -> ArtifactDisposition {
        self.artifact_bytes = self.artifact_bytes.saturating_add(bytes);
        if self.policy.drop_payload_when_exceeded && self.artifact_bytes > self.policy.max_artifact_bytes {
            ArtifactDisposition::SummaryOnly
        } else {
            ArtifactDisposition::Keep
        }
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

    #[test]
    fn 导出为固定键序的数组且冻结时间逐条相等() {
        let mut a = Timeline::default();
        let mut b = Timeline::default();
        for timeline in [&mut a, &mut b] {
            let mut data = Value::object();
            data.insert("from", Value::String("Created".to_string()));
            data.insert("to", Value::String("Queued".to_string()));
            timeline.push(TimelineKind::StateChange, data, 1_700_000_000_000_000_000, None);
        }
        let ja = zl_json::to_string(&a.export());
        let jb = zl_json::to_string(&b.export());
        assert_eq!(ja, jb, "同一冻结输入导出必须逐条相等（D-04 ③）");
        let parsed: Vec<Value> = match a.export() {
            Value::Array(v) => v,
            _ => panic!("导出必须是数组"),
        };
        let entry = &parsed[0];
        assert_eq!(entry.get("seq"), Some(&Value::Int(0)));
        assert_eq!(entry.get("t_mono_ns"), Some(&Value::Int(1_700_000_000_000_000_000)));
        assert_eq!(entry.get("wall_ms"), Some(&Value::Null));
        assert_eq!(entry.get("kind"), Some(&Value::String("StateChange".to_string())));
    }

    #[test]
    fn 产物超限时只记摘要() {
        let policy = TimelinePolicy { max_artifact_bytes: 100, drop_payload_when_exceeded: true };
        let mut timeline = Timeline::new(policy);
        assert_eq!(timeline.note_artifact(60), ArtifactDisposition::Keep);
        assert_eq!(timeline.note_artifact(40), ArtifactDisposition::Keep, "恰好等于上限仍保留");
        assert_eq!(timeline.note_artifact(1), ArtifactDisposition::SummaryOnly, "越过上限只记摘要");
        assert_eq!(timeline.artifact_bytes(), 101);
    }

    #[test]
    fn 不丢弃策略下超限仍保留内容() {
        let policy = TimelinePolicy { max_artifact_bytes: 10, drop_payload_when_exceeded: false };
        let mut timeline = Timeline::new(policy);
        assert_eq!(timeline.note_artifact(1000), ArtifactDisposition::Keep);
    }
}
