# 烛龙浏览器 M5「任务内核」增量架构设计

| 项目 | 内容 |
| --- | --- |
| 文档版本 | **v1.3**（2026-12-01）— 修订记录见下方 |
| 作者 | 高见远（架构师） |
| 文档性质 | **M5 增量设计**。上位文档为 `docs/01-prd.md`（PRD v1.0）、`docs/02-architecture.md`（架构 v1.3）、`docs/04-m5-prd.md`（M5 增量 PRD v1.0）。本文件**不重写**上位文档，只写 M5 相对 M4 基线的增量：**裁定表、依赖图、文件清单、数据结构与接口、批次分解、共享约定**。 |
| 上游输入 | `docs/04-m5-prd.md`（许清楚，M5 增量 PRD，含 18 条需求 E01–E18 与 18 条冲突 C-01~C-18） |
| 代码基线 | M4 已结项（`c29ffaa`，文档提交 `19ee8b4`）：15 个自有 crate、**1102 通过 / 0 失败 / 3 忽略**（架构师于本设计当天在仓库工作区实测）、**零第三方依赖**（`Cargo.lock` 中 `source =` 0 行、15 个包）、`unsafe` 仅 `crates/zl-platform/src/{win32,schannel}.rs` |
| 本轮范围 | **只写 `docs/05-m5-design.md` 这一个文件**。不改任何 `.rs`、不改任何 `Cargo.toml`、不动 `docs/04-m5-prd.md` |
| 阅读对象 | 工程师（照此写码）、QA（照此验收）、主理人（拍板 §9 的待明确项） |

### 修订记录

| # | 修订 | 起因 | 影响章节 |
| --- | --- | --- | --- |
| **D-01** | `Trigger` 计数 **13 → 14**，「终态 × 触发器」用例数 **52 → 56** | C-15 新增 `Trigger::Reject(FailReason)` 后，`§5.3` 的类型定义已是 14 个变体，但 C-20 / A-6 / §4.1 仍留着新增之前的旧数 13/52。工程师按类型定义取 14 并做了 **4×14=56 组**（52 的严格超集），**不放宽验收**，处置正确 | §2.4 C-20、§4.1 测试文件、§6.1 A-6、§9.3 回写表 |
| **D-02** | `Action` 由 9 个变体**追加** 3 个（`Hover` / `Drag` / `Wheel`），共 **12** 个；含 `f32` 的类型只派生 `PartialEq` | §5.4 的 `ActionClass::NeedsLayout` 注释与 A-9 都要求 `click/hover/drag/wheel` 归入 `NeedsLayout`，但枚举草稿只列 9 个 → A-9 的三个动作无法表达。追加变体（原 9 个形状语义不变）使 A-9 可测；另 `f32` 不能派生 `Eq`，`Action`/`Step`/`TaskSpec` 的 derive 草稿也一并修正 | §4.1 文件清单、§5.4、§5.5、§5.12 类图、§6.1 A-9、§8.1 |
| **D-03** | 删除 `TimelineKind` 的 `Elevated = 9` / `Demoted = 10`；**9/10 留作 M7 保留号** | §5.6 代码块与 §5.12 类图列了这两个变体，与裁定 **C-16**「M5 的 `TimelineKind` **没有**升级变体」直接冲突；§4.1 文件清单与 A.3 C-7 本来就是按 C-16 写的。工程师按**裁定优先**不定义它们，并加了防回归测试（M5 共 11 个事件类型），处置正确 | §5.6、§5.12 类图、§8.5 |
| **D-04** | **A-10 补强**：验收必须断言时间线事件用的是**内核时钟的单调纳秒**，不是事件序号 | A6 骨架阶段 `Task::apply` 用事件数作临时单调时间源（源码注释已标明），A8（E07）必须实际替换为 `Clock::monotonic_ns()`。只判「冻结时钟下两次导出字节一致」**守不住**这条——事件序号本身也满足可复现性。补一条可判定断言（见 A-10） | §6.1 A-10、§8.4 |
| **D-05** | **`t_mono_ns` 定稿为「`Clock::monotonic_ns()` 的绝对纳秒」**，不是「相对 Task 创建」；`created_at_mono_ns` 同为绝对值 | D-04 的断言①（大基准下 `t_mono_ns > 10^15`）与 §5.6 / §8.4 的「相对创建」、manifest 示例的 `0` 直接冲突：**若真相对，首事件只能是 0 或很小的值，D-04 永远不可能成立**。取绝对值的理由：① 只有绝对值能被 D-04 判定，相对值在非推进的 `FixedClock` 下全是 0，与「用事件序号冒充时间」无法区分；② 冻结时钟下绝对值同样确定，**不破坏字节一致性**；③ 相对时长可由展示层用 `t_mono_ns - created_at_mono_ns` 现算，不必存成第二个状态源；④ 字段名 `*_mono_ns` 与 `Clock::monotonic_ns()`（进程/系统单调起点）语义一致 | §5.6 字段注释、§5.10 manifest 示例与格式表、§6.1 A-10、§8.4、§8.5 |
| **D-06** | **`zl-task` 时间源注入：字段注入，不改 `apply` 签名**（**经主理人裁定后的最终形态**） | 工程师指出：`Clock` 定义在 `zl-netctx`，而 C-04 把 `zl-task` 依赖锁死为四项。架构师曾提议「`apply`/`switch_mode` 加 `t_mono_ns`/`wall_ms` 参数 + 不存时钟」，**主理人裁定不采纳**，理由：① `apply(&Trigger)` 单参数已在 A4–A7 验收，改签名会让 `qa_m5_a4_a7.rs` 直接编译失败，违反「已验收 API 零回退」；② 构造期 `Goal::Natural` 的 `apply(Reject)` 发生在时钟注入前，字段方案的默认值 0 天然表达「未注入」（见 D-07），参数方案需哨兵值；③ 借用冲突用 `Arc::clone` 同样可解。**最终裁定**：`Task` 增加 **`clock_ns: u64` 值字段**（纯数据，可正常派生）+ **`set_clock_ns(&mut self, ns: u64)`**；**`apply(&Trigger)` / `switch_mode(to, by)` 签名保持不变**，内部用 `self.clock_ns` 写时间线，替换 A6 的 `timeline.len()` 临时源；`zl-kernel::Kernel::stamp()` 是**唯一取时点**，每次 `apply`/`switch_mode` 前注入 `clock.monotonic_ns()`。`Timeline::push` 的 `t_mono_ns: u64` 签名本来就是对的。**不**在 `zl-task` 依赖 `zl-netctx`，`Clock` 定义位置不动，依赖表仍为四项。`execute_step(..., now: &dyn Fn() -> u64)` 是**批次 B（E13）接口**，A8 不动 `zl-sched`。另：`Clock::now_ms() -> u64`，**M5 的 `wall_ms` 恒为 `None`**（内核固定写入，§8.4） | §5.5 `Task` 字段与接口、§5.8（批次 B 标注）、§5.9、§5.12 类图、§6.1 A-10、§8.4 |
| **D-07** | **构造期事件的 `t_mono_ns = 0` 合法** | `Task::from_spec` 在 `Goal::Natural` 分支会在内核注入时钟**之前**调用一次 `apply(Reject)`，此时 `clock_ns` 仍是默认值 0，该 `StateChange` 事件的时间为 0。**裁定允许**：语义是「内核尚未注入时钟」，且 0 恒定、同样可复现。内核拿到 Task 后立即 `set_clock_ns(clock.monotonic_ns())`，其后所有事件用非零绝对值。**D-04 的三条断言只针对注入后的事件**，QA 验收须显式排除构造期那一条，不得把 0 误判为「事件序号冒充时间」 | §5.5 `clock_ns` 注释、§5.10 导出格式 v1、§6.1 A-10 |
| **D-14** | **`execute_step` 用 trait 消除对 `KernelState` 的反向依赖**（批次 B 开工前的主理人裁定） | §5.8 / 4.3 的 `execute_step(state: &mut KernelState, ..., id, step, now) -> Result<StepReport, KernelError>` 有**循环依赖**：`KernelState`/`KernelError` 定义在 L5 的 `zl-kernel`，而 `execute_step` 在 L4 的 `zl-sched`，`zl-sched` 依赖表锁死 5 项、不含 `zl-kernel`；且 `KernelState` 在批次 B 时**根本不存在**（批次 C 才实现）。**裁定**：`zl-sched` 自定义 trait `StepContext`（放在 `runner.rs`），只暴露 `execute_step` 真正需要的能力——取/改 `Task`（`task(&self, id) -> Option<&Task>`、`task_mut(&mut self, id) -> Option<&mut Task>`）、写时间线（经 `task_mut`）、以及配额相关的 usage 更新；`execute_step<S: StepContext>(state: &mut S, id, step, now) -> Result<StepReport, SchedError>` 改为泛型，`SchedError` 定义在 `zl-sched`（不复用 `KernelError`）。`zl-kernel` 在批次 C 为 `KernelState` 实现 `StepContext`，依赖方向仍向下、图无环。**不新增 crate、不新增第三方依赖、不改依赖表**；批次 B 的测试用一个测试用 `StepContext` 假实现驱动 | §4.3、§5.8、§6.2 B6、§7 依赖图 |

> D-01～D-03 由批次 A 实现时发现并回传，**均为「文档与自身裁定/类型定义不一致」的订正，不改变任何裁定结论、不降低任何验收强度**（工程实现已按上述结论落地，提交 `95375c8`）。D-04～D-07 是时间源口径的主理人裁定与后续订正，**同样不改变裁定结论、不降低验收强度**：`apply(&Trigger)` 保持单参数，`Task.clock_ns: u64` 字段注入，构造期事件时间 0 合法，M5 的 `wall_ms` 恒为 `None`。

### 修订记录 · v1.3（2026-12-01）

> 来源：QA-3 批次 A 终验（提交 `28a8d85`，108 例独立验收）报出的四项口径缺口（其编号 D-3～D-7、D-9）与两条文档口径。生产源码实现经独立复验**正确**，以下裁定**只改文档口径，不改任何已验收的公开 API、数据结构、测试文件或批次划分**；需要改 PRD 措辞的只列回写清单，不动 `docs/04-m5-prd.md`。

| # | 冲突 | 裁定 | 理由 | 影响 | 需回写 PRD |
| --- | --- | --- | --- | --- | --- |
| **D-08** | PRD §4.4 行 4 AI 单元格「必须审批（**除非人预先授权到站点 + 动作类型**）」含例外分支，但 M5 的 `Grant` 只有 `caps` + `scope`，**没有站点维度**；实现中 AI 副作用动作恒 `NeedApproval`（`crates/zl-principal/src/policy.rs` 的 AI 分支） | **M5 不实现站点级预授权**，`Grant` 不加站点字段；「站点 × 动作类型」粒度归 **M8** 扩展。**替代路径**：① 程序由人显式授予 `SideEffect(kind)` + `OwnTask`/`OwnPrincipal` 作用域（PRD 行 4「必须 Task 显式声明该能力」）；② AI 用 `TaskPolicy.allow_*` 收敛可自动通过的能力，其余走 `ApprovalLog` 审批流；③ 需要「一次授权、多次免批」时授予对应 `Capability` + 作用域（不含站点粒度） | ① 站点分区语义未定义：站点怎么划分、跨站点是否同一份授权、与 `NetworkContext` 如何对应都没有口径；② 当前行为 **fail-closed**（AI 恒需审批），不实现不产生越权；③ 站点是与 `Scope` 正交的新维度，M5 硬加只会造一个没有生产者的空壳字段；④ M8 的令牌与作用域扩展是自然落点 | §5.2 的 `Grant`/`Scope` 不变、§6.1 A-11、§9.3 | **是**：§4.4 行 4 AI 列括号条款 |
| **D-09** | PRD §4.4 行 9 AI 单元格「仅自动升级（**规则触发**）或策略允许」含「规则触发」分支；M5 无规则引擎、`ActionRequest` 无触发标记，且与 C-16 / D-03「M5 无升级类 `TimelineKind`」冲突 | **M5 不提供规则触发通道**：`TimelineKind` 无 `Elevated`/`Demoted`（**9/10 留作 M7 保留号**），`ActionRequest` 不加「自动升级触发」标记；升级只能由**外部策略在步边界显式调用 `switch_mode(to, by)`**，写 `ModeChanged`，不写升级类事件。PRD 单元格收敛为「**仅策略允许**（M5 无规则引擎；规则触发归 M7）」 | ① `render_need`（R-L1/R-L2）属 M7，M5 没有规则**生产者**，加标记是空壳字段；② 升级走已有的 `ModeChanged` 时间线，与 C-16 一致，避免两套语义并存；③ 步边界约束由 `step_in_progress` + `NotAtStepBoundary` 保证（C-14），不依赖新标记；④ 收敛 PRD 后 A-11 的 33 格矩阵无需改动 | §5.2、§5.6 / §5.12（不变）、§6.1 A-11、§9.3 | **是**：§4.4 行 9 AI 列 |
| **D-10** | 设计 §5.2 注释「`Scope::Global` **仅人主体持有**」与 PRD §4.4 行 6 程序列「需作用域」互相矛盾；已验收矩阵 `qa_m5_a9_matrix.rs:174-175` 明确断言「Program + `CreateContext` + `Scope::Global` → Allow，非 Global → Deny」 | **`Scope::Global` 只由内核（`Kernel`）登记与持有，主体不可直接授予或直接持有**；§5.2 注释改为「全局（**仅内核登记与持有**；主体通过内核授予获得 Global 作用域能力，不可自行声明）」。权限矩阵说明补：PRD 行 6「程序：需作用域」= 必须由**内核**为程序主体登记 Global 作用域的 `CreateContext`/`DestroyContext` 能力。`decide()` 签名、`Grant` 结构、A-11 的 33 格矩阵**均不变**（矩阵里的 Global grant 即代表内核授予） | ① 原注释把「人默认持有 Global」误写成「只有人能持有」，与已验收矩阵直接冲突；② 若按字面「仅人」，PRD 行 6 程序列不可达，且要给 `decide()` 加「授权持有者种类」参数并改 33 格矩阵，代价大而收益为零；③「仅内核持有」保留程序经内核授权的路径，同时堵住主体自造 Global 授权（授权由内核在授予时绑定主体），符合「AI 和程序的每项能力都必须显式授予」总原则；④ 这是**调用边界约定**——`Kernel` 是向 `decide()` 传入 `grants` 的唯一合法调用方——不是类型级限制 | §5.2 注释、§6.1 A-11 说明、§9.3 | **是**：§4.4 行 6 程序列补注「由内核授予」 |
| **D-11** | `verify_approval(log, task, action, executed)` 没有审批人参数；`ApprovalLog::decide(id, outcome, by, at_ms)` 只**绑定并记录**裁决者身份并拒绝未知/重复审批 ID，**不校验 `by` 的权限**。A-12 未要求鉴权，QA-3 对抗清单提出 | **职责分离**：`ApprovalLog::decide()` 负责绑定并记录裁决者身份 + 校验审批 ID 有效性；`verify_approval` 是**纯函数**，只回答「这条动作是否存在一条已批准且未执行的记录」；**不扩大 `verify_approval` / `ApprovalLog::decide` 签名**（会破坏 A9/A10 已验收的 `qa_m5_a10_approval*.rs`）。「审批人是否有权批准」由**内核层在调用 `ApprovalLog::decide()` 之前**以 `decide()` 判定，无权则不写记录、不放行、状态不变 | ① `zl-principal` 零依赖，不持有 `PrincipalRegistry`/`TaskPolicy`，硬塞鉴权会引入依赖并破坏 C-02/C-04 的依赖收窄；② 鉴权所需上下文（审批人主体、其 grants、其 policy、目标任务）只有内核层同时具备；③ 保持纯函数可测与已验收 API 零回退；④ 边界写清后 QA 的对抗项有明确落点：内核层拒绝无权审批人，存储层忠实记录「谁在何时批了什么」 | §5.2、§5.9、§6.3 C.3 新增 C-12、§9.3 | 否 |
| **D-12** | §5.10 manifest 示例写了 `principal.kind` / `principal.name` / `viewport`，但实现只写 `principal.id` 且不写 `viewport`；`Task` 只存 `PrincipalId`，`viewport` 只在 `TaskSpec` 创建输入里。A-10 必需字段全齐，不判缺陷 | 导出格式 v1 **按已冻结实现定稿**：`principal` 只写 `{"id": N}`，**不含** `principal.kind` / `principal.name` / `viewport`；三字段列为 **M7 语义导出的扩展点**；**不改 v1 格式、不补字段、不动 A-10** | ① `zl-task` 拿不到 `PrincipalRegistry`（在 `zl-kernel`），补 kind/name 要么让导出跨 crate 依赖注册表（破坏 C-04），要么改导出 API（动 A-10 已验收）；② `viewport` 是 `TaskSpec` 的创建输入，M5 的 `Task` 不持有它，补它要改已验收的 `Task` 结构；③ v1 已冻结且 QA-3 的 108 例验证字节确定性成立，加字段会重排键序、破坏基线；④ M7 引入语义导出时天然有完整 Task 视图，扩展点归属清晰 | §5.10 示例与格式表、§6.1 A-10（不变）、§9.3 | 否 |
| **D-13** | §4.1 清单里的测试名是**主题名**（如 `policy_matrix.rs` / `approval_flow.rs`），实际落盘文件带 `qa_m5_` 前缀；评审按清单 grep 不到会误判「缺文件」 | 以**实际落盘文件**为准，§8.8 补「清单名 → 实际名」映射表；§4.1 加一句指向该表。**不改任何文件名**（改名会破坏 QA 套件与 git 历史） | ① `qa_m5_` 前缀是仓库既有惯例（M1–M4 已有 `qa_m1_`/`qa_m2_`/`qa_m3_`），跨批次可追溯；② 清单只表达「该批要覆盖哪些主题」，文件名是工程细节；③ 映射表双向可查，零代码改动 | §4.1、§8.8 | 否 |

### 约定标记

- **必须 / 应当 / 可以**分别对应验收上的**强制 / 目标 / 可选**。
- 本文引用的代码事实均已实际打开源码核对，标注 `文件:行` 或符号名。
- 本文的「裁定」是**架构师的最终结论**，与 `docs/04-m5-prd.md` 第 6 节的「建议裁定」冲突时，**以本文为准**；PRD 的对应条目需按本文回写。
- 类型/字段/方法名用英文 `snake_case` / `CamelCase`（与现有代码一致）；注释与文档用简体中文。

---

## 1. M5 设计总述

**一段话**：M5 在 M4 的「纯函数流水线 + 不可变快照」之上，加一层**单线程任务内核**：核心对象从 `tab` 换成 `Task`——一个有身份、有归属主体、有配额、有审批、有时间线、有可导出产物的执行单元；执行主体从「人」扩展为「人 + AI + 程序」，三者共用同一套 `Task` 模型，区别只在**主体**与**运行模式**两个属性。运行模式分 GUI / Headless / Semantic 三档，**模式是 Task 的属性而不是状态**，切换不改状态、只在步边界生效。M5 与 M4 的关系是**纯增量**：M4 交付的增量渲染（DOM 脏集 → 增量样式 → 增量布局 → 增量绘制）是内核**内部**的加速手段，M5 的任务内核**不使用**它——任务中心每帧全量重排，Semantic 任务按需升级渲染级别（M5 只交付 `RenderLevel` 类型与 `Document::{elevate, demote, ensure_layout, geometry}` 的**机制**，规则判定属 M7）。M5 与 M4 的真正接口只有两处：`zl-engine` 把 `Page` 拆出 `StyledDocument`（让「样式之后」这一档成立），以及 `zl-task` 持有 `Arc<LayoutTree>` / `Arc<Canvas>` 这类**产物句柄**（而不是渲染算法）。M5 的一切新增物都遵守既有三条铁律：**零第三方依赖**（JSON 自研）、**`unsafe` 只在 `zl-platform/src/` 的平台实现层**、**内核层零平台分支**。

---

## 2. 裁定表（本次设计的核心产出）

> 格式：**冲突摘要 → 裁定 → 理由 → 影响的 E 编号 → 是否需要回写 `docs/02-architecture.md`**。
> `C-19` 及以后是本轮**新发现**的缺口（PRD 第 6 节未覆盖）。

### 2.1 归属与依赖类

| # | 冲突摘要 | **裁定** | 理由 | 影响 E | 回写架构 |
| --- | --- | --- | --- | --- | --- |
| **C-01** | `entropy` 在架构里被指派到**两个里程碑（M5 vs M8）**与**两个文件（`quota.rs` vs `win32.rs`）** | **移出 M5，归 M8**（与 §2.5 / §3.1 / §11 N5 三处一致；§7.5 E12 的那一处是孤例，属笔误级不一致） | ① 熵源必须调系统调用 → 需 `unsafe` → 按 §9.6 白名单**只能落 `win32.rs`**；写进 `quota.rs`（L2 安全抽象层）会造成层次矛盾（L2 禁 `extern`/裸指针）。② **M5 内没有消费方**：令牌在 M8（H02），M5 的三个 ID（`TaskId`/`DocId`/`ApprovalId`）全是单调计数器，不需要随机性。③ M5 若需要「区分两次内核启动」，用**进程内单调的 `KernelStartId(u32)`**（每次 `Kernel::new` 递增），不需密码学随机。 | E12 子项、F06、H01–H03、N5 | ✅ §7.5 E12 行删去 `entropy`；§3.1/§2.5/§11 N5 标注「M8」不变 |
| **C-02** | `zl-task` 的依赖清单不含 `zl-netctx`，但 `Task` 持有 `NetworkContextId`（类型在 `zl-netctx`） | **`NetworkContextId` 下沉到 `zl-principal`**；`zl-netctx` 与 `zl-kernel` 改为 **re-export**，对外路径 `zl_netctx::NetworkContextId` / `zl_kernel::NetworkContextId` **都不变** | ① `zl-task` 必须持有它，而改清单 = 把网络栈拖进任务模型层。② `NetworkContext.owner` 是 `PrincipalId`（§2.7）——上下文是**主体拥有的资源**，其 ID 归主体层自洽。③ `zl-principal` **零依赖**，向下依赖无代价。④ `zl-netctx → zl-principal` **已存在**，不新增依赖边 → **无环**。 | E02、E04、E08、E10、E14、E18 | ✅ §9.1 `NetworkContextId` 行改为「`zl-principal`（`zl-netctx` re-export）」；§5.1 类图 |
| **C-03** | `TaskPolicy`/`ElevationPolicy` 现住在 `zl-netctx/src/registry.rs:137-175`，架构想挂到 `Task` 上；照搬会**成环** | **迁到 `zl-principal`**（与 C-02 同批做）；`zl-netctx` 改为 `pub use zl_principal::{TaskPolicy, ElevationPolicy};` ——**对外路径不变，既有调用点与测试零改动**（已核对 `crates/zl-netctx/tests/{isolation,qa_m3_bind_d06}.rs` 均经 `zl_netctx::` 路径导入） | ① `TaskPolicy` 语义上是**主体的策略**（允许用人的上下文 / 允许看页面 / 允许调模型 / 升级策略）。② 留在 `zl-netctx` 而 `Task` 要挂它 → `zl-task → zl-netctx`，而 `zl-netctx` 又要 `NetworkContextId` → **双向成环**（PM 的分析成立）。③ 迁到 `zl-principal` 后两端都从同一处取 → **无环**。④ 零依赖 crate 承纳它不引入任何传递依赖。**连带**：`ApprovalKind` 必须一并下沉（见 C-19）。 | E08、E09、E10、E14、E18 + 已落地的 `zl-netctx` | ✅ §5.1 类图与 §3.2 的 `zl-principal` 行 |
| **C-04** | `zl-task` 依赖整条渲染栈，与「上层依赖下层」的口径打架；R30 同类问题发生在 `zl-task` 上 | **不改依赖方向，但把「渲染层」收窄成「`zl-engine` 一个 crate」**：`zl-task` 的依赖从 §3.2 的 6 个改为 **4 个**（`zl-json`、`zl-principal`、`zl-engine`、`zl-text`），**移除** `zl-layout` 与 `zl-paint`——`LayoutTree`/`Canvas`/`Fragment`/`Style`/`Dom` 等**类型**由 `zl-engine` 统一 `pub use` 再导出。**配套硬约束**：`zl-task` 的公共 API **不得暴露任何渲染算法入口**（不得出现 `layout`/`compute_styles`/`paint_tree` 之类自由函数），只暴露**产物句柄**与 `Document::{elevate, ensure_layout, demote, geometry}` 四个**由 `zl-engine` 转发**的方法 | ① 依赖方向本来就对（`zl-task → zl-engine` 向下），真正的问题是**传递依赖膨胀**：`zl-task → zl-paint → {zl-text, zl-layout, zl-css}`。② 类型收敛到 `zl-engine` 后，M8 的 `zl-api`、M9 的 `zl-node` 复用 `zl-task` **不再拖进整条渲染链**——这是**减少**耦合，不是新增。③ `zl-engine` 本就同时依赖 `zl-layout` 与 `zl-paint`，加再导出**不增加任何依赖边**。④ 解耦到 `zl-task-core` 属**范围变更**（增 crate 数），须主理人批准，**M5 不做**。 | E05、E10、E14；M8 H01、M9 I02 | ✅ §3.2 `zl-task`/`zl-sched` 行；§3.1 `zl-engine` 行加「再导出产物类型」 |
| **C-05** | `JobObject`（Windows 特有）与「零平台分支」在 `zl-platform` 内部如何自洽，未写明 | **见下方「C-05 的可执行结构」**（本表下方单独展开） | —— | E12、E15、M6 F13 | ✅ §2.3、§3.4.2、§9.6 白名单表 |
| **C-06** | E12 的 Job Object 在 M5 **没有消费方**（唯一硬杀消费方是 M6 的 F13） | **留，但降为 P1，验收明确写成「为 M6 的 F13 预置」**；**同时删掉**架构 §2.3 里「另用 Job Object 给**内核进程自身**设总上限」这一条 | ① 接口必须**在 M5 定稿**（PRD §7.2 已把「`JobObject` 的安全接口签名定稿」列为 M5 收尾必须定死的一条，M6 的 F13 直接依赖它）；M5 之后再定，F13 就要改已冻结的公开 API。② 成本低（`win32.rs` 约 150 行 `unsafe`，一处 `extern` 块）。③ 推走 → F13 开工时重新设计接口，返工在更贵的时刻。④ 「给内核进程自身设总上限」把当前进程放进 Job Object 存在嵌套 Job 与自限约束，**没有可行实现路径也没有验收方**——属于「做不到又无人验收的承诺」，删掉。内存硬顶口径改为：**M5 只做估算 + 阶段边界判定**，进程级硬顶推迟到 N2（M9 进程化）。 | E12、F13、R1、N2 | ✅ §2.3 表（删一行 + 改「内存（Task）」行）、§7.5 E12 行 |

