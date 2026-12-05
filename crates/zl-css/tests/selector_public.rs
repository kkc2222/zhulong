//! 单个选择器公开入口（T01 / G06 前置）。

#![forbid(unsafe_code)]

use zl_css::{parse_selector, Specificity};
use zl_dom::{Dom, Element, NodeId, NodeKind};

fn element(dom: &mut Dom, tag: &str, class: &str) -> NodeId {
    let attrs = if class.is_empty() { Vec::new() } else { vec![("class".to_string(), class.to_string())] };
    dom.alloc(NodeKind::Element(Element { tag: tag.to_string(), attrs }))
}

#[test]
fn 单个选择器可公开解析并匹配节点() {
    let selector = parse_selector("article > h2.title").expect("单选择器应当可解析");
    assert_eq!(selector.specificity(), Specificity { ids: 0, classes: 1, types: 2 });
    assert_eq!(selector.to_string(), "article > h2.title");

    let mut dom = Dom::new();
    let article = element(&mut dom, "article", "");
    let heading = element(&mut dom, "h2", "title");
    dom.append(dom.document(), article);
    dom.append(article, heading);
    assert!(selector.matches(&dom, heading));
}

#[test]
fn 逗号列表与空串不进入单选择器入口() {
    assert!(parse_selector("").is_none());
    assert!(parse_selector("   ").is_none());
    assert!(parse_selector("h1, h2").is_none());
    assert!(parse_selector("h1 {").is_none());
}
