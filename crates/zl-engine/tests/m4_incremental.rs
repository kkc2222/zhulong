//! 工程师侧第一层自证：D01–D04 增量结果与独立全量路径逐字节一致。
//!
//! 裁判是 `Page::from_dom`：它直接走 `compute_styles` + `layout_viewport` 全量路径，
//! 不经过任何增量逻辑。QA 另有独立 oracle（`qa_m4_incremental.rs`），本文件不替代它。

use zl_dom::{Element, NodeKind};
use zl_engine::{Page, Viewport};
use zl_geom::{Color, Rect};
use zl_paint::{Canvas, paint_tree_region};
use zl_text::{BitmapFont, PixelSink};

const VIEWPORT: Viewport = Viewport { width: 900.0, height: 1200.0 };

const PAGES: [(&str, &str); 10] = [
    ("index", include_str!("../../../examples/index.html")),
    ("demo", include_str!("../../../examples/demo.html")),
    ("hello", include_str!("../../../examples/hello.html")),
    ("cjk", include_str!("../../../examples/cjk.html")),
    ("m2-margin", include_str!("../../../examples/m2-margin.html")),
    ("m2-position", include_str!("../../../examples/m2-position.html")),
    ("m2-float", include_str!("../../../examples/m2-float.html")),
    ("m2-flex", include_str!("../../../examples/m2-flex.html")),
    ("m2-overflow", include_str!("../../../examples/m2-overflow.html")),
    ("m2-inline", include_str!("../../../examples/m2-inline.html")),
];

/// 四类扰动：文本、属性、插入、删除。
#[derive(Debug, Clone, Copy)]
enum Edit {
    Text,
    Attr,
    Insert,
    Detach,
}

/// 应用扰动；不碰 `<style>` 元素，避免样式表集合变化影响对照基准。
fn mutate(page: &mut Page, edit: Edit) {
    let dom = page.dom_mut();
    let doc = dom.document();
    match edit {
        Edit::Text => {
            let id = dom
                .descendants(doc)
                .find(|&n| dom.text(n).is_some_and(|t| !t.trim().is_empty()))
                .expect("页面里应有文本");
            let text = format!("{}（M4）", dom.text(id).unwrap());
            assert!(dom.set_text(id, text));
        }
        Edit::Attr => {
            let id = dom
                .descendants(doc)
                .find(|&n| dom.element(n).is_some_and(|e| e.has_class("x") || e.attr("style").is_some() || e.has_class("a")))
                .or_else(|| dom.descendants(doc).find(|&n| dom.element(n).is_some() && dom.tag(n) != Some("style")))
                .expect("页面里应有元素");
            assert!(dom.set_attr(id, "class", "m4-changed".into()));
        }
        Edit::Insert => {
            let id = dom.alloc(NodeKind::Element(Element {
                tag: "div".into(),
                attrs: vec![("style".into(), "height:12px;background:rgb(1, 2, 3)".into())],
            }));
            let parent = dom
                .descendants(doc)
                .find(|&n| dom.tag(n) == Some("body"))
                .unwrap_or(doc);
            dom.append(parent, id);
        }
        Edit::Detach => {
            // 只摘正文里的普通元素：摘掉 <head> 会让对照 Page::from_dom 重新收集不到样式表。
            let safe = ["div", "p", "span", "a", "h1", "h2", "h3", "li", "section", "b", "i", "em", "strong"];
            let id = dom
                .descendants(doc)
                .find(|&n| dom.tag(n).is_some_and(|t| safe.contains(&t)) && dom.parent(n).is_some())
                .expect("页面里应有可摘的正文元素");
            dom.detach(id);
        }
    }
}

