//! QA 独立对抗向量（H07-a / K-A3 / K-A4 / D-36）：自造三类版本差异
//! （新增 / 移除 / 类型变化）、insert/update/query 三路径冲突语义、
//! migrate P0「暂不支持」、跨主体命名空间真拒绝、导出墓碑语义。

#![forbid(unsafe_code)]

use std::fs;
use std::path::PathBuf;

use zl_json::{to_string, Value};
use zl_kb::{FieldKind, FieldSpec, KnowledgeBase, Query, Schema};
use zl_principal::PrincipalId;
use zl_semantic::{NodeLocator, Source};
use zl_task::{DocId, TaskId};

const OWNER_A: u32 = 9101;
const OWNER_B: u32 = 9102;

fn dir(tag: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("zhulong-qa-m8-kb-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).expect("应当能建临时目录");
    root
}

fn source() -> Source {
    Source {
        task_id: TaskId(4242),
        snapshot_id: Some("qa-snap-1".to_string()),
        url: "https://qa.example.test/kb".to_string(),
        node: NodeLocator { doc: DocId(2), node: 5, revision: 1, path: Vec::new() },
        extractor: "qa-rule".to_string(),
        extractor_version: "0.9.9".to_string(),
    }
}

fn input(schema: &str, version: u16, fields: &[(&str, Value)]) -> zl_kb::RecordInput {
    let mut object = Value::object();
    for (key, value) in fields {
        object.insert((*key).to_string(), value.clone());
    }
    zl_kb::RecordInput {
        schema: schema.to_string(),
        schema_version: version,
        fields: object,
        source: source(),
        time_ms: None,
        confidence: None,
    }
}

/// 两列 schema：标题（字符串）+ 页码（整数）。
fn schema_two() -> Schema {
    Schema {
        name: "qa手册".to_string(),
        version: 1,
        fields: vec![
            FieldSpec { name: "标题".to_string(), kind: FieldKind::Str, required: true },
            FieldSpec { name: "页码".to_string(), kind: FieldKind::Int, required: false },
        ],
    }
}

// ── 三类版本差异的冲突拒绝（insert 路径）──────────────────────────────────

#[test]
fn qa_新增字段差异被拒且摘要可读() {
    let root = dir("新增");
    let mut kb = KnowledgeBase::open(&root, PrincipalId::new(OWNER_A), "差异").expect("应当能打开");
    let inserted = kb
        .insert(&schema_two(), input("qa手册", 1, &[("标题", Value::String("甲".to_string()))]))
        .expect("v1 应当能写入");
    let error = kb
        .insert(
            &schema_two(),
            input(
                "qa手册",
                2,
                &[("标题", Value::String("乙".to_string())), ("新增列", Value::String("新".to_string()))],
            ),
        )
        .unwrap_err();
    let text = error.to_string();
    assert!(text.contains("版本冲突"), "实际：{text}");
    assert!(text.contains("新增字段"), "摘要应指出新增：{text}");
    assert!(text.contains("新增列"), "摘要应带字段名：{text}");
    assert!(text.contains("migrate") || text.contains("迁移"), "应有迁移指引：{text}");
    // 拒绝后库内版本不变、记录数不变。
    assert_eq!(kb.latest_schema_version("qa手册"), Some(1));
    assert_eq!(kb.len(), 1);
    let _ = inserted;
}

#[test]
fn qa_移除字段差异被拒且摘要可读() {
    let root = dir("移除");
    let mut kb = KnowledgeBase::open(&root, PrincipalId::new(OWNER_A), "差异").expect("应当能打开");
    kb.insert(
        &schema_two(),
        input("qa手册", 1, &[("标题", Value::String("甲".to_string())), ("页码", Value::Int(7))]),
    )
    .expect("v1 应当能写入");
    let error = kb
        .insert(&schema_two(), input("qa手册", 2, &[("标题", Value::String("乙".to_string()))]))
        .unwrap_err();
    let text = error.to_string();
    assert!(text.contains("版本冲突"), "实际：{text}");
    assert!(text.contains("移除字段"), "摘要应指出移除：{text}");
    assert!(text.contains("页码"), "摘要应带字段名：{text}");
}

#[test]
fn qa_类型变化差异被拒且摘要可读() {
    let root = dir("类型");
    let mut kb = KnowledgeBase::open(&root, PrincipalId::new(OWNER_A), "差异").expect("应当能打开");
    kb.insert(
        &schema_two(),
        input("qa手册", 1, &[("标题", Value::String("甲".to_string())), ("页码", Value::Int(7))]),
    )
    .expect("v1 应当能写入");
    let error = kb
        .insert(
            &schema_two(),
            input("qa手册", 2, &[("标题", Value::Int(9)), ("页码", Value::Int(8))]),
        )
        .unwrap_err();
    let text = error.to_string();
    assert!(text.contains("类型变化"), "实际：{text}");
    assert!(text.contains("标题"), "摘要应带字段名：{text}");
    assert!(text.contains("字符串") && text.contains("整数"), "应指出前后类型：{text}");
}

#[test]
fn qa_冲突拒绝不落盘_重开库版本仍是_v1() {
    let root = dir("不落盘");
    let mut kb = KnowledgeBase::open(&root, PrincipalId::new(OWNER_A), "差异").expect("应当能打开");
    kb.insert(&schema_two(), input("qa手册", 1, &[("标题", Value::String("甲".to_string()))]))
        .expect("v1 应当能写入");
    assert!(kb
        .insert(&schema_two(), input("qa手册", 3, &[("标题", Value::String("乙".to_string()))]))
        .is_err());
    // 重开库：拒绝写入不会留下任何 v3 痕迹。
    let reopened = KnowledgeBase::open(&root, PrincipalId::new(OWNER_A), "差异").expect("应当能重开");
    assert_eq!(reopened.latest_schema_version("qa手册"), Some(1));
    assert_eq!(reopened.len(), 1);
}

// ── 三路径语义：query 不拒绝；update 拒绝停在旧版本的记录 ─────────────────

/// 手工拼一条指定版本的记录行（模拟历史上真实存在过的 v2 数据）。
fn record_line(id: u64, version: u16, title: &str) -> String {
    let mut node = Value::object();
    node.insert("doc", Value::Int(2));
    node.insert("node", Value::Int(5));
    node.insert("revision", Value::Int(1));
    node.insert("path", Value::Array(Vec::new()));
    let mut source_value = Value::object();
    source_value.insert("task_id", Value::Int(4242));
    source_value.insert("snapshot_id", Value::String("qa-snap-1".to_string()));
    source_value.insert("url", Value::String("https://qa.example.test/kb".to_string()));
    source_value.insert("node", node);
    source_value.insert("extractor", Value::String("qa-rule".to_string()));
    source_value.insert("extractor_version", Value::String("0.9.9".to_string()));
    let mut fields = Value::object();
    fields.insert("标题", Value::String(title.to_string()));
    fields.insert("页码", Value::Int(11));
    let mut record = Value::object();
    record.insert("id", Value::Int(id as i64));
    record.insert("schema", Value::String("qa手册".to_string()));
    record.insert("schema_version", Value::Int(version as i64));
    record.insert("state", Value::String("active".to_string()));
    record.insert("fields", fields);
    record.insert("source", source_value);
    record.insert("time_ms", Value::Null);
    record.insert("confidence", Value::Null);
    to_string(&record)
}

#[test]
fn qa_query_路径返回旧版本记录不拒绝() {
    let root = dir("query路径");
    let mut kb = KnowledgeBase::open(&root, PrincipalId::new(OWNER_A), "分叉").expect("应当能打开");
    kb.insert(&schema_two(), input("qa手册", 1, &[("标题", Value::String("v1记录".to_string()))]))
        .expect("v1 应当能写入");
    // 手工追加一条 v2 记录（模拟库内版本已推进的历史状态）。
    let path = kb.path().expect("应当有路径");
    let mut text = fs::read_to_string(&path).expect("应当能读 JSONL");
    text.push_str(&record_line(99, 2, "v2记录"));
    text.push('\n');
    fs::write(&path, text).expect("应当能写回");

    let reopened = KnowledgeBase::open(&root, PrincipalId::new(OWNER_A), "分叉").expect("应当能重开");
    assert_eq!(reopened.latest_schema_version("qa手册"), Some(2), "库内最新版本应推进到 v2");
    // query 路径不拒绝：新旧版本的记录都能查回。
    let records = reopened.query(&Query::default());
    let versions: Vec<u16> = records.iter().map(|r| r.schema_version).collect();
    assert!(versions.contains(&1), "旧版本记录应能查回：{versions:?}");
    assert!(versions.contains(&2), "新版本记录应能查回：{versions:?}");
    // 再插入 v1：与库内 v2 冲突，同样被拒。
    let mut reopened = reopened;
    let error = reopened
        .insert(&schema_two(), input("qa手册", 1, &[("标题", Value::String("再来".to_string()))]))
        .unwrap_err();
    assert!(error.to_string().contains("版本冲突"), "实际：{error}");
}

#[test]
fn qa_update_路径拒绝停留在旧版本的记录() {
    let root = dir("update路径");
    let mut kb = KnowledgeBase::open(&root, PrincipalId::new(OWNER_A), "分叉2").expect("应当能打开");
    kb.insert(&schema_two(), input("qa手册", 1, &[("标题", Value::String("旧记录".to_string()))]))
        .expect("v1 应当能写入");
    let path = kb.path().expect("应当有路径");
    let mut text = fs::read_to_string(&path).expect("应当能读 JSONL");
    text.push_str(&record_line(50, 2, "v2记录"));
    text.push('\n');
    fs::write(&path, text).expect("应当能写回");

    let mut reopened = KnowledgeBase::open(&root, PrincipalId::new(OWNER_A), "分叉2").expect("应当能重开");
    // 记录 0 停留在 v1，而库内已推进到 v2：update 必须拒绝（继续写旧版等于固化分叉）。
    let mut patch = Value::object();
    patch.insert("标题", Value::String("越版本更新".to_string()));
    let error = reopened.update(zl_kb::RecordId(0), patch).unwrap_err();
    let text = error.to_string();
    assert!(text.contains("版本冲突") || text.contains("v1") || text.contains("v2"), "实际：{text}");
    // 新版本记录（id 50）的更新不拒绝。
    let mut patch2 = Value::object();
    patch2.insert("标题", Value::String("v2更新".to_string()));
    reopened.update(zl_kb::RecordId(50), patch2).expect("v2 记录的更新应当放行");
}

// ── migrate：P0 口径（D-36）───────────────────────────────────────────────

fn noop_migration(_records: &[zl_kb::Record]) -> Result<Vec<zl_kb::RecordInput>, zl_kb::KbError> {
    Ok(Vec::new())
}

#[test]
fn qa_migrate_未注册路径报没有注册() {
    let root = dir("migrate未注册");
    let mut kb = KnowledgeBase::open(&root, PrincipalId::new(OWNER_A), "迁移").expect("应当能打开");
    let error = kb.migrate("qa手册", 1, 2).unwrap_err();
    let text = error.to_string();
    assert!(text.contains("没有注册"), "实际：{text}");
    assert!(text.contains("迁移钩子") || text.contains("注册"), "应给指引：{text}");
}

#[test]
fn qa_migrate_已注册路径_P0_明确报暂不支持() {
    let root = dir("migrate不支持");
    let mut kb = KnowledgeBase::open(&root, PrincipalId::new(OWNER_A), "迁移").expect("应当能打开");
    kb.register_migration(zl_kb::Migration {
        schema: "qa手册".to_string(),
        from: 1,
        to: 2,
        run: noop_migration,
    })
    .expect("注册应当成功");
    let error = kb.migrate("qa手册", 1, 2).unwrap_err();
    let text = error.to_string();
    assert!(text.contains("后续版本提供"), "实际：{text}");
    assert!(text.contains("H07-b") || text.contains("迁移"), "应说明口径：{text}");
    // 绝不静默迁移：库内没有任何变化。
    assert_eq!(kb.len(), 0);
}

#[test]
fn qa_重复注册迁移钩子冲突() {
    let root = dir("migrate重复");
    let mut kb = KnowledgeBase::open(&root, PrincipalId::new(OWNER_A), "迁移").expect("应当能打开");
    let migration = zl_kb::Migration { schema: "qa手册".to_string(), from: 1, to: 2, run: noop_migration };
    kb.register_migration(migration.clone()).expect("首次注册应当成功");
    let error = kb.register_migration(migration).unwrap_err();
    assert!(error.to_string().contains("已注册过"), "实际：{error}");
}

// ── 跨主体命名空间隔离（K-A4 真拒绝，不是自洽）─────────────────────────────

#[test]
fn qa_跨主体命名空间读写都真拒绝() {
    let root = dir("跨主体");
    let mut kb_a = KnowledgeBase::open(&root, PrincipalId::new(OWNER_A), "共享探测").expect("主体 A 应当能打开");
    kb_a.insert(&schema_two(), input("qa手册", 1, &[("标题", Value::String("A 的数据".to_string()))]))
        .expect("A 应当能写入");
    // 主体 B 打开同名命名空间：得到的是 B 自己目录下的独立空库，
    // A 的数据一条也看不到（隔离落在 (主体, 名字) 二元组 + 目录布局上）。
    let kb_b = KnowledgeBase::open(&root, PrincipalId::new(OWNER_B), "共享探测").expect("B 应当能打开自己的同名空间");
    assert_eq!(kb_b.len(), 0, "B 不得看到 A 的任何记录");
    assert_eq!(kb_b.query(&Query::default()).len(), 0);
    // 越权判定函数本身对「非本人命名空间」真拒绝（K-A4 的判定入口）。
    let foreign = zl_kb::Namespace { owner: PrincipalId::new(OWNER_A), name: "共享探测".to_string() };
    let error = zl_kb::authorize(PrincipalId::new(OWNER_B), &foreign, zl_kb::KbCap::Read)
        .unwrap_err();
    assert!(error.to_string().contains("无权"), "实际：{error}");
    let error = zl_kb::authorize(PrincipalId::new(OWNER_B), &foreign, zl_kb::KbCap::Write)
        .unwrap_err();
    assert!(error.to_string().contains("无权"), "实际：{error}");
    // 落盘布局按主体号分层：B 的目录里没有 A 的数据。
    let path_a = kb_a.path().expect("应当有路径");
    assert!(
        path_a.to_string_lossy().contains(&format!("kb\\{OWNER_A}"))
            || path_a.to_string_lossy().contains(&format!("kb/{OWNER_A}")),
        "A 的数据应在其主体目录下：{}",
        path_a.display()
    );
}

// ── 导出 JSONL 墓碑语义（与 M7 一致：导出只含有效记录，墓碑留在库文件里）───

#[test]
fn qa_导出不含墓碑_库文件保留墓碑行() {
    let root = dir("墓碑语义");
    let mut kb = KnowledgeBase::open(&root, PrincipalId::new(OWNER_A), "墓碑").expect("应当能打开");
    kb.insert(&schema_two(), input("qa手册", 1, &[("标题", Value::String("保留".to_string()))]))
        .expect("写入 1");
    kb.insert(&schema_two(), input("qa手册", 1, &[("标题", Value::String("删除".to_string()))]))
        .expect("写入 2");
    kb.delete(zl_kb::RecordId(1)).expect("应当能删除");
    // 导出：只有有效记录。
    let mut buffer: Vec<u8> = Vec::new();
    let count = kb.export(&mut buffer).expect("应当能导出");
    assert_eq!(count, 1, "导出应只有 1 条有效记录");
    let exported = String::from_utf8(buffer).expect("应当是 UTF-8");
    assert!(exported.contains("保留"));
    assert!(!exported.contains("删除"), "墓碑不入导出：{exported}");
    // 库文件：3 行（2 条插入 + 1 条墓碑），墓碑语义留在 JSONL 里。
    let on_disk = fs::read_to_string(kb.path().expect("应当有路径")).expect("应当能读库文件");
    assert_eq!(on_disk.lines().count(), 3, "库文件应有 2 条插入 + 1 条墓碑：{on_disk}");
    assert!(on_disk.contains("deleted"), "墓碑行应带 deleted 状态");
    // 重开后查询只剩有效记录。
    let reopened = KnowledgeBase::open(&root, PrincipalId::new(OWNER_A), "墓碑").expect("应当能重开");
    assert_eq!(reopened.len(), 1);
    assert_eq!(reopened.query(&Query::default())[0].fields.get("标题").and_then(Value::as_str), Some("保留"));
}
