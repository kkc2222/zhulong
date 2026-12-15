#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! 布局：把「样式化后的 DOM」变成一棵带绝对坐标的片段（fragment）树。
//!
//! 布局是输入的纯函数：不修改 DOM，也不保存可变状态，因此同一份样式树可以在多个线程上
//! 用不同视口宽度并行布局。输出的 [`LayoutTree`] 是不可变的，绘制与事件命中测试都只读它。
//!
//! 已支持：块级堆叠与外边距合并、盒模型（margin / border / padding）、`auto` 外边距居中、
//! 行内格式化上下文（换行、基线对齐、`<br>`、嵌套行内盒）、`inline-block` 收缩适配与垂直对齐、
//! 中日韩文字按字换行与中英标点禁则、`text-align`、`min/max-width|height`、
//! 相对/绝对/固定定位、浮动与 `clear`、单轴 flex、溢出裁剪与滚动条占位。
//!
//! 尚未支持：grid、真基线对齐、真正的滚动条交互、`white-space: pre` 的保留换行渲染。

pub mod flex;
pub mod float;
mod grid;
pub mod incremental;
pub mod margin;
pub mod overflow;
pub mod positioned;
pub mod table;

pub use incremental::layout_incremental;

use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt;

use zl_css::{Display, Length, LineHeight, Position, Style, StyleTree, TextAlign, VerticalAlign, WhiteSpace};
use zl_dom::{Dom, NodeId};
use zl_geom::{Edges, Rect};
use zl_text::{FontMetrics, TextEngine};

use crate::incremental::ReuseEntry;

/// 片段类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FragmentKind {
    /// 块级元素的盒子。
    Block,
    /// 匿名块：包裹夹在块级元素之间的行内内容。
    AnonymousBlock,
    /// 行内元素的盒子（跨行时每行一个）。
    InlineBox,
    /// 一行里的一段文本。
    Text,
    /// 表格盒（由 `<table>` 生成）。
    Table,
    /// 行盒（由 `<tr>` 生成，行组 `thead/tbody/tfoot` 穿透）。
    Row,
    /// 单元格盒（由 `<td>` / `<th>` 生成）。
    Cell,
}

/// 容器滚动偏移表：键为可滚容器节点，值为文档坐标下的正向滚动量 `(dx, dy)`。
///
/// 偏移只参与绘制与命中的视图变换，不写回 [`LayoutTree`] 的几何字段。
pub type ContainerScroll = HashMap<NodeId, (f32, f32)>;

/// 布局树中的一个节点。
#[derive(Debug, Clone)]
pub struct Fragment {
    /// 片段类型。
    pub kind: FragmentKind,
    /// 对应的 DOM 节点；匿名块为 `None`。
    pub node: Option<NodeId>,
    /// 计算样式。
    pub style: Style,
    /// 边框盒，页面坐标（原点在文档左上角）。
    pub rect: Rect,
    /// 外边距（px）。
    pub margin: Edges<f32>,
    /// 内边距（px）。
    pub padding: Edges<f32>,
    /// 边框宽度（px）。
    pub border: Edges<f32>,
    /// 子片段。
    pub children: Vec<Fragment>,
    /// 文本内容（仅 [`FragmentKind::Text`]）。
    pub text: String,
    /// 基线的 y 坐标（页面坐标）。
    pub baseline: f32,
    /// 溢出裁剪盒（页面坐标）；`None` 表示不裁剪。
    pub clip: Option<Rect>,
    /// 未施加相对定位视觉偏移的边框盒（页面坐标）。
    ///
    /// 相对定位只改变 `rect`；兄弟间距、父容器高度等流式计算一律读这个字段，
    /// 避免视觉偏移污染正常流（S2）。
    pub flow_rect: Rect,
}

impl Fragment {
    /// 内容盒（去掉内边距和边框）。
    pub fn content_rect(&self) -> Rect {
        let x = self.rect.x + self.border.left + self.padding.left;
        let y = self.rect.y + self.border.top + self.padding.top;
        Rect::new(x, y, (self.rect.width - self.padding.sum_h() - self.border.sum_h()).max(0.0), (self.rect.height - self.padding.sum_v() - self.border.sum_v()).max(0.0))
    }

    /// 外边距盒。
    pub fn margin_box(&self) -> Rect {
        Rect::new(self.rect.x - self.margin.left, self.rect.y - self.margin.top, self.rect.width + self.margin.sum_h(), self.rect.height + self.margin.sum_v())
    }
}

fn zero_edges() -> Edges<f32> {
    Edges::all(0.0)
}

/// 块容器的流式布局结果。
///
/// `first_top` / `last_bottom` 是首尾在流内的块级子盒子的垂直外边距，供父盒子合并；
/// 行内内容没有可合并的外边距，记为 `None` / `0`。
pub(crate) struct Flow {
    fragments: Vec<Fragment>,
    height: f32,
    first_top: Option<f32>,
    last_bottom: f32,
}

/// 只改变视觉位置（相对定位）：同时搬动裁剪盒，但不改流位置（S2 / S9）。
fn translate(fragment: &mut Fragment, dx: f32, dy: f32) {
    fragment.rect = fragment.rect.translate(dx, dy);
    fragment.baseline += dy;
    if let Some(clip) = fragment.clip {
        fragment.clip = Some(clip.translate(dx, dy));
    }
    for child in &mut fragment.children {
        translate(child, dx, dy);
    }
}

/// 外边距合并、flex 排布等会改变盒子在流里的位置：同步流位置。
fn shift_flow(fragment: &mut Fragment, dx: f32, dy: f32) {
    fragment.flow_rect = fragment.flow_rect.translate(dx, dy);
    for child in &mut fragment.children {
        shift_flow(child, dx, dy);
    }
}

/// 把视觉位置回写为流位置（脱流元素只关心最终几何）。
fn sync_flow(fragment: &mut Fragment) {
    fragment.flow_rect = fragment.rect;
    for child in &mut fragment.children {
        sync_flow(child);
    }
}

/// 一棵完成布局的树。
#[derive(Debug, Clone)]
pub struct LayoutTree {
    /// 根片段（代表文档）。
    pub root: Fragment,
    /// 文档内容的总宽度（不小于视口宽度）。
    pub content_width: f32,
    /// 文档内容的总高度。
    pub content_height: f32,
}

impl LayoutTree {
    /// 先序遍历所有片段。
    pub fn fragments(&self) -> Vec<&Fragment> {
        fn walk<'a>(f: &'a Fragment, out: &mut Vec<&'a Fragment>) {
            out.push(f);
            for c in &f.children {
                walk(c, out);
            }
        }
        let mut out = Vec::new();
        walk(&self.root, &mut out);
        out
    }

    /// 可读的树形转储，用于调试。
    pub fn dump(&self) -> String {
        self.root.to_string()
    }
}

impl fmt::Display for LayoutTree {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.root)
    }
}

impl fmt::Display for Fragment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fn write(f: &mut fmt::Formatter<'_>, frag: &Fragment, depth: usize) -> fmt::Result {
            let kind = match frag.kind {
                FragmentKind::Block => "block",
                FragmentKind::AnonymousBlock => "anon",
                FragmentKind::InlineBox => "inline",
                FragmentKind::Text => "text",
                FragmentKind::Table => "table",
                FragmentKind::Row => "row",
                FragmentKind::Cell => "cell",
            };
            let r = frag.rect;
            write!(f, "{:indent$}", "", indent = depth * 2)?;
            write!(f, "{kind:6} x={:7.1} y={:7.1} w={:7.1} h={:6.1}", r.x, r.y, r.width, r.height)?;
            if let Some(node) = frag.node {
                write!(f, "  #{node:?}")?;
            }
            if frag.kind == FragmentKind::Text {
                write!(f, "  {:?}", frag.text)?;
            }
            writeln!(f)?;
            for c in &frag.children {
                write(f, c, depth + 1)?;
            }
            Ok(())
        }
        write(f, self, 0)
    }
}

/// 包含块内容区的尺寸。高度未知时为 `None`，此时百分比高度按 `auto` 处理。
#[derive(Debug, Clone, Copy)]
pub(crate) struct ContainingBlock {
    width: f32,
    height: Option<f32>,
}

/// 行内内容的最小单位。
#[derive(Clone)]
enum Item {
    /// 文本节点。
    Text {
        node: NodeId,
        text: String,
    },
    /// 行内元素。
    Inline {
        node: NodeId,
        children: Vec<Item>,
    },
    /// `inline-block`：作为不可分割的整体参与行内排版。
    Atomic {
        node: NodeId,
        style: Box<Style>,
    },
    /// `<br>`。
    Break,
    /// 已经被布局成浮动盒的占位项，不参与行内排版。
    FloatPlaceholder,
}

/// 断行时的最小单位。
enum AtomKind {
    /// 一个不可再分的词（或一个中日韩字符）。
    Word(String),
    /// 折叠后的一个空格。
    Space,
    /// 强制换行。
    Break,
    /// 已完成布局的 `inline-block`。
    Atomic(Box<Fragment>),
}

