//! W5 `box-sizing` 解析夹具（T04-B3 / D-220）。
//!
//! 默认值必须是 `content-box`，固定 PNG 夹具因此零感知；显式 `border-box`
//! 才能进入宽度扣除路径。不新增 `Style::to_json` 键。

use zl_css::{compute_styles, parse_stylesheet, BoxSizing};
use zl_html::parse;

fn style_of(html: &str, css: &str) -> zl_css::Style {
    let dom = parse(html.as_bytes());
    let sheet = parse_stylesheet(css);
    let tree = compute_styles(&dom, std::slice::from_ref(&sheet), 800.0, 600.0);
    dom.descendants(dom.document())
        .find(|&node| dom.id(node) == Some("target"))
        .and_then(|node| tree.get(node).copied())
        .expect("夹具里应有 id=target 元素")
}

#[test]
fn 默认口径仍为_content_box() {
    let style = style_of("<div id=target></div>", "");
    assert_eq!(style.box_sizing, BoxSizing::ContentBox, "默认不得改变既有宽度语义");
}

#[test]
fn 显式_border_box_可解析且不继承() {
    let style = style_of(
        "<div id=target style='box-sizing:border-box'><span>子</span></div>",
        "span { box-sizing: border-box }",
    );
    assert_eq!(style.box_sizing, BoxSizing::BorderBox, "显式声明应生效");
    let child = style_of("<div style='box-sizing:border-box'><span id=target>子</span></div>", "");
    assert_eq!(child.box_sizing, BoxSizing::ContentBox, "box-sizing 不继承，子元素仍取默认");
}

#[test]
fn 非法值沿用默认_content_box() {
    let style = style_of("<div id=target></div>", "#target { box-sizing: magic }");
    assert_eq!(style.box_sizing, BoxSizing::ContentBox, "未知值不得进入新路径");
}
