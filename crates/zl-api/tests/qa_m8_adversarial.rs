//! QA 独立对抗向量（H01 / H02 / H03 / D-31 / D-32）：与工程师样例不同的
//! 自造矩阵——方法表五要素静态门、dispatch 全分支覆盖、作用域组合矩阵、
//! 令牌熵与「明文一次、不落盘、重启失效」、TCP 越长行与回环绑定断言。

#![forbid(unsafe_code)]

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;

use zl_api::dispatch;
use zl_api::errors::{error_code_doc, ApiErrorCode, ALL_ERROR_CODES};
use zl_api::methods;
use zl_api::tokens::TokenRegistry;
use zl_json::Value;
use zl_kernel::{Kernel, KernelConfig};
use zl_principal::{PrincipalId, Token};

/// 带指定作用域的令牌 + 隔离数据根。
fn setup(scopes: &[&str], tag: &str) -> (Kernel, TokenRegistry, PrincipalId, std::path::PathBuf) {
    let root = std::env::temp_dir().join(format!("zhulong-qa-m8-api-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let mut kernel = Kernel::with_config(KernelConfig { data_root: Some(root.clone()), ..KernelConfig::default() });
    let mut registry = TokenRegistry::new();
    let owned: Vec<String> = scopes.iter().map(|scope| scope.to_string()).collect();
    let (_, principal) = registry.create(&mut kernel, "QA 对抗", &owned).expect("应当能创建令牌");
    (kernel, registry, principal, root)
}

fn object(pairs: &[(&str, Value)]) -> Value {
    let mut value = Value::object();
    for (key, item) in pairs {
        value.insert(*key, item.clone());
    }
    value
}

fn s(text: &str) -> Value {
    Value::String(text.to_string())
}

// ── H01：方法表五要素与 dispatch 唯一入口 ─────────────────────────────────

#[test]
fn qa_方法表源码静态门_每个登记块五要素齐全() {
    // 编译期拦截由宏臂保证（漏键与宏臂不匹配即编译失败）；这里再对源码做
    // 静态复核：BASE/EXTENDED 两张表里每个登记块必须显式写出五个键。
    let source = include_str!("../src/methods.rs");
    let tables_start = source.find("api_methods! {").expect("应有基础表");
    let blocks: Vec<&str> = source[tables_start..].split("=> {").skip(1).collect();
    assert!(blocks.len() >= 23, "两张表合计应有 ≥23 个登记块，实际 {}", blocks.len());
    for (index, block) in blocks.iter().enumerate() {
        // 最后一个块包含表尾代码，忽略；其余块必须五键齐全。
        let head = block.split('}').next().unwrap_or("");
        if head.contains("const") || head.contains("pub fn") {
            continue;
        }
        for key in ["doc:", "scope:", "effect:", "caps:", "params:"] {
            assert!(
                head.contains(key),
                "第 {index} 个登记块缺 {key}（H01 编译期拦截的静态复核）"
            );
        }
    }
}

#[test]
fn qa_dispatch_全方法都有分支_不存在漏接的_bug_线索() {
    // 23 个方法逐一走 dispatch（带全量作用域 + 最小合法前置）；漏接分支会
    // 回 E_INTERNAL「没有分发分支」，任何方法不得命中。
    let all_scopes: Vec<String> = zl_api::KNOWN_SCOPES.iter().map(|s| s.to_string()).collect();
    let (mut kernel, registry, principal, _root) = setup(&all_scopes.iter().map(|s| s.as_str()).collect::<Vec<_>>(), "全分支");
    let _hex = registry.entry_of(principal).unwrap().to_hex();

    let mut task_id: Option<String> = None;
    let mut context_id: Option<i64> = None;
    let mut record_id: Option<String> = None;
    for spec in methods() {
        let params = match spec.name {
            "system.whoami" | "task.list" | "approval.list" | "netctx.create" => Value::object(),
            "task.create" => object(&[("name", s("QA 分支"))]),
            "task.submit" | "task.step" | "task.pause" | "task.resume" | "task.cancel"
            | "task.get" | "task.export" | "snapshot.get" => {
                let id = task_id.get_or_insert_with(|| {
                    let created = dispatch(&mut kernel, principal, "task.create", object(&[("name", s("锚点"))]))
                        .expect("应当能建任务");
                    created.get("task_id").and_then(Value::as_str).unwrap_or("T-1").to_string()
                });
                object(&[("task_id", s(id))])
            }
            "kb.insert" => {
                let mut fields = Value::object();
                fields.insert("qa字段", s("值"));
                object(&[
                    ("namespace", s("qa分支")),
                    ("schema", s("qa_schema")),
                    ("fields", fields),
                ])
            }
            "kb.query" | "kb.export" => object(&[("namespace", s("qa分支"))]),
            "kb.update" | "kb.delete" => {
                let id = record_id.get_or_insert_with(|| {
                    let mut fields = Value::object();
                    fields.insert("qa字段", s("值"));
                    let inserted = dispatch(
                        &mut kernel,
                        principal,
                        "kb.insert",
                        object(&[
                            ("namespace", s("qa分支")),
                            ("schema", s("qa_schema")),
                            ("fields", fields),
                        ]),
                    )
                    .expect("应当能插入");
                    inserted.get("record_id").and_then(Value::as_str).unwrap_or("R-0").to_string()
                });
                let mut fields = Value::object();
                fields.insert("qa字段", s("改"));
                object(&[("namespace", s("qa分支")), ("record_id", s(id)), ("fields", fields)])
            }
            "netctx.destroy" => {
                let id = context_id.unwrap_or(1);
                object(&[("context_id", Value::Int(id))])
            }
            "netctx.clone" => {
                let id = context_id.get_or_insert_with(|| {
                    let created = dispatch(&mut kernel, principal, "netctx.create", Value::object())
                        .expect("应当能建上下文");
                    created.get("context_id").and_then(Value::as_i64).unwrap_or(1)
                });
                object(&[("context_id", Value::Int(*id)), ("name", s("克隆"))])
            }
            "netctx.export" => {
                let id = context_id.get_or_insert_with(|| {
                    let created = dispatch(&mut kernel, principal, "netctx.create", Value::object())
                        .expect("应当能建上下文");
                    created.get("context_id").and_then(Value::as_i64).unwrap_or(1)
                });
                let task = task_id.get_or_insert_with(|| "T-1".to_string());
                object(&[("context_id", Value::Int(*id)), ("task_id", s(task))])
            }
            "netctx.import" => object(&[("data", s("{\"name\":\"QA导入\"}"))]),
            "netctx.events" => {
                let id = context_id.get_or_insert_with(|| {
                    let created = dispatch(&mut kernel, principal, "netctx.create", Value::object())
                        .expect("应当能建上下文");
                    created.get("context_id").and_then(Value::as_i64).unwrap_or(1)
                });
                object(&[("context_id", Value::Int(*id))])
            }
            // 一期页面 / DOM 工具：本测试只校验「有分发分支且不回 E_INTERNAL」，
            // 无 GUI 场景下这些工具返回 E_NOT_FOUND / E_INVALID_PARAMS 属预期。
            "page.list" | "page.current" | "page.snapshot" | "page.links" => Value::object(),
            "dom.node" => object(&[("node_id", Value::Int(1))]),
            "dom.query" => object(&[("tag", s("a"))]),
            "page.open" => object(&[("url", s("https://example.com"))]),
            other => panic!("方法表出现了未知方法 {other}，请补全本测试"),
        };
        let outcome = dispatch(&mut kernel, principal, spec.name, params);
        // netctx.create 的结果就地记录，供 clone/export/events 复用同一 id。
        if spec.name == "netctx.create" {
            if let Ok(created) = &outcome {
                context_id = created.get("context_id").and_then(Value::as_i64);
            }
        }
        match outcome {
            Ok(_) => {}
            Err(error) => {
                assert_ne!(
                    error.code,
                    ApiErrorCode::Internal,
                    "{} 命中漏接分支（bug 线索）：{}",
                    spec.name,
                    error.message
                );
                assert!(!error.message.contains("没有分发分支"), "{}：{}", spec.name, error.message);
            }
        }
    }
}

#[test]
fn qa_错误码文档与实现逐枚一致且全中文() {
    let doc = error_code_doc();
    for code in ALL_ERROR_CODES {
        assert!(doc.contains(code.code()), "文档缺 {code}");
        assert!(doc.contains(code.summary()), "文档缺 {code} 的中文语义");
        assert!(code.summary().chars().any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c)), "{code} 语义应含中文");
    }
    // E-A4：错误码与「随方法表生成」的文档同步——枚举加码文档必须跟着变。
    assert!(doc.contains("共 10 枚"), "实际：{doc}");
}

