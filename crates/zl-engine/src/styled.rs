//! 样式之后的文档层（L0）。
//!
//! [`StyledDocument`] 只持有 HTML 解析产物与计算样式，**不需要文本引擎**：
//! 语义级任务（Semantic）可以停在这一层，不付布局与绘制的代价。
//! 布局与绘制由 [`Page`](crate::Page) 在需要时消费这一层再补上，
//! M4 的增量字段也留在这里，保证两条路径共用同一份脏判定。

use zl_css::{compute_styles, compute_styles_dirty, parse_stylesheet, parse_stylesheet_for_viewport, StyleTree, Stylesheet};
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
    /// 外链样式表的原文缓存（`href` → CSS），供 `reload_stylesheets` 重放。
    external_css: Vec<(String, String)>,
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

    /// 带外链样式表的入口：`<link rel="stylesheet">` 通过 `resolve` 取 CSS 文本。
    ///
    /// 取不到的链接按空样式处理，不中断加载；`<style>` 与链接的先后顺序
    /// 决定层叠顺序（与浏览器一致）。
    pub fn load_with_css(
        html: &[u8],
        viewport: Viewport,
        resolve: StylesheetResolver<'_>,
    ) -> StyledDocument {
        StyledDocument::from_dom_with_css(parse(html), viewport, resolve)
    }

    /// 视口感知的静态文档入口（T04-B2 / D-219）。
    ///
    /// 宽视口按完整文档解析并补全 `html>head>body`，让 `<head>` 里的
    /// `title/meta/link/style` 不混入主体流，静态分类节点才有非空可见区域；
    /// 窄视口维持既有片段解析口径。**该入口只由显式调用方使用**，
    /// `load` / `load_document` / `Page::load` 的字节产物与 PNG 基线零改。
    pub fn load_for_viewport(html: &[u8], viewport: Viewport) -> StyledDocument {
        if viewport.width >= 768.0 {
            StyledDocument::load_document(html, viewport)
        } else {
            StyledDocument::load(html, viewport)
        }
    }

    /// Semantic 文档入口：先补全 `html>head>body`，再按同一口径计算样式（D-21）。
    ///
    /// 与 [`StyledDocument::load`] 并列；`load()` 的片段解析行为与字节产物保持不变。
    pub fn load_document(html: &[u8], viewport: Viewport) -> StyledDocument {
        StyledDocument::from_dom(parse_document(html), viewport)
    }

    /// 用已有的 DOM 构建样式文档；同样不需要文本引擎。
    pub fn from_dom(dom: Dom, viewport: Viewport) -> StyledDocument {
        StyledDocument::from_dom_with_css(dom, viewport, &|_| None)
    }

    /// 用已有的 DOM + 外链样式解析器构建样式文档（[`StyledDocument::from_dom`] 的带资源版本）。
    pub fn from_dom_with_css(
        dom: Dom,
        viewport: Viewport,
        resolve: StylesheetResolver<'_>,
    ) -> StyledDocument {
        let (stylesheets, external_css) =
            author_stylesheets_with_cache(&dom, resolve, viewport.width);
        let mut document = StyledDocument {
            dom,
            stylesheets,
            external_css,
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
    ///
    /// 外链 `<link>` 用**首次加载时**取到的 CSS 文本重放（不在重排时再发网络请求）；
    /// 加载之后新插入的 `<link>` 不会因为这一次重放而拉取，需要重新打开页面。
    pub fn reload_stylesheets(&mut self) {
        let cache = self.external_css.clone();
        let resolve = |href: &str| {
            cache
                .iter()
                .find(|(known, _)| known == href)
                .map(|(_, css)| css.clone())
        };
        let (stylesheets, external_css) =
            author_stylesheets_with_cache(&self.dom, &resolve, self.viewport.width);
        self.stylesheets = stylesheets;
        self.external_css = external_css;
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

/// 外链样式表的取数回调：给出 `<link href>` 的原文，返回 CSS 文本。
///
/// `None` 表示这次取不到（文件不存在、网络失败、不是样式表……）——
/// 按空样式处理，页面仍然照常渲染，不因为一个外链失败就打不开。
pub type StylesheetResolver<'a> = &'a dyn Fn(&str) -> Option<String>;

/// 收集文档里的作者样式：`<style>` 文本 + `<link rel="stylesheet">` 外链（按文档顺序）。
///
/// 同时把取到的外链原文记进缓存（`href` → CSS），供下次 `reload_stylesheets` 重放。
fn author_stylesheets_with_cache(
    dom: &Dom,
    resolve: StylesheetResolver<'_>,
    viewport_w: f32,
) -> (Vec<Stylesheet>, Vec<(String, String)>) {
    let mut sheets = Vec::new();
    let mut cache: Vec<(String, String)> = Vec::new();
    for node in dom.descendants(dom.document()) {
        let css = match dom.tag(node) {
            Some("style") => element_text(dom, node).map(|text| text.into_owned()),
            Some("link") => {
                // `rel` 按空白分词、大小写不敏感；`disabled` 的链接不参与层叠。
                let rel = dom.attr(node, "rel").unwrap_or_default().to_ascii_lowercase();
                if dom.attr(node, "disabled").is_some()
                    || !rel.split_whitespace().any(|token| token == "stylesheet")
                {
                    continue;
                }
                // `media` 只认全媒体与屏幕：纯打印样式不进屏幕渲染。
                let media = dom.attr(node, "media").unwrap_or_default().to_ascii_lowercase();
                let print_only = media.contains("print")
                    && !media.contains("all")
                    && !media.contains("screen");
                if print_only {
                    continue;
                }
                let Some(href) = dom.attr(node, "href").map(str::trim).filter(|h| !h.is_empty()) else {
                    continue;
                };
                match resolve(href) {
                    Some(css) => {
                        cache.push((href.to_string(), css.clone()));
                        Some(css)
                    }
                    // 取不到就跳过这一份，页面照常渲染。
                    None => None,
                }
            }
            _ => None,
        };
        if let Some(css) = css {
            // 外链样式才走视口感知入口；内联 <style> 保持既有解析行为（D-219）。
            sheets.push(if dom.tag(node) == Some("link") {
                parse_stylesheet_for_viewport(&css, viewport_w)
            } else {
                parse_stylesheet(&css)
            });
        }
    }
    (sheets, cache)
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
