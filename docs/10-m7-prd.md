# 烛龙浏览器 M7「语义」增量 PRD

| 项目 | 内容 |
| --- | --- |
| 文档版本 | v1.1（2026-12-03；按主理人裁定 D-19~D-24 回写） |
| 作者 | 许清楚（产品经理） |
| 文档性质 | **增量 PRD**。上位文档为 `docs/01-prd.md`（PRD v1.0）与 `docs/02-architecture.md`（架构 v1.3）。本文件**不重写**上位文档，只写 M7 相对 M6 基线的增量：目标、范围、需求池、可验收判据、界面形态、冲突与待确认问题。 |
| 语言 | 简体中文（文档、注释、CLI 输出一律简体中文） |
| 编程语言 | **Rust**，沿用现有 workspace 与分层约定；前端技术栈不适用（任务中心语义面板用内核自身引擎渲染、由 Rust 控制器生成 HTML）。 |
| 项目名（snake_case） | `zhulong_m7_semantic` |
| 代码基线 | M0–M6 全部完成并结项；HEAD `42c3697`，工作区干净；基线 **1780 通过 / 0 失败 / 6 忽略**（`cargo test --workspace --offline` 运行时实测口径，见 `docs/03-progress.md`）；23 个自有 crate、**零第三方依赖**（`Cargo.lock` 中 `source =` 0 行）；核心 crate 一律 `#![forbid(unsafe_code)]`。 |
| 规格真相来源 | 架构 **§2.6**（AI 语义引擎首版，不接大模型）、**§5.4**（语义与知识库接口）、**§7.7**（G01–G15 任务表）；`01-prd.md` **§5.3 / §5.4 / §6.2 / §7.1 / §9**。本 PRD 的验收编号**全部沿用这些既有编号**，不新造。 |
| 追溯编号 | 需求池以架构 §7.7 的 **G01–G15** 为骨架，逐条映射到 P0/P1/P2；验收判据引用 **K-01、K-A1~A6、M-01/M-02/M-03/M-05、G-01/G-02、PRD §5.3 / §5.4** 等既有编号。 |
| 阅读对象 | 主理人、架构师（高见远）、工程师、QA |
| 裁定追记 | **D-19**（N3 标称视口）、**D-20**（N6 数据目录，含跨平台）、**D-21**（N10 / C-03 的 `zl-html` 补全作为 G01 前置子任务）、**D-22**（N11 / C-01 可见性口径）、**D-23**（C-02 `NeedsLayout` 定性）、**D-24**（G10 由 P1 提为 P0）已由主理人裁定并回写本版；C-04 / C-05 / C-06 维持原处理。 |

### 约定标记

- **必须 / 应当 / 可以**分别对应验收上的 **强制 / 目标 / 可选**。
- 「可验收判据」只允许出现 QA 可独立判定的事实（可执行断言、可比较的字节、可观测状态）。「支持」「完善」「优化」一类不可测表述不得作为验收条件。
- 规格冲突优先级：**用户裁定 > 类型定义 > 验收表 > 散文描述**。本轮裁定见第 7 节（N3 / N6 / N10 / N11）与第 6 节（C-01 / C-02 / C-03），均已裁定或确认。
- 引用代码/文档事实处标注来源章节；**没有实测依据的性能数字一律不写**。

---

## 1. M7 产品目标与范围

### 1.1 一句话交付

**从「烛龙能跑任务、但没有语义」变成「烛龙能不布置就读懂页面，并把读到的东西存成可追溯、可查询、可被人接管的知识」。**

### 1.2 基线事实（决定本轮边界）

- M6 已交付脚本**通路**（进程隔离 / 自研 IPC / `ScriptEngine` trait / 诚实桩 / Web API 绑定骨架），但**不执行真实 JavaScript**（引擎本体 M6-19，P2，待用户批准依赖）。来源：`03-progress.md`「M6 脚本骨架落地实测」。
- M6-08 已在内核留下带原因码 `R-L1-a` 的 `LayoutDependency` 事件，这正是 M7 `render_need` 规则引擎的**可信输入**，M7 不需要改绑定层。来源：架构 §7.7 G08 依赖 F13、`03-progress.md`。
- M5 已冻结 `TimelineKind` 11 变体与三字段 `StepEvent::LayoutDependency`（裁定 D-18）。M7 的语义/模型事件**必须**经既有 `Timeline::push(NetEvent, data.category=...)` 通道承载，不得改这两个类型。

### 1.3 产品目标（3 个，正交）

