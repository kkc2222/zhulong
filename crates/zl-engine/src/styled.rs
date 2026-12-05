//! 样式之后的文档层（L0）。
//!
//! [`StyledDocument`] 只持有 HTML 解析产物与计算样式，**不需要文本引擎**：
//! 语义级任务（Semantic）可以停在这一层，不付布局与绘制的代价。
//! 布局与绘制由 [`Page`](crate::Page) 在需要时消费这一层再补上，
//! M4 的增量字段也留在这里，保证两条路径共用同一份脏判定。

use zl_css::{compute_styles, compute_styles_dirty, parse_stylesheet, StyleTree, Stylesheet};
use zl_dom::{DirtySet, Dom};
use zl_html::{element_text, parse, parse_document};
use zl_paint::Canvas;
use zl_text::TextEngine;

use crate::paint::{self, content_size, hit_test, paint_styled};
use crate::{Hit, Viewport};

/// 完成解析与样式计算、但**尚未布局**的文档（渲染级别 L0）。
///
/// 布局树不在本类型里：需要几何时调 [`StyledDocument::ensure_layout`]
/// 现做，或交给 [`Page`](crate::Page) 缓存。
#[derive(Debug, Clone)]
pub struct StyledDocument {
    /// DOM 树。
    dom: Dom,
    /// 文档中收集到的作者样式表。
    stylesheets: Vec<Stylesheet>,
    /// 视口尺寸（CSS 像素）。
    viewport: Viewport,
    /// 计算样式树。
    styles: StyleTree,
    /// 上次全量／增量重排时的 DOM 变更计数；未变时可直接跳过。
    last_revision: u64,
    /// 上次重算样式时的 DOM 快照：`dom_mut()` 是原地写，必须留快照才能 diff。
    last_dom: Dom,
    /// 样式表集合变了：层叠顺序依赖完整规则集，不允许复用旧样式。
    styles_dirty: bool,
}

impl StyledDocument {
    /// 从 HTML 字节构建样式文档；**不需要文本引擎**。
    ///
    /// 解析与样式计算都不依赖字形度量，因此 Semantic 模式可以直接走这条路。
    pub fn load(html: &[u8], viewport: Viewport) -> StyledDocument {
        StyledDocument::from_dom(parse(html), viewport)
    }

    /// Semantic 文档入口：先补全 `html>head>body`，再按同一口径计算样式（D-21）。
    ///
    /// 与 [`StyledDocument::load`] 并列；`load()` 的片段解析行为与字节产物保持不变。
    pub fn load_document(html: &[u8], viewport: Viewport) -> StyledDocument {
        StyledDocument::from_dom(parse_document(html), viewport)
    }

    /// 用已有的 DOM 构建样式文档；同样不需要文本引擎。
    pub fn from_dom(dom: Dom, viewport: Viewport) -> StyledDocument {
        let stylesheets = author_stylesheets(&dom);
        let mut document = StyledDocument {
            dom,
            stylesheets,
            viewport,
            styles: StyleTree::default(),
            last_revision: u64::MAX,
            last_dom: Dom::default(),
            styles_dirty: true,
        };
        document.restyle();
        document
    }

    /// 全量重算计算样式，并记录本次 DOM 快照。
    pub fn restyle(&mut self) {
        self.styles = compute_styles(
            &self.dom,
            &self.stylesheets,
            self.viewport.width,
            self.viewport.height,
        );
        self.last_dom = self.dom.clone();
        self.last_revision = self.dom.revision();
        self.styles_dirty = false;
    }

    /// DOM 或样式表自上次重算以来有没有变化。
    pub fn needs_restyle(&self) -> bool {
        self.dom.revision() != self.last_revision || self.styles_dirty
    }

    /// 增量重算样式，返回归一化脏集；无变化时返回 `None` 且不改动任何字段。
    pub fn restyle_dirty(&mut self) -> Option<DirtySet> {
        if !self.needs_restyle() {
            return None;
        }
        let revision = self.dom.revision();
        let previous_dom = self.last_dom.clone();
        let previous_styles = self.styles.clone();
        let edit = self.dom.diff(&previous_dom);
        let mut dirty = DirtySet::from_edit(&previous_dom, &self.dom, &edit);
        if self.styles_dirty {
            dirty = DirtySet::full();
        }
        self.styles = compute_styles_dirty(
            &self.dom,
            &previous_styles,
            &dirty,
            &self.stylesheets,
            self.viewport.width,
            self.viewport.height,
        );
        self.last_dom = self.dom.clone();
        self.last_revision = revision;
        self.styles_dirty = false;
        Some(dirty)
    }

    /// 改变视口尺寸并打上样式脏标记；`vw` / `vh` 依赖视口，样式必须重算。
    pub fn set_viewport(&mut self, viewport: Viewport) {
        self.viewport = viewport;
        self.styles_dirty = true;
    }

    /// DOM 树。
    pub fn dom(&self) -> &Dom {
        &self.dom
    }

