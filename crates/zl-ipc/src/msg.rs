//! 消息类型表、错误码表与控制负载编解码。
//!
//! 编号**显式赋值、只增不复用**；删除项留中文注释标「保留」。未知 `kind`
//! 由端点回复 [`ErrorCode::VersionMismatch`] 错误，**不断开连接**（M6-02②）。
//! 控制负载一律是 `zl_json::Value::Object`，按键取已知字段，**忽略未识别键**，
//! 因此旧端收到多字段的新消息仍可解析。

use std::fmt;

use zl_json::Value as Json;

use crate::frame::PROTO_MINOR;

/// 消息类型：显式 `u16` 编号。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u16)]
pub enum MessageKind {
    /// 握手请求。
    Hello = 1,
    /// 握手应答。
    HelloAck = 2,
    /// 脚本求值。
    ScriptEval = 3,
    /// 脚本函数调用。
    ScriptCall = 4,
    /// 脚本结果。
    ScriptResult = 5,
    /// 事件投递（通知）。
    EventDispatch = 6,
    /// DOM 读。
    DomGet = 7,
    /// DOM 写。
    DomSet = 8,
    // 9 保留：早期草稿的握手扩展号，已废弃，永不复用。
    /// 内核布局查询。
    HostLayoutQuery = 10,
    /// 内核布局应答。
    HostLayoutAck = 11,
    /// 网络抓取。
    NetFetch = 12,
    /// 网络通知。
    NetNotify = 13,
    /// 定时器取时。
    TimerNow = 14,
}

impl MessageKind {
    /// 从 wire 编号还原类型；未知编号返回 `None`（调用方回版本不符错误，不断开）。
    pub fn from_u16(value: u16) -> Option<MessageKind> {
        match value {
            1 => Some(MessageKind::Hello),
            2 => Some(MessageKind::HelloAck),
            3 => Some(MessageKind::ScriptEval),
            4 => Some(MessageKind::ScriptCall),
            5 => Some(MessageKind::ScriptResult),
            6 => Some(MessageKind::EventDispatch),
            7 => Some(MessageKind::DomGet),
            8 => Some(MessageKind::DomSet),
            10 => Some(MessageKind::HostLayoutQuery),
            11 => Some(MessageKind::HostLayoutAck),
            12 => Some(MessageKind::NetFetch),
            13 => Some(MessageKind::NetNotify),
            14 => Some(MessageKind::TimerNow),
            _ => None,
        }
    }

    /// 取稳定的 wire 编号。
    pub const fn as_u16(self) -> u16 {
        self as u16
    }

    /// 消息三态：请求、响应、通知（通知的 `req_id` 恒为 0）。
    pub const fn state(self) -> MessageState {
        match self {
            MessageKind::HelloAck | MessageKind::ScriptResult | MessageKind::HostLayoutAck => {
                MessageState::Response
            }
            MessageKind::EventDispatch | MessageKind::NetNotify => MessageState::Notification,
            _ => MessageState::Request,
        }
    }
}

/// 消息三态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageState {
    /// 请求：带非零 `req_id`，期待响应。
    Request,
    /// 响应：复用请求的 `req_id`。
    Response,
    /// 通知：`req_id == 0`，不期待响应。
    Notification,
}

/// 错误码：显式 `u16` 编号，只增不复用。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u16)]
pub enum ErrorCode {
    /// 成功。
    Ok = 0,
    /// 请求格式不对。
    BadRequest = 1,
    /// 权限不足。
    PermissionDenied = 2,
    /// 超出配额。
    QuotaExceeded = 3,
    /// 找不到对象。
    NotFound = 4,
    /// 协议版本不符（未知 `kind` 也用它，**不断开**）。
    VersionMismatch = 5,
    /// 等待超时。
    Timeout = 6,
    /// 内部错误。
    Internal = 7,
    /// 桩实现不支持该操作（M6-06② 专用可区分错误）。
    UnsupportedByStub = 8,
}

impl ErrorCode {
    /// 从 wire 编号还原；未知编号按内部错误保守处理。
    pub fn from_u16(value: u16) -> ErrorCode {
        match value {
            0 => ErrorCode::Ok,
            1 => ErrorCode::BadRequest,
            2 => ErrorCode::PermissionDenied,
            3 => ErrorCode::QuotaExceeded,
            4 => ErrorCode::NotFound,
            5 => ErrorCode::VersionMismatch,
            6 => ErrorCode::Timeout,
            7 => ErrorCode::Internal,
            8 => ErrorCode::UnsupportedByStub,
            _ => ErrorCode::Internal,
        }
    }

    /// 稳定的 wire 编号。
    pub const fn as_u16(self) -> u16 {
        self as u16
    }

    /// 中文说明（错误文案不裸写枚举名）。
    pub fn label(self) -> &'static str {
        match self {
            ErrorCode::Ok => "成功",
            ErrorCode::BadRequest => "请求格式不对",
            ErrorCode::PermissionDenied => "权限不足",
            ErrorCode::QuotaExceeded => "超出配额",
            ErrorCode::NotFound => "找不到对象",
            ErrorCode::VersionMismatch => "协议版本不符",
            ErrorCode::Timeout => "等待超时",
            ErrorCode::Internal => "内部错误",
            ErrorCode::UnsupportedByStub => "桩实现不支持该操作",
        }
    }
}

impl fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// 握手中的一端描述。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hello {
    /// 主版本。
    pub proto_major: u8,
    /// 次版本（握手后取两端较小值）。
    pub proto_minor: u8,
    /// 内核版本字符串。
    pub kernel_version: String,
    /// 能力字符串数组（如 `"script"`）。
    pub features: Vec<String>,
}