| # | 目标 | 衡量方式 |
| --- | --- | --- |
| **MG1** | **语义直达且可回溯**：Semantic 模式默认跳过布局与绘制，直接产出结构化语义快照；快照每一条数据都能定位回 DOM 节点 | ① 不触发 PRD §5.3 任何规则的页面，阶段导出中**没有布局树与帧位图**（M-01）；② `SemanticSnapshot` v1 九个分组字段齐全、每条数据带 `NodeLocator{doc,node,revision,path}`（K-01）；③ 测试从 `SCHEMA.md` 表格生成并校验结构一致 |
| **MG2** | **知识可查可溯**：语义结果以带来源的记录落入按主体命名空间隔离的知识库，可持久查询与导出，每条记录可回溯到快照与节点 | ① 五种操作（插入 / 条件查询 / 更新 / 删除 / 全量导出）齐备（K-A3）；② 跨主体读写被拒（K-A4）；③ 字段缺失或类型不符被拒并给出原因（K-A5）；④ 每条记录可回溯到产生它的快照与 DOM 节点（K-A2）；⑤ 删 Task 不隐式删记录（K-A6） |
| **MG3** | **人可接管**：需要视觉或人工输入时按规则临时升级，人可经任务中心把 Semantic 任务切到 GUI 继续操作，且状态不变 | ① PRD §5.3 每条升级规则有正例与反例（M-02）；② 升级记录含级别 / 原因码 / 触发者 / 耗时（G08）；③ 接管后模式为 GUI、状态不变、DOM 快照逐字节一致（G-02、PRD §5.4） |

> **为什么这三个目标正交**：MG1 管「产出」，MG2 管「沉淀」，MG3 管「人在回路」。任一目标单独达成都不构成 M7 的完整价值——能提取但不能沉淀，等于每次重读网页；能沉淀但不能回溯，等于不可信；能自动跑但人接不了管，等于遇到登录/验证码就卡死。

### 1.4 M7 内交付（明确清单）

| 交付物 | 载体 | 架构编号 |
| --- | --- | --- |
| 快照 v1、`NodeLocator`、路径互转、`to_json()` | `zl-semantic` | G01（含裁定 D-21 的 `zl-html` 补全前置子任务，不新造编号） |
| 标题 / landmark / 大纲 / 正文块 / 链接 / 表单 / 图片 / 表格 规则提取 | `zl-semantic` | G02–G05 |
| 模板提取与 `requires_geometry` 传播 | `zl-semantic` | G06 |
| `render_need` 规则引擎（R-L1-a~e / R-L2-a~c） | `zl-task` | G07（对应 M-01 / M-02） |
| Semantic 执行器（步前升级 → 执行 → 步末降级）、人机接管 | `zl-kernel` | G08 G09 |
| `LanguageModel` trait + `NoModel` 默认 + `ModelGate` 闸门 | `zl-semantic` | G10（P0，裁定 D-24 由 P1 提升） |
| 知识库记录 / schema / 追加式存储 / 索引 / 查询 / 鉴权 / 导出 | `zl-kb` | G12 G13 G14 |
| 语义结果入面板与知识库、`zhulong kb query/export` | `zl-kernel` / `zl-taskcenter` / `zhulong` | G15 |

### 1.5 M7 内**不**交付

见第 8 节「范围边界」。要点：不接真实大模型、不引入任何第三方依赖、不做 WASM 提取器（M8）、不做远端节点（M9）、不改 M5 冻结的时间线类型。

---

## 2. 用户故事

> 覆盖 **人 / AI / 程序** 三类主体，每类 3 条，均可验收。故事序号 `US1–US9` 为本 PRD 内部编号，不是规格编号。

### 2.1 人（Human）

| # | 故事 | 可验收判据 |
| --- | --- | --- |
| US1 | 作为分析员，我在任务中心打开一个 Semantic 任务，就能按 schema 分组读到标题、landmark、正文、链接、表格等要点，**不必布置**，并点开任意一条的来源节点核对原文。 | 任务中心显示最新快照全部九个分组（G-01 语义面板 / G15）；每条可展开到 `Source{task_id, snapshot_id, url, NodeLocator}`（K-A2）。 |
| US2 | 作为任务 owner，当 AI 的 Semantic 任务因登录或验证码进入 `WaitingForInput` 时，我在任务中心点「在窗口中打开」接管，任务切到 GUI 但状态与 DOM 不变，我能继续操作。 | 接管后模式为 GUI、状态不变、DOM 快照逐字节一致（G-02、PRD §5.4）；等待输入时**不自动**升级到 GUI（PRD §5.3）。 |
| US3 | 作为 QA，我用 `zhulong kb query/export` 核对一条结论来自哪个页面、哪个快照、哪个节点，并确认别人不能读我的命名空间。 | 查询返回记录含来源与节点定位（K-A2）；跨主体读写被拒（K-A4）；导出为可读 JSON Lines（K-A3）。 |

### 2.2 AI（AI agent）

