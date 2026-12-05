//! T05 验收：netctx.clone / export / import / events 与 kb.* 五方法的分发行为。
//!
//! 口径：
//! - `netctx.export`（D-35 / N-A3 / R9）：无审批记录 → `E_APPROVAL_REQUIRED`；
//!   人批准 → 导出落盘 `<数据根>/exports/netctx/<id>.json`；同一审批重复导出
//!   → 拒绝（批准只生效一次，重复导出须重新申请审批）；
//! - `netctx.clone`：分区键随克隆保留，隔离不削弱（N-A4）；
//! - `netctx.events`（N-A4）：JSON Lines 落盘到数据根 exports/netctx/；
//! - kb.*（K-A3/K-A4）：真实读写；同名 schema 版本冲突 → `E_CONFLICT`（D-36）；
//!   方法表里没有任何 migrate 方法（D-36 / R8）。

#![forbid(unsafe_code)]

use std::fs;

use zl_api::dispatch;
use zl_api::errors::{ApiError, ApiErrorCode};
use zl_api::tokens::TokenRegistry;
use zl_json::{parse, Value};
use zl_kernel::{Kernel, KernelConfig, TaskId};
use zl_principal::{ApprovalId, ApprovalOutcome, PrincipalId};

/// 公共前置：带所需作用域的令牌 + 数据根指到隔离目录。
fn setup(scopes: &[&str], tag: &str) -> (Kernel, TokenRegistry, PrincipalId) {
    let root = std::env::temp_dir().join(format!("zhulong-netctx-api-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let mut kernel = Kernel::with_config(KernelConfig { data_root: Some(root.clone()), ..KernelConfig::default() });
    let mut registry = TokenRegistry::new();
    let owned: Vec<String> = scopes.iter().map(|scope| scope.to_string()).collect();
    let (_, principal) = registry.create(&mut kernel, "netctx测试", &owned).expect("应当能创建令牌");
    (kernel, registry, principal)
}

fn object(pairs: &[(&str, Value)]) -> Value {
    let mut value = Value::object();
    for (key, item) in pairs {
        value.insert(*key, item.clone());
    }
    value
}

fn approval_id_of(error: &ApiError) -> ApprovalId {
    let text = error
        .extra
        .iter()
        .find(|(key, _)| key == "approval_id")
        .and_then(|(_, value)| value.as_str())
        .expect("错误体必须带 approval_id");
    ApprovalId(text.strip_prefix("A-").expect("编号形如 A-9").parse::<u64>().expect("编号应是数字"))
}

/// 建一个上下文，返回 context_id。
fn create_context(kernel: &mut Kernel, principal: PrincipalId, name: &str) -> u64 {
    let params = object(&[("name", Value::String(name.to_string()))]);
    let created = dispatch(kernel, principal, "netctx.create", params).expect("应当能创建上下文");
    created.get("context_id").and_then(Value::as_i64).expect("应有 context_id") as u64
}

#[test]
fn 导出必经人确认_批准后落盘_重复导出被拒() {
    let (mut kernel, _registry, principal) = setup(
        &["auth", "netctx:create", "netctx:export", "netctx:read", "task:create", "task:read"],
        "导出流",
    );
    let context_id = create_context(&mut kernel, principal, "要导出的");
    // 审批锚点任务。
    let task = dispatch(&mut kernel, principal, "task.create", object(&[("name", Value::String("导出任务".to_string()))]))
        .expect("应当能创建任务");
    let task_id = task.get("task_id").and_then(Value::as_str).unwrap_or_default().to_string();

    // ① 无审批记录 → E_APPROVAL_REQUIRED + approval_id（N-A3 / R9）。
    let params = object(&[
        ("context_id", Value::Int(context_id as i64)),
        ("task_id", Value::String(task_id.clone())),
    ]);
    let error = dispatch(&mut kernel, principal, "netctx.export", params.clone()).expect_err("应当等待审批");
    assert_eq!(error.code, ApiErrorCode::ApprovalRequired, "实际：{error:?}");
    let approval = approval_id_of(&error);
    assert_eq!(approval.0, 1, "第一个审批编号是 A-1");
    // 落盘目录还没有导出文件。
    let root = kernel.data_root().expect("数据根应可解析");
    assert!(!root.join("exports").join("netctx").join(format!("{context_id}.json")).exists());

    // ② 批准前重复调用 → 仍等待审批，返回同一编号（轮询口径）。
    let again = dispatch(&mut kernel, principal, "netctx.export", params.clone()).expect_err("仍应等待审批");
    assert_eq!(approval_id_of(&again).0, approval.0, "同一审批不重复登记");

    // ③ 人批准 → 再调一次导出，落盘成功。
    kernel.decide(PrincipalId::HUMAN, approval, ApprovalOutcome::Approved).expect("人应当能批准");
    let exported = dispatch(&mut kernel, principal, "netctx.export", params.clone()).expect("批准后应当能导出");
    assert_eq!(exported.get("exported").and_then(Value::as_bool), Some(true));
    let path = exported.get("path").and_then(Value::as_str).expect("应有落盘路径");
    let text = fs::read_to_string(path).expect("导出文件应当存在");
    let data = parse(&text).expect("导出文件应是合法 JSON");
    assert_eq!(data.get("name").and_then(Value::as_str), Some("要导出的"));
    assert_eq!(data.get("id").and_then(Value::as_i64), Some(context_id as i64));

    // ④ 同一审批再次导出 → 拒绝（批准只生效一次）。
    let error = dispatch(&mut kernel, principal, "netctx.export", params).expect_err("重复导出应当被拒");
    assert_eq!(error.code, ApiErrorCode::Kernel, "实际：{error:?}");
    assert!(error.message.contains("重新申请审批"), "实际文案：{}", error.message);
}

#[test]
fn 拒绝审批后导出不可执行() {
    let (mut kernel, _registry, principal) = setup(
        &["auth", "netctx:create", "netctx:export", "netctx:read", "task:create", "task:read"],
        "拒绝流",
    );
    let context_id = create_context(&mut kernel, principal, "被拒导出");
    let task = dispatch(&mut kernel, principal, "task.create", object(&[("name", Value::String("拒绝任务".to_string()))]))
        .expect("应当能创建任务");
    let task_id = task.get("task_id").and_then(Value::as_str).unwrap_or_default().to_string();
    let params = object(&[
        ("context_id", Value::Int(context_id as i64)),
        ("task_id", Value::String(task_id)),
    ]);
    let error = dispatch(&mut kernel, principal, "netctx.export", params.clone()).expect_err("应当等待审批");
    let approval = approval_id_of(&error);
    kernel.decide(PrincipalId::HUMAN, approval, ApprovalOutcome::Rejected).expect("人应当能拒绝");
    // 拒绝后不得导出：任务状态机把被拒任务迁到「已失败」，同一任务再申请
    // 审批会撞状态机（E_KERNEL）——要再次导出须新建任务重新申请审批（D-35）。
    let error = dispatch(&mut kernel, principal, "netctx.export", params).expect_err("拒绝后不得导出");
    assert_eq!(error.code, ApiErrorCode::Kernel, "实际：{error:?}");
    assert!(error.message.contains("已失败"), "实际文案：{}", error.message);
    // 数据根里没有导出文件。
    let root = kernel.data_root().expect("数据根应可解析");
    assert!(!root.join("exports").join("netctx").join(format!("{context_id}.json")).exists());
}

#[test]
fn 无_netctx_export_作用域的令牌一律_E_NO_SCOPE() {
    let (mut kernel, _registry, principal) = setup(&["auth", "netctx:create", "task:create"], "无作用域");
    let context_id = create_context(&mut kernel, principal, "无权导出");
    let task = dispatch(&mut kernel, principal, "task.create", object(&[("name", Value::String("t".to_string()))]))
        .expect("应当能创建任务");
    let params = object(&[
        ("context_id", Value::Int(context_id as i64)),
        ("task_id", Value::String(task.get("task_id").and_then(Value::as_str).unwrap_or_default().to_string())),
    ]);
    let error = dispatch(&mut kernel, principal, "netctx.export", params).expect_err("缺作用域");
    assert_eq!(error.code, ApiErrorCode::NoScope);
    assert!(error.message.contains("netctx:export"));
}

#[test]
fn 克隆经由API_分区键保留且克隆体独立() {
    let (mut kernel, _registry, principal) =
        setup(&["auth", "netctx:create", "netctx:read", "netctx:create"], "克隆流");
    let context_id = create_context(&mut kernel, principal, "带分区的");
    // 手工塞两个分区的 Cookie（直接经内核门面，模拟「有过浏览」的上下文）。
    {
        let shared = kernel.context(zl_kernel::NetworkContextId(context_id)).expect("应当取得到");
        let mut guard = shared.lock().expect("锁不该中毒");
        guard.restore_cookie(test_cookie("默认", "1"));
        guard.restore_cookies(vec![(test_cookie("分区", "2"), Some("example.com".to_string()))]);
    }
    // 经 API 克隆。
    let params = object(&[
        ("context_id", Value::Int(context_id as i64)),
        ("name", Value::String("克隆体".to_string())),
    ]);
    let cloned = dispatch(&mut kernel, principal, "netctx.clone", params).expect("应当能克隆");
    let new_id = cloned.get("context_id").and_then(Value::as_i64).expect("应有新 context_id") as u64;
    assert_eq!(new_id, context_id + 1, "克隆分配新 id");
    assert_eq!(cloned.get("name").and_then(Value::as_str), Some("克隆体"));

    // 克隆体三条 Cookie 带分区键，且与原上下文互不影响。
    let original = kernel.context(zl_kernel::NetworkContextId(context_id)).expect("原上下文");
    let clone = kernel.context(zl_kernel::NetworkContextId(new_id)).expect("克隆体");
    let original_guard = original.lock().expect("锁不该中毒");
    let mut clone_guard = clone.lock().expect("锁不该中毒");
    assert_eq!(clone_guard.snapshot_cookies().len(), 2, "Cookie 应当随克隆复制");
    assert!(clone_guard
        .snapshot_cookies_with_partitions()
        .iter()
        .any(|(cookie, partition)| cookie.name == "分区" && partition.as_deref() == Some("example.com")),
        "分区键不能丢（N-A4）");
    clone_guard.restore_cookie(test_cookie("克隆体专属", "9"));
    assert_eq!(clone_guard.snapshot_cookies().len(), 3);
    assert_eq!(original_guard.snapshot_cookies().len(), 2, "原上下文不得被克隆体污染");
}

fn test_cookie(name: &str, value: &str) -> zl_net::cookie::Cookie {
    zl_net::cookie::Cookie {
        name: name.to_string(),
        value: value.to_string(),
        domain: "example.com".to_string(),
        path: "/".to_string(),
        expires_ms: None,
        max_age: None,
        secure: false,
        http_only: false,
        same_site: zl_net::cookie::SameSite::Lax,
        host_only: true,
    }
}

#[test]
fn 事件日志经API导出为_json_lines() {
    let (mut kernel, _registry, principal) =
        setup(&["auth", "netctx:create", "netctx:read"], "事件流");
    let context_id = create_context(&mut kernel, principal, "带事件的");
    // 制造一条事件（clear 产生 Cleared）。
    {
        let shared = kernel.context(zl_kernel::NetworkContextId(context_id)).expect("应当取得到");
        let mut guard = shared.lock().expect("锁不该中毒");
        guard.clear();
    }
    let params = object(&[("context_id", Value::Int(context_id as i64))]);
    let result = dispatch(&mut kernel, principal, "netctx.events", params).expect("应当能导出事件");
    assert_eq!(result.get("count").and_then(Value::as_i64), Some(1), "一条 Cleared 事件");
    let path = result.get("path").and_then(Value::as_str).expect("应有落盘路径");
    assert!(path.contains("exports"), "缺省写到数据根 exports/netctx/：{path}");
    let text = fs::read_to_string(path).expect("事件文件应当存在");
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 1, "JSON Lines 每行一条事件：{text}");
    let value = parse(lines[0]).expect("每行应是合法 JSON");
    assert_eq!(value.get("kind").and_then(Value::as_str), Some("cleared"));
}

#[test]
fn 导入经由API_名字自动加_导入后缀() {
    let (mut kernel, _registry, principal) =
        setup(&["auth", "netctx:create", "netctx:read", "netctx:export"], "导入流");
    let context_id = create_context(&mut kernel, principal, "导出源");
    // 先手工导出数据（不经审批流，直接经内核门面拿数据面）。
    let data = kernel.export_context(zl_kernel::NetworkContextId(context_id)).expect("应当能导出");
    let data_text = zl_json::to_string(&data);

    let params = object(&[("data", Value::String(data_text))]);
    let imported = dispatch(&mut kernel, principal, "netctx.import", params).expect("应当能导入");
    let new_id = imported.get("context_id").and_then(Value::as_i64).expect("应有新 context_id") as u64;
    assert_eq!(imported.get("name").and_then(Value::as_str), Some("导出源-导入"), "缺省名字带导入后缀");
    assert_ne!(new_id, context_id, "导入分配新 id");

    // 导入体的 Cookie/策略与源一致（数据面迁移）。
    let imported_data = kernel.export_context(zl_kernel::NetworkContextId(new_id)).expect("应当能导出");
    assert_eq!(imported_data.get("cookies"), data.get("cookies"), "Cookie 数据面应当一致");
    assert_eq!(imported_data.get("policy"), data.get("policy"), "策略应当一致");

    // 显式指定名字覆盖缺省后缀。
    let params = object(&[
        ("data", Value::String(zl_json::to_string(&data))),
        ("name", Value::String("指定名".to_string())),
    ]);
    let imported2 = dispatch(&mut kernel, principal, "netctx.import", params).expect("应当能导入");
    assert_eq!(imported2.get("name").and_then(Value::as_str), Some("指定名"));

    // 坏数据 → E_INVALID_PARAMS。
    let params = object(&[("data", Value::String("不是json".to_string()))]);
    let error = dispatch(&mut kernel, principal, "netctx.import", params).expect_err("坏 JSON 应被拒");
    assert_eq!(error.code, ApiErrorCode::InvalidParams);
}

#[test]
fn kb五方法经API全链路可用且冲突映射为_E_CONFLICT() {
    let (mut kernel, _registry, principal) =
        setup(&["auth", "kb:read", "kb:write"], "知识库");
    // ① kb.insert 写入 v1。
    let mut fields = Value::object();
    fields.insert("标题", Value::String("航班 CZ3101".to_string()));
    let params = object(&[
        ("namespace", Value::String("api用例".to_string())),
        ("schema", Value::String("航班".to_string())),
        ("schema_version", Value::Int(1)),
        ("fields", fields),
    ]);
    let inserted = dispatch(&mut kernel, principal, "kb.insert", params.clone()).expect("应当能插入");
    // 空命名空间首号从 0 起（既有契约）。
    assert_eq!(inserted.get("record_id").and_then(Value::as_str), Some("R-0"));

    // ② 同名 schema 换版本 → E_CONFLICT，extra 附差异摘要与迁移指引（D-36）。
    // 注意 Value::insert 不去重：这里从零构造参数，避免出现重复键取到旧值。
    let mut fields_v2 = Value::object();
    fields_v2.insert("标题", Value::String("航班 CZ3102".to_string()));
    fields_v2.insert("来源", Value::String("人工补录".to_string()));
    let conflict_params = object(&[
        ("namespace", Value::String("api用例".to_string())),
        ("schema", Value::String("航班".to_string())),
        ("schema_version", Value::Int(2)),
        ("fields", fields_v2),
    ]);
    let error = dispatch(&mut kernel, principal, "kb.insert", conflict_params).expect_err("版本冲突应被拒");
    assert_eq!(error.code, ApiErrorCode::Conflict, "实际：{error:?}");
    assert!(error.message.contains("版本冲突"), "实际文案：{}", error.message);
    assert!(
        error.extra.iter().any(|(key, value)| key == "diff"
            && value.as_str().is_some_and(|text| text.contains("新增字段"))),
        "extra 应附差异摘要：{:?}",
        error.extra
    );

    // ③ kb.query 查回 v1 记录。
    let params = object(&[
        ("namespace", Value::String("api用例".to_string())),
        ("schema", Value::String("航班".to_string())),
    ]);
    let queried = dispatch(&mut kernel, principal, "kb.query", params).expect("应当能查询");
    let records = queried.as_array().expect("应是数组");
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].get("schema_version").and_then(Value::as_i64), Some(1));

    // ④ kb.update 改字段，不换版本。
    let mut patch = Value::object();
    patch.insert("标题", Value::String("航班 CZ3101 改".to_string()));
    let params = object(&[
        ("namespace", Value::String("api用例".to_string())),
        ("record_id", Value::String("R-0".to_string())),
        ("fields", patch),
    ]);
    let updated = dispatch(&mut kernel, principal, "kb.update", params).expect("应当能更新");
    assert_eq!(updated.get("updated").and_then(Value::as_bool), Some(true));

    // ⑤ kb.delete 追加墓碑；之后 query 查不到。
    let params = object(&[
        ("namespace", Value::String("api用例".to_string())),
        ("record_id", Value::Int(0)),
    ]);
    let deleted = dispatch(&mut kernel, principal, "kb.delete", params).expect("应当能删除");
    assert_eq!(deleted.get("deleted").and_then(Value::as_bool), Some(true));
    let params = object(&[("namespace", Value::String("api用例".to_string()))]);
    let queried = dispatch(&mut kernel, principal, "kb.query", params).expect("应当能查询");
    assert_eq!(queried.as_array().expect("应是数组").len(), 0, "删除后查不到");

    // ⑥ kb.export 落盘到 exports/kb/。
    let params = object(&[("namespace", Value::String("api用例".to_string()))]);
    let exported = dispatch(&mut kernel, principal, "kb.export", params).expect("应当能导出");
    let path = exported.get("path").and_then(Value::as_str).expect("应有路径");
    assert!(path.contains("exports"), "导出应写数据根 exports/kb/：{path}");
    // 删除过的记录不出现在导出里（墓碑不入导出）。
    let text = fs::read_to_string(path).expect("导出文件应当存在");
    assert!(text.is_empty(), "墓碑不入导出，实际：{text}");

    // ⑦ 缺 kb:write 作用域 → 更新被拒为 E_NO_SCOPE。
    let (mut kernel2, _registry2, reader) = setup(&["auth", "kb:read"], "只读令牌");
    let mut patch = Value::object();
    patch.insert("标题", Value::String("越权改".to_string()));
    let params = object(&[
        ("namespace", Value::String("api用例".to_string())),
        ("record_id", Value::Int(0)),
        ("fields", patch),
    ]);
    let error = dispatch(&mut kernel2, reader, "kb.update", params).expect_err("缺写作用域");
    assert_eq!(error.code, ApiErrorCode::NoScope);
}

