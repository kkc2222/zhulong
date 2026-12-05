//! H07-a / D-36 / K-A3：同名 schema 版本冲突拒绝与迁移钩子 P0 形态。
//!
//! 三条路径的口径：
//! - `insert`：同名不同版 → `SchemaConflict` 拒绝写入，错误含两版差异摘要与迁移指引；
//! - `update`：停留在旧版本的记录禁止续写（继续写旧版等于固化版本分叉）；
//! - `query`：旧版本记录**不拒绝**，照常返回（查询不改数据，迁移由人触发）。

#![forbid(unsafe_code)]

use std::fs;

use zl_json::Value;
use zl_kb::{
    FieldKind, FieldSpec, KnowledgeBase, Migration, Query, Record, RecordId, RecordInput,
    RecordState, Schema,
};
use zl_principal::PrincipalId;
use zl_semantic::{NodeLocator, Source};
use zl_task::{DocId, TaskId};

fn source(index: u64) -> Source {
    Source {
        task_id: TaskId(index),
        snapshot_id: None,
        url: "https://example.test/conflict".to_string(),
        node: NodeLocator { doc: DocId(1), node: index as u32, revision: 1, path: Vec::new() },
        extractor: "rule".to_string(),
        extractor_version: "1.0.0".to_string(),
    }
}

fn input(schema: &str, version: u16, title: &str) -> RecordInput {
    let mut fields = Value::object();
    fields.insert("标题", Value::String(title.to_string()));
    if version >= 2 {
        fields.insert("来源", Value::String("人工补录".to_string()));
    }
    RecordInput {
        schema: schema.to_string(),
        schema_version: version,
        fields,
        source: source(1),
        time_ms: None,
        confidence: None,
    }
}

fn schema(version: u16) -> Schema {
    let mut fields = vec![FieldSpec { name: "标题".to_string(), kind: FieldKind::Str, required: true }];
    if version >= 2 {
        fields.push(FieldSpec {
            name: "来源".to_string(),
            kind: FieldKind::Str,
            required: false,
        });
    }
    Schema { name: "航班".to_string(), version, fields }
}

/// 隔离数据根：每个测试独立目录，避免并发串扰。
fn fresh_root(tag: &str) -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!("zhulong-kb-conflict-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    root
}

/// 直接写一条 JSONL 记录行（绕过 insert，以构造「库内已有混合版本」的场景）。
fn raw_line(id: u64, schema: &str, version: u16, title: &str) -> String {
    let mut fields = Value::object();
    fields.insert("标题", Value::String(title.to_string()));
    if version >= 2 {
        fields.insert("来源", Value::String("人工补录".to_string()));
    }
    let record = Record {
        id: RecordId(id),
        schema: schema.to_string(),
        schema_version: version,
        fields,
        source: source(id),
        time_ms: None,
        confidence: None,
        state: RecordState::Active,
    };
    zl_json::to_string(&record.to_json())
}

#[test]
fn 同名不同版插入被拒绝且文案带差异摘要与迁移指引() {
    let root = fresh_root("插入");
    let mut kb = KnowledgeBase::open(&root, PrincipalId::HUMAN, "冲突测试").expect("新建");
    kb.insert(&schema(1), input("航班", 1, "CZ3101")).expect("v1 首次插入应当成功");

    let error = kb.insert(&schema(2), input("航班", 2, "CZ3102")).unwrap_err();
    let text = error.to_string();
    assert!(text.contains("版本冲突"), "应当点明冲突：{text}");
    assert!(text.contains("v1") && text.contains("v2"), "应当带两个版本号：{text}");
    assert!(text.contains("新增字段「来源」"), "应当带字段差异摘要：{text}");
    assert!(
        text.contains("zhulong kb migrate") && text.contains("禁止静默自动迁移"),
        "应当带迁移指引：{text}"
    );
    assert!(!text.contains("KbError"), "不应当把枚举名给用户：{text}");

    // 拒绝后库内无残留：v2 记录没有写进文件，编号也没有被消耗。
    assert_eq!(kb.len(), 1, "被拒绝的写入不得改变库内容量");
    let again = kb.insert(&schema(2), input("航班", 2, "CZ3103"));
    assert!(again.is_err(), "拒绝之后同版本仍应被拒绝");
    let same_version = kb.insert(&schema(1), input("航班", 1, "CZ3104"));
    assert!(same_version.is_ok(), "同版本继续写入不受影响");

    // 差异摘要的反方向：incoming 比 stored 少字段时应当报「移除字段」。
    let error = kb.insert(&schema(2), input("航班", 2, "CZ3102")).unwrap_err();
    assert!(error.to_string().contains("新增字段"), "v1→v2 差异应报新增：{error}");
}

#[test]
fn 重开后版本表从记录重建仍拒绝旧版本() {
    let root = fresh_root("重开");
    {
        let mut kb = KnowledgeBase::open(&root, PrincipalId::HUMAN, "重开测试").expect("新建");
        kb.insert(&schema(1), input("航班", 1, "CZ3101")).expect("v1 插入");
    }
    let mut reopened = KnowledgeBase::open(&root, PrincipalId::HUMAN, "重开测试").expect("重开");
    let error = reopened.insert(&schema(2), input("航班", 2, "CZ3102")).unwrap_err();
    assert!(error.to_string().contains("版本冲突"), "重开后版本表应已重建：{error}");
    assert_eq!(
        reopened.latest_schema_version("航班"),
        Some(1),
        "版本表应反映库内最新版本"
    );
    assert_eq!(reopened.latest_schema_version("没有的"), None, "未知 schema 无版本");
}

