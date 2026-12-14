#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! DOM 树。
//!
//! 节点存放在单一 arena（`Vec<Node>`）中，用 `NodeId` 互相引用，而不是 `Rc<RefCell<...>>`。
//! 这样没有引用计数开销、没有循环引用问题、也不会出现 `RefCell` 借用冲突，
//! 整棵树可以廉价地整体替换，为「不可变快照 + 并行样式/布局」打基础。

pub mod dirty;
pub mod path;

pub use dirty::{DirtySet, DomEdit};
pub use path::{node_path, path_string, resolve_path, PathStep};

use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};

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
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    /// 父节点；文档根与已分离的节点为 `None`。
    pub parent: Option<NodeId>,
    /// 子节点（按文档顺序）。
    pub children: Vec<NodeId>,
    /// 节点数据。
    pub kind: NodeKind,
}

/// 世系号分配器：只用于给每一个新建的 `Dom` 发号，不参与渲染决策。
static NEXT_LINEAGE: AtomicU64 = AtomicU64::new(1);

/// DOM 树。下标 0 固定为 `Document`。
///
/// `lineage` 区分两套独立的 arena：只有世系相同的两棵树，`NodeId` 才具有身份语义。
/// `revision` 只是「自上次快照以来有没有变更」的快速判据，不用于身份判定。
#[derive(Clone)]
pub struct Dom {
    nodes: Vec<Node>,
    lineage: u64,
    revision: u64,
}

impl Default for Dom {
    fn default() -> Self {
        Dom {
            nodes: Vec::new(),
            lineage: NEXT_LINEAGE.fetch_add(1, Ordering::Relaxed),
            revision: 0,
        }
    }
}

impl Dom {
    /// 世系号：两次独立解析必然不同；`Clone` 保持不变。
    pub fn lineage(&self) -> u64 {
        self.lineage
    }

    /// 变更计数：每次成功的 alloc/detach/append/insert_before/set_text/set_attr/remove_attr 递增。
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// 把变更计数抬到不小于 `floor` 的位置（D-209）。
    ///
    /// 导航替换 `Dom` 时旧树的计数可能高于新树，直接暴露会让对外版本倒退。
    /// 本方法只在这里向上抬升，低于 `floor` 才写；既有 `revision()` 语义与所有
    /// 旧方法完全不变。调用方传入 `old_revision + 1` 即可保证严格递增。
    pub fn advance_revision_to(&mut self, floor: u64) {
        if self.revision < floor {
            self.revision = floor;
        }
    }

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
        self.revision = self.revision.wrapping_add(1);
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

    /// 改文本；非文本节点返回 `false`；成功时 `revision` 递增。
    pub fn set_text(&mut self, id: NodeId, text: String) -> bool {
        match &mut self.nodes[id.index()].kind {
            NodeKind::Text(t) => {
                *t = text;
                self.revision = self.revision.wrapping_add(1);
                true
            }
            _ => false,
        }
    }

    /// 改／增属性；非元素返回 `false`；成功时 `revision` 递增。
    pub fn set_attr(&mut self, id: NodeId, name: &str, value: String) -> bool {
        let Some(el) = self.element_mut(id) else { return false };
        if let Some((_, slot)) = el.attrs.iter_mut().find(|(k, _)| k == name) {
            *slot = value;
        } else {
            el.attrs.push((name.to_string(), value));
        }
        self.revision = self.revision.wrapping_add(1);
        true
    }

    /// 删属性；属性不存在或节点非元素时返回 `false`；成功时 `revision` 递增。
    pub fn remove_attr(&mut self, id: NodeId, name: &str) -> bool {
        let Some(el) = self.element_mut(id) else { return false };
        let Some(pos) = el.attrs.iter().position(|(k, _)| k == name) else { return false };
        el.attrs.remove(pos);
        self.revision = self.revision.wrapping_add(1);
        true
    }

    /// 元素的可变引用；非元素返回 `None`。
    fn element_mut(&mut self, id: NodeId) -> Option<&mut Element> {
        match &mut self.nodes[id.index()].kind {
            NodeKind::Element(e) => Some(e),
            _ => None,
        }
    }

    /// 从当前父节点上摘下（子树保留，可再次挂载）；已经在树外时是空操作。
    pub fn detach(&mut self, id: NodeId) {
        if self.detach_inner(id) {
            self.revision = self.revision.wrapping_add(1);
        }
    }

