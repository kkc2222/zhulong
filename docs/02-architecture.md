# Zhulong（烛龙）系统架构设计与任务分解

| 项目 | 内容 |
| --- | --- |
| 文档版本 | v1.3（2026-11-26）。v1.0 只做设计；v1.1 按 M1 已落地的代码回写 §3.1、§4、§7.1、§7.2、§9.6、§9.9、§10、§11（裁定记录见 §7.1 末尾）；v1.2 按 M2 已落地的代码回写 §2.8、§3.1、§4、§5.5、§7.2、§7.11、§9.9、§10、§11（裁定记录见 §7.2 末尾）；**v1.3 补写跨平台与国产操作系统适配**：新增 §1.2 三层分层、§3.4 平台层分层与 trait 清单、§3.5 适配矩阵、§3.6 构建目标与 CI、§5.6 平台抽象层接口、§7.10 跨平台适配任务（P01–P11）、§7.11 依赖图补 P 段，并回写 §2.3、§3.1、§3.2、§4、§8、§9.6、§9.8、§9.9、§10、§11（N4 裁定为已决）；**v1.3 追记 A（2026-11-27）**：按 M3 批次 A 已落地的代码（`37c090f`/`ecd434e`/`239a4fa`）逐项对账，修订 §3.4.3、§3.4.6（新增第 5 条）、§4、§5.6.2、§7.10（P02/P04/P05/P06/P08 + 对账表）、§9.6（白名单表），并同步 `00-overview.md`，不改任何 `.rs` |
| 上游输入 | `docs/01-prd.md`（PRD v1.0） |
| 代码基线 | M0「行走骨架」+ M1「文本」+ M2「布局」：10 个 crate，`Cargo.lock` 无第三方包，**339 个测试 / 0 失败 / 1 忽略**（工程师交付 `979b0e7` → QA 复核发现 10 条源码缺陷 → 工程师修复于 `5f55ebf` → QA 再攻出 2 条 → 修复于 `449602c` → QA 用例入库 `89d67f0`；QA 独立测试 107 例全绿）；rustc 1.100.0 / edition 2021；git 基线 `5a15814`（M2 收尾文档） |
| 阅读对象 | 用户（拍板）、后续里程碑的工程师（开工） |
| 本轮范围 | 只改 `docs/`。不写代码，不改 `docs/` 以外的文件 |

---

## 0. 文档说明与工作假设

### 0.1 本文怎么用

- §0.2 列出了本文对 PRD §11 十三个待确认问题的**工作假设**。正文里凡依赖这些假设的地方都用「依赖 Q-x」标出，用户改主意时可以按标记定位影响面。
- §2 逐一回答九个设计难点；§7 的任务列表细到文件级，工程师拿到即可开工。
- **v1.3 新增**：§1.2 与 §3.4 给出平台层的**三层分层**（内核层 / 平台抽象层 / 平台实现层）与 trait 清单；§5.6 给出这些 trait 的接口与调用时序；§7.10 给出 **P01–P11 跨平台适配任务**（Linux 与国产 OS）；§7.11 依赖图补上 P 段。跨平台相关的既有条目已在正文标注「v1.3 追记」。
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
        PLAT[zl-platform 平台抽象层<br/>WindowBackend · EventSink · FontLocator · TlsProvider]
        BACK[平台实现层<br/>win32.rs · schannel.rs · x11.rs（未来）· stub.rs]
        PLAT --> BACK
    end

    subgraph third[第三方 · 每项需批准]
        BOA[boa_engine]
        WASM[wasmi]
        TLS[TLS 跨平台方案（后置）<br/>rustls + ring]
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
    NET --> PLAT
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

#### 平台层的三层分层（v1.3 追记）

用户在 M3 开工时提出「要考虑 Linux 和国产操作系统适配」。原设计（v1.0–v1.2）隐含按 **Windows 单平台**书写：`zl-platform` 直接 `pub use win32::Window`，字体目录硬编码 `C:\Windows\Fonts`。v1.3 把平台层正式拆成三层，作为后续所有跨平台工作的共同地基（详见 §3.4）：

| 层 | 位置 | 内容 | 硬性规则 |
| --- | --- | --- | --- |
| **L1 内核层** | `zl-html` `zl-dom` `zl-css` `zl-layout` `zl-paint` `zl-text` `zl-engine` `zl-geom` `zl-json` `zl-inflate` `zl-net`（纯协议部分）`zl-netctx` `zl-principal` `zl-task` `zl-sched` `zl-ipc` `zl-js` `zl-webapi` `zl-semantic` `zl-kb` `zl-api` `zl-mcp` `zl-wasm` `zl-node` `zl-taskcenter` `zl-kernel` | 纯 Rust 算法：解析、样式、布局、光栅化、文本、协议编解码 | **零平台分支**：不出现 `cfg(target_os)` / `cfg(windows)`，不直接读平台环境变量做平台判断；只用 `std` 的跨平台子集；`#![forbid(unsafe_code)]` |
| **L2 平台抽象层** | `zl-platform`（`src/lib.rs` 与新增 `src/traits.rs` `src/font.rs` `src/path.rs`；**TLS 抽象不在这一层**——`TlsProvider`/`TlsStream` 定义在 `zl-net/src/tls.rs`，`zl-platform` 只提供 `src/schannel.rs` 后端） | 只放**安全**的类型与 trait：`WindowBackend` `EventSink` `EventSource` `FontLocator`，以及平台无关的目录候选表、路径/URL 归一 | `#![deny(unsafe_code)]`；不含任何 `extern` 声明与裸指针；不含 `cfg(target_os)`（后端选择集中在一处） |
| **L3 平台实现层** | `zl-platform/src/` 下的平台后端文件：`win32.rs`（已落地）`schannel.rs`（P06）`x11.rs`（P11 之后）`stub.rs`（降级） | 真正的系统调用：Win32 窗口与 SChannel，未来的 X11 与 Wayland | **`unsafe` 只允许出现在本层的文件里**；每个 `unsafe` 块前必须有 `// SAFETY:` 注释；由 §9.6 的静态检查护栏强制 |

依赖方向不变且更严格：**L1 → L2 → L3**，L3 不认识 L1/L2 的业务语义（`win32.rs` 只认识 `Canvas`、`Event`、`Cursor`、`Key` 四个数据形状）。

> **兼容性保证**：这次抽象**不改变** M2 已交付的 `zhulong` 浏览器外壳 API。`zl_platform::Window` 仍是 `Window::open(title, w, h) -> Result<Window, String>`，`client_size / poll_event / present / set_title / set_cursor / repaint / read_pixel` 七个方法的签名与语义全部不变；`Event` / `Key` / `Cursor` 三个枚举不变。变化只在 `Window` 的**内部实现**（从「按平台直接 re-export 具体类型」改为「门面 + `Box<dyn WindowBackend>`」）。详见 §5.6。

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

> **v1.3 追记——边界从「一个文件」放宽为「一个目录」，但仍在同一个 crate 内。** 引入 Linux 后端与 TLS 后端后，`unsafe` 会出现在不止一个文件：`win32.rs`（窗口 + 配额）、`schannel.rs`（P06 的 SChannel FFI）、未来的 `x11.rs`（P11 立项后）。因此把规则从「`unsafe` 只允许出现在 `crates/zl-platform/src/win32.rs`」修订为：
>
> **`unsafe` 只允许出现在 `crates/zl-platform/src/` 下的平台实现层文件内（白名单：`win32.rs`、`schannel.rs`、`x11.rs`（未来）；`stub.rs` 与 `quota.rs` 等安全模块不得出现）。**
>
> 修订的理由与不变量：① **crate 边界不变**——`unsafe` 仍然不进入任何业务 crate，`zl-text`/`zl-layout`/`zl-net` 等一律 `#![forbid(unsafe_code)]`；② **位置可枚举**——白名单是有限几个文件，审查范围从「一个文件」变成「一个目录下的若干文件」，可静态检查（§9.6）；③ **模块内自治**——每个后端文件自己 `#![allow(unsafe_code)]`（覆盖 crate 根的 `#![deny(unsafe_code)]`，现有 `win32.rs` 已是这个做法），并在文件头写明「本文件是平台实现层，unsafe 封闭于此」。
>
> 这条修订**不改变** §9.6 的 CI 检查，只是把检查规则从「只允许命中 `win32.rs`」改为「只允许命中白名单目录内的白名单文件」，规则文本见 §9.6（P08 落地）。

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

**帧结构**（小端，固定 13 字节头）：

```
 0  4   u32  payload_len     负载长度，不含头；上限 MAX_PAYLOAD = 64 MiB（防 OOM）
 4  5   u8   proto_major     协议主版本，当前 1；不一致直接断开
 5  6   u8   proto_minor     次版本；取两端较小值
 6  8   u16  kind            消息类型编号，显式赋值，只增不复用（删除的编号标「保留」）
 8  9   u8   flags           bit0：负载是二进制（1）还是 UTF-8 JSON 文本（0）；其余保留
 9 13   u32  req_id          请求/响应关联 id；通知为 0
```

> **D-15 追记**：原「12 字节头 / 偏移 `9 12`」为算术笔误，字段之和 `4+1+1+2+1+4=13`，字段布局与语义不变；帧头定 13 字节，F01 验收按此。M6 设计见 `docs/09-m6-design.md`。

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
| `blocks` | 正文块：三类隐藏元素（`display:none` / `visibility:hidden` / `aria-hidden=true`）**一律保留在快照中**并标 `hidden: true` + `hidden_reason`；是否从正文候选中剔除由 `ExtractOptions` 决定，**默认剔除 `display:none` 与 `aria-hidden=true`、保留 `visibility:hidden`**（AI 可读）；另剔除 `nav/aside/footer/script/style/noscript`；候选 = `p/li/blockquote/pre/td/dd/dt/figcaption` + 直接含文本的 `div/section/article`；**密度启发式**：链接文本占比高的块降为 boilerplate，`<article>` 内加权。**裁定 D-22，见 `docs/10-m7-prd.md` §6 C-01 与 §7** | 节点 |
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
    jar: CookieStore,                  // 键 = (domain, path, name, partition) —— 见下方「Cookie 罐的键」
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
    pub fn snapshot_cookies_with_partitions(&self) -> Vec<(Cookie, Option<String>)>;
                                            // 克隆用：**必须带分区键**，丢键会让克隆出来的
                                            // Cookie 掉进默认分区，等于绕过 N-A4 的分区隔离
    pub fn snapshot_cache(&self) -> Vec<(String, CachedResponse)>;
    pub fn now_ms(&self) -> u64;                     // 读注入的时钟（Cookie 过期、TTL、日志时间戳）
    pub fn set_clock(&mut self, clock: Box<dyn Clock>);   // 测试用
    pub fn clear(&mut self);                           // 销毁：N-A5
}
```

**`User-Agent` 的优先级（v1.3 追记 C 修订）**：**请求头优先，客户端默认值兜底**——请求里带了 `User-Agent` 就用请求里的，没带才用 `HttpClient` 的默认值。这与「`host` / `content-length` / `connection` 由客户端独占写」不同：`User-Agent` 是**客户端身份**（`ClientIdentity.user_agent`），属于上下文可覆盖的语义，所以它不在「客户端独占头」之列（`is_managed_header` 仍然把它挡在「调用方逐字透传」之外，但 `build_request_head` 会**优先取请求里的值**）。`Headers::get` 大小写不敏感，`user-agent` 与 `User-Agent` 都命中。

**Cookie 罐的键（v1.3 追记 B，2026-11-27 修订）**：键 = **(domain, path, name, partition)**。

- **`secure` 不参与键**。RFC 6265 §5.3 第 2 步的替换键是 `(name, domain, path)`——**不含 `Secure`**；`Secure` 是 Cookie 的**属性**（决定何时随请求发送），不是它的身份。若把 `secure` 放进键，会先 `insert(sid=1)` 再 `insert(sid=2; Secure)` 得到**两条同名 Cookie**，`matching()` 同时返回 → 生成的 `Cookie:` 头变成 `sid=1; sid=2`，服务器通常取第一个，行为不可预期。
- **同名同域同路径的 Cookie，后设置的覆盖先设置的**（`insert` 是替换，不是追加）。
- **partition 参与键**：不同分区（`ContextPolicy::ByTopLevelSite`）下的同名 Cookie 互不覆盖（N-A4）。
- 域与路径按 RFC 6265 §5.1.3 / §5.1.4 的**匹配规则**比较（domain-match / path-match），不是字符串相等；`Secure` 属性只在**读取**时生效：`matching()` 对非 HTTPS URL 不返回 `Secure` Cookie。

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
| `zl-platform` | **M2（已完成）**：`Key` 新增 `Back/Forward/Reload/HomePage`；`win32.rs` 用 `GetKeyState(VK_MENU)` 翻译 Alt+←/→/Home、F5。新增 `unsafe` 仍只在 `win32.rs`。**M3（v1.3 追记，P01/P02/P06）**：拆成三层（§3.4）——`src/lib.rs` 收拢 `Window` 门面与 `Event/Key/Cursor`；新增 `src/traits.rs`（`WindowBackend` `EventSink` `EventSource`）、`src/font.rs`（`FontLocator` + 跨平台字体目录与候选表）、`src/path.rs`（`file://` ↔ 路径、数据目录）、`src/schannel.rs`（Windows TLS 后端；**`TlsProvider` 抽象在 `zl-net/src/tls.rs`，不在本 crate**）；`win32.rs` 改为 `WindowBackend` 的一个实现；`stub.rs` 扩为「无窗口平台的降级后端」。`Window` 的**公开方法签名一个不变**（§5.6）。M5：`quota.rs`、`window_set.rs`；M6：`Window::wait_event(timeout)`；M8：`entropy()` | M2/M3/M5/M6/M8 | 无 |
| `zhulong` | **M1（已完成）**：`load_file`、`run_window` 增加 `text: &dyn TextEngine` 参数；`TextEngineChoice`、`resolve_text_engine`、`load_font`、`FONT_CANDIDATES`，CLI `--font`。**M2（已完成，B12）**：`BrowserShell`、`shell_canvas`、`default_home`、`TOOLBAR_HEIGHT`、`ToolbarButton`、`Key`/`ShellCommand` 翻译、`resolve_link`；`tests/browser_shell.rs`、`tests/render_regression.rs` + 快照；**批次 A（已落地）**：`FontLoadError { NotFound, Unsupported, Invalid }` + `load_font_detailed()`（`load_font()` 签名不变）、`resolve_text_engine` 的 note 分三档（区分「没找到」与「格式不支持」）、跨平台 `system_font_dirs()`（按 `#[cfg(target_os)]` 分支）、`FONT_CANDIDATES` 增 Linux 名单；M3：`open` 支持 `http://`；M5：`task` 子命令、`taskcenter` 命令；M6：`--no-js`；M7：`kb` 子命令；M8：`api` 子命令。**M3（v1.3 追记，P02/P04/P07）**：`system_font_dirs()` 与 `FONT_CANDIDATES` 迁到 `zl-platform::font`，本 crate 用 `pub use` 再导出（**调用点与签名不变**）；`FontLoadError` 与 `load_font_detailed` 迁到 `zl-text::font`（新模块），本 crate 同样 `pub use` 再导出；`resolve_link` 改走 `zl-platform::path` 的跨平台解析（`file://`、盘符、UNC、`..` 归一）；无窗口平台自动降级到 headless 渲染 | M1/M2/M3–M8 | 无 |

### 3.2 新增 crate

| crate | 职责 | 依赖的自家 crate | 第三方依赖 | 里程碑 |
| --- | --- | --- | --- | --- |
| `zl-inflate` | DEFLATE 解码（存储/固定/动态 Huffman）、gzip 头解析；`inflate(data, max_out)` | 无 | 无 | M3 |
| `zl-net` | `url.rs`、`mime.rs`、`charset.rs`（**v1.3 追记 P05**：增 GB18030/GBK）、`headers.rs`、`cookie.rs`（纯函数）、`http.rs`（HTTP/1.1，`std::net`）、`tls.rs`（**v1.3 追记 P06**：TLS Provider 抽象 trait + 平台适配器）、`tls/schannel.rs`（Windows SChannel 适配器，零 `unsafe`） | `zl-inflate`、`zl-platform`（**v1.3 追记 P06**：仅为取用 SChannel 后端，见下方「依赖方向说明」） | TLS 跨平台方案后置（N4 已裁定） | M3 |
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
| `zl-semantic` | `snapshot.rs`、`locator.rs`、`extract/*`、`model.rs`、`model/{gate,remote}.rs`、`SCHEMA.md` | `zl-dom`、`zl-css`、`zl-layout`、`zl-json`、`zl-net`、`zl-task`（**裁定 D-25**：`TaskId`/`DocId`/`ExtractTemplate` 由任务层提供；主理人已核实无环，见 `docs/11-m7-design.md` §11） | 无（模型是远端接口） | M7 |
| `zl-kb` | `record.rs`、`schema.rs`、`store.rs`、`index.rs`、`query.rs` | `zl-json`、`zl-principal`、`zl-semantic`（**裁定 D-25**：复用语义层 `Source`/`NodeLocator`，避免双份 schema；主理人已核实无环，见 `docs/11-m7-design.md` §11） | 无 | M7 → M8 |
| `zl-api` | `methods.rs`、`dispatch.rs`、`errors.rs`、`tokens.rs`、`local_server.rs` | `zl-kernel`、`zl-json`、`zl-principal`、`zl-ipc` | 无 | M8 |
| `zl-mcp` | `jsonrpc.rs`、`server.rs`、`tools.rs`；bin `zhulong-mcp` | `zl-api`、`zl-json` | 无（依赖 Q9） | M8 |
| `zl-wasm` | `lib.rs`、`host.rs`、`component.rs`、`meter.rs`（歧义 B 已定稿：含 `lib.rs`，以 §7.8 与 `docs/13-m8-design.md` §4.3 为准） | `zl-json`、`zl-semantic`、`zl-task` | **`wasmi`（需用户批准）** | M8 |
| `zl-node` | `registry.rs`、`migrate.rs`；bin 放在 `crates/zhulong-node/src/main.rs`（内核 + TCP 服务端） | `zl-ipc`、`zl-task`、`zl-json`、`zl-sched`、`zl-kernel` | 无 | M9 |

### 3.3 crate 根的统一约定

每个新 crate 的 `lib.rs` 第一行 `#![forbid(unsafe_code)]`、第二行 `#![warn(missing_docs)]`（与现有 crate 一致）；`Cargo.toml` 用 `version.workspace = true` 等三个 workspace 字段；workspace 成员仍为 `crates/*`，新增 crate 自动纳入。

### 3.4 平台层的三层分层与 trait 清单（v1.3 新增）

#### 3.4.1 为什么要改

现状（已核对源码）：

- `crates/zl-platform/src/lib.rs` 顶部写「这是整个内核里**唯一**含有 `unsafe` 的 crate，且 `unsafe` 全部封闭在私有的 `win32` 模块里」，并用 `#[cfg(windows)] pub use win32::Window;` / `#[cfg(not(windows))] pub use stub::Window;` 直接把**具体类型**当成平台抽象暴露出去——平台层没有 trait，「换后端」等于「换 crate 里的 re-export」。
- `crates/zl-platform/src/stub.rs` 的 `Window` 是全空实现，`open` 返回中文错误「当前平台暂不支持窗口（M0 只实现了 Windows）」。
- 全仓 `cfg(...)` **只出现在 `zl-platform/src/lib.rs` 的两处**；其余 9 个 crate 没有任何平台分支——这是好消息：内核层天然跨平台，不需要重写，只需要**把边界显式化并加上护栏**。
- `crates/zhulong/src/lib.rs` 的 `system_font_dirs()` 硬编码 `C:\Windows\Fonts`（外加 `%WINDIR%`/`%LOCALAPPDATA%` 与 `~/.fonts`）；`FONT_CANDIDATES` 是一张 Windows 字体名列表。

结论：**内核层不需要为跨平台重写，需要的是「把平台边界抽成 trait + 把字体/路径这类平台知识下沉到平台层 + 加静态检查护栏」**。本轮（M3 批次 A/B/C）只做这件「地基」，X11 窗口后端独立立项（P11）。

#### 3.4.2 三层与它们的边界

```
┌──────────────────────────────────────────────────────────────┐
│ L1 内核层（零平台分支、零 unsafe）                             │
│ zl-html zl-dom zl-css zl-layout zl-paint zl-text zl-engine     │
│ zl-geom zl-json zl-inflate zl-net(纯协议) zl-netctx zl-task …  │
└───────────────────────────┬──────────────────────────────────┘
                            │ 只依赖 L2 的 trait 与数据类型
┌───────────────────────────▼──────────────────────────────────┐
│ L2 平台抽象层 `zl-platform`（安全、零 extern、零裸指针）        │
│ WindowBackend · EventSink · EventSource · FontLocator          │
│ TlsProvider · 字体目录候选表 · file:// 归一 · 数据目录          │
└───────────────────────────┬──────────────────────────────────┘
                            │ 只被 L3 实现
┌───────────────────────────▼──────────────────────────────────┐
│ L3 平台实现层 `zl-platform/src/` 下的后端文件（唯一允许 unsafe）│
│ win32.rs（已落地）· schannel.rs（P06）· x11.rs（P11 之后）      │
│ stub.rs（无窗口降级）· quota.rs 等安全模块（禁止 unsafe）       │
└──────────────────────────────────────────────────────────────┘
```

| 层 | 允许出现 | 禁止出现 |
| --- | --- | --- |
| L1 内核层 | `std` 的跨平台子集；`#[cfg(test)]` | `unsafe`；`cfg(target_os)` / `cfg(windows)` / `cfg(unix)`；直接读 `WINDIR`/`HOME`/`XDG_*` 等平台环境变量做平台判断；`extern "C"` |
| L2 平台抽象层 | 安全 trait、纯函数、平台无关的候选表 | `unsafe`；`extern` 声明；裸指针；`cfg(target_os)`（后端选择集中在**一个**函数里，见 3.4.4） |
| L3 平台实现层 | `unsafe`、`extern`、裸指针、系统调用 | 业务语义（不得引用 `zl-task`/`zl-netctx`/`zl-html` 等）；跨后端互相调用 |

#### 3.4.3 trait 清单

| trait | 所在 | 职责 | 为什么需要它 |
| --- | --- | --- | --- |
| `WindowBackend` | `zl-platform/src/traits.rs` | 窗口能力：打开、尺寸、上屏、标题、光标、重绘、读像素 | 让「窗口」成为可替换后端而不是 `cfg` re-export；X11 后端（P11）落地时**不改**上层任何一行 |
| `EventSink` | `zl-platform/src/traits.rs` | 事件汇入点：`push(Event)` | 把「系统事件 → 内核事件」的翻译与「事件消费方」解耦；Win32/X11 后端各自入队，测试可注入合成事件 |
| `EventSource` | `zl-platform/src/traits.rs` | 事件取出点：`poll_event()` / `wait_event(timeout)` | `Window` 门面实现它；M6 的 `Window::wait_event(timeout)`（内核事件循环）有地方落 |
| `FontLocator` | `zl-platform/src/font.rs` | 系统字体发现：字体目录、候选文件名、按家族名扫描；**失败要带原因**（`zl_text::FontLoadError` 三分类），不能只回 `Option` | 把「Windows 字体名列表」变成「按平台选目录 + 候选 + 家族名回退」的跨平台策略（P02）；并让 Linux 上「CFF 不支持」这类真问题不被掩盖（R28） |
| `TlsProvider` | `zl-net/src/tls.rs`（trait 定义在业务侧，注入点） | TLS 握手：把 `TcpStream` 升级成加密流 | M3 的 `https://` 需要一个**可替换**的安全传输；Windows 用 SChannel（P06），Linux 本轮明确报错，未来可换 `rustls`（N4 已裁定后置） |
| `TlsStream` | `zl-net/src/tls.rs` | 加密流：`Read + Write` + `alpn()` | 与 `TlsProvider` 配对；HTTP 层只认它，不认 SChannel |

> **依赖方向说明（v1.3 裁定）**：`TlsProvider` **定义在 `zl-net`**（业务侧持有抽象、注入点在那里），SChannel 的 FFI **实现在 `zl-platform`**（唯一允许 `unsafe` 的 crate），两者之间的**适配器**（一层安全胶水，约 30 行、零 `unsafe`）放在 `zl-net/src/tls/schannel.rs`。代价是 `zl-net` 新增对 `zl-platform` 的依赖——这是**向下依赖**，方向正确；若反过来让 `zl-platform` 依赖 `zl-net`，会形成「平台层依赖业务层」的反向依赖，且 `zl-net` 将来若要用平台熵会成环。此代价仅是编译期的传递依赖，**无运行时开销、无第三方包**；本轮接受。

> **传递依赖的实际规模（v1.3 追记 D 追加，2026-11-27，主理人核实）**：`zl-platform` 依赖 `zl-paint` 的**唯一原因是 `Canvas` 类型**——`traits.rs:19`、`win32.rs:22`、`stub.rs:9`、`lib.rs:23` 四处都在 `use zl_paint::Canvas;`（`WindowBackend::present` 与 `read_pixel` 需要它）。于是 `zl-net → zl-platform` 会**传递拖进整条渲染栈**：`zl-net → zl-platform → zl-paint → {zl-text, zl-layout, zl-css} → zl-geom`。**方向本身没错**（适配器在 `zl-net` 侧，`zl-net → zl-platform` 是必然的），**真正的问题是 `zl-platform` 这个 crate 内部混了两层职责**——L2 平台抽象层（`path.rs` 路径 ↔ `file:` URL、`traits.rs` 的 trait，纯 std、零 unsafe、零 extern）与 L3 平台实现层（`win32.rs` / `stub.rs` / 未来的 `schannel.rs` / `x11.rs`，需要 `Canvas`，因而依赖 `zl-paint`）。所以「`zl-net` 依赖了平台层」的观感，实际是「`zl-net` 依赖了一个把抽象层与实现层混在一处的 crate」。已登记为 **R30**（风险等级：中，**本轮不处置，仅登记**）；将来若需要，可把 `zl-platform` 拆成 `zl-platform`（L2 抽象 + 路径）与 `zl-window`（L3 窗口实现，依赖 `zl-paint`），但**那会增加 crate 数量，属范围变更，须经主理人批准**。

> **v1.3 追记 C 补充（批次 B 工程师提问时再次确认）**：把 trait **也**放进 `zl-platform`（于是 `zl-net` 依赖 `zl-platform` 并实现它）在**依赖方向上同样成立**，本设计**仍不采用**，理由是**职责**而非方向：`zl-platform` 是「OS 接缝层」，只提供窗口、字体、路径、TLS 这类**平台能力**；`TlsProvider` 是「内核与传输层之间的契约」，它的**注入点在 `zl-net` 的 `HttpClient` 上**。契约归契约、平台实现归平台实现——这与 §3.4.2 的「trait 定义在 L2、实现在 L3」是同一个原则，只是 L2 在这里指的是**业务侧**的 L2（`zl-net`）。

#### 3.4.4 后端选择点

平台分支**只允许出现在一个地方**：`zl-platform/src/lib.rs` 里的后端选择函数（`#[cfg(windows)]` / `#[cfg(not(windows))]` 各一支），以及 L3 后端文件内部的 `#[cfg]`。其余任何 crate 出现 `cfg(target_os)` 视为违规，由 P08 的静态检查护栏拦截。

| 平台 | 窗口后端 | 字体后端 | TLS 后端 |
| --- | --- | --- | --- |
| Windows | `win32.rs`（已落地） | `font.rs` 的 Windows 目录表 | `schannel.rs`（P06） |
| Linux（X11 会话） | `x11.rs`（P11 立项后实现；本轮仍是 `stub`） | `font.rs` 的 Linux 目录表 | **无**：返回 `TlsError::Unsupported`（「当前平台暂不支持 TLS」） |
| Linux（无桌面会话 / 容器 / CI） | `stub.rs`（无窗口）→ 触发 headless 降级（P07） | 同上 | 同上 |
| 其他（国产 OS 的服务器版等，同为 Linux 内核） | 同 Linux | 同 Linux | 同 Linux |

#### 3.4.5 不破坏 M2 外壳 API 的做法

`zl-platform::Window` 从「按平台 re-export 的具体类型」改成「**门面 + `Box<dyn WindowBackend>`**」：

- 门面保留**全部七个方法**与既有签名（§5.6 有完整签名）；`Window::open` 仍返回 `Result<Window, String>`（M2 的 `zhulong::run_window` 用 `?` 直接透传 `String`，改类型会波及 `run_window` 的返回类型，收益不抵成本；新增 API 一律用 `PlatformError`）。
- 构造时按 3.4.4 的表选后端；选不到可用后端时返回**明确的简体中文错误**（不再是「M0 只实现了 Windows」这种过时措辞）。
- `Event` / `Key` / `Cursor` 三个枚举**不加不加不改**——它们是内核语义，不是平台语义；平台后端负责把系统事件翻译成它们。

#### 3.4.6 静态检查护栏（规则先定，P08 落地）

| 检查 | 规则 | 违反示例 |
| --- | --- | --- |
| 1. `unsafe` 边界 | 扫描 `crates/**/*.rs`：除白名单文件外，出现 `unsafe` 关键字即失败。白名单 = `crates/zl-platform/src/win32.rs`、`crates/zl-platform/src/schannel.rs`、`crates/zl-platform/src/x11.rs`（未来） | 在 `zl-text/src/lib.rs` 里写 `unsafe` |
| 2. 平台分支边界 | 扫描 `crates/**/*.rs`：除 `crates/zl-platform/src/` 下的文件外，出现 `cfg(target_os` / `cfg(windows)` / `cfg(unix)` / `cfg(target_family` 即失败 | 在 `zl-net/src/http.rs` 里写 `#[cfg(windows)]` |
| 3. 第三方依赖 | `cargo tree` 中只允许白名单包（本项目当前为空，见 §8） | 引入未批准的 crate |
| 4. 平台环境变量 | 扫描 `crates/**/*.rs`（`zl-platform/src/font.rs`、`zl-platform/src/path.rs` 除外）：出现 `"WINDIR"`、`"LOCALAPPDATA"`、`"XDG_DATA_HOME"` 等字面量即失败 | 在 `zhulong/src/lib.rs` 里读 `WINDIR` |
| 5. **系统调用绑定边界**（v1.3 追记） | `extern "system"` / `extern "C"` 块与 `#[link(name = "…")]` 属性只能出现在 `crates/zl-platform/src/` 下的平台实现文件内（白名单同第 1 条） | 在 `zl-net/src/tls.rs` 里写 `#[link(name = "secur32")] extern "system" { … }` |
| 6. **`unsafe` 块的安全说明**（v1.3 追记 D 追加） | 扫描 `crates/**/*.rs`：**每一个 `unsafe` 块的前一行（或其紧邻的注释块内）必须出现 `// SAFETY:` 注释**，否则失败。只对含 `unsafe` 块的文件生效 | 在 `crates/zl-platform/src/schannel.rs` 里写 `unsafe { … }` 却没有 `// SAFETY:` 注释 |

**第 5 条为什么要有**：`unsafe` 与「系统调用绑定」是**两个不同的概念**，混为一谈会给出错误的约束。SChannel 是 Win32 API（`secur32`/`crypt32`），但它**不住在 `win32.rs` 里**——`win32.rs` 已经是 514 行且职责是窗口与配额，塞进 TLS 会让「一个文件一个职责」破产。于是设计取：

- **按文件划职责**：`win32.rs`（窗口 + 配额）、`schannel.rs`（TLS）、`x11.rs`（未来的 X11）、`stub.rs`（降级）。
- **按层划 `unsafe`**：`unsafe` 与系统调用绑定**只允许出现在平台实现层目录内**，白名单按**文件**列出。

因此本设计**不设**「Win32 API 只能出现在 `win32.rs`」这条规则（那是把「职责」与「权限」混为一谈）；**第 1 条与第 5 条用同一份白名单**，只是分别卡 `unsafe` 关键字与 `extern`/`#[link]` 绑定。

**第 6 条为什么要有（v1.3 追记 D 追加，2026-11-27，主理人裁定）**：§9.5 早就写了「**每个 `unsafe` 块前必须有 `// SAFETY:` 注释**」——但**此前没有任何护栏在管这条约定**，它只是一句口头规矩，人一忙就漏；而 `// SAFETY:` 注释正是「这段 `unsafe` 为什么是安全的」的唯一书面理由，漏了它，代码审查时读者只能靠猜。第 6 条把它变成**可机械检查**的约束：取每个 `unsafe {` 块的**紧邻上文**（允许其上一行是注释块中的一行），要求出现 `// SAFETY:`。`win32.rs` 早就守住了这条（现有块都带 `// SAFETY:`），所以补进去**不会产生历史欠账**，反而把既有约定变成**全仓回归防线**——批次 C 新写的 `schannel.rs` 会被同一条规则自动覆盖。

**实现位置**：护栏落在仓库内的一个集成测试 **`crates/zl-platform/tests/cross_platform.rs`**（批次 A 已落地雏形：已实现「Windows 专属 API 与盘符路径」四条检查，含 `std::os::windows` / `winapi` / `windows-sys` / `"C:\\` 字面量 / 反斜杠拼路径 / 路径里的 `.exe`）。P08 在**同一个文件**上扩出上面**六条**规则，不再另起一个并行的 `scripts/check_platform.sh`——两套护栏并存等于两套规则漂移。`cargo tree` 白名单（第 3 条）需要 `cargo metadata`，**不进这个测试**，由 CI 作业单独跑：作业名 `check-platform`（跑规则 ①②④⑤⑥）与 `check-deps`（跑规则 ③），与 §3.6.3 的 CI 矩阵、P08/P09 任务书一致。

### 3.5 Linux 与国产操作系统适配矩阵（v1.3 新增）

#### 3.5.1 目标发行版与它们的共同点

| 发行版 | 定位 | 内核 | 桌面 | 本轮适配结论 |
| --- | --- | --- | --- | --- |
| 统信 UOS（桌面版 / 服务器版） | 国产化替代主力 | Linux | 桌面版 X11 + Wayland 并存 | 桌面版：与通用 Linux 同等对待（P02/P03 决定中文能否显示）；服务器版：无桌面会话 → 走 headless 降级（P07） |
| 银河麒麟 Kylin（桌面版 / 服务器版） | 政企常见 | Linux | 桌面版 X11 为主，新版有 Wayland | 同上；Kylin 桌面版自带字体多以 CFF 发行 → **P03 是硬前提** |
| openEuler（社区版 / Embedded） | 生态底座 | Linux | 通常无桌面（服务器/容器） | headless 优先（P07）；Embedded 的资源受限 → `x86_64-unknown-linux-musl` 静态目标（P09） |
| Anolis OS（龙蜥） | 阿里系 | Linux | 服务器为主 | 同 openEuler；额外注意 glibc 版本与 `x86_64`/`aarch64` 双架构 |
| OpenCloudOS | 腾讯系 | Linux | 服务器 / 桌面 | 同上 |
| Deepin（深度） | 桌面友好 | Linux | 桌面版 X11 + Wayland | 桌面版字体较全（含思源），CFF 需求同样存在 |

