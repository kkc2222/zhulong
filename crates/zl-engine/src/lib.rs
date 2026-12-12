#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! 页面：把解析、样式、布局串成一条不可变的流水线，并提供绘制、滚动与命中测试。
//!
//! 这是嵌入方唯一需要面对的类型：给 [`Page::load`] 一段 HTML 字节和一个视口，之后
//! 所有查询（截图、取布局树、命中测试）都只读。修改 DOM 后调用 [`Page::relayout`]
//! 得到新的样式与布局快照；视口尺寸变化调用 [`Page::set_viewport`]。
//!
//! # 两层化（E05）
//!
//! [`Page`] 内部由 [`StyledDocument`]（解析 + 样式，L0，不需要文本引擎）与
//! `LayoutTree`（布局，L1）两层组成。不需要几何的任务可以只构造
//! `StyledDocument`，跳过布局与绘制；需要时 [`Page`] 再补上布局缓存。
//! 绘制与命中的实现集中在 [`paint`] 模块，两条路径共用同一套像素口径。
//!
//! 每个阶段的结果都可以单独导出（`dom` / `styles` / `layout`），便于把出问题的页面
//! 在任意阶段“冻结”下来排查。

pub mod paint;
pub mod styled;

// 产物类型再导出：下游只依赖 zl-engine 就能拿到全部快照类型，无需再拽进整条渲染栈。
pub use zl_css::{Style, StyleTree};
pub use zl_dom::{Dom, NodeId, NodeKind};
// 产物句柄的几何类型也在这里统一再导出：下游只依赖 zl-engine 即可描述产物（C-04）。
pub use zl_geom::{Color, Rect};
pub use zl_layout::{Fragment, FragmentKind, LayoutTree};
pub use zl_paint::Canvas;

pub use paint::{content_size, hit_test, paint_styled};
pub use styled::{StylesheetResolver, StyledDocument};

use zl_css::Overflow;
use zl_layout::{layout_incremental, ContainerScroll};
use zl_paint::{paint_tree_region, paint_tree_region_scrolled};
use zl_text::{PixelSink, TextEngine};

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
///
/// 二十个既有公开方法的签名与行为保持不变；内部结构改为
/// 「[`StyledDocument`] + `LayoutTree`」两层组合。
#[derive(Debug, Clone)]
pub struct Page {
    /// 解析与样式层（L0）。
    styled: StyledDocument,
    /// 布局层（L1）快照。
    layout: LayoutTree,
    /// 容器视图滚动偏移（绘制/命中的视图变换，不写回布局树，D-66）。
    container_scroll: ContainerScroll,
}

impl Page {
    /// 解析 HTML 并完成样式计算与布局。
    pub fn load(html: &[u8], viewport: Viewport, text: &dyn TextEngine) -> Page {
        Page::from_styled(StyledDocument::load(html, viewport), text)
    }

    /// 解析 HTML 并完成样式计算与布局；`<link rel="stylesheet">` 用 `resolve` 取 CSS。
    pub fn load_with_css(
        html: &[u8],
        viewport: Viewport,
        text: &dyn TextEngine,
        resolve: StylesheetResolver<'_>,
    ) -> Page {
        Page::from_styled(StyledDocument::load_with_css(html, viewport, resolve), text)
    }

    /// 用已有的 DOM 构建页面。
    pub fn from_dom(dom: Dom, viewport: Viewport, text: &dyn TextEngine) -> Page {
        Page::from_styled(StyledDocument::from_dom(dom, viewport), text)
    }

    /// 用已有的 DOM 构建页面；外链样式表用 `resolve` 取 CSS（脚本写回 DOM 的路径用这个）。
    pub fn from_dom_with_css(
        dom: Dom,
        viewport: Viewport,
        text: &dyn TextEngine,
        resolve: StylesheetResolver<'_>,
    ) -> Page {
        Page::from_styled(StyledDocument::from_dom_with_css(dom, viewport, resolve), text)
    }

    /// 从样式文档补上布局快照。
    fn from_styled(styled: StyledDocument, text: &dyn TextEngine) -> Page {
        let layout = styled.ensure_layout(text);
        Page { styled, layout, container_scroll: ContainerScroll::new() }
    }