#### C-05 的可执行结构（本条必须逐字照做）

```
crates/zl-platform/src/quota.rs     （L2 安全抽象层，**始终编译**）
    · QuotaBackend  trait          —— 平台无关的计量接口契约
    · Job           trait          —— 平台无关的作业句柄契约
    · JobObject     struct         —— 安全门面（持 Box<dyn Job>）
    · JobLimits     struct         —— 纯数据结构
    · ProcessMemory struct         —— 纯数据结构
    · UnsupportedQuota struct      —— **零系统调用的空实现**（降级后端）
    · thread_cpu_time() / process_memory() —— 自由函数，转发到 crate::quota_backend()

crates/zl-platform/src/win32.rs     （L3 平台实现层，**在 unsafe 白名单内**）
    · Win32Quota  impl QuotaBackend
    · Win32Job    impl Job        —— CreateJobObjectW / SetInformationJobObject /
                                     AssignProcessToJobObject / TerminateJobObject /
                                     QueryInformationJobObject / GetThreadTimes /
                                     GetProcessMemoryInfo 的 unsafe 调用
                                     （每个 unsafe 块前必须有 // SAFETY:）

crates/zl-platform/src/stub.rs      （L3 降级后端，**保持只做窗口，不掺配额**）

crates/zl-platform/src/lib.rs       （**唯一**允许出现平台分支的地方）
    · fn quota_backend() -> &'static dyn QuotaBackend
        #[cfg(windows)]     { &win32::QUOTA_BACKEND }
        #[cfg(not(windows))] { &quota::UNSUPPORTED_QUOTA }
      —— 与既有的 open_platform_window() 同构
```

**为什么降级后端放 `quota.rs` 而不是 `stub.rs`**：PM 的顾虑成立——`stub.rs` 是「无窗口平台降级后端」，再加配额降级会让一个文件背两种降级语义。但 `UnsupportedQuota` 只有 `None` 与 `Err(PlatformError::Unsupported)`，**不含任何系统调用**，属于 L2 允许的「平台无关实现」（§3.4.2 的 L2 允许项）。放在 `quota.rs` 还带来一个额外好处：**降级路径的测试与平台无关**（在 Windows 上也能跑「非 Windows 降级」的用例）。

**护栏自证（`crates/zl-platform/tests/cross_platform.rs` 继续全绿，`IMPL_WHITELIST` 一个字都不用改）**：

| 规则 | `quota.rs` | `win32.rs` | `stub.rs` | `lib.rs` |
| --- | --- | --- | --- | --- |
| R1 `unsafe` 边界 | 无 `unsafe` ✅ | 白名单内 ✅ | 无 `unsafe` ✅ | 无 ✅ |
| R2 平台分支边界 | 无 `cfg(...)` ✅ | 在 `zl-platform/src/` 前缀下 ✅ | 同左 ✅ | 同左 ✅ |
| R4 平台环境变量 | 不读 ✅ | 不读 ✅ | 不读 ✅ | 不读 ✅ |
| R5 系统调用绑定 | 无 `extern`/`#[link]` ✅ | 白名单内 ✅ | 无 ✅ | 无 ✅ |
| R6 `unsafe` 块带 `// SAFETY:` | —— | **每个新增 `unsafe` 块必须带** ✅ | —— | —— |

**硬保证**：`quota.rs` 内**不出现 `unsafe`、不出现 `cfg(target_os)`/`cfg(windows)`/`cfg(unix)`/`cfg(target_family)`、不读平台环境变量**。

### 2.2 验收口径类

| # | 冲突摘要 | **裁定** | 理由 | 影响 E | 回写架构 |
| --- | --- | --- | --- | --- | --- |
| **C-07** | E07 的导出产物结构未定义（只有文件名，内容/格式全未约定） | **导出格式 v1 定稿**，见 §5.9「导出格式 v1」。要点：`manifest.json` 字段清单固定；产物命名 `artifacts/dom-<doc_id>.json` / `styles-<doc_id>.json` / `layout-<doc_id>.json` / `frame-<doc_id>.png`；**帧用 PNG**（`zl_paint::Canvas::to_png()`，已核对 `crates/zl-paint/src/lib.rs:133`，编码器用 stored deflate → **逐字节确定** ✅）；未产生的产物**不出现在 `artifacts[]` 里，也不落空壳文件** | 「逐字节一致」只有结构定稿后才可被独立判定。产物名带 `doc_id` 是因为一个 Task 有 0..n 个文档（PRD §4.1），固定名 `dom.json` 无法表达多文档 | E07、E16、E13 | ✅ §5.1、§9.4（`export_version` 初值 = 1） |
| **C-08** | 导出目录名只用 `task_id`，与「`TaskId` 不持久化、重启从 1 开始」冲突 | 目录名 = `exports/<task_id>-<kernel_start_id>/`；`kernel_start_id` = **进程内**单调计数（`KernelStartId(u32)`，每次 `Kernel::new` 递增）；**不引入墙钟**（墙钟会破坏字节确定性）。跨进程重名由**「非空目录不覆盖」**兜住：`TaskExport::write_to` 遇非空目录返回 `Err(ExportError::DirNotEmpty)`，CLI 提供 `--force` 覆盖 | §9.1 说「导出文件里带内核启动时间区分」，但墙钟时间进入 manifest 会让「两次导出逐字节相同」在**跨 Kernel 实例**时失效。改成进程内计数器后：**同一 Kernel 内两次导出必然逐字节相同**（跨实例用不同目录比对即可）。「不覆盖」是安全兜底：宁可报错也不静默覆盖用户的目录 | E07、E16 | ✅ §9.1、§9.8（`exports/<task_id>-<kernel_start_id>/`） |
| **C-09** | S-A2「1 秒内终止」与「只在阶段边界检查」冲突；「其他 Task 不受影响」与 M5 内存只能估算的现实冲突 | **M5 内的可判定验收写法**（四条，见 §6.3 批次 B 的验收清单）：① **阶段边界限定**——超限判定只发生在步与步之间，用例必须选一个**自身耗时不超 1 秒的短阶段**；② **1 秒用 `Clock::monotonic_ns()` 测**（不是墙钟），断言 `< 1_000_000_000 ns`，且该用例**不能用冻结时钟**（冻结时钟测不出耗时）；③ **内存场景豁免**——M5 的内存只能**估算**，**没有进程级硬顶**，故「其他 Task 不受影响」**只对墙钟/CPU/网络流量/并发文档数四项成立**；内存项只判「估算值超 `max_memory_bytes` → 阶段边界转 `Failed(Quota(Memory))`」，**不判「不影响他人」**；④ **单阶段内部不可中断**是 M5 的**已知限制**（R1），不是缺陷，必须写进验收说明 | 这不是「把标准放宽」，而是把标准**落到可测的粒度**：不写清楚，验收者会拿一个 3 秒的布局当用例，然后测出的是布局耗时而不是配额机制 | E12、E13、S-A2、R1、N2 | ✅ §2.3 表「内存（Task）」行、§10 R1 |
| **C-10** | N9（M-04 度量口径）已定但仍挂在 §11「待明确」表；PRD 与架构措辞不统一（截图/画布/Canvas） | **改判 N9 为「已裁定」**：口径 = 「比较**内核画布**（`Canvas` 字节 / `to_png()` 字节），**不是屏幕像素**；窗口只做抽样（E15）」。与 N4 的标注方式一致。§11 表头说明改为「N4、N9、N2 已裁定；其余 18 项待明确」 | 与 §0.2「架构师已定，知会即可」的表述对齐，消除「口径还在浮动」的误读。M5 侧据此明确：**E14 的画布对比是硬验收（无头可跑）；E15 的窗口抽样是 `#[ignore]` 软验收，M5 完成不依赖它** | E14、E15、M-04、R10 | ✅ §11 N9 行 + 表头说明 |
| **C-11** | 架构 §7.5 E05 的「现有 109 测试通过」是 M2 时期的旧数 | **更新为实测基线 1102 / 0 / 3**。口径 = `cargo test --workspace --offline` 输出里**全部** `test result:` 行的 `passed`/`failed`/`ignored` **求和**；**不许**用 `git grep -c "#\[test\]"` 静态计数拼（`docs/03-progress.md` 的既定纪律）。**架构师于 2026-11-29 在仓库工作区实测：`passed=1102 failed=0 ignored=3`**（HEAD `19ee8b4`，工具链 rustc 1.100.0 / edition 2021，`CARGO_INCREMENTAL=0`） | 「109」与实际差 10 倍；照字面执行会误判「基线回退」或「测试被删」 | E05、E16 及全部以「现有测试不回退」为验收的 M5 任务 | ✅ §7.5 E05 行；§2.1 末句「现有 109 个测试不动」 |

### 2.3 规格缺口类

| # | 冲突摘要 | **裁定** | 理由 | 影响 E | 回写架构 |
| --- | --- | --- | --- | --- | --- |
| **C-12** | `TaskSpec` 被三处引用但从未定义 | **字段清单定稿**（见 §5.5）：`name` / `goal` / `principal` / `mode` / `network_context` / `budget` / `priority` / `viewport` / `policy` / `timeline_policy`。**不含** `state`/`usage`/`documents`/`timeline`/`parent`/`node`/`level`——这些由内核在运行期决定。`TaskSpec` 是**创建时的输入**，`Task` 是**运行后的状态** | `TaskSpec` 是 `Kernel::create_task` 的唯一入参；没有字段清单，E11（优先级）、E13（配额）、E18（模式）都无法开工 | E02、E04、E11、E13、E14、E16、E18 | ✅ §5.1 |
| **C-13** | `Task` 缺 `priority`，S-A4/E11 无处取排序键 | 字段名 **`priority`**，类型 **`i32`**，缺省 **0**，**数值大者优先**。落在**两处**：`TaskSpec.priority`（创建输入）与 `Task.priority`（运行期只读镜像，S-A4 的排序键从这里取）。**进入时机** = 创建时由 `TaskSpec.priority` 写入；**M5 不提供改优先级的 API**。**缺省值的唯一定义处** = `TaskSpec::default()` 里的 `priority: 0` | ① E11 ④ 明确要求「优先级字段必须真实存在于 Task 上」。② `i32` 留足上下调空间，缺省 0 便于「不设即普通」。③ 排序的**第二关键字** `submitted_seq` 由 `ReadyQueue` 在**入队时**分配，**不是 `Task` 的字段**——它属于队列的内部状态，不进 Task 模型 | E11、E02、E04、E13、S-A4 | ✅ §5.1 `Task`/`TaskSpec` 字段表 |
| **C-14** | `Task` 缺 `step_in_progress`，E04/E18「步中切模式被拒」无处判定 | 字段名 **`step_in_progress`**，类型 **`bool`**，缺省 **`false`**。只落在 `Task` 上（**不进 `TaskSpec`**——它是运行期状态）。**进入时机** = `Kernel::run_step` 的**第一行**（任何动作执行之前）置 `true`；**退出时机** = `run_step` 的**所有出口**（正常 / `Err` / 等待审批）置 `false`。实现上用 **`StepGuard`（RAII）**：`run_step` 开头 `let _guard = task.begin_step();`，`_guard` drop 时置回 `false`——这样**任何提前 return 与 panic-unwind 路径都不会漏掉**。**唯一消费方** = `Task::switch_mode`，在 `step_in_progress == true` 时返回 `Err(TaskError::NotAtStepBoundary)`（与 `InvalidTransition` **区分开**，E04 ② 要求可区分） | ① 说明里被引用但字段表里不存在 → 是规格缺口不是实现细节。② RAII 守卫是唯一能保证「所有出口都复位」的做法；手写 `set(false)` 一定会漏一条 early-return | E04、E13、E14、E18、M-03 | ✅ §5.1 `Task` 字段表 |
| **C-15** | `Trigger` 缺「创建被拒」的触发器，PRD §4.3 的 `Created → Rejected` 边无法表达 | **新增 `Trigger::Reject(FailReason)`**，并规定：① `Created → Rejected` 的**唯一**合法触发器是 `Trigger::Reject(reason)`；② `FailReason` **不新增** `Rejected` 变体（避免与 `Trigger::Reject` 语义重复），定稿为 `Quota(QuotaKind)` / `ApprovalRejected` / `GoalUnsupported` / `ModeInvalid` / `PermissionDenied` / `StepFailed(String)` / `Internal(String)`；③ `Trigger::Fail(FailReason)` **只允许** `Running → Failed`，其它状态收到一律 `InvalidTransition` | PM 给的两个选项里，① 语义更准：`Reject` 是「创建被拒」，`Fail` 是「执行失败」，两者在时间线上要能被机器区分（导出格式 v1 的 `events[].data.trigger` 直接写触发器名） | E03、E04、T-01 | ✅ §5.1 `Trigger` 签名 |
| **C-16** | G-01 的第 2、3 条在 M5 不可达，PRD 未写「M7 前为空态」 | **确认 PRD 的做法**，并把口径写死：① G-01-2（M5 版）——语义结果面板渲染**明确空态文案**（简体中文，非空白）；导出的任务事件清单中**不存在**语义产物。② G-01-3（M5 版）——时间线里**不存在**升级类事件；**这一条由类型系统保证**（M5 的 `TimelineKind` **没有**升级变体），因此它是**构造性**的、不需要运行时断言；但**必须有一条测试**断言 `TimelineKind` 的变体集合里没有升级类（防止 M7 之前误加） | 把「不可达」变成「构造上不可能」，验收从「运行时检查」降级为「编译期事实 + 一条防回归测试」 | E17、G-01 | ✅ §5.1 `TimelineKind`；§7.5 E17 行 |
| **C-17** | 任务中心「在窗口中打开」在 PRD 线框里属于 M5，但接管能力属 M7 | **渲染为禁用态 + 中文原因文案**：元素仍然渲染（带 `data-action="takeover"`），但带 `data-disabled="1"` 与文案「人机接管在 M7 提供」。**命中映射必须忽略禁用元素**——命中到禁用元素**不产生** `UiAction::Takeover`，光标不变手型。验收：HTML 里该元素存在且带禁用标记；模拟命中它 → **不**产生 `UiAction`；M5 的任何路径都**不**触发接管语义 | 线框与实现必须对齐：按钮在（视觉一致），但不可用（语义诚实）。「禁用元素不产生动作」这条必须可判定，否则「点了没反应」与「没接上」分不清 | E17、E18、G-02、G09 | ✅ §2.8 表格；§7.5 E17 行 |
| **C-18** | 任务中心状态图标用 Unicode 符号（`▶ ◌ ✓ ⚠`）在当前字体能力下不可靠 | **确认**。所有状态/徽标一律用**中文文字 + 背景色**。把「不用符号」变成**可判定**的三条口径：① 任务中心生成的 HTML 里**不得出现** U+25A0–U+25FF（几何图形）、U+2600–U+26FF（杂项符号）、U+2713/U+2714/U+2717（勾叉）区段的字符；② 状态集合**固定为 8 个中文词**：运行中 / 排队中 / 已完成 / 待审批 / 已失败 / 已暂停 / 已取消 / 已拒绝；③ 这条同时**保护 PNG 基线**——夹具字体 `tiny.ttf` 只覆盖 glyf 轮廓，符号缺字会渲染成方框，而**基线本身就是用缺字字体生成的 → 快照回归发现不了** | 「基线自洽但实际不可读」的缺陷是最难发现的一类；从源头禁止符号比事后修基线便宜 | E17、G-01-1、PNG 基线 | ✅ §2.8；§7.5 E17 行 |

### 2.4 本轮新发现的缺口（PRD 第 6 节未覆盖）

| # | 缺口 | **裁定** | 理由 | 影响 E | 回写架构 |
| --- | --- | --- | --- | --- | --- |
| **C-19** | **`ApprovalKind` 的归属没定**：架构 §5.1 的 `Capability::SideEffect(ApprovalKind)` / `Decision::NeedApproval(ApprovalKind)` 在 `zl-principal`，但 `ApprovalKind` 现定义在 `crates/zl-netctx/src/registry.rs:59`。若 `TaskPolicy` 迁到 `zl-principal` 而 `ApprovalKind` 留在 `zl-netctx`，则 `zl-principal` 要么依赖 `zl-netctx`（而 `zl-netctx` 依赖 `zl-principal` → **成环**），要么出现**两个同名不同义的 `ApprovalKind`** | **`ApprovalKind` 与 `TaskPolicy`/`ElevationPolicy`/`NetworkContextId` 一并下沉到 `zl-principal`**；`zl-netctx` 改为 re-export（对外路径 `zl_netctx::ApprovalKind` 不变，已核对 `crates/zl-netctx/tests/{isolation,qa_m3_bind_d06}.rs` 均经该路径导入） | 审批流（E09）与绑定流（E08/`check_bind`）必须用**同一个** `ApprovalKind`，否则「AI 用人的上下文要审批」这条在两处会得到不同的审批种类 | E08、E09 + 已落地的 `zl-netctx` | ✅ §5.1；§3.2 `zl-principal` 行 |
| **C-20** | **终态计数口径不一致**：PRD E03 ③ 与验收矩阵 T-01 都写「**5 个终态**」，但只列出 **4** 个（`Succeeded`/`Failed`/`Rejected`/`Cancelled`）。架构 §5.1 的 `TaskState` 共 10 个变体，终态确实是 4 个 | **M5 的终态是 4 个**：`Succeeded` / `Failed` / `Rejected` / `Cancelled`。PRD 里的「5」是笔误，验收按 **4 个终态** 写。验收形式：**4 个终态 × 全部 14 个 `Trigger` 变体 = 56 组**，一律返回 `InvalidTransition`——这是一条**可机械生成**的测试。原稿的「13 / 52」是 C-15 新增 `Trigger::Reject(FailReason)` **之前**的旧计数；以 **14 / 56** 为准（修订 D-01） | 把「5」原样写进验收会让人以为漏了一个终态；写清是 4 个 + 笛卡尔积全测，才既准确又可判定 | E03、T-01 | ✅ §7.5 E03 行；PRD 需回写 |
| **C-21** | **导出产物需要 Dom/Style/Layout 的 JSON 序列化器，而三个 crate 都没有**：`crates/zl-dom/src/lib.rs` 的 `Dom.nodes` 私有、`crates/zl-css/src/style.rs` 的 `StyleTree.styles` 私有、`crates/zl-layout/src/lib.rs` 的 `LayoutTree` 只有 `fragments()` 与 `dump()`；三个 crate **都不依赖 `zl-json`** | **序列化器放在数据所在的 crate**（数据与它的序列化在一起，避免「字段加了但导出忘了加」）：`zl-dom::Dom::to_json(&self) -> zl_json::Value`；`zl-css::StyleTree::to_json(&self, dom: &Dom) -> zl_json::Value`（`zl-css` 已依赖 `zl-dom` ✓）；`zl-layout::LayoutTree::to_json(&self) -> zl_json::Value`。三个 crate 各加一行 `zl-json.workspace = true`（`zl-json` **零依赖**，不产生任何环）。`zl-task/src/export.rs` 只做**组装**。帧不需要 JSON（`Canvas::to_png()` 已有） | ① `zl-json` 零依赖 → 加它不引入任何第三方包，护栏规则 ③ 不受影响。② **不改**这三个 crate 的任何既有公开 API（只**新增** `to_json`）→ MG1「不倒退」风险为零。③ 放数据侧，将来 `Style` 加字段时导出不会漏 | E07、E16 | ✅ §4 文件清单；§3.1 三行 |
| **C-22** | **N2（Task 是否从 M5 起就跑在独立工作进程）** 长期挂在待明确表，直接决定 S-A2 能否对内存硬保证、以及 IPC 是否要提前到 M5 | **正式裁定：M5 用「线程 + 阶段边界检查」，不进程化。** 理由：① **代价**——进程化要把 F01–F04（`zl-ipc` 的帧/消息/传输/端点，架构估 M5 工作量 **+30%**）提前到 M5，而 F01–F04 是 M6 脚本进程的底座；提前做意味着在「还不知道脚本协议长什么样」时先把协议冻结，M6 返工概率反而上升。② **收益不足**——M5 的任务本身是**纯函数流水线**，布局/样式/绘制/提取都是「输入 → 输出」的短阶段，**每个阶段边界都是天然检查点**；墙钟/CPU/网络流量/并发文档数**四项**都能在阶段边界硬判，只有**内存**做不到（线程的 `Arc` 无法被外部回收）。③ **内存硬保证推迟的代价可控**——M5 内存口径定为「估算 + 阶段边界判定」，超限即在下一阶段边界转 `Failed(Quota(Memory))`；真正的进程级硬顶在 M6（F13 的 Job Object）与 M9（Task 整体进程化）落地。④ 这正是架构 §11 N2 的建议值，本次只是把它从「建议」升格为「**已裁定**」，消除 M5 开工前最大的不确定性（PRD M5-R2）。**影响面（必须写进 M5 验收说明与 README 限制段）**：超配额的任务「1 秒内进入 `Failed`」**只对阶段边界成立**；「其他 Task 不受影响」在**内存超限**场景下**不成立**；Task 的**取消**在 M5 是**协作式**的（置 `Cancelled`，当前阶段跑完后不再进下一步，不是立刻抢占） | 见 §9 风险 R-M5-1 | E12、E13、E14、S-A2、R1 | ✅ §11 N2 改判「已裁定」；§2.3 表 |
| **C-23** | `Task.level` 语义含混：`RenderLevel` 是**文档级**的量（PRD §5.1：级别是「流水线阶段」的刻度），但一个 Task 有 0..n 个文档，各文档级别可以不同 | **`Task.level` 降级为「Task 的渲染级别上限」**，由 `Task.mode` **唯一决定**（`Semantic → L0`、`Headless → L2`、`Gui → L3`）；**不作为独立字段存储**，改为 `Task::level(&self) -> RenderLevel` 的**派生只读**方法，避免与 `mode` 不同步。各文档的实际级别由 `Document::level()` 承担 | 把它存成独立字段就多了一个可能与 `mode` 不一致的状态源；派生方法从根上消除不一致 | E04、E10、E14、E18 | ✅ §5.1 `Task` 字段表（删 `level` 字段，加 `level()` 方法） |

### 2.5 裁定表索引（回写清单）

| 需要回写 `docs/02-architecture.md` 的位置 | 涉及裁定 |
| --- | --- |
| §2.3 计量表（删「内核进程自身总上限」行；改「内存（Task）」行） | C-06、C-09、C-22 |
| §2.8 任务中心 UI 表（状态词、禁用态、无 Unicode 符号） | C-17、C-18 |
| §3.1 现有 crate 改造表（`zl-engine` 再导出、`zl-dom`/`zl-css`/`zl-layout` 加 `to_json`、`zl-platform` 加 `quota.rs`） | C-04、C-05、C-21 |
| §3.2 新增 crate 表（`zl-task` 依赖收窄为 4 个；`zl-principal` 承接 ID 与策略） | C-02、C-03、C-04、C-19 |
| §4 文件清单（`zl-json`/`zl-task`/`zl-sched`/`zl-taskcenter` 四个新 crate + 五个被改造 crate 的 M5 新增文件） | 全部 |
| §5.1 任务内核类图与签名（`TaskSpec`/`Task`/`Trigger`/`Transition`/`Budget`/`Usage`…） | C-12、C-13、C-14、C-15、C-16、C-23 |
| §7.5 M5 任务表（E01–E18 的文件、验收、依赖） | 全部 |
| §9.1 ID 分配表（`NetworkContextId` 换家） | C-02 |
| §9.6 白名单表（`quota.rs` 职责不变，确认） | C-05 |
| §10 风险表（新增 M5 专属风险） | §9 |
| §11 待明确表（N2、N9 改判为已裁定；表头计数） | C-10、C-22 |
| §2.6 追加裁定（QA-3 终验反馈） | D-08～D-13 |

### 2.6 QA-3 终验反馈的追加裁定（D-08～D-13）

