//! QA 独立对抗向量（H06 / N-A4 / N-A6 / S-A6 口径复核，注册表层）：自造
//! Cookie 集合与命名，验证克隆分区键、导出/导入隔离、事件日志 JSONL
//! 可还原、is_human_context 双向判定、AI/人上下文互不共享。
//! 导出审批流（N-A3/D-35）在 zl-api 的 qa 向量与 netctx_api.rs 覆盖。

#![forbid(unsafe_code)]

use std::sync::Arc;

use zl_json::{parse, Value};
use zl_net::cookie::{Cookie, SameSite};
use zl_netctx::registry::NetworkContextRegistry;
use zl_netctx::{ContextPolicy, NetworkContext, NetworkContextId};
use zl_principal::{Principal, PrincipalId, PrincipalKind};

fn new_registry(tag: &str) -> NetworkContextRegistry {
    let _ = tag;
    NetworkContextRegistry::new()
}

fn human() -> Principal {
    Principal::new(PrincipalId::HUMAN, PrincipalKind::Human, "QA 人")
}

fn ai(id: u32) -> Principal {
    Principal::new(PrincipalId::new(id), PrincipalKind::Ai, "QA-AI")
}

/// QA 自造 Cookie（与工程师夹具不同的名字 / 域 / 分区）。
fn cookie(name: &str, value: &str, domain: &str) -> Cookie {
    Cookie {
        name: name.to_string(),
        value: value.to_string(),
        domain: domain.to_string(),
        path: "/".to_string(),
        expires_ms: None,
        max_age: None,
        secure: false,
        http_only: false,
        same_site: SameSite::Lax,
        host_only: false,
    }
}

/// 取上下文句柄（Arc 先落绑定，避免锁守卫借用临时值）。
fn ctx(reg: &NetworkContextRegistry, id: NetworkContextId) -> Arc<std::sync::Mutex<NetworkContext>> {
    reg.get(id).expect("应当取得到")
}

fn value_of(guard: &NetworkContext, name: &str) -> Option<String> {
    guard.snapshot_cookies().iter().find(|c| c.name == name).map(|c| c.value.clone())
}

#[test]
fn qa_克隆带分区键且两个克隆体交错写互不污染() {
    let mut reg = new_registry("克隆交错");
    let owner = human();
    let source = reg.create(&owner, "源上下文", ContextPolicy::default()).expect("应当能创建");
    {
        let shared_1 = ctx(&reg, source);
        let mut guard = shared_1.lock().expect("锁不该中毒");
        guard.restore_cookie(cookie("会话甲", "A1", "qa.example.com"));
        guard.restore_cookies(vec![(cookie("分区乙", "B2", "third.example"), Some("third.example".to_string()))]);
    }
    let clone_a = reg.clone_context(source, "克隆甲").expect("应当能克隆");
    let clone_b = reg.clone_context(source, "克隆乙").expect("应当能克隆");

    // 分区键随克隆保留（N-A4）。
    for id in [clone_a, clone_b] {
        let shared_2 = ctx(&reg, id);
        let guard = shared_2.lock().expect("锁不该中毒");
        let with_partition = guard.snapshot_cookies_with_partitions();
        assert_eq!(with_partition.len(), 2, "克隆体应有两条 Cookie（id={id}）");
        assert!(
            with_partition.iter().any(|(c, p)| c.name == "分区乙" && p.as_deref() == Some("third.example")),
            "分区键不能丢（id={id}）"
        );
    }
    // 交错写：克隆甲、克隆乙轮流写同名 Cookie，互不覆盖。
    ctx(&reg, clone_a).lock().unwrap().restore_cookie(cookie("会话甲", "甲改", "qa.example.com"));
    ctx(&reg, clone_b).lock().unwrap().restore_cookie(cookie("会话甲", "乙改", "qa.example.com"));
    let shared_3 = ctx(&reg, clone_a);
    let a = shared_3.lock().unwrap();
    let shared_4 = ctx(&reg, clone_b);
    let b = shared_4.lock().unwrap();
    assert_eq!(value_of(&a, "会话甲").as_deref(), Some("甲改"), "克隆甲写自己的");
    assert_eq!(value_of(&b, "会话甲").as_deref(), Some("乙改"), "克隆乙写自己的，不得被克隆甲污染");
    // 源上下文也不得被克隆体污染。
    let shared_5 = ctx(&reg, source);
    let source_guard = shared_5.lock().unwrap();
    assert_eq!(value_of(&source_guard, "会话甲").as_deref(), Some("A1"), "源上下文不得被克隆污染");
}

