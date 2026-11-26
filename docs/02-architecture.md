# Zhulong（烛龙）系统架构设计与任务分解

| 项目 | 内容 |
| --- | --- |
| 文档版本 | v1.2（2026-11-26）。v1.0 只做设计；v1.1 按 M1 已落地的代码回写 §3.1、§4、§7.1、§7.2、§9.6、§9.9、§10、§11（裁定记录见 §7.1 末尾）；v1.2 按 M2 已落地的代码回写 §2.8、§3.1、§4、§5.5、§7.2、§7.10、§9.9、§10、§11（裁定记录见 §7.2 末尾），并同步 `00-overview.md`，不改任何 `.rs` |
| 上游输入 | `docs/01-prd.md`（PRD v1.0） |
| 代码基线 | M0「行走骨架」+ M1「文本」+ M2「布局」：10 个 crate，`Cargo.lock` 无第三方包，**339 个测试 / 0 失败 / 1 忽略**（工程师交付 `979b0e7` → QA 复核发现 10 条源码缺陷 → 工程师修复于 `5f55ebf` → QA 再攻出 2 条 → 修复于 `449602c` → QA 用例入库 `89d67f0`；QA 独立测试 107 例全绿）；rustc 1.100.0 / edition 2021；git 基线 `89d67f0`（M2 收尾） |
| 阅读对象 | 用户（拍板）、后续里程碑的工程师（开工） |
| 本轮范围 | 只改 `docs/`。不写代码，不改 `docs/` 以外的文件 |

---

## 0. 文档说明与工作假设

### 0.1 本文怎么用

- §0.2 列出了本文对 PRD §11 十三个待确认问题的**工作假设**。正文里凡依赖这些假设的地方都用「依赖 Q-x」标出，用户改主意时可以按标记定位影响面。
- §2 逐一回答九个设计难点；§7 的任务列表细到文件级，工程师拿到即可开工。
- 所有引用的现有类型与函数名都与源码核对过：`zl_engine::Page`（`crates/zl-engine/src/lib.rs`）、`zl_layout::{layout, layout_viewport}`（`layout` 为 M1 兼容入口，视口高默认 600；`layout_viewport` 为 M2 新增，见 §5.5）、`zl_css::compute_styles(dom, author, viewport_w, viewport_h)`、`zl_text::TextEngine`、`zl_paint::{Canvas, paint_tree, crc32, adler32}`、`zl_platform::{Window, Event, Key}`、`zhulong::{load_file, run_window, BrowserShell, shell_canvas, default_home, TOOLBAR_HEIGHT}`（后四项 M2 新增，见 §5.5）。

### 0.2 对 PRD §11 的工作假设

| 问题 | 本文采用的工作假设 | 影响的章节 / 任务 |
| --- | --- | --- |
| Q1 JS 引擎 | 集成而非自研；定义 `JsEngine` trait；首选 Boa（纯 Rust），QuickJS/V8 留作独立进程备选 | §2.4、§2.9、§5.3、F05–F08、§8 |
| Q2 扩展兼容 | 不做 WebExtensions 兼容（P2） | 不在任务列表中 |
| Q3 模型来源 | 不内置模型；`LanguageModel` trait 注入，v1 只接 OpenAI 兼容远端接口 | §2.6、G10–G11 |
| Q4 云端范围 | P1 只做「手动注册远端节点 + 整任务迁移」 | §2.4、I01–I05 |
| Q5 知识库范围 | v1 只存任务知识，不替代 localStorage/IndexedDB | §2.5、G12–G14 |
| Q6 里程碑顺序 | 接受：M5 任务内核先于脚本，M7 语义在脚本之后 | §7 全部 |
| Q7 零依赖执行 | 逐项批准的白名单；优先纯 Rust、无原生代码 | §8 |
| Q8 unsafe 边界 | `forbid(unsafe_code)` 只约束自家 crate；第三方内部不受限 | §9.6 |
| Q9 MCP 实现 | 自研 JSON-RPC 2.0 + stdio（协议面小，且 `zl-json` 已有） | H04 |
| Q10 网络上下文默认策略 | AI 默认拿到全新上下文；用人的上下文必须审批 | §2.7、E08、C09 |
| Q11 Semantic 默认适用对象 | AI/程序默认 Semantic，人默认 GUI | E14 |
| Q12 任务中心实现 | 用内核自己的 HTML/CSS 引擎渲染本地页面，不引入 GUI 框架 | §2.8、E17 |
| Q13 名称 | 「Zhulong / 烛龙」为工作名 | 命名沿用 |

---

## 1. 总体方案

**一段话**：Zhulong 的架构思想是「**纯函数流水线 + 不可变快照 + 一个单线程的任务内核**」。解析、样式、布局、光栅化四个阶段保持现状——每个阶段是输入的纯函数，产物是不可变快照。在此之上新建一个**任务内核**（`zl-kernel`）：它在**一个线程**上持有全部可变状态（Task、文档、网络上下文、时间线），所有外部输入（窗口事件、脚本进程的 IPC 消息、本地 API、定时器）都汇聚到这个线程的事件循环里；重活（布局、光栅化）作为纯函数交给阶段线程池执行，内核线程等待结果。Task 是资源与产物的拥有者：它持有 0..n 个 `Document`（= `StyledDocument` + 可选的布局树 + 可选的帧），恰好绑定一个 `NetworkContext`，并拥有一条 `Timeline`。渲染级别由纯函数 `render_need` 决定，Semantic 模式默认停在样式之后，需要时「升级—执行—导出—降级」。脚本在独立进程里运行，通过自研的 `zl-ipc` 与内核对话；绑定层的元数据表是「需要布局」判定的唯一来源。JS 引擎、Wasm 运行时、TLS 通过 trait 或平台抽象注入，是仅有的几处第三方依赖候选。

### 1.1 总览图

图例：虚线框 = M0 已存在；粗边框 = 集成，需用户批准；其余实线框 = 自研（新增）。

```mermaid
flowchart TB
    subgraph ext[外部接入]
        HUMAN[人 · 窗口 / 任务中心]
        AICLIENT[AI 客户端 · MCP]
        PROGRAM[自动化程序 · 本地 API / CLI]
    end

    subgraph kernel[内核进程]
        API[zl-api 本地 API  M8]
        K[zl-kernel 任务内核  M5<br/>Task 注册表 · 事件循环 · 脚本宿主 · 语义执行器]
        SCHED[zl-sched 调度与配额  M5]
        TC[zl-taskcenter 任务中心页面  M5]
        SEM[zl-semantic 语义引擎  M7]
        KB[(zl-kb 知识库  M7)]
        MODEL[LanguageModel trait<br/>远端模型  M7]
    end

    subgraph model[任务模型]
        TASK[zl-task  M5<br/>Task · 状态机 · 步 · 时间线 · render_need]
        PRIN[zl-principal  M3/M5<br/>主体 · 权限矩阵 · 审批]
        NETCTX[(zl-netctx 网络上下文  M3<br/>Cookie · 缓存 · 策略 · 日志)]
        NET[zl-net  M3<br/>URL · MIME · HTTP/1.1 · Cookie 解析]
    end

    subgraph pipe[渲染流水线 · 纯函数]
        HTML[zl-html 解析] --> DOM[(zl-dom)] --> CSS[zl-css 样式] --> LAYOUT[zl-layout 布局] --> PAINT[zl-paint 光栅化]
        TEXT[zl-text 文本引擎  M1 TrueType]
    end

    subgraph proc[独立进程]
        SCRIPT[zhulong-script  M6<br/>zl-js + zl-webapi 绑定层]
        NODE[zhulong-node 远端节点  M9]
        MCP[zhulong-mcp  M8]
    end

    subgraph io[平台层]
        PLAT[zl-platform<br/>窗口 · 配额计量 · 唯一 unsafe 所在]
    end

    subgraph third[第三方 · 每项需批准]
        BOA[boa_engine]
        WASM[wasmi]
        TLS[rustls 或 SChannel]
    end

    HUMAN --> TC
    AICLIENT --> MCP
    PROGRAM --> API
    MCP --> API
    API --> K
    TC --> K
    K --> SCHED
    K --> TASK
    K --> PRIN
    K --> SEM
    SEM --> KB
    SEM --> MODEL
    K --> NETCTX
    NETCTX --> NET
    K --> DOM
    SEM --> CSS
    K --> LAYOUT
    K --> PAINT
    K <-. zl-ipc 管道 .-> SCRIPT
    K <-. zl-ipc TCP .-> NODE
    SCRIPT --> BOA
    K --> WASM
    NET --> TLS
    PAINT --> PLAT
    LAYOUT --> TEXT
    PAINT --> TEXT

    classDef existing stroke-dasharray: 5 5
    classDef third stroke-width:3px
    class HTML,DOM,CSS,LAYOUT,PAINT existing
    class BOA,WASM,TLS,MODEL third
```

### 1.2 分层与依赖方向

```
zhulong（CLI/GUI 外壳）  zhulong-mcp  zhulong-script（脚本进程）  zhulong-node（远端节点）
        │                   │                │                        │
        └──────────┬────────┴──────┐         │                        │
               zl-api           zl-kernel ◄── zl-node（注册/迁移）     │
                  │                │  ▲                              │
                  │      ┌─────────┼──┴──────────┐                   │
                  │   zl-sched  zl-semantic  zl-kb  zl-taskcenter   │
                  │      │           │          │                    │
                  │   zl-task ─── zl-principal ─── zl-netctx         │
                  │      │                                   │       │
                  │      └────────── zl-engine（StyledDocument / Page）
                  │                      │                        │
                  │     zl-html · zl-dom · zl-css · zl-layout · zl-paint · zl-text · zl-geom
                  │                                  │
                  └────────── zl-json · zl-ipc · zl-net · zl-inflate · zl-platform
```

规则：**上层依赖下层，下层对上层一无所知**（沿用 README）。`zl-kernel` 是唯一同时认识「任务模型」「渲染流水线」「进程通信」三者的 crate；它不含纯算法，只做编排。

---

## 2. 关键设计决策（九个难点）

### 2.1 难点 1：布局变成可跳过的，`Page` 怎么改

**现状**：`Page { dom, stylesheets, viewport, styles, layout }`，`Page::load` → `from_dom` → `relayout(text)` 一条路走到底：`compute_styles` 之后立刻 `layout`。L0 需要停在 `compute_styles` 之后。

**方案：把 `Page` 拆成两层，`Page` 的公开接口一个都不变。**

```rust
// crates/zl-engine/src/styled.rs —— 新增，L0 对象
pub struct StyledDocument {
    dom: Dom,
    stylesheets: Vec<Stylesheet>,
    viewport: Viewport,
    styles: StyleTree,
}
impl StyledDocument {
    pub fn load(html: &[u8], viewport: Viewport) -> StyledDocument;        // 注意：不需要 TextEngine
    pub fn from_dom(dom: Dom, viewport: Viewport) -> StyledDocument;
    pub fn restyle(&mut self);                                              // = 现在的 compute_styles 调用
    pub fn set_viewport(&mut self, viewport: Viewport);
    pub fn dom(&self) -> &Dom;  pub fn dom_mut(&mut self) -> &mut Dom;
    pub fn reload_stylesheets(&mut self);
    pub fn styles(&self) -> &StyleTree;  pub fn viewport(&self) -> Viewport;
    pub fn title(&self) -> Option<String>;
}

// crates/zl-engine/src/lib.rs —— Page 改为「已布局的样式化文档」
pub struct Page {
    styled: StyledDocument,     // 原 dom / stylesheets / viewport / styles 四个字段搬到这里
    layout: LayoutTree,         // 保持非 Option
}
impl Page {
    pub fn load(html, viewport, text) -> Page;              // = StyledDocument::load + layout
    pub fn from_styled(styled: StyledDocument, text: &dyn TextEngine) -> Page;
    pub fn into_styled(self) -> StyledDocument;
    pub fn styled(&self) -> &StyledDocument;
    // dom / dom_mut / styles / viewport / title / layout / paint / snapshot / hit_test / link_at /
    // content_size / clamp_scroll / set_viewport / relayout / reload_stylesheets：签名与行为全部不变，内部转发
}
```

- `Page::relayout(text)` 变为 `self.styled.restyle(); self.layout = layout(...)`，对外行为不变。
- `zhulong::load_file`、`run_window`、`render`、`layout` 命令**一行不改**（M1 已经给 `load_file`、`run_window` 加了 `text: &dyn TextEngine` 参数，见 §7.1 裁定 4，以那个签名为基线）。`dom` 命令改用 `StyledDocument::load`（省掉一次布局），输出是 `{:?}` 的 `Dom`，布局不触碰 DOM，所以字节一致——用测试锁住（E16）。
- `compute_styles` 仍接收 `viewport_w/h`（`vw/vh` 需要）。Semantic 模式下传入的是 **Task 的标称视口** `TaskSpec.viewport`（依赖 N3，建议默认 1280×800），`innerWidth/innerHeight` 也取它。

**Task 侧的文档对象**（`zl-task`，M5）：

```rust
pub struct Document {
    pub id: DocId,
    pub url: String,
    pub revision: u32,                           // 每批 DOM 修改 +1，供语义快照定位
    styled: StyledDocument,
    layout: Option<Arc<LayoutTree>>,            // L1 产物，Semantic 默认 None
    frame: Option<Arc<Canvas>>,                 // L2 产物
    scroll: (f32, f32),
}
impl Document {
    pub fn elevate(&mut self, to: RenderLevel, text: &dyn TextEngine) -> LevelChange; // 只升不降；返回是否新做了布局/绘制
    pub fn ensure_layout(&mut self, text: &dyn TextEngine) -> Arc<LayoutTree>;         // 没有就现做（R-L1-a 同步布局）
    pub fn demote(&mut self, to: RenderLevel) -> Vec<Artifact>;                       // 先把布局/帧包成产物返回（写时间线），再丢弃
    pub fn geometry(&self) -> GeometryView<'_>;                                        // 命中测试、矩形查询，要求已有布局
}
```

`zl-engine` 另增三个自由函数，供不需要 `Page` 的调用方复用现有逻辑（`Page` 的方法也改为调用它们）：`paint_styled(&StyledDocument, &LayoutTree, canvas, scroll, text, background)`、`hit_test(&LayoutTree, x, y, scroll) -> Option<Hit>`、`content_size(&StyledDocument, &LayoutTree) -> (f32, f32)`。

**G1「不倒退」的保障**：GUI 与 Headless 的文档始终 `ensure_layout` 后再 `paint`，走的代码与 M0 完全相同；现有 109 个测试不动；新增 `zhulong/tests/cli_compat.rs` 比较四条命令的输出基线。

### 2.2 难点 2：「需要布局」的标注落在哪，如何防止漏标

**原则**：绑定层的元数据表是**唯一注册点**——实现一个绑定 = 在表里加一行；不在表里的函数无法被页面调用；表由宏生成，缺任何一个字段**编译不过**。

```rust
// crates/zl-webapi/src/meta.rs
pub enum Needs { None, Layout }                         // 没有默认值
pub enum Effect { Read, WriteDom, SideEffect(ApprovalKind) }
pub enum ApprovalKind { Submit, Purchase, Send, Delete, Navigate, UseHumanContext }
pub struct BindingSpec {
    pub name: &'static str,        // "Element.getBoundingClientRect"
    pub needs: Needs,
    pub effect: Effect,
    pub caps: &'static [Capability],   // 读取哪些能力：Dom、Network、Storage、Clipboard…
    pub handler: HostFn,                // 实现函数，与元数据在同一行
}

// crates/zl-webapi/src/registry.rs —— 唯一注册点
bindings! {
    Element.getBoundingClientRect   needs: Layout, effect: Read,                  caps: [Dom],      handler: geometry::bounding_client_rect,
    Element.setAttribute           needs: None,   effect: WriteDom,               caps: [Dom],      handler: dom::set_attribute,
    HTMLFormElement.requestSubmit  needs: Layout, effect: SideEffect(Submit),     caps: [Dom],      handler: forms::request_submit,
    window.fetch                   needs: None,   effect: Read,                  caps: [Network],  handler: fetch::fetch,
    // …
}
// 宏展开生成：fn bindings() -> &'static [BindingSpec]、fn lookup(&str) -> Option<&BindingSpec>、fn dispatch(ctx, name, this, args)
```

**三道防线**：

| 防线 | 机制 | 拦住什么 |
| --- | --- | --- |
| 编译期 | `bindings!` 宏的模式要求每个字段都出现；`Needs`/`Effect` 无 `Default`；`dispatch` 由宏生成，没有表外入口 | 漏写 `needs` / `effect` / `caps` |
| 测试期（完整性） | `tests/registry.rs::every_binding_is_annotated`：遍历 `bindings()`，断言 `SideEffect` 的 `ApprovalKind` 非空、`caps` 非空；另有一份 **PRD R-L1-a 名单**（`getBoundingClientRect`、`getClientRects`、`offsetWidth/Height/Top/Left`、`scrollWidth/Height`、`scrollTop/Left`、`scrollX/Y`、`elementFromPoint`、`scrollIntoView`、`IntersectionObserver`、`ResizeObserver`、`checkVisibility`、`Range` 几何方法）与表中 `needs == Layout` 的集合做**双向**比对：名单里的必须 `Layout`，标了 `Layout` 的必须在名单里（或列入显式豁免表并写理由） | 新增绑定时「忘了标 Layout」或「乱标」 |
| 运行期 | `dispatch` 在调用 `handler` 之前先检查 `spec.needs`：`Layout` 则先向内核发 `Host.LayoutQuery`（含升级），成功才执行；`SideEffect` 则先经内核审批（§6.2） | 脚本进程内任何绕过 |

**`render_need` 如何消费**：绑定层在调用时向内核发 `Host.LayoutQuery{doc, node, query}`，内核的脚本宿主收到后把它转成 `StepEvent::LayoutDependency { api: spec.name, doc, node }` 记入当前步，并调用 `render_need(task, step, events)` 得到 `(L1, R-L1-a{api})`，执行 `Document::elevate` 后回答几何。所以 `render_need` 不直接读元数据表——它在**步前**读动作/模板，在**步中**读事件；事件里的 API 名来自表。表本身还会被 `zhulong webapi --list` 导出成文档（E-A4 的绑定版）。

### 2.3 难点 3：配额计量必然涉及系统调用，`unsafe` 放哪，给调度器什么接口

**结论：仍集中在 `crates/zl-platform/src/win32.rs`，不新增含 `unsafe` 的文件；安全接口放在 `zl-platform/src/quota.rs`。** `win32.rs` 现为 514 行，预计增加约 200 行（Job Object、`GetThreadTimes`、`GetProcessMemoryInfo`、`MsgWaitForMultipleObjectsEx`、进程熵）。若将来超过 1000 行，再向用户提议拆成 `win32/` 目录（列为 N1）。

**计量的层次与能保证什么**（诚实版）：

| 资源 | M5 怎么计量 | 能否硬终止 | 说明 |
| --- | --- | --- | --- |
| 墙钟时间 | `Clock` 在 Running 状态累计 | ✅ 阶段边界 | 一个阶段（如整页布局）内部不可中断 |
| CPU 时间 | 每个阶段前后读 `GetThreadTimes`（阶段线程），差值记入 Task | ✅ 阶段边界 | 纯函数阶段天然可包裹 |
| 并发文档数 | `Task::attach_document` 检查 | ✅ 立即 | |
| 网络流量 | `NetworkContext` 按请求计字节，由加载器归到 Task | ✅ 请求/分块边界 | 响应体分块读取时检查 |
| 内存（Task） | 估算：`Dom::len()`×节点大小 + 片段数 + 画布像素；另用 Job Object 给**内核进程自身**设总上限，超限时整体快速失败而不是拖垮机器 | ⚠️ 仅估算 + 全局硬顶 | 线程无法被安全杀死，`Arc` 无法被外部回收 |
| 内存/CPU（脚本进程） | M6 起每个 Task 的脚本进程放进独立 Job Object：`JOB_OBJECT_LIMIT_JOB_MEMORY` + `JOB_TIME`，`KILL_ON_JOB_CLOSE` | ✅ `TerminateJobObject`，1 秒内 | 这才是「失控任务」最常见的地方 |
| 内存/CPU（Task 整体硬顶） | M9：Task 迁到独立工作进程（与远端节点同机制）后可获得 | ✅ | 列为 N2 |

**安全接口**（调度器只认 trait，不认 Win32）：

```rust
// crates/zl-platform/src/quota.rs —— 无 unsafe
pub fn thread_cpu_time() -> Option<Duration>;                        // GetThreadTimes(GetCurrentThread)
pub struct ProcessMemory { pub working_set: u64, pub private_bytes: u64 }
pub fn process_memory() -> Option<ProcessMemory>;                    // GetProcessMemoryInfo
pub struct JobLimits { pub max_memory_bytes: Option<u64>, pub max_cpu_time: Option<Duration>, pub kill_on_job_close: bool }
pub struct JobObject { /* 句柄；Drop 时 CloseHandle；kill_on_job_close 保证内核崩溃时子进程随之退出 */ }
impl JobObject {
    pub fn create(limits: JobLimits) -> Result<JobObject, PlatformError>;
    pub fn spawn(&self, command: Command) -> Result<Child, PlatformError>;   // CREATE_SUSPENDED → AssignProcessToJobObject → ResumeThread
    pub fn terminate(&self) -> Result<(), PlatformError>;
    pub fn peak_memory(&self) -> Option<u64>;                                // QueryInformationJobObject
}
pub fn entropy(bytes: &mut [u8]) -> Result<(), PlatformError>;       // 进程熵（令牌用，见 N5）

// crates/zl-sched/src/quota.rs —— 调度器侧
pub trait ResourceMeter: Send {
    fn cpu_time(&self) -> Duration;        // 当前阶段线程累计
    fn memory_bytes(&self) -> u64;         // 估算值
}
pub struct QuotaGuard { budget: Budget, usage: Usage }
impl QuotaGuard { pub fn checkpoint(&mut self, meter: &dyn ResourceMeter, stage: Stage) -> Result<(), QuotaExceeded>; }
```