/// 用增量路径重绘到画布，并与全量 `Page::from_dom` 的快照逐字节比较。
fn check_page(name: &str, html: &str, edit: Edit) {
    let mut page = Page::load(html.as_bytes(), VIEWPORT, &BitmapFont);
    // 上一帧的完整画布。
    let old = page.snapshot(&BitmapFont);
    mutate(&mut page, edit);
    let dirty = page.relayout_dirty(&BitmapFont);

    // 独立全量裁判：同一份变更后的 DOM，重新走 from_dom 的全量流水线。
    let reference = Page::from_dom(page.dom().clone(), VIEWPORT, &BitmapFont);
    assert_eq!(page.layout().dump(), reference.layout().dump(), "{name} / {edit:?} 布局不一致");
    assert_eq!(page.layout().content_width, reference.layout().content_width, "{name} / {edit:?}");
    assert_eq!(page.layout().content_height, reference.layout().content_height, "{name} / {edit:?}");
    for id in 0..page.dom().len() {
        let node = zl_dom::NodeId(id as u32);
        assert_eq!(
            page.styles().get(node).copied(),
            reference.styles().get(node).copied(),
            "{name} / {edit:?} 节点 {node:?} 样式不一致",
        );
    }

    let (w, h) = reference.content_size();
    let mut canvas = Canvas::new(w.ceil().max(1.0) as usize, h.ceil().max(1.0) as usize);
    canvas.fill(Color::WHITE);
    canvas.blit_canvas(&old, 0, 0);
    if dirty.width > 0.0 && dirty.height > 0.0 {
        let bg = page.canvas_background(Color::WHITE);
        canvas.fill_rect(dirty.x, dirty.y, dirty.width, dirty.height, bg);
        paint_tree_region(page.layout(), &BitmapFont, &mut canvas, (0.0, 0.0), dirty);
    }
    let expected = reference.snapshot(&BitmapFont).rgba8();
    let actual = canvas.rgba8();
    if actual != expected {
        let first = actual.iter().zip(expected.iter()).position(|(a, b)| a != b).unwrap_or(0);
        panic!(
            "{name} / {edit:?} 像素不一致：首处字节 {first}，像素 ({}, {})：增量={:?} 全量={:?}，脏区={dirty:?}",
            (first / 4) % canvas.width(),
            (first / 4) / canvas.width(),
            &actual[first..(first + 4).min(actual.len())],
            &expected[first..(first + 4).min(expected.len())],
        );
    }
}

#[test]
fn b10_pages_four_edits_match_full_pipeline() {
    for (name, html) in PAGES {
        for edit in [Edit::Text, Edit::Attr, Edit::Insert, Edit::Detach] {
            check_page(name, html, edit);
        }
    }
}

#[test]
fn revision_fast_path_and_stylesheet_reload() {
    let html = "<html style='background:#eee'><div style='height:30px;background:red'>abc</div><div style='height:30px;background:blue'>def</div></html>";
    let mut page = Page::load(html.as_bytes(), VIEWPORT, &BitmapFont);
    // from_dom 末尾已经写入 last_revision：没有改动时完全跳过。
    assert_eq!(page.relayout_dirty(&BitmapFont), Rect::ZERO);

    let before = page.dom().clone();
    let id = before
        .descendants(before.document())
        .find(|&n| before.text(n) == Some("abc"))
        .unwrap();
    page.dom_mut().set_text(id, "快路径测试".into());
    let dirty = page.relayout_dirty(&BitmapFont);
    assert!(dirty.width > 0.0 && dirty.height > 0.0, "有改动时应给出脏区");
    assert_eq!(page.relayout_dirty(&BitmapFont), Rect::ZERO, "revision 未变时跳过");

    page.reload_stylesheets();
    let again = page.relayout_dirty(&BitmapFont);
    assert!(again.width > 0.0, "样式表变化不允许走空转快路径");
}

#[test]
fn set_scroll_integer_and_subpixel_match_full_paint() {
    let html = "<html style='background:#eee'><div style='width:100px;height:60px;background:rgb(255,0,0)'>文本</div><div style='width:100px;height:60px;background:rgb(0,0,255)'>尾部</div></html>";
    let viewport = Viewport { width: 50.0, height: 80.0 };
    let page = Page::load(html.as_bytes(), viewport, &BitmapFont);

    // content_width 取视口宽，横向滚动本就被 clamp 成 0，因此只测纵向整数偏移。
    for &(sx, sy) in &[(0.0_f32, 40.0_f32), (0.0, 20.0)] {
        let mut incremental = Canvas::new(50, 80);
        page.paint(&mut incremental, (0.0, 0.0), &BitmapFont, Color::WHITE);
        let painted = page.set_scroll(&mut incremental, (sx, sy), (0.0, 0.0), &BitmapFont, Color::WHITE);
        assert!(painted.width > 0.0 && painted.height > 0.0);
        let mut full = Canvas::new(50, 80);
        page.paint(&mut full, (sx, sy), &BitmapFont, Color::WHITE);
        assert_eq!(incremental.rgba8(), full.rgba8(), "整数滚动 {sx},{sy} 与全量不一致");
    }

    // 亚像素滚动：退化为全量 paint，像素仍须一致。
    let mut incremental = Canvas::new(50, 80);
    page.paint(&mut incremental, (0.0, 0.0), &BitmapFont, Color::WHITE);
    let painted = page.set_scroll(&mut incremental, (0.0, 20.5), (0.0, 0.0), &BitmapFont, Color::WHITE);
    let mut full = Canvas::new(50, 80);
    page.paint(&mut full, (0.0, 20.5), &BitmapFont, Color::WHITE);
    assert_eq!(painted, Rect::new(0.0, 0.0, 50.0, 80.0));
    let (a, b) = (incremental.rgba8(), full.rgba8());
    if let Some(i) = a.iter().zip(b.iter()).position(|(x, y)| x != y) {
        panic!("亚像素首处差异 ({}, {}): {:?} vs {:?}", (i / 4) % 50, (i / 4) / 50, &a[i..i + 4], &b[i..i + 4]);
    }
}

