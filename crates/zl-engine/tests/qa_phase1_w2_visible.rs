//! W2 静态输入框可见区域夹具（T04-B1 / D-218）。
//!
//! 不依赖脚本：直接从静态 HTML 建页，检查文本框的布局盒确有面积。

use zl_engine::{Page, Viewport};
use zl_text::BitmapFont;

#[test]
fn 静态文本输入框生成非空布局盒() {
    let html = r#"<html><body><form><input type="text" id="q" placeholder="Search"></form></body></html>"#;
    let page = Page::load(html.as_bytes(), Viewport { width: 800.0, height: 600.0 }, &BitmapFont);
    let input = page
        .dom()
        .descendants(page.dom().document())
        .find(|&node| page.dom().element(node).is_some_and(|el| el.id() == Some("q")))
        .expect("夹具里应有输入框");
    let fragment = page
        .layout()
        .fragments()
        .into_iter()
        .find(|fragment| fragment.node == Some(input))
        .expect("输入框应生成布局片段");
    assert!(fragment.rect.width >= 100.0, "输入框可见宽度不足：{:?}", fragment.rect);
    assert!(fragment.rect.height >= 20.0, "输入框可见高度不足：{:?}", fragment.rect);
}