> 这六条来自 QA-3 的批次 A 终验，**全部是「PRD 单元格写了例外/分支，但 M5 数据模型没有对应概念」的口径缺口**；方向都是 fail-closed，生产源码经独立复验正确。**不改变任何裁定结论、不改任何已验收 API、不改批次划分与基线预期**。完整的冲突 / 裁定 / 理由见顶部「修订记录 · v1.3」。

| # | 一句话裁定 | 是否改代码 | 是否需回写 PRD |
| --- | --- | --- | --- |
| **D-08** | M5 **不实现站点级预授权**，`Grant` 保持 `caps` + `scope`；站点 × 动作类型粒度归 M8，替代路径为 `TaskPolicy` + 显式授权 + 审批流 | 否 | 是（行 4 AI 列） |
| **D-09** | M5 **无规则触发通道**：无 `Elevated`/`Demoted`，9/10 为 M7 保留号；升级由外部策略在步边界显式 `switch_mode`，写 `ModeChanged` | 否 | 是（行 9 AI 列） |
| **D-10** | `Scope::Global` **仅内核登记与持有**，主体不可直接授予/持有；`decide()` 签名与 33 格矩阵不变 | 否（只改注释与矩阵说明） | 是（行 6 程序列） |
| **D-11** | **职责分离**：`ApprovalLog::decide()` 绑定并记录裁决者身份，`verify_approval` 只验「有无批准记录」；审批人鉴权由内核在写记录前完成，两个签名都不扩大 | 否（内核层要求落在批次 C） | 否 |
| **D-12** | 导出格式 v1 **按已冻结实现定稿**：不含 `principal.kind` / `principal.name` / `viewport`；列为 M7 语义导出扩展点 | 否 | 否 |
| **D-13** | 测试文件名以**实际落盘**为准，§8.8 补「清单名 → 实际名」映射表，不改名 | 否 | 否 |

---

## 3. crate 依赖图（M5 完成后的形态）

> **自证无环**：本图是**有向无环图**。验证方法见图后的「环检查」。

```mermaid
flowchart TD
    %% ===== L0 底层（纯函数）=====
    GEOM[zl-geom]
    DOM[zl-dom]
    HTML[zl-html]
    CSS[zl-css]
    TEXT[zl-text]
    LAYOUT[zl-layout]
    PAINT[zl-paint]
    INFLATE[zl-inflate]
    JSON[zl-json ★新增]

    %% ===== 引擎与平台 =====
    ENGINE["zl-engine ★改造<br/>+styled.rs +paint.rs<br/>+再导出产物类型"]
    PLATFORM["zl-platform ★改造<br/>+quota.rs +window_set.rs"]

    %% ===== 网络 =====
    NET[zl-net]
    PRINCIPAL["zl-principal ★改造<br/>+ids.rs +policy.rs +approval.rs"]
    NETCTX["zl-netctx ★改造<br/>类型下沉后改 re-export"]

    %% ===== 任务内核 =====
    TASK["zl-task ★新增<br/>Task · 状态机 · 步 · 时间线 · 导出"]
    SCHED["zl-sched ★新增<br/>ReadyQueue · QuotaGuard · execute_step"]
    KERNEL["zl-kernel ★改造<br/>Kernel · Headless · 事件循环"]
    TASKCENTER["zl-taskcenter ★新增<br/>任务中心 HTML + 控制器"]
    ZHULONG["zhulong ★改造<br/>task 子命令 + taskcenter"]

    %% ===== 依赖边 =====
    DOM --> GEOM
    HTML --> DOM
    CSS --> DOM
    CSS --> GEOM
    TEXT --> GEOM
    LAYOUT --> DOM
    LAYOUT --> CSS
    LAYOUT --> TEXT
    LAYOUT --> GEOM
    PAINT --> GEOM
    PAINT --> CSS
    PAINT --> LAYOUT
    PAINT --> TEXT
    PAINT --> HTML
    ENGINE --> DOM
    ENGINE --> HTML
    ENGINE --> CSS
    ENGINE --> TEXT
    ENGINE --> LAYOUT
    ENGINE --> PAINT
    ENGINE --> GEOM

    DOM -.->|C-21 to_json| JSON
    CSS -.->|C-21 to_json| JSON
    LAYOUT -.->|C-21 to_json| JSON

    NET --> INFLATE
    NET --> PLATFORM
    PRINCIPAL --> JSON
    NETCTX --> NET
    NETCTX --> PRINCIPAL

    TASK --> JSON
    TASK --> PRINCIPAL
    TASK --> ENGINE
    TASK --> TEXT

    SCHED --> TASK
    SCHED --> PRINCIPAL
    SCHED --> PLATFORM
    SCHED --> JSON
    SCHED --> TEXT

    KERNEL --> TASK
    KERNEL --> SCHED
    KERNEL --> PRINCIPAL
    KERNEL --> NETCTX
    KERNEL --> NET
    KERNEL --> PLATFORM
    KERNEL --> ENGINE
    KERNEL --> JSON
    KERNEL --> TEXT

    TASKCENTER --> ENGINE
    TASKCENTER --> TASK
    TASKCENTER --> PRINCIPAL
    TASKCENTER --> PLATFORM
    TASKCENTER --> PAINT
    TASKCENTER --> TEXT

    ZHULONG --> KERNEL
    ZHULONG --> TASK
    ZHULONG --> TASKCENTER
    ZHULONG --> ENGINE
    ZHULONG --> PLATFORM
    ZHULONG --> TEXT
    ZHULONG --> GEOM
    ZHULONG --> CSS

    classDef new fill:#e8f5e9,stroke:#2e7d32,stroke-width:2px
    classDef changed fill:#fff3e0,stroke:#ef6c00,stroke-width:2px
    class JSON,TASK,SCHED,TASKCENTER new
    class ENGINE,PLATFORM,PRINCIPAL,NETCTX,KERNEL,ZHULONG changed
```

**环检查（自证）**：按拓扑层次逐层看，**每条边的终点都在起点之前的层**：

| 层 | crate | 只依赖 |
| --- | --- | --- |
| L0-a | `zl-geom` | （无） |
| L0-b | `zl-dom`、`zl-html`、`zl-inflate` | `zl-geom`（及本层） |
| L0-c | `zl-css`、`zl-text` | L0-b + `zl-geom` |
| L0-d | `zl-layout` | `zl-dom`/`zl-css`/`zl-text`/`zl-geom` |
| L0-e | `zl-paint` | `zl-layout`/`zl-css`/`zl-text`/`zl-html`/`zl-geom` |
| L0-f | `zl-json` | （无） |
| L1 | `zl-engine` | L0 全部（不含 `zl-json`） |
| L1 | `zl-platform` | `zl-paint`、`zl-text` |
| L2 | `zl-net` | `zl-inflate`、`zl-platform` |
| L2 | `zl-principal` | `zl-json` |
| L3 | `zl-netctx` | `zl-net`、`zl-principal` |
| L4 | `zl-task` | `zl-json`、`zl-principal`、`zl-engine`、`zl-text` |
| L4 | `zl-sched` | `zl-task`、`zl-principal`、`zl-platform`、`zl-json`、`zl-text` |
| L5 | `zl-kernel` | `zl-task`、`zl-sched`、`zl-principal`、`zl-netctx`、`zl-net`、`zl-platform`、`zl-engine`、`zl-json`、`zl-text` |
| L5 | `zl-taskcenter` | `zl-engine`、`zl-task`、`zl-principal`、`zl-platform`、`zl-paint`、`zl-text` |
| L6 | `zhulong` | `zl-kernel`、`zl-task`、`zl-taskcenter`、`zl-engine`、`zl-platform`、`zl-text`、`zl-geom`、`zl-css` |

**没有任何一条边指回更早的层 → 图无环。** 三处关键点：

1. **`zl-task` 不依赖 `zl-netctx`** → `NetworkContextId` 必须下沉（C-02），否则这条边会形成 `zl-task ↔ zl-netctx`。
2. **`zl-netctx` 与 `zl-task` 都只向下依赖 `zl-principal`** → `TaskPolicy`/`ElevationPolicy`/`ApprovalKind` 必须下沉（C-03、C-19），否则 `zl-netctx` 要依赖 `zl-task`。
3. **`zl-task` 不依赖 `zl-layout`/`zl-paint`**（C-04）→ 产物类型经 `zl-engine` 再导出，M8/M9 复用 `zl-task` 时不再拖进整条渲染链。

**相对 M4 的依赖变化（逐条）**：

| crate | M4 现状 | M5 之后 | 变化 |
| --- | --- | --- | --- |
| `zl-principal` | 无依赖 | `+ zl-json` | 新增 |
| `zl-netctx` | `zl-net`、`zl-principal` | 不变（类型下沉后仍 re-export） | 依赖边不变 |
| `zl-task` | — | `zl-json`、`zl-principal`、`zl-engine`、`zl-text` | **新增**（比 §3.2 少 `zl-layout`/`zl-paint`） |
| `zl-sched` | — | `zl-task`、`zl-principal`、`zl-platform`、`zl-json`、`zl-text` | 新增（比 §3.2 多 `zl-text`） |
| `zl-kernel` | `zl-net`、`zl-netctx`、`zl-principal`、`zl-platform` | `+ zl-task`、`zl-sched`、`zl-json`、`zl-engine`、`zl-text` | 新增 5 条 |
| `zl-taskcenter` | — | `zl-engine`、`zl-task`、`zl-principal`、`zl-platform`、`zl-paint`、`zl-text` | 新增（与 §3.2 一致） |
| `zl-engine` | 6 个 | 不变（**只加 `pub use` 再导出，不加依赖**） | 依赖边不变 |
| `zl-platform` | `zl-paint`、`zl-text` | **不变** | 依赖边不变（`quota.rs` 只用 `std`） |
| `zl-dom`/`zl-css`/`zl-layout` | — | `+ zl-json` | 新增 3 条（均为 `zl-json`，零依赖） |
| `zhulong` | `zl-css`、`zl-engine`、`zl-geom`、`zl-kernel`、`zl-paint`、`zl-platform`、`zl-text` | `+ zl-task`、`zl-taskcenter` | 新增 2 条 |

**零第三方依赖的保证**：`zl-json` 是自研 crate（零依赖），M5 新增的**全部**依赖边都指向仓库内 crate。`Cargo.lock` 的 `source =` 行数**保持 0**、包数从 **15 增至 19**（新增 `zl-json`、`zl-task`、`zl-sched`、`zl-taskcenter`）。CI 作业 `check-deps` 的白名单**不变**。

---

## 4. 文件清单（精确到文件粒度）

> 路径相对仓库根。`★` = M5 新增文件；`●` = M5 修改的既有文件。**四个新 crate 全部新建，零第三方依赖。**

### 4.1 `zl-json`（★ 新 crate，零依赖）

| 路径 | 职责 |
| --- | --- |
| `crates/zl-json/Cargo.toml` | crate 清单：包名/版本/许可用 workspace 字段；`[dependencies]` **为空**；`[lints] workspace = true` |
| `crates/zl-json/src/lib.rs` | crate 根：`#![forbid(unsafe_code)]` + `#![warn(missing_docs)]`；模块声明与公共再导出；`Value` 的 `Display`（紧凑写法） |
| `crates/zl-json/src/value.rs` | `Value` 枚举（`Null`/`Bool`/`Int(i64)`/`Float(f64)`/`String`/`Array(Vec<Value>)`/`Object(Vec<(String, Value)>)`——**对象用 `Vec` 保插入序**）、`Object` 的插入序辅助方法、`Value::as_*` 取值器、`PartialEq`（`Int(1) != Float(1.0)`） |
| `crates/zl-json/src/parse.rs` | RFC 8259 解析器：字符串（`\uXXXX` 转义 + 代理对）、数字（**整数与浮点分离**，`1` 与 `1.0` 解析成不同变体）、字面量、数组、对象；**深度上限 128**（超出返回 `Err(ParseError::DepthExceeded)`）；拒绝尾随逗号、非法数字字面量、单引号、未加引号的键 |
| `crates/zl-json/src/write.rs` | 确定性写出：`to_string(&Value) -> String` 与 `to_writer(&Value, &mut Vec<u8>)`；对象**按插入序**输出；字符串转义规则固定（`"`/`\`/控制字符用 `\u00XX`，其余原样）；**浮点用最短往返表示**（Rust `{}` 对 `f64` 的最短往返），整数不带小数点 |
| `crates/zl-json/tests/conformance.rs` | RFC 8259 正例/反例分组用例；深度 > 128 被拒；代理对；`\u` 转义；非法数字字面量；尾随逗号被拒；**同一输入连续两次写出字节完全相同**；**对象键保插入序**（写出后重解析，键序不变）；`Int(1)` 与 `Float(1.0)` 写出字节不同 |

### 4.2 `zl-task`（★ 新 crate）

| 路径 | 职责 |
| --- | --- |
| `crates/zl-task/Cargo.toml` | 依赖：`zl-json`、`zl-principal`、`zl-engine`、`zl-text`（**不含** `zl-layout`/`zl-paint`，见 C-04） |
| `crates/zl-task/src/lib.rs` | crate 根；模块声明；公共再导出（`Task`、`TaskSpec`、`TaskState`、`Trigger`、`Budget`、`Usage`、`QuotaKind`、`Mode`、`RenderLevel`、`Action`、`Step`、`StepEvent`、`Timeline`、`Artifact`、`TaskExport`…）；**再导出 `zl_engine` 的产物类型**（`LayoutTree`/`Canvas`/`Dom`/`StyleTree`/`Fragment`/`Viewport`/`Hit`）与 `zl_text::TextEngine` |
| `crates/zl-task/src/id.rs` | `TaskId(u64)`、`DocId(u32)`（均 `#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]`）；`IdAllocator`（单调分配，**不复用**） |
| `crates/zl-task/src/budget.rs` | `Budget`、`Usage`、`QuotaKind`、`Usage::exceeded(&Budget) -> Option<QuotaKind>`；`QuotaKind` 的**中文标签**（用于错误文案与 CLI 输出） |
| `crates/zl-task/src/state.rs` | **纯函数状态机**：`TaskState`、`Trigger`、`FailReason`、`InvalidTransition { from, trigger }`、`transition(from, trigger) -> Result<TaskState, InvalidTransition>`；**不依赖任何可变全局状态** |
| `crates/zl-task/src/level.rs` | `Mode`（`Semantic`/`Headless`/`Gui`）、`RenderLevel`（`L0`/`L1`/`L2`/`L3`）、`Mode::level_upper_bound()`、`RenderLevel` 的中文标签 |
| `crates/zl-task/src/action.rs` | `Action` 枚举共 **12 个变体**（`Navigate`/`Click`/`Type`/`Scroll`/`Extract`/`Wait`/`Look`/`Screenshot`/`CallApi` + 追加的 `Hover`/`Drag`/`Wheel`，D-02）、**动作分类纯函数** `classify(action) -> ActionClass`（`NeedsLayout` / `ScrollOnly` / `NeedsPaint` / `None`）、`ActionClass` 的规则码（R-L1-b / R-L1-e / R-L2-a / —） |
| `crates/zl-task/src/step.rs` | `Step { seq, actions, template }`、`StepEvent` 枚举（`LayoutDependency`/`NetRequest`/`DomMutation`/`Timer`/`ModelCall`）、`ExtractTemplate` **最小定义**（含 `requires_geometry: bool` —— M7 的 G06 要在此基础上补全，M5 必须预留） |
| `crates/zl-task/src/document.rs` | `Document`（持有 `StyledDocument` + `Option<Arc<LayoutTree>>` + `Option<Arc<Canvas>>`）、`LevelChange`、`GeometryView`；`elevate`/`ensure_layout`/`demote`/`geometry` 四个方法（**全部转发给 `zl-engine`**，本 crate 不含渲染算法） |
| `crates/zl-task/src/task.rs` | `Task`（PRD §4.1 全部字段 + `priority` + `step_in_progress` + **`clock_ns: u64`**）、`TaskSpec`、`TaskPolicy`（**从 `zl-principal` 再导出**，不重复定义）、`TimelinePolicy`、`Goal`、`TaskError`；`attach_document`/`apply`/`switch_mode`/`begin_step`（`StepGuard`）+ **`set_clock_ns(ns)`**。**`apply(&Trigger)` / `switch_mode(to, by)` 签名不变**（D-06 最终形态） |
| `crates/zl-task/src/timeline.rs` | `Timeline`、`TimelineEvent`、`TimelineKind`（**显式 `u16` 编号，只增不复用**；M5 共 **11** 个变体，**无升级变体**，9/10 留作 M7 保留号，D-03）、`Timeline::push`/`export`；字节上限策略（`TimelinePolicy::max_artifact_bytes`，默认 64 MiB，超限只记摘要） |
| `crates/zl-task/src/export.rs` | **导出格式 v1**：`Artifact`、`ArtifactKind`、`TaskExport { manifest: Json, files: Vec<ExportFile> }`、`ExportFile { path, bytes }`、`TaskExport::write_to(dir)`（**非空目录不覆盖**）、`fnv1a64` 校验和、`manifest` 组装 |
| `crates/zl-task/tests/state_machine.rs` | 状态机集成测试：18 条边逐边一个用例、≥8 个反例、**4 终态 × 14 触发器 = 56 组**笛卡尔积 |
| `crates/zl-task/tests/export_v1.rs` | 导出格式 v1 的往返与字节一致性测试 |

### 4.3 `zl-sched`（★ 新 crate）

| 路径 | 职责 |
| --- | --- |
| `crates/zl-sched/Cargo.toml` | 依赖：`zl-task`、`zl-principal`、`zl-platform`、`zl-json`、`zl-text` |
| `crates/zl-sched/src/lib.rs` | crate 根；模块声明；再导出 `ReadyQueue`、`QuotaGuard`、`ResourceMeter`、`execute_step` |
| `crates/zl-sched/src/queue.rs` | `ReadyQueue`：`push(task_id, priority)`（分配 `submitted_seq`）、`pop() -> Option<ReadyEntry>`、**排序键 `(priority desc, submitted_seq asc)`**、**不抢占**、`max_concurrent` 峰值统计 |
| `crates/zl-sched/src/quota.rs` | **调度器侧**（与 `zl-platform/src/quota.rs` 分工）：`ResourceMeter` trait、`QuotaGuard { budget, usage }`、`QuotaGuard::checkpoint(&mut self, meter, stage) -> Result<(), QuotaExceeded>`、`QuotaExceeded { kind, limit, used }`、`Stage` 枚举（`Load`/`Style`/`Layout`/`Paint`/`Extract`/`Step`） |
| `crates/zl-sched/src/runner.rs` | **【批次 B / E13】**`execute_step(k: &mut KernelState, id: TaskId, step: Step, now: &dyn Fn() -> u64) -> Result<StepReport, KernelError>`（`now` 是**方法参数**、纯 std；A8 不改本文件）：**每个阶段后 `checkpoint`**；超限 → `Fail(Quota(kind))` + 写时间线；调度决策（节点/排队时长/原因）写时间线；`StepReport { events, usage, waiting }` |
| `crates/zl-sched/tests/ready_queue.rs` | 出队顺序、不抢占、并发上限、缺省优先级 |
| `crates/zl-sched/tests/quota_guard.rs` | 5 项配额各自触发一次；降级路径仍能判墙钟与文档数 |

### 4.4 `zl-taskcenter`（★ 新 crate）

| 路径 | 职责 |
| --- | --- |
| `crates/zl-taskcenter/Cargo.toml` | 依赖：`zl-engine`、`zl-task`、`zl-principal`、`zl-platform`、`zl-paint`、`zl-text` |
| `crates/zl-taskcenter/src/lib.rs` | crate 根；模块声明；再导出 `TaskCenterApp`、`TaskCenterView`、`UiAction` |
| `crates/zl-taskcenter/src/view.rs` | `TaskCenterView`：**从内核状态生成的只读视图模型**（列表行、详情概要、语义面板空态、时间线行、底部操作项）——**不含 HTML 字符串**，便于测试直接断言「行里有主体/模式/状态三项」 |
| `crates/zl-taskcenter/src/html.rs` | `render_html(&TaskCenterView) -> String`：**只用块级 `div` + `inline-block` + `vertical-align`**；**禁止** `<script>`、外部样式表、`http:`/`data:` 资源引用；**禁止** Unicode 符号（见 C-18）；`data-action`/`data-task`/`data-approval`/`data-disabled` 属性 |
| `crates/zl-taskcenter/src/actions.rs` | `UiAction` 枚举（`Approve`/`Reject`/`Pause`/`Cancel`/`Export`/`ExportAll`/`Filter`/`Select`/`Takeover`）、**命中映射** `hit_action(dom, node) -> Option<UiAction>`（沿 `Dom::ancestors` 向上找最近的带 `data-action` 的祖先；**禁用元素不产生动作**）、`TaskFilter` |
| `crates/zl-taskcenter/src/app.rs` | `TaskCenterApp`：`on_event` → 命中测试 → `UiAction` → **过 `decide()` 权限判定** → 调 `Kernel` → **无论成败重新生成整页 HTML** → `StyledDocument::load` → `ensure_layout` → `paint`；`hit_test`/`set_cursor(Hand)` |
| `crates/zl-taskcenter/tests/snapshot.rs` | 任务中心 PNG 基线（`tests/snapshots/task_center.png`，`UPDATE_SNAPSHOTS=1` 更新）；命中→动作→重绘全链路测试；**禁用元素不产生动作**的测试；HTML 里无 Unicode 符号的断言 |

### 4.5 `zl-principal`（● 改造）

| 路径 | 职责 |
| --- | --- |
| `crates/zl-principal/Cargo.toml` | **+** `zl-json.workspace = true` |
| `crates/zl-principal/src/lib.rs` | crate 根；模块声明；再导出（新增 `NetworkContextId`、`ApprovalId`、`TaskPolicy`、`ElevationPolicy`、`ApprovalKind`） |
| `crates/zl-principal/src/ids.rs` | **★新增**：`NetworkContextId(u64)`（**从 `zl-netctx` 迁入**，对外路径不变）、`ApprovalId(u64)`；单调分配器 |
| `crates/zl-principal/src/policy.rs` | **★新增**：`Capability`、`Grant`、`Decision`、`DenyReason`、`TaskPolicy`、`ElevationPolicy`（**后两个从 `zl-netctx` 迁入**）、`decide()` |
| `crates/zl-principal/src/approval.rs` | **★新增**：`ApprovalKind`（**从 `zl-netctx` 迁入**）、`ApprovalRequest`、`ApprovalRecord`、`ApprovalLog`、`verify_approval()` |
| `crates/zl-principal/tests/policy_matrix.rs` | **权限矩阵 33 条规则逐条一个用例** + 覆盖矩阵表断言 33/33 |
| `crates/zl-principal/tests/approval_flow.rs` | 无记录不执行 / 拒绝后不可执行 / 批准只执行一次 / 记录含审批人与时间戳 |

### 4.6 `zl-netctx`（● 改造：类型下沉后改 re-export）

| 路径 | 职责 |
| --- | --- |
| `crates/zl-netctx/src/lib.rs` | **●** `pub use zl_principal::{NetworkContextId, TaskPolicy, ElevationPolicy, ApprovalKind};`——**对外路径全部不变**；删除本地定义后的重复导出 |
| `crates/zl-netctx/src/registry.rs` | **●** 删除 `TaskPolicy`/`ElevationPolicy`/`ApprovalKind` 的**本地定义**，改为 `use zl_principal::{...}`；`check_bind`/`decide_bind` 的**签名与行为不变** |
| `crates/zl-netctx/src/context.rs` | **●** `NetworkContextId` 的本地定义改为再导出 `zl_principal::NetworkContextId`（`pub struct NetworkContextId(pub u64)` 的**元组字段保持 `pub`**，既有构造点 `NetworkContextId(999)` 零改动） |
| `crates/zl-netctx/tests/isolation.rs` | **不改**（已核对：经 `zl_netctx::` 路径导入） |
| `crates/zl-netctx/tests/qa_m3_bind_d06.rs` | **不改**（同上） |

### 4.7 `zl-engine`（● 改造：E05 拆分）

| 路径 | 职责 |
| --- | --- |
| `crates/zl-engine/src/styled.rs` | **★新增**：`StyledDocument { dom, stylesheets, viewport, styles }`；`load`/`from_dom`/`restyle`/`set_viewport`/`dom`/`dom_mut`/`reload_stylesheets`/`styles`/`viewport`/`title`/`ensure_layout`/`paint`/`hit_test`/`content_size`；**`load` 不需要 `TextEngine` 参数**（E05 ①） |
| `crates/zl-engine/src/paint.rs` | **★新增**：三个自由函数 `paint_styled(&StyledDocument, &LayoutTree, &mut Canvas, scroll, text, background)`、`hit_test(&LayoutTree, x, y, scroll) -> Option<Hit>`、`content_size(&StyledDocument, &LayoutTree) -> (f32, f32)` |
| `crates/zl-engine/src/lib.rs` | **●** `Page` 改为「`StyledDocument` + `LayoutTree`」两层组合；**20 个既有公开方法签名与行为全部不变**（`load`/`from_dom`/`relayout`/`relayout_dirty`/`set_scroll`/`set_viewport`/`dom`/`dom_mut`/`reload_stylesheets`/`styles`/`layout`/`viewport`/`title`/`content_size`/`clamp_scroll`/`paint`/`canvas_background`/`snapshot`/`hit_test`/`link_at`）；**新增** `pub use` 再导出产物类型（`Dom`/`NodeId`/`NodeKind`/`Style`/`StyleTree`/`LayoutTree`/`Fragment`/`Canvas`/`Viewport`/`Hit`）；M4 的 `last_revision`/`last_dom`/`styles_dirty` 三字段**一并安置到 `StyledDocument`** |
| `crates/zl-engine/tests/styled_document.rs` | **★新增**：`StyledDocument::load` 不传文本引擎即可用；`Page` 20 方法的**签名快照测试**（编译期 + 文档字符串断言） |