/// 把一个词切成两半，同时保留来源、嵌套与断行禁则标记。
fn split_atom(atom: &Atom, head: String, head_width: f32, tail: String, tail_width: f32) -> (Atom, Atom) {
    let head_glue_after = head.chars().last().is_some_and(no_break_after);
    let tail_glue_before = tail.chars().next().is_some_and(no_break_before);
    let first = Atom {
        kind: AtomKind::Word(head),
        source: atom.source,
        style: atom.style,
        stack: atom.stack.clone(),
        width: head_width,
        glue_before: atom.glue_before,
        glue_after: head_glue_after,
    };
    let second = Atom {
        kind: AtomKind::Word(tail),
        source: atom.source,
        style: atom.style,
        stack: atom.stack.clone(),
        width: tail_width,
        glue_before: tail_glue_before,
        glue_after: atom.glue_after,
    };
    (first, second)
}

struct Atom {
    kind: AtomKind,
    /// 来源节点（文本节点或行内块元素）。
    source: Option<NodeId>,
    style: Style,
    /// 包裹它的行内元素，由外到内。
    stack: Vec<NodeId>,
    width: f32,
    /// 首字符不能出现在行首（中英标点禁则）。
    glue_before: bool,
    /// 末字符不能出现在行尾。
    glue_after: bool,
}

/// 文本项是否只含可折叠的空白。
fn is_collapsible(item: &Item) -> bool {
    matches!(item, Item::Text { text, .. } if text.chars().all(is_white_space))
}

fn is_white_space(ch: char) -> bool {
    matches!(ch, ' ' | '\t' | '\n' | '\r' | '\u{c}')
}

/// 是否为中日韩文字：这类文字可以在任意两个字之间断行。
fn is_cjk(ch: char) -> bool {
    matches!(ch as u32, 0x2E80..=0x9FFF | 0xF900..=0xFAFF | 0xFE30..=0xFE4F | 0xFF00..=0xFF60 | 0x20000..=0x3FFFF)
}

/// 这些标点不能出现在行首。
fn no_break_before(ch: char) -> bool {
    matches!(ch, '，' | '。' | '、' | '；' | '：' | '！' | '？' | '）' | '】' | '」' | '』' | '》' | '〉' | '”' | '’' | '…' | '·' | ',') | matches!(ch, '.' | ';' | ':' | '!' | '?' | ')' | ']' | '}')
}

/// 这些标点不能出现在行尾。
fn no_break_after(ch: char) -> bool {
    matches!(ch, '（' | '【' | '「' | '『' | '《' | '〈' | '“' | '‘' | '(' | '[' | '{')
}

/// 把文本切成「词」与「空格」：连续空白折叠成一个空格，行尾空格丢弃，
/// 中日韩字符各自成词并遵守简单的行首/行尾禁则。
fn split_text(text: &str) -> Vec<(String, bool)> {
    let mut out: Vec<(String, bool)> = Vec::new();
    let mut word = String::new();
    let mut pending_space = false;
    let mut stick = false;
    for ch in text.chars() {
        if is_white_space(ch) {
            if !word.is_empty() {
                out.push((std::mem::take(&mut word), false));
            }
            pending_space = true;
            stick = false;
            continue;
        }
        if pending_space {
            out.push((" ".to_string(), true));
            pending_space = false;
        }
        if is_cjk(ch) {
            if stick || no_break_before(ch) {
                word.push(ch);
            } else {
                if !word.is_empty() {
                    out.push((std::mem::take(&mut word), false));
                }
                word.push(ch);
            }
            stick = no_break_after(ch);
        } else {
            word.push(ch);
            stick = false;
        }
    }
    if !word.is_empty() {
        out.push((word, false));
    }
    // 末尾的空格要保留：它后面可能紧跟另一个行内元素，是否落在行尾由断行阶段决定
    if pending_space {
        out.push((String::from(" "), true));
    }
    out
}

struct Layouter<'a> {
    dom: &'a Dom,
    styles: &'a StyleTree,
    text: &'a dyn TextEngine,
    /// 视口尺寸：固定定位的初始包含块需要它。
    viewport_width: f32,
    viewport_height: f32,
    /// 已定位祖先的内边距盒（页面坐标），供绝对定位查找包含块（S6）。
    /// 布局本身是纯函数，这个表只在单次布局内部可写。
    positioned_boxes: RefCell<HashMap<NodeId, Rect>>,
    /// 增量布局的可复用子树表；全量布局时恒为空（D03）。
    pub(crate) reuse: HashMap<NodeId, ReuseEntry>,
}