    /// 修改 DOM 之后调用：重新计算样式与布局。
    pub fn relayout(&mut self, text: &dyn TextEngine) {
        self.styled.restyle();
        self.layout = self.styled.ensure_layout(text);
        self.prune_container_scroll();
    }

    /// 脏增量重排，返回需要重绘的**视口坐标**矩形（相对滚动位置 0）；无变化时返回 `Rect::ZERO`。
    ///
    /// 视口变化只能经 [`Page::set_viewport`] 发生，那条路径已经走了全量 `relayout`；
    /// 样式表变化经 [`Page::reload_stylesheets`] 打标记。两者都不会被空转快路径跳过。
    /// 返回的矩形是超集：调用方先用画布底色填满它，再按同一矩形重绘。
    pub fn relayout_dirty(&mut self, text: &dyn TextEngine) -> Rect {
        let Some(dirty) = self.styled.restyle_dirty() else {
            return Rect::ZERO;
        };
        let prev_layout = self.layout.clone();
        let viewport = self.styled.viewport();
        self.layout = layout_incremental(
            &prev_layout,
            self.styled.dom(),
            self.styled.styles(),
            &dirty,
            viewport.width,
            viewport.height,
            text,
        );
        self.prune_container_scroll();
        self.dirty_rect_from(&prev_layout, dirty.all)
    }

    /// 片段是否是可滚容器：有裁剪盒且 `overflow:auto|scroll`（D-67）。
    fn is_scrollable(fragment: &Fragment) -> bool {
        fragment.clip.is_some() && matches!(fragment.style.overflow, Overflow::Auto | Overflow::Scroll)
    }

    /// 重排后清除失效节点的偏移；过滤本身不产生脏区（D-73）。
    fn prune_container_scroll(&mut self) {
        self.container_scroll.retain(|node, _| {
            self.layout.fragments().iter().any(|f| f.node == Some(*node) && Self::is_scrollable(f))
        });
    }

    /// 单个节点的可滚范围；非可滚节点返回 `None`。
    fn scroll_range_for(&self, node: NodeId) -> Option<((f32, f32), (f32, f32))> {
        let fragment = self.layout.fragments().into_iter()
            .find(|f| f.node == Some(node) && Self::is_scrollable(f))?;
        let clip = fragment.clip?;
        let mut content = Rect::ZERO;
        for child in &fragment.children {
            content = content.union(child.rect);
        }
        // 内容并集取未滚动 doc 坐标；范围下界恒为 0（D-68）。
        Some((
            (0.0, 0.0),
            ((content.right() - clip.right()).max(0.0), (content.bottom() - clip.bottom()).max(0.0)),
        ))
    }

    /// 设置容器滚动；返回是否产生偏移变化。非可滚节点返回 `false`（D-67）。
    ///
    /// 偏移会夹到 [`Page::scroll_range`]；NaN / 无穷按 0 处理。
    pub fn set_container_scroll(&mut self, node: NodeId, offset: (f32, f32)) -> bool {
        let Some(((min_x, min_y), (max_x, max_y))) = self.scroll_range_for(node) else {
            return false;
        };
        let sanitize = |v: f32| if v.is_finite() { v } else { 0.0 };
        let next = (
            sanitize(offset.0).clamp(min_x, max_x),
            sanitize(offset.1).clamp(min_y, max_y),
        );
        if self.container_scroll.get(&node).copied().unwrap_or((0.0, 0.0)) == next {
            return false;
        }
        if next == (0.0, 0.0) {
            self.container_scroll.remove(&node);
        } else {
            self.container_scroll.insert(node, next);
        }
        true
    }

    /// 读取容器滚动偏移；未设置或节点不可滚时返回 `(0.0, 0.0)`。
    pub fn container_scroll(&self, node: NodeId) -> (f32, f32) {
        self.container_scroll.get(&node).copied().unwrap_or((0.0, 0.0))
    }