### 4.8 `zl-dom` / `zl-css` / `zl-layout`（● 改造：只加 `to_json`）

| 路径 | 职责 |
| --- | --- |
| `crates/zl-dom/Cargo.toml` | **●** `+ zl-json.workspace = true` |
| `crates/zl-dom/src/lib.rs` | **●** 新增 `pub fn Dom::to_json(&self) -> zl_json::Value`（**既有公开 API 一个不动**） |
| `crates/zl-css/Cargo.toml` | **●** `+ zl-json.workspace = true` |
| `crates/zl-css/src/style.rs` | **●** 新增 `pub fn StyleTree::to_json(&self, dom: &Dom) -> zl_json::Value` 与 `Style::to_json(&self)`（**既有公开 API 一个不动**） |
| `crates/zl-layout/Cargo.toml` | **●** `+ zl-json.workspace = true` |
| `crates/zl-layout/src/lib.rs` | **●** 新增 `pub fn LayoutTree::to_json(&self) -> zl_json::Value`（**既有公开 API 一个不动**） |

### 4.9 `zl-platform`（● 改造：E12 配额）

| 路径 | 职责 |
| --- | --- |
| `crates/zl-platform/src/quota.rs` | **★新增**：L2 安全抽象层。`QuotaBackend` trait、`Job` trait、`JobObject` 安全门面、`JobLimits`、`ProcessMemory`、`UnsupportedQuota`（降级后端）、`thread_cpu_time()`、`process_memory()`。**零 `unsafe`、零 `cfg(target_os)`、零环境变量** |
| `crates/zl-platform/src/win32.rs` | **●** 新增 `Win32Quota`（`impl QuotaBackend`）与 `Win32Job`（`impl Job`）；新增 `extern "system"` 块（`CreateJobObjectW`/`SetInformationJobObject`/`AssignProcessToJobObject`/`TerminateJobObject`/`QueryInformationJobObject`/`GetThreadTimes`/`GetProcessMemoryInfo`/`ResumeThread`）；**每个 `unsafe` 块前有 `// SAFETY:`**（护栏 R6） |
| `crates/zl-platform/src/stub.rs` | **不改**（保持只做窗口；配额降级放在 `quota.rs` 的 `UnsupportedQuota`） |
| `crates/zl-platform/src/lib.rs` | **●** 新增 `fn quota_backend() -> &'static dyn QuotaBackend`（**唯一**新增的平台分支点，与 `open_platform_window` 同构）；`pub mod quota;` + 再导出 `JobObject`/`JobLimits`/`ProcessMemory` |
| `crates/zl-platform/src/window_set.rs` | **★新增**：多窗口集合 `WindowSet`（`open`/`poll_any`/`close`/`len`）——E15a 的承载物；**只做窗口聚合，不含任何内核语义** |
| `crates/zl-platform/tests/cross_platform.rs` | **不改**（`IMPL_WHITELIST` 无需变更）——护栏继续全绿 |

### 4.10 `zl-kernel`（● 改造：E14/E18）

| 路径 | 职责 |
| --- | --- |
| `crates/zl-kernel/Cargo.toml` | **●** `+ zl-task`、`zl-sched`、`zl-json`、`zl-engine`、`zl-text` |
| `crates/zl-kernel/src/lib.rs` | **●** 再导出 `Task`/`TaskSpec`/`TaskState`/`TaskView`/`TaskSummary`/`TaskFilter`/`Mode`/`Step`/`StepReport`/`KernelError`；`Clock`/`FixedClock`/`SystemClock`/`NetworkContextId` 的**既有再导出路径不变** |
| `crates/zl-kernel/src/kernel.rs` | **●** `Kernel` 的 M5 子集：`create_principal`/`create_network_context`/`create_task`/`submit_task`/`run_step`/`decide`/`pause_task`/`resume_task`/`cancel_task`/`switch_mode`/`task`/`tasks`/`export_task`/`pump`；`KernelConfig`、`KernelError`；**任务注册表**（`TaskId → Task`） |
| `crates/zl-kernel/src/loader.rs` | **不改**（M3 已落地），但 `Kernel::run_step` 的加载阶段复用它 |
| `crates/zl-kernel/src/headless.rs` | **★新增**：Headless 模式——**始终 `ensure_layout`**、**按需 `paint`**（只有请求截图/视觉断言时才画）、`HeadlessRenderer` |
| `crates/zl-kernel/src/events.rs` | **★新增**：内核事件类型 `KernelEvent`（`Window`/`Timer`/`Task`/`Approval`/`Fatal`）、`pump` 的事件归并 |
| `crates/zl-kernel/tests/headless_parity.rs` | **★新增**：M-04 硬验收——Headless 画布与 GUI `Page::paint` 画布**逐像素相等（容差 0）** |

### 4.11 `zhulong`（● 改造：E16/E17）

| 路径 | 职责 |
| --- | --- |
| `crates/zhulong/Cargo.toml` | **●** `+ zl-task`、`zl-taskcenter` |
| `crates/zhulong/src/main.rs` | **●** 命令分派增加 `task` 与 `taskcenter`；**`open`/`render`/`dom`/`layout` 四条命令的输出逐字节不变**（T-02 硬验收）；`dom` 改走 `StyledDocument::load`（L0 路径） |
| `crates/zhulong/src/task_cmd.rs` | **★新增**：`task create/list/show/cancel/export/run` 六条子命令；输出**全部简体中文**；错误含**任务 ID 或可定位信息**（不含裸枚举名） |
| `crates/zhulong/src/taskcenter_app.rs` | **★新增**：把 `zl-taskcenter::TaskCenterApp` 接到窗口上（`Window` + `poll_event` + `present`） |
| `crates/zhulong/tests/cli_compat.rs` | **★新增**：T-02 硬验收——`render`/`open`/`dom`/`layout` 四条命令的 **PNG 逐字节** / `dom` 文本逐字节 / `layout` 文本逐字节 / 退出码 / stderr 文本基线 |
| `crates/zhulong/tests/qa_m5_task_cmd.rs` | QA 独立验收套件（`zhulong task` 六条子命令） |

### 4.12 根与 workspace

| 路径 | 职责 |
| --- | --- |
| `Cargo.toml` | **●** `[workspace.dependencies]` 增 4 行：`zl-json`/`zl-task`/`zl-sched`/`zl-taskcenter`（全部 `path = "crates/..."`）；`[workspace.lints]` 不动 |
| `Cargo.lock` | **●** 自动更新：包数 15 → **19**，`source =` 行数**保持 0** |

---

## 5. 关键数据结构与接口（Rust 签名草稿）

> **这是工程师写码的直接依据。** 类型名、字段名、方法名、参数顺序**照抄**，不要另起名字。

### 5.1 `zl-json`

```rust
// crates/zl-json/src/value.rs
/// JSON 值。
///
/// **对象保插入序**：用 `Vec<(String, Value)>` 而不是 `BTreeMap`/`HashMap`，
/// 这样「同一输入连续两次写出字节完全相同」与「键序不变」两条验收都能成立。
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    /// 整数。**与 `Float` 是两个不同变体**：`1` 与 `1.0` 写出的字节不同。
    Int(i64),
    /// 浮点。
    Float(f64),
    String(String),
    Array(Vec<Value>),
    Object(Vec<(String, Value)>),
}

impl Value {
    pub fn object() -> Value;                       // 空对象
    pub fn insert(&mut self, key: impl Into<String>, value: Value);  // 追加到末尾（保序）
    pub fn get(&self, key: &str) -> Option<&Value>;
    pub fn as_str(&self) -> Option<&str>;
    pub fn as_i64(&self) -> Option<i64>;
    pub fn as_f64(&self) -> Option<f64>;
    pub fn as_bool(&self) -> Option<bool>;
    pub fn as_array(&self) -> Option<&[Value]>;
    pub fn as_object(&self) -> Option<&[(String, Value)]>;
}

// crates/zl-json/src/lib.rs
pub use value::Value;

/// 解析错误（中文文案）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseError {
    /// JSON 语法错误（含位置）。
    Syntax { message: String, offset: usize },
    /// 嵌套深度超过上限（128）。
    DepthExceeded { limit: usize },
    /// 结尾有多余内容。
    TrailingContent { offset: usize },
}

/// 解析一段 JSON。**深度上限 128**。
pub fn parse(text: &str) -> Result<Value, ParseError>;

/// 确定性写出（紧凑，无多余空白）。**同一输入两次写出字节完全相同**。
pub fn to_string(value: &Value) -> String;

/// 确定性写出到字节缓冲。
pub fn to_vec(value: &Value) -> Vec<u8>;
```

### 5.2 `zl-principal`（权限、审批、ID、策略）

```rust
// crates/zl-principal/src/ids.rs
/// 网络上下文 ID。**从 `zl-netctx` 迁入**（对外路径 `zl_netctx::NetworkContextId` 不变）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NetworkContextId(pub u64);          // 元组字段保持 pub —— 既有构造点零改动

/// 审批 ID。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ApprovalId(pub u64);

// crates/zl-principal/src/policy.rs
/// 能力。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Capability {
    CreateTask, CancelTask, PauseTask, ResumeTask,
    ReadSnapshot, ReadTimeline, ReadVisual,
    SideEffect(ApprovalKind),
    UseHumanContext,
    CreateContext, DestroyContext,
    ChangeBudget,
    ElevateMode,
    Look,
    TakeOver,
    KbRead, KbWrite,
}

/// 授权：一组能力 + 作用域。
///
/// **没有「站点」维度**（D-08）：PRD §4.4 行 4 的「预先授权到站点 + 动作类型」
/// 在 M5 无法表达，由 `TaskPolicy` + 显式授权 + 审批流替代；站点级预授权归 M8。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grant {
    pub caps: Vec<Capability>,
    pub scope: Scope,
}

/// 授权作用域。**`Global` 仅内核登记与持有**（D-10）：主体通过内核授予获得，
/// 不可自行声明或互相授予；矩阵里的 `Global` grant 即代表内核授予。
/// 这与「人默认持有 Global」并不矛盾——人的默认能力同样由内核在主体创建时授予。
///
/// **不引用 `TaskId`**——`TaskId` 住在 `zl-task`，而 `zl-task` 依赖 `zl-principal`；
/// 在这里引用它会**成环**。「只对某个具体任务生效」由 `decide()` 的**入参**
/// `ActionRequest.task: Option<TaskRef>` 表达（判定时才知道具体 id，不需要进类型）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    /// 仅当前操作所针对的那一个任务。
    OwnTask,
    /// 本主体的全部任务。
    OwnPrincipal,
    /// 全局（**仅内核登记与持有**；主体通过内核授予获得，不可自行声明，D-10）。
    Global,
}

/// 对任务的引用。**用字符串而不是 `TaskId`**，避免 `zl-principal` 依赖 `zl-task`。
///
/// 形如 `"T-7"`；由 `zl_task::TaskId::as_ref()` 构造。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TaskRef(pub String);
```

```rust
// crates/zl-principal/src/policy.rs（续）
/// 拒绝理由（三态里的「拒绝」必须能区分原因）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DenyReason {
    /// 程序默认没有的能力（PRD §4.4「程序：令牌作用域内」的默认拒绝）。
    ProgramDefault,
    /// 跨主体访问。
    CrossPrincipal,
    /// 主体没有这项能力，也没有对应授权。
    NotGranted,
    /// 策略明令禁止（如 `elevation_policy = Deny`）。
    PolicyDenied(String),
    /// 目标不存在或已销毁。
    NotFound,
}

/// 判定结论（**只有三态**，不允许出现第四种）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    Allow,
    NeedApproval(ApprovalKind),
    Deny(DenyReason),
}

/// 任务策略。**从 `zl-netctx` 迁入**（对外路径 `zl_netctx::TaskPolicy` 不变）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TaskPolicy {
    pub allow_human_context: bool,
    pub allow_look: bool,
    pub allow_model: bool,
    pub elevation: ElevationPolicy,
}

/// 提升权限策略。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ElevationPolicy { Auto, Deny }

/// 一次能力请求。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionRequest {
    pub principal: PrincipalId,
    pub capability: Capability,
    /// 受影响的任务（**用 `TaskRef` 不用 `TaskId`**，见上方裁定）。
    pub task: Option<TaskRef>,
    /// 动作本身（供 `SideEffect` 判定）。
    pub action: Option<String>,
}

/// **纯函数**权限判定。
pub fn decide(
    principal: &Principal,
    request: &ActionRequest,
    grants: &[Grant],
    policy: &TaskPolicy,
) -> Decision;
```

```rust
// crates/zl-principal/src/approval.rs
/// 审批种类。**从 `zl-netctx` 迁入**（对外路径 `zl_netctx::ApprovalKind` 不变）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ApprovalKind {
    Submit, Purchase, Send, Delete, Navigate,
    /// 使用人的网络上下文（`zl-netctx` 的绑定策略已在用它）。
    UseHumanContext,
}

impl ApprovalKind {
    /// 中文名称（用于 CLI 输出与任务中心）。
    pub fn label(self) -> &'static str;
}

/// 审批请求。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApprovalRequest {
    pub id: ApprovalId,
    pub task: TaskRef,
    pub kind: ApprovalKind,
    pub action: String,
    pub requested_by: PrincipalId,
}

/// 审批记录。**必须含审批人主体 ID 与时间戳**（E09 ③）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApprovalRecord {
    pub request: ApprovalRequest,
    pub outcome: ApprovalOutcome,
    /// 审批人主体 ID。
    pub decided_by: PrincipalId,
    /// 审批时间（epoch 毫秒，来自注入的时钟）。
    pub decided_at_ms: u64,
}

/// 审批结论。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApprovalOutcome { Approved, Rejected }

/// 审批日志。
#[derive(Debug, Clone, Default)]
pub struct ApprovalLog { records: Vec<ApprovalRecord> }

impl ApprovalLog {
    pub fn request(&mut self, request: ApprovalRequest) -> ApprovalId;
    pub fn decide(&mut self, id: ApprovalId, outcome: ApprovalOutcome, by: PrincipalId, at_ms: u64) -> Result<(), ApprovalError>;
    pub fn record(&self, id: ApprovalId) -> Option<&ApprovalRecord>;
    pub fn records(&self) -> &[ApprovalRecord];
}

/// 拒绝执行的原因（E09 ① 的 `Denied`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Denied {
    /// 没有审批记录。
    NoApproval,
    /// 被拒绝。
    Rejected,
    /// 已批准过，但**动作已执行过一次**（批准只生效一次）。
    AlreadyExecuted,
}

/// **纯函数**核验：这条动作现在能不能执行。
pub fn verify_approval(
    log: &ApprovalLog,
    task: &TaskRef,
    action: &str,
    executed: &[String],     // 已执行过的动作摘要
) -> Result<&ApprovalRecord, Denied>;
```

### 5.3 `zl-task`：ID、配额、状态机

```rust
// crates/zl-task/src/id.rs
/// 任务 ID（**不持久化**；重启从 1 开始）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TaskId(pub u64);

/// 文档 ID（Task 内单调）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DocId(pub u32);

/// ID 分配器：单调，**分配过的不复用**。
pub struct IdAllocator { next_task: u64 }
impl IdAllocator {
    pub fn new() -> IdAllocator;
    pub fn next_task(&mut self) -> TaskId;
    pub fn next_doc(&mut self) -> DocId;
}
```

```rust
// crates/zl-task/src/budget.rs
use std::time::Duration;

/// 配额项。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum QuotaKind {
    /// 并发文档数。
    Documents,
    /// 内存（**估算值**，M5 无进程级硬顶）。
    Memory,
    /// CPU 时间。
    CpuTime,
    /// 墙钟时间。
    WallTime,
    /// 网络流量。
    NetworkBytes,
}

impl QuotaKind {
    /// 中文标签（错误文案与 CLI 输出里必须出现配额项名）。
    pub fn label(self) -> &'static str;
}

/// 资源配额。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Budget {
    /// 并发文档数上限。
    pub max_documents: u32,
    /// 内存上限（字节；`None` = 不限）。**M5 只做估算判定**。
    pub max_memory_bytes: Option<u64>,
    /// CPU 时间上限。
    pub cpu_time: Duration,
    /// 墙钟时间上限。
    pub wall_time: Duration,
    /// 网络流量上限（字节；`None` = 不限）。
    pub network_bytes: Option<u64>,
}

impl Default for Budget {
    fn default() -> Budget {
        Budget {
            max_documents: 8,
            max_memory_bytes: Some(256 * 1024 * 1024),
            cpu_time: Duration::from_secs(60),
            wall_time: Duration::from_secs(300),
            network_bytes: Some(64 * 1024 * 1024),
        }
    }
}

/// 资源用量。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Usage {
    pub memory_bytes: u64,
    pub cpu_time: Duration,
    pub wall_time: Duration,
    pub network_bytes: u64,
    pub documents: u32,
}

impl Usage {
    /// **逐项判定**：每一项配额**各自**触发一次；返回**第一个**超限的项。
    /// 每一项都有独立的单测（E02 ③ ≥ 5 例）。
    pub fn exceeded(&self, budget: &Budget) -> Option<QuotaKind>;
}
```

```rust
// crates/zl-task/src/state.rs
/// 任务状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TaskState {
    Created, Queued, Running, WaitingForInput, WaitingApproval, Paused,
    /// 终态 1/4
    Succeeded,
    /// 终态 2/4
    Failed,
    /// 终态 3/4
    Rejected,
    /// 终态 4/4
    Cancelled,
}

impl TaskState {
    /// 是不是终态（**M5 只有 4 个终态**，见 C-20）。
    pub fn is_terminal(self) -> bool;
    /// 中文状态词（任务中心与 CLI 用；**固定 8 个词**，见 C-18）。
    pub fn label(self) -> &'static str;
}

/// 失败原因。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FailReason {
    /// 配额超限（**必须能指出具体配额项**）。
    Quota(QuotaKind),
    /// 审批被拒。
    ApprovalRejected,
    /// 目标不支持（M5：`Goal::Natural`）。
    GoalUnsupported,
    /// 模式非法。
    ModeInvalid,
    /// 权限不足。
    PermissionDenied,
    /// 步执行失败。
    StepFailed(String),
    /// 内部错误。
    Internal(String),
}

/// 状态迁移的触发器。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trigger {
    Submit,            // Created  → Queued
    Schedule,          // Queued   → Running
    StepDone,          // Running  → Running
    NeedInput,         // Running  → WaitingForInput
    InputGiven,        // WaitingForInput → Running
    NeedApproval,      // Running  → WaitingApproval
    ApprovalGranted,   // WaitingApproval → Running
    ApprovalRejected,  // WaitingApproval → Failed
    Pause,             // Running  → Paused
    Resume,            // Paused   → Queued
    Cancel,            // *        → Cancelled
    Succeed,           // Running  → Succeeded
    Fail(FailReason),  // Running  → Failed
    /// **新增**：Created → Rejected（C-15）。这是该边的**唯一**合法触发器。
    Reject(FailReason),
}

/// 非法迁移。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidTransition {
    pub from: TaskState,
    pub trigger: Trigger,
}

/// **纯函数状态机**：18 条内部转移边；非法边返回 `InvalidTransition`。
/// 同一 `(from, trigger)` 连续两次调用结果相同（E03 ④）。
pub fn transition(from: TaskState, trigger: &Trigger) -> Result<TaskState, InvalidTransition>;
```

### 5.4 `zl-task`：级别、动作、步

```rust
// crates/zl-task/src/level.rs
/// 运行模式（**是 Task 的属性，不是状态**）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Mode { Semantic, Headless, Gui }

impl Mode {
    /// 模式的渲染级别上限：Semantic → L0、Headless → L2、Gui → L3。
    pub fn level_upper_bound(self) -> RenderLevel;
    /// 中文名称（任务中心徽标：「GUI」/「Headless」/「Semantic」）。
    pub fn label(self) -> &'static str;
}

/// 渲染级别。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Ord, PartialOrd, Hash)]
pub enum RenderLevel { L0, L1, L2, L3 }

impl RenderLevel {
    pub fn label(self) -> &'static str;
}

/// 级别提升的原因码（M7 的 `render_need` 会用；M5 只定义类型）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ElevationReason {
    RL1a { api: String }, RL1b { action: String }, RL1c { field: String }, RL1d, RL1e,
    RL2a { api: String }, RL2b { selector: String, medium: String }, RL2c,
}
```

```rust
// crates/zl-task/src/action.rs
/// 动作（共 12 个变体）。
///
/// `Hover`/`Drag`/`Wheel` 是 D-02 追加的：原草稿只列 9 个，但同节
/// `ActionClass::NeedsLayout` 与 A-9 都要求 `click/hover/drag/wheel` 可分类；
/// 追加后原 9 个变体的形状与语义**完全不变**。
/// 含 `f32` 坐标 → **只派生 `PartialEq`，不能派生 `Eq`**（§8.1）。
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Navigate { url: String },
    Click { x: f32, y: f32 },
    Hover { x: f32, y: f32 },
    Drag { dx: f32, dy: f32 },
    Wheel { dx: f32, dy: f32 },
    Type { text: String },
    Scroll { dx: f32, dy: f32 },
    Extract { template: String },
    Wait { ms: u64 },
    Look,
    Screenshot,
    CallApi { name: String, args: String },
}

/// 动作分类（**纯函数**：同一 `Action` 两次分类结果相同，E06 ③）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionClass {
    /// 需要布局（R-L1-b：`click`/`hover`/`drag`/`wheel`）。
    NeedsLayout,
    /// 滚动单列（R-L1-e）。
    ScrollOnly,
    /// 需要绘制（R-L2-a：`screenshot`/`look`）。
    NeedsPaint,
    /// 不触发升级。
    None,
}

/// 动作分类。**规则码**随分类一起给出（M7 的 `render_need` 直接消费）。
pub fn classify(action: &Action) -> (ActionClass, Option<ElevationReason>);
```

```rust
// crates/zl-task/src/step.rs
/// 一步（含 `Action`，后者有 `f32` 字段 → 只派生 `PartialEq`，D-02）。
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub seq: u32,
    pub actions: Vec<Action>,
    pub template: Option<ExtractTemplate>,
}

/// 步内事件。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepEvent {
    LayoutDependency { api: String, doc: DocId, node: u32 },
    NetRequest { url: String, bytes: u64 },
    DomMutation { doc: DocId, revision: u32 },
    Timer { at_ms: u64 },
    ModelCall { purpose: String, input_chars: usize, output_chars: usize },
}

/// 提取模板（**M5 只给最小定义**；M7 的 G06 在此基础上补全）。
/// **`requires_geometry` 必须在 M5 就有**——M7 的 G06 会依赖它。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractTemplate {
    pub schema: String,
    pub requires_geometry: bool,
    pub fields: Vec<TemplateField>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateField {
    pub name: String,
    pub selector: Option<String>,
    pub requires_geometry: bool,
}
```

### 5.5 `zl-task`：`TaskSpec` / `Task`（C-12/C-13/C-14/C-23 定稿）

