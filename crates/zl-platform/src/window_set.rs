//! 多窗口集合的承载类型（E15a）。
//!
//! 本批次只定义类型与字段，**不实现**打开、轮询与关闭：窗口语义属于
//! 批次 C 的 E15a，届时在这里补齐，且不往内核层泄漏任何平台分支。

/// 一个窗口条目的标识（进程内单调，由 E15a 分配）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WindowKey(pub u64);

/// 多窗口集合的类型骨架。
///
/// 目前只提供空集合的构造与只读查询；`open` / `poll_any` / `close`
/// 将在 E15a 按同一个类型补齐，因此现在就把字段定下来，避免后续改公开形状。
#[derive(Debug, Default)]
pub struct WindowSet {
    /// 下一个窗口标识（严格递增，不复用）。
    next_key: u64,
}

impl WindowSet {
    /// 构造一个空集合。
    pub fn new() -> WindowSet {
        WindowSet { next_key: 1 }
    }

    /// 当前窗口标识的下一个取值（只读，E15a 分配时用）。
    pub fn next_key(&self) -> WindowKey {
        WindowKey(self.next_key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 窗口集合骨架可构造() {
        let set = WindowSet::new();
        assert_eq!(set.next_key(), WindowKey(1));
    }
}
