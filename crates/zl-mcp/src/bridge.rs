//! `zhulong-mcp` 的薄桥模式（Q1 / D-200 / D-203 / D-205）。
//!
//! 进程仍由 MCP 客户端以 `{"command":"zhulong-mcp"}` 拉起，但**不再作为页面
//! 数据源**：发现 GUI 握手文件后，`page.*`/`dom.*` 用一请求一短连回环转发到
//! GUI 侧同一 `dispatch`；未发现时这 7 个工具回中文 `E_IO`，既不伪造空页，
//! 也不在本地重新下载/解析。既有 23 个工具继续走离线兼容内核，行为零改。

use std::net::TcpStream;
use std::time::Duration;

use zl_api::{
    read_handshake, ApiError, ApiRequest, ApiResponse, Kernel, LineTransport, ServerError,
    TokenRegistry,
};
use zl_json::Value;

use crate::jsonrpc::{JsonRpcRequest, JsonRpcResponse, INVALID_PARAMS};
use crate::server::{handle_line, wrap_response};

/// 单条短连的读写超时（§3.5）。
const IO_TIMEOUT: Duration = Duration::from_millis(500);

/// 薄桥上下文：GUI 端点（若有）+ 仅用于离线兼容 23 工具的内核。
#[derive(Debug)]
pub struct BridgeContext {
    /// GUI 本地服务的回环端点；`None` 表示未发现 GUI。
    pub endpoint: Option<(String, u16)>,
    /// 一次性交接的令牌 hex；`None` 表示未发现 GUI。
    pub token_hex: Option<String>,
    /// 仅离线兼容既有 23 工具的内核；**禁止加载页面**。
    pub offline_kernel: Option<Kernel>,
    /// 离线兼容令牌注册表（内存态）。
    pub offline_tokens: TokenRegistry,
    /// 离线兼容用的令牌 hex（只在内存，不落盘）。
    pub offline_token_hex: String,
}

impl Default for BridgeContext {
    fn default() -> BridgeContext {
        BridgeContext {
            endpoint: None,
            token_hex: None,
            offline_kernel: None,
            offline_tokens: TokenRegistry::new(),
            offline_token_hex: String::new(),
        }
    }
}

/// 从握手文件（或环境变量覆盖）发现 GUI 本地服务。
///
/// 找不到时不算错误：薄桥仍可离线兼容既有 23 工具，页面工具在下一次
/// 调用时回中文 `E_IO`（§5.4 降级矩阵）。
pub fn discover() -> Result<BridgeContext, String> {
    let mut offline_kernel = Kernel::new();
    let mut offline_tokens = TokenRegistry::new();
    let scopes: Vec<String> = zl_api::KNOWN_SCOPES
        .iter()
        .map(|scope| scope.to_string())
        .collect();
    let (offline_token_hex, _) = offline_tokens
        .create(&mut offline_kernel, "MCP 离线兼容", &scopes)
        .map_err(|error| format!("建立离线兼容令牌失败：{error}"))?;
    let mut ctx = BridgeContext {
        endpoint: None,
        token_hex: None,
        offline_kernel: Some(offline_kernel),
        offline_tokens,
        offline_token_hex,
    };
    match read_handshake() {
        Ok(Some(handshake)) => {
            ctx.endpoint = Some(("127.0.0.1".to_string(), handshake.port));
            ctx.token_hex = Some(handshake.token_hex);
        }
        Ok(None) => {}
        Err(error) => {
            // 握手损坏：清掉陈旧文件避免反复重试，保持离线兼容。
            zl_api::discard_stale_handshake();
            eprintln!("zhulong-mcp：GUI 握手不可用（{error}），页面工具将回中文 E_IO");
        }
    }
    if let Ok(endpoint) = std::env::var("ZHULONG_GUI_ENDPOINT") {
        let (host, port) = endpoint
            .rsplit_once(':')
            .ok_or_else(|| "ZHULONG_GUI_ENDPOINT 需要 127.0.0.1:<端口>".to_string())?;
        if host != zl_api::LOCAL_BIND {
            return Err("GUI 端点只允许本机回环 127.0.0.1".to_string());
        }
        let port = port.parse::<u16>().map_err(|_| "GUI 端点端口非法".to_string())?;
        ctx.endpoint = Some((host.to_string(), port));
    }
    if let Ok(token) = std::env::var("ZHULONG_GUI_TOKEN") {
        ctx.token_hex = Some(token);
    }
    Ok(ctx)
}

