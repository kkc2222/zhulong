//! 轻量信封（PRD §4.1 / 歧义 A 定稿）：`{id, method, params, token}` →
//! `{id, ok, result | error}`，一行一个 JSON（JSON Lines）。
//!
//! 字段名与 PRD §4.1 样例**逐字段一致**；序列化复用 `zl-json`（对象键序 =
//! 插入序，写出确定）。传输层（`LineTransport`）T03 才落，本模块只管
//! 信封本身。

use zl_json::{parse, to_string, Value};

use crate::errors::ApiError;

/// 单行超长上限：默认 1 MiB（设计 §5.4 纪律 ②；超限回 `E_INVALID_PARAMS`）。
pub const MAX_LINE_BYTES: usize = 1024 * 1024;

/// 一条 API 请求（JSON Lines 中的一行）。
#[derive(Debug, Clone, PartialEq)]
pub struct ApiRequest {
    /// 调用方提供，原样回传；TCP 多客户端下用于配对。
    pub id: Value,
    /// 方法名，与方法表同名（点分小写）。
    pub method: String,
    /// 参数对象；无参数时为空对象。
    pub params: Value,
    /// 接入令牌（hex）；TCP 模式每条请求必须携带（D-32）；
    /// stdio/MCP 模式由启动参数传入，此字段可省。
    pub token: Option<String>,
}

impl ApiRequest {
    /// 从一行 JSON 文本解析请求；任何结构不符都返回 `E_INVALID_PARAMS`。
    pub fn parse_line(line: &str) -> Result<ApiRequest, ApiError> {
        if line.len() > MAX_LINE_BYTES {
            return Err(ApiError::invalid_params(format!(
                "单行请求超过 {} 字节上限，已拒绝",
                MAX_LINE_BYTES
            )));
        }
        let value = parse(line)
            .map_err(|error| ApiError::invalid_params(format!("请求不是合法 JSON：{error}")))?;
        if value.as_object().is_none() {
            return Err(ApiError::invalid_params("请求必须是 JSON 对象"));
        }
        let id = value.get("id").cloned().unwrap_or(Value::Null);
        let method = value
            .get("method")
            .and_then(Value::as_str)
            .ok_or_else(|| ApiError::invalid_params("请求缺少 method 字段"))?
            .to_string();
        let params = value.get("params").cloned().unwrap_or_else(Value::object);
        if params.as_object().is_none() {
            return Err(ApiError::invalid_params("params 必须是 JSON 对象"));
        }
        let token = value.get("token").and_then(Value::as_str).map(str::to_string);
        Ok(ApiRequest { id, method, params, token })
    }
}

/// 一条 API 响应。
#[derive(Debug, Clone, PartialEq)]
pub enum ApiResponse {
    /// 成功：`{"id":…,"ok":true,"result":…}`。
    Ok {
        /// 原样回传的请求 id。
        id: Value,
        /// 方法返回值。
        result: Value,
    },
    /// 失败：`{"id":…,"ok":false,"error":{code,message,…}}`。
    Err {
        /// 原样回传的请求 id。
        id: Value,
        /// 错误体。
        error: ApiErrorBody,
    },
}

impl ApiResponse {
    /// 用请求 id 包一个成功响应。
    pub fn ok(id: Value, result: Value) -> ApiResponse {
        ApiResponse::Ok { id, result }
    }

    /// 用请求 id 包一个失败响应。
    pub fn err(id: Value, error: ApiError) -> ApiResponse {
        ApiResponse::Err { id, error: error.into() }
    }

    /// 从 GUI 本地服务回的一行 JSON 还原响应；结构不符一律 `E_INVALID_PARAMS`。
    ///
    /// 薄桥收到远端回包后用本方法还原，再按既有 `tools/call` 规则包成
    /// MCP 的 `content + isError`，不重复实现信封解析。
    pub fn parse_line(line: &str) -> Result<ApiResponse, ApiError> {
        let value = parse(line)
            .map_err(|error| ApiError::invalid_params(format!("服务应答不是合法 JSON：{error}")))?;
        let ok = value
            .get("ok")
            .and_then(Value::as_bool)
            .ok_or_else(|| ApiError::invalid_params("服务应答缺少 ok 字段"))?;
        let id = value.get("id").cloned().unwrap_or(Value::Null);
        if ok {
            let result = value
                .get("result")
                .cloned()
                .ok_or_else(|| ApiError::invalid_params("成功应答缺少 result 字段"))?;
            Ok(ApiResponse::Ok { id, result })
        } else {
            let error = value
                .get("error")
                .ok_or_else(|| ApiError::invalid_params("失败应答缺少 error 字段"))?;
            let code = error
                .get("code")
                .and_then(Value::as_str)
                .ok_or_else(|| ApiError::invalid_params("错误应答缺少 code 字段"))?;
            let message = error
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let known = crate::errors::ApiErrorCode::from_code(code)
                .ok_or_else(|| ApiError::invalid_params(format!("未知错误码 {code}")))?;
            let mut extra = Vec::new();
            if let Some(entries) = error.as_object() {
                for (key, value) in entries {
                    if key != "code" && key != "message" {
                        extra.push((key.clone(), value.clone()));
                    }
                }
            }
            Ok(ApiResponse::Err {
                id,
                error: ApiErrorBody { code: known, message, extra },
            })
        }
    }

