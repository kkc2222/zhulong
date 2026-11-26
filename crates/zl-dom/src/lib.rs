#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! DOM 树。
//!
//! 节点存放在单一 arena（`Vec<Node>`）中，用 `NodeId` 互相引用，而不是 `Rc<RefCell<...>>`。
//! 这样没有引用计数开销、没有循环引用问题、也不会出现 `RefCell` 借用冲突，
//! 整棵树可以廉价地整体替换，为「不可变快照 + 并行样式/布局」打基础。

use std::fmt;

/// 节点句柄，即 arena 下标。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId(pub u32);

impl NodeId {
    /// 转为下标。
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// 元素节点数据。
#[derive(Debug, Clone, PartialEq)]
pub struct Element {
    /// 小写的标签名。
    pub tag: String,
    /// 属性列表，同名属性只保留第一个。
    pub attrs: Vec<(String, String)>,
}

impl Element {
    /// 读取属性。
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }

    /// `id` 属性。
    pub fn id(&self) -> Option<&str> {
        self.attr("id")
    }

    /// 是否含有某个 class。
    pub fn has_class(&self, class: &str) -> bool {
        self.attr("class").is_some_and(|v| v.split_whitespace().any(|c| c == class))
    }
}

/// 节点类型。
#[derive(Debug, Clone, PartialEq)]
pub enum NodeKind {
    /// 文档根。
    Document,
    /// 元素。
    Element(Element),
    /// 文本。
    Text(String),
    /// 注释。
    Comment(String),
}

/// 单个节点。
#[derive(Debug, Clone)]
pub struct Node {
    /// 父节点；文档根与已分离的节点为 `None`。
    pub parent: Option<NodeId>,
    /// 子节点（按文档顺序）。
    pub children: Vec<NodeId>,
    /// 节点数据。
    pub kind: NodeKind,
}

/// DOM 树。下标 0 固定为 `Document`。
#[derive(Clone, Default)]
pub struct Dom {
    nodes: Vec<Node>,
}

impl Dom {
    /// 创建只含文档根的空树。
    pub fn new() -> Self {
        let mut dom = Dom::default();
        dom.alloc(NodeKind::Document);
        dom
    }

    /// 文档根节点。
    pub fn document(&self) -> NodeId {
        NodeId(0)
    }

    /// 分配一个节点（暂不挂到树上）。
    pub fn alloc(&mut self, kind: NodeKind) -> NodeId {
        let id = NodeId(self.nodes.len() as u32);
        self.nodes.push(Node { parent: None, children: Vec::new(), kind });
        id
    }

    /// 节点数量。
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// 是否没有任何节点（空 `Dom` 只含文档根）。
    pub fn is_empty(&self) -> bool {
        self.nodes.len() <= 1
    }

    /// 读取节点。
    pub fn get(&self, id: NodeId) -> &Node {
        &self.nodes[id.index()]
    }

    /// 元素的属性值。
    pub fn attr(&self, id: NodeId, name: &str) -> Option<&str> {
        self.element(id).and_then(|e| e.attr(name))
    }

    /// 元素的 `id`。
    pub fn id(&self, id: NodeId) -> Option<&str> {
        self.element(id).and_then(|e| e.id())
    }

    /// 元素是否带有某个 class。
    pub fn has_class(&self, id: NodeId, class: &str) -> bool {
        self.element(id).is_some_and(|e| e.has_class(class))
    }

    /// 父节点。
    pub fn parent(&self, id: NodeId) -> Option<NodeId> {
        self.nodes[id.index()].parent
    }

    /// 子节点列表。
    pub fn children(&self, id: NodeId) -> &[NodeId] {
        &self.nodes[id.index()].children
    }

    /// 若为元素则返回元素数据。
    pub fn element(&self, id: NodeId) -> Option<&Element> {
        match &self.nodes[id.index()].kind {
            NodeKind::Element(e) => Some(e),
            _ => None,
        }
    }

    /// 若为元素则返回标签名。
    pub fn tag(&self, id: NodeId) -> Option<&str> {
        self.element(id).map(|e| e.tag.as_str())
    }

    /// 若为文本则返回内容。
    pub fn text(&self, id: NodeId) -> Option<&str> {
        match &self.nodes[id.index()].kind {
            NodeKind::Text(t) => Some(t.as_str()),
            _ => None,
        }
    }

    /// 从当前父节点上摘下（子树保留，可再次挂载）。
    pub fn detach(&mut self, id: NodeId) {
        if let Some(parent) = self.nodes[id.index()].parent.take() {
            let children = &mut self.nodes[parent.index()].children;
            if let Some(pos) = children.iter().position(|&c| c == id) {
                children.remove(pos);
            }
        }
    }