```rust
// crates/zl-task/src/task.rs
use zl_principal::{NetworkContextId, PrincipalId, TaskPolicy};
use zl_engine::Viewport;

/// 目标。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Goal {
    /// 由主体逐步提交 `Step`。
    Driven,
    /// 程序一次性给全部步骤，调度器自动执行。
    Script,
    /// 自然语言。**M5 必须被拒**（M7 起才支持）。
    Natural,
}

/// 时间线产物保留策略。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimelinePolicy {
    /// 产物字节上限；超出后新产物只记摘要不存内容。**默认 64 MiB**。
    pub max_artifact_bytes: u64,
    /// 超出上限时是否丢弃产物内容（保留摘要）。
    pub drop_payload_when_exceeded: bool,
}

impl Default for TimelinePolicy {
    fn default() -> TimelinePolicy {
        TimelinePolicy { max_artifact_bytes: 64 * 1024 * 1024, drop_payload_when_exceeded: true }
    }
}

/// **创建任务时的输入**（C-12 定稿）。
///
/// **不含** `state` / `usage` / `documents` / `timeline` / `parent` / `node` / `level`——
/// 这些由内核在运行期决定。
/// `viewport: Viewport` 含 `f32` → **只派生 `PartialEq`**（D-02 / §8.1）。
#[derive(Debug, Clone, PartialEq)]
pub struct TaskSpec {
    /// 任务名（人看的）。
    pub name: String,
    /// 目标。
    pub goal: Goal,
    /// 归属主体。
    pub principal: PrincipalId,
    /// 运行模式上限。
    pub mode: Mode,
    /// 绑定的网络上下文（**恰好一个**）。
    pub network_context: NetworkContextId,
    /// 资源配额。
    pub budget: Budget,
    /// 优先级：**数值大者优先**，缺省 0（C-13）。
    pub priority: i32,
    /// 标称视口（Semantic 模式的 `vw/vh` 与 `innerWidth/innerHeight` 取它）。
    pub viewport: Viewport,
    /// 主体策略。
    pub policy: TaskPolicy,
    /// 时间线保留策略。
    pub timeline_policy: TimelinePolicy,
}

impl Default for TaskSpec { /* mode 按主体给默认（人→Gui，AI/程序→Semantic）、priority=0、viewport=1280×800 */ }

/// **运行中的任务状态**（PRD §4.1 全部字段）。
#[derive(Debug, Clone, PartialEq)]
pub struct Task {
    pub id: TaskId,
    pub name: String,
    pub goal: Goal,
    pub principal: PrincipalId,
    pub mode: Mode,
    pub network_context: NetworkContextId,
    pub budget: Budget,
    pub usage: Usage,
    pub state: TaskState,
    pub policy: TaskPolicy,
    pub priority: i32,               // ← C-13 新增
    pub step_in_progress: bool,      // ← C-14 新增
    /// **内核注入的单调纳秒**（D-06 最终形态）。默认 `0` = 尚未注入；
    /// 构造期 `Goal::Natural` 的 `apply(Reject)` 因此合法地写 `t_mono_ns = 0`（D-07）。
    /// 是 **`u64` 值字段**，不是函数指针 / trait 对象，可正常派生 `Debug`/`Clone`/`PartialEq`。
    pub clock_ns: u64,
    pub documents: Vec<DocumentEntry>,
    pub timeline: Timeline,
    pub parent: Option<TaskId>,
    pub node: NodeRef,
    pub consecutive_elevations: u32,
    pub timeline_policy: TimelinePolicy,
}

/// 执行节点（M5 恒为 `Local`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NodeRef { Local }

/// 任务错误。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskError {
    /// 非法状态迁移。
    InvalidTransition(InvalidTransition),
    /// **不是步边界**（与 `InvalidTransition` **可区分**，E04 ②）。
    NotAtStepBoundary,
    /// 文档数超限。
    DocumentLimitExceeded { limit: u32 },
    /// 目标不支持（M5：`Natural`）。
    GoalUnsupported,
    /// 模式非法。
    ModeInvalid,
    /// 权限不足。
    PermissionDenied(String),
    /// 配额超限。
    QuotaExceeded { kind: QuotaKind, limit: String, used: String },
    /// 审批未通过。
    Denied(String),
}

impl Task {
    /// 任务的渲染级别**上限**（由 `mode` 派生，**不是独立字段**，C-23）。
    pub fn level(&self) -> RenderLevel { self.mode.level_upper_bound() }

    /// 挂一个文档；达到 `max_documents` 时**返回错误且不改变文档列表长度**。
    pub fn attach_document(&mut self, entry: DocumentEntry) -> Result<(), TaskError>;

    /// **注入单调时间**（D-06 最终形态）：`zl-kernel` 在每次 `apply`/`switch_mode`
    /// 前调用本方法，`ns` 来自 `Clock::monotonic_ns()` 的**绝对值**（D-05）。
    /// `Task` 不依赖 `Clock` trait；默认 0 表示尚未注入（D-07）。
    pub fn set_clock_ns(&mut self, ns: u64);

    /// **唯一改状态的入口**：调 `state::transition`，成功则写时间线
    /// `StateChange { from, to, trigger }`。
    ///
    /// **签名保持 `&Trigger` 单参数不变**（D-06 主理人裁定；A4–A7 已验收 API 零回退）。
    /// 内部用 `self.clock_ns` 写时间线，替换 A6 的 `timeline.len()` 临时时间源。
    /// `wall_ms` **M5 恒为 `None`**（预留位，§8.4）；构造期 `clock_ns == 0` 合法（D-07）。
    pub fn apply(&mut self, trigger: &Trigger) -> Result<TaskState, TaskError>;

    /// 切换运行模式。**只允许在步边界**（`step_in_progress == false`）；
    /// **不改状态**；写时间线 `ModeChanged { from, to, by }`。
    /// 签名不变，内部同样用 `self.clock_ns`（D-06）。
    pub fn switch_mode(&mut self, to: Mode, by: PrincipalId) -> Result<Mode, TaskError>;

    /// **进入一步**：置 `step_in_progress = true`，返回 RAII 守卫。
    /// 守卫 drop 时置回 `false`——保证**所有出口**（正常 / Err / 等待审批 / panic）都复位。
    pub fn begin_step(&mut self) -> StepGuard<'_>;
}

/// 步守卫（C-14）。
pub struct StepGuard<'a> { task: &'a mut Task }
impl Drop for StepGuard<'_> {
    fn drop(&mut self) { self.task.step_in_progress = false; }
}
```

### 5.6 `zl-task`：`Document` / `Timeline` / `Artifact`

```rust
// crates/zl-task/src/document.rs
use zl_engine::{Canvas, LayoutTree, StyledDocument, Viewport};

/// 任务内的一个文档条目。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentEntry {
    pub doc_id: DocId,
    pub url: String,
}

/// 任务侧的文档对象（**持有产物，不含渲染算法**，C-04）。
#[derive(Debug, Clone)]
pub struct Document {
    pub id: DocId,
    pub url: String,
    pub revision: u32,
    styled: StyledDocument,
    layout: Option<Arc<LayoutTree>>,   // L1 产物，Semantic 默认 None
    frame: Option<Arc<Canvas>>,        // L2 产物
    scroll: (f32, f32),
}

/// 级别变化的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LevelChange {
    pub from: RenderLevel,
    pub to: RenderLevel,
    /// 这次是否真的新做了布局 / 绘制。
    pub did_layout: bool,
    pub did_paint: bool,
}

impl Document {
    /// **只升不降**：`elevate(L0)` 在已是 L1 时不降级（E10 ④）。
    pub fn elevate(&mut self, to: RenderLevel, text: &dyn TextEngine) -> LevelChange;

    /// 没有布局就现做（R-L1-a 同步布局）。
    pub fn ensure_layout(&mut self, text: &dyn TextEngine) -> Arc<LayoutTree>;

    /// **先把布局/帧包成产物返回**（可写入时间线），**再丢弃**；返回值非空。
    pub fn demote(&mut self, to: RenderLevel) -> Vec<Artifact>;

    /// 几何查询；**无布局时返回明确错误，不 panic**。
    pub fn geometry(&self) -> Result<GeometryView<'_>, TaskError>;

    /// 文档当前的实际级别。
    pub fn level(&self) -> RenderLevel;
}

/// 几何视图（命中测试、矩形查询）。
pub struct GeometryView<'a> { /* 内部持有 &LayoutTree 与 scroll */ }
impl GeometryView<'_> {
    pub fn hit(&self, x: f32, y: f32) -> Option<Hit>;
    pub fn rect_of(&self, node: u32) -> Option<Rect>;
}
```

```rust
// crates/zl-task/src/timeline.rs
use zl_json::Value;

/// 时间线事件类型。**显式 `u16` 编号，只增不复用**（§9.4）。
///
/// **M5 没有「升级」变体**——G-01-3 因此是构造性不可达（C-16）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub enum TimelineKind {
    StateChange = 1,
    Scheduled = 2,
    StepStarted = 3,
    StepFinished = 4,
    Artifact = 5,
    ModeChanged = 6,
    ApprovalRequested = 7,
    ApprovalDecided = 8,
    // 9 / 10 是 M7 升级/回退事件的**保留号**。C-16 要求 M5 的类型系统里没有
    // 升级变体（G-01-3 构造性不可达），故留空号而不定义；「只增不复用」不受影响（D-03）。
    QuotaChecked = 11,
    Finished = 12,
    NetEvent = 13,
}

/// 时间线事件。
#[derive(Debug, Clone, PartialEq)]
pub struct TimelineEvent {
    pub seq: u64,
    /// `Clock::monotonic_ns()` 的**绝对单调纳秒**（D-05，**不是相对创建**）。
    /// 冻结时钟下确定 → 可复现；相对时长用 `t_mono_ns - created_at_mono_ns` 现算。
    pub t_mono_ns: u64,
    /// 墙钟毫秒；**M5 恒为 `None`**（格式 v1 的预留位，**不可复现数据不进时间线**，从源头保证字节确定性）。
    pub wall_ms: Option<u64>,
    pub kind: TimelineKind,
    /// 事件数据（JSON 形态）。
    pub data: Value,
}

/// 时间线。
#[derive(Debug, Clone, Default)]
pub struct Timeline {
    events: Vec<TimelineEvent>,
    policy: TimelinePolicy,
    artifact_bytes: u64,
}

impl Timeline {
    pub fn push(&mut self, kind: TimelineKind, data: Value, t_mono_ns: u64, wall_ms: Option<u64>) -> u64;
    pub fn events(&self) -> &[TimelineEvent];
    pub fn len(&self) -> usize;
    /// 导出为 JSON（`Timeline::export() -> Json`）。
    pub fn export(&self) -> Value;
}
```

```rust
// crates/zl-task/src/export.rs
use zl_json::Value;

/// 产物种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ArtifactKind { Dom, Styles, Layout, Frame }

impl ArtifactKind {
    /// 产物文件名的**词干**：`dom` / `styles` / `layout` / `frame`。
    pub fn stem(self) -> &'static str;
}

/// 产物（**持有不可变快照**）。
#[derive(Debug, Clone)]
pub enum Artifact {
    Dom { doc: DocId, json: Value },
    Styles { doc: DocId, json: Value },
    Layout { doc: DocId, json: Value },
    Frame { doc: DocId, png: Arc<Vec<u8>> },
}

impl Artifact {
    pub fn kind(&self) -> ArtifactKind;
    pub fn doc(&self) -> DocId;
    /// 产物的字节长度。
    pub fn byte_len(&self) -> usize;
    /// 文件名：`artifacts/<stem>-<doc_id>.<ext>`。
    pub fn file_name(&self) -> String;
}

/// 导出错误。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExportError {
    /// 目录已存在且非空。**不覆盖**（C-08）。
    DirNotEmpty(String),
    /// 写盘失败。
    Io(String),
}

/// 一个导出文件。
pub struct ExportFile { pub path: String, pub bytes: Vec<u8> }

/// 任务的整体导出。
#[derive(Debug, Clone)]
pub struct TaskExport {
    /// `manifest.json` 的内容。
    pub manifest: Value,
    /// 产物文件（**含 `manifest.json` 自身**，路径相对导出根）。
    pub files: Vec<ExportFile>,
}

impl TaskExport {
    /// 写到目录。目录不存在则创建；**存在且非空 → `Err(DirNotEmpty)`**。
    pub fn write_to(&self, dir: &std::path::Path) -> Result<(), ExportError>;
}
```

### 5.7 `zl-platform::quota`（C-05 的可执行结构）

```rust
// crates/zl-platform/src/quota.rs
use std::process::{Child, Command};
use std::time::Duration;
use super::traits::PlatformError;

/// 进程内存（**估算口径**）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProcessMemory {
    pub working_set: u64,
    pub private_bytes: u64,
}

/// Job Object 的限额。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JobLimits {
    pub max_memory_bytes: Option<u64>,
    pub max_cpu_time: Option<Duration>,
    /// 关句柄时是否连带杀掉作业里的进程。
    pub kill_on_job_close: bool,
}

impl Default for JobLimits {
    fn default() -> JobLimits {
        JobLimits { max_memory_bytes: None, max_cpu_time: None, kill_on_job_close: true }
    }
}

/// **平台无关的计量接口契约**。实现落在 `win32.rs`（L3）。
pub trait QuotaBackend: Send + Sync {
    /// 当前线程的 CPU 时间；平台不支持 → `None`。
    fn thread_cpu_time(&self) -> Option<Duration>;
    /// 进程内存；平台不支持 → `None`。
    fn process_memory(&self) -> Option<ProcessMemory>;
    /// 创建作业句柄；平台不支持 → `Err(Unsupported)`。
    fn create_job(&self, limits: JobLimits) -> Result<Box<dyn Job>, PlatformError>;
}

/// **平台无关的作业句柄契约**。
pub trait Job: Send {
    /// 终止作业里的全部进程。
    fn terminate(&mut self) -> Result<(), PlatformError>;
    /// 作业的峰值内存（字节）。
    fn peak_memory(&self) -> Option<u64>;
    /// 拉起子进程并放进作业。
    ///
    /// **M5 的实现是「先启动、后挂载」**——`std::process::Child` 不暴露主线程句柄，
    /// 做不了 `CREATE_SUSPENDED` → `AssignProcessToJobObject` → `ResumeThread` 的严格三步。
    /// M6 的 F13 若要求「脚本进程绝不逃逸」，必须改用 `CreateProcessW` + 挂起创建（另批批准）。
    fn spawn(&mut self, command: &mut Command) -> Result<Child, PlatformError>;
}

/// **降级后端**：永远「不支持」。**零系统调用**，因此放在 L2 的 `quota.rs` 里，
/// 且**降级路径的测试与平台无关**（Windows 上也能跑）。
pub struct UnsupportedQuota;

impl QuotaBackend for UnsupportedQuota {
    fn thread_cpu_time(&self) -> Option<Duration> { None }
    fn process_memory(&self) -> Option<ProcessMemory> { None }
    fn create_job(&self, _limits: JobLimits) -> Result<Box<dyn Job>, PlatformError> {
        Err(PlatformError::Unsupported("当前平台不支持 Job Object".to_string()))
    }
}

/// 安全门面（**本文件零 `unsafe`、零 `cfg(target_os)`**）。
pub struct JobObject { inner: Box<dyn Job> }

impl JobObject {
    /// 创建作业。平台不支持 → `Err(PlatformError::Unsupported)`。
    pub fn create(limits: JobLimits) -> Result<JobObject, PlatformError>;
    pub fn terminate(&mut self) -> Result<(), PlatformError>;
    pub fn peak_memory(&self) -> Option<u64>;
    pub fn spawn(&mut self, command: &mut Command) -> Result<Child, PlatformError>;
}

/// 当前线程的 CPU 时间（**无 `unsafe`、无 `cfg`**）。
pub fn thread_cpu_time() -> Option<Duration> { crate::quota_backend().thread_cpu_time() }

/// 进程内存（**无 `unsafe`、无 `cfg`**）。
pub fn process_memory() -> Option<ProcessMemory> { crate::quota_backend().process_memory() }
```

```rust
// crates/zl-platform/src/lib.rs（新增的唯一平台分支点）
/// **后端选择集中在这一个函数里**（§3.4.4），与 `open_platform_window` 同构。
fn quota_backend() -> &'static dyn QuotaBackend {
    #[cfg(windows)]
    { &win32::QUOTA_BACKEND }
    #[cfg(not(windows))]
    { &quota::UNSUPPORTED_QUOTA }
}
```

### 5.8 `zl-sched`

```rust
// crates/zl-sched/src/queue.rs
use zl_task::TaskId;

/// 就绪队列的一个条目。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReadyEntry {
    pub task: TaskId,
    pub priority: i32,
    /// 提交序号（**由队列分配**，同优先级按它升序）。
    pub submitted_seq: u64,
}

/// 就绪队列。**排序键 = `(priority 降序, submitted_seq 升序)`**。
///
/// **不抢占**：已经在 `Running` 的任务不会被后来提交的高优先级任务挤掉。
pub struct ReadyQueue {
    entries: Vec<ReadyEntry>,
    next_seq: u64,
    running: usize,
    max_concurrent: usize,
}

impl ReadyQueue {
    pub fn new(max_concurrent: usize) -> ReadyQueue;
    /// 入队（分配 `submitted_seq`）。
    pub fn push(&mut self, task: TaskId, priority: i32);
    /// 出队（按排序键）；空队列 → `None`。
    pub fn pop(&mut self) -> Option<ReadyEntry>;
    pub fn len(&self) -> usize;
    pub fn is_empty(&self) -> bool;
    /// 当前处于 `Running` 的任务数（峰值断言用）。
    pub fn running(&self) -> usize;
    /// 任务完成，释放并发名额。
    pub fn finish(&mut self);
}
```

```rust
// crates/zl-sched/src/quota.rs
use std::time::Duration;
use zl_task::{Budget, QuotaKind, Usage};

/// 阶段（配额检查点）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage { Load, Style, Layout, Paint, Extract, Step }

/// 资源计量器（**调度器侧**；平台侧的测量在 `zl-platform::quota`）。
pub trait ResourceMeter: Send {
    /// 当前阶段线程累计 CPU 时间。
    fn cpu_time(&self) -> Duration;
    /// 内存估算值（字节）。
    fn memory_bytes(&self) -> u64;
}

/// 超限。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuotaExceeded {
    pub kind: QuotaKind,
    pub limit: String,
    pub used: String,
}

/// 配额守卫。
pub struct QuotaGuard { budget: Budget, usage: Usage }

impl QuotaGuard {
    pub fn new(budget: Budget) -> QuotaGuard;
    /// **在每个阶段边界调用**：逐项判定，**每一项各自触发一次**。
    ///
    /// 降级路径（平台只能给墙钟与文档数）也必须能判出墙钟/文档数超限。
    pub fn checkpoint(&mut self, meter: &dyn ResourceMeter, stage: Stage) -> Result<(), QuotaExceeded>;
    pub fn usage(&self) -> Usage;
}
```

```rust
// crates/zl-sched/src/runner.rs
use zl_task::{Step, StepEvent, Usage};

/// 一步的执行报告。
#[derive(Debug, Clone, PartialEq)]
pub struct StepReport {
    pub task: TaskId,
    pub seq: u32,
    pub events: Vec<StepEvent>,
    pub usage: Usage,
    /// 等待审批时的审批 ID。
    pub waiting_approval: Option<ApprovalId>,
}

/// **步执行器**：每个阶段后 `checkpoint`；超限 → `Fail(Quota(kind))` + 写时间线；
/// 调度决策（节点、排队时长、原因）写时间线。
///
/// **【批次 B / E13 接口】A8 不动 `zl-sched`**（D-06 主理人裁定）。
/// `now` 是**方法参数**而非结构体字段：纯 std 的 `&dyn Fn() -> u64`，
/// 由 `zl-kernel` 克隆 `Arc<dyn Clock>` 后传入；这样步内多次取时点不会与
/// `&mut KernelState` 争用 `self`，且 `zl-sched` 不必依赖 `zl-netctx`。
/// 测试可传 `|| 1_700_000_000_000_000_000` 或推进式闭包。
pub fn execute_step(
    state: &mut KernelState,
    id: TaskId,
    step: Step,
    now: &dyn Fn() -> u64,
) -> Result<StepReport, KernelError>;
```

### 5.9 `zl-kernel`（M5 子集）

```rust
// crates/zl-kernel/src/kernel.rs
use std::sync::Arc;
use zl_task::{TaskId, TaskSpec, TaskState, Mode, Step, Usage};
use zl_principal::{ApprovalId, ApprovalOutcome, PrincipalId, PrincipalKind};
use zl_netctx::NetworkContextId;

/// 内核配置。
#[derive(Debug, Clone)]
pub struct KernelConfig {
    /// Semantic 模式的**标称视口**默认值（N3）。
    pub nominal_viewport: Viewport,
    /// 并发任务上限。
    pub max_concurrent_tasks: usize,
    /// 时间线产物上限。
    pub timeline_policy: TimelinePolicy,
}

/// 内核错误。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KernelError {
    Task(TaskError),
    /// **创建被拒**。**错误里带 TaskId**，便于 `task show` 复查（C-15）。
    TaskRejected { id: TaskId, reason: FailReason },
    NotFound(TaskId),
    Net(String),
    Io(String),
}

pub struct Kernel {
    principals: PrincipalRegistry,
    registry: NetworkContextRegistry,
    loader: DocumentLoader,
    clock: Arc<dyn Clock>,
    tasks: BTreeMap<TaskId, Task>,
    tasks_by_principal: BTreeMap<PrincipalId, Vec<TaskId>>,
    ready: ReadyQueue,
    approvals: ApprovalLog,
    approvals_by_task: BTreeMap<TaskId, Vec<ApprovalId>>,
    boot_seq: KernelStartId,
    next_task_id: IdAllocator,
}

impl Kernel {
    pub fn new(cfg: KernelConfig) -> Kernel;
    pub fn with_clock(cfg: KernelConfig, clock: Arc<dyn Clock>) -> Kernel;

    /// **唯一的取时点**（D-06 最终形态：`Kernel` 取时、`Task` 存值）。
    /// 每次 `apply`/`switch_mode` 前：`task.set_clock_ns(self.clock.monotonic_ns())`。
    /// M5 的时间线 `wall_ms` 恒为 `None`（不记录墙钟）；`Clock::now_ms()` 只用于
    /// 审批记录 `decided_at_ms` 等其他字段，不要假设 `Clock` 实现能返回 `Option`。
    fn stamp(&self) -> (u64, Option<u64>);

    // —— 主体与上下文 ——
    pub fn create_principal(&mut self, kind: PrincipalKind, name: &str) -> PrincipalId;
    pub fn create_network_context(&mut self, owner: PrincipalId, name: &str, policy: ContextPolicy)
        -> Result<NetworkContextId, KernelError>;

    // —— 任务 ——
    /// 创建任务。**内部先 `decide` 权限**。
    /// 校验失败（`Natural` 目标 / 非法模式 / 权限不足）→ 状态 `Rejected`、
    /// 写时间线、返回 `Err(TaskRejected { id, reason })`。
    pub fn create_task(&mut self, who: PrincipalId, spec: TaskSpec) -> Result<TaskId, KernelError>;
    /// 提交（`Created → Queued`），并入就绪队列。
    pub fn submit_task(&mut self, who: PrincipalId, id: TaskId) -> Result<(), KernelError>;
    /// **同步执行一步**。入口置 `step_in_progress = true`，出口（**所有出口**）置回 `false`。
    pub fn run_step(&mut self, who: PrincipalId, id: TaskId, step: Step) -> Result<StepReport, KernelError>;
    /// 审批裁决。`Approved` → `WaitingApproval → Running`；`Rejected` → `Failed`。
    pub fn decide(&mut self, who: PrincipalId, approval: ApprovalId, outcome: ApprovalOutcome)
        -> Result<(), KernelError>;
    pub fn pause_task(&mut self, who: PrincipalId, id: TaskId) -> Result<(), KernelError>;
    pub fn resume_task(&mut self, who: PrincipalId, id: TaskId) -> Result<(), KernelError>;
    pub fn cancel_task(&mut self, who: PrincipalId, id: TaskId) -> Result<(), KernelError>;
    /// 切换模式。**不改状态**；**只在步边界**；AI/程序需策略允许。
    pub fn switch_mode(&mut self, who: PrincipalId, id: TaskId, to: Mode) -> Result<Mode, KernelError>;

    // —— 查询 ——
    pub fn task(&self, id: TaskId) -> Option<TaskView<'_>>;
    pub fn tasks(&self, filter: &TaskFilter) -> Vec<TaskSummary>;
    /// 导出（**逐字节确定**）。
    pub fn export_task(&self, id: TaskId) -> Result<TaskExport, KernelError>;

    /// 事件循环转一圈：窗口、IPC、定时器、就绪任务。
    pub fn pump(&mut self, timeout: Duration) -> KernelEvent;
}
```

### 5.10 导出格式 v1（C-07/C-08 定稿）

**目录结构**：

```
<导出根>/
  manifest.json
  artifacts/
    dom-<doc_id>.json        ← 文档存在即必有
    styles-<doc_id>.json     ← 文档存在即必有
    layout-<doc_id>.json     ← **仅当该文档产生过布局**
    frame-<doc_id>.png       ← **仅当该文档产生过帧**
```

**`manifest.json` 字段清单**（`export_version = 1`，键名 `snake_case`）：

```json
{
  "export_version": 1,
  "kernel_start_id": 1,
  "task": {
    "id": 1,
    "name": "汇总退改签规则",
    "goal": "Driven",
    "principal": { "id": 0 },
    "mode": "Gui",
    "state": "Succeeded",
    "network_context": 3,
    "node": "Local",
    "parent": null,
    "priority": 0,
    "documents": [ { "doc_id": 1, "url": "https://example.com/" } ]
  },
  "created_at_mono_ns": 1700000000000000000,
  "events": [
    { "seq": 0, "t_mono_ns": 1700000000000000000, "wall_ms": null, "kind": "StateChange",
      "data": { "from": "Created", "to": "Queued", "trigger": "Submit" } }
  ],
  "usage": {
    "memory_bytes": 0, "cpu_time_ns": 0, "wall_time_ns": 0,
    "network_bytes": 0, "documents": 1
  },
  "artifacts": [
    { "kind": "Dom", "doc": 1, "path": "artifacts/dom-1.json", "bytes": 1234, "checksum": "fnv1a64:0123456789abcdef" }
  ],
  "counts": { "events": 12, "artifacts": 1 }
}
```

> 上例的 `1700000000000000000` 是**示例数值**（D-05：绝对值口径下的示意读数），不是真实时钟读数；真实值由注入的 `FixedClock` 决定。另：**构造期事件合法为 `t_mono_ns = 0`**（D-07）——`Task::from_spec` 在 `Goal::Natural` 分支于内核注入时钟前调用 `apply(Reject)`，此时 `clock_ns` 仍是默认值 0，语义是「内核尚未注入时钟」，0 恒定可复现；内核拿到 Task 后立即 `set_clock_ns(...)`，其后事件均为非零绝对值。另按 **D-12**：上例的 `task.principal` 只有 `id`，**没有** `kind`/`name`，也没有 `viewport`——导出格式 v1 已冻结，这三字段是 **M7 语义导出的扩展点**，本版不补。

**格式约定（写进 `zl-task/src/export.rs` 的模块文档）**：

