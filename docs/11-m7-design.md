# 烛龙浏览器 M7「语义」增量架构设计

| 项目 | 内容 |
| --- | --- |
| 文档版本 | **v1.0**（2026-12-05） |
| 作者 | 高见远（架构师，Gao） |
| 文档性质 | **M7 增量设计**。上位文档为 `docs/01-prd.md`（PRD v1.0）、`docs/02-architecture.md`（架构 v1.3）、`docs/10-m7-prd.md`（M7 增量 PRD v1.1）。本文件**不重写**上位文档，只写 M7 相对 M6 基线的增量：裁定落地、选型、文件清单、接口签名、调用流程、任务分解、共享约定、待明确事项。格式与颗粒度参照 `docs/09-m6-design.md`。 |
| 上游输入 | `docs/10-m7-prd.md` v1.1（14 条 P0、0 条 P1、G11 为 P2；C-01~C-06；主理人裁定 D-19~D-24）；架构 §2.6 / §5.1 / §5.4 / §6.1 / §7.7 / §7.10 / §9.8 / §11（N3/N6/N10/N11）；`docs/01-prd.md` §5.3 / §5.4。 |
| 代码基线 | HEAD `42c3697`，**1780 通过 / 0 失败 / 6 忽略**（`cargo test --workspace --offline` 运行时求和口径，主理人实测，与 `docs/03-progress.md` 一致）；23 个自有 crate；`Cargo.lock` 中 `source =` **0 行**；核心 crate 一律 `#![forbid(unsafe_code)]`，真 `unsafe` 仅在 `crates/zl-platform/src/{win32,schannel}.rs`。 |
| 本轮范围 | **只写设计/文档**：`docs/11-m7-design.md`（本文件）+ `docs/02-architecture.md` 的 D-22 三处措辞。**不改任何 `.rs`、不改任何 `Cargo.toml`（含根 `[workspace.dependencies]`）、不 git 提交。** |
| 阅读对象 | 工程师（照此批量写码）、QA（照此验收）、主理人（拍板 §11 待明确项） |

### 约定标记

- **必须 / 应当 / 可以** = 验收上的 **强制 / 目标 / 可选**。
- 规格冲突优先级：**用户裁定 > 主理人裁定 > 类型定义 > 验收表 > 散文描述**。本文引用的源码事实均打开核对，标注 `文件:行`；引用 PRD 验收只使用既有编号，不新造需求编号。
- 类型 / 字段 / 方法名沿用 Rust `snake_case` / `CamelCase`；**文档、注释、CLI 输出、错误文案一律简体中文**，错误文本不含裸枚举名。
- 本文新增的「待明确项」编号为 **U-01…U-11**，只用于设计追踪，**不是**新需求编号；未否决时按其「推进默认值」执行，但**跨 crate 依赖归属变化（U-01/U-02）按架构 §7.10 批次纪律第 2 条必须先经主理人裁定**。

### 修订记录（本设计的裁定落地与新增追踪）

| # | 摘要 | 来源 | 影响章节 |
| --- | --- | --- | --- |
| **D-19** | 标称视口 **1280×800** 已在源码落地：`KernelConfig.nominal_viewport`（`zl-kernel/src/kernel.rs:44-60`）、`TaskSpec.viewport`（`zl-task/src/task.rs:51-89`）；Semantic 下 `compute_styles` 传标称视口；M1 `layout()` 默认高 600 不改 | 主理人已裁定 | §3、§5.8、§7 |
| **D-20** | 数据根 `zl_platform::data_dir()` 已存在（`zl-platform/src/path.rs:335`），Windows `%LOCALAPPDATA%\zhulong` / 非 Windows `$XDG_DATA_HOME/zhulong`（未设则 `~/.local/share/zhulong`）/ `ZHULONG_DATA_DIR` 覆盖；KB 与新导出按裁定路径落盘 | 主理人已裁定 | §3、§9.4 |
| **D-21** | `zl-html` 最小文档结构补全作为 **G01 前置子任务**，不新造编号；只在 Semantic 提取入口启用，**不改默认 `parse()` 行为** | 主理人已裁定 | §4.1、§5.7、§6、§7 T01 |
| **D-22** | 三类隐藏元素一律保留快照 + `hidden`/`hidden_reason`，默认剔除 `display:none` 与 `aria-hidden=true`、保留 `visibility:hidden` | 主理人已裁定 | §1.3、§5.1、§7 T02；**架构 §2.6 / §7.7 G03 / §11 N11 三处已回写** |
| **D-23** | `ExtractError::NeedsLayout` 是**升级信号**不是运行错误；`extract` 纯函数不返回 `Err`；模板坏输入仍容错 | 主理人已裁定 | §5.2、§9.1 |
| **D-24** | G10 由 P1 提为 P0；G11 远端客户端 P2、不在本轮完成判定内（**不建 `zhulong model test`**） | 主理人已裁定 | §7 T02、§8 |
| **D-25** | 批准 `zl-semantic → zl-task`、`zl-kb → zl-semantic` 两条依赖（主理人已核实无环）；解决 U-01/U-02/U-09；架构 §3.2 两行已补裁定指针，§11 N3/N6 已补 D-19/D-20 指针；「§12」系笔误、实为 §11 | 主理人已裁定 | §3.2、§11（架构 §3.2、§11 N3/N6 已回写） |
| **D-26** | `deny` 策略下几何 API **沿用 M6 口径**：不伪造零尺寸，返回中文错误 + 时间线 `category=LayoutDependency,policy=deny`；`01-prd.md` §5.3 的「返回 0 尺寸」作废 | 主理人已裁定 | §11（U-03）；取代 §5.6/§9.1 中「U-03 待定」表述 |
| **D-27** | `title` 字符串与 `title_locator` 并存，写进 `SCHEMA.md` v1；v1 未发布，不算格式破坏 | 主理人已裁定 | §5.1、§11（U-04） |
| **D-28** | **立即**把 `Kernel.step_event_buffer` 改为 `Vec<(TaskId, StepEvent)>` 按 TaskId 归属取事件，不等 QA 反例；`StepEvent` 三字段与 `TimelineKind` 11 变体仍冻结 | 主理人已裁定 | §5.6、§9.5、§11（U-08）；覆盖本文旧「步首 drain / 待反例再改」默认 |
| **D-18 沿用** | 不新增 `TimelineKind` 变体、不改 `StepEvent::LayoutDependency` 三字段；新事件走 `Timeline::push(NetEvent, data.category=…)` | M6 裁定 | §5.10、§9.5、§10 |

---

## 1. 设计总述与裁定追记

### 1.1 一段话

M7 在 M5 任务内核与 M6 脚本通路之上，交付一条**不接大模型、不依赖布局即可跑通**的语义链：`zl-semantic` 以纯函数从 DOM + 计算样式按规则提取九分组快照（每条数据带 `NodeLocator`，可逐字节复现）；`render_need` 纯函数按 8 条既有升级规则在步前裁决 `L0/L1/L2`，内核只在需要时临时升级、步末降级并把布局/帧先写时间线；`zl-kb` 以追加式 JSONL + 启动时重建索引把带 `Source` 的记录按主体命名空间落盘，支持五操作与跨主体拒绝；任务中心以 Rust 控制器渲染语义面板与来源展开，人可经「在窗口中打开」把 Semantic 任务切到 GUI 而状态不变。`LanguageModel` trait + `NoModel` + `ModelGate` 把三个模型调用点确定下来，但本轮零请求、零第三方依赖、白名单不扩大。

### 1.2 主理人裁定 D-19~D-24 落地对照

| 裁定 | 本设计落点 | 注意 |
| --- | --- | --- |
| D-19 | `SemanticExecutor` 用 `task.viewport`（缺省取 `KernelConfig.nominal_viewport`）构造 `StyledDocument`；`zl-semantic` 提取只读 `StyleTree`，不自己算视口 | 源码已有两项字段，G08 只需接入；**不动** `zl_layout::layout()` 默认高 600 |
| D-20 | `zhulong kb` 与 `Kernel::kb_bridge` 经 `zl_platform::data_dir()` 取根；KB = `<根>/kb/<principal 十进制>/<namespace>.jsonl`；导出 = `<根>/exports/T-<n>/` | 不新造路径函数；`zl-kb::KnowledgeBase::open(dir, …)` 仍收 `&Path`，环境解引用留在调用方，便于测试隔离 |
| D-21 | `crates/zl-html/src/document.rs` 新增 `parse_document()`（约 100 行），经 `StyledDocument::load_document()` 只在 Semantic 文档入口调用 | `parse()` 的默认片段行为一字不改，M0–M6 DOM 快照/PNG 基线不动 |
| D-22 | `ExtractOptions` 三个开关 + `HiddenReason` 四值；所有条目带 `hidden` / `hidden_reason`，默认口径如上 | 架构三处已回写并加 D-22 指针 |
| D-23 | `ExtractError` **只有** `NeedsLayout { field }` 一个变体；`apply_template` 的 `Result` 只承载几何升级信号；坏选择器/坏属性走「跳过 + 计数 + 留痕」 | `extract()` 不返回 `Result` |
| D-24 | G10 进 T02（P0）；G11 的 `model/remote.rs` 与 `zhulong model test` 不创建 | 面板 `provenance.model=null` |

### 1.3 冲突追记（PRD C-01~C-06 + 本设计新发现）

| # | 处理结论 |
| --- | --- |
| C-01 / D-22 | 三类隐藏统一「快照保留 + 标注 + 选项剔除」；默认保留 `visibility:hidden`。架构 §2.6 / §7.7 G03 / §11 N11 已按 D-22 回写（只改这三处，不重写历史）。 |
| C-02 / D-23 | `extract` 纯函数零错误；`apply_template -> Result<_, ExtractError>` 中的 `NeedsLayout` 定性为**升级信号**，由渲染规则引擎消费，不是 I/O 错误。 |
| C-03 / D-21 | `zl-html` 补全作为 G01 的前置子任务，**不新造 G 编号**；其验收计入 G01（K-01 + `<title>` 稳定判定）。 |
| C-04 | 语义面板填充是 G15（M7），不重开 M5 的 G-01；M5 的空态类型保持不变（见 U-06 的绕开方案）。 |
| C-05 | M-01/M-02 与 G07/G08 并列引用，不双重计数。 |
| C-06 | G11 受 N4 约束且本轮 P2；仅 P0 闭环进入完成判定。 |

---

## 2. 实现方案与框架选型

### 2.1 难点与方案