impl<'a> Layouter<'a> {
    fn style_of(&self, node: NodeId) -> &'a Style {
        self.styles.get(node).unwrap_or(&Style::INITIAL)
    }

    fn resolve(&self, length: Length, basis: f32) -> f32 {
        match length {
            Length::Auto => 0.0,
            Length::Px(v) => v,
            Length::Percent(p) => basis * p / 100.0,
        }
    }

    /// 应用 `min-*` / `max-*` 约束。
    fn clamp_dim(&self, value: f32, min: Length, max: Length, basis: f32) -> f32 {
        let value = match max {
            Length::Auto => value,
            _ => value.min(self.resolve(max, basis)),
        };
        match min {
            Length::Auto => value,
            _ => value.max(self.resolve(min, basis)),
        }
    }

    /// 行内盒的 (基线偏移, 高度, 字体度量)：高度为行高，基线在其中的位置由半行距决定。
    fn box_metrics(&self, style: &Style) -> (f32, f32, FontMetrics) {
        let metrics = self.text.metrics(style.font_size);
        let content = metrics.ascent + metrics.descent;
        let line_height = match style.line_height {
            LineHeight::Normal => content + metrics.line_gap,
            LineHeight::Number(n) => n * style.font_size,
            LineHeight::Px(px) => px,
        };
        ((line_height - content) / 2.0 + metrics.ascent, line_height, metrics)
    }

    fn is_block(&self, node: NodeId) -> bool {
        // D-161：块级 Grid 参与混合上下文的块级排列；InlineGrid 保持行内原子，不加。
        self.styles.get(node).is_some_and(|s| matches!(s.display, Display::Block | Display::Flex | Display::Grid))
    }

    /// 是否在正常流之外（绝对/固定定位由父容器单独摆放）。
    fn is_out_of_flow(&self, node: NodeId) -> bool {
        self.styles.get(node).is_some_and(|s| matches!(s.position, Position::Absolute | Position::Fixed))
    }

    /// 子树能否按「流原点纯平移」复用；逐条对应架构文档 E 节的降级表。
    fn can_reuse(&self, node: NodeId, style: &Style, content_width: f32, entry: &ReuseEntry) -> bool {
        if entry.fragment.node != Some(node) || entry.fragment.style != *style {
            return false;
        }
        // D-163：grid/flex/table 片段天然不可按纯平移复用；仅放行 Display::Block，
        // 不放行 Grid/InlineGrid，避免整棵 grid 子树被误复用算错几何。
        if !matches!(style.display, Display::Block) {
            return false;
        }
        if style.position != Position::Static || style.float != zl_css::Float::None || style.clear != zl_css::Clear::None {
            return false;
        }
        if entry.fragment.clip.is_some() {
            return false;
        }
        // 旧 margin 若参与过外边距合并就被原地改写，不能再塞进新一轮合并。
        let expected_margin = style.margin.map(|m| self.resolve(m, content_width));
        if entry.fragment.margin != expected_margin {
            return false;
        }
        let padding = style.padding.map(|p| self.resolve(p, content_width).max(0.0));
        let expected_content_w = content_width - expected_margin.sum_h() - style.border_width.sum_h() - padding.sum_h();
        let old_content_w = entry.fragment.rect.width - entry.fragment.border.sum_h() - entry.fragment.padding.sum_h();
        if !expected_content_w.is_finite() || (old_content_w - expected_content_w).abs() > 0.01 {
            return false;
        }
        entry.flow_origin.0.is_finite() && entry.flow_origin.1.is_finite()
    }

    /// 布局一个块级盒子。`(x, y)` 是其外边距盒的左上角。
    fn block(&self, x: f32, y: f32, node: Option<NodeId>, style: &Style, cb: ContainingBlock, inherited_floats: &[float::FloatBox]) -> Fragment {
        let mut margin = style.margin.map(|m| self.resolve(m, cb.width));
        let border = style.border_width;
        let padding = style.padding.map(|p| self.resolve(p, cb.width).max(0.0));
        let extras_w = border.sum_h() + padding.sum_h();

        let mut content_w = match style.width {
            Length::Auto => cb.width - margin.sum_h() - extras_w,
            Length::Px(v) => v,
            Length::Percent(p) => cb.width * p / 100.0,
        };
        // `border-box` 的显式宽度包含内边距与边框；`auto` 的既有口径不变。
        if style.box_sizing == zl_css::BoxSizing::BorderBox && style.width != Length::Auto {
            content_w -= extras_w;
        }
        content_w = self.clamp_dim(content_w, style.min_width, style.max_width, cb.width).max(0.0);
        let box_w = content_w + extras_w;

        // `margin: auto`：剩余空间为正时才分配
        let free = cb.width - box_w - margin.sum_h();
        if free > 0.0 {
            match (style.margin.left == Length::Auto, style.margin.right == Length::Auto) {
                (true, true) => {
                    margin.left = free / 2.0;
                    margin.right = free / 2.0;
                }
                (true, false) => margin.left = free,
                (false, true) => margin.right = free,
                _ => {}
            }
        }

        let left = x + margin.left;
        let inner_x = left + border.left + padding.left;
        let content_top = y + margin.top + border.top + padding.top;

        // 先登记已定位祖先的内边距盒：子节点布局时就能找到它（S6）。
        // 高度未知时退化为包含块高度，等盒高确定后再用真实值覆盖。
        if let Some(n) = node {
            if style.position != Position::Static {
                let provisional = Rect::new(
                    left + border.left,
                    y + margin.top + border.top,
                    (box_w - border.sum_h()).max(0.0),
                    match style.height {
                        Length::Px(v) => v,
                        Length::Percent(p) => cb.height.map_or(self.viewport_height, |h| h * p / 100.0),
                        Length::Auto => cb.height.unwrap_or(self.viewport_height),
                    },
                );
                self.positioned_boxes.borrow_mut().insert(n, provisional);
            }
        }

        let flow = self.children(node, style, content_w, inner_x, content_top, cb, inherited_floats);
        let mut children = flow.fragments;
        let mut auto_h = flow.height;

        // 父子外边距合并：仅 `height:auto` 且对应边没有 padding / border 时发生（B01）
        let can_collapse_top = style.height == Length::Auto && border.top == 0.0 && padding.top == 0.0;
        let can_collapse_bottom = style.height == Length::Auto && border.bottom == 0.0 && padding.bottom == 0.0;
        let used_top = if can_collapse_top {
            flow.first_top.map_or(margin.top, |top| margin::collapse(margin.top, top))
        } else {
            margin.top
        };
        let used_bottom = if can_collapse_bottom {
            margin::collapse(flow.last_bottom, margin.bottom)
        } else {
            margin.bottom
        };
        if can_collapse_top {
            if let Some(first_top) = flow.first_top {
                let shift = used_top - margin.top - first_top;
                for f in &mut children {
                    translate(f, 0.0, shift);
                    shift_flow(f, 0.0, shift);
                }
                // 不变量：父内容高 = 子片段平移后的流底部 − 父盒最终 top，再扣掉可合并的底外边距。
                // flow.height 以父内容顶 y 为基准，且可折叠时 y = y_outer + margin.top；
                // 父盒最终 top = y_outer + used_top；shift = used_top − margin.top − first_top。
                // 故 (y + flow.height + shift) − (y_outer + used_top) = flow.height − first_top，
                // shift 抵消掉了：多层合并时不能再扣一次（Round 2 B）。
                auto_h -= first_top;
            }
        }
        if can_collapse_bottom {
            auto_h -= flow.last_bottom;
        }
        margin.top = used_top;
        margin.bottom = used_bottom;

        let mut content_h = match style.height {
            Length::Px(v) => v,
            Length::Percent(p) => cb.height.map_or(auto_h, |h| h * p / 100.0),
            Length::Auto => auto_h,
        };
        content_h = self.clamp_dim(content_h, style.min_height, style.max_height, cb.height.unwrap_or(0.0)).max(0.0);

        let baseline = children.first().map_or(content_top, |c| c.baseline);
        let rect = Rect::new(left, y + margin.top, box_w, content_h + border.sum_v() + padding.sum_v());
        // 裁剪到内边距盒（B07）
        let clip = style.overflow.clips().then(|| Rect::new(
            left + border.left,
            rect.y + border.top,
            (rect.width - border.sum_h()).max(0.0),
            (rect.height - border.sum_v()).max(0.0),
        ));
        // 表格角色按元素标签判定（裁定 D-56）：UA 把这些标签设为 block，
        // computed display 不能用来识别表格；此处只覆盖片段类型，不改盒模型。
        let kind = match node.and_then(|n| self.dom.tag(n)) {
            Some("table") => FragmentKind::Table,
            Some("tr") => FragmentKind::Row,
            Some("td") | Some("th") => FragmentKind::Cell,
            Some(_) => FragmentKind::Block,
            None => FragmentKind::AnonymousBlock,
        };
        let mut frag = Fragment {
            kind,
            node,
            style: *style,
            rect,
            margin,
            padding,
            border,
            children,
            text: String::new(),
            baseline,
            clip,
            flow_rect: rect,
        };
        if style.position == Position::Relative {
            let (dx, dy) = positioned::relative_offset(style, cb.width, cb.height.unwrap_or(self.viewport_height));
            // 视觉偏移不写回 flow_rect：兄弟与父高度仍按未平移的流位置计算。
            translate(&mut frag, dx, dy);
        }
        if let Some(n) = node {
            if style.position != Position::Static {
                let r = frag.rect;
                let padding_box = Rect::new(
                    r.x + border.left,
                    r.y + border.top,
                    (r.width - border.sum_h()).max(0.0),
                    (r.height - border.sum_v()).max(0.0),
                );
                self.positioned_boxes.borrow_mut().insert(n, padding_box);
            }
        }
        frag
    }

    /// 布局一个块容器的子内容。
    // 容器尺寸、原点、包含块与继承的浮动都是一次布局的独立输入，合成结构体没有额外收益。
    #[allow(clippy::too_many_arguments)]
    fn children(&self, node: Option<NodeId>, style: &Style, width: f32, x: f32, y: f32, cb: ContainingBlock, inherited_floats: &[float::FloatBox]) -> Flow {
        // 列向 flex 的主轴必须是容器自身解析出的高度，不能借父级包含块高度（Round 2 A）。
        // row 方向保持原行为；column 的 auto 高度视为 indefinite，不分配 grow/shrink。
        let flex_axis = if style.flex_direction.is_row() {
            Some(width)
        } else {
            match style.height {
                Length::Px(v) => Some(v),
                Length::Percent(p) => cb.height.map(|h| h * p / 100.0),
                Length::Auto => None,
            }
        };
        let item_cb = ContainingBlock {
            width,
            height: if style.flex_direction.is_row() { cb.height } else { flex_axis.or(cb.height) },
        };
        let kids: &[NodeId] = node.map_or(&[], |n| self.dom.children(n));
        let in_flow: Vec<NodeId> = kids.iter().copied().filter(|&k| !self.is_out_of_flow(k)).collect();
        let out_of_flow: Vec<NodeId> = kids.iter().copied().filter(|&k| self.is_out_of_flow(k)).collect();

        // 表格在 flex 判定之前分派：识别只看元素标签，行组由 table 模块穿透（D-56）。
        if let Some(table) = node.filter(|&n| self.dom.tag(n) == Some("table")) {
            let mut flow = self.table_children(table, width, x, y);
            flow.fragments.extend(self.positioned_children(&out_of_flow, x, y, width, item_cb, style));
            return flow;
        }
        if self.is_flex_container(style) {
            let mut flow = self.flex_children(node, style, width, x, y, item_cb, flex_axis);
            flow.fragments.extend(self.positioned_children(&out_of_flow, x, y, width, item_cb, style));
            return flow;
        }
        // D-155：grid 守卫插在 flex 之后；11 页无 grid 容器 ⇒ 恒 false，控制流与 HEAD 一致。
        // 顺序必须 table → flex → grid → 行内/混合，display:flex 容器不会被误命中。
        if self.is_grid_container(style) {
            let mut flow = self.grid_children(node, style, width, x, y, item_cb);
            flow.fragments.extend(self.positioned_children(&out_of_flow, x, y, width, item_cb, style));
            return flow;
        }

        // 纯行内上下文：直接排成若干行
        if !in_flow.iter().any(|&k| self.is_block(k)) {
            let items = self.inline_items(&in_flow);
            let (inline, float_fragments, local_floats) = self.prepare_floats(&items, x, y, width);
            let mut active_floats = inherited_floats.to_vec();
            active_floats.extend(local_floats);
            let (fragments, height) = self.lines(&inline, width, x, y, style, &active_floats);
            let mut all = float_fragments;
            let float_bottom = all.iter().map(|f| f.rect.bottom() + f.margin.bottom).fold(f32::NEG_INFINITY, f32::max);
            all.extend(fragments);
            let height = height.max(if float_bottom.is_finite() { float_bottom - y } else { 0.0 });
            let mut flow = Flow { fragments: all, height: height.max(0.0), first_top: None, last_bottom: 0.0 };
            flow.fragments.extend(self.positioned_children(&out_of_flow, x, y, width, item_cb, style));
            return flow;
        }

        // 混合上下文：块级子元素依次向下排，连续的行内内容包进匿名块
        let anon_style = Style {
            display: Display::Block,
            background: zl_geom::Color::TRANSPARENT,
            width: Length::Auto,
            height: Length::Auto,
            min_width: Length::Auto,
            max_width: Length::Auto,
            min_height: Length::Auto,
            max_height: Length::Auto,
            margin: Edges::all(Length::Px(0.0)),
            padding: Edges::all(Length::Px(0.0)),
            border_width: zero_edges(),
            ..*style
        };

        let mut out: Vec<Fragment> = Vec::new();
        let mut floats: Vec<float::FloatBox> = inherited_floats.to_vec();
        let mut cursor = y;
        let mut run: Vec<Item> = Vec::new();
        let mut first_top: Option<f32> = None;
        let mut last_bottom = 0.0f32;
        let mut float_bottom = f32::NEG_INFINITY;

        let flush = |run: &mut Vec<Item>, cursor: &mut f32, out: &mut Vec<Fragment>, floats: &[float::FloatBox]| {
            // 块级盒子之间只含可折叠空白的匿名块不生成（CSS 2.1 §9.2.1.1）
            if run.is_empty() || run.iter().all(is_collapsible) {
                run.clear();
                return;
            }
            let items = std::mem::take(run);
            let (fragments, height) = self.lines(&items, width, x, *cursor, &anon_style, floats);
            let top = *cursor;
            let baseline = fragments.first().map_or(top, |f| f.baseline);
            out.push(Fragment {
                kind: FragmentKind::AnonymousBlock,
                node: None,
                style: anon_style,
                rect: Rect::new(x, top, width, height),
                margin: zero_edges(),
                padding: zero_edges(),
                border: zero_edges(),
                children: fragments,
                text: String::new(),
                baseline,
                clip: None,
                flow_rect: Rect::new(x, top, width, height),
            });
            *cursor += height;
        };

        for &k in &in_flow {
            let item_style = *self.style_of(k);
            if item_style.float != zl_css::Float::None {
                flush(&mut run, &mut cursor, &mut out, &floats);
                // 浮动盒一律块级化，即使原来是 div（display:block）
                let mut frag = self.atomic(k, &item_style, width, &floats);
                let (left_inset, right_inset) = float::insets(&floats, x, width, cursor, frag.rect.height.max(1.0));
                let fx = if item_style.float == zl_css::Float::Left {
                    x + left_inset
                } else {
                    x + width - right_inset - frag.rect.width - frag.margin.sum_h()
                };
                let (dx, dy) = (fx - frag.rect.x, cursor - frag.rect.y);
                translate(&mut frag, dx, dy);
                shift_flow(&mut frag, dx, dy);
                float_bottom = float_bottom.max(frag.rect.bottom() + frag.margin.bottom);
                floats.push(float::FloatBox::new(item_style.float, frag.rect, frag.margin));
                out.push(frag);
                continue;
            }
            if self.is_block(k) {
                flush(&mut run, &mut cursor, &mut out, &floats);
                let clear_before = float::clear_y(&floats, cursor, item_style.clear);
                // 增量路径：干净子树按流原点差值整体平移，其余仍走原布局算法。
                if let Some(entry) = self.reuse.get(&k) {
                    if self.can_reuse(k, &item_style, width, entry) {
                        let mut frag = entry.fragment.clone();
                        let (dx, dy) = (x - entry.flow_origin.0, clear_before - entry.flow_origin.1);
                        if dx != 0.0 || dy != 0.0 {
                            translate(&mut frag, dx, dy);
                            shift_flow(&mut frag, dx, dy);
                        }
                        if let Some(prev) = out.last().filter(|p| p.kind == FragmentKind::Block && p.node.is_some() && p.style.float == zl_css::Float::None) {
                            let merged = margin::collapse(prev.margin.bottom, frag.margin.top);
                            let target_top = prev.flow_rect.bottom() + merged;
                            let shift = target_top - frag.flow_rect.y;
                            if shift != 0.0 {
                                translate(&mut frag, 0.0, shift);
                                shift_flow(&mut frag, 0.0, shift);
                            }
                        }
                        if first_top.is_none() && out.iter().all(|f| f.kind == FragmentKind::AnonymousBlock) {
                            first_top = Some(frag.margin.top);
                        }
                        cursor = frag.flow_rect.bottom() + frag.margin.bottom;
                        last_bottom = frag.margin.bottom;
                        out.push(frag);
                        continue;
                    }
                }
                let mut frag = self.block(x, clear_before, Some(k), &item_style, item_cb, &floats);
                // 兄弟外边距合并：把后一个盒子提到「前一个底边 + 合并值」的位置
                if let Some(prev) = out.last().filter(|p| p.kind == FragmentKind::Block && p.node.is_some() && p.style.float == zl_css::Float::None) {
                    let merged = margin::collapse(prev.margin.bottom, frag.margin.top);
                    let target_top = prev.flow_rect.bottom() + merged;
                    let shift = target_top - frag.flow_rect.y;
                    if shift.abs() > 0.0 {
                        translate(&mut frag, 0.0, shift);
                        shift_flow(&mut frag, 0.0, shift);
                    }
                }
                if first_top.is_none() && out.iter().all(|f| f.kind == FragmentKind::AnonymousBlock) {
                    first_top = Some(frag.margin.top);
                }
                cursor = frag.flow_rect.bottom() + frag.margin.bottom;
                last_bottom = frag.margin.bottom;
                out.push(frag);
            } else if let Some(item) = self.inline_item(k) {
                run.push(item);
            }
        }
        flush(&mut run, &mut cursor, &mut out, &floats);

        let height = (cursor - y).max(if float_bottom.is_finite() { float_bottom - y } else { 0.0 });
        let mut flow = Flow { fragments: out, height: height.max(0.0), first_top, last_bottom };
        flow.fragments.extend(self.positioned_children(&out_of_flow, x, y, width, item_cb, style));
        flow
    }

    /// 把浮动从行内内容里摘出来，先布局好，再让文字绕排。
    fn prepare_floats(&self, items: &[Item], x: f32, y: f32, width: f32) -> (Vec<Item>, Vec<Fragment>, Vec<float::FloatBox>) {
        let mut rest = Vec::new();
        let mut fragments = Vec::new();
        let mut floats = Vec::new();
        for item in items {
            match item {
                Item::Atomic { node, style } if style.float != zl_css::Float::None => {
                    let mut frag = self.atomic(*node, style, width, &[]);
                    // 每放一个浮动就立刻登记，后续浮动按当前左右内缩继续排（S7）
                    let (left_inset, right_inset) = float::insets(&floats, x, width, y, frag.rect.height.max(1.0));
                    let fx = if style.float == zl_css::Float::Left {
                        x + left_inset
                    } else {
                        x + width - right_inset - frag.rect.width - frag.margin.sum_h()
                    };
                    let (dx, dy) = (fx - frag.rect.x, y - frag.rect.y);
                    translate(&mut frag, dx, dy);
                    shift_flow(&mut frag, dx, dy);
                    floats.push(float::FloatBox::new(style.float, frag.rect, frag.margin));
                    fragments.push(frag);
                    rest.push(Item::FloatPlaceholder);
                }
                other => rest.push(other.clone()),
            }
        }
        (rest, fragments, floats)
    }

    /// 摆放脱离正常流的绝对 / 固定定位子元素。
    // 参数都是定位所需的独立输入（节点、原点、包含块、父样式），合成结构体没有额外收益。
    #[allow(clippy::too_many_arguments)]
    fn positioned_children(&self, nodes: &[NodeId], x: f32, y: f32, width: f32, cb: ContainingBlock, parent_style: &Style) -> Vec<Fragment> {
        let mut out = Vec::new();
        for &k in nodes {
            let style = *self.style_of(k);
            let mut frag = self.block(0.0, y, Some(k), &style, cb, &[]);
            let (cb_x, cb_y, cb_w, cb_h) = if style.position == Position::Fixed {
                (0.0, 0.0, self.viewport_width, self.viewport_height)
            } else {
                // 沿祖先链从近到远查已定位祖先的内边距盒（S6）。
                let boxes = self.positioned_boxes.borrow();
                let found = self.dom.ancestors(k).find_map(|ancestor| boxes.get(&ancestor).copied());
                drop(boxes);
                match found {
                    Some(r) => (r.x, r.y, r.width, r.height),
                    None => {
                        let pad = parent_style.padding.map(|p| self.resolve(p, cb.width).max(0.0));
                        let border = parent_style.border_width;
                        // 没有已定位祖先时回退到父盒的内边距盒
                        (x - pad.left - border.left, y - pad.top - border.top, width + pad.sum_h() + border.sum_h(), cb.height.unwrap_or(self.viewport_height) + pad.sum_v() + border.sum_v())
                    }
                }
            };
            let size = (frag.rect.width + frag.margin.sum_h(), frag.rect.height + frag.margin.sum_v());
            let (ox, oy) = positioned::absolute_origin(&style, (cb_x, cb_y, cb_w, cb_h), size, (x, y));
            let (dx, dy) = (ox - frag.rect.x + frag.margin.left, oy - frag.rect.y + frag.margin.top);
            translate(&mut frag, dx, dy);
            sync_flow(&mut frag);
            // visibility:hidden 仍占位，只是不绘制
            out.push(frag);
        }
        out
    }

    /// 把一个行内级节点转成行内内容；不是行内内容（块级或 `display: none`）时返回 `None`。
    fn inline_item(&self, node: NodeId) -> Option<Item> {
        if let Some(text) = self.dom.text(node) {
            return Some(Item::Text { node, text: text.to_string() });
        }
        let style = self.styles.get(node)?;
        match style.display {
            // D-161：Grid 不生成行内内容；InlineGrid 作为行内原子盒，与 inline-block 同口径。
            Display::None | Display::Block | Display::Flex | Display::Grid => None,
            Display::InlineBlock | Display::InlineFlex | Display::InlineGrid => Some(Item::Atomic { node, style: Box::new(*style) }),
            Display::Inline => {
                if self.dom.tag(node) == Some("br") {
                    return Some(Item::Break);
                }
                Some(Item::Inline { node, children: self.inline_items(self.dom.children(node)) })
            }
        }
    }

    fn inline_items(&self, nodes: &[NodeId]) -> Vec<Item> {
        nodes.iter().filter_map(|&n| self.inline_item(n)).collect()
    }

    /// 布局 `inline-block`：宽度未指定时收缩到内容宽度。
    fn atomic(&self, node: NodeId, style: &Style, available: f32, inherited_floats: &[float::FloatBox]) -> Fragment {
        let frag = self.block(0.0, 0.0, Some(node), style, ContainingBlock { width: available, height: None }, inherited_floats);
        if style.width != Length::Auto {
            return frag;
        }
        let natural = self.intrinsic_width(&frag);
        let current = frag.rect.width - frag.padding.sum_h() - frag.border.sum_h();
        if natural + 0.01 < current {
            // 包含块宽度 = 内容宽度 + padding + border + margin，否则内边距会被扣两次
            let extras = frag.padding.sum_h() + frag.border.sum_h() + frag.margin.sum_h();
            self.block(0.0, 0.0, Some(node), style, ContainingBlock { width: natural + extras, height: None }, inherited_floats)
        } else {
            frag
        }
    }

    /// 内容所需的最大宽度（max-content 的近似值）。
    fn intrinsic_width(&self, frag: &Fragment) -> f32 {
        let mut right: Option<f32> = None;
        for child in &frag.children {
            let r = match child.kind {
                FragmentKind::Block => child.rect.right() + child.margin.right,
                _ => self.fragment_right(child),
            };
            right = Some(right.map_or(r, |m: f32| m.max(r)));
        }
        let origin = frag.rect.x + frag.border.left + frag.padding.left;
        right.map_or(0.0, |r| (r - origin).max(0.0))
    }

    fn fragment_right(&self, frag: &Fragment) -> f32 {
        match frag.kind {
            FragmentKind::Text => frag.rect.right(),
            _ => frag.children.iter().map(|c| self.fragment_right(c)).fold(frag.rect.x, f32::max),
        }
    }

    fn flatten(&self, items: &[Item], container: &Style, stack: &mut Vec<NodeId>, out: &mut Vec<Atom>, available: f32) {
        for item in items {
            match item {
                Item::Break => out.push(Atom { kind: AtomKind::Break, source: None, style: *container, stack: stack.clone(), width: 0.0, glue_before: false, glue_after: false }),
                Item::FloatPlaceholder => {}
                Item::Text { node, text } => {
                    let style = stack.last().map_or(*container, |n| *self.style_of(*n));
                    for (piece, is_space) in split_text(text) {
                        let width = self.text.advance(&piece, style.font_size);
                        let (glue_before, glue_after) = if is_space {
                            (false, false)
                        } else {
                            let mut chars = piece.chars();
                            let first = chars.next().unwrap_or(' ');
                            let last = piece.chars().last().unwrap_or(first);
                            (no_break_before(first), no_break_after(last))
                        };
                        let kind = if is_space { AtomKind::Space } else { AtomKind::Word(piece) };
                        if let AtomKind::Word(word) = &kind {
                            // 行尾的左括号要跟下一个词走：把末尾的开启标点拆成独立原子（S8）。
                            let mut cut = word.len();
                            for (i, ch) in word.char_indices().rev() {
                                if no_break_after(ch) {
                                    cut = i;
                                } else {
                                    break;
                                }
                            }
                            if cut > 0 && cut < word.len() {
                                let head = word[..cut].to_string();
                                let tail = word[cut..].to_string();
                                let head_width = self.text.advance(&head, style.font_size);
                                let head_glue_after = head.chars().last().is_some_and(no_break_after);
                                out.push(Atom {
                                    kind: AtomKind::Word(head),
                                    source: Some(*node),
                                    style,
                                    stack: stack.clone(),
                                    width: head_width,
                                    glue_before,
                                    glue_after: head_glue_after,
                                });
                                out.push(Atom {
                                    kind: AtomKind::Word(tail),
                                    source: Some(*node),
                                    style,
                                    stack: stack.clone(),
                                    width: width - head_width,
                                    glue_before: false,
                                    glue_after: true,
                                });
                                continue;
                            }
                        }
                        out.push(Atom { kind, source: Some(*node), style, stack: stack.clone(), width, glue_before, glue_after });
                    }
                }
                Item::Inline { node, children } => {
                    stack.push(*node);
                    self.flatten(children, container, stack, out, available);
                    stack.pop();
                }
                Item::Atomic { node, style } => {
                    let frag = self.atomic(*node, style, available, &[]);
                    let width = frag.rect.width + frag.margin.sum_h();
                    out.push(Atom { kind: AtomKind::Atomic(Box::new(frag)), source: Some(*node), style: **style, stack: stack.clone(), width, glue_before: false, glue_after: false });
                }
            }
        }
    }

    /// 让末尾的开启标点跟随后面的行内元素一起成组，避免它单独占一个文本片段（S8）。
    fn normalize_glue(atoms: &mut [Atom]) {
        for i in 0..atoms.len().saturating_sub(1) {
            if !atoms[i].glue_after {
                continue;
            }
            if atoms[i + 1].stack.len() > atoms[i].stack.len() {
                atoms[i].stack = atoms[i + 1].stack.clone();
                atoms[i].source = atoms[i + 1].source;
                atoms[i].style = atoms[i + 1].style;
            }
        }
    }

    /// 行内格式化上下文：断行并定位。返回 (片段, 总高度)。
    fn lines(&self, items: &[Item], width: f32, x: f32, y: f32, container: &Style, floats: &[float::FloatBox]) -> (Vec<Fragment>, f32) {
        let mut atoms = Vec::new();
        self.flatten(items, container, &mut Vec::new(), &mut atoms, width);
        Self::normalize_glue(&mut atoms);
        if atoms.is_empty() {
            return (Vec::new(), 0.0);
        }

        // 断行：每一行是 (atom 下标, x 坐标) 的列表
        let can_wrap = matches!(container.white_space, WhiteSpace::Normal | WhiteSpace::PreLine | WhiteSpace::PreWrap);
        let (strut_baseline, strut_height, _) = self.box_metrics(container);
        let mut lines: Vec<Vec<(usize, f32)>> = Vec::new();
        let mut current: Vec<(usize, f32)> = Vec::new();
        let mut cursor = 0.0f32;
        // 行内的空格先挂起：只有后面还有词时才真正占位，落在行尾则丢弃
        let mut pending_space: Option<(usize, f32)> = None;
        let mut line_top = y;
        let mut line_limit = width;
        let mut line_ready = false;
        let mut i = 0;
        while i < atoms.len() {
            if current.is_empty() && !line_ready {
                let (l, r) = float::insets(floats, x, width, line_top, strut_height);
                line_limit = (width - l - r).max(1.0);
                line_ready = true;
            }
            match atoms[i].kind {
                AtomKind::Break => {
                    lines.push(std::mem::take(&mut current));
                    cursor = 0.0;
                    line_top += strut_height;
                    line_ready = false;
                    pending_space = None;
                    i += 1;
                    continue;
                }
                AtomKind::Space => {
                    if !current.is_empty() && pending_space.is_none() {
                        pending_space = Some((i, cursor));
                        cursor += atoms[i].width;
                    }
                    i += 1;
                    continue;
                }
                _ => {}
            }
            let overflow = !current.is_empty() && can_wrap && cursor + atoms[i].width > line_limit + 0.01;
            if overflow {
                // 标点禁则：`,hsl()` 的逗号不能单独落到下一行，`(` 不能留在上一行（B11）
                let mut break_pos = None;
                if !atoms[i].glue_before {
                    if let Some(&(last, _)) = current.last() {
                        if atoms[last].glue_after {
                            break_pos = Some(current.len() - 1);
                        }
                    }
                }
                match break_pos {
                    Some(pos) if pos > 0 => {
                        let tail = current.split_off(pos);
                        lines.push(std::mem::take(&mut current));
                        current = tail;
                        cursor = current.iter().map(|&(idx, _)| atoms[idx].width).sum();
                        line_top += strut_height;
                        line_ready = false;
                        pending_space = None;
                    }
                    Some(0) => {
                        // 整行只有一个开启标点：让它悬挂到下一词，绝不推空行（S8）
                    }
                    Some(_) => unreachable!("break_pos 只在非空行里产生"),
                    None if atoms[i].glue_before => {
                        // 让标点悬挂在当前行末，下一词再断行
                    }
                    None => {
                        lines.push(std::mem::take(&mut current));
                        cursor = 0.0;
                        line_top += strut_height;
                        line_ready = false;
                        pending_space = None;
                    }
                }
            }
            if current.is_empty() && !line_ready {
                let (l, r) = float::insets(floats, x, width, line_top, strut_height);
                line_limit = (width - l - r).max(1.0);
                line_ready = true;
            }
            // 紧急断行：一个词自己就比行还宽时按字符硬切（至少留一个字符）
            if can_wrap && current.is_empty() && atoms[i].width > line_limit + 0.01 {
                if let AtomKind::Word(word) = &atoms[i].kind {
                    let font_size = atoms[i].style.font_size;
                    let mut used = 0.0;
                    let mut split = 0;
                    for (idx, ch) in word.char_indices() {
                        let advance = self.text.advance(&ch.to_string(), font_size);
                        // 禁则标点不能成为下一行的首字符：宁可让它悬挂在本行末。
                        if idx > 0 && used + advance > line_limit + 0.01 && !no_break_before(ch) {
                            break;
                        }
                        used += advance;
                        split = idx + ch.len_utf8();
                    }
                    if split > 0 && split < word.len() {
                        let tail = split_atom(&atoms[i], word[..split].to_string(), used, word[split..].to_string(), self.text.advance(&word[split..], font_size));
                        atoms[i] = tail.0;
                        atoms.insert(i + 1, tail.1);
                    }
                }
            }
            if let Some(space) = pending_space.take() {
                current.push(space);
            }
            current.push((i, cursor));
            cursor += atoms[i].width;
            i += 1;
        }
        if !current.is_empty() {
            lines.push(current);
        }

        // 定位：行盒高度由其中最高的行内盒决定，基线对齐
        let mut out = Vec::new();
        let mut top = y;
        for placed in lines {
            let mut ascent = strut_baseline;
            let mut descent = strut_height - strut_baseline;
            let mut line_width = 0.0f32;
            let (l, r) = float::insets(floats, x, width, top, strut_height);
            let available = (width - l - r).max(1.0);
            for &(i, px) in &placed {
                let atom = &atoms[i];
                let (b, h) = match &atom.kind {
                    AtomKind::Atomic(frag) => {
                        let outer = frag.rect.height + frag.margin.sum_v();
                        if matches!(atom.style.vertical_align, VerticalAlign::Baseline) {
                            (outer, outer)
                        } else {
                            // 顶/中/底对齐不参与基线计算，只撑高行盒
                            (strut_baseline, (outer - strut_baseline).max(descent))
                        }
                    }
                    _ => {
                        for &ancestor in &atom.stack {
                            let (b, h, _) = self.box_metrics(self.style_of(ancestor));
                            ascent = ascent.max(b);
                            descent = descent.max(h - b);
                        }
                        let (b, h, _) = self.box_metrics(&atom.style);
                        (b, h)
                    }
                };
                ascent = ascent.max(b);
                descent = descent.max(h - b);
                if !matches!(atom.kind, AtomKind::Space) {
                    line_width = line_width.max(px + atom.width);
                }
            }
            let baseline = top + ascent;
            let line_height = ascent + descent;
            let offset = match container.text_align {
                TextAlign::Center => ((available - line_width) / 2.0).max(0.0),
                TextAlign::End => (available - line_width).max(0.0),
                TextAlign::Start => 0.0,
            };
            out.extend(self.build(&atoms, &placed, 0, baseline, x + l + offset, top, line_height));
            top += line_height;
        }
        (out, top - y)
    }

    /// 按行内元素的嵌套关系，把一行里的原子组装成片段树。`x0` 是这一行的左边缘，
    /// `placed` 里的 x 是相对它的偏移。
    // 行盒的定位信息（基线、左边缘、顶边、行高）直接作为参数传入，避免为一次性调用建结构体。
    #[allow(clippy::too_many_arguments)]
    fn build(&self, atoms: &[Atom], placed: &[(usize, f32)], level: usize, baseline: f32, x0: f32, line_top: f32, line_height: f32) -> Vec<Fragment> {
        let mut out = Vec::new();
        let mut i = 0;
        while i < placed.len() {
            let (ai, ax) = (placed[i].0, x0 + placed[i].1);
            let atom = &atoms[ai];
            if atom.stack.len() == level {
                match &atom.kind {
                    AtomKind::Atomic(frag) => {
                        let mut frag = (**frag).clone();
                        // 默认基线是行内块的下外边距边缘；top/middle/bottom 按行盒定位（B08）
                        let dy = match atom.style.vertical_align {
                            VerticalAlign::Top => line_top - frag.rect.y,
                            VerticalAlign::Middle => baseline - frag.rect.height / 2.0 - frag.rect.y,
                            VerticalAlign::Bottom => line_top + line_height - frag.rect.bottom(),
                            VerticalAlign::Super => baseline - frag.rect.bottom() - frag.style.font_size * 0.3,
                            VerticalAlign::Sub => baseline - frag.rect.bottom() + frag.style.font_size * 0.2,
                            VerticalAlign::Length(length) => {
                                let px = match length {
                                    Length::Px(v) => v,
                                    Length::Percent(p) => frag.style.font_size * p / 100.0,
                                    Length::Auto => 0.0,
                                };
                                baseline - frag.rect.bottom() - px
                            }
                            VerticalAlign::Baseline => baseline - frag.margin.bottom - frag.rect.bottom(),
                        };
                        let dx = ax - frag.rect.x;
                        translate(&mut frag, dx, dy);
                        shift_flow(&mut frag, dx, dy);
                        out.push(frag);
                        i += 1;
                    }
                    _ => {
                        // 同一文本节点的相邻原子合并成一个文本片段
                        let mut text = String::new();
                        let start = ax;
                        let mut end = ax;
                        while i < placed.len() {
                            let (bj, bx) = (placed[i].0, x0 + placed[i].1);
                            let b = &atoms[bj];
                            if b.stack.len() != level || b.source != atom.source {
                                break;
                            }
                            match &b.kind {
                                AtomKind::Word(w) => text.push_str(w),
                                AtomKind::Space => text.push(' '),
                                _ => break,
                            }
                            end = bx + b.width;
                            i += 1;
                        }
                        let (b, h, _) = self.box_metrics(&atom.style);
                        out.push(Fragment {
                            kind: FragmentKind::Text,
                            node: atom.source,
                            style: atom.style,
                            rect: Rect::new(start, baseline - b, (end - start).max(0.0), h),
                            margin: zero_edges(),
                            padding: zero_edges(),
                            border: zero_edges(),
                            children: Vec::new(),
                            text,
                            baseline,
                            clip: None,
                            flow_rect: Rect::new(start, baseline - b, (end - start).max(0.0), h),
                        });
                    }
                }
                continue;
            }
            // 行内元素：取这一行里连续属于同一个行内元素的原子
            let head = atom.stack[level];
            let start = i;
            while i < placed.len() && atoms[placed[i].0].stack.len() > level && atoms[placed[i].0].stack[level] == head {
                i += 1;
            }
            let children = self.build(atoms, &placed[start..i], level + 1, baseline, x0, line_top, line_height);
            let (_, _, metrics) = self.box_metrics(self.style_of(head));
            // 行内盒的背景覆盖字体内容区（ascent + descent），而不是整个行高
            let left = children.first().map_or(ax, |c| c.rect.x);
            let right = children.last().map_or(ax, |c| c.rect.right());
            out.push(Fragment {
                kind: FragmentKind::InlineBox,
                node: Some(head),
                style: *self.style_of(head),
                rect: Rect::new(left, baseline - metrics.ascent, (right - left).max(0.0), metrics.ascent + metrics.descent),
                margin: zero_edges(),
                padding: zero_edges(),
                border: zero_edges(),
                children,
                text: String::new(),
                baseline,
                clip: None,
                flow_rect: Rect::new(left, baseline - metrics.ascent, (right - left).max(0.0), metrics.ascent + metrics.descent),
            });
        }
        out
    }

    /// 组装文档根片段；全量与增量共用这一段，保证两者输出逐字节同源。
    fn document(&self) -> LayoutTree {
        // 文档根没有自身的样式：用初始值作为包含块
        let root_style = Style { display: Display::Block, ..Style::INITIAL };
        let document = self.dom.document();
        let flow = self.children(
            Some(document),
            &root_style,
            self.viewport_width,
            0.0,
            0.0,
            ContainingBlock { width: self.viewport_width, height: Some(self.viewport_height) },
            &[],
        );
        let children = flow.fragments;
        let height = flow.height;
        let baseline = children.first().map_or(0.0, |c| c.baseline);
        LayoutTree {
            root: Fragment {
                kind: FragmentKind::Block,
                node: Some(document),
                style: root_style,
                rect: Rect::new(0.0, 0.0, self.viewport_width, height),
                margin: zero_edges(),
                padding: zero_edges(),
                border: zero_edges(),
                children,
                text: String::new(),
                baseline,
                clip: None,
                flow_rect: Rect::new(0.0, 0.0, self.viewport_width, height),
            },
            content_width: self.viewport_width,
            content_height: height,
        }
    }
}

