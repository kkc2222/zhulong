# 烛龙浏览器 M5「任务内核」增量 PRD

| 项目 | 内容 |
| --- | --- |
| 文档版本 | v1.0（2026-11-29） |
| 作者 | 许清楚（产品经理） |
| 文档性质 | **增量 PRD**。上位文档为 `docs/01-prd.md`（PRD v1.0）与 `docs/02-architecture.md`（架构 v1.3）。本文件**不重写**上位文档，只写 M5 相对 M4 基线的增量：目标、范围、需求池、可验收判据、UI 结构、冲突清单、风险。 |
| 代码基线 | M4 已结项（`c29ffaa`）：15 个自有 crate、**1102 通过 / 0 失败 / 3 忽略**（`docs/03-progress.md` 实测口径）、**零第三方依赖**（`Cargo.lock` 中 `source =` 0 行）、`unsafe` 仅 `zl-platform/src/{win32,schannel}.rs` |
| 追溯编号 | 需求沿用架构 §7.5 的 **E01–E18** 原编号，便于与架构师的任务书逐条对账 |
| 阅读对象 | 架构师（高见远）、工程师、QA、主理人 |

### 约定标记

- **必须 / 应当 / 可以**分别对应验收上的 **强制 / 目标 / 可选**。
- 「**可验收判据**」一栏只允许出现可被 QA 独立判定的事实（可执行断言、可比较的字节、可观测的状态）。**「支持」「完善」「优化」这类不可测表述一律判为不合格**。
- 凡引用代码事实处，均已实际打开源码核对，标注 `文件:行` 或符号名。
- 凡文档中**没有**裁定的事项，本文件一律列入第 6 节「待澄清与冲突」，**不写成既定事实**。

---

## 1. M5 产品目标与范围

### 1.1 M5 交付的用户可见价值（一句话）

**从「烛龙能打开一个网页」变成「烛龙能以任务为单位被使用」**：一个任务有身份、有归属主体、有配额、有审批、有时间线、有可导出的产物；人能看见它、AI 与程序能驱动它、失控的任务会被终止并留下痕迹。

M5 交付三件用户能看见的东西：

| # | 用户可见价值 | 怎么算交付 |
| --- | --- | --- |
| V1 | **能建任务、能查任务、能导任务** | `zhulong task create/list/show/cancel/export/run` 六条子命令可用；导出产物含 `manifest.json` + `artifacts/*`，冻结时钟下两次导出逐字节相同 |
| V2 | **任务受约束**：主体有权限矩阵、有副作用的动作要审批、有配额的会被终止 | 权限矩阵每条规则一个测试；无审批记录的动作**不会被执行**；超限任务在 1 秒内进入 `Failed` 且留下时间线 |
| V3 | **有一个自己的任务中心界面** | `zhulong taskcenter` 用烛龙自己的 HTML/CSS 引擎渲染任务列表与详情；待审批任务可在列表行内直接批准/拒绝 |

### 1.2 M5 内的产品目标（3 个，正交）

| # | 目标 | 衡量方式 |
| --- | --- | --- |
| **MG1** | **不倒退**：M4 能做的，M5 一件都不许坏 | 现有 1102 个测试不回退；`render/open/dom/layout` 四条 CLI 命令输出基线逐字节一致（T-02） |
| **MG2** | **任务是一等公民**：任务有主体、有状态、有预算、有产物、有时间线，且**每一样都可查可导** | 每个 Task 都能 `show`（中文摘要）与 `export`（含状态/事件/资源用量/阶段产物）（T-01、T-03） |
| **MG3** | **主体与程序受同等约束**：AI 与程序拿到的每一项能力都是显式授予的 | 权限矩阵 33 条规则逐条有测试（P-01）；无审批记录不执行（P-02）；配额超限可终止（S-A2） |

### 1.3 M5 内交付（明确清单）

| 编号 | 交付物 | 载体 |
| --- | --- | --- |
| D1 | 自研 JSON 编解码（确定性写出、深度上限 128、整数/浮点分离、对象保插入序） | E01 / `zl-json` |
| D2 | Task 数据模型、生命周期状态机（18 条内部转移边）、ID 与配额类型 | E02 E03 E04 / `zl-task` |
| D3 | 步与动作的最小类型（`Mode`/`RenderLevel`/`Action`/`Step`/`StepEvent`/`ExtractTemplate` 骨架） | E06 / `zl-task` |
| D4 | `Page` 拆出 `StyledDocument`，L0 路径成立；`Page` 公开接口不变 | E05 / `zl-engine` |
| D5 | 时间线与整体导出（`manifest.json` + `artifacts/*`） | E07 / `zl-task` |
| D6 | 可跳过布局的文档对象（`elevate` / `ensure_layout` / `demote` / `geometry`） | E10 / `zl-task` |
| D7 | 执行主体权限矩阵（11 行 × 3 主体 = 33 条规则） | E08 / `zl-principal` |
| D8 | 有副作用动作的审批流（`WaitingApproval`） | E09 / `zl-principal` |
| D9 | 就绪队列（优先级 + 提交序，不抢占） | E11 / `zl-sched` |
| D10 | 配额计量接口（墙钟、CPU 时间、内存估算、网络流量、并发文档数） | E12 / `zl-platform` + `zl-sched` |
| D11 | 步执行器（阶段边界检查配额、调度决策写时间线） | E13 / `zl-sched` |
| D12 | `Kernel` 单一入口 + **Headless 模式**（始终布局、按需绘制） | E14 / `zl-kernel` |
| D13 | `zhulong task` 六个子命令 + `zhulong taskcenter` 命令 | E16 E17 / `zhulong` |
| D14 | 模式切换规则（人可切、AI/程序按策略、仅步边界） | E18 / `zl-kernel` + `zl-task` |
| D15 | 任务中心最小版（列表 + 详情 + 语义面板空态 + 时间线 + 行内批准 + 底部操作） | E17 / `zl-taskcenter` |

### 1.4 M5 内**不**交付（逐条点名，避免默认蔓延）

| 不交付的东西 | 归属里程碑 | 为什么现在不做 | M5 怎么表现（不留半成品） |
| --- | --- | --- | --- |
| **Semantic 模式的可执行语义**（`render_need` 规则引擎、升级/降级判定、连续升级告警） | **M7**（G07 G08 M-05） | 需要脚本与规则表；M5 无 JS 引擎 | M5 只有 `RenderLevel` 类型与 `Document::elevate/demote` 的**机制**；**规则判定不在 M5** |
| **语义快照与知识库**（`SemanticSnapshot` v1、`zl-kb`、语义提取） | **M7**（G01 G12–G15） | 依赖语义引擎 | 任务中心的语义面板是**明确的空态**（有文案），不是空白 |
| **JS 引擎与页面脚本**（Boa、`zl-js`、`zl-webapi`、独立脚本进程、`--no-js`） | **M6**（F01–F15） | 需用户批准第三方依赖 | M5 无任何脚本执行路径；`run_step` 的步骤由调用方**预先给出** |
| **Wasm 组件、MCP 服务、本地 API** | **M8**（H01–H06） | 需用户批准第三方依赖（MCP 走自研 JSON-RPC） | M5 不提供任何扩展加载入口 |
| **云端 / 分布式执行节点**（节点注册、整任务迁移、跨节点拆分） | **M9**（I01–I05） | 需要 IPC 基础设施 | `NodeRef` 在 M5 **只有 Local 一个取值**；调度决策里的节点恒为「本地」 |
| **人机接管**（把 AI 的任务在窗口中打开继续操作） | **M7**（G09 / PRD G-02） | 依赖 Semantic 与模式升级 | 任务中心底部「在窗口中打开」按钮在 M5 **渲染为禁用态**并注明原因 |
| **脚本进程级硬杀**（Job Object 终止失控脚本） | **M6**（F13） | M6 才有脚本进程 | M5 的「硬终止」只到**阶段边界**；此限制必须写进 M5 验收说明（见第 7 节 R1） |
| **知识库写入 / 记录追溯 / 跨主体读写** | **M7 M8** | — | M5 无写库入口 |
| **网络上下文的克隆 / 导入导出 / 策略细化 / 事件日志导出** | **M8**（N-02 / H06） | M3 已交付创建/销毁/克隆/隔离，导出与策略留 M8 | M5 只用「创建/绑定/隔离」这一组已落地能力 |
| **`localStorage` / `sessionStorage`** | M8 之后（PRD N12） | — | M5 页面脚本不存在，网页存储 API 不实现 |
| **表格布局、flex reverse / `align-self`、真滚动容器** | M2 补齐窗口（N16 / R14 R15） | 与 M5 正交 | 任务中心 v1 **不依赖**这三项（架构 §2.8 已如此规定） |
| **GUI 外壳消费 M4 增量 API** | M4 结项遗留（`docs/03-progress.md`「已知缺口」） | 与 M5 正交 | M5 任务中心每帧**全量重排**；不要求接增量 |
| **任何第三方依赖** | — | 架构 §8 的白名单当前为空 | M5 后 `Cargo.lock` 中 `source =` **仍为 0 行**；JSON 用自研 `zl-json` |

---

## 2. 增量需求池（E01–E18 → 用户故事）

> **批次建议**依据架构 §7.11 的 M5 子图。批次编号沿用任务列表中的「批次 A / B / C 实现 + 对应 QA 验收」。
> **优先级**：P0 = M5 必做；P1 = M5 应做（可延到批次 C 或 M5 收尾后）；P2 = 可延（建议移出 M5）。

### 2.1 批次 A —— 数据模型与权限地基（无运行期依赖，可并行）

