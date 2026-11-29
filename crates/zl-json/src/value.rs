//! JSON 值模型。
//!
//! 对象用 `Vec<(String, Value)>` 而不是 `BTreeMap` / `HashMap`：
//! 这样「同一输入连续两次写出字节完全相同」与「键序不变」两条验收同时成立，
//! 也让导出文件里的字段顺序可以直接从构造代码读出来。

/// JSON 值。
///
/// [`Value::Int`] 与 [`Value::Float`] 是**两个不同变体**：
/// `Int(1)` 写出 `1`，`Float(1.0)` 写出 `1.0`，字节不同。
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// `null`。
    Null,
    /// `true` / `false`。
    Bool(bool),
    /// 整数。
    Int(i64),
    /// 浮点数。
    Float(f64),
    /// 字符串。
    String(String),
    /// 数组。
    Array(Vec<Value>),
    /// 对象，**保持插入序**。
    Object(Vec<(String, Value)>),
}

impl Value {
    /// 构造一个空对象。
    pub fn object() -> Value {
        Value::Object(Vec::new())
    }

    /// 追加一个键值对到对象末尾；对象已有的键**不去重**。
    ///
    /// 在非对象变体上调用是空操作——写出的内容保持原样，不会静默改掉调用方的值。
    pub fn insert(&mut self, key: impl Into<String>, value: Value) {
        if let Value::Object(entries) = self {
            entries.push((key.into(), value));
        }
    }

    /// 按键取第一个匹配的值（对象以外返回 `None`）。
    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Value::Object(entries) => entries.iter().find(|(name, _)| name == key).map(|(_, value)| value),
            _ => None,
        }
    }

    /// 取字符串切片。
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::String(text) => Some(text.as_str()),
            _ => None,
        }
    }

    /// 取整数；浮点数**不**隐式转成整数。
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Value::Int(value) => Some(*value),
            _ => None,
        }
    }

    /// 取浮点数；整数会无损可表达时转成 `f64`。
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Value::Float(value) => Some(*value),
            Value::Int(value) => Some(*value as f64),
            _ => None,
        }
    }

    /// 取布尔值。
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(value) => Some(*value),
            _ => None,
        }
    }

    /// 取数组切片。
    pub fn as_array(&self) -> Option<&[Value]> {
        match self {
            Value::Array(values) => Some(values.as_slice()),
            _ => None,
        }
    }

    /// 取对象切片（保持插入序）。
    pub fn as_object(&self) -> Option<&[(String, Value)]> {
        match self {
            Value::Object(entries) => Some(entries.as_slice()),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 对象保持插入序() {
        let mut object = Value::object();
        object.insert("乙", Value::Int(2));
        object.insert("甲", Value::Int(1));
        let entries = object.as_object().expect("应当是对象");
        assert_eq!(entries[0].0, "乙");
        assert_eq!(entries[1].0, "甲");
    }

    #[test]
    fn 取值时不做跨变体隐式转换() {
        assert_eq!(Value::Int(1).as_i64(), Some(1));
        assert_eq!(Value::Float(1.0).as_i64(), None, "浮点不得隐式当整数");
        assert_eq!(Value::Int(1).as_f64(), Some(1.0));
        assert_eq!(Value::Bool(true).as_str(), None);
    }

    #[test]
    fn 非对象上插入不改变原值() {
        let mut value = Value::Null;
        value.insert("键", Value::Int(1));
        assert_eq!(value, Value::Null);
    }
}
