#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! 主体身份：人、AI、程序。
//!
//! 「主体」是权限与隔离的基本单位：网络上下文归属某个主体，任务也归属某个主体，
//! 跨主体绑定上下文要走审批（架构 §2.7）。
//!
//! ID 分配遵循架构 §9.1 的约定：`0` 号固定留给「人」这个主体，
//! 其余主体从 `1` 开始单调分配，**分配过的 ID 绝不复用**。
//!
//! # 注册表里的 ID 是唯一的
//!
//! [`PrincipalRegistry`] 用「ID → 主体」的映射存主体，所以**同一个 ID
//! 不可能在注册表里出现两次**；用同一个 ID 再登记一次是**替换**，
//! 不是新增。
//!
//! `PrincipalId::HUMAN`（0 号）是「人」的固定 ID，而「人」是唯一的主体，
//! 所以 [`PrincipalRegistry::register_human`] 重复调用时视为**更新名字**，
//! 主体数量不变。
//!
//! # 模块分区（裁定 C-02 / C-03 / C-19）
//!
//! 除了主体身份，本 crate 还承纳三类「属于主体层」的类型：
//! [`ids`] 放网络上下文与审批的 ID、[`policy`] 放任务策略、
//! [`approval`] 放审批种类。它们原本住在 `zl-netctx`，下沉后
//! `zl-netctx` 改为再导出，**对外路径完全不变**，且不会产生依赖环。

pub mod approval;
pub mod ids;
pub mod policy;
pub mod token;

pub use approval::{
    ApprovalError, ApprovalKind, ApprovalLog, ApprovalOutcome, ApprovalRecord, ApprovalRequest,
    Denied, verify_approval,
};
pub use ids::{ApprovalId, NetworkContextId};
pub use policy::{
    decide, ActionRequest, Capability, Decision, DenyReason, Grant, Scope, TaskRef,
};
pub use policy::{ElevationPolicy, TaskPolicy};
pub use token::{KNOWN_SCOPES, Token, TokenScopes};

use std::collections::HashMap;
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
#[derive(Debug, Clone)]
pub struct PrincipalAllocator {
    /// 下一个要分配的 ID。
    next_id: u32,
}

impl Default for PrincipalAllocator {
    /// 默认从 `1` 开始分配（`0` 留给「人」）。
    ///
    /// 这一条必须和 [`PrincipalAllocator::new`] 一致：否则用 `Default`
    /// 建出来的注册表会把 0 号分配给普通主体，和「人」主体撞 ID。
    fn default() -> PrincipalAllocator {
        PrincipalAllocator::new()
    }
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
///
/// **注册表里的 ID 唯一**：主体按 ID 存进映射，所以同一个 ID 不可能有两条；
/// 重复登记同一个 ID 是**替换**已有条目（见 [`PrincipalRegistry::register_human`]）。
/// 登记顺序另外用一张表记着，保证 [`PrincipalRegistry::iter`] 的顺序稳定。
#[derive(Debug, Clone)]
pub struct PrincipalRegistry {
    /// ID 分配器。
    allocator: PrincipalAllocator,
    /// 主体表：ID → 主体。ID 是键，因此天然唯一。
    by_id: HashMap<PrincipalId, Principal>,
    /// 登记顺序（`iter()` 按这个顺序遍历）。
    order: Vec<PrincipalId>,
}

impl Default for PrincipalRegistry {
    /// 与 [`PrincipalRegistry::new`] 一致：ID 从 `1` 开始分配。
    fn default() -> PrincipalRegistry {
        PrincipalRegistry::new()
    }
}

impl PrincipalRegistry {
    /// 新建一个空的主体表。
    pub fn new() -> PrincipalRegistry {
        PrincipalRegistry {
            allocator: PrincipalAllocator::new(),
            by_id: HashMap::new(),
            order: Vec::new(),
        }
    }

