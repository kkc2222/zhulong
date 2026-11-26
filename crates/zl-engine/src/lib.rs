#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! 页面：把解析、样式、布局串成一条不可变的流水线，并提供绘制、滚动与命中测试。
//!
//! 这是嵌入方唯一需要面对的类型：给 [`Page::load`] 一段 HTML 字节和一个视口，之后
//! 所有查询（截图、取布局树、命中测试）都只读。修改 DOM 后调用 [`Page::relayout`]
//! 得到新的样式与布局快照；视口尺寸变化调用 [`Page::set_viewport`]。
//!
//! 每个阶段的结果都可以单独导出（`dom` / `styles` / `layout`），便于把出问题的页面
//! 在任意阶段“冻结”下来排查。

use zl_css::{StyleTree, Stylesheet, compute_styles, parse_stylesheet};
use zl_dom::{Dom, NodeId};
use zl_geom::{Color, Rect};
use zl_html::{element_text, parse};
use zl_layout::{Fragment, FragmentKind, LayoutTree, layout_viewport};
use zl_paint::{Canvas, paint_tree, paint_z};
use zl_text::TextEngine;

/// 视口尺寸（CSS 像素）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Viewport {
    /// 宽。
    pub width: f32,
    /// 高。
    pub height: f32,
}

/// 命中测试结果：命中的元素与其边框盒（文档坐标）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hit {
    /// 元素节点。
    pub node: NodeId,
    /// 边框盒。
    pub rect: Rect,
}

/// 一个已加载的页面。
#[derive(Debug, Clone)]
pub struct Page {
    dom: Dom,
    stylesheets: Vec<Stylesheet>,
    viewport: Viewport,
    styles: StyleTree,
    layout: LayoutTree,
}

impl Page {
    /// 解析 HTML 并完成样式计算与布局。
    pub fn load(html: &[u8], viewport: Viewport, text: &dyn TextEngine) -> Page {
        Page::from_dom(parse(html), viewport, text)
    }

    /// 用已有的 DOM 构建页面。
    pub fn from_dom(dom: Dom, viewport: Viewport, text: &dyn TextEngine) -> Page {
        let stylesheets = author_stylesheets(&dom);
        let mut page = Page { dom, stylesheets, viewport, styles: StyleTree::default(), layout: empty_layout(viewport) };
        page.relayout(text);
        page
    }

    /// 修改 DOM 之后调用：重新计算样式与布局。
    pub fn relayout(&mut self, text: &dyn TextEngine) {
        self.styles = compute_styles(&self.dom, &self.stylesheets, self.viewport.width, self.viewport.height);
        self.layout = layout_viewport(&self.dom, &self.styles, self.viewport.width, self.viewport.height, text);
    }

    /// 改变视口尺寸。宽度变化时级联依赖视口单位（vw）的样式会一起重算。
    pub fn set_viewport(&mut self, viewport: Viewport, text: &dyn TextEngine) {
        self.viewport = viewport;
        self.relayout(text);
    }

    /// DOM 树。
    pub fn dom(&self) -> &Dom {
        &self.dom
    }

    /// 可写 DOM 树；修改后需调用 [`Page::relayout`]。
    /// 新出现的 `<style>` 元素需要调用 [`Page::reload_stylesheets`] 才会生效。
    pub fn dom_mut(&mut self) -> &mut Dom {
        &mut self.dom
    }

    /// 重新收集 `<style>` 元素与行内样式之外的作者样式。
    pub fn reload_stylesheets(&mut self) {
        self.stylesheets = author_stylesheets(&self.dom);
    }

    /// 计算样式表。
    pub fn styles(&self) -> &StyleTree {
        &self.styles
    }

    /// 布局树（文档坐标，原点在文档左上角）。
    pub fn layout(&self) -> &LayoutTree {
        &self.layout
    }

    /// 当前视口。
    pub fn viewport(&self) -> Viewport {
        self.viewport
    }

    /// `<title>` 的文本。
    pub fn title(&self) -> Option<String> {
        self.dom.descendants(self.dom.document()).find(|&n| self.dom.tag(n) == Some("title")).and_then(|n| element_text(&self.dom, n)).map(|t| t.trim().to_string()).filter(|t| !t.is_empty())
    }

