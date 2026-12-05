//! QA 独立对抗向量：知识库 schema、追加式存储、路径白名单与主体隔离（G12–G14 / K-A3~A6 / D-20）。
//!
//! 数据根全部指向隔离临时目录；命名空间、字段与坏行均为 QA 自造。

#![forbid(unsafe_code)]

use std::fs::{create_dir_all, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::Once;

use zl_json::{to_string as json_string, Value};
use zl_kb::{
    authorize, fields_of, jsonl_path, validate, FieldKind, FieldSpec, KbCap, KbError, KnowledgeBase,
    Namespace, Query, QueryOp, Record, RecordId, RecordInput, RecordState, Schema,
};
use zl_principal::PrincipalId;
use zl_semantic::{NodeLocator, PathStep, Source};
use zl_task::{DocId, TaskId};

static ROOT_ONCE: Once = Once::new();

fn data_root() -> PathBuf {
    let root = std::env::temp_dir().join(format!("zhulong-qa-m7-kb-{}", std::process::id()));
    ROOT_ONCE.call_once(|| {
        std::env::set_var("ZHULONG_DATA_DIR", &root);
        let _ = std::fs::remove_dir_all(&root);
    });
    let _ = create_dir_all(&root);
    root
}

fn fresh_namespace(label: &str) -> String {
    format!("qa_{}_{}", label, std::process::id())
}

fn source(owner: u64, node: u32) -> Source {
    Source {
        task_id: TaskId(owner),
        snapshot_id: Some(format!("snap-{owner}-r3-s2")),
        url: "https://qa.example.test/kb".to_string(),
        node: NodeLocator {
            doc: DocId(6),
            node,
            revision: 3,
            path: vec![PathStep { tag: "html".to_string(), index: 0 }, PathStep { tag: "p".to_string(), index: node }],
        },
        extractor: "rule".to_string(),
        extractor_version: "1.0.0".to_string(),
    }
}

fn input(schema: &str, name: &str, price: i64, node: u32) -> RecordInput {
    let mut fields = Value::object();
    fields.insert("航线".to_string(), Value::String(name.to_string()));
    fields.insert("票价".to_string(), Value::Int(price));
    RecordInput {
        schema: schema.to_string(),
        schema_version: 1,
        fields,
        source: source(17, node),
        time_ms: None,
        confidence: None,
    }
}

fn schema() -> Schema {
    Schema {
        name: "QA航班".to_string(),
        version: 1,
        fields: vec![
            FieldSpec { name: "航线".to_string(), kind: FieldKind::Str, required: true },
            FieldSpec { name: "票价".to_string(), kind: FieldKind::Int, required: true },
        ],
    }
}

#[test]
fn 缺字段类型不符与模式名不符都给中文原因() {
    let mut missing = input("QA航班", "雾都线", 820, 1);
    missing.fields = Value::object();
    let error = validate(&schema(), &missing).unwrap_err();
    assert!(matches!(error, KbError::Schema(_)));
    assert!(error.to_string().contains("缺少必填字段"));
    assert!(!error.to_string().contains("KbError"));

    let mut wrong_type = input("QA航班", "雾都线", 820, 1);
    let mut fields = Value::object();
    fields.insert("航线".to_string(), Value::String("雾都线".to_string()));
    fields.insert("票价".to_string(), Value::String("820".to_string()));
    wrong_type.fields = fields;
    let error = validate(&schema(), &wrong_type).unwrap_err();
    assert!(error.to_string().contains("类型不符"));
    assert!(error.to_string().contains("整数"));

    let error = validate(&schema(), &input("别的模式", "雾都线", 820, 1)).unwrap_err();
    assert!(error.to_string().contains("不一致"));
    assert!(!error.to_string().contains("Schema"));
}

#[test]
fn 五种操作与来源回链全部可用() {
    let root = data_root();
    let mut kb = KnowledgeBase::open(&root, PrincipalId::HUMAN, &fresh_namespace("五操作")).unwrap();
    let first = kb.insert(&schema(), input("QA航班", "雾都—山城", 820, 11)).unwrap();
    let second = kb.insert(&schema(), input("QA航班", "雾都—江城", 960, 12)).unwrap();
    kb.insert(&schema(), input("QA航班", "雾都—海港", 1280, 13)).unwrap();

    let all = kb.query(&Query::default().with_schema("QA航班"));
    assert_eq!(all.len(), 3);
    assert_eq!(all[0].source.snapshot_id.as_deref(), Some("snap-17-r3-s2"));
    assert_eq!(all[0].source.node.path.last().map(|step| step.tag.as_str()), Some("p"));
    assert_eq!(fields_of(&all[0]).get("票价").and_then(Value::as_i64), Some(820));

    let filtered = kb.query(&Query::default().with_eq("航线", Value::String("雾都—江城".to_string())));
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].id, second);
    let ranged = kb.query(&Query::default().with_predicate("票价", QueryOp::Gt, Value::Int(900)));
    assert_eq!(ranged.len(), 2);
    assert_eq!(kb.query(&Query::default().with_limit(1)).len(), 1);

    let mut patch = Value::object();
    patch.insert("票价".to_string(), Value::Int(880));
    kb.update(first, patch).unwrap();
    assert_eq!(kb.get(first).unwrap().fields.get("票价").and_then(Value::as_i64), Some(880));
    kb.delete(second).unwrap();
    assert!(kb.get(second).is_none());
    assert_eq!(kb.query(&Query::default()).len(), 2);

    let mut exported = Vec::new();
    assert_eq!(kb.export(&mut exported).unwrap(), 2);
    let text = String::from_utf8(exported).unwrap();
    assert_eq!(text.lines().count(), 2);
    assert!(text.contains("880"));
    assert!(!text.contains("960"));

    // 更新/删除只追加，不改写历史：重开后索引仍收敛到新状态。
    let reopened = KnowledgeBase::open(&root, PrincipalId::HUMAN, kb.namespace().name.as_str()).unwrap();
    assert_eq!(reopened.len(), 2);
    assert_eq!(reopened.get(first).unwrap().fields.get("票价").and_then(Value::as_i64), Some(880));
    assert!(reopened.get(second).is_none());
}