| # | 故事 | 可验收判据 |
| --- | --- | --- |
| US4 | 作为 AI agent，我提交一个读取航班价格页的 Semantic 任务，不布置就拿到结构化快照，并把结果存进自己的命名空间供后续任务查询，而不是塞进上下文。 | 快照九分组齐全且带节点定位（K-01）；不触发规则的页面阶段导出无布局/帧（M-01）；可插入并查询记录（K-A3）。 |
| US5 | 作为 AI agent，当我的任务命中「只有绘制后才有内容」的 `<canvas>` 或需要视觉断言时，内核按规则临时升到 L2、步末自动降级，升级原因可回读；我不会因此停摆。 | PRD §5.3 每条规则正例 + 反例（M-02）；升级记录含级别 / 原因码 / 触发者 / 耗时（G08）；步末降级判定生效（G07）。 |
| US6 | 作为 AI agent，我在**不接任何大模型**的前提下就能拿到规则提取的语义；模型注入点是确定性的，将来接模型不必改提取链路。 | `NoModel` 默认下三处模型调用点（classify_blocks / extract_free_fields / assess_goal）**不产生请求**（架构 §2.6、G10）。 |

### 2.3 程序（Program）

| # | 故事 | 可验收判据 |
| --- | --- | --- |
| US7 | 作为自动化程序，我用同一套知识库接口把每天巡检结果按 schema 追加进同一实体表，字段不合规当场被拒并告诉我原因。 | 五种操作齐备（K-A3）；字段缺失/类型不符被拒并给出原因（K-A5）；追加式存储下重开索引一致、截断半行仍可用（G13 验收）。 |
| US8 | 作为自动化程序，我把带几何字段的提取模板挂到任务上；在无布局的 Semantic 步里它明确返回「需要布局」信号，由规则引擎决定是否升级，而不是悄悄给我零尺寸。 | 带几何字段的模板在无布局时返回 `ExtractError::NeedsLayout`（G06 验收），该信号驱动 R-L1-c（PRD §5.3）。 |
| US9 | 作为测试程序，我用 `zhulong model test` 对**本地 mock 服务器**打一次调用，确认远端客户端接线与 `ModelCall` 时间线留痕，而全过程不接触真实大模型。 | 对本地 mock 完成一次调用（G11 验收）；`FakeModel` 下时间线含 `ModelCall{purpose,input_chars,output_chars}`（G10 验收）。 |

---

## 3. 需求池（P0 / P1 / P2）

> **P0** = M7 必做：形成「提取 → 快照 → 知识库 → 面板/人接管」的最小闭环（不接大模型、不依赖布局即可跑通），另含裁定 D-24 由 P1 提为 P0 的 G10（「不接大模型但注入点确定」承诺的载体）。
> **P1** = 本里程碑应做、可延到 M7 收尾（本轮 **0 条**）；**P2** = 延后项，**不在本轮完成判定内**。
> 每条给出用户可见价值与 QA 可独立判定的验收判据；架构追溯列为 §7.7 原编号。

### 3.1 P0 —— 必做闭环（14 条）

