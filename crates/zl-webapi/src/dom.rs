//! DOM 包装骨架（P1 / M6-13）：`ObjectHandle` 承载 `(doc, node)` 宿主整数。

use zl_js::{HostContext, JsError, JsErrorKind, ObjectHandle, Value};

/// 把 `(文档编号, 节点编号)` 编进 `u64` 宿主整数。
pub fn encode_native(doc: u32, node: u32) -> u64 {
    (u64::from(doc) << 32) | u64::from(node)
}

/// 从 `u64` 宿主整数还原 `(文档编号, 节点编号)`。
pub fn decode_native(native: u64) -> (u32, u32) {
    ((native >> 32) as u32, native as u32)
}

/// 元素句柄：脚本侧对象与宿主 DOM 坐标的配对。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ElementHandle {
    /// 脚本对象句柄。
    pub object: ObjectHandle,
    /// 文档编号。
    pub doc: u32,
    /// 节点编号。
    pub node: u32,
}

impl ElementHandle {
    /// 由句柄与宿主整数构造。
    pub fn new(object: ObjectHandle, native: u64) -> ElementHandle {
        let (doc, node) = decode_native(native);
        ElementHandle { object, doc, node }
    }
}

/// 节点列表包装（P1 骨架）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NodeList {
    items: Vec<ObjectHandle>,
}

impl NodeList {
    /// 新建节点列表。
    pub fn new(items: Vec<ObjectHandle>) -> NodeList {
        NodeList { items }
    }
    /// 节点数量。
    pub fn len(&self) -> usize {
        self.items.len()
    }
    /// 列表是否为空。
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
    /// 按下标取句柄。
    pub fn get(&self, index: usize) -> Option<ObjectHandle> {
        self.items.get(index).copied()
    }
    /// 全部句柄（只读）。
    pub fn items(&self) -> &[ObjectHandle] {
        &self.items
    }
}

/// `Node.appendChild` 的 P1 骨架：本轮不执行真实 DOM 写入。
pub fn append_child(
    _ctx: &mut dyn HostContext,
    _this: ObjectHandle,
    _args: &[Value],
) -> Result<Value, JsError> {
    Err(JsError::new(
        JsErrorKind::UnsupportedByStub,
        "DOM 写入已标注为需要审批的副作用，本轮只提供绑定骨架，不执行插入",
    ))
}
