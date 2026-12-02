//! 任务中心 HTML 生成（E17）。
//!
//! 硬约束（C-09 / C-17 / C-18）：只用 `div`；需要并排时用
//! `display:inline-block;vertical-align:top`；不出现脚本、外链样式表、
//! `data:` / `http:` 资源与 Unicode 符号区段字符。禁用元素仍渲染，但带
//! `data-disabled="1"` 与中文原因。

use crate::view::{FooterAction, SemanticPanelState, TaskCenterView, TaskRow};

/// 生成任务中心整页 HTML。
pub fn render_html(view: &TaskCenterView) -> String {
    let mut out = String::new();
    out.push_str("<div class=\"page\">");
    out.push_str("<div class=\"title\">任务中心</div>");
    out.push_str("<div class=\"summary\">共 ");
    out.push_str(&view.rows.len().to_string());
    out.push_str(" 个任务；按任务编号升序排列</div>");

    out.push_str("<div class=\"list\">");
    out.push_str("<div class=\"list-title\">任务列表</div>");
    if view.rows.is_empty() {
        out.push_str("<div class=\"empty\">当前没有任务。使用命令行创建任务后会显示在这里。</div>");
    }
    for row in &view.rows {
        render_row(&mut out, row);
    }
    out.push_str("</div>");

    out.push_str("<div class=\"detail\">");
    out.push_str("<div class=\"detail-title\">任务详情</div>");
    match &view.detail {
        Some(detail) => {
            line(&mut out, "任务", &detail.name);
            line(&mut out, "编号", &format!("T-{}", detail.task_id.0));
            line(&mut out, "环境", &detail.context_line);
        }
        None => out.push_str("<div class=\"empty\">没有选中任务，详情暂不可用。</div>"),
    }
    out.push_str("</div>");

    out.push_str("<div class=\"semantic\">");
    out.push_str("<div class=\"semantic-title\">语义结果</div>");
    match &view.semantic_panel {
        SemanticPanelState::Empty { message } => {
            out.push_str("<div class=\"empty\">");
            out.push_str(&escape(message));
            out.push_str("</div>");
        }
    }
    out.push_str("</div>");

    out.push_str("<div class=\"timeline\">");
    out.push_str("<div class=\"timeline-title\">时间线</div>");
    if view.timeline.is_empty() {
        out.push_str("<div class=\"empty\">当前没有时间线事件。</div>");
    }
    for event in &view.timeline {
        out.push_str("<div class=\"event\">");
        out.push_str(&escape(&format!("第 {} 条 / {} / {}", event.seq, event.kind, event.at)));
        line_inline(&mut out, "摘要", &event.summary);
        out.push_str("</div>");
    }
    out.push_str("</div>");

    out.push_str("<div class=\"footer\">");
    out.push_str("<div class=\"footer-title\">操作</div>");
    for action in &view.footer {
        render_footer(&mut out, action);
    }
    out.push_str("<div class=\"action\" data-action=\"export-all\" style=\"display:inline-block;vertical-align:top\">导出全部产物</div>");
    out.push_str("<div class=\"hint\">人机接管在 M7 提供</div>");
    out.push_str("</div>");
    out.push_str("</div>");
    out
}

fn render_row(out: &mut String, row: &TaskRow) {
    out.push_str("<div class=\"row\" data-task=\"T-");
    out.push_str(&row.task_id.0.to_string());
    out.push_str("\">");
    line_inline(out, "编号", &format!("T-{}", row.task_id.0));
    line_inline(out, "任务", &row.name);
    line_inline(out, "主体", &row.principal_label);
    line_inline(out, "模式", &row.mode_label);
    line_inline(out, "状态", &row.state_label);
    line_inline(out, "进度", &row.progress);
    if let Some(approval) = row.approval {
        out.push_str("<div class=\"approval\" style=\"display:inline-block;vertical-align:top\">审批 A-");
        out.push_str(&approval.0.to_string());
        out.push_str("</div>");
        out.push_str("<div class=\"action\" data-action=\"approve\" data-approval=\"A-");
        out.push_str(&approval.0.to_string());
        out.push_str("\" data-task=\"T-");
        out.push_str(&row.task_id.0.to_string());
        out.push_str("\" style=\"display:inline-block;vertical-align:top\">批准</div>");
        out.push_str("<div class=\"action\" data-action=\"reject\" data-approval=\"A-");
        out.push_str(&approval.0.to_string());
        out.push_str("\" data-task=\"T-");
        out.push_str(&row.task_id.0.to_string());
        out.push_str("\" style=\"display:inline-block;vertical-align:top\">拒绝</div>");
    }
    out.push_str("</div>");
}

fn render_footer(out: &mut String, action: &FooterAction) {
    if action.action == "export-all" {
        return; // 由 render_html 统一写一份，避免重复按钮。
    }
    out.push_str("<div class=\"action\" data-action=\"");
    out.push_str(&escape(&action.action));
    out.push('"');
    if let Some(task) = action.task {
        out.push_str(" data-task=\"T-");
        out.push_str(&task.0.to_string());
        out.push('"');
    }
    if action.disabled {
        out.push_str(" data-disabled=\"1\"");
    }
    out.push_str(" style=\"display:inline-block;vertical-align:top\">");
    out.push_str(&escape(&action.label));
    if action.disabled {
        out.push_str("（");
        out.push_str(&escape(&action.disabled_reason));
        out.push(')');
    }
    out.push_str("</div>");
}

fn line(out: &mut String, label: &str, value: &str) {
    out.push_str("<div class=\"line\">");
    out.push_str(&escape(label));
    out.push('：');
    out.push_str(&escape(value));
    out.push_str("</div>");
}

fn line_inline(out: &mut String, label: &str, value: &str) {
    out.push_str("<div class=\"cell\" style=\"display:inline-block;vertical-align:top\">");
    out.push_str(&escape(label));
    out.push('：');
    out.push_str(&escape(value));
    out.push_str("</div>");
}

/// HTML 文本转义（避免任务名里的内容变成标签或属性）。
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 转义不引入符号区段字符() {
        assert_eq!(escape("a<b>&\"c"), "a&lt;b&gt;&amp;&quot;c");
        let value = escape("甲<乙>");
        assert!(!value.contains('<'), "转义后不能再有原始尖括号");
    }

    #[test]
    fn 空列表有明确空态文案() {
        let view = TaskCenterView {
            rows: Vec::new(),
            detail: None,
            filter: zl_kernel::TaskFilter::default(),
            semantic_panel: SemanticPanelState::Empty { message: "语义结果暂不可用".to_string() },
            timeline: Vec::new(),
            footer: Vec::new(),
        };
        let html = render_html(&view);
        assert!(html.contains("当前没有任务"));
        assert!(html.contains("语义结果暂不可用"));
    }
}