**共同点（三条，构成本项目在国产环境里的机会）**：

1. **都以 Linux 内核为基**。只要内核层保持零平台分支（§1.2 L1 规则），**一份源码即可覆盖全部目标发行版**——这是与「每个 OS 一套代码」路线最本质的区别。
2. **服务器端多为 headless**。这与内核的 Headless 模式（E14/M7）**天然契合**：国产 OS 的服务器版、容器、CI 里没有 X11/Wayland，但内核本来就能在没有窗口的情况下渲染、导出、抽取语义。**「无窗口」在这里不是缺陷，是交付形态的切换**（详见 R22）。
3. **架构多样**（x86_64 / aarch64 / loongarch64 /  riscv64）。本项目**零第三方依赖**，交叉编译只需要 `rustup target add` + 一个 C 链接器，**不需要 vendoring 依赖、不需要联网拉包**——这是国产化离线部署环境的显著优势（详见 §3.6）。

**桌面环境的现实**：国产 OS 的桌面版多为 **X11 与 Wayland 并存**，新版本（如统信 UOS 20+、Kylin V10 SP3、Deepin 23+）**有明显的 Wayland 倾向**。这决定了 X11 后端的形态选择：走 **XWayland 兼容层**可以在 Wayland 会话里跑 X11 客户端（假设兼容层存在且完整，见 R24），但这不是产品可以控制的假设。因此 P11 的立项文档必须同时给出「X11 only」「X11 + XWayland 优先」「Wayland 原生」三条路线（见 N20）。

#### 3.5.2 逐项适配情况

| 维度 | Windows 现状 | Linux / 国产 OS 的差异 | 本轮设计 | 落地任务 | 风险 |
| --- | --- | --- | --- | --- | --- |
| **窗口** | `win32.rs` 直接实现 | 无 X11/Wayland 后端；服务器版无桌面会话 | `WindowBackend` trait；`stub.rs` 降级；headless 出 PNG；X11 独立立项 | P01 P07 P11 | R22 R24 |
| **字体发现** | `%WINDIR%\Fonts` + 候选文件名 | 目录约定不同（`/usr/share/fonts` + `truetype/`、`opentype/` 子目录）、字体文件分散、命名不统一（`NotoSansCJK-Regular.ttc` / `NotoSansCJKsc-Regular.otf` / `SourceHanSansSC-Regular.otf` / `wqy-microhei.ttc` / `ukai.ttc` / `uming.ttc`）、**用户级目录是 `~/.local/share/fonts` 与 `~/.fonts`** | `FontLocator` trait：按平台的目录表 + 候选表 + **家族名扫描回退** | P02 | R25 R28 |
| **字体轮廓格式** | `simhei.ttf`/`msyh.ttc`/`simsun.ttc` 都是 glyf | **Noto Sans CJK / 思源黑体的 OTC/OTF 是 CFF 轮廓** → 当前 `zl-text` 加载失败 → 中文全是方框 | 新增 `zl-text/src/cff.rs`；`Font` 门面按 sfnt 版本自动选解析器；过渡期把文泉驿（TrueType）排候选首位 | **P03** | **R28** |
| **路径 / `file://`** | 盘符 `C:\` | 无盘符、根路径 `/`、大小写敏感、`~` 展开 | `zl-platform/src/path.rs`：`file://` ↔ 路径双向、`..`/`.` 归一、**百分号双向编解码**、UNC | P04 | — |
| **数据目录** | `%LOCALAPPDATA%\zhulong\` | `$XDG_DATA_HOME`（缺省 `~/.local/share/zhulong/`） | 同上，集中在一个函数里 | P04 | — |
| **字符集** | windows-1252 / UTF-8 | **GB2312/GBK/GB18030 仍是国内站点与本地 HTML 的常见编码** | `zl-net/src/charset.rs` 增 GB 系解码（自研表或 `encoding_rs`，见 N18） | P05 | **R23** |
| **区域与编码环境变量** | `WINDIR`/`LOCALAPPDATA` | `LANG`/`LC_ALL`/`LC_CTYPE`（影响默认编码与 `std::env` 的行为）、`HOME`、`XDG_*` | 统一在 `zl-platform` 读取；**其他 crate 不得直接读**（§3.4.6 第 4 条） | P01 P04 P08 | — |
| **TLS** | SChannel（用户已批） | 本轮无后端 | `TlsProvider` trait；Linux 返回 `Unsupported` + 清晰中文说明 | P06 | R27 |
| **终端 / headless 运行** | 有桌面会话 | 服务器版、容器、CI 无 `DISPLAY`/`WAYLAND_DISPLAY` | `Window::open` 的错误说明「为什么」；`zhulong --headless` 出 PNG | P07 | R22 |
| **换行符** | 仓库内是 LF，Windows 工具链默认也产出 LF（`.gitattributes` 未强制） | 同样是 LF；用户自备的 HTML 可能是 CRLF | P04 顺带核对文本节点里的 `\r\n` 是否产生双空格 | P04 | — |
| **构建目标** | `x86_64-pc-windows-msvc` | `x86_64/aarch64/loongarch64` + musl | 见 §3.6 | P09 | R29 |

#### 3.5.3 国产 OS 里最可能出问题的三处（与对策）

| # | 问题 | 为什么最容易出问题 | 现象 | 对策 |
| --- | --- | --- | --- | --- |
| **1** | **中文字体「找得到但读不懂」**（CFF 轮廓） | Noto Sans CJK 与思源黑体是 Linux 桌面版的事实标准字体，但它们的 OTC/OTF 发行版用 **CFF 轮廓**；`zl-text` 只支持 glyf。**文件存在 ≠ 能加载**，而现有 `resolve_text_engine` 的错误提示是「候选字体都无法加载」，用户只会看到「回退到点阵字体：中文将显示为方框」——**问题被掩盖成了提示** | 中文全是方框；命令行只给一行 `note`，容易被忽略 | **P03**（CFF/OTTO 支持）是硬前提；**P02** 的错误提示必须把「文件找到了但格式不支持（OTTO/CFF）」单独列出来（区分「没找到」与「不支持」，§7.10 P02 验收）；过渡期候选表把文泉驿（TrueType）排最前 |
| **2** | **GB18030 / GBK 缺失导致中文站点乱码** | 国内站点与政务/教育/金融站点至今仍有大量 GB2312/GBK 页面；`charset.rs` 现在只有 UTF-8/UTF-16/windows-1252。乱码**不会报错**，只会显示错字，排障成本高 | 页面中文变成「锟斤拷」或乱码方块 | **P05**；`Content-Type` 里的 `charset=gb2312/gbk` 要映射到 GB18030 解码；无法识别时**在状态栏显式提示「按 X 编码解码」**，而不是静默容错（§7.10 P05 验收） |
| **3** | **没有图形会话（服务器版国产 OS / 容器 / CI）** | 国产 OS 的服务器版（openEuler、Anolis、UOS 服务器版、Kylin 服务器版）与容器环境都没有 X11/Wayland；`Window::open` 会失败 | `zhulong open` 直接报错退出，自动化流程中断 | **P07** headless 降级：`open` 失败不退出，改为离屏渲染出 PNG 并打印路径；这条路径与 M7 的 Semantic 模式同源（同一个 `Canvas`），**是能力切换而不是功能缺失**（R22） |

> 补充观察（不列入前三但需记账）：**Wayland 会话下的 XWayland 假设**（R24）——X11 后端在纯 Wayland 会话里能否工作，取决于发行版是否提供并默认启用 XWayland；这不是本项目能控制的假设，只能通过 P11 的立项文档把「Wayland 原生」列为独立选项并让用户拍板（N20）。

### 3.6 构建目标矩阵与 CI 展望（v1.3 新增）

#### 3.6.1 目标三元组

| 目标 | 对应硬件 / 场景 | 工具链前置 | 可行性 | 状态 |
| --- | --- | --- | --- | --- |
| `x86_64-unknown-linux-gnu` | 通用 x86_64 服务器与桌面（绝大多数国产 OS 的默认架构） | `rustup target add`（host 同架构，**无需额外工具链**）+ 系统 `cc` | **直接支持** | P09 落地并进 CI |
| `aarch64-unknown-linux-gnu` | 鲲鹏、飞腾；Anolis OS / UOS 的 ARM 版 | `rustup target add` + `gcc-aarch64-linux-gnu`；设 `CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER=aarch64-linux-gnu-gcc` | 支持（需交叉工具链） | P09：CI 只交叉编译不运行 |
| `x86_64-unknown-linux-musl` | **静态链接**部署：容器镜像、离线环境、国产化一体机 | `rustup target add` + `musl-tools`（`musl-gcc`）；设 `CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER=musl-gcc` | 支持 | P09：CI 用容器构建；**国产环境离线部署的主推目标** |
| `loongarch64-unknown-linux-gnu` | **龙芯**（自主 CPU 路线） | `rustup target add`（Rust 1.74+ 官方 tier-2）+ `loongarch64-linux-gnu-gcc`；工具链可得性弱于前三者 | 支持但**工具链链可得性待核实**（R29） | P09：CI 交叉编译；列为「尽力而为」 |
| （可选）`riscv64gc-unknown-linux-gnu` | 平头哥等 RISC-V | 同上，交叉工具链 | 待评估 | 不排期 |
| （可选）`aarch64-unknown-linux-musl` | ARM + 静态链接 | `musl-cross` | 待评估 | 不排期 |
| `x86_64-pc-windows-msvc` | 现状 | Visual Studio Build Tools | 已支持 | 现有 CI |

#### 3.6.2 为什么本项目的交叉编译特别可行

这是「零第三方依赖」原则在本轮的一个**额外兑现**，值得写进设计：

1. **无 vendoring 负担**：常见的交叉编译痛点是「目标平台的依赖也要拉一份」。本项目 `Cargo.lock` 里**没有任何第三方包**，因此 `cargo build --target …` 只需要目标 `std` 与一个链接器，**不联网、不拉包、不编译 C 依赖**。
2. **不与原生代码冲突**：本项目唯一的原生交互面是 Win32 FFI（在 `win32.rs` 里手写声明，链接到系统 `user32`/`gdi32`/`kernel32`）与未来的 X11 FFI（链接系统 `libX11`）。这些**都是目标平台本来就有的系统库**，交叉编译时只需目标平台的 `.so` 存根（`libX11-dev` 的头文件 + 库），不需要额外第三方 crate。
3. **对国产环境的直接价值**：
   - **离线部署**：`x86_64-unknown-linux-musl` 产出的静态二进制不依赖目标机的 glibc 版本（国产 OS 常见 glibc 2.17–2.28 跨度），「拷过去就能跑」，省掉现场编译。
   - **自主 CPU**：龙芯/鲲鹏上零第三方依赖意味着没有「某个 crate 不支持这个架构」的阻塞。
   - **可审计**：全部源码可审，符合信创场景的供应链要求。
4. **限制**：Windows-only 的 SChannel 后端在 Linux 目标上编译为 stub（P06）；反过来，**SChannel 的 `unsafe` 代码不进入 Linux 产物**——这正是三层分层的收益。

#### 3.6.3 CI 展望

| CI 作业 | 内容 | 依赖 |
| --- | --- | --- |
| `build-windows` | `cargo test --workspace` + `cargo build --release`（现有） | — |
| `build-linux` | Ubuntu runner 上 `cargo test --workspace` + `cargo build --release` | P08（先过护栏） |
| `build-musl` | 容器内 `cargo build --target x86_64-unknown-linux-musl --release` | P08 |
| `cross-aarch64` | 交叉编译（**只编不跑**），产物归档 | P08 |
| `cross-loongarch64` | 交叉编译（**只编不跑**，工具链不可用时**跳过而非失败**） | P08 |
| `check-platform` | 规则 ①②④⑤⑥：`cargo test -p zl-platform --test cross_platform`（`unsafe` 边界、平台分支边界、平台环境变量、系统调用绑定边界、`unsafe` 块安全说明） | P08 |
| `check-deps` | 规则 ③：`cargo tree` / `cargo metadata` 第三方依赖白名单（需要 `cargo metadata`，**不进集成测试**，单独作业） | P08 |
| `render-baseline` | Linux 上跑 B10 的 10 张 PNG 基线（夹具字体，跨机一致） | P10 |
| `docs-check` | 链接与编号一致性（本轮手工核对，暂不自动化） | — |

**`check-platform` 与 `check-deps` 为什么是两个作业（v1.3 追记 B，2026-11-27 修订）**：§3.4.6 的六条规则里，**只有第 3 条（第三方依赖白名单）需要 `cargo metadata` / `cargo tree`**——它要在**全 workspace** 范围上枚举依赖树，而 `cross_platform.rs` 是一个 crate 内的集成测试，要拿到完整依赖树就得把 `cargo metadata` 的输出读进来，既慢又脆（输出格式随 Cargo 版本变）。因此口径定为：**规则 ①②④⑤⑥ 进集成测试（作业 `check-platform`），规则 ③ 单独一个作业（作业 `check-deps`）**。两个作业名以本表为准，P08 任务书与 P09 的 CI 矩阵都引用这两个名字。

**渲染基线跨机一致的注意点**：B10 的基线用仓库内程序化夹具字体（`zl-text/tests/fixtures/tiny.ttf`），与系统字体无关，因此**理论上跨机逐字节一致**；但仍有两处可能的差异源：**浮点运算差异**（不同平台的 `f32` 运算在边界值上可能有 ULP 级差异，§9.3 已记录跨平台浮点一致性是 R12）和 **PNG 编码器输出差异**。P10 的验收就是区分这两者：编码器差异 → 改口径为「解码后逐像素比较」；布局差异 → **一律算回归**，必须定位到具体几何原因。

---

## 4. 文件列表（新增文件）

路径相对仓库根；现有 crate 只列新增文件。

| crate | 文件 | 里程碑 |
| --- | --- | --- |
| `zl-text` | `src/sfnt.rs` `src/glyf.rs` `src/cmap.rs` `src/raster.rs` `src/shape.rs` `src/truetype.rs`；测试 `tests/fixture.rs` `tests/paint_blend.rs` `tests/system_fonts.rs` `tests/support/tiny_font.rs`（夹具生成器）`tests/fixtures/tiny.ttf` `examples/gen_tiny_fixture.rs`；**v1.3（P03/P02）**：`src/cff.rs` `src/font.rs`（`Font` 门面按 sfnt 版本选 glyf/CFF 解析器；`FontLoadError` 三分类 + `load_font_detailed`，从 `zhulong` 移入）、`tests/support/cff_font.rs`（CFF 夹具生成器）`tests/fixtures/cff_mini.otf` `examples/gen_cff_fixture.rs` | M1（已落地）/ M3（P02/P03） |
| `zl-css` | `src/position.rs` `src/flex.rs`（**M2 已落地**）；`tests/selector_parse.rs`（M7） | M2/M7 |
| `zl-layout` | `src/margin.rs` `src/float.rs` `src/positioned.rs` `src/flex.rs` `src/overflow.rs`（**M2 已落地**）；`src/table.rs`（**B09 延后，本轮未创建**）；`src/incremental.rs`（M4） | M2/M4 |
| `zl-dom` | `src/dirty.rs` `src/path.rs` | M4/M7 |
| `zl-html` | `src/scripts.rs` | M6 |
| `zl-engine` | `src/styled.rs` `src/paint.rs`（M5；M2 直接在 `src/lib.rs` 改 `Page` 的视口/滚动/命中，未新建文件） | M5 |
| `zl-paint` | `src/region.rs`（M4；M2 裁剪/滚动条占位/平移直接落在 `src/lib.rs`） | M4 |
| `zl-platform` | `src/quota.rs` `src/window_set.rs`（M5/M6/M8）；M2 在 `src/lib.rs`、`src/win32.rs`、`src/stub.rs` 修改（`Key` 四个新枚举与翻译），无新增文件；**批次 A 已落地** `tests/cross_platform.rs`（跨平台护栏雏形，P08 在同一文件上扩展）；**v1.3（P01/P02/P04/P06）**：`src/traits.rs`（`WindowBackend` `EventSink` `EventSource`）`src/font.rs`（`FontLocator` + 跨平台目录/候选表；`FontLoadError` 在 `zl-text`，此处只用）`src/schannel.rs`（Windows TLS 后端，**`unsafe` 白名单文件**；**TLS 抽象 `TlsProvider` 在 `zl-net/src/tls.rs`，本 crate 不再设 `src/tls.rs`**）`src/path.rs`（`file://` ↔ 路径、`..` 归一、数据目录）`tests/font_dirs.rs` `tests/path.rs`（P02/P04） | M2/M3/M5/M6/M8 |
| `zl-inflate` | `src/lib.rs` `src/huffman.rs` `src/gzip.rs` `tests/vectors.rs` | M3 |
| `zl-net` | `src/lib.rs` `src/url.rs` `src/mime.rs` `src/charset.rs` `src/headers.rs` `src/cookie.rs` `src/http.rs` `src/tls.rs`（可选）`tests/http_server.rs`；**v1.3（P05/P06）**：`src/tls/schannel.rs`（SChannel 适配器，零 `unsafe`）、`tests/charset_gb.rs`（GB18030/GBK 测试）`tests/tls_unsupported.rs`（无 provider 时的 `Unsupported` 路径） | M3 |
| `zl-principal` | `src/lib.rs` `src/policy.rs` `src/approval.rs` `src/token.rs` | M3/M5/M8 |
| `zl-netctx` | `src/lib.rs` `src/store.rs` `src/context.rs` `src/registry.rs` `src/log.rs` `tests/isolation.rs` | M3 |
| `zl-json` | `src/lib.rs` `src/value.rs` `src/parse.rs` `src/write.rs` `tests/conformance.rs` | M5 |
| `zl-task` | `src/lib.rs` `src/id.rs` `src/budget.rs` `src/state.rs` `src/level.rs` `src/action.rs` `src/step.rs` `src/document.rs` `src/task.rs` `src/timeline.rs` `src/export.rs` `src/render_need.rs`（M7） | M5/M7 |
| `zl-sched` | `src/lib.rs` `src/queue.rs` `src/quota.rs` `src/runner.rs` `src/placement.rs`（M9） | M5/M9 |
| `zl-kernel` | `src/lib.rs` `src/kernel.rs` `src/loader.rs`（**M3 已落地**，C10）`src/events.rs` `src/headless.rs` `src/script_host.rs` `src/loop.rs`（M6）`src/semantic.rs` `src/takeover.rs` `src/kb_bridge.rs`（M7）`src/api_mount.rs`（M8）`src/node_server.rs`（M9）；`tests/document_loader.rs`（M3 已落地） | M3（雏形）→ M9 |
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
| `zhulong` | `tests/render_regression.rs`、`tests/snapshots/*.png`（**B10 已落地，10 页基线**）、`tests/browser_shell.rs`（**B12 已落地**）（M2；`src/lib.rs`、`src/main.rs` 直接修改）；`src/task_cmd.rs` `src/kb_cmd.rs` `src/api_cmd.rs` `src/taskcenter_app.rs` `tests/cli_compat.rs` `tests/headless_parity.rs`（M3–M8）；**批次 A 已落地** `FontLoadError` / `load_font_detailed`（P02 会移进 `zl-text::font` 后由本 crate 再导出）、跨平台 `system_font_dirs()` / `FONT_CANDIDATES`（P02 会移进 `zl-platform::font` 后再导出）；**v1.3（P07）**：`tests/headless_fallback.rs`（无窗口平台的离屏渲染降级） | M2/M3–M8 |
| `examples/`（仓库根） | `index.html`（中文首页）、`m2-margin.html`、`m2-position.html`、`m2-float.html`、`m2-flex.html`、`m2-overflow.html`、`m2-inline.html`（**B10/B12 已落地，6 个 M2 展示页 + 首页**） | M2 |
| 仓库根（v1.3 新增） | `rust-toolchain.toml`（目标工具链，P09）；`docs/12-build-targets.md`（构建目标与 CI 现状，P09）、`docs/13-x11-backend-design.md`（X11 后端立项设计，P11） | M3（P09）/ 立项（P11） |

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
    pub fn matching(&self, url: &Url, partition: Option<&str>) -> Vec<Cookie>;   // 纯读：domain-match + path-match；非 HTTPS 不返回 Secure Cookie
    pub fn insert(&mut self, cookie: Cookie, partition: Option<String>);         // 替换同名 (domain, path, name, partition) —— secure 不参与键（RFC 6265 §5.3）
    pub fn purge_expired(&mut self, now_ms: u64);
}
// zl-netctx/src/registry.rs
pub enum DenyReason { ProgramDefault, CrossPrincipal, NotFound }   // 拒绝的三种理由
pub enum BindDecision { Allow, NeedApproval(ApprovalKind), Deny(DenyReason), Gone(NetworkContextId) }
                                                                          // 四态：`Gone` **不是**拒绝的一种
pub enum BindError { NeedsApproval(ApprovalKind), Deny(DenyReason), Gone(NetworkContextId) }
pub fn check_bind(registry: &NetworkContextRegistry, principal: &Principal, id: NetworkContextId, policy: &TaskPolicy)
    -> Result<(), BindError>;   // 同主体 OK；人的上下文被 AI/程序绑定 → Err(BindError::NeedsApproval(kind))；
                                // 销毁的 id → Err(Gone(id))；从未创建过的 id → Err(Deny(NotFound))
// zl-netctx/src/context.rs
impl NetworkContext {
    pub fn request(&mut self, req: &Request, observer: &mut dyn RequestObserver) -> Result<Response, NetError>;
    pub fn now_ms(&self) -> u64;                     // 读注入的时钟
    pub fn set_clock(&mut self, clock: Box<dyn Clock>);
}
pub trait RequestObserver { fn on_request_headers(&mut self, bytes: usize); fn on_body_chunk(&mut self, bytes: usize) -> Result<(), NetError>; }
                                                                                  // 内核用它把流量记到 Task，并在超限时中止
// zl-net/src/http.rs
pub enum NetError { InvalidUrl(String), InvalidRequest(String), Dns { host: String, message: String },
                     Connect { address: String, message: String }, Timeout { message: String },
                     Protocol { message: String }, Io { message: String },
                     Unsupported { message: String }, Gone { message: String },
                     BodyTooLarge { limit: usize } }
                                                                                  // `InvalidUrl` = URL 本身不合法（解析失败、缺主机名）
                                                                                  // `InvalidRequest` = **调用方构造的请求**不合法（方法 / 请求目标 /
                                                                                  //   请求头名 / 请求头值）——**不是** URL 的问题（v1.3 追记 D）
                                                                                  // `Gone` = 上下文已销毁后的迟到请求（与 `BindError::Gone` 配对）；
                                                                                  //   `is_gone()` 供调用方分流
                                                                                  // `BodyTooLarge` = 响应体超过上限
// zl-netctx/src/store.rs
impl CookieStore {
    pub fn snapshot(&self) -> Vec<Cookie>;
    pub fn snapshot_with_partitions(&self) -> Vec<(Cookie, Option<String>)>;   // 克隆用：保住分区键
    pub fn snapshot_partition(&self, partition: Option<&str>) -> Vec<Cookie>;
}
// zl-net/src/cookie.rs（纯函数）
pub fn parse_set_cookie(header: &str, request_url: &Url) -> Option<Cookie>;
pub fn cookie_header<'a>(cookies: impl Iterator<Item = &'a Cookie>) -> String;
```

#### URL 的百分号编码不变式（v1.3 追记 D 追加）

**`zl_net::Url` 的 `path`、`query` 与 `fragment` 恒为 ASCII 的百分号编码形式**——解析时即完成规范化，不留「原始形态」与「线上形态」两份表示。

- **谁负责编码**：**URL 层**（`zl-net::url`）。**HTTP 层只负责拒绝**（`http.rs` 的 `find_illegal_target_char`），不再承担规范化职责——它保留下来是**纵深防御**：万一将来有人绕过 URL 层直接构造请求目标，仍然拦得住。
- **用什么编码**：**已有的** `zl_net::url::percent_encode(text, EncodeSet::Path / Query / Fragment)`——**零新增依赖、零新增编码器**。它的 `%` 语义正好满足「**已编码的不二次编码**」（`%` 不在编码集里）。
- **为什么必须在解析时规范化（而不是发请求时才编）**：`CacheStore` 用 `url.to_string()` 作缓存键（`zl-netctx/src/store.rs`）。若 `/中文` 与 `/%E4%B8%AD` 规范化后不等价，同一个资源会占**两条缓存条目**。解析时规范化保证「同一资源只有一个键」。
- **`decoded_path()` 不受影响**：它对已规范化的 `path` 再做一次百分号解码，仍得到原始的中文路径（`query` / `fragment` 要原始形态时用已公开的 `zl_net::url::percent_decode`）。

**编码顺序（v1.3 追记 D 补充一，主理人裁定）：先 `normalize_path`，再 `percent_encode`。**

- 顺序按 **WHATWG**：**点段处理在前、百分号编码在后**。两步的分工是——`normalize_path`（去点段、special scheme 的 `\`→`/`）处理**路径结构**，`percent_encode` 处理**字符集**。
- **为什么按 WHATWG 的这个顺序（准确的理由，v1.3 追记 D 追补，2026-11-27，工程师纠正）**：**顺序不是正确性的前提，而是「与浏览器对齐」的选择**。两点事实：① **Path 编码集不含 `.` 与 `/`**——`should_encode` 的 `EncodeSet::Path` 只编码 ` ` `"` `#` `<` `>` `?` `` ` `` `{` `}` 与非 ASCII / C0，所以**「先编码」也不会把 `..` 编成 `%2E%2E`**；② **`remove_dot_segments` 匹配的是字面 `..`**（`/`..` `/`.` `./` `../` 等字面形式），所以用户**显式写的 `%2E%2E`** 在**两种顺序下都不会**被消解。**也就是说，在当前编码集与当前点段消解实现下，两种顺序的结果完全相同。** 仍按 WHATWG 的顺序，理由是**与浏览器保持一致**、以及**将来扩展编码集时（例如把 `.` 纳入编码集）不引入偏差**——这才是准确的理由。
  - ⚠️ **本条曾被写错，留此说明是为了防住「照着错误的因果去修 bug」**：早先版本写成「**反过来会把 `..` 编成 `%2E%2E` 从而绕开点段消解**」。按上面两点事实，那句话**不成立**。工程师已就此专门修正了源码注释（`30743c4`，实现未变），规格此处同步更正——**顺序不要改回去**。
- **`resolve_relative` 的连带要求**：`merge_paths(&base.path, &parts.path)` 拼接后要**再走一次「normalize_path → percent_encode」**两步；此时 **`base.path` 已是编码后的形态**。两点要注意：① `/` 在保留字符集里（**不会被编码**），所以 `merge_paths` 找「最后一个 `/`」在编码后的 `base.path` 上**仍然成立**；② 拼出来的是「编码过的基准路径 + 未编码的相对路径」，**两段形态不一致**，所以两步都要**重跑**——只重跑其中一步都会漏（只跑 `normalize_path` 会留下非 ASCII；只跑 `percent_encode` 会留下点段）。

**fragment 一并规范化（v1.3 追记 D 补充二，主理人裁定）**：fragment 按 **`EncodeSet::Fragment`** 一并规范化。这**不是扩大范围**，是把「URL 层负责编码」的口径**补完整**：`Url` 的 `Display` 是**对外的序列化口**，若 fragment 不编码，`Display` 就可能输出带**裸空格**的非法 URL（`http://a/p#片段 带空格`）。path 与 query 有「请求目标必须是 ASCII」这条硬约束逼着它们必须编码，fragment 没有对应的下游约束——**只有 `Display` 这一个出口**，因此必须在 URL 层就规范化。

**字段语义变更（v1.3 追记 D 补充二，主理人裁定，必须同步到源码）**：`Url` 结构体的 `pub path` / `pub query` / `pub fragment` 三个字段的**文档注释**要改写：

| 字段 | 原文案 | **新文案** |
| --- | --- | --- |
| `pub path: String` | 「路径（保持百分号编码的原样）。」 | 「路径（**已百分号编码**）。`%XX` 不二次编码；需要原始形态用 `decoded_path()`。」 |
| `pub query: Option<String>` | 「查询串（不含 `?`，保持百分号编码的原样）。」 | 「查询串（不含 `?`，**已百分号编码**）。」 |
| `pub fragment: Option<String>` | 「片段（不含 `#`，保持百分号编码的原样）。」 | 「片段（不含 `#`，**已百分号编码**）。」 |

这是**对外可见的语义变更**：这三个字段不再承诺「输入的原样」，而是承诺「规范化后的编码形态」。凡是按旧文案理解、以为可以直接拿到原始路径/查询的调用点，都要改用 `decoded_path()` / `percent_decode()`。**这三个字段的文案若不同步，规格与实现就会各说各话**——这是本条裁定要求同步到源码的原因。

**缓存键等值性（v1.3 追记 D 补充三，主理人裁定，硬断言）**：

> `parse("http://a/中文")` 与 `parse("http://a/%E4%B8%AD")` 必须得到**相等的 `Url`**——两者的 `to_string()` 结果**完全相同**。

这条是「缓存键不分裂」的**直接证明**，比「编码正确」更具体、更好验：它不关心编码成什么样，只关心**同一个资源必须收敛到同一个键**（`CacheStore` 用 `url.to_string()` 作键）。它同时也是「`%` 不二次编码」这条语义的回归防线——若 `percent_encode` 误把 `%` 编成 `%25`，`http://a/%E4%B8%AD` 会变成 `http://a/%25E4%25B8%25AD`，这条断言立刻失败。

#### 百分号编码的两个契约（**不要把它们「统一」**）

仓库里有两个百分号编码器。二者的**保留字符集完全一致**（RFC 3986 `pchar` + `/` + `:` + `@`，其余百分号编码），**唯一差别是 `%` 的处理**——而那正是**契约差异，不是实现差异**：

| 函数 | 输入是什么 | `%` 怎么办 | 干什么用 |
| --- | --- | --- | --- |
| `zl_net::url::percent_encode(text, set)` | **URL 分段**（可能已经含 `%XX`） | **保留**（`%` 不在编码集里） | **规范化**：把含非 ASCII 的分段变成可传输的 ASCII 形式 |
| `zl_platform::path::percent_encode_path(raw)` | **原始文件系统路径**（`%` 是字面字符） | **编码成 `%25`** | **构造**：把文件路径变成 `file:` URL 的 path 分段 |

**为什么要分开记**：两者服务的 URL 方案不同（`http(s):` 的请求目标 vs `file:` 的路径分段），输入的语义也不同（URL 分段 vs 文件系统路径）。如果把其中一个改成另一个的 `%` 语义，会出现下面两个 bug 之一：`%25` 被二次编码成 `%2525`（原始路径往返不回来），或者文件路径里的字面 `%` 被当成转义前缀（文件名读错）。

**判据（一句话；QA 提出、架构师核实源码后采纳的补充口径）**：**看输入是不是「已经百分号编码过的 URL 分段」**——

- URL 分段里的 `%XX` 是**转义序列**（它表示一个字节，不是三个字面字符）；
- 文件系统路径里的 `%` 是**字面字符**（文件名里真的有一个百分号）。

**两者语义相反，所以合并必错一边**。后人一看到「保留字符集完全一致」就想去合并，漏的正是这条判据——**判据在 `%` 的语义，不在字符集**。（这一条也解释了为什么上面那句「保留字符集完全一致」**不能**当成「两者可互换」的证据。）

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

### 5.6 平台抽象层接口（v1.3 新增）

#### 5.6.1 类图

```mermaid
classDiagram
    direction TB

    class WindowBackend {
        <<trait>>
        +open(title, width, height) Result
        +client_size() Size
        +present(canvas) void
        +set_title(title) void
        +set_cursor(cursor) void
        +repaint() void
        +read_pixel(x, y) Option
    }
    class EventSink {
        <<trait>>
        +push(event) void
    }
    class EventSource {
        <<trait>>
        +poll_event() Option
        +wait_event(timeout) Option
    }
    class FontLocator {
        <<trait>>
        +font_dirs() Vec
        +locate(candidates) Result
        +locate_by_family(families) Result
    }
    class TlsProvider {
        <<trait>>
        +connect(host, port) Result
        +name() str
    }
    class TlsStream {
        <<trait>>
        +alpn() Option
    }

    class Window {
        +open(title, width, height) Result
        +client_size() Size
        +present(canvas) void
        +set_title(title) void
        +set_cursor(cursor) void
        +repaint() void
        +read_pixel(x, y) Option
        +poll_event() Option
    }
    class Event {
        <<enumeration>>
        Resize
        MouseMove
        MouseDown
        MouseWheel
        Key
    }
    class Key {
        <<enumeration>>
        Up
        Down
        PageUp
        PageDown
        Home
        End
        Escape
        Back
        Forward
        Reload
        HomePage
    }
    class Cursor {
        <<enumeration>>
        Arrow
        Hand
    }
    class PlatformError {
        <<enumeration>>
        Unsupported
        PermissionDenied
        Io
        Other
    }
    class Win32Backend
    class StubBackend
    class X11Backend
    class SchannelProvider

    Window *-- WindowBackend : inner
    Window ..|> EventSource : 门面实现
    WindowBackend --|> EventSource : 超 trait（后端必须能出事件）
    WindowBackend ..> Event
    WindowBackend ..> Cursor
    EventSink ..> Event
    Win32Backend ..|> WindowBackend
    StubBackend ..|> WindowBackend
    X11Backend ..|> WindowBackend
    Win32Backend ..|> EventSink
    X11Backend ..|> EventSink
    TlsProvider ..> TlsStream
    TlsProvider ..> PlatformError
    SchannelProvider ..|> TlsProvider
```

> 同源文件：`docs/class-diagram.mermaid`（本节类图）。

#### 5.6.2 Rust 签名