    /// 文档内容的总尺寸。
    pub fn content_size(&self) -> (f32, f32) {
        (self.layout.content_width.max(self.viewport.width), self.layout.content_height.max(self.viewport.height))
    }

    /// 把滚动位置限制在文档范围内。
    pub fn clamp_scroll(&self, scroll: (f32, f32)) -> (f32, f32) {
        let (w, h) = self.content_size();
        (clamp(scroll.0, w - self.viewport.width), clamp(scroll.1, h - self.viewport.height))
    }

    /// 把当前视口画到画布上。画布尺寸应等于视口尺寸；`background` 是画布底色，
    /// 但根元素的背景色会像浏览器一样铺满整个画布。
    pub fn paint(&self, canvas: &mut Canvas, scroll: (f32, f32), text: &dyn TextEngine, background: Color) {
        let (dx, dy) = self.clamp_scroll(scroll);
        canvas.fill(self.canvas_background(background));
        paint_tree(&self.layout, text, canvas, (dx, dy));
    }

    /// 画布底色：根元素（`html`）设置了背景时用它，否则用调用方给的底色。
    pub fn canvas_background(&self, fallback: Color) -> Color {
        // 文档根下可能夹着空白文本节点，所以找的是第一个 `html` 元素
        self.dom
            .children(self.dom.document())
            .iter()
            .copied()
            .find(|&n| self.dom.tag(n) == Some("html"))
            .and_then(|n| self.styles.get(n))
            .map_or(fallback, |s| if s.background.is_transparent() { fallback } else { s.background })
    }

    /// 整篇文档的截图（含滚动到视口之外的部分）。
    pub fn snapshot(&self, text: &dyn TextEngine) -> Canvas {
        let (w, h) = self.content_size();
        let mut canvas = Canvas::new(w.ceil().max(1.0) as usize, h.ceil().max(1.0) as usize);
        self.paint(&mut canvas, (0.0, 0.0), text, Color::WHITE);
        canvas
    }

    /// 命中测试：视口坐标 `(x, y)` 处最上层的元素。`scroll` 是当前滚动位置。
    pub fn hit_test(&self, x: f32, y: f32, scroll: (f32, f32)) -> Option<Hit> {
        let (dx, dy) = self.clamp_scroll(scroll);
        // 根片段代表文档本身，不参与命中。dx/dy 是视口相对文档的偏移，
        // 每一层按自己的坐标空间换算；fixed 子树会把它归零（S5）。
        hit(&self.layout.root.children, x, y, -dx, -dy, None)
    }

    /// 视口坐标处链接的 `href`。
    pub fn link_at(&self, x: f32, y: f32, scroll: (f32, f32)) -> Option<String> {
        let hit = self.hit_test(x, y, scroll)?;
        self.dom.ancestors(hit.node).find(|&n| self.dom.tag(n) == Some("a")).and_then(|a| self.dom.attr(a, "href")).map(str::to_string)
    }
}

fn clamp(v: f32, max: f32) -> f32 {
    v.clamp(0.0, max.max(0.0))
}

fn empty_layout(viewport: Viewport) -> LayoutTree {
    let rect = Rect::new(0.0, 0.0, viewport.width, 0.0);
    LayoutTree {
        root: Fragment {
            kind: FragmentKind::Block,
            node: None,
            style: zl_css::Style { display: zl_css::Display::Block, ..zl_css::Style::INITIAL },
            rect,
            margin: zl_geom::Edges::all(0.0),
            padding: zl_geom::Edges::all(0.0),
            border: zl_geom::Edges::all(0.0),
            children: Vec::new(),
            text: String::new(),
            baseline: 0.0,
            clip: None,
            flow_rect: rect,
        },
        content_width: viewport.width,
        content_height: 0.0,
    }
}

/// 收集文档里所有 `<style>` 元素的样式表（按文档顺序）。
fn author_stylesheets(dom: &Dom) -> Vec<Stylesheet> {
    dom.descendants(dom.document())
        .filter(|&n| dom.tag(n) == Some("style"))
        .filter_map(|n| element_text(dom, n))
        .map(|css| parse_stylesheet(&css))
        .collect()
}

