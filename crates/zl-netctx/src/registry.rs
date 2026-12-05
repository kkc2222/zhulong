#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! 网络上下文的注册表与绑定策略。
//!
//! # 注册表
//!
//! [`NetworkContextRegistry`] 管三件事：
//!
//! - **创建**（[`NetworkContextRegistry::create`]）：分配一个**单调递增**的
//!   [`NetworkContextId`]，同名的上下文不能重复；
//! - **销毁**（[`NetworkContextRegistry::destroy`]）：清空存储、代数递增，
//!   并留下**墓碑**——销毁过的 id 永远不会被重新分配，迟到的请求会失败；
//! - **克隆**（[`NetworkContextRegistry::clone_context`]）：把 Cookie 罐与缓存
//!   的快照复制到一个新 id 上。
//!
//! # 绑定策略
//!
//! [`check_bind`] 回答「这个主体能不能用这个上下文」：
//!
//! - **同主体** → 允许；
//! - **AI 绑定人的上下文** → 需要审批（[`ApprovalKind::UseHumanContext`]），
//!   这是 Q10 的默认：AI 任务默认拿一个全新上下文，用人的上下文要用户点头；
//! - **程序** → 默认拒绝（[`DenyReason::ProgramDefault`]），
//!   除非任务策略显式允许使用人的上下文。

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use zl_json::Value;
use zl_principal::{Principal, PrincipalId, PrincipalKind};

// 裁定 C-03 / C-19：审批种类与任务策略下沉到主体层。
// 这里只做再导出，`check_bind` / `decide_bind` 的签名与调用方路径均不变。
pub use zl_principal::{ApprovalKind, ElevationPolicy, TaskPolicy};

use crate::context::{ContextPolicy, NetworkContext, NetworkContextId};

/// 注册表操作失败的原因。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RegistryError {
    /// 上下文不存在。
    NotFound(NetworkContextId),
    /// 上下文已经销毁过（墓碑），不能再用。
    Gone(NetworkContextId),
    /// 同一个主体下已经有同名的上下文。
    DuplicateName(String),
    /// 导入数据形态不符（H06-b：导入的 JSON 缺字段或类型不对）。
    Parse(String),
}

impl std::fmt::Display for RegistryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound(id) => write!(f, "网络上下文 {} 不存在", id.0),
            Self::Gone(id) => write!(f, "网络上下文 {} 已经销毁", id.0),
            Self::DuplicateName(name) => write!(f, "已经有同名的网络上下文：{name}"),
            Self::Parse(reason) => write!(f, "导入失败：{reason}"),
        }
    }
}

impl std::error::Error for RegistryError {}

/// 拒绝的理由。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DenyReason {
    /// 程序默认不能使用网络上下文。
    ProgramDefault,
    /// 跨主体绑定，而该上下文不允许被别人绑定。
    CrossPrincipal,
    /// 上下文不存在（没创建过）。
    NotFound,
}

impl DenyReason {
    /// 拒绝理由的中文说明。
    pub fn label(self) -> &'static str {
        match self {
            DenyReason::ProgramDefault => "程序默认不能使用网络上下文",
            DenyReason::CrossPrincipal => "该网络上下文不允许被别的主体绑定",
            DenyReason::NotFound => "网络上下文不存在",
        }
    }
}

/// 绑定失败的原因。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BindError {
    /// 需要用户审批。
    NeedsApproval(ApprovalKind),
    /// 直接拒绝。
    Deny(DenyReason),
    /// 上下文已经销毁。
    Gone(NetworkContextId),
}

impl std::fmt::Display for BindError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NeedsApproval(kind) => write!(f, "需要用户审批：{}", kind.label()),
            Self::Deny(reason) => write!(f, "不允许绑定：{}", reason.label()),
            Self::Gone(id) => write!(f, "网络上下文 {} 已经销毁", id.0),
        }
    }
}

impl std::error::Error for BindError {}

/// 绑定的结论。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BindDecision {
    /// 允许。
    Allow,
    /// 需要审批。
    NeedApproval(ApprovalKind),
    /// 拒绝。
    Deny(DenyReason),
    /// 上下文已经销毁过（墓碑）。
    Gone(NetworkContextId),
}