/// 对样式化后的文档做布局，视口宽度为 `viewport_width`。
///
/// 视口高度取 600px；需要精确视口高度的调用方（例如浏览器窗口）应使用 [`layout_viewport`]。
pub fn layout(dom: &Dom, styles: &StyleTree, viewport_width: f32, text: &dyn TextEngine) -> LayoutTree {
    layout_viewport(dom, styles, viewport_width, 600.0, text)
}

/// 对样式化后的文档做布局，同时给出视口高度（固定定位与 vh 单位需要）。
pub fn layout_viewport(dom: &Dom, styles: &StyleTree, viewport_width: f32, viewport_height: f32, text: &dyn TextEngine) -> LayoutTree {
    let layouter = Layouter {
        dom,
        styles,
        text,
        viewport_width,
        viewport_height,
        positioned_boxes: RefCell::new(HashMap::new()),
        reuse: HashMap::new(),
    };
    layouter.document()
}

// ---- 导出序列化（裁定 C-21：序列化器放在数据所在的 crate）----

/// 把 `f32` 坐标写成 `f64` 最短往返值，避免 `f32` 的十进制噪声。
fn json_float(value: f32) -> zl_json::Value {
    zl_json::Value::Float(f64::from(value))
}

/// 把矩形写成固定键序（x/y/width/height）的对象。
fn json_rect(rect: Rect) -> zl_json::Value {
    use zl_json::Value;
    let mut out = Value::object();
    out.insert("x", json_float(rect.x));
    out.insert("y", json_float(rect.y));
    out.insert("width", json_float(rect.width));
    out.insert("height", json_float(rect.height));
    out
}

