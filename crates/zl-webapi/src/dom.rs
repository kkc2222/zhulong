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

/// `Node.appendChild` 的最小闭环：经宿主请求把元素插入内核 DOM。
///
/// v1 的节点描述由 `document.createElement` 返回，形如 `ZL-NODE:标签名`；
/// 它是只读描述，不预先写 DOM。真正的插入由内核 `Dom.Set` 分支完成，
/// 失败时返回明确中文错误，绝不伪造成功。
pub fn append_child(
    ctx: &mut dyn HostContext,
    this: ObjectHandle,
    args: &[Value],
) -> Result<Value, JsError> {
    let native = ctx.engine().unwrap(this).ok_or_else(|| {
        JsError::new(
            JsErrorKind::HostCall,
            "当前对象没有可还原的文档坐标，无法执行节点插入",
        )
    })?;
    let (doc, parent) = decode_native(native);
    let description = match args.first() {
        Some(Value::String(text)) => text.as_str(),
        _ => {
            return Err(JsError::new(
                JsErrorKind::Type,
                "appendChild 需要一个节点描述字符串，收到的是其它类型",
            ))
        }
    };
    let tag = description.strip_prefix("ZL-NODE:").unwrap_or(description);
    if tag.is_empty() || !tag.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
        return Err(JsError::new(
            JsErrorKind::Type,
            "节点描述中的标签名非法，只接受英文字母与数字",
        ));
    }
    let text = match args.get(1) {
        Some(Value::String(value)) => value.clone(),
        Some(Value::Undefined) | None => String::new(),
        _ => {
            return Err(JsError::new(
                JsErrorKind::Type,
                "节点文本参数必须是字符串或省略",
            ))
        }
    };

    let mut params = zl_js::Json::object();
    params.insert("op".to_string(), zl_js::Json::String("insert".to_string()));
    params.insert("doc".to_string(), zl_js::Json::Int(i64::from(doc)));
    params.insert("parent".to_string(), zl_js::Json::Int(i64::from(parent)));
    params.insert("tag".to_string(), zl_js::Json::String(tag.to_string()));
    params.insert("text".to_string(), zl_js::Json::String(text));
    let ack = ctx.host_request("Dom.Set", params).map_err(|error| {
        JsError::new(JsErrorKind::HostCall, format!("内核拒绝 DOM 插入请求：{error}"))
    })?;
    if ack.get("ok").and_then(zl_js::Json::as_bool) == Some(false) {
        return Err(JsError::new(
            JsErrorKind::HostCall,
            "内核明确拒绝 DOM 插入请求，未伪造成功",
        ));
    }
    Ok(Value::Bool(true))
}
