//! 内核事件（E14 `pump`）。
//!
//! 事件是「外壳该关心什么」的单位：窗口事件、定时器、任务状态变化、
//! 审批结果和不可恢复错误。内核自己不做 GUI 调用，只把事件交出去。

#![forbid(unsafe_code)]

use std::fmt;

use zl_platform::{Event as WindowEvent, WindowKey};
use zl_principal::{ApprovalId, ApprovalOutcome};
use zl_task::{TaskId, TaskState};

/// 内核事件循环转一圈的结果。
#[derive(Debug, Clone, PartialEq)]
pub enum KernelEvent {
    /// 某个窗口收到了平台事件。
    Window {
        /// 窗口标识。
        key: WindowKey,
        /// 平台事件。
        event: WindowEvent,
    },
    /// 定时器到期（M5 只报时刻，不执行回调）。
    Timer {
        /// 到期的绝对单调纳秒。
        at_ns: u64,
    },
    /// 一个任务被调度或状态改变。
    Task {
        /// 任务标识。
        id: TaskId,
        /// 改变后的状态。
        state: TaskState,
        /// 本轮实际执行的步数。
        steps: usize,
    },
    /// 一条审批被裁决。
    Approval {
        /// 审批标识。
        id: ApprovalId,
        /// 裁决结论。
        outcome: ApprovalOutcome,
    },
    /// 不可恢复错误，由外壳决定退出码。
    Fatal {
        /// 中文原因。
        reason: String,
    },
    /// 没有可处理的事情。
    Idle,
}

impl fmt::Display for KernelEvent {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            KernelEvent::Window { key, .. } => write!(formatter, "窗口 {} 收到事件", key.0),
            KernelEvent::Timer { at_ns } => write!(formatter, "定时器 {at_ns} 纳秒到期"),
            KernelEvent::Task { id, state, steps } => {
                write!(formatter, "{id} 当前为「{}」，本轮执行 {steps} 步", state.label())
            }
            KernelEvent::Approval { id, outcome } => match outcome {
                ApprovalOutcome::Approved => write!(formatter, "审批 {id} 已批准"),
                ApprovalOutcome::Rejected => write!(formatter, "审批 {id} 已拒绝"),
            },
            KernelEvent::Fatal { reason } => write!(formatter, "内核遇到不可恢复错误：{reason}"),
            KernelEvent::Idle => formatter.write_str("内核空闲"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 五种事件都有中文描述() {
        let cases = [
            KernelEvent::Window { key: WindowKey(1), event: WindowEvent::Key(zl_platform::Key::Escape) },
            KernelEvent::Timer { at_ns: 1 },
            KernelEvent::Task { id: TaskId(2), state: TaskState::Running, steps: 0 },
            KernelEvent::Approval { id: ApprovalId(3), outcome: ApprovalOutcome::Approved },
            KernelEvent::Fatal { reason: "测试".to_string() },
            KernelEvent::Idle,
        ];
        for event in cases {
            assert!(!event.to_string().is_empty());
            assert!(!event.to_string().contains("KernelEvent"));
        }
    }
}