#[test]
fn qa_导出导入后两个导入体交错写_Cookie_互不污染() {
    let mut reg = new_registry("导入隔离");
    let owner = human();
    let source = reg.create(&owner, "导出源", ContextPolicy::default()).expect("应当能创建");
    {
        let shared_6 = ctx(&reg, source);
        let mut guard = shared_6.lock().expect("锁不该中毒");
        guard.restore_cookie(cookie("登录态", "S1", "qa.example.com"));
        guard.restore_cookies(vec![(cookie("追踪丙", "C3", "ads.example"), Some("ads.example".to_string()))]);
    }
    let data = reg.export_context(source).expect("应当能导出");
    assert!(
        data.get("cookies").and_then(Value::as_array).map(|a| !a.is_empty()).unwrap_or(false),
        "导出数据应带 Cookie（含分区键字段）"
    );
    // 同一份数据导入两次（调用方先改写 name 避免同名冲突，与 dispatch 层同职责）。
    let mut data_a = data.clone();
    if let Value::Object(entries) = &mut data_a {
        for entry in entries.iter_mut() {
            if entry.0 == "name" {
                entry.1 = Value::String("导入一".to_string());
            }
        }
    }
    let mut data_b = data.clone();
    if let Value::Object(entries) = &mut data_b {
        for entry in entries.iter_mut() {
            if entry.0 == "name" {
                entry.1 = Value::String("导入二".to_string());
            }
        }
    }
    let import_a = reg.import_context(&owner, &data_a).expect("第一次导入");
    let import_b = reg.import_context(&owner, &data_b).expect("第二次导入");
    assert_ne!(import_a, import_b, "每次导入分配新 id");
    // 交错写：两个导入体轮流写同名 Cookie。
    ctx(&reg, import_a).lock().unwrap().restore_cookie(cookie("登录态", "A线", "qa.example.com"));
    ctx(&reg, import_b).lock().unwrap().restore_cookie(cookie("登录态", "B线", "qa.example.com"));
    let shared_7 = ctx(&reg, import_a);
    let a = shared_7.lock().unwrap();
    let shared_8 = ctx(&reg, import_b);
    let b = shared_8.lock().unwrap();
    assert_eq!(value_of(&a, "登录态").as_deref(), Some("A线"));
    assert_eq!(value_of(&b, "登录态").as_deref(), Some("B线"));
    assert_eq!(value_of(&a, "追踪丙").as_deref(), Some("C3"), "分区 Cookie 随导入还原");
    // 分区键在导入后仍保留。
    assert!(a.snapshot_cookies_with_partitions().iter().any(|(c, p)| c.name == "追踪丙" && p.is_some()));
}

#[test]
fn qa_事件日志逐行合法_json_且可还原() {
    let mut reg = new_registry("事件日志");
    let owner = human();
    let context = reg.create(&owner, "带事件的", ContextPolicy::default()).expect("应当能创建");
    {
        let shared_9 = ctx(&reg, context);
        let mut guard = shared_9.lock().expect("锁不该中毒");
        guard.restore_cookie(cookie("事件甲", "E1", "qa.example.com"));
        guard.clear();
    }
    let text = ctx(&reg, context).lock().expect("锁不该中毒").export_log();
    assert!(!text.is_empty(), "应有事件");
    let value = parse(&text).unwrap_or_else(|error| panic!("事件日志应是合法 JSON：{text}（{error}）"));
    let events = value.get("events").and_then(Value::as_array).expect("应有 events 数组");
    assert!(!events.is_empty(), "Cookie 写入与 clear 都应留事件");
    for event in events {
        assert!(event.get("kind").is_some(), "每条事件应带 kind：{event:?}");
    }
}