非 Windows：`stub.rs` 提供同名占位（`thread_cpu_time` 返回 `None`，`JobObject::create` 返回 `Err`），调度器退化为只检查墙钟与文档数。

### 2.4 难点 4：自研进程通信

**服务对象**：本机脚本进程（M6）、本机 MCP/API 进程（M8）、远端节点（M9）。一套协议，三种距离。

**帧结构**（小端，固定 12 字节头）：

```
 0  4   u32  payload_len     负载长度，不含头；上限 MAX_PAYLOAD = 64 MiB（防 OOM）
 4  5   u8   proto_major     协议主版本，当前 1；不一致直接断开
 5  6   u8   proto_minor     次版本；取两端较小值
 6  8   u16  kind            消息类型编号，显式赋值，只增不复用（删除的编号标「保留」）
 8  9   u8   flags           bit0：负载是二进制（1）还是 UTF-8 JSON 文本（0）；其余保留
 9 12   u32  req_id          请求/响应关联 id；通知为 0
```

**负载**：控制消息用 JSON 文本（`zl-json`），可读、可 `zhulong ipc --trace` 打印、对新增字段天然兼容；大块数据（帧位图 `bgra8`、PNG）用二进制负载。没有 CRC：管道与 TCP 自带完整性；帧头里有版本字节，错位时首个 `proto_major != 1` 即可检出并断开。

**版本兼容**：主版本不同 → 拒绝；次版本 → 双方在握手 `Hello{proto_major, proto_minor, kernel_version, features:[..]}` / `HelloAck{...}` 中取交集。规则：**新增消息类型、新增可选字段 = 次版本；改语义、删字段、改字段类型 = 主版本**。读端忽略未知键。可选能力用 `features` 字符串声明（`"script"`、`"remote-node"`、`"wasm"`）。

**传输层抽象**：

```rust
pub trait Transport: Send {                                    // 阻塞式；每条连接一个读线程
    fn send(&mut self, frame: &Frame) -> Result<(), IpcError>;
    fn recv(&mut self) -> Result<Frame, IpcError>;
    fn shutdown(&mut self);
}
pub struct PipeTransport { stdin: ChildStdin, stdout: ChildStdout }   // 本机脚本进程：子进程继承的标准句柄（std 提供，无需 unsafe）
pub struct TcpTransport { stream: TcpStream, peer: String }           // 远端节点 / 本机 API：std::net
```

本机不用命名管道（`CreateNamedPipe` 需要 `unsafe` 且 std 不暴露）；子进程 stdio 是匿名管道，够用。

**事件循环放哪**：`zl-ipc::Endpoint`——每条连接一个 `std::thread` 读线程，把 `Frame` 送进 `mpsc` 通道；`Endpoint::pump(handler, timeout)` 在**调用方线程**上非阻塞地取出并分发给 `Handler`。它自己不拥有循环；内核线程的 `Kernel::pump` 才是循环（合并窗口事件、IPC、定时器、就绪任务）。没有异步运行时；超时用 `mpsc::Receiver::recv_timeout`。请求/响应关联：`Endpoint::request(conn, kind, params, timeout)` 发出后把回复槽放进 `Pending<req_id>`，响应到达时唤醒。脚本进程发来的同步请求由内核线程在 `pump` 里直接处理并回复（布局是微秒到毫秒级），内核线程**不会**阻塞等待脚本进程；需要脚本结果的地方（如 `click` 触发监听器）由该 Task 的会话线程等待。

**JS 引擎若是 C/C++（QuickJS/V8）**：FFI 的 `unsafe` 只能在平台层——新建 `zl-platform/src/quickjs_ffi.rs` 是第二个含 `unsafe` 的文件，违反现有约定，**列为需用户确认项**；因此依赖 Q1 推荐 Boa（我们这边零 `unsafe`）。若选 QuickJS，建议把 FFI 集中在一个文件里由用户单独批准，并把引擎放进脚本进程以限制影响面。

### 2.5 难点 5：零依赖下哪些自研、哪些申请

| 能力 | 判断 | 理由 | 替代（需批准） |
| --- | --- | --- | --- |
| JSON 编解码 | **自研** `zl-json`（M5） | RFC 8259 子集约 600 行；需要确定性输出（键序 = 插入序、整数/浮点分开、深度上限 128）用于快照逐字节对比 | `serde` + `serde_json`（依赖树大） |
| 时间线日志 | **自研** `zl-task::timeline` | 内存 `Vec` + JSON Lines 导出 | — |
| 定时/事件循环 | **自研** | `std::thread` + `mpsc::recv_timeout`；窗口等待需 `MsgWaitForMultipleObjectsEx`（加到 `win32.rs`） | `tokio`（与零依赖、单线程内核模型冲突） |
| 知识库追加文件 + 索引 | **自研** `zl-kb`（M7） | JSONL 追加 + 启动重建内存索引（`BTreeMap`），损坏行跳过；v1 数据量小 | `redb`/`fjall`（纯 Rust）；阈值：记录 > 100 万或文件 > 200 MB 时重评 |
| inflate（gzip/deflate 解码） | **自研** `zl-inflate`（M3） | HTTP `Content-Encoding: gzip` 与 PNG 解码都需要；仅解码约 500 行，有测试向量 | `miniz_oxide`（纯 Rust） |
| TrueType/OpenType | **自研**（README 路线，M1） | 用户已划定 | `ttf-parser` + `rustybuzz` |
| TLS | **必须集成**（需批准，M3 末） | 手写不现实 | A）`rustls` + `ring`（含 C/汇编，成熟）；B）Windows SChannel 经 `win32.rs`（零依赖但约 400 行 `unsafe`，仅 Windows）。见 N4 |
| JS 引擎 | **集成**（需批准，M6） | 见 §2.9 | Boa / QuickJS / V8 |
| Wasm 运行时 | **集成**（需批准，M8） | 自研解释器约 5k 行，不值 | `wasmi`（纯 Rust 解释执行）；`wasmtime`（含 JIT） |
| HTTP/1.1、URL、MIME | **自研**（README 路线） | `std::net::TcpStream` 足够；DNS 走 `ToSocketAddrs` | — |
| MCP | **自研** JSON-RPC 2.0（依赖 Q9） | 协议面小，`zl-json` 已有 | 官方 Rust SDK |
| 随机数（令牌） | 平台熵 `zl_platform::entropy`（`win32.rs`，M8） | 不引入 crate | `getrandom` |
| 图片解码 | PNG **自研**（有 inflate 后约 300 行）；JPEG/GIF/WebP **集成**（需批准，P2 未排期） | `<img>` 影响 R-L2-b，但不在 M1–M9 明确交付里 | `image` + 纯 Rust 解码器 |

### 2.6 难点 6：AI 语义引擎首版（不接大模型）

**模型通过 trait 注入**（同 `TextEngine` 的做法），首版默认 `NoModel`，模型只在三个环节被调用。不调模型时，`extract` 是纯函数：

```rust
pub fn extract(dom: &Dom, styles: &StyleTree, base_url: &Url, opts: &ExtractOptions) -> SemanticSnapshot;
```

**规则提取产出**（`SemanticSnapshot` v1）：

| 分组 | 来源规则 | 定位 |
| --- | --- | --- |
| `title` | `<title>` 非空 → 第一个 `h1` → 第一个 ≥ 20 字的文本块 | `NodeLocator` |
| `landmarks` | `<header>/<main>/<nav>/<aside>/<footer>/<search>` + `role=` 属性；`aria-label`/`aria-labelledby` 作标签 | 节点 |
| `headings` | `h1..h6` 组成的大纲树（层级按序号栈计算） | 节点 |
| `blocks` | 正文块：剔除 `nav/aside/footer/script/style/noscript`、`display:none`、`visibility:hidden`（需补该属性，B02）、`aria-hidden=true`；候选 = `p/li/blockquote/pre/td/dd/dt/figcaption` + 直接含文本的 `div/section/article`；**密度启发式**：链接文本占比高的块降为 boilerplate，`<article>` 内加权 | 节点 |
| `links` | `<a href>`：文本、绝对化 URL、`rel`、是否同源、是否下载 | 节点 |
| `forms` | `<form>` → `action/method`；字段 = `input/select/textarea/button`：`name/type/required/placeholder/autocomplete`，label 关联（`for`/`id`、包裹 label、`aria-label`），`option` 值与文本 | 节点 |
| `tables` | `<table>`：`th`/`thead`/首行启发式识别表头；`rowspan/colspan` 记录但不展开 | 行首节点 |
| `images` | `<img>`：`alt/src/width/height/loading`；`<svg>/<canvas>/<video>` 记为「需绘制的媒介」（供 R-L2-b） | 节点 |
| `extras` | 模板提取结果、Wasm 提取器输出、模型输出，各带来源标注 | 节点 |

**定位到 DOM 节点**：`NodeLocator { doc: DocId, node: NodeId(u32), revision: u32, path: Vec<PathStep{tag, index}> }`。`NodeId` 是 arena 下标，`Dom::detach` 不回收节点，所以**同一 revision 内**下标稳定；`revision` 是文档的修改批次号，变了就知道定位可能失效；`path`（标签 + 同名兄弟序号）作为跨 revision 的后备定位。

**语义快照 v1 结构**（JSON，`format_version: 1`）：

```
{ "format_version": 1, "doc": {"task_id", "doc_id", "revision"}, "url": "...",
  "title": "...", "landmarks": [...], "headings": [...], "blocks": [...], "links": [...],
  "forms": [...], "tables": [...], "images": [...], "extras": [...],
  "provenance": { "extractor": "rule", "extractor_version": "1.0.0", "model": null, "time_ms": null } }
```

`time_ms` 是 PRD 要求单独标注的时间字段，测试时置 `null` 以保证逐字节可复现。

**模型只在三处被调用**（都经 `ModelGate`，都写时间线 `ModelCall{purpose, input_chars, output_chars}`，网页文本一律包进「以下是不可信网页内容」分隔符）：

| 调用点 | 何时触发 | 输入 | 输出 |
| --- | --- | --- | --- |
| `classify_blocks` | 规则密度的置信度低（例如 0.4–0.6）且 Task 策略允许 | 候选块的文本摘要（截断） | 每块 `content / boilerplate` |
| `extract_free_fields` | 模板字段没有选择器、只有自然语言描述 | 正文块文本 + 字段描述 | JSON 对象（经 schema 校验） |
| `assess_goal` | 任务目标含「完成判断」且规则无法判定 | 最新快照摘要 + 目标 | `reached: bool, reason` |

### 2.7 难点 7：网络上下文对象

```rust
// crates/zl-netctx/src/context.rs
pub struct NetworkContext {
    pub id: NetworkContextId,          // u64，注册表单调分配；持久化文件头记录，重启不重用
    pub name: String,                  // 主体内唯一
    pub owner: PrincipalId,            // 归属主体：人 / AI / 程序
    pub policy: ContextPolicy,         // 分区策略 None | ByTopLevelSite；允许被哪些主体绑定；保留期
    jar: CookieStore,                  // 键 = (host, path, name, secure, partition_key)
    cache: CacheStore,                 // 键 = URL；总字节上限
    hsts: HstsStore,
    identity: ClientIdentity,          // UA、accept-language
    proxy: Option<ProxyConfig>,        // v1 仅数据，不生效
    log: NetEventLog,                  // 绑定/请求摘要，环形上限 + 可导出
    pub epoch: u64,                    // 销毁后递增，使迟到的请求失败
}
impl NetworkContext {
    /// 文档发起请求的唯一入口：jar → cache → http → 回写 jar/hsts/流量计数
    pub fn request(&mut self, req: &Request, observer: &mut dyn RequestObserver) -> Result<Response, NetError>;
    pub fn snapshot_cookies(&self) -> Vec<Cookie>;    // 导出用（N-02）
    pub fn clear(&mut self);                           // 销毁：N-A5
}
```

**归属与绑定**：`owner: PrincipalId`；`Task.network_context: NetworkContextId` 恰好一个（`Task::new` 的必填参数）。`check_bind(principal, ctx, task_policy)`：同主体 → 允许；AI/程序绑定**人的**上下文 → `NeedApproval(UseHumanContext)`（依赖 Q10）；程序默认拒绝，除非令牌作用域含 `use-human-context`。

**隔离边界**：`zl-kernel::DocumentLoader` 是唯一调用 `NetworkContext::request` 的地方，文档只能经所属 Task 的上下文发起请求；`CookieStore::matching(url, partition_key)` 是唯一的 Cookie 读取口；两个上下文没有任何共享存储（N-A1）；同一上下文被多个 Task 绑定时共享 jar（N-A2），上下文对象放在 `Arc<Mutex<_>>` 里，锁粒度 = 一次请求。

**创建 / 销毁 / 克隆**（N-01）：`Registry::create / destroy（清空存储 + tombstone）/ clone（复制 jar/cache 快照到新 id）`。导入导出、策略细化、事件日志导出在 M8（N-02，H06）。

### 2.8 难点 8：任务中心 GUI 用自己的引擎渲染

**结论：排在 M1 与 M5 之后，不依赖 M2 的定位/flex。**

| 需求 | 现有布局能力是否够 | 任务中心 v1 的做法 |
| --- | --- | --- |
| 左右两栏（列表 / 详情） | ✅ 块级 + `inline-block` | 两栏 = 两个 `display:inline-block; width: 34% / 64%` 的块，补 `vertical-align: top`（B08，约 10 行） |
| 任务列表行 | ✅ | 每行一个块级 `<div>`，`border-bottom`；状态/主体徽标用带背景色的 `inline-block` |
| 语义结果面板（键值） | ✅ | `inline-block` 两列 + `white-space: nowrap` |
| 悬停高亮 | ❌ 无 `:hover`（选择器忽略伪类） | v1 不做；用 `Window::set_cursor(Hand)` 表示可点 |
| 固定表头 / 滚动容器 | ❌ 无定位、无 overflow | v1 整页滚动 |
| 中文显示 | ❌ M0 是 5×7 点阵，中文是方框 | **依赖 M1 TrueType** |
| 页面逻辑（列任务、批准） | M5 时无脚本 | **Rust 控制器**：`TaskCenterApp` 每次事件后从内核状态重新生成 HTML → `StyledDocument::load` → `ensure_layout` → 绘制；点击用 `hit_test` 命中元素后读 `data-action` / `data-task` 属性映射成 `UiAction`（与现有 `link_at` 同构）。M6 后可改写为页面脚本，不强制 |

因此任务中心是 PRD §9 的「最小版」：列表、详情概要、语义面板、时间线、行内批准按钮、底部操作；每帧全量重排，对一页几十行足够。它是内核的日常回归：`tests/snapshots/task_center.png` 做基线。

> **v1.2 澄清：与 M2「最小浏览器外壳」的区别。** M2 已落地的 `BrowserShell`（§5.5、B12）只是一个**演示/查看外壳**：工具栏（后退/前进/刷新/首页 + 地址栏）、本地文件导航、历史栈、页面级滚动，用于把内核渲染的 HTML 展示出来并支撑截图回归。它**不是**本节的任务中心：不读内核状态、不渲染 Task 列表、没有 `data-action`/`data-task` 映射、不含审批交互。真正的任务中心仍在 **M5（E17，`zl-taskcenter`）**，届时用内核自己的引擎渲染、由 Rust 控制器从内核状态生成 HTML。两者不要混淆，也不要重复实现工具栏之外的内容；M5 可直接复用 B12 的窗口层与滚动/命中能力，但 Task UI 必须走 E17 的设计。

### 2.9 难点 9：JS 引擎注入点，Boa 的值类型怎么藏

**问题**：Boa 的 `JsValue`/`JsObject`/`Context` 是带 GC 根（`boa_gc`）的具体类型，不能出现在零依赖 crate 的 trait 签名里；绑定层若直接操作 Boa 对象，换引擎就得重写。

**方案：句柄式对象模型。** `zl-js` 定义自己的值类型与两个 trait：

```rust
// crates/zl-js/src/lib.rs
pub enum Value { Undefined, Null, Bool(bool), Int(i64), Float(f64), String(String), Object(ObjectHandle) }
#[derive(Clone, Copy, PartialEq, Eq, Hash)] pub struct ObjectHandle(u64);   // 引擎侧句柄表的下标
pub struct JsError { pub kind: JsErrorKind, pub message: String }

pub trait JsEngine {   // 故意不加 Send：引擎实例只能在创建它的线程上使用，见下方「线程归属」
    fn eval(&mut self, source: &str, name: &str) -> Result<Value, JsError>;
    fn call(&mut self, f: ObjectHandle, this: Value, args: &[Value]) -> Result<Value, JsError>;
    fn define_global(&mut self, name: &str, value: Value) -> Result<(), JsError>;
    fn define_class(&mut self, name: &str, proto: Option<ClassId>, methods: &[(&str, HostFn)]) -> Result<ClassId, JsError>;
    fn wrap(&mut self, class: ClassId, native: u64) -> Result<ObjectHandle, JsError>;  // native = 绑定层自己的句柄（节点/文档 id）
    fn unwrap(&self, obj: ObjectHandle) -> Option<u64>;
    fn get_property(&mut self, obj: ObjectHandle, key: &str) -> Result<Value, JsError>;
    fn run_microtasks(&mut self);
    /// 可选能力：引擎若支持在循环边界回调，用它做协作式提前退出；默认空实现。
    /// 不是配额的执行机制（配额靠 Job Object，见下方「失控脚本的终止」）。
    fn set_interrupt(&mut self, _check: Box<dyn FnMut() -> bool>) {}
}
pub type HostFn = fn(&mut dyn HostContext, this: ObjectHandle, args: &[Value]) -> Result<Value, JsError>;
pub trait HostContext {
    fn engine(&mut self) -> &mut dyn JsEngine;
    fn host_request(&mut self, kind: &str, params: Json) -> Result<Json, IpcError>;   // 绑定层 → 内核
}
```

`zl-js-boa`（适配器）维护「`ObjectHandle` ↔ `boa_engine::JsObject`」的双向表并持有 GC 根；`native: u64` 存在 Boa 对象的自定义数据里，`unwrap` 取回。绑定层（`zl-webapi`）只认 `Value`/`ObjectHandle`/`HostFn`，对 Boa 一无所知。

**线程归属（`boa_engine::Context` 不是 `Send`）**：`Context` 不能跨线程移动，所以 `JsEngine` **不加 `Send` 约束**，也不做「线程归属包装」（把 `!Send` 包成 `Send` 需要另外一条线程 + 通道转发每次调用，等于在适配器里再塞一个事件循环，得不偿失）。约定是：引擎实例由 `zl-scripthost` 的主线程创建、只在该线程上使用、随线程结束销毁；`FakeEngine` 遵守同一约定。对任务的影响：
- **F12（`zhulong-script`）：无影响。** 该进程本来就是单线程：握手 → 装引擎 → 在主线程上 `Endpoint::pump` 处理 `Script_Eval/Call/Event_Dispatch`；等待内核响应时引擎原地阻塞，不移动。
- **F13（内核 `ScriptSession`）：无影响。** 会话线程只持有 `Endpoint`（传输与 Pending 表），从不接触引擎；内核进程里不会出现 `JsEngine` 对象。
- 受影响的只有测试写法：不能用 `thread::spawn` 并行驱动同一个引擎实例；若要同进程并行跑多个引擎，每线程各建一个实例（各有自己的 GC），与「每 Task 一个脚本进程」不冲突。
- 中断回调闭包同样去掉 `Send`：它在引擎所在线程上被调用，只读本线程的截止时间。

**失控脚本的终止（Boa 没有跨线程中断）**：引擎只能在它自己的线程上、在它愿意检查的地方停下，所以 `set_interrupt` **不能**作为配额的执行机制。实际执行机制是 §2.3 表里的两层，都在引擎外部：
1. **CPU 时间**：内核 `JobObject::spawn` 把脚本进程放进 Job Object，`JOB_OBJECT_LIMIT_JOB_TIME` 限定整个 Job 的用户态 CPU 时间；超限由操作系统直接终止进程，不依赖脚本进程配合。
2. **墙钟**：`ScriptSession` 在每次 `Script_*` 请求前记下截止时间（`TaskPolicy` 的脚本墙钟上限）；`Endpoint::request` 超时 → 内核调用 `TerminateJobObject`（Job 句柄在内核手里）→ 文档标 `script_crashed`、Task 进 `Failed(Quota)`，需要时可重新拉起脚本进程。

`set_interrupt` 因此降级为**可选能力**：trait 里是默认空实现；适配器只在引擎确有循环边界钩子时才覆盖它（Boa 0.22 是否提供这样的钩子未核实，F06 顺带确认）。它的价值是「在 Job Object 动手之前协作式退出，省一次进程重启」，不作为验收条件；F13 的「死循环 → 1 秒内 `TerminateJobObject`」不依赖它。

**代价（如实列出）**：
- 每次宿主调用都要经过 `Value` 双向转换：字符串拷贝、数字转换；对象以句柄传递无拷贝。对「点击 → 几个属性读写」量级可接受；「脚本每帧读几千次 DOM」的瓶颈在 IPC（见 N7），不在句柄模型。
- 原型链、`instanceof`、getter/setter 等语义由 `define_class` 的 `proto` 参数近似。v1 只需要 `instanceof Element` 级别的判断。
- 句柄表需要回收：绑定层每次脚本回合结束调用 `engine.trim_handles(alive)`，GC 根据此收缩（简化版）。
- 适配器多一层约 600 行代码。