| 难点 | 方案 | 载体 |
| --- | --- | --- |
| 零第三方依赖下做规则提取 | 复用 `zl_dom::Dom` 遍历 + `zl_css::StyleTree::get/effective` + 新版公开 `zl_css::parse_selector(&str)`；landmark/role/aria 用属性查表；大纲用 `(h1..h6) -> 层级栈`；正文用密度启发式（文本/链接文本比 + `<article>` 加权）。**不引 html5ever / scraper / serde** | `zl-semantic/src/extract/*` |
| 快照可复现且可回链 DOM | `NodeLocator{doc,node,revision,path}` + `zl_dom::path::{node_path,resolve_path}`；`PathStep{tag,index}` 跨 revision 兜底；JSON 用 `zl_json::Value` 按固定键序 `insert`，`time_ms` 由 `ExtractOptions` 注入（测试置 `None`） | `zl-semantic/src/{snapshot,locator}.rs` |
| 不布置就读懂：标题/landmark/表格/表单 | 规则表 + 5 个夹具页；`<title>` 判定依赖 D-21 的文档结构补全；URL 绝对化复用 `zl_net::url::resolve_relative`；同源按 `scheme/host/effective_port` 比较 | `zl-semantic/src/extract/*` |
| 模板需要几何时不能静默给零尺寸 | `requires_geometry` 从字段传播到模板；`apply_template` 在无布局时返回 `ExtractError::NeedsLayout{field}`（D-23 信号）；`render_need` 翻译成 `RL1c` | `zl-semantic/src/extract/template.rs`、`zl-task/src/render_need.rs` |
| 需要时才升级、步末必须降级 | 步前纯函数 `render_need(task, step, events)` 裁决级别；`Document::elevate/demote` 已存在；`demote` 返回的 `Artifact::{Layout,Frame}` 先写时间线再丢弃；Semantic 模式下 `run_step` 不再无条件 `headless.render(LayoutOnly)` | `zl-kernel/src/semantic.rs` + `kernel.rs:774-797` 分支 |
| 知识库持久化 / 崩溃恢复 | `std::fs` + `zl_json::{parse,to_string}` 的 JSONL 追加写；每行一条 Record 或 tombstone；启动顺序读、跳过损坏/半行并计数；内存索引（按 schema/字段值）重建；`update/delete` 只追加不改历史 | `zl-kb/src/{store,index}.rs` |
| 跨主体隔离 | 命名空间 = `(PrincipalId, name)`；`authorize(principal, ns, cap)` 同时校验 `ns.owner == principal` 与 `Capability::{KbRead,KbWrite}`；路径中 principal 用十进制字符串（人 = `0`） | `zl-kb/src/namespace.rs` + `zl-principal` 既有能力 |
| 将来接模型不改提取链 | `LanguageModel: Send + Sync` trait + `NoModel` 默认 + `ModelGate` 三调用点；纯 `extract` 与带闸门的 `extract_with_model` 分开；网页文本统一包不可信分隔符 | `zl-semantic/src/{model.rs,model/gate.rs,extract/model_adapters.rs}` |
| 人无缝接管 | 复用 `UiAction::Takeover`（`zl-taskcenter/src/actions.rs:120` 已定义，M5 无按钮）；面板按钮产生命中 → `Kernel::switch_mode(Human,id,Gui)`，状态与 DOM 不变 | `zl-taskcenter/src/{semantic,app}.rs` + `zl-kernel/src/takeover.rs` |

### 2.2 架构模式

- **分层 + 端口适配器**：`LanguageModel` 是模型端口（默认 `NoModel`，远端实现 G11 后置）；`KnowledgeBase` 是存储端口（`dir: &Path` 注入）；`render_need` 是纯策略函数（输入快照式参数，输出级别与原因码，无副作用）。
- **纯函数/副作用分离**：`extract*` 与 `render_need` 零 `Result`、零 I/O、零时钟；`ModelGate`、`KnowledgeBase`、`Kernel` 才有 `Result` 与时间戳。
- **单线程内核 + 阶段函数**：语义执行编排住在 `zl-kernel::semantic`，算法住在 `zl-semantic`/`zl-task`；沿用 §9 R9「内核只编排不放算法」。
- **增量接线，不改既有签名**：`parse()`、`Document::new()`、`StyledDocument::load()`、`TimelineKind`、`StepEvent::LayoutDependency`、`SemanticPanelState`、`TaskCenterView` 的形状全部保持；新增并列入口而非改旧入口。

### 2.3 零 `unsafe` 与零第三方如何保持

- 两个新 crate 根部 `#![forbid(unsafe_code)]` + `#![warn(missing_docs)]`；`Cargo.toml` 用 `version/edition/license.workspace = true` + `[lints] workspace = true`。
- 所有新增依赖均为仓库内 path 依赖（见 §3.2）；JSON 复用 `zl_json`、路径复用 `zl_platform::data_dir()`、URL 复用 `zl_net::url::resolve_relative`、ID 复用 `zl_task::{TaskId,DocId}`、`PrincipalId` 复用 `zl_principal`。**序列化不引 serde，JSONL 不引 csv，时间不引 chrono。**
- `unsafe` 白名单仍只有 `crates/zl-platform/src/{win32,schannel}.rs`；本轮两处均不修改。

---

## 3. crate 依赖图与 workspace 登记（**只设计，不改 Cargo.toml**）

### 3.1 依赖图（M7 完成后形态；箭头 = 依赖）

```mermaid
graph LR
    ZLJSON[zl-json] --> SEM[zl-semantic 新增]
    ZLDOM[zl-dom] --> SEM
    ZLCSS[zl-css] --> SEM
    ZLLAYOUT[zl-layout] --> SEM
    ZLNET[zl-net] --> SEM
    ZLTASK[zl-task] --> SEM

    ZLJSON --> KB[zl-kb 新增]
    ZLPRINCIPAL[zl-principal] --> KB
    SEM --> KB

    SEM --> KERNEL[zl-kernel]
    KB --> KERNEL
    ZLTASK --> KERNEL
    ZLPRINCIPAL --> KERNEL
    ZLPLATFORM[zl-platform] --> KERNEL

    KERNEL --> TC[zl-taskcenter]
    ZLJSON --> ZHULONG[zhulong CLI]
    KERNEL --> ZHULONG
    KB --> ZHULONG
    ZLPLATFORM --> ZHULONG

    ZLDOM --> HTML[zl-html]
    HTML --> ENGINE[zl-engine]
    ENGINE --> ZLTASK

    classDef new fill:#dff,stroke:#081,stroke-width:2px;
    class SEM,KB new;
```

**无环论证**：`zl-semantic` 依赖 `zl-task`（为 `TaskId`/`DocId`/`ExtractTemplate`），不反向；`zl-kb` 依赖 `zl-semantic`（复用 `Source`/`NodeLocator`），不反向；`zl-kernel` 位于最上层做编排；`zhulong`/`zl-taskcenter` 是消费端。`zl-platform` 不被 `zl-kb` 依赖（环境解引用在内核/CLI 侧）。

### 3.2 根 `Cargo.toml` `[workspace.dependencies]` 待登记项（工程师实现时执行，本文不改）

```toml
# M7 语义：两个新增自有 crate（零第三方依赖，见 docs/11-m7-design.md）
zl-semantic = { path = "crates/zl-semantic" }
zl-kb = { path = "crates/zl-kb" }
```

各 crate 的 `[dependencies]` 规划（全部 `xxx.workspace = true`）：

| crate | 新增依赖 | 说明 |
| --- | --- | --- |
| `zl-semantic`（新） | `zl-json`、`zl-dom`、`zl-css`、`zl-layout`、`zl-net`、`zl-task` | 架构 §3.2 原表列了前五项但**漏了 `zl-task`**，见 U-01 |
| `zl-kb`（新） | `zl-json`、`zl-principal`、`zl-semantic` | 架构 §3.2 原表列了前两项但**漏了 `zl-semantic`**，见 U-02；`&Path` 由调用方注入，不依赖 `zl-platform` |
| `zl-task` | **无新增正常依赖**；`[dev-dependencies]` 增 `zl-webapi`（仅用于 R-L1-a 名单双向比对，架构 §9.6 允许） | 不把绑定层拉进任务层 |
| `zl-kernel` | `zl-semantic`、`zl-kb` | 架构 §3.2 已列 |
| `zhulong` | `zl-kb`、`zl-semantic` | `kb` 子命令、`task export` 语义产物 |
| `zl-taskcenter` | `zl-semantic` | 语义面板视图模型 |
| `zl-html` / `zl-dom` / `zl-css` / `zl-engine` | **无新增依赖** | 只在各自 crate 内加并列入口 |

`Cargo.lock` 包数由 23 → **25**，`source =` 必须仍为 **0 行**。

---

## 4. 文件清单（相对路径，逐文件职责）

> 图例：**新增** = 新建文件；**改** = 在既有文件上做**追加/并列入口**，既有公开签名与字节基线不变。测试文件与生产文件同列。P2（G11）文件不创建，单列说明。

### 4.1 新增 crate `zl-semantic`

