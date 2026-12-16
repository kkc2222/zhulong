//! T05 独立对抗向量（MCP 薄桥协议面，Q1 / D-203 / D-205）。
//!
//! 自造报文序号、工具调用与错误向量；不依赖握手文件落盘，不修改任何生产代码。

#![forbid(unsafe_code)]

use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use zl_api::{
    dispatch_request, ApiRequest, ApiResponse, GuiLocalService, Kernel, KNOWN_SCOPES, LOCAL_BIND,
};
use zl_json::{parse, to_string, Value};
use zl_mcp::{
    bridge::handle_line_bridge, handle_line, tools_json, BridgeContext, PROTOCOL_VERSION,
};
use zl_principal::PrincipalId;

fn full_kernel() -> (Kernel, zl_api::TokenRegistry, String, PrincipalId) {
    let mut kernel = Kernel::new();
    let mut tokens = zl_api::TokenRegistry::new();
    let scopes: Vec<String> = KNOWN_SCOPES.iter().map(|scope| scope.to_string()).collect();
    let (hex, principal) = tokens.create(&mut kernel, "QA 薄桥", &scopes).expect("应能建令牌");
    (kernel, tokens, hex, principal)
}

fn offline_context() -> BridgeContext {
    let mut kernel = Kernel::new();
    let mut tokens = zl_api::TokenRegistry::new();
    let scopes: Vec<String> = KNOWN_SCOPES.iter().map(|scope| scope.to_string()).collect();
    let (hex, _) = tokens.create(&mut kernel, "QA 离线兼容", &scopes).expect("应能建令牌");
    BridgeContext {
        endpoint: None,
        token_hex: None,
        offline_kernel: Some(kernel),
        offline_tokens: tokens,
        offline_token_hex: hex,
    }
}