| 编号 | 用户故事 | 优先级 | 批次 | 可验收判据（QA 可独立判定） |
| --- | --- | --- | --- | --- |
| **E01** | 作为内核，我要有一套自研的 JSON 编解码，这样任务导出与后续协议都能逐字节复现 | P0 | A | ① RFC 8259 正例与反例各成组入 `zl-json/tests/conformance.rs`（含深度 > 128 被拒、代理对、`\u` 转义、非法数字字面量、尾随逗号被拒）；② **同一输入连续两次写出的字节完全相同**；③ 对象键保持插入序（写出后重解析，键序不变）；④ `Int(i64)` 与 `Float(f64)` 是两个不同变体，`1` 与 `1.0` 写出的字节不同；⑤ `Cargo.lock` 中 `source =` 仍为 0 行 |
| **E02** | 作为调度器，我要有稳定的 ID 与配额类型，这样任务、文档、审批都能被引用与计量 | P0 | A | ① `TaskId(u64)` / `DocId(u32)` / `ApprovalId(u64)` 三个 newtype 均 `#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]`，禁止裸 `u64` 跨 crate 传递（编译期：跨 crate 传裸 `u64` 不被接受）；② `Budget` 至少含 `max_documents`、`max_memory_bytes`、`cpu_time`、`wall_time`、`network_bytes`；③ `Usage::exceeded(&Budget)` 对**每一项配额各自**触发一次，单测 ≥ 5 例（各给出恰好越过该项的用量）；④ 每项超限返回的 `QuotaKind` 互不相同、可区分 |
| **E03** | 作为内核，我要一条纯函数状态机，这样任务状态永远不会被非法路径改坏 | P0 | A | ① PRD §4.3 状态图**18 条内部转移边逐边一个单元测试**，每条测试断言目标状态（不是「不报错」）；② **至少 8 个反例**（如 `Created→Running`、`Succeeded→Running`、`Failed→Running`、`Cancelled→Running` 等）断言返回 `InvalidTransition{from, trigger}`；③ 5 个终态（`Succeeded/Failed/Rejected/Cancelled`）进入后，任何 `Trigger` 都被拒绝；④ `transition` 是纯函数：同一 `(from, trigger)` 连续两次调用结果相同；⑤ `transition` 放在 `zl-task/src/state.rs`，不依赖任何可变全局状态 |
| **E04** | 作为人，我要一个 Task 模型，装着目标、主体、模式、预算、文档与时间线 | P0 | A | ① `attach_document` 在文档数达 `max_documents` 时返回错误且**不改变文档列表长度**；② `switch_mode` 在 `step_in_progress == true` 时被拒（错误类型可区分「非法转移」与「非步边界」）；③ **状态每次改变必有时间线条目**（`StateChange{from,to,trigger}`），断言「改了状态但时间线没有对应条目」的路径不存在；④ `Task` 字段覆盖 PRD §4.1 的全部字段；⑤ `Goal::Natural` 在 M5 **必须被拒**（理由需模型，M7 起才支持）——判定：提交 `Natural` 目标的任务不进入 `Created` |
| **E05** | 作为内核，我要让 `Page` 能停在「样式之后」，这样不需要视觉的任务不必付布局与绘制的代价 | P0 | A | ① 新增 `zl-engine/src/styled.rs`，`StyledDocument::load` **不需要** `TextEngine` 参数（签名断言：调用点不传文本引擎）；② `Page` 的 **20 个**既有公开方法**签名与行为全部不变**（`crates/zl-engine/src/lib.rs` 的公开 API 清单逐项核对，零删除零改签名）；③ 既有测试**全量不回退**（基线 1102 通过 / 0 失败 / 3 忽略；**注**：架构 E05 原文写的「现有 109 测试」是 M2 时期的旧数，须按 1102 更新，见第 6 节 C-11）；④ `zhulong dom` 改走 L0 路径后输出**逐字节一致**（布局不触碰 DOM，架构 §2.1 已论证） |
| **E06** | 作为调用方，我要能表达「一步要做什么」，这样内核才能按步推进而不是按页推进 | P0 | A | ① `Mode` / `RenderLevel` / `Action` / `Step` / `StepEvent` / `ExtractTemplate` 六个类型齐备，`ExtractTemplate` 允许是**最小定义**（M7 补全）；② 动作分类可判定：`click/hover/drag/wheel` 归入需要布局的类（R-L1-b），`scroll` 单列（R-L1-e），`navigate/extract/wait/look/screenshot/call_api` 各归各位；③ 分类结果由**纯函数**给出，同一 `Action` 两次分类结果相同 |
| **E07** | 作为人，我要能把一个任务的全部阶段产物与事件导出，这样结论可查、问题可回放 | P0 | A | ① 导出产物为**一个目录**，含 `manifest.json` + `artifacts/`；`manifest.json` 至少含 `export_version`、`task_id`、`state`、`created_at`、`events`（时间线）、`usage`（资源用量）、产物清单；② **DOM / 样式 / 布局 / 帧「若产生」**：未产生的产物不得出现空壳文件；③ **冻结时钟下连续两次导出，目录内全部文件逐字节相同**（含 `manifest.json`）；④ `manifest.usage` 与 Task 内部 `Usage` 的每个数值相等；⑤ 导出内容能被 `zhulong task show` 完整读回（往返一致）。**前置**：产物结构必须先定稿，见第 6 节 C-07 |
| **E08** | 作为人，我要 AI 与程序的能力是显式授予的，这样它们不能自己扩权 | P0 | A | ① PRD §4.4 的 **11 行 × 3 主体 = 33 条规则，每条至少一个测试**，断言与表格单元格**逐字一致**（含「AI 不得为自己加配额」「跨主体不可见」「AI 用人的上下文须审批」「程序默认禁止用人的上下文」）；② `decide()` 返回 `Allow` / `NeedApproval(kind)` / `Deny(reason)` 三态，`reason` 可区分；③ 矩阵表中的每一格都能被一条测试命中，**不允许有「未覆盖」的格子**（用一张覆盖矩阵表断言 33/33） |
| **E09** | 作为人，我要 AI 的副作用动作必须我点头才能执行 | P0 | A | ① 无审批记录执行 → `Denied`，且**动作未发生**（文档 DOM 未变、无动作执行事件）；② 拒绝后同一动作**再也不能执行**（重复请求仍 `Denied`）；③ 审批记录含**审批人主体 ID**与**时间戳**（缺一即失败）；④ 批准后动作**只执行一次**（重复触发不重复执行）；⑤ `verify_approval` 为纯函数，同一日志两次调用结论相同 |

### 2.2 批次 B —— 运行期机制（文档 / 队列 / 配额 / 执行器）

| 编号 | 用户故事 | 优先级 | 批次 | 可验收判据（QA 可独立判定） |
| --- | --- | --- | --- | --- |
| **E10** | 作为 AI 主体，我不需要视觉的任务不该被布局，这样我可以跑得更便宜 | P0 | B | ① 新建的 Semantic 文档 `layout == None` 且 `frame == None`；② `ensure_layout` 之后 `layout` 变为 `Some` 且**布局树与全量布局逐节点相等**（对比 `Page::relayout` 的结果）；③ `demote` **先返回布局/帧产物**（可写入时间线）**再丢弃**，返回值非空且之后 `layout == None`；④ `elevate` **只升不降**：`elevate(L0)` 在已是 L1 时不降级；⑤ `geometry()` 在无布局时返回明确错误，不 panic |
| **E11** | 作为程序，我要能设定任务的优先级，这样紧急的任务先跑 | P0 | B | ① 出队顺序 = `(优先级降序, 提交序升序)`：构造 高/低/高 三任务，断言出队为 高1→高2→低（同优先级按提交序）；② **不抢占**：运行中的低优先级任务不被后来提交的高优先级挤掉；③ `max_concurrent` 生效：同时处于 `Running` 的任务数不超过上限（断言峰值并发数）；④ 优先级字段**必须真实存在于 Task 上**（见第 6 节 C-13：§5.1 的 `Task` 字段表当前缺 `priority`，无此字段则本条无法实现） |
| **E12** | 作为调度器，我要能计量任务的资源并在超限时终止它，这样失控任务拖不垮机器 | **P0（计量与降级）** / **P1（JobObject 子项）** / **P2（`entropy` 子项，建议移出 M5 → M8）** | B | ① `thread_cpu_time` / `process_memory` / `entropy` 在 `zl-platform/src/quota.rs` 提供**安全签名**（无 `unsafe`、无裸指针）；② 非 Windows 走 `stub.rs` 同名降级：`thread_cpu_time()` 返回 `None`、`JobObject::create` 返回错误，**且调度器在只有墙钟与文档数可用时仍能判定超限并置 `Failed`**（降级路径有独立测试）；③ Windows 下 `thread_cpu_time` 在一段忙循环后**单调不减**且末值 > 0；④ `QuotaGuard::checkpoint(meter, stage)` 在每一项配额上分别触发（≥ 5 例）；⑤ **子项判定**：Job Object 在 M5 **没有消费方**（唯一硬杀消费方是 M6 的 F13），故其验收为「`JobObject::create`/`terminate` 在 Windows 上可创建/终止一个子进程；非 Windows 返回明确错误」；⑥ **子项判定**：`entropy` 若留在 M5，须证明 M5 内有调用方，否则按第 6 节 C-01 移出 M5 |
| **E13** | 作为人，我要超配额的任务被终止，而且别的任务不受影响 | P0 | B | ① 一个 Task 的墙钟预算设为极小值（如 50 ms）并执行一个超过该预算的步，该 Task 在 **1 秒内**（用 `Clock::monotonic_ns` 测量，**不依赖墙钟**）进入 `Failed`；② 失败原因指明**具体配额项**（墙钟 / CPU / 内存 / 网络 / 并发文档），文案含配额项名；③ 时间线末条为失败事件，且**失败前后的时间线都完整保留**（不丢事件）；④ 同时运行的另一个 Task，其输出产物与「无超限对照组」**逐字节一致**；⑤ 调度决策（节点、排队时长、原因）写入时间线 |
| **E14** | 作为程序，我要能在没有窗口的机器上跑任务并拿到确定的结果 | P0 | C | ① Headless 模式**始终** `ensure_layout`（产物里必有布局树）；② 只有请求截图/视觉断言时才 `paint`（未请求时**无帧产物**）；③ **M-04 硬验收**：同一页面字节 + 同一视口 + 同一夹具字体，Headless 画布与 GUI `Page::paint` 画布**逐像素相等（容差 0）**，等价断言为两者的 PNG 字节相同；④ **S-A5**：一个 Task 的全部文档在同一节点上（M5 恒为本地）；⑤ `Kernel` 是外部唯一入口：`create_principal` / `create_task` / `submit_task` / `run_step` / `decide` / `pause_task` / `switch_mode` / `task` / `tasks` / `export_task` / `pump` 均可用 |

### 2.3 批次 C —— 编排、命令行与任务中心

| 编号 | 用户故事 | 优先级 | 批次 | 可验收判据（QA 可独立判定） |
| --- | --- | --- | --- | --- |
| **E15** | 作为人，我要确认窗口里看到的和 Headless 算出来的是同一回事 | **P1** | C | ① `WindowSet::poll_any()` 能在多窗口间取到事件；② 窗口画布与 Headless 画布的**抽样像素**一致（抽样点写死，≥ 16 点）；③ 该测试**必须标 `#[ignore]`**（需要桌面会话），且在无桌面会话的环境下**跳过而不是失败**（架构 §9.9 口径）；④ **M-04 的硬验收在 E14**，E15 只是窗口侧的抽样佐证——**M5 的完成判定不依赖 E15**（这是把 E15 降为 P1 的理由） |
| **E16** | 作为人和程序，我要用命令行建任务、查任务、导出任务 | P0 | C | ① `zhulong task` 支持 `create / list / show / cancel / export / run` 六条子命令；② **T-02 硬验收**：`render / open / dom / layout` 四条既有命令的输出基线**逐字节一致**（`crates/zhulong/tests/cli_compat.rs`）；③ 所有命令输出为**简体中文**；④ `task export` 的产物结构与 E07 一致；⑤ `task cancel` 对已处于终态的任务返回明确错误而非静默成功；⑥ 命令行错误信息含**任务 ID 或可定位信息**，不含裸枚举名 |
| **E17** | 作为人，我要有一个自己的任务中心，能看任务、能看时间线、能当场批准 | P0 | C | ① **只用块级元素 + `inline-block` + `vertical-align`** 生成 HTML，**不引入任何 GUI 框架**（`Cargo.lock` 零第三方即为证）；② HTML 由**内核自己的引擎**渲染（`StyledDocument::load` → `ensure_layout` → 绘制），断言不调用任何外部 UI 库；③ `data-action` 命中映射生效：点击行内批准按钮 → `UiAction::Approve` → Task 转 `Running`；点击拒绝 → 转 `Failed`；④ **G-01 四条验收**（判定方法见第 3 节）；⑤ 任务中心 PNG 基线入库（`tests/snapshots/task_center.png`，用 `UPDATE_SNAPSHOTS=1` 更新并随代码提交）；⑥ **M7 前语义面板与升级记录为空态**：面板渲染**明确空态文案**（非空白），且导出的任务事件清单中**不存在**升级类事件 |
| **E18** | 作为人，我要能在不打断任务的前提下换运行模式 | P0 | C | ① **M-03 硬验收**：切换**不改变 Task 状态**；② 每次切换写一条时间线（`ModeChanged{from,to,by}`）；③ 切换后同一文档的 **DOM 快照逐字节一致**；④ 人可随时在步边界切换；AI/程序仅在策略允许时可切，否则 `Denied`；⑤ 步中切换被拒且**状态不变**；⑥ 切换规则与 PRD §5.4 的表格逐行一致（5 种切换各一条测试） |

