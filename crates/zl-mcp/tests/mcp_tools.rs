//! E-A5 前半：`tools/list` 可枚举、与 `zl-api` 方法表一一对应、`initialize`
//! 握手报文形态。

use zl_json::Value;
use zl_mcp::{handle_line, PROTOCOL_VERSION};
use zl_api::methods;
use zl_api::{Kernel, TokenRegistry};

fn setup() -> (Kernel, TokenRegistry, String) {
    let mut kernel = Kernel::new();
    let mut tokens = TokenRegistry::new();
    let scopes: Vec<String> = zl_api::KNOWN_SCOPES.iter().map(|scope| scope.to_string()).collect();
    let (hex, _) = tokens.create(&mut kernel, "工具清单测试", &scopes).expect("应当能创建令牌");
    (kernel, tokens, hex)
}

#[test]
fn initialize_握手报文形态正确() {
    let (mut kernel, tokens, hex) = setup();
    let response = handle_line(
        &mut kernel,
        &tokens,
        &hex,
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
    )
    .expect("initialize 应当回包");
    let parsed = zl_json::parse(&response).expect("应当是合法 JSON");
    assert_eq!(parsed.get("jsonrpc").and_then(Value::as_str), Some("2.0"));
    assert_eq!(parsed.get("id"), Some(&Value::Int(1)));
    let result = parsed.get("result").expect("应当有 result");
    assert_eq!(
        result.get("protocolVersion").and_then(Value::as_str),
        Some(PROTOCOL_VERSION)
    );
    assert!(result.get("capabilities").expect("应当有 capabilities").get("tools").is_some());
    let server_info = result.get("serverInfo").expect("应当有 serverInfo");
    assert_eq!(server_info.get("name").and_then(Value::as_str), Some("zhulong-mcp"));
}

#[test]
fn tools_list_与方法表一一对应() {
    let (mut kernel, tokens, hex) = setup();
    let response = handle_line(
        &mut kernel,
        &tokens,
        &hex,
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
    )
    .expect("tools/list 应当回包");
    let parsed = zl_json::parse(&response).expect("应当是合法 JSON");
    let tools = parsed
        .get("result")
        .and_then(|result| result.get("tools"))
        .and_then(Value::as_array)
        .expect("应当有 tools 数组");
    let specs = methods();
    assert_eq!(tools.len(), specs.len(), "工具数与方法数一致");
    for (tool, spec) in tools.iter().zip(specs.iter()) {
        assert_eq!(tool.get("name").and_then(Value::as_str), Some(spec.name));
        let description = tool.get("description").and_then(Value::as_str).unwrap_or_default();
        assert!(!description.is_empty(), "{} 的描述不能为空", spec.name);
        let schema = tool.get("inputSchema").expect("应当有 inputSchema");
        assert_eq!(schema.get("type").and_then(Value::as_str), Some("object"));
        // 必需参数与方法表一致。
        let required: Vec<&str> = schema
            .get("required")
            .and_then(Value::as_array)
            .map(|values| values.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        let expected: Vec<&str> = spec.params.iter().filter(|p| p.required).map(|p| p.name).collect();
        assert_eq!(required, expected, "{} 的 required 应与方法表一致", spec.name);
    }
}

#[test]
fn 工具清单覆盖关键工具且名字与_api_方法同名() {
    let (mut kernel, tokens, hex) = setup();
    let response = handle_line(
        &mut kernel,
        &tokens,
        &hex,
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/list"}"#,
    )
    .expect("tools/list 应当回包");
    for name in ["task.create", "task.step", "snapshot.get", "approval.list", "system.whoami"] {
        assert!(response.contains(&format!(r#""name":"{name}""#)), "应有工具 {name}：{response}");
    }
    // MCP 工具名 = API 方法名（歧义 D 定稿）：每个方法名都出现在清单里。
    for spec in methods() {
        assert!(response.contains(&format!(r#""name":"{}""#, spec.name)));
    }
}

#[test]
fn 通知与_未知方法_边界正确() {
    let (mut kernel, tokens, hex) = setup();
    // 通知（无 id）不回包。
    assert_eq!(
        handle_line(&mut kernel, &tokens, &hex, r#"{"jsonrpc":"2.0","method":"initialized"}"#),
        None
    );
    // 未知方法回 -32601。
    let unknown = handle_line(&mut kernel, &tokens, &hex, r#"{"jsonrpc":"2.0","id":9,"method":"nope"}"#)
        .expect("未知方法应当回包");
    assert!(unknown.contains("-32601"), "实际：{unknown}");
}
