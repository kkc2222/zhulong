//! T05 必修回归：带上下文的模板入口 + 三模型调用点编排（工程师自造向量）。

#![forbid(unsafe_code)]

use std::sync::Arc;

use zl_css::compute_styles;
use zl_json::Value;
use zl_net::parse as parse_url;
use zl_semantic::{
    apply_template_with, extract, extract_with_context, DocRef, ExtractOptions, ExtractTemplate,
    FakeModel, FieldAttr, FieldKind, ModelGate, ModelPurpose, NoModel, TemplateField,
};
use zl_task::{DocId, TaskId, Timeline, TimelineKind};

fn dom() -> zl_dom::Dom {
    zl_html::parse_document(
        "<html><head><title>上下文</title></head><body><main><h1>今日要闻</h1><p id=price>1280</p><p>这是一段足够长的正文内容，用来验证语义提取不会白做布局与绘制。</p></main></body></html>"
            .as_bytes(),
    )
}

fn template(with_selector: bool) -> ExtractTemplate {
    ExtractTemplate {
        schema: "价格规则".to_string(),
        requires_geometry: false,
        fields: vec![TemplateField {
            name: "价格".to_string(),
            selector: with_selector.then(|| "#price".to_string()),
            attr: FieldAttr::Text,
            kind: FieldKind::Int,
            requires_geometry: false,
        }],
    }
}

#[test]
fn 带上下文的模板入口填真实来源() {
    let dom = dom();
    let styles = compute_styles(&dom, &[], 1280.0, 800.0);
    let doc_ref = DocRef { task_id: TaskId(7), doc_id: DocId(3), revision: 9 };
    let records = apply_template_with(
        &dom,
        &styles,
        None,
        &template(true),
        &doc_ref,
        "https://example.test/p",
    )
    .expect("合法模板应当成功");
    assert_eq!(records.len(), 1);
    let record = &records[0];
    assert_eq!(record.source.task_id, TaskId(7));
    assert_eq!(record.source.url, "https://example.test/p");
    assert_eq!(record.node.doc, DocId(3));
    assert_eq!(record.node.revision, 9);
    assert_eq!(record.source.node, record.node, "来源节点必须与记录节点一致");
    assert_eq!(record.fields.get("价格").and_then(Value::as_i64), Some(1280));
}

#[test]
fn 完整编排接上三个调用点() {
    let dom = dom();
    let styles = compute_styles(&dom, &[], 1280.0, 800.0);
    let base = parse_url("https://example.test/a").expect("地址应当可解析");
    let fake = Arc::new(FakeModel::new());
    let gate = ModelGate::new(Some(fake.clone()), true, 3);
    let mut timeline = Timeline::default();
    let snapshot = extract_with_context(
        &dom,
        &styles,
        &base,
        TaskId(1),
        DocId(1),
        &ExtractOptions::default(),
        &gate,
        &mut timeline,
        5,
        Some(&template(false)),
        Some("判定目标是否完成"),
    );
    assert_eq!(fake.call_count(), 3, "三个调用点都要真正发生");
    assert_eq!(timeline.len(), 3);
    let purposes: Vec<&str> = timeline
        .events()
        .iter()
        .map(|event| event.data.get("purpose").and_then(Value::as_str).unwrap_or(""))
        .collect();
    assert_eq!(
        purposes,
        vec![
            ModelPurpose::ClassifyBlocks.as_str(),
            ModelPurpose::ExtractFreeFields.as_str(),
            ModelPurpose::AssessGoal.as_str(),
        ]
    );
    assert!(timeline.events().iter().all(|event| {
        event.kind == TimelineKind::NetEvent
            && event.data.get("category").and_then(Value::as_str) == Some("ModelCall")
    }));
    assert!(snapshot.extras.iter().any(|extra| extra.schema == "价格规则"));
    assert!(snapshot.extras.iter().any(|extra| extra.schema == "semantic.goal"));
    assert_eq!(snapshot.provenance.model.as_deref(), Some("假模型"));
}

#[test]
fn 无模型下完整编排仍是零请求零时间线() {
    let dom = dom();
    let styles = compute_styles(&dom, &[], 1280.0, 800.0);
    let base = parse_url("https://example.test/a").expect("地址应当可解析");
    let gate = ModelGate::new(Some(Arc::new(NoModel)), true, 5);
    let mut timeline = Timeline::default();
    let snapshot = extract_with_context(
        &dom,
        &styles,
        &base,
        TaskId(1),
        DocId(1),
        &ExtractOptions::default(),
        &gate,
        &mut timeline,
        5,
        Some(&template(false)),
        Some("判定目标是否完成"),
    );
    assert!(timeline.is_empty());
    assert_eq!(gate.calls(), 0);
    let plain = extract(&dom, &styles, &base, TaskId(1), DocId(1), &ExtractOptions::default());
    assert_eq!(snapshot.to_json(), plain.to_json(), "无模型下快照与纯规则路径一致");
}
