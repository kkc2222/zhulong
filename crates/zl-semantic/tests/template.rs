//! G06：模板传播、升级信号与坏输入容错（工程师自造向量）。

#![forbid(unsafe_code)]

use std::sync::Arc;

use zl_css::compute_styles;
use zl_semantic::{
    apply_template, apply_template_report, extract_with_model, from_task_template, ExtractError,
    ExtractOptions, ExtractTemplate, FieldAttr, FieldKind, ModelGate, NoModel, TemplateField,
};
use zl_task::{DocId, ExtractTemplate as TaskTemplate, Step, TaskId, TemplateField as TaskField, Timeline};

const HTML: &str = "<html><body><p id=price data-price=1280>专享价</p></body></html>";

fn prepare() -> (zl_dom::Dom, zl_css::StyleTree, zl_net::Url) {
    let dom = zl_html::parse_document(HTML.as_bytes());
    let styles = compute_styles(&dom, &[], 800.0, 600.0);
    let base = zl_net::parse("https://example.test/").unwrap();
    (dom, styles, base)
}

#[test]
fn 字段几何标记传播到模板() {
    let source = TaskTemplate {
        schema: "票价".to_string(),
        requires_geometry: false,
        fields: vec![TaskField {
            name: "位置".to_string(),
            selector: Some("#price".to_string()),
            requires_geometry: true,
        }],
    };
    let converted = from_task_template(&source);
    assert!(converted.requires_geometry);
    assert_eq!(converted.fields[0].attr, FieldAttr::Text);
    assert_eq!(converted.fields[0].kind, FieldKind::Str);
    let step = Step { seq: 1, actions: Vec::new(), template: Some(source) };
    assert!(step.template.unwrap().fields[0].requires_geometry);
}

#[test]
fn 无布局时几何字段返回升级信号而非运行错误() {
    let (dom, styles, _) = prepare();
    let tpl = ExtractTemplate {
        schema: "票价".to_string(),
        requires_geometry: false,
        fields: vec![TemplateField {
            name: "位置".to_string(),
            selector: Some("#price".to_string()),
            attr: FieldAttr::Text,
            kind: FieldKind::Str,
            requires_geometry: true,
        }],
    };
    let err = apply_template(&dom, &styles, None, &tpl).unwrap_err();
    assert_eq!(err, ExtractError::NeedsLayout { field: "位置".to_string() });
    assert!(err.to_string().contains("布局"));
}

#[test]
fn 坏选择器与坏数值跳过且好字段仍产出() {
    let (dom, styles, _) = prepare();
    let tpl = ExtractTemplate {
        schema: "票价".to_string(),
        requires_geometry: false,
        fields: vec![
            TemplateField {
                name: "坏选择器".to_string(),
                selector: Some("[".to_string()),
                attr: FieldAttr::Text,
                kind: FieldKind::Str,
                requires_geometry: false,
            },
            TemplateField {
                name: "坏数值".to_string(),
                selector: Some("#price".to_string()),
                attr: FieldAttr::Attr("data-price".to_string()),
                kind: FieldKind::Bool,
                requires_geometry: false,
            },
            TemplateField {
                name: "价格".to_string(),
                selector: Some("#price".to_string()),
                attr: FieldAttr::Attr("data-price".to_string()),
                kind: FieldKind::Int,
                requires_geometry: false,
            },
        ],
    };
    let (records, skipped) = apply_template_report(&dom, &styles, None, &tpl).unwrap();
    assert_eq!(skipped, 2);
    assert_eq!(records.len(), 1);
    assert_eq!(
        records[0].fields.get("价格").and_then(zl_json::Value::as_i64),
        Some(1280)
    );
}

#[test]
fn 无模型时模板链不写时间线() {
    let (dom, styles, base) = prepare();
    let gate = ModelGate::new(Some(Arc::new(NoModel)), true, 3);
    let mut timeline = Timeline::default();
    let snapshot = extract_with_model(
        &dom,
        &styles,
        &base,
        TaskId(1),
        DocId(1),
        &ExtractOptions::default(),
        &gate,
        &mut timeline,
        42,
    );
    assert!(timeline.is_empty());
    assert_eq!(snapshot.provenance.model, None);
}