| 编号 | 优先级 | 用户可见价值 | 可验收判据（引用既有编号） | 架构追溯 |
| --- | --- | --- | --- | --- |
| **G01** | P0 | 拿到一份字段齐全、能定位回 DOM 的结构化快照，这是后面一切的基石 | **K-01**：`SemanticSnapshot` v1 九分组（`title/landmarks/headings/blocks/links/forms/tables/images/extras`）字段齐全，每条数据带 `NodeLocator{doc,node,revision,path}`；`to_json()` 输出 `format_version:1`，`time_ms` 在测试中置 `null` 以保证逐字节可复现；测试从 `SCHEMA.md` 表格生成并校验结构一致。**前置**：N10 的 `zl-html` 基本文档结构补全（见第 7 节），使 `<title>` 判定稳定 | G01（依赖 E07 F15） |
| **G02** | P0 | 一眼看到页面标题、导航区和内容大纲，不用人工读 HTML | title 三级回退（`<title>` → 首个 `h1` → 首个 ≥ 20 字文本块）；六类 landmark + `role=`，`aria-label/aria-labelledby` 作标签；`h1..h6` 组成大纲树（层级按序号栈计算）；5 个夹具页断言结果（架构 §2.6 规则） | G02（依赖 G01） |
| **G03** | P0 | 正文不被导航、页脚、隐藏内容污染，提取结果可读 | 密度启发式；剔除 `nav/aside/footer/script/style/noscript`；三类隐藏元素（`display:none` / `visibility:hidden` / `aria-hidden=true`）**一律保留在快照中**并标 `hidden: true` + `hidden_reason`，是否剔除由 `ExtractOptions` 决定；**默认剔除 `display:none` 与 `aria-hidden=true`、保留 `visibility:hidden`**（AI 可读，裁定 D-22，见第 6 节 C-01）；夹具断言导航与页脚不被当正文 | G03（依赖 G02 B02） |
| **G04** | P0 | 链接可直接用、表单字段能读懂，不需要自己拼 URL 或猜 label | `<a href>` 文本、绝对化 URL、`rel`、同源、是否下载；`<form>` 的 `action/method`；字段 `name/type/required/placeholder/autocomplete`；label 关联三种方式（`for/id`、包裹 label、`aria-label`）；`option` 值与文本；夹具断言（架构 §2.6） | G04（依赖 G02 C02） |
| **G05** | P0 | 表格数据能被结构化读出，省去逐单元格解析 | `<table>` 表头识别（`th`/`thead`/首行启发式）；`rowspan/colspan` 记录但不展开；行首节点定位；夹具断言 | G05（依赖 G02） |
| **G06** | P0 | 自定义提取模板能复用，且需要几何时会被明确告知而不是拿到假数据 | `ExtractTemplate` 选择器字段、属性/文本取值；`requires_geometry` 从字段传播到模板；测试：带几何字段的模板在无布局时返回 `ExtractError::NeedsLayout`（该信号驱动 R-L1-c） | G06（依赖 G04） |
| **G07** | P0 | 需要布局/绘制时内核自动临时升级，不需要时绝不白做布局，开销可控 | **M-02**：R-L1-a~e、R-L2-a~c **每条规则一个正例 + 一个反例**；**M-01**：不触发任何规则的页面，阶段导出中没有布局树与帧位图；`Auto/Deny` 策略、连续升级计数与建议事件（M-05）、步末降级判定（PRD §5.3） | G07（依赖 E06 F07 G06） |
| **G08** | P0 | Semantic 任务端到端跑通，升级有据可查，升级后行为与 Headless 一致 | **PRD §5.3 验收全部通过**；步前 `render_need` → `elevate` → 执行 → 导出后 `demote`；脚本 `LayoutDependency` 接入（M6 已留事件）；升级记录含级别 / 原因码 / 触发者 / 耗时；升级后行为与 Headless 一致（G08 验收） | G08（依赖 G07 E14 F13） |
| **G09** | P0 | 遇到登录/验证码时人能无缝接管，AI 跑不完的任务不至于卡死 | 「在窗口中打开」：Semantic → GUI（升模式不改状态）；`WaitingForInput` 时由人决定是否打开，**不自动升级**（PRD §5.3）；**G-02**：接管后模式为 GUI、状态不变、DOM 快照逐字节一致（PRD §5.4） | G09（依赖 E18 E17 G08） |
| **G10** | P0 | 模型注入点确定：默认不接大模型、三处调用点零请求，将来接模型不改提取链路（裁定 D-24 由 P1 提升） | `LanguageModel` trait（`name/complete`）、`ModelRequest/Response`、`NoModel`、`ModelGate`（三个调用点、预算、时间线 `ModelCall`、不可信内容分隔符）；测试：`NoModel` 下三处调用点**不产生请求**；`FakeModel` 下时间线有 `ModelCall`（架构 §2.6 与 G10 验收）；对应 US6 | G10（依赖 G03） |
| **G12** | P0 | 提取结果能作为一条「有身份、有来源、可校验」的记录存进知识库 | `Record` / `Source` / `Schema` / `validate()`；**K-A5**：字段缺失或类型不符被拒并给出原因 | G12（依赖 E01 E08） |
| **G13** | P0 | 知识库重启不丢数据，文件坏一行也不至于全废 | 数据目录 `<数据根>/kb/<principal>/<namespace>.jsonl`（`<principal>` 为十进制 PrincipalId 字符串，人 = `0`；裁定 D-20，见第 7 节）；Windows 数据根默认 `%LOCALAPPDATA%\zhulong\`，非 Windows 用 `$XDG_DATA_HOME/zhulong`（未设则 `~/.local/share/zhulong`），`ZHULONG_DATA_DIR` 一律可覆盖；每行一条记录；`update/delete` 以追加 tombstone 实现；启动重建索引；损坏行跳过并计数；测试：写入 1 万条后重开索引一致、截断文件末尾半行后重开仍可用 | G13（依赖 G12） |
| **G14** | P0 | 五种操作齐备、主体隔离、可导出，知识库真正可用 | **K-A3**：插入 / 条件查询 / 更新 / 删除 / 全量导出；命名空间 = `(PrincipalId, name)`，`authorize(principal, ns)`；**K-A4**：跨主体读写被拒；**K-A6**：保留策略生效，删除 Task 不隐式删记录 | G14（依赖 G13 E08） |
| **G15** | P0 | 语义结果在任务中心可见、可回溯，并能落到知识库，整条链闭合 | 快照 → 记录（带 `Source`）→ 知识库；任务中心语义面板**按 schema 分组、可展开来源节点**，显示最新快照全部分组（G-01 语义面板）；`zhulong kb query/export` 可查可导；**K-A2**：每条记录可回溯到快照与节点；**K-A1**：快照可从 Task 导出为 JSON | G15（依赖 G14 G08 E17） |

### 3.2 P1 —— 本轮无（0 条）

> 主理人裁定 **D-24**：原唯一 P1 条目 G10 已提为 P0（见 §3.1）；本轮 P1 为空。理由：`LanguageModel` trait 是 US6「不接大模型但注入点确定」承诺的载体，成本小、验收清晰，且「P1 应做」等价于本轮必做。

### 3.3 P2 —— 延后（**不在本轮完成判定内**）

| 编号 | 优先级 | 用户可见价值 | 判定口径 | 架构追溯 | 延后理由 |
| --- | --- | --- | --- | --- | --- |
| **G11** | P2 | 将来接真实模型时不必重写客户端；本轮只验证接线 | OpenAI 兼容 `/chat/completions` 经 `zl-net`；`zhulong model test` 冒烟；**对本地 mock 服务器完成一次调用**（G11 验收）。HTTPS 路径受 N4 裁定约束（Windows SChannel，Linux 明确报错） | G11（依赖 G10 C04，HTTPS 需 C11） | 本轮明确**不接真实大模型**，远端客户端没有真实用途；验证仅针对本地 mock，不产生用户可见价值，且不阻塞任何 P0 闭环。待用户批准接模型时再做。 |

> **分档说明给架构师**：主理人裁定 **D-24** 已将 G10 提为 P0，本轮 P0 共 14 条、P1 为 0 条、P2 仅 G11。G11 ← G10 仍在依赖链旁支上，G11 列 P2 不拆断 P0 闭环。第 9 节完成判定已同步。

---

## 4. 界面设计稿

> 任务中心沿用 §2.8 的既有能力：左右两栏用 `inline-block`（34% / 64%）、`vertical-align: top`，整页滚动，无 `:hover`（用 `Window::set_cursor(Hand)` 表示可点），每帧由 Rust 控制器从内核状态重新生成 HTML → `StyledDocument::load` → 布局 → 绘制。以下为 ASCII 线框，不生成图片。

### 4.1 任务中心语义面板（M7 新增内容，场景 T-7）

```
┌──────────────────────────────────────────────────────────────────────────────┐
│ 烛龙任务中心                              [全部] [运行中] [等待输入]           │
├────────────────────────┬─────────────────────────────────────────────────────┤
│ 任务列表 (34%)         │ 任务详情 T-7 (64%)                                  │
│ ────────────────────── │ ─────────────────────────────────────────────────── │
│ T-7 [Semantic][运行中] │ 目标：提取航班价格                                   │
│ T-6 [GUI][等待输入]    │ 模式：Semantic   状态：Running   标称视口：1280×800   │
│ T-5 [Semantic][完成]   │ 文档：doc=7  rev=3                                  │
│ T-4 [Headless][完成]   │                                                     │
│                        │ ── 语义快照（按 schema 分组，G-01 语义面板）───────── │
│                        │ ▼ title                                             │
│                        │   「上海—北京 航班列表」             [来源▸]          │
│                        │ ▶ landmarks (3)                                     │
│                        │ ▼ headings (4)                                      │
│                        │   h1 航班价格  h2 直飞  h2 中转 ...   [来源▸]          │
│                        │ ▶ blocks (12)                                       │
│                        │ ▶ links (28)                                        │
│                        │ ▶ forms (1)                                         │
│                        │ ▶ tables (2)                                        │
│                        │ ▶ images (5)                                        │
│                        │ ▶ extras (0)                                        │
│                        │   provenance: extractor=rule v1.0.0 · model=null      │
│                        │                                                     │
│                        │ ── 时间线 ────────────────────────────────────────── │
│                        │ [升级 L2] 原因=R-L2-b 触发者=canvas#chart 耗时=…      │
│                        │ [降级 L0] 步末，无未决布局需求                        │
│                        │                                                     │
│                        │ [在窗口中打开]  [批准]  [取消]                         │
└────────────────────────┴─────────────────────────────────────────────────────┘
```

点 `[来源▸]` 展开（K-A2 的可视化）：

```
│   ▼ title                                                                   │
│     「上海—北京 航班列表」                                                   │
│     ├ 快照：snap-7-r3 · extractor=rule v1.0.0                                │
│     ├ URL：https://example.com/flights                                       │
│     └ DOM：doc=7 node=41 rev=3 path=html>head>title[0]        [复制定位]       │
```

- 分组名取自 `SemanticSnapshot` 的九个字段；`extras` 为空时也显示行（M7 无 WASM 提取器，见第 8 节）。
- 「在窗口中打开」仅在 `WaitingForInput` 或人主动操作时可用；点击产生 `G-02` 接管，不改 Task 状态。
- 「升级 / 降级」行来自时间线，`model=null` 表明当前是纯规则提取（不接大模型）。

### 4.2 CLI 输出形态

```
$ zhulong kb query --schema flight_price --where airline=东航 --limit 3
命名空间：人 / flight（principal=0）
命中 2 条：
┌──────────┬───────────────┬────────┬────────┬──────────────────────────────┐
│ id       │ schema        │ airline│ price  │ source                       │
├──────────┼───────────────┼────────┼────────┼──────────────────────────────┤
│ rec-0012 │ flight_price  │ 东航   │ ¥820   │ T-7/snap-3/doc7:node41        │
│ rec-0018 │ flight_price  │ 东航   │ ¥860   │ T-7/snap-3/doc7:node55        │
└──────────┴───────────────┴────────┴────────┴──────────────────────────────┘
提示：用 zhulong kb show rec-0012 查看完整来源与节点定位（K-A2）。

