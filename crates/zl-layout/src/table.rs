//! 表格布局（B09）：按元素标签识别表格，默认列宽均分，`colspan` / `rowspan` 只占槽位。
//!
//! 算法分两遍：第一遍扫出槽位网格（哪些列被跨行/跨列单元格占用），第二遍测量单元格内容、
//! 计算每行行高，再按「起始行到跨入行」的高度之和定位跨行格。单元格内容复用
//! [`Layouter::block`]，因此自动获得断行（B11）、盒模型与嵌套表格能力。
//!
//! 裁定 D-56：识别只看 `dom.tag()`，`thead/tbody/tfoot` 穿透但不穿嵌套 `table`，
//! 不改 UA 的 `display:block`；D-57：非法 span 一律归 1 并夹到剩余列/行。
//! 裁定 D-133～D-142：显式 `table-layout:auto` 才测量列宽，显式
//! `border-collapse:collapse` 才合并相邻单元格共享边；两项正交，默认分支保基线。

use zl_css::{BorderCollapse, BorderStyle, Display, Style, TableLayout};
use zl_dom::NodeId;
use zl_geom::{Color, Edges, Rect};

use super::{ContainingBlock, Flow, Fragment, FragmentKind, Layouter};

/// 防御性上限：避免恶意 `colspan` 造成超大网格分配；正常页面远小于此值。
const MAX_COLUMNS: usize = 1024;

/// 最大内容探测宽度：max-content 近似口径（C4 / D-137）。
const MAX_CONTENT_PROBE: f32 = 10_000.0;

/// 分母/浮点比较保护阈值；不参与列宽分配结果，仅防 NaN 与除零。
const WIDTH_EPS: f32 = 0.001;

/// 把一个 span 属性转成有限的正整数：缺失、非整数、0、负数都归 1（D-57）。
fn normalize_span(raw: Option<&str>, limit: usize) -> usize {
    let parsed = raw
        .and_then(|s| s.parse::<i32>().ok())
        .filter(|&n| n > 0)
        .unwrap_or(1) as usize;
    parsed.max(1).min(limit.max(1))
}

/// 一个已分配到槽位的单元格。
struct CellSlot {
    node: NodeId,
    style: Style,
    row: usize,
    col_start: usize,
    colspan: usize,
    rowspan: usize,
}

/// 单条边的最终边框描述（宽度/样式/颜色一起绑定，避免三者来自不同胜者）。
#[derive(Clone, Copy, Debug, PartialEq)]
struct EdgeBorder {
    width: f32,
    style: BorderStyle,
    color: Color,
}

impl EdgeBorder {
    /// 从计算样式取一条边；样式为 None 时宽度按 compute_one 的归零语义视为 0。
    fn from_style(width: f32, style: BorderStyle, color: Color) -> Self {
        Self { width: if style == BorderStyle::None { 0.0 } else { width.max(0.0) }, style, color }
    }
}

/// 一个单元格四条边的最终边框；下标约定：0=上 1=右 2=下 3=左。
#[derive(Clone, Copy)]
struct CellBorders {
    top: EdgeBorder,
    right: EdgeBorder,
    bottom: EdgeBorder,
    left: EdgeBorder,
}

impl CellBorders {
    /// 由单元格计算样式构造初始副本（此时与 HEAD 完全等价）。
    fn from_style(style: &Style) -> Self {
        Self {
            top: EdgeBorder::from_style(style.border_width.top, style.border_style.top, style.border_color.top),
            right: EdgeBorder::from_style(style.border_width.right, style.border_style.right, style.border_color.right),
            bottom: EdgeBorder::from_style(style.border_width.bottom, style.border_style.bottom, style.border_color.bottom),
            left: EdgeBorder::from_style(style.border_width.left, style.border_style.left, style.border_color.left),
        }
    }

    /// 读一条边。
    fn get(&self, side: usize) -> EdgeBorder {
        match side {
            0 => self.top,
            1 => self.right,
            2 => self.bottom,
            _ => self.left,
        }
    }

    /// 写一条边。
    fn set(&mut self, side: usize, edge: EdgeBorder) {
        match side {
            0 => self.top = edge,
            1 => self.right = edge,
            2 => self.bottom = edge,
            _ => self.left = edge,
        }
    }

    /// 败者置 0：宽度 0、样式 None、颜色保留（绘制层按宽度/样式跳过）。
    fn clear(&mut self, side: usize) {
        let color = self.get(side).color;
        self.set(side, EdgeBorder { width: 0.0, style: BorderStyle::None, color });
    }

