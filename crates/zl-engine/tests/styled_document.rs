//! E05 验收：样式层独立可用、`Page` 二十方法签名不变、两条路径像素一致。

use zl_engine::{
    Canvas, Dom, Fragment, Hit, LayoutTree, Page, StyledDocument, StyleTree, Viewport,
};
use zl_geom::Color;
use zl_text::{BitmapFont, TextEngine};

const HTML: &str = r#"
    <title>L0 文档</title>
    <style>body { margin: 0 } .box { width: 50%; height: 32px; background: #dddddd }</style>
    <div class="box">烛龙</div>
    <p>语义快照</p>
"#;

fn viewport() -> Viewport {
    Viewport { width: 320.0, height: 240.0 }
}

#[test]
fn 样式文档加载不需要文本引擎() {
    // 调用点只传 HTML 与视口：这里没有第三个参数，编译期即锁住 E05 ①。
    let styled = StyledDocument::load(HTML.as_bytes(), viewport());
    assert_eq!(styled.title().as_deref(), Some("L0 文档"));
    assert!(styled.styles().get(styled.dom().document()).is_none());
}

#[test]
fn 样式文档的_dom_与_page_逐字节一致() {
    let styled = StyledDocument::load(HTML.as_bytes(), viewport());
    let page = Page::load(HTML.as_bytes(), viewport(), &BitmapFont);
    assert_eq!(format!("{:?}", styled.dom()), format!("{:?}", page.dom()));
}

#[test]
fn 样式文档的布局与_page_的布局一致() {
    let styled = StyledDocument::load(HTML.as_bytes(), viewport());
    let layout = styled.ensure_layout(&BitmapFont);
    let page = Page::load(HTML.as_bytes(), viewport(), &BitmapFont);
    assert_eq!(layout.dump(), page.layout().dump());
    assert_eq!(styled.content_size(&layout), page.content_size());
}

#[test]
fn 两条路径画出的_png_逐字节相同() {
    let styled = StyledDocument::load(HTML.as_bytes(), viewport());
    let layout = styled.ensure_layout(&BitmapFont);
    let mut from_styled = Canvas::new(320, 240);
    styled.paint(&layout, &mut from_styled, (0.0, 0.0), &BitmapFont, Color::WHITE);

    let page = Page::load(HTML.as_bytes(), viewport(), &BitmapFont);
    let mut from_page = Canvas::new(320, 240);
    page.paint(&mut from_page, (0.0, 0.0), &BitmapFont, Color::WHITE);

    assert_eq!(from_styled.to_png(), from_page.to_png());
}

#[test]
fn 两条路径的命中结果一致() {
    let styled = StyledDocument::load(HTML.as_bytes(), viewport());
    let layout = styled.ensure_layout(&BitmapFont);
    let page = Page::load(HTML.as_bytes(), viewport(), &BitmapFont);
    for (x, y) in [(10.0, 10.0), (160.0, 10.0), (10.0, 60.0)] {
        let left = styled.hit_test(&layout, x, y, (0.0, 0.0)).map(|hit: Hit| hit.node);
        let right = page.hit_test(x, y, (0.0, 0.0)).map(|hit| hit.node);
        assert_eq!(left, right, "命中结果在 ({x}, {y}) 处应一致");
    }
}

#[test]
fn 改_dom_后样式层可独立重算() {
    let mut styled = StyledDocument::load(HTML.as_bytes(), viewport());
    let document = styled.dom_mut();
    let text = document.alloc(zl_dom::NodeKind::Text("新增".to_string()));
    let root = document.document();
    document.append(root, text);
    assert!(styled.needs_restyle());
    styled.restyle();
    assert!(!styled.needs_restyle());
    let layout = styled.ensure_layout(&BitmapFont);
    assert!(!layout.fragments().is_empty());
}

#[test]
fn page_二十个公开方法签名快照() {
    // 编译期断言：任何删除、改名或改签名都会让本测试无法编译。
    let _: fn(&[u8], Viewport, &dyn TextEngine) -> Page = Page::load;
    let _: fn(Dom, Viewport, &dyn TextEngine) -> Page = Page::from_dom;
    let _: fn(&mut Page, &dyn TextEngine) = Page::relayout;
    let _: fn(&mut Page, &dyn TextEngine) -> zl_geom::Rect = Page::relayout_dirty;
    let _: fn(
        &Page,
        &mut Canvas,
        (f32, f32),
        (f32, f32),
        &dyn TextEngine,
        Color,
    ) -> zl_geom::Rect = Page::set_scroll;
    let _: fn(&mut Page, Viewport, &dyn TextEngine) = Page::set_viewport;
    let _: fn(&Page) -> &Dom = Page::dom;
    let _: fn(&mut Page) -> &mut Dom = Page::dom_mut;
    let _: fn(&mut Page) = Page::reload_stylesheets;
    let _: fn(&Page) -> &StyleTree = Page::styles;
    let _: fn(&Page) -> &LayoutTree = Page::layout;
    let _: fn(&Page) -> Viewport = Page::viewport;
    let _: fn(&Page) -> Option<String> = Page::title;
    let _: fn(&Page) -> (f32, f32) = Page::content_size;
    let _: fn(&Page, (f32, f32)) -> (f32, f32) = Page::clamp_scroll;
    let _: fn(&Page, &mut Canvas, (f32, f32), &dyn TextEngine, Color) = Page::paint;
    let _: fn(&Page, Color) -> Color = Page::canvas_background;
    let _: fn(&Page, &dyn TextEngine) -> Canvas = Page::snapshot;
    let _: fn(&Page, f32, f32, (f32, f32)) -> Option<Hit> = Page::hit_test;
    let _: fn(&Page, f32, f32, (f32, f32)) -> Option<String> = Page::link_at;
}

#[test]
fn 产物类型经引擎再导出可用() {
    // 下游只依赖 zl-engine 就能拿到全部快照类型。
    let _: Option<Dom> = None;
    let _: Option<StyleTree> = None;
    let _: Option<LayoutTree> = None;
    let _: Option<Fragment> = None;
    let _: Option<Canvas> = None;
    let _: Option<StyledDocument> = None;
    let _: Option<Hit> = None;
}