$ zhulong kb export --schema flight_price --out ./flight.jsonl
已导出 2 条到 ./flight.jsonl（格式：JSON Lines，schema_version=1）。

$ zhulong model test --endpoint http://127.0.0.1:8787/v1/chat/completions
目标：本地 mock 服务器（非真实大模型）
请求：purpose=classify_blocks, input_chars=512, max_output_tokens=128
响应：HTTP 200，output_chars=96，耗时=37 ms
时间线：已写入 ModelCall{purpose=classify_blocks, input_chars=512, output_chars=96}
结论：远端客户端接线通过（仅对本地 mock 服务器验证）。
```

- 所有输出为简体中文；错误场景（跨主体读写、schema 校验失败、无布局几何模板）分别给出带原因的中文错误，不裸抛枚举名。
- `zhulong model test` 的输出**必须**带「本地 mock 服务器（非真实大模型）」字样，防止被误读为已接大模型。

---

## 5. 非功能与硬约束（可验证验收）

| 类别 | 要求 | 可验证验收 |
| --- | --- | --- |
| **零第三方依赖** | 默认零依赖；新增依赖须用户逐项批准并记录在案 | `Cargo.lock` 中 `source =` **0 行**；逐包核对全部为自有 crate（23 个）；M7 不出现任何未批准包（CI `check-deps`） |
| **`forbid(unsafe_code)`** | 核心一律禁止 `unsafe`，仅平台实现层既有白名单例外 | 新增 crate 根部 `#![forbid(unsafe_code)]`；真正 `unsafe` **只出现在 `zl-platform/src/win32.rs` 与 `zl-platform/src/schannel.rs`**，本轮白名单不扩大、不新增文件；白名单外实际 unsafe 0 处（CI 静态检查） |
| **语言** | 文档、注释、CLI 输出一律简体中文 | 新增文件抽查；错误文本不含裸枚举名；`model test` 输出含「非真实大模型」字样 |
| **纯函数容错** | 语义提取阶段（`extract` 及其规则子函数）**不返回错误**：坏输入容错处理并在产品里留痕（跳过 + 计数 + 快照/日志标注）；**只有 I/O 与权限路径返回 Result** | 对 G01–G05 的提取路径喂畸形 DOM / 样式 / URL 输入：不 panic、不返回 `Err`、快照字段仍合法；`apply_template` 的 `Result<_, ExtractError>` 中 `ExtractError::NeedsLayout` 是**几何需求升级信号**而非运行错误，模板坏输入仍容错（见第 6 节 C-02，已确认 D-23） |
| **不碰冻结类型** | 不改 M5 冻结的 `TimelineKind` 11 变体与三字段 `StepEvent::LayoutDependency`（裁定 D-18） | 语义 / 模型 / 知识库事件经既有 `Timeline::push(NetEvent, data.category=...)` 承载；变更前后类型定义的 `git diff` 为 0 行 |
| **不倒退** | M0–M6 能力全量保持 | 全量 `cargo test --workspace --offline`：**1780 个测试全部保持通过（通过数只增不减）、0 失败、既有 6 个忽略项不新增未处理项**（基线口径见架构 §7.10 批次纪律第 8 条） |
| **逐字节可复现** | 快照导出在受控条件下可逐字节比较 | `time_ms` 在测试中置 `null`；同一 DOM + 同一 `ExtractOptions` 两次 `to_json()` 字节相同 |
| **可观测性** | 语义提取、升级、模型调用、知识库写入均可追踪、可导出 | `ModelCall` / 升级记录 / 知识库记录来源进入 Task 时间线或 Record；`task export`、`kb query/export` 可读回 |
| **遥测** | 默认不向外部发送任何遥测 | 构建产物无遥测上报路径；M7 新增代码无网络外发（远端模型客户端仅 P2 且仅对 mock） |
| **性能** | **本轮不承诺数字** | 不写任何未实测的耗时 / 吞吐数字；需要基线时记录方法、夹具与实测值 |

