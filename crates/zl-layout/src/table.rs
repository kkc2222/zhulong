//! 表格布局（B09）：按元素标签识别表格，列宽均分，`colspan` / `rowspan` 只占槽位。
//!
//! 算法分两遍：第一遍扫出槽位网格（哪些列被跨行/跨列单元格占用），第二遍测量单元格内容、
//! 计算每行行高，再按「起始行到跨入行」的高度之和定位跨行格。单元格内容复用
//! [`Layouter::block`]，因此自动获得断行（B11）、盒模型与嵌套表格能力。
//!
//! 裁定 D-56：识别只看 `dom.tag()`，`thead/tbody/tfoot` 穿透但不穿嵌套 `table`，
//! 不改 UA 的 `display:block`；D-57：非法 span 一律归 1 并夹到剩余列/行。

use zl_css::{Display, Style};
use zl_dom::NodeId;
use zl_geom::Rect;

use super::{ContainingBlock, Flow, Fragment, FragmentKind, Layouter};

/// 防御性上限：避免恶意 `colspan` 造成超大网格分配；正常页面远小于此值。
const MAX_COLUMNS: usize = 1024;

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
        let col_width = (width / columns as f32).max(0.0);
        let slots = self.build_grid(&rows, columns);

        // 第二遍：测单元格内容，取每行起始单元格的最大外高作为该行行高。
        let mut row_heights = vec![0.0f32; rows.len()];
        let mut measured: Vec<(CellSlot, Fragment)> = Vec::with_capacity(slots.len());
        for slot in slots {
            let cell_box_w = col_width * slot.colspan as f32;
            let frag = self.block(
                0.0,
                0.0,
                Some(slot.node),
                &slot.style,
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
                let cell_w = col_width * slot.colspan as f32;
                let cell_h: f32 = row_heights[slot.row..slot.row + slot.rowspan].iter().sum();
                let nx = x + slot.col_start as f32 * col_width;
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