    /// 序列化成一行 JSON（含换行由调用方决定，这里不带换行符）。
    pub fn to_line(&self) -> String {
        let mut out = Value::object();
        match self {
            ApiResponse::Ok { id, result } => {
                out.insert("id", id.clone());
                out.insert("ok", Value::Bool(true));
                out.insert("result", result.clone());
            }
            ApiResponse::Err { id, error } => {
                out.insert("id", id.clone());
                out.insert("ok", Value::Bool(false));
                out.insert("error", error.to_value());
            }
        }
        to_string(&out)
    }
}

/// 错误体；`extra` 承载 `approval_id` 等补充字段。
#[derive(Debug, Clone, PartialEq)]
pub struct ApiErrorBody {
    /// 错误码（十枚之一）。
    pub code: crate::errors::ApiErrorCode,
    /// 中文错误文案。
    pub message: String,
    /// 补充字段（如 `approval_id`），按插入序写出。
    pub extra: Vec<(String, Value)>,
}

impl ApiErrorBody {
    /// 转成 JSON 值：`{"code":…,"message":…, …extra}`。
    pub fn to_value(&self) -> Value {
        let mut out = Value::object();
        out.insert("code", Value::String(self.code.code().to_string()));
        out.insert("message", Value::String(self.message.clone()));
        for (key, value) in &self.extra {
            out.insert(key.clone(), value.clone());
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::errors::ApiErrorCode;

    #[test]
    fn 请求解析覆盖全部信封字段() {
        let line = r#"{"id":7,"method":"task.create","params":{"name":"示例"},"token":"ab"}"#;
        let request = ApiRequest::parse_line(line).expect("应当能解析");
        assert_eq!(request.id, Value::Int(7));
        assert_eq!(request.method, "task.create");
        assert_eq!(request.token.as_deref(), Some("ab"));
        assert!(request.params.get("name").is_some());
    }

    #[test]
    fn 缺省字段按设计补齐() {
        let request = ApiRequest::parse_line(r#"{"method":"system.whoami"}"#).expect("应当能解析");
        assert_eq!(request.id, Value::Null, "缺 id 时回 Null");
        assert_eq!(request.params, Value::object(), "缺 params 时补空对象");
        assert_eq!(request.token, None);
    }

    #[test]
    fn 结构不符返回中文参数错误() {
        for bad in ["不是json", "[1,2]", r#"{"params":[]}"#, r#"{"id":1}"#] {
            let error = ApiRequest::parse_line(bad).expect_err("应当解析失败");
            assert_eq!(error.code, ApiErrorCode::InvalidParams, "输入：{bad}");
            assert!(!error.message.is_empty());
        }
    }

    #[test]
    fn 响应序列化字段名与样例逐字段一致() {
        let ok = ApiResponse::ok(Value::Int(1), Value::String("成".into())).to_line();
        assert_eq!(ok, r#"{"id":1,"ok":true,"result":"成"}"#);

        let err = ApiResponse::err(Value::Null, ApiError::not_found("没有这个任务")).to_line();
        assert!(err.contains(r#""ok":false"#), "实际：{err}");
        assert!(err.contains(r#""code":"E_NOT_FOUND""#), "实际：{err}");
        assert!(err.contains(r#""message""#), "实际：{err}");
    }

    #[test]
    fn 超长单行被拒() {
        let long = format!(r#"{{"method":"{}"}}"#, "a".repeat(MAX_LINE_BYTES + 1));
        let error = ApiRequest::parse_line(&long).expect_err("超长应当被拒");
        assert_eq!(error.code, ApiErrorCode::InvalidParams);
    }
}