#[test]
fn migrate_不在方法表_AI_程序不可触发迁移() {
    let (mut kernel, _registry, principal) = setup(&["auth", "kb:read", "kb:write"], "migrate");
    let error = dispatch(&mut kernel, principal, "kb.migrate", Value::object())
        .expect_err("方法表里没有 migrate（D-36 / R8）");
    assert_eq!(error.code, ApiErrorCode::UnknownMethod);
    // 触发一次 KB 版本冲突也只给冲突错误，绝不静默迁移。
    let mut fields = Value::object();
    fields.insert("标题", Value::String("甲".to_string()));
    let insert = object(&[
        ("namespace", Value::String("迁移拒绝".to_string())),
        ("schema", Value::String("s".to_string())),
        ("schema_version", Value::Int(1)),
        ("fields", fields),
    ]);
    dispatch(&mut kernel, principal, "kb.insert", insert).expect("v1 写入");
    let mut fields2 = Value::object();
    fields2.insert("标题", Value::String("乙".to_string()));
    let insert2 = object(&[
        ("namespace", Value::String("迁移拒绝".to_string())),
        ("schema", Value::String("s".to_string())),
        ("schema_version", Value::Int(2)),
        ("fields", fields2),
    ]);
    let error = dispatch(&mut kernel, principal, "kb.insert", insert2).expect_err("v2 应被拒");
    assert_eq!(error.code, ApiErrorCode::Conflict, "拒绝而不是自动迁移：{error:?}");
    assert!(error.message.contains("zhulong kb migrate"), "指引由人执行迁移：{}", error.message);
}

#[test]
fn task_审批锚点不存在时导出报_未找到() {
    let (mut kernel, _registry, principal) =
        setup(&["auth", "netctx:create", "netctx:export"], "坏锚点");
    let context_id = create_context(&mut kernel, principal, "无锚点");
    let params = object(&[
        ("context_id", Value::Int(context_id as i64)),
        ("task_id", Value::String("T-99".to_string())),
    ]);
    let error = dispatch(&mut kernel, principal, "netctx.export", params).expect_err("锚点任务不存在");
    assert_eq!(error.code, ApiErrorCode::NotFound, "实际：{error:?}");
}
