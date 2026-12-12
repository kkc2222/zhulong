//! grid 布局：显式轨道求解、row-major sparse 自动放置、网格项 stretch 定位。
//!
//! 本模块是 `Layouter` 的私有扩展，只新增独立函数，不改 block/flex/table/float/
//! positioned/overflow 任何既有分支。网格容器与项一律复用 `FragmentKind::Block`，
//! 不新增 `FragmentKind` / `LayoutTree` 变体，绘制层零改动（D-160、D-162）。
//!
//! `auto` 轨道探测口径与表格列宽同源：包含块宽 0 取 min、MAX_CONTENT_PROBE 取 max，
//! 复用既有 `block()` + `intrinsic_width()`，不引入第二套文本接口（D-157）。

use std::collections::HashSet;

use zl_css::{Display, GridPlacement, Length, Style, TrackList, TrackSize};
use zl_dom::NodeId;

use super::{ContainingBlock, Flow, Fragment, Layouter};

/// 最大内容探测宽度：max-content 近似口径（C4 / D-137 / D-157）。
const MAX_CONTENT_PROBE: f32 = 10_000.0;
/// 分母/浮点比较保护阈值；不参与分配结果，仅防 NaN 与除零。
const WIDTH_EPS: f32 = 0.001;

/// 一个已定位的网格项：节点、行列槽位、跨行列数。
#[derive(Debug, Clone, Copy)]
struct PlacedItem {
    /// 网格项节点。
    node: NodeId,
    /// 起始行（0 基）。
    row: usize,
    /// 起始列（0 基）。
    col: usize,
    /// 跨行数（≥1）。
    span_row: usize,
    /// 跨列数（≥1）。
    span_col: usize,
}

/// 在占用表里标记一块矩形区域。
fn mark(occupied: &mut HashSet<(usize, usize)>, row: usize, col: usize, span_row: usize, span_col: usize) {
    for r in row..row + span_row {
        for c in col..col + span_col {
            occupied.insert((r, c));
        }
    }
}

/// 一块矩形区域是否完全空闲。
fn area_free(occupied: &HashSet<(usize, usize)>, row: usize, col: usize, span_row: usize, span_col: usize) -> bool {
    (row..row + span_row).all(|r| (col..col + span_col).all(|c| !occupied.contains(&(r, c))))
}

/// 从游标起按 row-major 找首个可容纳 `span_row × span_col` 的空位；固定轴优先满足。
/// 找不到时钳到最后合法格（C3：允许重叠、不丢项、不生成轨道）。
fn scan_from(
    cursor: (usize, usize),
    span_col: usize,
    span_row: usize,
    fixed_col: Option<usize>,
    fixed_row: Option<usize>,
    occupied: &HashSet<(usize, usize)>,
    cols: usize,
    rows: usize,
) -> (usize, usize) {
    // 起点上界（含）：保证 span 不越界。
    let max_c = cols.saturating_sub(span_col);
    let max_r = rows.saturating_sub(span_row);
    let fallback = (
        fixed_row.unwrap_or(max_r).min(max_r),
        fixed_col.unwrap_or(max_c).min(max_c),
    );
    for r in 0..=max_r {
        if fixed_row.is_some_and(|fr| r != fr) {
            continue;
        }
        // 游标只前进：无固定行时，游标之前的行为不可选。
        if fixed_row.is_none() && r < cursor.0 {
            continue;
        }
        let c_begin = if r == cursor.0 && fixed_col.is_none() && fixed_row.is_none() { cursor.1 } else { 0 };
        for c in c_begin..=max_c {
            if fixed_col.is_some_and(|fc| c != fc) {
                continue;
            }
            if area_free(occupied, r, c, span_row, span_col) {
                return (r, c);
            }
        }
    }
    fallback
}

/// 钳制显式起始线（1 基）为 0 基轨道下标。
fn clamp_start(value: Option<i16>, tracks: usize) -> Option<usize> {
    if tracks == 0 {
        return None;
    }
    value.map(|v| (i32::from(v) - 1).max(0) as usize).map(|v| v.min(tracks - 1))
}

/// 钳制 span 到 `[1, limit]`。
fn clamp_span(value: Option<u16>, limit: usize) -> usize {
    value.map_or(1usize, |v| (v as usize).clamp(1, limit.max(1)))
}

