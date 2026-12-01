//! 就绪队列（E11）。
//!
//! 排序键固定为 **`(priority 降序, submitted_seq 升序)`**；`submitted_seq`
//! 由队列在入队时分配，不写进 `Task`。队列**不抢占**：已经出队的任务不会被
//! 后来提交的高优先级任务夺回执行权。

use zl_task::TaskId;

/// 就绪队列的一个条目。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReadyEntry {
    /// 任务标识。
    pub task: TaskId,
    /// 优先级，数值大者优先。
    pub priority: i32,
    /// 提交序号（由队列分配，同优先级按它升序）。
    pub submitted_seq: u64,
}

/// 就绪队列。
///
/// `pop` 同时承担并发名额分配：已有 `max_concurrent` 个任务在跑时返回 `None`，
/// 即使队列里还有条目。这样峰值并发数不会越过上限。
#[derive(Debug, Clone)]
pub struct ReadyQueue {
    /// 等待中的条目。
    entries: Vec<ReadyEntry>,
    /// 下一个提交序号（从 1 开始）。
    next_seq: u64,
    /// 并发上限；0 按 1 处理，避免调度永久停滞。
    concurrency_limit: usize,
    /// 当前运行中的任务数。
    running: usize,
    /// 历史峰值并发数。
    peak_running: usize,
}

impl ReadyQueue {
    /// 新建队列。`max_concurrent == 0` 时按 1 处理。
    pub fn new(max_concurrent: usize) -> ReadyQueue {
        ReadyQueue {
            entries: Vec::new(),
            next_seq: 1,
            concurrency_limit: max_concurrent.max(1),
            running: 0,
            peak_running: 0,
        }
    }

    /// 入队并分配提交序号。
    pub fn push(&mut self, task: TaskId, priority: i32) {
        self.entries.push(ReadyEntry {
            task,
            priority,
            submitted_seq: self.next_seq,
        });
        self.next_seq += 1;
    }

    /// 按排序键出队；队列为空或并发名额已满时返回 `None`。
    pub fn pop(&mut self) -> Option<ReadyEntry> {
        if self.running >= self.concurrency_limit {
            return None;
        }
        if self.entries.is_empty() {
            return None;
        }
        let mut best = 0usize;
        for (index, entry) in self.entries.iter().enumerate().skip(1) {
            if (entry.priority, std::cmp::Reverse(entry.submitted_seq))
                > (self.entries[best].priority, std::cmp::Reverse(self.entries[best].submitted_seq))
            {
                best = index;
            }
        }
        let entry = self.entries.remove(best);
        self.running += 1;
        self.peak_running = self.peak_running.max(self.running);
        Some(entry)
    }

    /// 等待中的条目数量。
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// 等待队列是否为空。
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// 当前运行中的任务数。
    pub fn running(&self) -> usize {
        self.running
    }

    /// 历史峰值并发数。
    pub fn max_concurrent(&self) -> usize {
        self.peak_running
    }

    /// 任务完成，释放并发名额（不会低于 0）。
    pub fn finish(&mut self) {
        self.running = self.running.saturating_sub(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 缺省优先级为零() {
        let mut queue = ReadyQueue::new(1);
        queue.push(TaskId(1), 0);
        assert_eq!(queue.pop(), Some(ReadyEntry { task: TaskId(1), priority: 0, submitted_seq: 1 }));
    }

    #[test]
    fn 并发上限为零时按一处理() {
        let mut queue = ReadyQueue::new(0);
        queue.push(TaskId(1), 0);
        queue.push(TaskId(2), 0);
        assert!(queue.pop().is_some());
        assert!(queue.pop().is_none(), "名额已满时不能再出队");
    }
}