| 路径 | 状态 | 职责 |
| --- | --- | --- |
| `crates/zl-semantic/Cargo.toml` | 新增 | 声明 workspace 字段与 6 个内部依赖（§3.2），零第三方 |
| `crates/zl-semantic/src/lib.rs` | 新增 | `forbid(unsafe_code)` / `warn(missing_docs)` / 模块与统一 re-export |
| `crates/zl-semantic/src/snapshot.rs` | 新增 | `SemanticSnapshot` v1 九分组、各条目类型、`Visibility`、`to_json()` 固定键序、`format_version=1` |
| `crates/zl-semantic/src/locator.rs` | 新增 | `NodeLocator`、`PathStep`（re-export `zl_dom` 或本地同形）、`locate()`；跨 revision 用 `path` 兜底 |
| `crates/zl-semantic/src/extract/mod.rs` | 新增 | 纯函数 `extract()`、`ExtractOptions::default()`、`ExtractError`（D-23）、`extract_with_model()` 编排入口 |
| `crates/zl-semantic/src/extract/visibility.rs` | 新增 | `HiddenReason::{DisplayNone,VisibilityHidden,AriaHidden}`、`classify_hidden()`、`should_include(opts)`（D-22 默认口径） |
| `crates/zl-semantic/src/extract/title_landmarks.rs` | 新增 | 标题三级回退；六类 landmark + `role=` + `aria-label`/`aria-labelledby`；`h1..h6` 大纲栈 |
| `crates/zl-semantic/src/extract/blocks.rs` | 新增 | 正文候选、密度启发式、`<article>` 加权、隐藏块标注/剔除 |
| `crates/zl-semantic/src/extract/links_forms.rs` | 新增 | `<a href>` 文本/绝对化/同源/`rel`/下载；`<form>` 与字段、label 三种关联、`option` |
| `crates/zl-semantic/src/extract/tables.rs` | 新增 | 表头三策略（`th`/`thead`/首行）、`rowspan/colspan` 只记录不展开、行首定位 |
| `crates/zl-semantic/src/extract/template.rs` | 新增 | 语义侧 `ExtractTemplate`/`TemplateField`/`FieldAttr`/`FieldKind`、`from_task_template()`、`apply_template()`（信号语义 D-23） |
| `crates/zl-semantic/src/extract/model_adapters.rs` | 新增 | 三个模型调用点：`classify_blocks` / `extract_free_fields` / `assess_goal`；`NoModel` 下零请求、不写时间线 |
| `crates/zl-semantic/src/model.rs` | 新增 | `LanguageModel` trait、`ModelRequest/Response/Error/Purpose`、`NoModel`（G10） |
| `crates/zl-semantic/src/model/gate.rs` | 新增 | `ModelGate`（预算、允许策略、不可信内容分隔符、时间线 `ModelCall` 落痕） |
| `crates/zl-semantic/src/model/fake.rs` | 新增 | `FakeModel` 测试替身：记录调用序列与字符数，用于 G10 时间线验收 |
| `crates/zl-semantic/SCHEMA.md` | 新增 | 快照 v1 字段表（分组 / 字段 / 类型 / 必填 / 定位 / JSON 键名）；测试从表格生成断言 |
| `crates/zl-semantic/tests/snapshot_schema.rs` | 新增 | K-01：从 `SCHEMA.md` 表格生成结构校验；两次 `to_json()` 字节相同 |
| `crates/zl-semantic/tests/rules.rs` | 新增 | G02–G05：5 个夹具页断言；隐藏元素三值与默认口径（D-22） |
| `crates/zl-semantic/tests/template.rs` | 新增 | G06：`requires_geometry` 传播、`NeedsLayout` 信号、坏模板容错 |
| `crates/zl-semantic/tests/model_gate.rs` | 新增 | G10：`NoModel` 三调用点零请求；`FakeModel` 下 `ModelCall` 时间线 |
| `crates/zl-semantic/tests/fixtures/*.html` | 新增 | 新闻 / 文档 / 表格 / 表单 / 隐藏元素 5 个夹具页（纯文本入库） |
| `crates/zl-semantic/src/model/remote.rs` | **不创建** | G11（P2）：本轮不接远端模型、不建 `zhulong model test` |

### 4.2 新增 crate `zl-kb`

| 路径 | 状态 | 职责 |
| --- | --- | --- |
| `crates/zl-kb/Cargo.toml` | 新增 | workspace 字段 + `zl-json`/`zl-principal`/`zl-semantic` |
| `crates/zl-kb/src/lib.rs` | 新增 | 护栏与 re-export |
| `crates/zl-kb/src/error.rs` | 新增 | `KbError`（IO / Schema / Permission / InvalidNamespace / Corrupt）中文 `Display` |
| `crates/zl-kb/src/namespace.rs` | 新增 | `Namespace{owner:PrincipalId,name:String}`、`authorize()`、路径构造与安全字符集 |
| `crates/zl-kb/src/record.rs` | 新增 | `Record`、`RecordInput`、`RecordId`、`RecordState::{Active,Deleted}`、`Source` re-export |
| `crates/zl-kb/src/schema.rs` | 新增 | `Schema`、`FieldSpec`、`FieldKind`、`validate()`（K-A5 中文原因） |
| `crates/zl-kb/src/index.rs` | 新增 | 启动重建索引；按 schema + 字段值检索；损坏行计数 |
| `crates/zl-kb/src/store.rs` | 新增 | `KnowledgeBase::{open,insert,update,delete,export}`；追加式 JSONL + tombstone |
| `crates/zl-kb/src/query.rs` | 新增 | `Query`/条件等值/范围/`limit`、`query()`、全量导出 |
| `crates/zl-kb/tests/recovery.rs` | 新增 | G13：1 万条重开索引一致；截断末尾半行仍可用；坏行计数 |
| `crates/zl-kb/tests/access.rs` | 新增 | K-A3~A6：五操作、跨主体拒绝、字段校验、删 Task 不删记录 |

### 4.3 既有 crate 改造

| 路径 | 状态 | 职责（新增部分） |
| --- | --- | --- |
| `crates/zl-html/src/document.rs` | 新增 | **D-21 前置子任务**：`parse_document()` + `complete_document()`，约 100 行；把片段树补成 `html>head>body`，`<title>` 稳定落 head |
| `crates/zl-html/src/lib.rs` | 改 | `pub mod document; pub use document::parse_document;`；`parse()` 片段行为不变 |
| `crates/zl-html/tests/document_structure.rs` | 新增 | 计入 G01：`<title>` 稳定在 head、无重复 html/head/body；既有 `parse()` 测试逐字节不变 |
| `crates/zl-dom/src/path.rs` | 新增 | `node_path` / `resolve_path` / `path_string`（`html>head>title[0]`） |
| `crates/zl-dom/src/lib.rs` | 改 | re-export 三个函数；`Dom` 形状不动 |
| `crates/zl-dom/tests/path.rs` | 新增 | 路径往返、`detach` 后 `path` 兜底命中 |
| `crates/zl-css/src/selector.rs` | 改 | 新增公开 `parse_selector(&str) -> Option<Selector>`（薄封装既有私有 `Parser`），`parse_selector_list` 不变 |
| `crates/zl-css/tests/selector_public.rs` | 新增 | G06 选择器入口：单选择器 OK、逗号列表/空串 → `None` |
| `crates/zl-engine/src/styled.rs` | 改 | 新增 `StyledDocument::load_document(html, viewport)`，用 `parse_document`；`load()` 不变 |
| `crates/zl-task/src/render_need.rs` | 新增 | `RenderNeed` 与 `render_need()` 的真实落点（核查结论见 §5.5）；8 条规则纯函数 |
| `crates/zl-task/src/lib.rs` | 改 | `pub mod render_need; pub use render_need::{render_need, RenderNeed};`；`ElevationReason` 仍从 `level` 导出 |
| `crates/zl-task/src/export.rs` | 改 | **追加** `Artifact::Semantic{doc,json}` 与 `ArtifactKind::Semantic`（stem `semantic`、name `Semantic`）；既有 4 变体字节不变（K-A1） |
| `crates/zl-task/src/document.rs` | 改 | 新增 `Document::from_html_document()`（走 `load_document`）；`new()` / `from_styled()` 不变 |
| `crates/zl-task/Cargo.toml` | 改 | 仅 `[dev-dependencies]` 增 `zl-webapi`（R-L1-a 名单比对） |
| `crates/zl-task/tests/render_need.rs` | 新增 | M-02：R-L1-a~e / R-L2-a~c 每规则正例+反例（16 例）；`Auto/Deny`、连续升级建议、步末降级判定 |
| `crates/zl-kernel/src/semantic.rs` | 新增 | `SemanticExecutor`：步前 `render_need` → 必要 `elevate` → 提取 → 快照 → 入 KB → 步末 `demote`；升级耗时统计 |
| `crates/zl-kernel/src/takeover.rs` | 新增 | 「在窗口中打开」：Semantic → GUI，状态不变、DOM 不触碰，写 `ModeChanged` 时间线（G-02） |
| `crates/zl-kernel/src/kb_bridge.rs` | 新增 | 快照 → `RecordInput`（带 `Source{snapshot_id,url,NodeLocator}`）→ `KnowledgeBase::insert` |
| `crates/zl-kernel/src/kernel.rs` | 改 | `KernelConfig` 增 `data_root: Option<PathBuf>`（既有构造点均用 `..default()`，安全）；`run_step` 对 Semantic 分支跳过无条件布局；接 `semantic/takeover/kb_bridge` |
| `crates/zl-kernel/src/lib.rs` | 改 | re-export `SemanticSnapshot` 查询与接管入口（只读句柄） |
| `crates/zl-kernel/tests/semantic_executor.rs` | 新增 | G08 / M-01：无规则页面导出无 Layout/Frame；升级记录含级别/原因/触发者/耗时；升级后与 Headless 一致 |
| `crates/zl-kernel/tests/takeover.rs` | 新增 | G-02：接管后 `Mode::Gui`、状态不变、DOM 快照逐字节一致 |
| `crates/zl-taskcenter/src/semantic.rs` | 新增 | `SemanticPanelSnapshot` 视图模型：九分组行 + 来源展开数据；不碰 `SemanticPanelState` |
| `crates/zl-taskcenter/src/html.rs` | 改 | 新增 `render_html_with_snapshots(view, snapshots)`；`render_html(view)` 保持旧行为（委托空 snapshots） |
| `crates/zl-taskcenter/src/app.rs` | 改 | 私有字段 `snapshots`；`refresh` 从内核读最新快照；`Takeover` 动作调 `Kernel::switch_mode` |
| `crates/zl-taskcenter/tests/semantic_panel.rs` | 新增 | G-01 语义面板：九分组齐全、`[来源▸]` 展开到 `NodeLocator`；空态基线仍成立 |
| `crates/zhulong/src/kb_cmd.rs` | 新增 | `zhulong kb query/export`：中文表格输出、schema/where/limit、JSONL 导出到 `<数据根>/exports/` |
| `crates/zhulong/src/main.rs` | 改 | 子命令白名单增 `kb`；错误文案中文、不裸抛枚举名 |
| `crates/zhulong/tests/kb_cli.rs` | 新增 | K-A2 / K-A3 / K-A4：CLI 可读回来源、导出可读、跨主体错误文案 |
| `Cargo.toml`（根） | 改（**本轮不动**） | `[workspace.dependencies]` 增两行（§3.2）；工程师实现时执行 |
| `docs/02-architecture.md` | 已改 | §2.6 blocks、§7.7 G03、§11 N11 三处按 D-22 措辞 + 裁定指针（本轮已完成） |

---

## 5. 数据结构与接口签名

### 5.1 语义快照与定位（`zl-semantic`）

```rust
// crates/zl-semantic/src/locator.rs
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathStep { pub tag: String, pub index: u32 }   // 同名兄弟序号，从 0 起

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeLocator {
    pub doc: DocId,          // zl_task::DocId
    pub node: u32,           // zl_dom::NodeId 的 arena 下标
    pub revision: u32,       // 与 Document.revision 同口径（Dom::revision() as u32）
    pub path: Vec<PathStep>, // 跨 revision 后备定位
}
pub fn locate(dom: &Dom, doc: DocId, node: NodeId) -> NodeLocator;   // 内部调 zl_dom::path::node_path

// crates/zl-dom/src/path.rs（新增，G01）
pub fn node_path(dom: &Dom, node: NodeId) -> Vec<PathStep>;
pub fn resolve_path(dom: &Dom, path: &[PathStep]) -> Option<NodeId>;
pub fn path_string(dom: &Dom, node: NodeId) -> String;              // "html>head>title[0]"
```

