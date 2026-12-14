#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! 内核雏形 + M5 任务内核：主体表、上下文表、文档加载器与任务编排。
//!
//! M3 的既有方法（`new` / `with_clock` / `set_clock` / `register_principal` /
//! `create_context` / `load` …）签名与行为一字未改；M5 的 11 个方法以
//! **扩展同一个 `Kernel`** 的方式落地，内部状态收进私有的 [`KernelState`]。
//!
//! 时间只有一个入口：([`Clock::monotonic_ns`])。每次改任务状态前后都先
//! `task.set_clock_ns(...)`，因此冻结时钟下导出与时间线逐字节确定（D-06）。

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use zl_dom::{node_path, resolve_path, NodeId, PathStep};
use zl_engine::{Page, Viewport};
use zl_json::Value;
use zl_netctx::context::{Clock, ContextPolicy, NetworkContext, NetworkContextId, SystemClock};
use zl_netctx::registry::{NetworkContextRegistry, RegistryError};
use zl_principal::{
    decide as decide_permission, ActionRequest, ApprovalError, ApprovalId, ApprovalKind,
    ApprovalLog, ApprovalOutcome, ApprovalRequest, Capability, Decision, DenyReason, Grant,
    Principal, PrincipalId, PrincipalKind, PrincipalRegistry, Scope, TaskRef, TokenScopes,
    verify_approval,
};
use zl_sched::{execute_step, ReadyQueue, SchedError, StepContext, StepReport};
use zl_semantic::{locate, extract, ExtractOptions, ModelGate, SemanticSnapshot};
use zl_task::{
    export_task, Action, Artifact, DocId, Document, DocumentEntry, FailReason, Mode,
    NodeRef, Step, StepEvent, Task, TaskError, TaskExport, TaskId, TaskSpec, TaskState,
    TimelineKind, TimelinePolicy, Trigger, Usage,
};
use zl_text::{BitmapFont, TextEngine};

use crate::headless::{HeadlessRenderer, VisualRequest};
use crate::events::KernelEvent;
use crate::loader::{DocumentLoader, LoadError, LoadedDocument, resolve_url};
use crate::page_registry::{
    PageError, PageId, PageIdentity, PageRecord, PageRegistry, SharedPage, SharedPageExt,
};
use zl_platform::WindowKey;

/// 进程内的内核启动序号（C-08）：不落盘、不引入墙钟。
static NEXT_KERNEL_START: AtomicU64 = AtomicU64::new(1);

/// 内核配置（M5 子集）。
#[derive(Debug, Clone)]
pub struct KernelConfig {
    /// Semantic 模式的标称视口（N3）。
    pub nominal_viewport: Viewport,
    /// 并发任务上限。
    pub max_concurrent_tasks: usize,
    /// 时间线产物保留策略。
    pub timeline_policy: TimelinePolicy,
    /// 数据根覆盖；`None` 时由内核/CLI 经 `zl_platform::data_dir()` 解析（D-20）。
    pub data_root: Option<PathBuf>,
}

impl Default for KernelConfig {
    fn default() -> KernelConfig {
        KernelConfig {
            nominal_viewport: Viewport { width: 1280.0, height: 800.0 },
            max_concurrent_tasks: 4,
            timeline_policy: TimelinePolicy::default(),
            data_root: None,
        }
    }
}

/// 内核错误。所有面向人的文案都是简体中文，且带可定位信息。
#[derive(Debug, Clone, PartialEq)]
pub enum KernelError {
    /// 任务模型错误。
    Task(TaskError),
    /// 带任务标识的任务错误。
    TaskAt(TaskId, TaskError),
    /// 创建被拒：错误里带任务 ID，便于 `task show` 复查。
    TaskRejected {
        /// 被拒的任务。
        id: TaskId,
        /// 原因。
        reason: FailReason,
    },
    /// 找不到任务。
    NotFound(TaskId),
    /// 权限不足。
    Permission(String),
    /// 审批错误。
    Approval(ApprovalError),
    /// 调度错误。
    Sched(SchedError),
    /// 导出错误。
    Export(String),
    /// 网络错误。
    Net(String),
    /// 输入输出错误。
    Io(String),
    /// 知识库错误（D-36：`SchemaConflict` 由 dispatch 映射为 `E_CONFLICT`，
    /// 其余变体映射为 `E_KERNEL`；中文文案原样透传）。
    Kb(zl_kb::KbError),
}

impl fmt::Display for KernelError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            KernelError::Task(error) => write!(formatter, "{error}"),
            KernelError::TaskAt(id, error) => write!(formatter, "{id}：{error}"),
            KernelError::TaskRejected { id, reason } => {
                write!(formatter, "{id} 创建被拒：{}", reason.label())
            }
            KernelError::NotFound(id) => write!(formatter, "{id}：没有找到这个任务"),
            KernelError::Permission(reason) => formatter.write_str(reason),
            KernelError::Approval(error) => write!(formatter, "审批操作失败：{error}"),
            KernelError::Sched(error) => write!(formatter, "{error}"),
            KernelError::Export(reason) => write!(formatter, "任务导出失败：{reason}"),
            KernelError::Net(reason) => write!(formatter, "网络操作失败：{reason}"),
            KernelError::Io(reason) => write!(formatter, "读写失败：{reason}"),
            KernelError::Kb(error) => write!(formatter, "{error}"),
        }
    }
}

impl std::error::Error for KernelError {}

impl KernelError {
    /// D-36：错误若是 schema 版本冲突，返回（schema 名、库内版本、传入版本、差异摘要）。
    ///
    /// dispatch 据此映射 `E_CONFLICT` 并在 extra 里附差异摘要与迁移指引，
    /// 上层（zl-api）不必直接依赖 `zl-kb` 的错误类型。
    pub fn schema_conflict_parts(&self) -> Option<(String, u16, u16, String)> {
        match self {
            KernelError::Kb(zl_kb::KbError::SchemaConflict { schema, stored, incoming, diff }) => {
                Some((schema.clone(), *stored, *incoming, diff.clone()))
            }
            _ => None,
        }
    }
}

impl From<TaskError> for KernelError {
    fn from(error: TaskError) -> KernelError {
        KernelError::Task(error)
    }
}

impl From<SchedError> for KernelError {
    fn from(error: SchedError) -> KernelError {
        KernelError::Sched(error)
    }
}

/// 任务的只读视图（查询接口返回，不暴露内部可变引用）。
#[derive(Debug, Clone)]
pub struct TaskView<'a> {
    /// 任务标识。
    pub id: TaskId,
    /// 任务名。
    pub name: String,
    /// 归属主体。
    pub principal: PrincipalId,
    /// 运行模式。
    pub mode: Mode,
    /// 生命周期状态。
    pub state: TaskState,
    /// 优先级。
    pub priority: i32,
    /// 执行节点。
    pub node: NodeRef,
    /// 底层任务的只读引用（时间线、配额等高级查询用）。
    pub task: &'a Task,
}

/// 任务列表的一行摘要。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskSummary {
    /// 任务标识。
    pub id: TaskId,
    /// 任务名。
    pub name: String,
    /// 归属主体。
    pub principal: PrincipalId,
    /// 运行模式。
    pub mode: Mode,
    /// 生命周期状态。
    pub state: TaskState,
}

/// 任务列表过滤条件（全部字段都是「与」关系）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TaskFilter {
    /// 只看某个主体的任务。
    pub principal: Option<PrincipalId>,
    /// 只看某种模式的任务。
    pub mode: Option<Mode>,
    /// 只看某种状态的任务。
    pub state: Option<TaskState>,
    /// 名字包含这段文字（空串表示不过滤）。
    pub name: String,
}

/// 任务内核的全部可变状态。
///
/// 放在一个私有结构里有两个好处：M3 已有的字段不必改形状；步执行器借用
/// `tasks` 时仍可独立借用 `documents` 做无头布局。
#[derive(Debug)]
pub(crate) struct KernelState {
    /// 任务表（按 ID 排序，遍历顺序稳定）。
    pub(crate) tasks: BTreeMap<u64, Task>,
    /// 每个主体的任务 ID（按创建顺序）。
    tasks_by_principal: BTreeMap<u32, Vec<TaskId>>,
    /// 任务内的文档对象（键 = 任务 ID + 文档 ID）。
    pub(crate) documents: BTreeMap<(u64, u32), Document>,
    /// 任务入队的单调纳秒。
    queued_ns: BTreeMap<u64, u64>,
    /// 脚本目标预先登记的步骤。
    scripts: BTreeMap<u64, Vec<Step>>,
    /// 就绪队列。
    ready: ReadyQueue,
    /// 审批日志（公开签名一字未改）。
    approvals: ApprovalLog,
    /// 已登记的待裁决请求（审批日志本身不暴露 pending）。
    approval_requests: BTreeMap<u64, ApprovalRequest>,
    /// 每个任务关联的审批 ID。
    approvals_by_task: BTreeMap<u64, Vec<ApprovalId>>,
    /// 当前等待裁决的审批。
    pending_approval: BTreeMap<u64, ApprovalId>,
    /// 审批通过后要真正执行的步。
    pending_steps: BTreeMap<u64, Step>,
    /// 已执行过的动作摘要（批准只生效一次）。
    executed_actions: BTreeMap<u64, Vec<String>>,
    /// 已执行过导出的网络上下文 id（D-35：同一审批只导出一次；重复导出须重新申请）。
    executed_context_exports: BTreeSet<u64>,
    /// 每个主体被显式授予的能力。
    grants: BTreeMap<u32, Vec<Grant>>,
    /// 每个程序主体经令牌登记的作用域串（H02：dispatch 的作用域核对用）。
    scopes: BTreeMap<u32, Vec<String>>,
    /// 下一个任务 ID。
    next_task_id: u64,
    /// 下一个文档 ID（进程内单调，跨任务不复用）。
    next_doc_id: u32,
    /// 进程内内核启动序号。
    boot_seq: u64,
}