---

## 6. 与旧文档的冲突与取舍（已识别，裁定见状态列）

| # | 冲突来源 | 旧文说法 | 本 PRD 取舍 | 依据 / 状态 |
| --- | --- | --- | --- | --- |
| **C-01** | 架构 §2.6 的 `blocks` 规则、§7.7 G03 验收 vs N11 | §2.6 说剔除 `visibility:hidden` 与 `aria-hidden=true`；G03 验收写「隐藏元素不出现」；N11 说 `visibility:hidden` / `display:none` **保留在快照里并标 `hidden`**，是否剔除由 `ExtractOptions` 决定 | **采纳 N11 口径**：三类隐藏（`display:none` / `visibility:hidden` / `aria-hidden=true`）一律**保留在快照里**并标 `hidden: true` + `hidden_reason`；默认剔除 `display:none` 与 `aria-hidden=true`、**保留 `visibility:hidden`**（AI 可读）；是否剔除由 `ExtractOptions` 决定。G03 验收已按此改写 | **已裁定（D-22）**；架构师按此统一 §2.6 / §7.7 G03 / N11 三处措辞 |
| **C-02** | 架构 §5.4 `apply_template` 签名 vs 本轮硬约束 | 架构签名 `apply_template(...) -> Result<Vec<ExtraRecord>, ExtractError>`；硬约束「纯函数阶段不返回错误，只有 I/O 与权限路径返回 Result」 | 确认为**口径张力而非硬冲突**：`extract` 是纯函数、不返回错误；`apply_template` 的 `Result` 仅承载 `NeedsLayout` 这一**升级信号**（架构 G06 验收明定），不是运行错误；模板坏输入仍走容错 | **已确认（D-23）**；架构师在设计中明确定性 `NeedsLayout` 为信号；不影响 P0 提取链 |
| **C-03** | 架构 N10 vs §7.7 G01–G15 | N10 要求「在 G01 前加一个小任务：`zl-html` 补全基本文档结构（约 100 行）」，但 §7.7 任务表里**没有该任务的编号** | 作为 **G01 的前置子任务**列入 P0，**不新造独立编号**；架构师在设计文档给出文件落点、约 100 行规模与验收（`<title>` 处于 head 内可被稳定判定），并计入 G01 验收 | **已裁定（D-21）**；按上述执行 |
| **C-04** | `01-prd.md` §7.1 G-01 vs 架构 §7.7 E17 | G-01 在 01-prd 是 M5 的 P0 交付（任务中心四件套）；架构 E17 注明「语义面板 / 升级记录在 M7 前为空态」 | 语义面板的**填充**属于 M7（G15），不重开 M5 的 G-01；M7 只验收「显示最新快照全部分组 + 可展开来源 + 升级记录可见」 | 架构 E17 + G15；无冲突，仅澄清里程碑归属 |
| **C-05** | `01-prd.md` §7.1 与架构 §7.7 的编号体系 | M-01/M-02 是 01-prd 需求池编号，G07/G08 是架构任务编号，描述同一需求 | 本 PRD **并列引用**（如「G07（M-01 / M-02）」），不视为两个需求，不做双重计数 | 编号体系差异，非冲突 |
| **C-06** | 架构 G11 与 N4 | G11 远端模型客户端「HTTPS 需 C11」；N4 已裁定 TLS 仅 Windows SChannel、Linux 明确报错 | G11 的 HTTPS 路径受 N4 边界约束；本轮 G11 列 P2，仅对本地 mock（HTTP）验证，不承诺 Linux HTTPS 可用 | N4 已裁定；随 P2 延后 |

