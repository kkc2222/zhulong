//! G13：一万条重开索引一致；末尾半行与坏行跳过并计数（工程师自造向量）。

#![forbid(unsafe_code)]

use std::fs;

use zl_json::Value;
use zl_kb::{FieldKind, FieldSpec, KnowledgeBase, Query, RecordInput, Schema};
use zl_principal::PrincipalId;
use zl_semantic::{NodeLocator, Source};
use zl_task::{DocId, TaskId};

fn schema() -> Schema {
    Schema {
        name: "恢复用例".to_string(),
        version: 1,
        fields: vec![FieldSpec {
            name: "序号".to_string(),
            kind: FieldKind::Int,
            required: true,
        }],
    }
}

fn source(index: u64) -> Source {
    Source {
        task_id: TaskId(index),
        snapshot_id: Some(format!("snap-{index}")),
        url: "https://example.test/recovery".to_string(),
        node: NodeLocator {
            doc: DocId(1),
            node: index as u32,
            revision: 1,
            path: Vec::new(),
        },
        extractor: "rule".to_string(),
        extractor_version: "1.0.0".to_string(),
    }
}

#[test]
fn 一万条重开索引一致且截断半行仍可用() {
    let root = std::env::temp_dir().join(format!("zhulong-kb-recovery-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    std::env::set_var("ZHULONG_DATA_DIR", &root);
    let resolved = zl_platform::data_dir().expect("D-20 数据根应当可解析");
    assert_eq!(resolved, root, "数据根只经 zl_platform::data_dir() 解析");

    {
        let mut kb = KnowledgeBase::open(&resolved, PrincipalId::HUMAN, "恢复测试")
            .expect("应当能新建命名空间");
        for index in 0..10_000u64 {
            let mut fields = Value::object();
            fields.insert("序号", Value::Int(index as i64));
            let input = RecordInput {
                schema: schema().name.clone(),
                schema_version: 1,
                fields,
                source: source(index),
                time_ms: None,
                confidence: None,
            };
            kb.insert(&schema(), input).expect("插入应当成功");
        }
        assert_eq!(kb.len(), 10_000);
        assert_eq!(kb.corrupt_lines(), 0);
    }

    {
        let kb = KnowledgeBase::open(&resolved, PrincipalId::HUMAN, "恢复测试")
            .expect("应当能重开命名空间");
        assert_eq!(kb.len(), 10_000, "重开后索引条数必须一致");
        let all = kb.query(&Query::default());
        assert_eq!(all.len(), 10_000);
        assert_eq!(all.first().map(|record| record.id.0), Some(0));
        assert_eq!(all.last().map(|record| record.id.0), Some(9_999));
        assert_eq!(all[5_000].source.task_id, TaskId(5_000), "来源必须逐条回读一致");
    }

    let path = resolved.join("kb").join("0").join("恢复测试.jsonl");
    let mut text = fs::read_to_string(&path).expect("JSONL 应当存在");
    text.push_str("{\"id\":10000,\"schema\":");
    fs::write(&path, text).expect("应当能追加半行");

    {
        let kb = KnowledgeBase::open(&resolved, PrincipalId::HUMAN, "恢复测试")
            .expect("半行不能让打开失败");
        assert_eq!(kb.len(), 10_000, "已有记录仍然可用");
        assert_eq!(kb.corrupt_lines(), 1, "半行必须计数");
    }

    let _ = fs::remove_dir_all(&root);
}
