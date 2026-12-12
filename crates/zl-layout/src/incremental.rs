//! 增量布局（D03）：只复用「等价且纯平移」的干净子树。
//!
//! 正确性优先：任何会带来几何耦合的特性（脱流、float/clear、外边距合并、flex、
//! 裁剪、z-index、基线对齐、非常规 margin、非静态定位）都让整棵树退回
//! [`layout_viewport`] 全量路径。全量与增量共用 `Layouter::document`，因此降级路径
//! 的输出与全量逐字节一致。

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use zl_css::{Display, Length, Position, StyleTree, VerticalAlign};
use zl_dom::{DirtySet, Dom, NodeId};
use zl_geom::Edges;
use zl_text::TextEngine;

use crate::{layout_viewport, Fragment, FragmentKind, Layouter, LayoutTree};

/// 旧布局里可复用的子树片段与其原始流原点（外边距盒左上角）。
pub(crate) struct ReuseEntry {
    pub(crate) fragment: Fragment,
    pub(crate) flow_origin: (f32, f32),
}

/// margin 全为 0px 时才会进入复用：非零/auto/百分比都可能参与合并或依赖包含块。
fn plain_margin(edges: Edges<Length>) -> bool {
    [edges.top, edges.right, edges.bottom, edges.left]
        .iter()
        .all(|v| matches!(v, Length::Px(0.0)))
}

/// 文档级安全门：只要页面含任一耦合特性就整树降级。
fn reusable_document(dom: &Dom, styles: &StyleTree, dirty: &DirtySet, prev: &LayoutTree, viewport_width: f32) -> bool {
    if dirty.all || (prev.content_width - viewport_width).abs() > 0.01 {
        return false;
    }
    for node in dom.descendants(dom.document()) {
        // D-72：表格标签一律整树降级，跨格片段永不复用。
        if matches!(dom.tag(node), Some("table" | "tr" | "th" | "td" | "thead" | "tbody" | "tfoot")) {
            return false;
        }
        let Some(style) = styles.get(node) else { continue };
        // style.overflow.clips() 已覆盖 overflow:auto|scroll：含滚动容器也整树降级。
        if style.position != Position::Static
            || style.float != zl_css::Float::None
            || style.clear != zl_css::Clear::None
            || style.overflow.clips()
            // D-163：含 grid 节点整树降级；can_reuse 仍只放行 Block，不放行 Grid/InlineGrid。
            || matches!(style.display, Display::Flex | Display::InlineFlex | Display::InlineBlock | Display::Grid | Display::InlineGrid)
            || style.z_index != 0
            || style.vertical_align != VerticalAlign::Baseline
            || style.visibility == zl_css::Visibility::Hidden
            || !plain_margin(style.margin)
        {
            return false;
        }
    }
    // 旧树自身也必须没有合并/裁剪/视觉偏移留下的痕迹。
    for frag in prev.fragments() {
        if matches!(frag.kind, FragmentKind::Table | FragmentKind::Row | FragmentKind::Cell) {
            return false;
        }
        if frag.clip.is_some() || frag.style.position != Position::Static || frag.margin != Edges::all(0.0) {
            return false;
        }
    }
    true
}

/// 子树内是否含任一脏节点（含自身）。
fn contains_dirty(fragment: &Fragment, dirty: &HashSet<NodeId>) -> bool {
    fragment.node.is_some_and(|n| dirty.contains(&n)) || fragment.children.iter().any(|c| contains_dirty(c, dirty))
}

/// 增量布局：结果与 [`layout_viewport`] 完全一致；只在安全门通过时复用干净子树。
///
/// `viewport_width` / `viewport_height` 与全量布局同源；调用方（Page）负责在视口变化时
/// 把 `dirty` 置为 `all`，在这之前本函数只额外检查宽度，避免跨视口误复用。
pub fn layout_incremental(
    prev: &LayoutTree,
    dom: &Dom,
    styles: &StyleTree,
    dirty: &DirtySet,
    viewport_width: f32,
    viewport_height: f32,
    text: &dyn TextEngine,
) -> LayoutTree {
    if !reusable_document(dom, styles, dirty, prev, viewport_width) {
        return layout_viewport(dom, styles, viewport_width, viewport_height, text);
    }

    // 同一节点在行内盒／跨行文本里可能出现多个片段；只复用唯一命中的块片段。
    let old = prev.fragments();
    let mut counts: HashMap<NodeId, usize> = HashMap::new();
    for frag in &old {
        if let Some(node) = frag.node {
            *counts.entry(node).or_default() += 1;
        }
    }
    let dirty_nodes: HashSet<NodeId> = dom
        .descendants(dom.document())
        .filter(|&node| dirty.covers(dom, node))
        .collect();

    let mut reuse: HashMap<NodeId, ReuseEntry> = HashMap::new();
    for &frag in &old {
        let Some(node) = frag.node else { continue };
        if node == dom.document() || frag.kind != FragmentKind::Block {
            continue;
        }
        if counts.get(&node).copied().unwrap_or(0) != 1
            || dirty_nodes.contains(&node)
            || contains_dirty(frag, &dirty_nodes)
        {
            continue;
        }
        let entry = ReuseEntry {
            fragment: Fragment::clone(frag),
            flow_origin: (frag.flow_rect.x - frag.margin.left, frag.flow_rect.y - frag.margin.top),
        };
        reuse.insert(node, entry);
    }

    let layouter = Layouter {
        dom,
        styles,
        text,
        viewport_width,
        viewport_height,
        positioned_boxes: RefCell::new(HashMap::new()),
        reuse,
    };
    layouter.document()
}

