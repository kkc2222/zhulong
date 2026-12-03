//! 导航绑定骨架（P1 / M6-15）：`location.href` 走 `SideEffect(Navigate)`。

use zl_js::{HostContext, JsError, JsErrorKind, ObjectHandle, Value};
use zl_json::Value as Json;

/// 一次导航请求。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NavigateRequest {
    /// 目标地址。
    pub url: String,
    /// 中文原因说明。
    pub reason: String,
}

impl NavigateRequest {
    /// 构造请求。
    pub fn new(url: impl Into<String>, reason: impl Into<String>) -> NavigateRequest {
        NavigateRequest { url: url.into(), reason: reason.into() }
    }

    /// 转成控制负载。
    pub fn to_json(&self) -> Json {
        let mut value = Json::object();
        value.insert("url", Json::String(self.url.clone()));
        value.insert("reason", Json::String(self.reason.clone()));
        value
    }
}

/// `location.href` 赋值的 P1 骨架：必须先经宿主审批，本轮不执行跳转。
pub fn set_location_href(
    _ctx: &mut dyn HostContext,
    _this: ObjectHandle,
    _args: &[Value],
) -> Result<Value, JsError> {
    Err(JsError::new(
        JsErrorKind::UnsupportedByStub,
        "导航已标注为需要审批的副作用，本轮只提供绑定骨架，不执行跳转",
    ))
}
