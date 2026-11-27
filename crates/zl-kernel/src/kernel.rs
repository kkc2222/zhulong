#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! 内核雏形：主体表、上下文表与可注入的时钟。
//!
//! # 这一层放什么
//!
//! - **主体表**（[`zl_principal::PrincipalRegistry`]）：谁在用这个内核。
//!   `0` 号固定是「人」，其余主体从 `1` 开始单调分配。
//! - **上下文表**（[`zl_netctx::registry::NetworkContextRegistry`]）：
//!   每个上下文归属一个主体，管创建 / 销毁 / 克隆与绑定策略。
//! - **时钟**（[`Clock`]）：内核里所有「现在」都从这里来。
//!
//! # 为什么时钟要能注入
//!
//! 直接写 `SystemTime::now()` 会让「过期」「保留期」「缓存新鲜度」
//! 这类逻辑**没法测**——测试只能等真实时间。因此内核一律通过
//! [`Clock`] 取时间，测试注入 [`FixedClock`]，需要时手动推进。
//! 这一层**不允许**出现任何平台分支（`cfg(target_os = …)`）：
//! 平台差异由 [`zl_platform`] 负责。

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use zl_netctx::context::{ContextPolicy, NetworkContext, NetworkContextId};
use zl_netctx::registry::{NetworkContextRegistry, RegistryError};
use zl_principal::{Principal, PrincipalId, PrincipalKind, PrincipalRegistry};

use crate::loader::{DocumentLoader, LoadError, LoadedDocument};

/// 时钟：内核里所有「现在」都从这里来。
///
/// 必须 `Send + Sync`：上下文会在多个任务之间共享，内核本身也可能被
/// 多个线程共用。
pub trait Clock: std::fmt::Debug + Send + Sync {
    /// 现在的时刻（epoch 毫秒）。
    fn now_ms(&self) -> u64;
}

/// 真实时钟。
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_ms(&self) -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|since| since.as_millis() as u64)
            .unwrap_or(0)
    }
}

/// 固定时钟：测试用，可以手动推进。
#[derive(Debug, Clone, Copy)]
pub struct FixedClock {
    /// 当前时刻（epoch 毫秒）。
    now_ms: u64,
}

impl FixedClock {
    /// 新建一个固定在 `now_ms` 的时钟。
    pub fn new(now_ms: u64) -> FixedClock {
        FixedClock { now_ms }
    }

    /// 推进 `millis` 毫秒。
    pub fn advance(&mut self, millis: u64) {
        self.now_ms = self.now_ms.saturating_add(millis);
    }

    /// 把时刻设成 `now_ms`。
    pub fn set(&mut self, now_ms: u64) {
        self.now_ms = now_ms;
    }
}

impl Clock for FixedClock {
    fn now_ms(&self) -> u64 {
        self.now_ms
    }
}

/// 把内核的时钟接到网络上下文上。
///
/// 网络上下文有自己的时钟 trait（`zl_netctx` 定义的同名 trait），
/// 这里用一层薄适配把内核的时钟送过去：两层各管各的，不合并类型。
#[derive(Debug)]
struct ContextClock(Arc<dyn Clock>);

impl zl_netctx::context::Clock for ContextClock {
    fn now_ms(&self) -> u64 {
        self.0.now_ms()
    }
}

/// 内核雏形。
///
/// 现在的职责很轻：把「谁」「哪个上下文」「怎么加载文档」三件事串起来，
/// 为 M3 之后的窗口层与任务层打底。
#[derive(Debug)]
pub struct Kernel {
    /// 主体表。
    principals: PrincipalRegistry,
    /// 上下文表（含绑定策略）。
    registry: NetworkContextRegistry,
    /// 文档加载器。
    loader: DocumentLoader,
    /// 时钟。
    clock: Arc<dyn Clock>,
    /// 主体种类速查：绑定策略要用。
    kinds: BTreeMap<PrincipalId, PrincipalKind>,
}

impl Default for Kernel {
    fn default() -> Kernel {
        Kernel::new()
    }
}

impl Kernel {
    /// 新建一个内核：主体表里先登记固定的「人」主体（0 号）。
    pub fn new() -> Kernel {
        let mut principals = PrincipalRegistry::new();
        let human = principals.register_human("用户");
        let mut kinds = BTreeMap::new();
        kinds.insert(human.id, human.kind);
        Kernel {
            principals,
            registry: NetworkContextRegistry::new(),
            loader: DocumentLoader::new(),
            clock: Arc::new(SystemClock),
            kinds,
        }
    }

    /// 新建一个内核并指定时钟（测试用）。
    pub fn with_clock(clock: Arc<dyn Clock>) -> Kernel {
        let mut kernel = Kernel::new();
        kernel.clock = clock;
        kernel
    }

    /// 换掉时钟。
    pub fn set_clock(&mut self, clock: Arc<dyn Clock>) {
        self.clock = clock;
    }

