//! MCP stdio 服务循环（H04 / Q9）。
//!
//! 支持的方法面：`initialize`（协议版本 2024-11-05）、`tools/list`（从方法表
//! 生成）、`tools/call`（转 [`zl_api::dispatch_request`]，同一 dispatch）、
//! `ping`；`initialized` 等通知（无 id）**不回包**。审批形态（§5.5 定稿）：
//! 异步——`tools/call` 遇 `E_APPROVAL_REQUIRED` 以 `result.content` +
//! `isError:true` 回传中文提示，不阻塞 stdio 循环。

use zl_api::{dispatch_request, Kernel, LineTransport, ServerError, TokenRegistry};
use zl_json::to_string;
use zl_json::Value;

use crate::jsonrpc::{JsonRpcRequest, JsonRpcResponse, INVALID_PARAMS, METHOD_NOT_FOUND, PROTOCOL_VERSION};
use crate::tools::tools_json;

/// 处理一行 JSON-RPC 报文；通知不回包（返回 `None`）。
///
/// `token_hex` 是启动参数令牌（stdio/MCP 模式）；请求内 `token` 字段忽略。
pub fn handle_line(
    kernel: &mut Kernel,
    tokens: &TokenRegistry,
    token_hex: &str,
    line: &str,
) -> Option<String> {
    let request = match JsonRpcRequest::parse_line(line) {
        Ok(request) => request,
        Err((code, message)) => {
            // 解析失败拿不到 id：按 JSON-RPC 惯例回 id = null 的错误。
            return JsonRpcResponse::err(Some(Value::Null), code, message).map(|r| r.to_line());
        }
    };
    let id = request.id.clone();
    let method = request.method.as_str();
    let response = match method {
        "initialize" => JsonRpcResponse::ok(id, initialize_result()),
        "tools/list" => JsonRpcResponse::ok(id, tools_list_result()),
        "tools/call" => tools_call(kernel, tokens, token_hex, id, &request.params),
        "ping" => JsonRpcResponse::ok(id, Value::object()),
        other => JsonRpcResponse::err(
            id,
            METHOD_NOT_FOUND,
            format!("未知方法「{other}」；只支持 initialize / tools/list / tools/call / ping"),
        ),
    };
    response.map(|response| response.to_line())
}

/// stdio 服务循环：读一行 → 处理 → 回包；EOF（stdin 关闭）后正常返回。
pub fn run(
    kernel: &mut Kernel,
    tokens: &TokenRegistry,
    token_hex: &str,
    transport: &mut dyn LineTransport,
) -> Result<(), ServerError> {
    loop {
        let line = transport.read_line()?;
        if let Some(response) = handle_line(kernel, tokens, token_hex, &line) {
            transport.write_line(&response)?;
        }
    }
}

/// 薄桥模式的一行处理器（实现在 [`crate::bridge`]，这里保留同形入口）。
///
/// 既有 [`handle_line`] 签名与离线行为零改；GUI 连接成功后页面工具改走薄桥。
pub fn handle_line_bridge(ctx: &mut crate::bridge::BridgeContext, line: &str) -> Option<String> {
    crate::bridge::handle_line_bridge(ctx, line)
}

/// 薄桥模式的 stdio 循环（实现在 [`crate::bridge`]）。
pub fn run_bridge(
    ctx: &mut crate::bridge::BridgeContext,
    transport: &mut dyn LineTransport,
) -> Result<(), ServerError> {
    crate::bridge::run_bridge(ctx, transport)
}

/// `initialize` 应答：协议版本 + 能力 + 服务器信息。
fn initialize_result() -> Value {
    let mut result = Value::object();
    result.insert("protocolVersion", Value::String(PROTOCOL_VERSION.to_string()));
    let mut capabilities = Value::object();
    let mut tools = Value::object();
    tools.insert("listChanged", Value::Bool(false));
    capabilities.insert("tools", tools);
    result.insert("capabilities", capabilities);
    let mut server_info = Value::object();
    server_info.insert("name", Value::String("zhulong-mcp".to_string()));
    server_info.insert("version", Value::String(env!("CARGO_PKG_VERSION").to_string()));
    result.insert("serverInfo", server_info);
    result
}

/// `tools/list` 应答：从方法表生成工具清单（E-A5 前半）。
fn tools_list_result() -> Value {
    let mut result = Value::object();
    result.insert("tools", tools_json(&zl_api::methods()));
    result
}

/// `tools/call`：`params.name` + `params.arguments` → 同一 dispatch。
///
/// API 错误以 `result.content` + `isError:true` 回传（§5.5 定稿），不阻塞循环。
fn tools_call(
    kernel: &mut Kernel,
    tokens: &TokenRegistry,
    token_hex: &str,
    id: Option<Value>,
    params: &Value,
) -> Option<JsonRpcResponse> {
    let Some(name) = params.get("name").and_then(Value::as_str) else {
        return JsonRpcResponse::err(id, INVALID_PARAMS, "tools/call 缺少 name 字段");
    };
    let arguments = match params.get("arguments") {
        None | Some(Value::Null) => Value::object(),
        Some(value) if value.as_object().is_some() => value.clone(),
        Some(_) => {
            return JsonRpcResponse::err(id, INVALID_PARAMS, "arguments 必须是 JSON 对象");
        }
    };
    let request = zl_api::ApiRequest {
        id: id.clone().unwrap_or(Value::Null),
        method: name.to_string(),
        params: arguments,
        token: None,
    };
    // 走与本地 API / TCP 完全相同的 dispatch（E-A5 的逐字节一致依赖这一点）。
    let response = dispatch_request(kernel, tokens, Some(token_hex), &request);
    wrap_response(response, id)
}

