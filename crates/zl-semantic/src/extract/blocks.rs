//! 正文块：候选、密度启发式与隐藏标注（G03 / D-22）。

use zl_css::StyleTree;
use zl_dom::{Dom, NodeId};
use zl_task::{DocId, TaskId};

use super::{locator, node_text, visibility::classify_hidden, visibility::should_include, ExtractOptions};
use crate::{Block, BlockKind, HiddenReason};

const CONTENT_TAGS: &[&str] = &["p", "li", "blockquote", "pre", "td", "dd", "dt", "figcaption"];
const CONTAINER_TAGS: &[&str] = &["div", "section", "article"];
const EXCLUDED_CONTAINERS: &[&str] = &[
    "head", "nav", "aside", "footer", "script", "style", "noscript", "title", "thead", "template",
];

/// 返回（正文候选块，被默认口径剔除但保留痕迹的隐藏块）。
pub fn extract_blocks(
    dom: &Dom,
    styles: &StyleTree,
    task_id: TaskId,
    doc_id: DocId,
    opts: &ExtractOptions,
) -> (Vec<Block>, Vec<(Block, HiddenReason)>) {
    let _ = task_id;
    let mut blocks = Vec::new();
    let mut excluded = Vec::new();

    for node in dom.descendants(dom.document()) {
        let Some(tag) = dom.tag(node) else { continue };
        if !is_candidate(dom, node, tag) {
            continue;
        }
        if in_excluded_container(dom, node) {
            continue;
        }
        let text = node_text(dom, node).trim().to_string();
        if text.is_empty() {
            continue;
        }
        let reason = classify_hidden(dom, styles, node);
        let block = Block {
            kind: block_kind(tag),
            text,
            level: None,
            node: locator(dom, doc_id, node),
            hidden: reason.is_some(),
            hidden_reason: reason,
        };
        if let Some(reason) = reason {
            if should_include(opts, reason) {
                blocks.push(block);
            } else {
                excluded.push((block, reason));
            }
            continue;
        }
        if opts.drop_boilerplate && link_ratio(dom, node) > 0.5 && !inside_article(dom, node) {
            continue;
        }
        blocks.push(block);
    }
    (blocks, excluded)
}

fn is_candidate(dom: &Dom, node: NodeId, tag: &str) -> bool {
    if CONTENT_TAGS.contains(&tag) {
        return true;
    }
    if !CONTAINER_TAGS.contains(&tag) {
        return false;
    }
    dom.children(node).iter().any(|&child| {
        dom.text(child).is_some_and(|text| !text.trim().is_empty())
    })
}

fn block_kind(tag: &str) -> BlockKind {
    match tag {
        "li" => BlockKind::ListItem,
        "blockquote" => BlockKind::Quote,
        "pre" => BlockKind::Pre,
        "td" | "th" => BlockKind::Cell,
        "dd" | "dt" => BlockKind::Definition,
        "div" | "section" | "article" => BlockKind::Section,
        _ => BlockKind::Paragraph,
    }
}

fn in_excluded_container(dom: &Dom, node: NodeId) -> bool {
    dom.ancestors(node).any(|ancestor| {
        dom.tag(ancestor).is_some_and(|tag| EXCLUDED_CONTAINERS.contains(&tag))
    })
}

fn inside_article(dom: &Dom, node: NodeId) -> bool {
    dom.ancestors(node).any(|ancestor| dom.tag(ancestor) == Some("article"))
}

/// 链接文本占块内文本的比例；无文本时返回 0。
fn link_ratio(dom: &Dom, node: NodeId) -> f64 {
    let total = node_text(dom, node).chars().count();
    if total == 0 {
        return 0.0;
    }
    let linked: usize = dom
        .descendants(node)
        .filter(|&id| dom.tag(id) == Some("a"))
        .map(|id| node_text(dom, id).chars().count())
        .sum();
    linked as f64 / total as f64
}