### 2.4 需求池统计

| 项 | 数 |
| --- | --- |
| 需求条目总数 | **18**（覆盖 E01–E18 全部，无遗漏、无新增编号） |
| P0 主条目 | **16**（E01–E11、E13、E14、E16、E17、E18） |
| P1 主条目 | **1**（E15）+ **1 个子项**（E12 的 Job Object） |
| P2 子项 | **1**（E12 的 `entropy`，建议移出 M5，归 M8） |
| 批次分布 | A：9 条（E01–E09）／B：4 条（E10–E13）／C：5 条（E14–E18） |

---

## 3. 验收标准矩阵

> 本节把架构与 PRD 里散落的验收编号收成一张表。**判定方法**写明 QA 怎么做；**失败判据**写明什么情况判不通过——两者都必须能被第三方独立复核。
> **口径基准**：当前实测基线为 **1102 通过 / 0 失败 / 3 忽略**（`docs/03-progress.md`，2026-11-29，`c29ffaa`）。

| 编号 | 验收内容 | 判定方法 | 失败判据 |
| --- | --- | --- | --- |
| **T-01**<br>状态机边 | PRD §4.3 的状态转移全部有测试，非法转移被拒绝 | 逐条列出状态图的 **18 条内部转移边**（`Created→Queued`、`Created→Rejected`、`Queued→Running`、`Running→Running`、`Running→WaitingForInput`、`Running→WaitingApproval`、`Running→Paused`、`WaitingForInput→Running`、`WaitingApproval→Running`、`WaitingApproval→Failed`、`Paused→Queued`、`Running→Succeeded`、`Running→Failed`、`Queued→Cancelled`、`Running→Cancelled`、`Paused→Cancelled`、`WaitingForInput→Cancelled`、`WaitingApproval→Cancelled`）与 **5 条终态边**（进入 `Succeeded`/`Failed`/`Rejected`/`Cancelled`）；每条边一个单元测试，断言**目标状态**；另加 ≥ 8 个反例 | ① 任一合法边无测试，或测试只断言「不报错」而不断言目标状态；② 任一非法边返回 `Ok`；③ `transition` 结果随调用次数变化（非常 pure）；④ 终态之后任一 `Trigger` 被接受；⑤ 状态改变而时间线**没有** `StateChange{from,to,trigger}` |
| **T-02**<br>CLI 基线一致 | `render`/`open`/`dom`/`layout` 行为不变 | `crates/zhulong/tests/cli_compat.rs`：固定输入（`examples/` 下固定页面 + 固定视口 1280×800 + 固定夹具字体 `zl-text/tests/fixtures/tiny.ttf` + 冻结时钟），对四条命令比对 **PNG 逐字节** / `dom` 文本**逐字节** / `layout` 文本**逐字节** / 退出码 / stderr 文本 | ① 任一命令输出字节不同或退出码变化；② `dom` 改走 L0 后输出有任何差异；③ 为「让基线通过」而修改了既有基线文件而未附几何/行为原因说明；④ 新增 stderr 输出（除已登记的字体提示外）；⑤ 既有 1102 个测试出现回退 |
| **T-03**<br>导出内容与字节确定性 | 每个 Task 的时间线与阶段产物可整体导出；同一输入导出结果逐字节一致 | ① 导出到目录，检查含 `manifest.json` + `artifacts/`；② `manifest.json` 含 `export_version`、`task_id`、`state`、时间线事件、资源用量、产物清单；③ 按「若产生」规则核对产物：DOM/样式必有，布局/帧仅在产生时出现；④ **冻结时钟下连续两次导出，目录内全部文件逐字节相同**（含 `manifest.json`）；⑤ 把导出结果读回，与 Task 内部状态逐字段比对 | ① 两次导出字节不同；② `manifest` 缺任一必需字段；③ 产物缺失或出现空壳文件；④ `manifest.usage` 与 Task 内部 `Usage` 不等；⑤ 导出用真实墙钟时间做时间戳，导致两次导出不同；⑥ 事件条数与时间线不符 |
| **P-01**<br>权限矩阵 | PRD §4.4 每一行每一列都有规则且有测试 | 把 §4.4 的 **11 行 × 3 主体（人/AI/程序）= 33 条规则**列成矩阵，逐条一个测试；断言结果与表格单元格**逐字一致**（`✅`→允许、`❌`→拒绝、`必须审批`→`NeedApproval`、`需作用域/需授权`→`Deny` 或 `NeedApproval`，逐格写明）；另断言「AI 不得为自己加配额」「跨主体 Task 不可见」两条易漏项 | ① 任一格无测试；② 测试结论与表格单元格不一致（例如把「AI 为自己加配额」实现为允许）；③ `decide()` 在缺省 `Grant` 下返回 `Allow`（默认必须是**拒绝或需审批**）；④ 三态之外出现第四种结论，或 `NeedApproval` 不带审批种类 |
| **P-02**<br>审批流 | 有副作用的动作必须经审批才执行 | 三个用例：(a) AI/程序主体执行有副作用动作，**无审批记录** → `verify_approval` 返回 `Denied`，且**动作未发生**（文档 DOM 前后逐字节一致、时间线无动作执行记录）；(b) 人**拒绝** → Task 转 `Failed`，之后再次请求同一动作仍被拒；(c) 人**批准** → 动作执行**恰好一次**，时间线含 `ApprovalRequested` 与 `ApprovalDecided{Approved}`，记录含审批人主体 ID 与时间戳 | ① 无记录被执行（最严重，直接判 P0 缺陷）；② 拒绝后仍能执行；③ 批准后被执行多次；④ 审批记录缺审批人或缺时间戳；⑤ 审批记录未进入时间线（无法回放） |
| **S-A2**<br>配额超限 | 超配额的任务被终止且不影响其他任务 | ① 构造 Task A：墙钟预算极小（如 50 ms）并执行超预算步；Task B 同时执行确定性输出；③ 用 `Clock::monotonic_ns` 测 A 从触发到进入 `Failed` 的耗时 **< 1 秒**（**不得用墙钟测**）；④ 断言 `FailReason` 指明具体配额项；⑤ B 的导出产物与对照组**逐字节一致**；⑥ 非 Windows 环境只查墙钟与文档数时，**仍能**把 A 判为 `Failed` | ① A 超过 1 秒才进 `Failed`；② 失败原因不含配额项名；③ B 的输出发生变化（说明超限任务影响了他人）；④ 超限后**静默降级**继续跑（未转 `Failed`）；⑤ **前置限制必须写进 M5 验收说明**：M5 的 CPU/墙钟**只能在阶段边界**检查，单阶段内部不可中断（架构 §2.3 / R1）——测试必须选一个本身在 1 秒内返回的短阶段，否则测的是布局耗时而非配额机制 |
| **S-A4**<br>就绪队列优先级 | 调度按优先级排序，同优先级按提交顺序，运行中的不被抢占 | ① 提交三个任务（优先级 高/低/高），断言出队顺序为 高1→高2→低（第二个高优先级按提交序）；② 断言运行中的低优先级任务**未被抢占**（其状态仍为 `Running`，未被打断）；③ `max_concurrent` 生效：统计同时 `Running` 的任务数峰值 ≤ 上限；④ 优先级缺省值有定义（建议 0）并有测试 | ① 出队顺序错误；② 出现抢占；③ 并发上限被突破；④ 优先级缺省值未定义或两处定义不一致；⑤ 同优先级排序不稳定（两次运行顺序不同） |
| **S-A5**<br>同节点 | 一个 Task 的全部文档在同一节点上 | ① 一个 Task 挂 2 个文档，断言两者 `node` 相同；② 断言时间线里的调度节点字段与 `Task.node` 一致；③ 断言 M5 不存在跨节点拆分路径（`NodeRef` 只有 `Local`） | ① 同一 Task 的文档落在不同节点；② 时间线节点与 `Task.node` 不一致；③ 出现可把单个 Task 拆到多节点的能力（P0 阶段禁止） |
| **M-03**<br>模式切换不改状态 | 切换不改变 Task 状态 | ① 对 `Running` 的 Task 在**步边界**调用 `switch_mode`，断言切换前后 `state` **完全相等**；② 时间线新增一条 `ModeChanged{from,to,by}`；③ 切换前后同一文档的 **DOM 快照逐字节一致**；④ 在步中调用 `switch_mode` 返回错误且状态不变；⑤ 人可切、AI/程序按策略（不允许则 `Denied`） | ① 状态被改变；② 无 `ModeChanged` 记录或缺 `by`（谁切的）；③ DOM 快照字节不同（切换触碰了 DOM）；④ 步中切换被接受；⑤ AI/程序在策略不允许时仍能切换 |
| **M-04**<br>Headless 与 GUI 画布一致 | 同页面同视口下两者一致 | 同一页面字节 + 同一视口 + 同一夹具字体，分别走 (a) GUI 路径 `Page::load` → `Page::paint` → `Canvas`，(b) Headless 路径 `run_step` → `ensure_layout` → `paint` → `Canvas`；断言两个 `Canvas` **逐像素相等（容差 0）**，等价断言为 `to_png()` 字节相同。**口径（N9）**：比较的是**内核画布**，不是屏幕像素 | ① 任一像素不同；② 测试实际比较的是屏幕像素（DPI 拉伸/合成器会引入无关差异）；③ 两条路径的视口或字体不一致（夹具未固定）导致比较无意义；④ 跳过断言「Headless 永远布局」——本条要检的是**一致性**不是**是否布局**（后者归 E14） |
| **G-01**<br>任务中心四条 | 列表/详情/时间线/行内批准 | 见下方逐条展开 | 见下方逐条展开 |

**G-01 逐条展开**