```rust
// crates/zl-platform/src/traits.rs —— L2 平台抽象层，零 unsafe
use std::time::Duration;
use zl_paint::Canvas;

/// 平台错误：所有面向用户的文案是简体中文。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlatformError {
    /// 当前平台/当前构建不支持该能力（例如 Linux 上的 TLS、无桌面会话的窗口）。
    Unsupported(String),
    /// 系统拒绝（无权限、无桌面会话、显示服务不可达）。
    PermissionDenied(String),
    /// 系统调用失败。
    Io(String),
    /// 其他。
    Other(String),
}
impl std::fmt::Display for PlatformError { /* … */ }
impl std::error::Error for PlatformError {}

/// 窗口后端：把画布放上屏幕，并把系统输入翻译成内核事件。
///
/// 线程模型：只能在创建它的线程上使用（Win32 与 X11 的要求均是）。
pub trait WindowBackend: EventSource {
    /// 创建并显示窗口；`width` / `height` 是客户区尺寸（物理像素）。
    ///
    /// 带 `Self: Sized` 约束，因此 `open` **不进虚表**，trait 仍然可对象化
    /// （`Box<dyn WindowBackend>` 合法）。
    fn open(title: &str, width: u32, height: u32) -> Result<Self, PlatformError>
    where
        Self: Sized;

    /// 客户区尺寸（物理像素）。
    fn client_size(&self) -> (u32, u32);

    /// 把一帧贴到窗口上。
    fn present(&mut self, canvas: &Canvas);

    /// 设置窗口标题。
    fn set_title(&mut self, title: &str);

    /// 切换鼠标指针形状。
    fn set_cursor(&mut self, cursor: Cursor);

    /// 请求系统立即重绘（走系统的重绘路径，用保留的最近一帧上屏）。
    fn repaint(&mut self);

    /// 读回客户区一个像素的 RGB（物理像素坐标）；越界或被遮挡时返回 `None`。
    fn read_pixel(&self, x: u32, y: u32) -> Option<[u8; 3]>;
}

/// 事件汇入点：后端把系统事件翻译后从这里压入。
pub trait EventSink {
    /// 压入一个内核事件。
    fn push(&mut self, event: Event);
}

/// 事件取出点：窗口后端或测试替身实现。
pub trait EventSource {
    /// 取下一个事件；没有就返回 `None`（窗口已关闭时永远 `None`）。
    fn poll_event(&mut self) -> Option<Event>;

    /// 等待下一个事件，最多等 `timeout`；超时返回 `None`（M6 的内核事件循环用）。
    fn wait_event(&mut self, timeout: Duration) -> Option<Event>;
}
```

**两条硬约束（v1.3 追记 C 追加，批次 B 落地后确认）**：

1. **`WindowBackend: EventSource`**——「后端必须能出事件」是**类型级**约束，不是靠调用方自觉。`Window` 门面也 `impl EventSource for Window`（`poll_event` / `wait_event` 转发到 `Box<dyn WindowBackend>`），所以 M6 的内核事件循环可以只认 `EventSource`。
2. **`wait_event(timeout)` 必须真的遵守这个上限**。Win32 上不能用阻塞的 `GetMessageW`——它会一直等，「超时」形同虚设；正确做法是**非阻塞的 `PeekMessageW` + 1ms 轮询**到截止时刻。M6 的内核事件循环拿它当「这一段时间没有新事件」的信号用，超时假了整套定时逻辑就假了。

```rust
// crates/zl-platform/src/lib.rs —— 门面：M2 的公开 API 一个不变
pub struct Window {
    inner: Box<dyn WindowBackend>,
}

impl Window {
    /// 创建并显示窗口。`width` / `height` 是客户区尺寸（物理像素）。
    ///
    /// 错误文案是简体中文；无窗口能力时说明**为什么**（缺桌面会话 / 该平台未实现）。
    pub fn open(title: &str, width: u32, height: u32) -> Result<Window, String> {
        Ok(Window { inner: open_platform_window(title, width, height).map_err(|e| e.to_string())? })
    }
    pub fn client_size(&self) -> (u32, u32) { self.inner.client_size() }
    pub fn present(&mut self, canvas: &Canvas) { self.inner.present(canvas) }
    pub fn set_title(&mut self, title: &str) { self.inner.set_title(title) }
    pub fn set_cursor(&mut self, cursor: Cursor) { self.inner.set_cursor(cursor) }
    pub fn repaint(&mut self) { self.inner.repaint() }
    pub fn read_pixel(&self, x: u32, y: u32) -> Option<[u8; 3]> { self.inner.read_pixel(x, y) }
}

impl EventSource for Window {
    fn poll_event(&mut self) -> Option<Event> { self.inner.poll_event() }
    fn wait_event(&mut self, timeout: Duration) -> Option<Event> { self.inner.wait_event(timeout) }
}
```

> `Window::poll_event` 目前是 `Window` 的固有方法（M2 已有，`zhulong::run_window` 直接调用）。P01 落地时**保留固有方法**并让它转发到 `EventSource`，这样 `run_window` 的调用点一行都不用改；`EventSource` 是为 M6 的 `wait_event` 与测试替身准备的扩展点。

```rust
// crates/zl-text/src/font.rs —— 字体加载策略与错误分类（P02）
use std::path::{Path, PathBuf};

/// 字体加载失败的原因，分三类是因为处置方式完全不同。
///
/// **批次 A 已落地**（暂在 `crates/zhulong/src/lib.rs`）；P02 把它**移进
/// `zl-text`**（与 [`crate::FontError`] 同源——`Unsupported` / `Invalid` 两类
/// 本就是字体格式层面的事），`zhulong` 用 `pub use` 再导出，旧调用点零改动。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FontLoadError {
    /// 文件读不到——路径写错、权限不对、文件不存在。
    NotFound { path: PathBuf, message: String },
    /// 文件读到了，但内核不认识这种格式（例如 CFF `OTTO`、WOFF）。
    Unsupported { path: PathBuf, message: String },
    /// 文件是字体，但数据损坏或被截断。
    Invalid { path: PathBuf, message: String },
}

/// 加载一个字体文件（TTF 或 TTC 的任意 face），失败时带路径与分类原因。
pub fn load_font_detailed(path: &Path) -> Result<crate::SharedTextEngine, FontLoadError>;
```

```rust
// crates/zl-platform/src/font.rs —— 字体发现（P02）
use std::path::PathBuf;
use zl_text::FontLoadError;

/// 字体定位器：按平台给出系统字体目录与候选策略。
pub trait FontLocator {
    /// 系统字体目录，按优先级排列。
    fn font_dirs(&self) -> Vec<PathBuf>;

    /// 在 `font_dirs()` 里按候选文件名找第一个**可用**字体。
    ///
    /// **失败要带原因**，不能只回 `None`：调用方需要区分「一个候选都没见到」
    /// 与「见到了但格式不支持」——后者在 Linux 上是常态（Noto/思源是 CFF 轮廓），
    /// 混成一句话会把问题掩盖掉（R28、§3.5.3 表 1）。
    fn locate(&self, candidates: &[&str]) -> Result<PathBuf, FontLoadError>;

    /// 回退策略：按家族名扫描目录里的字体文件（Linux 上比文件名候选更可靠）。
    fn locate_by_family(&self, families: &[&str]) -> Result<PathBuf, FontLoadError>;
}

/// 默认实现：目录表 + 文件名候选 + 家族名回退，按平台选表。
pub struct SystemFontLocator;

/// 按平台选的字体目录候选（含 Linux 的 fontconfig 约定目录）。
pub const FONT_DIRS_LINUX: &[&str] = &[
    "/usr/share/fonts", "/usr/local/share/fonts", "/usr/share/fonts/truetype",
    "/usr/share/fonts/opentype", "~/.local/share/fonts", "~/.fonts",
];

/// Linux / 国产 OS 的字体候选（**批次 A 已落地**，`zhulong::FONT_CANDIDATES`）。
///
/// 顺序有讲究：**文泉驿与 Droid Sans Fallback 排在 Noto 与思源之前**——
/// 它们是 TrueType（glyf）轮廓，当前内核能直接加载；Noto Sans CJK 与思源黑体
/// 多为 CFF（`OTTO`）轮廓，要等 P03 落地才排得上来。
pub const FONT_CANDIDATES_LINUX: &[&str] = &[
    "wqy-microhei.ttc", "wqy-zenhei.ttc", "DroidSansFallbackFull.ttf",
    "NotoSansCJK-Regular.ttc", "NotoSerifCJK-Regular.ttc", "SourceHanSansSC-Regular.otf",
    "DejaVuSans.ttf", "LiberationSans-Regular.ttf",
];
```

```rust
// crates/zl-net/src/tls.rs —— TLS 抽象（P06）：纯逻辑，零 unsafe、零平台分支
use std::io::{Read, Write};

/// 加密流：HTTP 层只认它，不认任何具体 TLS 实现。
pub trait TlsStream: Read + Write {
    /// 协商出的 ALPN 协议；没有则 `None`。
    fn alpn(&self) -> Option<&str>;
}

/// TLS 握手错误。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TlsErrorKind {
    /// 当前平台/当前构建没有可用的 TLS 后端。
    Unsupported,
    /// 握手失败（协议、证书、主机名不匹配等）。
    Handshake,
    /// 底层 IO 失败。
    Io,
    /// 证书不被接受。
    Certificate,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TlsError {
    pub kind: TlsErrorKind,
    /// 简体中文说明。
    pub message: String,
}

/// TLS 提供者：注入点。Windows 用 SChannel；Linux 本轮没有实现（返回 `Unsupported`）。
pub trait TlsProvider: Send + Sync {
    /// 与 `host:port` 建立 TLS 连接。
    fn connect(&self, host: &str, port: u16) -> Result<Box<dyn TlsStream>, TlsError>;
    /// 后端名字（用于日志与错误提示，如「SChannel」「不支持」）。
    fn name(&self) -> &'static str;
}
```

#### 5.6.3 调用时序

```mermaid
sequenceDiagram
    autonumber
    participant U as 用户
    participant S as BrowserShell (zhulong)
    participant L as FontLocator (zl-platform)
    participant W as Window 门面
    participant B as WindowBackend
    participant N as zl_net::HttpClient
    participant T as TlsProvider

    U->>S: zhulong open page.html
    S->>L: locate(平台候选表)
    L-->>S: Some(/usr/share/fonts/.../wqy-microhei.ttc)
    S->>W: Window::open(title, 1024, 720)
    W->>W: 选择后端（win32 / x11 / stub）
    W->>B: WindowBackend::open
    B-->>W: Ok(后端实例)

    loop 事件循环
        W->>B: poll_event()
        B-->>W: Some(Event::MouseDown)
        W-->>S: Event::MouseDown
        S->>S: shell.mouse_down → 需要导航
        S->>N: request("https://…")
        N->>T: connect(host, 443)
        alt Windows 且已装 SChannel 后端
            T-->>N: Ok(Box<dyn TlsStream>)
            N->>N: 加密收发
        else Linux（本轮）
            T-->>N: Err(TlsError{ Unsupported, "当前平台暂不支持 TLS" })
        end
        N-->>S: 响应 / NetError
        S->>S: shell.render(text) → Canvas
        S->>W: present(&canvas)
        W->>B: present(canvas)
        B-->>U: 上屏
    end
```

> 同源文件：`docs/sequence-diagram.mermaid`（本节时序图）。

**降级路径（无窗口平台，P07）**：`Window::open` 返回 `Err` → `zhulong` 的 `open` 命令捕获后**不退出**，改为把 `BrowserShell::render` 的画布写成 PNG 并打印路径，提示「当前环境没有图形会话，已改为离屏渲染」。这条路径与 M7 的 Semantic 模式同源（同一个 `Canvas`），因此不是「功能缺失」，而是**换一种交付形态**（详见 R22）。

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
| 1 | B09 表格按指令延后，README 已说明，`table.rs` 未创建 | **接受，本轮范围外** | B09 原优先级即 P2「可延后」，且不阻塞 M2 其余任务：依赖图里 B09 无下游任务，G05 的表格语义提取走 DOM 启发式、不依赖布局表格。README「限制」段与 §4、§7.11 已标注。排期建议见 N16；在补齐前 `table/tr/td` 按普通块级显示、`rowspan/colspan` 不生效属预期 |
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
| C02 | URL 解析 | `zl-net/src/url.rs` | WHATWG 子集：scheme/authority/path/query/fragment，相对解析，百分号编码/解码；非 ASCII 主机名 v1 拒绝。**解析时规范化 path / query / fragment 的百分号编码**（v1.3 追记 D + Q3-1/Q3-2）：`Url::path` / `Url::query` / `Url::fragment` 恒为 ASCII 的百分号编码形式，用**已有的** `percent_encode(text, EncodeSet::Path / Query / Fragment)`；已编码的 `%XX` **不二次编码**。**顺序：先 `normalize_path`（去点段、special scheme 的 `\`→`/`），再做 `percent_encode`**（点段在前、编码在后，WHATWG 口径）；**`resolve_relative` 的 `merge_paths(&base.path, &parts.path)` 拼接后再走一次这两步**（`base.path` 已是编码后的形态）。**三个字段的文档注释改成「已百分号编码」**（原为「保持百分号编码的原样」，属对外可见的字段语义变更） | 单测 30 条（相对/绝对/`..`/默认端口）；**中文路径与中文查询参数的 URL，解析后 `path` 是 `%E4%B8%AD` 这样的 ASCII**；**`/中文` 与 `/%E4%B8%AD` 解析后得到同一个 `Url`**（缓存键不分裂）；**硬断言：`parse("http://a/中文")` 与 `parse("http://a/%E4%B8%AD")` 的 `to_string()` 结果完全相同**（Q3-3，缓存键等值性）；**fragment 同样规范化**（含非 ASCII 与空格的 fragment 在 `Display` 里不得出现裸空格）；**相对解析的顺序**：先消解点段再编码——`/a/../b` 解析后为 `/b`（不得残留 `..`）；**用户显式写的 `%2E%2E` 不得被消解**（点段消解只认字面 `..`，两种顺序下都应原样保留）；`decoded_path()` 仍给回中文 | — |
| C03 | MIME 与字符集 | `zl-net/src/mime.rs`、`src/charset.rs`、`src/headers.rs` | `Content-Type` 解析；UTF-8（容错）/UTF-16 BOM/windows-1252 解码；头部折叠与大小写 | 单测 | — |
| C04 | HTTP/1.1 客户端 | `zl-net/src/http.rs`、`tests/http_server.rs` | `std::net::TcpStream`：请求行/头、`Content-Length` 与 `chunked`、状态码、`Content-Encoding: gzip/deflate`、每请求新建连接；DNS 经 `ToSocketAddrs`；测试用 `TcpListener` 起本地服务器。**`NetError` 变体**：`InvalidUrl` / **`InvalidRequest`** / `Dns` / `Connect` / `Timeout` / `Protocol` / `Io` / `Unsupported` / **`Gone`**（上下文已销毁后的迟到请求，配 `is_gone()`）/ **`BodyTooLarge`**。**请求头优先级**：`User-Agent` **请求头优先、客户端默认值兜底**；`host`/`content-length`/`connection` 由客户端独占写 | 对本地服务器 GET/POST/chunked/gzip 通过；超时与拒绝连接返回 `NetError`；**请求自带 `User-Agent` 时发出的就是它**（不被客户端默认值覆盖）；**中文路径的 URL 应当发得出去**，请求行是百分号编码后的 ASCII（`http://example.com/中文` → 请求行 `GET /%E4%B8%AD HTTP/1.1`）；**请求方法 / 请求目标 / 请求头名 / 请求头值不合法时报 `InvalidRequest` 而不是 `InvalidUrl`**（见 §9.2 的三类错误）；**请求目标里出现非 ASCII / 空格时仍报 `InvalidRequest`**（纵深防御：URL 层已保证发出的请求目标是 ASCII 的百分号编码形式，这里守的是最后一道——万一有人绕过 URL 层直接构造请求目标，仍然拦得住） | C01 C02 C03 |
| C05 | Cookie 解析与生成 | `zl-net/src/cookie.rs` | `Set-Cookie` 全部属性、`Cookie:` 头生成、domain/path/secure 匹配规则（纯函数） | 单测覆盖过期/HttpOnly/SameSite/非法丢弃 | C02 |
| C06 | 主体身份 | `zl-principal/src/lib.rs` | `PrincipalId(u32)`、`PrincipalKind`、`Principal`、单调分配器 | 单测：id 不重复 | — |
| C07 | Cookie 与缓存存储 | `zl-netctx/src/store.rs` | `CookieStore`（**键 = (domain, path, name, partition)**，`secure` 不参与键；`insert` 是**替换**而非追加，见 §2.7）、`CacheStore`（字节上限、`no-store/no-cache` 不缓存）、`HstsStore` | 单测：两份 store 互不可见；过期清理；**同名同域同路径后设置的覆盖先设置的**（先 `sid=1` 再 `sid=2; Secure` → 罐里只剩一条，`matching()` 只返回一条，`Cookie:` 头不出现 `sid=1; sid=2`）；partition 不同则互不覆盖 | C05 |
| C08 | `NetworkContext` | `zl-netctx/src/context.rs`、`src/log.rs` | `request()` 组合 jar → cache → `zl_net::http` → 回写；`ClientIdentity`、`ContextPolicy`、`epoch`、`clear()`；`NetEventLog`；**注入的时钟**（`now_ms()` / `set_clock()`，供 Cookie 过期、缓存 TTL、日志时间戳）；**分区感知的快照**（`snapshot_cookies_with_partitions()` / `snapshot_cache()`） | 集成测试：经上下文请求本地服务器两次，第二次带 Cookie；`clear()` 后不带（N-A5）；**上下文自定义的 `User-Agent` 真的出现在请求里**；**时钟透传**（注入固定时钟后过期判定按它走）；**克隆上下文后 Cookie 仍在原分区** | C04 C07 C06 |
| C09 | 注册表与绑定策略 | `zl-netctx/src/registry.rs`、`tests/isolation.rs` | 创建/销毁（清存储 + tombstone）/克隆；`check_bind` **四态**：`Allow` / `NeedApproval(kind)` / `Deny(reason)` / **`Gone(id)`**；`DenyReason` **三种**：`ProgramDefault` / `CrossPrincipal` / **`NotFound`**（**「从未创建过」与「已销毁（墓碑）」必须分开报错**——前者是调用方传错 id，后者是 `epoch` 递增后的迟到请求，语义完全不同）；AI 创建 Task 时默认分配全新上下文（依赖 Q10） | N-A1/N-A2 测试；销毁后 `get` 返回 `None`；跨主体绑定被拒；**未创建过的 id 报 `NotFound`、已销毁的 id 报 `Gone`，两者文案不同** | C08 |
| C10 | 内核雏形与文档加载器 | **新 crate `zl-kernel`**（`src/lib.rs`、`src/kernel.rs`、`src/loader.rs`、`tests/document_loader.rs`）；`zhulong/src/lib.rs`、`src/main.rs` | `Kernel` 骨架（时钟、主体表、上下文表）；`DocumentLoader::load(ctx, url) -> LoadedDocument{bytes, final_url, content_type}` 支持 `file://` 与 `http://`；`open` 接受 URL。**依赖方向** `zl-kernel → {zl-netctx, zl-net, zl-principal, zl-platform}`（全部向下 ✅）。**时钟只有一个**：`Clock` 的 trait 定义在 `zl-netctx`，`zl-kernel` 用 `pub use` 转出，全项目**不得出现第二个**（见 §9.3） | `zhulong open http://127.0.0.1:PORT/` 对本地测试服务器可渲染；点击 `http` 链接可导航；现有命令输出不变；**全仓只有一个 `Clock` trait**（护栏可查） | C09 C03 |
| C11 | TLS（v1.3：已由 **P06** 承接，本行保留为历史追溯、不再单独执行） | `zl-net/src/tls.rs`、`Cargo.toml` | **原设计**：方案 A `rustls`+`ring` 作为可选特性；方案 B SChannel 经 `win32.rs`。**v1.3 裁定**（N4）：抽象先行 + Windows SChannel，Linux 后端后置；实现细节见 §7.10 的 P06 | `https://` 站点可打开（**仅 Windows**；Linux 给出「当前平台暂不支持 TLS」） | C10 + 用户批准 |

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
| F01 | 帧编解码 | `zl-ipc/src/frame.rs`、`tests/roundtrip.rs` | §2.4 的 13 字节头（D-15）；`MAX_PAYLOAD`；错位检测 | 往返测试；超限/截断/版本不符的错误码 | E01 |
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
| G03 | 正文块 | `zl-semantic/src/extract/blocks.rs` | 密度启发式；剔除 `nav/aside/footer/script/style/noscript`；三类隐藏元素（`display:none`/`visibility:hidden`/`aria-hidden=true`）**一律保留在快照中**并标 `hidden: true` + `hidden_reason`，是否剔除由 `ExtractOptions` 决定，默认剔除 `display:none` 与 `aria-hidden=true`、保留 `visibility:hidden`（**裁定 D-22**，见 `docs/10-m7-prd.md` §6 C-01） | 夹具：导航与页脚不被当正文；三类隐藏元素在快照中均可回读 `hidden_reason`；默认口径下 `visibility:hidden` 块仍可读、另两类不进正文 | G02 B02 |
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

> **歧义 E 的语义澄清（v1.3 追记，2026-12-05，架构师）**：H02 依赖 E12 指的是 **E12「要做的事」清单里预留未实现的 `entropy` 项**——§2.3 的签名块早已把 `pub fn entropy(bytes: &mut [u8]) -> Result<(), PlatformError>` 列进 E12，但 M5 只落地了 `thread_cpu_time` / `process_memory` / `JobObject`。M8 的 H02 负责补齐它：安全 facade 放 `zl-platform/src/quota.rs`（与 `thread_cpu_time` 同模式），`unsafe` 实现只进 `win32.rs` 白名单内约 +20 行（§12 N5），降级路径在 `stub.rs`。**不是**依赖整个配额框架（`QuotaGuard` / `ResourceMeter` M5 已齐备）。

### 7.9 M9 云端与分布式

| 编号 | 任务 | 涉及文件 | 要做什么 | 验收 | 依赖 |
| --- | --- | --- | --- | --- | --- |
| I01 | 节点注册表 | `zl-node/src/registry.rs` | 手动注册（地址、版本、能力）、心跳 `Ping/Pong`、状态 | 测试：注册/失联/移除 | F03 H03 |
| I02 | Task 迁移序列化 | `zl-node/src/migrate.rs` | 序列化 Task 元数据、文档（URL + DOM 字节 + 历史）、时间线；带人类网络上下文的 Task 不得迁移（S-A6）校验 | 测试：往返序列化一致；人类上下文被拒 | G15 H06 |
| I03 | 远端节点与代理 | `zl-node/src/lib.rs`、`zhulong-node/src/main.rs`、`zl-kernel/src/node_server.rs` | 远端节点 = 内核 + TCP 服务端（握手 + 令牌）；本地 `RemoteTaskHandle` 代理 `step/cancel`，事件回流 | 一个 Task 在远端 Headless 完成，语义快照回到本地 | I02 |
| I04 | 断线处理 | `zl-kernel/src/node_server.rs`、`zl-sched/src/runner.rs` | 断线 → Task `Paused`；恢复后继续 | S-A7：模拟断连后状态可恢复 | I03 |
| I05 | 多节点选择（P2） | `zl-sched/src/placement.rs` | 按约束选择节点：数据本地性、上下文所在节点、负载 | S-A8：约束满足的测试 | I03 |

### 7.10 跨平台适配任务（P 段，v1.3 新增）

**定位**：P 段是**跨平台与国产操作系统适配**的独立任务线，字母 `P` 取自 Platform。它不属于 M1–M9 任一里程碑，而是**横切**的：P01–P07 是 M3 批次 B/C 里的「地基」，P08 是随之而来的护栏（**v1.3 追记 B 起与批次 C 同批**），P09/P10 是 M3 收尾的构建目标与基线复核，P11 是独立立项。

**批次归属（给工程师，v1.3 追记 B 修订）**：P01、P04 与批次 B 同批；**P02、P03、P05、P06、P07、P08 与批次 C 同批**；P09、P10 属 M3 收尾；P11 只出设计文档。

> **P08 提前到批次 C 的理由（v1.3 追记 B，2026-11-27，主理人定）**：批次 C 要动 `crates/zl-platform/src/{font,schannel}.rs`——**正是护栏要豁免的两个文件**。若 P08 留在 M3 收尾，工程师要先在批次 C 里「违规」地新增文件、到收尾时再回头扩豁免名单，等于**返工两次**；而且收尾阶段才第一次跑护栏，风险暴露得太晚。因此 P08 提前到批次 C：**批次 C 内先把护栏扩完，再做豁免**，一次到位。
>
> **批次 C 的执行顺序（v1.3 追记 E 追加，2026-11-27，主理人定）**：**P02 → P03 → P05 → P06 → P07 → P08**，**P08 必须最后**。工程师曾提过「P02 → P06 → P08」，主理人**否掉了**——**P08 的护栏是全仓扫描式的**，必须覆盖 **P03 新增的 `zl-text/src/cff.rs`、P05 的 GB18030 解码表、P07 改的 `zhulong/src/main.rs`**；若 P08 先做，护栏只挡得住它做完之前的东西，**挡不住任何后续回归**——那等于白做。因此 P08 的依赖列相应改为 **P01 P02 P03 P05 P06 P07**（见下表 P08 行）。