impl<'a> Layouter<'a> {
    /// 该样式是否生成 grid 容器（块级或行内）。
    pub(super) fn is_grid_container(&self, style: &Style) -> bool {
        matches!(style.display, Display::Grid | Display::InlineGrid)
    }

    /// 求解一条轴的轨道尺寸（C4/D-156 冻结顺序）。
    ///
    /// 顺序固定：① px/% 先定且为冻结值；② auto 预留 max-content；
    /// ③ 用扣除 px/% 与 auto 后的剩余按权重给 fr（无 fr 时剩余均分给 auto）；
    /// ④ 末轨吸收浮点残差；负剩余时先压 auto→0、fr→0，再等比压 %/px。
    /// 正剩余充足时固定 px/% 与 auto 的 max-content 绝不参与等比收缩。
    ///
    /// `inner` 是**已扣除 gap 后的净可用空间**（gap 在 `grid_children` 中统一扣除，
    /// 因本函数签名不含 gap 且无样式入参）；`measured_auto[i]` 是第 i 条 auto 轨道
    /// 的 max-content 近似。所有输出有限且 ≥0，末轨吸收残差使 Σ == inner。
    fn solve_tracks(&self, tracks: &TrackList, inner: f32, measured_auto: &[f32]) -> Vec<f32> {
        let n = tracks.len.min(8);
        if n == 0 {
            return Vec::new();
        }
        // D-157：inner ≤0 或非有限 ⇒ 0；NaN.max(0) 在 Rust 中返回 0。
        let avail = if inner.is_finite() && inner >= 0.0 { inner } else { 0.0 };

        // 分支①：px/% 先定。
        let mut sizes = vec![0.0f32; n];
        let mut fr_idx: Vec<usize> = Vec::new();
        let mut auto_idx: Vec<usize> = Vec::new();
        for i in 0..n {
            match tracks.slots[i] {
                TrackSize::Px(px) => sizes[i] = px.max(0.0),
                TrackSize::Percent(p) => sizes[i] = (avail * p / 100.0).max(0.0),
                TrackSize::Fr(_) => fr_idx.push(i),
                TrackSize::Auto => auto_idx.push(i),
            }
        }
        let fixed_sum: f32 = (0..n)
            .filter(|&i| !fr_idx.contains(&i) && !auto_idx.contains(&i))
            .map(|i| sizes[i])
            .sum();
        let mut free = avail - fixed_sum;
        if !free.is_finite() {
            free = 0.0;
        }

        // 分支②：auto 先按 max-content 预留（C4「auto 取 max-content 近似」）。
        // 这是修复 P0 的关键：auto 必须在 fr 分配之前从 free 中扣除，否则 fr 吃满
        // free 后再叠加 auto，Σ 超 avail，末段归一化会错误收缩 px/% 冻结值。
        let mut auto_sum: f32 = 0.0;
        if !auto_idx.is_empty() {
            if free > WIDTH_EPS {
                // 正剩余：各 auto 取 max-content，但总预留封顶 free，
                // 保证 Σ 不超 avail、px/% 冻结值不参与末段归一化收缩。
                for &i in &auto_idx {
                    let measured = measured_auto.get(i).copied().unwrap_or(0.0);
                    let measured = if measured.is_finite() { measured.max(0.0) } else { 0.0 };
                    sizes[i] = measured;
                    auto_sum += measured;
                }
                if auto_sum > free && auto_sum > WIDTH_EPS {
                    let scale = (free / auto_sum).max(0.0);
                    if scale.is_finite() {
                        auto_sum = 0.0;
                        for &i in &auto_idx {
                            sizes[i] = (sizes[i] * scale).max(0.0);
                            auto_sum += sizes[i];
                        }
                    }
                }
            } else {
                // 负剩余：先压 auto 到 0（C4）。
                for &i in &auto_idx {
                    sizes[i] = 0.0;
                }
            }
            if !auto_sum.is_finite() {
                auto_sum = 0.0;
            }
        }
        // 预留 auto 后真正可给 fr 的剩余（正剩余时 ≥0；负剩余时仍 ≤0）。
        free = free - auto_sum;
        if !free.is_finite() {
            free = 0.0;
        }

        // 分支③：正剩余按权重给 fr；负剩余 fr 取 0（C4）。
        if free > WIDTH_EPS && !fr_idx.is_empty() {
            let wsum: f32 = fr_idx
                .iter()
                .map(|&i| match tracks.slots[i] {
                    TrackSize::Fr(w) if w.is_finite() && w > 0.0 => w,
                    _ => 0.0,
                })
                .sum();
            if wsum > WIDTH_EPS && wsum.is_finite() {
                for &i in &fr_idx {
                    let w = match tracks.slots[i] {
                        TrackSize::Fr(w) if w.is_finite() && w > 0.0 => w,
                        _ => 0.0,
                    };
                    sizes[i] = (free * w / wsum).max(0.0);
                }
            } else {
                // 权重和异常：均分，绝不产生 NaN。
                let share = (free / fr_idx.len() as f32).max(0.0);
                for &i in &fr_idx {
                    sizes[i] = share;
                }
            }
        } else if !fr_idx.is_empty() {
            // 负剩余：fr 取 0（auto 已在分支②按允许份额压到 ≤free）。
            for &i in &fr_idx {
                sizes[i] = 0.0;
            }
        } else if auto_sum <= WIDTH_EPS && !auto_idx.is_empty() && free <= WIDTH_EPS {
            // 无 fr 且负剩余：auto 已为 0，保持（下方归一化按比例压 %/px）。
        } else if !auto_idx.is_empty() && free > WIDTH_EPS {
            // 无 fr 且 auto 未吃满剩余（C4「无 fr 时剩余均分给 auto」）：
            // 把额外剩余均摊到各 auto 轨，保持 Σ==avail 且不新增轨道。
            let extra = free / auto_idx.len() as f32;
            for &i in &auto_idx {
                sizes[i] = (sizes[i] + extra).max(0.0);
            }
        }

        // 归一化：Σ > avail 时有限值等比收缩，保证不溢出净可用空间。
        let sum: f32 = sizes.iter().sum();
        if sum > avail && sum > WIDTH_EPS {
            let scale = (avail / sum).max(0.0);
            if scale.is_finite() {
                for s in &mut sizes {
                    *s = (*s * scale).max(0.0);
                }
            }
        }

        // 末轨吸收残差：Σ轨道 == 净可用空间（table.rs:351 同风格）。
        let last = n - 1;
        let head_sum: f32 = sizes[..last].iter().sum();
        let residual = avail - head_sum;
        sizes[last] = if residual.is_finite() { residual.max(0.0) } else { 0.0 };

        // 防御兜底：全部 finite 且 ≥0，绝不产生 NaN 几何。
        for s in &mut sizes {
            if !s.is_finite() || *s < 0.0 {
                *s = 0.0;
            }
        }
        debug_assert!(sizes.iter().all(|s| s.is_finite() && *s >= 0.0));
        sizes
    }