| 项 | 约定 |
| --- | --- |
| 键序 | **对象按插入序**写出（`zl-json` 的 `Value::Object` 是 `Vec`） |
| 整数 | `Int(i64)`，不带小数点 |
| 浮点 | `Float(f64)`，用 Rust `{}` 的最短往返表示；**布局坐标用 `f32` 的十进制展开**（`format!("{}", v as f64)`），避免 `f32` 的 `0.1 + 0.2` 类噪声 |
| 时间 | `t_mono_ns` 与 `created_at_mono_ns` 都是 `Clock::monotonic_ns()` 的**绝对纳秒**（D-05，非相对创建；冻结时钟下确定 → 可复现）；`wall_ms` **M5 恒为 `null`**（v1 预留位） |
| `task` 子对象 | 以本节示例为准：`id`/`name`/`goal`/`principal`(**仅 `id`**)/`mode`/`state`/`network_context`/`node`/`parent`/`priority`/`documents`；**不含** `principal.kind`/`principal.name`/`viewport`（D-12，**M7 语义导出扩展点**）。顶层另有 `kernel_start_id`/`task_id`/`state`/`counts`，与 `task` 子对象内的同名字段并存是 v1 的既定冗余 |
| 时长 | **一律用 `_ns` 后缀的整数纳秒**（`cpu_time_ns` / `wall_time_ns`），不用浮点秒 |
| 校验和 | `fnv1a64:<16 位小写十六进制>`（`zl-task/src/export.rs` 内约 10 行实现，**不引入任何 crate**） |
| 产物「若产生」规则 | DOM/样式**必有**（文档存在即有）；布局/帧**仅在产生过**时出现；**未产生的产物不得出现空壳文件，也不得出现在 `artifacts[]` 里** |
| 帧格式 | **PNG**（`zl_paint::Canvas::to_png()`；编码器用 stored deflate → **逐字节确定** ✅） |
| 字节一致性 | **冻结时钟下，同一 Task 的两次导出，目录内全部文件逐字节相同**（含 `manifest.json`）。验收写法：导出到**两个不同的空目录**（或用 `--force` 导到同一目录两次），逐文件比对。D-05 下绝对时间戳在冻结时钟里取值相同；**真实时钟下两次导出时间不同是预期行为**，不视为回退 |

### 5.11 `zl-taskcenter`

```rust
// crates/zl-taskcenter/src/view.rs
/// 任务中心视图模型（**从内核状态生成，不含 HTML**）。
pub struct TaskCenterView {
    pub rows: Vec<TaskRow>,
    pub detail: Option<TaskDetail>,
    pub filter: TaskFilter,
    pub semantic_panel: SemanticPanelState,   // M5 恒为 Empty
    pub timeline: Vec<TimelineRow>,
    pub footer: Vec<FooterAction>,
}

pub struct TaskRow {
    pub task_id: TaskId,
    pub principal_label: String,   // 「人」/「AI」/「程序」
    pub mode_label: String,        // 「GUI」/「Headless」/「Semantic」
    pub state_label: String,       // 固定 8 个中文词之一
    pub name: String,
    pub progress: String,
    pub approval: Option<ApprovalId>,   // 仅 `WaitingApproval` 行有
}

pub enum SemanticPanelState { Empty { message: String } }   // M5 只有空态（C-16）

// crates/zl-taskcenter/src/html.rs
/// 生成任务中心 HTML。**只用块级 `div` + `inline-block` + `vertical-align`**。
/// **禁止** `<script>` / 外部样式表 / `http:`·`data:` 资源引用 / Unicode 符号（C-18）。
pub fn render_html(view: &TaskCenterView) -> String;

// crates/zl-taskcenter/src/actions.rs
/// 界面动作。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiAction {
    Approve { approval: ApprovalId },
    Reject { approval: ApprovalId },
    Pause { task: TaskId },
    Cancel { task: TaskId },
    Export { task: TaskId },
    ExportAll,
    Filter { kind: FilterKind, value: String },
    Select { task: TaskId },
    /// M5 **恒不产生**（禁用元素，C-17）。
    Takeover { task: TaskId },
}

/// 命中映射：沿 `Dom::ancestors` 向上找**最近的带 `data-action` 的祖先**。
/// **禁用元素（`data-disabled="1"`）不产生动作**。
pub fn hit_action(dom: &Dom, node: NodeId) -> Option<UiAction>;

// crates/zl-taskcenter/src/app.rs
/// 任务中心应用（**Rust 控制器模型**：M5 无脚本，页面逻辑在 Rust 侧）。
pub struct TaskCenterApp {
    view: TaskCenterView,
    html: String,
}

impl TaskCenterApp {
    pub fn new(kernel: &Kernel) -> TaskCenterApp;
    /// 处理一个窗口事件：命中 → `UiAction` → **过 `decide()`** → 调 `Kernel`
    /// → **无论成败重新生成整页 HTML** → `StyledDocument::load` → `ensure_layout` → `paint`。
    pub fn on_event(&mut self, kernel: &mut Kernel, event: &Event) -> Option<UiAction>;
    /// 当前整页的画布（每帧**全量重排**，M5 不接增量）。
    pub fn canvas(&self, text: &dyn TextEngine) -> Canvas;
    pub fn html(&self) -> &str;
}
```

---

### 5.12 M5 类图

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
    class Grant {
        +Vec~Capability~ caps
        +Scope scope
    }
    class Scope { <<enumeration>> OwnTask OwnPrincipal Global }
    class Capability { <<enumeration>> CreateTask CancelTask PauseTask ReadSnapshot ReadVisual SideEffect UseHumanContext CreateContext DestroyContext ChangeBudget ElevateMode Look TakeOver KbRead KbWrite }
    class Decision { <<enumeration>> Allow NeedApproval Deny }
    class DenyReason { <<enumeration>> ProgramDefault CrossPrincipal NotGranted PolicyDenied NotFound }
    class ApprovalKind { <<enumeration>> Submit Purchase Send Delete Navigate UseHumanContext }
    class ApprovalRequest {
        +ApprovalId id
        +TaskRef task
        +ApprovalKind kind
        +String action
        +PrincipalId requested_by
    }
    class ApprovalRecord {
        +ApprovalRequest request
        +ApprovalOutcome outcome
        +PrincipalId decided_by
        +u64 decided_at_ms
    }
    class ApprovalOutcome { <<enumeration>> Approved Rejected }
    class ApprovalLog {
        +Vec~ApprovalRecord~ records
        +request(req) ApprovalId
        +decide(id, outcome, by, at_ms) Result
        +record(id) Option~ApprovalRecord~
    }
    class TaskRef { +String value }

    class Task {
        +TaskId id
        +String name
        +Goal goal
        +PrincipalId principal
        +Mode mode
        +NetworkContextId network_context
        +Budget budget
        +Usage usage
        +TaskState state
        +TaskPolicy policy
        +i32 priority
        +bool step_in_progress
        +Vec~DocumentEntry~ documents
        +Timeline timeline
        +Option~TaskId~ parent
        +NodeRef node
        +u32 consecutive_elevations
        +u64 clock_ns
        +level() RenderLevel
        +attach_document(entry) Result
        +set_clock_ns(ns)
        +apply(trigger) Result~TaskState~
        +switch_mode(to, by) Result~Mode~
        +begin_step() StepGuard
    }
    class TaskSpec {
        +String name
        +Goal goal
        +PrincipalId principal
        +Mode mode
        +NetworkContextId network_context
        +Budget budget
        +i32 priority
        +Viewport viewport
        +TaskPolicy policy
        +TimelinePolicy timeline_policy
    }
    class TaskState { <<enumeration>> Created Queued Running WaitingForInput WaitingApproval Paused Succeeded Failed Rejected Cancelled }
    class Trigger { <<enumeration>> Submit Schedule StepDone NeedInput InputGiven NeedApproval ApprovalGranted ApprovalRejected Pause Resume Cancel Succeed Fail Reject }
    class FailReason { <<enumeration>> Quota ApprovalRejected GoalUnsupported ModeInvalid PermissionDenied StepFailed Internal }
    class InvalidTransition { +TaskState from +Trigger trigger }
    class Goal { <<enumeration>> Driven Script Natural }
    class Mode { <<enumeration>> Semantic Headless Gui }
    class RenderLevel { <<enumeration>> L0 L1 L2 L3 }
    class TaskPolicy { +bool allow_human_context +bool allow_look +bool allow_model +ElevationPolicy elevation }
    class ElevationPolicy { <<enumeration>> Auto Deny }
    class NodeRef { <<enumeration>> Local }
    class TaskError { <<enumeration>> InvalidTransition NotAtStepBoundary DocumentLimitExceeded GoalUnsupported ModeInvalid PermissionDenied QuotaExceeded Denied }
    class StepGuard { ~Task task }

    class Budget { +u32 max_documents +Option~u64~ max_memory_bytes +Duration cpu_time +Duration wall_time +Option~u64~ network_bytes }
    class Usage { +u64 memory_bytes +Duration cpu_time +Duration wall_time +u64 network_bytes +u32 documents +exceeded(Budget) Option~QuotaKind~ }
    class QuotaKind { <<enumeration>> Documents Memory CpuTime WallTime NetworkBytes }
    class TimelinePolicy { +u64 max_artifact_bytes +bool drop_payload_when_exceeded }

    class DocumentEntry { +DocId doc_id +String url }
    class Document {
        +DocId id
        +String url
        +u32 revision
        -StyledDocument styled
        -Option~Arc LayoutTree~ layout
        -Option~Arc Canvas~ frame
        +elevate(to, text) LevelChange
        +ensure_layout(text) Arc~LayoutTree~
        +demote(to) Vec~Artifact~
        +geometry() Result~GeometryView~
        +level() RenderLevel
    }
    class LevelChange { +RenderLevel from +RenderLevel to +bool did_layout +bool did_paint }
    class Action { <<enumeration>> Navigate Click Type Scroll Extract Wait Look Screenshot CallApi Hover Drag Wheel }
    class ActionClass { <<enumeration>> NeedsLayout ScrollOnly NeedsPaint None }
    class Step { +u32 seq +Vec~Action~ actions +Option~ExtractTemplate~ template }
    class StepEvent { <<enumeration>> LayoutDependency NetRequest DomMutation Timer ModelCall }
    class ExtractTemplate { +String schema +bool requires_geometry +Vec~TemplateField~ fields }

    class Timeline {
        +Vec~TimelineEvent~ events
        +push(kind, data, t_mono, wall) u64
        +export() Json
    }
    class TimelineEvent { +u64 seq +u64 t_mono_ns +Option~u64~ wall_ms +TimelineKind kind +Json data }
    class TimelineKind { <<enumeration u16>> StateChange Scheduled StepStarted StepFinished Artifact ModeChanged ApprovalRequested ApprovalDecided QuotaChecked Finished NetEvent }
    class Artifact { <<enumeration>> Dom Styles Layout Frame }
    class TaskExport { +Json manifest +Vec~ExportFile~ files +write_to(dir) Result }
    class ExportFile { +String path +Vec~u8~ bytes }

    class ReadyQueue { -Vec~ReadyEntry~ entries -u64 next_seq -usize running +push(task, priority) +pop() Option~ReadyEntry~ +finish() +running() usize }
    class ReadyEntry { +TaskId task +i32 priority +u64 submitted_seq }
    class ResourceMeter { <<trait>> +cpu_time() Duration +memory_bytes() u64 }
    class QuotaGuard { +Budget budget +Usage usage +checkpoint(meter, stage) Result }
    class QuotaExceeded { +QuotaKind kind +String limit +String used }
    class Stage { <<enumeration>> Load Style Layout Paint Extract Step }

    class QuotaBackend { <<trait>> +thread_cpu_time() Option +process_memory() Option +create_job(limits) Result }
    class Job { <<trait>> +terminate() Result +peak_memory() Option +spawn(cmd) Result }
    class JobObject { -Box~dyn Job~ inner +create(limits) Result +terminate() Result }
    class UnsupportedQuota { <<implements QuotaBackend>> }

    class Kernel {
        +create_principal(kind, name) PrincipalId
        +create_network_context(owner, name, policy) Result
        +create_task(who, spec) Result~TaskId~
        +submit_task(who, id) Result
        +run_step(who, id, step) Result~StepReport~
        +decide(who, approval, outcome) Result
        +pause_task(who, id) Result
        +cancel_task(who, id) Result
        +switch_mode(who, id, to) Result~Mode~
        +task(id) Option~TaskView~
        +tasks(filter) Vec~TaskSummary~
        +export_task(id) Result~TaskExport~
        +pump(timeout) KernelEvent
    }
    class TaskCenterApp { +new(kernel) TaskCenterApp +on_event(kernel, event) Option~UiAction~ +canvas(text) Canvas }
    class UiAction { <<enumeration>> Approve Reject Pause Cancel Export ExportAll Filter Select Takeover }

    Principal "1" --> "*" Task : 创建并拥有
    Principal "1" *-- "*" Grant
    Grant "1" --> "*" Capability
    Grant "1" --> "1" Scope
    TaskSpec ..> Task : 创建输入
    Task "1" *-- "1" Budget
    Task "1" *-- "1" Usage
    Task "1" *-- "1" Timeline
    Task "1" *-- "0..n" DocumentEntry
    Task "1" --> "1" TaskPolicy
    Task "1" --> "1" TaskState
    Task "1" --> "1" Goal
    Task "1" --> "1" Mode
    Task "1" --> "1" NodeRef
    Task "1" --> "0..1" TaskRef
    Task "1" --> "0..1" StepGuard
    TaskPolicy "1" --> "1" ElevationPolicy
    Usage ..> QuotaKind : exceeded
    Budget ..> QuotaKind
    Timeline "1" *-- "*" TimelineEvent
    TimelineEvent --> TimelineKind
    TimelineEvent ..> Artifact
    DocumentEntry ..> Document : 按 DocId 查
    Document "1" *-- "1" StyledDocument
    Step "1" *-- "*" Action
    Action ..> ActionClass : classify
    Step "1" --> "0..1" ExtractTemplate
    Step ..> StepEvent : 执行中产生
    ReadyQueue "1" *-- "*" ReadyEntry
    ReadyEntry --> TaskId
    ReadyEntry ..> Task : priority
    QuotaGuard "1" *-- "1" Budget
    QuotaGuard "1" *-- "1" Usage
    QuotaGuard ..> ResourceMeter
    QuotaExceeded ..> QuotaKind
    QuotaGuard ..> Stage
    JobObject "1" *-- "1" Job
    QuotaBackend ..> Job : create_job
    UnsupportedQuota ..|> QuotaBackend
    Kernel "1" *-- "*" Task : 任务注册表
    Kernel "1" *-- "1" ReadyQueue
    Kernel "1" *-- "1" ApprovalLog
    Kernel "1" --> "*" TaskExport : export_task
    TaskCenterApp ..> Kernel : UiAction → decide → 调内核
    TaskCenterApp ..> UiAction
    ApprovalLog "1" *-- "*" ApprovalRecord
    ApprovalRecord "1" *-- "1" ApprovalRequest
    ApprovalRequest --> ApprovalKind
    ApprovalRequest ..> TaskRef
```

### 5.13 M5 调用流程（关键序列）

**① 一次 Headless 步进（含配额检查与失败留痕）**

```mermaid
sequenceDiagram
    autonumber
    participant C as 调用方（AI / 程序）
    participant K as Kernel（内核线程）
    participant P as Policy（zl-principal）
    participant Q as ReadyQueue（zl-sched）
    participant S as QuotaGuard（zl-sched）
    participant M as ResourceMeter
    participant D as Document（zl-task）
    participant T as Timeline

    C->>K: create_task(who, TaskSpec)
    K->>P: decide(who, CreateTask)
    P-->>K: Allow
    K->>K: Task::new → Created（写时间线 StateChange）
    K-->>C: Ok(TaskId)

    C->>K: submit_task(who, id)
    K->>Q: push(id, task.priority)   %% 分配 submitted_seq
    K->>K: Task::apply(Submit) → Queued
    K->>T: StateChange{Created→Queued}
    K->>Q: pop() → ReadyEntry
    K->>K: Task::apply(Schedule) → Running
    K->>T: Scheduled{node: Local, reason: 队首, queued_ns}

    C->>K: run_step(who, id, Step)
    K->>K: task.begin_step() → step_in_progress = true（StepGuard）
    K->>T: StepStarted(seq)
    K->>D: 加载文档 → StyledDocument::load（L0，不需要 TextEngine）
    K->>T: Artifact(Dom, Styles)
    K->>S: checkpoint(meter, Stage::Load)
    S-->>K: Ok
    K->>D: ensure_layout(text)（Headless 始终布局）
    K->>T: Artifact(Layout)
    K->>S: checkpoint(meter, Stage::Layout)
    S-->>K: Ok
    K->>K: begin_step 守卫 drop → step_in_progress = false
    K-->>C: StepReport{events, usage}

    Note over K,S: 配额超限的路径
    K->>S: checkpoint(meter, Stage::Layout)
    S-->>K: Err(QuotaExceeded{墙钟})
    K->>K: Task::apply(Fail(Quota(WallTime))) → Failed
    K->>T: Finished(Failed(Quota(WallTime)))
    K-->>C: Err(KernelError::Task(QuotaExceeded))
```

**② 有副作用的动作走审批**

```mermaid
sequenceDiagram
    autonumber
    participant A as AI 主体
    participant K as Kernel
    participant P as Policy / ApprovalLog
    participant T as Timeline
    participant TC as 任务中心（人）
    participant D as Document

    A->>K: run_step(Step{actions: [Click 提交订单]})
    K->>P: decide(AI, SideEffect(Submit))
    P-->>K: NeedApproval(Submit)
    K->>K: Task::apply(NeedApproval) → WaitingApproval
    K->>P: ApprovalLog::request(task, action, AI)
    K->>T: ApprovalRequested{action, by: AI}
    K-->>A: StepReport{waiting_approval: approval-12}
    Note over K,D: **动作未执行**（文档 DOM 未变，时间线无动作执行记录）

    TC->>K: pump() → 列表刷新，行内出现「批准 / 拒绝」
    TC->>K: UiAction::Approve(approval-12)（人）
    K->>P: decide(人, SideEffect(Submit)) → Allow
    K->>P: ApprovalLog::decide(approval-12, Approved, 人, 时间戳)
    K->>K: Task::apply(ApprovalGranted) → Running
    K->>T: ApprovalDecided{Approved, by: 人}
    K->>P: verify_approval(log, task, action, executed)
    P-->>K: Ok(record)
    K->>D: ensure_layout → hit_test → 动作**恰好执行一次**
    K->>T: 动作执行记录 + Artifact(Layout)
    K-->>TC: 列表刷新（状态 Running）

    Note over TC,K: 若人点「拒绝」
    TC->>K: UiAction::Reject(approval-12)
    K->>K: Task::apply(ApprovalRejected) → Failed
    K->>T: Finished(Failed(ApprovalRejected))
    Note over K,P: 之后再次请求同一动作 → verify_approval 返回 Denied(Rejected)