fn content_text(line: &str) -> String {
    let parsed = parse(line).expect("应是合法 JSON-RPC 回包");
    parsed
        .get("result")
        .and_then(|result| result.get("content"))
        .and_then(Value::as_array)
        .and_then(|items| items.first())
        .and_then(|item| item.get("text"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

// ── 协议面：握手、30 项工具、schema 逐项 ─────────────────────────────────

#[test]
#[allow(non_snake_case)]
fn qa_initialize协议与_tools_list_恰三十项且新工具_schema_正确() {
    let (mut kernel, tokens, hex, _principal) = full_kernel();
    let init = handle_line(
        &mut kernel, &tokens, &hex,
        r#"{"jsonrpc":"2.0","id":7101,"method":"initialize"}"#,
    ).expect("initialize 应回包");
    assert!(init.contains(PROTOCOL_VERSION), "协议版本应为 2024-11-05：{init}");
    assert!(init.contains("zhulong-mcp"), "服务名应在回包中：{init}");

    let list = handle_line(
        &mut kernel, &tokens, &hex,
        r#"{"jsonrpc":"2.0","id":7102,"method":"tools/list"}"#,
    ).expect("tools/list 应回包");
    let parsed = parse(&list).expect("应为 JSON");
    let tools = parsed.get("result").and_then(|r| r.get("tools")).and_then(Value::as_array)
        .expect("应含 tools 数组");
    assert_eq!(tools.len(), 30, "tools/list 必须恰 30 项");
    assert_eq!(
        tools[23].get("name").and_then(Value::as_str),
        Some("page.list"),
        "第 24 项应是被追加的第一个页面工具"
    );

    let built = tools_json(&zl_api::methods());
    assert_eq!(to_string(&built), to_string(&Value::Array(tools.to_vec())), "tools/list 必须由方法表机械生成");
    let open_tool = &tools.iter().find(|tool| tool.get("name").and_then(Value::as_str) == Some("page.open"))
        .expect("应含 page.open");
    let schema = open_tool.get("inputSchema").expect("应有 inputSchema");
    let required: Vec<&str> = schema.get("required").and_then(Value::as_array).unwrap()
        .iter().filter_map(Value::as_str).collect();
    assert_eq!(required, ["url"], "page.open 只必需 url，没有 mode");
    assert_eq!(schema.get("properties").and_then(Value::as_object).unwrap().len(), 1);
    assert!(!open_tool.get("description").and_then(Value::as_str).unwrap_or("").is_empty());
}

// ── 无 GUI 降级：七工具回 E_IO 中文，不伪造空页 ─────────────────────────

#[test]
#[allow(non_snake_case)]
fn qa_未发现_GUI_时七个页面工具全部回_io_中文且不伪造快照() {
    let tools = [
        ("page.list", "{}"),
        ("page.current", "{}"),
        ("page.snapshot", "{}"),
        ("page.links", "{}"),
        ("dom.node", r#"{"node_id":1}"#),
        ("dom.query", r#"{"tag":"p"}"#),
        ("page.open", r#"{"url":"https://qa-t05.invalid/open"}"#),
    ];
    for (index, (name, arguments)) in tools.iter().enumerate() {
        let mut ctx = offline_context();
        let line = format!(
            r#"{{"jsonrpc":"2.0","id":{},"method":"tools/call","params":{{"name":"{}","arguments":{}}}}}"#,
            7200 + index, name, arguments
        );
        let answer = handle_line_bridge(&mut ctx, &line)
            .unwrap_or_else(|| panic!("{name} 应回包"));
        let parsed = parse(&answer).expect("应为合法 JSON-RPC");
        assert_eq!(
            parsed.get("result").and_then(|r| r.get("isError")).and_then(Value::as_bool),
            Some(true),
            "{name} 必须 isError:true：{answer}"
        );
        let text = content_text(&answer);
        assert!(text.starts_with("E_IO："), "{name} 必须是中文 E_IO：{text}");
        assert!(text.contains("未连接到 GUI 本地只读服务"), "{name} 文案不符：{text}");
        assert!(!text.contains("format_version"), "{name} 不得伪造空快照");
    }
}

#[test]
#[allow(non_snake_case)]
fn qa_薄桥下既有_23_工具离线兼容仍成功() {
    let mut ctx = offline_context();
    let line = r#"{"jsonrpc":"2.0","id":7300,"method":"tools/call","params":{"name":"task.create","arguments":{"name":"薄桥离线任务"}}}"#;
    let answer = handle_line_bridge(&mut ctx, line).expect("应有回包");
    let parsed = parse(&answer).expect("应为 JSON-RPC");
    assert_eq!(parsed.get("result").and_then(|r| r.get("isError")).and_then(Value::as_bool), Some(false));
    assert!(content_text(&answer).contains(r#""task_id":"T-1""#), "离线 task.create 应回任务号：{answer}");
    assert!(content_text(&answer).contains("已创建"), "离线 task.create 应回中文状态：{answer}");
}

// ── 与真实 GUI 回环服务的端到端：令牌透传与串行 ──────────────────────────

#[test]
#[allow(non_snake_case)]
fn qa_伪造令牌经回环服务回_E_NO_SCOPE_且薄桥不降级() {
    let (mut kernel, _tokens, _hex, _principal) = full_kernel();
    let scopes: Vec<String> = KNOWN_SCOPES.iter().map(|scope| scope.to_string()).collect();
    let (mut service, handshake) = GuiLocalService::bind(&mut kernel, "QA GUI 服务", &scopes)
        .expect("回环监听应成功");
    assert_eq!(service.port(), handshake.port);
    assert_eq!(LOCAL_BIND, "127.0.0.1");

    let (done_tx, done_rx) = mpsc::channel();
    let pump = thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            if service.poll_one(&mut kernel).unwrap_or(0) > 0 {
                let _ = done_tx.send(());
                return;
            }
            thread::sleep(Duration::from_millis(5));
        }
    });

    let mut ctx = offline_context();
    ctx.endpoint = Some((LOCAL_BIND.to_string(), handshake.port));
    ctx.token_hex = Some("00000000000000000000000000000000".to_string());
    let line = r#"{"jsonrpc":"2.0","id":7400,"method":"tools/call","params":{"name":"page.list","arguments":{}}}"#;
    let answer = handle_line_bridge(&mut ctx, line).expect("应有回包");
    let text = content_text(&answer);
    assert!(text.starts_with("E_NO_SCOPE："), "令牌错误必须原样透传：{text}");
    assert!(!text.contains("E_IO"), "不得降级为 IO 或本地读：{text}");
    assert_eq!(ctx.endpoint.as_ref().map(|(_, port)| *port), Some(handshake.port));
    done_rx.recv_timeout(Duration::from_secs(3)).expect("服务应处理到请求");
    pump.join().expect("服务线程应正常结束");
}

#[test]
#[allow(non_snake_case)]
fn qa_有效令牌经薄桥列页返回空数组而非伪造页面() {
    let (mut kernel, _tokens, _hex, _principal) = full_kernel();
    let human = kernel.human();
    let context = kernel.create_context(&human, "QA 薄桥上下文").expect("应能建上下文");
    kernel.set_gui_context(context);
    let scopes: Vec<String> = KNOWN_SCOPES.iter().map(|scope| scope.to_string()).collect();
    let (mut service, handshake) = GuiLocalService::bind(&mut kernel, "QA GUI 服务", &scopes)
        .expect("回环监听应成功");
    let valid_hex = handshake.token_hex.clone();
    let (done_tx, done_rx) = mpsc::channel();
    let pump = thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            if service.poll_one(&mut kernel).unwrap_or(0) > 0 {
                let _ = done_tx.send(());
                return;
            }
            thread::sleep(Duration::from_millis(5));
        }
    });

    let mut ctx = offline_context();
    ctx.endpoint = Some((LOCAL_BIND.to_string(), handshake.port));
    ctx.token_hex = Some(valid_hex);
    let line = r#"{"jsonrpc":"2.0","id":7500,"method":"tools/call","params":{"name":"page.list","arguments":{}}}"#;
    let answer = handle_line_bridge(&mut ctx, line).expect("应有回包");
    let parsed = parse(&answer).expect("应为 JSON-RPC");
    assert_eq!(parsed.get("result").and_then(|r| r.get("isError")).and_then(Value::as_bool), Some(false));
    assert_eq!(content_text(&answer), "[]", "没有窗口时应如实回空数组");
    done_rx.recv_timeout(Duration::from_secs(3)).expect("服务应处理到请求");
    pump.join().expect("服务线程应正常结束");
}

#[test]
#[allow(non_snake_case)]
fn qa_信封层无令牌一律_e_no_scope_且原样回传_id() {
    let (mut kernel, tokens, _hex, _principal) = full_kernel();
    let request = ApiRequest {
        id: Value::String("qa-t05-7600".into()),
        method: "page.snapshot".into(),
        params: Value::object(),
        token: None,
    };
    match dispatch_request(&mut kernel, &tokens, None, &request) {
        ApiResponse::Err { id, error } => {
            assert_eq!(id, request.id, "请求 id 必须原样回传");
            assert_eq!(error.code, zl_api::ApiErrorCode::NoScope);
        }
        ApiResponse::Ok { .. } => panic!("无令牌不得读页面"),
    }
}