#[test]
fn 一万条重开索引一致且末尾半行与坏行只计数不失效() {
    let root = data_root();
    let name = fresh_namespace("万条");
    let directory = root.join("kb").join("0");
    create_dir_all(&directory).unwrap();
    let path = directory.join(format!("{name}.jsonl"));
    {
        let file = File::create(&path).unwrap();
        let mut writer = BufWriter::new(file);
        for index in 0..10_000u64 {
            let mut record = Record {
                id: RecordId(index + 1),
                schema: "QA航班".to_string(),
                schema_version: 1,
                fields: Value::object(),
                source: source(17, index as u32 + 1),
                time_ms: None,
                confidence: None,
                state: RecordState::Active,
            };
            record.fields.insert("序号".to_string(), Value::Int(index as i64));
            writeln!(writer, "{}", json_string(&record.to_json())).unwrap();
        }
        writer.write_all("这不是一条合法记录\n{\"id\":10001\n".as_bytes()).unwrap();
        writer.flush().unwrap();
    }

    let mut kb = KnowledgeBase::open(&root, PrincipalId::HUMAN, &name).unwrap();
    assert_eq!(kb.len(), 10_000, "一万条数据重开后必须全部可读");
    assert_eq!(kb.corrupt_lines(), 2, "坏行与末尾半行各计一次");
    let hit = kb.query(&Query::default().with_eq("序号", Value::Int(7777)));
    assert_eq!(hit.len(), 1);
    assert_eq!(hit[0].id, RecordId(7778));
    assert_eq!(hit[0].source.snapshot_id.as_deref(), Some("snap-17-r3-s2"));

    kb.delete(RecordId(1)).unwrap();
    let reopened = KnowledgeBase::open(&root, PrincipalId::HUMAN, &name).unwrap();
    assert_eq!(reopened.len(), 9_999);
    assert_eq!(reopened.corrupt_lines(), 2);
    assert!(reopened.get(RecordId(1)).is_none());
    assert_eq!(reopened.query(&Query::default().with_eq("序号", Value::Int(9999))).len(), 1);
}

#[test]
fn 命名空间白名单逐类拒绝危险字符且不拼进路径() {
    let root = data_root();
    for bad in [
        "", "/", "\\", "..", "../etc", "a/b", "a\\b", "a b", "a.b", "a:b", "a\u{0000}b",
        "a\u{200B}b", "航班😀", "a\nb", "a;b",
    ] {
        let ns = Namespace { owner: PrincipalId::new(1), name: bad.to_string() };
        let error = jsonl_path(Path::new(&root), &ns).expect_err("危险名字必须被拒绝");
        assert!(matches!(error, KbError::InvalidNamespace(_)));
        let text = error.to_string();
        assert!(text.contains("命名空间不合法"), "错误必须是可直接打印的中文：{text}");
        assert!(!text.contains("InvalidNamespace"));
    }
    for good in ["abc", "A1_b-2", "航班记录", "记录2026"] {
        let ns = Namespace { owner: PrincipalId::new(0), name: good.to_string() };
        let path = jsonl_path(Path::new(&root), &ns).unwrap();
        assert_eq!(path.file_name().unwrap().to_str(), Some(format!("{good}.jsonl").as_str()));
        assert_eq!(path.parent().unwrap().file_name().unwrap().to_str(), Some("0"));
    }
}

#[test]
fn 跨主体目录隔离且授权拒绝是真的() {
    let root = data_root();
    let name = fresh_namespace("主体");
    let owner = PrincipalId::new(31);
    let stranger = PrincipalId::new(32);
    let ns = Namespace { owner, name: name.clone() };

    assert!(authorize(owner, &ns, KbCap::Read).is_ok());
    assert!(authorize(owner, &ns, KbCap::Write).is_ok());
    for cap in [KbCap::Read, KbCap::Write] {
        let error = authorize(stranger, &ns, cap).expect_err("外来主体必须被拒");
        assert!(matches!(error, KbError::Permission(_)));
        assert!(error.to_string().contains("无权"));
        assert!(error.to_string().contains(&name));
    }

    let owner_path = jsonl_path(&root, &ns).unwrap();
    let stranger_path = jsonl_path(&root, &Namespace { owner: stranger, name: name.clone() }).unwrap();
    assert_ne!(owner_path, stranger_path);
    assert!(owner_path.parent().unwrap().ends_with("31"));
    assert!(stranger_path.parent().unwrap().ends_with("32"));

    let mut mine = KnowledgeBase::open(&root, owner, &name).unwrap();
    mine.insert(&schema(), input("QA航班", "专属航线", 420, 42)).unwrap();
    assert_eq!(mine.len(), 1);
    let theirs = KnowledgeBase::open(&root, stranger, &name).unwrap();
    assert_eq!(theirs.len(), 0, "外来主体不得看到他人目录里的记录");
}