impl KernelState {
    /// 用配置构造空状态。
    fn new(cfg: &KernelConfig, boot_seq: u64) -> KernelState {
        KernelState {
            tasks: BTreeMap::new(),
            tasks_by_principal: BTreeMap::new(),
            documents: BTreeMap::new(),
            queued_ns: BTreeMap::new(),
            scripts: BTreeMap::new(),
            ready: ReadyQueue::new(cfg.max_concurrent_tasks),
            approvals: ApprovalLog::default(),
            approval_requests: BTreeMap::new(),
            approvals_by_task: BTreeMap::new(),
            pending_approval: BTreeMap::new(),
            pending_steps: BTreeMap::new(),
            executed_actions: BTreeMap::new(),
            executed_context_exports: BTreeSet::new(),
            grants: BTreeMap::new(),
            scopes: BTreeMap::new(),
            next_task_id: 1,
            next_doc_id: 1,
            boot_seq,
        }
    }
}

/// 内核雏形 + 任务内核。
///
/// M3 的公开方法全部保留；M5 的编排方法见 impl 块下半部分。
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
    /// M5 任务内核状态（M6 的脚本会话也放在这里，供 `script_host.rs` 访问）。
    pub(crate) state: KernelState,
    /// 内核配置。
    cfg: KernelConfig,
    /// 无头渲染器（持有与 GUI 侧同口径的文本引擎）。
    pub(crate) headless: HeadlessRenderer,
    /// 每个 Task 的脚本会话；M5 路径下恒为空（M6-11③）。
    pub(crate) script_sessions: BTreeMap<u64, crate::script_host::ScriptSession>,
    /// 布局依赖事件缓冲（按任务归属，D-28；StepEvent 三字段不变，D-18）。
    pub(crate) step_event_buffer: Vec<(TaskId, StepEvent)>,
    /// 最新语义快照：键为（任务号，文档号），供任务中心只读回看。
    pub(crate) semantic_snapshots: BTreeMap<(u64, u32), SemanticSnapshot>,
    /// 每份最新快照对应的可复现编号：键为（任务号，文档号），值为
    /// `snap-<任务号>-r<版本>-s<步号>`（§9.3）。编号与快照同步登记，知识库桥接
    /// 等消费者都能取到，不必由快照结构体承载额外字段（裁定 D-29）。
    ///
    /// 生命周期：随语义快照一起，在每步 `extract_and_store_with` 成功产出快照时
    /// 由 `record_semantic_snapshot` 原子登记；键为 `(任务号, 文档号)`，同一文档
    /// 的新一步直接覆盖旧值，因此多步执行时编号始终指向最新快照，不会串到上一步，
    /// 多任务交错也按 `(任务, 文档)` 精确定位、互不干扰。映射为内存态，M7 本地
    /// 节点够用；任务取消不清此映射（与 `semantic_snapshots` 同生命周期），
    /// 让已产出的知识库记录仍可回链。
    pub(crate) semantic_snapshot_ids: BTreeMap<(u64, u32), String>,
    /// 语言模型闸门：默认 `NoModel`、策略关闭，三个调用点零请求零时间线（D-24）。
    pub(crate) model_gate: ModelGate,
    /// 一期共享页面登记簿（D-199）：内核以 `&self` 方法访问，适配既有 `Arc<Kernel>`。
    page_registry: Mutex<PageRegistry>,
}

impl fmt::Debug for Kernel {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Kernel")
            .field("principals", &self.principals)
            .field("registry", &self.registry)
            .field("loader", &self.loader)
            .field("clock", &"<dyn Clock>")
            .field("kinds", &self.kinds)
            .field("state", &self.state)
            .field("cfg", &self.cfg)
            .finish_non_exhaustive()
    }
}

impl Default for Kernel {
    fn default() -> Kernel {
        Kernel::new()
    }
}

impl Kernel {
    /// 新建一个内核：主体表里先登记固定的「人」主体（0 号）。
    pub fn new() -> Kernel {
        Kernel::with_config(KernelConfig::default())
    }

    /// 按配置新建内核（M5 入口）。
    pub fn with_config(cfg: KernelConfig) -> Kernel {
        let boot_seq = NEXT_KERNEL_START.fetch_add(1, Ordering::Relaxed);
        let mut principals = PrincipalRegistry::new();
        let human = principals.register_human("用户");
        let mut kinds = BTreeMap::new();
        kinds.insert(human.id, human.kind);
        let text: Arc<dyn TextEngine> = Arc::new(BitmapFont);
        let headless = HeadlessRenderer::new(Arc::clone(&text));
        let mut state = KernelState::new(&cfg, boot_seq);
        // 人主体默认持有全部能力（全局作用域）；AI / 程序一律显式授予（fail-closed）。
        state.grants.insert(human.id.get(), vec![Grant { caps: all_capabilities(), scope: Scope::Global }]);
        Kernel {
            principals,
            registry: NetworkContextRegistry::new(),
            loader: DocumentLoader::new(),
            clock: Arc::new(SystemClock),
            kinds,
            state,
            cfg,
            headless,
            script_sessions: BTreeMap::new(),
            step_event_buffer: Vec::new(),
            semantic_snapshots: BTreeMap::new(),
            semantic_snapshot_ids: BTreeMap::new(),
            model_gate: ModelGate::new(None, false, 0),
            page_registry: Mutex::new(PageRegistry::new()),
        }
    }

    /// 新建一个内核并指定时钟（M3 既有签名不变）。
    pub fn with_clock(clock: Arc<dyn Clock>) -> Kernel {
        let mut kernel = Kernel::new();
        kernel.clock = clock;
        kernel
    }

    /// 按配置与时钟新建内核（测试用）。
    pub fn with_config_and_clock(cfg: KernelConfig, clock: Arc<dyn Clock>) -> Kernel {
        let mut kernel = Kernel::with_config(cfg);
        kernel.clock = clock;
        kernel
    }

    /// 换掉时钟。
    ///
    /// **已经建好的上下文也跟着换**——它们和内核用的是同一个时钟对象。
    pub fn set_clock(&mut self, clock: Arc<dyn Clock>) {
        self.clock = Arc::clone(&clock);
        for id in self.registry.ids() {
            let Some(shared) = self.registry.get(id) else { continue };
            let mut guard = shared.lock().expect("上下文锁不该中毒");
            guard.set_clock(Arc::clone(&clock));
        }
    }

    /// 替换无头渲染使用的文本引擎。夹具字体由此注入，两条路径共用同一个对象。
    pub fn set_text_engine(&mut self, text: Arc<dyn TextEngine>) {
        self.headless = HeadlessRenderer::new(text);
    }

    /// 取内核配置。
    pub fn config(&self) -> &KernelConfig {
        &self.cfg
    }

    /// 取无头渲染器。
    pub fn headless(&self) -> &HeadlessRenderer {
        &self.headless
    }

    /// 现在的时刻（epoch 毫秒）。
    pub fn now_ms(&self) -> u64 {
        self.clock.now_ms()
    }

    /// 从进程起点算起的单调纳秒数。
    pub fn monotonic_ns(&self) -> u64 {
        self.clock.monotonic_ns()
    }

    /// 内核内部的唯一取时点：时间线不记墙钟（M5 恒为 `None`）。
    fn stamp(&self) -> (u64, Option<u64>) {
        (self.clock.monotonic_ns(), None)
    }

    /// 登记一个主体（M3 既有签名不变）。
    pub fn register_principal(&mut self, kind: PrincipalKind, name: impl Into<String>) -> Principal {
        let principal = self.principals.register(kind, name);
        self.kinds.insert(principal.id, principal.kind);
        self.registry.register_principal(&principal);
        principal
    }

    /// 登记主体并只返回 ID（M5 的 11 方法之一）。
    pub fn create_principal(&mut self, kind: PrincipalKind, name: &str) -> PrincipalId {
        self.register_principal(kind, name).id
    }

