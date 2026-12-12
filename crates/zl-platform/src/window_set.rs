//! 多窗口集合的承载类型（E15a）。
//!
//! 这里**只做窗口聚合**：打开、轮询、关闭与计数。窗口语义属于内核层，
//! 本模块不认识任务、主体或时间线，也不往内核层泄漏任何平台分支。
//! 平台差异统一由 [`crate::Window`] 门面消化。

use std::collections::BTreeMap;
use std::fmt;
use std::time::Duration;

use crate::{Event, EventSource, Window};

/// 一个窗口条目的标识（进程内单调，由 E15a 分配）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WindowKey(pub u64);

/// 多窗口集合。
///
/// `open` 失败时**不占用** key，也不往集合里留空位，因此「成功打开的窗口」
/// 与「集合里的条目」永远是一一对应的。
pub struct WindowSet {
    /// 下一个窗口标识（严格递增，不复用）。
    next_key: u64,
    /// 已打开的窗口，按标识排序保证遍历顺序稳定。
    windows: BTreeMap<WindowKey, Window>,
}

impl fmt::Debug for WindowSet {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("WindowSet")
            .field("next_key", &self.next_key)
            .field("keys", &self.keys())
            .finish_non_exhaustive()
    }
}

impl Default for WindowSet {
    fn default() -> WindowSet {
        WindowSet::new()
    }
}

impl WindowSet {
    /// 构造一个空集合。
    pub fn new() -> WindowSet {
        WindowSet { next_key: 1, windows: BTreeMap::new() }
    }

    /// 当前窗口标识的下一个取值（只读，E15a 分配时用）。
    pub fn next_key(&self) -> WindowKey {
        WindowKey(self.next_key)
    }

    /// 打开一个窗口并登记进集合。
    ///
    /// 没有桌面会话时由平台层返回中文错误；此时 key 不递增、集合不变。
    pub fn open(
        &mut self,
        title: &str,
        width: u32,
        height: u32,
    ) -> Result<WindowKey, String> {
        let window = Window::open(title, width, height)?;
        let key = WindowKey(self.next_key);
        self.next_key = self.next_key.saturating_add(1);
        self.windows.insert(key, window);
        Ok(key)
    }

    /// 轮询全部窗口，返回第一个拿到的事件及其来源窗口。
    ///
    /// 第一个窗口用带超时的等待，其余窗口用非阻塞轮询：这样总等待时间不会
    /// 随窗口数量线性增长。空集合直接返回 `None`。
    pub fn poll_any(&mut self, timeout: Duration) -> Option<(WindowKey, Event)> {
        if self.windows.is_empty() {
            return None;
        }
        let mut first = true;
        for (&key, window) in self.windows.iter_mut() {
            let event = if first {
                first = false;
                window.wait_event(timeout)
            } else {
                window.poll_event()
            };
            if let Some(event) = event {
                return Some((key, event));
            }
        }
        None
    }

    /// 把一个已经打开的窗口纳入集合，并返回新分配的标识。
    ///
    /// 与 [`WindowSet::open`] 共用同一套标识分配：调用方先建窗口再登记，
    /// 开窗失败时自然不占标识、不留空位。
    pub fn attach(&mut self, window: Window) -> WindowKey {
        let key = WindowKey(self.next_key);
        self.next_key = self.next_key.saturating_add(1);
        self.windows.insert(key, window);
        key
    }

    /// 非阻塞轮询全部窗口，返回首个拿到的事件及其来源窗口。
    ///
    /// 第一个窗口用传入的超时负责节流，其余窗口一律零超时；空集合直接返回 `None`。
    /// 本方法只基于有界等待接口，不会卡在没有消息的背景窗口上。
    pub fn poll_any_nonblocking(&mut self, timeout: Duration) -> Option<(WindowKey, Event)> {
        if self.windows.is_empty() {
            return None;
        }
        let mut first = true;
        for (&key, window) in self.windows.iter_mut() {
            let event = if first {
                first = false;
                window.wait_event(timeout)
            } else {
                window.wait_event(Duration::ZERO)
            };
            if let Some(event) = event {
                return Some((key, event));
            }
        }
        None
    }

    /// 关闭一个窗口；返回是否确实关掉了一个条目。
    pub fn close(&mut self, key: WindowKey) -> bool {
        self.windows.remove(&key).is_some()
    }

    /// 当前活着的窗口数量。
    pub fn len(&self) -> usize {
        self.windows.len()
    }

    /// 集合里没有窗口。
    pub fn is_empty(&self) -> bool {
        self.windows.is_empty()
    }

    /// 按标识只读查询一个窗口（窗口抽样测试用）。
    pub fn window(&self, key: WindowKey) -> Option<&Window> {
        self.windows.get(&key)
    }

    /// 按标识可变查询一个窗口。
    pub fn window_mut(&mut self, key: WindowKey) -> Option<&mut Window> {
        self.windows.get_mut(&key)
    }

    /// 全部活着的窗口标识（按分配顺序）。
    pub fn keys(&self) -> Vec<WindowKey> {
        self.windows.keys().copied().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 窗口集合骨架可构造() {
        let set = WindowSet::new();
        assert_eq!(set.next_key(), WindowKey(1));
        assert!(set.is_empty());
    }

    #[test]
    fn 空集合轮询直接返回无事件() {
        let mut set = WindowSet::new();
        assert_eq!(set.poll_any(Duration::from_millis(1)), None);
    }

    #[test]
    fn 关闭不存在的窗口返回假且不影响计数() {
        let mut set = WindowSet::new();
        assert!(!set.close(WindowKey(99)));
        assert_eq!(set.len(), 0);
        assert_eq!(set.next_key(), WindowKey(1));
    }

    #[test]
    fn 默认集合与新建集合的下一个标识一致() {
        let set = WindowSet::default();
        assert_eq!(set.next_key(), WindowKey(1));
        assert!(set.keys().is_empty());
    }

    #[test]
    fn 空集合的非阻塞轮询直接返回无事件() {
        let mut set = WindowSet::new();
        assert_eq!(set.poll_any_nonblocking(Duration::ZERO), None);
        assert_eq!(set.poll_any_nonblocking(Duration::from_millis(1)), None);
        assert!(set.is_empty());
    }

    #[test]
    fn 非阻塞轮询不改动集合计数与标识分配() {
        let mut set = WindowSet::new();
        let _ = set.poll_any_nonblocking(Duration::from_millis(1));
        assert_eq!(set.len(), 0);
        assert_eq!(set.next_key(), WindowKey(1));
    }

    #[test]
    fn 新增轮询方法只使用有界等待接口() {
        let source = include_str!("window_set.rs");
        let start = source.find("pub fn poll_any_nonblocking").expect("应找到新增轮询方法");
        let end = start + source[start..].find("/// 关闭一个窗口").expect("应找到方法末尾");
        let body = &source[start..end];
        assert!(body.contains("window.wait_event(timeout)"), "首窗应按传入超时等待");
        assert!(body.contains("window.wait_event(Duration::ZERO)"), "其余窗口应零超时等待");
    }
}
