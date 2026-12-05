//! E-A5 后半：`tools/call snapshot.get` 返回与 API `snapshot.get` **逐字节一致**。
//!
//! 两个通道都走同一 [`zl_api::dispatch`]：MCP 通道把 `result` 序列化进
//! `content[0].text`；API 通道直接返回 `result`。逐字节一致的比较基准是
//! `zl-json` 的确定性写出（键序 = 插入序）。

use zl_json::{parse, to_string, Value};
use zl_mcp::handle_line;
use zl_api::{dispatch, Kernel, TokenRegistry};
use zl_principal::PrincipalId;
use zl_kernel::TaskId;

fn setup() -> (Kernel, TokenRegistry, String, PrincipalId) {
    let mut kernel = Kernel::new();
    let mut tokens = TokenRegistry::new();
    let scopes = ["auth", "task:create", "task:step", "task:read", "snapshot:read"]
        .iter()
        .map(|scope| scope.to_string())
        .collect::<Vec<_>>();
    let (hex, principal) = tokens
        .create(&mut kernel, "快照对齐测试", &scopes)
        .expect("应当能创建令牌");
    (kernel, tokens, hex, principal)
}

/// 公共前置：建任务 + 挂文档 + 跑一次 look 步（产出语义快照）。
fn prepare(kernel: &mut Kernel, principal: PrincipalId) {
    let mut params = Value::object();
    params.insert("name", Value::String("快照对齐".to_string()));
    dispatch(kernel, principal, "task.create", params).expect("应当能创建");
    kernel
        .attach_document(principal, TaskId(1), "http://快照/", "<html><body><p>票价 42 元</p></body></html>".as_bytes())
        .expect("应当能挂文档");
    let mut step = Value::object();
    step.insert("task_id", Value::String("T-1".to_string()));
    dispatch(kernel, principal, "task.step", step).expect("look 步应当直接执行");
}

#[test]
fn 两个通道的_snapshot_输出逐字节一致() {
    let (mut kernel, tokens, hex, principal) = setup();
    prepare(&mut kernel, principal);

    // API 通道：dispatch snapshot.get → result Value → 确定性序列化。
    let mut api_params = Value::object();
    api_params.insert("task_id", Value::String("T-1".to_string()));
    let api_result = dispatch(&mut kernel, principal, "snapshot.get", api_params).expect("应当有快照");
    let api_bytes = to_string(&api_result);

    // MCP 通道：tools/call snapshot.get → content[0].text。
    let call = r#"{"jsonrpc":"2.0","id":10,"method":"tools/call","params":{"name":"snapshot.get","arguments":{"task_id":"T-1"}}}"#;
    let response = handle_line(&mut kernel, &tokens, &hex, call).expect("应当回包");
    let parsed = parse(&response).expect("应当是合法 JSON");
    let text = parsed
        .get("result")
        .and_then(|result| result.get("content"))
        .and_then(Value::as_array)
        .and_then(|entries| entries.first())
        .and_then(|entry| entry.get("text"))
        .and_then(Value::as_str)
        .expect("content[0].text 应当存在");
    let mcp_result = parse(text).expect("text 应当是合法 JSON");
    let mcp_bytes = to_string(&mcp_result);

    assert_eq!(api_bytes, mcp_bytes, "两个通道的快照输出必须逐字节一致");
    // isError 为 false。
    assert!(response.contains(r#""isError":false"#), "实际：{response}");
}

#[test]
fn 两个通道的_task_get_输出也逐字节一致() {
    let (mut kernel, tokens, hex, principal) = setup();
    prepare(&mut kernel, principal);

    let mut api_params = Value::object();
    api_params.insert("task_id", Value::String("T-1".to_string()));
    let api_result = dispatch(&mut kernel, principal, "task.get", api_params).expect("应当能查询");
    let api_bytes = to_string(&api_result);

    let call = r#"{"jsonrpc":"2.0","id":11,"method":"tools/call","params":{"name":"task.get","arguments":{"task_id":"T-1"}}}"#;
    let response = handle_line(&mut kernel, &tokens, &hex, call).expect("应当回包");
    let parsed = parse(&response).expect("应当是合法 JSON");
    let text = parsed
        .get("result")
        .and_then(|result| result.get("content"))
        .and_then(Value::as_array)
        .and_then(|entries| entries.first())
        .and_then(|entry| entry.get("text"))
        .and_then(Value::as_str)
        .expect("content[0].text 应当存在");
    assert_eq!(to_string(&parse(text).expect("text 应当是合法 JSON")), api_bytes);
}

#[test]
fn 未知方法在两个通道的错误语义一致() {
    let (mut kernel, tokens, hex, principal) = setup();
    // API 通道：E_UNKNOWN_METHOD。
    let api_error = dispatch(&mut kernel, principal, "不存在的方法", Value::object())
        .expect_err("应当报未知方法");
    assert_eq!(api_error.code, zl_api::ApiErrorCode::UnknownMethod);
    // MCP 通道：isError:true + 中文错误文案。
    let call = r#"{"jsonrpc":"2.0","id":12,"method":"tools/call","params":{"name":"不存在的方法","arguments":{}}}"#;
    let response = handle_line(&mut kernel, &tokens, &hex, call).expect("应当回包");
    assert!(response.contains(r#""isError":true"#), "实际：{response}");
    assert!(response.contains("E_UNKNOWN_METHOD"), "实际：{response}");
}