    /// 给一个主体显式授予能力（AI / 程序默认无授权）。
    pub fn grant(&mut self, who: PrincipalId, grant: Grant) {
        self.state.grants.entry(who.get()).or_default().push(grant);
    }

    /// 注册一个程序主体并按令牌作用域授予能力（H01/H02 令牌接线）。
    ///
    /// 作用域 → 能力的翻译表在 `zl_principal::TokenScopes`（与 M5 矩阵同源），
    /// 翻译出的 `Grant` 一律全局作用域；作用域串同时记入内核，供
    /// `zl-api::dispatch` 做「令牌缺少作用域 → `E_NO_SCOPE`」的核对。
    /// 其余公开签名不动（C6）。
    pub fn register_program_with_grants(&mut self, name: &str, scopes: &[String]) -> Principal {
        let principal = self.register_principal(PrincipalKind::Program, name);
        for grant in TokenScopes::new(scopes).to_grants() {
            self.grant(principal.id, grant);
        }
        self.state.scopes.insert(principal.id.get(), scopes.to_vec());
        principal
    }

    /// 某主体经令牌登记的作用域串（未登记过返回空切片）。
    pub fn scopes_of(&self, who: PrincipalId) -> &[String] {
        self.state.scopes.get(&who.get()).map(Vec::as_slice).unwrap_or_default()
    }

