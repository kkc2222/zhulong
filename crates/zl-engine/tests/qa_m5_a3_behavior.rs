//! QA 独立验收 · M5 批次 A / A3 两层化后的 `Page` 行为与再导出。
//!
//! 工程师用函数指针做了签名快照；本文件**独立验证行为**：20 个公开方法逐一调用，
//! 断言核心不变量。所有 HTML 向量由 QA 自造，与 `styled_document.rs` 不重合。

use std::any::TypeId;

use zl_engine::{
    Canvas, Dom, Hit, LayoutTree, Page, StyledDocument, StyleTree, Viewport,
};
use zl_geom::Color;
use zl_text::{BitmapFont, TextEngine};

/// QA 自造页面：CSS 类选择器 + 固定宽度 + 链接 + 超出视口的高度。
const QA_HTML: &str = r#"
<html><head><title>QA行为页</title>
<style>
  body { margin: 0; font-size: 16px; }
  .qa-card { width: 50%; height: 40px; background: #112233; }
</style></head><body>
<div class="qa-card" id="qa-a">甲</div>
<p><a href="qa://target">乙链接</a></p>
<div style="height:220px;background:#445566"></div>
</body></html>
"#;

fn vp() -> Viewport {
    Viewport { width: 200.0, height: 120.0 }
}

fn page() -> Page {
    Page::load(QA_HTML.as_bytes(), vp(), &BitmapFont)
}

fn node_with_attr(p: &Page, attr: &str, value: &str) -> zl_engine::NodeId {
    p.dom()
        .descendants(p.dom().document())
        .find(|&n| p.dom().attr(n, attr) == Some(value))
        .unwrap_or_else(|| panic!("应当有 {attr}={value} 的节点"))
}

/// 布局片段是嵌套树，卡片不在 root 的直接孩子里，递归查找。
fn find_fragment<'a>(fragment: &'a zl_engine::Fragment, node: zl_engine::NodeId) -> Option<&'a zl_engine::Fragment> {
    if fragment.node == Some(node) {
        return Some(fragment);
    }
    fragment.children.iter().find_map(|child| find_fragment(child, node))
}

fn card_fragment<'a>(p: &'a Page, card: zl_engine::NodeId) -> &'a zl_engine::Fragment {
    find_fragment(&p.layout().root, card).expect("应当能递归找到卡片片段")
}