| # | 验收内容 | 判定方法 | 失败判据 |
| --- | --- | --- | --- |
| G-01-1 | 列表每行显示**主体、模式、状态**三项，且与 Task 数据一致 | 构造 ≥ 3 个不同主体 / 不同模式 / 不同状态的 Task；解析任务中心生成的 HTML，逐行取 `data-task` 对应的行文本，断言三项文案存在且与 `Kernel::task(id)` 的字段**逐一相等**（不靠肉眼看图） | ① 任一行缺三项中任一项；② 文案与 Task 数据不一致（用「同一 id 两处取值」交叉断言）；③ 列表顺序不稳定（两次渲染顺序不同） |
| G-01-2 | 语义结果面板显示最新语义快照的全部分组 | **M5 不可达**——语义快照属 M7（G01）。M5 的验收改为：**面板渲染明确的空态**（有中文说明文案，不是空白区域），且任务导出的事件清单中不存在语义产物 | ① 面板是**空白**（无任何文案）而非空态；② M5 的任务导出里**出现了**语义产物（M7 之前不应有） |
| G-01-3 | 时间线中的升级记录可展开看到原因码与触发者 | **M5 不可达**——升级由 `render_need` 产生，属 M7（G07）。M5 的验收改为：① 时间线里**不存在**升级类事件（M5 的 `TimelineKind` 无升级变体）；② 面板中升级区域显示明确空态文案 | ① M5 产出了升级事件（说明 M7 的规则引擎被提前塞进来）；② 升级区域空白无说明 |
| G-01-4 | 待审批 Task 在列表行内可直接批准或拒绝，无需进入详情 | 构造一个 `WaitingApproval` 的 Task；断言其列表行内存在带 `data-action="approve"` 与 `data-action="reject"` 的元素；模拟命中该元素 → 生成 `UiAction` → 调用内核 → 断言 Task 转 `Running`（批准）/ `Failed`（拒绝）；**全程不进入详情面板** | ① 行内无批准入口（必须进详情才能批）；② 点击后状态不变；③ 批准后动作被执行多次；④ 拒绝后仍可执行 |

---

## 4. 关键场景（端到端）

> 格式：**触发 → 期望行为 → 可观测证据**。证据一律为 QA 可独立取证的材料（时间线、导出产物、状态、命令输出、PNG 基线）。

### 场景 1：人用 GUI 打开一个任务

- **触发**：人（`PrincipalId::HUMAN`）通过 `zhulong task create --principal human --mode gui --url <页面>` 创建一个 GUI 模式的任务并提交；随后打开 `zhulong taskcenter`。
- **期望行为**：① 人主体创建的 Task **默认模式为 GUI**（Q11：人默认 GUI；AI/程序默认 Semantic——见第 6 节 C-04 关于 M5 落地的冲突）；② GUI 模式的任务，其文档**始终**布局并绘制；③ 任务中心列表该行显示「人 / GUI / 运行中」三项；④ 详情概要显示节点=本地、预算用量、步骤进度；⑤ 人可在步边界把模式切到 Headless，**状态不变**（M-03）。
- **可观测证据**：
  1. `zhulong task show <id>` 的简体中文输出含「模式：GUI」「主体：人（human）」「状态：运行中」；
  2. 导出产物的 `manifest.json` 中 `mode = "Gui"`；
  3. 时间线含该文档的 `Artifact(Layout)` 与 `Artifact(Frame)` 两条产物记录；
  4. 任务中心 PNG 基线 `crates/zl-taskcenter/tests/snapshots/task_center.png` 更新后随代码入库；
  5. 切换模式前后 DOM 快照字节一致（M-03 证据）。

### 场景 2：AI / 程序主体在 Headless 模式跑一个任务

- **触发**：程序主体通过 `zhulong task run --principal program --mode headless --url <页面>` 提交一个只含 `Navigate` 的步。
- **期望行为**：① Headless **始终**执行布局（产物里必有布局树）；② 未请求截图则**不绘制**（无帧产物），省下 L2 的代价；③ 步执行完返回 `StepReport`（含事件与用量）；④ 该 Task 的文档与同页 GUI 路径画布**逐像素一致**（M-04）。
- **可观测证据**：
  1. 时间线含 `Artifact(Layout)`，且**不含** `Artifact(Frame)`；
  2. `manifest.usage.cpu_time > 0`（CPU 时间被计量）；
  3. Headless 画布与 GUI `Page::paint` 画布逐像素相等（容差 0）的断言通过；
  4. `zhulong task show` 输出该步的步骤序号与产物摘要。

### 场景 3：程序触发需要审批的副作用

- **触发**：程序主体提交一个含「点击『提交订单』」的步。
- **期望行为**：① 权限判定返回 `NeedApproval`；② Task 由 `Running` 转 `WaitingApproval`；③ 时间线写 `ApprovalRequested{action, by}`；④ **动作未执行**（文档未变）；⑤ 步返回「等待审批」；⑥ 任务中心列表该行**行内**出现「批准 / 拒绝」；⑦ 人点批准 → Task 回 `Running`，动作执行**恰好一次**；⑧ 人点拒绝 → Task 转 `Failed`。
- **可观测证据**：
  1. 状态为 `WaitingApproval`；
  2. 时间线有 `ApprovalRequested`，且**没有**该动作的执行记录（这一条就是 P-02 的核心反证）；
  3. 任务中心 HTML 里该行含 `data-action="approve"`；
  4. 批准后时间线追加 `ApprovalDecided{Approved}` + 一条动作执行记录，审批记录含审批人 ID 与时间戳；
  5. 拒绝后状态为 `Failed`，再次请求同一动作仍被拒。

### 场景 4：任务配额超限后的失败与时间线留痕

- **触发**：创建一个墙钟预算 50 ms 的 Task，提交一个超出该预算的步；同机另有一个确定性输出的 Task 并行运行。
- **期望行为**：① 阶段边界处 `checkpoint` 判定超限 → Task 转 `Failed`，原因写明配额项；② 失败**发生在 1 秒内**（单调时钟实测）；③ 失败前后的时间线**完整保留**（含配额用量、失败原因、调度决策）；④ 另一个 Task 的输出**不受影响**。
- **可观测证据**：
  1. `zhulong task show <id>` 输出「状态：失败」「原因：配额超限（墙钟）」；
  2. 时间线末条为 `Finished(Failed(Quota(WallTime)))`；
  3. 导出产物的 `manifest.json` 中 `usage.wall_time` 与失败阈值的关系可复核；
  4. 另一 Task 的两次导出逐字节一致（对照组亦一致）。

### 场景 5：任务导出

- **触发**：`zhulong task export <id> --out <目录>`。
- **期望行为**：① 产出**一个目录**：`manifest.json` + `artifacts/*`；② `manifest.json` 含任务标识、状态、时间线事件、资源用量、产物清单与 `export_version`；③ 阶段产物按「若产生」落盘（DOM/样式必有；布局/帧视是否产生）；④ 导出内容可被 `zhulong task show` 完整读回；⑤ **冻结时钟下两次导出逐字节相同**。
- **可观测证据**：
  1. 目录清单符合约定（结构定稿见第 6 节 C-07）；
  2. 两次导出的 `diff -r` 无差异；
  3. `manifest.json` 字段齐全且 `usage` 与 `show` 输出一致；
  4. 读回校验：`show` 输出的状态、事件条数、资源用量与 `manifest` 相等。

### 场景 6：模式切换不打断任务（追加）

- **触发**：人把一个 Headless Task 切到 GUI（或反向），调用发生在步边界。
- **期望行为**：① 切换**不改变 Task 状态**；② 写一条 `ModeChanged` 时间线；③ 切换前后同一文档的 DOM 快照**逐字节一致**；④ 步中调用被拒且状态不变。
- **可观测证据**：
  1. 切换前后 `state` 相等的断言通过；
  2. 时间线出现 `ModeChanged{from,to,by}`，`by` 为发起切换的主体；
  3. 切换前后 DOM 快照字节一致；
  4. 步中调用返回明确错误，且错误后状态未变。

---

## 5. UI 设计稿：`zl-taskcenter` 任务中心（M5 最小版）

### 5.1 硬约束（决定全部结构选择）

| 约束 | 来源 | 对 UI 的直接后果 |
| --- | --- | --- |
| **只用块级元素 + `inline-block` + `vertical-align`** 生成 HTML，**不引入 GUI 框架** | 架构 §2.8；PRD Q12（工作假设已定） | 不做真正的两栏 flex 布局：左右两栏是**两个 `display:inline-block` 的块**（宽度 34% / 64%），补 `vertical-align: top`（B08，约 10 行） |
| **由内核自己的引擎渲染**（`StyledDocument::load` → `ensure_layout` → 绘制） | 架构 §2.8 | 任务中心是内核渲染 HTML 的**自举用例**；M5 无脚本 ⇒ 页面逻辑由 **Rust 控制器**承担 |
| **无 `:hover`**（选择器忽略伪类） | 架构 §2.8 | 不做悬停高亮；可点元素用 `Window::set_cursor(Hand)` 提示 |
| **无定位、无 overflow 容器** | 架构 §2.8 | 不做固定表头、不做内滚动区；整页滚动 |
| **每帧全量重排** | 架构 §2.8 | 一页几十行足够；每次事件后整页重新生成 HTML |
| **M7 前语义面板与升级记录为空态** | 架构 E17 | 两个面板必须有**明确空态文案**，不得留白 |

### 5.2 信息架构（单页四区）

```
┌──────────────────────────────────────────────────────────────────────────────┐
│ ① 顶栏：筛选条（inline-block 按钮组）                                          │
│   [全部][主体:全部][模式:全部][状态:全部]   搜索：M5 空态占位                │
├──────────────────────────────┬───────────────────────────────────────────────┤
│ ② 左栏：任务列表（34%）      │ ③ 右栏：任务详情（64%，inline-block +        │
│   每行一个块级 div            │    vertical-align:top）                        │
│   ┌────────────────────────┐ │   ┌─────────────────────────────────────────┐ │
│   │ 徽标[人] 徽标[GUI]      │ │   │ 概要（inline-block 键值对 ×2 列）        │ │
│   │ T-0042  汇总退改签规则   │ │   │  名称/主体/模式/节点/状态/预算/步骤       │ │
│   │ 步骤 7/10 · 状态：运行中 │ │   ├─────────────────────────────────────────┤ │
│   │ [批准][拒绝] ←仅待审批行 │ │   │ 语义结果面板（M5 空态）                   │ │
│   └────────────────────────┘ │   ├─────────────────────────────────────────┤ │
│   …（按最近活动排序，运行中在前）│   │ 时间线 / 动作（纯文本块级列表）           │ │
│                              │   ├─────────────────────────────────────────┤ │
│                              │   │ 网络上下文行                             │ │
│  [+ 新建任务]（M5 置灰）      │   └─────────────────────────────────────────┘ │
│                              │ ④ 底部操作：[暂停][取消][导出全部产物]        │
│                              │   [在窗口中打开]（M5 禁用，注明属 M7）        │
└──────────────────────────────┴───────────────────────────────────────────────┘
```