    /// 取一个主体已有的授权（只读）。
    pub fn grants(&self, who: PrincipalId) -> &[Grant] {
        self.state.grants.get(&who.get()).map(Vec::as_slice).unwrap_or_default()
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

    /// 克隆一个网络上下文（H06-a）：Cookie 连同**分区键**一并复制。
    ///
    /// 新上下文与原上下文共享同一个时钟对象（与 [`Self::create_context_with_policy`]
    /// 同口径）；克隆出来的上下文有独立的存储实例，隔离不因克隆削弱（N-A4）。
    pub fn clone_context(
        &mut self,
        id: NetworkContextId,
        new_name: &str,
    ) -> Result<NetworkContextId, RegistryError> {
        let new_id = self.registry.clone_context(id, new_name)?;
        let clock = Arc::clone(&self.clock);
        if let Some(shared) = self.registry.get(new_id) {
            let mut guard = shared.lock().expect("上下文锁不该中毒");
            guard.set_clock(clock);
        }
        Ok(new_id)
    }

    /// 导出一个网络上下文的完整数据（H06-b / D-35）。
    ///
    /// 只出数据，落盘由调用方负责；导出动作本身由 dispatch 的审批流把关。
    pub fn export_context(&self, id: NetworkContextId) -> Result<zl_json::Value, RegistryError> {
        self.registry.export_context(id)
    }

    /// 从导出数据导入一个新网络上下文（H06-b）。
    pub fn import_context(
        &mut self,
        owner: &Principal,
        value: &zl_json::Value,
    ) -> Result<NetworkContextId, RegistryError> {
        let id = self.registry.import_context(owner, value)?;
        let clock = Arc::clone(&self.clock);
        if let Some(shared) = self.registry.get(id) {
            let mut guard = shared.lock().expect("上下文锁不该中毒");
            guard.set_clock(clock);
        }
        Ok(id)
    }

    /// 某上下文的事件日志，导出成 JSON Lines 文本（H06-c / N-A4）。
    pub fn context_event_lines(&self, id: NetworkContextId) -> Result<String, RegistryError> {
        let Some(shared) = self.registry.get(id) else {
            return Err(if self.registry.tombstones().contains(&id) {
                RegistryError::Gone(id)
            } else {
                RegistryError::NotFound(id)
            });
        };
        let guard = shared.lock().expect("上下文锁不该中毒");
        Ok(guard.event_lines())
    }

    /// 这个上下文是不是**人的**网络上下文（S-A6 / M9 I02 的可复用判定）。
    pub fn is_human_context(&self, id: NetworkContextId) -> bool {
        self.registry.is_human_context(id)
    }

    /// 登记「某上下文已经完成一次导出」（D-35 的一次性口径）。
    pub fn mark_context_export_done(&mut self, id: NetworkContextId) {
        self.state.executed_context_exports.insert(id.0);
    }

    /// 某上下文的导出是否已经执行过（D-35：执行过就要重新申请审批）。
    pub fn context_export_done(&self, id: NetworkContextId) -> bool {
        self.state.executed_context_exports.contains(&id.0)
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

    // ── M5 任务内核（11 个入口 + 少量必要的装配 API）────────────────────

    /// 计算一次权限判定（不修改状态）。
    fn permission(
        &self,
        who: PrincipalId,
        capability: Capability,
        task: Option<TaskId>,
        action: &str,
    ) -> Decision {
        let Some(principal) = self.principals.get(who) else {
            return Decision::Deny(DenyReason::NotFound);
        };
        let policy = task
            .and_then(|id| self.state.tasks.get(&id.0))
            .map(|item| item.policy)
            .unwrap_or_default();
        let request = ActionRequest {
            principal: who,
            capability,
            task: task.map(|id| id.as_ref()),
            action: Some(action.to_string()),
        };
        let grants = self.grants(who).to_vec();
        decide_permission(principal, &request, &grants, &policy)
    }

    /// 要求主体有某项能力，否则返回中文错误（不写任何状态）。
    fn authorize(
        &self,
        who: PrincipalId,
        capability: Capability,
        task: Option<TaskId>,
        action: &str,
    ) -> Result<(), KernelError> {
        let name = self.principals.get(who).map(|p| p.name.clone()).unwrap_or_else(|| who.to_string());
        let where_ = task.map(|id| format!("（{id}）")).unwrap_or_default();
        match self.permission(who, capability, task, action) {
            Decision::Allow => Ok(()),
            Decision::NeedApproval(_) => Err(KernelError::Permission(format!(
                "{name} 对「{action}」{where_}需要审批后才能执行"
            ))),
            Decision::Deny(reason) => Err(KernelError::Permission(format!(
                "{name} 无权执行「{action}」{where_}：{}",
                deny_reason_label(&reason)
            ))),
        }
    }

    /// 创建任务。创建前先判权限；校验失败时任务落 `Rejected` 终态并留时间线。
    pub fn create_task(&mut self, who: PrincipalId, mut spec: TaskSpec) -> Result<TaskId, KernelError> {
        let id = TaskId(self.state.next_task_id);
        self.state.next_task_id = self.state.next_task_id.saturating_add(1);
        let (monotonic, wall) = self.stamp();
        // 未绑定上下文时用创建者自己的上下文补齐，避免调用方手填哨兵值。
        if spec.network_context.0 == 0 {
            let Some(principal) = self.principals.get(who).cloned() else {
                return Err(KernelError::Permission(format!("主体 {who} 未登记，无法创建任务")));
            };
            let context = self
                .create_context(&principal, &format!("{}-上下文", spec.name))
                .map_err(|error| KernelError::Net(error.to_string()))?;
            spec.network_context = context;
        }
        let mut task = Task::from_spec(id, spec);
        task.set_clock_ns(monotonic);
        // 创建请求也要带上新任务引用：AI / 程序的 OwnTask 授权才匹配得上。
        let decision = self.permission(who, Capability::CreateTask, Some(id), "创建任务");
        let mut rejected = task.rejection_reason().cloned();
        if rejected.is_none() && !matches!(decision, Decision::Allow) {
            let reason = match decision {
                Decision::Deny(DenyReason::PolicyDenied(text)) => FailReason::StepFailed(text),
                Decision::Deny(_) => FailReason::PermissionDenied,
                Decision::NeedApproval(_) => FailReason::PermissionDenied,
                Decision::Allow => unreachable!("已在上面排除"),
            };
            let _ = task.apply(&Trigger::Reject(reason.clone()));
            // `Task::rejection_reason` 只记录构造期拒绝；运行期的权限拒绝在这里补齐。
            rejected = Some(reason);
        }
        self.state.tasks_by_principal.entry(who.get()).or_default().push(id);
        self.state.tasks.insert(id.0, task);
        if let Some(reason) = rejected {
            return Err(KernelError::TaskRejected { id, reason });
        }
        let _ = wall;
        Ok(id)
    }

    /// 提交任务（`Created → Queued`）并入就绪队列。
    pub fn submit_task(&mut self, who: PrincipalId, id: TaskId) -> Result<(), KernelError> {
        self.authorize(who, Capability::CreateTask, Some(id), "提交任务")?;
        let (monotonic, _) = self.stamp();
        let priority = {
            let task = self.state.tasks.get_mut(&id.0).ok_or(KernelError::NotFound(id))?;
            task.set_clock_ns(monotonic);
            task.apply(&Trigger::Submit).map_err(|error| KernelError::TaskAt(id, error))?;
            task.priority
        };
        self.state.queued_ns.insert(id.0, monotonic);
        self.state.ready.push(id, priority);
        Ok(())
    }

    /// 登记脚本目标的步骤；`pump` 会自动逐步执行。
    pub fn set_script(&mut self, who: PrincipalId, id: TaskId, steps: Vec<Step>) -> Result<(), KernelError> {
        self.authorize(who, Capability::CreateTask, Some(id), "登记脚本步骤")?;
        if !self.state.tasks.contains_key(&id.0) {
            return Err(KernelError::NotFound(id));
        }
        self.state.scripts.insert(id.0, steps);
        Ok(())
    }

    /// 给任务挂一个内存文档；返回文档 ID。
    ///
    /// 视口固定取内核配置的标称视口，保证 GUI / Headless 两条路径同一尺寸。
    pub fn attach_document(
        &mut self,
        who: PrincipalId,
        id: TaskId,
        url: &str,
        html: &[u8],
    ) -> Result<DocId, KernelError> {
        self.authorize(who, Capability::CreateTask, Some(id), "挂载文档")?;
        let doc_id = DocId(self.state.next_doc_id);
        self.state.next_doc_id = self.state.next_doc_id.saturating_add(1);
        let (semantic, viewport) = {
            let task = self.state.tasks.get(&id.0).ok_or(KernelError::NotFound(id))?;
            let semantic = task.mode == Mode::Semantic;
            // D-19：Semantic 优先取 TaskSpec.viewport（由 create_task 带入），
            // 只有没有任务规格的场景才回退内核配置的标称视口。
            let viewport = if semantic { task.viewport } else { self.cfg.nominal_viewport };
            (semantic, viewport)
        };
        let task = self.state.tasks.get_mut(&id.0).ok_or(KernelError::NotFound(id))?;
        task.attach_document(DocumentEntry { doc_id, url: url.to_string() })
            .map_err(|error| KernelError::TaskAt(id, error))?;
        let document = if semantic {
            Document::from_html_document(doc_id, url.to_string(), html, viewport)
        } else {
            Document::new(doc_id, url.to_string(), html, viewport)
        };
        self.state.documents.insert((id.0, doc_id.0), document);
        Ok(doc_id)
    }

    /// 只读查询任务内的文档。
    pub fn document(&self, id: TaskId, doc: DocId) -> Option<&Document> {
        self.state.documents.get(&(id.0, doc.0))
    }

    /// 按任务归属取出步内事件，其他任务的事件原样保留（D-28）。
    pub(crate) fn take_step_events(&mut self, id: TaskId) -> Vec<StepEvent> {
        let mut mine = Vec::new();
        let mut others = Vec::new();
        for (owner, event) in std::mem::take(&mut self.step_event_buffer) {
            if owner == id {
                mine.push(event);
            } else {
                others.push((owner, event));
            }
        }
        self.step_event_buffer = others;
        mine
    }

    /// 只读查询任务的最新语义快照。
    pub fn semantic_snapshot(&self, id: TaskId, doc: DocId) -> Option<&SemanticSnapshot> {
        self.semantic_snapshots.get(&(id.0, doc.0))
    }

    /// 全部最新语义快照（按任务号、文档号升序），供任务中心语义面板只读回看。
    pub fn semantic_snapshots(&self) -> Vec<(TaskId, DocId, &SemanticSnapshot)> {
        self.semantic_snapshots
            .iter()
            .map(|((task, doc), snapshot)| (TaskId(*task), DocId(*doc), snapshot))
            .collect()
    }

    /// 注入语言模型闸门；不调用时内核恒为 `NoModel`（D-24）。
    pub fn set_model_gate(&mut self, gate: ModelGate) {
        self.model_gate = gate;
    }

    /// 知识库能力判定：读对应 `KbRead`，写对应 `KbWrite`。
    pub fn kb_authorize(&self, who: PrincipalId, write: bool) -> Result<(), KernelError> {
        let capability = if write { Capability::KbWrite } else { Capability::KbRead };
        self.authorize(who, capability, None, if write { "写入知识库" } else { "读取知识库" })
    }

    /// 记录一次语义快照及其可复现编号；只保留最新一份。
    ///
    /// 登记时机：每步 `SemanticExecutor::extract_and_store_with` 成功产出快照后
    /// 立即调用，快照与编号在同一函数里成对写入（`insert` 覆盖同键旧值），
    /// 保证编号与快照永不错位。多步覆盖时永远是最新步的编号胜出。
    pub(crate) fn record_semantic_snapshot(
        &mut self,
        id: TaskId,
        doc: DocId,
        snapshot: SemanticSnapshot,
        snapshot_id: String,
    ) {
        self.semantic_snapshots.insert((id.0, doc.0), snapshot);
        self.semantic_snapshot_ids.insert((id.0, doc.0), snapshot_id);
    }

    /// 只读查询某任务某文档最新快照的编号（§9.3，`snap-<任务号>-r<版本>-s<步号>`）。
    ///
    /// 知识库桥接等消费者用它把每条记录的 `Source.snapshot_id` 填成真实编号（K-A2）。
    /// 严格按 `(任务, 文档)` 定位，多任务交错不串号。快照若脱离执行器直接构造
    /// （未经登记），返回 `None`；消费者据此保持编号为空，不伪造（D-29）。
    pub fn semantic_snapshot_id(&self, id: TaskId, doc: DocId) -> Option<&str> {
        self.semantic_snapshot_ids.get(&(id.0, doc.0)).map(String::as_str)
    }

    /// 登记一条审批请求（供任务中心与测试直接构造待审批任务）。
    pub fn request_approval(
        &mut self,
        who: PrincipalId,
        id: TaskId,
        kind: ApprovalKind,
        action: &str,
    ) -> Result<ApprovalId, KernelError> {
        let (monotonic, _) = self.stamp();
        let task = self.state.tasks.get_mut(&id.0).ok_or(KernelError::NotFound(id))?;
        task.set_clock_ns(monotonic);
        if task.state == TaskState::Created {
            task.apply(&Trigger::Submit).map_err(|error| KernelError::TaskAt(id, error))?;
        }
        if task.state == TaskState::Queued {
            task.apply(&Trigger::Schedule).map_err(|error| KernelError::TaskAt(id, error))?;
        }
        task.apply(&Trigger::NeedApproval).map_err(|error| KernelError::TaskAt(id, error))?;
        let mut request = ApprovalRequest {
            id: ApprovalId(0),
            task: id.as_ref(),
            kind,
            action: action.to_string(),
            requested_by: who,
        };
        let approval = self.state.approvals.request(request.clone());
        request.id = approval;
        let mut data = zl_json::Value::object();
        data.insert("approval_id", zl_json::Value::Int(approval.0 as i64));
        data.insert("reason", zl_json::Value::String(action.to_string()));
        task.timeline.push(TimelineKind::ApprovalRequested, data, monotonic, None);
        self.state.approval_requests.insert(approval.0, request);
        self.state.approvals_by_task.entry(id.0).or_default().push(approval);
        self.state.pending_approval.insert(id.0, approval);
        Ok(approval)
    }

    /// 当前等待裁决的审批 ID。
    pub fn pending_approval(&self, id: TaskId) -> Option<ApprovalId> {
        self.state.pending_approval.get(&id.0).copied()
    }

    /// 把一条步登记为「审批通过后待执行」（M8 E-A6：dispatch 的异步审批流用）。
    ///
    /// 前置：该任务已经 `request_approval`（处于 `WaitingApproval`）。
    /// 人批准后 [`Kernel::decide`] 会执行这条步；批准只生效一次
    /// （`verify_approval` 的 `AlreadyExecuted` 口径）。任务没有待裁决
    /// 审批时报 `NotFound`。
    pub fn hold_step_for_approval(&mut self, id: TaskId, step: Step) -> Result<(), KernelError> {
        if !self.state.pending_approval.contains_key(&id.0) {
            return Err(KernelError::NotFound(id));
        }
        self.state.pending_steps.insert(id.0, step);
        Ok(())
    }

    /// 某任务关联的审批 ID（按申请顺序）。
    pub fn approvals_of(&self, id: TaskId) -> Vec<ApprovalId> {
        self.state.approvals_by_task.get(&id.0).cloned().unwrap_or_default()
    }

    /// 审批日志（只读）。
    pub fn approval_log(&self) -> &ApprovalLog {
        &self.state.approvals
    }

    /// 审批裁决（E17 行内批准 / 拒绝走这里）。
    ///
    /// **D-11 / C-12**：先以 `zl_principal::decide()` 判审批人是否有 `SideEffect`
    /// 能力；无权时**不调用** `ApprovalLog::decide()`、不写记录、不执行动作、
    /// 任务状态不变。两个已验收的审批签名都不曾改动。
    pub fn decide(
        &mut self,
        who: PrincipalId,
        approval: ApprovalId,
        outcome: ApprovalOutcome,
    ) -> Result<(), KernelError> {
        let Some(request) = self.state.approval_requests.get(&approval.0).cloned() else {
            return Err(KernelError::Approval(ApprovalError::NotFoundOrDecided(approval)));
        };
        let task_id = parse_task_ref(&request.task).ok_or({
            KernelError::Approval(ApprovalError::NotFoundOrDecided(approval))
        })?;
        // 关键顺序：权限判定在写审批记录之前。
        self.authorize(who, Capability::SideEffect(request.kind), Some(task_id), "裁决审批")?;
        let (monotonic, _) = self.stamp();
        {
            let task = self.state.tasks.get_mut(&task_id.0).ok_or(KernelError::NotFound(task_id))?;
            task.set_clock_ns(monotonic);
            let mut data = zl_json::Value::object();
            data.insert("approval_id", zl_json::Value::Int(approval.0 as i64));
            data.insert("by", zl_json::Value::Int(i64::from(who.get())));
            data.insert(
                "outcome",
                zl_json::Value::String(match outcome {
                    ApprovalOutcome::Approved => "批准".to_string(),
                    ApprovalOutcome::Rejected => "拒绝".to_string(),
                }),
            );
            task.timeline.push(TimelineKind::ApprovalDecided, data, monotonic, None);
        }
        self.state
            .approvals
            .decide(approval, outcome, who, self.now_ms())
            .map_err(KernelError::Approval)?;
        let task_ref = task_id.as_ref();
        let executed = self.state.executed_actions.entry(task_id.0).or_default().clone();
        // 只在这里真正核验「已批准且未执行」，核验通过才允许动作发生。
        let verified = verify_approval(self.approval_log(), &task_ref, &request.action, &executed).is_ok();
        {
            let task = self.state.tasks.get_mut(&task_id.0).ok_or(KernelError::NotFound(task_id))?;
            match outcome {
                ApprovalOutcome::Approved => {
                    task.apply(&Trigger::ApprovalGranted).map_err(|error| KernelError::TaskAt(task_id, error))?;
                    if verified {
                        self.state
                            .executed_actions
                            .entry(task_id.0)
                            .or_default()
                            .push(request.action.clone());
                    }
                }
                ApprovalOutcome::Rejected => {
                    task.apply(&Trigger::ApprovalRejected).map_err(|error| KernelError::TaskAt(task_id, error))?;
                }
            }
        }
        self.state.approval_requests.remove(&approval.0);
        self.state.pending_approval.remove(&task_id.0);
        if outcome == ApprovalOutcome::Approved && verified {
            // 之前因审批而挂起的步在这里真正执行：审批通过 = 动作可执行。
            if let Some(step) = self.state.pending_steps.remove(&task_id.0) {
                let clock = Arc::clone(&self.clock);
                let _ = execute_step(self, task_id, step, &|| clock.monotonic_ns());
            }
        }
        Ok(())
    }

    /// 同步执行一步。入口置 `step_in_progress`，所有出口由 RAII 守卫复位。
    pub fn run_step(
        &mut self,
        who: PrincipalId,
        id: TaskId,
        step: Step,
    ) -> Result<StepReport, KernelError> {
        self.authorize(who, Capability::CreateTask, Some(id), "执行一步")?;
        let (monotonic, _) = self.stamp();
        {
            let task = self.state.tasks.get_mut(&id.0).ok_or(KernelError::NotFound(id))?;
            task.set_clock_ns(monotonic);
            if task.state == TaskState::Queued {
                task.apply(&Trigger::Schedule).map_err(|error| KernelError::TaskAt(id, error))?;
            }
        }
        let need_approval = step.actions.iter().any(is_side_effect) && who != PrincipalId::HUMAN;
        if need_approval && !self.state.pending_approval.contains_key(&id.0) {
            let approval = self.request_approval(who, id, ApprovalKind::Submit, "副作用动作")?;
            let _ = approval;
            self.state.pending_steps.insert(id.0, step.clone());
        }
        // Semantic：步前按需升级，做完语义提取后步末降级；不触发规则时完全不布局。
        let semantic = self
            .state
            .tasks
            .get(&id.0)
            .is_some_and(|task| task.mode == Mode::Semantic);
        if semantic {
            let mut executor = crate::semantic::SemanticExecutor::new(self, monotonic);
            return executor.run_step(id, step);
        }
        // Headless：始终布局，只有截图/视觉断言才画。
        let want_paint = step.actions.iter().any(|action| {
            matches!(action, Action::Screenshot | Action::Look)
        });
        let docs: Vec<DocId> = self
            .state
            .tasks
            .get(&id.0)
            .map(|task| task.documents.iter().map(|entry| entry.doc_id).collect())
            .unwrap_or_default();
        for doc_id in docs {
            let document = self
                .state
                .documents
                .get_mut(&(id.0, doc_id.0))
                .ok_or(KernelError::NotFound(id))?;
            let _ = self.headless.render(
                document,
                if want_paint { VisualRequest::Screenshot } else { VisualRequest::LayoutOnly },
            );
        }
        let clock = Arc::clone(&self.clock);
        execute_step(self, id, step, &|| clock.monotonic_ns()).map_err(KernelError::Sched)
    }

    /// 暂停任务（只有运行中的任务可暂停）。
    pub fn pause_task(&mut self, who: PrincipalId, id: TaskId) -> Result<(), KernelError> {
        self.authorize(who, Capability::PauseTask, Some(id), "暂停任务")?;
        let (monotonic, _) = self.stamp();
        let task = self.state.tasks.get_mut(&id.0).ok_or(KernelError::NotFound(id))?;
        task.set_clock_ns(monotonic);
        task.apply(&Trigger::Pause).map_err(|error| KernelError::TaskAt(id, error))?;
        Ok(())
    }

    /// 恢复任务（`Paused → Queued`）。
    pub fn resume_task(&mut self, who: PrincipalId, id: TaskId) -> Result<(), KernelError> {
        self.authorize(who, Capability::ResumeTask, Some(id), "恢复任务")?;
        let (monotonic, _) = self.stamp();
        let priority = {
            let task = self.state.tasks.get_mut(&id.0).ok_or(KernelError::NotFound(id))?;
            task.set_clock_ns(monotonic);
            task.apply(&Trigger::Resume).map_err(|error| KernelError::TaskAt(id, error))?;
            task.priority
        };
        self.state.queued_ns.insert(id.0, monotonic);
        self.state.ready.push(id, priority);
        Ok(())
    }

    /// 取消任务；对终态任务返回明确错误，绝不静默成功。
    pub fn cancel_task(&mut self, who: PrincipalId, id: TaskId) -> Result<(), KernelError> {
        self.authorize(who, Capability::CancelTask, Some(id), "取消任务")?;
        let (monotonic, _) = self.stamp();
        let task = self.state.tasks.get_mut(&id.0).ok_or(KernelError::NotFound(id))?;
        task.set_clock_ns(monotonic);
        task.apply(&Trigger::Cancel).map_err(|error| KernelError::TaskAt(id, error))?;
        Ok(())
    }

    /// 切换模式：不改状态、只在步边界、AI / 程序按策略判定。
    pub fn switch_mode(&mut self, who: PrincipalId, id: TaskId, to: Mode) -> Result<Mode, KernelError> {
        self.authorize(who, Capability::ElevateMode, Some(id), "切换运行模式")?;
        let (monotonic, _) = self.stamp();
        let task = self.state.tasks.get_mut(&id.0).ok_or(KernelError::NotFound(id))?;
        task.set_clock_ns(monotonic);
        task.switch_mode(to, who).map_err(|error| KernelError::TaskAt(id, error))
    }

    /// 高级用法：直接可变访问任务模型。
    ///
    /// 普通调用方应该用下面的命令式入口；这里只为需要构造极端状态
    /// （例如步中切换模式）的验收测试保留一个安全出口。
    pub fn task_mut(&mut self, id: TaskId) -> Option<&mut Task> {
        self.state.tasks.get_mut(&id.0)
    }

    /// 只读查询任务。
    pub fn task(&self, id: TaskId) -> Option<TaskView<'_>> {
        let task = self.state.tasks.get(&id.0)?;
        Some(TaskView {
            id: task.id,
            name: task.name.clone(),
            principal: task.principal,
            mode: task.mode,
            state: task.state,
            priority: task.priority,
            node: task.node,
            task,
        })
    }

    /// 按条件列任务（按 ID 升序，顺序稳定）。
    pub fn tasks(&self, filter: &TaskFilter) -> Vec<TaskSummary> {
        self.state
            .tasks
            .values()
            .filter(|task| filter.principal.is_none_or(|value| value == task.principal))
            .filter(|task| filter.mode.is_none_or(|value| value == task.mode))
            .filter(|task| filter.state.is_none_or(|value| value == task.state))
            .filter(|task| filter.name.is_empty() || task.name.contains(&filter.name))
            .map(|task| TaskSummary {
                id: task.id,
                name: task.name.clone(),
                principal: task.principal,
                mode: task.mode,
                state: task.state,
            })
            .collect()
    }

    /// 查询某主体创建的任务 ID（按创建顺序）。
    pub fn task_ids_of(&self, who: PrincipalId) -> Vec<TaskId> {
        self.state.tasks_by_principal.get(&who.get()).cloned().unwrap_or_default()
    }

    /// 导出任务（逐字节确定）。
    pub fn export_task(&self, id: TaskId) -> Result<TaskExport, KernelError> {
        let task = self.state.tasks.get(&id.0).ok_or(KernelError::NotFound(id))?;
        let mut artifacts = Vec::new();
        for entry in &task.documents {
            let Some(document) = self.state.documents.get(&(id.0, entry.doc_id.0)) else { continue };
            let styled = document.styled();
            artifacts.push(Artifact::Dom { doc: entry.doc_id, json: styled.dom().to_json() });
            artifacts.push(Artifact::Styles {
                doc: entry.doc_id,
                json: styled.styles().to_json(styled.dom()),
            });
            if let Some(layout) = document.layout() {
                artifacts.push(Artifact::Layout { doc: entry.doc_id, json: layout.to_json() });
            }
            if let Some(frame) = document.frame() {
                artifacts.push(Artifact::Frame { doc: entry.doc_id, png: Arc::new(frame.to_png()) });
            }
            if let Some(snapshot) = self.semantic_snapshots.get(&(id.0, entry.doc_id.0)) {
                artifacts.push(Artifact::Semantic { doc: entry.doc_id, json: snapshot.to_json() });
            }
        }
        let created_at = task
            .timeline
            .events()
            .first()
            .map(|event| event.t_mono_ns)
            .unwrap_or(task.clock_ns);
        Ok(export_task(task, self.state.boot_seq, created_at, &artifacts))
    }

    /// 事件循环转一圈：先泵脚本会话，再调度就绪任务，空闲时返回 `Idle`（不睡眠）。
    ///
    /// 没有脚本会话时 `pump_script_sessions` 立即返回 0，M5 行为逐字节不变（M6-11③）。
    pub fn pump(&mut self, timeout: Duration) -> KernelEvent {
        let _ = timeout;
        // 脚本侧同步请求在 pump 中即时回复，内核不阻塞等待脚本。
        let _script_events = self.pump_script_sessions(Duration::from_millis(1));
        let Some(entry) = self.state.ready.pop() else {
            return KernelEvent::Idle;
        };
        let id = entry.task;
        let (monotonic, _) = self.stamp();
        if let Some(task) = self.state.tasks.get_mut(&id.0) {
            task.set_clock_ns(monotonic);
            if task.state == TaskState::Queued {
                let _ = task.apply(&Trigger::Schedule);
            }
        }
        let who = self.state.tasks.get(&id.0).map(|task| task.principal).unwrap_or(PrincipalId::HUMAN);
        let steps = self.state.scripts.get(&id.0).cloned().unwrap_or_default();
        let mut executed = 0usize;
        let mut failed = None;
        for step in steps {
            match self.run_step(who, id, step) {
                Ok(_) => executed += 1,
                Err(error) => {
                    failed = Some(error.to_string());
                    break;
                }
            }
        }
        if let Some(task) = self.state.tasks.get_mut(&id.0) {
            task.set_clock_ns(monotonic);
            let trigger = match failed {
                Some(reason) => Trigger::Fail(FailReason::StepFailed(reason)),
                None => Trigger::Succeed,
            };
            let _ = task.apply(&trigger);
        }
        self.state.ready.finish();
        let state = self.state.tasks.get(&id.0).map(|task| task.state).unwrap_or(TaskState::Failed);
        KernelEvent::Task { id, state, steps: executed }
    }

    /// 就绪队列里等待的任务数（外壳显示进度用）。
    pub fn queued_count(&self) -> usize {
        self.state.ready.len()
    }
}

// ── 一期共享页面 API（D-199 ～ D-217）───────────────────────────────────

/// 已经加载并解析好、但尚未登记进注册表的页面。
///
/// `page.open` 先走 `prepare_page`，宿主开窗成功后才 `commit_page`；
/// 这样开窗失败不会留下「只有 API 能读到」的幽灵页（D-207）。
#[derive(Debug, Clone)]
pub struct PreparedPage {
    /// 页面身份（分配了但尚未登记）。
    pub identity: PageIdentity,
    /// 唯一页面句柄。
    pub page: SharedPage,
    /// 调用方请求的原始地址。
    pub requested_url: String,
    /// 跟随重定向后的落地地址。
    pub final_url: String,
    /// 页面标题。
    pub title: String,
    /// 解析时使用的视口。
    pub viewport: Viewport,
}

impl Kernel {
    /// 取共享页面登记簿的锁；中毒时恢复内部值继续，不 panic。
    fn page_registry_guard(&self) -> std::sync::MutexGuard<'_, PageRegistry> {
        self.page_registry.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// 登记 GUI 侧的网络上下文；没有它时页面加载与 `page.open` 回 `NoGui`。
    pub fn set_gui_context(&self, context: NetworkContextId) {
        self.page_registry_guard().set_gui_context(context);
    }