/// 把四边值写成固定键序（top/right/bottom/left）的对象。
fn json_edges(edges: Edges<f32>) -> zl_json::Value {
    use zl_json::Value;
    let mut out = Value::object();
    out.insert("top", json_float(edges.top));
    out.insert("right", json_float(edges.right));
    out.insert("bottom", json_float(edges.bottom));
    out.insert("left", json_float(edges.left));
    out
}

impl Fragment {
    /// 把一个片段（含子树）导出为 `zl_json::Value`，键序固定。
    fn to_json_value(&self) -> zl_json::Value {
        use zl_json::Value;
        let mut out = Value::object();
        out.insert("kind", Value::String(format!("{:?}", self.kind)));
        match self.node {
            Some(node) => out.insert("node", Value::Int(i64::from(node.0))),
            None => out.insert("node", Value::Null),
        }
        out.insert("rect", json_rect(self.rect));
        out.insert("flow_rect", json_rect(self.flow_rect));
        out.insert("margin", json_edges(self.margin));
        out.insert("padding", json_edges(self.padding));
        out.insert("border", json_edges(self.border));
        out.insert("baseline", json_float(self.baseline));
        out.insert("text", Value::String(self.text.clone()));
        match self.clip {
            Some(clip) => out.insert("clip", json_rect(clip)),
            None => out.insert("clip", Value::Null),
        }
        out.insert(
            "children",
            Value::Array(self.children.iter().map(Fragment::to_json_value).collect()),
        );
        out
    }
}

