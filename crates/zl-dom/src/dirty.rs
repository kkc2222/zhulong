//! DOM 差异与归一化脏集（D01）。
//!
//! # arena 不变量（下游全部依赖它）
//!
//! [`Dom::alloc`] 只向 `nodes` 末尾追加，[`Dom::detach`] 只从 `children` 向量里摘链，
//! **槽位永不回收、永不重排**。因此在同一个 `lineage` 内，`NodeId(k)` 在任何时刻都指向
//! 同一个节点对象；`insert_before` 改变的是 `children` 的顺序，不是槽位下标。
//!
//! 日后任何会删除槽位、复用槽位或整体重排的操作，都必须同时更换 `lineage`
//! （或引入 per-node generation），否则本模块的 diff 与下游复用全部失效。
//!
//! 身份口径：`DomEdit.removed` 的 id 只在**旧** `Dom` 有效；其它集合与 `DirtySet.roots`
//! 只在**新** `Dom` 有效。跨世系不做结构指纹，一律整树降级。

use super::{Dom, NodeId, NodeKind};

/// 一次 DOM 变更的保守描述。
///
/// `Vec` 容纳同一节点的多重身份（例如一个节点既改了属性又改了父指针），
/// 归一化时由 [`DirtySet::from_edit`] 去重。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DomEdit {
    /// 新增槽位（新 Dom 有效，含尚未挂树的孤儿）。
    pub added: Vec<NodeId>,
    /// 被摘链的节点（旧 Dom 有效）。
    pub removed: Vec<NodeId>,
    /// 文本内容变化（新 Dom 有效）。
    pub text_changed: Vec<NodeId>,
    /// 属性变化（新 Dom 有效）。
    pub attr_changed: Vec<NodeId>,
    /// `parent` 或 `children` 变化（新 Dom 有效）；插入／删除的父节点也进这里。
    pub structure_changed: Vec<NodeId>,
    /// 跨世系或无法对齐：整树重算。
    pub full_rebuild: bool,
}

/// 下游（样式／布局／绘制）共用的归一化脏集，以「子树根」为粒度。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DirtySet {
    /// 需要连同全部后代一起重算的节点（新 Dom 有效）。
    pub roots: Vec<NodeId>,
    /// 整树脏。
    pub all: bool,
}

impl Dom {
    /// 当前树相对 `prev` 的差异；调用方向固定为「新.diff(&旧)」。
    ///
    /// `revision` 只作快速判据，不参与身份判定；身份由 `lineage` 决定。
    pub fn diff(&self, prev: &Dom) -> DomEdit {
        let mut edit = DomEdit::default();
        if self.lineage != prev.lineage {
            edit.full_rebuild = true;
            return edit;
        }
        let common = self.nodes.len().min(prev.nodes.len());
        for i in 0..common {
            let id = NodeId(i as u32);
            let old = &prev.nodes[i];
            let new = &self.nodes[i];
            if old == new {
                continue;
            }
            if old.parent != new.parent || old.children != new.children {
                push_unique(&mut edit.structure_changed, id);
                if let Some(p) = old.parent {
                    push_unique(&mut edit.structure_changed, p);
                }
                if let Some(p) = new.parent {
                    push_unique(&mut edit.structure_changed, p);
                }
            }
            match (&old.kind, &new.kind) {
                (NodeKind::Text(a), NodeKind::Text(b)) if a != b => {
                    push_unique(&mut edit.text_changed, id);
                }
                (NodeKind::Element(a), NodeKind::Element(b)) if a != b => {
                    push_unique(&mut edit.attr_changed, id);
                }
                _ if old.kind != new.kind => {
                    // 节点种类都变了：按最保守的三类同时标记。
                    push_unique(&mut edit.text_changed, id);
                    push_unique(&mut edit.attr_changed, id);
                    push_unique(&mut edit.structure_changed, id);
                }
                _ => {}
            }
        }
        for i in common..self.nodes.len() {
            edit.added.push(NodeId(i as u32));
        }
        for i in common..prev.nodes.len() {
            edit.removed.push(NodeId(i as u32));
        }
        edit
    }
}