    /// 登记一份已加载的页面并置为当前活动页。
    pub fn register_page(
        &self,
        page: SharedPage,
        requested_url: String,
        final_url: String,
        title: String,
        window_id: WindowKey,
    ) -> PageRecord {
        let mut guard = self.page_registry_guard();
        let identity = guard.allocate();
        guard.register(identity, page, requested_url, final_url, title, window_id)
    }

    /// 同窗口导航/刷新：保留身份与窗口，换页面并把版本严格抬升（D-209）。
    pub fn replace_page(
        &self,
        page_id: PageId,
        page: SharedPage,
        final_url: String,
        title: String,
    ) -> Result<PageRecord, PageError> {
        let old = self.page_registry_guard().get(page_id)?;
        let old_revision = old.page.read(|current| current.dom().revision());
        let floor = old_revision.saturating_add(1);
        let mut guard = self.page_registry_guard();
        guard.replace_page(page_id, page, final_url, title, floor)
    }

    /// 触摸页面，使其成为缺省「当前页」（Q2）。
    pub fn touch_page(&self, page_id: PageId) {
        self.page_registry_guard().touch(page_id);
    }

    /// 同步外壳视口状态（滚动与缩放）到登记记录。
    pub fn set_page_view(&self, page_id: PageId, scroll: (f32, f32), zoom: f32) {
        self.page_registry_guard().set_view(page_id, scroll, zoom);
    }