### 5.3 元素清单

| 区域 | 元素 | 标签/显示方式 | 关键属性 | 样式约束（只用块级 + inline-block + vertical-align） | 数据来源 | M5 状态 |
| --- | --- | --- | --- | --- | --- | --- |
| ① 顶栏 | 标题 | 块级 `div` | — | 文字样式 | 固定文案「烛龙 · 任务中心」 | ✅ |
| ① 顶栏 | 筛选按钮组 | `inline-block` 若干 `div` | `data-action="filter"`，`data-filter="principal"`，`data-value="ai"` | `display:inline-block`；选中态用背景色区分（无 `:hover`） | `TaskFilter` | ✅ |
| ① 顶栏 | 搜索框 | `inline-block` 占位块 | — | 只渲染中文占位文案 | — | ⛔ **空态**：M5 无输入事件，不提供可用的输入控件（G-01 四条不涉及搜索，不阻塞） |
| ② 列表 | 列表容器 | 块级 `div` | — | 每行 `border-bottom` | `Kernel::tasks(filter)` | ✅ |
| ② 列表 | 任务行 | 块级 `div` | `data-task="<TaskId>"` | 块级；子元素横排用 `inline-block` | `TaskSummary` | ✅ |
| ② 列表 | 主体徽标 | `inline-block` | `data-task` | 带背景色 + 中文标签「人」「AI」「程序」 | `Principal.kind` | ✅ |
| ② 列表 | 模式徽标 | `inline-block` | `data-task` | 同上；文案「GUI」「Headless」「Semantic」 | `Task.mode` | ✅ |
| ② 列表 | 状态文本 | 块级 `div`（行内） | `data-task` | **纯中文**状态词：运行中／排队中／已完成／待审批／已失败／已暂停／已取消／已拒绝 | `Task.state` | ✅ |
| ② 列表 | 名称与进度 | 块级 `div` | `data-task` | 名称一行；进度一行（步骤 n/m · 用量摘要） | `Task.name`、`Task.progress` | ✅ |
| ② 列表 | 行内批准/拒绝 | `inline-block` `div` ×2 | `data-action="approve"`／`"reject"`，`data-task`，`data-approval="<ApprovalId>"` | 带背景色；仅 `WaitingApproval` 行渲染 | `ApprovalLog` | ✅ |
| ② 列表 | 「新建任务」 | `inline-block` `div` | `data-action="create"` | **M5 置灰**并注明「M7 起可用」 | — | ⛔ 禁用占位 |
| ③ 详情 | 概要区 | 块级 `div` + `inline-block` 键值对 | — | 键值两列，`white-space: nowrap` | `Task` 字段 | ✅ |
| ③ 详情 | 语义结果面板 | 块级 `div` | — | 面板内为**空态文案** | — | ⛔ **M7 前空态**（G-01-2） |
| ③ 详情 | 时间线面板 | 块级 `div`，每事件一个块级行 | — | 纯文本：序号 + 类型 + 相对时刻 + 摘要；**M5 无升级条目** | `Timeline` | ✅（升级区域为空态，G-01-3） |
| ③ 详情 | 网络上下文行 | 块级 `div` | — | 文案：上下文名 + 归属主体 + 是否为人的上下文 | `NetworkContext` | ✅ |
| ④ 底部 | 暂停 / 取消 / 导出 | `inline-block` `div` | `data-action="pause"`／`"cancel"`／`"export"`，`data-task` | 终态任务上「暂停」置灰 | `Task.state` | ✅ |
| ④ 底部 | 「在窗口中打开」 | `inline-block` `div` | `data-action="takeover"` | **M5 禁用**并注明「人机接管属 M7」 | — | ⛔ 禁用占位（见第 6 节 C-17） |
| ④ 底部 | 「导出全部产物」 | `inline-block` `div` | `data-action="export-all"` | — | E07 | ✅ |

**字形约束（新增，来自字体现状）**：状态与徽标一律用**中文文字 + 颜色**，**不使用 `▶ ◌ ✓ ⚠` 等 Unicode 符号**——本机字体只覆盖 glyf 轮廓，符号字形不保证存在，会在基线里变成方框（PRD §9 线框用的是符号，此处偏离，理由见第 6 节 C-18）。

### 5.4 交互（Rust 控制器模型）

```
事件（鼠标点击 / 窗口事件）
        │
        ▼
TaskCenterApp::on_event()
        │
        ├─ 命中测试：hit_test(x, y) → Hit{node}
        │     └─ 沿 Dom::ancestors 向上找**最近的带 data-action 的祖先**
        │          （zl-dom 已有 attr(id, name) 与 ancestors(id)，可行）
        │
        ├─ 解析属性 → UiAction
        │     Approve{approval} / Reject{approval} / Pause{task} / Cancel{task}
        │     / Export{task} / Filter{kind, value} / Select{task} / Takeover{task}
        │
        ├─ 调用 Kernel（Kernel::decide / pause_task / cancel_task / export_task / switch_mode）
        │     └─ **权限判定在这里发生**：UiAction 先过 decide()，被拒则不执行并显示原因
        │
        └─ 无论成败 → 重新生成整页 HTML → StyledDocument::load → ensure_layout → paint
```

- **全量重排**：每次事件后整页重新生成，不做局部更新（M5 明确不做增量，M4 增量 API 与本页面无关）。
- **命中映射**：与现有 `link_at` 同构——读 `data-action` / `data-task` / `data-approval`。
- **可点提示**：命中到带 `data-action` 的元素时 `Window::set_cursor(Hand)`。
- **权限闭环**：任务中心上的每一个动作（批准、取消、暂停、切换模式）**都必须先过 `decide()`**，UI 只是入口；UI 不做「人一定可以」的假设。
- **焦点与键盘**：M5 **不做**（无输入事件路由到任务中心）。空态说明放在文档里，不占界面。

### 5.5 验收

- 生成的 HTML 中**不出现** `<script>`、外部样式表、`data:`/`http:` 资源引用；只出现块级标签与 `inline-block` 的 `div`（加少量文本节点）。
- 一次命中→动作→重绘的完整链路有测试（构造 `WaitingApproval` 任务 → 命中批准按钮 → 状态转 `Running`）。
- 任务中心 PNG 基线入库并可复现（`UPDATE_SNAPSHOTS=1` 更新，随代码提交）。

---

## 6. 需要澄清 / 存在冲突的点

> 本节是本 PRD 对架构师最重要的输入。**每条给出：出处 → 冲突内容 → 建议裁定 → 影响的任务编号**。
> 建议裁定是**需求侧建议**，最终由架构师裁定并写进架构文档；未经裁定的条目不得被当作既定事实实现。

### A. 归属与依赖类

#### C-01　`entropy` 的归属里程碑与落位文件冲突

- **出处**：架构 §7.5 E12（把 `entropy` 列入 M5 的「要做的事」，文件为 `zl-platform/src/quota.rs`）｜§3.1 `zl-platform` 行（「M8：`entropy()`」）｜§2.5 零依赖表（「平台熵 `zl_platform::entropy`（`win32.rs`，M8）」）｜§11 N5（「`zl_platform::entropy`（`win32.rs`，约 20 行）；备选 `getrandom`（需批准）」）｜§9.6 白名单表（`quota.rs` 是**安全抽象层**，`unsafe ❌`）。
- **冲突内容**：同一样东西在四处被指派到**两个不同的里程碑**（M5 vs M8）与**两个不同的文件**（`quota.rs` vs `win32.rs`）。更实质的问题是：熵源需要系统调用 → 需要 `unsafe` → 按 §9.6 与 §3.4.2 的三层分层，**`unsafe` 只能落在 L3 平台实现层文件**（`win32.rs`），因此 `quota.rs` 最多只能是**安全包装**，真正的实现必须在 `win32.rs`。
- **建议裁定**：**`entropy` 移出 M5，归 M8**（与 §3.1／§2.5／N5 三处一致）；M5 若需要随机性，改为在 `zl-task` 内用**任务 ID 计数器 + 时间**派生**非密码学**的伪随机（仅用于 ID 分配抖动，不用于令牌）。若坚持留在 M5，则落位必须是 `zl-platform/src/win32.rs`（L3，`unsafe`）+ `zl-platform/src/quota.rs`（L2 安全包装），且**必须**给出 M5 内的调用方，否则是死代码。
- **影响**：E12（子项）、F06（令牌）、H01–H03（M8 令牌/API）、N5。

#### C-02　`zl-task` 的依赖清单缺 `zl-netctx`，但 `Task` 持有 `NetworkContextId`

- **出处**：架构 §3.2（`zl-task` 依赖 `zl-json`、`zl-principal`、`zl-engine`、`zl-layout`、`zl-paint`、`zl-text`——**不含 `zl-netctx`**）｜§5.1 类图（`Task` 有字段 `+NetworkContextId network_context`）｜§9.1（`NetworkContextId` 定义在 `zl-netctx`，`u64` newtype）｜§2.7（`Task.network_context` 是 `Task::new` 的**必填参数**，恰好一个）。
- **冲突内容**：类型归属与依赖清单**互斥**——要么 `zl-task` 依赖 `zl-netctx`（则依赖清单要改），要么 `NetworkContextId` 搬家（则 §9.1 要改）。这不是风格问题，是编译期就会撞上的问题。
- **建议裁定**：**把 `NetworkContextId` 与 `TaskPolicy`/`ElevationPolicy` 一并下沉到 `zl-principal`**（它已是「主体拥有的资源 ID」的自然归属，且 `zl-netctx` 与 `zl-task` 都已依赖 `zl-principal`），`zl-task` 因此**不需要**依赖 `zl-netctx`，依赖清单保持 §3.2 原样。备选（改动最小）：`zl-task` 依赖 `zl-netctx`、`TaskPolicy` 留在 `zl-netctx`；代价是任务模型层被拖进网络栈。
- **影响**：E02、E04、E08、E10、E14、E18。

#### C-03　`TaskPolicy` 的「家」与现状不一致，且存在成环风险

- **出处**：架构 §5.1 类图（`Task` 有字段 `+TaskPolicy policy`；`TaskPolicy` 列在 `zl-task` 语境下）｜**代码事实**：`crates/zl-netctx/src/registry.rs:137-175` 已定义 `TaskPolicy { allow_human_context, allow_look, allow_model, elevation }` 与 `ElevationPolicy`，注释写明「M5 的 `zl-task` 落地前，这里先定义 `check_bind` 需要的最小子集……将来 `zl-task` 可以直接复用」；`crates/zl-netctx/src/lib.rs:27` 导出它们。｜§3.2（`zl-netctx` 依赖 `zl-net`、`zl-principal`）。
- **冲突内容**：`TaskPolicy` 现状住在 `zl-netctx`，架构把它挂在 `Task` 上。若按 §5.1 把它搬进 `zl-task`，则 `zl-netctx::check_bind` 需要 `zl-task::TaskPolicy` → `zl-netctx` 依赖 `zl-task`；而 `zl-task` 又需要 `NetworkContextId`（在 `zl-netctx`）→ **双向依赖，成环**。
- **建议裁定**：与 C-02 一并裁定——**`TaskPolicy` 与 `ElevationPolicy` 迁到 `zl-principal`**（与主体、授权同层，语义上是「主体的策略」），`zl-netctx` 与 `zl-task` 都从 `zl-principal` 取；`zl-netctx` 现有的同名类型**改为 re-export**（对外路径不变，既有调用点零改动），避免 M3 已落地的代码被破坏。
- **影响**：E08、E09、E10、E14、E18；以及已落地的 `zl-netctx`（C09 的绑定策略）。

