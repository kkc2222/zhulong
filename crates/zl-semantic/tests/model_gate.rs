//! G10 / D-24：三调用点默认零请求；假模型下时间线可读（工程师自造向量）。

#![forbid(unsafe_code)]

use std::sync::Arc;

use zl_css::compute_styles;
use zl_json::Value;
use zl_net::parse as parse_url;
use zl_semantic::extract::model_adapters::{assess_goal, classify_blocks, extract_free_fields};
use zl_semantic::{
    extract, extract_with_model, Block, BlockKind, ExtractOptions, FakeModel, ModelGate, ModelPurpose,
    NoModel, TemplateField,
};
use zl_task::{DocId, TaskId, Timeline, TimelineKind};

fn base() -> zl_net::Url {
    parse_url("https://example.test/a/b").unwrap()
}

#[test]
fn 无模型三调用点零请求零时间线() {
    let gate = ModelGate::new(Some(Arc::new(NoModel)), true, 5);
    let mut timeline = Timeline::default();
    let mut blocks = vec![Block {
        kind: BlockKind::Paragraph,
        text: "这是一段用于分类的候选正文文本".to_string(),
        level: None,
        node: zl_semantic::NodeLocator {
            doc: DocId(1),
            node: 3,
            revision: 1,
            path: Vec::new(),
        },
        hidden: false,
        hidden_reason: None,
    }];
    classify_blocks(&gate, &mut timeline, 1, &mut blocks);
    assert_eq!(extract_free_fields(&gate, &mut timeline, 1, "正文", &[]), None);
    assert_eq!(assess_goal(&gate, &mut timeline, 1, "目标", "摘要"), None);
    assert!(timeline.is_empty());
    assert_eq!(gate.calls(), 0);

    let dom = zl_html::parse_document("<html><body><p>正文</p></body></html>".as_bytes());
    let styles = compute_styles(&dom, &[], 800.0, 600.0);
    let with_model = extract_with_model(
        &dom,
        &styles,
        &base(),
        TaskId(1),
        DocId(1),
        &ExtractOptions::default(),
        &gate,
        &mut timeline,
        2,
    );
    let plain = extract(&dom, &styles, &base(), TaskId(1), DocId(1), &ExtractOptions::default());
    assert_eq!(with_model.to_json(), plain.to_json());
    assert!(timeline.is_empty());
}

#[test]
fn 假模型三调用点均写模型调用时间线() {
    let fake = Arc::new(FakeModel::new());
    let gate = ModelGate::new(Some(fake.clone()), true, 3);
    let mut timeline = Timeline::default();
    let mut blocks = vec![Block {
        kind: BlockKind::Paragraph,
        text: "待分类文本".to_string(),
        level: None,
        node: zl_semantic::NodeLocator {
            doc: DocId(1),
            node: 3,
            revision: 1,
            path: Vec::new(),
        },
        hidden: false,
        hidden_reason: None,
    }];
    let field = TemplateField {
        name: "价格".to_string(),
        selector: None,
        attr: zl_semantic::FieldAttr::Text,
        kind: zl_semantic::FieldKind::Int,
        requires_geometry: false,
    };
    classify_blocks(&gate, &mut timeline, 10, &mut blocks);
    let fields = extract_free_fields(&gate, &mut timeline, 10, "待提取正文", &[field]);
    let reached = assess_goal(&gate, &mut timeline, 10, "完成判断", "摘要");
    assert!(fields.is_some());
    assert_eq!(reached, Some(true));
    assert_eq!(fake.call_count(), 3);
    assert_eq!(timeline.len(), 3);
    let purposes: Vec<&str> = timeline
        .events()
        .iter()
        .map(|event| event.data.get("purpose").and_then(Value::as_str).unwrap())
        .collect();
    assert_eq!(
        purposes,
        vec![
            ModelPurpose::ClassifyBlocks.as_str(),
            ModelPurpose::ExtractFreeFields.as_str(),
            ModelPurpose::AssessGoal.as_str()
        ]
    );
    for event in timeline.events() {
        assert_eq!(event.kind, TimelineKind::NetEvent);
        assert_eq!(event.wall_ms, None);
        assert_eq!(event.data.get("category").and_then(Value::as_str), Some("ModelCall"));
    }
    let input = &fake.calls()[0].input;
    assert!(input.contains("不可信网页内容"));
    assert!(input.contains("<<<BEGIN_UNTRUSTED>>>"));
}

#[test]
fn 策略禁止与超预算均跳过() {
    let fake = Arc::new(FakeModel::new());
    let denied = ModelGate::new(Some(fake.clone()), false, 3);
    assert!(!denied.is_enabled());
    let mut timeline = Timeline::default();
    let fields = extract_free_fields(&denied, &mut timeline, 1, "正文", &[]);
    assert_eq!(fields, None);
    assert_eq!(fake.call_count(), 0);
    assert!(timeline.is_empty());
}