```

---

## 6. 批次分解（E01–E18 → 批次 A / B / C）

> **批次纪律**（沿用架构 §7.10）：① 按批交付，**不得跨批顺手做**；② 范围与接口归属的变更先由主理人定；③ 共享改动点（根 `Cargo.toml`）同一时段只由一个人改；④ 对外承诺统一出口；⑤ 禁止覆盖式 git 命令；⑥ 每个可独立验收的模块立即精确路径提交；⑦ 文档提交与代码提交分开；⑧ **基线数字只认运行时实测**。

### 6.0 批次总览

| 批次 | 主题 | 包含 E | 新增 crate | 改造 crate | 独立验收的闭环 |
| --- | --- | --- | --- | --- | --- |
| **A** | 数据模型与权限地基 | E01–E09（9 条） | `zl-json`、`zl-task` | `zl-principal`、`zl-netctx`、`zl-engine`、`zl-dom`、`zl-css`、`zl-layout` | 「一个任务能被建模、能过权限、能被导出」 |
| **B** | 运行期机制（文档 / 队列 / 配额 / 执行器） | E10–E13（4 条） | `zl-sched` | `zl-platform` | 「一个任务能被调度、能跑一步、能被配额终止」 |
| **C** | 编排、命令行与任务中心 | E14–E18（5 条） | `zl-taskcenter` | `zl-kernel`、`zhulong` | 「人能用命令行与任务中心驱动任务」 |

**跨批次纪律**：
- **A 批不碰 `zl-kernel`/`zl-sched`/`zl-platform`/`zhulong`**（除 E05 改 `zhulong` 的 `dom` 命令走 L0 路径）。
- **B 批不碰 `zl-kernel`/`zhulong`/`zl-taskcenter`**。
- **C 批不再改 `zl-task`/`zl-sched`/`zl-platform` 的公开 API**（只允许修 bug，且须回写本文）。
- 每批**独立可验收**：批次结束时全仓测试绿、基线不回退。

---

### 6.1 批次 A —— 数据模型与权限地基

**包含**：E01、E02、E03、E04、E05、E06、E07、E08、E09 + 三个前置裁定（C-02/C-03/C-19 的类型下沉、C-21 的 `to_json`）。

#### A.1 文件清单

| 类别 | 文件 |
| --- | --- |
| **新增** | `crates/zl-json/{Cargo.toml,src/{lib,value,parse,write}.rs,tests/conformance.rs}`<br>`crates/zl-task/{Cargo.toml,src/{lib,id,budget,state,level,action,step,document,task,timeline,export}.rs,tests/{state_machine,export_v1}.rs}` |
| **新增（zl-principal）** | `crates/zl-principal/src/{ids,policy,approval}.rs`、`crates/zl-principal/tests/{policy_matrix,approval_flow}.rs` |
| **新增（zl-engine）** | `crates/zl-engine/src/{styled,paint}.rs`、`crates/zl-engine/tests/styled_document.rs` |
| **修改** | `Cargo.toml`（+4 行 workspace 依赖中的 `zl-json`/`zl-task`）<br>`crates/zl-principal/{Cargo.toml,src/lib.rs}`<br>`crates/zl-netctx/src/{lib,registry,context}.rs`（类型下沉 → re-export）<br>`crates/zl-engine/src/lib.rs`（`Page` 两层化 + 再导出）<br>`crates/zl-dom/{Cargo.toml,src/lib.rs}`（`to_json`）<br>`crates/zl-css/{Cargo.toml,src/style.rs}`（`to_json`）<br>`crates/zl-layout/{Cargo.toml,src/lib.rs}`（`to_json`）<br>`crates/zhulong/src/main.rs`（`dom` 命令改走 L0 路径） |

> **测试文件名映射（D-13）**：上表给的是**主题名**，实际落盘文件名（多为 `qa_m5_<主题>.rs`，跨批次可追溯）见 **§8.8 的映射表**；评审请按映射表 grep，不要按裸清单名 grep。

#### A.2 批次内的实现顺序（有序、带依赖）

| 序 | 内容 | 依赖 | 说明 |
| --- | --- | --- | --- |
| **A1** | **类型下沉**：`zl-principal` 新建 `ids.rs`（`NetworkContextId`/`ApprovalId`）、`policy.rs`（`TaskPolicy`/`ElevationPolicy`）、`approval.rs`（`ApprovalKind`）；`zl-netctx` 三处改 re-export | — | **必须最先做**：后面所有 crate 都要用新位置。**「对外路径不变」是硬验收**：`zl_netctx::{NetworkContextId, TaskPolicy, ElevationPolicy, ApprovalKind}` 四个路径与 `check_bind`/`decide_bind` 的签名**必须仍可用**，`crates/zl-netctx/tests/{isolation,qa_m3_bind_d06}.rs` **一行不改** |
| **A2** | **E01** `zl-json` 全部 | — | 零依赖，可与 A1 并行 |
| **A3** | **E05** `zl-engine`：`styled.rs` + `paint.rs` + `lib.rs` 改造 + 再导出 | — | **独立分支**，可与 A1/A2 并行；但 **A7 需要它的再导出**，故须在 A7 前完成 |
| **A4** | **E02** `zl-task/src/{id,budget}.rs` + `Cargo.toml` + `lib.rs` 骨架 | A1、A2 | 需要 `zl-principal` 的 ID；需要 `zl-json` 的依赖声明 |
| **A5** | **E03** `zl-task/src/state.rs` | A4 | 纯函数，零可变全局状态 |
| **A6** | **E04** `zl-task/src/task.rs`（`Task`/`TaskSpec`/`TaskError`/`StepGuard`） | A5 | 含 C-12/C-13/C-14/C-23 的定稿 |
| **A7** | **E06** `zl-task/src/{level,action,step}.rs` | A6 | 动作分类是纯函数 |
| **A8** | **E07** `zl-task/src/{timeline,export}.rs` + **C-21** 的三个 `to_json`（`zl-dom`/`zl-css`/`zl-layout`） | A7、A3 | `zl-task/src/export.rs` 只做**组装**；三个 `to_json` 放在数据所在的 crate。**时间源按 D-06 最终形态**：用 `Task::clock_ns`（内核 `set_clock_ns` 注入）替换 A6 的 `timeline.len()` 临时源，**`apply(&Trigger)` 签名不变**；构造期 0 合法（D-07）；**A8 不动 `zl-sched`**（`execute_step(now)` 属批次 B） |
| **A9** | **E08** `zl-principal/src/policy.rs`（`Capability`/`Grant`/`Decision`/`DenyReason`/`decide`） | A7 | 需要 `Action`/`ApprovalKind` |
| **A10** | **E09** `zl-principal/src/approval.rs`（`ApprovalLog`/`verify_approval`） | A9 | — |

#### A.3 批次 A 的独立验收方式

| # | 验收项 | 判定方法 |
| --- | --- | --- |
| A-1 | **零第三方依赖** | `Cargo.lock` 中 `source =` **0 行**；包数 = 15 + 2 = **17**（新增 `zl-json`、`zl-task`） |
| A-2 | **护栏全绿** | `cargo test -p zl-platform --test cross_platform` 通过；`IMPL_WHITELIST` **未改动** |
| A-3 | **既有公开 API 零破坏** | `zl-netctx::{NetworkContextId, TaskPolicy, ElevationPolicy, ApprovalKind, check_bind, decide_bind}` 全部仍可用（`zl-netctx` 的既有测试**一行不改**通过）；`zl-engine::Page` 的 **20 个公开方法**签名与行为不变（`tests/styled_document.rs` 断言签名快照） |
| A-4 | **E01** | `zl-json/tests/conformance.rs`：RFC 8259 正反例成组；深度 > 128 被拒；代理对；`\u` 转义；非法数字字面量；尾随逗号被拒；**两次写出字节相同**；**键序不变**；`Int(1)` 与 `Float(1.0)` 字节不同 |
| A-5 | **E02** | `Usage::exceeded` 对**每一项配额各自**触发一次（≥ 5 例，每例恰好越过该项）；每项返回的 `QuotaKind` **互不相同** |
| A-6 | **E03** | **18 条边逐边一个用例**且断言**目标状态**；**≥ 8 个反例**返回 `InvalidTransition{from, trigger}`；**4 个终态 × 全部 14 个 `Trigger` = 56 组**全部被拒（C-20 / D-01；原稿 13/52 为 C-15 之前的旧计数，以 14/56 为准）；`transition` 两次调用结果相同；`state.rs` 无任何可变全局状态 |
| A-7 | **E04** | 文档数达 `max_documents` 时 `attach_document` 报错且**列表长度不变**；`step_in_progress == true` 时 `switch_mode` 报 `NotAtStepBoundary`（**与 `InvalidTransition` 可区分**）；**状态每次改变必有 `StateChange` 时间线条目**；`Task` 字段覆盖 PRD §4.1 全部字段 + `priority` + `step_in_progress`；`Goal::Natural` 的任务**最终状态是 `Rejected`**（不是 `Created`），且 `create_task` 返回 `Err(TaskRejected{..})` |
| A-8 | **E05** | `StyledDocument::load` **不传** `TextEngine` 即可用；`Page` 20 方法**零删除零改签名**；`zhulong dom` 输出**逐字节一致**（布局不触碰 DOM） |
| A-9 | **E06** | 六个类型齐备（`Action` 共 **12** 个变体，含追加的 `Hover`/`Drag`/`Wheel`，D-02）；`classify` 对 `click/hover/drag/wheel` → `NeedsLayout`（R-L1-b）、`scroll` → `ScrollOnly`（R-L1-e）、`screenshot/look` → `NeedsPaint`、其余 → `None`；**同一 `Action` 两次分类结果相同** |
| A-10 | **E07** | 导出目录含 `manifest.json` + `artifacts/`；`manifest.json` 含 `export_version`/`task_id`/`state`/`created_at_mono_ns`/`events`/`usage`/`artifacts`；**未产生的产物不出现在 `artifacts[]`、无空壳文件**；**冻结时钟下两次导出（两个空目录）逐文件字节相同**；`manifest.usage` 与 `Task.usage` 逐字段相等；**时间源已接内核时钟（D-04）**：用 `FixedClock` 设一个较大的基准（如 `now_ms = 1_700_000_000_000`），断言事件 `t_mono_ns > 10^15`（**不可能是事件序号**；D-05 定稿为**绝对**单调纳秒，`created_at_mono_ns` 同口径）；并在两个事件之间 `clock.advance(7)`，断言二者的 `t_mono_ns` 差 **= 7_000_000 ns**（不是序号差 1）；同一冻结输入重复跑两次，事件时间**逐条相等**。时间获取路径按 D-06 最终形态：`Kernel::stamp()` 是唯一取时点，每次 `apply`/`switch_mode` 前 `task.set_clock_ns(clock.monotonic_ns())`，**`apply(&Trigger)` 签名不变**；步内多次取时点才用 `&dyn Fn() -> u64`（**批次 B / E13** 的 `execute_step`，A8 不改）。**构造期例外（D-07）**：`Goal::Natural` 的 `apply(Reject)` 发生在注入前，该条 `t_mono_ns = 0` 合法；D-04 三条断言**只针对注入后的事件**，验收须显式排除构造期那一条，不得把 0 误判为「事件序号冒充时间」 |
| A-11 | **E08** | PRD §4.4 的 **11 行 × 3 主体 = 33 条规则逐条一个测试**，断言与表格单元格**逐字一致**；`decide()` 只有**三态**；`NeedApproval` **必带审批种类**；**覆盖矩阵表断言 33/33**（无「未覆盖」格）；`decide()` 在**缺省 `Grant`** 下返回 `Allow` 的格数为 **0** |
| A-12 | **E09** | 无审批记录执行 → `Denied` 且**动作未发生**（DOM 前后逐字节一致、时间线无动作执行记录）；拒绝后同一动作**再也不能执行**；审批记录含**审批人主体 ID**与**时间戳**；批准后动作**只执行一次**；`verify_approval` 是纯函数（两次调用结论相同） |

#### A.4 批次 A 结束时的全仓测试基线增量预期

| 项 | 值 |
| --- | --- |
| M5 开工基线（**架构师实测**，HEAD `19ee8b4`） | **1102 / 0 / 3** |
| 批次 A **预期新增**（下限） | **≥ 165 条**（E01 ≥ 25、E02 ≥ 12、E03 ≥ 35、E04 ≥ 15、E05 ≥ 8、E06 ≥ 12、E07 ≥ 14、E08 = 33、E09 ≥ 13；另含类型下沉的回归用例） |
| 批次 A **预期基线** | **≥ 1267 / 0 / 3** |
| 口径 | `cargo test --workspace --offline` 输出里全部 `test result:` 行的 `passed`/`failed`/`ignored` **求和**；**实际数字以工程师的实测回报为准**，架构师与 QA 复核 |

---

### 6.2 批次 B —— 运行期机制（文档 / 队列 / 配额 / 执行器）

**包含**：E10、E11、E12、E13。

#### B.1 文件清单

| 类别 | 文件 |
| --- | --- |
| **新增** | `crates/zl-sched/{Cargo.toml,src/{lib,queue,quota,runner}.rs,tests/{ready_queue,quota_guard}.rs}`<br>`crates/zl-platform/src/quota.rs`（**★** L2 安全抽象层）<br>`crates/zl-platform/src/window_set.rs`（**★** E15a 承载物，本批只建文件与类型，E15a 的实现放批次 C） |
| **修改** | `crates/zl-platform/src/{lib.rs,win32.rs}`（`quota_backend()` 后端选择 + `Win32Quota`/`Win32Job`）<br>`Cargo.toml`（+`zl-sched`） |

#### B.2 批次内的实现顺序

| 序 | 内容 | 依赖 | 说明 |
| --- | --- | --- | --- |
| **B1** | **E12-a**：`zl-platform/src/quota.rs`（`QuotaBackend`/`Job`/`JobObject`/`JobLimits`/`ProcessMemory`/`UnsupportedQuota`）+ `lib.rs` 的 `quota_backend()` + `stub.rs` **不动** | A | **零 `unsafe`、零 `cfg(target_os)`**；降级路径的测试**与平台无关**（在 Windows 上也跑） |
| **B2** | **E12-b**：`win32.rs` 的 `Win32Quota`/`Win32Job` + `extern` 块 | B1 | **每个 `unsafe` 块前有 `// SAFETY:`**（护栏 R6 会在 `cargo test -p zl-platform --test cross_platform` 里卡住） |
| **B3** | **E12-c**：`zl-sched/src/quota.rs`（`ResourceMeter`/`QuotaGuard`/`QuotaExceeded`/`Stage`） | B1 | 调度器侧与平台侧**分工**：平台给测量，调度器给判定 |
| **B4** | **E11** `zl-sched/src/queue.rs` | A（E04 的 `Task.priority`） | 排序键 `(priority desc, submitted_seq asc)`；**不抢占** |
| **B5** | **E10** `zl-task/src/document.rs`（`Document`/`LevelChange`/`GeometryView`） | A（E05 的 `StyledDocument`、E06 的 `Action`、E07 的 `Artifact`） | 四个方法**全部转发 `zl-engine`**，本 crate 不含渲染算法（C-04） |
| **B6** | **E13** `zl-sched/src/runner.rs`（`execute_step`/`StepReport`） | B3、B4、B5 | 每个阶段后 `checkpoint`；超限 → `Fail(Quota(kind))` + 写时间线 |

#### B.3 批次 B 的独立验收方式

| # | 验收项 | 判定方法 |
| --- | --- | --- |
| B-1 | **护栏全绿** | `cargo test -p zl-platform --test cross_platform` 通过；`IMPL_WHITELIST` 未改动；**`quota.rs` 内零 `unsafe`、零 `cfg(target_os)`**（由护栏 R1/R2 保证） |
| B-2 | **E12 计量** | `thread_cpu_time()`/`process_memory()` 在 `quota.rs` 提供**安全签名**（无 `unsafe`、无裸指针）；**降级路径**（`UnsupportedQuota`）：`thread_cpu_time()` → `None`、`JobObject::create` → `Err(Unsupported)`；**调度器在只有墙钟与文档数可用时仍能判定超限并置 `Failed`**（独立测试）；**Windows 下**（在 `win32.rs` 的 `#[cfg(test)]` 里，Windows 上自动运行）：忙循环后 `thread_cpu_time()` **单调不减**且**末值 > 0** |
| B-3 | **E12 Job Object（M5 内可判定验收，C-06）** | ① `JobObject::create(JobLimits::default())` → `Ok`，`JobObject` 可 `Drop`；② `spawn` 拉起子进程（`std::env::current_exe()` + 环境变量让子进程进入「睡 30 秒」分支），`terminate()` 后**在 1 秒内**子进程退出（`Child::try_wait()` 轮询）；③ 非 Windows → `Err(Unsupported)` 且文案是中文 |
| B-4 | **E12 配额逐项** | `QuotaGuard::checkpoint` 在**每一项配额上分别触发**（≥ 5 例），每次返回的 `QuotaKind` 互不相同 |
| B-5 | **E10 文档** | ① 新建 Semantic 文档 `layout == None` 且 `frame == None`；② `ensure_layout` 后 `layout` 变 `Some` 且**布局树与全量布局逐节点相等**（对比 `Page::relayout` 的结果）；③ `demote` **先返回布局/帧产物**（非空）**再丢弃**，之后 `layout == None`；④ `elevate` **只升不降**（已是 L1 时 `elevate(L0)` 不降级）；⑤ `geometry()` 在无布局时返回**明确错误，不 panic** |
| B-6 | **E11 队列** | ① 出队顺序 = 高1 → 高2 → 低（同优先级按提交序）；② **不抢占**（运行中的低优先级任务不被挤掉）；③ `max_concurrent` 生效（**峰值并发数** ≤ 上限）；④ 优先级缺省值 **0** 有定义且有测试；⑤ `Task.priority` 字段**真实存在** |
| B-7 | **E13 步执行器（S-A2 的 M5 口径，C-09）** | ① 墙钟预算 50 ms 的 Task 执行一个**自身耗时不超 1 秒的短阶段**后进入 `Failed`；② **用 `Clock::monotonic_ns()` 测**「触发 → `Failed`」的间隔 **< 1_000_000_000 ns**（**不得用墙钟**；该用例**不能是冻结时钟**）；③ 失败原因**指明具体配额项**（文案含配额项名）；④ 时间线末条是失败事件，**失败前后的时间线都完整保留**；⑤ 同时运行的另一个 Task，其产物与「无超限对照组」**逐字节一致**；⑥ 调度决策（节点、排队时长、原因）写入时间线；⑦ **内存场景豁免**：内存超限只判「阶段边界转 `Failed(Quota(Memory))`」，**不判「不影响他人」** |

#### B.4 批次 B 结束时的全仓测试基线增量预期

| 项 | 值 |
| --- | --- |
| 批次 A 结束基线 | **≥ 1267 / 0 / 3** |
| 批次 B **预期新增**（下限） | **≥ 42 条**（E10 ≥ 12、E11 ≥ 8、E12 ≥ 12、E13 ≥ 10） |
| 批次 B **预期基线** | **≥ 1309 / 0 / 3** |
| 口径 | 同上（运行时实测求和） |

---

### 6.3 批次 C —— 编排、命令行与任务中心

**包含**：E14、E15、E16、E17、E18。

#### C.1 文件清单

| 类别 | 文件 |
| --- | --- |
| **新增** | `crates/zl-taskcenter/{Cargo.toml,src/{lib,view,html,actions,app}.rs,tests/snapshot.rs}`<br>`crates/zl-kernel/src/{headless,events}.rs`、`crates/zl-kernel/tests/headless_parity.rs`<br>`crates/zhulong/src/{task_cmd,taskcenter_app}.rs`、`crates/zhulong/tests/{cli_compat,qa_m5_task_cmd}.rs` |
| **修改** | `crates/zl-kernel/{Cargo.toml,src/{lib,kernel}.rs}`<br>`crates/zhulong/{Cargo.toml,src/main.rs}`<br>`crates/zl-platform/src/window_set.rs`（E15a 的实现落地）<br>`Cargo.toml`（+`zl-taskcenter`） |

#### C.2 批次内的实现顺序

| 序 | 内容 | 依赖 | 说明 |
| --- | --- | --- | --- |
| **C1** | **E15a** `zl-platform/src/window_set.rs` 的实现：`WindowSet::open/poll_any/close/len` | B（平台层就绪） | **只做窗口聚合**，不含内核语义。**E17 依赖它**，但**不依赖 E15b** |
| **C2** | **E14** `zl-kernel/src/{kernel,headless,events}.rs`：`Kernel` 的 M5 子集 + `HeadlessRenderer` + `pump` | B（E13 的 `execute_step`）、A（E08/E09 的权限与审批） | Headless **始终 `ensure_layout`**、**按需 `paint`** |
| **C3** | **E18** 模式切换（`Kernel::switch_mode` + `Task::switch_mode`） | C2、B（E10 的 `Document`） | **不改状态**；只在步边界；AI/程序按策略 |
| **C4** | **E16** `zhulong/src/task_cmd.rs` + `main.rs` 的命令分派 + `tests/cli_compat.rs` | C2、C3、A（E07 的导出） | **T-02 硬验收**：`render`/`open`/`dom`/`layout` 四条命令输出**逐字节一致** |
| **C5** | **E17** `zl-taskcenter/src/*` + `zhulong/src/taskcenter_app.rs` + `tests/snapshot.rs` | C4、C1、A（E09 的审批）、B（E10） | 命中→动作→`decide()`→调 `Kernel`→**整页重生成**→渲染 |
| **C6** | **E15b** 窗口画布 vs Headless 画布的**抽样**一致性（`#[ignore]`，P1 软验收） | C2、C1 | **M5 的完成判定不依赖它** |

> **依赖图修正（对架构 §7.11 的 M5 子图）**：架构里 `E15 → E17`。本文改为 **`E15a → E17`**，`E15b`（抽样一致性）**不阻塞** E17，也不阻塞 M5 结项——理由：`E15b` 需要桌面会话，标 `#[ignore]`，且 PRD E15 ④ 已写明「M5 的完成判定不依赖 E15」。

#### C.3 批次 C 的独立验收方式

| # | 验收项 | 判定方法 |
| --- | --- | --- |
| C-1 | **E14 M-04 硬验收** | 同一页面字节 + 同一视口 + 同一夹具字体，分别走 (a) GUI `Page::load` → `Page::paint` → `Canvas`、(b) Headless `run_step` → `ensure_layout` → `paint` → `Canvas`；断言两个 `Canvas` **逐像素相等（容差 0）**，等价断言为 `to_png()` 字节相同。**口径（N9）**：比较的是**内核画布**，不是屏幕像素 |
| C-2 | **E14 Headless 行为** | Headless **始终** `ensure_layout`（产物里必有布局树）；**只有请求截图/视觉断言时才 `paint`**（未请求时**无帧产物**）；`Kernel` 的 **11 个方法**全部可用：`create_principal`/`create_task`/`submit_task`/`run_step`/`decide`/`pause_task`/`switch_mode`/`task`/`tasks`/`export_task`/`pump` |
| C-3 | **E14 S-A5** | 一个 Task 挂 2 个文档 → 两者 `node` 相同；时间线里的调度节点字段与 `Task.node` 一致；**不存在跨节点拆分路径**（`NodeRef` 只有 `Local`） |
| C-4 | **E16 T-02 硬验收** | `crates/zhulong/tests/cli_compat.rs`：固定输入（`examples/` 下固定页面 + 固定视口 1280×800 + 固定夹具字体 `zl-text/tests/fixtures/tiny.ttf` + 冻结时钟），对四条命令比对 **PNG 逐字节** / `dom` 文本逐字节 / `layout` 文本逐字节 / 退出码 / stderr 文本 |
| C-5 | **E16 命令行** | `task` 支持 `create`/`list`/`show`/`cancel`/`export`/`run` 六条子命令；输出**全部简体中文**；`task export` 的产物结构与 E07 一致；`task cancel` 对**已处于终态**的任务返回**明确错误**而非静默成功；错误信息含**任务 ID 或可定位信息**，**不含裸枚举名** |
| C-6 | **E17 G-01-1** | 构造 ≥ 3 个不同主体/模式/状态的 Task；**解析生成的 HTML**（不是看图），逐行取 `data-task` 对应行的文本，断言**主体、模式、状态三项**存在且与 `Kernel::task(id)` 的字段**逐一相等**；列表顺序**稳定**（两次渲染顺序相同） |
| C-7 | **E17 G-01-2 / G-01-3** | 语义面板渲染**明确空态文案**（非空白）；导出的任务事件清单中**不存在**语义产物；`TimelineKind` 的变体集合里**没有**升级类（有测试断言） |
| C-8 | **E17 G-01-4** | 构造 `WaitingApproval` 的 Task；断言列表行内有 `data-action="approve"` 与 `data-action="reject"`；模拟命中 → `UiAction::Approve` → **调用内核** → 状态转 `Running`；拒绝 → `Failed`。**全程不进入详情面板** |
| C-9 | **E17 UI 硬约束** | 生成的 HTML 中**不出现** `<script>`、外部样式表、`data:`/`http:` 资源引用；**只出现块级标签与 `inline-block` 的 `div`**；**不出现** Unicode 符号区段字符（C-18）；禁用元素（`data-disabled="1"`）**不产生** `UiAction`（C-17）；PNG 基线入库（`UPDATE_SNAPSHOTS=1` 更新并随代码提交） |
| C-10 | **E18 M-03** | 对 `Running` 的 Task 在**步边界**调用 `switch_mode` → 切换前后 `state` **完全相等**；时间线新增 `ModeChanged{from,to,by}`（**含 `by`**）；切换前后同一文档的 **DOM 快照逐字节一致**；**步中**调用返回错误且**状态不变**；AI/程序在策略不允许时 `Denied`；**PRD §5.4 的 5 种切换各一条测试** |
| C-11 | **E15（软）** | `WindowSet::poll_any()` 能在多窗口间取到事件；窗口画布与 Headless 画布**抽样像素**一致（抽样点写死，≥ 16 点）；该测试**必须标 `#[ignore]`**，无桌面会话时**跳过而不是失败** |
| C-12 | **E17 / E09 审批人权限边界（D-11）** | 由**无权主体**发起批准 → 内核在调用 `ApprovalLog::decide()` **之前**以 `decide()` 判定该主体能力；无权则**不写审批记录**、动作**不执行**、Task 状态**不变**，返回明确错误。`ApprovalLog::decide()` 仍只负责绑定并记录 `decided_by` 与校验审批 ID，`verify_approval` 仍只回答「有无已批准且未执行的记录」——**两个签名均不变**（A9/A10 已验收 API 零回退） |

#### C.4 批次 C 结束时的全仓测试基线增量预期

| 项 | 值 |
| --- | --- |
| 批次 B 结束基线 | **≥ 1309 / 0 / 3** |
| 批次 C **预期新增**（下限） | **≥ 54 条**（E14 ≥ 15、E15 ≥ 4、E16 ≥ 15、E17 ≥ 12、E18 ≥ 8） |
| 批次 C **预期基线（M5 结项）** | **≥ 1363 / 0 / 3** |
| 附加口径 | `Cargo.lock` 的 `source =` **0 行**、包数 = **19**；`IMPL_WHITELIST` 不变；`zl-platform/src/quota.rs` 零 `unsafe` 零 `cfg` |

---

## 7. Mermaid 依赖图（E01–E18）

> 对架构 §7.11 的 M5 子图做了**三处校正**：① `E15` 拆成 `E15a`（多窗口事件汇聚，E17 依赖）与 `E15b`（抽样一致性，`#[ignore]` 软验收，不阻塞）；② 补上裁定带来的新依赖边（类型下沉 → E02；`to_json` → E07；`zl-engine` 再导出 → E10）；③ 显式标出批次归属。

```mermaid
flowchart TD
    subgraph BA["批次 A · 数据模型与权限地基"]
        E01["E01 JSON 编解码<br/>zl-json"]
        E05["E05 StyledDocument 拆分<br/>zl-engine"]
        E02["E02 ID 与配额类型<br/>zl-task"]
        E03["E03 状态机<br/>zl-task"]
        E04["E04 Task 模型<br/>zl-task"]
        E06["E06 步与动作<br/>zl-task"]
        E07["E07 时间线与导出<br/>zl-task"]
        E08["E08 权限矩阵<br/>zl-principal"]
        E09["E09 审批流<br/>zl-principal"]
        MIGRATE["裁定前置<br/>类型下沉<br/>zl-principal ← zl-netctx"]
        TOJSON["裁定前置 C-21<br/>Dom/Style/Layout 的 to_json<br/>zl-dom · zl-css · zl-layout"]
    end

    subgraph BB["批次 B · 运行期机制"]
        E12["E12 配额计量<br/>zl-platform + zl-sched"]
        E11["E11 就绪队列<br/>zl-sched"]
        E10["E10 Document 可跳过布局<br/>zl-task"]
        E13["E13 步执行器<br/>zl-sched"]
    end

    subgraph BC["批次 C · 编排、命令行与任务中心"]
        E14["E14 Kernel 与 Headless<br/>zl-kernel"]
        E18["E18 模式切换<br/>zl-kernel + zl-task"]
        E15A["E15a 多窗口事件汇聚<br/>zl-platform"]
        E15B["E15b 窗口抽样一致性<br/>#[ignore] 软验收"]
        E16["E16 CLI task 子命令<br/>zhulong"]
        E17["E17 任务中心最小版<br/>zl-taskcenter + zhulong"]
    end

    subgraph PRE["已落地的上游"]
        C06["C06 主体身份<br/>zl-principal · M3"]
        C09["C09 注册表与绑定策略<br/>zl-netctx · M3"]
        C10["C10 内核雏形与文档加载器<br/>zl-kernel · M3"]
        A05["A05 TrueType<br/>zl-text · M1"]
        B08["B08 vertical-align<br/>zl-layout · M2"]
    end

    MIGRATE --> E02
    MIGRATE --> E08
    MIGRATE --> E09
    E01 --> E02
    E01 --> E07
    E01 --> E08
    E02 --> E03
    E02 --> E04
    E02 --> E12
    E03 --> E04
    E04 --> E06
    E04 --> E11
    E04 --> E12
    E05 --> E10
    E06 --> E08
    E06 --> E10
    E07 --> E10
    TOJSON --> E07
    E08 --> E09
    E12 --> E13
    E11 --> E13
    E10 --> E13
    E13 --> E14
    E08 --> E14
    E09 --> E14
    C10 --> E14
    E14 --> E18
    E10 --> E18
    E14 --> E15A
    E14 --> E15B
    E15A --> E17
    E14 --> E16
    E07 --> E16
    E16 --> E17
    E09 --> E17
    E10 --> E17
    A05 --> E17
    B08 --> E17
    E18 --> E17
    C06 --> E08
    C09 --> E09

    classDef batchA fill:#e8f5e9,stroke:#2e7d32
    classDef batchB fill:#fff8e1,stroke:#f9a825
    classDef batchC fill:#e3f2fd,stroke:#1565c0
    classDef pre fill:#f3e5f5,stroke:#6a1b9a
    class E01,E02,E03,E04,E05,E06,E07,E08,E09,MIGRATE,TOJSON batchA
    class E10,E11,E12,E13 batchB
    class E14,E15A,E15B,E16,E17,E18 batchC
    class C06,C09,C10,A05,B08 pre
```

**图注**：
- `MIGRATE` 与 `TOJSON` 是**裁定带来的前置**（不是 E 编号），必须与所在批次同批完成。
- `E15a` / `E15b` 的拆分是本文对架构 §7.11 的**校正**（见 §6.3 的说明）。
- `E17` 依赖 `E18`（模式切换的行内操作需要切换能力）；架构原图没有这条边，本文补上。

---

## 8. 共享知识（跨文件约定，工程师批量写码的唯一依据）

