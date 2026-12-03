//! 事件监听器表骨架（P1 / M6-14）。

use zl_js::{HostContext, JsError, JsErrorKind, ObjectHandle, Value};

/// 监听器编号（进程内单调）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ListenerId(pub u64);

/// 一条已登记的监听器。
#[derive(Debug, Clone, PartialEq, Eq)]
struct Listener {
    id: ListenerId,
    event: String,
    callback: ObjectHandle,
}

/// 监听器表：同一事件可挂多个回调，移除按编号精确删除。
#[derive(Debug, Clone, Default)]
pub struct ListenerTable {
    next_id: u64,
    listeners: Vec<Listener>,
}

impl ListenerTable {
    /// 新建空表。
    pub fn new() -> ListenerTable {
        ListenerTable { next_id: 1, listeners: Vec::new() }
    }

    /// 注册一个监听器。
    pub fn add(&mut self, event: &str, callback: ObjectHandle) -> ListenerId {
        let id = ListenerId(self.next_id);
        self.next_id = self.next_id.saturating_add(1);
        self.listeners.push(Listener { id, event: event.to_string(), callback });
        id
    }

    /// 按编号移除；不存在时返回 `false`。
    pub fn remove(&mut self, id: ListenerId) -> bool {
        let before = self.listeners.len();
        self.listeners.retain(|listener| listener.id != id);
        self.listeners.len() < before
    }

    /// 某事件的监听器数量。
    pub fn count(&self, event: &str) -> usize {
        self.listeners.iter().filter(|listener| listener.event == event).count()
    }

    /// 取某事件的全部回调句柄（按注册顺序）。
    pub fn callbacks(&self, event: &str) -> Vec<ObjectHandle> {
        self.listeners
            .iter()
            .filter(|listener| listener.event == event)
            .map(|listener| listener.callback)
            .collect()
    }

    /// 全部监听器数量。
    pub fn len(&self) -> usize {
        self.listeners.len()
    }

    /// 表是否为空。
    pub fn is_empty(&self) -> bool {
        self.listeners.is_empty()
    }
}

/// `EventTarget.addEventListener` 的 P1 骨架。
pub fn add_event_listener(
    _ctx: &mut dyn HostContext,
    _this: ObjectHandle,
    _args: &[Value],
) -> Result<Value, JsError> {
    Err(JsError::new(
        JsErrorKind::UnsupportedByStub,
        "事件监听已登记绑定，但本轮不执行真实回调派发",
    ))
}