```rust
// crates/zl-semantic/src/extract/visibility.rs（D-22）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HiddenReason { DisplayNone, VisibilityHidden, AriaHidden }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExtractOptions {
    pub include_display_none: bool,        // 默认 false
    pub include_aria_hidden: bool,         // 默认 false
    pub include_visibility_hidden: bool,   // 默认 true（AI 可读）
    pub drop_boilerplate: bool,            // 默认 true
    pub time_ms: Option<u64>,              // 默认 None：保证逐字节可复现
}
impl Default for ExtractOptions { /* 上述默认口径 */ }

/// 分类函数：三类隐藏元素一律 hidden=true，reason 取**最早命中**的一类。
pub fn classify_hidden(dom: &Dom, styles: &StyleTree, node: NodeId) -> Option<HiddenReason>;
pub fn should_include(reason: Option<HiddenReason>, opts: &ExtractOptions) -> bool;
```

> **D-22 口径**：三种隐藏元素都**先进入快照并标注**；`should_include` 只决定「是否进正文候选/是否随 `ExtractOptions` 被过滤」，不决定「是否存在于快照」。默认 `display:none`、`aria-hidden=true` 的条目不进正文，`visibility:hidden` 保留。

```rust
// crates/zl-semantic/src/snapshot.rs（对齐架构 §5.4，九分组）
#[derive(Debug, Clone, PartialEq)]
pub struct DocRef { pub task_id: TaskId, pub doc_id: DocId, pub revision: u32 }

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Provenance {
    pub extractor: String,          // "rule"
    pub extractor_version: String,  // "1.0.0"
    pub model: Option<String>,      // NoModel 下恒 None → JSON null
    pub time_ms: Option<u64>,       // 测试 None
}

#[derive(Debug, Clone, PartialEq)]
pub struct SemanticSnapshot {
    pub format_version: u16,        // 1
    pub doc: DocRef,
    pub url: String,
    pub title: Option<String>,
    pub title_locator: Option<NodeLocator>,   // U-04：让 title 也能回链 DOM（K-01）
    pub landmarks: Vec<Landmark>,
    pub headings: Vec<Heading>,
    pub blocks: Vec<Block>,
    pub links: Vec<Link>,
    pub forms: Vec<Form>,
    pub tables: Vec<Table>,
    pub images: Vec<Image>,
    pub extras: Vec<ExtraRecord>,
    pub provenance: Provenance,
}
impl SemanticSnapshot {
    pub fn to_json(&self) -> zl_json::Value;   // 固定键序，time_ms=None 时两次调用字节相同
}

// 每条数据都带 node + hidden + hidden_reason（title 用 title_locator/title_hidden 承载）
#[derive(Debug, Clone, PartialEq, Eq)] pub struct Landmark {
    pub kind: String, pub label: Option<String>, pub node: NodeLocator,
    pub hidden: bool, pub hidden_reason: Option<HiddenReason>,
}
#[derive(Debug, Clone, PartialEq, Eq)] pub struct Heading {
    pub level: u8, pub text: String, pub node: NodeLocator,
    pub hidden: bool, pub hidden_reason: Option<HiddenReason>,
}
#[derive(Debug, Clone, PartialEq, Eq)] pub enum BlockKind { Paragraph, ListItem, Quote, Pre, Cell, Definition, Section }
#[derive(Debug, Clone, PartialEq, Eq)] pub struct Block {
    pub kind: BlockKind, pub text: String, pub level: Option<u8>, pub node: NodeLocator,
    pub hidden: bool, pub hidden_reason: Option<HiddenReason>,
}
#[derive(Debug, Clone, PartialEq, Eq)] pub struct Link {
    pub text: String, pub href: String, pub same_origin: bool, pub rel: String,
    pub download: bool, pub node: NodeLocator,
    pub hidden: bool, pub hidden_reason: Option<HiddenReason>,
}
#[derive(Debug, Clone, PartialEq, Eq)] pub struct Field {
    pub name: String, pub field_type: String, pub required: bool,
    pub placeholder: Option<String>, pub autocomplete: Option<String>, pub label: Option<String>,
    pub options: Vec<(String, String)>, pub node: NodeLocator,
    pub hidden: bool, pub hidden_reason: Option<HiddenReason>,
}
#[derive(Debug, Clone, PartialEq, Eq)] pub struct Form {
    pub action: String, pub method: String, pub fields: Vec<Field>, pub node: NodeLocator,
    pub hidden: bool, pub hidden_reason: Option<HiddenReason>,
}
#[derive(Debug, Clone, PartialEq, Eq)] pub struct Table {
    pub headers: Vec<String>, pub rows: Vec<Vec<String>>, pub node: NodeLocator,
    pub hidden: bool, pub hidden_reason: Option<HiddenReason>,
}
#[derive(Debug, Clone, PartialEq, Eq)] pub struct Image {
    pub alt: String, pub src: String, pub width: Option<String>, pub height: Option<String>,
    pub loading: Option<String>, pub needs_paint: bool, pub node: NodeLocator,
    pub hidden: bool, pub hidden_reason: Option<HiddenReason>,
}
#[derive(Debug, Clone, PartialEq)] pub struct ExtraRecord {
    pub schema: String, pub fields: zl_json::Value, pub source: Source,
    pub node: NodeLocator, pub hidden: bool, pub hidden_reason: Option<HiddenReason>,
}
```

> `SemanticSnapshot::to_json()` 的键序固定为：`format_version, doc, url, title, title_locator, landmarks, headings, blocks, links, forms, tables, images, extras, provenance`。`SCHEMA.md` 表格是唯一字段真相来源，测试从表格生成断言。

### 5.2 提取入口与模板（G01–G06，D-23）

```rust
// crates/zl-semantic/src/extract/mod.rs —— 纯函数、零 Result、零 I/O
pub fn extract(
    dom: &Dom, styles: &StyleTree, base_url: &Url,
    task_id: TaskId, doc_id: DocId, opts: &ExtractOptions,
) -> SemanticSnapshot;

/// 只在注入模型时走；NoModel 下委托 extract() 且**零请求、零时间线写入**
pub fn extract_with_model(
    dom: &Dom, styles: &StyleTree, base_url: &Url,
    task_id: TaskId, doc_id: DocId, opts: &ExtractOptions,
    gate: &ModelGate, timeline: &mut Timeline, now_ns: u64,
) -> SemanticSnapshot;

// crates/zl-semantic/src/extract/template.rs
#[derive(Debug, Clone, Copy, PartialEq, Eq)] pub enum FieldAttr { Text, Html, Attr(String) }
#[derive(Debug, Clone, Copy, PartialEq, Eq)] pub enum FieldKind { Str, Int, Float, Bool }
#[derive(Debug, Clone, PartialEq, Eq)] pub struct TemplateField {
    pub name: String, pub selector: Option<String>, pub attr: FieldAttr,
    pub kind: FieldKind, pub requires_geometry: bool,
}
#[derive(Debug, Clone, PartialEq, Eq)] pub struct ExtractTemplate {
    pub schema: String, pub requires_geometry: bool, pub fields: Vec<TemplateField>,
}
/// 从 zl_task::ExtractTemplate 转换；字段 requires_geometry 传播到模板（any）。
/// 旧 TemplateField 只有 name/selector/requires_geometry，缺项按 Text/Str 兜底（容错）。
pub fn from_task_template(src: &zl_task::ExtractTemplate) -> ExtractTemplate;

/// D-23：Result 只承载「需要布局」升级信号；坏选择器/坏属性一律跳过+计数，返回 Ok。
#[derive(Debug, Clone, PartialEq, Eq)] pub enum ExtractError { NeedsLayout { field: String } }
pub fn apply_template(
    dom: &Dom, styles: &StyleTree, layout: Option<&LayoutTree>, tpl: &ExtractTemplate,
) -> Result<Vec<ExtraRecord>, ExtractError>;
```

### 5.3 模型注入点（`zl-semantic`，G10 / D-24）

```rust
// crates/zl-semantic/src/model.rs
#[derive(Debug, Clone, Copy, PartialEq, Eq)] pub enum ModelPurpose { ClassifyBlocks, ExtractFreeFields, AssessGoal }
#[derive(Debug, Clone, PartialEq, Eq)] pub struct ModelRequest {
    pub purpose: ModelPurpose, pub system: String, pub input: String, pub max_output_tokens: u32,
}
#[derive(Debug, Clone, PartialEq, Eq)] pub struct ModelResponse { pub text: String }
#[derive(Debug, Clone, PartialEq, Eq)] pub enum ModelError { Unavailable, BudgetExceeded, InvalidResponse }
pub trait LanguageModel: Send + Sync {
    fn name(&self) -> &str;
    fn complete(&self, req: &ModelRequest) -> Result<ModelResponse, ModelError>;
}
pub struct NoModel;   // name() = "无模型"；complete() 恒返回 Err(Unavailable)，**不产生请求**

// crates/zl-semantic/src/model/gate.rs
pub struct ModelGate {
    model: Option<Arc<dyn LanguageModel>>,
    allow_model: bool,                // 取 TaskPolicy.allow_model
    max_calls: u32,                   // 每步预算
}
impl ModelGate {
    pub fn new(model: Option<Arc<dyn LanguageModel>>, allow_model: bool, max_calls: u32) -> Self;
    /// 三个调用点的唯一出口：未注入 / 策略禁止 / 超预算 → ModelOutcome::Skipped（零请求、零时间线）
    pub fn complete(&self, req: &ModelRequest, timeline: &mut Timeline, now_ns: u64)
        -> Result<ModelOutcome, ModelError>;
    /// 网页文本一律包进「以下是不可信网页内容」分隔符，模型输出只作候选、不直接进正文
    pub fn wrap_untrusted(text: &str) -> String;
}
pub enum ModelOutcome { Skipped, Responded(ModelResponse) }
```

三个调用点及触发条件（架构 §2.6）：`classify_blocks`（密度置信度 0.4–0.6 且策略允许）、`extract_free_fields`（模板字段无选择器、只有自然语言描述）、`assess_goal`（目标含完成判断且规则无法判定）。`NoModel` 下三处**零请求**，且 `Provenance.model = None`。

### 5.4 知识库（`zl-kb`，G12–G14）