    /// 追加为最后一个子节点。
    pub fn append(&mut self, parent: NodeId, child: NodeId) {
        self.insert_before(parent, child, None);
    }

    /// 插入到 `reference` 之前；`reference` 为 `None` 时追加到末尾。
    /// 若子节点已有父节点，先从原处摘下。
    pub fn insert_before(&mut self, parent: NodeId, child: NodeId, reference: Option<NodeId>) {
        self.detach(child);
        let children = &mut self.nodes[parent.index()].children;
        let pos = match reference {
            Some(r) => children.iter().position(|&c| c == r).unwrap_or(children.len()),
            None => children.len(),
        };
        children.insert(pos, child);
        self.nodes[child.index()].parent = Some(parent);
    }

    /// 以先序（父节点在子节点之前）遍历 `root` 及其所有后代。
    pub fn descendants(&self, root: NodeId) -> Descendants<'_> {
        Descendants { dom: self, stack: vec![root] }
    }

    /// 从 `id` 的父节点起向上遍历祖先（不含自身，也不含文档根）。
    pub fn ancestors(&self, id: NodeId) -> Ancestors<'_> {
        Ancestors { dom: self, next: self.parent(id) }
    }
}

/// [`Dom::descendants`] 的迭代器。
pub struct Descendants<'a> {
    dom: &'a Dom,
    stack: Vec<NodeId>,
}

impl Iterator for Descendants<'_> {
    type Item = NodeId;

    fn next(&mut self) -> Option<NodeId> {
        let id = self.stack.pop()?;
        for &child in self.dom.children(id).iter().rev() {
            self.stack.push(child);
        }
        Some(id)
    }
}

/// [`Dom::ancestors`] 的迭代器。
pub struct Ancestors<'a> {
    dom: &'a Dom,
    next: Option<NodeId>,
}

impl Iterator for Ancestors<'_> {
    type Item = NodeId;

    fn next(&mut self) -> Option<NodeId> {
        let id = self.next?;
        if id == self.dom.document() {
            self.next = None;
            return None;
        }
        self.next = self.dom.parent(id);
        Some(id)
    }
}

impl fmt::Debug for Dom {
    /// 以缩进树的形式输出整个文档。
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fn pad(depth: usize) -> String {
            " ".repeat(depth * 2)
        }
        fn write_node(dom: &Dom, f: &mut fmt::Formatter<'_>, id: NodeId, depth: usize) -> fmt::Result {
            match &dom.get(id).kind {
                NodeKind::Document => {
                    writeln!(f, "{}document", pad(depth))?;
                }
                NodeKind::Element(e) => {
                    write!(f, "{}<{}", pad(depth), e.tag)?;
                    for (k, v) in &e.attrs {
                        write!(f, " {}=\"{}\"", k, v)?;
                    }
                    writeln!(f, ">")?;
                }
                NodeKind::Text(t) => {
                    let shown: String = t.chars().take(60).collect();
                    writeln!(f, "{}\"{}\"", pad(depth), shown.replace('\n', "\\n"))?;
                }
                NodeKind::Comment(c) => {
                    writeln!(f, "{}<!-- {} -->", pad(depth), c)?;
                }
            }
            for &child in dom.children(id) {
                write_node(dom, f, child, depth + 1)?;
            }
            Ok(())
        }
        write_node(self, f, self.document(), 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_and_walk() {
        let mut dom = Dom::new();
        let doc = dom.document();
        let a = dom.alloc(NodeKind::Element(Element { tag: "a".into(), attrs: vec![("href".into(), "#x".into())] }));
        let b = dom.alloc(NodeKind::Text("hi".into()));
        dom.append(doc, a);
        dom.append(a, b);
        assert_eq!(dom.tag(a), Some("a"));
        assert_eq!(dom.element(a).unwrap().attr("href"), Some("#x"));
        assert_eq!(dom.parent(b), Some(a));
        assert_eq!(dom.descendants(doc).collect::<Vec<_>>(), vec![doc, a, b]);
    }

    #[test]
    fn detach_and_reinsert() {
        let mut dom = Dom::new();
        let doc = dom.document();
        let (a, b, c) = (dom.alloc(NodeKind::Comment(String::new())), dom.alloc(NodeKind::Comment(String::new())), dom.alloc(NodeKind::Comment(String::new())));
        dom.append(doc, a);
        dom.append(doc, b);
        dom.insert_before(doc, c, Some(b));
        assert_eq!(dom.children(doc), &[a, c, b]);
        dom.insert_before(doc, b, Some(a));
        assert_eq!(dom.children(doc), &[b, a, c]);
        assert_eq!(dom.parent(b), Some(doc));
        dom.detach(b);
        assert_eq!(dom.children(doc), &[a, c]);
        assert_eq!(dom.parent(b), None);
    }
}
