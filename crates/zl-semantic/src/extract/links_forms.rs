//! 链接、表单与图片规则提取（G04）。

use zl_css::StyleTree;
use zl_dom::{Dom, NodeId};
use zl_net::{resolve_relative, Url};
use zl_task::{DocId, TaskId};

use super::{locator, node_text, visibility::classify_hidden};
use crate::{Field, Form, Image, Link};

/// `<a href>`：文本、绝对化地址、同源、rel 与下载标记。
pub fn extract_links(
    dom: &Dom,
    styles: &StyleTree,
    base_url: &Url,
    task_id: TaskId,
    doc_id: DocId,
) -> Vec<Link> {
    let _ = task_id;
    let mut out = Vec::new();
    for node in dom.descendants(dom.document()) {
        if dom.tag(node) != Some("a") {
            continue;
        }
        let Some(href) = dom.attr(node, "href") else { continue };
        if href.trim().is_empty() {
            continue;
        }
        let absolute = resolve_relative(base_url, href).map_or_else(|_| href.to_string(), |url| url.to_string());
        let same_origin = resolve_relative(base_url, href)
            .map_or(false, |url| same_origin(base_url, &url));
        let reason = classify_hidden(dom, styles, node);
        out.push(Link {
            text: node_text(dom, node).trim().to_string(),
            href: absolute,
            same_origin,
            rel: dom.attr(node, "rel").unwrap_or("").to_string(),
            download: dom.attr(node, "download").is_some(),
            node: locator(dom, doc_id, node),
            hidden: reason.is_some(),
            hidden_reason: reason,
        });
    }
    out
}

/// 表单及字段：`action/method`、字段属性、三种 label 关联与 option。
pub fn extract_forms(
    dom: &Dom,
    styles: &StyleTree,
    base_url: &Url,
    task_id: TaskId,
    doc_id: DocId,
) -> Vec<Form> {
    let _ = task_id;
    let mut out = Vec::new();
    for node in dom.descendants(dom.document()) {
        if dom.tag(node) != Some("form") {
            continue;
        }
        let action = dom.attr(node, "action").unwrap_or("").to_string();
        let action = if action.is_empty() {
            String::new()
        } else {
            resolve_relative(base_url, &action).map_or(action, |url| url.to_string())
        };
        let fields = dom
            .descendants(node)
            .filter(|&field| matches!(dom.tag(field), Some("input" | "select" | "textarea" | "button")))
            .map(|field| extract_field(dom, styles, field, doc_id))
            .collect();
        let reason = classify_hidden(dom, styles, node);
        out.push(Form {
            action,
            method: dom.attr(node, "method").unwrap_or("get").to_string(),
            fields,
            node: locator(dom, doc_id, node),
            hidden: reason.is_some(),
            hidden_reason: reason,
        });
    }
    out
}

/// 图片与需要绘制后才能理解的媒介。
pub fn extract_images(
    dom: &Dom,
    styles: &StyleTree,
    base_url: &Url,
    task_id: TaskId,
    doc_id: DocId,
) -> Vec<Image> {
    let _ = task_id;
    let mut out = Vec::new();
    for node in dom.descendants(dom.document()) {
        let Some(tag) = dom.tag(node) else { continue };
        if !matches!(tag, "img" | "svg" | "canvas" | "video") {
            continue;
        }
        let raw_src = dom.attr(node, "src").unwrap_or("").to_string();
        let src = if raw_src.is_empty() {
            String::new()
        } else {
            resolve_relative(base_url, &raw_src).map_or(raw_src, |url| url.to_string())
        };
        let reason = classify_hidden(dom, styles, node);
        out.push(Image {
            alt: dom.attr(node, "alt").unwrap_or("").to_string(),
            src,
            width: dom.attr(node, "width").map(str::to_string),
            height: dom.attr(node, "height").map(str::to_string),
            loading: dom.attr(node, "loading").map(str::to_string),
            needs_paint: matches!(tag, "canvas" | "svg" | "video"),
            node: locator(dom, doc_id, node),
            hidden: reason.is_some(),
            hidden_reason: reason,
        });
    }
    out
}

fn extract_field(dom: &Dom, styles: &StyleTree, node: NodeId, doc_id: DocId) -> Field {
    let name = dom.attr(node, "name").unwrap_or("").to_string();
    let field_type = match dom.tag(node) {
        Some("select") => "select".to_string(),
        Some("textarea") => "textarea".to_string(),
        Some("button") => "button".to_string(),
        _ => dom.attr(node, "type").unwrap_or("text").to_string(),
    };
    let options = if dom.tag(node) == Some("select") {
        dom.descendants(node)
            .filter(|&option| dom.tag(option) == Some("option"))
            .map(|option| {
                let text = node_text(dom, option).trim().to_string();
                let value = dom.attr(option, "value").unwrap_or(&text).to_string();
                (value, text)
            })
            .collect()
    } else {
        Vec::new()
    };
    let reason = classify_hidden(dom, styles, node);
    Field {
        name,
        field_type,
        required: dom.attr(node, "required").is_some(),
        placeholder: dom.attr(node, "placeholder").map(str::to_string),
        autocomplete: dom.attr(node, "autocomplete").map(str::to_string),
        label: label_for(dom, node),
        options,
        node: locator(dom, doc_id, node),
        hidden: reason.is_some(),
        hidden_reason: reason,
    }
}

/// 三种 label 关联：`for/id`、包裹 label、`aria-label`。
fn label_for(dom: &Dom, node: NodeId) -> Option<String> {
    if let Some(label) = dom.attr(node, "aria-label") {
        let trimmed = label.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    if let Some(id) = dom.id(node) {
        for candidate in dom.descendants(dom.document()) {
            if dom.tag(candidate) == Some("label") && dom.attr(candidate, "for") == Some(id) {
                let text = node_text(dom, candidate).trim().to_string();
                if !text.is_empty() {
                    return Some(text);
                }
            }
        }
    }
    let ancestor = dom.ancestors(node).find(|&ancestor| dom.tag(ancestor) == Some("label"))?;
    let text = node_text(dom, ancestor).trim().to_string();
    (!text.is_empty()).then_some(text)
}

fn same_origin(base: &Url, other: &Url) -> bool {
    base.scheme == other.scheme
        && base.host == other.host
        && base.effective_port() == other.effective_port()
}
