//! 单轴 flex 布局：主轴排布、换行、增长/收缩、对齐与间隙。
//!
//! 只实现一维主轴 + 交叉轴对齐的常见子集，不做网格与嵌套 flex 的完整规范。
//! 所有函数都是 `Layouter` 的私有扩展，复用块级布局的产物作为 flex item 的测量结果。

use zl_css::{AlignItems, AlignSelf, Display, FlexWrap, JustifyContent, Length, Style};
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
    // 节点、容器样式、原点、包含块与显式主轴尺寸都是独立输入，合成结构体没有额外收益。
    #[allow(clippy::too_many_arguments)]
    pub(super) fn flex_children(&self, node: Option<NodeId>, style: &Style, width: f32, x: f32, y: f32, cb: ContainingBlock, main_axis: Option<f32>) -> Flow {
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
        // 列向的 main_axis 由容器自身样式解析；None 表示 indefinite 轴，不分配 grow/shrink。
        let definite_main = row || main_axis.is_some();
        let main_inner = if row { width } else { main_axis.unwrap_or(0.0) };
        let gap = style.gap.max(0.0);
        let measured: Vec<f32> = items.iter().map(|f| if row { f.rect.width + f.margin.sum_h() } else { f.rect.height + f.margin.sum_v() }).collect();
        // flex-basis 是内容盒尺寸；外边距与内边距/边框都要计入外层主轴尺寸。
        let outer_extra: Vec<f32> = items.iter().map(|f| {
            if row {
                f.margin.sum_h() + f.padding.sum_h() + f.border.sum_h()
            } else {
                f.margin.sum_v() + f.padding.sum_v() + f.border.sum_v()
            }
        }).collect();
        // bases 是外层主轴尺寸：grow / shrink 改的就是它，而不是只改游标（S3）。
        let mut bases: Vec<f32> = (0..items.len()).map(|i| match styles[i].flex_basis {
            Length::Auto => measured[i],
            Length::Px(v) => v + outer_extra[i],
            Length::Percent(p) if definite_main => main_inner * p / 100.0 + outer_extra[i],
            // indefinite 轴上百分比 flex-basis 退回测量值
            Length::Percent(_) => measured[i],
        }).collect();

        let can_wrap = !matches!(style.flex_wrap, FlexWrap::Nowrap);
        let mut lines: Vec<Line> = Vec::new();
        let mut current = Line { items: Vec::new(), main: 0.0, cross: 0.0 };
        let initial_bases = bases.clone();
        for (i, base) in initial_bases.iter().enumerate() {
            let addition = *base + if current.items.is_empty() { 0.0 } else { gap };
            if definite_main && can_wrap && !current.items.is_empty() && current.main + addition > main_inner + 0.01 {
                lines.push(std::mem::take(&mut current));
            }
            current.main += addition;
            current.items.push(i);
        }
        lines.push(current);

        // 行方向的交叉轴取容器解析后的内容高度，列方向取容器内容宽度（S4）。
        // auto 高度时退回本行最高 item，保证容器仍由内容撑开。
        let align_cross = if row {
            match style.height {
                Length::Px(v) => v,
                Length::Percent(p) => cb.height.map_or(0.0, |h| h * p / 100.0),
                Length::Auto => 0.0,
            }
        } else {
            width
        };

        // 交叉轴尺寸先于放置算完：wrap-reverse 需要最终交叉轴范围做单次镜像（D-63）。
        for line in &mut lines {
            for &i in &line.items {
                let cross = if row { items[i].rect.height + items[i].margin.sum_v() } else { items[i].rect.width + items[i].margin.sum_h() };
                line.cross = line.cross.max(cross);
            }
        }
        let cross_extent = if align_cross > 0.0 {
            align_cross
        } else {
            (lines.iter().map(|line| line.cross).sum::<f32>() + gap * lines.len().saturating_sub(1) as f32).max(0.0)
        };
        let rev_main = style.flex_direction.is_reverse();
        let rev_cross = style.flex_wrap == FlexWrap::WrapReverse;

        let mut cross_cursor = 0.0f32;
        let mut out = Vec::with_capacity(items.len());
        for line in &mut lines {
            let free = if definite_main { main_inner - line.main } else { 0.0 };
            let total_grow: f32 = line.items.iter().map(|&i| styles[i].flex_grow.max(0.0)).sum();
            if definite_main && free > 0.0 && total_grow > 0.0 {
                for &i in &line.items {
                    bases[i] += free * styles[i].flex_grow.max(0.0) / total_grow;
                }
            } else if definite_main && free < 0.0 {
                let total_shrink: f32 = line.items.iter().map(|&i| styles[i].flex_shrink.max(0.0)).sum();
                if total_shrink > 0.0 {
                    for &i in &line.items {
                        bases[i] = (bases[i] + free * styles[i].flex_shrink.max(0.0) / total_shrink).max(0.0);
                    }
                }
            }
            let used: f32 = line.items.iter().map(|&i| bases[i]).sum::<f32>() + gap * (line.items.len().saturating_sub(1)) as f32;
            let justify_free = if definite_main { main_inner - used } else { 0.0 };
            let (before, between) = justify_offsets(style.justify_content, justify_free, line.items.len());
            // 主轴 indefinite（列向 auto 高）时按本行实际占用做镜像，避免负坐标。
            let mirror_main = if main_inner > 0.0 { main_inner } else { used };
            let mut main_cursor = before;
            for (pos, &i) in line.items.iter().enumerate() {
                if pos > 0 {
                    main_cursor += between;
                }
                let mut f = items[i].clone();
                let m = f.margin;
                let main_margin = if row { m.sum_h() } else { m.sum_v() };
                let main_size = (bases[i] - main_margin).max(0.0);
                let cross_margin = if row { m.sum_v() } else { m.sum_h() };
                let line_cross = if align_cross > 0.0 { align_cross } else { line.cross };
                let cross_available = (line_cross - cross_margin).max(0.0);

                // ① 有效交叉轴对齐：item 显式 align-self 覆盖容器 align-items（D-61）。
                let effective_align = if styles[i].align_self == AlignSelf::Auto {
                    style.align_items
                } else {
                    match styles[i].align_self {
                        AlignSelf::Start | AlignSelf::Baseline => AlignItems::Start,
                        AlignSelf::Center => AlignItems::Center,
                        AlignSelf::End => AlignItems::End,
                        AlignSelf::Stretch => AlignItems::Stretch,
                        AlignSelf::Auto => unreachable!("Auto 分支已在上方处理"),
                    }
                };
                // ② 交叉轴尺寸是否 auto 只读样式，不读测量值（R21 唯一判据，D-64）。
                let cross_is_auto = if row { styles[i].height == Length::Auto } else { styles[i].width == Length::Auto };
                let mut cross_size = if row { f.rect.height } else { f.rect.width };
                if effective_align == AlignItems::Stretch && cross_is_auto {
                    cross_size = cross_available;
                }
                let cross_offset = match effective_align {
                    AlignItems::Stretch => 0.0,
                    AlignItems::Center => (cross_available - cross_size) / 2.0,
                    AlignItems::End => (cross_available - cross_size).max(0.0),
                    AlignItems::Start | AlignItems::Baseline => 0.0,
                };

                // ③ 先按正向算逻辑坐标，写回物理坐标时只镜像一次；Line.items 始终保 DOM 序。
                let logical_main = main_cursor + if row { m.left } else { m.top };
                let logical_cross = cross_cursor + cross_offset + if row { m.top } else { m.left };
                let main_start = if rev_main { mirror_main - logical_main - main_size } else { logical_main };
                let cross_start = if rev_cross { cross_extent - logical_cross - cross_size } else { logical_cross };
                let old_rect = f.rect;
                let (new_x, new_y) = if row {
                    (x + main_start, y + cross_start)
                } else {
                    (x + cross_start, y + main_start)
                };
                if row {
                    f.rect = Rect::new(new_x, new_y, main_size, cross_size);
                } else {
                    f.rect = Rect::new(new_x, new_y, cross_size, main_size);
                }
                // 子片段仍带着测量时的坐标，必须跟着 item 一起平移，流位置同步更新。
                let (dx, dy) = (new_x - old_rect.x, new_y - old_rect.y);
                for child in &mut f.children {
                    super::translate(child, dx, dy);
                }
                f.baseline += dy;
                if let Some(clip) = f.clip {
                    f.clip = Some(clip.translate(dx, dy));
                }
                super::shift_flow(&mut f, dx, dy);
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