    /// 把副本写回计算样式副本，供 block() 生成 Fragment.border/style/color。
    fn apply_to(self, style: &mut Style) {
        style.border_width = Edges::new(self.top.width, self.right.width, self.bottom.width, self.left.width);
        style.border_style = Edges::new(self.top.style, self.right.style, self.bottom.style, self.left.style);
        style.border_color = Edges::new(self.top.color, self.right.color, self.bottom.color, self.left.color);
    }
}

/// 某个单元格在第 c 列起、跨 span 列所占的列宽之和；越界列按 0 处理。
fn span_width(widths: &[f32], start: usize, span: usize) -> f32 {
    widths.iter().skip(start).take(span).sum()
}

/// 合并一条共享边：宽者胜、平局由右/下侧胜；胜者不改，败者整条置 0。
fn resolve(winners: &mut CellBorders, losers: &mut CellBorders, side_a: usize, side_b: usize) {
    let a = winners.get(side_a);
    let b = losers.get(side_b);
    if a.width <= 0.0 && b.width <= 0.0 {
        return;
    }
    let a_wins = a.width > b.width + WIDTH_EPS;
    if a_wins {
        losers.clear(side_b);
    } else {
        winners.clear(side_a);
    }
}

/// 按冻结邻接判据生成边框副本；只改写副本，不写回样式树（D-140）。
fn merge_table_borders(slots: &[CellSlot]) -> Vec<CellBorders> {
    let mut edges: Vec<CellBorders> = slots.iter().map(|s| CellBorders::from_style(&s.style)).collect();
    for i in 0..slots.len() {
        for j in 0..slots.len() {
            if i == j {
                continue;
            }
            let (a, b) = (&slots[i], &slots[j]);
            // 用 split_at_mut 取得两个互不重叠的可变借用；胜负方向仍按 i / j 固定。
            let (first, second) = if i < j { edges.split_at_mut(j) } else { edges.split_at_mut(i) };
            let (edge_i, edge_j) = if i < j {
                (&mut first[i], &mut second[0])
            } else {
                (&mut second[0], &mut first[j])
            };
            // 水平：a.right 对 b.left，平局由右侧 b 胜。
            if a.row == b.row
                && a.rowspan == b.rowspan
                && a.col_start + a.colspan == b.col_start
            {
                resolve(edge_i, edge_j, 1, 3);
            }
            // 垂直：a.bottom 对 b.top，平局由下侧 b 胜。
            if a.col_start == b.col_start
                && a.colspan == b.colspan
                && a.row + a.rowspan == b.row
            {
                resolve(edge_i, edge_j, 2, 0);
            }
        }
    }
    edges
}