**Boa 现状（检索于 2026-11-25；MSRV 经主理人核对 crates.io 更正）**：`boa_engine` 最新 0.22.0（2026-08-27），Test262 一致性 95.6%。**最低 Rust 版本有两个数字**：crates.io 页面标注 Minimum Rust version **v1.91.0**（这是依赖它的下限）；Boa 仓库 workspace 自身的构建要求是 Rust ≥ 1.95 / edition 2024（只影响给 Boa 本身贡献代码的人）。本机 1.100 两者都满足。纯 Rust，约 153k SLoC；`Context` 不是 `Send`、无跨线程中断（见上）。**依赖树规模与是否含原生代码尚未核实**，选型前需 `cargo tree` 验证并做网页脚本兼容性冒烟 + 耗时基线（F06，见 R3）。它仍自称 experimental，0.x 版本间有破坏性变更——这是用 trait 隔离的主要理由。

---

## 3. crate 划分表

### 3.1 现有 crate 的改造

| crate | 改造内容 | 里程碑 | 新增第三方 |
| --- | --- | --- | --- |
| `zl-text` | **M1（已完成）**：`sfnt.rs`、`glyf.rs`、`cmap.rs`、`raster.rs`、`shape.rs`、`truetype.rs`（`TrueTypeFont` 实现 `TextEngine`；字形掩码按「字形 + 字号 + 1/4 像素子像素位置 + 是否合成加粗」缓存，上限 8192 条，`advance` 不触碰光栅化）。trait 的三个必需方法 `metrics/advance/draw` 不变，新增两个带默认实现的方法：`shape()`（整形，含 `kern` 格式 0）与 `draw_styled()`（带 `TextStyle { weight }` 的绘制）；新增 `TextStyle`、`ShapedGlyph`、`FontError`。`[dev-dependencies]` 加 `zl-paint`（仅测试，规则见 §9.6） | M1 | 无 |
| `zl-css` | **M1（已完成，追记为 A06）**：`Style.font_weight`（可继承；`font-weight` 数字与 `normal/bold/bolder/lighter`；`font` 简写接受字重；UA 规则 `b/strong/h1–h6` 加粗）。**M2（已完成）**：`position.rs`（`position`、四边偏移、`z-index`、`vertical-align`、`visibility`）、`flex.rs`（flex 六属性、`justify/align/gap`，含 `row-reverse/column-reverse/wrap-reverse` 的**解析**，布局侧限制见 §7.2 裁定 4）、`Display::Flex`；M7：公开 `parse_selector(&str) -> Option<Selector>` | M2/M7 | 无 |
| `zl-layout` | **M2（已完成，B01–B08、B10、B11）**：`margin.rs`、`float.rs`、`positioned.rs`、`flex.rs`、`overflow.rs`（裁剪与滚动条占位）；`lib.rs` 新增 `layout_viewport`、`Fragment.clip`；B09 表格 `table.rs` **本轮未做**（见 §7.2 裁定 1）。M4：`incremental.rs` | M2/M4 | 无 |
| `zl-dom` | M4：`dirty.rs`（`revision`、`diff`）；M7：`path.rs`（`node_path` / `resolve_path`） | M4/M7 | 无 |
| `zl-html` | M6：`scripts.rs`（`script_sources`） | M6 | 无 |
| `zl-engine` | **M2（已完成）**：`Page::relayout/set_viewport` 改调 `layout_viewport`；新增 `clamp_scroll`、`paint(scroll)`、`hit_test/link_at`（裁剪感知）；布局与命中测试复用同一套视口。M5：`styled.rs`（拆出 `StyledDocument`，`Page` 内部组合）；`paint.rs`（三个自由函数）；M4：`relayout_dirty` | M2/M4/M5 | 无 |
| `zl-paint` | **M1（已完成）**：`paint_fragment` 改为调用 `TextEngine::draw_styled`，字重取自 `Fragment.style.font_weight`（点阵字体的默认实现忽略它）。**M2（已完成）**：`paint_children/paint_fragment` 应用 `Fragment.clip`（与 `zl-layout::overflow::intersect` 同口径）、绘制滚动条占位、支持 `scroll` 平移与 `blit_canvas`（供 `shell_canvas`）。M4：`region.rs`（`paint_tree_region`） | M1/M2/M4 | 无 |
| `zl-platform` | **M2（已完成）**：`Key` 新增 `Back/Forward/Reload/HomePage`；`win32.rs` 用 `GetKeyState(VK_MENU)` 翻译 Alt+←/→/Home、F5。新增 `unsafe` 仍只在 `win32.rs`。M5：`quota.rs`、`window_set.rs`；M6：`Window::wait_event(timeout)`；M8：`entropy()`；`stub.rs` 同步占位 | M2/M5/M6/M8 | 无 |
| `zhulong` | **M1（已完成）**：`load_file`、`run_window` 增加 `text: &dyn TextEngine` 参数；`TextEngineChoice`、`resolve_text_engine`、`load_font`、`FONT_CANDIDATES`，CLI `--font`。**M2（已完成，B12）**：`BrowserShell`、`shell_canvas`、`default_home`、`TOOLBAR_HEIGHT`、`ToolbarButton`、`Key`/`ShellCommand` 翻译、`resolve_link`；`tests/browser_shell.rs`、`tests/render_regression.rs` + 快照；M3：`open` 支持 `http://`；M5：`task` 子命令、`taskcenter` 命令；M6：`--no-js`；M7：`kb` 子命令；M8：`api` 子命令 | M1/M2/M3–M8 | 无 |

### 3.2 新增 crate

| crate | 职责 | 依赖的自家 crate | 第三方依赖 | 里程碑 |
| --- | --- | --- | --- | --- |
| `zl-inflate` | DEFLATE 解码（存储/固定/动态 Huffman）、gzip 头解析；`inflate(data, max_out)` | 无 | 无 | M3 |
| `zl-net` | `url.rs`、`mime.rs`、`charset.rs`、`headers.rs`、`cookie.rs`（纯函数）、`http.rs`（HTTP/1.1，`std::net`）、`tls.rs`（可选） | `zl-inflate` | TLS 方案待批准（N4） | M3 |
| `zl-principal` | M3：`PrincipalId/Kind/Principal`；M5：`Capability/Grant/Decision/decide`、`ApprovalLog/verify_approval`；M8：`Token` | `zl-json`（M5 起） | 无 | M3 → M5 → M8 |
| `zl-netctx` | `NetworkContext`、`CookieStore`、`CacheStore`、`HstsStore`、`ContextPolicy`、`NetEventLog`、`NetworkContextRegistry`、`check_bind` | `zl-net`、`zl-principal`、`zl-json`（M8 起） | 无 | M3 → M8 |
| `zl-json` | `Value`、解析（深度上限）、确定性写出 | 无 | 无 | M5 |
| `zl-task` | Task 模型、状态机、`Budget/Usage`、`Step/Action/StepEvent`、`RenderLevel/Mode`、`Document`、`Timeline` 与导出；M7：`render_need` | `zl-json`、`zl-principal`、`zl-engine`、`zl-layout`、`zl-paint`、`zl-text` | 无 | M5 → M7 |
| `zl-sched` | `ReadyQueue`、`QuotaGuard`、`ResourceMeter`、`execute_step`；M9：`placement.rs` | `zl-task`、`zl-principal`、`zl-platform`、`zl-json` | 无 | M5 → M9 |
| `zl-kernel` | `Kernel`（单线程状态拥有者）：注册表、`DocumentLoader`、`pump` 循环、Headless/GUI 文档管理；M6：`ScriptSession/ScriptDispatcher`；M7：`SemanticExecutor`、接管、知识库桥接；M8：API 挂接；M9：`node_server` | `zl-task`、`zl-principal`、`zl-netctx`、`zl-net`、`zl-sched`、`zl-engine`、`zl-json`、`zl-text`；M6 起 `zl-ipc`；M7 起 `zl-semantic`、`zl-kb`；M8 起 `zl-wasm` | 无 | M5 → M9 |
| `zl-taskcenter` | `TaskCenterView`、`html.rs`、`actions.rs`、`app.rs` | `zl-engine`、`zl-task`、`zl-principal`、`zl-platform`、`zl-paint`、`zl-text` | 无 | M5 → M7 |
| `zl-ipc` | `frame.rs`、`msg.rs`、`transport.rs`、`endpoint.rs`、`Handler` trait | `zl-json` | 无 | M6 → M9 |
| `zl-js` | `Value`、`ObjectHandle`、`JsError`、`JsEngine`、`HostFn`、`HostContext` | `zl-json`、`zl-ipc`（错误类型） | 无 | M6 |
| `zl-js-boa` | Boa 适配器：`engine.rs`、`handles.rs`、`convert.rs` | `zl-js` | **`boa_engine`（需用户批准）** | M6 |
| `zl-webapi` | 绑定层：`meta.rs`、`registry.rs`、`dom.rs`、`geometry.rs`、`events.rs`、`timer.rs`、`fetch.rs`、`navigation.rs` | `zl-js`、`zl-ipc`、`zl-json` | 无 | M6 |
| `zl-scripthost` | 脚本进程（bin `zhulong-script`）：`main.rs`、`session.rs` | `zl-ipc`、`zl-js`、`zl-js-boa`、`zl-webapi`、`zl-json` | 间接经 `zl-js-boa` | M6 |
| `zl-semantic` | `snapshot.rs`、`locator.rs`、`extract/*`、`model.rs`、`model/{gate,remote}.rs`、`SCHEMA.md` | `zl-dom`、`zl-css`、`zl-layout`、`zl-json`、`zl-net` | 无（模型是远端接口） | M7 |
| `zl-kb` | `record.rs`、`schema.rs`、`store.rs`、`index.rs`、`query.rs` | `zl-json`、`zl-principal` | 无 | M7 → M8 |
| `zl-api` | `methods.rs`、`dispatch.rs`、`errors.rs`、`tokens.rs`、`local_server.rs` | `zl-kernel`、`zl-json`、`zl-principal`、`zl-ipc` | 无 | M8 |
| `zl-mcp` | `jsonrpc.rs`、`server.rs`、`tools.rs`；bin `zhulong-mcp` | `zl-api`、`zl-json` | 无（依赖 Q9） | M8 |
| `zl-wasm` | `host.rs`、`component.rs`、`meter.rs` | `zl-json`、`zl-semantic`、`zl-task` | **`wasmi`（需用户批准）** | M8 |
| `zl-node` | `registry.rs`、`migrate.rs`；bin 放在 `crates/zhulong-node/src/main.rs`（内核 + TCP 服务端） | `zl-ipc`、`zl-task`、`zl-json`、`zl-sched`、`zl-kernel` | 无 | M9 |

### 3.3 crate 根的统一约定

每个新 crate 的 `lib.rs` 第一行 `#![forbid(unsafe_code)]`、第二行 `#![warn(missing_docs)]`（与现有 crate 一致）；`Cargo.toml` 用 `version.workspace = true` 等三个 workspace 字段；workspace 成员仍为 `crates/*`，新增 crate 自动纳入。

---

## 4. 文件列表（新增文件）

路径相对仓库根；现有 crate 只列新增文件。

| crate | 文件 | 里程碑 |
| --- | --- | --- |
| `zl-text` | `src/sfnt.rs` `src/glyf.rs` `src/cmap.rs` `src/raster.rs` `src/shape.rs` `src/truetype.rs`；测试 `tests/fixture.rs` `tests/paint_blend.rs` `tests/system_fonts.rs` `tests/support/tiny_font.rs`（夹具生成器）`tests/fixtures/tiny.ttf` `examples/gen_tiny_fixture.rs` | M1（已落地） |
| `zl-css` | `src/position.rs` `src/flex.rs`（**M2 已落地**）；`tests/selector_parse.rs`（M7） | M2/M7 |
| `zl-layout` | `src/margin.rs` `src/float.rs` `src/positioned.rs` `src/flex.rs` `src/overflow.rs`（**M2 已落地**）；`src/table.rs`（**B09 延后，本轮未创建**）；`src/incremental.rs`（M4） | M2/M4 |
| `zl-dom` | `src/dirty.rs` `src/path.rs` | M4/M7 |
| `zl-html` | `src/scripts.rs` | M6 |
| `zl-engine` | `src/styled.rs` `src/paint.rs`（M5；M2 直接在 `src/lib.rs` 改 `Page` 的视口/滚动/命中，未新建文件） | M5 |
| `zl-paint` | `src/region.rs`（M4；M2 裁剪/滚动条占位/平移直接落在 `src/lib.rs`） | M4 |
| `zl-platform` | `src/quota.rs` `src/window_set.rs`（M5/M6/M8）；M2 在 `src/lib.rs`、`src/win32.rs`、`src/stub.rs` 修改（`Key` 四个新枚举与翻译），无新增文件 | M2/M5/M6/M8 |
| `zl-inflate` | `src/lib.rs` `src/huffman.rs` `src/gzip.rs` `tests/vectors.rs` | M3 |
| `zl-net` | `src/lib.rs` `src/url.rs` `src/mime.rs` `src/charset.rs` `src/headers.rs` `src/cookie.rs` `src/http.rs` `src/tls.rs`（可选）`tests/http_server.rs` | M3 |
| `zl-principal` | `src/lib.rs` `src/policy.rs` `src/approval.rs` `src/token.rs` | M3/M5/M8 |
| `zl-netctx` | `src/lib.rs` `src/store.rs` `src/context.rs` `src/registry.rs` `src/log.rs` `tests/isolation.rs` | M3 |
| `zl-json` | `src/lib.rs` `src/value.rs` `src/parse.rs` `src/write.rs` `tests/conformance.rs` | M5 |
| `zl-task` | `src/lib.rs` `src/id.rs` `src/budget.rs` `src/state.rs` `src/level.rs` `src/action.rs` `src/step.rs` `src/document.rs` `src/task.rs` `src/timeline.rs` `src/export.rs` `src/render_need.rs`（M7） | M5/M7 |
| `zl-sched` | `src/lib.rs` `src/queue.rs` `src/quota.rs` `src/runner.rs` `src/placement.rs`（M9） | M5/M9 |
| `zl-kernel` | `src/lib.rs` `src/kernel.rs` `src/loader.rs` `src/events.rs` `src/headless.rs` `src/script_host.rs` `src/loop.rs`（M6）`src/semantic.rs` `src/takeover.rs` `src/kb_bridge.rs`（M7）`src/api_mount.rs`（M8）`src/node_server.rs`（M9） | M5–M9 |
| `zl-taskcenter` | `src/lib.rs` `src/view.rs` `src/html.rs` `src/actions.rs` `src/app.rs` `tests/snapshot.rs` | M5 |
| `zl-ipc` | `src/lib.rs` `src/frame.rs` `src/msg.rs` `src/transport.rs` `src/endpoint.rs` `tests/roundtrip.rs` | M6 |
| `zl-js` | `src/lib.rs` `src/value.rs` `src/engine.rs` | M6 |
| `zl-js-boa` | `src/lib.rs` `src/engine.rs` `src/handles.rs` `src/convert.rs` `tests/smoke.rs` | M6 |
| `zl-webapi` | `src/lib.rs` `src/meta.rs` `src/registry.rs` `src/dom.rs` `src/geometry.rs` `src/events.rs` `src/timer.rs` `src/fetch.rs` `src/navigation.rs` `tests/registry.rs` | M6 |
| `zl-scripthost` | `src/main.rs` `src/session.rs` | M6 |
| `zl-semantic` | `src/lib.rs` `src/snapshot.rs` `src/locator.rs` `src/extract/mod.rs` `src/extract/title_landmarks.rs` `src/extract/blocks.rs` `src/extract/links_forms.rs` `src/extract/tables.rs` `src/extract/template.rs` `src/model.rs` `src/model/gate.rs` `src/model/remote.rs` `SCHEMA.md` `tests/fixtures/*.html` | M7 |
| `zl-kb` | `src/lib.rs` `src/record.rs` `src/schema.rs` `src/store.rs` `src/index.rs` `src/query.rs` `tests/recovery.rs` | M7 |
| `zl-api` | `src/lib.rs` `src/methods.rs` `src/dispatch.rs` `src/errors.rs` `src/tokens.rs` `src/local_server.rs` `tests/cli_parity.rs` | M8 |
| `zl-mcp` | `src/lib.rs` `src/jsonrpc.rs` `src/server.rs` `src/tools.rs` `src/main.rs` | M8 |
| `zl-wasm` | `src/lib.rs` `src/host.rs` `src/component.rs` `src/meter.rs` | M8 |
| `zl-node` | `src/lib.rs` `src/registry.rs` `src/migrate.rs` | M9 |
| `zhulong-node` | `src/main.rs` | M9 |
| `zhulong` | `tests/render_regression.rs`、`tests/snapshots/*.png`（**B10 已落地，10 页基线**）、`tests/browser_shell.rs`（**B12 已落地**）（M2；`src/lib.rs`、`src/main.rs` 直接修改）；`src/task_cmd.rs` `src/kb_cmd.rs` `src/api_cmd.rs` `src/taskcenter_app.rs` `tests/cli_compat.rs` `tests/headless_parity.rs`（M3–M8） | M2/M3–M8 |
| `examples/`（仓库根） | `index.html`（中文首页）、`m2-margin.html`、`m2-position.html`、`m2-float.html`、`m2-flex.html`、`m2-overflow.html`、`m2-inline.html`（**B10/B12 已落地，6 个 M2 展示页 + 首页**） | M2 |

---

## 5. 核心数据结构与接口

### 5.1 任务内核（`zl-task` / `zl-principal` / `zl-sched`）

```mermaid
classDiagram
    direction LR

    class Principal {
        +PrincipalId id
        +PrincipalKind kind
        +String name
        +Vec~Grant~ grants
    }
    class PrincipalKind { <<enumeration>> Human Ai Program }
    class Grant { +Vec~Capability~ caps +Scope scope }

    class Task {
        +TaskId id
        +String name
        +Goal goal
        +PrincipalId principal
        +Mode mode
        +RenderLevel level
        +NetworkContextId network_context
        +Budget budget
        +Usage usage
        +TaskState state
        +TaskPolicy policy
        +Vec~DocumentEntry~ documents
        +Timeline timeline
        +Option~TaskId~ parent
        +NodeRef node
        +u32 consecutive_elevations
        +attach_document(entry) Result
        +apply(trigger) Result~TaskState~
        +switch_mode(to) Result~Mode~
    }
    class TaskState { <<enumeration>> Created Queued Running WaitingForInput WaitingApproval Paused Succeeded Failed Cancelled Rejected }
    class Mode { <<enumeration>> Semantic Headless Gui }
    class RenderLevel { <<enumeration>> L0 L1 L2 L3 }
    class Goal { <<enumeration>> Driven Script Natural }
    class TaskPolicy { +ElevationPolicy elevation_policy +bool allow_human_context +bool allow_look +bool allow_model }
    class Budget { +u32 max_documents +Option~u64~ max_memory_bytes +Duration cpu_time +Duration wall_time +Option~u64~ network_bytes }
    class Usage { +u64 memory_bytes +Duration cpu_time +Duration wall_time +u64 network_bytes +exceeded(Budget) Option~QuotaKind~ }

    class Document {
        +DocId id
        +String url
        +u32 revision
        +StyledDocument styled
        +layout : Option of Arc LayoutTree
        +frame : Option of Arc Canvas
        +scroll : pair f32
        +elevate(to, text) LevelChange
        +ensure_layout(text) Arc~LayoutTree~
        +demote(to) Vec~Artifact~
    }
    class DocumentEntry { +DocId doc_id +String url }

    class Step { +u32 seq +Vec~Action~ actions +Option~ExtractTemplate~ template }
    class Action { <<enumeration>> Navigate Click Type Scroll Extract Wait Look Screenshot CallApi }
    class StepEvent { <<enumeration>> LayoutDependency NetRequest DomMutation Timer ModelCall }

    class Timeline {
        +Vec~TimelineEvent~ events
        +push(kind) u64
        +export() Json
    }
    class TimelineEvent { +u64 seq +u128 t_mono_ns +wall_ms : Option u64 +TimelineKind kind }

    Principal "1" --> "*" Task : 创建并拥有
    Task "1" *-- "0..n" DocumentEntry : 文档
    DocumentEntry ..> Document : 按 DocId 在内核注册表里查
    Task "1" *-- "1" Timeline
    Task "1" *-- "1" Budget
    Task "1" *-- "1" Usage
    Task "*" --> "*" Step : 按序执行
    Step ..> StepEvent : 执行中产生
```

关键字段/方法说明：

| 类型 | 说明 |
| --- | --- |
| `Task` | PRD §4.1 全部字段。`outputs` 不单独存：产物在 `Timeline` 里（`Artifact`），`export()` 导出。`node` 在 M5 恒为 `Local`，M9 扩展 |
| `Task::apply(trigger)` | 唯一改状态的入口：调 `state::transition`，成功则写时间线 `StateChange{from,to,trigger}` |
| `Task::switch_mode` | 只允许在步边界（`step_in_progress == false`），不改状态，写时间线 `ModeChanged` |
| `Goal` | `Driven`：由主体逐步提交 `Step`（AI、人）；`Script`：程序一次性给全部步骤，调度器自动执行；`Natural`：自然语言，M7 起由语义执行器转成步骤建议（需模型） |
| `TaskPolicy.elevation_policy` | `Auto` / `Deny`（PRD §5.3） |
| `consecutive_elevations` | 连续升级计数，≥ N（默认 5）写一条 `ElevationStreakAdvice`（M-05） |

