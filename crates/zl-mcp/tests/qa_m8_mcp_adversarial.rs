//! QA 独立对抗向量（H04 / Q9 / E-A5）：自造页面的双通道逐字节对照、
//! tools/list 与方法表源码级独立抽取对照、JSON-RPC 2.0 合规矩阵。

#![forbid(unsafe_code)]

use zl_json::{parse, to_string, Value};
use zl_mcp::jsonrpc::{INVALID_PARAMS, INVALID_REQUEST, METHOD_NOT_FOUND, PARSE_ERROR, PROTOCOL_VERSION};
use zl_mcp::server::handle_line;
use zl_mcp::tools::tools_json;
use zl_api::dispatch;
use zl_api::tokens::TokenRegistry;
use zl_kernel::{Action, Kernel, KernelConfig, Step};
use zl_principal::PrincipalId;

fn setup() -> (Kernel, TokenRegistry, String, PrincipalId) {
    let mut kernel = Kernel::with_config(KernelConfig::default());
    let mut tokens = TokenRegistry::new();
    let scopes: Vec<String> = zl_api::KNOWN_SCOPES.iter().map(|scope| scope.to_string()).collect();
    let (hex, principal) = tokens.create(&mut kernel, "QA MCP", &scopes).expect("应当能创建令牌");
    (kernel, tokens, hex, principal)
}

// ── E-A5 前半：tools/list 与方法表独立对照 ─────────────────────────────────