#### C-04　`zl-task` 依赖整条渲染栈，与「上层依赖下层」的边界需要明确口径

- **出处**：架构 §3.2（`zl-task` → `zl-engine`/`zl-layout`/`zl-paint`/`zl-text`）｜§1.2「规则：上层依赖下层，下层对上层一无所知」（ASCII 图把 `zl-engine` 画在 `zl-task` 之下）｜§3.4.2（L1 内核层把 `zl-task` 与 `zl-engine`/`zl-layout`/`zl-paint`/`zl-text` 列在**同一层**）｜§2.1（`zl-task::Document` 持有 `StyledDocument`、可选 `LayoutTree`、可选 `Canvas`）。
- **冲突内容**：**不构成环**（`zl-engine` 不认识 `Task`，`zl-task` → `zl-engine` 是单向向下；E05 把 `StyledDocument` 拆进 `zl-engine` 后依然单向）。真正的口径问题是：§1.2 说「上层依赖下层」，但 §3.4.2 把这些 crate 放在**同一层**，两条规则对同一组依赖给出不同读法；且「任务模型层依赖渲染层」意味着任何只想用任务模型的消费方（M8 的 `zl-api`、M9 的 `zl-node`）都要拖进 `zl-paint`→`zl-text`/`zl-layout`→`zl-css` 整条链——与架构已登记的 R30（`zl-platform` 职责混合导致传递依赖膨胀）**同类**，但发生在 `zl-task` 上。
- **建议裁定**：**不需要改依赖方向**（依赖方向本身是对的），但需要**写明一条口径**：`zl-task` 允许依赖渲染层，是因为 `Task` 持有的是**产物**（`Arc<LayoutTree>`/`Arc<Canvas>`）而非算法；并把「`zl-task` 的公共 API 不暴露渲染算法、只暴露产物句柄」写成约束，供 M8/M9 复用。若要彻底解耦，属**范围变更**（新增 `zl-task-core` 之类），须主理人批准——本 PRD 不建议在 M5 做。
- **影响**：E05、E10、E14，以及 M8（`zl-api`）、M9（`zl-node`）的依赖取舍。

#### C-05　`JobObject`（Windows 特有）与「零平台分支」在 `zl-platform` 内部如何自洽，未写明

- **出处**：架构 §2.3（安全接口放在 `zl-platform/src/quota.rs`，其中含 `JobObject`、`entropy`；非 Windows 由 `stub.rs` 提供同名占位）｜§3.4.2（L2 平台抽象层**禁止** `cfg(target_os)`，「后端选择集中在一个函数里」，见 §3.4.4）｜§3.4.2 L3 表（L3「跨后端互相调用」为禁止项）｜§9.6 白名单表（`quota.rs` 安全、`win32.rs` 可 `unsafe`）。
- **冲突内容**：`quota.rs` 若要提供 `JobObject::create/spawn/terminate`，Windows 侧必须调用 `CreateJobObjectW`/`AssignProcessToJobObject`/`TerminateJobObject` → 需要 `unsafe` → 只能落在 `win32.rs`（L3）。于是 `quota.rs`（L2）必须**调用** L3 的实现，而 §3.4.2 规定后端选择集中在**一个**函数里、L3 之间不得互相调用——**「谁调用谁」的机制在文档中没有指定**。同时 `stub.rs` 当前是「无窗口平台的降级后端」，E12 要它再承担配额降级职责，会让一个文件承担两种降级语义。
- **建议裁定**：在 `zl-platform` 内部定一条**可执行**的结构：(a) `quota.rs` 只放**安全 trait 与纯函数**（`ResourceMeter` 的平台无关部分、`JobLimits` 数据结构、`QuotaKind` 映射）；(b) `win32.rs` / `stub.rs` 各自实现该 trait 的平台版本；(c) **后端选择的唯一函数**放在 `zl-platform/src/lib.rs`（§3.4.4 已指定「集中在一个函数里」），`quota.rs` 通过它取后端；`quota.rs` **不含任何 `cfg(target_os)`**。是否新增 `zl-platform/src/quota_impl.rs` 之类文件由架构师定，但**`unsafe` 的落点必须在 `win32.rs`**。
- **影响**：E12、E15（`window_set.rs` 同属 `zl-platform` 新增文件）、F13（M6 的 Job Object 硬杀）。

#### C-06　E12 的 Job Object 在 M5 内**没有消费方**

- **出处**：架构 §2.3 计量表（「内存/CPU（脚本进程）… M6 起每个 Task 的脚本进程放进独立 Job Object」）｜§7.5 E12（M5 就建 `JobObject`）｜§7.6 F13（M6 才有脚本进程，`JobObject::spawn` 带 Task 配额）。
- **冲突内容**：M5 唯一的「硬终止」对象是 **Task 自身**（跑在内核线程里），它**不能**被 Job Object 终止（线程无法被安全杀死，见 R1）。§2.3 里那句「另用 Job Object 给内核进程自身设总上限」在 Windows 上并非常规操作（把**当前进程**纳入 Job Object 存在嵌套 Job 与自限的约束），文档没有给出可行实现路径，也没有给出验收方式。结果是：**E12 的验收（Windows 下 `thread_cpu_time` 单调增加）完全绕开了 Job Object**，E12 造出来的这块能力在 M5 无判定依据。
- **建议裁定**：把 E12 拆成两半并写明各自的 M5 验收：**(a) 计量接口（M5，P0）**——`thread_cpu_time`/`process_memory` + `QuotaGuard::checkpoint` + 非 Windows 降级路径；**(b) Job Object（M5 内 P1，或整体推到 M6）**——M5 的验收写成「可创建/终止一个子进程」（若保留），并**明确它是为 M6 的 F13 预置**；「给内核进程自身设总上限」这条要么给出可行实现与验收，要么从 §2.3 的表里删掉，**不要留一条做不到又无人验收的承诺**。
- **影响**：E12、F13、R1、N2。

### B. 验收口径类

#### C-07　E07 的导出产物结构未定义

- **出处**：架构 §7.5 E07（「`export_task()` 产出 `manifest.json` + `artifacts/*`」）｜§9.4（「Task 导出 | `manifest.json` 里的 `export_version` | 增文件不升版；改文件格式升版」）｜§9.8（「`exports/<task_id>/`（CLI 导出默认位置）」）｜§5.1（`Artifact` 持有 `Arc<Dom/StyleTree/LayoutTree/Canvas/Json>`；`Timeline::export() -> Json`）。
- **冲突内容**：只有**文件名**被定义，**内容与结构**全未定义：`manifest.json` 的字段清单、`artifacts/` 下各产物的文件名与格式、`export_version` 的初值、**帧（Canvas）以什么形式落盘**（PNG？JSON 像素数组？）、`Dom`/`StyleTree`/`LayoutTree` 的序列化格式（JSON 化的字段清单）都没有约定。T-03 的「逐字节一致」因此**无法被独立判定**。
- **建议裁定**：M5 内先定一版 **导出格式 v1** 并写进 `zl-task` 的模块文档（建议随 `zl-json` 的 `Value` 表达）：`manifest.json` 至少含 `export_version`、`task_id`、`principal`、`mode`、`state`、`created_at_mono_ns`、`events[]`、`usage`、`artifacts[]`（每项含 `kind`/`path`/`bytes`/`sha`）；`artifacts/` 命名固定为 `dom.json`、`styles.json`、`layout.json`、`frame.png`（帧用 `zl-paint::encode_png`，**已有实现**，字节确定）；未产生的产物**不出现在 `artifacts[]` 里**。
- **影响**：E07、E16（`task export`）、E13（导出含资源用量）、G15（M7 语义入面板要复用导出结构）。

#### C-08　导出目录名与 `TaskId` 不持久化的冲突

- **出处**：架构 §9.1（「`TaskId` … **不持久化**；重启从 1 开始，导出文件里带内核启动时间区分」）｜§9.8（导出默认位置 `exports/<task_id>/`）。
- **冲突内容**：若目录名只用 `task_id`，则**第二次内核启动后的第一个任务**会与上一次运行的同名目录撞在一起，导出结果被静默覆盖或混淆；§9.1 已经意识到要用「内核启动时间」区分，但 §9.8 的目录规则没带上它。
- **建议裁定**：导出目录名改为 `exports/<task_id>-<kernel_start_id>/`，或 manifest 内固定带 `kernel_start_id` 字段并让 `task export` 默认写入**不覆盖**的目录（已存在则报错或加序号后缀）。
- **影响**：E07、E16。

#### C-09　S-A2「1 秒内」与「阶段边界才可中断」冲突；S-A2「其他 Task 不受影响」与 M5 的内存计量现实冲突

- **出处**：PRD §6.1 S-A2（「超过配额的 Task 在 1 秒内被终止并进入 `Failed`… 其他 Task 不受影响」）｜架构 §2.3 计量表（「墙钟时间 … ✅ **阶段边界**；一个阶段（如整页布局）内部不可中断」「内存（Task）… ⚠️ 仅估算 + 全局硬顶」）｜架构 R1（「S-A2 在 M5 **只对『阶段边界』成立**；一个巨大页面的单次布局可能超时」）。
- **冲突内容**：两处冲突。① **时间口径**：一个卡在长时间布局里的 Task 不可能在 1 秒内被终止——**除非**布局本身在 1 秒内返回。S-A2 的「1 秒内」在 M5 只在「被测阶段是短阶段」时成立。② **内存口径**：M5 的内存只能**估算** + 全局硬顶（Job Object 给内核进程设总上限）；**一旦触发全局硬顶，被杀的是内核进程本身**，此时**其他 Task 一并不受影响**这条承诺在内存超限场景下**不成立**。
- **建议裁定**：在 M5 的验收说明中把 S-A2 **改写成阶段边界口径**，并**点名豁免**内存场景：
  - 「墙钟/CPU 超限：在一个**短阶段**（自身耗时不超 1 秒）结束后 1 秒内进入 `Failed`；**单个长阶段内部不可中断**（R1）」；
  - 「内存超限在 M5 **只能估算 + 全局硬顶**：内核进程整体被终止，此时其他 Task **不保证**不受影响——此场景下 S-A2 的后半句不适用；硬保证推迟到 N2（Task 进程化，M9）」。
  同时，S-A2 的测试必须**写明选的是短阶段**，否则测出来的是布局耗时而非配额机制。