    /// 关窗：标记记录关闭，不再对外枚举与读取。
    pub fn retire_page(&self, page_id: PageId) {
        self.page_registry_guard().retire(page_id);
    }

    /// 先取记录克隆、出锁后再锁页面；调用方不得反向持锁（§5.3）。
    fn page_record(&self, page_id: Option<PageId>) -> Result<PageRecord, PageError> {
        let guard = self.page_registry_guard();
        match page_id {
            Some(id) => guard.get(id),
            None => guard.current(),
        }
    }

    /// 页面版本号：与 `Dom::revision()` 同口径（§3.3）。
    fn page_revision(record: &PageRecord) -> u64 {
        record.page.read(|page| page.dom().revision())
    }

    /// `page.list` 的返回值：未关闭页面摘要，按页面号升序。
    pub fn page_list_json(&self) -> Result<Value, PageError> {
        let records = self.page_registry_guard().list();
        if records.is_empty() && self.page_registry_guard().gui_context().is_none() {
            return Err(PageError::NoGui("当前没有 GUI 页面宿主".to_string()));
        }
        let items: Vec<Value> = records
            .iter()
            .map(|record| {
                let mut item = Value::object();
                item.insert("page_id", Value::Int(record.identity.page_id.get() as i64));
                item.insert("url", Value::String(record.final_url.clone()));
                item.insert("title", Value::String(record.title.clone()));
                item.insert("revision", Value::Int(Self::page_revision(record) as i64));
                item.insert("doc_id", Value::Int(i64::from(record.identity.doc_id.0)));
                item.insert("window_id", Value::Int(record.window_id.0 as i64));
                item
            })
            .collect();
        Ok(Value::Array(items))
    }

    /// `page.current` 的返回值：缺省取活动页，显式取指定页面。
    pub fn page_current_json(&self, page_id: Option<PageId>) -> Result<Value, PageError> {
        let record = self.page_record(page_id)?;
        let mut out = Value::object();
        out.insert("page_id", Value::Int(record.identity.page_id.get() as i64));
        out.insert("url", Value::String(record.requested_url.clone()));
        out.insert("final_url", Value::String(record.final_url.clone()));
        out.insert("title", Value::String(record.title.clone()));
        out.insert("revision", Value::Int(Self::page_revision(&record) as i64));
        let viewport = record.page.read(|page| page.viewport());
        let mut view = Value::object();
        view.insert("width", Value::Int(viewport.width as i64));
        view.insert("height", Value::Int(viewport.height as i64));
        out.insert("viewport", view);
        out.insert(
            "scroll",
            Value::Array(vec![
                Value::Float(record.scroll.0 as f64),
                Value::Float(record.scroll.1 as f64),
            ]),
        );
        out.insert("zoom", Value::Float(record.zoom as f64));
        out.insert("has_active_window", Value::Bool(record.has_active_window));
        Ok(out)
    }