    /// 现在的时刻（epoch 毫秒）。
    pub fn now_ms(&self) -> u64 {
        self.clock.now_ms()
    }

    /// 登记一个主体。
    pub fn register_principal(&mut self, kind: PrincipalKind, name: impl Into<String>) -> Principal {
        let principal = self.principals.register(kind, name);
        self.kinds.insert(principal.id, principal.kind);
        self.registry.register_principal(&principal);
        principal
    }

    /// 固定的人主体（0 号）。
    pub fn human(&self) -> Principal {
        self.principals
            .get(PrincipalId::HUMAN)
            .cloned()
            .unwrap_or_else(|| Principal::new(PrincipalId::HUMAN, PrincipalKind::Human, "用户"))
    }

    /// 按 ID 查主体。
    pub fn principal(&self, id: PrincipalId) -> Option<&Principal> {
        self.principals.get(id)
    }

    /// 全部主体。
    pub fn principals(&self) -> Vec<&Principal> {
        self.principals.iter().collect()
    }

    /// 某个主体的种类；没登记过按「人」处理。
    pub fn principal_kind(&self, id: PrincipalId) -> PrincipalKind {
        self.kinds.get(&id).copied().unwrap_or(PrincipalKind::Human)
    }

    /// 创建一个网络上下文（默认策略）。
    pub fn create_context(
        &mut self,
        owner: &Principal,
        name: &str,
    ) -> Result<NetworkContextId, RegistryError> {
        self.create_context_with_policy(owner, name, ContextPolicy::default())
    }

    /// 创建一个网络上下文（指定策略）。
    ///
    /// 新建的上下文会接上内核的时钟，这样「过期」「保留期」这类判断
    /// 在测试里也能被控制。
    pub fn create_context_with_policy(
        &mut self,
        owner: &Principal,
        name: &str,
        policy: ContextPolicy,
    ) -> Result<NetworkContextId, RegistryError> {
        let id = self.registry.create(owner, name, policy)?;
        let clock = Arc::clone(&self.clock);
        if let Some(shared) = self.registry.get(id) {
            let mut guard = shared.lock().expect("上下文锁不该中毒");
            guard.set_clock(Box::new(ContextClock(clock)));
        }
        Ok(id)
    }

    /// 取一个上下文；销毁过的 id 返回 `None`。
    pub fn context(&self, id: NetworkContextId) -> Option<Arc<Mutex<NetworkContext>>> {
        self.registry.get(id)
    }

    /// 所有活着的上下文 id。
    pub fn context_ids(&self) -> Vec<NetworkContextId> {
        self.registry.ids()
    }

    /// 销毁一个上下文：清空存储、留墓碑、id 不重用。
    pub fn destroy_context(&mut self, id: NetworkContextId) -> Result<(), RegistryError> {
        self.registry.destroy(id)
    }

    /// 上下文注册表（绑定策略要用）。
    pub fn registry(&self) -> &NetworkContextRegistry {
        &self.registry
    }

    /// 文档加载器。
    pub fn loader(&self) -> &DocumentLoader {
        &self.loader
    }

    /// 用某个上下文加载一个 URL。
    pub fn load(
        &self,
        context: NetworkContextId,
        url: &str,
    ) -> Result<LoadedDocument, LoadError> {
        let Some(shared) = self.registry.get(context) else {
            return Err(LoadError::Network {
                url: url.to_string(),
                message: format!("网络上下文 {} 不存在或已经销毁", context.0),
            });
        };
        let mut guard = shared.lock().expect("上下文锁不该中毒");
        self.loader.load(&mut guard, url)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 时钟可以注入并推进() {
        let mut kernel = Kernel::with_clock(Arc::new(FixedClock::new(1_000)));
        assert_eq!(kernel.now_ms(), 1_000);
        let mut clock = FixedClock::new(5_000);
        clock.advance(500);
        kernel.set_clock(Arc::new(clock));
        assert_eq!(kernel.now_ms(), 5_500);
    }

    #[test]
    fn 主体表里有人_也能登记新的() {
        let mut kernel = Kernel::new();
        assert_eq!(kernel.human().id, PrincipalId::HUMAN);
        let ai = kernel.register_principal(PrincipalKind::Ai, "助手");
        assert!(ai.id != PrincipalId::HUMAN);
        assert_eq!(kernel.principal(ai.id).map(|p| p.name.as_str()), Some("助手"));
        assert_eq!(kernel.principal_kind(ai.id), PrincipalKind::Ai);
        assert_eq!(kernel.principals().len(), 2);
    }

    #[test]
    fn 上下文表能创建与销毁() {
        let mut kernel = Kernel::new();
        let human = kernel.human();
        let id = kernel.create_context(&human, "默认").expect("应当能创建");
        assert!(kernel.context(id).is_some());
        assert_eq!(kernel.context_ids(), vec![id]);
        kernel.destroy_context(id).expect("应当能销毁");
        assert!(kernel.context(id).is_none());
    }
}