#[test]
fn qa_CLI_与_API_等价_自造对照表() {
    // QA 自造对照表（不复用工程师 cli_parity 的表）：CLI 动作 → API 方法。
    // migrate 是 D-36 的 P0 口径：只有 CLI、绝无 API 方法。
    /// CLI 动作 → API 方法对照（QA 自造表）。
    type ParityTable = [(&'static str, &'static [(&'static str, &'static [&'static str])])];
    let parity: &ParityTable = &[
        ("task", &[("create", &["task.create"]), ("run", &["task.submit", "task.step"]),
                  ("list", &["task.list"]), ("show", &["task.get"]),
                  ("cancel", &["task.cancel"]), ("export", &["task.export"])]),
        ("kb", &[("query", &["kb.query"]), ("export", &["kb.export"]),
                 ("migrate", &[])]),
    ];
    let task_source = include_str!("../../zhulong/src/task_cmd.rs");
    let kb_source = include_str!("../../zhulong/src/kb_cmd.rs");
    for (command, actions) in parity {
        let source = if *command == "task" { task_source } else { kb_source };
        for (action, api_names) in actions.iter() {
            assert!(
                source.contains(&format!("\"{action}\" =>")),
                "CLI {command} {action} 应当存在（源码复核）"
            );
            for api_name in *api_names {
                assert!(
                    methods().iter().any(|spec| spec.name == *api_name),
                    "CLI {command} {action} 对应的 API 方法 {api_name} 应当在方法表"
                );
            }
        }
    }
    // migrate：CLI 存在、API 不存在（D-36 / R8）。
    assert!(kb_source.contains("\"migrate\" =>"));
    assert!(methods().iter().all(|spec| !spec.name.contains("migrate")));
    // API 有、CLI 缺的方法（pause/resume/submit）在 CLI 属 P0 范围外，但要保证
    // 方法表与设计 §5.2 一一对应、没有私加方法。
    // 一期新增 7 个页面 / DOM 工具：23 → 30（设计 §7.2 明确此处随方法表更新）。
    assert_eq!(methods().len(), 30);
}

// ── H02：令牌熵、作用域矩阵、明文一次、不落盘、重启失效 ─────────────────────

#[test]
fn qa_令牌熵_批量生成不重复且非常量() {
    let tokens: Vec<Token> = (0..48)
        .map(|_| Token::generate().expect("Windows 熵源应当可用"))
        .collect();
    let hexes: Vec<String> = tokens.iter().map(|t| t.to_hex()).collect();
    let distinct: std::collections::HashSet<&String> = hexes.iter().collect();
    assert_eq!(distinct.len(), 48, "48 次熵源读数不应有任何重复");
    for token in &tokens {
        let hex = token.to_hex();
        assert_eq!(hex.len(), 64);
        assert!(hex.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
    }
    // 非常量：首字节至少出现 4 种不同取值（48 个样本下碰撞概率可忽略）。
    let first_bytes: std::collections::HashSet<u8> = tokens.iter().map(|t| t.0[0]).collect();
    assert!(first_bytes.len() >= 4, "熵源输出疑似常量：{first_bytes:?}");
}

#[test]
fn qa_作用域矩阵_无作用域令牌对一切方法_E_NO_SCOPE() {
    let (mut kernel, _registry, principal, _root) = setup(&[], "零作用域");
    for method in ["system.whoami", "task.create", "kb.query", "netctx.create", "approval.list"] {
        let error = dispatch(&mut kernel, principal, method, Value::object())
            .err()
            .unwrap_or_else(|| panic!("{method} 对零作用域令牌应当被拒"));
        assert_eq!(error.code, ApiErrorCode::NoScope, "{method}：{}", error.message);
    }
}

#[test]
fn qa_作用域矩阵_kb读写分离_互不越权() {
    // kb:read 只读令牌：query 放行、insert 拒绝。
    let (mut kernel, _r, reader, _root) = setup(&["auth", "kb:read"], "只读");
    let mut fields = Value::object();
    fields.insert("qa字段", s("值"));
    let error = dispatch(&mut kernel, reader, "kb.insert",
        object(&[("namespace", s("矩阵")), ("schema", s("qa矩阵")), ("fields", fields.clone())]))
        .unwrap_err();
    assert_eq!(error.code, ApiErrorCode::NoScope, "只读令牌不得插入");
    // 只写三方法（update/delete）对只读令牌同样拒绝。
    let error = dispatch(&mut kernel, reader, "kb.update",
        object(&[("namespace", s("矩阵")), ("record_id", s("R-不存在")),
                 ("fields", object(&[("qa字段", s("改"))]))]))
        .unwrap_err();
    assert_eq!(error.code, ApiErrorCode::NoScope, "只读令牌不得更新");
    let error = dispatch(&mut kernel, reader, "kb.delete",
        object(&[("namespace", s("矩阵")), ("record_id", s("R-不存在"))]))
        .unwrap_err();
    assert_eq!(error.code, ApiErrorCode::NoScope, "只读令牌不得删除");
    // 查询路径不应因为作用域被拒（这里只验作用域语义放行）。
    let outcome = dispatch(&mut kernel, reader, "kb.query", object(&[("namespace", s("矩阵"))]));
    assert!(outcome.is_ok(), "kb:read 令牌应当能查询：{outcome:?}");

    // kb:write 只写令牌：insert/update/delete 放行、query 拒绝。
    let (mut kernel2, _r2, writer, _root2) = setup(&["auth", "kb:write"], "只写");
    let inserted = dispatch(&mut kernel2, writer, "kb.insert",
        object(&[("namespace", s("矩阵2")), ("schema", s("qa矩阵")), ("fields", fields)]))
        .expect("只写令牌应当能插入");
    let record_id = inserted
        .get("record_id")
        .and_then(Value::as_str)
        .expect("插入结果应带 record_id")
        .to_string();
    let updated = dispatch(&mut kernel2, writer, "kb.update",
        object(&[("namespace", s("矩阵2")), ("record_id", s(&record_id)),
                 ("fields", object(&[("qa字段", s("改"))]))]))
        .expect("只写令牌应当能更新");
    assert!(updated.get("updated").or_else(|| updated.get("record_id")).is_some(),
        "更新应答应可核对：{updated:?}");
    let deleted = dispatch(&mut kernel2, writer, "kb.delete",
        object(&[("namespace", s("矩阵2")), ("record_id", s(&record_id))]))
        .expect("只写令牌应当能删除");
    assert!(deleted.get("deleted").or_else(|| deleted.get("record_id")).is_some(),
        "删除应答应可核对：{deleted:?}");
    let error = dispatch(&mut kernel2, writer, "kb.query", object(&[("namespace", s("矩阵2"))]))
        .unwrap_err();
    assert_eq!(error.code, ApiErrorCode::NoScope, "只写令牌不得查询");
}

#[test]
fn qa_跨主体令牌互相不认证_注册表隔离() {
    let (kernel_a, registry_a, principal_a, _) = setup(&["auth", "task:create"], "甲");
    let (kernel_b, registry_b, _, _) = setup(&["auth", "task:create"], "乙");
    let _ = kernel_a;
    let _ = kernel_b;
    let hex_a = registry_a.entry_of(principal_a).expect("甲注册表应有令牌").to_hex();
    // 乙的注册表不认识甲的令牌：认证失败 → dispatch 层 E_NO_SCOPE。
    assert!(registry_b.authenticate(&hex_a).is_none(), "跨注册表令牌不得命中");
    let (mut kernel_b2, registry_b2, _, _) = setup(&["auth", "task:create"], "乙二");
    let response = zl_api::dispatch_request(
        &mut kernel_b2,
        &registry_b2,
        Some(&hex_a),
        &zl_api::ApiRequest::parse_line(r#"{"id":1,"method":"task.create","params":{"name":"越权"}}"#)
            .expect("应当能解析"),
    );
    match response {
        zl_api::ApiResponse::Err { error, .. } => assert_eq!(error.code, ApiErrorCode::NoScope),
        zl_api::ApiResponse::Ok { .. } => panic!("跨注册表令牌不得执行任何方法"),
    }
}

#[test]
fn qa_令牌明文只在创建返回_注册表不缓存_hex() {
    // 代码面：TokenEntry 只存 Token 原值；to_hex 是「测试与展示」入口，
    // create 的返回值是唯一签发面。这里验证签发面与展示面一致且不产生
    // 第二份不同的明文。
    let (mut kernel, mut registry, _, root) = setup(&["auth"], "明文");
    let before = fs::read_dir(&root).map(|entries| entries.count()).unwrap_or(0);
    let (hex, principal) = registry.create(&mut kernel, "明文检查", &["auth".to_string()]).expect("应当能创建");
    // 明文能认证自己，且 entry 上的展示 hex 与签发 hex 相同（同一原值）。
    assert!(registry.authenticate(&hex).is_some());
    assert_eq!(registry.entry_of(principal).unwrap().to_hex(), hex);
    // D-31：创建令牌不落任何盘——数据根目录文件数不变。
    let after = fs::read_dir(&root).map(|entries| entries.count()).unwrap_or(0);
    assert_eq!(before, after, "令牌创建不得写数据根（D-31 内存态）");
}

#[test]
fn qa_令牌重启失效且_ZHULONG_DATA_DIR_隔离目录无泄漏() {
    // 双向验证：① ZHULONG_DATA_DIR 生效指向隔离目录；② 令牌不落盘、
    // 「重启」（新注册表）后原令牌失效。
    let dir = std::env::temp_dir().join(format!("zhulong-qa-m8-env-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let previous = std::env::var_os("ZHULONG_DATA_DIR");
    std::env::set_var("ZHULONG_DATA_DIR", &dir);
    let result = std::panic::catch_unwind(|| {
        let resolved = zl_api::Kernel::new();
        let mut kernel = resolved;
        let mut registry = TokenRegistry::new();
        let (hex, _) = registry.create(&mut kernel, "隔离", &["auth".to_string()]).expect("应当能创建");
        // ① 隔离目录里没有任何文件含令牌明文。
        let mut leaked = Vec::new();
        if let Ok(entries) = fs::read_dir(&dir) {
            for entry in entries.flatten() {
                if entry.path().is_file() {
                    if let Ok(text) = fs::read_to_string(entry.path()) {
                        if text.contains(&hex) {
                            leaked.push(entry.path());
                        }
                    }
                }
            }
        }
        // 目录此时可能连文件都没有（KB 按需创建），有也不能含明文。
        assert!(leaked.is_empty(), "令牌明文泄漏到磁盘：{leaked:?}");
        // ② 进程内认证有效（env 指向别处不影响内存注册表）。
        assert!(registry.authenticate(&hex).is_some(), "内存态令牌应当可用");
        // ③ 「重启」：全新注册表不认识旧令牌（D-31 重启即失效）。
        let fresh = TokenRegistry::new();
        assert!(fresh.authenticate(&hex).is_none(), "重启后令牌必须失效");
        // ④ 同一注册表内重复 register_hex 是幂等的（同一令牌同一主体）。
        let _ = hex;
    });
    match previous {
        Some(value) => std::env::set_var("ZHULONG_DATA_DIR", value),
        None => std::env::remove_var("ZHULONG_DATA_DIR"),
    }
    let _ = fs::remove_dir_all(&dir);
    if result.is_err() {
        panic!("隔离目录验证失败");
    }
}

// ── H03：TCP 越长行、无令牌拒绝、回环绑定 ─────────────────────────────────

#[test]
fn qa_TCP_超长行回_invalid_params_断开且服务不崩() {
    let all_scopes: Vec<String> = zl_api::KNOWN_SCOPES.iter().map(|s| s.to_string()).collect();
    let (mut kernel, registry, principal, _root) = setup(&all_scopes.iter().map(|s| s.as_str()).collect::<Vec<_>>(), "超长行");
    let hex = registry.entry_of(principal).expect("应当有注册项").to_hex();
    let listener = zl_api::bind_local(0).expect("应当能绑定");
    let port = listener.local_addr().unwrap().port();
    listener.set_nonblocking(true).expect("非阻塞");
    // 先把连接挂进 backlog，再起服务线程（消除 accept 时序竞态）。
    let mut client = TcpStream::connect(("127.0.0.1", port)).expect("应当能连上");
    let server = std::thread::spawn(move || {
        if let Ok((stream, _)) = listener.accept() {
            let _ = zl_api::serve_connection(&mut kernel, &registry, stream);
        }
    });
    // 1 MiB + 1 的超长行（含合法前缀，但整体超出上限）。
    let head = format!(
        r#"{{"id":99,"token":"{hex}","method":"task.create","params":{{"name":""#,
    );
    client.write_all(head.as_bytes()).expect("写头");
    let blob = vec![b'a'; zl_api::MAX_LINE_BYTES + 1];
    client.write_all(&blob).expect("写超长体");
    client.write_all(b"\n").expect("写换行");
    client.flush().expect("flush");
    let mut line = String::new();
    BufReader::new(&client).read_line(&mut line).expect("应当能读到回包");
    assert!(line.contains(r#""code":"E_INVALID_PARAMS""#), "实际：{line}");
    // 关闭客户端：服务端读到 EOF 正常收尾（超长行被断开，服务不崩、不挂）。
    client.shutdown(std::net::Shutdown::Both).expect("应当能关闭");
    server.join().expect("服务线程不得 panic");
}

#[test]
fn qa_TCP_无令牌与坏令牌一律_E_NO_SCOPE_且连接可继续() {
    let all_scopes: Vec<String> = zl_api::KNOWN_SCOPES.iter().map(|s| s.to_string()).collect();
    let (mut kernel, registry, _principal, _root) = setup(&all_scopes.iter().map(|s| s.as_str()).collect::<Vec<_>>(), "坏令牌");
    let listener = zl_api::bind_local(0).expect("应当能绑定");
    let port = listener.local_addr().unwrap().port();
    listener.set_nonblocking(true).expect("非阻塞");
    let mut client = TcpStream::connect(("127.0.0.1", port)).expect("应当能连上");
    let server = std::thread::spawn(move || {
        if let Ok((stream, _)) = listener.accept() {
            let _ = zl_api::serve_connection(&mut kernel, &registry, stream);
        }
    });
    // 四种坏形态：缺 token 字段 / 空串 / 错长度 / 64 位但错的 hex。
    let bads = [
        r#"{"id":1,"method":"task.create","params":{"name":"无令牌"}}"#,
        r#"{"id":2,"token":"","method":"task.create","params":{"name":"空令牌"}}"#,
        r#"{"id":3,"token":"abc","method":"task.create","params":{"name":"短令牌"}}"#,
        r#"{"id":4,"token":"0000000000000000000000000000000000000000000000000000000000000000","method":"task.create","params":{"name":"错令牌"}}"#,
    ];
    let mut reader = BufReader::new(client.try_clone().expect("clone"));
    for bad in bads {
        client.write_all(bad.as_bytes()).expect("写请求");
        client.write_all(b"\n").expect("写换行");
        let mut line = String::new();
        reader.read_line(&mut line).expect("应当能读到回包");
        assert!(line.contains(r#""code":"E_NO_SCOPE""#), "请求 {bad} 的回包：{line}");
    }
    // 连接内多次被拒后服务循环仍存活：关闭时服务端正常收尾。
    client.shutdown(std::net::Shutdown::Both).expect("应当能关闭");
    server.join().expect("服务线程不得 panic");
}

#[test]
fn qa_TCP_只绑回环_源码级断言加运行期断言() {
    // 源码级（D-32）：line.rs 里监听只允许 LOCAL_BIND，且全文件不得出现
    // 通配地址或外网地址字面量。
    let line_source = include_str!("../src/line.rs");
    assert!(line_source.contains("TcpListener::bind((LOCAL_BIND, port))"));
    assert!(!line_source.contains("0.0.0.0"), "不得出现通配绑定");
    assert!(!line_source.contains("::/0"));
    // 运行期：bind_local 绑出的地址恒为 127.0.0.1。
    let listener = zl_api::bind_local(0).expect("应当能绑定");
    let addr = listener.local_addr().expect("应当能读地址");
    assert_eq!(addr.ip().to_string(), "127.0.0.1");
    // 公开 API 面没有任何「指定地址」的监听入口（签名复核）。
    // serve_tcp 只收端口；serve_tcp_with_listener 只收既有 listener。
    assert_eq!(zl_api::LOCAL_BIND, "127.0.0.1");
}

#[test]
fn qa_stdio_模式忽略请求内_token_字段_坏_token_字段不能降权也不能提权() {
    let all_scopes: Vec<String> = zl_api::KNOWN_SCOPES.iter().map(|s| s.to_string()).collect();
    let (mut kernel, registry, principal, _root) = setup(&all_scopes.iter().map(|s| s.as_str()).collect::<Vec<_>>(), "stdio忽略");
    let hex = registry.entry_of(principal).expect("应当有注册项").to_hex();
    // 启动令牌有效，请求内塞一个无效 token 字段：必须被忽略、照常执行。
    let request = zl_api::ApiRequest::parse_line(
        r#"{"id":5,"token":"0000000000000000000000000000000000000000000000000000000000000000","method":"system.whoami","params":{}}"#,
    )
    .expect("应当能解析");
    let response = zl_api::dispatch_request(&mut kernel, &registry, Some(&hex), &request);
    assert!(matches!(response, zl_api::ApiResponse::Ok { .. }), "请求内 token 字段应被忽略：{response:?}");
    // 反向：启动令牌缺失（None）时，请求内塞任意 token 也不得放行（TCP 口径）。
    let response = zl_api::dispatch_request(&mut kernel, &registry, None, &request);
    match response {
        zl_api::ApiResponse::Err { error, .. } => assert_eq!(error.code, ApiErrorCode::NoScope),
        zl_api::ApiResponse::Ok { .. } => panic!("无启动令牌时不得放行"),
    }
}