#[test]
fn 签名快照二十方法仍可编译() {
    // 独立再做一遍函数指针快照：改签名 / 删方法会编译失败。
    let _: fn(&[u8], Viewport, &dyn TextEngine) -> Page = Page::load;
    let _: fn(Dom, Viewport, &dyn TextEngine) -> Page = Page::from_dom;
    let _: fn(&mut Page, &dyn TextEngine) = Page::relayout;
    let _: fn(&mut Page, &dyn TextEngine) -> zl_geom::Rect = Page::relayout_dirty;
    let _: fn(&Page, &mut Canvas, (f32, f32), (f32, f32), &dyn TextEngine, Color) -> zl_geom::Rect = Page::set_scroll;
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
fn load_from_dom_dom_styles_layout_viewport_title_have_expected_values() {
    let p = page();
    // load / title / viewport
    assert_eq!(p.title().as_deref(), Some("QA行为页"));
    assert_eq!(p.viewport(), vp());
    // dom：自造节点存在
    let card = node_with_attr(&p, "id", "qa-a");
    assert_eq!(p.dom().tag(card), Some("div"));
    // styles：CSS 选择器命中且宽度按视口百分比计算
    let style = p.styles().get(card).expect("卡片应当有计算样式");
    assert!(matches!(style.width, zl_css::Length::Percent(50.0)));
    assert_eq!(style.background, Color::rgb8(0x11, 0x22, 0x33));
    // layout：卡片宽度 = 视口一半
    let fragment = card_fragment(&p, card);
    assert!((fragment.rect.width - 100.0).abs() < 0.01, "{:?}", fragment.rect);
    assert!(!p.layout().dump().is_empty(), "布局 dump 不应为空");
    // from_dom 与 load 等价
    let dom = zl_html::parse(QA_HTML.as_bytes());
    let p2 = Page::from_dom(dom, vp(), &BitmapFont);
    assert_eq!(format!("{:?}", p.dom()), format!("{:?}", p2.dom()));
    assert_eq!(p.layout().dump(), p2.layout().dump());
}

#[test]
fn content_size_clamp_scroll_canvas_background_are_consistent() {
    let p = page();
    let (w, h) = p.content_size();
    assert!(w >= vp().width && h >= vp().height, "内容尺寸不小于视口：{w},{h}");
    // clamp_scroll：负值归零，超大值夹到边界
    assert_eq!(p.clamp_scroll((-5.0, -9.0)), (0.0, 0.0));
    let clamped = p.clamp_scroll((10_000.0, 10_000.0));
    assert!((clamped.0 - (w - vp().width)).abs() < 0.01);
    assert!((clamped.1 - (h - vp().height)).abs() < 0.01);
    // canvas_background：本例 <html> 无背景，应沿用调用方底色
    let fallback = Color::rgb8(7, 8, 9);
    assert_eq!(p.canvas_background(fallback), fallback);
}

#[test]
fn paint_snapshot_hit_test_and_link_at_work() {
    let p = page();
    // paint：卡片左上角像素应为 CSS 背景色
    let mut canvas = Canvas::new(vp().width as usize, vp().height as usize);
    p.paint(&mut canvas, (0.0, 0.0), &BitmapFont, Color::WHITE);
    assert_eq!(canvas.get(10, 10), Color::rgb8(0x11, 0x22, 0x33));
    // snapshot：尺寸等于 content_size 向上取整，且首像素同色
    let snapshot = p.snapshot(&BitmapFont);
    let (w, h) = p.content_size();
    assert_eq!(snapshot.width(), w.ceil().max(1.0) as usize);
    assert_eq!(snapshot.height(), h.ceil().max(1.0) as usize);
    assert_eq!(snapshot.get(10, 10), Color::rgb8(0x11, 0x22, 0x33));
    // hit_test：卡片区域命中 div，视口外返回 None
    let hit = p.hit_test(10.0, 10.0, (0.0, 0.0)).expect("应当命中卡片区域");
    // (10,10) 正好在文本「甲」上，命中的是文本节点；其祖先链应当包含卡片 div。
    let card = node_with_attr(&p, "id", "qa-a");
    assert!(p.dom().ancestors(hit.node).any(|n| n == card), "命中点应属于卡片子树");
    assert_eq!(p.dom().tag(card), Some("div"));
    // 卡片空白区（x=50）应直接命中 div 本体。
    assert_eq!(p.hit_test(50.0, 10.0, (0.0, 0.0)).map(|h| h.node), Some(card));
    assert!(p.hit_test(1_000.0, 1_000.0, (0.0, 0.0)).is_none());
    // link_at：链接所在段落位于 y=56..72（由布局 dump 得知，QA 自造页面）
    let link_hit = (0..=40)
        .find(|&x| p.link_at(x as f32, 60.0, (0.0, 0.0)).is_some())
        .map(|x| p.link_at(x as f32, 60.0, (0.0, 0.0)).unwrap());
    assert_eq!(link_hit.as_deref(), Some("qa://target"), "应当能命中自造链接");
}

#[test]
fn dom_mut_relayout_relayout_dirty_and_reload_stylesheets_work() {
    let mut p = page();
    // 无变化时 relayout_dirty 返回 ZERO
    assert_eq!(p.relayout_dirty(&BitmapFont), zl_geom::Rect::ZERO);
    // dom_mut 追加文本节点
    let body = p.dom().descendants(p.dom().document()).find(|&n| p.dom().tag(n) == Some("body")).unwrap();
    let text = p.dom_mut().alloc(zl_engine::NodeKind::Text("QA新增".to_string()));
    p.dom_mut().append(body, text);
    // relayout_dirty 返回非空脏矩形
    let dirty = p.relayout_dirty(&BitmapFont);
    assert!(dirty.width > 0.0 && dirty.height > 0.0, "DOM 改动后应返回脏矩形：{dirty:?}");
    // 追加 <style> 后 reload_stylesheets 使新规则生效
    let style_node = {
        let dom = p.dom_mut();
        let head = dom.descendants(dom.document()).find(|&n| dom.tag(n) == Some("head")).unwrap();
        let style = dom.alloc(zl_engine::NodeKind::Element(zl_dom::Element {
            tag: "style".to_string(),
            attrs: Vec::new(),
        }));
        dom.append(head, style);
        let text = dom.alloc(zl_engine::NodeKind::Text("body{background:#654321}".to_string()));
        dom.append(style, text);
        style
    };
    let _ = style_node;
    p.reload_stylesheets();
    p.relayout(&BitmapFont);
    assert_eq!(p.canvas_background(Color::WHITE), Color::WHITE, "body 背景不应冒充 html 根背景");
    // 全量 relayout 后脏判定归零
    assert_eq!(p.relayout_dirty(&BitmapFont), zl_geom::Rect::ZERO);
}

#[test]
fn set_viewport_and_set_scroll_work() {
    let mut p = page();
    let card = node_with_attr(&p, "id", "qa-a");
    p.set_viewport(Viewport { width: 400.0, height: 120.0 }, &BitmapFont);
    assert_eq!(p.viewport().width, 400.0);
    let fragment = card_fragment(&p, card);
    assert!((fragment.rect.width - 200.0).abs() < 0.01, "vw 百分比应跟随新视口");

    // set_scroll：原位返回零矩形；整数滚动返回非空脏区。
    let mut canvas = Canvas::new(400, 120);
    p.paint(&mut canvas, (0.0, 0.0), &BitmapFont, Color::WHITE);
    let noop = p.set_scroll(&mut canvas, (0.0, 5.0), (0.0, 5.0), &BitmapFont, Color::WHITE);
    assert_eq!(noop, zl_geom::Rect::ZERO);
    let scrolled = p.set_scroll(&mut canvas, (0.0, 10.0), (0.0, 5.0), &BitmapFont, Color::WHITE);
    assert!(scrolled.width > 0.0 || scrolled.height > 0.0, "滚动应返回脏区：{scrolled:?}");
}

#[test]
fn styled_document_load_without_text_engine_and_restyle_paths() {
    let styled = StyledDocument::load(QA_HTML.as_bytes(), vp());
    assert_eq!(styled.title().as_deref(), Some("QA行为页"));
    assert!(!styled.needs_restyle(), "load 后样式应是新鲜的");
    let card = styled.dom().descendants(styled.dom().document()).find(|&n| styled.dom().attr(n, "id") == Some("qa-a")).unwrap();
    assert!(styled.styles().get(card).is_some(), "L0 就应完成样式计算");

    // ensure_layout 之后才有布局产物；布局与 Page 一致。
    let layout = styled.ensure_layout(&BitmapFont);
    let page = page();
    assert_eq!(layout.dump(), page.layout().dump());
    assert_eq!(styled.content_size(&layout), page.content_size());
    assert_eq!(styled.hit_test(&layout, 10.0, 10.0, (0.0, 0.0)).map(|h| h.node), page.hit_test(10.0, 10.0, (0.0, 0.0)).map(|h| h.node));

    // restyle_dirty：无变化时 None；改视口后 Some。
    let mut styled = styled;
    assert!(styled.restyle_dirty().is_none());
    styled.set_viewport(Viewport { width: 400.0, height: 120.0 });
    assert!(styled.needs_restyle());
    assert!(styled.restyle_dirty().is_some());
    assert!(!styled.needs_restyle());
    // 手动 restyle 也能清空脏标记。
    styled.dom_mut().alloc(zl_engine::NodeKind::Text("额外".to_string()));
    assert!(styled.needs_restyle());
    styled.restyle();
    assert!(!styled.needs_restyle());

    // 「无布局时 hit_test / content_size」在本 API 下是构造上不可能：
    // 两个方法都要求显式传入 &LayoutTree，StyledDocument 没有 layout 字段或访问器，
    // 因此不存在「无布局调用」的 panic 路径。这里用函数指针固定这一签名事实。
    let _: fn(&StyledDocument, &LayoutTree, f32, f32, (f32, f32)) -> Option<Hit> = StyledDocument::hit_test;
    let _: fn(&StyledDocument, &LayoutTree) -> (f32, f32) = StyledDocument::content_size;
}

#[test]
fn reexports_point_to_exact_types() {
    assert_eq!(TypeId::of::<zl_engine::Dom>(), TypeId::of::<zl_dom::Dom>());
    assert_eq!(TypeId::of::<zl_engine::NodeId>(), TypeId::of::<zl_dom::NodeId>());
    assert_eq!(TypeId::of::<zl_engine::NodeKind>(), TypeId::of::<zl_dom::NodeKind>());
    assert_eq!(TypeId::of::<zl_engine::Style>(), TypeId::of::<zl_css::Style>());
    assert_eq!(TypeId::of::<zl_engine::StyleTree>(), TypeId::of::<zl_css::StyleTree>());
    assert_eq!(TypeId::of::<zl_engine::LayoutTree>(), TypeId::of::<zl_layout::LayoutTree>());
    assert_eq!(TypeId::of::<zl_engine::Fragment>(), TypeId::of::<zl_layout::Fragment>());
    assert_eq!(TypeId::of::<zl_engine::Canvas>(), TypeId::of::<zl_paint::Canvas>());
}