---

## 7. 已确认问题（主理人已裁定，无待裁定项）

> 原四条待确认问题（架构待明确项 N3 / N6 / N10 / N11）主理人已逐条裁定为 **D-19 / D-20 / D-21 / D-22**，采纳建议答案（N6 另补跨平台要求、N11 另补默认取值与 `hidden_reason`）。下表记录**裁定结果**，作为实现与架构设计的推进依据。

| # | 关联裁定 | 问题 | 裁定结果（推进依据） |
| --- | --- | --- | --- |
| **N3** | **D-19** | Semantic 模式的**标称视口**默认值：影响 `vw/vh`、`innerWidth/innerHeight` 与升级后的布局结果 | 采纳建议：**1280×800** 写入 `KernelConfig`，`TaskSpec.viewport` 可按 Task 覆盖；Semantic 下 `compute_styles` 传该标称视口。与 M1 `layout()` 默认高 600 **分属不同上下文**，后者不改 |
| **N6** | **D-20** | 数据目录位置与知识库文件布局：持久化网络上下文、知识库、导出都要落盘 | 采纳建议并补跨平台：**Windows** 默认 `%LOCALAPPDATA%\zhulong\`；**非 Windows（Linux / 国产 OS）** 用 `$XDG_DATA_HOME/zhulong`，未设时用 `~/.local/share/zhulong`；`ZHULONG_DATA_DIR` 一律可覆盖。KB 落 `<数据根>/kb/<principal>/<namespace>.jsonl`，`<principal>` 用**十进制 PrincipalId 字符串**（人 = `0`）；导出落 `<数据根>/exports/<task_id>/` |
| **N10** | **D-21** | HTML 解析器是片段模式（不补全 `<html>/<head>/<body>`），导致语义提取中 `<head>` 内 `<title>` 判定不稳 | 采纳补全 `zl-html` 最小文档结构，作为 **G01 的前置子任务**，**不新造独立任务编号**；架构师在设计文档给出文件落点、约 100 行规模与验收（`<title>` 处于 head 内可被稳定判定），并计入 G01 验收（见 C-03） |
| **N11** | **D-22** | `visibility:hidden` 与 `aria-hidden` 的语义可见性口径：「元素是否对用户可见」如何判定 | 采纳 N11 口径与建议默认：三类隐藏（`display:none` / `visibility:hidden` / `aria-hidden=true`）一律**保留在快照中**并标 `hidden: true` + `hidden_reason`；`ExtractOptions` 决定是否剔除；**默认剔除 `display:none` 与 `aria-hidden=true`、保留 `visibility:hidden`**（AI 可读）。架构师按此统一 §2.6 / §7.7 G03 / N11 三处措辞（见 C-01） |

---

## 8. 范围边界（明确不做）

**M7 交付「不接大模型的语义引擎 + 可追溯的知识库 + 人可接管的 Semantic 任务」，不交付「接入了 AI 大模型的智能浏览器」。**

- ❌ **不接真实大模型**：`LanguageModel` trait + `NoModel` 默认；远端客户端（G11）**仅对本地 mock 服务器验证**，不接触任何真实大模型服务；`model test` 输出必须显式声明「非真实大模型」。（注入点 G10 列 P0、远端客户端 G11 列 P2）
- ❌ **不引入任何第三方依赖**：`Cargo.lock` 中 `source =` 必须保持 **0 行**；Boa / QuickJS / wasmi / encoding 等一律不在本轮批准范围。
- ❌ **不改 M5 冻结类型**：`TimelineKind` 11 变体与三字段 `StepEvent::LayoutDependency` 不动（D-18）；新事件走既有 `Timeline::push(NetEvent, data.category=...)`。
- ❌ **不做 WASM 提取器**（M8 / H05）：`extras` 分组在 M7 只承载规则与模板来源，不接 WASM 组件；面板中 `extras` 为空也照常显示。
- ❌ **不做远端节点与任务迁移**（M9）：本轮全部语义与知识库操作都在本地节点完成。
- ❌ **不做 M8 扩展**：本地 API（H01）、令牌（H02）、MCP（H04）、网络上下文完整功能（H06）、知识库 schema 冲突处理（H07）均不在本轮。
- ❌ **不改 M6 脚本骨架的引擎边界**：不接 Boa / QuickJS 等真实 JS 引擎（M6-19，P2，待用户批准依赖）；M7 只消费 M6 已留的 `LayoutDependency` 事件。
- ❌ **不做 GUI 通用改造**：任务中心只按第 4 节增补语义面板与来源展开，不引入 `:hover`、定位、滚动容器等 M2 存量缺口。

---

## 9. 完成判定（M7 结项条件）

1. 第 3.1 节 **14 条 P0** 全部通过（含裁定 D-24 由 P1 提为 P0 的 G10），形成「提取 → 快照 → 知识库 → 面板/人接管」闭环，且「不接大模型但注入点确定」（US6）成立；**本轮 P1 为 0 条**，P2（G11）不进入完成判定。
2. 第 5 节红线全部成立：零第三方依赖（`source =` 0 行）、`forbid(unsafe_code)` 与白名单不扩大、纯函数容错、不改冻结类型、**1780 个测试全部保持通过（只增不减）、0 失败、6 个忽略项不新增未处理项**、文档/注释/CLI 输出简体中文。
3. QA 独立验收使用**自造对抗向量**（畸形 DOM/样式/URL、隐藏元素、截断 JSONL、跨主体读写、规则反例），验证 M-01 / M-02、K-A1~A6、G-01 / G-02、PRD §5.3 全部通过；判定 `ROUTE: NoOne` 后结项。
4. 裁定 **D-19 / D-20 / D-21 / D-22**（原 N3 / N6 / N10 / N11）与 **D-23**（C-02）均已落地本版；架构师按 D-21 / D-22 / D-23 回写架构文档 §2.6 / §7.7 G03 / N11 与 `NeedsLayout` 定性；实现不得偏离裁定。
