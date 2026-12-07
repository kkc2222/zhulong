//! `zl_js::Value` 与 Boa `JsValue` 的显式双向转换。
//!
//! 不支持的类型（大整数、符号、未受管对象等）一律返回简体中文类型错误，
//! **绝不静默转换或丢失**（设计 §3.5 / N4）。

use boa_engine::{Context, JsString, JsValue};
use zl_js::value::{JsError, JsErrorKind, Value};

use crate::handles::HandleTable;

/// 把引擎无关值转成 Boa 值。
pub(crate) fn value_to_js(
    value: &Value,
    _context: &mut Context,
    handles: &HandleTable,
) -> Result<JsValue, JsError> {
    match value {
        Value::Undefined => Ok(JsValue::undefined()),
        Value::Null => Ok(JsValue::null()),
        Value::Bool(flag) => Ok(JsValue::from(*flag)),
        Value::Int(number) => {
            if let Ok(small) = i32::try_from(*number) {
                Ok(JsValue::from(small))
            } else {
                // 超过 32 位的整数走双精度；超过 2^53 的精度边界在冒烟文档登记。
                Ok(JsValue::from(*number as f64))
            }
        }
        Value::Float(number) => Ok(JsValue::from(*number)),
        Value::String(text) => Ok(JsValue::from(JsString::from(text.as_str()))),
        Value::Object(handle) => match handles.object(*handle) {
            Some(object) => Ok(JsValue::from(object)),
            None => Err(JsError::new(
                JsErrorKind::Internal,
                format!("对象句柄 {} 不在当前引擎的句柄表中", handle.0),
            )),
        },
    }
}

/// 把 Boa 值转成引擎无关值。
pub(crate) fn js_to_value(
    value: &JsValue,
    _context: &mut Context,
    handles: &HandleTable,
) -> Result<Value, JsError> {
    if value.is_undefined() {
        return Ok(Value::Undefined);
    }
    if value.is_null() {
        return Ok(Value::Null);
    }
    if let Some(flag) = value.as_boolean() {
        return Ok(Value::Bool(flag));
    }
    if value.is_bigint() {
        return Err(JsError::new(
            JsErrorKind::Type,
            "暂不支持大整数值，已拒绝而非静默转换",
        ));
    }
    if value.is_symbol() {
        return Err(JsError::new(
            JsErrorKind::Type,
            "暂不支持符号值，已拒绝而非静默转换",
        ));
    }
    if let Some(number) = value.as_number() {
        if number.is_finite() && number.fract() == 0.0 && number >= i64::MIN as f64 && number <= i64::MAX as f64 {
            return Ok(Value::Int(number as i64));
        }
        return Ok(Value::Float(number));
    }
    if let Some(text) = value.as_string() {
        return Ok(Value::String(text.to_std_string_lossy()));
    }
    if value.is_object() {
        if let Some(handle) = handles.handle_of(value) {
            return Ok(Value::Object(handle));
        }
        return Err(JsError::new(
            JsErrorKind::Type,
            "暂不支持未托管的脚本对象（例如数组、函数或二进制缓冲），已拒绝而非静默转换",
        ));
    }
    Err(JsError::new(
        JsErrorKind::Type,
        "暂不支持该脚本值类型，已拒绝而非静默转换",
    ))
}