impl LayoutTree {
    /// 把布局树导出为 `zl_json::Value`（裁定 C-21）。
    ///
    /// 只导出不可变的布局结果，不含任何 HashMap / RefCell 中间状态，
    /// 因此冻结输入下两次导出逐字节相同。
    pub fn to_json(&self) -> zl_json::Value {
        use zl_json::Value;
        let mut out = Value::object();
        out.insert("content_width", json_float(self.content_width));
        out.insert("content_height", json_float(self.content_height));
        out.insert("root", self.root.to_json_value());
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zl_css::compute_styles;
    use zl_html::parse;
    use zl_text::BitmapFont;

    fn layout_html(html: &str, width: f32) -> LayoutTree {
        let dom = parse(html.as_bytes());
        let styles = compute_styles(&dom, &[], width, 600.0);
        layout(&dom, &styles, width, &BitmapFont)
    }

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.05
    }

    #[test]
    fn to_json_同输入逐字节相同且坐标用f64展开() {
        let a = layout_html("<div style='width: 200px'><p>hi</p></div>", 800.0);
        let b = layout_html("<div style='width: 200px'><p>hi</p></div>", 800.0);
        let ja = zl_json::to_string(&a.to_json());
        let jb = zl_json::to_string(&b.to_json());
        assert_eq!(ja, jb, "冻结输入下布局导出必须逐字节相同");
        let value = a.to_json();
        assert!(value.get("content_width").is_some());
        assert!(value.get("content_height").is_some());
        assert!(value.get("root").is_some());
        // 布局坐标必须是 Float（f64 最短往返），不是 Int。
        assert!(matches!(value.get("content_width"), Some(zl_json::Value::Float(_))));
    }