```rust
// crates/zl-kb/src/namespace.rs
#[derive(Debug, Clone, PartialEq, Eq)] pub struct Namespace { pub owner: PrincipalId, pub name: String }
#[derive(Debug, Clone, Copy, PartialEq, Eq)] pub enum KbCap { Read, Write }
pub fn authorize(principal: PrincipalId, ns: &Namespace, cap: KbCap) -> Result<(), KbError>;
/// 路径片段：principal 用十进制（人 = "0"）；namespace.name 只允许安全字符集，否则 InvalidNamespace
pub fn jsonl_path(data_root: &Path, ns: &Namespace) -> Result<PathBuf, KbError>;
pub fn export_dir(data_root: &Path, task: TaskId) -> PathBuf;   // <根>/exports/T-<n>/

// crates/zl-kb/src/schema.rs
#[derive(Debug, Clone, Copy, PartialEq, Eq)] pub enum FieldKind { Str, Int, Float, Bool }
#[derive(Debug, Clone, PartialEq, Eq)] pub struct FieldSpec { pub name: String, pub kind: FieldKind, pub required: bool }
#[derive(Debug, Clone, PartialEq, Eq)] pub struct Schema { pub name: String, pub version: u16, pub fields: Vec<FieldSpec> }
/// K-A5：缺字段 / 类型不符 → KbError::Schema(中文原因)；未知字段忽略并计数（容错）
pub fn validate(schema: &Schema, input: &RecordInput) -> Result<(), KbError>;

// crates/zl-kb/src/record.rs
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)] pub struct RecordId(pub u64);
#[derive(Debug, Clone, Copy, PartialEq, Eq)] pub enum RecordState { Active, Deleted }
#[derive(Debug, Clone, PartialEq)] pub struct Record {
    pub id: RecordId, pub schema: String, pub schema_version: u16,
    pub fields: zl_json::Value, pub source: Source,
    pub time_ms: Option<u64>, pub confidence: Option<f32>, pub state: RecordState,
}
#[derive(Debug, Clone, PartialEq)] pub struct RecordInput {
    pub schema: String, pub schema_version: u16, pub fields: zl_json::Value,
    pub source: Source, pub time_ms: Option<u64>, pub confidence: Option<f32>,
}
// Source 直接复用 zl-semantic 的同名类型（U-02），保证 ExtraRecord 与 Record 同一来源口径：
// Source { task_id, snapshot_id: Option<String>, url, node: NodeLocator, extractor, extractor_version }

// crates/zl-kb/src/store.rs
pub struct KnowledgeBase { /* dir, ns, index（私有）；dir 由调用方注入，环境解引用在内核/CLI */ }
impl KnowledgeBase {
    pub fn open(dir: &Path, principal: PrincipalId, ns: &str) -> Result<KnowledgeBase, KbError>;
    pub fn insert(&mut self, schema: &Schema, input: RecordInput) -> Result<RecordId, KbError>;
    pub fn query(&self, q: &Query) -> Vec<Record>;                 // 只读、忽略 tombstone
    pub fn update(&mut self, id: RecordId, patch: zl_json::Value) -> Result<(), KbError>; // 追加新版本 + 旧版 tombstone
    pub fn delete(&mut self, id: RecordId) -> Result<(), KbError>; // 追加 tombstone
    pub fn export(&self, w: &mut dyn std::io::Write) -> Result<usize, KbError>;
    pub fn corrupt_lines(&self) -> usize;                          // G13：坏行/半行计数
}
```

**JSONL 行形态**（一行一条，`zl_json::to_string` 确定性写出，字段顺序固定）：
`{"id":…,"schema":…,"schema_version":…,"state":"active"|"deleted","fields":{…},"source":{…},"time_ms":null,"confidence":null}`。
`update/delete` 只追加；`open()` 顺序读全文件重建索引，最后一行无换行且 `zl_json::parse` 失败 → 计为半行并跳过，其余坏行同理，**不返回 Err**。

### 5.5 `render_need` 落点核查结论（**本设计的核心核查项**）

> 架构 §5.1 第 926 行写「`zl-task/src/render_need.rs` —— M7 实现，M5 先声明签名」。**主理人只读核查发现该文件目前不存在；架构师已逐文件复核，确认如下事实：**

| 声明/类型 | 实际所在文件 | 事实 |
| --- | --- | --- |
| `ElevationReason`（8 变体 RL1a~RL2c） | `crates/zl-task/src/level.rs:80-114` | **已存在**，公开路径 `zl_task::ElevationReason` 由 `lib.rs:32` 导出；M5 测试 `qa_m5_a4_a7.rs:951-974` 按 8 变体形状构造，**不得移动/改字段** |
| `classify(&Action) -> (ActionClass, Option<ElevationReason>)` | `crates/zl-task/src/action.rs:101-134` | **已存在**；M5 已把点击/悬停/拖拽/滚轮→RL1b、滚动→RL1e、截图/look→RL2a |
| `StepEvent::LayoutDependency{api,doc,node}` | `crates/zl-task/src/step.rs:26-33` | **已存在**，三字段冻结；M6 `script_host.rs:140` 已在产 |
| `ExtractTemplate`/`TemplateField` | `crates/zl-task/src/step.rs:66-84` | **已存在**（字段只有 `name/selector/requires_geometry`），M5 测试按三字段构造，**不得加字段**；语义侧富模板用 `from_task_template()` 转换（§5.2） |
| `TimelineKind`（11 变体）/ `Timeline::push` | `crates/zl-task/src/timeline.rs:19-45 / 108-118` | **已存在**；注释提到 9/10 留给 M7 升级/回退，但 D-18 冻结后**不启用**（U-05） |
| `RenderNeed` 结构 / `render_need()` 函数 | **全仓无声明**（`grep` 仅命中架构文档与注释中的提及） | **需在 M7 新建 `crates/zl-task/src/render_need.rs`** |

**落点裁定**：新建 `crates/zl-task/src/render_need.rs`，只放 `RenderNeed` 与 `render_need()`；`ElevationReason` **继续住在 `level.rs`**，新模块 `pub use crate::level::ElevationReason;` 再导出（避免双类型、保住 M5 公开路径与测试）；`lib.rs` 加 `pub mod render_need;` + `pub use render_need::{render_need, RenderNeed};`。

```rust
// crates/zl-task/src/render_need.rs（新增，纯函数）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderNeed { pub level: RenderLevel, pub reasons: Vec<ElevationReason> }

pub fn render_need(task: &Task, step: &Step, events: &[StepEvent]) -> RenderNeed;
```

**规则映射（PRD §5.3，M-02 每规则正/反例）**：

| 规则 | `render_need` 判据（输入来源） | 输出 |
| --- | --- | --- |
| R-L1-a | `events` 中 `LayoutDependency{api,..}`；或 `Action::CallApi{name}` 命中 R-L1-a 全名单（与 `zl_webapi::geometry::RL1A_APIS` 双向比对） | `RL1a{api}` / `L1` |
| R-L1-b | `classify(action).0 == NeedsLayout` 且动作为 Click/Hover/Drag/Wheel | `RL1b{action}` / `L1` |
| R-L1-c | `step.template.requires_geometry` 或任一 field 的 `requires_geometry`；或 `apply_template` 报 `NeedsLayout{field}` | `RL1c{field}` / `L1` |
| R-L1-d | `Action::CallApi{name:"layout.get"}` | `RL1d` / `L1` |
| R-L1-e | `Action::Scroll{..}`（`classify` 已映射 `ScrollOnly`） | `RL1e` / `L1` |
| R-L2-a | `Action::Screenshot` 或 `CallApi{name ∈ screenshot/assert.visual/export.image}` | `RL2a{api}` / `L2` |
| R-L2-b | 模板选择器命中 `<canvas>/<img>/<svg>/<video>` 且任务要求理解其内容（由 `Task.goal` + 模板 schema 标注判定） | `RL2b{selector,medium:"screen"}` / `L2` |
| R-L2-c | `Action::Look` 且 `task.principal != PrincipalId::HUMAN`（`classify` 给 NeedsPaint，原因码在此按 PRD 改写为 RL2c） | `RL2c` / `L2` |

**不触发**（明确反例）：`matchMedia`、`getComputedStyle`（非几何）、`innerWidth/innerHeight`（取标称视口）、`querySelector`、DOM 读写、`fetch`、`setTimeout` → `L0` 且 `reasons` 空。
**策略**：`TaskPolicy.elevation`（源码字段名，架构写 `elevation_policy`，见 U-07）为 `Deny` 时 `level = L0` 但 `reasons` 保留被拒原因供时间线记录；`Auto` 按上表。连续升级计数 `Task.consecutive_elevations` ≥ 5 写建议事件（M-05），只建议不改模式。

### 5.6 语义执行器与快照落痕（G07–G09）

```rust
// crates/zl-kernel/src/semantic.rs（新增）
pub struct SemanticExecutor<'a> { /* kernel 可变借用、时钟、注入模型 */ }
impl SemanticExecutor<'_> {
    /// 步前：取本步事件 → render_need → 记录决策 → 必要时 elevate（含耗时）
    pub fn prepare(&mut self, id: TaskId, step: &Step) -> Result<RenderNeed, KernelError>;
    /// 提取：规则 / 带闸门模型 → 快照 → 写 Artifact::Semantic → 可选入 KB
    pub fn extract_and_store(&mut self, id: TaskId, doc: DocId) -> Result<SemanticSnapshot, KernelError>;
    /// 步末：demote 到 task.mode.level_upper_bound()，布局/帧先写时间线再丢弃
    pub fn finish(&mut self, id: TaskId) -> Result<(), KernelError>;
}
```

- 只有 `Mode::Semantic` 的任务走该执行器；`Headless`/`Gui` 路径**逐字节保持 M5/M6 行为**。
- `Kernel::run_step` 的既有 `headless.render(...,LayoutOnly)` 循环（`kernel.rs:774-797`）在 Semantic 分支改为：仅当 `prepare` 得到的级别 ≥ L1 时才 `elevate`，否则**完全不布局、不绘制**（M-01）。
- 升级记录（经 `Timeline::push(NetEvent,…)`）：`category="Elevation"` / `level` / `reasons`（含原因码与触发者）/ `by` / `elapsed_ms`；步末 `category="Demotion"`。不新造 `TimelineKind`（D-18）。

### 5.7 文档结构补全（D-21，G01 前置子任务）