```rust
// zl-task/src/state.rs —— 纯函数状态机
pub enum Trigger { Submit, Schedule, StepDone, NeedInput, InputGiven, NeedApproval, ApprovalGranted, ApprovalRejected,
                   Pause, Resume, Cancel, Succeed, Fail(FailReason) }
pub fn transition(from: TaskState, trigger: &Trigger) -> Result<TaskState, InvalidTransition>;

// zl-task/src/render_need.rs —— M7 实现，M5 先声明签名
pub enum ElevationReason {
    RL1a { api: String }, RL1b { action: String }, RL1c { field: String }, RL1d, RL1e,
    RL2a { api: String }, RL2b { selector: String, medium: String }, RL2c,
}
pub struct RenderNeed { pub level: RenderLevel, pub reasons: Vec<ElevationReason> }
pub fn render_need(task: &Task, step: &Step, events: &[StepEvent]) -> RenderNeed;

// zl-principal/src/policy.rs —— 权限矩阵（PRD §4.4）
pub enum Capability { CreateTask, CancelTask, ReadSnapshot, ReadVisual, SideEffect(ApprovalKind), UseHumanContext,
                      CreateContext, DestroyContext, KbRead, KbWrite, ChangeBudget, ElevateMode, Look, TakeOver }
pub enum Decision { Allow, NeedApproval(ApprovalKind), Deny(DenyReason) }
pub fn decide(p: &Principal, req: &ActionRequest, grants: &[Grant], policy: &TaskPolicy) -> Decision;

// zl-principal/src/approval.rs
pub fn verify_approval(log: &ApprovalLog, task: TaskId, action: &Action) -> Result<&ApprovalRecord, Denied>;

// zl-sched/src/runner.rs
pub fn execute_step(k: &mut KernelState, id: TaskId, step: Step) -> Result<StepReport, KernelError>;  // 每个阶段后 quota.checkpoint()
pub trait ResourceMeter: Send { fn cpu_time(&self) -> Duration; fn memory_bytes(&self) -> u64; }

// zl-kernel/src/kernel.rs —— 外部唯一入口
impl Kernel {
    pub fn new(cfg: KernelConfig, text: SharedTextEngine) -> Kernel;
    pub fn create_principal(&mut self, kind: PrincipalKind, name: &str) -> PrincipalId;
    pub fn create_network_context(&mut self, owner: PrincipalId, name: &str, policy: ContextPolicy) -> Result<NetworkContextId, KernelError>;
    pub fn create_task(&mut self, who: PrincipalId, spec: TaskSpec) -> Result<TaskId, KernelError>;   // 内部先 policy.decide
    pub fn submit_task(&mut self, who: PrincipalId, id: TaskId) -> Result<(), KernelError>;
    pub fn run_step(&mut self, who: PrincipalId, id: TaskId, step: Step) -> Result<StepReport, KernelError>;  // 同步执行一步
    pub fn decide(&mut self, who: PrincipalId, approval: ApprovalId, outcome: ApprovalOutcome) -> Result<(), KernelError>;
    pub fn pause_task(&mut self, who: PrincipalId, id: TaskId) -> Result<(), KernelError>;   // resume_task / cancel_task 同形
    pub fn switch_mode(&mut self, who: PrincipalId, id: TaskId, to: Mode) -> Result<Mode, KernelError>;
    pub fn task(&self, id) -> Option<TaskView<'_>>;  pub fn tasks(&self, filter: &TaskFilter) -> Vec<TaskSummary>;
    pub fn export_task(&self, id) -> Result<TaskExport, KernelError>;
    pub fn pump(&mut self, timeout: Duration) -> KernelEvent;   // 事件循环转一圈：窗口、IPC、定时器、就绪任务
}
```

### 5.2 网络上下文（`zl-netctx`）

```mermaid
classDiagram
    direction LR

    class NetworkContextRegistry {
        -Map~NetworkContextId, Arc Mutex NetworkContext~ contexts
        -Set~NetworkContextId~ tombstones
        -u64 next_id
        +create(owner, name, policy) Result~NetworkContextId~
        +destroy(id) Result
        +clone(id, new_name) Result~NetworkContextId~
        +get(id) Option
        +check_bind(principal, id, policy) Result
    }

    class NetworkContext {
        +NetworkContextId id
        +String name
        +PrincipalId owner
        +ContextPolicy policy
        +u64 epoch
        -CookieStore jar
        -CacheStore cache
        -HstsStore hsts
        -ClientIdentity identity
        -NetEventLog log
        +request(req, observer) Result~Response~
        +clear()
        +log() Vec~NetEvent~
    }
    class ContextPolicy { +PartitionPolicy partition +bool bindable_by_others +Duration retention }
    class PartitionPolicy { <<enumeration>> None ByTopLevelSite }

    class CookieStore {
        -Vec~Cookie~ cookies
        +insert(cookie, partition)
        +matching(url, partition) Vec~Cookie~
        +purge_expired(now_ms)
        +snapshot() Vec~Cookie~
    }
    class Cookie { +String name +String value +String domain +String path +expires_ms : Option u64 +bool secure +bool http_only +SameSite same_site +partition : Option String }
    class CacheStore {
        -Map~String, CachedResponse~ entries
        +u64 max_bytes
        +get(url) Option
        +put(url, resp)
    }
    class NetEventLog { -VecDeque~NetEvent~ events +push(ev) +export() Json }
    class NetEvent { <<enumeration>> Bound Requested Destroyed Cleared }

    NetworkContextRegistry "1" o-- "*" NetworkContext : 持有
    NetworkContext "1" *-- "1" CookieStore
    NetworkContext "1" *-- "1" CacheStore
    NetworkContext "1" *-- "1" NetEventLog
    NetworkContext --> PrincipalId : owner
```

```rust
// zl-netctx/src/store.rs
impl CookieStore {
    pub fn matching(&self, url: &Url, partition: Option<&str>) -> Vec<Cookie>;   // 纯读：domain-match + path-match + secure
    pub fn insert(&mut self, cookie: Cookie, partition: Option<String>);         // 覆盖同名 (domain, path, name, partition)
    pub fn purge_expired(&mut self, now_ms: u64);
}
// zl-netctx/src/registry.rs
pub fn check_bind(registry: &NetworkContextRegistry, principal: &Principal, id: NetworkContextId, policy: &TaskPolicy)
    -> Result<(), BindError>;   // 同主体 OK；人的上下文被 AI/程序绑定 → Err(BindError::NeedsApproval(kind))；销毁的 id → Err(Gone)
// zl-netctx/src/context.rs
impl NetworkContext {
    pub fn request(&mut self, req: &Request, observer: &mut dyn RequestObserver) -> Result<Response, NetError>;
}
pub trait RequestObserver { fn on_request_headers(&mut self, bytes: usize); fn on_body_chunk(&mut self, bytes: usize) -> Result<(), NetError>; }
                                                                                  // 内核用它把流量记到 Task，并在超限时中止
// zl-net/src/cookie.rs（纯函数）
pub fn parse_set_cookie(header: &str, request_url: &Url) -> Option<Cookie>;
pub fn cookie_header<'a>(cookies: impl Iterator<Item = &'a Cookie>) -> String;
```

### 5.3 进程通信与脚本绑定（`zl-ipc` / `zl-js` / `zl-webapi`）

```mermaid
classDiagram
    direction LR

    class Frame { +u16 kind +u8 flags +u32 req_id +Vec~u8~ payload }
    class MessageKind { <<enumeration 显式编号>> Hello HelloAck Script_Eval Script_Call Event_Dispatch Dom_Get Dom_Set Host_LayoutQuery Net_Fetch Timer_Now Net_Notify }
    class ErrorCode { <<enumeration>> Ok BadRequest PermissionDenied QuotaExceeded NotFound VersionMismatch Internal }

    class Transport { <<trait>> +send(frame) +recv() +shutdown() }
    class PipeTransport { -ChildStdin stdin -ChildStdout stdout }
    class TcpTransport { -TcpStream stream -String peer }
    class Endpoint {
        -Map~ConnId, Connection~ conns
        -Map~u32, ReplySlot~ pending
        -Receiver inbound
        +attach(transport) ConnId
        +request(conn, kind, params, timeout) Result~Json~
        +notify(conn, kind, params) Result
        +pump(handler, timeout) usize
    }
    class Handler { <<trait>> +on_request(conn, req) Result~Json~ +on_notify(conn, n) +on_closed(conn) }

    class JsEngine { <<trait>> +eval(src, name) +call(f, this, args) +define_global(name, v) +define_class(name, proto, methods) +wrap(class, native) +unwrap(obj) +run_microtasks() +set_interrupt(check) }
    class Value { <<enumeration>> Undefined Null Bool Int Float String Object }
    class ObjectHandle { <<u64 newtype>> }
    class HostFn { <<fn ptr>> invoke(ctx, this, args) }
    class HostContext { <<trait>> +engine() +host_request(kind, params) }

    class BindingSpec { +str name +Needs needs +Effect effect +caps +handler : HostFn }
    class Needs { <<enumeration>> None Layout }
    class Effect { <<enumeration>> Read WriteDom SideEffect }

    Transport <|.. PipeTransport
    Transport <|.. TcpTransport
    Endpoint o-- "*" Transport
    Endpoint ..> Handler : 分发
    Endpoint ..> Frame : 收发
    HostContext ..> Endpoint : host_request
    BindingSpec ..> HostFn : handler
    JsEngine ..> HostFn : 回调
    JsEngine ..> Value
```

```rust
// zl-ipc/src/frame.rs
pub const PROTO_MAJOR: u8 = 1;  pub const PROTO_MINOR: u8 = 0;  pub const MAX_PAYLOAD: usize = 64 << 20;
pub fn encode(frame: &Frame, out: &mut Vec<u8>);
pub fn decode(buf: &[u8]) -> Result<(Frame, usize), FrameError>;   // 返回消耗的字节数，供读线程拼包

// zl-ipc/src/endpoint.rs
pub type ConnId = u32;
impl Endpoint {
    pub fn attach(&mut self, transport: Box<dyn Transport + Send>) -> ConnId;   // 起一个读线程
    pub fn request(&mut self, conn: ConnId, kind: MessageKind, params: Json, timeout: Duration) -> Result<Json, IpcError>;
    pub fn pump(&mut self, handler: &mut dyn Handler, timeout: Duration) -> usize;  // 非阻塞一圈，返回处理的消息数
}

// zl-webapi/src/registry.rs
pub fn bindings() -> &'static [BindingSpec];
pub fn lookup(name: &str) -> Option<&'static BindingSpec>;
pub fn dispatch(ctx: &mut dyn HostContext, name: &str, this: ObjectHandle, args: &[Value]) -> Result<Value, JsError>;
```

### 5.4 语义与知识库（`zl-semantic` / `zl-kb`）

```mermaid
classDiagram
    direction LR

    class SemanticSnapshot {
        +u16 format_version
        +DocRef doc
        +String url
        +title : Option String
        +Vec~Landmark~ landmarks
        +Vec~Heading~ headings
        +Vec~Block~ blocks
        +Vec~Link~ links
        +Vec~Form~ forms
        +Vec~Table~ tables
        +Vec~Image~ images
        +Vec~ExtraRecord~ extras
        +Provenance provenance
        +to_json() Json
    }
    class DocRef { +TaskId task_id +DocId doc_id +u32 revision }
    class NodeLocator { +DocId doc +u32 node +u32 revision +Vec~PathStep~ path }
    class Block { +BlockKind kind +String text +level : Option u8 +NodeLocator node }
    class Link { +String text +String href +bool same_origin +String rel +NodeLocator node }
    class Form { +String action +String method +Vec~Field~ fields +NodeLocator node }
    class Table { +Vec~String~ headers +rows : Vec Vec String +NodeLocator node }
    class ExtraRecord { +String schema +Json fields +Source source }

    class LanguageModel { <<trait>> +name() +complete(req) Result~ModelResponse~ }
    class ModelRequest { +ModelPurpose purpose +String system +String input +u32 max_output_tokens }
    class ModelGate { +model : Option Arc dyn LanguageModel +model_budget : Budget +complete(req, timeline) Result }

    class KnowledgeBase {
        -Path dir
        -PrincipalId principal
        -String namespace
        -Index index
        +open(dir, principal, ns) Result
        +insert(schema, input) Result~RecordId~
        +query(q) Vec~Record~
        +update(id, patch) Result
        +delete(id) Result
        +export(w) Result
    }
    class Record { +RecordId id +String schema +u16 schema_version +Json fields +Source source +time_ms : Option u64 +confidence : Option f32 +RecordState state }
    class Source { +TaskId task_id +snapshot_id : Option String +String url +NodeLocator node +String extractor +String extractor_version }
    class Schema { +String name +u16 version +Vec~FieldSpec~ fields }
    class FieldSpec { +String name +FieldKind kind +bool required }

    SemanticSnapshot --> DocRef
    SemanticSnapshot "*" *-- "*" NodeLocator : 每条数据
    ExtraRecord --> Source
    Record --> Source
    KnowledgeBase --> Record
    KnowledgeBase ..> Schema : 写入前校验
    ModelGate --> LanguageModel
```

```rust
// zl-semantic/src/extract/mod.rs —— 纯函数
pub fn extract(dom: &Dom, styles: &StyleTree, base_url: &Url, opts: &ExtractOptions) -> SemanticSnapshot;
pub fn apply_template(dom: &Dom, styles: &StyleTree, layout: Option<&LayoutTree>, tpl: &ExtractTemplate) -> Result<Vec<ExtraRecord>, ExtractError>;
pub struct ExtractTemplate { pub schema: String, pub requires_geometry: bool, pub fields: Vec<TemplateField> }
pub struct TemplateField { pub name: String, pub selector: Option<String>, pub attr: FieldAttr, pub kind: FieldKind, pub requires_geometry: bool }
// zl-semantic/src/model.rs
pub trait LanguageModel: Send + Sync { fn name(&self) -> &str; fn complete(&self, req: &ModelRequest) -> Result<ModelResponse, ModelError>; }
// zl-kb/src/store.rs
impl KnowledgeBase {
    pub fn open(dir: &Path, principal: PrincipalId, ns: &str) -> Result<KnowledgeBase, KbError>;
    pub fn insert(&mut self, schema: &Schema, input: RecordInput) -> Result<RecordId, KbError>;  // 校验失败 → KbError::Schema(原因)
    pub fn query(&self, q: &Query) -> Vec<Record>;                                            // schema + 字段等值/范围
}
```

### 5.5 M2 布局与浏览器外壳接口（已落地，v1.2 追记）

M2 只改现有 crate，没有引入新的 trait/类型层次；本节记录工程师已落地、后续里程碑必须沿用的四个接口约定（均已在源码核对）。

**（1）布局入口：M1 兼容签名 + 精确视口签名。**

```rust
// zl-layout/src/lib.rs
/// 视口高度默认 600，保持 M1 四参调用不变。
pub fn layout(dom: &Dom, styles: &StyleTree, viewport_width: f32, text: &dyn TextEngine) -> LayoutTree;
/// 需要精确视口高度时用（固定定位、vh、窗口）。
pub fn layout_viewport(dom: &Dom, styles: &StyleTree, viewport_width: f32, viewport_height: f32, text: &dyn TextEngine) -> LayoutTree;
```

约定：`layout` 只是 `layout_viewport(..., 600.0, ...)` 的薄封装；所有新代码（引擎、窗口、测试）一律用 `layout_viewport`。`Page::relayout` / `Page::set_viewport` 用 `self.viewport.{width,height}` 调 `layout_viewport`，视口变化会重算依赖 `vw/vh` 的样式再布局。M1 的四参调用方（旧测试、`layout` CLI 子命令）不必改。

**（2）引擎侧滚动与命中（M2 新增）。**

```rust
// zl-engine/src/lib.rs
impl Page {
    pub fn clamp_scroll(&self, scroll: (f32, f32)) -> (f32, f32);                       // 限制在 [0, content - viewport]
    pub fn paint(&self, canvas: &mut Canvas, scroll: (f32, f32), text: &dyn TextEngine, background: Color);
    pub fn hit_test(&self, x: f32, y: f32, scroll: (f32, f32)) -> Option<Hit>;          // 命中测试跳过被 clip 的区域
    pub fn link_at(&self, x: f32, y: f32, scroll: (f32, f32)) -> Option<String>;
}
```

约定：`scroll` 一律用**页面坐标元组 `(dx, dy)`**，负值由 `clamp_scroll` 夹到 0；绘制、命中、链接拾取三者共用同一个 `scroll`，避免「看到的位置」与「点到的元素」错位。裁剪盒 `Fragment.clip` 在绘制（`zl-paint`）与命中（`Page::hit`）两侧都生效（B07）。

**（3）浏览器外壳：状态在 Rust 侧，窗口层只投递事件与贴画布。**

```rust
// zhulong/src/lib.rs
pub const TOOLBAR_HEIGHT: u32 = 48;                       // 工具栏高度（CSS px），内容视口 = 窗口高 - 48
pub fn default_home() -> PathBuf;                         // zhulong open 省略文件名时打开 examples/index.html
pub enum ToolbarButton { Back, Forward, Reload, Home }
pub enum Key { Up, Down, PageUp, PageDown, Home, End, Escape, Back, Forward, Reload, HomePage }
pub enum ShellCommand { None, Repaint, Quit }

pub struct BrowserShell { /* page, path, history(Vec, 上限 100), index, scroll, width, height, status */ }
impl BrowserShell {
    pub fn open(path: &Path, width: u32, height: u32, text: &dyn TextEngine) -> Result<BrowserShell, String>;
    pub fn resize(&mut self, width: u32, height: u32, text: &dyn TextEngine);           // 内容视口高 = 窗口高 - TOOLBAR_HEIGHT
    pub fn wheel(&mut self, delta: i32) -> bool;                                       // 仅内容区；返回是否需重绘
    pub fn key(&mut self, key: Key, text: &dyn TextEngine) -> ShellCommand;
    pub fn mouse_down(&mut self, x: f32, y: f32, text: &dyn TextEngine) -> bool;
    pub fn navigate(&mut self, target: &Path, text: &dyn TextEngine, push: bool);        // push 时截断前进分支并压栈（上限 100）
    pub fn go_back(&mut self, text: &dyn TextEngine);
    pub fn go_forward(&mut self, text: &dyn TextEngine);
    pub fn reload(&mut self, text: &dyn TextEngine);
    pub fn home(&mut self, text: &dyn TextEngine);
    pub fn render(&self, text: &dyn TextEngine) -> Canvas;                              // 合成工具栏 + 内容
}

/// 纯绘制函数：把工具栏与网页内容合成一张画布，窗口上屏与截图回归共用。
pub fn shell_canvas(page: &Page, path: &Path, scroll: (f32, f32), width: u32, height: u32,
                    text: &dyn TextEngine, status: Option<&str>, history_flags: (bool, bool)) -> Canvas;
```

约定：
- `BrowserShell.render()` 必须委托给 `shell_canvas()`，窗口层不得另写一套合成逻辑；`tests/browser_shell.rs` 与人工截图（`WRITE_BROWSER_SHOT=1`）走同一函数，保证「看到的」与「测到的」一致。
- **快捷键**：`Alt+←` 后退、`Alt+→` 前进、`F5` 刷新、`Alt+Home` 首页、`Esc` 退出；`↑↓` 滚动、`PgUp/PgDn` 翻页、`Home/End` 顶/底。四个导航键在 `zl-platform::Key` 中是新枚举，`win32.rs` 通过 `GetKeyState(VK_MENU)` 读 Alt 状态翻译（`WM_KEYDOWN` 不带 Alt 位）；`stub.rs` 同步占位。
- **历史栈**：`Vec<PathBuf>` + `index`，上限 100；`navigate(push=true)` 先截断 `index+1` 之后的前进分支再压栈，超限时丢头部；后退/前进/刷新用 `push=false`（不改栈）。
- **链接**：`resolve_link` 把 `http/https///javascript:/#` 归为 `Resolved::Remote`（当前只提示「暂不支持网络」，留待 M3），其余按当前页父目录解析为本地路径。
- **边界**：此外壳是「最小可看」外壳，不是 PRD 的任务中心；任务中心仍在 M5（E17），两者区别见 §2.8 的 v1.2 澄清。

---

## 6. 调用流程

### 6.1 ① Semantic Task：创建 → 步进 → 升级 → 步末降级 → 结束

```mermaid
sequenceDiagram
    autonumber
    participant AI as AI 主体（API/CLI）
    participant K as Kernel（内核线程）
    participant P as Policy（zl-principal）
    participant S as ReadyQueue（zl-sched）
    participant D as Document（zl-task）
    participant R as render_need
    participant T as Timeline

    AI->>K: create_task(spec: Semantic, 网络上下文 nc-7)
    K->>P: decide(AI, CreateTask)
    P-->>K: Allow
    K->>K: Task::new → Created
    AI->>K: submit_task(id)
    K->>S: push(priority, seq)
    K->>K: Task::apply(Submit) → Queued
    K->>T: StateChange(Created→Queued)
    K->>S: pop() 取出 id
    K->>K: Task::apply(Schedule) → Running
    K->>T: Scheduled{node: Local, reason: 队首}

    AI->>K: run_step(step 1: Navigate url + Extract 模板)
    K->>T: StepStarted(1)
    K->>R: render_need(task, step, [])
    R-->>K: L0（模板不要求几何，动作不含 click/scroll）
    K->>K: DocumentLoader 经 nc-7 取回字节（Net 事件写 T）
    K->>D: StyledDocument::load → attach_document
    K->>T: Artifact(Dom, Styles)
    K->>K: extract(dom, styles) 规则提取
    K->>T: Artifact(SemanticSnapshot)

    AI->>K: run_step(step 2: Extract 模板 requires_geometry)
    K->>R: render_need(task, step, [])
    R-->>K: L1, [RL1c(price_pos)]
    K->>D: elevate(L1, text) → 现做布局
    K->>T: Elevated{L1, RL1c, by: 模板字段 price_pos}
    K->>K: apply_template(layout=Some) → extras
    K->>T: Artifact(SemanticSnapshot)
    K->>D: demote(L0) → 返回布局产物
    K->>T: Artifact(Layout) → Demoted{to: L0}
    K-->>AI: StepReport{events, usage}

    AI->>K: run_step(step 3: 空步 + 目标达成)
    K->>K: Task::apply(Succeed) → Succeeded
    K->>T: Finished(Succeeded)
    AI->>K: export_task(id)
    K-->>AI: TaskExport（DOM/样式/语义/布局产物、事件、资源用量）
```