/// 把 API 应答包成 MCP `tools/call` 的 `content + isError`（薄桥共用）。
///
/// 离线路径与 GUI 回环路径共用这一处，保证成功回包逐字节一致。
pub fn wrap_response(response: zl_api::ApiResponse, id: Option<Value>) -> Option<JsonRpcResponse> {
    let (text, is_error) = match response {
        zl_api::ApiResponse::Ok { result, .. } => (to_string(&result), false),
        zl_api::ApiResponse::Err { error, .. } => (approval_text(&error), true),
    };
    let mut entry = Value::object();
    entry.insert("type", Value::String("text".to_string()));
    entry.insert("text", Value::String(text));
    let mut result = Value::object();
    result.insert("content", Value::Array(vec![entry]));
    result.insert("isError", Value::Bool(is_error));
    JsonRpcResponse::ok(id, result)
}

/// API 错误 → 客户端可见的中文文本（审批错误按 §5.5 口径原样回传）。
fn approval_text(error: &zl_api::ApiErrorBody) -> String {
    if error.code == zl_api::ApiErrorCode::ApprovalRequired {
        error.message.clone()
    } else {
        format!("{}：{}", error.code, error.message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jsonrpc::{PARSE_ERROR, PROTOCOL_VERSION};
    use zl_api::TokenRegistry;

    fn setup() -> (Kernel, TokenRegistry, String) {
        let mut kernel = Kernel::new();
        let mut tokens = TokenRegistry::new();
        let scopes: Vec<String> = zl_api::KNOWN_SCOPES.iter().map(|scope| scope.to_string()).collect();
        let (hex, _) = tokens.create(&mut kernel, "MCP 测试", &scopes).expect("应当能创建令牌");
        (kernel, tokens, hex)
    }

    #[test]
    fn 握手与工具清单报文形态正确() {
        let (mut kernel, tokens, hex) = setup();
        let init = handle_line(&mut kernel, &tokens, &hex, r#"{"jsonrpc":"2.0","id":1,"method":"initialize"}"#)
            .expect("initialize 应当回包");
        assert!(init.contains(PROTOCOL_VERSION), "实际：{init}");
        assert!(init.contains("zhulong-mcp"), "实际：{init}");

        let list = handle_line(&mut kernel, &tokens, &hex, r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#)
            .expect("tools/list 应当回包");
        assert!(list.contains("task.create"), "工具清单应有 task.create：{list}");
        assert!(list.contains("approval.list"), "工具清单应有 approval.list：{list}");
    }

    #[test]
    fn 通知不回包且未知方法回_32601() {
        let (mut kernel, tokens, hex) = setup();
        assert_eq!(
            handle_line(&mut kernel, &tokens, &hex, r#"{"jsonrpc":"2.0","method":"initialized"}"#),
            None,
            "通知不回包"
        );
        let unknown = handle_line(&mut kernel, &tokens, &hex, r#"{"jsonrpc":"2.0","id":3,"method":"bogus"}"#)
            .expect("未知方法应当回包");
        assert!(unknown.contains("-32601"), "实际：{unknown}");
        // 解析失败回 id = null 的 -32700。
        let bad = handle_line(&mut kernel, &tokens, &hex, "坏掉的行").expect("解析错误应当回包");
        let parsed = zl_json::parse(&bad).expect("错误响应应当是合法 JSON");
        let error = parsed.get("error").expect("应当有 error");
        assert_eq!(error.get("code").and_then(Value::as_i64), Some(PARSE_ERROR));
        assert_eq!(parsed.get("id"), Some(&Value::Null));
    }

    #[test]
    fn tools_call_经同一_dispatch_创建任务() {
        let (mut kernel, tokens, hex) = setup();
        let line = r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"task.create","arguments":{"name":"MCP 任务"}}}"#;
        let response = handle_line(&mut kernel, &tokens, &hex, line).expect("应当回包");
        assert!(response.contains(r#""isError":false"#), "实际：{response}");
        // result 序列化进 content[0].text（JSON-in-JSON），引号被转义。
        assert!(response.contains(r#"\"task_id\":\"T-1\""#), "实际：{response}");
    }

    #[test]
    fn tools_call_缺参数回_32602() {
        let (mut kernel, tokens, hex) = setup();
        let response = handle_line(
            &mut kernel,
            &tokens,
            &hex,
            r#"{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{}}"#,
        )
        .expect("应当回包");
        assert!(response.contains("-32602"), "实际：{response}");
    }
}