impl DirtySet {
    /// 把 `DomEdit` 归一化为子树根集合。
    ///
    /// 旧树里的 id（`removed` 与结构变化里记录的旧父）必须先映射成「仍在新树中且已挂接」
    /// 的祖先；映射不到时置 `all = true`，覆盖优先于性能。
    pub fn from_edit(prev: &Dom, next: &Dom, edit: &DomEdit) -> Self {
        if edit.full_rebuild {
            return Self::full();
        }
        let mut set = DirtySet::default();
        let add = |candidate: NodeId, set: &mut DirtySet| match map_to_next(prev, next, candidate) {
            Some(root) if root == next.document() => set.all = true,
            Some(root) => push_unique(&mut set.roots, root),
            None => set.all = true,
        };
        for &id in &edit.added {
            add(id, &mut set);
        }
        for &id in &edit.text_changed {
            add(id, &mut set);
        }
        for &id in &edit.attr_changed {
            add(id, &mut set);
        }
        for &id in &edit.structure_changed {
            add(id, &mut set);
        }
        for &id in &edit.removed {
            add(id, &mut set);
        }
        set
    }

    /// 自身或任一祖先是否为子树根。
    pub fn covers(&self, dom: &Dom, node: NodeId) -> bool {
        if self.all {
            return true;
        }
        if self.roots.contains(&node) {
            return true;
        }
        // 孤儿槽位（id 不在当前树内）不会被任何有效祖先覆盖。
        if node.index() >= dom.len() {
            return false;
        }
        dom.ancestors(node).any(|a| self.roots.contains(&a))
    }

    /// 整树脏。
    pub fn full() -> Self {
        DirtySet { roots: Vec::new(), all: true }
    }
}

/// 去重后追加，保持首次出现的顺序。
fn push_unique(list: &mut Vec<NodeId>, id: NodeId) {
    if !list.contains(&id) {
        list.push(id);
    }
}

/// 带边界检查的父节点读取：`Dom::parent` 直接索引 arena，
/// 而 `DomEdit` 里可能含「另一棵树」的 id（如只 alloc 未 append 的孤儿）。
fn parent_checked(dom: &Dom, id: NodeId) -> Option<NodeId> {
    if id.index() >= dom.len() {
        return None;
    }
    dom.parent(id)
}

/// 节点是否仍挂在新树的文档根下（槽位存在但已成孤儿不算）。
fn attached(dom: &Dom, id: NodeId) -> bool {
    if id.index() >= dom.len() {
        return false;
    }
    let document = dom.document();
    let mut cur = Some(id);
    while let Some(node) = cur {
        if node == document {
            return true;
        }
        // 仍按边界检查取父，避免任何形式的越界裸下标。
        cur = parent_checked(dom, node);
    }
    false
}