#[cfg(test)]
mod tests {
    use super::*;
    use zl_css::compute_styles;
    use zl_dom::{DirtySet, NodeKind};
    use zl_html::parse;
    use zl_text::BitmapFont;

    /// 以全量结果为唯一裁判，逐字节比对 dump 与内容尺寸。
    fn assert_dump_matches(html: &str, mutate: impl FnOnce(&mut Dom)) {
        let mut next = parse(html.as_bytes());
        let prev_dom = next.clone();
        let prev_styles = compute_styles(&prev_dom, &[], 800.0, 600.0);
        let prev_layout = layout_viewport(&prev_dom, &prev_styles, 800.0, 600.0, &BitmapFont);
        mutate(&mut next);
        let styles = compute_styles(&next, &[], 800.0, 600.0);
        let edit = next.diff(&prev_dom);
        let dirty = DirtySet::from_edit(&prev_dom, &next, &edit);
        let full = layout_viewport(&next, &styles, 800.0, 600.0, &BitmapFont);
        let incremental = layout_incremental(&prev_layout, &next, &styles, &dirty, 800.0, 600.0, &BitmapFont);
        assert_eq!(incremental.dump(), full.dump(), "增量布局与全量布局不一致");
        assert_eq!(incremental.content_width, full.content_width);
        assert_eq!(incremental.content_height, full.content_height);
    }

    #[test]
    fn simple_blocks_reuse_clean_siblings() {
        let html = "<div style='height:20px'><span>甲</span></div><div style='height:20px'><span>乙</span></div><div style='height:20px'><span>丙</span></div>";
        assert_dump_matches(html, |dom| {
            let node = dom.descendants(dom.document()).find(|&n| dom.text(n) == Some("甲")).unwrap();
            dom.set_text(node, "甲甲甲".into());
        });
        assert_dump_matches(html, |dom| {
            let node = dom.descendants(dom.document()).find(|&n| dom.text(n) == Some("丙")).unwrap();
            dom.set_text(node, "丙丙".into());
        });
    }

    #[test]
    fn complex_features_fall_back_to_full() {
        let cases = [
            "<div style='width:100px'><div style='height:10px;margin-bottom:16px'></div><div style='height:10px;margin-top:16px'></div></div>",
            "<div style='width:120px'><span style='display:inline-block;float:left;width:40px;height:20px'></span><span>abcdefghijklmnopqrstuvwxyz</span></div>",
            "<div style='display:flex'><div style='width:20px;height:20px'>a</div><div style='width:20px;height:20px'>b</div></div>",
            "<div style='width:50px;height:20px;overflow:hidden'><div style='height:100px'>x</div></div>",
            "<div style='position:relative;left:5px;height:20px'>x</div><div style='height:20px'>y</div>",
        ];
        for html in cases {
            assert_dump_matches(html, |dom| {
                if let Some(node) = dom.descendants(dom.document()).find(|&n| dom.text(n).is_some()) {
                    dom.set_text(node, "变更后的文字".into());
                } else {
                    let text = dom.alloc(NodeKind::Text("新增文字".into()));
                    let doc = dom.document();
                    dom.append(doc, text);
                }
            });
        }
    }

    #[test]
    fn table_and_scroll_containers_fall_back_to_full() {
        // D-72：表格与滚动容器整树降级，增量结果仍与全量逐字节一致。
        let cases = [
            "<table style='width:300px'><tr><td id='a'>甲</td><td>乙</td></tr></table>",
            "<table style='width:300px'><thead><tr><th>甲</th></tr></thead><tbody><tr><td>乙</td></tr></tbody></table>",
            "<div style='width:50px;height:20px;overflow:auto'><div>甲</div></div>",
        ];
        for html in cases {
            assert_dump_matches(html, |dom| {
                let node = dom.descendants(dom.document()).find(|&n| dom.text(n) == Some("甲")).unwrap();
                dom.set_text(node, "变更后的文字".into());
            });
        }
    }

    #[test]
    fn insert_and_detach_stay_byte_equal() {
        let html = "<div><span>甲</span></div><div><span>乙</span></div>";
        assert_dump_matches(html, |dom| {
            let extra = dom.alloc(NodeKind::Text("插入".into()));
            let first = dom.descendants(dom.document()).find(|&n| dom.text(n) == Some("甲")).unwrap();
            dom.append(first, extra);
        });
        assert_dump_matches(html, |dom| {
            let node = dom.descendants(dom.document()).find(|&n| dom.text(n) == Some("乙")).unwrap();
            dom.detach(node);
        });
    }
}