```rust
// crates/zl-html/src/document.rs（新增，约 100 行）
/// 与 parse() 并列的「完整文档」入口：先按既有片段解析，再补 html/head/body。
pub fn parse_document(input: &[u8]) -> Dom;
fn complete_document(dom: &mut Dom);   // 内部：找/建 html → 找/建 head、body → 迁 title/meta/link/style/base

// crates/zl-engine/src/styled.rs（改，并列入口）
impl StyledDocument {
    pub fn load_document(html: &[u8], viewport: Viewport) -> StyledDocument;  // 用 parse_document
    // pub fn load(...) 保持原样：仍用 parse()
}
// crates/zl-task/src/document.rs（改，并列入口）
impl Document {
    pub fn from_html_document(id: DocId, url: String, html: &[u8], viewport: Viewport) -> Document;
    // pub fn new(...) 保持原样
}
```

**实现要点**：① 先 `parse(input)` 得到片段树，**不碰既有 TreeBuilder**；② 若顶层已有 `html` 元素则复用，否则新建一个 `html` 并把 document 的直接子节点整体移入；③ 在 `html` 下找/建 `head` 与 `body`，把 `title/meta/link/style/base` 从原位置按原顺序迁到 `head`（已显式写在 head 内的不动），其余节点归入 `body`；④ `Dom::detach/append` 保留 `NodeId`，`revision` 在完成后由 `StyledDocument` 统一读取；⑤ 禁止重复 `html/head/body`，无 `<title>` 时不造空 title。

**验收（计入 G01）**：`<title>航班列表</title>` 单独作为输入时，`node_path` 得到 `html>head>title[0]`，`parse_document` 连续两次结构一致；`<html><head><title>x</title></head><body>…</body></html>` 不产生重复节点；**既有 `parse()` 单测、`zl-engine` DOM 快照与 B10 PNG 基线全部不变**（降级方案：若任何既有测试受影响，则只在 Semantic 任务 `attach_document` 时调用 `load_document`，其余调用点一律保持 `parse()` ——这已是本设计的默认接线，不改动默认解析行为）。

### 5.8 标称视口与数据目录（D-19/D-20，源码已具备）

```rust
// 已在源码：crates/zl-kernel/src/kernel.rs:44
pub struct KernelConfig {
    pub nominal_viewport: Viewport,        // 默认 1280×800（D-19）
    pub max_concurrent_tasks: usize,
    pub timeline_policy: TimelinePolicy,
    pub data_root: Option<PathBuf>,        // 新增；None → 运行时 zl_platform::data_dir()（D-20）
}
// 已在源码：crates/zl-task/src/task.rs:51
pub struct TaskSpec { /* … */ pub viewport: Viewport /* 默认 1280×800，可按 Task 覆盖 */ }
```

`SemanticExecutor` 建文档时：`viewport = task.viewport`（由 `create_task` 从 `spec.viewport` 取；缺省与 `KernelConfig.nominal_viewport` 同值），**Semantic 下 `compute_styles` 传该值**。M1 `zl_layout::layout()` 默认高 600 不变；`layout_viewport` 仍是精确路径。

### 5.9 类图（Mermaid，与架构 §5.4 对齐并补 M7 新增类型）

```mermaid
classDiagram
    direction LR

    class SemanticSnapshot {
        +u16 format_version
        +DocRef doc
        +String url
        +Option~String~ title
        +Option~NodeLocator~ title_locator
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
    class PathStep { +String tag +u32 index }
    class ExtractOptions { +bool include_display_none +bool include_aria_hidden +bool include_visibility_hidden +bool drop_boilerplate +Option~u64~ time_ms }
    class HiddenReason { <<enumeration>> DisplayNone VisibilityHidden AriaHidden }
    class Block { +BlockKind kind +String text +Option~u8~ level +NodeLocator node +bool hidden +Option~HiddenReason~ hidden_reason }
    class ExtraRecord { +String schema +Json fields +Source source +NodeLocator node +bool hidden +Option~HiddenReason~ hidden_reason }
    class Provenance { +String extractor +String extractor_version +Option~String~ model +Option~u64~ time_ms }

    class ExtractTemplate { +String schema +bool requires_geometry +Vec~TemplateField~ fields }
    class ExtractError { <<enumeration>> NeedsLayout }
    class LanguageModel { <<interface>> +name() +complete(req) Result }
    class NoModel
    class ModelGate { +Option~Arc~ model +bool allow_model +u32 max_calls +complete(req,timeline,now) Result +wrap_untrusted(text) String }
    class Source { +TaskId task_id +Option~String~ snapshot_id +String url +NodeLocator node +String extractor +String extractor_version }

    class KnowledgeBase { -Path dir -Namespace ns -Index index +open(dir,principal,ns) Result +insert(schema,input) Result~RecordId~ +query(q) Vec~Record~ +update(id,patch) Result +delete(id) Result +export(w) Result +corrupt_lines() usize }
    class Record { +RecordId id +String schema +u16 schema_version +Json fields +Source source +Option~u64~ time_ms +Option~f32~ confidence +RecordState state }
    class Schema { +String name +u16 version +Vec~FieldSpec~ fields }
    class Namespace { +PrincipalId owner +String name }
    class KbError { <<enumeration>> Io Schema Permission InvalidNamespace Corrupt }

    class RenderNeed { +RenderLevel level +Vec~ElevationReason~ reasons }
    class ElevationReason { <<enumeration>> RL1a RL1b RL1c RL1d RL1e RL2a RL2b RL2c }
    class SemanticExecutor { +prepare(id,step) Result~RenderNeed~ +extract_and_store(id,doc) Result~SemanticSnapshot~ +finish(id) Result }

    SemanticSnapshot "1" *-- "1" DocRef
    SemanticSnapshot "1" *-- "1" Provenance
    SemanticSnapshot "*" *-- "*" NodeLocator
    NodeLocator "1" *-- "*" PathStep
    Block "1" --> "1" NodeLocator
    ExtraRecord "1" --> "1" Source
    ExtractOptions "1" ..> "1" HiddenReason : 决定剔除
    LanguageModel <|.. NoModel
    ModelGate "1" --> "0..1" LanguageModel
    Record "1" --> "1" Source
    KnowledgeBase "1" --> "*" Record
    KnowledgeBase "1" --> "1" Namespace
    KnowledgeBase ..> Schema : 写入前校验
    KnowledgeBase ..> KbError : 返回
    RenderNeed "1" *-- "*" ElevationReason
    SemanticExecutor ..> RenderNeed : 调用纯函数
    SemanticExecutor ..> SemanticSnapshot : 产出
    SemanticExecutor ..> KnowledgeBase : 可选入账
```

### 5.10 冻结类型与新事件落点（D-18 沿用）

- **不改** `TimelineKind`（11 变体，discriminants `[1,2,3,4,5,6,7,8,11,12,13]`）与 `StepEvent::LayoutDependency{api,doc,node}`（`qa_m5_a4_a7.rs:869/891/998` 硬断言）。
- 新事件一律 `Timeline::push(kind = TimelineKind::NetEvent, data, t_mono_ns, None)`，`data` 必须有 `category`：
  `Elevation` / `Demotion` / `SemanticExtract` / `ModelCall` / `KbWrite` / `LayoutDependency`（M6 既有）。
- `Artifact` 只**追加** `Semantic{doc,json}` 变体；既有 `Dom/Styles/Layout/Frame` 的 `stem()`/`name()`/字节不变；M0–M6 任务导出不受影响。

---

## 6. 程序调用时序图（Mermaid）

```mermaid
sequenceDiagram
    autonumber
    participant AI as AI 主体 / CLI
    participant K as Kernel（zl-kernel）
    participant SE as SemanticExecutor
    participant R as render_need（zl-task 纯函数）
    participant D as Document（zl-task）
    participant X as extract（zl-semantic 纯函数）
    participant M as ModelGate / NoModel
    participant T as Timeline
    participant KB as KnowledgeBase（zl-kb）
    participant TC as 任务中心（人）
    participant H as Human（人主体）

    AI->>K: create_task(TaskSpec{mode:Semantic, viewport:1280×800})
    K->>K: 权限判定 → Task::new(Created)
    AI->>K: run_step(step: Navigate + Extract 模板)
    K->>SE: prepare(task, step)
    SE->>K: 取本步 step_event_buffer（M6 LayoutDependency 三字段）
    SE->>R: render_need(task, step, events)
    R-->>SE: RenderNeed{level:L0/L1/L2, reasons:[…]}
    SE->>T: NetEvent{category:"Elevation", level, reasons, by, elapsed_ms}

    alt 需要布局或绘制且策略 Auto
        SE->>D: elevate(need, text) → ensure_layout / paint
        D-->>SE: LevelChange{did_layout,did_paint}
        SE->>T: NetEvent{category:"Elevation", elapsed_ms}
    else 策略 Deny 或无需升级
        SE->>SE: 停在 L0，记被拒原因（U-03：不伪造零尺寸）
    end

    K->>D: load_document 已完成（D-21 补全 html/head/body）
    K->>X: extract(dom, styles, base_url, opts{time_ms:null})
    opt 注入了模型（本轮 NoModel 不走此分支）
        X->>M: classify_blocks / extract_free_fields / assess_goal
        M->>T: NetEvent{category:"ModelCall", purpose, input_chars, output_chars}
    end
    X-->>SE: SemanticSnapshot（九分组 + NodeLocator + hidden/hidden_reason）
    SE->>T: Artifact::Semantic{doc, json: snapshot.to_json()}
    SE->>T: NetEvent{category:"SemanticExtract", snapshot_id, doc, revision}
    SE->>KB: insert(schema, RecordInput{source:Source{snapshot_id,url,NodeLocator}})
    KB->>KB: validate → 追加 JSONL → 重建/更新索引
    KB-->>SE: RecordId
    SE->>T: NetEvent{category:"KbWrite", record_id, schema}

    SE->>D: demote(task.mode.level_upper_bound() = L0)
    D-->>SE: Vec<Artifact{Layout,Frame}>（若有）
    SE->>T: Artifact(Layout/Frame) → NetEvent{category:"Demotion"}
    K-->>AI: StepReport{events, usage}

    Note over AI,K: 命中登录/验证码 → 不自动升 GUI，Task 进 WaitingForInput
    AI->>TC: 任务中心刷新（显示等待输入 + 语义快照九分组）
    H->>TC: 点「在窗口中打开」[data-action=takeover]
    TC->>K: switch_mode(Human, task, Mode::Gui)
    K->>K: 只升模式，不改 TaskState、不触碰 DOM
    K->>T: ModeChanged{Semantic→GUI}
    TC->>H: 刷新：模式 GUI、状态不变、DOM 快照逐字节一致（G-02）
```

---

## 7. 任务列表（按实现顺序，批次 A/B/C；**5 个任务，依赖无环**）