    #[test]
    fn blocks_stack_vertically_with_margins() {
        let tree = layout_html("<div style='width: 200px'><div style='height: 10px'></div><div style='height: 20px; margin-top: 5px'></div></div>", 800.0);
        let outer = &tree.root.children[0];
        assert!(close(outer.rect.width, 200.0));
        assert!(close(outer.rect.height, 35.0));
        let (a, b) = (&outer.children[0], &outer.children[1]);
        assert!((close(a.rect.y, 0.0) && close(a.rect.height, 10.0)), "{:?}", a.rect);
        assert!((close(b.rect.y, 15.0) && close(b.rect.height, 20.0)), "{:?}", b.rect);
        assert!(close(tree.content_height, 35.0));
    }

    #[test]
    fn auto_margins_center_fixed_width() {
        let tree = layout_html("<div style='width: 100px; height: 10px; margin: 0 auto'></div>", 300.0);
        let div = &tree.root.children[0];
        assert!(close(div.rect.x, 100.0), "{:?}", div.rect);
    }

    #[test]
    fn padding_and_border_reduce_content_box() {
        let tree = layout_html("<div style='padding: 10px 20px; border: 5px solid black'><div style='height: 8px'></div></div>", 200.0);
        let outer = &tree.root.children[0];
        let inner = &outer.children[0];
        assert!(close(inner.rect.x, 25.0), "{:?}", inner.rect);
        assert!(close(inner.rect.y, 15.0));
        assert!(close(inner.rect.width, 150.0), "200 - 2*(20 + 5)");
        assert!(close(outer.rect.height, 8.0 + 30.0));
    }

    #[test]
    fn text_wraps_at_container_width() {
        // 16px 点阵字体：每字符步进 12px。"aaa bbb ccc" 在 120px 宽里断成两行
        let tree = layout_html("<div style='width: 120px'>aaa bbb ccc</div>", 800.0);
        let div = &tree.root.children[0];
        assert!(close(div.rect.height, 32.0), "two lines of 16px: {:?}", div.rect);
        let texts: Vec<&str> = div.children.iter().map(|c| c.text.as_str()).collect();
        assert_eq!(texts, vec!["aaa bbb", "ccc"]);
        assert!(close(div.children[1].rect.y, 16.0));
    }

    #[test]
    fn nested_inline_boxes_split_by_line() {
        // 行高 16px：96px 能放下 ab <b>cd</b> e f，72px 放不下最后一个词
        let tree = layout_html("<div style='width: 72px'>ab<b>cd</b>e f</div>", 800.0);
        let div = &tree.root.children[0];
        assert!(close(div.rect.height, 32.0), "{div}");
        // 第一行：ab <b>cd</b> e   第二行：f
        assert_eq!(div.children[0].text, "ab");
        assert_eq!(div.children[1].kind, FragmentKind::InlineBox);
        assert_eq!(div.children[1].children[0].text, "cd");
        assert_eq!(div.children[2].text, "e");
        assert_eq!(div.children[3].text, "f");
        assert!(close(div.children[3].rect.y, 16.0));
    }

    #[test]
    fn whitespace_between_blocks_takes_no_space() {
        let tree = layout_html("<div>\n  <p>a</p>\n\n  <p>b</p>\n</div>", 800.0);
        let div = &tree.root.children[0];
        // 两个 p 各带 UA 的 16px 上下外边距：相邻外边距合并为 16，第二个 p 落到 y=16+16+16=48；
        // 父 div 的首尾外边距也参与合并，盒子高度从 80 降到 48；文档仍含最后一个 16px 外边距
        assert_eq!(div.children.len(), 2);
        assert!(close(tree.content_height, 80.0), "{tree}");
        assert!(close(div.children[1].rect.y, 48.0), "{div}");
    }

    #[test]
    fn inline_content_between_blocks_is_wrapped_in_anonymous_block() {
        let tree = layout_html("<div><p>a</p>loose text<b>!</b><p>b</p></div>", 800.0);
        let div = &tree.root.children[0];
        let kinds: Vec<FragmentKind> = div.children.iter().map(|c| c.kind).collect();
        assert_eq!(kinds, vec![FragmentKind::Block, FragmentKind::AnonymousBlock, FragmentKind::Block]);
        let anon = &div.children[1];
        assert_eq!(anon.children[0].text, "loose text");
        assert_eq!(anon.children[1].kind, FragmentKind::InlineBox);
        // 接在第一个 p 之后：16px 上边距 + 16px 行 + 16px 下边距
        assert!(close(anon.rect.y, 48.0), "{tree}");
    }

    #[test]
    fn inline_block_is_atomic_and_shrinks_to_fit() {
        let tree = layout_html("<div>x <span style='display: inline-block; padding: 4px; background: red'>hi</span> y</div>", 800.0);
        let div = &tree.root.children[0];
        let kinds: Vec<FragmentKind> = div.children.iter().map(|c| c.kind).collect();
        assert_eq!(kinds, vec![FragmentKind::Text, FragmentKind::Block, FragmentKind::Text], "{div}");
        let atomic = &div.children[1];
        assert!(close(atomic.rect.width, 24.0 + 8.0), "two 12px glyphs plus padding: {:?}", atomic.rect);
        assert!(close(atomic.rect.height, 16.0 + 8.0));
        // 行内块高 24px、基线在其下外边距边缘；文本下伸到基线下 3px，把行高撑到 27px
        assert!(close(atomic.rect.y, 0.0));
        assert!(close(div.rect.height, 27.0));
        assert!(close(div.children[0].rect.y, 11.0), "text sits at the bottom: {:?}", div.children[0].rect);
    }

    #[test]
    fn line_break_respects_cjk_rules() {
        assert_eq!(split_text("你好，世界"), vec![("你".to_string(), false), ("好，".to_string(), false), ("世".to_string(), false), ("界".to_string(), false)]);
        assert_eq!(split_text("a  \n b  "), vec![("a".to_string(), false), (" ".to_string(), true), ("b".to_string(), false), (" ".to_string(), true)], "trailing space is kept for the line breaker");
        assert_eq!(split_text("  "), vec![(" ".to_string(), true)]);
        assert_eq!(split_text("（注）"), vec![("（注）".to_string(), false)]);

        let tree = layout_html("<div style='width: 36px'>中文测试</div>", 800.0);
        let div = &tree.root.children[0];
        // 每行放得下三个「豆腐块」步进（12px）
        let texts: Vec<&str> = div.children.iter().map(|c| c.text.as_str()).collect();
        assert_eq!(texts, vec!["中文测", "试"]);
    }