impl<'a> Layouter<'a> {
    /// 表格的子片段：一行一个 `Row`，行内若干 `Cell`。
    ///
    /// `width` / `(x, y)` 是表格的内容盒尺寸与左上角，表格自身的 margin/border/padding
    /// 仍由 [`Layouter::block`] 处理，本函数只产出内容。
    pub(super) fn table_children(&self, table: NodeId, width: f32, x: f32, y: f32) -> Flow {
        let rows = self.collect_rows(table);
        if rows.is_empty() {
            return Flow { fragments: Vec::new(), height: 0.0, first_top: None, last_bottom: 0.0 };
        }

        let columns = self.table_columns(&rows);
        // 默认口径保持与 HEAD 相同表达式、相同位置：auto 分支不读取该值。
        let col_width = (width / columns as f32).max(0.0);
        let slots = self.build_grid(&rows, columns);

        // 两个开关只读表格自身的计算样式；未声明即 Fixed / Separate。
        let table_style = *self.style_of(table);
        let auto = table_style.table_layout == TableLayout::Auto;
        let collapse = table_style.border_collapse == BorderCollapse::Collapse;
        // 边框副本在测量前一次生成，separate 分支不分配、不改写。
        let borders = if collapse { merge_table_borders(&slots) } else { Vec::new() };
        let col_widths = if auto {
            self.auto_column_widths(&slots, &borders, width, columns)
        } else {
            Vec::new()
        };

        // 第二遍：测单元格内容，取每行起始单元格的最大外高作为该行行高。
        let mut row_heights = vec![0.0f32; rows.len()];
        let mut measured: Vec<(CellSlot, Fragment)> = Vec::with_capacity(slots.len());
        for (i, slot) in slots.into_iter().enumerate() {
            let cell_box_w = if auto {
                span_width(&col_widths, slot.col_start, slot.colspan)
            } else {
                col_width * slot.colspan as f32
            };
            let mut effective = slot.style;
            if let Some(edge) = borders.get(i) {
                edge.apply_to(&mut effective);
            }
            let frag = self.block(
                0.0,
                0.0,
                Some(slot.node),
                &effective,
                ContainingBlock { width: cell_box_w, height: None },
                &[],
            );
            let outer_h = frag.rect.height + frag.margin.sum_v();
            row_heights[slot.row] = row_heights[slot.row].max(outer_h);
            measured.push((slot, frag));
        }

        let mut row_tops = vec![0.0f32; rows.len()];
        for (i, top) in row_tops.iter_mut().enumerate() {
            *top = row_heights[..i].iter().sum();
        }

        let mut out = Vec::with_capacity(rows.len());
        for (r, &row_node) in rows.iter().enumerate() {
            let mut cells = Vec::new();
            for (slot, proto) in measured.iter().filter(|(s, _)| s.row == r) {
                let cell_w = if auto {
                    span_width(&col_widths, slot.col_start, slot.colspan)
                } else {
                    col_width * slot.colspan as f32
                };
                let cell_h: f32 = row_heights[slot.row..slot.row + slot.rowspan].iter().sum();
                let nx = if auto {
                    x + span_width(&col_widths, 0, slot.col_start)
                } else {
                    x + slot.col_start as f32 * col_width
                };
                let ny = y + row_tops[r];
                let mut cell = proto.clone();
                let (dx, dy) = (nx - cell.rect.x, ny - cell.rect.y);
                super::translate(&mut cell, dx, dy);
                super::shift_flow(&mut cell, dx, dy);
                cell.rect = Rect::new(nx, ny, cell_w, cell_h);
                cell.flow_rect = cell.rect;
                cells.push(cell);
            }
            let row_rect = Rect::new(x, y + row_tops[r], width, row_heights[r]);
            let baseline = cells.first().map_or(row_rect.y, |c| c.baseline);
            out.push(Fragment {
                kind: FragmentKind::Row,
                node: Some(row_node),
                style: *self.style_of(row_node),
                rect: row_rect,
                margin: zl_geom::Edges::all(0.0),
                padding: zl_geom::Edges::all(0.0),
                border: zl_geom::Edges::all(0.0),
                children: cells,
                text: String::new(),
                baseline,
                clip: None,
                flow_rect: row_rect,
            });
        }

        let height: f32 = row_heights.iter().sum();
        debug_assert!(out.iter().all(|f| [f.rect.x, f.rect.y, f.rect.width, f.rect.height].iter().all(|v| v.is_finite())));
        Flow { fragments: out, height: height.max(0.0), first_top: None, last_bottom: 0.0 }
    }

    /// 自动列宽：先量每个单元格的 min/max，再按 C4 三分支求解每列宽度。
    ///
    /// `borders` 为空切片表示 separate；collapse 时测量必须用改写后的有效样式，
    /// 使盒模型 extras 与最终放置完全一致（D-142）。
    fn auto_column_widths(
        &self,
        slots: &[CellSlot],
        borders: &[CellBorders],
        width: f32,
        columns: usize,
    ) -> Vec<f32> {
        let mut mins = vec![0.0f32; columns];
        let mut maxs = vec![0.0f32; columns];

        for (i, slot) in slots.iter().enumerate() {
            let mut effective = slot.style;
            if let Some(edge) = borders.get(i) {
                edge.apply_to(&mut effective);
            }
            // min：包含块宽 0；max：包含块宽 MAX_CONTENT_PROBE。
            let min_frag = self.block(
                0.0,
                0.0,
                Some(slot.node),
                &effective,
                ContainingBlock { width: 0.0, height: None },
                &[],
            );
            let max_frag = self.block(
                0.0,
                0.0,
                Some(slot.node),
                &effective,
                ContainingBlock { width: MAX_CONTENT_PROBE, height: None },
                &[],
            );
            let lo = self.intrinsic_width(&min_frag).max(0.0).min(MAX_CONTENT_PROBE);
            let hi = self.intrinsic_width(&max_frag).max(lo).min(MAX_CONTENT_PROBE);

            // colspan=n：min/max 各除以 n 均摊到所跨列（D-138）。
            let n = slot.colspan.max(1) as f32;
            let end = (slot.col_start + slot.colspan).min(columns);
            for c in slot.col_start..end {
                mins[c] += lo / n;
                maxs[c] += hi / n;
            }
        }

        let available = width.max(0.0);
        let sum_min: f32 = mins.iter().sum();
        let sum_max: f32 = maxs.iter().sum();
        let mut out = vec![0.0f32; columns];

        if sum_max <= available {
            // A：可用宽 ≥ Σmax → 取 max，余量按列数平分（C4）。
            let spare = (available - sum_max) / columns as f32;
            for c in 0..columns {
                out[c] = maxs[c] + spare;
            }
        } else if sum_min <= available && sum_max - sum_min > WIDTH_EPS {
            // B：Σmin ≤ 可用宽 < Σmax → 以 min 为底，按 (max-min) 比例分配增量池。
            let pool = available - sum_min;
            let span = sum_max - sum_min;
            for c in 0..columns {
                out[c] = mins[c] + pool * (maxs[c] - mins[c]) / span;
            }
        } else {
            // C：Σmin > available（约束不可满足，按主理人裁定整体比例缩放，不保 min），
            //    或 max/min 几乎相等但装不下：保证有限值与总和守恒。
            let scale = if sum_min > WIDTH_EPS { available / sum_min } else { 0.0 };
            for c in 0..columns {
                out[c] = mins[c] * scale;
            }
        }

        // 末列吸收残差，保证 Σ列宽 == 表格内容宽。
        if columns > 0 {
            let head: f32 = out[..columns - 1].iter().sum();
            out[columns - 1] = (available - head).max(0.0);
        }
        for w in &mut out {
            if !w.is_finite() {
                *w = available / (columns.max(1) as f32);
            }
        }
        debug_assert!(out.iter().all(|w| w.is_finite() && *w >= 0.0));
        out
    }