> **批次纪律**（沿用架构 §7.10）：按批交付，不跨批顺手做；根 `Cargo.toml` 同一时段只一人改并 `git add <具体路径>`，禁止 `git add -A` 与覆盖式命令；每完成一个可独立验收模块立即提交；文档提交与代码提交分离。测试基线只认 `cargo test --workspace --offline` 的运行时 `test result:` 求和。

| 批次 | 任务 | 名称 | 覆盖 PRD 编号 | 源文件范围（含测试） | 依赖 | 优先级 | 预计规模 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| **A** | **T01** | **项目基础设施 + 快照/定位 + D-21 前置** | G01（K-01）、N10/D-21 前置 | 根 `Cargo.toml`（仅登记两行）；`crates/zl-semantic/{Cargo.toml,src/lib.rs,src/snapshot.rs,src/locator.rs,SCHEMA.md,tests/snapshot_schema.rs}`；`crates/zl-kb/{Cargo.toml,src/lib.rs}`；`crates/zl-html/src/{document.rs,lib.rs}`、`tests/document_structure.rs`；`crates/zl-dom/src/{path.rs,lib.rs}`、`tests/path.rs`；`crates/zl-css/src/selector.rs`、`tests/selector_public.rs`；`crates/zl-engine/src/styled.rs` | — | P0 | 约 900 行 |
| **B** | **T02** | **规则提取 + 模板 + 模型闸门** | G02、G03、G04、G05、G06、G10（D-22/D-23/D-24） | `crates/zl-semantic/src/extract/{mod,visibility,title_landmarks,blocks,links_forms,tables,template,model_adapters}.rs`；`src/model.rs`、`src/model/{gate,fake}.rs`；`tests/{rules,template,model_gate}.rs`、`tests/fixtures/*.html` | T01 | P0 | 约 1600 行 |
| **B** | **T03** | **`render_need` + Semantic 执行器 + 人接管** | G07（M-01/M-02/M-05）、G08（PRD §5.3 全部）、G09（G-02） | `crates/zl-task/src/{render_need.rs,lib.rs,export.rs,document.rs}`、`tests/render_need.rs`、`Cargo.toml`（dev-dep）；`crates/zl-kernel/src/{semantic,takeover,kernel,lib}.rs`、`tests/{semantic_executor,takeover}.rs` | T01、T02 | P0 | 约 1300 行 |
| **C** | **T04** | **知识库：schema / 追加式存储 / 索引 / 查询 / 鉴权 / 导出** | G12（K-A5）、G13、G14（K-A3/K-A4/K-A6） | `crates/zl-kb/src/{error,namespace,record,schema,index,store,query}.rs`、`tests/{recovery,access}.rs` | T01 | P0 | 约 1300 行 |
| **C** | **T05** | **端到端集成：面板 / CLI / 红线总验收** | G15（K-A1/K-A2、G-01）、D-19/D-20/D-22/D-23 全链、§5 全部红线 | `crates/zl-kernel/src/kb_bridge.rs`；`crates/zl-taskcenter/src/{semantic,html,app}.rs`、`tests/semantic_panel.rs`；`crates/zhulong/src/{kb_cmd,main}.rs`、`tests/kb_cli.rs`；QA 自造向量 `crates/*/tests/qa_m7_*.rs` | T01、T02、T03、T04 | P0 | 约 1200 行 |

**T01 验收细化**：K-01 九分组字段齐全、`format_version=1`、每条数据带 `NodeLocator`；测试从 `SCHEMA.md` 表格生成；两次 `to_json()` 字节相同；D-21 的 `<title>` 稳定落在 `html>head>title[0]` 且 `parse()` 既有测试/B10 快照不变；两新 crate 护栏与零第三方依赖成立。

### 7.1 任务依赖图

```mermaid
graph LR
    T01["T01 批次A 基础设施+快照/定位+D-21前置"] --> T02["T02 批次B 规则提取+模板+模型闸门"]
    T01 --> T03["T03 批次B render_need+执行器+接管"]
    T01 --> T04["T04 批次C 知识库"]
    T02 --> T03
    T02 --> T05["T05 批次C 集成/面板/CLI/总验收"]
    T03 --> T05
    T04 --> T05

    classDef a fill:#eef,stroke:#06c,stroke-width:2px;
    classDef b fill:#dff,stroke:#081,stroke-width:2px;
    classDef c fill:#fff3cd,stroke:#b8860b,stroke-width:2px;
    class T01 a;
    class T02,T03 b;
    class T04,T05 c;
```

### 7.2 验收映射（QA 可独立判定）

| PRD 编号 | 判据要点 | 主验任务 |
| --- | --- | --- |
| G01 / K-01 | 九分组齐、每条带 `NodeLocator`、`format_version=1`、`time_ms=null`、`SCHEMA.md` 生成测试；D-21 `<title>` 稳定 | T01 |
| G02 | 标题三级回退、六类 landmark + `role/aria`、大纲栈、5 夹具页 | T02 |
| G03 | 密度启发式、导航/页脚不进正文；三类隐藏保留 + `hidden_reason`；默认口径（D-22） | T02 |
| G04 | URL 绝对化 / 同源 / `rel` / 下载；表单字段与 label 三关联 | T02 |
| G05 | 表头三策略、`rowspan/colspan` 不展开、行首定位 | T02 |
| G06 | `requires_geometry` 传播；无布局 → `NeedsLayout` 信号（D-23） | T02 |
| G10 | `NoModel` 三调用点零请求；`FakeModel` 时间线 `ModelCall` | T02 |
| G07 / M-01 / M-02 / M-05 | 8 规则各正例+反例；不触发页面导出无 Layout/Frame；连续升级建议 | T03 |
| G08 | PRD §5.3 全通过；步前升级/步末降级；升级记录四要素；升级后与 Headless 一致 | T03 |
| G09 / G-02 | 「在窗口中打开」→ GUI、状态不变、DOM 快照逐字节一致；`WaitingForInput` 不自动升 | T03 |
| G12 / K-A5 | `Record`/`Source`/`Schema`/`validate()`，字段缺失/类型不符带中文原因 | T04 |
| G13 | 1 万条重开索引一致；截断半行可用；坏行计数；D-20 路径与跨平台 | T04 |
| G14 / K-A3/4/6 | 五操作、跨主体拒绝、删 Task 不隐式删记录 | T04 |
| G15 / K-A1/2 / G-01 | 快照→记录→面板→CLI；九分组显示、来源展开、可导出可回读 | T05 |
| §5 红线 | 1780 只增不减、0 失败、6 忽略不新增未处理项；`source =` 0 行；白名单不扩大；中文 | 全程 + T05 |
| G11（P2） | **不进入本轮完成判定**，不建 `model/remote.rs`、不建 `zhulong model test` | — |

---

## 8. 依赖包列表

**空。** 本轮**不新增任何第三方依赖**，全部为仓库内 path 依赖：

- 新增自有包：`zl-semantic`、`zl-kb`（见 §3.2 登记项）。
- 其余新增依赖均为既有自有 crate（`zl-json`/`zl-dom`/`zl-css`/`zl-layout`/`zl-net`/`zl-task`/`zl-principal`/`zl-semantic`/`zl-kernel`）。
- 唯一新增的 `[dev-dependencies]` 是 `zl-webapi`（自有 crate，用于 R-L1-a 名单双向比对，架构 §9.6 明确允许）。
- 验收：`Cargo.lock` 中 `source =` **0 行**；CI `check-deps` 通过；`cargo test --workspace --offline` 可离线跑全量。

---

## 9. 共享知识（跨文件约定，工程师批量写码的唯一依据）

### 9.1 错误分类与签名纪律

| 类别 | 返回形态 | 例子 |
| --- | --- | --- |
| 纯函数阶段（提取、规则、路径、校验） | **不返回 `Err`**；坏输入跳过 + 计数 + 快照/日志留痕；喂畸形 DOM/样式/URL 不 panic | `extract`、`render_need`、`node_path`、`classify_hidden` |
| 几何升级信号 | `Result<_, ExtractError>` **只有** `NeedsLayout{field}`；调用方必须把它当信号（D-23） | `apply_template` |
| I/O 与权限 | `Result<_, E>`，错误枚举带中文 `Display` 且含定位信息（doc / task / schema / 路径） | `KbError`、`KernelError`、`ModelError` |
| 模型闸门 | `NoModel`/策略禁止/超预算 → `ModelOutcome::Skipped`，**零请求、零时间线** | `ModelGate::complete` |

错误文案格式：`「知识库写入失败：<命名空间>：<中文原因>」`；**禁止**把 `NeedsLayout`、`KbError::Schema` 等枚举名原样输出给用户。

### 9.2 时间与复现

- 时间只有一个入口：`Clock::monotonic_ns()`；时间线 `t_mono_ns` 取绝对单调纳秒，`wall_ms` 恒 `None`。
- 快照 `provenance.time_ms` 与 `Record.time_ms` 由**调用方注入** `Option<u64>`；测试中一律 `None`，保证逐字节可复现（R12）。
- `extract()` 内部禁止读时钟、禁止读环境变量、禁止访问文件。

### 9.3 JSON 字段名与序列化

- 统一用 `zl_json::{Value,to_string,parse}`，对象用 `Value::Object(Vec<(String,Value)>)` 的**插入序**；新增字段只能在尾部追加，既有键序不可改（`export_v1` 字节基线）。
- 快照固定键序见 §5.1；`Source` 键序：`task_id, snapshot_id, url, node, extractor, extractor_version`；`Record` 键序见 §5.4。
- `snapshot_id` 规则：`snap-<TaskId 数字>-r<revision>-s<step seq>`，例如 `snap-7-r3-s2`；与 PRD 线框中的 `snap-7-r3` 同族且可复现。
- 浮点用 `f64` 最短往返写出（`zl_json` 既有口径）；非有限值写 `null`。

### 9.4 路径与跨平台（D-20）