    /// 复用 block()+intrinsic_width() 量某节点在 max-content 口径下的近似宽（探测 0 / 10000）。
    /// `cb` 保留签名以对齐设计 §3.6；探测口径固定，与 D-137 表格同源。
    fn measure_track_content(&self, node: NodeId, style: &Style, cb: ContainingBlock) -> f32 {
        let _ = cb;
        let min_frag = self.block(0.0, 0.0, Some(node), style, ContainingBlock { width: 0.0, height: None }, &[]);
        let max_frag = self.block(0.0, 0.0, Some(node), style, ContainingBlock { width: MAX_CONTENT_PROBE, height: None }, &[]);
        let lo = self.intrinsic_width(&min_frag).max(0.0).min(MAX_CONTENT_PROBE);
        let hi = self.intrinsic_width(&max_frag).max(lo).min(MAX_CONTENT_PROBE);
        if hi.is_finite() { hi } else { 0.0 }
    }

    /// 顺序自动放置：显式项先占槽，游标 row-major、sparse、不回退；返回带槽位坐标的项。
    fn place_items(&self, kids: &[NodeId], cols: usize, rows: usize) -> Vec<PlacedItem> {
        let cols = cols.min(8);
        let rows = rows.min(8);
        // 无显式轨道：C3 不生成轨道、不丢项，全部钳到 (0,0) 重叠，坐标有限。
        if cols == 0 || rows == 0 {
            return kids.iter().map(|&node| PlacedItem { node, row: 0, col: 0, span_row: 1, span_col: 1 }).collect();
        }

        let mut occupied: HashSet<(usize, usize)> = HashSet::new();
        let mut placed: Vec<PlacedItem> = Vec::new();
        let mut auto_nodes: Vec<NodeId> = Vec::new();
        let mut cursor = (0usize, 0usize);

        // 第一遍：显式项先占槽（DOM 序）。
        for &node in kids {
            let s = self.style_of(node);
            let cp: GridPlacement = s.grid_column;
            let rp: GridPlacement = s.grid_row;
            let has_explicit = cp.start.is_some() || cp.span.is_some() || rp.start.is_some() || rp.span.is_some();
            if !has_explicit {
                auto_nodes.push(node);
                continue;
            }
            let fixed_col = clamp_start(cp.start, cols);
            let fixed_row = clamp_start(rp.start, rows);
            // C3：span 钳到 1..=(轨道数−起始+1)，即相对起始列/行，而非相对 0。
            let span_col = clamp_span(cp.span, fixed_col.map_or(cols, |c| cols - c));
            let span_row = clamp_span(rp.span, fixed_row.map_or(rows, |r| rows - r));

            let (r, c) = if fixed_col.is_some() && fixed_row.is_some() {
                (fixed_row.unwrap_or(0), fixed_col.unwrap_or(0))
            } else {
                scan_from(cursor, span_col, span_row, fixed_col, fixed_row, &occupied, cols, rows)
            };
            // 最终再钳一次，保证起点+span 不越界（同一格重叠允许，不丢项）。
            let sc = span_col.min(cols - c);
            let sr = span_row.min(rows - r);
            mark(&mut occupied, r, c, sr, sc);
            placed.push(PlacedItem { node, row: r, col: c, span_row: sr, span_col: sc });
            // 游标只前进到本项末尾之后。
            let end_col = c + sc;
            cursor = if end_col >= cols { (r + sr, 0) } else { (r, end_col) };
            if cursor.0 >= rows {
                cursor = (rows - 1, cols - 1);
            }
        }

        // 第二遍：自动项按 DOM 序，游标 row-major、sparse、不回退。
        for node in auto_nodes {
            let (r, c) = scan_from(cursor, 1, 1, None, None, &occupied, cols, rows);
            mark(&mut occupied, r, c, 1, 1);
            placed.push(PlacedItem { node, row: r, col: c, span_row: 1, span_col: 1 });
            let end_col = c + 1;
            cursor = if end_col >= cols { (r + 1, 0) } else { (r, end_col) };
            if cursor.0 >= rows {
                cursor = (rows - 1, cols - 1);
            }
        }

        placed
    }

