#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! 主体身份：人、AI、程序。
//!
//! 「主体」是权限与隔离的基本单位：网络上下文归属某个主体，任务也归属某个主体，
//! 跨主体绑定上下文要走审批（架构 §2.7）。
//!
//! ID 分配遵循架构 §9.1 的约定：`0` 号固定留给「人」这个主体，
//! 其余主体从 `1` 开始单调分配，**分配过的 ID 绝不复用**。

use std::fmt;

/// 主体 ID。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PrincipalId(pub u32);

impl PrincipalId {
    /// 固定留给「人」的 0 号主体。
    pub const HUMAN: PrincipalId = PrincipalId(0);

    /// 构造一个 ID。
    pub const fn new(value: u32) -> PrincipalId {
        PrincipalId(value)
    }

    /// 取回数值。
    pub const fn get(self) -> u32 {
        self.0
    }
}

impl fmt::Display for PrincipalId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "主体#{}", self.0)
    }
}

/// 主体的种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PrincipalKind {
    /// 人：真人用户。
    Human,
    /// AI：智能体。
    Ai,
    /// 程序：自动化脚本或服务。
    Program,
}

impl PrincipalKind {
    /// 中文名称，用于命令行输出与错误信息。
    pub fn label(self) -> &'static str {
        match self {
            PrincipalKind::Human => "人",
            PrincipalKind::Ai => "AI",
            PrincipalKind::Program => "程序",
        }
    }
}

impl fmt::Display for PrincipalKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// 一个主体。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Principal {
    /// 主体 ID。
    pub id: PrincipalId,
    /// 种类。
    pub kind: PrincipalKind,
    /// 名字（给人看的）。
    pub name: String,
}

impl Principal {
    /// 新建一个主体。
    pub fn new(id: PrincipalId, kind: PrincipalKind, name: impl Into<String>) -> Principal {
        Principal { id, kind, name: name.into() }
    }
}

impl fmt::Display for Principal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}（{}）", self.name, self.kind)
    }
}

/// 单调的主体 ID 分配器。
///
/// 从 `1` 开始分配（`0` 留给固定的「人」主体），分配过的 ID 不会重复，也不会复用。
#[derive(Debug, Clone, Default)]
pub struct PrincipalAllocator {
    /// 下一个要分配的 ID。
    next_id: u32,
}

impl PrincipalAllocator {
    /// 新建一个分配器。
    pub fn new() -> PrincipalAllocator {
        PrincipalAllocator { next_id: 1 }
    }

    /// 分配一个 ID。
    pub fn allocate(&mut self) -> PrincipalId {
        let id = PrincipalId(self.next_id);
        self.next_id = self.next_id.saturating_add(1);
        id
    }

    /// 下一个会被分配到的 ID（不消耗它）。
    pub fn peek_next(&self) -> PrincipalId {
        PrincipalId(self.next_id)
    }
}

/// 主体表：分配 ID 并记录主体信息。
#[derive(Debug, Clone, Default)]
pub struct PrincipalRegistry {
    /// ID 分配器。
    allocator: PrincipalAllocator,
    /// 已登记的主体，按登记顺序排列。
    principals: Vec<Principal>,
}

impl PrincipalRegistry {
    /// 新建一个空的主体表。
    pub fn new() -> PrincipalRegistry {
        PrincipalRegistry { allocator: PrincipalAllocator::new(), principals: Vec::new() }
    }

    /// 登记一个主体，返回它的 ID 与完整信息。
    ///
    /// ID 从 `1` 开始单调分配，不会重复。
    pub fn register(&mut self, kind: PrincipalKind, name: impl Into<String>) -> Principal {
        let id = self.allocator.allocate();
        let principal = Principal::new(id, kind, name);
        self.principals.push(principal.clone());
        principal
    }

    /// 把固定的人主体（0 号）登记进来。
    pub fn register_human(&mut self, name: impl Into<String>) -> Principal {
        let principal = Principal::new(PrincipalId::HUMAN, PrincipalKind::Human, name);
        self.principals.insert(0, principal.clone());
        principal
    }

    /// 按 ID 查主体。
    pub fn get(&self, id: PrincipalId) -> Option<&Principal> {
        self.principals.iter().find(|principal| principal.id == id)
    }

    /// 有没有这个 ID。
    pub fn contains(&self, id: PrincipalId) -> bool {
        self.get(id).is_some()
    }

    /// 主体数量。
    pub fn len(&self) -> usize {
        self.principals.len()
    }

    /// 一个主体都没有。
    pub fn is_empty(&self) -> bool {
        self.principals.is_empty()
    }

    /// 依次遍历所有主体。
    pub fn iter(&self) -> impl Iterator<Item = &Principal> {
        self.principals.iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_unique() {
        let mut registry = PrincipalRegistry::new();
        let mut ids = Vec::new();
        for index in 0..100 {
            ids.push(registry.register(PrincipalKind::Program, format!("程序{index}")).id);
        }
        let mut sorted = ids.clone();
        sorted.dedup();
        assert_eq!(sorted.len(), ids.len(), "ID 不能重复");
    }

    #[test]
    fn ids_are_monotonic() {
        let mut registry = PrincipalRegistry::new();
        let first = registry.register(PrincipalKind::Ai, "甲").id;
        let second = registry.register(PrincipalKind::Ai, "乙").id;
        let third = registry.register(PrincipalKind::Program, "丙").id;
        assert!(first < second && second < third, "ID 必须单调递增");
    }

    #[test]
    fn ids_start_from_one() {
        let mut registry = PrincipalRegistry::new();
        assert_eq!(registry.register(PrincipalKind::Ai, "甲").id, PrincipalId::new(1));
        assert_eq!(registry.register(PrincipalKind::Ai, "乙").id, PrincipalId::new(2));
    }

    #[test]
    fn zero_is_reserved_for_human() {
        let mut registry = PrincipalRegistry::new();
        let human = registry.register_human("我");
        assert_eq!(human.id, PrincipalId::HUMAN);
        assert_eq!(human.kind, PrincipalKind::Human);
        // 分配器不会用到 0 号。
        assert_eq!(registry.register(PrincipalKind::Ai, "甲").id, PrincipalId::new(1));
    }

    #[test]
    fn registry_keeps_principals() {
        let mut registry = PrincipalRegistry::new();
        let principal = registry.register(PrincipalKind::Program, "抓取器");
        let found = registry.get(principal.id).expect("应当能查到");
        assert_eq!(found.name, "抓取器");
        assert_eq!(found.kind, PrincipalKind::Program);
        assert!(registry.contains(principal.id));
        assert!(registry.get(PrincipalId::new(999)).is_none());
    }

    #[test]
    fn allocator_never_repeats() {
        let mut allocator = PrincipalAllocator::new();
        let mut seen = Vec::new();
        for _ in 0..1000 {
            let id = allocator.allocate();
            assert!(!seen.contains(&id), "ID 不能重复");
            seen.push(id);
        }
    }

    #[test]
    fn kind_has_chinese_label() {
        assert_eq!(PrincipalKind::Human.label(), "人");
        assert_eq!(PrincipalKind::Ai.label(), "AI");
        assert_eq!(PrincipalKind::Program.label(), "程序");
    }
}