    /// 收集表格的行：直接 `<tr>`  + 行组内的 `<tr>`；嵌套 `<table>` 一律不穿透。
    fn collect_rows(&self, table: NodeId) -> Vec<NodeId> {
        let mut rows = Vec::new();
        for &child in self.dom.children(table) {
            if self.is_hidden(child) {
                continue;
            }
            match self.dom.tag(child) {
                Some("tr") => rows.push(child),
                // 行组在 UA 里是 display:block，这里按标签穿透；内层表格不是行组，直接跳过。
                Some("thead") | Some("tbody") | Some("tfoot") => {
                    for &grand in self.dom.children(child) {
                        if !self.is_hidden(grand) && self.dom.tag(grand) == Some("tr") {
                            rows.push(grand);
                        }
                    }
                }
                _ => {}
            }
        }
        rows
    }

    /// `display:none` 的单元格与行组不生成盒子。
    fn is_hidden(&self, node: NodeId) -> bool {
        self.styles.get(node).is_some_and(|s| s.display == Display::None)
    }

    /// 行内单元格：只认 `td` / `th`，与行组一样跳过隐藏节点。
    fn collect_cells(&self, row: NodeId) -> Vec<NodeId> {
        self.dom.children(row)
            .iter()
            .copied()
            .filter(|&cell| !self.is_hidden(cell) && matches!(self.dom.tag(cell), Some("td") | Some("th")))
            .collect()
    }

    /// 列数 = 各行声明（规范化后、夹取前）colspan 之和的最大值，至少 1。
    fn table_columns(&self, rows: &[NodeId]) -> usize {
        let mut columns = 1usize;
        for &row in rows {
            let used: usize = self.collect_cells(row)
                .iter()
                .map(|&cell| normalize_span(self.dom.attr(cell, "colspan"), MAX_COLUMNS))
                .fold(0usize, |a, b| a.saturating_add(b));
            columns = columns.max(used.max(1));
        }
        columns.min(MAX_COLUMNS)
    }

    /// 第一遍：按行扫描槽位，跨行/跨列格覆盖的槽位不再生成第二个单元格。
    fn build_grid(&self, rows: &[NodeId], columns: usize) -> Vec<CellSlot> {
        let mut occupied = vec![vec![false; columns]; rows.len()];
        let mut slots = Vec::new();
        for (r, &row) in rows.iter().enumerate() {
            let mut col = 0usize;
            for cell in self.collect_cells(row) {
                while col < columns && occupied[r][col] {
                    col += 1;
                }
                if col >= columns {
                    break;
                }
                let colspan = normalize_span(self.dom.attr(cell, "colspan"), columns - col);
                let rowspan = normalize_span(self.dom.attr(cell, "rowspan"), rows.len() - r);
                for row_occupied in occupied.iter_mut().skip(r).take(rowspan) {
                    for cell_occupied in row_occupied.iter_mut().skip(col).take(colspan) {
                        *cell_occupied = true;
                    }
                }
                let style = self.styles.get(cell).copied().unwrap_or(Style::INITIAL);
                slots.push(CellSlot { node: cell, style, row: r, col_start: col, colspan, rowspan });
                col += colspan;
            }
        }
        slots
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn span_规范化覆盖非法输入() {
        assert_eq!(normalize_span(None, 3), 1);
        assert_eq!(normalize_span(Some("0"), 3), 1);
        assert_eq!(normalize_span(Some("-2"), 3), 1);
        assert_eq!(normalize_span(Some("abc"), 3), 1);
        assert_eq!(normalize_span(Some("2.5"), 3), 1);
        assert_eq!(normalize_span(Some("2"), 3), 2);
        assert_eq!(normalize_span(Some("99"), 3), 3);
    }
}
