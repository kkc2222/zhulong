//! G14 / K-A3 / K-A4 / K-A6：五操作、跨主体拒绝、删任务不删记录（工程师自造向量）。

#![forbid(unsafe_code)]

use std::fs;

use zl_json::Value;
use zl_kb::{
    export_dir, jsonl_path, KbError, KbCap, KnowledgeBase, Namespace, Query, QueryOp, RecordInput, Schema,
};
use zl_principal::PrincipalId;
use zl_semantic::{NodeLocator, Source};
use zl_task::{DocId, TaskId};

fn schema() -> Schema {
    Schema {
        name: "航班".to_string(),
        version: 1,
        fields: vec![
            zl_kb::FieldSpec { name: "标题".to_string(), kind: zl_kb::FieldKind::Str, required: true },
            zl_kb::FieldSpec { name: "价格".to_string(), kind: zl_kb::FieldKind::Int, required: true },
        ],
    }
}

fn input(title: &str, price: i64, task: u64) -> RecordInput {
    let mut fields = Value::object();
    fields.insert("标题", Value::String(title.to_string()));
    fields.insert("价格", Value::Int(price));
    RecordInput {
        schema: "航班".to_string(),
        schema_version: 1,
        fields,
        source: Source {
            task_id: TaskId(task),
            snapshot_id: Some(format!("snap-{task}")),
            url: "https://example.test/flight".to_string(),
            node: NodeLocator {
                doc: DocId(1),
                node: 7,
                revision: 2,
                path: Vec::new(),
            },
            extractor: "rule".to_string(),
            extractor_version: "1.0.0".to_string(),
        },
        time_ms: None,
        confidence: None,
    }
}

#[test]
fn 五操作鉴权与命名空间隔离可用() {
    let root = std::env::temp_dir().join(format!("zhulong-kb-access-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    std::env::set_var("ZHULONG_DATA_DIR", &root);
    let resolved = zl_platform::data_dir().expect("D-20 数据根应当可解析");

    // 命名空间白名单与路径构造：非法名字绝不拼进路径。
    let good = Namespace { owner: PrincipalId::HUMAN, name: "航班记录".to_string() };
    assert!(jsonl_path(&resolved, &good).is_ok());
    let bad = Namespace { owner: PrincipalId::HUMAN, name: "../逃逸".to_string() };
    let error = jsonl_path(&resolved, &bad).unwrap_err();
    assert!(matches!(error, KbError::InvalidNamespace(_)));
    assert!(zl_kb::authorize(PrincipalId::new(9), &good, KbCap::Read).is_err());
    assert!(zl_kb::authorize(PrincipalId::new(9), &good, KbCap::Write).is_err());

    // 跨主体隔离：另一主体 open 同名空间看到的是自己目录下的空库，不是人主体的数据。
    let other = KnowledgeBase::open(&resolved, PrincipalId::new(9), "航班记录").expect("各自目录可打开");
    assert!(other.is_empty());

    let mut kb = KnowledgeBase::open(&resolved, PrincipalId::HUMAN, "航班记录").expect("应当能打开");
    // 插入：schema 校验失败时返回中文原因且不写文件。
    let mut broken = input("坏记录", 1, 1);
    broken.fields = Value::object();
    let error = kb.insert(&schema(), broken).unwrap_err();
    assert!(matches!(error, KbError::Schema(_)));
    assert!(error.to_string().contains("缺少必填字段"));
    assert!(kb.is_empty());

    // 插入两条 + 条件查询（等值 / 范围）。
    let first = kb.insert(&schema(), input("甲", 100, 1)).expect("插入甲");
    let second = kb.insert(&schema(), input("乙", 200, 2)).expect("插入乙");
    assert_eq!(kb.len(), 2);
    let query = Query::default().with_schema("航班").with_eq("标题", Value::String("甲".to_string()));
    assert_eq!(kb.query(&query).len(), 1);
    let query = Query::default().with_predicate("价格", QueryOp::Gt, Value::Int(150));
    assert_eq!(kb.query(&query).len(), 1);
    assert_eq!(kb.query(&Query::default().with_limit(1)).len(), 1);

    // 更新只追加：旧版墓碑 + 新版活动，重开后仍是新版。
    let mut patch = Value::object();
    patch.insert("价格", Value::Int(150));
    kb.update(first, patch).expect("更新应当成功");
    assert_eq!(kb.len(), 2);
    assert_eq!(kb.get(first).and_then(|record| record.fields.get("价格")).and_then(Value::as_i64), Some(150));

    // 删除只追加墓碑。
    kb.delete(second).expect("删除应当成功");
    assert_eq!(kb.len(), 1);
    assert!(kb.get(second).is_none());

    // 导出为 JSONL 且可回读。
    let mut bytes = Vec::new();
    assert_eq!(kb.export(&mut bytes).expect("导出应当成功"), 1);
    let text = String::from_utf8(bytes).expect("导出必须是 UTF-8");
    assert!(text.contains("甲"));
    assert!(!text.contains("\"deleted\""), "导出只含有效记录");

    // 删任务不隐式删记录：重开后来源仍指向原任务（K-A6）。
    {
        let again = KnowledgeBase::open(&resolved, PrincipalId::HUMAN, "航班记录").expect("重开");
        assert_eq!(again.len(), 1);
        assert_eq!(again.get(first).map(|record| record.source.task_id), Some(TaskId(1)));
        assert_eq!(again.corrupt_lines(), 0);
    }

    let export = export_dir(&resolved, TaskId(1));
    assert!(export.to_string_lossy().contains("T-1"));
    let _ = fs::remove_dir_all(&root);
}
