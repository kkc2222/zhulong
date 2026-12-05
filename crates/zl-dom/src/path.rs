//! DOM 节点的稳定路径与回链定位。
//!
//! 路径只记录**元素**：文档根不进入路径；文本、注释节点定位到最近的元素祖先。
//! 每一步的 `index` 是同一父节点下**同名标签兄弟**的序号（从 0 起），
//! 因此插入其它标签不会让路径失效，而同名兄弟重排会如实反映到序号上。

use crate::{Dom, NodeId, NodeKind};

/// 路径中的一步：标签名加同名兄弟序号。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathStep {
    /// 小写的元素标签名。
    pub tag: String,
    /// 同一父节点下同名兄弟的序号，从 0 起。
    pub index: u32,
}

/// 生成从文档根到 `node` 的路径；非元素节点定位到最近的元素祖先。
///
/// 节点下标越界或已脱离任何元素链时返回空路径。本函数只读 `Dom`。
pub fn node_path(dom: &Dom, node: NodeId) -> Vec<PathStep> {
    if node.index() >= dom.len() {
        return Vec::new();
    }
    let Some(target) = nearest_element(dom, node) else {
        return Vec::new();
    };

    let mut chain: Vec<NodeId> = Vec::new();
    let mut cursor: Option<NodeId> = Some(target);
    // 深度上限取节点总数，畸形父子链也不会让纯函数卡死。
    let mut guard = 0usize;
    while let Some(id) = cursor {
        if matches!(dom.get(id).kind, NodeKind::Element(_)) {
            chain.push(id);
        }
        if id == dom.document() || guard > dom.len() {
            break;
        }
        cursor = dom.parent(id);
        guard += 1;
    }
    chain.reverse();

    chain
        .iter()
        .map(|&id| {
            let tag = dom.tag(id).unwrap_or("").to_string();
            PathStep { index: sibling_index(dom, id, &tag), tag }
        })
        .collect()
}

/// 按路径查找节点；路径为空、标签不匹配或序号越界时返回 `None`。
///
/// 这里的返回值是元素节点；若原路径取自文本节点，命中的是它最近的元素祖先。
pub fn resolve_path(dom: &Dom, path: &[PathStep]) -> Option<NodeId> {
    if path.is_empty() {
        return None;
    }
    let mut current = dom.document();
    for step in path {
        let mut seen = 0u32;
        let mut found = None;
        for &child in dom.children(current) {
            if dom.tag(child) == Some(step.tag.as_str()) {
                if seen == step.index {
                    found = Some(child);
                    break;
                }
                seen += 1;
            }
        }
        current = found?;
    }
    Some(current)
}

/// 路径的可读写法：`html>head>title[0]`。
///
/// 中间步骤只写标签名，最后一步总是带同名兄弟序号，便于在测试与日志中
/// 唯一定位目标节点。
pub fn path_string(dom: &Dom, node: NodeId) -> String {
    let path = node_path(dom, node);
    let Some(last) = path.len().checked_sub(1) else {
        return String::new();
    };
    path.iter()
        .enumerate()
        .map(|(index, step)| {
            if index == last {
                format!("{}[{}]", step.tag, step.index)
            } else {
                step.tag.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(">")
}

/// 从节点向上找最近的元素；文档根没有对应元素。
fn nearest_element(dom: &Dom, node: NodeId) -> Option<NodeId> {
    let mut cursor = node;
    let mut guard = 0usize;
    loop {
        if matches!(dom.get(cursor).kind, NodeKind::Element(_)) {
            return Some(cursor);
        }
        if cursor == dom.document() || guard > dom.len() {
            return None;
        }
        cursor = dom.parent(cursor)?;
        guard += 1;
    }
}

/// 统计 `id` 之前有多少个同名标签兄弟。
fn sibling_index(dom: &Dom, id: NodeId, tag: &str) -> u32 {
    let Some(parent) = dom.parent(id) else {
        return 0;
    };
    let mut index = 0u32;
    for &sibling in dom.children(parent) {
        if sibling == id {
            break;
        }
        if dom.tag(sibling) == Some(tag) {
            index += 1;
        }
    }
    index
}
