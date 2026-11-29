//! 任务与文档的标识符及分配器。
//!
//! 所有 ID 都是 newtype，**不持久化**：进程重启后从 1 开始重新分配。
//! 导出的 manifest 带 `kernel_start_id` 用来区分不同进程实例（裁定 C-08）。

use std::fmt;

/// 任务 ID（进程内单调，从 1 开始）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TaskId(pub u64);

impl fmt::Display for TaskId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "任务 T-{}", self.0)
    }
}

impl TaskId {
    /// 跨 crate 引用任务的唯一方式：转成 `TaskRef`（形如 `"T-7"`）。
    ///
    /// `zl-principal` 不得依赖 `zl-task`（会成环），因此权限判定的入参用
    /// 字符串引用而不是 `TaskId`。这是为「无环」付的代价（§8 裁定）。
    pub fn as_ref(&self) -> zl_principal::TaskRef {
        zl_principal::TaskRef(format!("T-{}", self.0))
    }
}

/// 文档 ID（每个 Task 内单调，从 1 开始）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DocId(pub u32);

impl fmt::Display for DocId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "文档 D-{}", self.0)
    }
}

/// 审批 ID：定义住在 `zl-principal`，这里再导出保持单一类型。
pub use zl_principal::ApprovalId;

/// 单调 ID 分配器，分配过的 ID 不复用。
///
/// 规格里只列出 `next_task` 一个字段；文档 ID 需要独立计数，故额外补一个
/// 私有 `next_doc` 字段（私有字段不属于公开 API，也不改变分配语义）。
#[derive(Debug, Clone)]
pub struct IdAllocator {
    /// 下一个任务 ID。
    next_task: u64,
    /// 下一个文档 ID。
    next_doc: u32,
}

impl Default for IdAllocator {
    fn default() -> IdAllocator {
        IdAllocator::new()
    }
}

impl IdAllocator {
    /// 新建分配器：两种 ID 都从 1 开始。
    pub fn new() -> IdAllocator {
        IdAllocator { next_task: 1, next_doc: 1 }
    }

    /// 分配一个任务 ID。
    pub fn next_task(&mut self) -> TaskId {
        let id = TaskId(self.next_task);
        self.next_task = self.next_task.saturating_add(1);
        id
    }

    /// 分配一个文档 ID。
    pub fn next_doc(&mut self) -> DocId {
        let id = DocId(self.next_doc);
        self.next_doc = self.next_doc.saturating_add(1);
        id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 两种_id_都从一开始且互不复用() {
        let mut allocator = IdAllocator::new();
        assert_eq!(allocator.next_task(), TaskId(1));
        assert_eq!(allocator.next_doc(), DocId(1));
        assert_eq!(allocator.next_task(), TaskId(2));
        assert_eq!(allocator.next_doc(), DocId(2));
    }

    #[test]
    fn id_文案含可定位信息() {
        assert_eq!(TaskId(7).to_string(), "任务 T-7");
        assert_eq!(DocId(3).to_string(), "文档 D-3");
    }
}
