//! G02–G05：五个夹具页的规则提取断言（工程师自造向量，非 qa_m7_ 前缀）。

#![forbid(unsafe_code)]

use zl_css::compute_styles;
use zl_dom::path_string;
use zl_net::parse as parse_url;
use zl_semantic::{extract, ExtractOptions, HiddenReason, SemanticSnapshot};
use zl_task::{DocId, TaskId};

fn snapshot(html: &str) -> SemanticSnapshot {
    let dom = zl_html::parse_document(html.as_bytes());
    let styles = compute_styles(&dom, &[], 1280.0, 800.0);
    let base = parse_url("https://example.test/base/page").expect("基准地址应当可解析");
    extract(&dom, &styles, &base, TaskId(7), DocId(3), &ExtractOptions::default())
}

fn all_hidden_reasons(s: &SemanticSnapshot) -> Vec<HiddenReason> {
    let mut reasons: Vec<HiddenReason> = s.blocks.iter().filter_map(|entry| entry.hidden_reason).collect();
    reasons.extend(s.headings.iter().filter_map(|entry| entry.hidden_reason));
    reasons.extend(s.landmarks.iter().filter_map(|entry| entry.hidden_reason));
    reasons.extend(s.extras.iter().filter_map(|entry| entry.hidden_reason));
    reasons
}

#[test]
fn 新闻页标题地标与大纲可回链() {
    let s = snapshot(include_str!("fixtures/news.html"));
    assert_eq!(s.title.as_deref(), Some("航班价格新闻"));
    let title = s.title_locator.as_ref().expect("标题应当带定位");
    let dom = zl_html::parse_document(include_str!("fixtures/news.html").as_bytes());
    assert_eq!(path_string(&dom, zl_dom::NodeId(title.node)), "html>head>title[0]");

    let kinds: Vec<&str> = s.landmarks.iter().map(|item| item.kind.as_str()).collect();
    for kind in ["banner", "navigation", "main", "contentinfo"] {
        assert!(kinds.contains(&kind), "缺少地标 {kind}：{kinds:?}");
    }
    let nav = s.landmarks.iter().find(|item| item.kind == "navigation").unwrap();
    assert_eq!(nav.label.as_deref(), Some("主导航"));
    assert_eq!(s.headings.len(), 2);
    assert_eq!(s.headings[0].level, 1);
    assert_eq!(s.headings[1].level, 2);
    assert!(s.blocks.iter().all(|block| !block.text.contains("版权所有")));
    assert!(s.blocks.iter().all(|block| !block.text.contains("首页")));
}

#[test]
fn 文档页按角色识别地标且导航不进正文() {
    let s = snapshot(include_str!("fixtures/doc.html"));
    assert!(s.landmarks.iter().any(|item| item.kind == "search" && item.label.as_deref() == Some("文档搜索")));
    assert!(s.landmarks.iter().any(|item| item.kind == "complementary"));
    assert!(s.blocks.iter().any(|block| block.text.contains("起飞前二十四小时")));
    assert!(s.blocks.iter().all(|block| !block.text.contains("更多条款")));
    assert!(s.blocks.iter().all(|block| !block.text.contains("Sidebar")));
}

#[test]
fn 表格页三策略表头与合并信息可回读() {
    let s = snapshot(include_str!("fixtures/table.html"));
    assert_eq!(s.tables.len(), 1);
    let table = &s.tables[0];
    assert_eq!(table.headers, vec!["航班号", "出发", "到达"]);
    assert_eq!(table.rows.len(), 3);
    assert_eq!(table.rows[0][0], "MU5101");
    let spans = s.extras.iter().find(|item| item.schema == "semantic.table_spans").expect("应记录合并单元格");
    let records = spans.fields.get("spans").and_then(zl_json::Value::as_array).unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].get("rowspan").and_then(zl_json::Value::as_i64), Some(2));
}

#[test]
fn 表单页三种标签关联与选项完整() {
    let s = snapshot(include_str!("fixtures/form.html"));
    assert_eq!(s.forms.len(), 1);
    let form = &s.forms[0];
    assert_eq!(form.action, "https://example.test/search");
    assert_eq!(form.method, "post");
    assert_eq!(form.fields.len(), 5);
    let from = form.fields.iter().find(|field| field.name == "from").unwrap();
    assert_eq!(from.label.as_deref(), Some("出发城市"));
    assert_eq!(from.placeholder.as_deref(), Some("请输入城市"));
    assert!(from.required);
    let to = form.fields.iter().find(|field| field.name == "to").unwrap();
    assert_eq!(to.label.as_deref(), Some("到达城市"));
    let silent = form.fields.iter().find(|field| field.name == "silent").unwrap();
    assert_eq!(silent.label.as_deref(), Some("静默字段"));
    let cabin = form.fields.iter().find(|field| field.name == "cabin").unwrap();
    assert_eq!(cabin.options, vec![("economy".to_string(), "经济舱".to_string()), ("business".to_string(), "商务舱".to_string())]);
}

#[test]
fn 三类隐藏元素均可回读且默认口径只保留可见性隐藏() {
    let s = snapshot(include_str!("fixtures/hidden.html"));
    let reasons = all_hidden_reasons(&s);
    for reason in [
        HiddenReason::DisplayNone,
        HiddenReason::VisibilityHidden,
        HiddenReason::AriaHidden,
    ] {
        assert!(reasons.contains(&reason), "隐藏原因 {reason:?} 应当留在快照中");
    }
    assert!(s.blocks.iter().any(|block| block.hidden_reason == Some(HiddenReason::VisibilityHidden)));
    assert!(s.blocks.iter().all(|block| block.hidden_reason != Some(HiddenReason::DisplayNone)));
    assert!(s.blocks.iter().all(|block| block.hidden_reason != Some(HiddenReason::AriaHidden)));
    let hidden_records: Vec<&str> = s
        .extras
        .iter()
        .filter(|item| item.schema == "semantic.hidden")
        .map(|item| item.fields.get("hidden_reason").and_then(zl_json::Value::as_str).unwrap())
        .collect();
    assert!(hidden_records.contains(&"display_none"));
    assert!(hidden_records.contains(&"aria_hidden"));
}

#[test]
fn 链接绝对化同源与下载标记() {
    let html = "<html><body><a href=\"/a\">相对</a><a href=\"https://other.test/x\" rel=\"nofollow\" download>外部</a></body></html>";
    let dom = zl_html::parse_document(html.as_bytes());
    let styles = compute_styles(&dom, &[], 800.0, 600.0);
    let base = parse_url("https://example.test/base/page").unwrap();
    let s = extract(&dom, &styles, &base, TaskId(1), DocId(1), &ExtractOptions::default());
    assert_eq!(s.links.len(), 2);
    assert_eq!(s.links[0].href, "https://example.test/a");
    assert!(s.links[0].same_origin);
    assert!(!s.links[1].same_origin);
    assert!(s.links[1].download);
    assert_eq!(s.links[1].rel, "nofollow");
}
