//! `fetch` 绑定骨架（P1 / M6-15）：请求经 `Net_Fetch` 走网络上下文。

use zl_js::{HostContext, JsError, JsErrorKind, ObjectHandle, Value};
use zl_json::Value as Json;

/// 一个抓取请求（控制负载形状）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchRequest {
    /// 目标地址。
    pub url: String,
    /// HTTP 方法。
    pub method: String,
}

impl FetchRequest {
    /// 构造请求。
    pub fn new(url: impl Into<String>, method: impl Into<String>) -> FetchRequest {
        FetchRequest { url: url.into(), method: method.into() }
    }

    /// 转成控制负载。
    pub fn to_json(&self) -> Json {
        let mut value = Json::object();
        value.insert("url", Json::String(self.url.clone()));
        value.insert("method", Json::String(self.method.clone()));
        value
    }

    /// 从控制负载还原，缺字段按默认值处理。
    pub fn from_json(value: &Json) -> FetchRequest {
        FetchRequest {
            url: value.get("url").and_then(Json::as_str).unwrap_or("").to_string(),
            method: value.get("method").and_then(Json::as_str).unwrap_or("GET").to_string(),
        }
    }
}

/// 抓取结果摘要。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FetchResult {
    /// 状态码。
    pub status: u16,
    /// 流量字节数。
    pub bytes: u64,
}

impl FetchResult {
    /// 转成控制负载。
    pub fn to_json(&self) -> Json {
        let mut value = Json::object();
        value.insert("status", Json::Int(i64::from(self.status)));
        value.insert("bytes", Json::Int(self.bytes as i64));
        value
    }
}

/// `fetch` 的 P1 骨架：本轮以桩指令验证链路，不发起真实网络请求。
pub fn fetch(
    _ctx: &mut dyn HostContext,
    _this: ObjectHandle,
    _args: &[Value],
) -> Result<Value, JsError> {
    Err(JsError::new(
        JsErrorKind::UnsupportedByStub,
        "抓取已标注为需要网络审批的副作用，本轮只提供 Net_Fetch 绑定骨架，不发起请求",
    ))
}