/// 命中顺序与 `zl_paint::paint_children` 严格相反：层级降序、同层树序倒序（S10）。
/// `x/y` 是视口坐标，`dx/dy` 是本层「视口 = 文档 + 偏移」的偏移；fixed 子树归零（S5）。
/// 裁剪盒用文档坐标比较，被祖先裁剪挡住的点直接跳过（B07）。
fn hit(children: &[Fragment], x: f32, y: f32, dx: f32, dy: f32, clip: Option<Rect>) -> Option<Hit> {
    let (doc_x, doc_y) = (x - dx, y - dy);
    if let Some(c) = clip {
        if doc_x < c.x || doc_y < c.y || doc_x >= c.right() || doc_y >= c.bottom() {
            return None;
        }
    }
    let mut indices: Vec<usize> = (0..children.len()).collect();
    indices.sort_by_key(|&i| std::cmp::Reverse((paint_z(&children[i]), i as i64)));
    for i in indices {
        let frag = &children[i];
        if frag.style.visibility == zl_css::Visibility::Hidden {
            continue;
        }
        let (ddx, ddy) = if frag.style.position == zl_css::Position::Fixed { (0.0, 0.0) } else { (dx, dy) };
        let (fx, fy) = (x - ddx, y - ddy);
        let nested_clip = match (clip, frag.clip) {
            (Some(a), Some(b)) => Some(intersect_rect(a, b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };
        if let Some(c) = nested_clip {
            if fx < c.x || fy < c.y || fx >= c.right() || fy >= c.bottom() {
                continue;
            }
        }
        if let Some(h) = hit(&frag.children, x, y, ddx, ddy, nested_clip) {
            return Some(h);
        }
        let Some(node) = frag.node else { continue };
        let r = frag.rect;
        if r.width > 0.0 && r.height > 0.0 && fx >= r.x && fx < r.right() && fy >= r.y && fy < r.bottom() {
            return Some(Hit { node, rect: r });
        }
    }
    None
}

/// 两个文档坐标矩形的交集。
fn intersect_rect(a: Rect, b: Rect) -> Rect {
    let x = a.x.max(b.x);
    let y = a.y.max(b.y);
    Rect::new(x, y, (a.right().min(b.right()) - x).max(0.0), (a.bottom().min(b.bottom()) - y).max(0.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use zl_text::BitmapFont;

    const HTML: &str = r#"
        <title>Demo</title>
        <style>
            body { margin: 0; font-size: 20px; }
            .box { width: 50%; height: 40px; background: #eee; }
            #a { background: rgb(255, 0, 0); }
        </style>
        <div class='box' id='a'></div>
        <p style='margin: 0'>Hello <a href='next.html'>link</a></p>
        <div class='box' style='height: 300px'></div>
    "#;

    fn page(w: f32, h: f32) -> Page {
        Page::load(HTML.as_bytes(), Viewport { width: w, height: h }, &BitmapFont)
    }

    #[test]
    fn stylesheets_apply_and_title_is_found() {
        let p = page(400.0, 300.0);
        assert_eq!(p.title().as_deref(), Some("Demo"));
        let a = p.dom().descendants(p.dom().document()).find(|&n| p.dom().attr(n, "id") == Some("a")).unwrap();
        let style = p.styles().get(a).unwrap();
        assert!(matches!(style.width, zl_css::Length::Percent(50.0)));
        assert_eq!(style.background, Color::rgb8(255, 0, 0));
        // width: 50% 解析为视口宽度的一半：400 / 2
        let a_frag = p.layout().root.children.iter().find(|f| f.node == Some(a)).unwrap();
        assert!((a_frag.rect.width - 200.0).abs() < 0.01, "{:?}", a_frag.rect);
    }

    #[test]
    fn resizing_recomputes_viewport_units() {
        let mut p = page(400.0, 300.0);
        let a = p.dom().descendants(p.dom().document()).find(|&n| p.dom().attr(n, "id") == Some("a")).unwrap();
        p.set_viewport(Viewport { width: 600.0, height: 300.0 }, &BitmapFont);
        let a_frag = p.layout().root.children.iter().find(|f| f.node == Some(a)).unwrap();
        assert!((a_frag.rect.width - 300.0).abs() < 0.01);
    }

    #[test]
    fn scroll_is_clamped_to_content() {
        let p = page(400.0, 300.0);
        let (w, h) = p.content_size();
        assert!((w - 400.0).abs() < 0.01);
        assert!(h > 300.0, "content is taller than the viewport: {h}");
        assert_eq!(p.clamp_scroll((0.0, 10_000.0)), (0.0, (h - 300.0).max(0.0)));
        assert_eq!(p.clamp_scroll((-5.0, -1.0)), (0.0, 0.0));
    }

    #[test]
    fn snapshot_covers_whole_document() {
        let p = page(400.0, 300.0);
        let (_, h) = p.content_size();
        let c = p.snapshot(&BitmapFont);
        assert_eq!(c.width(), 400);
        assert_eq!(c.height(), h.ceil() as usize);
        assert_eq!(c.get(10, 10), Color::rgb8(255, 0, 0));
        // 第二个盒子是浅灰
        assert_eq!(c.get(10, h.ceil() as usize - 10), Color::rgb8(238, 238, 238));
    }

    #[test]
    fn paint_honours_scroll() {
        let p = page(400.0, 300.0);
        let mut c = Canvas::new(400, 300);
        p.paint(&mut c, (0.0, 10.0), &BitmapFont, Color::WHITE);
        // 内容依次是：红色盒子 0..40、段落 40..56（默认 16px 行高）、灰色盒子 56..356。
        // 滚动 10px 后，视口 y=10 是红盒子（文档 20），y=45 是段落（文档 55），y=55 是灰盒子
        assert_eq!(c.get(10, 10), Color::rgb8(255, 0, 0));
        assert_eq!(c.get(10, 45), Color::WHITE);
        assert_eq!(c.get(10, 55), Color::rgb8(238, 238, 238));
    }

    #[test]
    fn hit_test_and_links() {
        let p = page(400.0, 300.0);
        let tag = |h: Hit| p.dom().tag(h.node).unwrap().to_string();
        assert_eq!(p.hit_test(10.0, 10.0, (0.0, 0.0)).map(tag).as_deref(), Some("div"));
        assert!(p.hit_test(10.0, 10.0, (0.0, 0.0)).unwrap().node != p.dom().document());
        assert_eq!(p.hit_test(350.0, 10.0, (0.0, 0.0)), None, "box is only half as wide");
        // 文本 "Hello " 宽 6*12=72px，链接在 72..120 之间
        let link = p.hit_test(100.0, 50.0, (0.0, 0.0)).expect("over the link");
        assert_eq!(p.link_at(100.0, 50.0, (0.0, 0.0)).as_deref(), Some("next.html"));
        assert_eq!(p.link_at(10.0, 50.0, (0.0, 0.0)), None, "not a link");
        assert_eq!(link.rect.y, 40.0, "{link:?}");
        // 滚动后命中同一元素
        assert_eq!(p.link_at(100.0, 45.0, (0.0, 5.0)).as_deref(), Some("next.html"));
    }

    #[test]
    fn root_background_fills_the_canvas() {
        let html = "<html style='background: #eee'><body>short</body></html>";
        let p = Page::load(html.as_bytes(), Viewport { width: 200.0, height: 300.0 }, &BitmapFont);
        assert!(p.layout().content_height < 300.0, "document is shorter than the viewport");
        assert_eq!(p.canvas_background(Color::WHITE), Color::rgb8(238, 238, 238));
        let mut c = Canvas::new(200, 300);
        p.paint(&mut c, (0.0, 0.0), &BitmapFont, Color::WHITE);
        assert_eq!(c.get(199, 299), Color::rgb8(238, 238, 238), "root background covers the whole viewport");
        // 没有根元素背景时沿用调用方的底色
        let p = Page::load(b"<div>short</div>", Viewport { width: 200.0, height: 300.0 }, &BitmapFont);
        assert_eq!(p.canvas_background(Color::rgb8(1, 2, 3)), Color::rgb8(1, 2, 3));
    }

    #[test]
    fn dom_edits_show_up_after_relayout() {
        let mut p = page(400.0, 300.0);
        let dom = p.dom_mut();
        let div = dom.descendants(dom.document()).find(|&n| dom.attr(n, "id") == Some("a")).unwrap();
        let text = dom.alloc(zl_dom::NodeKind::Text("added".to_string()));
        dom.append(div, text);
        p.relayout(&BitmapFont);
        let div_frag = p.layout().root.children.iter().find(|f| f.node == Some(div)).unwrap();
        assert_eq!(div_frag.children.len(), 1);
        assert_eq!(div_frag.children[0].text, "added");
        assert_eq!(div_frag.rect.height, 40.0, "explicit height wins");
    }
}
