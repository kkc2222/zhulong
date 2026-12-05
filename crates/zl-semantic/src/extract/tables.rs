//! 表格规则提取（G05）：表头三策略、合并单元格只记录不展开。

use zl_css::StyleTree;
use zl_dom::{Dom, NodeId};
use zl_json::Value;
use zl_task::{DocId, TaskId};

use super::{locator, node_text, visibility::classify_hidden};
use crate::Table;

/// 返回（表格条目，合并单元格记录）；记录放进快照 extras，不改写单元格文本。
pub fn extract_tables(
    dom: &Dom,
    styles: &StyleTree,
    task_id: TaskId,
    doc_id: DocId,
) -> (Vec<Table>, Vec<Value>) {
    let _ = task_id;
    let mut tables = Vec::new();
    let mut spans = Vec::new();

    for node in dom.descendants(dom.document()) {
        if dom.tag(node) != Some("table") {
            continue;
        }
        let rows: Vec<NodeId> = dom
            .descendants(node)
            .filter(|&tr| dom.tag(tr) == Some("tr") && nearest_table(dom, tr) == Some(node))
            .collect();
        let mut headers = Vec::new();
        let mut body_start = 0usize;

        let thead = dom
            .descendants(node)
            .find(|&id| dom.tag(id) == Some("thead") && nearest_table(dom, id) == Some(node));
        if let Some(thead) = thead {
            headers = cells(dom, thead);
            body_start = rows.len();
            for (row_index, &tr) in rows.iter().enumerate() {
                if dom.ancestors(tr).any(|ancestor| ancestor == thead) {
                    body_start = body_start.min(row_index + 1);
                }
            }
            if body_start == rows.len() {
                body_start = 0;
            }
        } else if let Some(first) = rows.first() {
            let first_cells = cells(dom, *first);
            let has_th = dom
                .descendants(*first)
                .any(|id| dom.tag(id) == Some("th"));
            if has_th {
                headers = first_cells;
                body_start = 1;
            } else {
                headers = first_cells;
                body_start = 1;
            }
        }

        // 策略三（首行启发式）在无 `th` 与无 `thead` 时已由上面的分支覆盖。
        let mut table_rows = Vec::new();
        for (row_index, &tr) in rows.iter().enumerate().skip(body_start) {
            table_rows.push(cells(dom, tr));
            for (col_index, cell) in dom
                .descendants(tr)
                .filter(|&id| matches!(dom.tag(id), Some("td" | "th")))
                .enumerate()
            {
                let rowspan = parse_span(dom.attr(cell, "rowspan"));
                let colspan = parse_span(dom.attr(cell, "colspan"));
                if rowspan <= 1 && colspan <= 1 {
                    continue;
                }
                let mut record = Value::object();
                record.insert("table", Value::Int(i64::from(node.0)));
                record.insert("row", Value::Int(row_index as i64));
                record.insert("col", Value::Int(col_index as i64));
                record.insert("rowspan", Value::Int(i64::from(rowspan)));
                record.insert("colspan", Value::Int(i64::from(colspan)));
                spans.push(record);
            }
        }

        let reason = classify_hidden(dom, styles, node);
        tables.push(Table {
            headers,
            rows: table_rows,
            node: locator(dom, doc_id, node),
            hidden: reason.is_some(),
            hidden_reason: reason,
        });
    }
    (tables, spans)
}

fn cells(dom: &Dom, row: NodeId) -> Vec<String> {
    dom.descendants(row)
        .filter(|&id| matches!(dom.tag(id), Some("td" | "th")))
        .map(|id| node_text(dom, id).trim().to_string())
        .collect()
}

fn nearest_table(dom: &Dom, node: NodeId) -> Option<NodeId> {
    if dom.tag(node) == Some("table") {
        return Some(node);
    }
    dom.ancestors(node).find(|&ancestor| dom.tag(ancestor) == Some("table"))
}

fn parse_span(value: Option<&str>) -> u32 {
    value.and_then(|text| text.trim().parse::<u32>().ok()).unwrap_or(1)
}