    /// 从共享页即时提取语义快照（D-214：不写内核快照表、不缓存）。
    fn snapshot_for(record: &PageRecord) -> Result<zl_semantic::SemanticSnapshot, PageError> {
        let url = zl_net::parse(&record.final_url)
            .map_err(|error| PageError::Internal(format!("页面地址无法解析：{error}")))?;
        Ok(record.page.read(|page| {
            extract(
                page.dom(),
                page.styles(),
                &url,
                record.identity.task_id,
                record.identity.doc_id,
                &ExtractOptions::default(),
            )
        }))
    }

    /// `page.snapshot` 的返回值：`SemanticSnapshot::to_json()` 原样（18 顶层键）。
    pub fn page_snapshot_json(
        &self,
        page_id: Option<PageId>,
        include_hidden: bool,
    ) -> Result<Value, PageError> {
        let record = self.page_record(page_id)?;
        // 一期默认口径已保留 visibility:hidden；显式要求时把 display:none 也计入正文。
        let mut options = ExtractOptions::default();
        if include_hidden {
            options.include_display_none = true;
            options.include_aria_hidden = true;
        }
        let url = zl_net::parse(&record.final_url)
            .map_err(|error| PageError::Internal(format!("页面地址无法解析：{error}")))?;
        let snapshot = record.page.read(|page| {
            extract(
                page.dom(),
                page.styles(),
                &url,
                record.identity.task_id,
                record.identity.doc_id,
                &options,
            )
        });
        Ok(snapshot.to_json())
    }

    /// `page.links` 的返回值：只过滤语义快照的 `links` 分组（D-215）。
    pub fn page_links_json(
        &self,
        page_id: Option<PageId>,
        same_origin_only: bool,
    ) -> Result<Value, PageError> {
        let record = self.page_record(page_id)?;
        let snapshot = Self::snapshot_for(&record)?;
        let mut items = Vec::new();
        for link in snapshot.links {
            if same_origin_only && !link.same_origin {
                continue;
            }
            let mut item = Value::object();
            item.insert("text", Value::String(link.text));
            item.insert("href", Value::String(link.href));
            item.insert("same_origin", Value::Bool(link.same_origin));
            item.insert(
                "rel",
                if link.rel.is_empty() { Value::Null } else { Value::String(link.rel) },
            );
            item.insert(
                "download",
                if link.download { Value::Bool(true) } else { Value::Null },
            );
            item.insert("node", link.node.to_json());
            items.push(item);
        }
        Ok(Value::Array(items))
    }

    /// 把 DOM 节点连同回链信息写成固定键序的对象。
    fn node_value(record: &PageRecord, node: NodeId, include_children: bool) -> Value {
        let locator = record.page.read(|page| {
            locate(page.dom(), record.identity.doc_id, node)
        });
        let mut out = Value::object();
        out.insert("node", locator.to_json());
        let revision = record.page.read(|page| page.dom().revision());
        out.insert("revision", Value::Int(revision as i64));
        let path = record.page.read(|page| node_path(page.dom(), node));
        out.insert(
            "path",
            Value::Array(
                path.iter()
                    .map(|step| {
                        let mut entry = Value::object();
                        entry.insert("tag", Value::String(step.tag.clone()));
                        entry.insert("index", Value::Int(i64::from(step.index)));
                        entry
                    })
                    .collect(),
            ),
        );
        let detail = record.page.read(|page| {
            let dom = page.dom();
            (
                dom.tag(node).map(str::to_string),
                dom.element(node)
                    .map(|element| {
                        let mut attrs = Value::object();
                        for (name, value) in &element.attrs {
                            attrs.insert(name.clone(), Value::String(value.clone()));
                        }
                        attrs
                    })
                    .unwrap_or_else(Value::object),
                dom.text(node).map(str::to_string).or_else(|| {
                    // 非文本节点：拼接直接子文本，让 AI 拿到可读内容。
                    let mut text = String::new();
                    for &child in dom.children(node) {
                        if let Some(piece) = dom.text(child) {
                            text.push_str(piece);
                        }
                    }
                    if text.is_empty() { None } else { Some(text) }
                }),
                dom.parent(node),
                if include_children {
                    dom.children(node)
                        .iter()
                        .map(|&child| (child, dom.tag(child).map(str::to_string), dom.text(child).map(str::to_string)))
                        .collect::<Vec<_>>()
                } else {
                    Vec::new()
                },
            )
        });
        out.insert("tag", detail.0.map_or(Value::Null, Value::String));
        out.insert("attrs", detail.1);
        out.insert("text", detail.2.map_or(Value::Null, Value::String));
        out.insert(
            "parent",
            detail.3.map_or(Value::Null, |parent| {
                let locator = record.page.read(|page| {
                    locate(page.dom(), record.identity.doc_id, parent)
                });
                locator.to_json()
            }),
        );
        let children: Vec<Value> = detail
            .4
            .into_iter()
            .map(|(child, tag, text)| {
                let mut entry = Value::object();
                let locator = record.page.read(|page| {
                    locate(page.dom(), record.identity.doc_id, child)
                });
                entry.insert("node", locator.to_json());
                entry.insert("tag", tag.map_or(Value::Null, Value::String));
                entry.insert("text", text.map_or(Value::Null, Value::String));
                entry
            })
            .collect();
        out.insert("children", Value::Array(children));
        out
    }

    /// `dom.node` 的返回值：按 `node_id` 或 `path` 恰好一种方式定位节点。
    pub fn dom_node_json(
        &self,
        page_id: Option<PageId>,
        node_id: Option<u32>,
        path: Option<Vec<PathStep>>,
        include_children: bool,
    ) -> Result<Value, PageError> {
        if node_id.is_some() == path.is_some() {
            return Err(PageError::InvalidParams(
                "node_id 与 path 必须恰好给一个".to_string(),
            ));
        }
        let record = self.page_record(page_id)?;
        let node = match node_id {
            Some(id) => NodeId(id),
            None => {
                let steps = path.unwrap_or_default();
                record
                    .page
                    .read(|page| resolve_path(page.dom(), &steps))
                    .ok_or_else(|| PageError::NotFound("路径没有命中任何节点".to_string()))?
            }
        };
        let exists = record.page.read(|page| node.index() < page.dom().len());
        if !exists {
            return Err(PageError::NotFound(format!("节点 {node:?} 不存在")));
        }
        Ok(Self::node_value(&record, node, include_children))
    }

    /// `dom.query` 的返回值：只做标签/id/class/文本过滤，不支持 CSS 选择器（D-216）。
    pub fn dom_query_json(
        &self,
        page_id: Option<PageId>,
        tag: Option<String>,
        id: Option<String>,
        class: Option<String>,
        text_contains: Option<String>,
        limit: u32,
    ) -> Result<Value, PageError> {
        if tag.is_none() && id.is_none() && class.is_none() && text_contains.is_none() {
            return Err(PageError::InvalidParams(
                "tag / id / class / text_contains 至少要给一个".to_string(),
            ));
        }
        if limit == 0 || limit > 2000 {
            return Err(PageError::InvalidParams("limit 需要在 1 到 2000 之间".to_string()));
        }
        let record = self.page_record(page_id)?;
        let matches = record.page.read(|page| {
            let dom = page.dom();
            let mut found = Vec::new();
            for node in dom.descendants(dom.document()) {
                if found.len() >= limit as usize {
                    break;
                }
                if let Some(expected) = tag.as_deref() {
                    if dom.tag(node) != Some(expected) {
                        continue;
                    }
                }
                if let Some(expected) = id.as_deref() {
                    if dom.id(node) != Some(expected) {
                        continue;
                    }
                }
                if let Some(expected) = class.as_deref() {
                    if !dom.has_class(node, expected) {
                        continue;
                    }
                }
                if let Some(needle) = text_contains.as_deref() {
                    let text = dom.text(node).unwrap_or_default();
                    if !text.contains(needle) {
                        continue;
                    }
                }
                found.push(node);
            }
            found
        });
        let items: Vec<Value> = matches
            .into_iter()
            .map(|node| {
                let mut out = Value::object();
                let locator = record.page.read(|page| {
                    locate(page.dom(), record.identity.doc_id, node)
                });
                out.insert("node", locator.to_json());
                let path = record.page.read(|page| node_path(page.dom(), node));
                out.insert(
                    "path",
                    Value::Array(
                        path.iter()
                            .map(|step| {
                                let mut entry = Value::object();
                                entry.insert("tag", Value::String(step.tag.clone()));
                                entry.insert("index", Value::Int(i64::from(step.index)));
                                entry
                            })
                            .collect(),
                    ),
                );
                let detail = record.page.read(|page| {
                    let dom = page.dom();
                    (
                        dom.tag(node).map(str::to_string),
                        dom.element(node)
                            .map(|element| {
                                let mut attrs = Value::object();
                                for (name, value) in &element.attrs {
                                    attrs.insert(name.clone(), Value::String(value.clone()));
                                }
                                attrs
                            })
                            .unwrap_or_else(Value::object),
                        dom.text(node).map(str::to_string).unwrap_or_default(),
                    )
                });
                out.insert("tag", detail.0.map_or(Value::Null, Value::String));
                out.insert("attrs", detail.1);
                out.insert("text", Value::String(detail.2));
                out
            })
            .collect();
        Ok(Value::Array(items))
    }

