//! 定时器绑定骨架（P1 / M6-14）：`setTimeout` / `setInterval` 与 `Timer_Now` 对齐。

use zl_js::{HostContext, JsError, JsErrorKind, ObjectHandle, Value};

/// 定时器编号。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TimerId(pub u64);

/// 一条定时器记录。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Timer {
    id: TimerId,
    due_ms: u64,
    interval_ms: Option<u64>,
}

/// 冻结时钟下顺序确定的定时器表。
#[derive(Debug, Clone, Default)]
pub struct TimerTable {
    next_id: u64,
    timers: Vec<Timer>,
}

impl TimerTable {
    /// 新建空表。
    pub fn new() -> TimerTable {
        TimerTable { next_id: 1, timers: Vec::new() }
    }

    /// 注册一次性定时器，返回编号。
    pub fn set_timeout(&mut self, now_ms: u64, delay_ms: u64) -> TimerId {
        self.insert(now_ms.saturating_add(delay_ms), None)
    }

    /// 注册周期定时器，返回编号。
    pub fn set_interval(&mut self, now_ms: u64, interval_ms: u64) -> TimerId {
        self.insert(now_ms.saturating_add(interval_ms), Some(interval_ms))
    }

    /// 插入一条记录（内部唯一分配点）。
    fn insert(&mut self, due_ms: u64, interval_ms: Option<u64>) -> TimerId {
        let id = TimerId(self.next_id);
        self.next_id = self.next_id.saturating_add(1);
        self.timers.push(Timer { id, due_ms, interval_ms });
        id
    }

    /// 取消定时器；不存在返回 `false`。
    pub fn cancel(&mut self, id: TimerId) -> bool {
        let before = self.timers.len();
        self.timers.retain(|timer| timer.id != id);
        self.timers.len() < before
    }

    /// 到期时刻（按编号查询）。
    pub fn due_at(&self, id: TimerId) -> Option<u64> {
        self.timers.iter().find(|timer| timer.id == id).map(|timer| timer.due_ms)
    }

    /// 到期的编号列表，按 `(到期时刻, 编号)` 排序，冻结时钟下确定。
    pub fn due_ids(&self, now_ms: u64) -> Vec<TimerId> {
        let mut due: Vec<(u64, TimerId)> = self
            .timers
            .iter()
            .filter(|timer| timer.due_ms <= now_ms)
            .map(|timer| (timer.due_ms, timer.id))
            .collect();
        due.sort_by_key(|(at, id)| (*at, id.0));
        due.into_iter().map(|(_, id)| id).collect()
    }

    /// 定时器数量。
    pub fn len(&self) -> usize {
        self.timers.len()
    }

    /// 表是否为空。
    pub fn is_empty(&self) -> bool {
        self.timers.is_empty()
    }
}

/// `setTimeout` 的 P1 骨架：本轮不执行真实回调。
pub fn set_timeout(
    _ctx: &mut dyn HostContext,
    _this: ObjectHandle,
    _args: &[Value],
) -> Result<Value, JsError> {
    Err(JsError::new(
        JsErrorKind::UnsupportedByStub,
        "定时器绑定已登记，但本轮不执行真实回调；请由桩指令驱动 Timer_Now",
    ))
}