> **批次纪律（v1.3 追记 A 追加，2026-11-27，主理人定；追记 D 补充第 5–7 条与事故案例）**：
>
> 1. **按批交付，不得跨批顺手做**。批次 B 只做 C08–C10 + P01 + P04；批次 C 只做 P02/P03/P05/P06/P07/**P08**；**P09、P10 属 M3 收尾**。**在批次 B 里提前做批次 C 的事**（例如把 `FontLoadError` 提前迁出 `zhulong`）会让批次 C 的验收清单对不上账，因此**不做**。
> 2. **范围与接口归属的变更，先由主理人定**。本表的「涉及文件 / 要做的事 / 验收 / 依赖」四列是批次验收的唯一依据；任何会改变**任务范围**或**跨 crate 接口归属**的修订（例如把某个类型挪到另一个 crate、增删一条依赖），先经主理人裁定，再回写本表。
> 3. **依赖改动要错开**。根 `Cargo.toml` 的 `[workspace.dependencies]` 与各 crate 的 `Cargo.toml` 是共享改动点；同一时段只由一个人改，改的人用 `git add <具体路径>` 精确暂存，避免把别人的在途改动带进提交。**但批次 C 一个都不需要动根 `Cargo.toml`**（v1.3 追记 D 追加，主理人核实）：批次 C 的六个任务（P02 / P03 / P05 / P06 / P07 / P08）**全都只需在各 crate 自己的 `Cargo.toml` 里加一行 `xxx.workspace = true`**——`zl-platform` 与 `zl-text` **都已在根 `[workspace.dependencies]` 里声明**（`zl-platform = { path = "crates/zl-platform" }`、`zl-text = { path = "crates/zl-text" }`），所以**根 `Cargo.toml` 无需改动**。**这等于把本批次最大的共享改动点风险直接消掉了**，工程师不必再为「要不要动根 `Cargo.toml`」纠结。
> 4. **对外承诺统一出口**。像「Linux TLS 后置」「OpenSSL 动态链接暂不做」这类结论，写进本文档即等于对用户做出承诺，一律由主理人出口；工程师与架构师在任务书与裁定记录中保持口径一致即可。
> 5. **工具禁令：不得执行会丢弃工作区未提交改动的命令**（v1.3 追记 D 补充，2026-11-27，主理人定）。**禁止** `git checkout -- .`、`git restore .`、`git checkout -q <commit> -- .`、`git reset --hard` 这类**会丢弃工作区未提交改动**的命令。需要查看某个历史版本的内容时，用 `git show <commit>:<path>` 或 `git diff <commit> -- <path>`，**不要用 checkout 覆盖工作区**。确需回退时，先确认工作区干净，或先 `git stash`。
> 6. **提交节奏：每完成一个可独立验收的模块，立即提交**（v1.3 追记 D 补充，2026-11-27，主理人定）。**每完成一个可独立验收的模块，立即用精确路径暂存并提交**，不要把多个模块的改动攒在一次提交里。理由：**改动在途时间越短，单次误操作的影响面越小**。暂存一律 `git add <具体路径>`，**禁止 `git add -A` / `git add .`**——第 3 条只说了「用精确路径」，没说清**为什么**，这里补上：`git add -A` 会把工作区里**别人尚未提交的在途改动**一并带进自己的提交，等于把别人的半成品和你的成果混成一个不可回退的提交。**实例（2026-11-27，工程师 `2ab75b8`）**：`git add -A` 曾把 **QA 尚未提交的验收文件**卷进代码提交（**内容未被改坏**，但当时工作区里同时有架构师在改 `docs/`）——**真实后果比「弄脏提交」更严重**：卷进去的断言未经独立复核，直接变成了仓库基线，详见下方「事故案例」。
> 7. **成员分工的操作边界**（v1.3 追记 D 补充，2026-11-27，主理人定）。**文档提交与代码提交必须分离到不同的时间片**。① 同一时间片内，只允许**一个成员**在工作区产生改动；② 其他成员此时若要提交，只能 `git add <自己改动的具体路径>`，**绝不允许覆盖式操作**（checkout / restore / reset）；③ 成员要查看他人未提交的改动时，**用只读方式**（`git diff`、`git show`），**不要切换工作区状态**。
> 8. **基线数字口径：验收基线一律用运行时实测值**（v1.3 追记 D 补充，2026-11-27，主理人定）。取 `cargo test --workspace` 输出里 `test result:` 各行的 `passed` / `failed` / `ignored` **求和**。**不要用 `git grep -c "#\[test\]"` 静态计数拼基线**：同时带 `#[test]` 与 `#[ignore]` 的用例会被静态计数算进测试总数，而 cargo 运行时把它算进 `ignored` 而**不计入 `passed`**——当前有 3 条这样的用例（`crates/zhulong/tests/window_smoke.rs:18`、`crates/zl-platform/tests/platform_traits.rs:54`，以及 P06 新增的 `crates/zl-net/tests/tls_schannel_handshake.rs:83`），**必然对不上**。同一批测试曾报出 811 / 812 / 825 三个数，**三个都不算错，但不是同一个东西**；验收的人无法判断该拿哪个对账，所以口径必须写死。
>
> **本项目已定稿的基线锚点（均为实测口径，即 `passed` / `failed` / `ignored`）**：
>
> | 锚点 | 提交 | 实测基线 |
> | --- | --- | --- |
> | 批次 B 交付 | `5c90b35` | **774 / 0 / 2** |
> | 修完 D-01～D-06 缺陷 | `7f2cca5` | **811 / 0 / 2** |
> | 批次 A 结项 | 截至 2026-11-27 | **867 / 0 / 2** |
> | 批次 C 开工前 | `f3de24d` | **870 / 0 / 2** |
> | P03 实现前 | 截至 P03 开工 | **912 / 0 / 2** |
> | **当前锚点（批次 C 结项）** | `d27c7f5` | **1071 / 0 / 3** |
>
> **`f3de24d` 的 870 / 0 / 2 是架构师独立实测的（2026-11-27），不是采信**：做法是 `git archive f3de24d` 解到**仓库外**的独立目录（**不碰主工作区、不动 `Cargo.lock`、不与别人的 `target/` 抢锁**），跑 `cargo test --workspace --offline`，再取输出里全部 71 条 `test result:` 行的 `passed` / `failed` / `ignored` **求和**——得 **870 / 0 / 2**，**与主理人的独立实测一致**。两条 `ignored` 也逐条对上了：`zhulong` 的 `window_shows_what_we_painted`（`crates/zhulong/tests/window_smoke.rs:18`）与 `zl-platform` 的 `窗口的固有方法与事件来源一致`（`crates/zl-platform/tests/platform_traits.rs:54`）——**正是第 8 条里说的那 2 条**。**全仓零第三方依赖**（根 `[workspace.dependencies]` 全是仓库内 path 依赖），所以 `--offline` **不需要 registry**，本机没有 crates 镜像也能跑全量基线。
>
> **Windows 上跑全量基线的一个坑（QA 与工程师都会踩，记一下）**：本机跑 `cargo test --workspace` 若报**大量 `failed to remove ... .rcgu.o: 拒绝访问 (os error 5)`** 并跟着 `could not compile X due to N previous errors`，**那不是代码坏了**，是 rustc 清增量编译的临时 `.o` 文件撞上了文件占用。**加 `CARGO_INCREMENTAL=0` 重跑即可**（实测：加之前全量编译失败，加之后 `EXIT=0`、基线 870 / 0 / 2）。**别把这种失败读成「代码有问题」而去返工**。
>
> **339** 是 **M2 收尾**时的数字（当时 339 / 0 / 1 忽略），**只保留在历史语境里**，不得出现在当前基线的表述中。**867 是「批次 A 结项时」的数字（历史锚点）；870 是批次 C 开工前（`f3de24d`）的数字；当前锚点是 1071（截至 `d27c7f5`，批次 C 结项）**——`f3de24d` 是 QA 修正一处过严断言、并补 3 条端到端断言的那次提交。**1071 由主理人亲手实测，架构师在仓库外独立目录复核一致**（方法与上面 870 相同：`CARGO_INCREMENTAL=0` + `cargo test --workspace --offline`，取全部 86 条 `test result:` 行的 `passed`/`failed`/`ignored` 求和；`cargo clippy --workspace --offline` 零告警）。**批次 C 期间的基线链**：`f3de24d` 870/0/2 → P03 实现前 912/0/2 → `a1c337f` 933/0/2 → `17e3fdc` 934/0/2 → `955591f` 961/0/2 → `24bd5b6` 977/0/3 → `d27c7f5` **1071/0/3**（中间数字取自各提交自检记录，末位经独立实测复核）。**注意 `ignored` 从 2 变 3**：P06 新增的 `#[ignore]` TLS 握手测试（`crates/zl-net/tests/tls_schannel_handshake.rs:83`，需本机 openssl + Windows SChannel）是第 3 条，故第 8 条里的「当前有 2 条」已同步改为「3 条」。**这条握手测试已按 P06 验收要求在本机手动跑通一次**：`握手成功：https://localhost:63588/ -> 状态码 200，响应体 4578 字节`（架构师 2026-11-28 实测，`cargo test --offline -p zl-net --test tls_schannel_handshake -- --ignored --nocapture`，EXIT=0）——CI 的 `check-platform` 不跑 `#[ignore]` 测试，这次手动运行补上了 SChannel FFI 路径的验证。**引用基线时务必带「截至某提交 / 某日」的锚点，别让两个数打架**。
>
> 技术细节的澄清（某个 API 怎么用、某个报错怎么解读、文档某句话指什么）可以在工程师、架构师之间直接进行，**不必绕行**——只是**不要在澄清之外顺带改变任务范围**。

> **事故案例（2026-11-27，同一天两起同类的「共享工作区」事故）**：
>
> **第一件（架构师犯的，覆盖式命令；执行提交 `50d9eeb` 时发生）**：核对历史版本内容时执行了 `git checkout -q 7f2cca5 -- .`。这条命令的**工作方式**就是「用该提交覆盖工作区的所有路径」——它不是 bug，**任何成员都可能误用**。结果是工程师工作区里 **4 个源文件的在途改动**被冲掉。Git 层面**无法恢复**（这些改动从未进过对象库：无悬空 blob、无 stash、无编辑器备份）。恢复靠的是**工程师自己写的验收测试** `crates/zl-kernel/tests/clock_path.rs`（当时是未追踪文件，**幸存**）——那份测试成了重做时的完整规格。
>
> 根因有两层：**工具层**——`git checkout -q <commit> -- .` 会覆盖工作区所有路径，这是它的工作方式，不是缺陷；**流程层**（**更根本**）——改动在途存留过久、没及时提交，才让一次误操作造成实质损失。
>
> **第二件（工程师犯的，`git add -A`；提交 `2ab75b8`）**：那次提交用了 `git add -A`，把 **QA 尚未提交的验收文件**卷进了功能提交。**内容没被改坏**，但那批文件里有一条端到端断言写得过严：
>
> ```rust
> // crates/zl-net/tests/qa_m3_http.rs:743（2ab75b8 版本）
> assert!(!request_line.contains(' '), "请求行里不能有裸空格：{request_line:?}");
> ```
>
> **这句必然失败**——HTTP 请求行本来就是「方法 目标 版本」三段，段间本来就有空格（紧邻的上一行断言的期望值正是 `"GET /a%20b HTTP/1.1"`）。于是 **仓库 HEAD 一度是红的**。由 QA 在独立复核基线时发现并修正（`f3de24d`，改为断言「恰好三段」+「目标里没有裸空格」）。
>
> **真实损失范围（更正过一次，别再记错）**：**唯一真正丢失的是工程师那 4 个源文件的在途改动**。QA 的两个测试文件 **从未丢失**——`crates/zl-net/tests/qa_m3_url.rs`（`5c90b35` 已入库，412 行 → 440 行）与 `crates/zl-net/tests/qa_m3_http.rs`（`5c90b35` 已入库，679 行 → 839 → 845 行）**本来就在提交里**，行数连续无缺口。**主理人一度据 `git status` 里看不到这两个文件，推断它们「被删且从未入提交」——断点在这里：它们不是被删，是已经进了提交，所以 `git status` 里当然没有。**（架构师已按 `git show 5c90b35 --stat` 与 `git show 2ab75b8 --stat` 逐个复核，行数连续。）
>
> **为什么第二件比第一件更值得写**：第一件说的是「**可能**弄丢别人的东西」，读者会想「小心点就是了」。第二件说的是：**把别人的在途改动卷进自己的提交，不只是可能弄脏提交，而是可能把一条未经独立复核的断言直接变成仓库基线**——而**绿色的仓库里藏着一个必然失败的测试**，要等到某天 CI 红了才会被发现，且那时归因到的会是另一个无关的提交。**这才是「测试向量不共享」这条原则真正要防的东西**：不是怕两个人的测试互相干扰，是怕**未经独立复核的断言被当成基线固化下来**。
>
> **两句可复用的教训**：① **覆盖式命令一律禁用**（第 5 条）——查历史版本用 `git show <commit>:<path>` / `git diff <commit> -- <path>`，不要让任何命令去覆盖工作区；② **精确路径暂存，提交前看一眼暂存区**（第 6 条）——`git add <具体路径>`，**绝不 `git add -A`**；**提交前先 `git diff --cached --stat`**，确认暂存区里只有自己的文件。
>
> **因此写下第 5、6、7 条**。写案例比写抽象条款更能防住下一个人。

| 编号 | 任务 | 涉及文件 | 要做的事 | 验收 | 依赖 | 批次 |
| --- | --- | --- | --- | --- | --- | --- |
| P01 | **平台层 trait 抽象与三层分层** | `zl-platform/src/lib.rs`、`src/traits.rs`、`src/win32.rs`、`src/stub.rs` | ① 新增 `PlatformError`、`WindowBackend`、`EventSink`、`EventSource`（§5.6.2 签名）；② `Window` 改为门面 + `Box<dyn WindowBackend>`，**七个公开方法与 `Window::open` 的返回类型 `Result<Window, String>` 一个不变**；③ `win32.rs` 改为 `WindowBackend` 的实现，`stub.rs` 改为「无窗口降级后端」；④ 后端选择集中在**一个** `#[cfg]` 函数里；⑤ 修订 `zl-platform/src/lib.rs` 的 crate 级文档措辞（「唯一含有 unsafe 的 crate」仍然成立，但「unsafe 全部封闭在私有的 win32 模块里」要改成「封闭在平台实现层文件内，白名单见 §9.6」）；⑥ `zhulong` 与 `zl-platform` 的现有调用点**零改动** | 现有测试全绿（**实测口径：774 通过 / 0 失败 / 2 忽略，截至 `5c90b35`（批次 B 交付）**；口径见 §7.10 批次纪律第 8 条）；`zhulong/tests/browser_shell.rs` 不改一行通过；新增单测：`Window::open` 在 stub 后端返回**含原因**的中文错误；`EventSource::poll_event` 与 `Window::poll_event` 行为一致 | — | **B** |
| P02 | **字体发现跨平台化** | `zl-text/src/font.rs`（新模块）、`zl-platform/src/font.rs`（新模块）、`zl-platform/Cargo.toml`、`zhulong/src/lib.rs`、`zhulong/tests/`（字体相关测试） | ① **`FontLoadError` 与 `load_font_detailed` 从 `zhulong` 移进 `zl-text/src/font.rs`**（新模块）：`Unsupported`/`Invalid` 两类是字体格式层面的事，与 `zl_text::FontError` 同源；`zl-platform` 只能向下依赖 `zl-text`，放在 `zhulong`（上层）或 `zl-platform`（平台层）都讲不通。`zhulong` 用 `pub use zl_text::{FontLoadError, load_font_detailed};` 再导出 → **旧调用点零改动**（`load_font(path) -> Result<SharedTextEngine, String>` 签名不变）。② `zl-platform` 新增**显式**依赖 `zl-text`（现在只经 `zl-paint` 间接依赖）：在 **`crates/zl-platform/Cargo.toml`** 的 `[dependencies]` 加 **`zl-text.workspace = true`**；**根 `Cargo.toml` 无需改动**——`zl-text = { path = "crates/zl-text" }` 已在根 `[workspace.dependencies]` 中。`zl-text` 不新增依赖。③ `FontLocator` trait + `SystemFontLocator`（签名见 §5.6.2，`locate`/`locate_by_family` 返回 `Result<_, FontLoadError>` 而不是 `Option`）。④ 按平台的目录表：Windows `%WINDIR%\Fonts`、`%LOCALAPPDATA%\Microsoft\Windows\Fonts`；Linux `/usr/share/fonts`（含 `truetype/`、`opentype/` 子目录）、`/usr/local/share/fonts`、`~/.local/share/fonts`、`~/.fonts`、`$XDG_DATA_HOME/fonts`。⑤ 候选表按平台分（**Windows 名单原样保留**；Linux 名单见 §5.6.2，批次 A 已逐条对齐）。⑥ 回退策略：文件名候选失败后，按**家族名**扫描目录（读 `name` 表）匹配「思源黑体/Source Han Sans/Noto Sans CJK/文泉驿/黑体」等。⑦ `zhulong::system_font_dirs()` 与 `FONT_CANDIDATES` **迁到 `zl-platform::font`**，本 crate 用 `pub use` 再导出（调用点与签名不变）。⑧ **迁移后 `zhulong/src/lib.rs` 不再出现 `#[cfg(target_os = …)]`**（§3.4.6 第 2 条要求平台分支只在平台层） | 单测：Windows 目录表含 `%WINDIR%\Fonts`；Linux 目录表含 `/usr/share/fonts` 与 `~/.fonts`；`~` 展开正确；候选表在两个平台各含已知字体名；`zhulong::system_font_dirs()` / `FONT_CANDIDATES` / `FontLoadError` / `load_font_detailed` 仍可从 `zhulong` 命名空间访问（编译期断言）；`locate` 失败时能区分「没找到」与「格式不支持」两种 `FontLoadError`；**`zhulong/src/lib.rs` 全文无 `cfg(target_os`**（用护栏规则 2 反查）；`Cargo.lock` 无第三方包 | P01 | **C** |
| P03 | **CFF/OTTO 轮廓支持**（Linux 中文字体可用性的前提） | `zl-text/src/cff.rs`（新模块）、`zl-text/src/font.rs`、`zl-text/src/lib.rs`、`zl-text/tests/`、`crates/zhulong/src/lib.rs` | `zl-text` 现只支持 glyf 轮廓（`TrueTypeFont`）。Linux 上最常见的中文字体 **Noto Sans CJK / 思源黑体的 OTC/OTF 发行版是 CFF 轮廓**，当前加载会失败 → 中文全是方框。新增 `cff.rs`：CFF INDEX / charstrings / subrs 解析、二次贝塞尔展平（与 `glyf.rs` 的展平口径一致）；`Font` 门面按 sfnt 版本（`0x00010000`/`true` → glyf，`OTTO` → CFF）自动选解析器；**保留 `TrueTypeFont` 的公开 API 不变**（`from_bytes/from_shared/from_face/from_file/face_count`）。**🔴 必须同时支持 CID-keyed CFF（v1.3 追记 D 追加，主理人裁定）**：Noto Sans CJK / 思源黑体实际发行的是 **CID-keyed CFF**，**只实现 name-keyed 的话 P03 做完了 Linux 上中文照样是方框**——而 P03 的唯一目的就是让 Linux 上中文能显示。技术口径：**Top DICT 带 `ROS` 操作符**，需解析 `CIDSystemInfo`（`Registry` / `Ordering` / `Supplement`）、`FDArray`（每个字形对应一个 Font DICT）与 `FDSelect`（字形 → FD 索引）。**范围收窄（重要，省掉一整块工作量）**：`zl-text` **已经支持 TTC/OTC 字体集合容器**——`crates/zl-text/src/sfnt.rs` 有 `MAGIC_TTCF`、`face_count(data)`、`face_offset(data, face_index)`、`parse(data, face_index)`，**M1 就做完了**（`msyh.ttc` / `simsun.ttc` / `wqy-microhei.ttc` 现在都能加载）。因此 `NotoSansCJK-Regular.ttc`（**既是 TTC 集合，又是 CID-keyed CFF**）**只差「CFF 轮廓解析」+「CID-keyed 变体」两项，不需要额外的 TTC 工作**；夹具必须证明「**CID-keyed CFF + `cmap` 表**」的组合能走通——CID-keyed 字体靠 `cmap` 把 Unicode 映射到 CID，而 `zl-text` 已有 cmap（格式 4/12），**P03 不需要额外做 cmap**。**夹具走 §9.9 的「零依赖程序化生成器」约定**：**由 QA 独立程序化产出**最小 CFF 字体（`tests/support/cff_font.rs` → `tests/fixtures/cff_mini.otf`）**与一个 CID-keyed 变体**（`tests/fixtures/cff_cid_mini.otf`），**不得引入任何第三方字体文件**（许可风险，见 R25；**本机也没有真实 CFF 字体可用，见 R31**）。**QA 另写独立最小结构读取器**验证夹具自身符合规范（**不复用工程师的解析器**）；**工程师的解析器读 QA 造的那份字节**——**夹具正确性与实现正确性分成两个独立判据**，见验收② | ① **CID-keyed CFF 夹具必含**：程序化生成的 CID-keyed 最小夹具可加载、其 `ROS` / `CIDSystemInfo` / `FDArray` / `FDSelect` 解析正确、且能**渲染出字形**——**断言目标码点的墨迹覆盖率 > 0，且该码点落在 `.notdef` 之外**（空画布不算「渲染出字形」）；② **夹具由 QA 独立生成，工程师读 QA 的夹具**（v1.3 追记 E 修订，主理人定；**口径已从「各自造夹具」改为「QA 造夹具 + 工程师读 QA 的夹具 + QA 另写独立结构读取器」**）：**夹具由 QA 独立生成**（严格按 OpenType CFF 规范（Table 9）：CID-keyed 必含 `ROS`(12 30)/`CIDFontVersion`(12 31)/`FDArray`(12 36)/`FDSelect`(12 37，**format 3**)/`CIDCount`(12 34)；**不存在 `CIDFontResources` 算子**（12 34 是 CIDCount，不是 CIDFontResources——v1.3 追记 F 更正主理人派单笔误）；含 `charset`、`CharStrings` INDEX、`Private DICT`、`Local`/`Global Subrs`；字形算子用 Type 2，**至少一个字形用 `rrcurveto`、至少一个字形走 `callsubr`/`callgsubr`**）。QA 另写**独立最小结构读取器**验证夹具自身符合规范；工程师的解析器读**同一份** QA 造的字节。**两份独立实现读同一份字节得到同样的轮廓** ⇒ 字节正确；只有一个能读 ⇒ 可分辨是哪一个有 bug。glyf 与 CFF 两份夹具须来自**同一套轮廓数据**，断言渲染**逐像素一致（容差 0）**。**🔴 `FDSelect` 必须支持 format 3**：真实的 Noto Sans CJK / 思源黑体用的就是 format 3——**若实现只支持 format 0，P03 全部做完，Linux 上中文照样是方框**（与 R28 同一类陷阱）。**⚠️ 本条验收的边界（R31）**：P03 的验收**只能证明「按规范构造的 CFF / CID-keyed 字节能被解析」**；「**真实 Noto Sans CJK 可加载」需在 N21 的真机上验证**，本机不具备条件（实测：本机 18 个 `.ttc` 共 55 个 face 全部是 glyf 轮廓、`.otf` 零个，见 R31）；③ `tests/fixture.rs` 断言**入库夹具与生成器输出逐字节一致**；④ `OTTO` 文件返回**可读错误**而非 panic；⑤ 现有测试全绿（**实测基线 1071 通过 / 0 失败 / 3 忽略，截至 `d27c7f5`（批次 C 结项；实测口径：`cargo test --workspace` 的 `passed` / `failed` / `ignored` 求和，见 §7.10 批次纪律第 8 条）**） | P01 P02 | **C** |
| P04 | **路径、URL 与数据目录跨平台** | `zl-platform/src/path.rs`、`zl-net/src/url.rs`（**只读参照，不改结构**）、`zhulong/src/lib.rs`、`zhulong/src/main.rs` | ① **`zl-net::Url` 保持批次 A 的三段结构**（`scheme` / `host` / `path` 三段分开保存，**不拼路径字符串**）；`zl-platform::path` 负责 `Url` ↔ `Path` 的**双向**转换，不在 `zl-net` 里做盘符判断；② 三种形态往返一致：`file:///C:/path/to.html` → `scheme="file"`, `host=""`, `path="/C:/path/to.html"`；`file:///home/x.html` → `path="/home/x.html"`；`file://server/share/a.html` → `host="server"`, `path="/share/a.html"`（UNC 主机落在 host 段）；③ 相对路径 `..`/`.` 归一与百分号解码；④ `zhulong::resolve_link` 改走跨平台解析（现实现只做 `parent().join(href)`，在 Linux 上对 `file://` 链接会拼出错误路径）；⑤ 数据目录：`%LOCALAPPDATA%\zhulong\`（Windows）/ `$XDG_DATA_HOME/zhulong`（Linux，缺省 `~/.local/share/zhulong`），`ZHULONG_DATA_DIR` 覆盖（§9.8）；⑥ 核对 HTML 文本节点里的 `\r\n` 是否产生双空格 | 单测：`file://` 三种形态往返一致；`..` 归一；`%20`/`%E4%B8%AD` 解码；**百分号编解码双向都做**（`percent_encode_path` + 解码，往返回到同一串；空格 → `%20`、中文 → UTF-8 百分号、`%` → `%25`——`%` 必须编码，否则「文件名里本来就有 `%`」与转义混淆、往返就不是同一个路径）；数据目录在两个平台的取值（含 `XDG_DATA_HOME` 未设置时的缺省）；`resolve_link` 对 `file://` 与相对链接给出预期路径；现有 `zhulong` 测试全绿；**`zl-net/src/url.rs` 的结构不被改动**（只被 `zl-platform::path` 引用） | P01 | **B** |
| P05 | **GB18030 / GBK 字符集** | `zl-net/src/charset.rs`、`zl-net/tests/`（字符集测试）、`zl-net/src/`（GB 解码表数据文件）、`zl-platform/src/font.rs`（家族名匹配用） | **批次 A 已把 `Charset::Gb18030` 与 `Charset::Gbk` 预留进枚举**（`is_supported()` 为 `false`、`is_reserved()` 为 `true`、`parse_charset` 已把 `gb2312`/`cp936`/`ms936`/`x-gbk` 映射到 `Gbk`），**P05 只需实现解码表并把 `is_supported()` 翻成 `true`**：GBK 双字节 + GB18030 四字节扩展。**表的数据来源与许可口径必须写进模块文档**：GBK/GB18030 的映射表是**国家标准 GB 18030-2000 的字符映射**，本项目的做法是**用仓库内的程序化生成器**产出该表（沿用 §9.9 的「零依赖程序化生成器」约定，**不引入第三方 crate、不拷贝第三方数据文件**），生成脚本与表的**许可口径**（标准本身不限制实施，但生成脚本与产出的表文件随仓库以 MIT/Apache-2.0 许可发布）在 `zl-net/src/charset.rs` 的模块文档里写清楚；备选方案见 N18（`encoding_rs`，需用户批准） | 单测：**表可校验**——至少一条测试用**已知字节序列**断言解码结果（GBK 的「中文」= `D6 D0 CE C4` → 「中文」；GB18030 四字节序列 → 对应汉字）；`Content-Type: text/html; charset=gb2312` 的响应按 GB18030 解码且不乱码；非法字节按容错策略处理（替换字符，不 panic）；`Charset::Gb18030.is_supported()` 为 `true`；模块文档写明数据来源与许可口径 | P01 | **C** |
| P06 | **TLS Provider 抽象 + Windows SChannel 后端** | `zl-net/src/tls.rs`、`zl-net/src/tls/schannel.rs`、`zl-net/src/http.rs`、`zl-net/Cargo.toml`、`zl-platform/src/schannel.rs`、`zl-platform/src/lib.rs`、`crates/zl-platform/tests/cross_platform.rs`（豁免名单） | ① `zl-net/src/tls.rs` 定义 `TlsProvider` / `TlsStream` / `TlsError` / `TlsErrorKind`（§5.6.2）——**纯逻辑，零 `unsafe`、零 `extern`、零平台分支**。② **SChannel FFI 放在 `crates/zl-platform/src/schannel.rs`，不进 `win32.rs`**（§9.6 白名单表：`win32.rs` = 窗口 + 配额，`schannel.rs` = TLS，职责分开）：`AcquireCredentialsHandle` / `InitializeSecurityContext` / `EncryptMessage` / `DecryptMessage` / `QueryContextAttributes`；`#![allow(unsafe_code)]`，**每个 `unsafe` 块前必须有 `// SAFETY:` 注释**（§9.5 约定）。**`allow` 覆盖 `deny` 的前提（防呆，v1.3 追记 D 追加，主理人裁定）**：`schannel.rs` 用 `#![allow(unsafe_code)]` 覆盖 crate 根的 **`deny(unsafe_code)`**——`crates/zl-platform/src/lib.rs:1` **故意用 `deny` 而不是 `forbid`**，正是为了让实现层文件能逐个 `allow`（`win32.rs:12` 就是这么做的，`lib.rs` 的模块文档里已写明这条）。**不要去改 crate 根的属性**——那会削弱整个平台层的 `unsafe` 边界。**其余 crate 用的 `#![forbid(unsafe_code)]` 是更严的口径，两处不要混淆**：Rust 里 `forbid` **不能**被内层 `allow` 覆盖（`deny` 可以），但 `zl-platform` 用的不是 `forbid`。③ `zl-net/src/tls/schannel.rs` 写适配器：**零 `unsafe`、零 `extern`**，只做类型转换与错误映射。④ `HttpClient` 增 `set_tls_provider(Box<dyn TlsProvider>)`，`HttpClient::new()` 行为不变。⑤ **Linux 后端本轮明确报错**：`TlsErrorKind::Unsupported` + 简体中文说明「当前平台暂不支持 TLS」；`https://` 在无 provider 时返回同样的 `Unsupported`（而不是 panic）。⑥ **把 `crates/zl-platform/src/schannel.rs` 加进 `cross_platform.rs` 的 `EXEMPT` 名单**（§9.6 白名单表；P08 的护栏会卡这条）。⑦ `zl-net` 新增对 `zl-platform` 的依赖（**向下依赖，方向正确**）：**只在 `crates/zl-net/Cargo.toml` 的 `[dependencies]` 加一行 `zl-platform.workspace = true`，根 `Cargo.toml` 无需改动**（`zl-platform` 已在根 `[workspace.dependencies]` 里声明为 `zl-platform = { path = "crates/zl-platform" }`）。**注意传递依赖**：`zl-net → zl-platform` 的**方向是对的**，但**代价是 `zl-net` 传递依赖了 `zl-paint` / `zl-text` / `zl-layout` / `zl-css` 整条渲染栈**（`zl-net → zl-platform → zl-paint → {zl-text, zl-layout, zl-css}`）——这是**已知且已登记**的代价（见 **R30**），**不是实现者做错了**；R30 的缓解方案（拆 crate）**属范围变更、须经主理人批准**，本轮**仅登记不处置** | 单测：Linux/无 provider 路径返回 `Unsupported` 且消息含「暂不支持 TLS」；`HttpClient` 未装 provider 时 `https://` 请求返回该错误；**`zl-net/src/tls/schannel.rs` 全文无 `unsafe` / 无 `extern`**——**该适配器不在规则 ①（`unsafe` 白名单）里**（白名单只有 `crates/zl-platform/src/` 下的平台实现层文件），所以**适配器里出现任何 `unsafe` 都会让 `check-platform` 失败**；规则 ⑤（`extern` 块 / `#[link]`）同理。**适配器不算平台层，不得豁免**（v1.3 追记 D 追加，主理人裁定）；Windows 上用本机自签证书起一个 TLS 测试服务器完成一次握手（**该测试标 `#[ignore]`**，需要证书）——**该 `#[ignore]` 测试必须在本机手动跑通一次并留记录**（记录写进文档或提交信息）：CI 的 `check-platform` **不执行 `#[ignore]` 测试**，若没人手动跑过，**SChannel FFI 这条最易出错的路径就等于从未被验证过**；`cross_platform.rs` 对 `schannel.rs` 不误报；现有测试全绿 | P01 C10 | **C** |
| P07 | **无窗口平台的 headless 降级路径** | `zhulong/src/main.rs`、`zhulong/src/lib.rs`、`zl-platform/src/stub.rs`、`zhulong/tests/headless_fallback.rs` | 服务器版国产 OS、容器、CI 里没有 X11/Wayland 桌面会话。`Window::open` 失败时，`zhulong open` **不退出**，改为把 `BrowserShell::render` 的画布写成 PNG 并打印路径 + 说明；CLI 增加 **`--headless` 显式开关**（显式开关与自动降级都要有：显式开关让 CI 可控输出路径，自动降级让「双击就开」的用法在无桌面环境也不至于报错退出） | 测试：无窗口后端时 `open --headless` 产出 PNG 且**退出码为 0**；不加 `--headless` 但无窗口时**自动降级**（同样产出 PNG、退出码 0、提示「当前环境没有图形会话，已改为离屏渲染」）；有桌面会话时行为与 M2 完全一致（现有 `browser_shell` 测试不变） | P01 P04 | **C** |
| P08 | **跨平台静态检查护栏**（v1.3 追记 B：**批次从「M3 收尾」提前到 C**） | `crates/zl-platform/tests/cross_platform.rs`（**批次 A 已落地雏形，P08 在同一文件上扩展**）、`crates/zl-platform/tests/fixtures/`（违规样例）、CI 配置（作业 `check-platform` 与 `check-deps`，见 §3.6.3） | **落地 §3.4.6 的六条规则**：① `unsafe` 边界白名单；② 平台分支边界（`cfg(target_os`/`cfg(windows)`/`cfg(unix)`/`cfg(target_family`）；③ 第三方依赖白名单（`cargo tree`）；④ 平台环境变量字面量；⑤ 系统调用绑定边界（`extern` 块与 `#[link(name=…)]`）；⑥ **`unsafe` 块的安全说明**（**v1.3 追记 D 追加，主理人裁定**）：每个 `unsafe` 块前必须紧邻 `// SAFETY:` 注释（§9.5 早有这条约定但此前无护栏在管，`win32.rs` 已守住，补进去即变成全仓回归防线）。**不另起 `scripts/check_platform.sh`**——两套护栏并存等于两套规则漂移。**规则 ③（`cargo tree`）的口径不变：需要 `cargo metadata`，由 CI 作业 `check-deps` 单独跑，不进集成测试**；规则 ①②④⑤⑥ 进集成测试 `cross_platform.rs`，由 CI 作业 `check-platform` 跑（两个作业名与 §3.6.3 的 CI 矩阵、P09 对得上）。**必须同时补上 QA 对批次 A 护栏实测出的 5 个漏报**（QA 用故意违规的孤儿 `.rs` 实测：护栏**真的会失败**，说明机制有效；但 10 个违规模式只抓到 5 个）：**G1 字面量换行**——`Path::new(` 与字面量不在同一行时抓不到（规则按**行**判断上下文）→ 上下文判断必须**跨行**（按整个文件做正则/记号匹配，不能只看单行）；**G2 `Path :: new` 带空格**——`PATH_MARKERS` 是精确子串匹配 → 改为**正则**匹配，允许任意空白（`Path\s*::\s*new`）；**G3 `std::path::MAIN_SEPARATOR` 拼路径**——规则里没有这一项 → 把 `MAIN_SEPARATOR` 加进路径拼接标记；**G4 `windows_sys::` 下划线写法**——规则只查连字符的 `"windows-sys"`，而 Rust 里写的是**下划线** → 同时匹配 `windows-sys` 与 `windows_sys`（`winapi` 同理）；**G5 原始字符串里的盘符路径**——规则查源码文本 `"C:\\`（Rust 普通字符串里要写两个反斜杠），而原始字符串 `r"C:\` 只有 1 个反斜杠 → 同时匹配普通字符串与**原始字符串**两种写法。**扫描器必须排除样例目录（易踩的坑，v1.3 追记 B 追加）**：护栏扫描仓库时**要跳过 `tests/fixtures/`**——否则样例文件里那些**故意的违规**会被扫出来，护栏就会**永远失败**（自己抓自己）。正确做法是**两段式**：① 扫描仓库时排除 `tests/fixtures/`；② 测试把 `tests/fixtures/` 下的样例**逐个喂给扫描函数**，断言**每一条都被命中**。即「扫仓库时不看样例，测样例时单独喂」。**扫描器必须以「文件内容」为输入（v1.3 追记 D 追加）**：形如 `scan_source(&str, path) -> Vec<Violation>`，测试才能把样例**内容**喂进去；若实现是「扫描函数自己遍历目录」，测试就依赖目录结构，样例挪个位置就**静默失效**。**规则 ② 与 ④ 依赖 P02**（字体目录与平台环境变量要先从 `zhulong` 迁到 `zl-platform`），**规则 ①、⑤ 与 ⑥ 依赖 P01**（`traits.rs` 等新模块要先存在；⑥ 还要在 P06 之后才能覆盖 `schannel.rs` 里的 `unsafe` 块），**豁免名单依赖 P06**（`src/schannel.rs` 与 `src/font.rs` 要进豁免名单）——**批次 C 里先把护栏扩完再豁免，可少返工一次**（主理人裁定） | ① 扩展后的测试对**故意违规的样例**（放在 `crates/zl-platform/tests/fixtures/`）**必须报出失败**：样例覆盖 §3.4.6 **六条规则** **以及 QA 实测的 G1–G5 五个漏报**，逐个对应一个违规样例；**每个样例要声明它专属的「期望命中的规则编号」**，断言比对的不是「非空」，而是「**命中的编号集合包含它专属的那一条**」——只断言「非空」的话，一个违规样例里往往同时含多种违规模式，只覆盖 G1 的扫描器也能通过 G2–G5 的样例，**这正是 G1–G5 当初能漏过去的原因**（原验收只断言「护栏会失败」，而漏报的五条就是「护栏对该样例不失败」）；② **样例文件本身不能被 `cargo test` 当成测试编译**，**且必须能被扫描器读到**（这是一对）。**兜底方案二选一**：**方案 A（推荐）**——样例放 `tests/fixtures/`（该目录不被 Cargo 自动发现为测试目标），并**加一条防呆断言「`tests/fixtures/` 下没有 `main.rs`」**（若误建 `main.rs`，整个目录会被当成一个测试目标）；**方案 B**——样例放在 `tests/` 的**子目录**里 + 顶部加 `#[cfg(any())]`，扫描器仍跳过该目录。（原句的「若不可用则改用 `#[cfg(any())]`」作为**兜底**是多余的：孤儿 `.rs` 本来就不会被编译，`#[cfg(any())]` 是给「会被编译的测试文件」用的。**参考事实**：Cargo 的集成测试自动发现只认 `tests/*.rs` 与 `tests/*/main.rs`，`tests/fixtures/` 下的 `.rs` **不会**被编译成测试目标）；③ **扫描器扫仓库时排除 `tests/fixtures/`，测试时再把样例逐个喂进去断言命中**（两段式：自己不能抓自己，见「要做的事」里的说明）；**扫描器按内容输入**（`scan_source(&str, path) -> Vec<Violation>`），样例逐个喂入，不依赖目录结构；④ 对当前仓库返回通过；豁免名单里的文件确实存在；⑤ CI 作业 `check-platform` 跑 `cargo test -p zl-platform --test cross_platform`；CI 作业 `check-deps` 跑规则 ③ 并在**引入未批准 crate 时失败**；⑥ 规则 ①⑤ 的豁免名单含 `win32.rs` 与 `schannel.rs`（P06 落地后）；规则 ②④ 对 `zhulong/src/lib.rs` **不再报违规**（P02 迁移后）；⑦ **第 6 条规则专有的验收**：一个含 `unsafe` 块但**没有** `// SAFETY:` 注释的样例**必须被命中**；且**现有 `win32.rs` 的每一个 `unsafe` 块都必须带 `// SAFETY:`**——新规则**不得对现有代码误报**（`win32.rs` 已守住这条，补进去不产生历史欠账）；`schannel.rs` 里的每个 `unsafe` 块同样必须带 `// SAFETY:`（P06 落地后） | P01 P02 P03 P05 P06 P07 | **C** |
| P09 | **Linux / 国产 OS 构建目标与 CI 矩阵** | `rust-toolchain.toml`、CI 配置、`docs/12-build-targets.md` | ① 目标三元组：`x86_64-unknown-linux-gnu`（直接支持）、`aarch64-unknown-linux-gnu`（鲲鹏/飞腾，需 `aarch64-linux-gnu-gcc`）、`x86_64-unknown-linux-musl`（静态链接，利于国产环境离线部署，需 `musl-tools`）、`loongarch64-unknown-linux-gnu`（龙芯，需 `loongarch64-linux-gnu-gcc`，Rust 1.74+ 官方 tier-2）；② 说明「零第三方依赖」带来的交叉编译优势：只需 `rustup target add` + 一个 C 链接器，**无需 vendoring 依赖、无需联网拉包**；③ CI 矩阵：`windows-latest` / `ubuntu-latest` / musl 容器 / `aarch64` 交叉编译（只编不跑）；④ 记录每个目标的工具链依赖与验证状态 | `cargo build --target x86_64-unknown-linux-gnu` 与 `--target x86_64-unknown-linux-musl` 成功；`aarch64` 与 `loongarch64` 交叉编译成功（CI）；`docs/12-build-targets.md` 列出每个目标的工具链前置与状态；**本项目当前不含任何第三方 crate，因此 `Cargo.lock` 在所有目标上不变** | P08 | **M3 收尾** |
| P10 | **渲染基线跨机一致性复核** | `zhulong/tests/render_regression.rs`、`zhulong/tests/snapshots/*.png`、`docs/12-build-targets.md` | B10 的 10 张 PNG 基线固定用仓库内夹具字体 `zl-text/tests/fixtures/tiny.ttf`（程序化生成，中文是方框），**与系统字体无关** → 理论上跨机逐字节一致。在 Linux CI 上跑同一套基线，验证：(a) 浮点/字形度量是否真的跨平台一致；(b) PNG 编码是否逐字节一致；(c) 若不一致，是布局差异还是编码器差异 | Linux CI 上 `render_regression` 通过（或产出一份**明确的差异清单**：哪些页、哪些像素、差异原因）；若 PNG 编码不一致，改用「解码后逐像素比较」口径并记录到 §9.9 | P09 | **M3 收尾** |
| P11 | **X11 后端立项（只出设计，不在本轮实现）** | `docs/13-x11-backend-design.md` | ① 目标形态：X11 only，还是 XWayland 兼容层优先（见 N20、R24）；② 依赖：`libX11`（`x11` crate 需批准，或手写 FFI 约 800–1200 行 `unsafe`，与 §2.3 同一模式）；③ 与 `WindowBackend` trait 的逐方法映射表（`open` → `XOpenDisplay`+`XCreateWindow`、`present` → `XPutImage`、`poll_event` → `XNextEvent`、`read_pixel` → `XGetImage`）；④ Wayland 原生后端的取舍（wlroots/wayland-client，需批准）；⑤ 与现有 `win32.rs` 的差异清单（DPI/缩放、字体、光标主题、键盘布局 XKB）；⑥ 独立里程碑的任务拆分与工时估算 | 产出一份设计文档 `docs/13-x11-backend-design.md`，含 trait 映射表、依赖选项（自研 FFI vs 第三方 crate，需用户批准）、工时估算与里程碑建议；**本轮不写任何 X11 代码** | P01 | **立项（独立里程碑）** |

#### P 段的三点说明

1. **为什么 P03（CFF）优先级这么高**：它是「Linux 上中文能不能显示」的**唯一决定因素**。Noto Sans CJK 与思源黑体的官方 OTC/OTF 发行版都是 CFF 轮廓，当前 `zl-text` 只支持 glyf → 即使字体文件在 `/usr/share/fonts` 里，也会加载失败并回退到 5×7 点阵字体 → 中文全是方框。Debian/Ubuntu 的 `fonts-wqy-microhei`、`fonts-wqy-zenhei`（文泉驿）是 TrueType 轮廓，可作为过渡期兜底，因此 `FONT_CANDIDATES_LINUX` 把它们排在最前。
2. **P02 与 P03 的关系**：P02 让内核**找到**字体，P03 让内核**读得懂**字体。两者缺一不可；只做 P02 会在 Linux 上得到「找到了但加载失败」的假象。
3. **P08 是所有 P 任务的护栏**：它把「平台分支只允许出现在 `zl-platform/src/` 下」和「`unsafe` 只允许出现在平台实现层文件内」从口头约定变成 CI 里的**可执行断言**。P08 之前，P01 的三层分层只是文档；P08 之后才是**可回归的约束**。

#### 批次 A 落地对账与 v1.3 追记（2026-11-27，架构师）

工程师交付批次 A（`37c090f` / `ecd434e` / `239a4fa`，未 push）。架构师逐项核对源码后，以下四条**与 v1.3 原始设计有出入**，按「设计服从已落地事实」的原则修订规格（**不要求工程师回改批次 A 的代码**）：

