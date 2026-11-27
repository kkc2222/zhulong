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
//!
//! # 时钟只有一份
//!
//! [`Clock`] 定义在存储层（`zl-netctx`），内核层**原样转出**
//! （`zl_kernel::Clock` 就是它），**中间没有适配层**。
//! 内核与网络上下文用的是**同一个时钟对象**，所以注入一个假时钟，
//! 两边的时间一起被控制。

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use zl_netctx::context::{Clock, ContextPolicy, NetworkContext, NetworkContextId, SystemClock};
use zl_netctx::registry::{NetworkContextRegistry, RegistryError};
use zl_principal::{Principal, PrincipalId, PrincipalKind, PrincipalRegistry};

use crate::loader::{DocumentLoader, LoadError, LoadedDocument};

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
    ///
    /// **已经建好的上下文也跟着换**——它们和内核用的是同一个时钟对象，
    /// 所以换一处就处处生效。
    pub fn set_clock(&mut self, clock: Arc<dyn Clock>) {
        self.clock = Arc::clone(&clock);
        for id in self.registry.ids() {
            let Some(shared) = self.registry.get(id) else { continue };
            let mut guard = shared.lock().expect("上下文锁不该中毒");
            guard.set_clock(Arc::clone(&clock));
        }
    }

    /// 现在的时刻（epoch 毫秒）。
    pub fn now_ms(&self) -> u64 {
        self.clock.now_ms()
    }

    /// 从进程起点算起的单调纳秒数。
    pub fn monotonic_ns(&self) -> u64 {
        self.clock.monotonic_ns()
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
            guard.set_clock(clock);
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
    use crate::FixedClock;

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
    fn 内核与上下文用同一个时钟() {
        let mut kernel = Kernel::with_clock(Arc::new(FixedClock::new(1_000)));
        let human = kernel.human();
        let id = kernel.create_context(&human, "浏览").expect("应当能创建上下文");
        let shared = kernel.context(id).expect("应当能拿到上下文");
        {
            let guard = shared.lock().expect("锁不该中毒");
            assert_eq!(guard.now_ms(), 1_000, "上下文用的就是内核那个时钟");
        }
        // 换时钟之后，已经建好的上下文也跟着换。
        kernel.set_clock(Arc::new(FixedClock::new(9_000)));
        let shared = kernel.context(id).expect("应当能拿到上下文");
        let guard = shared.lock().expect("锁不该中毒");
        assert_eq!(guard.now_ms(), 9_000, "换时钟后上下文也应当跟着换");
    }

    #[test]
    fn 单调时钟只增不减() {
        let kernel = Kernel::new();
        let first = kernel.monotonic_ns();
        let second = kernel.monotonic_ns();
        assert!(second >= first, "单调时钟不能往回走：{first} → {second}");
    }

    #[test]
    fn zl_kernel_的_clock_路径可用() {
        // `zl_kernel::Clock` 仍然是原来的调用路径（内核层原样转出存储层的 trait）。
        // 公开路径本身由集成测试 `tests/clock_path.rs` 验证。
        fn takes_clock(_clock: &dyn crate::Clock) {}
        let clock = crate::SystemClock;
        takes_clock(&clock);
        assert!(clock.monotonic_ns() < u64::MAX);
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