    /// 只读枚举当前所有容器滚动偏移（顺序稳定，按节点下标升序）。
    ///
    /// 不暴露内部 `HashMap` 类型；外壳据此维护增量绘制的偏移基线快照。
    pub fn container_scroll_entries(&self) -> Vec<(NodeId, (f32, f32))> {
        let mut entries: Vec<(NodeId, (f32, f32))> =
            self.container_scroll.iter().map(|(node, offset)| (*node, *offset)).collect();
        entries.sort_by_key(|(node, _)| node.index());
        entries
    }

    /// 只读枚举当前视口内所有滚动条占位矩形（逻辑像素、视口坐标、未加工具栏）。
    ///
    /// 递归口径与 `zl_paint::paint_fragment` 完全一致：`(dx, dy, view)` 逐层传递；
    /// `fixed` 盒的偏移归零；仅 `overflow:scroll|auto` 且片段有 clip 的节点计入。
    /// 内容并集按未滚动的子片段矩形求，与内核灰条绘制严格同位置同尺寸。
    /// 本方法不绘制、不缓存、不改任何状态。
    pub fn scrollbar_rects(&self, scroll: (f32, f32)) -> Vec<(NodeId, Rect)> {
        let mut out = Vec::new();
        Self::collect_scrollbar_rects(
            &self.layout.root,
            -scroll.0,
            -scroll.1,
            (0.0, 0.0),
            None,
            &self.container_scroll,
            &mut out,
        );
        out
    }