### 8.1 命名约定

| 类别 | 约定 | 反例（禁止） |
| --- | --- | --- |
| crate | 库 `zl-<域名>`；可执行 `zhulong` | `taskengine`、`task_engine` |
| 模块 | 名词、单数 | `budgets.rs`、`states.rs` |
| 自由函数 | 动词开头 | `transition` ✓ / `do_transition` ✗ |
| 类型 | `CamelCase`；枚举变体 `CamelCase` | — |
| 字段 / 局部变量 | `snake_case` | — |
| 常量 | `SCREAMING_SNAKE_CASE` | — |
| 新类型 | **一律 newtype + `#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]`**；**含 `f32`/`f64` 成员时只派生 `PartialEq`（可 `Copy` 则加 `Copy`，不派生 `Eq`/`Hash`）** | 裸 `u64` 跨 crate 传递 ✗；给 `Action`/`Step`/`TaskSpec`/`Viewport` 派生 `Eq` ✗（编译失败，D-02） |
| 中文文案 | **所有面向用户的字符串用简体中文**；协议字段名 / JSON 键用英文 `snake_case` | — |
| 注释 | 解释「**为什么**」而不是「做什么」；公开项必须有 `///` | — |
| 测试名 | 简体中文句子（允许下划线分词），如 `状态改变必有时间线条目` | `test_state_change_timeline` ✗（英文名与仓库现状不符） |

### 8.2 错误类型约定

- **每个 crate 一个 `XxxError` 枚举**：`zl-task::TaskError`、`zl-kernel::KernelError`、`zl-sched::QuotaExceeded`、`zl-platform::PlatformError`、`zl-json::ParseError`、`zl-task::ExportError`。实现 `Display` + `std::error::Error`。
- **不引入 `anyhow` / `thiserror`**（零第三方依赖）。
- **上层错误用 `From` 包裹下层**：`KernelError::Task(TaskError)`、`KernelError::Net(String)`。
- **错误分三类，且在类型上可区分**：
  | 类别 | 例子 | 上层处置 |
  | --- | --- | --- |
  | 可恢复 | `QuotaExceeded`、`NeedsApproval`、`Denied`、`Timeout` | 重试 / 等待 / 提示 |
  | 不可恢复 | `Internal`、`Io` | `pump` 返回 `KernelEvent::Fatal`，外壳决定退出码 |
  | 调用方错误 | `InvalidTransition`、`NotAtStepBoundary`、`GoalUnsupported`、`ModeInvalid`、`DocumentLimitExceeded` | **重试没有意义**，报给调用方改 |
- **中文文案格式**：`「无法连接 127.0.0.1:80：连接被拒绝」`——**冒号分层，不堆叠**。
- **错误文案里必须出现可定位信息**：任务 ID（如 `任务 T-7：配额超限（墙钟）`）、配额项名、文件路径。**禁止**只写裸枚举名（如 `QuotaExceeded`）。

### 8.3 ID 分配约定

| 类型 | 定义位置 | 分配方式 | 持久化 | 备注 |
| --- | --- | --- | --- | --- |
| `TaskId(u64)` | `zl-task::id` | 内核单调（`IdAllocator`），**从 1 开始** | **不持久化**；重启从 1 开始 | 导出文件带 `kernel_start_id` 区分（C-08） |
| `DocId(u32)` | `zl-task::id` | **每个 Task 内**单调，从 1 开始 | 随 Task 导出 | 产物文件名用它（`dom-1.json`） |
| `ApprovalId(u64)` | `zl-principal::ids` | 内核单调，从 1 开始 | 随审批日志 | — |
| `PrincipalId(u32)` | `zl-principal` | 内核单调；**人 = 0 固定**（`PrincipalId::HUMAN`）；注册表内唯一，**分配过的不复用** | 令牌文件记录 | 沿用既有约定 |
| `NetworkContextId(u64)` | **`zl-principal::ids`**（**M5 从 `zl-netctx` 迁入**，对外路径不变） | 注册表单调；**持久化到数据目录的计数器文件**，重启不重用 | 是 | C-02 |
| `KernelStartId(u32)` | `zl-kernel` | **进程内**单调（每次 `Kernel::new` 递增），从 1 开始 | 否 | C-08：**不引入墙钟**（会破坏字节确定性） |
| `TimelineKind` | `zl-task::timeline` | **显式 `u16` 编号，只增不复用**；**M5 共 11 个变体，9/10 留作 M7 升级/回退保留号**（C-16 / D-03） | 随导出 | §9.4 |

**跨 crate 引用任务的唯一方式**：`zl-principal` **不得依赖 `zl-task`**（会成环），因此 `Scope` 与 `ActionRequest` 用 **`TaskRef(String)`**（形如 `"T-7"`）而不是 `TaskId`。`TaskId` 提供 `fn as_ref(&self) -> TaskRef`。**这是本轮为「无环」付的代价，工程师不要试图「优化」成 `TaskId`。**

### 8.4 时间与时钟约定

- **全项目只有一个 `Clock` trait**，定义在 `zl-netctx/src/context.rs`（已落地），`zl-kernel` 原样再导出。**不得出现第二个同名 trait。**
  ```rust
  pub trait Clock: std::fmt::Debug + Send + Sync {
      fn now_ms(&self) -> u64;        // 墙钟（epoch 毫秒）
      fn monotonic_ns(&self) -> u64;   // 单调（纳秒）—— 已是 u64，**已闭合**
  }
  ```
- **「过了多久」一律用 `monotonic_ns()`**；「现在几点」用 `now_ms()`。**墙钟会被 NTP 校正跳变**，不得用于预算与时间线间隔。
- **禁止直接调用 `std::time::Instant::now` / `SystemTime::now`**（除 `Clock` 的实现所在模块与 `zl-platform/src/traits.rs` 的 `EventQueue::wait_event`）。
- **时间线事件存两个时间**：`t_mono_ns` = `Clock::monotonic_ns()` 的**绝对单调纳秒**（D-05；**不是**相对 Task 创建；冻结时钟下确定 → 可复现）与 `wall_ms: Option<u64>`（**M5 恒为 `None`**——v1 的预留位，不可复现数据不进时间线）。manifest 的 `created_at_mono_ns` 同口径。展示相对时长时用 `t_mono_ns - created_at_mono_ns` 现算，不另存字段。**注意 `Clock::now_ms() -> u64`，不是 `Option`**；不要假设时钟实现能返回 `None`，M5 的 `None` 是内核固定写入的。
- **时钟注入边界（D-06 最终形态：字段注入）**：`Clock` 只有 `zl-netctx` 一处定义、`zl-kernel` 原样再导出（公开路径不变）；**`zl-task` 不得依赖 `zl-netctx`，不得定义第二个时钟 trait**。`zl-kernel::Kernel::stamp()` 是**唯一取时点**，每次 `apply`/`switch_mode` 前调用 `task.set_clock_ns(monotonic_ns)`；**`Task` 只存 `u64` 值**（默认 0 = 未注入，D-07），不存函数指针 / trait 对象；`apply(&Trigger)` / `switch_mode(to, by)` 签名不变。**`&dyn Fn() -> u64` 是批次 B（E13）`execute_step` 的方法参数**，A8 不动 `zl-sched`。
- **导出里的时长一律用整数纳秒**（`cpu_time_ns` / `wall_time_ns`），不用浮点秒。
- **可复现性测试的输入三要素**：页面字节（本地夹具或录制的响应）、视口、冻结时钟。

### 8.5 快照与产物序列化约定

- **一切 JSON 走 `zl-json`**（`Value`）。**不得**手写 JSON 字符串拼接（导出、manifest、时间线一律用 `Value` 构造）。
- **对象保插入序**：`Value::Object` 是 `Vec<(String, Value)>`。**不要用 `HashMap`**。
- **`Int` 与 `Float` 是两个变体**：`1` 与 `1.0` 写出的字节**不同**。布局坐标用 `f32`，序列化时**转 `f64` 再用最短往返**（`format!("{}", v as f64)`），避免 `f32` 的十进制噪声。
- **产物序列化器放在数据所在的 crate**（C-21）：`Dom::to_json` / `StyleTree::to_json` / `LayoutTree::to_json`。**数据侧加字段时必须同步加导出字段**——这是「数据与序列化在一起」的全部意义。
- **产物「若产生」规则**：DOM/样式**必有**；布局/帧**仅在产生过**时出现。**未产生的产物不得出现空壳文件，也不得出现在 `artifacts[]` 里。**
- **导出目录**：不存在则创建；**存在且非空 → 报错**（`Err(ExportError::DirNotEmpty)`），**不静默覆盖**。CLI 的 `--force` 才覆盖。
- **校验和**：`fnv1a64:<16 位小写十六进制>`，实现在 `zl-task/src/export.rs`（约 10 行，**不引入任何 crate**）。**不用 SHA-256**（需约 150 行自研，M5 无密码学需求）。
- **PNG 帧**：`zl_paint::Canvas::to_png()`，编码器用 stored deflate → **逐字节确定** ✅。

### 8.6 平台与 `unsafe` 约定

- **零平台分支的纯 crate**（`zl-json`/`zl-task`/`zl-sched`/`zl-taskcenter`）：**不得出现** `cfg(target_os)`/`cfg(windows)`/`cfg(unix)`/`cfg(target_family)`；**不得**直接读平台环境变量（`WINDIR`/`HOME`/`XDG_*` 等）做平台判断。
- **平台分支只允许出现在 `crates/zl-platform/src/` 下**；**后端选择集中在一个函数里**（`lib.rs` 的 `open_platform_window()` 与 `quota_backend()`）。
- **`unsafe` 只允许出现在** `crates/zl-platform/src/win32.rs` 与 `crates/zl-platform/src/schannel.rs`（`IMPL_WHITELIST`，**M5 不改**）。`stub.rs` / `quota.rs` / `traits.rs` / `font.rs` / `path.rs` **不得出现 `unsafe`**。
- **每个 `unsafe` 块前必须有 `// SAFETY:` 注释**（紧邻上文，允许中间隔空行；护栏 R6 强制）。
- **`extern "system"` 块与 `#[link(name=…)]` 只允许在白名单文件里**（护栏 R5）。
- **涉及 `cfg` 的测试代码必须放在 `crates/zl-platform/src/` 的 `#[cfg(test)]` 模块里**——`crates/zl-platform/tests/` **不在**护栏规则 2 的豁免前缀下，在那里写 `#[cfg(windows)]` **会挂**。

### 8.7 零依赖与 workspace 约定

- **M5 不引入任何第三方 crate**。`Cargo.lock` 的 `source =` **保持 0 行**，包数 15 → **19**。
- **新 crate 的 `Cargo.toml` 必须**：`version.workspace = true` / `edition.workspace = true` / `license.workspace = true` 三个 workspace 字段；`[lints] workspace = true`；`#![forbid(unsafe_code)]` + `#![warn(missing_docs)]` 作为 `lib.rs` 的前两行。
- **根 `Cargo.toml` 是共享改动点**：同一时段只由一个人改；改时用 `git add <具体路径>` 精确暂存，**禁止 `git add -A`**。
- **依赖白名单**（架构 §8）在 M5 **不变**（仍为空）。

### 8.8 测试约定

| 约定 | 内容 |
| --- | --- |
| 位置 | 单元测试在模块内 `#[cfg(test)]`；集成测试在 `crates/<crate>/tests/` |
| 平台相关测试 | 需要桌面会话 / 特定平台的 → `#[ignore]`（如 E15b）；环境不满足时**跳过而不是失败** |
| 快照 | PNG / CLI 输出 / 任务中心页面统一用 `UPDATE_SNAPSHOTS=1` 更新，**基线文件入仓** |
| 夹具 | 二进制夹具优先用**零依赖的程序化生成器**（`crates/<crate>/tests/support/` + `examples/gen_*.rs`），产物入库，测试断言「入库文件 == 生成器输出」逐字节一致 |
| 字体 | 渲染相关测试**固定用** `zl-text/tests/fixtures/tiny.ttf`（夹具字体，`unitsPerEm = 1000`）；**不得**用系统字体跑快照 |
| 网络 | 一律用 `TcpListener` 起本地服务器，**不访问外网** |
| **基线数字** | **只认** `cargo test --workspace --offline` 输出里全部 `test result:` 行的 `passed`/`failed`/`ignored` **求和**；**禁止**用 `git grep -c "#\[test\]"` 静态计数拼 |
| **Windows 编译坑** | 本机跑全量若报 `failed to remove ... .rcgu.o: 拒绝访问`，**加 `CARGO_INCREMENTAL=0` 重跑**即可；**不是代码坏了** |
| **独立性** | 工程师与 QA **不共享测试向量**：QA 独立写验收套件（`crates/*/tests/qa_m5_*.rs`），不读工程师的实现细节 |
| **文件名前缀（D-13）** | QA 独立验收套件统一 `qa_m5_<主题>.rs`（沿用仓库 `qa_m1_`/`qa_m2_`/`qa_m3_` 惯例，跨批次可追溯）；**清单名与实际名不一致时以实际落盘文件为准**，按下列映射表定位 |

**「清单名 → 实际落盘文件」映射表（D-13，只读核对工作区）**：

| §4.1 清单里的主题名 | 实际落盘文件 |
| --- | --- |
| `crates/zl-json/tests/conformance.rs` | `crates/zl-json/tests/conformance.rs` + `qa_m5_a2_json.rs`（QA 独立） |
| `crates/zl-task/tests/state_machine.rs` | `crates/zl-task/tests/state_machine.rs` + `qa_m5_a4_a7.rs`（QA-2 独立） |
| `crates/zl-task/tests/export_v1.rs` | `crates/zl-task/tests/export_v1.rs` + `qa_m5_a8_a10.rs`（QA-3 独立） |
| `crates/zl-engine/tests/styled_document.rs` | `crates/zl-engine/tests/styled_document.rs` + `qa_m5_a3_behavior.rs`（QA 独立） |
| `crates/zl-principal/tests/policy_matrix.rs` | `crates/zl-principal/tests/qa_m5_a9_matrix.rs` + `qa_m5_a9_matrix_independent.rs` |
| `crates/zl-principal/tests/approval_flow.rs` | `crates/zl-principal/tests/qa_m5_a10_approval.rs` + `qa_m5_a10_approval_independent.rs` |
| （C-02/C-03 类型下沉回归） | `crates/zl-netctx/tests/qa_m5_a1_paths.rs` |
| （C-21 `to_json` 回归） | `crates/zl-layout/tests/qa_m5_a10_to_json.rs` |
| （D-06 时钟字段注入回归） | `crates/zl-kernel/tests/qa_m5_a10_clock_to_task.rs` |

### 8.9 提交纪律

1. **禁止覆盖式命令**：`git checkout -- .` / `git restore .` / `git checkout -q <commit> -- .` / `git reset --hard`。查历史版本用 `git show <commit>:<path>` / `git diff <commit> -- <path>`。
2. **精确路径暂存**：`git add <具体路径>`，**绝不 `git add -A`**；提交前 `git diff --cached --stat` 确认暂存区里只有自己的文件。
3. **每完成一个可独立验收的模块立即提交**，不攒。
4. **文档提交与代码提交分开**（不同时间片）。

---

## 9. 风险与待明确事项

### 9.1 M5 范围内的风险

| # | 风险 | 对 M5 的影响 | 缓解 / 备选 |
| --- | --- | --- | --- |
| **R-M5-1** | **线程模型无法硬杀失控 Task**（继承 R1 + C-22 裁定） | 「1 秒内终止」**只对阶段边界成立**；单个超长布局阶段内部不可中断；内存只有估算，无进程级硬顶；取消是**协作式**的 | **如实写进 M5 验收说明与 README 限制段**（C-09 ①④）。脚本（最常见的失控源）从 M6 起在 Job Object 里（M5 已把接口备好，见 C-06）；M9 整体进程化后彻底解决 |
| **R-M5-2** | **M5 的内存硬保证缺失**（C-06 删掉了「内核进程自身设总上限」那条） | 内存超限时**只能**在阶段边界判 `Failed(Quota(Memory))`；无法阻止内核进程被撑爆 | 内存估算口径必须**保守**（`Dom::len()` × 单节点估算 + 片段数 + 画布像素）；`Budget::max_memory_bytes` 默认 256 MiB；`TimelinePolicy::max_artifact_bytes` 默认 64 MiB（R6 的产物累积是主要来源） |
| **R-M5-3** | **M5 的 `Job::spawn` 是「先启动、后挂载」**（C-06） | 子进程在挂进 Job 前的极短窗口内不受限 | M5 的验收只要求「能创建/终止一个子进程」，**成立**。M6 的 F13 若要求「脚本进程绝不逃逸」，必须改用 `CreateProcessW` + `CREATE_SUSPENDED` + `ResumeThread`（约 120 行 `unsafe`，仍只落 `win32.rs`），**届时单独批准** |
| **R-M5-4** | **零依赖 JSON 的浮点格式化跨平台不一致**（继承 R12） | 「两次导出字节一致」只在**同平台**成立 | T-03 的判据限定为「**同平台、同输入、冻结时钟**」；导出格式 v1 的浮点写法固定（最短往返 + 整数/浮点分离）；必要时改为定点/字符串编码 |
| **R-M5-5** | **`zl-task` 与渲染层的耦合**（继承 R30 同类 + C-04 的处置） | M8/M9 复用 `zl-task` 时会拖进渲染栈 | C-04 已把依赖收窄到 `zl-engine` 一个 crate（比 §3.2 **少**两个）；**硬约束**：`zl-task` 的公共 API 不暴露渲染算法。彻底解耦（`zl-task-core`）属**范围变更**，须主理人批准 |
| **R-M5-6** | **`zl-principal` 成为「主体 + ID + 策略」三类东西的家**（C-02/C-03/C-19 的合并代价） | 语义边界模糊，可能继续膨胀 | **模块分区**：`ids.rs` / `policy.rs` / `approval.rs` / `lib.rs`（主体身份）；`Scope` **不引用 `TaskId`**（用 `TaskRef`）是硬约束；每个新类型必须在 §8.3 的表里登记 |
| **R-M5-7** | **时间线产物占内存**（继承 R6） | 长任务里 `Arc` 持有的布局/帧累积，内存配额自己先超 | `TimelinePolicy::max_artifact_bytes` 默认 64 MiB **且默认生效**（M5-R4 的要求）；超出只记摘要不存内容；`TaskSpec.timeline_policy` 可配（C-12 已把它列为字段） |
| **R-M5-8** | **M4 遗留：GUI 外壳未消费增量 API** | 任务中心每帧全量重排；M5 的性能基线不受增量红利 | **明确列入「M5 不交付」**（PRD §1.4）；M5 不要求接增量，也不因此改外壳 |
| **R-M5-9** | **任务中心 PNG 基线用夹具字体 → 中文是方框**（继承 R17）+ **符号字形缺失不会被快照发现**（C-18） | 快照守不住 CJK 字形与符号字形 | **禁止 Unicode 符号**（C-18）从源头消除「基线自洽但不可读」的缺陷；CJK 正确性由系统字体测试与人工截图覆盖（不进快照） |
| **R-M5-10** | **同一时间片只有一个成员改动工作区**（`docs/03-progress.md` 批次纪律） | 文档提交与代码提交冲突 | 文档与代码分开提交；精确路径暂存；禁止覆盖式命令（§8.9） |
| **R-M5-11** | **E15b 需要桌面会话** | 在无桌面环境（如 CI 容器）跑不了 | 标 `#[ignore]`；**M5 完成判定不依赖它**（PRD E15 ④ + 本文 §6.3 的依赖图修正） |

### 9.2 仍需用户/主理人拍板的事项

> 以下不是架构师能单方面定的。**每条给出架构师的建议默认值**，以便「不拍板也能按默认值开工」，但**默认值一旦被推翻就要回写本文**。

| # | 事项 | 架构师的建议默认值（可据此开工） | 影响 |
| --- | --- | --- | --- |
| **N-M5-1** | **M5 的 `Budget` 默认值**是否需要按主体/模式分档？ | **不分档**：`Budget::default()` 统一（`max_documents = 8`、`max_memory_bytes = 256 MiB`、`cpu_time = 60 s`、`wall_time = 300 s`、`network_bytes = 64 MiB`）。分档留给 M8 的令牌作用域 | E12、E13、E16 |
| **N-M5-2** | **导出的默认目录**放在数据目录（`%LOCALAPPDATA%/zhulong/exports/`）还是当前工作目录？ | **数据目录**（§9.8 的 `exports/<task_id>-<kernel_start_id>/`），与知识库、网络上下文同处；CLI 的 `--out` 可覆盖到任意目录 | E07、E16 |
| **N-M5-3** | **`zhulong taskcenter` 在 M5 是 GUI 窗口还是离屏 PNG？** | **GUI 窗口**（用 `zl-platform::Window`），无桌面会话时**自动降级为离屏渲染出 PNG**（与 P07 的 `open --headless` 同一模式，退出码 0）——这样任务中心在服务器版国产 OS 上也能看到 | E17 |
| **N-M5-4** | **M5 是否需要 `zhulong task` 的 `run` 子命令真的跑浏览器动作**（`click`/`type` 的命中测试）？ | **需要**：`run` 接受一段步定义（JSON），走 `Kernel::run_step`；`click`/`type` 通过 `Document::geometry()` 命中节点，**M5 不做输入事件派发到 DOM**（那是 M6 的 `zl-webapi` 绑定层），只记录 `StepEvent::DomMutation` | E16 |
| **N-M5-5** | **`Goal::Script`（程序一次性给全部步骤）在 M5 是否要真的自动跑完？** | **要**：`submit_task` 后由 `pump` 逐个执行 `Script` 目标的步；但**`ReadyQueue` 的 `max_concurrent` 默认值**建议先取 4 | E11、E14、E16 |
| **N-M5-6** | **M5 结项时是否要冻结 `zl-kernel` 的公开 API 并写进文档？** | **要**（PRD §7.2 已列）：M5 收尾时把 `Kernel` 的 11 个公开方法签名写进 `docs/02-architecture.md` §5.1，并标注「M6/M7 在此之上扩展，不改既有签名」 | M6、M7 |

### 9.3 本文对上位文档的回写清单（**不是本轮的工作**，供主理人排期）

| 文件 | 位置 | 改动 |
| --- | --- | --- |
| `docs/02-architecture.md` | §2.3 | 删「Job Object 给内核进程自身设总上限」行；改「内存（Task）」行为「估算 + 阶段边界」 |
| `docs/02-architecture.md` | §2.8 | 任务中心表补「状态用中文词、无 Unicode 符号」「接管按钮禁用态」 |
| `docs/02-architecture.md` | §3.1 / §3.2 | `zl-task` 依赖收窄为 4 个；`zl-principal` 承接 ID 与策略；`zl-engine` 加再导出 |
| `docs/02-architecture.md` | §4 | 按 §4 的文件清单替换 M5 部分 |
| `docs/02-architecture.md` | §5.1 | 按 §5 的签名草稿替换任务内核类图与签名 |
| `docs/02-architecture.md` | §7.5 | E01–E18 的文件/验收/依赖按本文修正（尤其 E05 的「109」→「1102/0/3」、E12 删 `entropy`、E15 拆 a/b、E17 的依赖） |
| `docs/02-architecture.md` | §7.11 | M5 子图按 §7 校正 |
| `docs/02-architecture.md` | §9.1 | `NetworkContextId` 换家 |
| `docs/02-architecture.md` | §9.6 | 白名单表**不变**（确认 `quota.rs` 仍为安全抽象层） |
| `docs/02-architecture.md` | §10 | 追加 §9.1 的 R-M5-1…R-M5-11 |
| `docs/02-architecture.md` | §11 | N2、N9 改判「已裁定」；表头计数 |
| `docs/04-m5-prd.md` | E03 ③ / T-01 | 「5 个终态」→「**4 个终态**」（C-20）；验收组数「52」→「**56**」（4 终态 × 14 触发器，D-01） |
| `docs/04-m5-prd.md` | §2.2 E12 | `entropy` 标注「**移出 M5 → M8**」（C-01） |
| `docs/04-m5-prd.md` | §6 | 逐条标注「已裁定 / 改判」与本文的对应编号 |
| `docs/01-prd.md`（PRD v1.0） | §4.4 行 4 AI 列 | 删「除非人预先授权到站点 + 动作类型」例外分支，改为「**必须审批**（M5 不含站点级预授权；站点 × 动作类型粒度归 M8）」（D-08） |
| `docs/01-prd.md`（PRD v1.0） | §4.4 行 9 AI 列 | 「仅自动升级（规则触发）或策略允许」→「**仅策略允许**（M5 无规则引擎；规则触发归 M7，升级走步边界显式 `switch_mode`）」（D-09） |
| `docs/01-prd.md`（PRD v1.0） | §4.4 行 6 程序列 | 「需作用域」补注「= 由**内核**登记 `Scope::Global` 作用域的 `CreateContext`/`DestroyContext` 能力；主体不可自行授予」（D-10） |
| `docs/02-architecture.md` | §5.1 权限矩阵说明 | 补 D-10 的「`Global` 仅内核登记与持有」与 D-11 的审批职责分离边界 |

---

*本文件是 M5 的增量设计，不替代 `docs/01-prd.md`、`docs/02-architecture.md`、`docs/04-m5-prd.md`。第 2 节的裁定一经主理人确认即为实现依据；第 9.2 节的待拍板项在得到答复前按建议默认值执行，答复后回写本文。*