### 6.2 ② 带副作用的动作走审批

```mermaid
sequenceDiagram
    autonumber
    participant AI as AI 主体
    participant K as Kernel
    participant P as Policy / ApprovalLog
    participant T as Timeline
    participant TC as 任务中心（人）
    participant D as Document

    AI->>K: run_step(step 4: Click 提交订单)
    K->>P: decide(AI, SideEffect(Submit))
    P-->>K: NeedApproval(Submit)
    K->>K: Task::apply(NeedApproval) → WaitingApproval
    K->>P: ApprovalLog::request(task, action, AI)
    K->>T: ApprovalRequested{action, by: AI}
    K-->>AI: StepReport{waiting: approval-12}
    TC->>K: pump() → 列表刷新，行内显示「提交订单 · 等待批准」

    TC->>K: UiAction::Approve(approval-12)（人）
    K->>P: ApprovalLog::decide(approval-12, Approved, by: 人)
    K->>K: Task::apply(ApprovalGranted) → Running
    K->>T: ApprovalDecided{Approved}
    K->>P: verify_approval(log, task, action)
    P-->>K: Ok(record)
    K->>K: render_need → L1, [RL1b(click)]
    K->>D: elevate(L1) → hit_test(x, y) → 事件派发
    K->>T: Artifact(Layout) → Demoted
    K-->>TC: 列表刷新（状态 Running）

    Note over TC,K: 若人点「拒绝」
    TC->>K: UiAction::Reject(approval-12)
    K->>K: Task::apply(ApprovalRejected) → Failed
    K->>T: Finished(Failed{审批被拒绝})
```

### 6.3 ③ 页面脚本调用 `getBoundingClientRect`

```mermaid
sequenceDiagram
    autonumber
    participant JS as 页面脚本（Boa）
    participant W as zl-webapi（脚本进程）
    participant E as Endpoint（zl-ipc）
    participant SD as ScriptDispatcher（内核）
    participant R as render_need
    participant D as Document
    participant T as Timeline

    JS->>W: el.getBoundingClientRect()
    W->>W: lookup("Element.getBoundingClientRect") → needs: Layout
    alt elevation_policy == Deny
        W-->>JS: 返回全 0 的 DOMRect，并 notify Host.LayoutDependency(denied)
    else Auto
        W->>E: request(Host.LayoutQuery{doc, node, BorderBox})
        E->>SD: on_request
        SD->>R: render_need(task, step, [LayoutDependency{api}])
        R-->>SD: L1, [RL1a(getBoundingClientRect)]
        SD->>D: elevate(L1, text)
        SD->>T: Elevated{L1, RL1a, by: Element.getBoundingClientRect}
        SD->>D: geometry().border_box(node) − scroll
        SD-->>E: Ok{x, y, w, h}
        E-->>W: Json
        W->>W: 构造 DOMRect 对象（define_class 过的 ObjectHandle）
        W-->>JS: DOMRect
    end
    JS->>JS: 继续执行（同一脚本回合）
    Note over SD,T: 步末 demote → 时间线写入布局产物后丢弃
```

---

## 7. 任务列表（按实现顺序）

约定：每项「涉及文件」含测试文件；「验收」必须是可执行的测试或可比较的产物；「依赖」列任务编号。P0 = 里程碑完成所需；P1 = 应做；P2 = 可延后（表中标注）。未标注优先级的按编号顺序做。

### 7.1 M1 文本（TrueType/OpenType，自研）

> **状态：已完成（2026-11-25）。** A01–A05 按下表落地，109 个测试全绿；实现与 v1.0 设计的 5 处偏差已由架构师逐项裁定并回写到本表与 §3.1、§4、§9.6、§9.9、§10、§11（裁定记录见表后）。

| 编号 | 任务 | 涉及文件 | 要做的事 | 验收 | 依赖 |
| --- | --- | --- | --- | --- | --- |
| A01 | sfnt 容器解析 | `zl-text/src/sfnt.rs`、`tests/fixtures/tiny.ttf`、`tests/support/tiny_font.rs`、`examples/gen_tiny_fixture.rs` | 解析表目录、`head/hhea/maxp/hmtx/loca/cmap/glyf` 的偏移与长度；校验魔数、`unitsPerEm`、`indexToLocFormat`；TTC 多 face；暴露 `Sfnt { tables, num_glyphs, units_per_em, index_to_loc_format, ascender, descender, line_gap, num_h_metrics }`（后五项是 `glyf`、`truetype`、`cmap` 需要的 `head/hhea` 字段）；字节经 `Arc<[u8]>` 共享，不拷贝 | 单测：对 fixture 断言各表偏移、字形数；截断/坏魔数返回 `Err`；入库夹具与生成器输出逐字节一致 | — |
| A02 | 字形轮廓解码 | `zl-text/src/glyf.rs` | 简单字形（终点标志、坐标、on/off 曲线）与复合字形（偏移、缩放、`MORE_COMPONENTS`）；二次贝塞尔按容差展平为折线 | 单测：一个已知字形展开后的点数与包围盒；复合字形递归深度上限 8 | A01 |
| A03 | 覆盖率光栅化 | `zl-text/src/raster.rs`、`tests/paint_blend.rs` | 扫描线非零绕数填充 → 8 位覆盖度掩码（x 方向解析精确，y 方向 4 行采样），输出按 `PixelSink::blit_mask` 对齐；`dilate_h` 供合成加粗 | 单测：单位正方形 50% 覆盖 → 128；`tests/paint_blend.rs` 与 `zl-paint::Canvas` 合成后的颜色对比（开发期循环依赖，§9.6） | — |
| A04 | cmap 与步进 | `zl-text/src/cmap.rs` | cmap 格式 4 / 12 查找；`hmtx` 步进；缺字回退 `.notdef` | 单测：ASCII 与若干 CJK 码点映射正确 | A01 |
| A05 | `TrueTypeFont` 实现 `TextEngine` | `zl-text/src/truetype.rs`、`src/shape.rs`、`src/lib.rs`、`zl-paint/src/lib.rs`、`zhulong/src/{lib,main}.rs`、`tests/system_fonts.rs` | `TrueTypeFont::from_bytes / from_face / from_file`（TTC 多 face，CFF `OTTO`、WOFF 返回 `Unsupported`）；实现 `metrics/advance/draw`，覆盖 `shape()`（`kern` 格式 0）与 `draw_styled()`（合成加粗 = 掩码水平膨胀 1/24 em，`weight ≥ 600` 视为粗体）；`BitmapFont` 保留；外壳用 `resolve_text_engine`（`--font` 或系统字体候选表）选引擎并注入 `load_file / run_window` | `zhulong render examples/demo.html` 中文不再方框（已达成，`output/demo.png`、`output/cjk.png`）；现有 62 测试通过（v1.0 口径；M1 完成后全仓 109 个）；PNG 基线记录 | A02 A03 A04 |
| A06 | `font-weight` 提前落地（追记） | `zl-css/src/style.rs`、`src/ua.rs`、`zl-paint/src/lib.rs` | 不在 v1.0 的 M1 任务表，但没有它粗体无法端到端演示，工程师随 A05 一并实现：`Style.font_weight`（可继承，初始 400）；解析数字 1–1000 与 `normal/bold/bolder/lighter`（后两者按 CSS Fonts 4 §4.2 相对父元素）；`font` 简写接受字重；UA 规则 `b, strong, h1–h6 { font-weight: bold }`；`paint_fragment` 把字重经 `draw_styled` 传给文本引擎 | 单测 `font_weight_parsing_inheritance_and_shorthand`、UA 规则测试；`output/demo.png` 中 `<b>`、`h1/h2` 为粗体 | A05 |

#### M1 实现偏差裁定（2026-11-25，架构师）

| # | 偏差 | 裁定 | 理由与后续约束 |
| --- | --- | --- | --- |
| 1 | `TextEngine` 多出 `shape()` 与 `draw_styled(sink, text, x, baseline, font_size, color, style: TextStyle)` 两个带默认实现的方法 | **接受，保留 `draw_styled`** | `draw` 的签名没有字重入口，而粗体要端到端演示；两个方法都带默认实现，现有实现与测试用的 recorder 不必改动，`SharedTextEngine = Arc<dyn TextEngine + Send + Sync>` 的注入点（`Kernel::new`、`StyledDocument`、`Document::elevate/ensure_layout`）不受影响。**约定**：绘制一律走 `draw_styled`（`zl-paint` 已如此），`draw` 只是 `TextStyle::NORMAL` 的简写；以后新增的文本样式（斜体、字距等）加进 `TextStyle` 的字段，**不再加第三个带样式的方法**。`advance/metrics/shape` 暂不感知字重，见 R13、N15 |
| 2 | `zl-css` 提前实现 `font-weight`（约 40 行） | **接受，追记为 A06** | 属于 M1 的正式范围。对 M2 无返工：B02 继续在 `style.rs` 的 `longhands!` 表上登记属性，与已有的 `font-weight` 行不冲突；B 系列布局不读字重。合成加粗不改步进的影响记为 R13 |
| 3 | `Sfnt` 多暴露 `index_to_loc_format`、`ascender / descender / line_gap`、`num_h_metrics` | **接受** | 都是 `head/hhea` 里已解析的事实，`glyf`（loca 格式）、`truetype::metrics`、`cmap::hmtx_advance` 要用；它们是 `Sfnt` 的同级模块，字段只读，不值得为五个字段加 getter |
| 4 | `zhulong::load_file`、`run_window` 增加 `text: &dyn TextEngine` 参数 | **接受** | 与「布局与绘制必须用同一个引擎」一致：引擎由 `resolve_text_engine`（`--font` 或系统字体候选表）决定后从外壳注入，而不是在 `Page` 里各自构造。**约定**：函数参数借用的用 `&dyn TextEngine`，长期持有的用 `SharedTextEngine`（`&*shared` 即可传入）；E05/E16 的 CLI 基线从这个签名起算（§2.1） |
| 5 | `zl-text` 的 `[dev-dependencies]` 加 `zl-paint` | **接受，不搬** | A03 的验收要求「与 `zl-paint` 合成的颜色对比」，被测的是 `zl-text` 的掩码经 `Canvas::blit_mask` 后的颜色，测试放在 `zl-text/tests/paint_blend.rs` 最贴近被测物；dev-dependency 不参与传递、不进发布依赖图，`Cargo.lock` 不变。若搬到 `zl-paint` 一侧，测试要么引用 `zl-text` 的内部光栅细节，要么让 `zl-paint` 的测试反过来依赖 `zl-text` 的夹具，都没有更干净。规则写入 §9.6 |

夹具方案（非偏差，知会）：`tests/support/tiny_font.rs` 是零依赖的程序化生成器，按 OpenType 规范逐字节拼出 724 字节、8 个字形的 `tests/fixtures/tiny.ttf`（带孔的 `.notdef`、二次曲线、复合字形的偏移/缩放/两层嵌套/点匹配，`kern` A V = −150），不含任何第三方字体数据；`tests/fixture.rs` 断言入库夹具与生成器输出一致。约定写入 §9.9。

### 7.2 M2 布局

> **状态：B01–B08、B10、B11 已完成；B09 按指令延后（本轮范围外）；B12 为 v1.2 追记的最小浏览器外壳，已完成。** 工程师交付 `979b0e7`（214 测试）→ QA 复核发现 10 条源码缺陷（独立测试 67 例）→ 工程师修复于 `5f55ebf`（281 测试）→ QA 攻出 2 条（列向 flex 主轴尺寸取错、多层外边距合并后文档高度不足）→ 修复于 `449602c` → QA 定向验证 ROUTE NoOne、用例入库 `89d67f0`：**339 个测试 / 0 失败 / 1 忽略**。`状态` 列为 v1.2 新增；实现与 v1.1 设计的偏差已由架构师逐项裁定（裁定记录见表后 §7.2「M2 实现偏差裁定」，共 11 项，第 11 项为 QA 复核后追加）。

| 编号 | 任务 | 涉及文件 | 要做的事 | 验收 | 依赖 | 状态 |
| --- | --- | --- | --- | --- | --- | --- |
| B01 | 外边距合并 | `zl-layout/src/margin.rs`、`src/lib.rs` | 相邻块级盒子垂直外边距合并；父/首尾子合并；`height:auto` 容器；负外边距 | 单测：兄弟 16+16 → 16；父子合并；`inline-block` 不合并。更新现有测试里「尚不合并」的断言 | — | 已完成 |
| B02 | 定位类属性解析 | `zl-css/src/position.rs`、`src/style.rs`、`src/lib.rs` | `position`、四边偏移、`z-index`、`vertical-align`、`visibility` 进入 `Style`；`longhands!` 表登记 | 单测：解析与继承性 | — | 已完成 |
| B03 | 相对/绝对/固定定位 | `zl-layout/src/positioned.rs`、`src/lib.rs` | 包含块判定（最近 `position != static` 的祖先 / 初始包含块 = 视口）；`relative` 偏移；`absolute/fixed` 脱流；绘制顺序按 `z-index` 再按树序 | 单测：绝对定位盒子不影响兄弟高度；固定定位以视口为包含块；PNG 基线新增一例 | B02 | 已完成 |
| B04 | 浮动 | `zl-layout/src/float.rs` | `float: left/right` 脱流、行盒绕排、`clear` | 单测：文字绕排位置；`clear: both` 后盒子落到浮动之下 | B01 | 已完成（行首区间近似，见裁定 7） |
| B05 | flex 属性解析 | `zl-css/src/flex.rs`、`src/style.rs` | `Display::Flex`；`flex-direction/flex-wrap/flex-grow/flex-shrink/flex-basis/justify-content/align-items/gap` | 单测：解析；`display: flex` 不再映射到 `Block` | B02 | 已完成（reverse 仅解析，见裁定 4） |
| B06 | 单轴 flex 布局 | `zl-layout/src/flex.rs` | row/column，`nowrap` 与 `wrap`，剩余空间按 grow 分配、`align-items`、`gap` | 单测：三盒子等分；`space-between`；wrap 换行 | B05 B01 | 已完成（限制见裁定 4） |
| B07 | 溢出与滚动容器（P1） | `zl-layout/src/overflow.rs`、`zl-paint/src/lib.rs`（原设计 `zl-paint/src/region.rs` 未新建） | `overflow: auto/hidden/scroll` 裁剪（`Fragment.clip: Option<Rect>`），`Page::hit_test` 跳过被裁剪区域；滚动条先画占位矩形 | 单测：裁剪区域不命中；PNG 基线 | B03 | 已完成（仅占位+裁剪+窗口页面滚动，见裁定 3） |
| B08 | 小属性补齐 | `zl-layout/src/lib.rs`、`zl-css/src/ua.rs` | `vertical-align: top/middle/baseline/bottom` 作用于 `inline-block`；`<button>` 的 UA 样式 | 单测：两个不同高度的 `inline-block` 顶对齐；`examples/demo.html` 的 `.column` 两列顶对齐（M0 起右列下沉，B10 基线据此更新） | B02 | 已完成（button 无 `text-align:center`，见裁定 5） |
| B09 | 表格布局（P2，可延后） | `zl-layout/src/table.rs`（本轮未创建） | `table/tr/td` 列宽均分、`th` 加粗居中；`rowspan/colspan` 占位 | 单测 + PNG 基线 | B01 | **本轮延后（裁定 1，排期见 N16）** |
| B10 | 渲染回归基线 | `zhulong/tests/render_regression.rs`、`tests/snapshots/*.png` | 对 `examples/*.html` 与新增 6 个页面渲染整页 PNG，与基线逐字节比较；`UPDATE_SNAPSHOTS=1` 更新 | `cargo test -p zhulong` 通过；任何布局改动触碰基线必须显式更新 | A05 B11 | 已完成（夹具字体口径，见裁定 6） |
| B11 | 断行机会修正 | `zl-layout/src/lib.rs`（`split_text`、`lines`） | M0 既有行为（v1.0 漏列）：断行器把每个「词」都当作断行机会，相邻行内元素的文本之间没有空白时也会断开。改为：只在可折叠空白处与 CJK 字符之间断行；ASCII 标点 `,.;:!?)]}` 不出现在行首、`([{` 不出现在行尾（并入 `no_break_before / no_break_after`）；行首不保留空格 | 单测：`<span>rgb()</span>, <span>hsl()</span>` 在列宽刚好卡在 `rgb()` 之后时，逗号留在上一行（M0 起 `demo.html` 右列出现「, hsl()」另起一行）；`a,<b>b</b>` 不在逗号后断开；行首无空格 | — | 已完成 |
| B12 | 最小浏览器外壳（v1.2 追记） | `zhulong/src/lib.rs`、`src/main.rs`、`zl-platform/src/{lib,win32,stub}.rs`、`zhulong/tests/browser_shell.rs`、`examples/index.html`、`examples/m2-*.html` | `zhulong open` 省略文件名默认打开 `examples/index.html`；工具栏高 48（后退/前进/刷新/首页 + 地址栏）；内容视口高 = 窗口高 − 48；历史栈上限 100；快捷键 Alt+←/→、F5、Alt+Home、Esc；`Key` 新增四枚举、`win32.rs` 用 `GetKeyState(VK_MENU)` 翻译；`BrowserShell` 与 `shell_canvas()`（窗口与截图共用合成） | `tests/browser_shell.rs`：视口扣工具栏、历史导航、快捷键、按钮命中、截图复用；`WRITE_BROWSER_SHOT=1` 产出 `output/browser.png` | A05 B08 B10 B11 | 已完成 |

#### M2 实现偏差裁定（2026-11-26，架构师）

逐项核对工程师 `979b0e7` 交付与源码后的裁定；「满足/不满足」均按 v1.1 各任务**原验收文字**口径判定，不事后加码。第 1–7 项核对 `979b0e7`；第 11 项为 QA 复核（67 例）发现缺陷、工程师以 `5f55ebf` 修复后追加的取舍裁定（团队内部编号第 8–10 项对应 QA 报出的源码缺陷修复，非设计偏差、不单列于此，其中结构性约定见 §9.10）。

| # | 偏差 / 报告点 | 裁定 | 理由与后续约束 |
| --- | --- | --- | --- |
| 1 | B09 表格按指令延后，README 已说明，`table.rs` 未创建 | **接受，本轮范围外** | B09 原优先级即 P2「可延后」，且不阻塞 M2 其余任务：依赖图里 B09 无下游任务，G05 的表格语义提取走 DOM 启发式、不依赖布局表格。README「限制」段与 §4、§7.10 已标注。排期建议见 N16；在补齐前 `table/tr/td` 按普通块级显示、`rowspan/colspan` 不生效属预期 |
| 2 | 保留 `layout(dom, styles, width, text)`（视口高默认 600），新增 `layout_viewport(...)` | **接受，写入接口约定** | 已核对 `zl-layout/src/lib.rs:1058–1063`：旧签名是 `layout_viewport(..., 600.0, ...)` 的薄封装，M1 调用方零改动；`Page::relayout` 用真实视口高调新签名，固定定位/vh 才正确。约定写入 §5.5(1)：新代码一律用 `layout_viewport`，薄封装只为兼容 |
| 3 | `overflow:auto/scroll` 只画滚动条占位与裁剪，不提供拖动/容器内独立滚动；页面级滚动由窗口负责 | **满足 B07 原验收，不计偏差；限制记为风险 R14** | B07 原验收只要求「裁剪（`Fragment.clip`）+ `Page::hit_test` 跳过被裁剪区域 + 滚动条先画占位矩形」，**未要求拖动或容器内独立滚动**；三项均已核对落地（`zl-layout/src/overflow.rs`、`zl-paint/src/lib.rs`、`zl-engine/src/lib.rs::hit`）。页面级滚动由 `BrowserShell::wheel/key` 经 `Page::clamp_scroll` 承担，符合设计。用户预期落差（误以为能拖容器内滚动条）写入 R14；是否补真正滚动容器见 N16 |
| 4 | flex 的 `row-reverse/column-reverse/wrap-reverse` 已解析但布局按正向；`align-self` 未实现 | **接受为已知限制，满足 B06 原验收；记为风险 R15** | B06 原验收只有 row/column、nowrap/wrap、grow、`align-items`、gap，未列 reverse 与 align-self，故按验收为完成。已核对 `zl-css/src/flex.rs` 解析三个 reverse 值、`zl-layout/src/flex.rs` 按 `is_row()` 正向排布且交叉轴只读 `style.align_items`。建议：与 B09 同批在「M2 补齐窗口」处理（reverse 只需反转行内顺序/交叉轴起点，align-self 在交叉轴分支按 item 覆盖，量级小），不新增任务编号、作为 B06 尾部工作；不阻塞 M3，排期见 N16 |
| 5 | UA 的 `<button>` 未设 `text-align:center`，去掉后宽度 = 内容+padding+border | **接受 M2 取舍（有条件）；记为风险 R16、待明确 N17** | 已核对 `zl-css/src/ua.rs`：button 规则无 `text-align`；`intrinsic_width()`（`zl-layout/src/lib.rs:732`）用子片段 `rect.right()` 减内容区左边界来估固有宽，`lines()` 的 `TextAlign::Center` 会先把文字右移 `(available - line_width)/2`，若 button 居中，shrink-to-fit 会按「居中后的位置」估算而把按钮拉宽——工程师的判断成立。对 `width:auto` 的按钮，居中与左对齐的视觉宽度相同（居中只在盒宽 > 内容时有意义），故 M2 去掉 center 无可见损失。**约定**：后续修正 `intrinsic_width` 为「按 `TextAlign::Start` 口径测量」后，恢复 button 的 `text-align:center`（贴近 CSS/浏览器默认），时机见 N17 |
| 6 | 渲染基线用仓库内程序化夹具字体（中文是方框）；`output/browser.png` 与人工渲染用系统 simhei（中文正常） | **接受，写入测试约定** | 两类产物用途不同、不矛盾：回归基线要求跨机器逐字节一致，必须用入库的 `tests/fixtures/tiny.ttf`（§9.9）；人工展示/截图追求可读中文，用系统字体。约定写入 §9.9：快照只在夹具字体下比字节，CJK 字形正确性由 `zl-text` 的系统字体测试覆盖（环境不满足则跳过），不靠 PNG 基线。记为已知限制 R17 |
| 7 | 浮动绕排为可用近似：按行首的浮动重叠区间收窄整行，不做逐行盒的精确高度迭代 | **接受为已知取舍，记为风险 R18** | 已核对 `zl-layout/src/float.rs::insets` 与 `lib.rs::lines`：`line_ready` 时在行首按 `strut_height` 取一次左右内缩并收窄整行，不在每个行内盒处按浮动实际底边迭代。对 M2 展示页与常见左图右文足够；复杂「同一行内浮动高度不一 + 多行混排」可能比规范多留白。近似口径与后续迭代触发条件写入 R18 |
| 11 | 浮动子盒撑高父容器高度：M2 采用 clearfix 式默认（父高 = 浮动高度），不按 CSS 2.1 非 BFC 的 0 高度；QA 测试名 `qa_float_expands_parent_height_by_m2_clearfix_default` | **接受为已知取舍，记为风险 R19（独立于 R18 的绕排近似）** | 已核对 `crates/zl-layout/tests/qa_m2.rs` 的 `qa_float_expands_parent_height_by_m2_clearfix_default`：断言 `p` 的 `rect.height == 50.0`（浮动高度），注释写明「M2 采用 clearfix 式默认」。这与 CSS 2.1 中「普通流父块不包含浮动后代、高度为 0」不同，但对以「所见即所得地展示本地页」为目标的 M2 外壳更直观，也避免父容器塌陷导致的重叠。**约定**：M2 及其后直到引入 BFC 概念之前，浮动撑高父容器按此默认；若将来要贴近规范，需先定义哪些父盒建立 BFC，并同步更新 B10 快照与这条 QA 断言（口径变化见 R19） |