impl BindDecision {
    /// 是不是允许。
    pub fn is_allowed(&self) -> bool {
        matches!(self, BindDecision::Allow)
    }
}

/// 网络上下文注册表。
///
/// 上下文对象放在 `Arc<Mutex<_>>` 里：**同一个上下文被多个任务绑定时
/// 共享同一个罐子**（N-A2），锁的粒度是一次请求。
#[derive(Debug, Default)]
pub struct NetworkContextRegistry {
    /// 活着的上下文。
    contexts: BTreeMap<NetworkContextId, Arc<Mutex<NetworkContext>>>,
    /// 销毁过的 id（墓碑）：永远不再分配。
    tombstones: BTreeSet<NetworkContextId>,
    /// 已经用掉的名字（主体 + 名字）。
    names: BTreeSet<(PrincipalId, String)>,
    /// 主体种类，用来判断绑定策略。
    kinds: BTreeMap<PrincipalId, PrincipalKind>,
    /// 下一个要分配的 id（从 1 开始，0 留给人）。
    next_id: u64,
}

impl NetworkContextRegistry {
    /// 新建一个空注册表。
    pub fn new() -> NetworkContextRegistry {
        NetworkContextRegistry {
            contexts: BTreeMap::new(),
            tombstones: BTreeSet::new(),
            names: BTreeSet::new(),
            kinds: BTreeMap::new(),
            next_id: 1,
        }
    }

    /// 创建一个上下文。
    ///
    /// id 单调递增且**永不复用**；同一个主体下名字必须唯一。
    pub fn create(
        &mut self,
        owner: &Principal,
        name: &str,
        policy: ContextPolicy,
    ) -> Result<NetworkContextId, RegistryError> {
        if self.names.contains(&(owner.id, name.to_string())) {
            return Err(RegistryError::DuplicateName(name.to_string()));
        }
        let id = NetworkContextId(self.next_id);
        self.next_id += 1;
        self.names.insert((owner.id, name.to_string()));
        self.kinds.insert(owner.id, owner.kind);
        let context = NetworkContext::new(id, name, owner.id, policy);
        self.contexts.insert(id, Arc::new(Mutex::new(context)));
        Ok(id)
    }

    /// 销毁一个上下文：清空存储、代数递增，并留下墓碑。
    pub fn destroy(&mut self, id: NetworkContextId) -> Result<(), RegistryError> {
        let Some(context) = self.contexts.remove(&id) else {
            return Err(if self.tombstones.contains(&id) {
                RegistryError::Gone(id)
            } else {
                RegistryError::NotFound(id)
            });
        };
        if let Ok(mut guard) = context.lock() {
            guard.destroy();
        }
        self.tombstones.insert(id);
        Ok(())
    }

    /// 克隆一个上下文：把 Cookie 罐与缓存的快照复制到一个新 id 上。
    ///
    /// 新上下文归属同一个主体、沿用同一份策略，只是名字不同。
    /// Cookie 的**分区键**会一并复制，否则克隆出来的 Cookie 会掉进默认分区。
    pub fn clone_context(
        &mut self,
        id: NetworkContextId,
        new_name: &str,
    ) -> Result<NetworkContextId, RegistryError> {
        let Some(source) = self.contexts.get(&id) else {
            return Err(if self.tombstones.contains(&id) {
                RegistryError::Gone(id)
            } else {
                RegistryError::NotFound(id)
            });
        };
        let (owner, policy, cookies, cache) = {
            let guard = source.lock().expect("上下文锁不该中毒");
            (
                guard.owner,
                guard.policy.clone(),
                guard.snapshot_cookies_with_partitions(),
                guard.snapshot_cache(),
            )
        };
        if self.names.contains(&(owner, new_name.to_string())) {
            return Err(RegistryError::DuplicateName(new_name.to_string()));
        }
        let new_id = NetworkContextId(self.next_id);
        self.next_id += 1;
        self.names.insert((owner, new_name.to_string()));
        let mut context = NetworkContext::new(new_id, new_name, owner, policy);
        context.restore_cookies(cookies);
        context.restore_cache(cache);
        self.contexts.insert(new_id, Arc::new(Mutex::new(context)));
        Ok(new_id)
    }

