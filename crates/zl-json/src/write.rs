//! 确定性 JSON 写出。
//!
//! 紧凑格式，不输出任何多余空白；对象按 [`Value::Object`] 的插入序写出。
//! 整数用 `Int(i64)` 的十进制表示，浮点用 `f64` 的最短往返表示并**保证带小数点
//! 或指数**，因此 `Int(1)` 写出 `1`、`Float(1.0)` 写出 `1.0`。
//! 非有限浮点无法用 JSON 表达，统一写出 `null`（不产生 `NaN` / `Infinity`）。

use crate::Value;

/// 确定性写出为字符串（紧凑、无多余空白）。
///
/// 同一输入连续两次调用得到的字节完全相同。
pub fn to_string(value: &Value) -> String {
    let mut out = String::new();
    write_value(value, &mut out);
    out
}

/// 确定性写出到字节缓冲。
pub fn to_vec(value: &Value) -> Vec<u8> {
    to_string(value).into_bytes()
}

/// 递归写出一个值。
fn write_value(value: &Value, out: &mut String) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(true) => out.push_str("true"),
        Value::Bool(false) => out.push_str("false"),
        Value::Int(number) => out.push_str(&number.to_string()),
        Value::Float(number) => write_float(*number, out),
        Value::String(text) => write_string(text, out),
        Value::Array(values) => {
            out.push('[');
            for (index, item) in values.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_value(item, out);
            }
            out.push(']');
        }
        Value::Object(entries) => {
            out.push('{');
            for (index, (key, item)) in entries.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_string(key, out);
                out.push(':');
                write_value(item, out);
            }
            out.push('}');
        }
    }
}

/// 写出字符串字面量（含两侧引号）。
fn write_string(text: &str, out: &mut String) {
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{0008}' => out.push_str("\\b"),
            '\u{000C}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c <= '\u{001F}' => {
                // 其余控制字符统一写成小写十六进制，避免大小写差异破坏字节确定性。
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// 写出浮点数。
///
/// `Debug` 对 `f64` 使用最短往返表示，且不像 `Display` 那样把 `1.0` 压成 `1`；
/// 这正好满足「整数与浮点字节不同」的验收判据。
fn write_float(number: f64, out: &mut String) {
    if !number.is_finite() {
        out.push_str("null");
        return;
    }
    let literal = format!("{number:?}");
    out.push_str(&literal);
    if !literal.contains('.') && !literal.contains('e') && !literal.contains('E') {
        out.push_str(".0");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 整数与浮点写出字节不同() {
        assert_eq!(to_string(&Value::Int(1)), "1");
        assert_eq!(to_string(&Value::Float(1.0)), "1.0");
    }

    #[test]
    fn 控制字符用小写十六进制() {
        assert_eq!(to_string(&Value::String("\u{0001}".to_string())), r#""\u0001""#);
    }

    #[test]
    fn 非有限浮点写成_null() {
        assert_eq!(to_string(&Value::Float(f64::NAN)), "null");
        assert_eq!(to_string(&Value::Float(f64::INFINITY)), "null");
    }
}