    /// 摘链的内部实现；调用方负责决定何时递增 `revision`，避免 `insert_before` 重复计数。
    fn detach_inner(&mut self, id: NodeId) -> bool {
        let Some(parent) = self.nodes[id.index()].parent.take() else { return false };
        let children = &mut self.nodes[parent.index()].children;
        if let Some(pos) = children.iter().position(|&c| c == id) {
            children.remove(pos);
        }
        true
    }

    /// 追加为最后一个子节点。
    pub fn append(&mut self, parent: NodeId, child: NodeId) {
        self.insert_before(parent, child, None);
    }

    /// 插入到 `reference` 之前；`reference` 为 `None` 时追加到末尾。
    /// 若子节点已有父节点，先从原处摘下。
    pub fn insert_before(&mut self, parent: NodeId, child: NodeId, reference: Option<NodeId>) {
        self.detach_inner(child);
        let children = &mut self.nodes[parent.index()].children;
        let pos = match reference {
            Some(r) => children.iter().position(|&c| c == r).unwrap_or(children.len()),
            None => children.len(),
        };
        children.insert(pos, child);
        self.nodes[child.index()].parent = Some(parent);
        self.revision = self.revision.wrapping_add(1);
    }

    /// 以先序（父节点在子节点之前）遍历 `root` 及其所有后代。
    pub fn descendants(&self, root: NodeId) -> Descendants<'_> {
        Descendants { dom: self, stack: vec![root] }
    }

    /// 从 `id` 的父节点起向上遍历祖先（不含自身，也不含文档根）。
    pub fn ancestors(&self, id: NodeId) -> Ancestors<'_> {
        Ancestors { dom: self, next: self.parent(id) }
    }

    /// 导出为 `zl-json::Value`（裁定 C-21：序列化器放在数据所在的 crate）。
    ///
    /// **不导出 `lineage`**：它来自全局原子计数器，两次独立解析同一 HTML 会得到
    /// 不同的值，写进产物会破坏「冻结输入逐字节一致」。节点按 arena 下标顺序
    /// 输出，属性保持插入序。
    pub fn to_json(&self) -> zl_json::Value {
        use zl_json::Value;
        let mut root = Value::object();
        let mut nodes = Vec::with_capacity(self.nodes.len());
        for (index, node) in self.nodes.iter().enumerate() {
            let mut entry = Value::object();
            entry.insert("id", Value::Int(index as i64));
            match &node.kind {
                NodeKind::Document => {
                    entry.insert("kind", Value::String("Document".to_string()));
                }
                NodeKind::Element(element) => {
                    entry.insert("kind", Value::String("Element".to_string()));
                    entry.insert("tag", Value::String(element.tag.clone()));
                    let attrs: Vec<Value> = element
                        .attrs
                        .iter()
                        .map(|(name, value)| {
                            let mut attr = Value::object();
                            attr.insert("name", Value::String(name.clone()));
                            attr.insert("value", Value::String(value.clone()));
                            attr
                        })
                        .collect();
                    entry.insert("attrs", Value::Array(attrs));
                }
                NodeKind::Text(text) => {
                    entry.insert("kind", Value::String("Text".to_string()));
                    entry.insert("text", Value::String(text.clone()));
                }
                NodeKind::Comment(text) => {
                    entry.insert("kind", Value::String("Comment".to_string()));
                    entry.insert("text", Value::String(text.clone()));
                }
            }
            match node.parent {
                Some(parent) => entry.insert("parent", Value::Int(i64::from(parent.0))),
                None => entry.insert("parent", Value::Null),
            }
            entry.insert(
                "children",
                Value::Array(node.children.iter().map(|child| Value::Int(i64::from(child.0))).collect()),
            );
            nodes.push(entry);
        }
        root.insert("nodes", Value::Array(nodes));
        root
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

    #[test]
    fn to_json_不含全局世系号且两次同构树字节相同() {
        fn build() -> Dom {
            let mut dom = Dom::new();
            let doc = dom.document();
            let a = dom.alloc(NodeKind::Element(Element { tag: "p".into(), attrs: vec![("id".into(), "x".into())] }));
            let t = dom.alloc(NodeKind::Text("你好".into()));
            dom.append(doc, a);
            dom.append(a, t);
            dom
        }
        let first = zl_json::to_string(&build().to_json());
        let second = zl_json::to_string(&build().to_json());
        assert_eq!(first, second, "两次独立解析必须逐字节相同，不能含 lineage");
        assert!(!first.contains("lineage"));
        assert!(first.contains("你好"));
    }
}