    /// 可写 DOM 树；修改后需要调 [`StyledDocument::restyle`]。
    /// 新出现的 `<style>` 元素需要调 [`StyledDocument::reload_stylesheets`] 才会生效。
    pub fn dom_mut(&mut self) -> &mut Dom {
        &mut self.dom
    }

    /// 重新收集 `<style>` 元素与行内样式之外的作者样式。
    pub fn reload_stylesheets(&mut self) {
        self.stylesheets = author_stylesheets(&self.dom);
        self.styles_dirty = true;
    }

    /// 计算样式表。
    pub fn styles(&self) -> &StyleTree {
        &self.styles
    }

    /// 当前视口。
    pub fn viewport(&self) -> Viewport {
        self.viewport
    }

    /// `<title>` 的文本。
    pub fn title(&self) -> Option<String> {
        self.dom
            .descendants(self.dom.document())
            .find(|&node| self.dom.tag(node) == Some("title"))
            .and_then(|node| element_text(&self.dom, node))
            .map(|text| text.trim().to_string())
            .filter(|text| !text.is_empty())
    }

    /// 按当前 DOM、样式与视口现做一份布局树（L1）。
    pub fn ensure_layout(&self, text: &dyn TextEngine) -> zl_layout::LayoutTree {
        zl_layout::layout_viewport(
            &self.dom,
            &self.styles,
            self.viewport.width,
            self.viewport.height,
            text,
        )
    }

    /// 把当前视口画到画布上。
    pub fn paint(
        &self,
        layout: &zl_layout::LayoutTree,
        canvas: &mut Canvas,
        scroll: (f32, f32),
        text: &dyn TextEngine,
        background: zl_geom::Color,
    ) {
        paint_styled(self, layout, canvas, scroll, text, background);
    }

    /// 视口坐标 `(x, y)` 处最上层的元素。
    pub fn hit_test(
        &self,
        layout: &zl_layout::LayoutTree,
        x: f32,
        y: f32,
        scroll: (f32, f32),
    ) -> Option<Hit> {
        hit_test(layout, x, y, scroll)
    }

    /// 文档内容的总尺寸。
    pub fn content_size(&self, layout: &zl_layout::LayoutTree) -> (f32, f32) {
        content_size(self, layout)
    }

    /// 画布底色：根元素设置了背景时用它，否则用调用方给的底色。
    pub fn canvas_background(&self, fallback: zl_geom::Color) -> zl_geom::Color {
        // 文档根下可能夹着空白文本节点，所以找的是第一个 `html` 元素。
        self.dom
            .children(self.dom.document())
            .iter()
            .copied()
            .find(|&node| self.dom.tag(node) == Some("html"))
            .and_then(|node| self.styles.get(node))
            .map_or(fallback, |style| {
                if style.background.is_transparent() {
                    fallback
                } else {
                    style.background
                }
            })
    }

    /// 把滚动位置限制在文档范围内。
    pub fn clamp_scroll(&self, layout: &zl_layout::LayoutTree, scroll: (f32, f32)) -> (f32, f32) {
        let (width, height) = content_size(self, layout);
        (
            paint::clamp(scroll.0, width - self.viewport.width),
            paint::clamp(scroll.1, height - self.viewport.height),
        )
    }
}

/// 收集文档里所有 `<style>` 元素的样式表（按文档顺序）。
fn author_stylesheets(dom: &Dom) -> Vec<Stylesheet> {
    dom.descendants(dom.document())
        .filter(|&node| dom.tag(node) == Some("style"))
        .filter_map(|node| element_text(dom, node))
        .map(|css| parse_stylesheet(&css))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use zl_text::BitmapFont;

    const HTML: &str = "<html style='background:#eee'><body><p id='a'>你好</p></body></html>";

    #[test]
    fn 加载样式文档不需要文本引擎() {
        let styled = StyledDocument::load(HTML.as_bytes(), Viewport { width: 200.0, height: 100.0 });
        assert_eq!(styled.title(), None);
        let paragraph = styled
            .dom()
            .descendants(styled.dom().document())
            .find(|&node| styled.dom().id(node) == Some("a"))
            .expect("应当有段落");
        assert!(styled.styles().get(paragraph).is_some(), "样式应当在 L0 就算好");
    }

    #[test]
    fn 改视口后样式变脏且可重算() {
        let mut styled = StyledDocument::load(HTML.as_bytes(), Viewport { width: 200.0, height: 100.0 });
        assert!(!styled.needs_restyle());
        styled.set_viewport(Viewport { width: 400.0, height: 100.0 });
        assert!(styled.needs_restyle(), "vw/vh 依赖视口，必须重算");
        assert!(styled.restyle_dirty().is_some());
        assert!(!styled.needs_restyle());
    }

    #[test]
    fn 布局产物与_page_一致() {
        let styled = StyledDocument::load(HTML.as_bytes(), Viewport { width: 200.0, height: 100.0 });
        let layout = styled.ensure_layout(&BitmapFont);
        assert!(layout.content_width >= 200.0);
        assert_eq!(styled.content_size(&layout).0, 200.0);
    }
}
