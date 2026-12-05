//! 语义条目的 DOM 回链定位。
//!
//! `NodeLocator` 同时记录 arena 下标与结构化路径：同一 revision 内用 `node`
//! 直达，跨 revision 用 `path` 兜底。`PathStep` 定义在 `zl-dom`，这里只做
//! 再导出，保证快照与路径工具使用同一份类型。

use zl_dom::{node_path, Dom, NodeId};
use zl_json::Value;
use zl_task::DocId;

pub use zl_dom::path::PathStep;

/// 一条语义数据的来源定位。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeLocator {
    /// 所属文档。
    pub doc: DocId,
    /// arena 下标，来自 `zl_dom::NodeId`。
    pub node: u32,
    /// 与 `Dom::revision()` 同口径，超出 `u32` 时截断为最大值。
    pub revision: u32,
    /// 跨 revision 的后备定位，从文档根的子元素开始。
    pub path: Vec<PathStep>,
}

impl NodeLocator {
    /// 以固定键序写出 JSON：`doc, node, revision, path`。
    pub fn to_json(&self) -> Value {
        let mut root = Value::object();
        root.insert("doc", Value::Int(i64::from(self.doc.0)));
        root.insert("node", Value::Int(i64::from(self.node)));
        root.insert("revision", Value::Int(i64::from(self.revision)));
        root.insert(
            "path",
            Value::Array(self.path.iter().map(path_step_to_json).collect()),
        );
        root
    }
}

/// 为 DOM 节点生成可回链定位；非元素节点定位到其最近的元素祖先。
///
/// 本函数只读取 `Dom`，不修改也不产生副作用。
pub fn locate(dom: &Dom, doc: DocId, node: NodeId) -> NodeLocator {
    let revision = u32::try_from(dom.revision()).unwrap_or(u32::MAX);
    NodeLocator {
        doc,
        node: node.0,
        revision,
        path: node_path(dom, node),
    }
}

/// 路径步骤的固定键序写出：`tag, index`。
fn path_step_to_json(step: &PathStep) -> Value {
    let mut root = Value::object();
    root.insert("tag", Value::String(step.tag.clone()));
    root.insert("index", Value::Int(i64::from(step.index)));
    root
}

#[cfg(test)]
mod tests {
    use super::*;
    use zl_dom::{Element, NodeKind};

    fn sample_dom() -> Dom {
        let mut dom = Dom::new();
        let html = dom.alloc(NodeKind::Element(Element { tag: "html".into(), attrs: Vec::new() }));
        let head = dom.alloc(NodeKind::Element(Element { tag: "head".into(), attrs: Vec::new() }));
        let title = dom.alloc(NodeKind::Element(Element { tag: "title".into(), attrs: Vec::new() }));
        dom.append(dom.document(), html);
        dom.append(html, head);
        dom.append(head, title);
        dom
    }

    #[test]
    fn 定位记录文档节点版本与路径() {
        let dom = sample_dom();
        let title = dom.descendants(dom.document()).find(|&n| dom.tag(n) == Some("title")).unwrap();
        let locator = locate(&dom, DocId(3), title);
        assert_eq!(locator.doc, DocId(3));
        assert_eq!(locator.node, title.0);
        assert_eq!(locator.revision, u32::try_from(dom.revision()).unwrap());
        assert_eq!(locator.path.iter().map(|s| s.tag.as_str()).collect::<Vec<_>>(), vec!["html", "head", "title"]);
        assert_eq!(zl_json::to_string(&locator.to_json()), zl_json::to_string(&locator.to_json()));
    }
}
