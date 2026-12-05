//! 完整文档结构补全（D-21）。
//!
//! 与 [`crate::parse`] 并列：**先**按既有片段解析得到 DOM，**再**补成
//! `html > head > body` 并把 `title/meta/link/style/base` 迁进 head。
//! 既有 `parse()` 的 TreeBuilder 与默认片段行为完全不变，因此 M0–M6 的
//! DOM 快照与 B10 PNG 基线不受影响。

use zl_dom::{Dom, Element, NodeId, NodeKind};

use crate::parse;

/// 需要归入 `<head>` 的元素标签。
const HEAD_TAGS: &[&str] = &["title", "meta", "link", "style", "base"];

/// 解析 HTML 并补全最小文档结构。
///
/// 连续两次解析同一输入得到同构树；缺少 `<title>` 时**不**凭空造空标题。
pub fn parse_document(input: &[u8]) -> Dom {
    let mut dom = parse(input);
    complete_document(&mut dom);
    dom
}

/// 在原片段树上补 `html/head/body`，并迁移 head 专属元素。
fn complete_document(dom: &mut Dom) {
    let document = dom.document();
    let original: Vec<NodeId> = dom.children(document).to_vec();

    let html = match original.iter().copied().find(|&node| dom.tag(node) == Some("html")) {
        Some(node) => node,
        None => {
            let node = dom.alloc(NodeKind::Element(Element { tag: "html".to_string(), attrs: Vec::new() }));
            dom.append(document, node);
            for child in original {
                dom.append(node, child);
            }
            node
        }
    };

    // 顶层若有多个 html，只保留第一个，其余子树并入后摘掉空壳。
    let extra_html: Vec<NodeId> = dom
        .children(document)
        .iter()
        .copied()
        .filter(|&node| node != html && dom.tag(node) == Some("html"))
        .collect();
    for extra in extra_html {
        let children: Vec<NodeId> = dom.children(extra).to_vec();
        for child in children {
            dom.append(html, child);
        }
        dom.detach(extra);
    }

    let html_children: Vec<NodeId> = dom.children(html).to_vec();
    let head = find_or_create(dom, html, &html_children, "head");
    let body = find_or_create(dom, html, &html_children, "body");
    if child_position(dom, html, head) > child_position(dom, html, body) {
        dom.insert_before(html, head, Some(body));
    }

    // 重复的 head/body 合并到第一个，保证每种标签只出现一次。
    for tag in ["head", "body"] {
        let primary = if tag == "head" { head } else { body };
        let duplicates: Vec<NodeId> = dom
            .children(html)
            .iter()
            .copied()
            .filter(|&node| node != primary && dom.tag(node) == Some(tag))
            .collect();
        for duplicate in duplicates {
            let children: Vec<NodeId> = dom.children(duplicate).to_vec();
            for child in children {
                dom.append(primary, child);
            }
            dom.detach(duplicate);
        }
    }

    // 先序快照保证迁移后仍保持原来的相对顺序；已在 head 内的不动。
    let head_candidates: Vec<NodeId> = dom
        .descendants(html)
        .filter(|&node| dom.tag(node).is_some_and(|tag| HEAD_TAGS.contains(&tag)))
        .collect();
    for node in head_candidates {
        if dom.ancestors(node).any(|ancestor| ancestor == head) {
            continue;
        }
        dom.append(head, node);
    }

    // html 下除 head/body 外的内容一律归入 body。
    let remaining: Vec<NodeId> = dom
        .children(html)
        .iter()
        .copied()
        .filter(|&node| node != head && node != body)
        .collect();
    for node in remaining {
        dom.append(body, node);
    }
}

/// 在 `parent` 的直接子节点里找标签，找不到就新建并追加。
fn find_or_create(dom: &mut Dom, parent: NodeId, children: &[NodeId], tag: &str) -> NodeId {
    if let Some(&node) = children.iter().find(|&&child| dom.tag(child) == Some(tag)) {
        return node;
    }
    let node = dom.alloc(NodeKind::Element(Element { tag: tag.to_string(), attrs: Vec::new() }));
    dom.append(parent, node);
    node
}

/// 子节点在父节点下的位置；不在其中时返回最大值。
fn child_position(dom: &Dom, parent: NodeId, child: NodeId) -> usize {
    dom.children(parent).iter().position(|&node| node == child).unwrap_or(usize::MAX)
}