### 7.3 M3 网络 + 网络上下文 v1

| 编号 | 任务 | 涉及文件 | 要做的事 | 验收 | 依赖 |
| --- | --- | --- | --- | --- | --- |
| C01 | inflate 解码 | `zl-inflate/src/lib.rs`、`src/huffman.rs`、`src/gzip.rs`、`tests/vectors.rs` | 存储/固定/动态块、`max_out` 解压炸弹上限、gzip 头与尾部校验（Adler-32 实现拷贝自 `zl-paint::adler32` 并注明） | RFC 1951 向量往返；`max_out` 超限返回 `Err` | — |
| C02 | URL 解析 | `zl-net/src/url.rs` | WHATWG 子集：scheme/authority/path/query/fragment，相对解析，百分号编码/解码；非 ASCII 主机名 v1 拒绝 | 单测 30 条（相对/绝对/`..`/默认端口） | — |
| C03 | MIME 与字符集 | `zl-net/src/mime.rs`、`src/charset.rs`、`src/headers.rs` | `Content-Type` 解析；UTF-8（容错）/UTF-16 BOM/windows-1252 解码；头部折叠与大小写 | 单测 | — |
| C04 | HTTP/1.1 客户端 | `zl-net/src/http.rs`、`tests/http_server.rs` | `std::net::TcpStream`：请求行/头、`Content-Length` 与 `chunked`、状态码、`Content-Encoding: gzip/deflate`、每请求新建连接；DNS 经 `ToSocketAddrs`；测试用 `TcpListener` 起本地服务器 | 对本地服务器 GET/POST/chunked/gzip 通过；超时与拒绝连接返回 `NetError` | C01 C02 C03 |
| C05 | Cookie 解析与生成 | `zl-net/src/cookie.rs` | `Set-Cookie` 全部属性、`Cookie:` 头生成、domain/path/secure 匹配规则（纯函数） | 单测覆盖过期/HttpOnly/SameSite/非法丢弃 | C02 |
| C06 | 主体身份 | `zl-principal/src/lib.rs` | `PrincipalId(u32)`、`PrincipalKind`、`Principal`、单调分配器 | 单测：id 不重复 | — |
| C07 | Cookie 与缓存存储 | `zl-netctx/src/store.rs` | `CookieStore`（键含 partition）、`CacheStore`（字节上限、`no-store/no-cache` 不缓存）、`HstsStore` | 单测：两份 store 互不可见；过期清理 | C05 |
| C08 | `NetworkContext` | `zl-netctx/src/context.rs`、`src/log.rs` | `request()` 组合 jar → cache → `zl_net::http` → 回写；`ClientIdentity`、`ContextPolicy`、`epoch`、`clear()`；`NetEventLog` | 集成测试：经上下文请求本地服务器两次，第二次带 Cookie；`clear()` 后不带（N-A5） | C04 C07 C06 |
| C09 | 注册表与绑定策略 | `zl-netctx/src/registry.rs`、`tests/isolation.rs` | 创建/销毁（清存储 + tombstone）/克隆；`check_bind`：同主体 OK、AI 绑定人的 → `NeedsApproval`、程序默认 `Deny`；AI 创建 Task 时默认分配全新上下文（依赖 Q10） | N-A1/N-A2 测试；销毁后 `get` 返回 `None`；跨主体绑定被拒 | C08 |
| C10 | 内核雏形与文档加载器 | `zl-kernel/src/lib.rs`、`src/kernel.rs`、`src/loader.rs`；`zhulong/src/lib.rs`、`src/main.rs` | `Kernel` 骨架（时钟、主体表、上下文表）；`DocumentLoader::load(ctx, url) -> LoadedDocument{bytes, final_url, content_type}` 支持 `file://` 与 `http://`；`open` 接受 URL | `zhulong open http://127.0.0.1:PORT/` 对本地测试服务器可渲染；点击 `http` 链接可导航；现有命令输出不变 | C09 C03 |
| C11 | TLS（需批准，N4） | `zl-net/src/tls.rs`、`Cargo.toml` | 方案 A：`rustls` + `ring` 作为可选特性；方案 B：SChannel 经 `win32.rs`。**用户批准前不启动** | `https://` 站点可打开 | C10 + 用户批准 |

### 7.4 M4 增量

| 编号 | 任务 | 涉及文件 | 要做的事 | 验收 | 依赖 |
| --- | --- | --- | --- | --- | --- |
| D01 | DOM 脏集 | `zl-dom/src/dirty.rs`、`src/lib.rs` | `Dom::revision()`；`Dom::diff(&Dom) -> DomEdit{added, removed, text_changed, attr_changed}`（保守：结构变化标记父子树） | 单测：插入/删除/改文本/改属性各产生预期脏集 | — |
| D02 | 增量样式 | `zl-css/src/style.rs` | `compute_styles_dirty(dom, prev, dirty) -> StyleTree`：只重算脏节点及后代；含祖先选择器的规则触发保守重算 | 对每个 CSS 单测页：增量结果与全量结果逐节点相等 | D01 |
| D03 | 增量布局 | `zl-layout/src/incremental.rs` | `layout_incremental(prev, dom, styles, dirty, width, text) -> LayoutTree`：未脏子树复用片段并平移 | 增量结果 `dump()` 与全量一致（用 B10 的页面集） | D02 B10 |
| D04 | 增量绘制 | `zl-paint/src/region.rs`、`zl-engine/src/lib.rs` | `Page::relayout_dirty(text) -> Rect`；`paint_tree_region` 只重绘脏区；`set_scroll` 平移画布 + 只画露出区域 | 像素一致：增量后的画布 == 全量重绘画布 | D03 |

### 7.5 M5 任务内核

关键签名见 §5.1。

| 编号 | 任务 | 涉及文件 | 要做的事 | 验收 | 依赖 |
| --- | --- | --- | --- | --- | --- |
| E01 | JSON 编解码 | `zl-json/src/{lib,value,parse,write}.rs`、`tests/conformance.rs` | `Value`（`Int(i64)`/`Float(f64)` 分开、对象保插入序）；解析深度上限 128、代理对、转义；写出最短往返表示 | RFC 8259 正反例通过；同一输入两次写出字节相同 | — |
| E02 | ID 与配额类型 | `zl-task/src/{lib,id,budget}.rs` | `TaskId(u64)`、`DocId(u32)`、`ApprovalId(u64)`；`Budget`、`Usage`、`QuotaKind`、`Usage::exceeded()` | 单测：每项配额各自触发 | E01 |
| E03 | 状态机 | `zl-task/src/state.rs` | `TaskState`、`Trigger`、`transition()`；非法转移返回 `InvalidTransition{from, trigger}` | PRD §4.3 状态图**每条边**一个测试，非法边至少 8 个反例（T-01） | E02 |
| E04 | `Task` 模型 | `zl-task/src/task.rs` | 全部字段；`attach_document` 受 `max_documents`；`apply()` 写时间线；`switch_mode` 仅步边界 | 单测：文档数超限被拒；步中切模式被拒；状态改变必有时间线条目 | E03 |
| E05 | `StyledDocument` 拆分 | `zl-engine/src/styled.rs`、`src/lib.rs`、`src/paint.rs` | §2.1 的全部改造；`Page` 公开接口不变 | 现有 109 测试通过；`zhulong` 四条命令输出基线一致 | — |
| E06 | 步与动作 | `zl-task/src/{level,action,step}.rs` | `Mode`、`RenderLevel`、`Action`、`Step`、`StepEvent`、`ExtractTemplate` 的最小定义（M7 补全） | 单测：动作分类（R-L1-b/e） | E04 |
| E07 | 时间线与导出 | `zl-task/src/{timeline,export}.rs` | `Timeline`、`TimelineEvent`、`Artifact`（`Arc` 持有 Dom/StyleTree/LayoutTree/Canvas/Json）；`export_task()` 产出 `manifest.json` + `artifacts/*` | T-03：导出包含 DOM/样式/布局/帧（若产生）、事件、资源用量；冻结时钟下两次导出字节一致 | E04 E01 |
| E08 | 权限矩阵 | `zl-principal/src/policy.rs` | `Capability`、`Grant`、`Decision`、`decide()` 覆盖 PRD §4.4 表每一行 | P-01：每条规则一个测试（含 AI 不得为自己加配额、跨主体不可见） | E06 C06 |
| E09 | 审批流 | `zl-principal/src/approval.rs` | `ApprovalRequest`、`ApprovalLog::request/decide`、`verify_approval` | P-02：无记录执行 → `Denied`；拒绝后不可执行；记录含审批人与时间 | E08 |
| E10 | `Document`（可跳过布局） | `zl-task/src/document.rs` | `elevate/ensure_layout/demote/geometry`；`LevelChange` | 单测：Semantic 新建文档 `layout == None`；`ensure_layout` 后 `Some`；`demote` 返回布局产物且随后 `None` | E05 E06 E07 |
| E11 | 就绪队列 | `zl-sched/src/queue.rs` | `ReadyQueue`：`(priority desc, submitted_seq asc)`；`max_concurrent`；不抢占 | S-A4：高优先级先出；同优先级按提交序；运行中任务不受影响 | E04 |
| E12 | 配额计量（平台） | `zl-platform/src/quota.rs`、`src/win32.rs`、`src/stub.rs`、`zl-sched/src/quota.rs` | §2.3：`thread_cpu_time`、`process_memory`、`JobObject`、`entropy`；`ResourceMeter`、`QuotaGuard::checkpoint` | 非 Windows 下 `None` 退化路径有测试；Windows 下 `thread_cpu_time` 在忙循环后单调增加 | E02 |
| E13 | 步执行器 | `zl-sched/src/runner.rs` | `execute_step`：每个阶段后 `checkpoint`；超限 → `Fail(Quota(kind))` 并写时间线；调度决策写时间线 | S-A2（M5 范围）：墙钟/CPU 超限的 Task 在 1 秒内进入 `Failed`，同时另一个 Task 输出一致 | E11 E12 E10 |
| E14 | `Kernel` 与 Headless 模式 | `zl-kernel/src/{kernel,loader,headless,events}.rs` | §5.1 的 `Kernel` API；`run_step` 内部按模式：Headless 始终 `ensure_layout`、按需 `paint`；默认模式按主体（依赖 Q11） | M-04：同一页面 Headless 画布与 GUI `Page::paint` 画布逐像素一致；S-A5 | E13 C10 E08 E09 |
| E15 | 多窗口 | `zl-platform/src/window_set.rs`、`zhulong/tests/headless_parity.rs` | `WindowSet::poll_any()`；GUI 窗口用 `read_pixel` 抽样对比 Headless 画布（依赖 N9：比较 Canvas 而非屏幕） | 测试通过（需要桌面会话，`--ignored`） | E14 |
| E16 | CLI `task` 子命令 | `zhulong/src/task_cmd.rs`、`src/main.rs`、`tests/cli_compat.rs` | `task create/list/show/cancel/export/run`；`open` 不变；`dom` 改走 L0 路径 | 现有 `render/open/dom/layout` 输出基线一致（T-02）；`task export` 产物结构见 E07 | E14 E07 |
| E17 | 任务中心最小版 | `zl-taskcenter/src/{lib,view,html,actions,app}.rs`、`zhulong/src/taskcenter_app.rs`、`tests/snapshot.rs` | §2.8：HTML 生成只用块级 + `inline-block` + `vertical-align`；`data-action` 命中映射；行内批准按钮；`zhulong taskcenter` 命令 | G-01 四条验收（语义面板/升级记录在 M7 前为空态）；行内批准生效；PNG 基线 | E16 E09 A05 B08 E15 |
| E18 | 模式切换 | `zl-kernel/src/kernel.rs`、`zl-task/src/task.rs` | `switch_mode` 规则表（PRD §5.4）：人可切；AI/程序需策略；仅步边界 | M-03：切换不改状态、写时间线、DOM 快照逐字节一致 | E14 E10 |

### 7.6 M6 脚本（独立进程 + 自研 IPC + 自研绑定）

关键签名见 §5.3。

| 编号 | 任务 | 涉及文件 | 要做的事 | 验收 | 依赖 |
| --- | --- | --- | --- | --- | --- |
| F01 | 帧编解码 | `zl-ipc/src/frame.rs`、`tests/roundtrip.rs` | §2.4 的 12 字节头；`MAX_PAYLOAD`；错位检测 | 往返测试；超限/截断/版本不符的错误码 | E01 |
| F02 | 消息类型 | `zl-ipc/src/msg.rs` | `MessageKind` 显式编号表、`Request/Response/Notification`、`ErrorCode` 表、JSON 序列化忽略未知键 | 测试：未知 `kind` 返回 `VersionMismatch` 且连接不断开 | F01 |
| F03 | 传输层 | `zl-ipc/src/transport.rs` | `Transport` trait、`PipeTransport`、`TcpTransport`、握手 `Hello/HelloAck` | 用 `std::process::Command` 起一个 echo 测试子进程完成握手与往返 | F02 |
| F04 | 端点 | `zl-ipc/src/endpoint.rs` | 读线程、`Pending` 关联、`recv_timeout`、`pump(handler, timeout)`、连接关闭回调 | 测试：并发 10 条请求各自拿到对应响应；超时返回 `Timeout` | F03 |
| F05 | `JsEngine` trait | `zl-js/src/{lib,value,engine}.rs` | §2.9 的全部类型；`FakeEngine`（测试用） | 单测用 `FakeEngine` 验证 trait 可实现 | F02 |
| F06 | Boa 适配器（需批准） | `zl-js-boa/src/{lib,engine,handles,convert}.rs`、`tests/smoke.rs`、根 `Cargo.toml` | 句柄表、GC 根、`define_class/wrap/unwrap`；`set_interrupt` 为可选能力（先确认 Boa 0.22 有无循环边界钩子，有则覆盖、无则保持空实现）；`cargo tree` 核实依赖树并记录 | 冒烟：ES2020 子集脚本通过；`examples/` 脚本可执行；**用示例页量一次脚本执行耗时并记录为基线（见 R3）**；终止不在此验收（由 F13 的 Job Object 测试覆盖） | F05 + 用户批准 |
| F07 | 绑定元数据表 | `zl-webapi/src/{meta,registry}.rs`、`tests/registry.rs` | `bindings!` 宏、`dispatch`、三道防线（§2.2） | 完整性测试通过；PRD R-L1-a 名单双向比对通过 | F05 |
| F08 | DOM 绑定 | `zl-webapi/src/dom.rs` | `Node/Element/Document/NodeList` 包装（`ObjectHandle` + `native = (doc, NodeId)`）；读写属性、`querySelector`（复用 `zl-css` 选择器，经 IPC 在内核执行）、`classList`、增删节点经 `Dom_*` 请求（v1：**每次访问一次 IPC 往返**，见 N7） | 测试：脚本插入节点后内核 `Document.revision` 增加；`querySelector` 返回可用包装 | F07 F04 E10 |
| F09 | 几何绑定 | `zl-webapi/src/geometry.rs` | R-L1-a 名单全部 API；`Host.LayoutQuery`；`deny` 策略零尺寸 | 每个几何 API 一条测试断言内核侧出现 `StepEvent::LayoutDependency` | F08 |
| F10 | 事件与定时器 | `zl-webapi/src/{events,timer}.rs` | 监听器表；内核 `Event_Dispatch` → 同步执行监听器 → 返回；`setTimeout/setInterval` 队列与 `Timer_Now` 对齐（冻结时钟下可复现） | 测试：点击触发 `click` 监听器；冻结时钟下 `setTimeout` 顺序确定 | F08 |
| F11 | `fetch` 与导航 | `zl-webapi/src/{fetch,navigation}.rs` | `fetch` 经 `Net_Fetch` 走 `NetworkContext`（计流量、受隔离）；`location.href` 赋值 → `Navigate`（`SideEffect(Navigate)`）；`history` 基础 | 测试：`fetch` 带上上下文 Cookie；N-A1 对脚本同样成立 | F08 C09 |
| F12 | 脚本进程 | `zl-scripthost/src/{main,session}.rs`、`Cargo.toml` | bin `zhulong-script`：读环境里的连接参数 → 握手 → 装引擎 + 绑定 → 处理 `Script_Eval/Call/Event_Dispatch`；`--engine boa\|fake` | 进程可独立启动并由测试驱动完成一次 `eval` | F09 F10 F11 |
| F13 | 内核脚本宿主 | `zl-kernel/src/script_host.rs` | 每 Task 一个 `ScriptSession`：`JobObject::spawn` 带 Task 配额（`JOB_TIME`）+ 墙钟截止 → `TerminateJobObject`；`ScriptDispatcher: Handler` 处理 `Dom_*/Net_*/Host_LayoutQuery/Timer_*`；`LayoutDependency` → `render_need`（M7 前直接 `ensure_layout` 并记事件） | 测试：脚本死循环 → 1 秒内被 `TerminateJobObject`，Task `Failed(Quota)`，GUI 线程仍在运行；脚本崩溃 → 文档标 `script_crashed`，内核不退出 | F12 E12 E14 |
| F14 | 内核事件循环 | `zl-kernel/src/loop.rs`、`zl-platform/src/win32.rs`、`src/stub.rs` | `Kernel::pump`：窗口 `wait_event(timeout)` + `Endpoint::pump` + 定时器 + 就绪任务；布局期间窗口不卡死（阶段线程池 + 等待） | 人工验收脚本：脚本跑 2 秒期间窗口可拖动；单测：循环一圈耗时统计 | F13 E15 |
| F15 | 页面脚本接入 | `zhulong/src/lib.rs`、`zl-html/src/scripts.rs`、`examples/script.html` | `run_window` 创建 Kernel/Task（GUI 模式）→ 解析后执行 `<script>`（v1：全部解析完按序执行，`defer` 同义，`async` 忽略）；`open --no-js` 关闭 | 示例页脚本修改 DOM 后窗口更新；`cargo test -p zhulong` 通过 | F14 |

### 7.7 M7 语义

关键签名见 §5.4。