    #[test]
    fn text_align_and_line_height() {
        let tree = layout_html("<div style='width: 200px; text-align: center; line-height: 24px'>ab</div>", 800.0);
        let div = &tree.root.children[0];
        assert!(close(div.children[0].rect.x, 88.0), "(200 - 24) / 2: {:?}", div.children[0].rect);
        assert!(close(div.rect.height, 24.0));
    }

    #[test]
    fn space_next_to_inline_elements() {
        // 文本节点末尾的空格后面紧跟行内元素：空格必须保留
        let tree = layout_html("<div>ab <b>cd</b> <i>ef</i></div>", 800.0);
        let div = &tree.root.children[0];
        assert_eq!(div.children.len(), 4, "{div}");
        assert_eq!(div.children[0].text, "ab ");
        assert_eq!(div.children[1].kind, FragmentKind::InlineBox);
        assert!(close(div.children[1].rect.x, 36.0), "ab + space: {:?}", div.children[1].rect);
        assert!(close(div.children[2].rect.x, 60.0), "cd + space: {:?}", div.children[2].rect);
        assert_eq!(div.children[3].children[0].text, "ef");

        // 但落在行尾的空格不占位：第二行从 x=0 开始
        let tree = layout_html("<div style='width: 60px'>ab <b>c</b> <i>d</i></div>", 800.0);
        let div = &tree.root.children[0];
        let last = div.children.last().unwrap();
        assert!(close(last.rect.x, 0.0), "wrapped to the next line: {div}");
        assert!(close(div.rect.height, 32.0));
    }

    #[test]
    fn overlong_word_is_broken_at_line_edge() {
        // 每个字符 12px：48px 宽的行放 4 个
        let tree = layout_html("<div style='width: 48px'>abcdefghij</div>", 800.0);
        let div = &tree.root.children[0];
        let texts: Vec<&str> = div.children.iter().map(|c| c.text.as_str()).collect();
        assert_eq!(texts, vec!["abcd", "efgh", "ij"], "{div}");        assert!(close(div.rect.height, 48.0));
        for (i, frag) in div.children.iter().enumerate() {
            assert!(close(frag.rect.y, 16.0 * i as f32) && close(frag.rect.x, 0.0), "{:?}", frag.rect);
        }
    }

    #[test]
    fn display_none_and_fixed_height() {
        let tree = layout_html("<div style='height: 50px'><div style='display: none'>gone</div>hi</div>", 800.0);
        let div = &tree.root.children[0];
        assert!(close(div.rect.height, 50.0));
        assert_eq!(div.children.len(), 1);
        assert_eq!(div.children[0].text, "hi");
    }

    // ---------- M2 ----------

    #[test]
    fn siblings_and_parent_collapse_margins() {
        let tree = layout_html("<div style='width:100px'><div style='height:10px; margin-bottom:16px'></div><div style='height:10px; margin-top:16px'></div></div>", 800.0);
        let outer = &tree.root.children[0];
        assert!(close(outer.children[1].rect.y, 26.0), "16+16 合并为 16：{outer}");
        assert!(close(outer.rect.height, 36.0), "父子底部也合并：{outer}");
        let tree = layout_html("<div style='width:100px'><div style='height:10px; margin-bottom:-5px'></div><div style='height:10px; margin-top:16px'></div></div>", 800.0);
        let outer = &tree.root.children[0];
        assert!(close(outer.children[1].rect.y, 21.0), "负边距：max(16,0)+min(0,-5)=11：{outer}");
    }

    #[test]
    fn inline_block_does_not_collapse() {
        let tree = layout_html("<div style='width:200px'><span style='display:inline-block; height:10px; margin:16px 0'></span><span style='display:inline-block; height:10px; margin:16px 0'></span></div>", 800.0);
        let div = &tree.root.children[0];
        let blocks: Vec<&Fragment> = div.children.iter().filter(|f| f.kind == FragmentKind::Block).collect();
        assert_eq!(blocks.len(), 2);
        assert!(close(blocks[0].rect.y, blocks[1].rect.y), "两个行内块在同一行且不合并外边距：{div}");
        assert!(close(blocks[0].margin.top, 16.0) && close(blocks[1].margin.top, 16.0));
    }

    #[test]
    fn absolute_is_out_of_flow_and_fixed_uses_viewport() {
        let tree = layout_html("<div style='width:100px; height:40px'><div style='position:absolute; left:5px; top:3px; width:10px; height:10px'></div><div style='height:20px'></div></div>", 800.0);
        let outer = &tree.root.children[0];
        assert!(close(outer.rect.height, 40.0), "绝对定位盒子不影响父高度：{outer}");
        let absolute = outer.children.iter().find(|f| f.style.position == Position::Absolute).unwrap();
        assert!(close(absolute.rect.x, 5.0) && close(absolute.rect.y, 3.0), "{absolute:?}");
        assert_eq!(outer.children.iter().filter(|f| f.style.position == Position::Static).count(), 1, "脱流后只剩一个在流内的兄弟");

        let dom = parse(b"<div style='position:fixed; right:10px; bottom:20px; width:30px; height:30px'></div>");
        let styles = zl_css::compute_styles(&dom, &[], 400.0, 300.0);
        let tree = layout_viewport(&dom, &styles, 400.0, 300.0, &BitmapFont);
        let fixed = &tree.root.children[0];
        assert!(close(fixed.rect.x, 360.0) && close(fixed.rect.y, 250.0), "固定定位以视口为包含块：{fixed:?}");
    }

    #[test]
    fn floats_wrap_lines_and_clear_moves_below() {
        let tree = layout_html("<div style='width:120px'><span style='display:inline-block; float:left; width:40px; height:20px'></span><span>abcdefghijklmnopqrstuvwxyz</span></div>", 800.0);
        let div = &tree.root.children[0];
        let texts = div.children.fragments_text_recursive();
        assert!(!texts.is_empty());
        let first_text = div.children.iter()
            .find(|f| f.kind == FragmentKind::Text)
            .or_else(|| div.children.iter().find_map(|f| f.children.iter().find(|c| c.kind == FragmentKind::Text)))
            .unwrap();
        assert!(close(first_text.rect.x, 40.0), "文字从浮动右侧开始：{div}");
        let tree = layout_html("<div style='width:120px'><span style='display:inline-block; float:left; width:40px; height:20px'></span><div style='clear:both; height:10px'></div></div>", 800.0);
        let div = &tree.root.children[0];
        let cleared = div.children.iter().find(|f| f.style.clear == zl_css::Clear::Both).unwrap();
        assert!(cleared.rect.y >= 20.0, "clear:both 落到浮动之下：{div}");
    }

    #[test]
    fn overflow_sets_clip_rect() {
        let tree = layout_html("<div style='width:50px; height:20px; overflow:hidden'><div style='height:100px'></div></div>", 800.0);
        let div = &tree.root.children[0];
        assert_eq!(div.clip, Some(Rect::new(0.0, 0.0, 50.0, 20.0)));
        assert!(div.children[0].rect.height > 20.0, "内容仍然完整布局，只是绘制时裁剪");
    }

    #[test]
    fn vertical_align_top_aligns_inline_blocks() {
        let html = "<div style='width:300px'><span style='display:inline-block; height:10px; vertical-align:top'></span><span style='display:inline-block; height:30px; vertical-align:top'></span></div>";
        let tree = layout_html(html, 800.0);
        let div = &tree.root.children[0];
        let blocks: Vec<&Fragment> = div.children.iter().filter(|f| f.kind == FragmentKind::Block).collect();
        assert_eq!(blocks.len(), 2);
        assert!(close(blocks[0].rect.y, blocks[1].rect.y), "两列顶对齐：{div}");
    }

    #[test]
    fn ascii_punctuation_does_not_start_a_line() {
        assert_eq!(split_text("rgb(), hsl()"), vec![("rgb(),".to_string(), false), (" ".to_string(), true), ("hsl()".to_string(), false)]);
        assert!(no_break_before(',') && no_break_before('.'));
        assert!(no_break_after('(') && no_break_after('['));
        let tree = layout_html("<div style='width:72px'><span>rgb()</span>, <span>hsl()</span></div>", 800.0);
        let div = &tree.root.children[0];
        let find_text = |text: &str| {
            fn walk<'b>(fragments: &'b [Fragment], text: &str) -> Option<&'b Fragment> {
                for f in fragments {
                    if f.text == text {
                        return Some(f);
                    }
                    if let Some(found) = walk(&f.children, text) {
                        return Some(found);
                    }
                }
                None
            }
            walk(&div.children, text)
        };
        let comma = find_text(",").expect("逗号片段");
        let hsl = find_text("hsl()").expect("hsl 片段");
        assert!(close(comma.rect.y, 0.0), "逗号留在 rgb() 那一行：{div}");
        assert!(close(hsl.rect.y, 16.0), "hsl() 才换行：{div}");
    }
/// 测试辅助：收集子树里的全部文本，便于断言断行结果。
trait FragmentsText {
    /// 收集文本。
    fn fragments_text_recursive(&self) -> Vec<&str>;
}

impl FragmentsText for Vec<Fragment> {
    fn fragments_text_recursive(&self) -> Vec<&str> {
        fn collect<'a>(fragments: &'a [Fragment], out: &mut Vec<&'a str>) {
            for f in fragments {
                if f.kind == FragmentKind::Text {
                    out.push(&f.text);
                }
                collect(&f.children, out);
            }
        }
        let mut out = Vec::new();
        collect(self, &mut out);
        out
    }
}

}