#[test]
fn orphan_alloc_without_append_does_not_panic() {
    // QA BUG-1 回归：孤儿槽位 id == prev.len()，diff 时不能裸取旧树 parent。
    let mut page = Page::load(PAGES[0].1.as_bytes(), Viewport { width: 400.0, height: 600.0 }, &BitmapFont);
    let kind = page.dom().get(page.dom().document()).kind.clone();
    page.dom_mut().alloc(kind);
    let _ = page.relayout_dirty(&BitmapFont);
    // 增量路径必须与同 DOM 的全量路径一致。
    let reference = Page::from_dom(page.dom().clone(), Viewport { width: 400.0, height: 600.0 }, &BitmapFont);
    assert_eq!(page.layout().dump(), reference.layout().dump());
}

#[test]
fn set_scroll_fixed_ghost_matches_full_paint() {
    // QA BUG-2 回归：fixed 元素在滚动后既不能被平移走，也不能留下鬼影。
    let html = "<html style='background:#eef3f7'><div style='height:200px;background:#faf0ca'>正文</div><div style='position:fixed;left:6px;top:6px;width:40px;height:18px;background:#e74c3c'>固定</div></html>";
    let viewport = Viewport { width: 120.0, height: 90.0 };
    let page = Page::load(html.as_bytes(), viewport, &BitmapFont);
    for scroll_y in [24.0_f32, 41.0, 60.0] {
        let mut incremental = Canvas::new(120, 90);
        page.paint(&mut incremental, (0.0, 0.0), &BitmapFont, Color::WHITE);
        page.set_scroll(&mut incremental, (0.0, scroll_y), (0.0, 0.0), &BitmapFont, Color::WHITE);
        let mut full = Canvas::new(120, 90);
        page.paint(&mut full, (0.0, scroll_y), &BitmapFont, Color::WHITE);
        let (a, b) = (incremental.rgba8(), full.rgba8());
        if let Some(i) = a.iter().zip(b.iter()).position(|(x, y)| x != y) {
            panic!("fixed 滚动 {scroll_y} 首处差异 ({}, {}): {:?} vs {:?}", (i / 4) % 120, (i / 4) / 120, &a[i..i + 4], &b[i..i + 4]);
        }
    }
}

#[test]
fn set_scroll_fixed_and_overflow_match_full_paint() {
    let html = r#"
        <html style='background:#eee'>
        <div style='height:60px;background:rgb(255,0,0)'>甲</div>
        <div style='height:60px;background:rgb(0,255,0)'>乙</div>
        <div style='position:fixed;left:10px;top:10px;width:40px;height:20px;background:rgb(0,0,255)'>固定</div>
        <div style='height:60px;overflow:hidden;width:60px;background:white'><div style='height:100px;background:rgb(255,0,255)'>裁剪</div></div>
        </html>
    "#;
    let viewport = Viewport { width: 200.0, height: 80.0 };
    let page = Page::load(html.as_bytes(), viewport, &BitmapFont);
    for (sx, sy) in [(0.0_f32, 35.0_f32), (0.0, 50.0)] {
        let mut incremental = Canvas::new(200, 80);
        page.paint(&mut incremental, (0.0, 0.0), &BitmapFont, Color::WHITE);
        page.set_scroll(&mut incremental, (sx, sy), (0.0, 0.0), &BitmapFont, Color::WHITE);
        let mut full = Canvas::new(200, 80);
        page.paint(&mut full, (sx, sy), &BitmapFont, Color::WHITE);
        assert_eq!(incremental.rgba8(), full.rgba8(), "fixed/overflow 滚动 {sx},{sy} 与全量不一致");
    }
}