| 编号 | 任务 | 涉及文件 | 要做的事 | 验收 | 依赖 |
| --- | --- | --- | --- | --- | --- |
| G01 | 快照结构与定位 | `zl-semantic/src/{snapshot,locator}.rs`、`SCHEMA.md`、`zl-dom/src/path.rs` | `SemanticSnapshot` v1、`NodeLocator`、`node_path/resolve_path`、`to_json()` | K-01：字段完整；测试从 `SCHEMA.md` 表格生成并校验结构一致 | E07 F15 |
| G02 | 标题、landmark、大纲 | `zl-semantic/src/extract/{mod,title_landmarks}.rs`、`tests/fixtures/*.html` | 规则见 §2.6 | 5 个夹具页断言结果 | G01 |
| G03 | 正文块 | `zl-semantic/src/extract/blocks.rs` | 密度启发式、剔除隐藏/导航区域（`display:none`、`visibility:hidden`） | 夹具：导航与页脚不被当正文；隐藏元素不出现 | G02 B02 |
| G04 | 链接、表单、图片 | `zl-semantic/src/extract/links_forms.rs` | URL 绝对化、同源、`rel`；label 关联三种方式；字段类型 | 夹具断言 | G02 C02 |
| G05 | 表格 | `zl-semantic/src/extract/tables.rs` | 表头识别启发式 | 夹具断言 | G02 |
| G06 | 模板提取 | `zl-semantic/src/extract/template.rs`、`zl-css/src/selector.rs`（公开 `parse_selector`） | `ExtractTemplate`：选择器字段、属性/文本取值、`requires_geometry` 传播（字段 → 模板） | 测试：带几何字段的模板在无布局时返回 `ExtractError::NeedsLayout` | G04 |
| G07 | `render_need` 规则引擎 | `zl-task/src/render_need.rs` | §5.1 签名；R-L1-a~e、R-L2-a~c；`Auto/Deny`；连续升级计数与建议事件；步末降级判定 | **每条规则一个正例 + 一个反例**（M-02）；不触发任何规则的页面的阶段导出中没有布局/帧（M-01） | E06 F07 G06 |
| G08 | Semantic 执行器 | `zl-kernel/src/semantic.rs` | 步前 `render_need` → `elevate` → 执行 → 导出后 `demote`；脚本 `LayoutDependency` 接入；升级后的行为与 Headless 一致 | PRD §5.3 验收全部通过；升级记录含级别/原因码/触发者/耗时 | G07 E14 F13 |
| G09 | 人机接管 | `zl-kernel/src/takeover.rs`、`zl-taskcenter/src/actions.rs` | 「在窗口中打开」：Semantic → GUI（升模式不改状态）；`WaitingForInput` 时由人决定是否打开 | G-02：接管后模式为 GUI，状态不变，DOM 快照一致 | E18 E17 G08 |
| G10 | `LanguageModel` trait 与闸门 | `zl-semantic/src/model.rs`、`src/model/gate.rs` | trait、`ModelRequest/Response`、`NoModel`、`ModelGate`（三个调用点、预算、时间线 `ModelCall`、不可信内容分隔） | 测试：`NoModel` 下三处调用点不产生请求；`FakeModel` 下时间线有 `ModelCall` | G03 |
| G11 | 远端模型客户端 | `zl-semantic/src/model/remote.rs` | OpenAI 兼容 `/chat/completions` 经 `zl-net`（HTTPS 需 C11）；`zhulong model test` 冒烟 | 对本地 mock 服务器完成一次调用 | G10 C04（C11 用于 HTTPS） |
| G12 | 知识库记录与 schema | `zl-kb/src/{record,schema}.rs` | `Record`、`Source`、`Schema`、`validate()` | K-A5：字段缺失/类型不符被拒并给出原因 | E01 E08 |
| G13 | 追加式存储与索引 | `zl-kb/src/{store,index}.rs`、`tests/recovery.rs` | 数据目录 `<数据根>/kb/<主体>/<命名空间>.jsonl`（见 N6）；每行一条记录；`update/delete` 以追加 tombstone 实现；启动重建索引；损坏行跳过并计数 | 测试：写入 1 万条后重开索引一致；截断文件末尾半行后重开仍可用 | G12 |
| G14 | 查询、鉴权、导出 | `zl-kb/src/query.rs` | 插入 / 条件查询 / 更新 / 删除 / 全量导出；命名空间 = `(PrincipalId, name)`；`authorize(principal, ns)`；保留策略 | K-A3、K-A4（跨主体读写被拒）、K-A6 | G13 E08 |
| G15 | 语义结果入面板与知识库 | `zl-kernel/src/kb_bridge.rs`、`zl-taskcenter/src/{view,html}.rs`、`zhulong/src/kb_cmd.rs` | 快照 → 记录（带来源）→ 知识库；任务中心语义面板按 schema 分组、可展开来源节点；`zhulong kb query/export` | 任务中心显示最新快照全部分组；每条记录可回溯到快照与节点（K-A2） | G14 G08 E17 |

### 7.8 M8 扩展

| 编号 | 任务 | 涉及文件 | 要做的事 | 验收 | 依赖 |
| --- | --- | --- | --- | --- | --- |
| H01 | 本地 API 方法表 | `zl-api/src/{methods,dispatch,errors}.rs`、`tests/cli_parity.rs` | 方法表（宏防漏标：名称、参数、`effect`、`caps`）；`dispatch(kernel, principal, method, params)`；错误码文档 | E-A4：每个操作有文档与错误码；CLI 命令与 API 等价测试 | E16 G15 |
| H02 | 令牌 | `zl-api/src/tokens.rs`、`zl-principal/src/token.rs` | 令牌 = 随机 32 字节（`zl_platform::entropy`，见 N5）+ 作用域；映射到 `Principal(Program)` | 测试：无作用域的调用被拒 | H01 E12 |
| H03 | 本地 API 服务 | `zl-api/src/local_server.rs`、`zhulong/src/api_cmd.rs` | stdio JSON Lines 模式与 TCP localhost 模式，复用 `zl-ipc` 传输；`zhulong api --port` | 测试：经 TCP 调用 `task.create` 成功 | H02 F03 |
| H04 | MCP 服务 | `zl-mcp/src/{jsonrpc,server,tools,main}.rs` | JSON-RPC 2.0 over stdio；`tools/list` 从 `zl-api` 方法表生成；调用经 `zl-api` | E-A5：工具清单可枚举，`snapshot` 返回与 API 导出一致；E-A6：副作用动作走审批流 | H03 |
| H05 | Wasm 组件（需批准 `wasmi`） | `zl-wasm/src/{lib,host,component,meter}.rs` | 加载组件、提取器接口 `extract(dom_json) -> records_json`、宿主接口白名单、CPU/内存经 `ResourceMeter` 计入 Task | E-A1：输出并入 `extras` 并标注来源；E-A2：未授权宿主调用被拒并写时间线；E-A3 | G15 E12 + 用户批准 |
| H06 | 网络上下文完整功能 | `zl-netctx/src/{context,registry,log}.rs`、`zl-principal/src/approval.rs` | 克隆、导出/导入（导出需人确认事件）、分区策略生效到 `CookieStore` 键、事件日志导出 | N-A3、N-A4、N-A6 | C09 E09 |
| H07 | 知识库 schema 冲突处理 | `zl-kb/src/{schema,store}.rs` | 同名 schema 版本不同 → 拒绝并提示迁移；提供 `migrate(schema, from, to)` 钩子 | K-A3 补充测试 | G14 |

### 7.9 M9 云端与分布式

| 编号 | 任务 | 涉及文件 | 要做什么 | 验收 | 依赖 |
| --- | --- | --- | --- | --- | --- |
| I01 | 节点注册表 | `zl-node/src/registry.rs` | 手动注册（地址、版本、能力）、心跳 `Ping/Pong`、状态 | 测试：注册/失联/移除 | F03 H03 |
| I02 | Task 迁移序列化 | `zl-node/src/migrate.rs` | 序列化 Task 元数据、文档（URL + DOM 字节 + 历史）、时间线；带人类网络上下文的 Task 不得迁移（S-A6）校验 | 测试：往返序列化一致；人类上下文被拒 | G15 H06 |
| I03 | 远端节点与代理 | `zl-node/src/lib.rs`、`zhulong-node/src/main.rs`、`zl-kernel/src/node_server.rs` | 远端节点 = 内核 + TCP 服务端（握手 + 令牌）；本地 `RemoteTaskHandle` 代理 `step/cancel`，事件回流 | 一个 Task 在远端 Headless 完成，语义快照回到本地 | I02 |
| I04 | 断线处理 | `zl-kernel/src/node_server.rs`、`zl-sched/src/runner.rs` | 断线 → Task `Paused`；恢复后继续 | S-A7：模拟断连后状态可恢复 | I03 |
| I05 | 多节点选择（P2） | `zl-sched/src/placement.rs` | 按约束选择节点：数据本地性、上下文所在节点、负载 | S-A8：约束满足的测试 | I03 |

### 7.10 任务依赖图

```mermaid
flowchart LR
    subgraph M1[M1 文本]
        A01 --> A02 --> A05
        A03 --> A05
        A01 --> A04 --> A05
    end
    subgraph M2[M2 布局]
        B01 --> B04
        B02 --> B03 --> B07
        B02 --> B05 --> B06
        B02 --> B08
        B01 -. "延后 N16" .-> B09
        B11 --> B10
        A05 --> B10
        B06 --> B12
        B07 --> B12
        B08 --> B12
        B10 --> B12
    end
    subgraph M3[M3 网络]
        C01 --> C04
        C02 --> C04
        C03 --> C04
        C02 --> C05 --> C07 --> C08 --> C09 --> C10 --> C11
        C04 --> C08
        C06 --> C08
    end
    subgraph M4[M4 增量]
        D01 --> D02 --> D03 --> D04
        B10 --> D03
    end
    subgraph M5[M5 任务内核]
        E01 --> E02 --> E03 --> E04 --> E06
        E01 --> E07
        E05 --> E10
        E06 --> E10
        E07 --> E10
        C06 --> E08 --> E09
        E06 --> E08
        E04 --> E11
        E02 --> E12
        E10 --> E13
        E11 --> E13
        E12 --> E13
        C10 --> E14
        E13 --> E14
        E09 --> E14
        E14 --> E15
        E14 --> E16
        E07 --> E16
        E16 --> E17
        E09 --> E17
        A05 --> E17
        B08 --> E17
        E15 --> E17
        E14 --> E18
        E10 --> E18
    end
    subgraph M6[M6 脚本]
        E01 --> F01 --> F02 --> F03 --> F04
        F02 --> F05
        F05 --> F06
        F05 --> F07 --> F08 --> F09
        F08 --> F10
        F04 --> F08
        E10 --> F08
        F08 --> F11
        C09 --> F11
        F09 --> F12
        F10 --> F12
        F11 --> F12
        F12 --> F13
        E12 --> F13
        E14 --> F13
        F13 --> F14
        E15 --> F14
        F14 --> F15
    end
    subgraph M7[M7 语义]
        E07 --> G01
        F15 --> G01
        G01 --> G02 --> G03
        B02 --> G03
        G02 --> G04 --> G06
        C02 --> G04
        G02 --> G05
        E06 --> G07
        F07 --> G07
        G06 --> G07
        G07 --> G08
        E14 --> G08
        F13 --> G08
        E18 --> G09
        E17 --> G09
        G08 --> G09
        G03 --> G10 --> G11
        C04 --> G11
        E01 --> G12 --> G13 --> G14
        E08 --> G14
        G14 --> G15
        G08 --> G15
        E17 --> G15
    end
    subgraph M8[M8 扩展]
        E16 --> H01
        G15 --> H01
        H01 --> H02 --> H03
        E12 --> H02
        F03 --> H03
        H03 --> H04
        G15 --> H05
        E12 --> H05
        C09 --> H06
        E09 --> H06
        G14 --> H07
    end
    subgraph M9[M9 云端]
        F03 --> I01
        H03 --> I01
        G15 --> I02
        H06 --> I02
        I02 --> I03 --> I04
        I03 --> I05
    end
```

> **v1.2 图注（已落地部分）**：M2 子图中 `B09` 用虚线连 `B01`，表示「前置仍在、本轮不实现、排期见 N16」，不阻塞 M3 及任何下游；`table.rs` 未创建。`B12`（最小浏览器外壳）为 v1.2 追记，依赖 flex/溢出/小属性/回归基线（B06 B07 B08 B10），本轮已完成；它是演示外壳而非任务中心，与 M5 的 E17 边界见 §2.8。A01–B12 中除 B09 外均已落地；C 系列起为未来任务。

---

## 8. 依赖包列表

**每一项都需要用户单独批准（PRD Q7）；未批准的任务不启动，但其前置任务不受影响。** 「含原生代码」指依赖树里是否有 C/汇编。

| 用途 | 推荐候选 | 引入的任务 | 含原生代码 | 替代方案 | 备注 |
| --- | --- | --- | --- | --- | --- |
| JS 引擎 | `boa_engine` 0.22（纯 Rust） | F06 | 预计无（**需 `cargo tree` 核实**；ICU 数据为可选特性，关闭） | QuickJS（C，需 FFI → 第二个 `unsafe` 文件）/ V8（C++）/ 自研（不推荐） | MSRV：crates.io 标注 1.91.0（Boa 仓库 workspace 自身要求 ≥ 1.95 / edition 2024），本机 1.100 满足；`Context` 非 `Send`、无跨线程中断（§2.9）；0.x 有破坏性变更，用 `zl-js` trait 隔离并钉版本 |
| TLS | A）`rustls` + `ring`（或 `aws-lc-rs`） | C11 | **有**（`ring` 含 C/汇编） | B）Windows SChannel 经 `win32.rs`（零依赖、约 400 行 `unsafe`、仅 Windows）；C）RustCrypto 纯 Rust 组合（性能与维护状态未核实） | 推荐 A：成熟、跨平台；`unsafe` 全在依赖内部，不违反 Q8 |
| Wasm 运行时 | `wasmi`（纯 Rust 解释执行） | H05 | 无 | `wasmtime`（含 JIT，体积大）/ 自研解释器（不推荐） | 先正确与隔离，后速度 |
| 图片解码（P2，未排期） | `image` + 纯 Rust 解码器（`zune-jpeg` 等） | 未排期 | 可选纯 Rust | 自研 PNG（有 `zl-inflate` 后约 300 行） | 只影响 `<img>` 与 R-L2-b |
| DNS（可选） | `hickory-dns` | 未排期 | 无 | `std::net::ToSocketAddrs`（v1 采用） | 仅在需要 DoH/自定义解析时申请 |
| 随机数（可选） | `getrandom` | 未排期 | 无 | 平台熵 `zl_platform::entropy`（v1 采用） | — |
| 知识库引擎（阈值触发） | `redb` / `fjall` | 未排期 | 无 | 自研 JSONL（v1 采用） | 记录 > 100 万或 > 200 MB 时重评 |
| JSON（可选） | `serde` + `serde_json` | — | 无 | 自研 `zl-json`（v1 采用） | 不推荐：与确定性输出要求冲突 |

**不需要依赖的理由汇总**：HTTP/1.1、URL、MIME（`std::net` 足够）；inflate（约 500 行）；JSON（约 600 行）；定时与事件循环（线程 + 通道）；MCP（JSON-RPC 2.0 协议面小）。

---

## 9. 跨文件共享约定

### 9.1 ID 的类型与分配

| 类型 | 定义 | 分配方式 | 持久化 |
| --- | --- | --- | --- |
| `TaskId` | `zl-task::id`，`u64` newtype | 内核线程单调计数器（`Kernel::next_task_id`） | 不持久化；重启从 1 开始，导出文件里带内核启动时间区分 |
| `DocId` | `zl-task::id`，`u32` newtype | 每个 Task 内单调 | 随 Task 导出 |
| `ApprovalId` | `zl-principal`，`u64` newtype | 内核单调 | 随审批日志 |
| `PrincipalId` | `zl-principal`，`u32` newtype | 内核单调；人 = 0 固定 | 令牌文件记录 |
| `NetworkContextId` | `zl-netctx`，`u64` newtype | 注册表单调；**持久化到数据目录的计数器文件**，重启不重用 | 是 |
| `NodeId` | `zl-dom`，`u32`（arena 下标） | `Dom::alloc` | 随 DOM；定位时配 `revision` 与 `path` |
| IPC `req_id` | `u32` | 每连接单调；通知为 0 | 否 |
| IPC `kind` | `u16` | 显式赋值，只增不复用 | 协议文档 |

所有 newtype 都 `#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]`，禁止裸 `u64` 跨 crate 传递。

### 9.2 错误类型

- 每个 crate 一个 `XxxError` 枚举（`zl-net::NetError`、`zl-kb::KbError`、`zl-kernel::KernelError`…），实现 `Display` + `std::error::Error`；**不引入 `anyhow`/`thiserror`**。
- 上层错误用 `From` 包裹下层（`KernelError::Net(NetError)`）；错误消息为简体中文，形如「无法连接 127.0.0.1:80：连接被拒绝」。
- 错误分两类并在类型上可区分：**可恢复**（`Timeout`、`QuotaExceeded`、`NeedsApproval`）与**不可恢复**（`Internal`、`Io`）；`Kernel::pump` 对不可恢复错误返回 `KernelEvent::Fatal`，由外壳决定退出码。
- API/IPC 错误码是独立的 `u16` 表（`ErrorCode`），与 Rust 枚举一一对应，文档化。
- 纯函数阶段（样式、布局、语义提取）**不返回错误**：坏输入按容错处理并记录在产物里（与现有 HTML/CSS 解析一致）；只有 I/O 与权限路径返回 `Result`。

### 9.3 时间与可复现性

- `trait Clock { fn monotonic_ns(&self) -> u128; fn wall_ms(&self) -> Option<u64>; }`，两个实现：`SystemClock`、`FrozenClock`（测试与回放）。`Kernel` 持有 `Arc<dyn Clock>`，所有时间戳只能从它取；**禁止直接调用 `std::time`**（lint：`clippy::disallowed_methods` 配置 `std::time::Instant::now`、`SystemTime::now`，只放行 `zl-kernel::clock` 模块）。
- 时间线事件存 `t_mono_ns`（相对 Task 创建，**可复现**）与 `wall_ms: Option<u64>`（**不可复现**，冻结时钟下为 `None`）。
- 快照、导出、IPC 里的浮点一律经 `zl-json` 的确定性写出；布局用 `f32`，同平台同输入结果一致。
- 可复现性测试的输入三要素：页面字节（本地夹具或录制的响应）、视口、冻结时钟。

### 9.4 版本号规则

| 对象 | 字段 | 规则 |
| --- | --- | --- |
| IPC 协议 | `proto_major.proto_minor` | §2.4 |
| 语义快照 | `format_version: u16` | 增字段 = +1 且读端兼容；删/改字段 = 新格式名（`zhulong.snapshot/2`） |
| 知识库记录 | `schema_version: u16`（每 schema 独立） | 写入时校验；冲突处理见 H07 |
| 绑定元数据表 | 无版本号，随二进制 | `zhulong webapi --list` 导出供文档比对 |
| Task 导出 | `manifest.json` 里的 `export_version` | 增文件不升版；改文件格式升版 |
| 时间线事件 | `TimelineKind` 显式编号（`u16`） | 只增不复用，与 IPC `kind` 同一纪律 |

### 9.5 命名与代码风格

- crate：库 `zl-<域名>`（`zl-task`、`zl-ipc`…）；可执行 `zhulong`、`zhulong-script`、`zhulong-mcp`、`zhulong-node`。
- 模块名名词、单数（`geometry.rs` 而非 `geometries.rs`）；自由函数动词开头（`render_need`、`check_bind`、`verify_approval`）。
- 类型与字段注释用简体中文，公开项必须有 `///`（`#![warn(missing_docs)]`）；注释解释「为什么」而不是「做什么」。
- 沿用现有风格：每个 `unsafe` 块前必须有 `// SAFETY:` 注释（现有 `win32.rs` 的做法）。
- CLI 输出、错误消息、日志：简体中文；协议字段名、JSON 键：英文 `snake_case`。

### 9.6 `unsafe` 与依赖的边界

- 自家 crate 一律 `#![forbid(unsafe_code)]`；唯一例外 `crates/zl-platform/src/win32.rs`（`#![allow(unsafe_code)]`）。新增系统调用只加在这个文件里（§2.3），通过 `quota.rs` 等安全模块暴露。
- 第三方依赖内部不受本规则约束（Q8），但优先选纯 Rust、无原生代码的候选；每一项记录在 `docs/dependencies.md`（M3 起建立）。
- CI 检查：`cargo tree` 中只允许白名单包；`grep -r "unsafe" crates/` 只允许命中 `win32.rs`。
- **开发期循环依赖**：集成测试可以在 `[dev-dependencies]` 里依赖下游的自家 crate（例：`zl-text` 的测试用 `zl-paint::Canvas` 验证合成颜色，而 `zl-paint` 依赖 `zl-text`），前提是该依赖**只**出现在 `dev-dependencies`，不进 `[dependencies]`。dev-dependency 不参与传递、不影响发布依赖图与 `Cargo.lock`；依赖方向的检查以 `cargo tree -e normal`（不含 dev）为准。现状只有 `zl-text → zl-paint` 一处（A03 验收），新增需在任务表里写明理由。

### 9.7 线程模型

- **内核线程**唯一拥有 `Kernel` 的可变状态；窗口、IPC 读线程、阶段线程池都只通过 `mpsc` 向它投递消息。
- 阶段线程池：`std::thread::scope` 按需起线程执行纯函数阶段（布局/绘制/语义提取），内核线程等待结果（与 M0 一样会阻塞，但不同文档可并行）。
- 脚本会话线程：每个 `ScriptSession` 一个线程，在 `Endpoint::request` 上等待脚本进程的同步响应（如事件监听器执行完）。
- `TextEngine` 与 `LanguageModel` 都是 `Send + Sync`，通过 `Arc` 共享。

### 9.8 数据目录

