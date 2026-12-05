//! 标题三级回退、六类 landmark 与 `h1..h6` 大纲（G02）。

use zl_css::StyleTree;
use zl_dom::{Dom, NodeId};
use zl_task::{DocId, TaskId};

use super::{locator, node_text, visibility::classify_hidden};
use crate::{Heading, HiddenReason, Landmark, NodeLocator};

/// 标题三级回退：`<title>` → 首个 `h1` → 首个 ≥ 20 字的文本块。
pub fn extract_title(
    dom: &Dom,
    styles: &StyleTree,
    base_url: &zl_net::Url,
    task_id: TaskId,
    doc_id: DocId,
) -> (Option<String>, Option<NodeLocator>, bool, Option<HiddenReason>) {
    let _ = base_url;
    let _ = task_id;
    let root = dom.document();
    let mut found: Option<(String, NodeLocator)> = None;

    for node in dom.descendants(root) {
        if dom.tag(node) == Some("title") {
            let text = node_text(dom, node).trim().to_string();
            if !text.is_empty() {
                found = Some((text, locator(dom, doc_id, node)));
                break;
            }
        }
    }
    if found.is_none() {
        for node in dom.descendants(root) {
            if dom.tag(node) == Some("h1") {
                let text = node_text(dom, node).trim().to_string();
                if !text.is_empty() {
                    found = Some((text, locator(dom, doc_id, node)));
                    break;
                }
            }
        }
    }
    if found.is_none() {
        for node in dom.descendants(root) {
            let Some(tag) = dom.tag(node) else { continue };
            if !matches!(tag, "p" | "li" | "blockquote" | "pre" | "div" | "section" | "article") {
                continue;
            }
            if in_excluded_container(dom, node) {
                continue;
            }
            let text = node_text(dom, node).trim().to_string();
            if text.chars().count() >= 20 {
                found = Some((text, locator(dom, doc_id, node)));
                break;
            }
        }
    }

    match found {
        Some((text, node)) => {
            let reason = classify_hidden(dom, styles, zl_dom::NodeId(node.node));
            let hidden = reason.is_some();
            (Some(text), Some(node), hidden, reason)
        }
        None => (None, None, false, None),
    }
}

/// 六类 landmark：按标签名或 `role=` 识别，标签取 `aria-label` / `aria-labelledby`。
pub fn extract_landmarks(
    dom: &Dom,
    styles: &StyleTree,
    task_id: TaskId,
    doc_id: DocId,
) -> Vec<Landmark> {
    let _ = task_id;
    let mut out = Vec::new();
    for node in dom.descendants(dom.document()) {
        let Some(tag) = dom.tag(node) else { continue };
        let role = dom.attr(node, "role").unwrap_or("").to_ascii_lowercase();
        let kind = landmark_kind(tag, &role);
        let Some(kind) = kind else { continue };
        let reason = classify_hidden(dom, styles, node);
        out.push(Landmark {
            kind: kind.to_string(),
            label: landmark_label(dom, node),
            node: locator(dom, doc_id, node),
            hidden: reason.is_some(),
            hidden_reason: reason,
        });
    }
    out
}

/// `h1..h6` 大纲条目；层级即标签序号，消费方按序号栈还原树形。
pub fn extract_headings(
    dom: &Dom,
    styles: &StyleTree,
    task_id: TaskId,
    doc_id: DocId,
) -> Vec<Heading> {
    let _ = task_id;
    let mut out = Vec::new();
    for node in dom.descendants(dom.document()) {
        let Some(tag) = dom.tag(node) else { continue };
        let Some(level) = tag.strip_prefix('h').and_then(|s| s.parse::<u8>().ok()) else { continue };
        if !(1..=6).contains(&level) {
            continue;
        }
        let text = node_text(dom, node).trim().to_string();
        if text.is_empty() {
            continue;
        }
        let reason = classify_hidden(dom, styles, node);
        out.push(Heading {
            level,
            text,
            node: locator(dom, doc_id, node),
            hidden: reason.is_some(),
            hidden_reason: reason,
        });
    }
    out
}

fn landmark_kind(tag: &str, role: &str) -> Option<&'static str> {
    match role {
        "banner" => return Some("banner"),
        "navigation" => return Some("navigation"),
        "main" => return Some("main"),
        "complementary" => return Some("complementary"),
        "contentinfo" => return Some("contentinfo"),
        "search" => return Some("search"),
        _ => {}
    }
    match tag {
        "header" => Some("banner"),
        "nav" => Some("navigation"),
        "main" => Some("main"),
        "aside" => Some("complementary"),
        "footer" => Some("contentinfo"),
        "search" => Some("search"),
        _ => None,
    }
}

fn landmark_label(dom: &Dom, node: NodeId) -> Option<String> {
    if let Some(label) = dom.attr(node, "aria-label") {
        let trimmed = label.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    let reference = dom.attr(node, "aria-labelledby")?;
    for id in reference.split_whitespace() {
        for candidate in dom.descendants(dom.document()) {
            if dom.id(candidate) == Some(id) {
                let text = node_text(dom, candidate).trim().to_string();
                if !text.is_empty() {
                    return Some(text);
                }
            }
        }
    }
    None
}

fn in_excluded_container(dom: &Dom, node: NodeId) -> bool {
    dom.ancestors(node).any(|ancestor| {
        matches!(dom.tag(ancestor), Some("head" | "nav" | "aside" | "footer" | "script" | "style" | "noscript"))
    })
}