    /// 取一个上下文；销毁过的 id 返回 `None`。
    pub fn get(&self, id: NetworkContextId) -> Option<Arc<Mutex<NetworkContext>>> {
        self.contexts.get(&id).cloned()
    }

    /// 导出一个上下文的完整数据（H06-b / D-35）。
    ///
    /// 只出数据，**不落盘**：写 `<数据根>/exports/netctx/<id>.json` 由调用方
    /// （dispatch / CLI）负责。销毁过与不存在的 id 都拒绝导出。
    pub fn export_context(&self, id: NetworkContextId) -> Result<Value, RegistryError> {
        let context = self
            .contexts
            .get(&id)
            .ok_or_else(|| {
                if self.tombstones.contains(&id) {
                    RegistryError::Gone(id)
                } else {
                    RegistryError::NotFound(id)
                }
            })?;
        let guard = context.lock().expect("上下文锁不该中毒");
        Ok(guard.export_json())
    }

    /// 从导出数据导入一个新上下文（H06-b）。
    ///
    /// 新上下文归属 `owner`；名字取导出值里的 `name` 字段（调用方可以先改写
    /// 该字段来避免同名冲突）。id 由注册表重新分配，导入的是**活着的**上下文
    /// ——生命周期状态不随导出迁移。
    pub fn import_context(
        &mut self,
        owner: &Principal,
        value: &Value,
    ) -> Result<NetworkContextId, RegistryError> {
        let name = value
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(|| RegistryError::Parse("导入数据缺少 name 字段".to_string()))?
            .to_string();
        if self.names.contains(&(owner.id, name.clone())) {
            return Err(RegistryError::DuplicateName(name));
        }
        // 名字与归属定下来之后先占位，再用 import_json 恢复数据面
        // （policy / identity / cookies / cache 等的解析与校验都在 import_json
        // 一处完成，这里不做第二遍）；import_json 失败时回滚占位。
        let id = NetworkContextId(self.next_id);
        let context = NetworkContext::new(id, &name, owner.id, crate::context::ContextPolicy::default());
        self.next_id += 1;
        self.names.insert((owner.id, name));
        self.kinds.insert(owner.id, owner.kind);
        self.contexts.insert(id, Arc::new(Mutex::new(context)));
        let guard = self.contexts.get(&id).expect("刚插入的上下文应当取得到").clone();
        let import_result = match guard.lock() {
            Ok(mut inner) => inner.import_json(value),
            Err(_) => Err(RegistryError::Parse("上下文锁中毒，导入中止".to_string())),
        };
        if let Err(error) = import_result {
            self.contexts.remove(&id);
            self.names.remove(&(owner.id, value.get("name").and_then(Value::as_str).unwrap_or_default().to_string()));
            // id 不回收：与「销毁过的 id 永不复用」同一口径，导入失败只是空耗一个号。
            return Err(error);
        }
        Ok(id)
    }

    /// 这个上下文是不是**人的**网络上下文（S-A6 / M9 I02 的可复用判定）。
    ///
    /// 上下文不存在时返回 `false`；归属主体的种类按注册表登记，
    /// 没登记过按「人」处理（与 [`Self::principal_kind`] 同一口径）。
    pub fn is_human_context(&self, id: NetworkContextId) -> bool {
        let Some(context) = self.contexts.get(&id) else {
            return false;
        };
        let owner = context.lock().expect("上下文锁不该中毒").owner;
        self.principal_kind(owner) == PrincipalKind::Human
    }

    /// 记下某个主体的种类（注册表需要它来判断绑定策略）。
    pub fn register_principal(&mut self, principal: &Principal) {
        self.kinds.insert(principal.id, principal.kind);
    }

    /// 某个主体的种类；没登记过按「人」处理。
    pub fn principal_kind(&self, id: PrincipalId) -> PrincipalKind {
        self.kinds.get(&id).copied().unwrap_or(PrincipalKind::Human)
    }

