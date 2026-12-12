//! 多窗口任务条：只维护「窗口标识的创建顺序 + 当前任务」。
//!
//! 这是纯逻辑状态机，不认识窗口对象、平台后端或系统消息；
//! 与任务内核的任务标识、时间线互不引用。

use zl_platform::WindowKey;

/// 任务条上限：`Alt+1..9` 对应 9 个任务槽。
pub const MAX_TASKS: usize = 9;

/// 逻辑任务条：按创建顺序保存存活的窗口标识，并记住当前任务。
///
/// 纯函数、无平台依赖；所有越界操作都返回 `false` / `None` 且状态全不变。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskStrip {
    /// 存活任务标识，按创建顺序排列。
    order: Vec<WindowKey>,
    /// 当前任务标识；空任务条为 `None`。
    active: Option<WindowKey>,
}

impl TaskStrip {
    /// 构造空任务条。
    pub fn new() -> TaskStrip {
        TaskStrip { order: Vec::new(), active: None }
    }

    /// 登记新任务：已达上限或标识重复时返回 `false` 且状态全不变。
    ///
    /// 只有原任务条为空时才把当前任务设为新标识；
    /// 非空时保持当前任务不变，新窗口成为当前由调用方显式聚焦。
    pub fn open(&mut self, key: WindowKey) -> bool {
        if self.order.len() >= MAX_TASKS || self.order.contains(&key) {
            return false;
        }
        if self.order.is_empty() {
            self.active = Some(key);
        }
        self.order.push(key);
        true
    }

    /// 关闭任务：不存在时返回 `false` 且状态全不变。
    ///
    /// 关非当前任务时当前任务不变；关当前任务时取「后一个优先、末尾回绕首个」；
    /// 关掉最后一项时当前任务变为 `None`。
    pub fn close(&mut self, key: WindowKey) -> bool {
        let Some(position) = self.order.iter().position(|&item| item == key) else {
            return false;
        };
        self.order.remove(position);
        if self.active == Some(key) {
            self.active = if self.order.is_empty() {
                None
            } else if position < self.order.len() {
                Some(self.order[position])
            } else {
                Some(self.order[0])
            };
        }
        true
    }

    /// 聚焦已有任务：存在则设为当前并返回 `true`，否则状态不变并返回 `false`。
    pub fn focus(&mut self, key: WindowKey) -> bool {
        if !self.order.contains(&key) {
            return false;
        }
        self.active = Some(key);
        true
    }

    /// 循环到下一个任务：当前任务按创建顺序前移一位，末尾回绕首个。
    ///
    /// 空任务条返回 `None` 且状态不变。
    pub fn next(&mut self) -> Option<WindowKey> {
        if self.order.is_empty() {
            return None;
        }
        let position = self
            .active
            .and_then(|active| self.order.iter().position(|&item| item == active))
            .unwrap_or(0);
        let next = (position + 1) % self.order.len();
        self.active = Some(self.order[next]);
        Some(self.order[next])
    }

    /// 直达第 `n` 个任务（`n` 从 1 开始）：越界时返回 `None` 且状态全不变。
    pub fn nth(&mut self, n: usize) -> Option<WindowKey> {
        if n == 0 || n > self.order.len() {
            return None;
        }
        let key = self.order[n - 1];
        self.active = Some(key);
        Some(key)
    }

    /// 只读当前任务。
    pub fn active(&self) -> Option<WindowKey> {
        self.active
    }

    /// 只读创建顺序快照。
    pub fn keys(&self) -> Vec<WindowKey> {
        self.order.clone()
    }

    /// 当前任务数量。
    pub fn len(&self) -> usize {
        self.order.len()
    }

    /// 任务条是否为空。
    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }
}