| # | 批次 A 的落地 | 与 v1.3 原设计的出入 | 裁定 |
| --- | --- | --- | --- |
| 1 | `zl-net/src/url.rs` 删除 `Url::file_path()` / `Url::from_file_path()`（原含 `/X:/`、`X:` 盘符判断）与 `UrlError::MissingFilePath` / `RelativeFilePath`；`Url` 改为 `scheme` / `host` / `path` **三段分开保存、不拼路径字符串** | 原 P04 写的是「`file://` ↔ 路径双向转换」，隐含 `zl-net` 持有盘符知识 | **接受，且更好**。路径↔URL 的转换是**平台知识**（盘符、UNC），归 `zl-platform::path`；`zl-net` 只做协议解析。**P04 规格改为**：`zl-net::Url` 结构**不动**，`zl-platform::path` 负责 `Url` ↔ `Path` 双向转换；三形态映射已在 §7.10 P04 写明（`file:///C:/x` → `path="/C:/x"`；UNC 主机落在 `host` 段） |
| 2 | `zhulong/src/lib.rs` 新增 `FontLoadError { NotFound, Unsupported, Invalid }` + `load_font_detailed()`；`resolve_text_engine` 的 note 分三档（「没找到」/「找到但格式不支持（点名 CFF 需要 P03）」/「其它」），`load_font()` 签名不变 | 原 §5.6.2 的 `FontLocator::locate` 返回 `Option<PathBuf>` | **接受**。`Option` 无法区分「没找到」与「格式不支持」，而后者在 Linux 上是常态（§3.5.3 表 1、R28）——批次 A 已经把 §3.5.3 说的「问题被掩盖成一行 note」解掉了。**规格改为**：`locate` / `locate_by_family` 返回 `Result<_, FontLoadError>`；**`FontLoadError` 与 `load_font_detailed` 随 P02 从 `zhulong` 移进 `zl-text`（新模块 `zl-text/src/font.rs`）**——`Unsupported`/`Invalid` 是字体格式层面的事，与 `zl_text::FontError` 同源；`zl-platform` 只能向下依赖 `zl-text`，把类型放在 `zhulong`（上层）或 `zl-platform`（平台层）都讲不通。`zhulong` 用 `pub use` 再导出，旧调用点零改动 |
| 3 | `zl-net/src/charset.rs` 已把 `Charset::Gb18030` / `Charset::Gbk` 预留进枚举（`is_supported()`=false、`is_reserved()`=true），`parse_charset` 已映射 `gb2312`/`cp936`/`ms936`/`x-gbk` | 原 P05 写的是「实现 GBK 双字节 + GB18030 四字节扩展」 | **接受，范围收窄**。**P05 改为**：只需实现解码表并把 `is_supported()` 翻成 `true`，枚举与解析部分不用再动 |
| 4 | `crates/zl-platform/tests/cross_platform.rs` 已落地护栏雏形（四条 Windows 专属检查 + 豁免名单） | 原 P08 写的是「`scripts/check_platform.sh`，四条规则」 | **接受，且改为扩展而非另起**。**两套护栏并存等于两套规则漂移**。**P08 改为**：在 `cross_platform.rs` 同一个文件上扩出 §3.4.6 的五条规则（**v1.3 追记 D 起已扩为六条**，新增第 6 条「`unsafe` 块安全说明」）；`cargo tree` 白名单（第 3 条）需要 `cargo metadata`，**不进集成测试**，由 CI 作业 `check-deps` 单独跑；其余规则 ①②④⑤（**追记 D 起为 ①②④⑤⑥**）由 CI 作业 `check-platform` 跑 `cargo test -p zl-platform --test cross_platform`（作业名见 §3.6.3） |

**连带修订**：§3.4.3 `FontLocator` 行、§3.4.6 规则表（新增第 5 条「系统调用绑定边界」；**v1.3 追记 D 再新增第 6 条「`unsafe` 块安全说明」**）、§5.6.2（`FontLocator` 签名 + `FontLoadError` + `FONT_CANDIDATES_LINUX`）、§7.10 P02 / P04 / P05 / P06 / P08、§9.6（白名单表 + 五条规则，**追记 D 起为六条**）、§4（文件列表）。

**批次 A 与 v1.3 的关系**：批次 A 的 C01–C07 与跨平台地基**没有冲突**；批次 A 已经提前落地了三件 P 段的事（`Url` 三段结构、`FontLoadError` 三分类、字符集预留位）与一件 P08 的雏形，P 段的任务书已按上述四条对账修订，工程师**不需要回改批次 A 的代码**。

#### QA 批次 A 复核对账与 v1.3 追记 B（2026-11-27，架构师）

QA 对 M3 批次 A 做**独立验收**，用故意违规的样例实测了护栏，报出 5 个源码缺陷。主理人逐条核实属实并派回工程师修复。其中 **D-04、D-06 需要架构文档同步**，**G1–G5 需要 P08 任务书吸收**，另有**一处批次调整**。本节是这三件事在文档里的落点索引。

| # | QA 报出的问题 | 事实核对 | 文档裁定 | 落在哪 |
| --- | --- | --- | --- | --- |
| **D-04** | `crates/zl-netctx/src/store.rs` 的 `CookieKey::of()` 把 `secure` 放进了键里 → 先存 `sid=1` 再存 `sid=2; Secure` 会变成**两条同名 Cookie**，`Cookie:` 请求头变成 `sid=1; sid=2` | 属实。RFC 6265 §5.3 第 2 步的**替换键是 `(name, domain, path)`**，**不含 `secure`**——`secure` 是 Cookie 的**属性**，不是它的**身份** | **键改为 `(domain, path, name, partition)`**；`insert` 语义是「替换同名同域同路径同分区的那一条」，不是追加。`secure` 只在**读取时**决定该 Cookie 是否可随 HTTPS 发出 | §2.7（新增「Cookie 罐的键」段）、§5.2（`matching` / `insert` 注释）、§7.3 C07 行（验收加「先 `sid=1` 再 `sid=2; Secure` → 罐里只剩一条，`Cookie:` 头不出现 `sid=1; sid=2`」） |
| **D-06** | `crates/zl-principal/src/lib.rs` 的 `PrincipalRegistry` 是 `Vec` + `iter().find()`，允许**同 ID 多条**；`register_human()` 每次插 0 号，两次登记后 `len() == 2` | 属实 | **架构文档不改代码描述**（代码由工程师修），但这是**跨文件的行为约定**：`zl-kernel` 的主体表与 `zl-netctx` 的 `owner` 字段都依赖「主体 ID 在注册表内唯一」 | §9.1（新增「主体 ID 的唯一性约定」段：`PrincipalId::HUMAN`（0 号）是人的固定 ID，重复登记**视为更新**） |
| **G1–G5** | 护栏机制**确实会失败**（QA 用故意违规的孤儿 `.rs` 实测，10 个违规模式抓到 5 个）→ 机制有效，但有 **5 个漏报**：G1 字面量换行（`Path::new(` 与字面量不同行，规则按**行**判断上下文）、G2 `Path :: new` 带空格（`PATH_MARKERS` 是精确子串匹配）、G3 `std::path::MAIN_SEPARATOR` 拼路径（规则里没这一项）、G4 `windows_sys::` 下划线写法（规则只查连字符 `"windows-sys"`）、G5 原始字符串里的盘符路径（`r"C:\` 只有 1 个反斜杠） | 属实。批次 A 的护栏是**雏形**，规则按行判断 + 精确子串匹配，两种匹配方式都不足以覆盖 Rust 的书写自由度 | **P08 任务书必须同时补上 G1–G5**，并补一条验收：**违规样例必须能被护栏抓住，且样例本身不能被 `cargo test` 当成测试编译** | §7.10 P08 行（批次列改为 **C**、依赖改为 **P01 P02 P06**、内嵌 G1–G5 各自的修法与验收） |
| **批次调整** | — | — | **P08 从「M3 收尾」提前到批次 C**：批次 C 要动 `crates/zl-platform/src/{font,schannel}.rs`——正是护栏要豁免的两个文件。先扩完护栏再豁免，少返工一次 | §7.10「批次归属」与「批次纪律」第 1 条、§3.6.3 CI 作业表（新增 `check-deps` 作业） |

#### 批次 B 落地对账与 v1.3 追记 C（2026-11-27，架构师）

工程师交付批次 B（`5c90b35`，未 push；C08–C10 + P01 + P04）。架构师逐项核对源码后，把落地与原设计的出入**逐条对账**。原则同批次 A：**设计服从已落地事实**，但**事实与原设计冲突时要说明为什么**，不能默默分叉。

| # | 批次 B 的落地 | 与 v1.3 原设计的出入 | 裁定 |
| --- | --- | --- | --- |
| 1 | `zl-platform/src/path.rs` 新增 `percent_encode_path` | 原 P04 只写了「百分号解码」 | **接受，且是补漏**。只解码不编码，拼出来的 `file:` URL 本身**不合法**（路径里有空格或中文时）。编码口径按 RFC 3986：`pchar` 的合法子集 + `/` + `:` + `@` 保留，其余百分号编码；**`%` 必须编码**，否则「文件名里本来就有 `%`」与转义混淆，往返就不是同一个路径。P04 验收补「双向都做编解码，往返一致」 |
| 2 | **新 crate `zl-kernel`** 落地（C10）：`src/{lib,kernel,loader}.rs` + `tests/document_loader.rs` | §4 的文件列表原把它整体归到 M5–M9 | **接受**。`zl-kernel` 的**存在**是 M3 的事（内核雏形），**内容**分批长：M3 落 `lib/kernel/loader`，M5 起加 `events/headless/loop`，M6 加 `script_host`，M7 加 `semantic/takeover/kb_bridge`，M8 加 `api_mount`，M9 加 `node_server`。依赖方向 `zl-kernel → {zl-netctx, zl-net, zl-principal, zl-platform}` 全部向下 ✅ |
| 3 | `zl-netctx/src/registry.rs` 新增 `DenyReason::NotFound` 与 `BindDecision::Gone`（`check_bind` 对应 `BindError::Gone(id)`） | 原规格是三态（`Allow` / `NeedApproval` / `Deny`） | **接受**。批次 A 的错误文案纪律要求把「上下文**不存在**」与「上下文**已销毁**（墓碑）」分开报错——两者语义完全不同：前者是调用方传错了 id，后者是 `epoch` 递增之后的迟到请求。**`Gone` 不是拒绝的一种**，它与 `Deny` 并列 |
| 4 | `zl_net::NetError` 新增 `Gone { message }` 变体 + `is_gone()` | 原规格未列 | **接受**。与 `BindError::Gone` 配对：上下文销毁后迟到的请求用它失败，而不是当成普通 I/O 错误。`NetError` 的完整变体清单同步进 §5.2 与 §7.3 C04 |
| 5 | `zl-kernel::Clock` 与 `zl-netctx::Clock` **各自定义**（方法集相同、trait 约束略不同），中间用 `ContextClock` 适配层桥接 | §9.3 规定**一个** `Clock` trait（`zl-kernel::clock` 模块，方法 `monotonic_ns()` + `wall_ms()`） | **不接受重复**。裁定见 §9.3「归属说明」：**全局只有一个 `Clock`**，trait 定义在 `zl-netctx`，`zl-kernel` 用 `pub use` 转出；删掉 kernel 侧重复的 trait 与两个实现，**删掉 `ContextClock` 适配层**（同一个 trait 之后不需要转换）。**依赖图不变、不动任何 `Cargo.toml`**——`zl-kernel` 本来就依赖 `zl-netctx` |
| 6 | 两个 `Clock` 都**只有** `now_ms() -> u64` | §9.3 要求 `monotonic_ns()` + `wall_ms() -> Option<u64>` | **部分接受**。`now_ms()` 保留（M3 的 Cookie 过期、缓存 TTL、事件日志时间戳够用，且已是落地事实）；**`monotonic_ns()` 必须补**——墙钟会被 NTP 校正跳变，M5 的时间预算（E13）与时间线的 `t_mono_ns` 不能靠墙钟累加。这是**加法式**改动（不破坏任何现有调用点）。`wall_ms()` 的 `Option` 化随 M5 时间线产物一并落地 |
| 7 | §9.3 的 `clippy::disallowed_methods` lint **尚未配置**（根 `Cargo.toml` 的 `[workspace.lints]` 只有 `cargo.unused_workspace_dependencies = "allow"`）；`std::time::Instant::now` / `SystemTime::now` 仍被多处直接调用 | §9.3 把它写成「禁止直接调用 `std::time`」的**机械**约束 | **接受为已知缺口**，列为待办。补 lint 时注意 `zl-platform/src/traits.rs` 的 `EventQueue::wait_event` 也在调 `Instant::now()`——它需要改用 `Clock` 或另找出路 |
| 8 | `zl-net/src/http.rs` 的 `User-Agent` 优先级改为「**请求里带了就用请求里的**，没带才用 `HttpClient` 的默认值」 | 原实现里 `is_managed_header` 把 `user-agent` 排除在调用方头之外，导致请求自带的 UA 被丢弃、客户端默认值覆盖 | **接受，且是修 bug**。原行为让 `ClientIdentity.user_agent` **完全失效**（上下文设了 UA，最终发出的还是客户端默认值）。现在的口径是**请求头优先、客户端默认值兜底**；`host` / `content-length` / `connection` 仍由客户端独占写。`Headers::get` 大小写不敏感，`user-agent` 与 `User-Agent` 都命中 |
| 9 | `NetworkContext` 新增 `now_ms()`（读注入的时钟）与 `set_clock()` | 原规格的 `NetworkContext` 结构体没有时钟入口 | **接受**。测试要断言时钟透传（Cookie 过期、TTL、日志时间戳都依赖它）。结构体同步进 §2.7 与 §5.2 |
| 10 | `CookieStore::snapshot_with_partitions()` / `snapshot_partition()` 与 `CacheStore::snapshot()`；上下文层 `snapshot_cookies_with_partitions()` / `snapshot_cache()` | 原规格只有 `snapshot_cookies()` | **接受**。**克隆上下文必须保住 Cookie 的分区键**——丢掉键会让克隆出来的 Cookie 掉进默认分区，等于绕过 N-A4 的分区隔离 |
| 11 | `zl-platform/src/traits.rs` 的 `WindowBackend: EventSource`（超 trait）；`wait_event` 在 Win32 上用 `PeekMessageW` + 1ms 轮询 | §5.6.2 的签名把 `WindowBackend` 与 `EventSource` 写成两个独立 trait | **接受**。`WindowBackend: EventSource` 让「后端必须能出事件」成为**类型级**约束；`wait_event` 必须**真的**遵守超时上限（原 `GetMessageW` 是阻塞的，超时形同虚设），M6 的内核事件循环拿它当「这段时间没有新事件」的信号用。两条硬约束已写进 §5.6.2 |
| 12 | 工程师提问：P06 的 `TlsProvider` 依赖方向，(a) `zl-platform` 依赖 `zl-net` / (b) trait 下沉 | — | **(a) 排除**（平台层依赖业务层，方向反了，且 `zl-net` 将来要用平台熵时会成环）。**(b) 的方向对，但 trait 的落位原规格已定**：`TlsProvider` / `TlsStream` 定义在 **`zl-net/src/tls.rs`**（业务侧持有抽象、注入点在那里），SChannel 的 FFI 在 **`zl-platform/src/schannel.rs`**，适配器在 **`zl-net/src/tls/schannel.rs`**（零 `unsafe`），依赖方向 `zl-net → zl-platform`（向下）。**批次 C 按 P06 任务书原样执行即可，不需要再定**（§3.4.3 已补明「trait 放进 `zl-platform`」也被排除的理由） |

**追记 C 的待办（交主理人排期）**：

| # | 事项 | 影响面 | 建议批次 |
| --- | --- | --- | --- |
| 1 | `Clock` 合并为一个（`zl-netctx` 持有，`zl-kernel` 转出，删 `ContextClock`） | `zl-kernel/src/kernel.rs`、`zl-netctx/src/context.rs` | **已落地**（`5901521`，2026-11-27）：trait 留在 `zl-netctx/src/context.rs`，`zl-kernel` 用 `pub use` 原样转出，`ContextClock` 与重复实现已删。**`monotonic_ns()` 的返回类型已裁定为 `u64`**（主理人 2026-11-27），规格已按落地事实改定（见 §9.3「落地状态」） |
| 2 | `Clock` 补 `monotonic_ns()` | 同上 | **已落地**（`5901521`，2026-11-27，与 1 同批）。`SystemClock` 用 `OnceLock<Instant>` 存进程起点基线，`FixedClock` 的单调时刻跟着 `now_ms` 一起推进 |
| 3 | 配置 `clippy::disallowed_methods` 并让 `EventQueue::wait_event` 改用 `Clock` | 根 `Cargo.toml`、`zl-platform/src/traits.rs`、`zl-netctx/src/context.rs`、`zl-kernel/src/kernel.rs` | M5 前（不阻塞 M3） |

#### QA 复核对账与 v1.3 追记 D（2026-11-27，架构师）

QA 对 M3 批次 A/B 做独立验收：D-01～D-06 六条缺陷全部关闭（**ROUTE: NoOne**），D-04 / D-06 按 v1.3 追记 B 的裁定实现后，QA 另写了 13 条独立断言验证通过；护栏的 G1–G5 归 P08 / 批次 C。验收过程中 QA 另外报出**两条文档层面**的事项，本节是它们的落点索引。

**QA 的验收资产规模（v1.3 追记 D 追加，2026-11-27）**：QA 这轮的独立验收资产是 **11 个文件 / 195 条用例 / 2792 行**，且**全部自造字节**——自写位流写入器 + xorshift64* PRNG 生成测试数据，**不复用工程师的 `vectors.rs` 向量**。这是「**验收独立性**」的**可查证据**，比一句「QA 已验收」有分量：**测试向量不共享，就不会与实现共享同一个错误假设**——若 QA 直接用工程师的向量，工程师写错了向量、QA 就会跟着错，两个人的绿色互相印证，什么也证明不了。

| # | QA 报出的问题 | 事实核对 | 裁定 | 落在哪 |
| --- | --- | --- | --- | --- |
| **Q1** | `NetError` 变体清单**漂移**：文档只列了 8 个变体，漏了代码里早已存在的 `BodyTooLarge`（`crates/zl-net/src/http.rs`「响应体超过上限」） | 属实 | **补进清单**。这是文档漏改，不是代码问题 | §5.2 的 `NetError` 定义块、§7.3 C04 行 |
| **Q2** | D-02 的修复把「请求方法 / 请求目标 / 请求头名 / 请求头值不合法」报成了 `NetError::InvalidUrl`，`Display` 渲染成「**URL 非法**：请求头名不合法：X」——URL 本身是好的 | 属实（`http.rs` 里 4 处 `InvalidUrl` 调用点：方法、请求目标、请求头名、请求头值）。**更糟的是它会误导上层分流**：按「用户给的地址错了 → 提示换地址」处置，而正确处置是「调用方代码写错了 → 不重试」 | **采纳 QA 的建议，新增 `NetError::InvalidRequest(String)`**（Display：「请求非法：{message}」），把那 4 处从 `InvalidUrl` 里分出来。理由见 §9.2——**调用方错误要单独成类**。退一步的方案（复用 `Protocol`）**不采纳**：`Protocol` 的语义是「响应不符合 HTTP/1.1」，用在请求侧仍然不准 | §9.2 错误分类、§5.2 的 `NetError` 定义块、§7.3 C04 行 |
| **Q3** | **中文路径 / 中文查询参数的 URL 现在发不出去**：`http://example.com/中文` → 「请求目标里不能出现非 ASCII 字符 U+4E2D」；`http://example.com/a b` → 「请求目标里不能出现空格」。方向是**安全的**（裸空格会把请求行劈成两半，是请求走私面），但和 URL 层「不做百分号编码」撞在一起就成了硬伤 | 属实。根因：`zl-net/src/url.rs` 的 `Url::path_and_query()` 直接返回原始 `path` / `query`；而 `zl_net::url::percent_encode(text, EncodeSet)` **早就存在**（公开 API）。`http.rs` 自己的注释也写明了「路径与查询里的非 ASCII 字符应当先做百分号编码，v1 的 URL 层不做这一步，所以在这里拒绝」 | **URL 层负责编码，HTTP 层只负责拒绝**——职责边界写进规格。落点：`Url::parse` 解析 `path` / `query` 时用**已有的** `percent_encode(text, EncodeSet::Path / Query)` 规范化（WHATWG 口径：URL 的 path/query 恒为 ASCII 的百分号编码形式），**零新增依赖、零新增编码器**；`percent_encode` 的 `%` 保留语义正好满足「已编码的不二次编码」。`http.rs` 的 `find_illegal_target_char` **保留**为纵深防御，但不再承担规范化职责。**为什么必须在解析时规范化而不是发请求时才编**：`CacheStore` 用 `url.to_string()` 作缓存键，`/中文` 与 `/%E4%B8%AD` 若不等价，同一个资源会占两条缓存条目。**主理人追加三条补充（编码顺序、fragment 一并规范化、缓存键等值性硬断言），见本节下方的「Q3 的三条补充」** | §5.2 新增「URL 的百分号编码不变式」与「百分号编码的两个契约」、§7.3 C02 与 C04 行的验收 |
| **Q4** | `docs/00-overview.md` 末尾的提交链停在 M2 | 属实 | **更新** | `00-overview.md` 末尾 |

**Q3 的三条补充（v1.3 追记 D 追加，2026-11-27，主理人裁定）**

Q3 的裁定本身（**URL 层负责编码、HTTP 层只负责拒绝**）不变。主理人追加三条补充，把口径**补完整**——不是推翻，是补上「顺序」「范围」「怎么验」三处会被反复问到的细节。三条的**完整表述**在 §5.2「URL 的百分号编码不变式」，此处只留索引：