- **影响**：E12、E13、S-A2、验收矩阵第 6 行、R1、N2。

#### C-10　M-04 的度量口径：N9 已定但仍挂在「待明确」表里；PRD 与架构的措辞不一致

- **出处**：架构 §11 N9（「M-04…的度量口径 … 口径改为「同一 `Canvas` 字节」；窗口只做抽样（E15)」）｜架构 §0.2 与 `docs/00-overview.md` 第 77–79 行（N9 已被列为「细节，架构师已定，知会即可」；Q11 列为「可按推荐先走」）｜PRD §7.1 M-04（「同页面同视口下 Headless 截图与 GUI 截图**逐像素一致**」）｜架构 E14 验收（「同一页面 Headless 画布与 GUI `Page::paint` 画布逐像素一致」）。
- **冲突内容**：口径本身**不冲突**（画布字节一致 ⇒ 其 PNG 字节一致），但三处措辞不统一（截图 / 画布 / Canvas），且 N9 仍留在「待明确事项 N1–N21」表中（§11 的说明写「待明确项仍为 21 项」），与 overview「架构师已定」的表述**不一致**。这会让验收者以为口径还在浮动。
- **建议裁定**：在 §11 把 N9 标注为「**已裁定**」（口径 = 比较**内核画布**，不是屏幕像素；窗口只做抽样），与 N4 的标注方式一致；并把 PRD §7.1 M-04 的措辞改为「同页面同视口下，**内核画布**逐像素一致（口径见 N9）」。M5 侧据此明确：**E14 的画布对比是硬验收（无头可跑），E15 的窗口抽样是 `--ignore` 软验收，M5 完成不依赖它**。
- **影响**：E14、E15、M-04、S-A4（无）、R10。

#### C-11　E05 / E16 的验收基线数字已过期

- **出处**：架构 §7.5 E05（「现有 **109** 测试通过；`zhulong` 四条命令输出基线一致」）｜`docs/03-progress.md`（当前基线 **1102 通过 / 0 失败 / 3 忽略**，2026-11-29，`c29ffaa`）。
- **冲突内容**：「109」是 M2 时期的数字（M2 收尾时为 339），M3/M4 之后已失效 10 倍。若 QA 照字面执行「109 个测试通过」，会误判为「基线回退」或「测试被删」。
- **建议裁定**：架构 §7.5 中所有「现有 N 测试通过」的字样按**当前实测基线 1102/0/3** 更新；并遵循 `docs/03-progress.md` 的既定纪律——**基线只认 `cargo test --workspace` 的运行时 `passed`/`failed`/`ignored`，不用静态 `#[test]` 计数拼**。
- **影响**：E05、E16（及全部以「现有测试不回退」为验收的 M5 任务）。

### C. 规格缺口类

#### C-12　`TaskSpec` 被三处引用，但从未定义

- **出处**：架构 §2.1（「Semantic 模式下传入的是 **Task 的标称视口** `TaskSpec.viewport`（依赖 N3，建议默认 1280×800）」）｜§5.1（`pub fn create_task(&mut self, who: PrincipalId, spec: TaskSpec) -> Result<TaskId, KernelError>`）｜§11 N13（「`TaskSpec.timeline_policy` 可配」）。
- **冲突内容**：`TaskSpec` 是 `Kernel::create_task` 的**唯一入参**，却没有字段清单。它至少要承载：目标（`Goal`）、模式（`Mode`）、网络上下文 id、预算、优先级、标称视口、策略（`TaskPolicy`）、时间线策略。这些字段散落在 §5.1 的 `Task` 类图与正文里。
- **建议裁定**：M5 内定稿 `TaskSpec` 的字段清单（建议与 `Task` 字段一一对应 + `viewport` + `priority` + `timeline_policy`），并把它写进 §5.1；`TaskSpec` 是**创建时的输入**，`Task` 是**运行后的状态**（`Task` 里的 `state`/`usage`/`documents`/`timeline` 不由 `TaskSpec` 决定）。
- **影响**：E02、E04、E11（优先级）、E13、E14、E16、E18。

#### C-13　`Task` 缺 `priority` 字段，但 S-A4 与 E11 都依赖它

- **出处**：架构 §5.1 `Task` 类图字段表（`id/name/goal/principal/mode/level/network_context/budget/usage/state/policy/documents/timeline/parent/node/consecutive_elevations`——**无 `priority`**）｜§5.1 `TaskPolicy`（无优先级字段）｜E11（「`ReadyQueue`：`(priority desc, submitted_seq asc)`」）｜S-A4（「调度按优先级排序」）。
- **冲突内容**：优先级**没有落脚点**。`ReadyQueue` 的排序键第一项无法从 `Task` 取到；`TaskSpec` 又未定义（见 C-12）。这不是「实现细节」，是 E11/S-A4 无法开工的规格缺口。
- **建议裁定**：在 `Task`（或 `TaskSpec` + `Task`）上补 `priority: i32`（缺省 0，数值大者优先），并在 §5.1 的字段表与类图里补上；S-A4 的验收按此字段写死。
- **影响**：E11、E02、E04、E13、S-A4。

#### C-14　`Task` 缺 `step_in_progress` 字段，但 E04 与 E18 的验收依赖它

- **出处**：架构 §5.1 `Task` 字段表（无 `step_in_progress`）｜§5.1 `Task::switch_mode` 说明（「只允许在步边界（`step_in_progress == false`）」）｜E04 验收（「步中切模式被拒」）｜E18（「仅步边界」）。
- **冲突内容**：`step_in_progress` 在说明里被引用，但在类图与字段表里**不存在**——与 §5.1 里 `Goal`、`Mode`、`RenderLevel` 都有的待遇不同。若不落到字段上，「步中切模式被拒」这条验收无处判定。
- **建议裁定**：在 `Task` 补 `step_in_progress: bool`（由 `run_step` 进入/退出时置位），并明确**进入步的时机**（`run_step` 入口置 `true`，出口（含异常路径）置 `false`）。
- **影响**：E04、E13、E14、E18、M-03。

#### C-15　`Trigger` 枚举缺「创建被拒」的触发器，PRD 的 `Created → Rejected` 边无法表达

- **出处**：架构 §5.1（`pub enum Trigger { Submit, Schedule, StepDone, NeedInput, InputGiven, NeedApproval, ApprovalGranted, ApprovalRejected, Pause, Resume, Cancel, Succeed, Fail(FailReason) }`）｜PRD §4.3 状态图（`Created --> Rejected: 校验失败（目标/权限/模式非法）`）。
- **冲突内容**：PRD 有一条合法边 `Created → Rejected`，但 `Trigger` 里**没有**对应项（只能靠 `Fail(FailReason::Rejected)` 间接表达，文档未如此定义）。E03 的「18 条内部转移边逐边一个测试」在这一条上无法直接落地。
- **建议裁定**：二选一并写进 §5.1：① 在 `Trigger` 增加 `Reject(FailReason)`（语义更准）；② 或在 `FailReason` 中明确 `Rejected` 变体，并规定「`Fail(Rejected)` 是唯一允许 `Created → Rejected` 的触发器、其余状态收到它一律 `InvalidTransition`」。
- **影响**：E03、E04、T-01。

#### C-16　G-01 的第 2、3 条验收在 M5 不可达，而 PRD §7.1 未写明「M7 前为空态」

- **出处**：PRD §7.1（G-01 P0，验收要点「§9 验收」）｜PRD §9 验收（四条，含「语义结果面板显示最新语义快照的全部 schema 分组」「时间线中的每条升级记录可展开看到原因码与触发者」）｜PRD §7.2（M5 交付「任务中心最小版（G-01）」，M7 交付「任务中心显示语义结果」）｜架构 E17（「G-01 四条验收（语义面板/升级记录在 M7 前为空态）」）。
- **冲突内容**：PRD 把 G-01 整体列为 P0 且写的是 M7 才有能力实现的两条；架构已经用括号补了「M7 前为空态」，但 **PRD 没有这句限定**。验收者按 PRD 原文判会得到「M5 不可能通过」的结论。
- **建议裁定**：在 PRD §7.1 的 G-01 行补一句「**第 2、3 条在 M7 前以空态验收**」，与架构 E17 对齐；本 PRD 第 3 节已按此给出 G-01-2 / G-01-3 的 M5 版判据。
- **影响**：E17、G-01、M7 的 G15。

#### C-17　任务中心「在窗口中打开」在 PRD 线框里属于 M5，但接管能力属 M7

- **出处**：PRD §9 线框（底部操作含「[在窗口中打开]」）与 §9 区域表（「"在窗口中打开"对无窗口的 Task 是升级到 GUI」）｜PRD §7.1（**G-02 人机接管 = P1**，属 M7）｜架构 §7.7 G09（「人机接管 … M7」）｜E17（M5 的任务中心）。
- **冲突内容**：线框把该按钮画进任务中心，PRD §7.2 又把 M5 的任务中心列为 P0 交付物；若 M5 把按钮做实，就等于在 M5 交付 M7 的能力（接管依赖 Semantic 与模式升级）；若不做实，线框与实现不符。
- **建议裁定**：M5 渲染该按钮为**禁用态**并注明「人机接管在 M7 提供」（见第 5.3 节元素清单）；M7（G09）启用。M5 的 G-01 四条验收不涉及该按钮，不受影响。
- **影响**：E17、E18、G-02、G09。

#### C-18　任务中心的状态图标用 Unicode 符号（`▶ ◌ ✓ ⚠`）在当前字体能力下不可靠

- **出处**：PRD §9 线框（状态图标 `▶ ◌ ✓ ⚠`）｜`docs/03-progress.md`（本机字体只覆盖 glyf 轮廓；回归基线固定用 `tiny.ttf`，**中文渲染为方框**；CFF 轮廓字体本机无、需国产 OS 真机验证 R31/N21）。
- **冲突内容**：符号字形（U+25B6、U+25CC、U+2713、U+26A0）在中文字体的覆盖情况不保证；一旦某个符号缺字，任务中心基线里会出现方框，而且**这类缺陷不会被现有快照回归发现**（因为基线本身就是用缺字的字体生成的）。
- **建议裁定**：M5 任务中心**状态一律用中文文字 + 颜色徽标**（运行中／排队中／已完成／待审批／已失败／已暂停／已取消／已拒绝），不使用 Unicode 符号；图标化留到字体能力明确后再议。
- **影响**：E17、G-01-1、PNG 基线。

---

## 7. 风险与依赖

### 7.1 M5 范围内的风险