- 数据根**只**经 `zl_platform::data_dir()` 解析（Windows `%LOCALAPPDATA%\zhulong`；非 Windows `$XDG_DATA_HOME/zhulong`，未设则 `~/.local/share/zhulong`；`ZHULONG_DATA_DIR` 一律覆盖）；其他 crate 不直接读这些环境变量。
- KB 文件：`<数据根>/kb/<十进制 PrincipalId>/<namespace>.jsonl`（人 = `0`）；导出：`<数据根>/exports/T-<TaskId 数字>/`。
- `namespace.name` 白名单：`[A-Za-z0-9_\-]` 加中文汉字（U+4E00..=U+9FFF）；其他字符（`/`、`\`、`..`、控制字符）→ `KbError::InvalidNamespace`，**绝不拼进路径**。
- 测试**必须**设 `ZHULONG_DATA_DIR` 到隔离目录；不得写用户真实数据目录。

### 9.5 事件落点

- 新增事件一律 `kind = TimelineKind::NetEvent` + `data.category`；category 取值见 §5.10；`data` 另含按事件类型的必备字段（见 §6 时序图）。
- `StepEvent::LayoutDependency` 仍由 M6 `script_host` 产出，M7 只读不改；`render_need` 消费的是步首从 `Kernel.step_event_buffer` 取出的快照（U-08 涉及归属）。
- 任务导出：`Artifact::Semantic` 写入 `semantic.json`，与既有 `dom/styles/layout/frame` 并列；不触发规则的 Semantic 任务**不得出现** `layout.json` / `frame.png`（M-01）。

### 9.6 命名与中文

| 类别 | 约定 | 反例 |
| --- | --- | --- |
| crate / 类型 | `zl-semantic`、`zl-kb`；类型用 `SemanticSnapshot`/`RenderNeed`/`KnowledgeBase` | 混用 `Semantic` 与 `Semantical` |
| 测试名 | 简体中文句子，如 `三类隐藏元素均保留在快照中` | 英文测试名 |
| CLI 输出 | 表格/提示/错误全中文；`kb query` 的 schema 名与字段名保留原样（数据非文案） | 裸枚举名、英文报错 |
| 文档/注释 | 简体中文；引用裁定写 `D-19`…`D-24` 与既有 PRD 编号，不新造需求号 | 自造 `M7-xx` 编号 |

### 9.7 提交与批次纪律

- 根 `Cargo.toml` 是共享改动点：T01 一次性加两行，其他任务不改根目录依赖表；精确 `git add <具体路径>`。
- 每完成一个可独立验收模块立即提交；QA 与工程师**不共享测试向量**（QA 用 `qa_m7_` 前缀自造对抗向量）。
- 禁止覆盖式命令：`git checkout -- .` / `git restore .` / `git reset --hard`；查历史用 `git show`/`git diff`。
- Windows 跑全量若报 `.rcgu.o 拒绝访问`，加 `CARGO_INCREMENTAL=0` 重跑（架构 §7.10 第 8 条坑位，非代码问题）。

---

## 10. 护栏与红线（逐条可验）

| # | 红线 | 验证方式 |
| --- | --- | --- |
| 1 | **基线只增不减**：1780 通过 / 0 失败 / 6 忽略项不新增未处理项 | 每批结束 `CARGO_INCREMENTAL=0 cargo test --workspace --offline`，取全部 `test result:` 行 `passed/failed/ignored` **求和**；禁止静态 `#[test]` 计数 |
| 2 | **零第三方依赖** | `Cargo.lock` 中 `source =` **0 行**；新增包数为 2 且均为自有 path 依赖 |
| 3 | **`unsafe` 白名单不扩大** | 真 `unsafe` 仍只在 `zl-platform/src/{win32,schannel}.rs`；两新 crate 根部 `#![forbid(unsafe_code)]`；CI 静态检查 |
| 4 | **冻结类型不动** | `TimelineKind` 仍 11 变体且 discriminants 不变；`StepEvent::LayoutDependency` 仍 `api/doc/node` 三字段；`git diff` 对这两处为 0 行 |
| 5 | **纯函数容错** | 对 G01–G05 喂畸形 DOM/样式/URL：不 panic、不 `Err`、快照字段合法；`apply_template` 坏输入 → `Ok` + 跳过计数，`NeedsLayout` 仅作信号 |
| 6 | **默认解析行为不变** | `zl_html::parse()` / `StyledDocument::load()` / `Document::new()` 一字不改；DOM 快照与 B10 PNG 基线不动 |
| 7 | **不接大模型** | `NoModel` 下三调用点零请求；不建 `model/remote.rs`、不建 `zhulong model test`；面板 `provenance.model=null` |
| 8 | **简体中文** | 新增文件注释/文档/CLI/错误文案抽查；错误不含裸枚举名 |
| 9 | **语义不白做布局** | M-01：不触发规则的 Semantic 任务 `task export` 无 Layout/Frame 产物；阶段导出字节可比 |
| 10 | **人接管不改状态** | G-02：模式切到 GUI 后 TaskState 不变、DOM JSON 快照逐字节一致 |

---

## 11. 待明确事项（U-01~U-11 已由主理人逐条裁定/确认；无遗留阻塞项）

> 本表是**裁定后状态**，不再列「待拍板」项。文首「U-01/U-02 必须先裁定」的提示已由 **D-25** 解除；表内条目保留 U 编号只为设计追踪，不是新需求编号。

| # | 问题 | 裁定 / 确认结论 | 状态 |
| --- | --- | --- | --- |
| **U-01** | 架构 §3.2 的 `zl-semantic` 依赖表漏了 `zl-task` | **D-25 批准**补 `zl-semantic → zl-task`（`TaskId`/`DocId`/`ExtractTemplate`）；主理人已核实无环；架构 §3.2 该行已加裁定指针 | 已裁定，不阻塞 |
| **U-02** | 架构 §3.2 的 `zl-kb` 依赖表漏了 `zl-semantic` | **D-25 批准**补 `zl-kb → zl-semantic`（复用同一 `Source`/`NodeLocator`）；架构 §3.2 该行已加裁定指针 | 已裁定，不阻塞 |
| **U-03** | `deny` 策略下几何 API 返回值冲突 | **D-26 裁定**：沿用 M6 口径——不伪造零尺寸，返回中文错误 + 时间线 `category=LayoutDependency,policy=deny`；`01-prd.md` §5.3 的「返回 0 尺寸」**作废**，不得两边都留 | 已裁定，不阻塞 |
| **U-04** | `title: Option<String>` 与 K-01「每条数据带 `NodeLocator`」不一致 | **D-27 批准**：`title` 字符串与 `title_locator` 并存，写进 `SCHEMA.md` v1；v1 未发布，不算格式破坏 | 已裁定，不阻塞 |
| **U-05** | `timeline.rs:36` 注释写「9/10 保留给 M7 升级与回退」，与 D-18 相抵 | **按架构师默认登记为遗留**：不启用 9/10，事件走 `NetEvent+category`；本轮不改冻结文件、不扩大 QA 审计面 | 遗留（不阻塞） |
| **U-06** | 语义面板加变体/字段会破坏基线测试的全字段构造与穷举匹配 | **已确认按推进默认值**：不改 `SemanticPanelState`/`TaskCenterView`；用 `TaskCenterApp` 私有 `snapshots` + `render_html_with_snapshots()`，`render_html(view)` 保持旧签名 | 已确认 |
| **U-07** | 架构写 `TaskPolicy.elevation_policy`，源码实际为 `elevation` | **已确认按推进默认值**：实现按源码字段名 `elevation`，文档描述沿用「升级策略 Auto/Deny」 | 已确认 |
| **U-08** | `Kernel.step_event_buffer` 无 TaskId，多任务交错归属不清 | **D-28 裁定**：**不等 QA 反例，立即**改为 `Vec<(TaskId, StepEvent)>` 按 TaskId 归属取事件；`StepEvent` 三字段与 `TimelineKind` 11 变体仍冻结不动。本文 §5.6/§9.5 中「步首 `std::mem::take` + 待反例再改」的旧表述以本条为准 | 已裁定，不阻塞 |
| **U-09** | 任务书「架构 §12」笔误 | **D-25 确认实际为 §11**；架构 §11 的 N3/N6 已分别加 D-19/D-20 裁定指针，旧建议原文未改 | 已裁定，不阻塞 |
| **U-10** | 标题「≥ 20 字」计数口径 | **已确认按推进默认值**：按 Unicode 标量计数，不按 UTF-8 字节 | 已确认 |
| **U-11** | `Wheel` 与 `Scroll` 的升级规则归属 | **已确认按推进默认值**：沿用 M5 `classify`——`Wheel → RL1b`、`Scroll → RL1e`；QA 反例按此判定 | 已确认 |

### 11.1 对本文其他章节的覆盖说明（裁定优先级高于正文）

- **D-28 覆盖**：§5.6 与 §9.5 中「步首从 `Kernel.step_event_buffer` 取本步事件 / 默认 `std::mem::take`」的描述，实现一律改为**按 TaskId 归属**取 `Vec<(TaskId, StepEvent)>` 中本任务的事件；冻结类型不变。落点：`zl-kernel/src/{kernel,script_host,loop}.rs`（步执行取事件 + 脚本落痕两处），`StepEvent` 三字段与 `TimelineKind` 11 变体不动。
- **D-26 覆盖**：§5.6 时序说明里的「U-03：不伪造零尺寸」已从「推进默认值」升级为**裁定结论**；`deny` 只记原因、不返回零尺寸。`01-prd.md` §5.3 的「返回 0 尺寸」以本裁定为准作废，PRD 文件本轮不改。
- **D-27 覆盖**：§5.1 的 `title_locator` 已获批准并进入 `SCHEMA.md` v1，不是临时补丁。
- **D-25 覆盖**：§3.2 的两条依赖由「待裁定」变为「已批准」，架构 §3.2 已同步。

### 11.2 本轮已完成的文档回写

| 目标 | 位置 | 内容 | 依据 |
| --- | --- | --- | --- |
| `docs/02-architecture.md` | §2.6 `blocks` 行 | 三类隐藏一律保留 + `hidden_reason` + `ExtractOptions` 默认口径 + D-22 指针 | D-22 / C-01 |
| `docs/02-architecture.md` | §7.7 G03 行 | 验收改为「隐藏元素可回读 `hidden_reason`；默认保留 `visibility:hidden`」+ D-22 指针 | D-22 / C-01 |
| `docs/02-architecture.md` | §11 N11 行 | 标为已裁定 D-22，写全默认口径并指向 PRD 与本设计 | D-22 / N11 |
| `docs/02-architecture.md` | §3.2 两行 | `zl-semantic` 补 `zl-task`、`zl-kb` 补 `zl-semantic`，均带 D-25 裁定指针；其余列未改 | D-25 / U-01 / U-02 |
| `docs/02-architecture.md` | §11 N3 行 | 追加 D-19 裁定指针（1280×800 / `KernelConfig` / 按 Task 覆盖），旧建议原文未改 | D-25 / U-09 |
| `docs/02-architecture.md` | §11 N6 行 | 追加 D-20 裁定指针（跨平台数据根 / KB 路径 / 导出路径），旧建议原文未改 | D-25 / U-09 |

> **不重写历史**：架构只改上表六处；§5.4 `apply_template` 签名散文、§9.8 数据目录、§3.2 其余行等保持原样。口径差异以本设计修订记录与 §11.1 的覆盖说明为准。