    /// 所有活着的上下文 id。
    pub fn ids(&self) -> Vec<NetworkContextId> {
        self.contexts.keys().copied().collect()
    }

    /// 所有墓碑（销毁过的 id）。
    pub fn tombstones(&self) -> Vec<NetworkContextId> {
        self.tombstones.iter().copied().collect()
    }

    /// 活着的上下文数量。
    pub fn len(&self) -> usize {
        self.contexts.len()
    }

    /// 一个上下文都没有。
    pub fn is_empty(&self) -> bool {
        self.contexts.is_empty()
    }
}

/// 判断某个主体能不能绑定某个上下文。
///
/// - 同主体 → 允许；
/// - AI 绑定人的上下文 → [`BindError::NeedsApproval`]（Q10 的默认）；
/// - 程序 → 默认 [`BindError::Deny`]；
/// - 上下文已经销毁 → [`BindError::Gone`]。
pub fn check_bind(
    registry: &NetworkContextRegistry,
    principal: &Principal,
    id: NetworkContextId,
    policy: &TaskPolicy,
) -> Result<(), BindError> {
    match decide_bind(registry, principal, id, policy) {
        BindDecision::Allow => Ok(()),
        BindDecision::NeedApproval(kind) => Err(BindError::NeedsApproval(kind)),
        BindDecision::Deny(reason) => Err(BindError::Deny(reason)),
        BindDecision::Gone(id) => Err(BindError::Gone(id)),
    }
}