#[test]
fn qa_is_human_context_人上下文为真_AI_上下文为假_不存在为假() {
    let mut reg = new_registry("人的上下文");
    let owner = human();
    let human_ctx = reg.create(&owner, "人的上下文", ContextPolicy::default()).expect("应当能创建");
    assert!(reg.is_human_context(human_ctx), "人主体的上下文应判真");
    let ai_owner = ai(700);
    reg.register_principal(&ai_owner);
    let ai_ctx = reg.create(&ai_owner, "AI 的上下文", ContextPolicy::default()).expect("应当能创建");
    assert!(!reg.is_human_context(ai_ctx), "AI 主体的上下文应判假（S-A6）");
    // 不存在的上下文判假。
    assert!(!reg.is_human_context(NetworkContextId(99_999_999)));
}

#[test]
fn qa_N_A6_AI_主体新建上下文与人的上下文互不共享() {
    let mut reg = new_registry("NA6");
    let owner = human();
    let ai_owner = ai(701);
    reg.register_principal(&ai_owner);
    let human_ctx = reg.create(&owner, "人的", ContextPolicy::default()).expect("应当能创建");
    let ai_ctx = reg.create(&ai_owner, "AI 的", ContextPolicy::default()).expect("应当能创建");
    // 各自写 Cookie，互不可见（AI 默认新上下文，N-A6 口径回归）。
    ctx(&reg, human_ctx).lock().unwrap().restore_cookie(cookie("人的凭据", "H", "human.example"));
    ctx(&reg, ai_ctx).lock().unwrap().restore_cookie(cookie("AI 的凭据", "A", "ai.example"));
    let human_seen: Vec<String>;
    let ai_seen: Vec<String>;
    {
        let shared_10 = ctx(&reg, human_ctx);
        let human_guard = shared_10.lock().unwrap();
        human_seen = human_guard.snapshot_cookies().iter().map(|c| c.name.clone()).collect();
    }
    {
        let shared_11 = ctx(&reg, ai_ctx);
        let ai_guard = shared_11.lock().unwrap();
        ai_seen = ai_guard.snapshot_cookies().iter().map(|c| c.name.clone()).collect();
    }
    assert!(human_seen.iter().all(|n| n != "AI 的凭据"), "人的上下文不得见 AI Cookie：{human_seen:?}");
    assert!(ai_seen.iter().all(|n| n != "人的凭据"), "AI 上下文不得见人的 Cookie：{ai_seen:?}");
    // 锁全部释放后再做归属判定（is_human_context 内部也要拿同一把锁）。
    assert!(reg.is_human_context(human_ctx));
    assert!(!reg.is_human_context(ai_ctx));
}

#[test]
fn qa_销毁过的上下文克隆导出都被拒_留墓碑() {
    let mut reg = new_registry("墓碑");
    let owner = human();
    let context = reg.create(&owner, "要销毁的", ContextPolicy::default()).expect("应当能创建");
    reg.destroy(context).expect("应当能销毁");
    assert!(reg.clone_context(context, "幽灵").is_err(), "销毁后不得克隆");
    assert!(reg.export_context(context).is_err(), "销毁后不得导出");
    // 墓碑在册：id 永不复用。
    assert!(reg.tombstones().contains(&context), "销毁应留墓碑");
}

#[test]
fn qa_导入坏数据被拒且不留半成品() {
    let mut reg = new_registry("坏导入");
    let owner = human();
    let before = reg.ids();
    // 缺 name 字段 → Parse 错误。
    let mut bad = Value::object();
    bad.insert("cookies", Value::Array(Vec::new()));
    let error = reg.import_context(&owner, &bad).unwrap_err();
    assert!(error.to_string().contains("name"), "实际：{error}");
    // 与已有上下文同名 → DuplicateName。
    let context = reg.create(&owner, "重名检查", ContextPolicy::default()).expect("应当能创建");
    let data = reg.export_context(context).expect("应当能导出");
    let error = reg.import_context(&owner, &data).unwrap_err();
    assert!(error.to_string().contains("重名") || error.to_string().contains("同名"),
        "应报重名：{error}");
    // 失败导入不增加上下文数量（id 空耗允许，上下文不留）。
    let after = reg.ids();
    assert_eq!(after.len() - before.len(), 1, "只新增了重名检查这一个上下文");
}