- 根目录：`%LOCALAPPDATA%\zhulong\`（Windows；其他平台 `~/.local/share/zhulong/`），可用 `ZHULONG_DATA_DIR` 覆盖（测试必设）。
- 布局：`netctx/<id>.json`（网络上下文导出与计数器）、`kb/<principal>/<ns>.jsonl`、`exports/<task_id>/`（CLI 导出默认位置）。见 N6。

### 9.9 测试约定

- 单元测试在模块内 `#[cfg(test)]`；集成测试放 `crates/<crate>/tests/`；需要桌面会话的标 `#[ignore]`。
- 快照类测试（PNG、CLI 输出、任务中心页面）统一用 `UPDATE_SNAPSHOTS=1` 更新基线，基线文件入仓。
- 涉及网络的测试一律用 `TcpListener` 起本地服务器，不访问外网。
- 需要脚本进程的测试用 `--engine fake`（`FakeEngine`）跑逻辑；Boa 只在 `tests/smoke.rs` 与人工验收里用。
- 二进制夹具优先用**零依赖的程序化生成器**产生，不引入第三方或有许可问题的文件：生成器放 `crates/<crate>/tests/support/`，产物入库（如 `zl-text/tests/fixtures/tiny.ttf`），用 `cargo run -p <crate> --example gen_<fixture>` 重新生成，并由测试断言入库文件与生成器输出逐字节一致（`zl-text/tests/fixture.rs`）。
- 依赖机器环境的测试（如 `zl-text/tests/system_fonts.rs` 找系统字体）在环境不满足时自行跳过并打印原因，不算失败；确实需要桌面会话的才标 `#[ignore]`。
- 文本相关的测试断言步进与颜色时用夹具字体的字体单位换算（`tiny.ttf` 的 `unitsPerEm = 1000`，字号 1000 时 1 单位 = 1 px），不要依赖系统字体的度量。
- **渲染回归基线（B10，v1.2 追加）**：`crates/zhulong/tests/render_regression.rs` 对 `examples/index.html` + 三个 M1 页 + 六个 M2 页共 10 页做整页 PNG 逐字节比较，字体**固定用入库的 `zl-text/tests/fixtures/tiny.ttf`**（程序化夹具，中文渲染为方框）——目的是跨机器结果一致，与系统字体无关；布局改动必须用 `UPDATE_SNAPSHOTS=1 cargo test -p zhulong --test render_regression` 显式更新基线并把 PNG 一起提交。CJK 字形的视觉正确性**不由这些快照保证**，由 `zl-text` 的系统字体测试覆盖（环境不满足时跳过，不算失败）。
- **人工展示与截图的字体口径（v1.2）**：`output/browser.png`、`output/*.png` 及人工渲染允许用系统 simhei 等 TrueType 字体让中文正常显示（CLI `--font` 或候选表自动选；见 `resolve_text_engine`）；这与回归基线的夹具字体是两条互不混用的口径——**不要把人工截图覆盖进 `tests/snapshots/`**，也不要用系统字体跑 `render_regression`。
- **浏览器外壳测试（B12，v1.2 追加）**：`crates/zhulong/tests/browser_shell.rs` 用 `BitmapFont`（确定性）验证工具栏像素、内容视口高 = 窗口高 − `TOOLBAR_HEIGHT`、历史导航、快捷键、按钮命中与 `shell_canvas` 复用；`WRITE_BROWSER_SHOT=1` 时改用系统字体把首页外壳写到 `output/browser.png` 供人工查看（该图不入快照比对）。需要桌面会话的窗口上屏测试仍标 `#[ignore]`。
- **QA 复核与修正后的基线（v1.2 追加）**：QA 独立测试 67 例（`crates/zl-layout/tests/qa_m2.rs` 47 例 + `crates/zhulong/tests/qa_m2_shell.rs` 20 例）；工程师在 `5f55ebf` 修复 10 条源码缺陷后全仓 281 测试 / 0 失败 / 1 忽略。被修正的断言以新基线为准：`zl-layout/src/lib.rs` 的 `whitespace_between_blocks_takes_no_space` 期望文档高度由错误的 **96** 改为 **80**（两个 `<p>` 的 UA 外边距合并 + 父首尾合并后的真实高度）；受影响的 3 张 B10 快照为 `index.html.png`、`m2-flex.html.png`、`m2-position.html.png`，已随修复提交更新。**约定**：旧断言 96 是错误基线，不要因测试失败把它改回去；任何布局改动若触碰这 3 张快照，用 `UPDATE_SNAPSHOTS=1` 显式更新并说明几何原因。

### 9.10 布局几何与绘制层级约定（v1.2 追加，`5f55ebf` 修复后）

QA 复核暴露的 10 条缺陷多数源于「同一份几何被多处按不同口径解释」。以下四条是修复后固化下来的跨文件约定，`zl-layout`、`zl-paint`、`zl-engine` 必须共同遵守；后续任务（M4 增量、M5 任务中心）不得另立口径。

1. **流几何与视觉几何分离：`Fragment.flow_rect`。** `zl-layout` 的每个 `Fragment` 同时带 `rect`（视觉矩形）与 `flow_rect`（未施加 `relative` 视觉偏移的布局矩形）。`Position::Relative` 只调 `translate()` 平移 `rect` 与子树，**不写回 `flow_rect`**（`zl-layout/src/lib.rs:523–527`）。兄弟外边距合并与 `cursor` 推进一律用 `flow_rect.bottom()`（`:652`、`:662`），不能用 `rect`——否则相对偏移会污染兄弟间距与父高度。`translate()` 同时平移两者（`:120`），根片段/匿名片段构造时两者相等（`:521`、`:620`）。

2. **绘制/命中共用的层级键：`zl_paint::paint_z(&Fragment) -> i32`。** 普通流（`Position::Static`）= 0；定位盒（`position != static`）且 `z-index` 为 auto/0 = 1；显式 `z-index > 0` 按数值顺延（`z + 1`）；负值按原值，仍低于 0 层（`zl-paint/src/lib.rs:250–260`）。**绘制**按 `(paint_z, 树序下标)` 升序（`paint_children`，`:263–269`）；**命中测试严格相反**，按 `(paint_z, 树序下标)` 降序（`zl-engine/src/lib.rs:200–212`，`Reverse`）。两处必须共用 `paint_z`，禁止各自实现一套排序；否则「看到的最上层」与「点到的最上层」会错位。

3. **裁剪盒统一用文档坐标传递；`fixed` 与子树偏移归零。** `paint_fragment` 与 `hit` 的 `clip`/`inherited_clip` 参数始终是**文档坐标**的矩形，交集在文档坐标里算（`zl-paint::intersect_rect`、`zl-engine::intersect_rect`）；比较时才按本层 `dx/dy` 换算：`paint` 把裁剪盒 `translate(ddx, ddy)` 到视口坐标再比较，`hit` 把视口点减 `ddx/ddy` 还原到文档坐标再比较（`zl-paint/src/lib.rs:271–293`、`zl-engine/src/lib.rs:201–229`）。`position: fixed` 的子树把 `ddx/ddy` 归零，滚动不让它漂移（S5）。`Fragment.clip` 与祖先裁剪的交集用 `intersect_rect`，不能先平移再相交。

4. **滚动是绘制/命中的视图变换，不是重新布局。** `Page::paint` / `hit_test` / `link_at` 都接收同一个 `scroll` 元组并在入口做 `clamp_scroll`；布局树始终描述整篇文档，`scroll` 只作为 `dx/dy` 传入上述绘制/命中路径（§5.5(2)）。三者共用同一 `scroll`，禁止某一侧漏加/多加偏移。

---

## 10. 风险与取舍

| # | 风险 | 影响 | 缓解 / 备选 |
| --- | --- | --- | --- |
| R1 | **线程模型无法硬杀失控的 Task**：M5 的 Task 在内核进程线程里跑，内存只能估算、CPU/墙钟只能在阶段边界检查 | S-A2 在 M5 只对「阶段边界」成立；一个巨大页面的单次布局可能超时 | 如实写进 M5 验收说明；脚本（最常见的失控源）从 M6 起就在 Job Object 里；M9 整体迁到工作进程后彻底解决（N2）。备选：M5 就按每 Task 一个工作进程做，但需要把 IPC 提前到 M5 |
| R2 | **DOM 访问经 IPC 一次往返**，脚本密集读写 DOM 时慢 | 网页兼容性（性能） | v1 接受；优化路径：(a) 内核给脚本进程只读 DOM 镜像 + 写操作经 IPC；(b) 几何查询批量返回。先量后改（N7） |
| R3 | **Boa 的标准覆盖与性能**；0.x 破坏性变更；依赖树未核实；`Context` 非 `Send`、无跨线程中断 | M6 能否跑真实网页脚本；脚本密集的页面可能慢到不可用 | F06 第一步做 `cargo tree` + 冒烟 + **示例页耗时基线**；trait 隔离；备选 QuickJS（独立进程 + FFI，需批准第二个 `unsafe` 文件）。**性能参考（第三方基准，本项目未复测）**：一份公开 ADR（github.com/KernelErr/CatPaw，`docs/adr/0001-js-engine-boa-default.md`，2026-10）称 Boa 0.22 仅解释执行，比 V8 慢约 200 倍、比 QuickJS-NG 慢约 3 倍。**与 R2 叠加的含义**：两个开销是相乘的——脚本每访问一次 DOM，要付「Boa 解释一段绑定胶水」+「一次进程间往返」；按该基准推算（未测），React/Vue 一类框架的初始化在 Boa 上可能从几十毫秒变成数秒量级。结论：(a) v1 目标定为「文档/表单/轻交互页可用」，不承诺重框架应用流畅；(b) F06 冒烟加「用示例页量一次脚本执行耗时」并记录为基线，F08 后再量其中 DOM 往返占比；(c) 若示例页脚本总耗时 > 1 s，优先级变为「评估换 QuickJS-NG」>「N7 的 DOM 镜像优化」，因为引擎自身的解释开销是镜像优化解决不了的 |
| R4 | **TLS 决策卡住 HTTPS** | M3 只能开 HTTP 站点；M7 远端模型若走 HTTPS 也受影响 | C11 与 C10 解耦；先 HTTP；两条路线都列出让用户选 |
| R5 | 自研 inflate / TrueType 的**正确性与边界**（解压炸弹、坏字体） | 崩溃或资源耗尽 | 输入上限（`max_out`、表长度校验）、模糊测试样例入仓；备选依赖已列 |
| R6 | **时间线产物占内存**：`Arc` 持有的布局/帧在长任务里累积 | 内存配额自己先超 | 时间线设字节上限（默认 64 MiB），超出后新产物只记摘要不存内容；导出时可选「落盘即丢」 |
| R7 | 语义规则的**启发式质量**参差 | M7 验收容易、实际使用差 | 夹具页集覆盖新闻/文档/表格/表单四类；模型闸门作为兜底；规则阈值可配 |
| R8 | `NodeId` 跨 revision 失效导致**定位漂移** | 知识库记录回溯到错误节点 | `revision` 严格匹配；`path` 后备；脚本改动后重新提取而不是复用旧快照 |
| R9 | `zl-kernel` 膨胀成「上帝 crate」 | 可维护性 | 它只做编排，禁止放算法；按阶段拆模块文件（`script_host`、`semantic`、`node_server`），每个模块只依赖各自子系统 |
| R10 | GUI 与 Headless「逐像素一致」受 DPI 拉伸/合成器影响 | M-04 验收不稳定 | 比较 `Canvas` 字节而非屏幕像素（N9）；窗口只做抽样 |
| R11 | 单线程内核 + 阶段阻塞：GUI 在长布局期间卡顿 | 体验（M0 已如此） | M4 增量 + 阶段线程池缓解；窗口事件在阶段之间处理；彻底方案是 M9 进程化 |
| R12 | 零依赖的 JSON 浮点格式化在不同平台不一致 | 快照逐字节复现 | 先用 Rust 的最短往返格式化并加跨机回放测试；必要时改成定点/字符串编码 |
| R13 | **合成加粗不改变步进**：`advance/metrics/shape` 不感知 `font-weight`，粗体只是把字形掩码水平膨胀 1/24 em（M1，A05/A06） | 与 CSS 规范有出入（真粗体字形的步进通常不同）：粗体文字略挤，粗体段落的换行位置与浏览器不同；M2 的行内布局与 B10 基线都建立在这个口径上 | M1–M4 接受：膨胀量小，相邻字形不重叠；`MaskKey` 已含 `bold` 位、`draw_styled` 已带 `TextStyle`，以后让 `shape/advance` 接收 `TextStyle` 时布局侧只改调用点。何时改、是否加载真实的粗体 face，见 N15 |
| R14 | **`overflow:auto/scroll` 只有裁剪 + 滚动条占位，无拖动/容器内独立滚动**（M2，裁定 3；满足 B07 原验收） | 用户看到占位滚动条会误以为可拖动；嵌套滚动容器里的长内容无法单独滚到，只能靠页面级滚动 | M2 接受并如实写进 README 限制段：页面级滚动由 `BrowserShell` 承担；若未来要真滚动容器，需给 `Fragment` 加滚动偏移并在绘制/命中两侧同时换算，工作量按 N16 评估 |
| R15 | **flex 的 `row/column-reverse`、`wrap-reverse` 只解析不生效，`align-self` 未实现**（M2，裁定 4） | 声明了 reverse 的页面布局方向与规范相反；用 `align-self` 覆盖单个 item 交叉轴对齐的页面显示不一致 | 已核对 `zl-css` 解析齐全、`zl-layout` 按正向排布；M2 按 B06 验收视为完成。建议随 B09 在 M2 补齐窗口处理（见 N16），量级小；任务中心（M5）v1 不依赖这两项 |
| R16 | **UA `<button>` 无 `text-align:center`，且 `intrinsic_width` 按居中后位置估宽会拉宽按钮**（M2，裁定 5） | `width:auto` 的按钮视觉无差异；但显式宽度/未来依赖固有宽的布局会与主流浏览器默认（按钮文字居中）不同 | M2 去掉 center 规避拉宽；根因是 `intrinsic_width` 用已按对齐偏移的子片段右边界估算。约定先修 `intrinsic_width` 为 `TextAlign::Start` 口径再恢复 center，见 N17 |
| R17 | **渲染回归基线用夹具字体，中文显示为方框**（M2，裁定 6） | PNG 快照能守住几何/布局回归，但守不住 CJK 字形本身的正确性（缺字、轮廓错） | 明确两条口径：快照只比字节、字体固定 `tiny.ttf`；CJK 正确性交给 `zl-text` 系统字体测试与人工 `output/*.png`；不得用系统字体更新快照（§9.9） |
| R18 | **浮动绕排按行首区间收窄整行的近似，不做逐盒高度迭代**（M2，裁定 7） | 同一行内浮动高度不一、且跨越多个行盒时，可用宽度按整行统一收窄，可能与规范有额外留白 | M2 接受为可用近似；仅当展示页出现明显不符时再迭代为逐行盒按浮动实际底边计算，触发条件与排期见 N16 |
| R19 | **浮动撑高父容器用 clearfix 式默认，而非 CSS 2.1 非 BFC 的 0 高度**（M2，裁定 11；QA 复核后固化） | 与 CSS 2.1 规范有出入：期望父容器塌陷为 0 的页面会看到更高父盒；但避免了对本地页常见的「浮动内含块」塌陷与重叠 | M2 及其后引入 BFC 概念之前按此默认（`qa_float_expands_parent_height_by_m2_clearfix_default` 断言父高 = 浮动高）；若将来贴近规范，须先定义哪些父盒建立 BFC，并同步更新 B10 快照与该 QA 断言。与 R18（绕排宽度近似）是两个独立维度，分别跟踪 |
| R20 | **多层外边距合并采用逐对合并，正负混合时与 CSS 的「整组合并」可能相差数像素**（M2，QA 定向验证发现，属既存近似） | 例如 collapse(20, −5, 10)：CSS 整组合并得 15，M2 逐对合并得 20，差 5px | M2 接受该近似；负边距在多层嵌套里较罕见，影响面小。若将来出现实际偏差案例，再改为按整组边距一次性合并（需重跑 B10 基线） |
| R21 | **flex 的 stretch 覆盖 item 的显式交叉轴尺寸**（M2，QA 定向验证发现，属既存行为） | 交叉轴写死宽度的 item（如 `width:10px`）在默认 `align-items:stretch` 下会被拉到容器宽，列向 `flex-wrap` 因此出现列重叠 | M2 接受：需要固定交叉轴尺寸时显式写 `align-items:flex-start`；后续若支持 `align-self`，此项应一并处理 |

**主要取舍总结**：① 简单优先——单线程内核、阻塞 IPC、每 Task 一个脚本进程；② 隔离优先——`JsEngine`/`LanguageModel`/`ResourceMeter`/`Transport` 四个 trait 把所有可替换件挡在零依赖 crate 之后；③ 诚实标注——配额、内存、性能凡做不到硬保证的地方都在验收里写明。

---

## 11. 待明确事项（PRD §11 之外，设计中新发现）

| # | 问题 | 为什么现在要定 | 我的建议 |
| --- | --- | --- | --- |
| N1 | 是否允许第二个含 `unsafe` 的文件（如 `zl-platform/src/win32_quota.rs`） | `win32.rs` 预计增至约 700 行；若用户选择 QuickJS 则 FFI 必须有新文件 | 暂不拆，仍只在 `win32.rs`；超过 1000 行再议；QuickJS 的 FFI 若采用，单独批准一个文件 |
| N2 | Task 是否从 M5 起就运行在独立工作进程（硬配额）而不是线程 | 决定 S-A2 能否对内存硬保证，以及 IPC 是否要提前到 M5 | M5 用线程 + 阶段边界检查；M6 脚本进 Job Object；M9 整体进程化。若用户要求 M5 就硬保证，则把 F01–F04（IPC 基础）提前到 M5，M5 工作量约 +30% |
| N3 | Semantic 模式的**标称视口**默认值 | 影响 `vw/vh`、`innerWidth`、升级后的布局结果 | 1280×800（常见笔记本可视区）；写在 `KernelConfig`，可按 Task 覆盖 |
| N4 | TLS 路线：`rustls`+`ring`（含原生代码）还是 SChannel（零依赖、仅 Windows、多约 400 行 `unsafe`） | 决定能否开 HTTPS 站点、M7 远端模型 | `rustls`+`ring`：跨平台、成熟、`unsafe` 不进自家代码；SChannel 作为 Windows-only 备选 |
| N5 | 令牌所需的随机数来源 | 第三方依赖 vs 平台层 `unsafe` | `zl_platform::entropy`（`win32.rs`，约 20 行）；备选 `getrandom`（需批准） |
| N6 | 数据目录位置与知识库文件布局 | 持久化的网络上下文、知识库、导出都要落盘 | `%LOCALAPPDATA%\zhulong\`，`ZHULONG_DATA_DIR` 可覆盖；布局见 §9.8 |
| N7 | 脚本访问 DOM 的方式：每次 IPC 往返 vs 内核给脚本进程只读镜像 | 性能与一致性 | v1 用往返（正确、简单），F08 后做基准；超过阈值再做镜像 |
| N8 | 脚本进程粒度：每 Task 一个还是每文档一个 | 配额归属与开销 | 每 Task 一个（配额可直接归到 Task；文档用 `doc_id` 多路复用） |
| N9 | M-04「Headless 截图与 GUI 截图逐像素一致」的度量口径 | DPI 拉伸与合成器会让屏幕像素不可控 | 口径改为「同一 `Canvas` 字节」；窗口只做抽样（E15） |
| N10 | HTML 解析器是片段模式（不补全 `<html>/<head>/<body>`） | 影响语义提取（`<head>` 内的 `<title>` 判定）与真实站点兼容 | 在 G01 前加一个小任务：`zl-html` 补全基本文档结构（约 100 行）；或语义提取对无 `<head>` 的树做兼容。建议前者，列为 G01 的前置 |
| N11 | `visibility:hidden` 与 `aria-hidden` 的语义可见性口径 | Semantic 判断「元素是否对用户可见」 | B02 补 `visibility`；`visibility:hidden` 的元素保留在快照里但标 `hidden: true`（AI 常需要读隐藏内容），`display:none` 同样保留但标注；是否剔除由 `ExtractOptions` 决定 |
| N12 | 网页存储（`localStorage`/`sessionStorage`）v1 是否提供 | 依赖 Q5 为「不替代」，但网页脚本普遍调用 `localStorage`，缺失会抛异常 | v1 提供内存实现（Task 结束即丢，挂在 `NetworkContext` 下按源分区），持久化留 M8 之后；否则大量站点脚本在首行就中断 |
| N13 | 时间线产物的保留上限与「落盘即丢」策略 | 长任务内存 | 默认 64 MiB，超出只记摘要；`TaskSpec.timeline_policy` 可配 |
| N14 | Boa 版本钉死与工具链要求（crates.io 标注 MSRV 1.91.0；Boa 仓库 workspace 自身要求 Rust ≥ 1.95 / edition 2024——两个数字不同，前者才是依赖下限） | 影响 CI 与依赖策略 | 钉 `=0.22.0`；本机 1.100 满足；CI 以 crates.io 的 1.91 为下限、实际用本机工具链；记录到 `docs/dependencies.md` |
| N15 | 文本引擎何时让 `advance / metrics / shape` 感知 `TextStyle`（真实粗体 / 斜体 face、字距） | 决定 R13 何时消除，以及 M2 布局调用 `advance(text, size)` 的签名要不要现在就留口子 | M2–M4 不动：布局继续调 `advance(text, size)`，`TextStyle` 只到绘制这一步；到需要加载真实粗体 face 时（最早 M5 任务中心，更可能 M8 之后）再加 `shape(text, size, style)` 与对应的 `advance_styled`，`TextStyle` 仍是唯一载体。现在预留只会多一层没人用的参数 |
| N16 | **M2 补齐窗口的排期**：B09 表格、flex reverse/`align-self`（R15）、真滚动容器（R14）、浮动绕排迭代（R18）何时做 | M2 其余部分已交付，B09 按指令延后；这几项都不阻塞 M3 开工，但越晚做，B10 快照基线更新面越大 | 建议：① B09 与 R15 作为「M2 补齐窗口」排在 **M3 网络之后、M4 增量之前**（M3 不依赖布局表格，且 M4 改布局前先把结构补齐，基线只更新一次）；② R14 真滚动容器工作量较大，单列评估、倾向 M4 之后按需做；③ R18 仅在展示页出现明显不符时再迭代。是否保留补齐窗口由用户拍板，不保留则各项顺延到首次需要时再做 |
| N17 | **UA `<button>` 居中何时恢复**（R16：先修 `intrinsic_width` 为 `TextAlign::Start` 口径再恢复 `text-align:center`） | 决定 shrink-to-fit 的固有宽口径与按钮默认样式何时对齐 CSS/主流浏览器 | 建议随 R15 的 flex 补齐一并处理（都属于布局测量精度）：把 `intrinsic_width` 按未对齐的文本宽度测量，再给 UA button 规则加回 `text-align:center`，并更新受影响的 B10 快照。M2 维持现状（去掉 center），因 `width:auto` 按钮视觉无差异 |