    /// 布局 grid 容器子项；输出与 flex/table 同口径的 Flow（D-160）。
    #[allow(clippy::too_many_arguments)]
    pub(super) fn grid_children(&self, node: Option<NodeId>, style: &Style, width: f32, x: f32, y: f32, cb: ContainingBlock) -> Flow {
        let cols_tracks = style.grid_template_columns;
        let rows_tracks = style.grid_template_rows;
        let cols = cols_tracks.len.min(8);
        let rows = rows_tracks.len.min(8);
        let gap_raw = style.gap.max(0.0);
        let gap = if gap_raw.is_finite() { gap_raw } else { 0.0 };

        let kids: Vec<NodeId> = node
            .map_or(&[][..], |n| self.dom.children(n))
            .iter()
            .copied()
            .filter(|&k| !self.is_out_of_flow(k))
            .collect();

        // 先放置（不需轨道尺寸），再按占用项测量 auto 轨道。
        let placed = self.place_items(&kids, cols, rows);
        let mut col_auto = vec![0.0f32; cols];
        let mut row_auto = vec![0.0f32; rows];
        for item in &placed {
            let item_style = *self.style_of(item.node);
            let measured = self.measure_track_content(item.node, &item_style, cb);
            // 跨轨道项均摊到所跨各轨（与 D-138 表格 colspan 同源），避免重复放大。
            let cm = if measured.is_finite() { (measured / item.span_col.max(1) as f32).max(0.0) } else { 0.0 };
            let rm = if measured.is_finite() { (measured / item.span_row.max(1) as f32).max(0.0) } else { 0.0 };
            for c in item.col..(item.col + item.span_col).min(cols) {
                col_auto[c] = col_auto[c].max(cm);
            }
            for r in item.row..(item.row + item.span_row).min(rows) {
                row_auto[r] = row_auto[r].max(rm);
            }
        }

        // 列：净可用空间 = 内容宽 - gap*(n-1)。
        let col_avail = (width - gap * cols.saturating_sub(1) as f32).max(0.0);
        let col_widths = self.solve_tracks(&cols_tracks, col_avail, &col_auto);

        // 行：显式高度优先；auto 高度时以内容需求为净空间，避免 px 行被收缩为 0
        //（设计 §7.4 的 container_height 未入签名，按冻结签名自决：内容需求口径）。
        let row_demand: f32 = (0..rows)
            .map(|r| match rows_tracks.slots[r] {
                TrackSize::Px(px) => px.max(0.0),
                TrackSize::Percent(_) => 0.0,
                TrackSize::Fr(_) | TrackSize::Auto => row_auto[r],
            })
            .sum();
        let row_avail = match style.height {
            Length::Px(v) if v.is_finite() => (v.max(0.0) - gap * rows.saturating_sub(1) as f32).max(0.0),
            Length::Percent(p) if p.is_finite() => cb
                .height
                .map(|h| (h * p / 100.0).max(0.0) - gap * rows.saturating_sub(1) as f32)
                .unwrap_or(row_demand)
                .max(0.0),
            _ => row_demand.max(0.0),
        };
        let row_heights = self.solve_tracks(&rows_tracks, row_avail, &row_auto);

        // 逐项定位：复用 block() 测量，再平移到槽位原点。
        let mut out: Vec<Fragment> = Vec::with_capacity(placed.len());
        for item in &placed {
            let item_style = *self.style_of(item.node);

            let mut item_w: f32 = (item.col..(item.col + item.span_col).min(cols))
                .map(|c| col_widths.get(c).copied().unwrap_or(0.0))
                .sum();
            item_w += gap * item.span_col.saturating_sub(1) as f32;
            let mut item_h: f32 = (item.row..(item.row + item.span_row).min(rows))
                .map(|r| row_heights.get(r).copied().unwrap_or(0.0))
                .sum();
            item_h += gap * item.span_row.saturating_sub(1) as f32;
            if !item_w.is_finite() {
                item_w = 0.0;
            }
            if !item_h.is_finite() {
                item_h = 0.0;
            }

            let mut frag = self.block(
                0.0,
                0.0,
                Some(item.node),
                &item_style,
                ContainingBlock { width: item_w, height: Some(item_h) },
                &[],
            );

            // align-items 默认 stretch：height:auto 的项拉伸到所跨行高（U-G6-6① / §7.4）。
            // block() 的 width:auto 自然取 cb.width，但 height:auto 取内容高 auto_h、不读 cb.height；
            // 为保持 block() 零改，在此补一段仅作用于 grid 项的加法式后处理。
            if item_style.height == Length::Auto && item_h.is_finite() && item_h > 0.0 {
                let extras = frag.padding.sum_v() + frag.border.sum_v();
                let target_content_h = (item_h - extras).max(0.0);
                let current_content_h = (frag.rect.height - extras).max(0.0);
                if target_content_h > current_content_h + 0.01 {
                    let grow = target_content_h - current_content_h;
                    frag.rect.height = target_content_h + extras;
                    frag.flow_rect.height = frag.rect.height;
                    if let Some(clip) = frag.clip {
                        frag.clip = Some(zl_geom::Rect::new(clip.x, clip.y, clip.width, (clip.height + grow).max(0.0)));
                    }
                }
            }

            // 槽位原点 = 容器原点 + 前置轨道宽之和 + gap*前置轨道数。
            let mut origin_x: f32 = x + gap * item.col as f32;
            for c in 0..item.col.min(cols) {
                origin_x += col_widths.get(c).copied().unwrap_or(0.0);
            }
            let mut origin_y: f32 = y + gap * item.row as f32;
            for r in 0..item.row.min(rows) {
                origin_y += row_heights.get(r).copied().unwrap_or(0.0);
            }
            if !origin_x.is_finite() {
                origin_x = x;
            }
            if !origin_y.is_finite() {
                origin_y = y;
            }

            // 照 flex.rs:199-210：子片段、baseline、clip 与 flow_rect 同步平移。
            let (dx, dy) = (origin_x - frag.rect.x, origin_y - frag.rect.y);
            super::translate(&mut frag, dx, dy);
            super::shift_flow(&mut frag, dx, dy);
            out.push(frag);
        }

        // 容器高度只由显式行轨道决定（C3）；与 flex/table 同 Flow 口径。
        let mut height: f32 = row_heights.iter().sum::<f32>() + gap * rows.saturating_sub(1) as f32;
        if !height.is_finite() {
            height = 0.0;
        }
        Flow { fragments: out, height: height.max(0.0), first_top: None, last_bottom: 0.0 }
    }
}
