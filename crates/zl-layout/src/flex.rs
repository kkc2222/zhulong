//! 单轴 flex 布局：主轴排布、换行、增长/收缩、对齐与间隙。
//!
//! 只实现一维主轴 + 交叉轴对齐的常见子集，不做网格与嵌套 flex 的完整规范。
//! 所有函数都是 `Layouter` 的私有扩展，复用块级布局的产物作为 flex item 的测量结果。

use zl_css::{AlignItems, Display, FlexWrap, JustifyContent, Length, Style};
use zl_dom::NodeId;
use zl_geom::Rect;

use super::{ContainingBlock, Flow, Fragment, Layouter};

/// 一行 flex item 的下标、主轴与交叉轴尺寸。
#[derive(Default)]
struct Line {
    items: Vec<usize>,
    main: f32,
    cross: f32,
}

impl<'a> Layouter<'a> {
    /// 该样式是否生成 flex 容器。
    pub(super) fn is_flex_container(&self, style: &Style) -> bool {
        matches!(style.display, Display::Flex | Display::InlineFlex)
    }

    /// 该节点是否作为 flex item 参与布局（flex item 会被块级化）。
    pub(super) fn is_flex_item(&self, node: NodeId) -> bool {
        self.styles.get(node).is_some_and(|s| s.display != Display::None && s.float == zl_css::Float::None && s.position != zl_css::Position::Absolute && s.position != zl_css::Position::Fixed)
    }

