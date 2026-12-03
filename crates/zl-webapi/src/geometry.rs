//! R-L1-a 几何 API 全名单与可运行 handler。
//!
//! 全名单**必须全部**标 `needs = Layout`；本轮只有 `getBoundingClientRect`
//! 有可运行 handler，其余以明确中文错误说明「只提供标注，不执行」。

use zl_js::{HostContext, JsError, JsErrorKind, ObjectHandle, Value};
use zl_json::{to_string as json_to_string, Value as Json};

/// R-L1-a 全名单（来自 PRD §5.3 / M6-08①）。
///
/// `Range` 的两条几何方法用带点号的全名登记，避免与元素方法重名。
pub const RL1A_APIS: &[&str] = &[
    "getBoundingClientRect",
    "getClientRects",
    "offsetWidth",
    "offsetHeight",
    "offsetTop",
    "offsetLeft",
    "scrollWidth",
    "scrollHeight",
    "scrollTop",
    "scrollLeft",
    "scrollX",
    "scrollY",
    "elementFromPoint",
    "scrollIntoView",
    "IntersectionObserver",
    "ResizeObserver",
    "checkVisibility",
    "Range.getBoundingClientRect",
    "Range.getClientRects",
];

/// 显式豁免列表（当前为空）。
///
/// 未来若某几何 API 确实不触发同步布局，须在此写出 API 名与**中文理由**，
/// 并由 `tests/registry.rs` 的双向比对纳入计算；不得悄悄从全名单删除。
pub const LAYOUT_EXEMPTIONS: &[(&str, &str)] = &[];

/// 取 R-L1-a 全名单的只读切片。
pub fn r_l1_a_apis() -> &'static [&'static str] {
    RL1A_APIS
}

/// 一个非几何读 API 的可运行 handler：返回桩标题，不走布局查询。
pub fn read_document_title(
    _ctx: &mut dyn HostContext,
    _this: ObjectHandle,
    _args: &[Value],
) -> Result<Value, JsError> {
    Ok(Value::String("烛龙文档标题（桩实现）".to_string()))
}

/// `getBoundingClientRect`：从最近一次布局应答读真实几何。
///
/// 应答失败不会走到这里（`dispatch` 已在 `needs` 阶段返回错误），
/// 因此这里只处理「应答缺少几何字段」的协议异常。
pub fn get_bounding_client_rect(
    _ctx: &mut dyn HostContext,
    this: ObjectHandle,
    _args: &[Value],
) -> Result<Value, JsError> {
    let ack = crate::registry::last_layout_ack();
    if let Some(reason) = ack.get("error").and_then(Json::as_str) {
        return Err(JsError::new(
            JsErrorKind::HostCall,
            format!("布局查询失败：{reason}"),
        ));
    }
    let geometry = ack.get("geometry").cloned().unwrap_or(Json::Null);
    if geometry.get("width").is_none() || geometry.get("height").is_none() {
        return Err(JsError::new(
            JsErrorKind::HostCall,
            format!("对象句柄 {} 的布局应答缺少几何字段，本轮不返回伪造零尺寸", this.0),
        ));
    }
    // 脚本值模型没有字典变体；本轮以可读 JSON 文本承载几何，
    // 引擎适配器落地后可改为 `wrap` 成真正的 rect 对象，绑定层接口不变。
    Ok(Value::String(json_to_string(&geometry)))
}

/// 其余 R-L1-a 绑定的共同 handler：标注齐备但本轮不执行。
pub fn unsupported_geometry(
    _ctx: &mut dyn HostContext,
    _this: ObjectHandle,
    _args: &[Value],
) -> Result<Value, JsError> {
    Err(JsError::new(
        JsErrorKind::UnsupportedByStub,
        "该几何 API 已标注需要布局，但本轮只提供绑定骨架，不执行真实读取",
    ))
}
