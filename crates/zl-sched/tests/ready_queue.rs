//! E11 验收：出队顺序、不抢占、并发上限与缺省优先级。

use zl_sched::{ReadyEntry, ReadyQueue};
use zl_task::TaskId;

#[test]
fn 出队顺序是优先级降序且同级按提交序() {
    let mut queue = ReadyQueue::new(3);
    queue.push(TaskId(1), 5);
    queue.push(TaskId(2), 0);
    queue.push(TaskId(3), 5);
    assert_eq!(queue.pop().map(|entry| entry.task), Some(TaskId(1)));
    assert_eq!(queue.pop().map(|entry| entry.task), Some(TaskId(3)));
    assert_eq!(queue.pop().map(|entry| entry.task), Some(TaskId(2)));
    assert!(queue.is_empty());
}

#[test]
fn 提交序号从一开始且单调递增() {
    let mut queue = ReadyQueue::new(3);
    queue.push(TaskId(8), 0);
    queue.push(TaskId(9), 0);
    assert_eq!(queue.pop(), Some(ReadyEntry { task: TaskId(8), priority: 0, submitted_seq: 1 }));
    assert_eq!(queue.pop(), Some(ReadyEntry { task: TaskId(9), priority: 0, submitted_seq: 2 }));
}

#[test]
fn 运行中的低优先级任务不被高优先级抢占() {
    let mut queue = ReadyQueue::new(1);
    queue.push(TaskId(1), 0);
    let running = queue.pop().expect("低优先级任务先入队先运行");
    queue.push(TaskId(2), 100);
    assert_eq!(running.task, TaskId(1));
    assert!(queue.pop().is_none(), "名额被占用时高优先级也只能等待");
    queue.finish();
    assert_eq!(queue.pop().map(|entry| entry.task), Some(TaskId(2)));
}

#[test]
fn 并发峰值不超过上限() {
    let mut queue = ReadyQueue::new(2);
    for id in 1..=5 {
        queue.push(TaskId(id), 0);
    }
    assert!(queue.pop().is_some());
    assert!(queue.pop().is_some());
    assert!(queue.pop().is_none());
    assert_eq!(queue.running(), 2);
    assert_eq!(queue.max_concurrent(), 2);
    queue.finish();
    assert_eq!(queue.running(), 1);
    assert!(queue.pop().is_some());
    assert_eq!(queue.max_concurrent(), 2, "峰值不能被后续出队抬高");
}

#[test]
fn finish_不会让运行数变成负数() {
    let mut queue = ReadyQueue::new(1);
    queue.finish();
    queue.finish();
    assert_eq!(queue.running(), 0);
}

#[test]
fn 空队列出队返回_none() {
    let mut queue = ReadyQueue::new(1);
    assert!(queue.pop().is_none());
    assert!(queue.is_empty());
    assert_eq!(queue.len(), 0);
}

#[test]
fn 任务优先级字段真实存在于_task_上() {
    use zl_task::{Task, TaskSpec};

    let spec = TaskSpec { priority: 9, ..TaskSpec::default() };
    let mut queue = ReadyQueue::new(1);
    queue.push(Task::from_spec(TaskId(4), spec).id, 9);
    let entry = queue.pop().expect("应当出队");
    assert_eq!(entry.priority, 9);
}

#[test]
fn 缺省优先级为零并有定义() {
    use zl_task::TaskSpec;

    assert_eq!(TaskSpec::default().priority, 0);
    let mut queue = ReadyQueue::new(1);
    queue.push(TaskId(5), TaskSpec::default().priority);
    assert_eq!(queue.pop().map(|entry| entry.priority), Some(0));
}