    /// 布局 flex 容器的子项。
    pub(super) fn flex_children(&self, node: Option<NodeId>, style: &Style, width: f32, x: f32, y: f32, cb: ContainingBlock) -> Flow {
        let kids: Vec<NodeId> = node.map_or(&[][..], |n| self.dom.children(n))
            .iter().copied().filter(|&k| self.is_flex_item(k)).collect();
        if kids.is_empty() {
            return Flow { fragments: Vec::new(), height: 0.0, first_top: None, last_bottom: 0.0 };
        }

        let mut items: Vec<Fragment> = Vec::with_capacity(kids.len());
        let mut styles: Vec<Style> = Vec::with_capacity(kids.len());
        for &k in &kids {
            let item_style = *self.style_of(k);
            let mut frag = self.block(0.0, 0.0, Some(k), &item_style, cb, &[]);
            if style.flex_direction.is_row() && item_style.width == Length::Auto {
                // 行方向：未指定宽度的 item 收缩到内容宽度（max-content 的近似值）
                let natural = self.intrinsic_width(&frag);
                let current = frag.rect.width - frag.padding.sum_h() - frag.border.sum_h();
                if natural + 0.01 < current {
                    let extras = frag.padding.sum_h() + frag.border.sum_h() + frag.margin.sum_h();
                    frag = self.block(0.0, 0.0, Some(k), &item_style, ContainingBlock { width: natural + extras, height: cb.height }, &[]);
                }
            }
            items.push(frag);
            styles.push(item_style);
        }

        let row = style.flex_direction.is_row();
        let main_inner = if row { width } else { cb.height.unwrap_or(0.0) };
        let gap = style.gap.max(0.0);
        let measured: Vec<f32> = items.iter().map(|f| if row { f.rect.width + f.margin.sum_h() } else { f.rect.height + f.margin.sum_v() }).collect();
        let mut bases: Vec<f32> = (0..items.len()).map(|i| match styles[i].flex_basis {
            Length::Auto => measured[i],
            Length::Px(v) => v,
            Length::Percent(p) => main_inner * p / 100.0,
        }).collect();

        let can_wrap = !matches!(style.flex_wrap, FlexWrap::Nowrap);
        let mut lines: Vec<Line> = Vec::new();
        let mut current = Line { items: Vec::new(), main: 0.0, cross: 0.0 };
        // 先按 flex-basis 分组，grow/shrink 在分完组之后再改写 bases
        let initial_bases = bases.clone();
        for (i, base) in initial_bases.iter().enumerate() {
            let addition = *base + if current.items.is_empty() { 0.0 } else { gap };
            if can_wrap && !current.items.is_empty() && current.main + addition > main_inner + 0.01 {
                lines.push(std::mem::take(&mut current));
            }
            current.main += addition;
            current.items.push(i);
        }
        lines.push(current);

        let mut cross_cursor = 0.0f32;
        let mut out = Vec::with_capacity(items.len());
        for line in &mut lines {
            if line.items.len() > 1 {
                let free = main_inner - line.main;
                let total_grow: f32 = line.items.iter().map(|&i| styles[i].flex_grow).sum();
                if free > 0.0 && total_grow > 0.0 {
                    for &i in &line.items {
                        bases[i] += free * styles[i].flex_grow / total_grow;
                    }
                } else if free < 0.0 {
                    let total_shrink: f32 = line.items.iter().map(|&i| styles[i].flex_shrink).sum();
                    if total_shrink > 0.0 {
                        for &i in &line.items {
                            bases[i] = (bases[i] + free * styles[i].flex_shrink / total_shrink).max(0.0);
                        }
                    }
                }
            }
            // 交叉轴尺寸取本行最大的 item；对齐之后再定位
            for &i in &line.items {
                let cross = if row { items[i].rect.height + items[i].margin.sum_v() } else { items[i].rect.width + items[i].margin.sum_h() };
                line.cross = line.cross.max(cross);
            }
            let used: f32 = line.items.iter().map(|&i| bases[i]).sum::<f32>() + gap * (line.items.len() - 1) as f32;
            // 列方向的交叉轴是容器宽度，行方向的交叉轴是本行内容高度
            let align_cross = if row { line.cross } else { width };
            let (before, between) = justify_offsets(style.justify_content, main_inner - used, line.items.len());
            let mut main_cursor = before;
            for (pos, &i) in line.items.iter().enumerate() {
                if pos > 0 {
                    main_cursor += between;
                }
                let mut f = items[i].clone();
                let m = f.margin;
                let extra_main = (bases[i] - measured[i]).max(0.0);
                let main_size = if row { f.rect.width + extra_main } else { f.rect.height + extra_main };
                let cross_margin = if row { m.sum_v() } else { m.sum_h() };
                let cross_available = (align_cross - cross_margin).max(0.0);
                let mut cross_size = if row { f.rect.height } else { f.rect.width };
                let cross_offset = match style.align_items {
                    AlignItems::Stretch => {
                        cross_size = cross_available;
                        0.0
                    }
                    AlignItems::Center => (cross_available - cross_size) / 2.0,
                    AlignItems::End => cross_available - cross_size,
                    AlignItems::Start | AlignItems::Baseline => 0.0,
                };
                let old_rect = f.rect;
                let (new_x, new_y) = if row {
                    (x + main_cursor + m.left, y + cross_cursor + cross_offset + m.top)
                } else {
                    (x + cross_cursor + cross_offset + m.left, y + main_cursor + m.top)
                };
                if row {
                    f.rect = Rect::new(new_x, new_y, main_size, cross_size);
                } else {
                    f.rect = Rect::new(new_x, new_y, cross_size, main_size);
                }
                // 子片段仍带着测量时的坐标，必须跟着 item 一起平移
                let (dx, dy) = (new_x - old_rect.x, new_y - old_rect.y);
                for child in &mut f.children {
                    super::translate(child, dx, dy);
                }
                f.baseline += dy;
                main_cursor += bases[i] + gap;
                out.push(f);
            }
            cross_cursor += line.cross + gap;
        }

        let height = if row {
            (cross_cursor - gap).max(0.0)
        } else {
            let main_total: f32 = lines.iter().map(|line| line.items.iter().map(|&i| bases[i]).sum::<f32>() + gap * (line.items.len() - 1) as f32).sum();
            (main_total + gap * (lines.len() - 1) as f32).max(0.0)
        };
        Flow { fragments: out, height, first_top: None, last_bottom: 0.0 }
    }
}