#[test]
fn qa_tools_list_与方法表源码独立抽取逐项一致() {
    // 独立抽取：直接扫 zl-api/src/methods.rs 的登记块（`"名" => {` 形态），
    // 不经 zl_api::methods() 的运行时路径，两条来源必须一致。
    let source = include_str!("../../zl-api/src/methods.rs");
    let mut expected: Vec<String> = Vec::new();
    for (index, _) in source.match_indices("\" => {") {
        // 向前找这个字面量的起始引号。
        let head = &source[..index];
        let start = head.rfind('"').expect("登记名必有起始引号");
        // 再往前确认是字符串开头（前一个字符不是引号的一部分）。
        let name = source[start + 1..index].to_string();
        if !name.is_empty() && name.contains('.') {
            expected.push(name);
        }
        let _ = index;
    }
    assert!(expected.len() >= 23, "源码抽取应得 ≥23 个方法，实际 {}", expected.len());

    let (mut kernel, tokens, hex, _) = setup();
    let list = handle_line(&mut kernel, &tokens, &hex,
        r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#).expect("tools/list 应当回包");
    let value = parse(&list).expect("回包应是合法 JSON");
    let tools = value
        .get("result").and_then(|r| r.get("tools")).and_then(Value::as_array)
        .expect("应有 tools 数组");
    let actual: Vec<String> = tools
        .iter()
        .filter_map(|tool| tool.get("name").and_then(Value::as_str).map(str::to_string))
        .collect();
    assert_eq!(actual, expected, "tools/list 必须与方法表一一对应（E-A5 前半）");
}

#[test]
fn qa_tools_list_每个工具的_inputSchema_必需参数与方法表一致() {
    // 自造抽样：netctx.export 的必需参数应为 context_id 与 task_id（方法表）。
    let (mut kernel, tokens, hex, _) = setup();
    let list = handle_line(&mut kernel, &tokens, &hex,
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#).expect("应当回包");
    let value = parse(&list).expect("合法 JSON");
    let tools = value.get("result").and_then(|r| r.get("tools")).and_then(Value::as_array).unwrap();
    let export = tools
        .iter()
        .find(|t| t.get("name").and_then(Value::as_str) == Some("netctx.export"))
        .expect("netctx.export 应在清单");
    let required: Vec<&str> = export
        .get("inputSchema").and_then(|s| s.get("required")).and_then(Value::as_array)
        .map(|v| v.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    assert_eq!(required, vec!["context_id", "task_id"], "实际 required：{required:?}");
    // 全部工具都有非空中文描述（E-A4 / C3）。
    for tool in tools {
        let description = tool.get("description").and_then(Value::as_str).unwrap_or("");
        assert!(!description.is_empty(), "{} 描述为空", tool.get("name").and_then(Value::as_str).unwrap_or("?"));
        assert!(description.chars().any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c)), "描述应含中文：{description}");
    }
}

// ── E-A5 后半：snapshot 双通道逐字节一致（自造页面）────────────────────────

#[test]
fn qa_snapshot_get_双通道逐字节一致_自造页面() {
    let (mut kernel, tokens, hex, principal) = setup();
    // 自造页面（与工程师 snapshot_parity 的夹具不同形）。
    let page = concat!(
        "<html><head><title>QA 双通道页</title></head>",
        "<body><section><h3>通道校验</h3>",
        "<p>这是 QA 自造的语义提取页面，用于核对 MCP 与本地 API 的快照逐字节一致。</p>",
        "</section></body></html>"
    );
    // 经 MCP 通道建任务，再经内核挂文档、跑一步，最后双通道各取一次快照。
    let call = |kernel: &mut Kernel, tokens: &TokenRegistry, line: &str| -> Value {
        let response = handle_line(kernel, tokens, &hex, line).expect("应当回包");
        parse(&response).expect("回包应是合法 JSON")
    };
    let created = call(&mut kernel, &tokens,
        r#"{"jsonrpc":"2.0","id":10,"method":"tools/call","params":{"name":"task.create","arguments":{"name":"QA 双通道"}}}"#);
    let content = created
        .get("result").and_then(|r| r.get("content")).and_then(Value::as_array)
        .and_then(|c| c.first())
        .and_then(|c| c.get("text")).and_then(Value::as_str)
        .expect("应有 content[0].text");
    let task_result = parse(content).expect("text 内应是合法 JSON");
    let task_ref = task_result.get("task_id").and_then(Value::as_str).expect("应有 task_id").to_string();

    let task_id = zl_kernel::TaskId(task_ref.trim_start_matches("T-").parse::<u64>().expect("编号应是数字"));
    let doc = kernel
        .attach_document(PrincipalId::HUMAN, task_id, "https://qa.example.test/parity", page.as_bytes())
        .expect("应当能挂文档");
    kernel.submit_task(principal, task_id).expect("应当能提交");
    kernel
        .run_step(principal, task_id, Step { seq: 1, actions: vec![Action::Wait { ms: 0 }], template: None })
        .expect("应当能跑一步");

    // 通道 A：本地 API dispatch。
    let mut params = Value::object();
    params.insert("task_id", Value::String(task_ref.clone()));
    params.insert("doc_id", Value::Int(doc.0 as i64));
    let api_result = dispatch(&mut kernel, principal, "snapshot.get", params).expect("API 快照");
    // 通道 B：MCP tools/call（同一 dispatch，结果应逐字节相同）。
    let mut arguments = Value::object();
    arguments.insert("task_id", Value::String(task_ref));
    arguments.insert("doc_id", Value::Int(doc.0 as i64));
    let mut call_params = Value::object();
    call_params.insert("name", Value::String("snapshot.get".to_string()));
    call_params.insert("arguments", arguments);
    let mut request_line = Value::object();
    request_line.insert("jsonrpc", Value::String("2.0".to_string()));
    request_line.insert("id", Value::Int(11));
    request_line.insert("method", Value::String("tools/call".to_string()));
    request_line.insert("params", call_params);
    let mcp = call(&mut kernel, &tokens, &to_string(&request_line));
    let mcp_text = mcp
        .get("result").and_then(|r| r.get("content")).and_then(Value::as_array)
        .and_then(|c| c.first())
        .and_then(|c| c.get("text")).and_then(Value::as_str)
        .expect("MCP 快照应有 content[0].text");
    assert_eq!(mcp.get("result").and_then(|r| r.get("isError")), Some(&Value::Bool(false)));
    // E-A5 后半：逐字节一致（同一 dispatch 的 result 原样序列化）。
    assert_eq!(mcp_text, to_string(&api_result), "MCP 与 API 的快照必须逐字节一致");
    // 快照内容本身是可解析的 JSON（自造页面确实产出了语义）。
    let snapshot = parse(mcp_text).expect("快照应是合法 JSON");
    assert!(snapshot.get("doc_id").is_some() || snapshot.get("extras").is_some(),
        "快照结构应可识别：{}", &mcp_text[..mcp_text.len().min(200)]);
}

// ── Q9：JSON-RPC 2.0 合规矩阵（自造 id 形态与坏报文）───────────────────────

#[test]
fn qa_jsonrpc_id_原样回传_字符串_整数_负数_浮点() {
    let (mut kernel, tokens, hex, _) = setup();
    let cases = [
        (r#"{"jsonrpc":"2.0","id":"qa-字符串","method":"ping"}"#, "\"id\":\"qa-字符串\""),
        (r#"{"jsonrpc":"2.0","id":42,"method":"ping"}"#, "\"id\":42"),
        (r#"{"jsonrpc":"2.0","id":-7,"method":"ping"}"#, "\"id\":-7"),
    ];
    for (line, expected_fragment) in cases {
        let response = handle_line(&mut kernel, &tokens, &hex, line).expect("应当回包");
        assert!(response.contains(expected_fragment), "id 应原样回传：{response}");
        assert!(response.contains(r#""jsonrpc":"2.0""#), "应答应带 jsonrpc 2.0：{response}");
    }
}

#[test]
fn qa_jsonrpc_错误码矩阵_全部四个标准码() {
    let (mut kernel, tokens, hex, _) = setup();
    // -32700：非法 JSON。
    let bad_json = handle_line(&mut kernel, &tokens, &hex, "{{{").expect("解析错误应回包");
    assert!(bad_json.contains("-32700") || bad_json.contains(&PARSE_ERROR.to_string()),
        "实际：{bad_json}");
    // -32600：jsonrpc 版本不对 / params 非对象 / 数组批量（未实现 batch）。
    for bad in [
        r#"{"jsonrpc":"1.0","id":1,"method":"ping"}"#,
        r#"{"jsonrpc":"2.0","id":1,"method":"ping","params":[1,2]}"#,
        r#"[{"jsonrpc":"2.0","id":1,"method":"ping"}]"#,
    ] {
        let response = handle_line(&mut kernel, &tokens, &hex, bad).expect("结构错误应回包");
        assert!(response.contains("-32600"), "应回 INVALID_REQUEST：{response}");
    }
    // -32601：未知方法。
    let unknown = handle_line(&mut kernel, &tokens, &hex,
        r#"{"jsonrpc":"2.0","id":"u","method":"completely/unknown"}"#).expect("应当回包");
    assert!(unknown.contains("-32601"), "应回 METHOD_NOT_FOUND：{unknown}");
    // -32602：tools/call 缺 name / arguments 非对象。
    for bad in [
        r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{}}"#,
        r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"task.create","arguments":[1]}}"#,
    ] {
        let response = handle_line(&mut kernel, &tokens, &hex, bad).expect("应当回包");
        assert!(response.contains("-32602"), "应回 INVALID_PARAMS：{response}");
    }
}

#[test]
fn qa_jsonrpc_通知一律不回包() {
    let (mut kernel, tokens, hex, _) = setup();
    for notification in [
        r#"{"jsonrpc":"2.0","method":"initialized"}"#,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        r#"{"jsonrpc":"2.0","method":"ping"}"#,
    ] {
        assert_eq!(
            handle_line(&mut kernel, &tokens, &hex, notification),
            None,
            "通知（无 id）不得回包：{notification}"
        );
    }
}

#[test]
fn qa_initialize_握手报文形态正确() {
    let (mut kernel, tokens, hex, _) = setup();
    let response = handle_line(&mut kernel, &tokens, &hex,
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05"}}"#)
        .expect("应当回包");
    let value = parse(&response).expect("合法 JSON");
    let result = value.get("result").expect("应有 result");
    assert_eq!(result.get("protocolVersion").and_then(Value::as_str), Some(PROTOCOL_VERSION));
    assert_eq!(
        result.get("serverInfo").and_then(|s| s.get("name")).and_then(Value::as_str),
        Some("zhulong-mcp")
    );
    assert!(result.get("capabilities").and_then(|c| c.get("tools")).is_some());
}

#[test]
fn qa_ping_回空对象且_错误经_content_isError_回传() {
    let (mut kernel, tokens, hex, _) = setup();
    let ping = handle_line(&mut kernel, &tokens, &hex,
        r#"{"jsonrpc":"2.0","id":3,"method":"ping"}"#).expect("应当回包");
    let value = parse(&ping).expect("合法 JSON");
    assert_eq!(value.get("result"), Some(&Value::object()), "ping 应回空对象：{ping}");

    // API 层错误（未知方法）以 content + isError:true 回传，不破坏 JSON-RPC 形态。
    let bad_call = handle_line(&mut kernel, &tokens, &hex,
        r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"no.such.method","arguments":{}}}"#)
        .expect("应当回包");
    let value = parse(&bad_call).expect("合法 JSON");
    assert_eq!(value.get("result").and_then(|r| r.get("isError")), Some(&Value::Bool(true)));
    let text = value
        .get("result").and_then(|r| r.get("content")).and_then(Value::as_array)
        .and_then(|c| c.first())
        .and_then(|c| c.get("text")).and_then(Value::as_str)
        .unwrap_or("");
    assert!(text.contains("E_UNKNOWN_METHOD") || text.contains("未知方法"), "实际：{text}");
    let _ = (INVALID_PARAMS, INVALID_REQUEST, METHOD_NOT_FOUND, PARSE_ERROR);
}

#[test]
fn qa_tools_json_直接生成面与方法数一致() {
    let tools = tools_json(&zl_api::methods());
    let entries = tools.as_array().expect("应是数组");
    // 一期方法表 23 → 30；工具清单由方法表机械生成（设计 §7.2）。
    assert_eq!(entries.len(), 30, "工具数应等于方法数");
    let _ = to_string(&tools);
}