/// 处理一行 JSON-RPC；页面工具走薄桥，其余走既有离线兼容路径。
pub fn handle_line_bridge(ctx: &mut BridgeContext, line: &str) -> Option<String> {
    let request = match JsonRpcRequest::parse_line(line) {
        Ok(request) => request,
        Err((code, message)) => {
            return JsonRpcResponse::err(Some(Value::Null), code, message).map(|item| item.to_line());
        }
    };
    let method = request.method.as_str();
    if method != "tools/call" {
        return offline_line(ctx, line);
    }
    let Some(name) = request.params.get("name").and_then(Value::as_str) else {
        return JsonRpcResponse::err(request.id.clone(), INVALID_PARAMS, "tools/call 缺少 name 字段")
            .map(|item| item.to_line());
    };
    if !is_page_tool(name) {
        return offline_line(ctx, line);
    }
    let arguments = match request.params.get("arguments") {
        None | Some(Value::Null) => Value::object(),
        Some(value) if value.as_object().is_some() => value.clone(),
        Some(_) => {
            return JsonRpcResponse::err(request.id.clone(), INVALID_PARAMS, "arguments 必须是 JSON 对象")
                .map(|item| item.to_line());
        }
    };
    let api_request = ApiRequest {
        id: request.id.clone().unwrap_or(Value::Null),
        method: name.to_string(),
        params: arguments,
        token: None,
    };
    let response = match forward(&api_request, ctx.endpoint.as_ref(), ctx.token_hex.as_deref()) {
        Ok(response) => response,
        Err(message) => {
            // §5.4：文件存在但连不上时删除陈旧握手，避免每次调用都重试。
            zl_api::discard_stale_handshake();
            ctx.endpoint = None;
            ctx.token_hex = None;
            ApiResponse::err(
                api_request.id.clone(),
                ApiError::io(format!("{message}；请先启动烛龙窗口")),
            )
        }
    };
    wrap_response(response, request.id.clone()).map(|item| item.to_line())
}

/// stdio 薄桥循环：读一行 → 处理 → 回包；EOF 后正常返回。
pub fn run_bridge(ctx: &mut BridgeContext, transport: &mut dyn LineTransport) -> Result<(), ServerError> {
    loop {
        let line = transport.read_line()?;
        if let Some(response) = handle_line_bridge(ctx, &line) {
            transport.write_line(&response)?;
        }
    }
}

/// 工具是否属于一期页面数据面（薄桥只转发这 7 项）。
fn is_page_tool(name: &str) -> bool {
    matches!(
        name,
        "page.list" | "page.current" | "page.snapshot" | "page.links"
            | "page.open" | "dom.node" | "dom.query"
    ) || name.starts_with("page.") || name.starts_with("dom.")
}

/// 既有 23 工具与握手类方法走原离线处理器，签名与行为零改。
fn offline_line(ctx: &mut BridgeContext, line: &str) -> Option<String> {
    let kernel = ctx.offline_kernel.as_mut()?;
    handle_line(
        kernel,
        &ctx.offline_tokens,
        &ctx.offline_token_hex,
        line,
    )
}