/// 主轴对齐产生的 (段前, 段间) 空隙；段后空隙不影响后续定位。
fn justify_offsets(justify: JustifyContent, free: f32, count: usize) -> (f32, f32) {
    let free = free.max(0.0);
    let gaps = count.saturating_sub(1);
    match justify {
        JustifyContent::Start => (0.0, 0.0),
        JustifyContent::Center => (free / 2.0, 0.0),
        JustifyContent::End => (free, 0.0),
        JustifyContent::SpaceBetween => (0.0, if gaps > 0 { free / gaps as f32 } else { 0.0 }),
        JustifyContent::SpaceAround => {
            let each = if count > 0 { free / count as f32 } else { 0.0 };
            (each / 2.0, each)
        }
        JustifyContent::SpaceEvenly => {
            let each = if count > 0 { free / (count + 1) as f32 } else { 0.0 };
            (each, each)
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::layout;
    use zl_css::compute_styles;
    use zl_html::parse;
    use zl_text::BitmapFont;

    fn layout_html(html: &str, width: f32) -> crate::LayoutTree {
        let dom = parse(html.as_bytes());
        let styles = compute_styles(&dom, &[], width, 600.0);
        layout(&dom, &styles, width, &BitmapFont)
    }

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.05
    }

    #[test]
    fn three_items_share_free_space() {
        let tree = layout_html("<div style='display:flex; width:300px'><span style='flex:1 1 0; height:10px'></span><span style='flex:1 1 0; height:10px'></span><span style='flex:1 1 0; height:10px'></span></div>", 800.0);
        let container = &tree.root.children[0];
        let xs: Vec<f32> = container.children.iter().map(|c| c.rect.x).collect();
        let ws: Vec<f32> = container.children.iter().map(|c| c.rect.width).collect();
        assert_eq!(xs, [0.0, 100.0, 200.0], "{container}");
        assert!(ws.iter().all(|&w| close(w, 100.0)), "{ws:?}");
    }

    #[test]
    fn space_between_and_gap() {
        let tree = layout_html("<div style='display:flex; width:220px; justify-content:space-between'><span style='width:20px;height:10px'></span><span style='width:20px;height:10px'></span><span style='width:20px;height:10px'></span></div>", 800.0);
        let c = &tree.root.children[0];
        let xs: Vec<f32> = c.children.iter().map(|f| f.rect.x).collect();
        assert_eq!(xs, [0.0, 100.0, 200.0], "{c}");
        let tree = layout_html("<div style='display:flex; width:100px; gap:8px'><span style='width:20px;height:10px'></span><span style='width:20px;height:10px'></span></div>", 800.0);
        let c = &tree.root.children[0];
        assert_eq!(c.children.iter().map(|f| f.rect.x).collect::<Vec<_>>(), [0.0, 28.0]);
    }

    #[test]
    fn wrap_makes_two_lines() {
        let tree = layout_html("<div style='display:flex; width:50px; flex-wrap:wrap'><span style='width:30px;height:10px'></span><span style='width:30px;height:10px'></span><span style='width:30px;height:10px'></span></div>", 800.0);
        let c = &tree.root.children[0];
        assert_eq!(c.children.iter().map(|f| (f.rect.x, f.rect.y)).collect::<Vec<_>>(), [(0.0, 0.0), (0.0, 10.0), (0.0, 20.0)], "{c}");
        assert!(close(c.rect.height, 30.0));
    }

    #[test]
    fn column_direction_and_align_center() {
        let tree = layout_html("<div style='display:flex; flex-direction:column; width:100px; align-items:center'><span style='width:20px;height:10px'></span><span style='width:20px;height:10px'></span></div>", 800.0);
        let c = &tree.root.children[0];
        assert_eq!(c.children.iter().map(|f| (f.rect.x, f.rect.y)).collect::<Vec<_>>(), [(40.0, 0.0), (40.0, 10.0)], "{c}");
        assert!(close(c.rect.height, 20.0));
    }
}