    /// 登记一个主体，返回它的 ID 与完整信息。
    ///
    /// ID 从 `1` 开始单调分配，不会重复，也不会复用分配过的 ID。
    pub fn register(&mut self, kind: PrincipalKind, name: impl Into<String>) -> Principal {
        let id = self.allocator.allocate();
        let principal = Principal::new(id, kind, name);
        self.insert_principal(principal.clone());
        principal
    }

    /// 把固定的人主体（0 号）登记进来。
    ///
    /// 「人」是唯一的主体，所以**重复登记是更新而不是新增**：
    /// 第二次调用只把名字换掉，主体数量不变，位置也还是第一个。
    pub fn register_human(&mut self, name: impl Into<String>) -> Principal {
        let principal = Principal::new(PrincipalId::HUMAN, PrincipalKind::Human, name);
        // 人主体固定排在最前面，与其它主体的登记顺序无关。
        self.order.retain(|id| *id != PrincipalId::HUMAN);
        self.order.insert(0, PrincipalId::HUMAN);
        self.by_id.insert(PrincipalId::HUMAN, principal.clone());
        principal
    }

    /// 登记或替换一个主体。
    ///
    /// ID 已经存在时**替换**（登记位置不变），因此注册表里不会出现
    /// 两条 ID 相同的主体。
    fn insert_principal(&mut self, principal: Principal) {
        let id = principal.id;
        if !self.by_id.contains_key(&id) {
            self.order.push(id);
        }
        self.by_id.insert(id, principal);
    }

    /// 按 ID 查主体。
    pub fn get(&self, id: PrincipalId) -> Option<&Principal> {
        self.by_id.get(&id)
    }

    /// 有没有这个 ID。
    pub fn contains(&self, id: PrincipalId) -> bool {
        self.get(id).is_some()
    }

    /// 主体数量。
    pub fn len(&self) -> usize {
        self.by_id.len()
    }

    /// 一个主体都没有。
    pub fn is_empty(&self) -> bool {
        self.by_id.is_empty()
    }

    /// 依次遍历所有主体（按登记顺序）。
    pub fn iter(&self) -> impl Iterator<Item = &Principal> {
        let by_id = &self.by_id;
        self.order.iter().filter_map(move |id| by_id.get(id))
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

    #[test]
    fn 重复登记人主体是更新而不是新增() {
        let mut registry = PrincipalRegistry::new();
        registry.register_human("我");
        registry.register_human("也是我");
        assert_eq!(registry.len(), 1, "「人」是唯一的主体，重复登记不增加条目");
        let human = registry.get(PrincipalId::HUMAN).expect("应当能查到人主体");
        assert_eq!(human.name, "也是我");
        assert_eq!(human.kind, PrincipalKind::Human);
    }

    #[test]
    fn 注册表里不会有两条_id_相同的主体() {
        let mut registry = PrincipalRegistry::new();
        registry.register_human("我");
        for index in 0..50 {
            registry.register(PrincipalKind::Ai, format!("甲{index}"));
        }
        registry.register_human("还是我");
        assert_eq!(registry.len(), 51);
        let mut ids: Vec<PrincipalId> = registry.iter().map(|principal| principal.id).collect();
        ids.sort();
        let count = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), count, "注册表里不能有重复的 ID");
    }

    #[test]
    fn 人主体固定排在最前面() {
        let mut registry = PrincipalRegistry::new();
        registry.register(PrincipalKind::Ai, "甲");
        registry.register_human("我");
        let ids: Vec<PrincipalId> = registry.iter().map(|principal| principal.id).collect();
        assert_eq!(ids[0], PrincipalId::HUMAN, "人主体应当排在最前面：{ids:?}");
    }

    #[test]
    fn 默认的分配器也从一开始分配() {
        // `Default` 与 `new` 必须一致，否则 0 号会跟「人」主体撞 ID。
        let mut allocator = PrincipalAllocator::default();
        assert_eq!(allocator.allocate(), PrincipalId::new(1));
        let mut registry = PrincipalRegistry::default();
        assert_eq!(registry.register(PrincipalKind::Ai, "甲").id, PrincipalId::new(1));
    }
}
