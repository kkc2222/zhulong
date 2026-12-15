//! W6 简单宽度媒体查询夹具（T04-B4 / D-219）。
//!
//! 只处理 `min-width` / `max-width`；复杂 `@media` 仍按既有口径跳过。
//! 本地夹具不进入任何已经存档的 PNG 基线。

use zl_css::{compute_styles, parse_stylesheet, parse_stylesheet_for_viewport, Display};
use zl_geom::Color;
use zl_html::parse;

const HTML: &str = "<html><body><nav><a id=nav href='/install'>安装</a></nav><main id=body>正文</main></body></html>";

const CSS: &str = "
nav a { display: block }
@media (min-width: 768px) {
  nav a { display: inline-block }
  #body { color: red }
}
@media (max-width: 400px) { #body { display: none } }
@media (min-width: 768px) and (orientation: landscape) { #body { color: blue } }
";

fn styles(css: &str, width: f32) -> zl_css::StyleTree {
    let dom = parse(HTML.as_bytes());
    let sheet = parse_stylesheet_for_viewport(css, width);
    compute_styles(&dom, std::slice::from_ref(&sheet), width, 700.0)
}

fn style_of(tree: &zl_css::StyleTree, id: &str) -> zl_css::Style {
    let dom = parse(HTML.as_bytes());
    let node = dom.descendants(dom.document()).find(|&n| dom.id(n) == Some(id)).expect("夹具节点");
    tree.get(node).copied().expect("应有计算样式")
}

#[test]
fn 宽视口纳入_min_width_规则且跳过复杂条件() {
    let tree = styles(CSS, 1024.0);
    assert_eq!(style_of(&tree, "nav").display, Display::InlineBlock, "导航应水平排布");
    assert_eq!(style_of(&tree, "body").color, Color::rgb8(255, 0, 0), "简单媒体块生效");
    assert_ne!(style_of(&tree, "body").color, Color::rgb8(0, 0, 255), "复杂 @media 仍跳过");
    assert_eq!(style_of(&tree, "body").display, Display::Block, "max-width 不命中不得生效");
}

#[test]
fn 窄视口不纳入_min_width_且可命中_max_width() {
    let wide = styles(CSS, 1024.0);
    assert_eq!(style_of(&wide, "nav").display, Display::InlineBlock);
    let narrow = styles(CSS, 360.0);
    assert_eq!(style_of(&narrow, "nav").display, Display::Block, "窄视口保持原有纵向排列");
    assert_eq!(style_of(&narrow, "body").display, Display::None, "max-width 块应生效");
}

#[test]
fn 既有_parse_stylesheet_仍跳过全部_media() {
    let dom = parse(HTML.as_bytes());
    let sheet = parse_stylesheet(CSS);
    let tree = compute_styles(&dom, std::slice::from_ref(&sheet), 1024.0, 700.0);
    let node = dom.descendants(dom.document()).find(|&n| dom.id(n) == Some("nav")).expect("夹具节点");
    assert_eq!(tree.get(node).map(|style| style.display), Some(Display::Block), "既有入口零改");
}