impl Default for TaskStrip {
    fn default() -> TaskStrip {
        TaskStrip::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn 键(序号: u64) -> WindowKey {
        WindowKey(序号)
    }

    #[test]
    fn 空任务条初值与默认构造一致() {
        let strip = TaskStrip::new();
        assert!(strip.is_empty());
        assert_eq!(strip.len(), 0);
        assert_eq!(strip.active(), None);
        assert!(strip.keys().is_empty());
        assert_eq!(strip, TaskStrip::default());
    }

    #[test]
    fn 首个任务登记后自动成为当前任务() {
        let mut strip = TaskStrip::new();
        assert!(strip.open(键(1)));
        assert_eq!(strip.keys(), vec![键(1)]);
        assert_eq!(strip.active(), Some(键(1)));
    }

    #[test]
    fn 后续登记不夺取当前任务() {
        let mut strip = TaskStrip::new();
        assert!(strip.open(键(1)));
        assert!(strip.open(键(2)));
        assert!(strip.open(键(3)));
        assert_eq!(strip.keys(), vec![键(1), 键(2), 键(3)]);
        assert_eq!(strip.active(), Some(键(1)), "新窗成为当前由循环显式聚焦");
    }

    #[test]
    fn 重复登记返回假且状态全不变() {
        let mut strip = TaskStrip::new();
        assert!(strip.open(键(1)));
        assert!(strip.open(键(2)));
        let before = strip.clone();
        assert!(!strip.open(键(2)));
        assert_eq!(strip, before);
    }

    #[test]
    fn 第十次登记返回假且状态全不变() {
        let mut strip = TaskStrip::new();
        for index in 1..=MAX_TASKS as u64 {
            assert!(strip.open(键(index)), "第 {index} 个任务应登记成功");
        }
        let before = strip.clone();
        assert!(!strip.open(键(10)), "超出上限不得登记");
        assert_eq!(strip, before);
        assert_eq!(strip.len(), MAX_TASKS);
    }

    #[test]
    fn 关闭非当前任务保持当前任务() {
        let mut strip = TaskStrip::new();
        for index in 1..=3 {
            strip.open(键(index));
        }
        assert!(strip.focus(键(2)));
        assert!(strip.close(键(1)));
        assert_eq!(strip.keys(), vec![键(2), 键(3)]);
        assert_eq!(strip.active(), Some(键(2)));
    }

    #[test]
    fn 关闭当前中间任务取后一个() {
        let mut strip = TaskStrip::new();
        for index in 1..=3 {
            strip.open(键(index));
        }
        assert!(strip.focus(键(2)));
        assert!(strip.close(键(2)));
        assert_eq!(strip.keys(), vec![键(1), 键(3)]);
        assert_eq!(strip.active(), Some(键(3)));
    }

    #[test]
    fn 关闭当前末尾任务回绕首个() {
        let mut strip = TaskStrip::new();
        for index in 1..=3 {
            strip.open(键(index));
        }
        assert!(strip.focus(键(3)));
        assert!(strip.close(键(3)));
        assert_eq!(strip.keys(), vec![键(1), 键(2)]);
        assert_eq!(strip.active(), Some(键(1)));
    }

    #[test]
    fn 关闭最后一项后任务条清空() {
        let mut strip = TaskStrip::new();
        assert!(strip.open(键(1)));
        assert!(strip.close(键(1)));
        assert!(strip.is_empty());
        assert_eq!(strip.active(), None);
    }

    #[test]
    fn 关闭不存在与重复关闭均无副作用() {
        let mut strip = TaskStrip::new();
        strip.open(键(1));
        strip.open(键(2));
        let before = strip.clone();
        assert!(!strip.close(键(99)));
        assert_eq!(strip, before);
        assert!(strip.close(键(2)));
        assert!(!strip.close(键(2)), "二次关闭应返回假");
        assert_eq!(strip.keys(), vec![键(1)]);
    }

    #[test]
    fn 循环切换按创建顺序前移并回绕() {
        let mut strip = TaskStrip::new();
        for index in 1..=3 {
            strip.open(键(index));
        }
        assert_eq!(strip.next(), Some(键(2)));
        assert_eq!(strip.next(), Some(键(3)));
        assert_eq!(strip.next(), Some(键(1)));
        assert_eq!(strip.active(), Some(键(1)));
    }

    #[test]
    fn 空任务条与单任务循环的阴性对照() {
        let mut strip = TaskStrip::new();
        assert_eq!(strip.next(), None);
        assert!(strip.is_empty());
        assert!(strip.open(键(1)));
        assert_eq!(strip.next(), Some(键(1)), "单任务循环回到自身");
        assert_eq!(strip.active(), Some(键(1)));
    }

    #[test]
    fn 序号直达命中时更新当前任务() {
        let mut strip = TaskStrip::new();
        for index in 1..=3 {
            strip.open(键(index));
        }
        assert_eq!(strip.nth(2), Some(键(2)));
        assert_eq!(strip.active(), Some(键(2)));
        assert_eq!(strip.nth(3), Some(键(3)));
        assert_eq!(strip.active(), Some(键(3)));
    }

    #[test]
    fn 序号越界阴性对照状态全不变() {
        let mut strip = TaskStrip::new();
        strip.open(键(1));
        strip.open(键(2));
        let before = strip.clone();
        assert_eq!(strip.nth(0), None);
        assert_eq!(strip, before);
        assert_eq!(strip.nth(3), None);
        assert_eq!(strip, before);
        assert_eq!(strip.nth(9), None);
        assert_eq!(strip, before);
    }

    #[test]
    fn 聚焦已存在任务成功聚焦不存在任务无副作用() {
        let mut strip = TaskStrip::new();
        strip.open(键(1));
        strip.open(键(2));
        strip.open(键(3));
        assert!(strip.focus(键(3)));
        assert_eq!(strip.active(), Some(键(3)));
        let before = strip.clone();
        assert!(!strip.focus(键(99)));
        assert_eq!(strip, before);
    }
}
