//! W2 本地表单默认样式夹具（T04-B1 / D-218）。
//!
//! 只用自造 HTML 证明修复机制生效：静态文本输入框有可见边框、背景与最小尺寸；
//! 作者样式仍能覆盖默认值；复选框保持紧凑。不联网、不存 PNG。

use zl_css::{compute_styles, parse_stylesheet, BorderStyle, Display, Length, Style};
use zl_geom::Color;
use zl_html::parse;

/// 解析 HTML，返回第一个 `.target` 元素的计算样式。
fn style_of(html: &str, css: &str) -> Style {
    let dom = parse(html.as_bytes());
    let sheet = parse_stylesheet(css);
    let tree = compute_styles(&dom, std::slice::from_ref(&sheet), 800.0, 600.0);
    dom.descendants(dom.document())
        .find(|&node| dom.element(node).is_some_and(|el| el.has_class("target")))
        .and_then(|node| tree.get(node).copied())
        .expect("夹具里应有 .target 元素")
}

#[test]
fn 静态文本输入框有边框背景与最小尺寸() {
    let style = style_of(
        "<html><body><form><input type=text class=target placeholder='搜索'></form></body></html>",
        "",
    );
    assert_eq!(style.display, Display::InlineBlock, "文本框应生成行内块盒");
    assert!(style.border_width.top >= 1.0, "文本框应有可见上边框");
    assert!(style.border_width.left >= 1.0, "文本框应有可见左边框");
    assert_eq!(style.border_style.top, BorderStyle::Solid, "文本框边框应为实线");
    assert_ne!(style.background, Color::TRANSPARENT, "文本框应有不透明背景");
    assert!(
        matches!(style.min_width, Length::Px(value) if value >= 140.0),
        "文本框最小宽度应足以显示占位文字"
    );
    assert!(
        matches!(style.min_height, Length::Px(value) if value >= 24.0),
        "文本框最小高度应足以显示一行文字"
    );
}

#[test]
fn 作者样式仍能覆盖表单默认值() {
    let style = style_of(
        "<html><body><input type=text class=target></body></html>",
        ".target { width: 200px; border-left-style: none; background: #ffff00 }",
    );
    assert_eq!(style.width, Length::Px(200.0), "作者宽度应覆盖默认");
    assert_eq!(style.border_width.left, 0.0, "none 边框宽度仍应归零");
    assert_eq!(style.background, Color::rgb8(255, 255, 0), "作者背景应覆盖默认");
}

#[test]
fn 复选框与单选框保持紧凑不撑大表单() {
    for markup in [
        "<input type=checkbox class=target>",
        "<input type=radio class=target>",
    ] {
        let html = format!("<html><body><form>{markup}</form></body></html>");
        let style = style_of(&html, "");
        assert_eq!(style.min_width, Length::Px(0.0), "紧凑控件不应继承文本框最小宽度");
        assert_eq!(style.min_height, Length::Px(0.0), "紧凑控件不应继承文本框最小高度");
        assert_eq!(style.padding.left, Length::Px(0.0), "紧凑控件不应继承文本框内边距");
    }
}
