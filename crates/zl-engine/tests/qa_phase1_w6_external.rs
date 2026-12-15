//! W6 外链 CSS 视口感知夹具（T04-B4 / D-219）。
//!
//! 只有 `<link rel=stylesheet>` 的外链样式进入视口感知入口；内联 `<style>`
//! 与本地 PNG 固定夹具仍走既有解析，不产生视觉漂移。

use zl_css::Display;
use zl_engine::{StyledDocument, Viewport};
use zl_geom::Color;

const HTML: &str = r#"
<html><head><link rel="stylesheet" href="site.css"></head><body>
<nav><a id="nav" href="/install">安装</a><a href="/docs">文档</a></nav>
<main id="body">正文内容</main>
</body></html>
"#;

const CSS: &str = "
nav a { display: block }
@media (min-width: 768px) {
  nav a { display: inline-block }
  #body { color: red }
}
";

fn load(width: f32) -> StyledDocument {
    StyledDocument::load_with_css(
        HTML.as_bytes(),
        Viewport { width, height: 700.0 },
        &|href| (href == "site.css").then(|| CSS.to_string()),
    )
}

fn style_of(doc: &StyledDocument, id: &str) -> zl_css::Style {
    let node = doc
        .dom()
        .descendants(doc.dom().document())
        .find(|&node| doc.dom().id(node) == Some(id))
        .expect("夹具节点");
    doc.styles().get(node).copied().expect("应有计算样式")
}

#[test]
fn 宽视口外链媒体查询使导航横排且正文可见() {
    let doc = load(1024.0);
    assert_eq!(style_of(&doc, "nav").display, Display::InlineBlock, "导航应横向排布");
    assert_eq!(style_of(&doc, "body").color, Color::rgb8(255, 0, 0), "正文媒体规则生效");
    assert_ne!(style_of(&doc, "body").display, Display::None, "正文必须可见");
}

#[test]
fn 窄视口外链媒体查询不生效() {
    let doc = load(600.0);
    assert_eq!(style_of(&doc, "nav").display, Display::Block, "窄视口保持纵向排列");
    assert_eq!(style_of(&doc, "body").color, Color::BLACK, "宽屏媒体规则不应生效");
}
