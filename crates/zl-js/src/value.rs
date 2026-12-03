//! 引擎无关的值模型与错误类型。
//!
//! **名域约定**：本模块的 [`Value`] 是脚本值；`zl_json::Value`（别名 `Json`）是
//! 控制负载。二者绝不混用，转换必须显式调用 [`Value::to_json`] / [`Value::from_json`]。

use std::fmt;

use zl_json::Value as Json;

/// 脚本值（含 `f64`，因此只派生 `PartialEq`，不派生 `Eq`）。
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// JavaScript `undefined`。
    Undefined,
    /// JavaScript `null`。
    Null,
    /// 布尔值。
    Bool(bool),
    /// 有符号整数。
    Int(i64),
    /// 浮点数。
    Float(f64),
    /// 字符串。
    String(String),
    /// 由引擎包装的宿主对象句柄。
    Object(ObjectHandle),
}

impl Value {
    /// 转成控制负载 JSON；`undefined` 与对象句柄用带标记的键表达。
    pub fn to_json(&self) -> Json {
        match self {
            Value::Undefined => {
                let mut object = Json::object();
                object.insert("__script_undefined", Json::Bool(true));
                object
            }
            Value::Null => Json::Null,
            Value::Bool(value) => Json::Bool(*value),
            Value::Int(value) => Json::Int(*value),
            Value::Float(value) => Json::Float(*value),
            Value::String(value) => Json::String(value.clone()),
            Value::Object(handle) => {
                let mut object = Json::object();
                object.insert("__script_object", Json::Int(handle.0 as i64));
                object
            }
        }
    }

    /// 从控制负载 JSON 还原脚本值；无法识别的 JSON 一律还原为 `undefined`。
    pub fn from_json(json: &Json) -> Value {
        match json {
            Json::Null => Value::Null,
            Json::Bool(value) => Value::Bool(*value),
            Json::Int(value) => Value::Int(*value),
            Json::Float(value) => Value::Float(*value),
            Json::String(value) => Value::String(value.clone()),
            Json::Array(_) | Json::Object(_) => {
                if json.get("__script_undefined").and_then(Json::as_bool) == Some(true) {
                    return Value::Undefined;
                }
                if let Some(handle) = json.get("__script_object").and_then(Json::as_i64) {
                    return Value::Object(ObjectHandle(handle as u64));
                }
                Value::Undefined
            }
        }
    }
}

/// 脚本对象句柄（宿主对象的稳定编号）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ObjectHandle(pub u64);

/// 脚本类编号（`define_class` 返回）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ClassId(pub u64);

/// 引擎错误种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JsErrorKind {
    /// 求值失败。
    Eval,
    /// 桩实现不支持（可区分，绝不静默假成功）。
    UnsupportedByStub,
    /// 宿主调用失败。
    HostCall,
    /// 类型错误。
    Type,
    /// 内部错误。
    Internal,
}

impl JsErrorKind {
    /// 中文标签。
    pub fn label(self) -> &'static str {
        match self {
            JsErrorKind::Eval => "脚本求值失败",
            JsErrorKind::UnsupportedByStub => "桩实现不支持该操作",
            JsErrorKind::HostCall => "宿主调用失败",
            JsErrorKind::Type => "脚本类型错误",
            JsErrorKind::Internal => "引擎内部错误",
        }
    }
}

/// 脚本错误：文案一律简体中文，不裸写枚举名。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsError {
    /// 错误种类。
    pub kind: JsErrorKind,
    /// 带定位信息的中文说明。
    pub message: String,
}

impl JsError {
    /// 构造一个脚本错误。
    pub fn new(kind: JsErrorKind, message: impl Into<String>) -> JsError {
        JsError { kind, message: message.into() }
    }
}

impl fmt::Display for JsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}：{}", self.kind.label(), self.message)
    }
}

impl std::error::Error for JsError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 脚本值与控制负载显式转换() {
        let value = Value::Object(ObjectHandle(7));
        let json = value.to_json();
        assert_eq!(Value::from_json(&json), value);
        let undefined = Value::Undefined.to_json();
        assert_eq!(Value::from_json(&undefined), Value::Undefined);
        assert_eq!(Value::from_json(&Json::String("直接字符串".to_string())),
                   Value::String("直接字符串".to_string()));
    }
}