/// 一请求一短连：带令牌发一行 `ApiRequest`，读一行 `ApiResponse` 后关闭。
fn forward(
    request: &ApiRequest,
    endpoint: Option<&(String, u16)>,
    token_hex: Option<&str>,
) -> Result<ApiResponse, String> {
    let (host, port) = endpoint.ok_or_else(|| {
        "未连接到 GUI 本地只读服务，无法读取页面".to_string()
    })?;
    let hex = token_hex.ok_or_else(|| "GUI 令牌不可用".to_string())?;
    let mut stream = TcpStream::connect((host.as_str(), *port))
        .map_err(|error| format!("无法连接 GUI 本地服务：{error}"))?;
    stream
        .set_read_timeout(Some(IO_TIMEOUT))
        .map_err(|error| format!("无法设置读超时：{error}"))?;
    stream
        .set_write_timeout(Some(IO_TIMEOUT))
        .map_err(|error| format!("无法设置写超时：{error}"))?;
    use std::io::{BufRead, BufReader, Write};
    let mut outgoing = request.clone();
    outgoing.token = Some(hex.to_string());
    let line = zl_json::to_string(&request_value(&outgoing));
    stream
        .write_all(line.as_bytes())
        .and_then(|_| stream.write_all(b"\n"))
        .and_then(|_| stream.flush())
        .map_err(|error| format!("无法向 GUI 服务写请求：{error}"))?;
    let mut answer = String::new();
    BufReader::new(&stream)
        .read_line(&mut answer)
        .map_err(|error| format!("读取 GUI 服务应答超时或失败：{error}"))?;
    if answer.trim().is_empty() {
        return Err("GUI 服务没有返回应答".to_string());
    }
    ApiResponse::parse_line(answer.trim_end_matches(['\n', '\r']))
        .map_err(|error| format!("GUI 服务应答格式错误：{error}"))
}

/// 把信封写成 GUI 服务期待的对象（键序与 `ApiRequest` 一致）。
fn request_value(request: &ApiRequest) -> Value {
    let mut out = Value::object();
    out.insert("id", request.id.clone());
    out.insert("method", Value::String(request.method.clone()));
    out.insert("params", request.params.clone());
    out.insert(
        "token",
        request.token.as_ref().map_or(Value::Null, |hex| Value::String(hex.clone())),
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 页面工具集合恰为七项() {
        let names = [
            "page.list", "page.current", "page.snapshot", "page.links", "dom.node", "dom.query",
            "page.open",
        ];
        assert!(names.iter().all(|name| is_page_tool(name)));
        assert!(!is_page_tool("task.create"));
        assert!(!is_page_tool("snapshot.get"));
    }

    #[test]
    fn 无_GUI_时页面工具回_io_中文且不伪造空页() {
        let mut kernel = Kernel::new();
        let mut tokens = TokenRegistry::new();
        let scopes: Vec<String> = zl_api::KNOWN_SCOPES.iter().map(|scope| scope.to_string()).collect();
        let (hex, _) = tokens.create(&mut kernel, "薄桥测试", &scopes).expect("应当能创建令牌");
        let mut ctx = BridgeContext {
            endpoint: None,
            token_hex: None,
            offline_kernel: Some(kernel),
            offline_tokens: tokens,
            offline_token_hex: hex,
        };
        let line = r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"page.snapshot","arguments":{}}}"#;
        let answer = handle_line_bridge(&mut ctx, line).expect("页面工具应当回包");
        assert!(answer.contains(r#""isError":true"#), "实际：{answer}");
        assert!(answer.contains("E_IO：未连接到 GUI 本地只读服务"), "实际：{answer}");
        assert!(!answer.contains("format_version"), "不得伪造空快照");
    }

    #[test]
    fn 既有工具仍走离线兼容内核() {
        let mut ctx = discover().expect("离线内核应当可建立");
        let line = r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"task.create","arguments":{"name":"离线"}}}"#;
        let answer = handle_line_bridge(&mut ctx, line).expect("既有工具应当回包");
        assert!(answer.contains(r#""isError":false"#), "实际：{answer}");
        assert!(answer.contains(r#"\"task_id\":\"T-1\""#), "实际：{answer}");
    }
}
