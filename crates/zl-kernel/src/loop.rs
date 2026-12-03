//! `Kernel::pump` 的脚本集成点（M6-11）。
//!
//! 这里只提供 `pump_script_sessions`，由 `kernel.rs` 中签名不变的 `Kernel::pump`
//! 在既有窗口/任务处理之外调用。没有脚本会话时本函数立即返回 0，
//! 因此 M5 的所有既有行为逐字节不变。

use std::time::Duration;

use zl_task::TaskId;

use crate::kernel::Kernel;
use crate::script_host::{ScriptDispatcher, ScriptStatus};

impl Kernel {
    /// 对所有脚本会话非阻塞地泵一圈，返回处理的事件总数。
    ///
    /// 同步 `Host.LayoutQuery` 在这里由内核线程直接处理并回复，内核不会
    /// 为了等脚本响应而阻塞主线程。
    pub(crate) fn pump_script_sessions(&mut self, timeout: Duration) -> usize {
        let ids: Vec<TaskId> = self
            .script_sessions
            .keys()
            .copied()
            .map(TaskId)
            .collect();
        let mut processed = 0usize;
        for id in ids {
            let Some(mut session) = self.script_sessions.remove(&id.0) else {
                continue;
            };
            if session.is_expired() {
                self.expire_script_session(id, &mut session);
                self.script_sessions.insert(id.0, session);
                continue;
            }
            if !self.state.tasks.contains_key(&id.0) {
                session.terminate();
                continue;
            }
            let mono = self.monotonic_ns();
            {
                let task = self.state.tasks.get_mut(&id.0).expect("上面刚检查过任务存在");
                let documents = &mut self.state.documents;
                let text = self.headless.text();
                let buffer = &mut self.step_event_buffer;
                let mut dispatcher =
                    ScriptDispatcher::new(id, task, documents, text, buffer, mono);
                processed += session.endpoint.pump(&mut dispatcher, timeout);
                if dispatcher.closed {
                    session.state = ScriptStatus::Crashed;
                }
            }
            self.script_sessions.insert(id.0, session);
        }
        processed
    }
}