/// 与 [`check_bind`] 一样的判断，但给出结论而不是错误。
pub fn decide_bind(
    registry: &NetworkContextRegistry,
    principal: &Principal,
    id: NetworkContextId,
    policy: &TaskPolicy,
) -> BindDecision {
    let Some(context) = registry.get(id) else {
        // 上下文不在了：销毁过的给「已销毁」，从来没创建过的给「不存在」。
        return if registry.tombstones().contains(&id) {
            BindDecision::Gone(id)
        } else {
            BindDecision::Deny(DenyReason::NotFound)
        };
    };
    let (owner, bindable_by_others) = {
        let guard = context.lock().expect("上下文锁不该中毒");
        (guard.owner, guard.policy.bindable_by_others)
    };
    if owner == principal.id {
        return BindDecision::Allow;
    }
    let owner_kind = registry.principal_kind(owner);
    match principal.kind {
        // 程序默认拒绝，除非任务策略显式允许用人的上下文。
        PrincipalKind::Program => {
            if policy.allow_human_context && owner_kind == PrincipalKind::Human {
                BindDecision::Allow
            } else {
                BindDecision::Deny(DenyReason::ProgramDefault)
            }
        }
        PrincipalKind::Ai | PrincipalKind::Human => {
            if owner_kind == PrincipalKind::Human {
                // 用人的上下文要审批。
                if policy.allow_human_context {
                    BindDecision::Allow
                } else {
                    BindDecision::NeedApproval(ApprovalKind::UseHumanContext)
                }
            } else if bindable_by_others {
                BindDecision::Allow
            } else {
                BindDecision::Deny(DenyReason::CrossPrincipal)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zl_net::cookie::Cookie;

    fn 主体(id: u32, kind: PrincipalKind, name: &str) -> Principal {
        Principal::new(PrincipalId(id), kind, name)
    }

    #[test]
    fn 创建销毁与墓碑() {
        let mut registry = NetworkContextRegistry::new();
        let human = 主体(1, PrincipalKind::Human, "人");
        let id = registry.create(&human, "默认", ContextPolicy::default()).expect("应当能创建");
        assert_eq!(id, NetworkContextId(1));
        assert!(registry.get(id).is_some());
        registry.destroy(id).expect("应当能销毁");
        assert!(registry.get(id).is_none(), "销毁后取不到");
        assert_eq!(registry.tombstones(), vec![id]);
        // 销毁过的 id 不会被重新分配。
        let second = registry.create(&human, "第二个", ContextPolicy::default()).expect("应当能创建");
        assert_eq!(second, NetworkContextId(2));
    }

    #[test]
    fn 同名不能重复() {
        let mut registry = NetworkContextRegistry::new();
        let human = 主体(1, PrincipalKind::Human, "人");
        registry.create(&human, "默认", ContextPolicy::default()).expect("应当能创建");
        let error = registry.create(&human, "默认", ContextPolicy::default()).unwrap_err();
        assert!(matches!(error, RegistryError::DuplicateName(_)), "实际是：{error}");
    }

    #[test]
    fn 克隆会复制_cookie_快照() {
        let mut registry = NetworkContextRegistry::new();
        let human = 主体(1, PrincipalKind::Human, "人");
        let id = registry.create(&human, "默认", ContextPolicy::default()).expect("应当能创建");
        {
            let context = registry.get(id).expect("应当能取到");
            let mut guard = context.lock().expect("锁不该中毒");
            guard.restore_cookie(test_cookie("a", "1"));
        }
        let cloned = registry.clone_context(id, "副本").expect("应当能克隆");
        let context = registry.get(cloned).expect("应当能取到");
        let guard = context.lock().expect("锁不该中毒");
        assert_eq!(guard.snapshot_cookies().len(), 1);
        assert_eq!(guard.snapshot_cookies()[0].name, "a");
    }

    #[test]
    fn 同主体允许绑定() {
        let mut registry = NetworkContextRegistry::new();
        let human = 主体(1, PrincipalKind::Human, "人");
        let id = registry.create(&human, "默认", ContextPolicy::default()).expect("应当能创建");
        assert!(check_bind(&registry, &human, id, &TaskPolicy::default()).is_ok());
    }

    #[test]
    fn ai_绑定人的上下文要审批() {
        let mut registry = NetworkContextRegistry::new();
        let human = 主体(1, PrincipalKind::Human, "人");
        let ai = 主体(2, PrincipalKind::Ai, "助手");
        registry.register_principal(&human);
        let id = registry.create(&human, "默认", ContextPolicy::default()).expect("应当能创建");
        let error = check_bind(&registry, &ai, id, &TaskPolicy::default()).unwrap_err();
        assert_eq!(error, BindError::NeedsApproval(ApprovalKind::UseHumanContext));
        // 用户批准过（策略允许）就放行。
        let policy = TaskPolicy { allow_human_context: true, ..TaskPolicy::default() };
        assert!(check_bind(&registry, &ai, id, &policy).is_ok());
    }

    #[test]
    fn 程序默认被拒绝() {
        let mut registry = NetworkContextRegistry::new();
        let human = 主体(1, PrincipalKind::Human, "人");
        let program = 主体(3, PrincipalKind::Program, "程序");
        registry.register_principal(&human);
        let id = registry.create(&human, "默认", ContextPolicy::default()).expect("应当能创建");
        let error = check_bind(&registry, &program, id, &TaskPolicy::default()).unwrap_err();
        assert_eq!(error, BindError::Deny(DenyReason::ProgramDefault));
    }

    #[test]
    fn 销毁后的上下文绑定失败() {
        let mut registry = NetworkContextRegistry::new();
        let human = 主体(1, PrincipalKind::Human, "人");
        let id = registry.create(&human, "默认", ContextPolicy::default()).expect("应当能创建");
        registry.destroy(id).expect("应当能销毁");
        let error = check_bind(&registry, &human, id, &TaskPolicy::default()).unwrap_err();
        assert_eq!(error, BindError::Gone(id), "销毁过的上下文要报「已销毁」");
        // 从没创建过的 id 报「不存在」，两种情况要能区分。
        let error = check_bind(&registry, &human, NetworkContextId(999), &TaskPolicy::default()).unwrap_err();
        assert_eq!(error, BindError::Deny(DenyReason::NotFound));
    }

    /// 造一个测试用的 Cookie。
    fn test_cookie(name: &str, value: &str) -> Cookie {
        Cookie {
            name: name.to_string(),
            value: value.to_string(),
            domain: "example.com".to_string(),
            path: "/".to_string(),
            expires_ms: None,
            max_age: None,
            secure: false,
            http_only: false,
            same_site: zl_net::cookie::SameSite::Lax,
            host_only: true,
        }
    }
}