| # | 风险（来源） | 对 M5 的具体影响 | 本 PRD 的处置 / 需架构师确认 |
| --- | --- | --- | --- |
| M5-R1 | **线程模型无法硬杀失控 Task**（架构 R1） | S-A2 在 M5 只对「阶段边界」成立；一个巨大页面的单次布局可能超时 | **必须在 M5 验收说明中如实写明**（见 C-09）；M5 的验收用例选用短阶段 |
| M5-R2 | **Task 是否从 M5 起就跑在独立工作进程**（架构 **N2 仍未裁定**） | N2 直接决定 S-A2 能否对内存硬保证，也决定是否要把 IPC（F01–F04）提前到 M5（架构估 **工作量 +30%**） | **M5 采用「线程 + 阶段边界检查」**是架构 §11 N2 的建议值，但 N2 **尚未被用户拍板**。M5 必须显式记录这一假设；若用户要求 M5 就硬保证，M5 范围与工期都要重算——**这是 M5 开工前最需要拍板的一条** |
| M5-R3 | **GUI 与 Headless 逐像素一致受 DPI 影响**（R10 / N9） | M-04 若比较屏幕像素则验收不稳定 | 口径已定为**内核画布字节**（C-10）；E15 降为 P1 且标 `#[ignore]` |
| M5-R4 | **时间线产物占内存**（R6） | 长任务里 `Arc` 持有的布局/帧累积，内存配额自己先超 | 架构给了默认 64 MiB 上限与「落盘即丢」，但挂在 `TaskSpec.timeline_policy` 上——而 `TaskSpec` 未定义（C-12）。M5 必须让**上限可配且默认生效** |
| M5-R5 | **零依赖 JSON 的浮点格式化跨平台不一致**（R12） | 「两次导出字节一致」只在**同平台**成立；跨机回放可能失败 | T-03 的判据必须限定为「**同平台、同输入、冻结时钟**」；导出格式 v1 里浮点的写法要固定（建议：整数不带小数点；浮点用最短往返并在 manifest 标注编码约定），必要时改为定点/字符串编码 |
| M5-R6 | **`zl-platform` 职责混合导致传递依赖膨胀**（R30） | E12 再往 `zl-platform` 加 `quota.rs`，该 crate 更重 | `quota.rs` 保持**纯 std、零渲染依赖**；不因 M5 拆 crate（属范围变更） |
| M5-R7 | **任务模型层与渲染层耦合**（本次新发现，见 C-04） | M8/M9 复用 `zl-task` 时要拖进整条渲染栈 | 本期不拆；写明约束「`zl-task` 只暴露产物句柄，不暴露渲染算法」 |
| M5-R8 | **M4 遗留：GUI 外壳未消费增量 API** | 任务中心每帧全量重排；M5 的性能基线不受增量红利 | 明确列入「M5 不交付」；M5 不要求接增量，也不因此改外壳 |
| M5-R9 | **同一时间片只有一个成员改动工作区**（`docs/03-progress.md` 批次纪律） | 文档提交与代码提交必须分开；禁止 `git add -A` | 本 PRD 只新增 `docs/04-m5-prd.md` 一个文件，不动其他文件 |

### 7.2 M5 对 M6 / M7 的前置约束（**M5 必须在收尾时把这些定死**）

| 约束 | 为什么 | 影响下游 |
| --- | --- | --- |
| **M5 的公开 API 在收尾时冻结并记入文档** | M6（脚本）与 M7（语义）都要挂到 `zl-kernel` 上；M5 若留半成品接口，M6/M7 会围着不稳定的地基长 | M6 F13–F15；M7 G08 G09 |
| **`zl-json` 的 `Value` 语义与确定性写出规则定稿** | IPC 的消息体（M6 F02）、知识库记录（M7 G12）、快照格式（M7 G01）全走它 | F01 F02；G01 G12 |
| **`Artifact` 的变体集合至少预留语义快照** | M7 的 G15 要把语义结果送进任务中心与知识库，产物类型若在 M5 封死，M7 只能改公开 API | G01 G15 |
| **`Document::demote` 返回产物的形状定稿** | M7 的 G08（步末降级写时间线）直接复用 | G08 |
| **`ExtractTemplate` 的最小定义要能承载 `requires_geometry`** | M7 的 G06 会在此基础上补全；若 M5 的最小定义没有这个字段，M7 要做破坏性变更 | G06 G07 |
| **`TimelineKind` 的编号纪律：显式 `u16`、只增不复用** | 时间线事件类型会一直加（M7 的升级事件、模型调用），编号一旦复用，导出的历史产物就无法解析 | G07 G10 |
| **`switch_mode` 的规则与权限判定入口统一** | M7 的 G09（接管 = 升模式）与人机协同都靠它；「人可切、AI/程序按策略」的口径不能两处各写一份 | E18；G09 |
| **`JobObject` 的安全接口签名定稿** | M6 的 F13 要用它在 1 秒内终止失控脚本进程——这是「失控任务最常见的地方」的真正硬保证 | F13 |
| **网络上下文的绑定策略（`check_bind`）与 `TaskPolicy` 的关系定稿** | M6 的脚本 `fetch`、M7 的远端模型都要经网络上下文；策略一旦分叉，隔离会出现缺口 | F11；G11 |
| **M5 的导出格式 v1 要能被 M7 的语义产物沿用** | 任务产物、语义快照、知识库记录三者的导出结构若不统一，M8 的 API/MCP 导出要重做 | G15；H01 H05 |

### 7.3 外部依赖与前置

| 依赖 | 状态 | 对 M5 的影响 |
| --- | --- | --- |
| M3 网络栈与网络上下文（M3 批次 A–C 已落地） | ✅ 已交付 | E14 的 `DocumentLoader` 直接复用 |
| M1 TrueType（A05） | ✅ 已交付 | 任务中心的中文可正常显示（B08 `vertical-align` 亦已交付） |
| M4 增量渲染 | ✅ 已交付 | M5 **不使用**增量 API；任务中心每帧全量重排 |
| M2 布局（`vertical-align`、块级/inline-block） | ✅ 已交付 | 任务中心的两栏布局成立 |
| **第三方依赖批准（JS 引擎 / Wasm 运行时）** | ❌ 未批准 | **M5 不需要任何第三方依赖**；`Cargo.lock` 中 `source =` 保持 **0 行** |
| **N2（Task 是否进程化）** | ⚠️ **未裁定** | 直接影响 M5 的范围与工期（M5-R2），**开工前需拍板** |
| **国产 OS 真机环境（N21）** | ❌ 未提供 | M5 的任务中心/Headless 路径**不依赖**真机（无窗口环境走离屏渲染降级）；真机相关项不进 M5 验收 |
| `zhulong` 外壳与增量 API 未打通（M4 遗留） | ⚠️ 已知缺口 | 不进 M5 范围 |

---

## 附录 A：M5 需求 → 验收编号对照（便于 QA 建索引）

| 需求编号 | 覆盖的验收编号 | 批次 |
| --- | --- | --- |
| E01 | （zl-json 自测，RFC 8259 一致性） | A |
| E02 | S-A2（配额项可区分） | A |
| E03 | **T-01** | A |
| E04 | T-01、T-03、M-03 | A |
| E05 | T-02 | A |
| E06 | M-04（动作分类服务于模式选择） | A |
| E07 | **T-03** | A |
| E08 | **P-01** | A |
| E09 | **P-02** | A |
| E10 | M-04（产物层的一致性前置） | B |
| E11 | **S-A4** | B |
| E12 | S-A2 | B |
| E13 | **S-A2**、S-A5 | B |
| E14 | **M-04**、**S-A5** | C |
| E15 | M-04（窗口抽样，**软**） | C |
| E16 | **T-02**、T-03 | C |
| E17 | **G-01-1 ~ G-01-4** | C |
| E18 | **M-03** | C |

## 附录 B：本 PRD 引用的代码事实核对清单

| 事实 | 出处 | 核对结果 |
| --- | --- | --- |
| 当前基线 1102 通过 / 0 失败 / 3 忽略 | `docs/03-progress.md`（2026-11-29，`c29ffaa`） | 文档口径；本 PRD 未复跑测试 |
| 零第三方依赖（`Cargo.lock` 中 `source =` 0 行、15 个包） | `Cargo.lock` 统计 | ✅ 已核对 |
| `zl-task` / `zl-sched` / `zl-taskcenter` / `zl-json` **尚不存在** | `crates/` 目录清单 | ✅ 已核对（M5 全部为新建） |
| `Page` 的公开方法 **20 个** | `crates/zl-engine/src/lib.rs`（`load/from_dom/relayout/relayout_dirty/set_scroll/set_viewport/dom/dom_mut/reload_stylesheets/styles/layout/viewport/title/content_size/clamp_scroll/paint/canvas_background/snapshot/hit_test/link_at`） | ✅ 已核对 |
| `Page` 字段含 `last_revision`/`last_dom`/`styles_dirty`（M4 新增） | `crates/zl-engine/src/lib.rs:41-53` | ✅ 已核对；E05 拆分时必须一并安置这三个字段 |
| `TaskPolicy`/`ElevationPolicy` 现住在 `zl-netctx` | `crates/zl-netctx/src/registry.rs:137-175`；`crates/zl-netctx/src/lib.rs:27` 导出 | ✅ 已核对（C-03 的依据） |
| `check_bind` / `decide_bind` 已有四态判定 | `crates/zl-netctx/src/registry.rs:321-340` | ✅ 已核对 |
| `Dom::attr(id, name)` 与 `Dom::ancestors(id)` 存在 | `crates/zl-dom/src/lib.rs:149`、`:277` | ✅ 已核对（任务中心 `data-action` 命中映射可行） |
| `Hit { node: NodeId, rect: Rect }` | `crates/zl-engine/src/lib.rs:32-37` | ✅ 已核对 |
| `Canvas::to_png()` / `encode_png()` 存在（帧导出可用） | `crates/zl-paint/src/lib.rs:133`、`:427` | ✅ 已核对（C-07 的建议依据） |
| `zl-platform` 现有文件 `font.rs/lib.rs/path.rs/schannel.rs/stub.rs/traits.rs/win32.rs`，**无 `quota.rs`/`window_set.rs`** | `crates/zl-platform/src/` | ✅ 已核对 |
| `zl-platform` 现有公开 API：`Window`（`open/client_size/poll_event/present/set_title/set_cursor/repaint/read_pixel`）、`FontLocator`、`SystemFontLocator`、`data_dir`/`file_url_to_path`/`path_to_file_url`、`EventQueue`/`EventSink`/`EventSource`/`PlatformError`/`WindowBackend` | `crates/zl-platform/src/lib.rs:30-160` | ✅ 已核对；E12/E15 新增能力不得改动这七个 `Window` 方法的签名（架构 §3.4 已定「兼容保证」） |
| `Clock` trait 只有一个定义（住在 `zl-netctx`，`zl-kernel` re-export） | `crates/zl-kernel/src/lib.rs:41`；架构 §9.3 | ✅ 已核对；E13 的时间测量必须走 `monotonic_ns`，不得直接调 `std::time` |
| CLI 现有四条命令 `open/render/dom/layout` | `crates/zhulong/src/main.rs:74`、`:99-124` | ✅ 已核对（T-02 基线范围） |

---

*本文件为增量 PRD，不替代 `docs/01-prd.md` 与 `docs/02-architecture.md`。第 6 节的建议裁定未经架构师与主理人确认前，不得作为实现依据；确认后应回写架构文档 §7.5 / §5.1 / §11，并在 `docs/03-progress.md` 记一行指针。*