| # | 补充 | 要点 | 落在哪 |
| --- | --- | --- | --- |
| **Q3-1** | **编码顺序** | **先 `normalize_path`（去点段、special scheme 的 `\`→`/`），再做 `percent_encode`**——顺序按 WHATWG，**点段处理在前、百分号编码在后**。**注意：顺序不是正确性的前提，而是与浏览器对齐的选择**——Path 编码集不含 `.` 与 `/`、`remove_dot_segments` 只匹配字面 `..`，所以**两种顺序的结果完全相同**；按 WHATWG 的顺序是为了与浏览器一致、将来扩展编码集时不引入偏差（v1.3 追记 D 追补，2026-11-27，更正早先写错的因果，详见 §5.2）。**`resolve_relative` 的连带要求**：`merge_paths(&base.path, &parts.path)` 拼接后要**再走一次「normalize_path → percent_encode」**；此时 `base.path` **已是编码后的形态**（`/` 在保留字符集里不会被编码，所以 `merge_paths` 找最后一个 `/` 仍成立） | §5.2「URL 的百分号编码不变式」、§7.3 C02 行 |
| **Q3-2** | **fragment 一并规范化** | fragment 按 **`EncodeSet::Fragment`** 一并规范化。理由：`Url` 的 `Display` 是**对外的序列化口**，fragment 不编码则 `Display` 可能输出带**裸空格**的非法 URL。这不是扩大范围，是把「URL 层负责编码」的口径补完整。**连带**：`Url` 结构体的 `pub path` / `pub query` / `pub fragment` 三个字段的**文档注释**从「保持百分号编码的原样」改成「**已百分号编码**」——这是**对外可见的字段语义变更**，必须在源码里同步 | §5.2「URL 的百分号编码不变式」（含字段语义变更表）、§7.3 C02 行 |
| **Q3-3** | **缓存键等值性（硬断言）** | **`parse("http://a/中文")` 与 `parse("http://a/%E4%B8%AD")` 必须得到相等的 `Url`**（`to_string()` 结果相同）。这是缓存键不分裂的**直接证明**，比「编码正确」更具体、更好验；同时是「`%` 不二次编码」的回归防线（若 `%` 被误编成 `%25`，这条断言立刻失败） | §5.2「URL 的百分号编码不变式」、§7.3 C02 行验收 |

**Q3-3 为什么必须写成「等值」而不是「编码正确」**：Q3 的问题最初被描述成「中文 URL 发不出去」——那是一个**现象**；而缓存键分裂是一个**静默的损害**（同一个资源占两条缓存条目，用户看不出任何异常，只是命中率悄悄下降）。验收项若只写「编码正确」，工程师可能实现出「`/中文` 被编成 `%E4%B8%AD`」但 `/中文` 与 `/%E4%B8%AD` **走了两条不同的键路径**；写成等值断言，就把它钉死了。

**追记 D 的一条「不要统一」说明**：仓库里现在有**两个**百分号编码器——`zl_net::url::percent_encode(text, EncodeSet)`（批次 A 就有）与 `zl_platform::path::percent_encode_path(raw_path)`（批次 B 新增）。二者的**保留字符集完全一致**（RFC 3986 `pchar` + `/` + `:` + `@`，其余百分号编码），**唯一差别是 `%` 的处理**，而那正是**契约差异，不是实现差异**：

| 函数 | 输入是什么 | `%` 怎么办 | 干什么用 |
| --- | --- | --- | --- |
| `zl_net::url::percent_encode(text, set)` | **URL 分段**（可能已经含 `%XX`） | **保留** | **规范化**：把含非 ASCII 的分段变成可传输的 ASCII 形式 |
| `zl_platform::path::percent_encode_path(raw)` | **原始文件系统路径**（`%` 是字面字符） | **编码成 `%25`** | **构造**：把文件路径变成 `file:` URL 的 path 分段 |

**两者都不该被「统一」**：服务不同 URL 方案（`http(s):` 的请求目标 vs `file:` 的路径分段）、输入语义也不同（URL 分段 vs 文件系统路径）。若把其中一个改成另一个的 `%` 语义，会出现两个 bug 之一：`%25` 被二次编码成 `%2525`（原始路径往返不回来），或者文件路径里的字面 `%` 被当成转义前缀（文件名读错）。写进文档是为了防止后人看到两个近似概念就把语义改齐。

**追记 D 的待办（交主理人排期）**：

| # | 事项 | 影响面 | 建议批次 |
| --- | --- | --- | --- |
| 1 | `NetError::InvalidRequest` 变体 + 把 4 处 `InvalidUrl` 改过去 + `Display` 文案 | `crates/zl-net/src/http.rs`（枚举、`Display`、4 处调用点） | **已落地**（`2ab75b8`，2026-11-27）：枚举加了 `InvalidRequest(String)`，`Display` 渲染「请求非法：{message}」，并另加了 `is_caller_error()` 供上层分流（§9.2 的第三类：调用方错误**不该按「换个地址重试」处置**）；原 4 处请求侧错误已改报 `InvalidRequest` |
| 2 | `Url::parse` 规范化 **path / query / fragment** 的百分号编码（用**已有的** `percent_encode`，不新增编码器）；**顺序：先 `normalize_path` 再 `percent_encode`**（Q3-1）；`resolve_relative` 的 `merge_paths` 之后**再走一次这两步**；**`pub path` / `pub query` / `pub fragment` 三个字段的文档注释改成「已百分号编码」**（Q3-2，字段语义变更，源码必须同步）；补**缓存键等值性**硬断言（Q3-3） | `crates/zl-net/src/url.rs`、`crates/zl-net/tests/` | **已落地**（`2ab75b8`，2026-11-27）。架构师逐项核对源码：落点确为**解析阶段**（不是发送阶段）；三个字段的文档注释已改成「**已百分号编码**」（`url.rs:128/133/135`）；fragment 按 `EncodeSet::Fragment` **一并规范化**；顺序确为**先 `normalize_path` 再 `percent_encode`**（封装为 `normalize_and_encode_path`），且 `resolve_relative` 的 `merge_paths` 之后**再走一次两步**；缓存键等值性有**独立断言**（`裸中文与已编码写法得到同一个串_缓存键不分裂`，比对 `to_string()`）——**与 Q3 及三条补充逐条对齐** |
| 3 | `docs/00-overview.md` 末尾提交链 | 文档 | 本轮已改 |

#### 批次 C 落地对账与 v1.3 追记 G（2026-11-28，架构师）

六个任务全部交付并已 push（HEAD `d27c7f5`）：P02 `ddb54ae`、P03 `a1c337f` `17e3fdc`、P05 `1e5bc69` `70ac225`、P06 `4b6dc46` `01e0078`、P07 `b350289` `82568dc`、P08 `ea34eea` `d6845e0` `1843a93`；QA 独立验收/复核随批入库（P02 `b8e5734`、P03 `3cb746d` `344f628`、P05 `955591f`、P06 `24bd5b6`、P07 `1a5ee29`、P08 对抗 `fd326d4` + 三处缺陷修复 `8dc6f48` `d27c7f5`）。架构师按批次 A/B 的同一口径逐条核对「要做的事 / 验收」，原则仍是**设计服从已落地事实**：**六项任务逐条对账见下表，验收项全部落实；未发现任务书与实现之间的真实冲突**。三处偏差均为**按规范/事实纠正主理人派单笔误**（不是缺陷），单列于后。

| # | 任务 | 「要做的事」逐条核对 | 「验收」逐条核对 | 结论 |
| --- | --- | --- | --- | --- |
| P02 | 字体发现跨平台化 | ① `FontLoadError`(3 态：`NotFound`/`Unsupported`/`Invalid`) / `load_font_detailed` 已进 `zl-text/src/font.rs:24/87`，`zhulong/src/lib.rs:22` 用 `pub use zl_text::{FontLoadError, load_font_detailed}` 再导出，`load_font` 签名不变 ✅；② `crates/zl-platform/Cargo.toml:11` 加 `zl-text.workspace = true`，根 `Cargo.toml` 未改（其最后提交仍为 `5c90b35`）✅；③ `FontLocator`(`:108`) + `SystemFontLocator`(`:128`)，`locate`/`locate_by_family` 返回 `Result<_, FontLoadError>` ✅；④ 目录表 Windows/Linux 两套（`:55/:69`）；⑤ 候选表按平台分，QA 断言 true 型排 CFF 型之前 ✅；⑥ 家族名扫描回退（`:185` `locate_by_family` 读 `name` 表）✅；⑦ `system_font_dirs` / `FONT_CANDIDATES` 迁到 `zl-platform::font`，`zhulong/src/lib.rs:21` 再导出 ✅；⑧ `zhulong/src/lib.rs` 全文无 `cfg(target_os`（实测 0 命中）✅ | QA `qa_m3_p02_impl.rs` 独立断言：两平台目录表、`~` 展开、XDG/环境变量、候选表顺序、`locate` 区分 NotFound/Unsupported/Invalid（三态齐全，`qa_m3_p02_impl.rs:505-517` 显式断言「规格三态」）✅；编译期再导出断言 ✅；`Cargo.lock` 仍 15 包、`source =` 0 行 ✅ | **完全一致** |
| P03 | CFF/OTTO 轮廓支持（含 CID-keyed） | `cff.rs`(1342 行) 解析 CFF INDEX/DICT/charset/FDSelect/FDArray/Private/Subrs、Type 2 展平；`Font` 门面按 sfnt 版本走 glyf/`OTTO`；`TrueTypeFont` 公开 API 不变；CID-keyed 的 ROS/CIDSystemInfo/FDArray/FDSelect(format 0/3/4) 全实现（`cff.rs:423-474/654-703`）；`17e3fdc` 锁定双字节算子唯一映射、无容错别名 ✅；夹具由 QA 独立写 `support/qa_m3_p03_fixture.rs`(1306 行) + 独立结构读取器 `qa_m3_p03_reader.rs`(885 行)，工程师的 `cff_otto.rs` / `qa_m3_p03_impl.rs` 均 `#[path]` 引入**QA 那份生成器**读字节 ✅ | ① 墨迹覆盖 > 0 且不等于 `.notdef`（`qa_m3_p03_impl.rs:345-349`）✅；② **QA 造夹具 + 工程师读 QA 的夹具 + 独立结构读取器**三方交叉（`qa_m3_p03_fixture.rs` 26 条 + `qa_m3_p03_impl.rs` 9 条），glyf 与 CFF 同源逐像素一致（容差 0，`:359-388/471-479`）✅；③ `tests/fixture.rs` 对入库 `tiny.ttf` 逐字节一致；CFF 夹具为程序化内存生成、无第三方字体文件（R31 边界已在验收②写明）✅；④ `OTTO` 可读错误不 panic（`qa_m3_p03_impl.rs:423` 坏 OTTO 返回非空 `FontError`、伪装 OTTO 报 `Unsupported`）✅；⑤ 全量 1071/0/3 ✅ | **一致**（算子编号与 FDSelect 字节数为已裁定笔误纠正，见下） |
| P05 | GB18030 / GBK 字符集 | `Charset::Gb18030/Gbk` 的 `is_supported()` 已翻 true（`charset.rs:74/275`）；双字节 + 四字节扩展解码（`gb18030.rs:60`）；表由零依赖生成器 `tests/support/gb18030_gen.rs`(876 行) 产出 `gb18030_table.rs`(823 行)，`examples/gen_gb18030_table.rs` 可重生成；**数据来源与 MIT/Apache-2.0 许可口径在 `charset.rs:18-28` 模块文档写明** ✅ | 已知字节 `D6 D0 CE C4`→「中文」、四字节扩展、非法字节容错不 panic（`charset.rs:382-385`）；`charset=gb2312` 的 HTTP 响应不乱码（`charset_gb.rs`）；`is_supported()`=true；QA `qa_m3_p05_impl.rs`(9 条) + `qa_m3_charset.rs` 陈旧断言更新（`70ac225` 逐条列旧→新）✅ | **完全一致** |
| P06 | TLS Provider 抽象 + Windows SChannel 后端 | ① `tls.rs` 定义 `TlsProvider`/`TlsStream`/`TlsError`/`TlsErrorKind`，`#![forbid(unsafe_code)]`、零 extern、零平台分支 ✅；② FFI 在 `zl-platform/src/schannel.rs`(762 行)，`#![allow(unsafe_code)]` 覆盖 crate 根 `deny`，FFI 原型按 SSPI 文档；③ 适配器 `zl-net/src/tls/schannel.rs`(115 行) `#![forbid(unsafe_code)]`、零 extern；④ `HttpClient::set_tls_provider`(`http.rs:334`)、`new()` 不变；⑤ Linux/无 provider 返回 `TlsErrorKind::Unsupported` + 「暂不支持 TLS」（`tls.rs:105/http.rs:392`）✅；⑥ `schannel.rs` 进 `EXEMPT`(`cross_platform.rs:79`) ✅；⑦ 只在 `zl-net/Cargo.toml:11` 加 `zl-platform.workspace = true`，根未改；传递依赖 R30 已登记、仅登记不处置 ✅ | QA `qa_m3_p06_impl.rs`(8 条)：未注入报 Unsupported、host:port、四类错误映射、Clone 共享、非 Windows stub、`for_local_test` 不进默认 provider；适配器全文无 `unsafe`/`extern` ✅；`cross_platform.rs` 对 `schannel.rs` 不误报 ✅；**`#[ignore]` 握手测试已在本机手动跑通并留记录**（状态码 200、4578 字节，见 §7.10 基线纪律第 8 条）✅；`check-platform` 不执行 `#[ignore]` 测试——已由手动运行补齐 | **完全一致** |
| P07 | 无窗口平台 headless 降级 | `Window::open` 失败改为离屏渲染出 PNG + 打印路径/说明，退出码 0；CLI `--headless` 显式开关（`main.rs:14-17`）；自动降级用 `NoDisplay` 原因；`82568dc` 按裁定钉死窗口 opener 注入形态（`run_window_or_headless_with`，测试注入 Err 即可复现无桌面，不写平台分支、不读环境变量）✅ | `headless_fallback.rs`：显式 `--headless` 出 PNG 且退出码 0、无窗口自动降级同效、提示文案含「当前环境没有图形会话，已改为离屏渲染」、显式 headless 不尝试开窗口；有桌面行为与 M2 一致（现有 `browser_shell` 测试未改）✅；QA `qa_m3_p07_impl.rs`(8 条，公开 API、自写向量) ✅ | **完全一致** |
| P08 | 跨平台静态检查护栏 | §3.4.6 六条规则落地：`cross_platform.rs`(1030+ 行) 实现 ①②④⑤⑥（`d6845e0` 加 11 个违规样例 + `1843a93` 扩展六规则并修 G1–G5）；③ `cargo tree` 走 CI 作业 `check-deps`（`.github/workflows/cross-platform.yml`，与 §3.6.3 作业名对齐）；不另起 `scripts/check_platform.sh`；两段式（扫仓库排除 `tests/fixtures/`、测样例逐个喂）、`scan_source(&str, path)` 按内容输入、样例放 `tests/fixtures/` + 防呆断言「无 `main.rs`」✅ | ① 违规样例按**命中编号集合**逐条断言（非「非空」）✅；② 样例不被 `cargo test` 编译 + 能被扫描器读到 ✅；③ 两段式、按内容输入 ✅；④ 当前仓库零违规、豁免文件存在 ✅；⑤ CI 作业 `check-platform` 跑 `cargo test -p zl-platform --test cross_platform`、`check-deps` 拦第三方 ✅；⑥ ①⑤ 豁免含 `win32.rs`/`schannel.rs`，②④ 对 `zhulong/src/lib.rs` 不报违规；⑦ 第 6 条专有一节 + `win32.rs`/`schannel.rs` 每个 `unsafe` 块带 `// SAFETY:` ✅ | **一致**（条数与三处护栏缺陷见下） |

**已裁定的偏差（三处，均为按规范/事实纠正主理人派单笔误，不是缺陷；与「批次 B 对账」同类）**：

| # | 派单原始表述 | 规范/实现事实 | 裁定 |
| --- | --- | --- | --- |
| 1 | **P03 的 CFF 双字节算子编号**：派单曾把 `12 34` 说成 `CIDFontResources`、`ROS`/`CIDFontVersion` 编号写错 | Adobe CFF 规范 Table 9：`ROS=12 30`、`CIDFontVersion=12 31`、`FDArray=12 36`、`FDSelect=12 37`、`CIDCount=12 34`；**不存在 `CIDFontResources` 算子** | **按规范纠正派单笔误**。已在 §7.10 P03 验收②与 `qa_m3_p03_fixture.rs` 模块文档表格锁定为唯一口径；`17e3fdc` 的实现只认自己编号（`cff.rs:1222-1243` 有反例断言），**实现无偏差** |
| 2 | **P03 的 `FDSelect` format 3 每段 4 字节**（派单口述） | 规范 Table 24：format 3 = 3 字节头 + **每段 3 字节**（`first:u16` + `fd:u8`）+ 2 字节 sentinel，无 padding；format 4 才是每段 6 字节 | **按规范纠正派单笔误**。`cff.rs:665-668` 已按 3 字节实现，QA 夹具 `fdselect_是_format3_且覆盖所有字形` 断言通过。**实现无偏差** |
| 3 | **P08 护栏条数**：派单按「P06 时已有 5/6 条」叙述 | P06 落地时 `cross_platform.rs` 只有 4 条雏形规则；第 5 条（系统调用绑定边界）随批次 A 追记、第 6 条（`unsafe` 块安全说明）随追记 D 定稿，**都是 P08 在批次 C 落地时才写进该文件** | **按时间线纠正派单口径**。§3.4.6 / §9.6 的「六条」是**设计定稿口径**，P06 当时的实现只有 4 条；P08 验收⑥ 的「①⑤ 豁免含 schannel」指的就是这次扩展后的规则①⑤，不是 P06 当时已有的。**实现与最终设计一致** |

**经验教训：工程师自写护栏、自检护栏有盲区，必须独立对抗验证（P08 三处缺陷的可复用教训）**。这是继 §7.10「共享工作区两起事故」之后又一条值得写进文档的教训，形态不同但根因相通——**写规则的人和测规则的人若是同一人、同一套样例，「全绿」只能证明规则与样例互相自洽，证明不了规则覆盖了它声称要防的东西**：

- **D-P08-01（`PathBuf` 标记不可达漏报）**：工程师的 `match_path_marker` 标记表里列了 `("PathBuf","from")`/`("PathBuf","new")`，但 `for` 循环先试 `Path` 前缀，`eat(chars, cursor, "::")?` 的 `?` 在 `PathBuf` 处直接 `return None`，后两项**永远不可达**。工程师自己的样例只测 `Path::new`，全绿。QA 造 `s24_pathbuf_from`/`s25_pathbuf_new` 才暴露。修法（`8dc6f48`）：标记表改「长前缀优先 + 逐项 `continue`」。
- **D-P08-02（非路径 `join` 误报）**：旧实现把任意 `join` 当路径拼接标记 + 按源码文本判反斜杠，`items.join("\n")` 的 `"\n"` 源码里有反斜杠就被误判成路径拼接——护栏在完全正常的代码上失败。修法（`8dc6f48`）：判据收窄成三层（路径类型构造器 / 方法调用 `.join(...)` / `MAIN_SEPARATOR`），且字面量一律按**解码后**的值判定（`"\n"` 解码后是换行符、不是路径分隔符）。
- **第三处（`\u{…}` 转义解码漏报）**：QA 二轮回归发现 `decode_literal()` 的 `'u'` 分支只跳过 `\u{…}` 整个转义、**没把码点推入输出**，导致 `Path::new("\u{5c}")` 零命中；相邻的 `'x'` 分支（`\xNN`）却正确解码——同一字符两种写法口径不一。修法（`d27c7f5`）：按 `'x'` 分支模式 `u32::from_str_radix` → `char::from_u32` → `out.push`，非法码点沿用「未知转义保留反斜杠」（宁可多报不静默漏报）。
- **可复用教训**：① **规则表里列了不等于规则真的会命中**——可达性要单独验（`PathBuf` 两项不可达是活例）；② **判据要按「解码后的值」而非源码文本**，否则误报/漏报都会来；③ **同一语义的不同写法（`"\\"` / `"\x5c"` / `"\u{5c}"` / 原始字符串）必须口径一致**，QA 对抗就该专挑这种「相邻写法」；④ **修误报时必须同时验真阳性没被一起收掉**（`base.join("a\\b")` 仍命中 G1 是 QA 二轮回归的硬约束）——否则「修好了误报」会变成「引入了漏报」。这与「测试向量不共享」是同一条原则的两面：**护栏也是代码，也有盲区，必须有人用不共享的向量去攻它**。

**QA 对抗验证的资产与结论（P08，独立于工程师自测）**：

- QA 自造 **26 个违规样例**，放在 `crates/zl-platform/tests/qa_p08/qa_p08_samples.txt`（`.txt` 而非 `.rs`——护栏仓库扫描只收 `.rs`，违规字面量写进 `.rs` 会让测试文件自己变成违规样本，这是 QA 踩过又绕开的坑）；测试文件 `qa_m3_p08_guard.rs` 用 `#[path = "cross_platform.rs"] mod guard;` **原样引入工程师的护栏实现，不重写一份**，只喂自己的样例——于是「工程师的样例能过」不能替代「规则真的能抓到东西」。
- **QA 的 50 条独立探针（A–F 六组）+ 探针 2 的 10 条 `\u` 交叉验证，共 60 条，全部在仓库外、未提交入库**：这些是 QA 三复核在仓库外 `C:/tmp/zhulong_qa3_probe.rs`（及 `probe2.rs`）里自造的 `main()` 探针——用 `#[path = "<仓库绝对路径>/crates/zl-platform/tests/cross_platform.rs"] mod guard;` **原样复用 `guard::scan_source`**，逐条打印命中编号集合；放在仓库外是为遵守「不改 QA 断言/样例、工作区保持干净」的纪律。**仓库内的 QA 资产只有两样**：`qa_m3_p08_guard.rs`（25 条自造断言 + `#[path]` 复用 guard）与 `qa_p08/qa_p08_samples.txt`（26 个自造违规样例），提交 `fd326d4`——**不要把「60 条探针」误读成仓库里有 60 条测试用例**。六组合计 **50 例**：A 14 真路径拼接 + B 11 非路径 `join` + C 10 G1/G2 不混淆 + D 6 R2 + E 4 R6 + F 5 测试文件适用范围（**「35 例」只是 A+B+C，不是六组总数**——QA 早前报告笔误，已更正）。结果的准确口径：
  - **A 组 14 例真路径拼接**（`path.join("a\\b")`、`PathBuf::from/new("a\\b")`、`base.join("tool.exe")`、原始字符串/跨行/带空格写法、`\x5c`、`\u{5c}` 等）：`8dc6f48` 时 13 命中 / 1 漏（`\u{5c}`），`d27c7f5` 时 **14 例全命中 G1**。
  - **B 组 11 例非路径 `join`**：准确表述是 **10 例零命中 + 1 例属「已知过宽边界」的符合预期多报**——`items.join("a\\b")`（及 `items.join("\u{5c}")`）命中 G1，但那是模块文档「已知过宽边界」明写的口径（多报非漏报），**不是回归、不是缺陷；不要写成「11 例零误报」**。
  - **C 组 10 例 G1/G2 不混淆**（5 例带空格/跨行归 G2、3 例无空格归 G1、2 例 `MAIN_SEPARATOR` 归 G3），加 D/E/F 三组 R2/R6/测试文件适用范围，**全部符合预期**。
  - 仓库内三复核实测：`qa_m3_p08_guard.rs` **38/0/0**、`cross_platform.rs` 13/0/0（`d27c7f5`；新增 2 条来自 `unicode_转义的反斜杠也应命中_g1`，因 `#[path]` 复用跑两遍）、全量 1071/0/3，ROUTE NoOne。
- **6 条文档对账维度，时间线为「`8dc6f48` 5/6 通过并报缺陷 → `d27c7f5` 修复后 6/6 通过（ROUTE NoOne）」**：这是 QA 复核报告的 6 个**对账维度**（非文档里现成的六条编号，由护栏模块文档的 3 条已知边界 + 1 条已知过宽边界 + 路径拼接判据 3 个小点 + 1 句全局声明归并为 6 维）：① R2 认不出 `cfg(not/any)` 且未顺带排除四种基本标记；② R6 允许 `// SAFETY:` 与 `unsafe {` 隔空行；③ G1–G5 对测试文件同样生效、只有 R4 限生产源码；④ `items.join("a\\b")` 多报已如实写明；⑤ 路径拼接判据三小点（构造器 5 项 / `.join(…)` 方法调用 + 解码后含反斜杠或 .exe / `MAIN_SEPARATOR → G3`）；⑥ **「字面量一律按解码后的值判定」这句全局声明**——第 6 维即 `decode_literal()` 的 `'u'` 分支只跳过 `\u{…}` 未推入码点，使 `"\u{5c}"` 解码成空串零命中，`8dc6f48` 时**未通过**，`d27c7f5` 按 `u32::from_str_radix → char::from_u32 → out.push` 补齐（非法码点沿用保留反斜杠的多报口径），QA 复验 6/6 全通过。**QA 复核连文档声明一起验、不只跑测试**，是这个盲区被发现的关键。

**风险核对与登记**：

- **R31 复核（仍准确）**：批次 C 结项后再次确认——本机无任何真实 CFF 字体（全仓 `.otf`/`.cff` 文件 0 个，`C:\Windows\Fonts` 的 `.ttc` 全是 glyf 轮廓），P03 的 QA 夹具全部为**程序化内存生成**（`build_cid_cff()` 等，不落盘成 `.otf` 文件，与任务书里「生成到 `tests/fixtures/cff_mini.otf`」的字面描述有出入——**按零依赖程序化生成器约定，内存生成同样满足「夹具由 QA 独立产出、不引入第三方字体文件」的实质要求，裁定为接受的落地偏差**）。因此 P03 证明的仍只是「按规范构造的 CFF/CID-keyed 字节能解析」，**真实 Noto Sans CJK 可加载仍需 N21 真机验证**。R31 描述无需修改。
- **P08 遗留边界登记为后续加固项**（QA 实测提出、主理人裁定本轮不动，源码 `cross_platform.rs` 模块文档已写明；此处登记为**已知限制 / 后续加固项**，不是缺陷）：

| # | 已知边界 | 表现 | 建议 |
| --- | --- | --- | --- |
| 1 | R2 认不出否定式/组合式平台分支 | `cfg(not(target_os = "windows"))`、`cfg(any(target_os = "windows", unix))` 均不命中 R2（只认 `cfg(` 后紧跟标记） | 后续把 `not`/`any`/`all` 纳入标记识别；本轮先靠人工 review |
| 2 | R6 允许 `SAFETY` 与 `unsafe` 块隔空行 | 向上找注释会跳过空行，「注释—空行—unsafe 块」也算合规 | 后续收紧为**紧邻上一行**；`win32.rs`/`schannel.rs` 现有块本就紧邻，收紧不产生欠账 |
| 3 | 字面量规则对测试文件同样生效 | G1/G2/G3/G4/G5 跑在所有非白名单路径（含 `crates/**/tests/`），只有 R4 限生产源码 | 属**设计选择**（测试代码同样不该硬编码盘符/平台 API），保留；确需例外时走显式豁免 |
| 4 | 已知过宽边界（多报） | `items.join("a\\b")` 这类「非路径集合 + 路径分隔符字面量」仍会命中 G1——接收者类型静态不可判定 | 接受多报（宁可多看一眼）；彻底解决需前端类型分析，不引入 |

### 7.11 任务依赖图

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
    subgraph P[P 跨平台适配 · v1.3 新增]
        P01 --> P02
        P01 --> P03
        P01 --> P04
        P01 --> P06
        P01 --> P07
        P01 --> P11
        P04 --> P07
        P01 --> P08 --> P09 --> P10
        P02 --> P08
        P06 --> P08
        C10 --> P06
        C02 --> P04
        C03 --> P05
        P01 --> P05
        A05 --> P10
    end
```

> **v1.3 图注**：M2 子图中 `B09` 用虚线连 `B01`，表示「前置仍在、本轮不实现、排期见 N16」，不阻塞 M3 及任何下游；`table.rs` 未创建。`B12`（最小浏览器外壳）为 v1.2 追记，依赖 flex/溢出/小属性/回归基线（B06 B07 B08 B10），已完成；它是演示外壳而非任务中心，与 M5 的 E17 边界见 §2.8。A01–B12 中除 B09 外均已落地；C 系列起为未来任务。
>
> **P 段（跨平台）**：P01 是所有 P 任务的根（平台层 trait 抽象）。P06 依赖 C10（`NetworkContext` 需要能装 TLS provider），P04 依赖 C02（URL 解析提供 `file://` 的解析基础），P05 挂在 C03（字符集）旁但实际由 P01 起步——P05 与 C03 是**同一条线上的两半**（C03 做 ASCII 系字符集，P05 做 GB 系）。P08 是护栏，依赖 **P01 + P02 + P06**（规则 ①⑤ 要等 P01 的新模块存在、规则 ②④ 要等 P02 把字体目录迁出 `zhulong`、豁免名单要等 P06 的 `schannel.rs` 落地）——**v1.3 追记 B：P08 从「M3 收尾」提前到批次 C**，与 P02/P03/P05/P06/P07 同批；P09（构建目标）依赖 P08（CI 里要跑护栏）；P10（基线复核）依赖 P09（要在 Linux CI 上跑）。P11 只依赖 P01，是**独立立项**的实现型里程碑。

### 7.11.1 M4 增量渲染：现状核对、设计修订与任务分解（增量补写）

> **编号说明**：派单要求写入「新增小节 §7.11」，但 v1.3 已把 §7.11 用作「任务依赖图」，其中的 M4 子图与 P 段图注均为历史裁定原文，不得覆盖。因此本次以 **§7.11.1**（§7.11 的子节）追加，位置就在依赖图图注之后、§8 之前；§7.4 的原任务表一行不改。
>
> **依据**：§7.4 M4 增量（D01–D04）、§7.5 的 E05 边界、§9.9 测试约定、§9.10 布局几何与绘制层级约定、§9.6 依赖与 `unsafe` 边界。本次**不改 PRD、不改任何 `.rs`、不改任何 `Cargo.toml`、不提交**。

#### A. 现状核对（逐文件读过当前 HEAD `1d8d54a` 的源码）

| 文件 | 当前真实接口 / 结构 | 与 §7.4 原签名的差异与裁定 |
| --- | --- | --- |
| `crates/zl-dom/src/lib.rs` | `NodeId(pub u32)` 就是 arena 下标；`Dom { nodes: Vec<Node> }` 私有；`alloc` **只追加**、从不回收槽位；`detach` 只摘链、槽位保留；`Node { parent, children, kind }` 只有 `Debug, Clone`，**没有 `PartialEq`**；没有 `revision()`；`set_text` / `set_attr` / `remove_attr` **均不存在**（`dom_mut()` 只能改结构，不能改内容） | 必须**修订**：①给 `Node` 加 `PartialEq`；②新增 `revision` 与三个内容变更方法（否则 D01 的「改文本/改属性」无法被触发、更无法被 diff 观察）；③新增 **arena 世系号 `lineage`**，用于判定两个 `Dom` 是否共享同一套下标语义（见 B）。原 `Dom::diff(&Dom)` 的调用方向明确为 `新.diff(&旧)` |
| `crates/zl-css/src/style.rs` | `compute_styles(dom, author: &[Stylesheet], viewport_w, viewport_h) -> StyleTree`；`StyleTree { styles: Vec<Option<Style>> }` 私有、按下标索引；`Ctx` 含 `viewport_w/h`、`rem` 根字号、`currentcolor`；层叠分三遍（font-size → color → 其余） | 必须**修订**：§7.4 的 `compute_styles_dirty(dom, prev, dirty)` 少了 `author` 与视口两个必需输入，原样无法落地。定稿为 6 参（见 C）。同时把单节点计算抽成 `compute_one`，全量与增量共用，**杜绝两套算法漂移** |
| `crates/zl-layout/src/lib.rs` | `layout(dom, styles, w, text)` 固定高 600；`layout_viewport(dom, styles, w, h, text)`；`Layouter` 持有 `RefCell<HashMap<NodeId, Rect>> positioned_boxes`；`Fragment` 有 `rect` 与 `flow_rect` 双几何、`clip` 文档坐标、`margin` **被外边距合并原地改写**（`margin.top = used_top`）；子元素有块 / 行内 / 浮动 / 脱流 / flex 五条路径 | 必须**修订**：§7.4 的 `layout_incremental(prev, dom, styles, dirty, width, text)` 少了 `viewport_height`（`vh` 与 `fixed` 需要）。定稿为 7 参（见 C）。复用必须 deflate 到「流原点纯平移 + 未参与外边距合并 + 静态定位 + 无浮动 + 无裁剪」的子树，理由见 E |
| `crates/zl-paint/src/lib.rs` | `paint_tree(tree, text, canvas, scroll)`；内部 `paint_fragment` / `paint_children` 私有，按 `paint_z` 升序、同层树序；1 像素盒式抗锯齿；`Canvas` 的 `pixels` 私有但对子模块可见 | 可落地，但需**内部重构**：给 `paint_fragment`/`paint_children` 加一个 `region: Option<Rect>` 过滤参数（`paint_tree` 传 `None`，行为逐字节不变）；新增 `region.rs` 与 `Canvas::scroll_by`。`paint_tree_region` **不负责清底色**，清区由 `Page` 做，职责更干净 |
| `crates/zl-engine/src/lib.rs` | `Page { dom, stylesheets, viewport, styles, layout }`；实际公开方法是 **18 个**（`load` / `from_dom` / `relayout` / `set_viewport` / `dom` / `dom_mut` / `reload_stylesheets` / `styles` / `layout` / `viewport` / `title` / `content_size` / `clamp_scroll` / `paint` / `canvas_background` / `snapshot` / `hit_test` / `link_at`），派单列的 8 个是核心子集；**没有 `set_scroll`** | 全部 18 个签名与行为保留；只**加法式**新增 `relayout_dirty`、`set_scroll` 与私有字段 `last_revision`。不引入画布/滚动字段（那是 E05 之后的边界） |
| `Cargo.toml`（根与各 crate） | 15 个自有 crate、零第三方依赖；五个业务 crate 均 `#![forbid(unsafe_code)]` | 本设计**一个 `Cargo.toml` 都不改**：`DirtySet` 放 `zl-dom`（`zl-css` / `zl-layout` 已依赖它），`paint_tree_region` 只收 `Rect` 不收脏集（`zl-paint` 不必新增 `zl-dom` 依赖） |

**其他核对到的既有事实**：`zl-html::parse` 为每次解析新建 `Dom`，按文档顺序 `alloc`；UA 样式表由 `crate::ua::ua_stylesheet()` 提供；`Selector` 的后代 / 子代组合器会沿 `dom.parent()` 回溯（祖先选择器确实影响后代匹配）；`Canvas::fill_rect` 的覆盖区间是 `floor(start)..ceil(end)`，脏区必须外扩 1 像素；`Page::paint` 用 `canvas.fill(背景)` 先铺底，`shell_canvas` 与 CLI 仍走原 `paint`，M4 不强制它们改用新 API。

#### B. NodeId 稳定性：本次的核心难题与最终方案

**问题**：`NodeId` 是 arena 下标，不是稳定标识。`Page::dom_mut()` 允许调用方原地 `alloc/insert_before/detach`；而内核若重新 `parse(html)`，得到的是**另一套 arena**——两套 `Dom` 里 `NodeId(7)` 可能指向完全不同的节点。若把「下标相同」当成「同一节点」直接复用样式与布局，就会把旧几何贴到新节点上，这是 M4 最容易出错的地方。

**最终方案（三层，不引入 per-node stable id、不引入 generation 数组）**：

1. **世系令牌 `lineage: u64`**：`Dom` 新增私有 `lineage`，`Dom::new()` 与 `Dom::default()` 从 crate 内的 `static AtomicU64`（仅用 `std::sync::atomic`，零依赖、零 `unsafe`）取一个**全新且单调递增**的值；`#[derive(Clone)]` 原样复制。`Page::relayout_dirty` 的旧快照来自 `self.dom.clone()`，因此世系必然相同；两次独立 `parse` 的世系必然不同。
2. **同世系内「下标即身份」**：`Dom::alloc` 只追加、`detach` 只摘链，槽位**永不回收、永不重排**（现有代码已满足此不变量）。因此同一 `lineage` 内，`NodeId(k)` 在任何时刻都指向同一个节点对象；中途 `insert_before` 改变的是 `children` 向量，不是槽位下标。
3. **不同世系 → 整树降级**：`new.diff(&prev)` 若发现 `self.lineage != prev.lineage`，直接返回 `DomEdit { full_rebuild: true, .. }`，D02 走 `compute_styles` 全量、D03 走 `layout_viewport` 全量、D04 返回整个视口脏矩形。**不试图猜测跨 arena 的等价关系。**

补充护栏：`diff` 在同世系内仍逐槽位比较 `Node` 的完整内容（`parent` / `children` / `kind`），内容不一致即标脏；`revision: u64` 每次变更方法调用递增，只作为「这轮有没有动过」的快速判据（`Page` 用它把空转的 `relayout_dirty` 降为 `Rect::ZERO`），**不参与身份判定**——因为 `Clone` 会复制 `revision`，两次独立解析也可能有相同计数。

**必须写进代码的语义表**（下游全靠它）：

| 字段 | `NodeId` 的有效域 | 含义 |
| --- | --- | --- |
| `DomEdit.added` | **新** `Dom` | 新增槽位（含尚未挂树的孤儿）；下游须在新树里查 |
| `DomEdit.text_changed` / `attr_changed` / `structure_changed` | **新** `Dom` | 内容 / 属性 / 链接关系发生变化的节点 |
| `DomEdit.removed` | **旧** `Dom` | 被摘链的节点；新树里该槽位可能仍然存在但已是孤儿，**不得**按新树解释 |
| `DirtySet.roots` | **新** `Dom` | 由上面四类映射而来；`removed` 会沿旧树向上找到「仍在新树中且已挂接」的祖先，找不到则 `all = true` |

**不变量与未来防御**：任何日后新增的 `Dom` 操作若会删除槽位、复用槽位或整体重排，必须同时更换 `lineage`（或引入 per-node generation），否则本方案失效——这条写进 `zl-dom/src/dirty.rs` 的模块文档。

#### C. 数据结构与精确接口（英文类型名、中文注释）

```rust
// ===== zl-dom/src/lib.rs（修改）=====
#[derive(Clone)]                       // 原为 #[derive(Clone, Default)]，改为手写 Default 以注入 lineage
pub struct Dom {
    nodes: Vec<Node>,
    lineage: u64,   // 世系号：Clone 复制，Dom::new/default 新分配
    revision: u64,  // 变更计数：只做「是否动过」的快速判据
}
#[derive(Debug, Clone, PartialEq)]     // 新增 PartialEq，diff 逐槽位比较用
pub struct Node { /* 字段不变 */ }

impl Dom {
    /// 世系号：两次独立解析必然不同；Clone 保持不变。
    pub fn lineage(&self) -> u64;
    /// 变更计数：每次 alloc/detach/append/insert_before/set_text/set_attr/remove_attr 递增。
    pub fn revision(&self) -> u64;
    /// 改文本；非文本节点返回 false；成功时 revision++。
    pub fn set_text(&mut self, id: NodeId, text: String) -> bool;
    /// 改/增属性；非元素返回 false；成功时 revision++。
    pub fn set_attr(&mut self, id: NodeId, name: &str, value: String) -> bool;
    /// 删属性；不存在返回 false；成功时 revision++。
    pub fn remove_attr(&mut self, id: NodeId, name: &str) -> bool;
    // diff 定义在 dirty.rs（同 crate 的 inherent impl），此处经 pub use 暴露
}
```

```rust
// ===== zl-dom/src/dirty.rs（新增，pub mod dirty + pub use）=====
/// 一次 DOM 变更的保守描述；Vec 容纳同一节点的多重身份（如既改属性又改父指针）。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DomEdit {
    /// 新槽位（新 Dom 有效）。
    pub added: Vec<NodeId>,
    /// 被摘链的节点（旧 Dom 有效）。
    pub removed: Vec<NodeId>,
    /// 文本内容变化（新 Dom 有效）。
    pub text_changed: Vec<NodeId>,
    /// 属性变化（新 Dom 有效）。
    pub attr_changed: Vec<NodeId>,
    /// parent 或 children 变化（新 Dom 有效）；插入/删除的父节点也进这里。
    pub structure_changed: Vec<NodeId>,
    /// 跨世系或无法对齐：整树重算。
    pub full_rebuild: bool,
}

/// 下游（样式/布局/绘制）共用的归一化脏集：以「子树根」为粒度。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DirtySet {
    /// 需要连同全部后代一起重算的节点（新 Dom 有效）。
    pub roots: Vec<NodeId>,
    /// 整树脏。
    pub all: bool,
}

impl Dom {
    /// 当前树相对 prev 的差异；调用方向固定为「新.diff(&旧)」。
    pub fn diff(&self, prev: &Dom) -> DomEdit;
}
impl DirtySet {
    /// 把 DomEdit 归一化：每个脏节点（含 removed 的旧父）都成为子树根。
    pub fn from_edit(prev: &Dom, next: &Dom, edit: &DomEdit) -> Self;
    /// 自身或任一祖先是否为子树根。
    pub fn covers(&self, dom: &Dom, node: NodeId) -> bool;
    /// 整树脏。
    pub fn full() -> Self;
}
```

```rust
// ===== zl-css/src/style.rs（修改，zl-css/src/lib.rs 增加 pub use）=====
/// 增量样式：只重算 dirty.roots 的子树，其余槽位从 prev 原样复制。
/// author 与视口是层叠的必要输入，不能省略。
pub fn compute_styles_dirty(
    dom: &Dom,
    prev: &StyleTree,
    dirty: &DirtySet,
    author: &[Stylesheet],
    viewport_w: f32,
    viewport_h: f32,
) -> StyleTree;

// 模块私有：全量与增量共用的单节点计算，保持三遍顺序（font-size → color → 其余）与边框归零
fn compute_one(
    dom: &Dom, node: NodeId, parent: Option<&Style>,
    rules: &[&Rule], root_font_size: f32,
    viewport_w: f32, viewport_h: f32,
) -> Style;
```

```rust
// ===== zl-layout/src/incremental.rs（新增，zl-layout/src/lib.rs 增加 pub mod）=====
/// 增量布局：结果与 layout_viewport 完全一致；只在安全门通过时复用干净子树。
pub fn layout_incremental(
    prev: &LayoutTree,
    dom: &Dom,
    styles: &StyleTree,
    dirty: &DirtySet,
    viewport_width: f32,
    viewport_height: f32,
    text: &dyn TextEngine,
) -> LayoutTree;

// pub(crate)：旧布局里可复用的子树片段与其原始流原点
pub(crate) struct ReuseEntry {
    pub fragment: Fragment,
    pub flow_origin: (f32, f32),
}
```

```rust
// ===== zl-paint/src/region.rs（新增，zl-paint/src/lib.rs 增加 pub mod）=====
/// 只重绘 region 与绘制结果相交的片段；region 是文档坐标，返回实际重绘的视口矩形。
/// 不清底色：调用方先用背景色填同一矩形，随后本函数按 paint_z 顺序重绘。
pub fn paint_tree_region(
    tree: &LayoutTree,
    text: &dyn TextEngine,
    canvas: &mut Canvas,
    scroll: (f32, f32),
    region: Rect,
) -> Rect;

// ===== zl-paint/src/lib.rs（修改，Canvas 的加法式公开方法）=====
impl Canvas {
    /// 整幅画布按整数像素平移；空出的边条由调用方填底色。
    pub fn scroll_by(&mut self, dx: i32, dy: i32);
}
```

```rust
// ===== zl-engine/src/lib.rs（修改，旧方法一个不动）=====
pub struct Page {
    dom: Dom,
    stylesheets: Vec<Stylesheet>,
    viewport: Viewport,
    styles: StyleTree,
    layout: LayoutTree,
    last_revision: u64, // 新增私有字段；relayout 与 relayout_dirty 末尾都写回
}

impl Page {
    /// 脏增量重排，返回需要重绘的**视口坐标**矩形；无变化时返回 Rect::ZERO。
    pub fn relayout_dirty(&mut self, text: &dyn TextEngine) -> Rect;

    /// 滚动到新位置：整数像素平移旧画布，只重绘露出的边条与 fixed 子树区域。
    /// prev_scroll 必须是上一次 paint 所用的同一值；返回实际重绘的视口矩形。
    pub fn set_scroll(
        &self,
        canvas: &mut Canvas,
        scroll: (f32, f32),
        prev_scroll: (f32, f32),
        text: &dyn TextEngine,
        background: Color,
    ) -> Rect;
}
```

**`Page` 字段/方法的兼容口径**：`last_revision` 是私有加法字段；18 个旧公开方法签名与行为**全部不变**；`relayout()` 继续做全量并在末尾写 `last_revision`，因此现有调用方（含 `zhulong` 的四条命令、B10/B12 快照）零改动；`set_scroll` **不要求**外壳立刻接入，M4 只提供 API 与测试（外壳改用它是独立后续项，避免动 B12 基线）。

#### D. 脏集传播流程

```mermaid
sequenceDiagram
    autonumber
    participant C as 调用方
    participant P as zl_engine::Page
    participant D as zl_dom (Dom/DirtySet)
    participant S as zl_css
    participant L as zl_layout
    participant R as zl_paint::region
    participant CA as Canvas

    C->>P: dom_mut() 改 DOM（alloc/append/detach/set_text/set_attr）
    C->>P: relayout_dirty(text)
    P->>P: 克隆 prev_dom；借用 prev_styles/prev_layout；读 last_revision
    alt revision 未变且视口未变
        P-->>C: Rect::ZERO（完全跳过）
    else 有变更
        P->>D: self.dom.diff(&prev_dom)
        alt lineage 不同 / 无法对齐
            D-->>P: DomEdit{full_rebuild=true}
        else 同世系
            D-->>P: DomEdit{added, removed, text_changed, attr_changed, structure_changed}
        end
        P->>D: DirtySet::from_edit(prev, new, edit)
        D-->>P: DirtySet{roots, all}
        P->>S: compute_styles_dirty(dom, prev_styles, dirty, stylesheets, w, h)
        alt all / 根元素脏 / 视口或样式表变化
            S->>S: 全量 compute_styles（降级）
        else 局部
            S->>S: 先序遍历，仅 roots 子树调用 compute_one；removed 槽位置 None
        end
        S-->>P: StyleTree'
        P->>L: layout_incremental(prev_layout, dom, styles', dirty, w, h, text)
        alt 视口变化 / 脱流 / 浮动 / 合并外边距 / flex / 裁剪 / 根或样式表变化
            L->>L: 全量 layout_viewport，不复用（降级）
        else 安全门通过
            L->>L: 整链重排 + 干净子树按 flow_origin 差值 translate + shift_flow
        end
        L-->>P: LayoutTree'
        P->>P: 对比前后片段几何取脏区（文档坐标）→ 减 scroll → clamp 到视口
        P-->>C: Rect（视口坐标）
        C->>CA: 用背景色填该矩形
        C->>R: paint_tree_region(tree', text, canvas, scroll, 文档脏区)
        R->>CA: 按 paint_z 升序、同层树序，只画相交片段（脏区外扩 1px）
        CA-->>C: 脏区像素 == 全量重绘
    end
    C->>P: set_scroll(canvas, new_scroll, prev_scroll, text, bg)
    P->>CA: 非整数偏移/半透明底色 → 全量 paint；否则 scroll_by + 补画露出边条与 fixed 区
    CA-->>C: 返回实际重绘的视口矩形
```

```mermaid
flowchart TD
    A["调用方改 DOM"] --> B{"lineage 相同?"}
    B -- 否 --> F["整树降级：全量样式 + 全量布局 + 整屏重绘"]
    B -- 是 --> C{"脏节点子树根是否落在根元素 / 样式表 / 视口变化上?"}
    C -- 是 --> F
    C -- 否 --> D["样式重算：仅 roots 子树调用 compute_one"]
    D --> E{"布局复用门：子树干净 + style 全等 + 静态流 + 无 float/clear/clip + 原位边距 + 内容宽不变 + 视口不变?"}
    E -- 否 --> G["该子树不复用：正常重排"]
    E -- 是 --> H["clone 旧片段，按 flow_origin 差值 translate + shift_flow"]
    G --> I["合并前后片段几何差 → 文档脏区"]
    H --> I
    I --> J{"滚动偏移是否整数像素 且 底色不透明?"}
    J -- 否 --> K["set_scroll 全量 paint"]
    J -- 是 --> L["画布平移 + 只画露出区与 fixed 区"]
```

#### E. 保守策略与正确性优先（「宁可多算，不可算错」）

| 触发条件 | 放弃的复用 | 降级动作 | 为什么必须这样 |
| --- | --- | --- | --- |
| `lineage` 不同 | 全部 | 全量样式 + 全量布局 | 跨 arena 的下标不具身份语义 |
| 视口宽/高变化 | 样式局部、布局复用 | `compute_styles` + `layout_viewport` 全量 | `vw/vh`、`fixed`、百分比、断行全部依赖视口 |
| 样式表集合变化（`reload_stylesheets`）、根元素（`html`）变脏 | 样式局部 | 全量样式 + 全量布局 | `rem` 依赖根字号；层叠顺序依赖完整规则集 |
| 祖先选择器相关的属性变化（`id`/`class`/`tag`/任意属性） | 兄弟与祖先的样式 | 把该节点作为**子树根**重算全部后代 | `Selector::match_rest` 沿祖先链回溯，后代匹配结果可能整体改变 |
| 任一可继承属性变化（color/font-size/font-weight/line-height/text-align/white-space/visibility） | 后代样式 | 子树根重算 | `Style::inherited` 把父值注入后代；`em/rem/currentcolor` 链式依赖 |
| 节点新增/删除/重排 | 父子树之外的复用 | 父节点成为子树根；无法映射到新树则 `all=true` | `parent/children` 变了，`first_top/last_bottom`、兄弟合并的起点都变了 |
| 脱流（`absolute`/`fixed`）、`float`/`clear`、`overflow` 裁剪、`z-index` 变化 | 该片段及其跨子树影响 | 相关子树不复用；必要时整链重排 | `positioned_boxes` 按祖先查、浮动跨兄弟传递、`clip` 是文档坐标交集、绘制/命中共用 `paint_z`（§9.10） |
| 外边距合并参与节点 | 该子树 | 不复用 | `Fragment.margin` 被合并**原地改写**成 `used_top/used_bottom`；把它塞进新一轮合并会二次合并 |
| flex 容器 / flex item | 该子树 | 不复用 | `flex_axis` 可能取容器自身高度；grow/shrink 跨兄弟耦合 |
| 复用子树的 `style` 与新 `styles.get(node)` 不等 | 该子树 | 不复用 | 继承来的颜色/字号变化会污染旧片段的绘制与子文本度量 |
| 复用子树内容宽变化 | 该子树 | 不复用 | 断行、百分比、固有宽都随内容宽改变，纯平移不成立 |
| 根背景变化 / 底色 alpha < 1 / 滚动非整数像素 | 画布平移 | `Page::paint` 全量重画 | 半透明合成与亚像素平移无法用整像素搬运复现 |
| 脏区无法有界（前后片段无法按 `(node, kind, text)` 对齐） | 局部重绘 | 返回整个视口脏矩形 | 覆盖优先于性能 |

**为什么在这些约束下「增量 == 全量」**：

1. **脏集是超集**：`diff` 比较的是 `Node` 的完整 `PartialEq`，任一字段不同即进脏表；再把这些节点连同其旧父映射成子树根。因此真实变化集合 ⊆ 重算集合，不存在「漏算」。
2. **样式只有一套算法**：全量与增量都调用同一个 `compute_one`，三遍顺序、`Ctx` 组装、边框归零完全相同；先序遍历保证父样式先就绪；未被标脏的祖先其自身输入（自身属性、自身祖先、规则集、视口）均未变，沿用旧值安全；子树根的全部后代都重算，祖先选择器与继承的影响被覆盖。
3. **布局只复用「等价 + 纯平移」片段**：复用条件逐条排除了几何耦合（脱流、浮动、合并、flex、裁剪、宽度变化、样式变化）；复用片段是旧片段的 `clone` 加同一个 `(dx, dy)`，`rect`、`flow_rect`、`baseline`、`clip`、子树一起平移（§9.10 第 1、3 条），因此 `dump()` 中每个坐标与全量一致。不满足条件的走原 `Layouter` 路径，那本来就是全量算法。
4. **绘制是同一遍历的窗口过滤**：`paint_tree_region` 用与 `paint_children` 完全相同的 `(paint_z, 树序)` 排序，只是把不相交片段跳过；脏区在文档坐标外扩 1 像素覆盖盒式抗锯齿；先按底色清空再按序重绘，等价于全量绘制在该窗口内的结果；窗口外像素未被写入，因此整幅画布 == 全量重绘。

#### F. 文件清单（精确相对路径）

| 路径 | 状态 | 职责 |
| --- | --- | --- |
| `crates/zl-dom/src/lib.rs` | 修改 | `Node: PartialEq`；`Dom` 手写 `Default` + `lineage`/`revision`；三个内容变更方法；`pub mod dirty` + `pub use` |
| `crates/zl-dom/src/dirty.rs` | **新增** | `DomEdit`、`DirtySet`、`Dom::diff`、`DirtySet::from_edit/covers/full`；模块文档写明 arena 不变量 |
| `crates/zl-css/src/style.rs` | 修改 | 抽出私有 `compute_one`；`compute_styles` 改为调用它；新增 `compute_styles_dirty` |
| `crates/zl-css/src/lib.rs` | 修改 | `pub use style::compute_styles_dirty` |
| `crates/zl-layout/src/lib.rs` | 修改 | `pub mod incremental`；`Layouter` 增加 `pub(crate) reuse` 字段；在子片段分派点查复用表；`compute_styles`/`layout_viewport` 对外行为不变 |
| `crates/zl-layout/src/incremental.rs` | **新增** | `layout_incremental`、安全门、`ReuseEntry` 表构建与平移复用 |
| `crates/zl-paint/src/lib.rs` | 修改 | `pub mod region`；`paint_fragment/paint_children` 加内部 `region` 参数；`Canvas::scroll_by` |
| `crates/zl-paint/src/region.rs` | **新增** | `paint_tree_region`、脏区相交判定、fixed 子树区域计算 |
| `crates/zl-engine/src/lib.rs` | 修改 | `Page::relayout_dirty` / `set_scroll`、`last_revision`、脏矩形合并；18 个旧方法零改动 |
| `crates/zl-dom/tests/qa_m4_diff.rs`（工程师单测可放 `dirty.rs` 的 `#[cfg(test)]`） | **新增** | D01 四类变更的脏集断言、跨世系降级断言 |
| `crates/zhulong/tests/qa_m4_incremental.rs` | **新增（QA 侧）** | 独立验收，见 I；工程师不得用本文件自证 |

**不改**：根 `Cargo.toml` 与各 crate `Cargo.toml`（无新依赖）、`docs/02-architecture.md` 的 §7.4/§7.5/§7.11 原文、任何既有测试与示例、`output/` 与 `outputs/`（验证产物，保持未跟踪）。

#### G. 有序任务列表（按依赖顺序，工程师照此实现）

**T01 — D01：脏集基础设施（对应 T01 的「项目基础设施」角色：新模块 + 入口导出 + 共享类型，全部在本任务一次做完）**
- 文件：`crates/zl-dom/src/lib.rs`、`crates/zl-dom/src/dirty.rs`、`crates/zl-dom/src/dirty.rs` 的 `#[cfg(test)]` 单测。
- 做：`Node` 加 `PartialEq`；手写 `Dom::default()` 注入 `lineage`（`AtomicU64`）与 `revision = 0`；`Dom::new()` 走 `default()`；`alloc/detach/append/insert_before` 递增 `revision`；新增 `set_text/set_attr/remove_attr`；实现 `DomEdit`/`DirtySet`/`diff`/`from_edit`/`covers`/`full`；`lib.rs` 导出并写模块文档（arena append-only 不变量）。
- 验收：`next = prev.clone()` 后分别插入节点、删除（detach）节点、`set_text`、`set_attr` 四类操作，断言四类集合各自符合预期且 `structure_changed` 含父节点；两次独立 `Dom::new()` 的 diff 断言 `full_rebuild == true`；`revision()` 每次变更 +1；`cargo test -p zl-dom` 全绿且 `#![forbid(unsafe_code)]` 不破。
- 依赖：无。优先级：P0。

**T02 — D02：增量样式**
- 文件：`crates/zl-css/src/style.rs`、`crates/zl-css/src/lib.rs`、`crates/zl-css/src/style.rs` 的 `#[cfg(test)]` 对照测试。
- 做：从 `compute_styles` 抽出 `compute_one`（含两遍 font-size/color 与其余、边框归零、UA+作者规则组装）；实现 `compute_styles_dirty`：`prev.styles.clone()` 后 `resize(dom.len(), None)`，先序遍历只算 `dirty.covers()` 为真的元素，`removed` 槽位写 `None`；`dirty.all` / 根元素脏 / 长度无法对齐时全量。导出新函数。
- 验收：对 `zl-css` 现有全部单测页面（含 `.a .target`、`.a > p`、`[data-x]`、继承、`rem`、`currentcolor`、`!important`、行内样式）以及 QA 给的祖先选择器页，逐节点断言 `Style` 全字段相等（增量 == 全量）；`cargo test -p zl-css` 全绿。
- 依赖：T01。优先级：P0。

**T03 — D03：增量布局**
- 文件：`crates/zl-layout/src/incremental.rs`（新增）、`crates/zl-layout/src/lib.rs`、`crates/zl-layout/tests/` 的增量对照测试。
- 做：实现 `layout_incremental` 与安全门；在 `Layouter` 加 `reuse` 表，仅在 `children()` 分派块级 / `atomic` 子片段时查表；复用条件逐项落地（子树干净、`frag.style == *styles.get(node)`、`position == Static`、`float == None`、`clip.is_none()`、无脱流后代、旧 `margin` 等于按内容宽重解析的 style 边距、`old.flow_rect.width ≈ 内容宽`、视口不变）；复用时 `clone` + `translate(dx,dy)` + `shift_flow(dx,dy)`；门不过时直接 `layout_viewport`。
- 验收：以 B10 十页为页面集，对每页做「单文本变更 / 单属性变更 / 插入 / 删除」四类扰动，断言增量 `LayoutTree::dump()` 与 `layout_viewport` 逐字节相等、`content_width/height` 相等；再对 M2 的 margin/float/clear/flex/overflow/absolute/fixed/inline-block 页各造一例断言相等（允许降级）；`cargo test -p zl-layout` 与 B10 快照全绿（**不得**用 `UPDATE_SNAPSHOTS` 消化差异）。
- 依赖：T02、§7.4 的 B10（已落地）。优先级：P0。

**T04 — D04：增量绘制与滚动**
- 文件：`crates/zl-paint/src/region.rs`（新增）、`crates/zl-paint/src/lib.rs`、`crates/zl-engine/src/lib.rs`、`crates/zhulong/tests/qa_m4_incremental.rs` 由 QA 填写（工程师只提供被测 API）。
- 做：`paint_tree_region` + `paint_fragment/paint_children` 的 region 过滤（1px 外扩）；`Canvas::scroll_by`；`Page::relayout_dirty` 全链路与脏矩形合并（前后片段按 `(node, kind, text)` 对齐，取 rect ∪ margin_box ∪ clip；无法对齐 → 整视口）；`Page::set_scroll` 的整数平移 + 露出边条/fixed 区重绘 + 半透明/亚像素全量降级；`last_revision` 快路径。
- 验收：B10 十页各四类变更后，`page.snapshot()` 的 `rgba8()` 与「用等价 HTML 重新 `Page::load` 后 `snapshot()`」逐字节相等；滚动整数/非整数各一例、带 `fixed` 与 `overflow` 页各一例像素一致；18 个旧 `Page` 方法与 `zhulong` 四条命令输出基线不变；`cargo test --workspace` 全绿（基线 1071 通过 / 0 失败 / 3 忽略，只增不减）。
- 依赖：T03。优先级：P0。

> 任务粒度说明：四个任务分别对应 D01–D04，每任务覆盖 3 个及以上相关文件；T01 承担「基础设施一次做完」的角色（新增模块 + 共享类型 + 导出），避免配置/骨架分散。QA 的独立验收是团队另一个任务（Task #3），不在工程师的 T01–T04 内。

**任务依赖图（增量段，嵌入 §7.11 总图的 M4 子图语义，不改变原图）**

```mermaid
flowchart LR
    T01["T01 / D01 脏集基础设施"] --> T02["T02 / D02 增量样式"]
    T02 --> T03["T03 / D03 增量布局"]
    T03 --> T04["T04 / D04 增量绘制与滚动"]
    B10["B10 回归页面集（已落地）"] --> T03
    B10 --> T04
```

#### H. 共享约定（跨文件必须遵守；不另立口径）

- **沿用 §9.10 四条**：`flow_rect` 与 `rect` 分离、`paint_z` 是绘制/命中的唯一层级键、裁剪盒一律文档坐标、`scroll` 只是绘制/命中的视图变换而非重新布局。M4 的平移必须同时调 `translate` 与 `shift_flow`，不得只改 `rect`。
- **沿用 §9.9**：回归固定夹具字体 `tiny.ttf`；像素比较在跨机编码器不一致时改为 `Canvas::rgba8()` 逐像素，布局差异一律算回归；不得用 `UPDATE_SNAPSHOTS` 掩盖增量差异；人工展示图与快照图不混用。
- **沿用 §9.6**：零第三方依赖（不改任何 `Cargo.toml`，`cargo tree -e normal` 仍为空）；五个业务 crate 继续 `#![forbid(unsafe_code)]`；真实 `unsafe` 白名单仍只有 `zl-platform/src/win32.rs` 与 `schannel.rs`。
- **本轮新增的四条口径**：
  1. `NodeId` 身份只在**同一 `lineage`** 内成立；`DomEdit.removed` 的 id 只在旧树中有效；`DirtySet.roots` 只在新树中有效。
  2. 所有 `StyleTree` / `LayoutTree` 仍是**不可变快照**：`relayout_dirty` 先克隆旧树再写新树，任何阶段不得就地修改旧快照。
  3. 脏矩形在 `Page` 与调用方之间一律用**视口坐标**；在 `Page → zl_paint` 之间一律用**文档坐标**；转换只做「减 scroll + clamp」，与 `clamp_scroll`（§9.10 第 4 条）同源。
  4. 脏区外扩 **1 像素**后做相交测试（抗锯齿盒式滤波器宽度），超出画布的部分 clamp，不 wrap。

#### I. 测试策略（QA 独立验证「增量 == 全量」，禁止自证）

**裁判（oracle）定义**：对同一份 HTML，走**全新** `Page::load`（全量 `compute_styles` + `layout_viewport` + `paint`）得到的 `Style` / `LayoutTree::dump()` / `Canvas::rgba8()` 是唯一标准。增量侧的结果只能与这个独立全量结果比；**不得**拿工程师提供的辅助函数、内部 gate 的返回值或工程师构造的页面当标准，也不得用 `UPDATE_SNAPSHOTS=1` 更新基线来消化差异。

QA 在 `crates/zhulong/tests/qa_m4_incremental.rs` 独立实现：

1. **变更驱动表（QA 自造）**：对 B10 十页（`index` / `demo` / `hello` / `cjk` / `m2-margin` / `m2-position` / `m2-float` / `m2-flex` / `m2-overflow` / `m2-inline`）每页生成四类扰动——插入元素、`detach` 元素、`set_text`、`set_attr`（含 `class`/`id` 与继承属性 `font-size`/`color`）。每例先 `Page::load(原始 HTML)`，通过 `dom_mut()` 改动，调 `relayout_dirty`，再与 `Page::load(等价的改动后 HTML)` 全量结果比 DOM `{:?}`、逐节点 `Style::eq`、`dump()`、`rgba8()`。
2. **CSS 祖先选择器专页（QA 自造 HTML/CSS）**：`.a .target`、`.a > .target`、`[data-x] span`、`#id .t`、`font-size`/`color` 继承、`rem`、`currentcolor`、`!important` 与行内样式；分别改祖先属性与改后代文本，断言增量与全量样式逐节点相等。这是 D02 的必测项，防止「只重算被改节点本身」的错误实现蒙混过关。
3. **M2 复杂特性矩阵（QA 自造）**：兄弟/父子外边距合并、`float` 绕排与 `clear`、`flex` 主轴与 `align-items`、`overflow:hidden/scroll` 裁剪、`absolute`/`fixed`（含 `z-index`）、`inline-block` 垂直对齐、CJK 断行与标点禁则；每类至少一例变更落在受影响子树内、一例落在子树外（验证「未脏子树复用」不破坏兄弟几何）。
4. **滚动与脏区**：同一页面分别用 `(0.0, 40.0)`（整数）与 `(0.0, 40.5)`（亚像素）调 `set_scroll`，并与全量 `paint` 逐像素比；带 `position: fixed` 与 `overflow` 的页各一例；断言 `relayout_dirty` 返回的脏矩形**覆盖**所有实际发生变化的像素（可用「增量画布与全量画布的差异像素集合 ⊆ 返回矩形」机械判定）。
5. **降级路径（负面测试）**：两次独立解析的 DOM 对齐后必须走全量（可用「结果与全量一致且未复用」间接验证）；`revision()` 未变时 `relayout_dirty` 返回 `Rect::ZERO` 且画布不变；`reload_stylesheets` 后不许复用旧样式。
6. **回归防线**：`cargo test --workspace` 全绿；`cargo test -p zhulong --test render_regression` 在不更新基线的情况下通过；`check-platform` / `check-deps` 不因本轮改动失败。

QA 报缺陷时写清「哪一页、哪一类变更、哪个阶段（样式/布局/绘制）、差异的几何或像素坐标」，便于按 E 节的降级表定位，而不是把差异当成快照更新理由。

#### J. 待明确事项（附建议默认值）

| # | 问题 | 建议默认（不回复即按此执行） |
| --- | --- | --- |
| Q1 | M4 的性能目标是否量化（例如「单次文本变更布局耗时 ≤ 全量的 50%」）？ | 本轮**不设性能硬指标**：验收只看正确性；保守降级导致某些变更退化为全量属预期（对应 R11 的缓解是渐进的） |
| Q2 | 是否要把 `BrowserShell` 改为用 `relayout_dirty`/`set_scroll`？ | **不接**：外壳保持 `Page::paint` 原路径，B10/B12 快照零改动；API 先落地并由 QA 独立验，外壳接入另开一项 |
| Q3 | 是否实现「块级子树」级复用（而非干净子树 + 纯平移门）？ | M4 **只做 E 节安全门内的平移复用**；更激进的复用需先解决「合并后 `margin` 被原地改写」「`positioned_boxes` 跨子树」「float 跨兄弟」三项，属后续优化 |
| Q4 | `revision` 未变时是否允许完全跳过？ | 允许（返回 `Rect::ZERO`），但仅当视口与样式表也未变；`relayout()` 全量路径照样执行，保证旧调用语义 |
| Q5 | 跨世系 diff 是否要尝试用「结构指纹」找回同一节点？ | **不做**：先满足「宁可多算，不可算错」；结构指纹留到确有性能需求且 QA 能证明等价时再议 |

#### K. 落地追记（2026-11-29，M4 结项）

D01–D04 已全部实现并通过 QA 独立对抗验收，代码提交 `c29ffaa`。**J 节的五个默认选择按主理人拍板全部照默认执行**（不设性能硬指标、外壳不接、不做激进块级复用、允许 revision 快路径、不做结构指纹）。

**实现落点与 §7.11.1 的两处偏差**（均为加法式或保守化，未改任何公开签名）：

1. **`Page` 新增私有字段 `last_dom: Dom` 与 `styles_dirty: bool`**——§7.11.1 C 节假设可「克隆 prev_dom」，但 `Page` 原本只有被 `dom_mut()` 原地写的 `dom`，没有旧 DOM 快照可取。不带快照时 `diff` 变成「改后的 DOM 与改后的自己比」，实测漏掉全部样式变更。`relayout()` 与 `relayout_dirty()` 末尾均刷新快照，`diff` 方向为「新对旧」。**这是设计落地的必要补丁**，不触碰 E05（`StyledDocument` 拆分属 M5）。
2. **复用门比 E 节更保守**——文档级发现任一非零 margin / float / clear / flex / inline-block / 定位 / 裁剪 / z-index / vertical-align / hidden 即整树全量；节点级再查子树干净、样式全等、静态定位、无裁剪、margin 未参与合并、内容宽不变。符合 Q1/Q3「宁可多算不可算错」。

**QA 对抗验收（`crates/zhulong/tests/qa_m4_incremental.rs`，10 例）**：裁判全部为 `Page::load(等价改动后完整 HTML)` 的全量路径，QA 自造 6 组页面（祖先选择器+继承+float+margin 合并 / fixed+z-index+flex+overflow 裁剪+relative / CJK 断行+inline-block+float-clear / 干净子树真实复用路径 / 祖先选择器专页 / 三处远距变更+滚动页），每页四类扰动，逐节点比 `Style`、`LayoutTree::dump()` 逐字节、`rgba8()` 逐像素，并机械判定「变化像素 ⊆ 返回脏矩形」。

**Round 1 抓出并已修复的 3 个 P0 源码缺陷**（重复 4 次失败集合稳定，非测试问题）：

| 缺陷 | 位置 | 根因 | 修复 |
| --- | --- | --- | --- |
| 孤儿节点 diff 越界 panic | `zl-dom/src/dirty.rs` `map_to_next` | `Dom::parent` 是裸 `self.nodes[id.index()]`；`alloc` 未 `append` 的孤儿 id == `prev.len()` 直接越界 | 新增 `parent_checked` 统一收口所有父指针访问的边界判断；越界返回 `None` 由 `from_edit` 按 H 节置 `all=true` 保守降级 |
| `set_scroll` 残留 fixed 元素鬼影 | `zl-engine/src/lib.rs` | `scroll_by` 把 fixed 像素一起搬走，但待重绘区只并入 fixed 的**新**位置，旧位置既没填底色也没重绘 | 待重绘区改为「露出边条 ∪ `fixed_region()` ∪ `fixed.translate(dx,dy)`（被搬走的旧像素落点）」；先一次性清整个脏区底色再只调一次 `paint_tree_region`，避免「画了但没清」造成字形二次合成 |
| 区域外二次绘制文本致像素变暗 | `zl-paint/src/lib.rs` 文本分支 + `region.rs` | 文本分支只做相交判定，绘制时用 `rect ∩ clip` 而未与 `region` 取交（非文本分支在同函数正确做了）；跨脏区边界的文本在调用方未清底色处被再画一遍，抗锯齿二次合成变暗 | 新增私有 `ClippedSink<'a>` 实现 `PixelSink`，`fill_rect` 与 `blit_mask` 均按脏区裁剪；文本经它绘制，**未改 `TextEngine` 公开 trait**；`paint_tree_region` 去掉「region 外扩 1px」，写入严格限制在调用方传入的 region 内 |

**夹具纪律的又一次验证**：Round 2 中 QA 自己的 `PAGE_SIMPLE` 夹具暴露一处不等价构造（oracle 侧只改 `<style>` 文本，mutate 侧却给 `#c1` 新增行内 `style`，两边描述的不是同一个改动）——工程师**拒绝**用「实现偷偷忽略 style 属性」来凑绿，按纪律把夹具问题报回 QA，由 QA 自行修正后复验。此例再次印证：**写规则的人和测规则的人若是同一人同一套样例，「全绿」只证明自洽、证明不了覆盖**。

**结项数据**：全量 `cargo test --workspace --offline` 运行时实测 **1102 通过 / 0 失败 / 3 忽略**（88 个 test target；M4 前基线 1071，净增 31）；B10 `render_regression` 未设 `UPDATE_SNAPSHOTS` 1/1 通过；`Cargo.lock` 15 包 / `source =` 0 行；`git diff -- '*.rs'` 新增 unsafe 0 行；公开 API（`Page` 18 个旧方法 + `TextEngine`/`PixelSink`/`Dom`/`StyleTree`/`LayoutTree`）零改动。

**已知边界（非缺陷）**：① `Page` 层「跨世系 `relayout_dirty`」不可达——公开 API 没有替换整棵 `Dom` 的入口，该路径只在 D01 层验证（两次独立 `parse` 必 `full_rebuild == true`，Clone 同世系不降级）；② 容器内滚动是既有明确不支持项，本轮只验证页面滚动经过裁剪容器后与全量逐像素一致；③ 外壳未接 `relayout_dirty`/`set_scroll`（Q2 裁定），M4 的能力目前只作为内核 API 存在，尚未被 GUI 消费。

---

## 8. 依赖包列表

**每一项都需要用户单独批准（PRD Q7）；未批准的任务不启动，但其前置任务不受影响。** 「含原生代码」指依赖树里是否有 C/汇编。

| 用途 | 推荐候选 | 引入的任务 | 含原生代码 | 替代方案 | 备注 |
| --- | --- | --- | --- | --- | --- |
| JS 引擎 | `boa_engine` 0.22（纯 Rust） | F06 | 预计无（**需 `cargo tree` 核实**；ICU 数据为可选特性，关闭） | QuickJS（C，需 FFI → 第二个 `unsafe` 文件）/ V8（C++）/ 自研（不推荐） | MSRV：crates.io 标注 1.91.0（Boa 仓库 workspace 自身要求 ≥ 1.95 / edition 2024），本机 1.100 满足；`Context` 非 `Send`、无跨线程中断（§2.9）；0.x 有破坏性变更，用 `zl-js` trait 隔离并钉版本 |
| TLS | A）`rustls` + `ring`（或 `aws-lc-rs`） | P06（后置） | **有**（`ring` 含 C/汇编） | B）Windows SChannel 经 `zl-platform/src/schannel.rs`（零依赖、约 400 行 `unsafe`、仅 Windows） | **v1.3 裁定（N4）**：本轮走 B（用户已批「抽象先行 + Windows SChannel」），A 后置到跨平台 TLS 方案单独批准时再做。Linux 本轮返回「当前平台暂不支持 TLS」（有意识的取舍，不是遗漏） |
| GB18030 字符集（可选） | `encoding_rs`（纯 Rust，含 GBK/GB18030/GB2312） | P05（备选） | 无 | 自研解码表（仓库内程序化生成器产出，遵循 §9.9 约定） | 备选见 N18：`encoding_rs` 是纯 Rust、不含原生代码，与零依赖原则的冲突比 `ring` 小得多，但会引入第一个第三方 crate；本轮倾向自研 |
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
| `PrincipalId` | `zl-principal`，`u32` newtype | 内核单调；**人 = 0 固定**（`PrincipalId::HUMAN`）；注册表内**唯一**（见下方约定） | 令牌文件记录 |
| `NetworkContextId` | `zl-netctx`，`u64` newtype | 注册表单调；**持久化到数据目录的计数器文件**，重启不重用 | 是 |

**主体 ID 的唯一性约定（v1.3 追记 B，2026-11-27，QA 批次 A 复核 D-06 后追加）**：

- **主体 ID 在注册表内唯一**——`PrincipalRegistry` 里同一个 `PrincipalId` 至多对应**一条**记录。实现上注册表按 ID 索引（`Vec` + `iter().find()` 也必须**命中即替换**，不能无条件 `push`）。
- **`PrincipalId::HUMAN`（0 号）是「人」这个主体的固定 ID**，重复登记**视为更新**（改名字、改权限），**不是新增一个人**。因此 `register_human()` 在已存在 0 号时应**替换**已有条目，`PrincipalRegistry::len()` 不会因为重复登记而增长。
- **AI 与程序的主体按需单调分配**，分配过的 ID **绝不复用**。
- 这条约定是跨文件的行为依赖：`zl-kernel` 的主体表、`zl-netctx` 的 `NetworkContext::owner` 字段、`zl-task` 的 `Task::principal`、以及 `check_bind` 的同主体判定，**都以「ID 唯一且 0 号固定是人」为前提**；一旦某个实现允许同 ID 多条记录，绑定策略与审批记录就会指向歧义的主体。
- 对应测试：重复 `register_human()` 后 `len()` 不变、ID 仍为 0、名字被更新；重复登记后 `check_bind` 仍判为「同主体」。
| `NodeId` | `zl-dom`，`u32`（arena 下标） | `Dom::alloc` | 随 DOM；定位时配 `revision` 与 `path` |
| IPC `req_id` | `u32` | 每连接单调；通知为 0 | 否 |
| IPC `kind` | `u16` | 显式赋值，只增不复用 | 协议文档 |

所有 newtype 都 `#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]`，禁止裸 `u64` 跨 crate 传递。

### 9.2 错误类型

- 每个 crate 一个 `XxxError` 枚举（`zl-net::NetError`、`zl-kb::KbError`、`zl-kernel::KernelError`…），实现 `Display` + `std::error::Error`；**不引入 `anyhow`/`thiserror`**。
- 上层错误用 `From` 包裹下层（`KernelError::Net(NetError)`）；错误消息为简体中文，形如「无法连接 127.0.0.1:80：连接被拒绝」。
- 错误分**三类**并在类型上可区分：**可恢复**（`Timeout`、`QuotaExceeded`、`NeedsApproval`）、**不可恢复**（`Internal`、`Io`）与**调用方错误**（**`NetError::InvalidRequest`、`NetError::InvalidUrl`**、`UrlError::InvalidCharacter` 这类「你自己写错了」）；`Kernel::pump` 对不可恢复错误返回 `KernelEvent::Fatal`，由外壳决定退出码。
- **调用方错误必须单独成类，不得混进「不可恢复」（v1.3 追记 D 追加）**：调用方错误**重试没有意义**——重发同一个写错的请求还是错。上层对它的正确处置是「报 bug / 记日志 / 提示用户改」，而**不是**「换个地址重试」或「让内核退出」。原先 `zl-net::NetError` 把「请求方法 / 请求目标 / 请求头名 / 请求头值不合法」也报成 `InvalidUrl`，`Display` 渲染成「**URL 非法**：请求头名不合法：X」——URL 本身是好的，**归类错了**，上层会按「用户给的地址错了 → 提示换地址」去处置。因此新增 `NetError::InvalidRequest(String)`（Display：「请求非法：{message}」），把那几处从 `InvalidUrl` 里分出来。
  - **什么时候改最便宜**：`NetError` 是 `zl-net` 的公开 API，M3 尚未对外发布，**此刻做破坏性变体变更最便宜**；等到 M4/M5 再加，只会让那时已经在跑的调用点多一处 `match` 漏网。
  - **裁定（2026-11-27，主理人）：`NetError::InvalidUrl(_)` 与 `NetError::InvalidRequest(_)` 同属「调用方错误」**（v1.3 追记 E 追加）。**QA 独立验收时发现口径不一致（属实）**：原先 `NetError::is_caller_error()` 只认 `InvalidRequest`（`crates/zl-net/src/http.rs:141-142`），而 `UrlError::InvalidCharacter` 经 `Request::get` / `Request::post` 转成 `NetError::InvalidUrl`（`http.rs:196` / `http.rs:206`）后，`is_caller_error()` 返回 **false**——**与本节的三分类矛盾**：同一个底层错误，在 `zl-net` 里被算作「调用方错误」，换个壳之后就不算了。**架构师建议的方案 (a) 被采纳**：**让实现去追规格，而不是加规格**——本节自己的分类已经决定了答案：「URL 是调用方给的，非法就是调用方的错」，与 `InvalidRequest` 同类。
    - **根因（这条才是关键，闭合 D-02 的根因）**：D-02 那个缺陷的根是「请求头名不合法」被报成 `InvalidUrl`，而 `InvalidUrl` 又被归进「**不可恢复**」，上层于是按「内核出问题了、换实现」处置。工程师把请求侧错误拆到 `InvalidRequest` 解决了**一半**——**但 `InvalidUrl` 本身还留在「不可恢复」里，同一个根因没拔干净**。现在拔掉：**地址非法与请求非法一样，都是调用方给的输入有问题，重试无意义。**
    - **本裁定成立的前提（有失效条件，务必连同裁定一起读）**：`NetError::InvalidUrl` 当前**只由调用方给的东西触发**——① `Request::get` / `Request::post` 解析**调用方传入的** URL；② `validate_request` 检查「缺少主机名」（`http.rs:361`）；③ **`zl-net` 目前不跟随重定向、不解析服务端 `Location` 头**（已全仓核实，`grep redirect|Location` 零命中）。**将来若在 `zl-net` 层引入重定向跟随，`InvalidUrl` 将同时承载「服务端给错」**，届时笼统归为调用方错误就会误判——**应拆开**（服务端来源另立变体），**而不是继续往 `is_caller_error()` 里加**。
      - **反面例子（照着改就会踩的坑）**：有人加重定向支持时若把 `is_caller_error()` 改成 `matches!(self, InvalidUrl(_) | InvalidRequest(_) | Protocol(_))`，**那会把服务端错误也当成调用方错误**——正是本条要防的。**本条把一个「今天成立」的裁定变成一条带失效条件的规则。**
    - **代码侧（已派给工程师）**：`is_caller_error()` 改为 `matches!(self, NetError::InvalidUrl(_) | NetError::InvalidRequest(_))`；`http.rs` 的模块文档里把几个判别口的口径写清（`is_recoverable` / `is_caller_error` / `is_unsupported` / `is_gone` 各管哪一类）——**这是对外契约，值得写**。**另**：`UrlError` 本身**没有** `is_caller_error()` 这样的判别口（`crates/zl-net/src/url.rs:70` 起只有变体本身），上层若要按类别分流，得自己手写 `match`——建议给 `UrlError` 补一个同口径的判别口。
- API/IPC 错误码是独立的 `u16` 表（`ErrorCode`），与 Rust 枚举一一对应，文档化。
- 纯函数阶段（样式、布局、语义提取）**不返回错误**：坏输入按容错处理并记录在产物里（与现有 HTML/CSS 解析一致）；只有 I/O 与权限路径返回 `Result`。

### 9.3 时间与可复现性

- **全项目只有一个 `Clock` trait**，不允许出现第二个同名 trait。

  ```rust
  // crates/zl-netctx/src/context.rs —— v1 的落位（见下方「归属说明」）
  pub trait Clock: std::fmt::Debug + Send + Sync {
      fn now_ms(&self) -> u64;          // 墙钟时刻（epoch 毫秒）
      fn monotonic_ns(&self) -> u64;     // 单调时钟（纳秒）；**规格已按落地事实定为 `u64`**（见下方「落地状态」）
  }
  ```

  - 两个实现：`SystemClock`（真实时钟）、`FixedClock`（测试与回放，可推进）。
  - `NetworkContext` 持有注入的时钟（`now_ms()` / `set_clock()`），`Kernel` 持有 `Arc<dyn Clock>`；**所有时间戳只能从它取**。
  - **`monotonic_ns()` 不是可选项**：墙钟会被 NTP 校正**跳变**，M5 的时间预算（E13「墙钟时间」）与时间线事件的 `t_mono_ns` 都不能靠墙钟累加。**已于 `5901521` 补齐**（见下方「落地状态」与 §7.10「批次 B 落地对账与 v1.3 追记 C」）。
- **落地状态（v1.3 追记 D 补充，2026-11-27，提交 `5901521`）**：Clock 合并与 `monotonic_ns()` **已落地**——trait 定义留在 `zl-netctx/src/context.rs`；`zl-kernel` 用 `pub use zl_netctx::{Clock, FixedClock, SystemClock};` **原样转出**（`zl_kernel::Clock` 这个路径仍然可用，**既有调用点零改动**）；`zl-kernel/src/kernel.rs` 里重复的 trait、`SystemClock`/`FixedClock` 两份实现，以及 `ContextClock` 适配层**全部删除**；`zl_netctx::Clock` **补上 `Sync`**；`NetworkContext::set_clock` 与 `Kernel::set_clock` 改收 **`Arc<dyn Clock>`**（内核与上下文持有**同一个时钟对象**，不再需要包一层）。**不动任何 `Cargo.toml`，依赖图不变。**
  - **返回类型定稿：`monotonic_ns() -> u64`**（**主理人 2026-11-27 裁定**，规格已按落地事实改定，**不留悬空状态**——悬着的规格比错的规格更麻烦）。原规格写的是 `u128`，实现取的是 `u64`，三条理由：① **u64 纳秒 ≈ 584 年才回绕**，M5 的时间预算量级远小于此，**实际风险为零**；② **同一个 trait 里两个时间单位不该用不同整数宽度**——`now_ms() -> u64` 与 `monotonic_ns() -> u64` 一致，ms→ns 换算时不混用宽度（`u64`→`u128` 无损，反过来才要留意）；③ **`u128` 在跨平台与序列化上更麻烦**（网络协议、JSON、日志格式化都要特判），而这个值只用于本地时间预算与时间线，**不出进程边界**。
- **归属说明（v1.3 追记 C 裁定）**：`Clock` 的 trait 定义**住在 `zl-netctx`**（`zl-netctx/src/context.rs`），`zl-kernel` 用 `pub use` 原样转出——对外只有一个 `zl_kernel::Clock`。
  - **为什么不是 `zl-platform`**：时钟是**业务抽象**，不是平台能力。`zl-platform` 只提供 OS 接缝（窗口、字体、路径、TLS），把 trait 的家放在那里会让网络层反过来依赖窗口层。
  - **为什么不单开一个 crate**：为一个只有两个方法的 trait 单开一个 crate，对当前规模过重。M5 引入 `zl-sched` / `zl-task` 后若出现第三个使用方，再提取成独立的 `zl-time` crate 也不迟——那是一次**向下**迁移，成本低。
  - **硬约束**：`zl-netctx` 与 `zl-kernel` **不得各自定义** `Clock`；发现重复即刻合并（批次 B 曾一度各定义一个并用适配层桥接，是重复，不是设计）。
  - **合并时的两个细节**：① `zl-netctx::Clock` 原来只约束到 `Send`，**已补上 `Sync`**（`5901521`）——`Kernel` 持有 `Arc<dyn Clock>` 需要它（`zl-kernel::Clock` 本来就是 `Send + Sync`）；② 合并后 `SystemClock` / `FixedClock` 只有一份实现，两个 crate 共用（**已落地**，`5901521`）。
- **禁止直接调用 `std::time`**（lint：`clippy::disallowed_methods` 配置 `std::time::Instant::now`、`SystemTime::now`，只放行 `Clock` 实现所在的模块）。
  - **现状（v1.3 追记 C，已知缺口）**：根 `Cargo.toml` 的 `[workspace.lints]` 目前只有 `cargo.unused_workspace_dependencies = "allow"`，**这条 lint 尚未配置**，`std::time` 仍被多处直接调用（`zl-netctx` 与 `zl-kernel` 的 `SystemClock`、`zl-platform/src/traits.rs` 的 `EventQueue::wait_event`）。补 lint 时注意 `EventQueue::wait_event` 也需要改用 `Clock`。
- 时间线事件存 `t_mono_ns`（相对 Task 创建，**可复现**）与 `wall_ms: Option<u64>`（**不可复现**，冻结时钟下为 `None`）。
  - **v1.3 追记 C**：M3 的 `Clock` 只提供 `now_ms() -> u64`（**非 `Option`**），冻结时钟返回固定值；`wall_ms` 的 `Option` 化随 M5 的时间线产物（E13/E14）一并落地，届时再定。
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

- 自家 crate 一律 `#![forbid(unsafe_code)]`；**唯一例外是 `crates/zl-platform/src/` 下的平台实现层文件**。当前白名单：`win32.rs`（窗口 + 配额）、`schannel.rs`（P06 的 SChannel FFI）；`x11.rs` 为 P11 立项后新增，届时才进白名单。`stub.rs`、`quota.rs`、`font.rs`、`traits.rs`、`tls.rs`（抽象层）、`path.rs` 等**安全模块不得出现 `unsafe`**，它们只写安全代码并通过 trait 暴露能力（§3.4.2、§5.6.2）。每个后端文件自己写 `#![allow(unsafe_code)]`（覆盖 crate 根的 `#![deny(unsafe_code)]`，现有 `win32.rs` 已是这个做法），文件头注明「平台实现层，unsafe 封闭于此」。
- 第三方依赖内部不受本规则约束（Q8），但优先选纯 Rust、无原生代码的候选；每一项记录在 `docs/dependencies.md`（M3 起建立）。
- **CI 检查（v1.3 修订）**：由 P08 落地为 `crates/zl-platform/tests/cross_platform.rs`（批次 A 已落地雏形），**六条规则**（详见 §3.4.6）：
  1. **`unsafe` 边界**：扫描 `crates/**/*.rs`，除白名单文件外出现 `unsafe` 关键字即失败；白名单 = `crates/zl-platform/src/{win32,schannel,x11}.rs`。
  2. **平台分支边界**：除 `crates/zl-platform/src/` 下的文件外，出现 `cfg(target_os` / `cfg(windows)` / `cfg(unix)` / `cfg(target_family` 即失败。
  3. **第三方依赖**：`cargo tree` 中只允许白名单包（当前为空）。这一条需要 `cargo metadata`，**由 CI 作业 `check-deps` 单独跑，不放进集成测试**（规则 ①②④⑤⑥ 由作业 `check-platform` 跑 `cargo test -p zl-platform --test cross_platform`）。
  4. **平台环境变量**：除 `zl-platform/src/font.rs` 与 `zl-platform/src/path.rs` 外，出现 `"WINDIR"` / `"LOCALAPPDATA"` / `"XDG_DATA_HOME"` / `"HOME"` 等字面量即失败。
  5. **系统调用绑定边界**：`extern "system"` / `extern "C"` 块与 `#[link(name = "…")]` 属性只能出现在 `crates/zl-platform/src/` 下（白名单同第 1 条）。
  6. **`unsafe` 块的安全说明**（v1.3 追记 D 追加）：**每个 `unsafe` 块的紧邻上文必须出现 `// SAFETY:` 注释**，否则失败——把 §9.5 的既有约定变成可机械检查的回归防线（`win32.rs` 现有块均已守住，不产生历史欠账；批次 C 新写的 `schannel.rs` 自动受约束）。
  违规时打印**文件:行号:内容**，测试失败信息里逐条列出。
- **白名单表（当前口径）**：

  | 文件 | 职责 | `unsafe` | 系统调用绑定 |
  | --- | --- | --- | --- |
  | `crates/zl-platform/src/win32.rs` | 窗口 + 配额计量 | ✅ | ✅ `user32` / `gdi32` / `kernel32` |
  | `crates/zl-platform/src/schannel.rs` | TLS（SChannel / SSPI） | ✅ | ✅ `secur32` / `crypt32` |
  | `crates/zl-platform/src/x11.rs` | X11 窗口（P11 立项后才有） | ✅ | ✅ `X11` |
  | `crates/zl-platform/src/stub.rs` | 无窗口平台的降级后端 | ❌ | ❌ |
  | `crates/zl-platform/src/{traits,font,tls,path,quota}.rs` | 安全抽象层 | ❌ | ❌ |

  **注意**：本设计**不设**「Win32 API 只能出现在 `win32.rs`」这条规则——SChannel 本身就是 Win32 API，它住在自己的平台实现文件 `schannel.rs` 里；`unsafe` 与系统调用绑定的**权限**由第 1 条与第 5 条按**层**（`crates/zl-platform/src/`）把关，**职责**由上表的「职责」列划分。批次 A 已落地 `crates/zl-platform/tests/cross_platform.rs`，其豁免名单当前为 `win32.rs` + 测试文件自身；P06 落地时**必须**把 `crates/zl-platform/src/schannel.rs` 加进豁免名单，否则护栏会拦下 P06。
- **开发期循环依赖**：集成测试可以在 `[dev-dependencies]` 里依赖下游的自家 crate（例：`zl-text` 的测试用 `zl-paint::Canvas` 验证合成颜色，而 `zl-paint` 依赖 `zl-text`），前提是该依赖**只**出现在 `dev-dependencies`，不进 `[dependencies]`。dev-dependency 不参与传递、不影响发布依赖图与 `Cargo.lock`；依赖方向的检查以 `cargo tree -e normal`（不含 dev）为准。现状只有 `zl-text → zl-paint` 一处（A03 验收），新增需在任务表里写明理由。
- **v1.3 新增的依赖方向说明**：`zl-net` 因 P06 新增对 `zl-platform` 的依赖（向下依赖，方向正确），代价是传递引入 `zl-paint`/`zl-text`（**仅编译期**，无运行时开销、无第三方包）。本轮接受；若将来编译时间成为问题，可在 `zl-platform` 引入一个平台本地的 `Frame { width, height, pixels }` 类型，把 `zl-paint` 依赖从平台抽象里摘掉（清理项，不在本轮范围）。

### 9.7 线程模型

- **内核线程**唯一拥有 `Kernel` 的可变状态；窗口、IPC 读线程、阶段线程池都只通过 `mpsc` 向它投递消息。
- 阶段线程池：`std::thread::scope` 按需起线程执行纯函数阶段（布局/绘制/语义提取），内核线程等待结果（与 M0 一样会阻塞，但不同文档可并行）。
- 脚本会话线程：每个 `ScriptSession` 一个线程，在 `Endpoint::request` 上等待脚本进程的同步响应（如事件监听器执行完）。
- `TextEngine` 与 `LanguageModel` 都是 `Send + Sync`，通过 `Arc` 共享。

### 9.8 数据目录

- 根目录：`%LOCALAPPDATA%\zhulong\`（Windows）；`$XDG_DATA_HOME/zhulong/`，`XDG_DATA_HOME` 未设置时取 `~/.local/share/zhulong/`（Linux 与国产 OS）；可用 `ZHULONG_DATA_DIR` 覆盖（测试必设）。**取值逻辑集中在 `zl-platform/src/path.rs` 的一个函数里**，其他 crate 不直接读平台环境变量（§3.4.6 第 4 条规则）。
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
- **跨平台测试约定（v1.3 追加，P08/P10）**：
  - **平台相关测试一律可跳过**：找不到系统字体、没有桌面会话、没有目标平台工具链时，测试**自行跳过并打印原因**，不算失败（延续上面「依赖机器环境的测试」的口径）。反例：因 `unsafe` 边界护栏失败 → **算失败**，必须修。
  - **渲染基线跨机一致**：B10 的 PNG 基线固定用仓库内程序化夹具字体 `zl-text/tests/fixtures/tiny.ttf`，与系统字体、平台、字体配置无关，因此**理论上跨机逐字节一致**。P10 在 Linux CI 上复核这一点：若 PNG **编码器**输出不一致（例如 zlib 版本差异），把比较口径改为「解码后逐像素比较」，并把这条口径写进本节；**布局差异则一律算回归**，必须定位到具体几何原因。
  - **平台分支的测试位置**：凡涉及 `cfg` 的测试代码必须放在 `zl-platform` 自己的 `#[cfg(test)]` 模块或 `crates/zl-platform/tests/` 里；其他 crate 的测试不得出现平台分支（否则在另一个平台上编译不过）。
  - **跨平台基线夹具**：字体夹具（`tiny.ttf`）与未来的 CFF 夹具（P03）都用仓库内程序化生成器产出，不含任何第三方或有许可问题的文件（沿用 A03 的约定）。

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
| R22 | **Linux 无窗口后端时的降级路径**（P07） | 国产 OS 服务器版、容器、CI 里没有 X11/Wayland 桌面会话，`zhulong open` 无法开窗口；若直接报错退出，自动化流程会中断 | **按「能力切换」而非「功能缺失」设计**：`Window::open` 的错误必须说明**为什么**（无图形会话）；`zhulong` 捕获后降级为离屏渲染，产出 PNG 并打印路径，退出码 0。这条路径与 M7 的 Semantic 模式同源（同一个 `Canvas`），是内核「Headless 优先」架构的直接兑现——服务器端国产 OS 恰好是 Headless 的主战场，这是**卖点**。真正的缺口是 X11 后端（P11 独立立项） |
| R23 | **GB18030 / GBK 缺失导致部分中文站点乱码**（P05） | 国内站点与政务/教育/金融页面仍有大量 GB2312/GBK；乱码**不报错**、只显示错字，排障成本高，且容易被误判为「内核渲染有问题」 | P05 补 GB 系解码；`charset=gb2312/gbk` 映射到 GB18030；无法识别时在状态栏**显式提示所用编码**而不是静默容错。范围与实现路线见 N18 |
| R24 | **Wayland 会话下 XWayland 可用性的假设** | 国产 OS 桌面版有明确 Wayland 倾向；若发行版不提供或默认不启用 XWayland，X11 后端在纯 Wayland 会话里**根本起不来**，而这**不是本项目能控制的假设** | P11 的立项文档必须同时给出「X11 only」「X11 + XWayland 优先」「Wayland 原生（wlroots/wayland-client，需批准）」三条路线并说明各自代价（见 N20）；本轮 P01–P10 **不依赖**任何 Wayland 假设（headless 路径与 X11 无关） |
| R25 | **国产 OS 的字体授权与体积** | 思源黑体/Noto 是 SIL OFL（可商用、体积大：完整 OTC 约 20 MB+）；文泉驿微米黑/正黑是 GPL+字体例外（可商用但有传染性条款的争议）；麒麟/统信自带字体另有授权条款。**把字体打进产物**会引入许可与体积问题 | **本项目不打包任何字体**：字体一律从系统字体目录发现（§3.5.2），产物只带程序化夹具字体（`tiny.ttf`，自制无许可问题）。若将来要做「自带字体」的离线版，必须先做许可审查并把字体放在独立的、可替换的资源目录里 |
| R26 | **Linux 下 `unsafe` 边界扩大的审查成本** | X11 后端约 800–1200 行手写 FFI（§7.10 P11），全部是 `unsafe`；审查成本比 514 行的 `win32.rs` 高一个量级，且 X11 的指针生命周期比 Win32 更容易出错（`XImage` 的数据需 `XDestroyImage`，事件缓冲区需释放） | 三层分层把风险**限制在平台实现层目录内**（§3.4.2），P08 的静态检查护栏保证它不会外溢；P11 立项时必须包含「X11 后端的 `unsafe` 专项审查」条目；若改用 `x11` crate（需批准），`unsafe` 就转移到依赖内部（Q8 允许），但会引入第一个第三方 crate——**这是一次「零依赖 vs 审查成本」的权衡，需要用户拍板**（并入 N20） |
| R27 | **TLS 仅 Windows 可用的阶段性限制**（P06） | M3 的 `https://` 只在 Windows 上可用；Linux 上是清晰的「当前平台暂不支持 TLS」错误。国产 OS 上的联网场景（政务网站几乎全 HTTPS）因此受限 | **有意识的取舍，不是遗漏**（N4 已裁定）：抽象先行保证将来换实现不改调用点。若国产环境需要 HTTPS，触发条件是「用户批准跨平台 TLS 方案（`rustls`+`ring` 或其他）」，届时 `TlsProvider` 的实现替换即可，`zl-net` 的协议层零改动。Linux 上仍可用 `http://` 与本地 `file://` |
| R28 | **Linux 中文字体多为 CFF 轮廓，当前引擎读不懂**（P03） | Noto Sans CJK / 思源黑体的 OTC/OTF 是 CFF 轮廓，`zl-text` 只支持 glyf → 即使字体文件在 `/usr/share/fonts` 里也会加载失败 → **中文全是方框**。这是「国产 OS 里最可能出问题的三处」之首 | P03（CFF/OTTO 支持）是硬前提，不是可选项；P02 的错误提示必须区分「没找到」与「找到了但格式不支持」；过渡期候选表把文泉驿（TrueType 轮廓）排最前，保证「有字体就能显示中文」 |
| R29 | **交叉编译与国产 CPU 工具链的可得性**（P09） | `loongarch64` 的 GCC 工具链与 Rust tier-2 支持在 CI 环境里不一定可用；`aarch64` 需要交叉 sysroot；musl 目标在部分发行版上缺 `musl-gcc` | CI 里交叉编译作业**只编不跑**；工具链不可用时**跳过而非失败**（`continue-on-error` + 明确的跳过原因）；`docs/12-build-targets.md` 记录每个目标的工具链前置与验证状态；国产化现场部署的主推目标是 `x86_64-unknown-linux-musl`（静态、自带 glibc 不敏感） |
| R30 | **`zl-platform` 内部职责混合导致传递依赖膨胀**（v1.3 追记 D 追加，2026-11-27，主理人核实；**风险等级：中，本轮仅登记不处置**） | `zl-platform` 依赖 `zl-paint` 的**唯一原因是 `Canvas` 类型**——`traits.rs:19`、`win32.rs:22`、`stub.rs:9`、`lib.rs:23` 四处都在 `use zl_paint::Canvas;`（`WindowBackend::present` 与 `read_pixel` 需要它）。于是 P06 采纳的 `zl-net → zl-platform` 会**传递拖进整条渲染栈**：`zl-net → zl-platform → zl-paint → {zl-text, zl-layout, zl-css} → zl-geom`，内核层的纯函数 crate 被拖进渲染栈。**方向本身没错**：`TlsProvider` 抽象在 `zl-net/src/tls.rs`、SChannel FFI 在 `zl-platform/src/schannel.rs`、适配器在 `zl-net/src/tls/schannel.rs`，适配器在 `zl-net` 侧，所以 `zl-net → zl-platform` 是必然的（批次 B 对账第 ⑫ 条的裁定维持）。**真正的问题是 `zl-platform` 这个 crate 内部混了两层职责**：**L2 平台抽象层**（`path.rs` 路径 ↔ `file:` URL、`traits.rs` 的 `WindowBackend` 等 trait——纯 std、零 unsafe、零 extern）与 **L3 平台实现层**（`win32.rs` / `stub.rs` / 未来的 `schannel.rs` / `x11.rs`——需要 `Canvas`，因而依赖 `zl-paint`）。所以「`zl-net` 依赖了平台层」的观感，实际是「`zl-net` 依赖了一个把抽象层与实现层混在一处的 crate」 | 对烛龙本体（单体二进制、workspace 全量编译）**无实际影响**；但若将来 `zl-net` 要作为**独立库**对外发布（它是 M3 网络栈的天然对外接口），**体积与分层纯度都受损**。**缓解（本轮不实施）**：若将来需要，把 `zl-platform` 拆成两个 crate——`zl-platform`（L2 抽象 + 路径，纯 std）与 `zl-window`（L3 窗口实现，依赖 `zl-paint`），`zl-net` 只依赖前者。**注意：这会增加 crate 数量，属范围变更，须经主理人批准**，故本轮**只登记、不实施** |
| R31 | **本机无真实 CFF 字体，P03 的「真实字体可加载」无法在本机验证**（v1.3 追记 E 追加，2026-11-27，主理人发现、**架构师独立复核并把事实核得更精确**；**风险等级：中，已部分缓解，剩余缺口依赖 N21**） | **现象（架构师已逐个解析 TTC 表目录复核）**：本机 `C:\Windows\Fonts` 下共 **18 个 `.ttc`**（`msyh.ttc` / `simsun.ttc` / `cambria.ttc` / `mingliub.ttc` / `msjh.ttc` / `msgothic.ttc` / `Sitka*.ttc` / `YuGoth*.ttc` 等），**逐个解析表目录后确认：共 55 个 face，55 个全部含 `glyf` 表，含 `CFF `/`CFF2` 表的是 0 个**；同目录 152 个字体文件合计 **189 个 glyf face、0 个 CFF face**；`.otf` 文件 **0 个**；仓库内亦无任何 `.otf` / `.cff` 文件。**即本机没有任何真实 CFF 轮廓字体。****后果**：P03 全部做完后，我们能证明的只是「**我们自己造的、按规范写的** CFF 字节能被解析」；**无法在本机证明「真实的 Noto Sans CJK / 思源黑体（CID-keyed CFF + TTC 集合）能被加载」**——而后者才是 P03 的真实目标（Linux / 国产 OS 上中文能显示）。**这与 R28 是同一类陷阱的不同形态**：R28 是「根本没做」，R31 是「做完了，但验证不了真实对象」 | **为什么这不是靠多加测试能解决的**：CFF 的字节来源在本项目里只有「自己造」这一条路，**没有第三方事实做仲裁**。若工程师与 QA 各造一份夹具，两者对不上时**无法判断谁对**——那是两份各自可能出错的猜测，不是独立性。**缓解（本轮已实施）**：把「**夹具正确性**」与「**实现正确性**」分成两个独立判据——① **夹具正确性**由 QA 另写的**独立最小结构读取器**（按 OpenType CFF 规范另写一遍，**不复用工程师的解析器**）对照规范判定；② **实现正确性**由「工程师的解析器读 QA 那份独立造的字节」判定；③ **两份独立实现读同一份字节都读出同样轮廓 ⇒ 字节大概率正确；只有一个能读 ⇒ 能分辨是哪一个有 bug**。**剩余缺口与它的缓解**：**本机验证不了「真实字体可加载」**。缓解手段是 **N21（国产 OS 真机环境）**——真机上有真实的 Noto Sans CJK / 思源黑体，那是这批工作真正的验收现场。**这让 N21 从「顺手问一句」升级成了「P03 的硬验收依赖」**（已写进 P03 验收② 的限制说明，**不要让验收者以为 P03 做完就等于 Linux 中文能显示了**）。**待明确项数量不变**：R31 的缓解手段是已有的 N21，**不另开 N22** |

**主要取舍总结**：① 简单优先——单线程内核、阻塞 IPC、每 Task 一个脚本进程；② 隔离优先——`JsEngine`/`LanguageModel`/`ResourceMeter`/`Transport` 四个 trait 把所有可替换件挡在零依赖 crate 之后；③ 诚实标注——配额、内存、性能凡做不到硬保证的地方都在验收里写明；④ **v1.3 新增：跨平台优先——平台能力一律走 trait（`WindowBackend`/`EventSink`/`EventSource`/`FontLocator`/`TlsProvider`），内核层零平台分支、零 `unsafe`；凡本轮做不到的（Linux 窗口、Linux TLS、CFF 轮廓、GB18030）都在风险表里写明「为什么现在不做、什么时候做、由谁拍板」，不留「以后再说」的糊涂账**。

---

## 11. 待明确事项（PRD §11 之外，设计中新发现）

**v1.3 说明**：N4 已由用户拍板，改为「已裁定」（TLS 抽象先行 + Windows SChannel，Linux 后端后置），不再是待明确项。R22–R29 与 N18–N21 是本轮跨平台工作带出的新增条目。**R30 是 v1.3 追记 D 追加**（`zl-platform` 职责混合导致传递依赖膨胀，**仅登记不处置**）。**R31 是 v1.3 追记 E 追加**（本机无真实 CFF 字体，P03 的「真实字体可加载」无法本机验证；**缓解手段是已有的 N21，不另开 N22**，故待明确项仍为 **21 项**）。

| # | 问题 | 为什么现在要定 | 我的建议 |
| --- | --- | --- | --- |
| N1 | 是否允许第二个含 `unsafe` 的文件（如 `zl-platform/src/win32_quota.rs`） | `win32.rs` 预计增至约 700 行；若用户选择 QuickJS 则 FFI 必须有新文件 | 暂不拆，仍只在 `win32.rs`；超过 1000 行再议；QuickJS 的 FFI 若采用，单独批准一个文件 |
| N2 | Task 是否从 M5 起就运行在独立工作进程（硬配额）而不是线程 | 决定 S-A2 能否对内存硬保证，以及 IPC 是否要提前到 M5 | M5 用线程 + 阶段边界检查；M6 脚本进 Job Object；M9 整体进程化。若用户要求 M5 就硬保证，则把 F01–F04（IPC 基础）提前到 M5，M5 工作量约 +30% |
| N3 | Semantic 模式的**标称视口**默认值 | 影响 `vw/vh`、`innerWidth`、升级后的布局结果 | 1280×800（常见笔记本可视区）；写在 `KernelConfig`，可按 Task 覆盖。**【已裁定 D-19】**主理人采纳本建议，M7 按此执行；详见 `docs/10-m7-prd.md` §7 与 `docs/11-m7-design.md` §5.8 |
| N4 | TLS 路线：`rustls`+`ring`（含原生代码）还是 SChannel（零依赖、仅 Windows、多约 400 行 `unsafe`） | 决定能否开 HTTPS 站点、M7 远端模型 | **【v1.3 已裁定】抽象先行 + Windows SChannel，Linux 后端后置。** 用户本轮的原话选项：「TLS 走『抽象先行』：定义 TLS Provider 抽象层（trait），Windows 后端用 SChannel，**Linux 后端本轮留明确报错**，等跨平台 TLS 方案（`rustls`+`ring` 或其他）单独批准后再实现」。**含义**：M3 的 `https://` 只在 Windows 上可用，Linux 上给出清晰的「当前平台暂不支持 TLS」错误——这是**有意识的取舍，不是遗漏**。**边界**：SChannel 的 FFI 放在 `zl-platform`（唯一允许 `unsafe` 的 crate），`zl-net` 只持有 trait 与纯逻辑，「unsafe 不进业务 crate」的边界不变。**后续触发条件**：需要国产环境/ Linux 上的 HTTPS，或用户批准跨平台 TLS 方案时，启动 P06 的后置部分（换 `TlsProvider` 实现，`zl-net` 协议层零改动）。**详见 §3.4.3、§7.10 P06、R27** |
| N5 | 令牌所需的随机数来源 | 第三方依赖 vs 平台层 `unsafe` | `zl_platform::entropy`（`win32.rs`，约 20 行）；备选 `getrandom`（需批准） |
| N6 | 数据目录位置与知识库文件布局 | 持久化的网络上下文、知识库、导出都要落盘 | `%LOCALAPPDATA%\zhulong\`，`ZHULONG_DATA_DIR` 可覆盖；布局见 §9.8。**【已裁定 D-20】**主理人采纳本建议并补跨平台：非 Windows 用 `$XDG_DATA_HOME/zhulong`（未设则 `~/.local/share/zhulong`）；KB 落 `<数据根>/kb/<十进制 PrincipalId>/<namespace>.jsonl`（人 = `0`），导出落 `<数据根>/exports/<task_id>/`；详见 `docs/10-m7-prd.md` §7 与 `docs/11-m7-design.md` §9.4 |
| N7 | 脚本访问 DOM 的方式：每次 IPC 往返 vs 内核给脚本进程只读镜像 | 性能与一致性 | v1 用往返（正确、简单），F08 后做基准；超过阈值再做镜像 |
| N8 | 脚本进程粒度：每 Task 一个还是每文档一个 | 配额归属与开销 | 每 Task 一个（配额可直接归到 Task；文档用 `doc_id` 多路复用） |
| N9 | M-04「Headless 截图与 GUI 截图逐像素一致」的度量口径 | DPI 拉伸与合成器会让屏幕像素不可控 | 口径改为「同一 `Canvas` 字节」；窗口只做抽样（E15） |
| N10 | HTML 解析器是片段模式（不补全 `<html>/<head>/<body>`） | 影响语义提取（`<head>` 内的 `<title>` 判定）与真实站点兼容 | 在 G01 前加一个小任务：`zl-html` 补全基本文档结构（约 100 行）；或语义提取对无 `<head>` 的树做兼容。建议前者，列为 G01 的前置 |
| N11 | `visibility:hidden` 与 `aria-hidden` 的语义可见性口径 | Semantic 判断「元素是否对用户可见」 | **【已裁定 D-22】**三类隐藏元素（`display:none` / `visibility:hidden` / `aria-hidden=true`）一律**保留在快照中**并标 `hidden: true` + `hidden_reason`；`ExtractOptions` 决定是否剔除；**默认剔除 `display:none` 与 `aria-hidden=true`、保留 `visibility:hidden`**（AI 可读）。B02 的 `visibility` 解析已在 `zl-css/src/position.rs` 落地。落地口径见 `docs/10-m7-prd.md` §6 C-01、§7 与本设计 `docs/11-m7-design.md` |
| N12 | 网页存储（`localStorage`/`sessionStorage`）v1 是否提供 | 依赖 Q5 为「不替代」，但网页脚本普遍调用 `localStorage`，缺失会抛异常 | v1 提供内存实现（Task 结束即丢，挂在 `NetworkContext` 下按源分区），持久化留 M8 之后；否则大量站点脚本在首行就中断 |
| N13 | 时间线产物的保留上限与「落盘即丢」策略 | 长任务内存 | 默认 64 MiB，超出只记摘要；`TaskSpec.timeline_policy` 可配 |
| N14 | Boa 版本钉死与工具链要求（crates.io 标注 MSRV 1.91.0；Boa 仓库 workspace 自身要求 Rust ≥ 1.95 / edition 2024——两个数字不同，前者才是依赖下限） | 影响 CI 与依赖策略 | 钉 `=0.22.0`；本机 1.100 满足；CI 以 crates.io 的 1.91 为下限、实际用本机工具链；记录到 `docs/dependencies.md` |
| N15 | 文本引擎何时让 `advance / metrics / shape` 感知 `TextStyle`（真实粗体 / 斜体 face、字距） | 决定 R13 何时消除，以及 M2 布局调用 `advance(text, size)` 的签名要不要现在就留口子 | M2–M4 不动：布局继续调 `advance(text, size)`，`TextStyle` 只到绘制这一步；到需要加载真实粗体 face 时（最早 M5 任务中心，更可能 M8 之后）再加 `shape(text, size, style)` 与对应的 `advance_styled`，`TextStyle` 仍是唯一载体。现在预留只会多一层没人用的参数 |
| N16 | **M2 补齐窗口的排期**：B09 表格、flex reverse/`align-self`（R15）、真滚动容器（R14）、浮动绕排迭代（R18）何时做 | M2 其余部分已交付，B09 按指令延后；这几项都不阻塞 M3 开工，但越晚做，B10 快照基线更新面越大 | 建议：① B09 与 R15 作为「M2 补齐窗口」排在 **M3 网络之后、M4 增量之前**（M3 不依赖布局表格，且 M4 改布局前先把结构补齐，基线只更新一次）；② R14 真滚动容器工作量较大，单列评估、倾向 M4 之后按需做；③ R18 仅在展示页出现明显不符时再迭代。是否保留补齐窗口由用户拍板，不保留则各项顺延到首次需要时再做 |
| N17 | **UA `<button>` 居中何时恢复**（R16：先修 `intrinsic_width` 为 `TextAlign::Start` 口径再恢复 `text-align:center`） | 决定 shrink-to-fit 的固有宽口径与按钮默认样式何时对齐 CSS/主流浏览器 | 建议随 R15 的 flex 补齐一并处理（都属于布局测量精度）：把 `intrinsic_width` 按未对齐的文本宽度测量，再给 UA button 规则加回 `text-align:center`，并更新受影响的 B10 快照。M2 维持现状（去掉 center），因 `width:auto` 按钮视觉无差异 |
| N18 | **GB18030/GBK 的实现路线：自研解码表还是引入 `encoding_rs`**（P05） | 决定是保持「零第三方依赖」还是开第一个白名单；也决定 P05 的工时（自研约 1–1.5 天 + 生成器，第三方约 2 小时） | **倾向自研**：表由仓库内程序化生成器产出（沿用 `gen_tiny_fixture` 的约定，不含第三方数据），保持 `Cargo.lock` 为空；`encoding_rs` 是纯 Rust、不含原生代码，作为「若工期紧张」的备选——它会成为**第一个**第三方 crate，需要按 Q7 单独批准 |
| N19 | **CFF/OTTO 轮廓支持是否纳入 M3**（P03） | 这是「Linux 上中文能不能显示」的**唯一决定因素**（R28）：不做 P03，Linux 端就只能是方框；而 P03 落在 `zl-text`（M1 已完成的 crate）里，改动面比想象的大（CFF 是一套完整的轮廓格式） | **建议纳入 M3**（P03 与 P02 同批），理由：① 国产 OS 的中文字体几乎全是 CFF 发行版，晚做等于国产化目标延期；② `zl-text` 的接口不变（`TrueTypeFont` 保留，新增 `Font` 门面自动选解析器），对 M2 的布局与 B10 基线零冲击；③ 越晚做，越可能与后续的字体相关需求（斜体、字重）纠缠在一起。**若用户认为 M3 应聚焦网络**，则 P03 顺延到 M4 之前，但需明确接受「Linux 端中文显示为方框」这一已知限制并写进 README |
| N20 | **Linux 窗口后端的目标形态**：X11 only、X11 + XWayland 优先，还是 Wayland 原生（`wlroots`/`wayland-client`） | 决定 P11 的方向与投入量级（X11 手写 FFI 约 800–1200 行；Wayland 原生更复杂且需第三方 crate）；也决定 R24（XWayland 假设）与 R26（`unsafe` 审查成本） | **建议先只做 X11**（P11 立项文档里对比三条路线），理由：① 国产 OS 桌面版目前仍大量保留 X11 会话与 XWayland 兼容层；② X11 的手写 FFI 与现有 `win32.rs` 同构，可复用审查与测试套路；③ Wayland 原生需要第三方 crate，违背零依赖原则，且wlroots 生态变动快。**Wayland 原生列为独立选项**，待有明确的国产环境验收机器后再排期 |
| N21 | **国产 OS 的验收环境**：需要在哪几台机器 / 镜像上做实测 | 决定 P02/P03/P07/P09 的验收是否有真实目标；也决定是否需要用户方提供测试机或容器镜像 | 需要用户方明确：① 至少一台国产 OS 桌面机（用于字体与窗口实测）；② 至少一台服务器版或容器环境（用于 headless 实测）；③ 可接受的发行版与版本（例如「统信 UOS 20 / 银河麒麟 V10 / openEuler 22.03」）。在此之前，P 段任务一律以**可跳过的平台相关测试 + 仓库内夹具**方式推进，不阻塞 M3 收尾 |