    /// 用 GUI 网络上下文加载并解析一份页面，但**不登记**（开窗失败不留幽灵页）。
    ///
    /// 复用 `Kernel::load` 的 3xx 跟随链；0 秒 meta 刷新与外链 CSS 走同一
    /// 口径的轻量实现，避免 MCP 侧另建数据源（Q1 / D-205）。
    pub fn prepare_page(
        &self,
        requested_url: &str,
        viewport: Viewport,
        text: &dyn TextEngine,
    ) -> Result<PreparedPage, PageError> {
        let context = self
            .page_registry_guard()
            .gui_context()
            .ok_or_else(|| PageError::NoGui("当前没有 GUI 网络上下文，无法打开页面".to_string()))?;
        let mut current = requested_url.to_string();
        let mut loaded = None;
        for hop in 0..=4usize {
            let document = self.load(context, &current).map_err(|error| {
                PageError::Internal(format!("无法加载 {current}：{error}"))
            })?;
            if let Some(next) = meta_refresh_target(&document.bytes, &document.final_url) {
                if hop < 4 && next != current {
                    current = next;
                    continue;
                }
            }
            loaded = Some(document);
            break;
        }
        let document = loaded.ok_or_else(|| {
            PageError::Internal("页面加载超过了 0 秒刷新次数上限".to_string())
        })?;
        let base = document.final_url.clone();
        let resolve = |href: &str| -> Option<String> {
            let href = href.trim();
            if href.is_empty() || href.starts_with("data:") || href.starts_with("javascript:") {
                return None;
            }
            let absolute = if href.to_ascii_lowercase().starts_with("http") {
                href.to_string()
            } else {
                resolve_url(&base, href)?
            };
            self.load(context, &absolute).ok().map(|css| {
                String::from_utf8_lossy(&css.bytes).into_owned()
            })
        };
        let page = Page::load_with_css(&document.bytes, viewport, text, &resolve);
        let title = page.title().unwrap_or_default();
        let identity = self.page_registry_guard().allocate();
        let shared = <SharedPage as SharedPageExt>::new(page);
        shared.write(|prepared| prepared.dom_mut().advance_revision_to(1));
        Ok(PreparedPage {
            identity,
            page: shared,
            requested_url: requested_url.to_string(),
            final_url: document.final_url,
            title,
            viewport,
        })
    }

    /// 宿主开窗成功后才登记页面并置活动；失败时调用方直接丢弃 `PreparedPage`。
    pub fn commit_page(&self, prepared: PreparedPage, window_id: WindowKey) -> Result<PageRecord, PageError> {
        let mut guard = self.page_registry_guard();
        Ok(guard.register(
            prepared.identity,
            prepared.page,
            prepared.requested_url,
            prepared.final_url,
            prepared.title,
            window_id,
        ))
    }
}

/// 轻量 0 秒 meta 刷新探测：只认标准写法的 `http-equiv="refresh"`。
///
/// 这里不引入新的 html 依赖；探测失败时按普通页面处理，不打断加载。
fn meta_refresh_target(bytes: &[u8], base: &str) -> Option<String> {
    let text = String::from_utf8_lossy(bytes);
    let lowered = text.to_ascii_lowercase();
    let pos = lowered.find("http-equiv")?;
    let tail = &lowered[pos..];
    if !tail.starts_with("http-equiv") || !tail[..tail.len().min(80)].contains("refresh") {
        return None;
    }
    let content_pos = tail.find("content")?;
    let content = &tail[content_pos..];
    let url_pos = content.find("url=")?;
    let mut value = &content[url_pos + 4..];
    if value.starts_with('\'') || value.starts_with('"') {
        let quote = value.as_bytes()[0] as char;
        value = &value[1..];
        let end = value.find(quote).unwrap_or(value.len());
        value = &value[..end];
    } else {
        let end = value.find(|c: char| c.is_whitespace() || c == ';').unwrap_or(value.len());
        value = &value[..end];
    }
    if value.is_empty() {
        return None;
    }
    resolve_url(base, value)
}

// ── StepContext：L4 通过 trait 借用 L5，依赖方向不反转（D-14）─────────────

impl StepContext for Kernel {
    fn task(&self, id: TaskId) -> Option<&Task> {
        self.state.tasks.get(&id.0)
    }

    fn task_mut(&mut self, id: TaskId) -> Option<&mut Task> {
        self.state.tasks.get_mut(&id.0)
    }

    fn update_usage(&mut self, id: TaskId, usage: Usage) -> Result<(), SchedError> {
        let task = self.task_mut(id).ok_or(SchedError::TaskNotFound(id))?;
        task.usage = usage;
        Ok(())
    }

    fn queued_ns(&self, id: TaskId) -> Option<u64> {
        self.state.queued_ns.get(&id.0).copied()
    }

    fn needs_approval(&self, id: TaskId, _action: &Action) -> bool {
        self.state.pending_approval.contains_key(&id.0)
    }

    fn approval_id(&self, id: TaskId) -> ApprovalId {
        self.state.pending_approval.get(&id.0).copied().unwrap_or(ApprovalId(0))
    }

    fn with_task<R>(&mut self, id: TaskId, work: impl FnOnce(&mut Task) -> R) -> Option<R> {
        let task = self.state.tasks.get_mut(&id.0)?;
        let mut guard = task.begin_step();
        Some(work(guard.task()))
    }
}

/// 人主体默认持有的全部能力（AI / 程序必须逐项显式授予）。
fn all_capabilities() -> Vec<Capability> {
    let mut caps = vec![
        Capability::CreateTask,
        Capability::CancelTask,
        Capability::PauseTask,
        Capability::ResumeTask,
        Capability::ReadSnapshot,
        Capability::ReadTimeline,
        Capability::ReadVisual,
        Capability::UseHumanContext,
        Capability::CreateContext,
        Capability::DestroyContext,
        Capability::ChangeBudget,
        Capability::ElevateMode,
        Capability::Look,
        Capability::TakeOver,
        Capability::KbRead,
        Capability::KbWrite,
        // M8 D-40：步执行能力进入人主体的默认清单（任务中心裁决要用）。
        Capability::StepTask,
    ];
    caps.extend([
        ApprovalKind::Submit,
        ApprovalKind::Purchase,
        ApprovalKind::Send,
        ApprovalKind::Delete,
        ApprovalKind::Navigate,
        ApprovalKind::UseHumanContext,
        // M8 D-35：导出网络上下文的新审批种类，人主体（任务中心）可裁决。
        ApprovalKind::ExportNetworkContext,
    ]
    .into_iter()
    .map(Capability::SideEffect));
    caps
}

/// 把拒绝理由转成中文文案（裸枚举名不出现在用户可见输出里）。
fn deny_reason_label(reason: &DenyReason) -> String {
    match reason {
        DenyReason::ProgramDefault => "程序默认没有这项能力".to_string(),
        DenyReason::CrossPrincipal => "跨主体访问被禁止".to_string(),
        DenyReason::NotGranted => "没有拿到对应授权".to_string(),
        DenyReason::PolicyDenied(text) => text.clone(),
        DenyReason::NotFound => "主体或目标不存在".to_string(),
    }
}

/// 从 `TaskRef`（形如 `T-7`）取回任务 ID。
fn parse_task_ref(reference: &TaskRef) -> Option<TaskId> {
    reference.0.strip_prefix("T-")?.parse::<u64>().ok().map(TaskId)
}

/// 这些动作被视为副作用，需要审批（非人主体执行时）。
fn is_side_effect(action: &Action) -> bool {
    matches!(action, Action::CallApi { .. } | Action::Type { .. } | Action::Click { .. })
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

    #[test]
    fn 创建主体与任务后能查询() {
        let mut kernel = Kernel::new();
        let who = kernel.create_principal(PrincipalKind::Ai, "甲");
        assert!(who.get() > 0);
        kernel.grant(who, Grant { caps: vec![Capability::CreateTask], scope: Scope::OwnTask });
        let id = kernel.create_task(who, TaskSpec { name: "示例".to_string(), ..TaskSpec::default() }).expect("已授权应当能创建");
        assert_eq!(kernel.task(id).map(|view| view.name.clone()), Some("示例".to_string()));
        assert_eq!(kernel.tasks(&TaskFilter::default()).len(), 1);
    }
}
