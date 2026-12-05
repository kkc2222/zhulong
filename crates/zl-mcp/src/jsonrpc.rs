//! JSON-RPC 2.0 **最小实现面**（H04 / Q9）。
//!
//! 范围边界（设计 §7）：只支持单请求（**不实现** batch）、通知（无 id 不回包）、
//! 四个标准错误码；**不实现** subscription、HTTP/SSE。报文用 [`zl_json::Value`]
//! 承载，键序 = 插入序，写出确定。

use zl_json::{parse, to_string, Value};

/// 非法 JSON 行。
pub const PARSE_ERROR: i64 = -32700;
/// 结构不符 / `jsonrpc` 字段缺失。
pub const INVALID_REQUEST: i64 = -32600;
/// 非 `initialize` / `tools/list` / `tools/call` / `ping`。
pub const METHOD_NOT_FOUND: i64 = -32601;
/// `tools/call` 缺 `name` / `arguments` 非对象。
pub const INVALID_PARAMS: i64 = -32602;

/// 服务端在 `initialize` 应答里宣告的协议版本。
pub const PROTOCOL_VERSION: &str = "2024-11-05";

/// 一条 JSON-RPC 请求。
#[derive(Debug, Clone, PartialEq)]
pub struct JsonRpcRequest {
    /// 协议版本（必须为 `"2.0"`）。
    pub jsonrpc: String,
    /// 请求 id；`None` 表示通知（不回包）。
    pub id: Option<Value>,
    /// 方法名。
    pub method: String,
    /// 参数对象；缺省为空对象。
    pub params: Value,
}

impl JsonRpcRequest {
    /// 从一行文本解析；失败返回 `(错误码, 中文消息)`。
    pub fn parse_line(line: &str) -> Result<JsonRpcRequest, (i64, String)> {
        let value = parse(line)
            .map_err(|error| (PARSE_ERROR, format!("请求不是合法 JSON：{error}")))?;
        let Some(entries) = value.as_object() else {
            return Err((INVALID_REQUEST, "请求必须是 JSON 对象".to_string()));
        };
        let _ = entries;
        if value.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
            return Err((INVALID_REQUEST, "缺少 jsonrpc 字段或版本不是 \"2.0\"".to_string()));
        }
        let method = value
            .get("method")
            .and_then(Value::as_str)
            .ok_or_else(|| (INVALID_REQUEST, "缺少 method 字段".to_string()))?
            .to_string();
        // 有 id 的都是请求；没有 id 的是通知（合法但不回包）。
        let id = value.get("id").cloned();
        let params = match value.get("params") {
            None | Some(Value::Null) => Value::object(),
            Some(value) if value.as_object().is_some() => value.clone(),
            Some(_) => return Err((INVALID_REQUEST, "params 必须是 JSON 对象".to_string())),
        };
        Ok(JsonRpcRequest { jsonrpc: "2.0".to_string(), id, method, params })
    }
}

/// 一条 JSON-RPC 响应。
#[derive(Debug, Clone, PartialEq)]
pub enum JsonRpcResponse {
    /// 成功：`{"jsonrpc":"2.0","id":…,"result":…}`。
    Ok {
        /// 原样回传的请求 id。
        id: Value,
        /// 成功结果（与本地 API dispatch 的 result 同字节，E-A5）。
        result: Value,
    },
    /// 失败：`{"jsonrpc":"2.0","id":…,"error":{code,message}}`。
    Err {
        /// 原样回传的请求 id。
        id: Value,
        /// JSON-RPC 标准错误码。
        code: i64,
        /// 中文错误消息。
        message: String,
    },
}

impl JsonRpcResponse {
    /// 用请求 id 包一个成功响应；通知（id 为 `None`）不回包 → `None`。
    pub fn ok(id: Option<Value>, result: Value) -> Option<JsonRpcResponse> {
        id.map(|id| JsonRpcResponse::Ok { id, result })
    }

    /// 用请求 id 包一个错误响应；通知不回包 → `None`。
    pub fn err(id: Option<Value>, code: i64, message: impl Into<String>) -> Option<JsonRpcResponse> {
        id.map(|id| JsonRpcResponse::Err { id, code, message: message.into() })
    }

    /// 序列化成一行 JSON（不带换行符）。
    pub fn to_line(&self) -> String {
        let mut root = Value::object();
        match self {
            JsonRpcResponse::Ok { id, result } => {
                root.insert("jsonrpc", Value::String("2.0".to_string()));
                root.insert("id", id.clone());
                root.insert("result", result.clone());
            }
            JsonRpcResponse::Err { id, code, message } => {
                root.insert("jsonrpc", Value::String("2.0".to_string()));
                root.insert("id", id.clone());
                let mut error = Value::object();
                error.insert("code", Value::Int(*code));
                error.insert("message", Value::String(message.clone()));
                root.insert("error", error);
            }
        }
        to_string(&root)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 请求解析覆盖报文字段() {
        let request = JsonRpcRequest::parse_line(
            r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"ping"}}"#,
        )
        .expect("应当能解析");
        assert_eq!(request.id, Some(Value::Int(7)));
        assert_eq!(request.method, "tools/call");
        assert!(request.params.get("name").is_some());
    }

    #[test]
    fn 结构不符返回四个标准码() {
        assert_eq!(
            JsonRpcRequest::parse_line("不是json").err().map(|(code, _)| code),
            Some(PARSE_ERROR)
        );
        assert_eq!(
            JsonRpcRequest::parse_line(r#"{"method":"x"}"#).err().map(|(code, _)| code),
            Some(INVALID_REQUEST)
        );
        assert_eq!(
            JsonRpcRequest::parse_line(r#"{"jsonrpc":"1.0","id":1,"method":"x"}"#)
                .err()
                .map(|(code, _)| code),
            Some(INVALID_REQUEST)
        );
        assert_eq!(
            JsonRpcRequest::parse_line(r#"{"jsonrpc":"2.0","id":1,"method":"x","params":[]}"#)
                .err()
                .map(|(code, _)| code),
            Some(INVALID_REQUEST)
        );
    }

    #[test]
    fn 通知不回包() {
        let request = JsonRpcRequest::parse_line(r#"{"jsonrpc":"2.0","method":"initialized"}"#)
            .expect("通知应当能解析");
        assert_eq!(request.id, None, "无 id 即通知");
        assert_eq!(JsonRpcResponse::ok(request.id, Value::object()), None);
    }

    #[test]
    fn 响应序列化字段名与样例一致() {
        let ok = JsonRpcResponse::ok(Some(Value::Int(1)), Value::object())
            .expect("有 id 应当回包")
            .to_line();
        assert_eq!(ok, r#"{"jsonrpc":"2.0","id":1,"result":{}}"#);
        let err = JsonRpcResponse::err(Some(Value::Null), METHOD_NOT_FOUND, "未知方法")
            .expect("有 id 应当回包")
            .to_line();
        assert!(err.contains(r#""code":-32601"#), "实际：{err}");
        assert!(err.contains(r#""message":"未知方法""#), "实际：{err}");
    }
}