    /// 与绘制层同源的递归枚举；`inherited_clip` 留在当前层的文档坐标系。
    #[allow(clippy::too_many_arguments)]
    fn collect_scrollbar_rects(
        frag: &Fragment,
        dx: f32,
        dy: f32,
        view: (f32, f32),
        inherited_clip: Option<Rect>,
        container_scroll: &ContainerScroll,
        out: &mut Vec<(NodeId, Rect)>,
    ) {
        if frag.style.display == zl_css::Display::None || frag.style.visibility == zl_css::Visibility::Hidden {
            return;
        }
        let fixed = frag.style.position == zl_css::Position::Fixed;
        let (tdx, tdy) = if fixed { (0.0, 0.0) } else { (dx + view.0, dy + view.1) };
        let clip_doc = match (inherited_clip, frag.clip) {
            (Some(a), Some(b)) => Some(intersect_rect(a, b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };
        let own_clip = inherited_clip.map(|c| c.translate(tdx, tdy));
        let rect = frag.rect.translate(tdx, tdy);
        if let Some(c) = own_clip {
            if rect.x >= c.right() || rect.y >= c.bottom() || rect.right() <= c.x || rect.bottom() <= c.y {
                return;
            }
        }
        let scrolled = if !fixed && frag.clip.is_some() && matches!(frag.style.overflow, Overflow::Auto | Overflow::Scroll) {
            frag.node.and_then(|node| container_scroll.get(&node)).copied()
        } else {
            None
        };
        let (child_view, child_clip) = match scrolled {
            Some((cx, cy)) => ((view.0 - cx, view.1 - cy), clip_doc.map(|c| c.translate(cx, cy))),
            None => (view, clip_doc),
        };
        let child_view = if fixed { (0.0, 0.0) } else { child_view };
        let child_tx = if fixed { (0.0, 0.0) } else { (dx, dy) };
        let mut indices: Vec<usize> = (0..frag.children.len()).collect();
        indices.sort_by_key(|&index| (zl_paint::paint_z(&frag.children[index]), index as i64));
        for index in indices {
            Self::collect_scrollbar_rects(
                &frag.children[index],
                child_tx.0,
                child_tx.1,
                child_view,
                child_clip,
                container_scroll,
                out,
            );
        }
        // 绘制层把灰条画在子节点之上，这里也后入列，便于命中时取最后一项。
        if let (Some(node), Some(clip)) = (frag.node, frag.clip) {
            if matches!(frag.style.overflow, Overflow::Auto | Overflow::Scroll) {
                let clip = clip.translate(tdx, tdy);
                let mut content = Rect::ZERO;
                for child in &frag.children {
                    content = content.union(child.rect);
                }
                let content = content.translate(tdx, tdy);
                if let Some(bar) = zl_layout::overflow::scrollbar(clip, content) {
                    out.push((node, bar));
                }
            }
        }
    }

    /// 按视口坐标脏区做一次局部重绘（先填底，只调用一次区域绘制）。
    ///
    /// `region_viewport` 与 [`Page::set_scroll`] 返回值同口径（相对当前 scroll 的视口像素）；
    /// 内部先按视口 clamp，再用画布底色填满该矩形，最后还原成文档坐标
    /// （视口 + scroll）并连同本页容器偏移表交给 `paint_tree_region_scrolled`。
    /// 返回实际重绘的视口矩形；脏区为空返回 `Rect::ZERO`。
    /// 非整数位移与半透明底色由调用方先降级全量；本方法不做隐式降级。
    pub fn repaint_region(
        &self,
        canvas: &mut Canvas,
        scroll: (f32, f32),
        text: &dyn TextEngine,
        background: Color,
        region_viewport: Rect,
    ) -> Rect {
        let viewport = Rect::new(0.0, 0.0, self.styled.viewport().width, self.styled.viewport().height);
        let region = paint::viewport_outside(region_viewport, viewport);
        if region.width <= 0.0 || region.height <= 0.0 {
            return Rect::ZERO;
        }
        let bg = self.canvas_background(background);
        // 先清整块脏底再一次性重画：避免 fixed 鬼影与字形二次合成变暗。
        canvas.fill_rect(region.x, region.y, region.width, region.height, bg);
        let region_doc = region.translate(scroll.0, scroll.1);
        paint_tree_region_scrolled(&self.layout, text, canvas, scroll, region_doc, &self.container_scroll)
    }

    /// 两轴可滚范围 `((min_x, max_x), (min_y, max_y))`；不可滚节点返回全零。
    pub fn scroll_range(&self, node: NodeId) -> ((f32, f32), (f32, f32)) {
        self.scroll_range_for(node).unwrap_or(((0.0, 0.0), (0.0, 0.0)))
    }

    /// 滚动到新位置：整数像素平移旧画布，只重绘露出的边条与 `fixed` 子树区域。
    ///
    /// `prev_scroll` 必须是上一次 paint 所用的同一值；非整数偏移或半透明底色退化为全量 paint。
    /// 返回实际重绘的视口矩形。
    pub fn set_scroll(
        &self,
        canvas: &mut Canvas,
        scroll: (f32, f32),
        prev_scroll: (f32, f32),
        text: &dyn TextEngine,
        background: Color,
    ) -> Rect {
        let viewport = Rect::new(0.0, 0.0, self.styled.viewport().width, self.styled.viewport().height);
        let (nx, ny) = self.clamp_scroll(scroll);
        let (px, py) = self.clamp_scroll(prev_scroll);
        let bg = self.canvas_background(background);
        let (fx, fy) = (px - nx, py - ny);
        if bg.a < 1.0 || (fx - fx.round()).abs() > 0.001 || (fy - fy.round()).abs() > 0.001 {
            self.paint(canvas, (nx, ny), text, background);
            return viewport;
        }
        let (dx, dy) = (fx.round() as i32, fy.round() as i32);
        if dx == 0 && dy == 0 {
            return Rect::ZERO;
        }
        // 快路径要求 prev/next 两轴绝对滚动量均为整数像素（C5 / D-143）。
        // Δ 为整数但绝对相位为半像素时，脏区换算会与全量绘制的边框位置错开 1px；
        // 此时退到与 Page::paint 同源的全量绘制，保证逐字节一致。
        let aligned = [nx, ny, px, py].iter().all(|v| (v - v.round()).abs() <= 0.001);
        if !aligned {
            self.paint(canvas, (nx, ny), text, background);
            return viewport;
        }
        canvas.scroll_by(dx, dy);

        // 待重绘的视口矩形 = 新露出的边条 ∪ fixed 的视口位置 ∪ 被 scroll_by 搬走的 fixed 旧像素。
        let mut dirty = Rect::ZERO;
        if dx > 0 {
            dirty = dirty.union(Rect::new(0.0, 0.0, dx as f32, self.styled.viewport().height));
        } else if dx < 0 {
            dirty = dirty.union(Rect::new(
                self.styled.viewport().width + dx as f32,
                0.0,
                (-dx) as f32,
                self.styled.viewport().height,
            ));
        }
        if dy > 0 {
            dirty = dirty.union(Rect::new(0.0, 0.0, self.styled.viewport().width, dy as f32));
        } else if dy < 0 {
            dirty = dirty.union(Rect::new(
                0.0,
                self.styled.viewport().height + dy as f32,
                self.styled.viewport().width,
                (-dy) as f32,
            ));
        }
        // fixed 不随滚动移动：布局矩形就是它的视口位置，滚动前后都是这一块，
        // 但 scroll_by 会把这块像素整体搬走。旧位置（平移后的幽灵矩形）也必须清掉重画。
        let fixed = paint::fixed_region(&self.layout);
        if fixed.width > 0.0 && fixed.height > 0.0 {
            dirty = dirty.union(fixed).union(fixed.translate(dx as f32, dy as f32));
        }
        let dirty = paint::viewport_outside(dirty, viewport);
        if dirty.width <= 0.0 || dirty.height <= 0.0 {
            return Rect::ZERO;
        }
        // 先清整个脏区再一次性重画：避免「画了但没清」造成的字形二次合成。
        canvas.fill_rect(dirty.x, dirty.y, dirty.width, dirty.height, bg);
        let region = dirty.translate(nx, ny);
        if self.container_scroll.is_empty() {
            paint_tree_region(&self.layout, text, canvas, (nx, ny), region)
        } else {
            paint_tree_region_scrolled(&self.layout, text, canvas, (nx, ny), region, &self.container_scroll)
        }
    }

    /// 前后布局快照的几何差 → 视口脏矩形；无法逐片段对齐时整屏覆盖。
    fn dirty_rect_from(&self, prev: &LayoutTree, force_full: bool) -> Rect {
        let viewport = Rect::new(0.0, 0.0, self.styled.viewport().width, self.styled.viewport().height);
        if force_full {
            return viewport;
        }
        let before = prev.fragments();
        let after = self.layout.fragments();
        if before.len() != after.len() {
            return viewport;
        }
        let mut doc = Rect::ZERO;
        for (a, b) in before.iter().zip(after.iter()) {
            if fragment_key(a) != fragment_key(b) {
                return viewport;
            }
            if format!("{a:?}") == format!("{b:?}") {
                continue;
            }
            doc = doc.union(a.rect).union(a.margin_box()).union(b.rect).union(b.margin_box());
            doc = doc.union(a.clip.unwrap_or(Rect::ZERO)).union(b.clip.unwrap_or(Rect::ZERO));
        }
        if doc.width <= 0.0 || doc.height <= 0.0 {
            return Rect::ZERO;
        }
        paint::viewport_outside(
            Rect::new(doc.x - 1.0, doc.y - 1.0, doc.width + 2.0, doc.height + 2.0),
            viewport,
        )
    }

    /// 改变视口尺寸。宽度变化时级联依赖视口单位（vw）的样式会一起重算。
    pub fn set_viewport(&mut self, viewport: Viewport, text: &dyn TextEngine) {
        self.styled.set_viewport(viewport);
        self.relayout(text);
    }

    /// DOM 树。
    pub fn dom(&self) -> &Dom {
        self.styled.dom()
    }

    /// 可写 DOM 树；修改后需调用 [`Page::relayout`]。
    /// 新出现的 `<style>` 元素需要调用 [`Page::reload_stylesheets`] 才会生效。
    pub fn dom_mut(&mut self) -> &mut Dom {
        self.styled.dom_mut()
    }

    /// 重新收集 `<style>` 元素与行内样式之外的作者样式。
    pub fn reload_stylesheets(&mut self) {
        self.styled.reload_stylesheets();
    }

    /// 计算样式表。
    pub fn styles(&self) -> &StyleTree {
        self.styled.styles()
    }

    /// 布局树（文档坐标，原点在文档左上角）。
    pub fn layout(&self) -> &LayoutTree {
        &self.layout
    }

    /// 当前视口。
    pub fn viewport(&self) -> Viewport {
        self.styled.viewport()
    }

    /// `<title>` 的文本。
    pub fn title(&self) -> Option<String> {
        self.styled.title()
    }

    /// 文档内容的总尺寸。
    pub fn content_size(&self) -> (f32, f32) {
        paint::content_size(&self.styled, &self.layout)
    }

    /// 把滚动位置限制在文档范围内。
    pub fn clamp_scroll(&self, scroll: (f32, f32)) -> (f32, f32) {
        paint::clamp_scroll(&self.styled, &self.layout, scroll)
    }

    /// 点在（视口坐标 + 页面滚动）下命中的**最内层可竖向滚动容器**。
    ///
    /// 命中沿 DOM 祖先链回溯：滚动容器里的文字节点先被命中，再往上找最近的
    /// `overflow:auto|scroll` 且有竖向余量的元素。给外壳的滚轮分派用。
    pub fn scrollable_container_at(&self, x: f32, y: f32, scroll: (f32, f32)) -> Option<NodeId> {
        let hit = self.hit_test(x, y, scroll)?;
        let mut cursor = Some(hit.node);
        while let Some(node) = cursor {
            if self.layout.fragments().iter().any(|f| f.node == Some(node) && Self::is_scrollable(f))
                && self.scroll_range(node).1.1 > 0.0
            {
                return Some(node);
            }
            cursor = self.styled.dom().parent(node);
        }
        None
    }

    /// 把当前视口画到画布上。画布尺寸应等于视口尺寸；`background` 是画布底色，
    /// 但根元素的背景色会像浏览器一样铺满整个画布。
    pub fn paint(&self, canvas: &mut Canvas, scroll: (f32, f32), text: &dyn TextEngine, background: Color) {
        paint::paint_styled_with_scroll(&self.styled, &self.layout, canvas, scroll, text, background, &self.container_scroll);
    }

    /// 画布底色：根元素（`html`）设置了背景时用它，否则用调用方给的底色。
    pub fn canvas_background(&self, fallback: Color) -> Color {
        self.styled.canvas_background(fallback)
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
        paint::hit_test_with_scroll(&self.layout, x, y, (dx, dy), &self.container_scroll)
    }

    /// 视口坐标处链接的 `href`。
    pub fn link_at(&self, x: f32, y: f32, scroll: (f32, f32)) -> Option<String> {
        let hit = self.hit_test(x, y, scroll)?;
        self.dom()
            .ancestors(hit.node)
            .find(|&node| self.dom().tag(node) == Some("a"))
            .and_then(|anchor| self.dom().attr(anchor, "href"))
            .map(str::to_string)
    }
}

/// 两个矩形的交集；不相交时返回零矩形（与绘制层口径一致）。
fn intersect_rect(a: Rect, b: Rect) -> Rect {
    let x = a.x.max(b.x);
    let y = a.y.max(b.y);
    let right = a.right().min(b.right());
    let bottom = a.bottom().min(b.bottom());
    Rect::new(x, y, (right - x).max(0.0), (bottom - y).max(0.0))
}

/// 片段对齐键：同一 DOM 节点、同一片段类型、同一文本才允许比较几何。
fn fragment_key(fragment: &Fragment) -> (Option<NodeId>, FragmentKind, &str) {
    (fragment.node, fragment.kind, fragment.text.as_str())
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
    fn 容器偏移整表只读枚举按节点升序() {
        let mut p = page(200.0, 100.0);
        assert!(p.container_scroll_entries().is_empty());
        // 没有可滚容器时设置无效，整表仍为空；有容器时与逐节点 getter 一致。
        assert!(!p.set_container_scroll(NodeId(999), (0.0, 20.0)));
        assert!(p.container_scroll_entries().is_empty());
        let entries = p.container_scroll_entries();
        assert!(entries.windows(2).all(|pair| pair[0].0.index() < pair[1].0.index()));
    }

    #[test]
    fn 空脏区局部重绘不落笔() {
        let p = page(200.0, 100.0);
        let mut canvas = Canvas::new(200, 100);
        canvas.fill(Color::WHITE);
        let before = canvas.rgba8();
        assert_eq!(p.repaint_region(&mut canvas, (0.0, 0.0), &BitmapFont, Color::WHITE, Rect::ZERO), Rect::ZERO);
        assert_eq!(canvas.rgba8(), before, "空脏区不得改动任何像素");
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