/// 把可能属于旧树的 id 映射到新树里仍挂接的自身或最近祖先。
///
/// 映射不到一律返回 `None`，由 `from_edit` 保守降级为 `all = true`。
fn map_to_next(prev: &Dom, next: &Dom, id: NodeId) -> Option<NodeId> {
    if attached(next, id) {
        return Some(id);
    }
    // id 可能是只在新树中 alloc 的孤儿槽位（id == prev.len()），不能裸取 prev.parent。
    let mut cur = parent_checked(prev, id);
    while let Some(node) = cur {
        if attached(next, node) {
            return Some(node);
        }
        cur = parent_checked(prev, node);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Element;

    fn sample() -> (Dom, NodeId, NodeId, NodeId) {
        let mut dom = Dom::new();
        let doc = dom.document();
        let div = dom.alloc(NodeKind::Element(Element { tag: "div".into(), attrs: vec![("class".into(), "a".into())] }));
        let text = dom.alloc(NodeKind::Text("旧".into()));
        dom.append(doc, div);
        dom.append(div, text);
        (dom, doc, div, text)
    }

    #[test]
    fn revision_increments_once_per_change() {
        let (mut dom, doc, div, text) = sample();
        let start = dom.revision();
        assert!(dom.set_text(text, "新".into()));
        assert_eq!(dom.revision(), start + 1);
        assert!(dom.set_attr(div, "id", "x".into()));
        assert_eq!(dom.revision(), start + 2);
        assert!(dom.remove_attr(div, "class"));
        assert_eq!(dom.revision(), start + 3);
        assert!(!dom.remove_attr(div, "class"));
        assert_eq!(dom.revision(), start + 3, "失败的操作不计数");
        let extra = dom.alloc(NodeKind::Text("".into()));
        assert_eq!(dom.revision(), start + 4);
        dom.append(div, extra);
        assert_eq!(dom.revision(), start + 5, "append 内部不重复计 detach");
        dom.detach(extra);
        assert_eq!(dom.revision(), start + 6);
        dom.detach(extra);
        assert_eq!(dom.revision(), start + 6, "已在树外不计数");
        assert!(!dom.set_text(div, "x".into()), "元素不是文本节点");
        assert_eq!(dom.revision(), start + 6);
        assert!(dom.set_text(doc, "x".into()) == false);
    }

    #[test]
    fn four_change_kinds_are_classified() {
        let (prev, doc, div, text) = sample();
        // 文本变更
        let mut next = prev.clone();
        next.set_text(text, "新".into());
        let edit = next.diff(&prev);
        assert_eq!(edit.text_changed, vec![text]);
        assert!(edit.structure_changed.is_empty());
        assert!(DirtySet::from_edit(&prev, &next, &edit).covers(&next, text));

        // 属性变更
        let mut next = prev.clone();
        next.set_attr(div, "id", "q".into());
        let edit = next.diff(&prev);
        assert_eq!(edit.attr_changed, vec![div]);

        // 插入：新槽位 + 父节点结构变化
        let mut next = prev.clone();
        let added = next.alloc(NodeKind::Text("插入".into()));
        next.insert_before(div, added, Some(text));
        let edit = next.diff(&prev);
        assert_eq!(edit.added, vec![added]);
        assert!(edit.structure_changed.contains(&div));
        let dirty = DirtySet::from_edit(&prev, &next, &edit);
        assert!(dirty.covers(&next, div));
        assert!(dirty.covers(&next, added), "新增节点沿新树祖先命中");

        // 删除（detach）：被摘节点映射到旧父
        let mut next = prev.clone();
        next.detach(text);
        let edit = next.diff(&prev);
        assert!(edit.structure_changed.contains(&div));
        let dirty = DirtySet::from_edit(&prev, &next, &edit);
        assert!(dirty.covers(&next, div), "旧子节点的变更落到仍挂接的旧父");
        assert_eq!(next.parent(text), None);
        assert_eq!(doc, next.document());
    }

    #[test]
    fn cross_lineage_diff_falls_back_to_full() {
        let (a, _, _, _) = sample();
        let (b, _, _, _) = sample();
        assert_ne!(a.lineage(), b.lineage());
        let edit = b.diff(&a);
        assert!(edit.full_rebuild);
        assert!(DirtySet::from_edit(&a, &b, &edit).all);
        // Clone 保留世系号，因此同世系的差异仍是局部的。
        let mut c = a.clone();
        let t = c.alloc(NodeKind::Text("".into()));
        c.append(c.document(), t);
        assert!(!c.diff(&a).full_rebuild);
    }

    #[test]
    fn unattached_alloc_slot_does_not_panic_and_degrades_to_full() {
        // 复刻 QA 场景：新树多出一个只 alloc 未 append 的槽位，id 恰好等于 prev.len()。
        let (prev, _, _, _) = sample();
        let mut next = prev.clone();
        let orphan = next.alloc(NodeKind::Text("孤儿".into()));
        assert_eq!(orphan.index(), prev.len(), "前置条件：孤儿 id 越出旧树范围");
        let edit = next.diff(&prev);
        assert_eq!(edit.added, vec![orphan]);
        let dirty = DirtySet::from_edit(&prev, &next, &edit);
        assert!(dirty.all, "无法映射到旧树的 id 必须整树降级");
        assert!(dirty.covers(&next, orphan));
        // 非全量脏集遇到越界 id 也不能触发裸下标。
        assert!(!DirtySet { roots: Vec::new(), all: false }.covers(&prev, orphan));
    }

    #[test]
    fn covers_walks_ancestors_and_full_covers_everything() {
        let (dom, doc, div, text) = sample();
        let local = DirtySet { roots: vec![div], all: false };
        assert!(local.covers(&dom, div));
        assert!(local.covers(&dom, text));
        assert!(!local.covers(&dom, doc));
        assert!(DirtySet::full().covers(&dom, doc));
    }
}