#[test]
fn 旧版本记录禁止更新而新版本可更新() {
    let root = fresh_root("更新");
    // 手工构造混合版本的存量数据：R-1 停在 v1，R-2 已是 v2。
    let namespace = zl_kb::Namespace { owner: PrincipalId::HUMAN, name: "更新测试".to_string() };
    let path = zl_kb::jsonl_path(&root, &namespace).expect("路径合法");
    fs::create_dir_all(path.parent().expect("有父目录")).expect("建目录");
    fs::write(
        &path,
        format!("{}\n{}\n", raw_line(1, "航班", 1, "CZ3101"), raw_line(2, "航班", 2, "CZ3102")),
    )
    .expect("写存量数据");

    let mut kb = KnowledgeBase::open(&root, PrincipalId::HUMAN, "更新测试").expect("打开");
    let mut patch = Value::object();
    patch.insert("标题", Value::String("CZ3101 改".to_string()));
    let error = kb.update(RecordId(1), patch.clone()).unwrap_err();
    let text = error.to_string();
    assert!(text.contains("版本冲突"), "旧版本记录续写应被拒绝：{text}");
    assert!(
        text.contains("zhulong kb migrate"),
        "拒绝文案应带迁移指引：{text}"
    );

    // 拒绝后记录未被改动。
    let untouched = kb.get(RecordId(1)).expect("记录仍在");
    assert_eq!(untouched.schema_version, 1, "拒绝后记录保持原版本");
    assert!(kb.get(RecordId(1)).expect("仍在").fields.get("标题").expect("有标题").as_str()
        == Some("CZ3101"));

    // 新版本记录可以正常更新，且补丁不换版本。
    let mut patch2 = Value::object();
    patch2.insert("标题", Value::String("CZ3102 改".to_string()));
    kb.update(RecordId(2), patch2).expect("v2 记录更新应当成功");
    let updated = kb.get(RecordId(2)).expect("记录仍在");
    assert_eq!(updated.schema_version, 2, "更新不换版本");
    assert_eq!(updated.fields.get("标题").and_then(|value| value.as_str()), Some("CZ3102 改"));
}

#[test]
fn 查询路径不拒绝旧版本记录() {
    let root = fresh_root("查询");
    let namespace = zl_kb::Namespace { owner: PrincipalId::HUMAN, name: "查询测试".to_string() };
    let path = zl_kb::jsonl_path(&root, &namespace).expect("路径合法");
    fs::create_dir_all(path.parent().expect("有父目录")).expect("建目录");
    fs::write(
        &path,
        format!("{}\n{}\n", raw_line(1, "航班", 1, "CZ3101"), raw_line(2, "航班", 2, "CZ3102")),
    )
    .expect("写存量数据");

    let kb = KnowledgeBase::open(&root, PrincipalId::HUMAN, "查询测试").expect("打开");
    // 查询是只读路径：混合版本的存量记录照常返回，不因版本冲突报错。
    let records = kb.query(&Query::default().with_schema("航班"));
    assert_eq!(records.len(), 2, "两条不同版本的记录都应可查");
    assert_eq!(records[0].schema_version, 1, "旧版本记录原样返回");
    assert_eq!(records[1].schema_version, 2, "新版本记录原样返回");
}

#[test]
fn 迁移钩子P0形态_注册可重复拒绝_执行报不支持() {
    let root = fresh_root("迁移");
    let mut kb = KnowledgeBase::open(&root, PrincipalId::HUMAN, "迁移测试").expect("新建");

    fn bump(records: &[Record]) -> Result<Vec<RecordInput>, zl_kb::KbError> {
        let mut outputs = Vec::new();
        for record in records {
            let mut fields = record.fields.clone();
            fields.insert("来源", Value::String("迁移补齐".to_string()));
            outputs.push(RecordInput {
                schema: record.schema.clone(),
                schema_version: record.schema_version + 1,
                fields,
                source: record.source.clone(),
                time_ms: record.time_ms,
                confidence: record.confidence,
            });
        }
        Ok(outputs)
    }

    kb.register_migration(Migration { schema: "航班".to_string(), from: 1, to: 2, run: bump })
        .expect("首次注册应当成功");
    let duplicate = kb.register_migration(Migration {
        schema: "航班".to_string(),
        from: 1,
        to: 2,
        run: bump,
    });
    assert!(duplicate.is_err(), "同路径重复注册应报冲突");
    assert!(duplicate.unwrap_err().to_string().contains("重复注册"));

    // P0：注册位可用，但执行明确报「不支持」，绝不静默自动迁移。
    let error = kb.migrate("航班", 1, 2).unwrap_err();
    let text = error.to_string();
    assert!(text.contains("暂不支持") && text.contains("后续版本提供"), "P0 执行口径：{text}");

    let missing = kb.migrate("航班", 2, 3).unwrap_err();
    assert!(missing.to_string().contains("没有注册"), "未注册路径应有单独提示：{missing}");
}