/// 握手应答与请求结构相同。
pub type HelloAck = Hello;

impl Hello {
    /// 内核侧握手描述。
    pub fn kernel() -> Hello {
        Hello {
            proto_major: crate::frame::PROTO_MAJOR,
            proto_minor: PROTO_MINOR,
            kernel_version: "zhulong-m6-skeleton".to_string(),
            features: vec!["script".to_string(), "layout-query".to_string()],
        }
    }

    /// 脚本进程侧握手描述。
    pub fn script() -> Hello {
        Hello {
            proto_major: crate::frame::PROTO_MAJOR,
            proto_minor: PROTO_MINOR,
            kernel_version: "zhulong-script-m6".to_string(),
            features: vec!["script".to_string(), "stub".to_string()],
        }
    }

    /// 按对端次版本协商：主版本取本端，次版本取较小值。
    pub fn negotiate(&self, remote: &Hello) -> Hello {
        Hello {
            proto_major: self.proto_major,
            proto_minor: self.proto_minor.min(remote.proto_minor),
            kernel_version: remote.kernel_version.clone(),
            features: remote.features.clone(),
        }
    }
}

/// 把握手描述编码成 JSON（键序固定，忽略对端多出的键）。
pub fn hello_to_json(hello: &Hello) -> Json {
    let mut value = Json::object();
    value.insert("proto_major", Json::Int(i64::from(hello.proto_major)));
    value.insert("proto_minor", Json::Int(i64::from(hello.proto_minor)));
    value.insert("kernel_version", Json::String(hello.kernel_version.clone()));
    let features: Vec<Json> = hello.features.iter().cloned().map(Json::String).collect();
    value.insert("features", Json::Array(features));
    value
}

/// 从 JSON 解析握手描述；缺少或类型不对的字段按当前版本默认值处理，
/// **未识别的键一律忽略**。
pub fn hello_from_json(value: &Json) -> Hello {
    let proto_major = value
        .get("proto_major")
        .and_then(Json::as_i64)
        .map(|number| number as u8)
        .unwrap_or(crate::frame::PROTO_MAJOR);
    let proto_minor = value
        .get("proto_minor")
        .and_then(Json::as_i64)
        .map(|number| number as u8)
        .unwrap_or(PROTO_MINOR);
    let kernel_version = value
        .get("kernel_version")
        .and_then(Json::as_str)
        .unwrap_or("未知版本")
        .to_string();
    let features = value
        .get("features")
        .and_then(Json::as_array)
        .map(|items| items.iter().filter_map(Json::as_str).map(str::to_string).collect())
        .unwrap_or_default();
    Hello { proto_major, proto_minor, kernel_version, features }
}

/// [`hello_from_json`] 的中文别名，供调用方读起来更顺。
pub fn parse_hello(value: &Json) -> Hello {
    hello_from_json(value)
}

/// 成功结果信封：`{"ok":true,"value":…}`。
pub fn ok_json(value: Json) -> Json {
    let mut envelope = Json::object();
    envelope.insert("ok", Json::Bool(true));
    envelope.insert("value", value);
    envelope
}

/// 错误结果信封：`{"ok":false,"code":N,"message":"中文说明"}`。
pub fn error_json(code: ErrorCode, message: impl Into<String>) -> Json {
    let mut envelope = Json::object();
    envelope.insert("ok", Json::Bool(false));
    envelope.insert("code", Json::Int(i64::from(code.as_u16())));
    envelope.insert("message", Json::String(message.into()));
    envelope
}

/// 解析结果信封：成功返回值，失败返回 `(错误码, 中文说明)`。
///
/// 不是信封的裸 JSON 按成功处理（兼容早期不包信封的桩实现）。
pub fn parse_result(value: &Json) -> Result<Json, (ErrorCode, String)> {
    let Some(ok) = value.get("ok").and_then(Json::as_bool) else {
        return Ok(value.clone());
    };
    if ok {
        return Ok(value.get("value").cloned().unwrap_or(Json::Null));
    }
    let code = value
        .get("code")
        .and_then(Json::as_i64)
        .map(|number| ErrorCode::from_u16(number as u16))
        .unwrap_or(ErrorCode::Internal);
    let message = value
        .get("message")
        .and_then(Json::as_str)
        .unwrap_or("对端未给出错误说明")
        .to_string();
    Err((code, message))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 编号显式且保留号未复用() {
        assert_eq!(MessageKind::Hello as u16, 1);
        assert_eq!(MessageKind::DomSet as u16, 8);
        assert_eq!(MessageKind::HostLayoutQuery as u16, 10);
        assert_eq!(MessageKind::TimerNow as u16, 14);
        assert_eq!(MessageKind::from_u16(9), None, "9 是保留空号");
        assert_eq!(MessageKind::from_u16(99), None);
    }

    #[test]
    fn 三态与通知编号() {
        assert_eq!(MessageKind::ScriptEval.state(), MessageState::Request);
        assert_eq!(MessageKind::ScriptResult.state(), MessageState::Response);
        assert_eq!(MessageKind::NetNotify.state(), MessageState::Notification);
    }

    #[test]
    fn 握手忽略未知键并取次版本较小值() {
        let mut wire = hello_to_json(&Hello::kernel());
        wire.insert("未来字段", Json::Bool(true));
        let remote = hello_from_json(&wire);
        assert_eq!(remote.features, vec!["script".to_string(), "layout-query".to_string()]);
        let mut lower = Hello::script();
        lower.proto_minor = 0;
        let negotiated = Hello::kernel().negotiate(&lower);
        assert_eq!(negotiated.proto_minor, 0);
    }
}
