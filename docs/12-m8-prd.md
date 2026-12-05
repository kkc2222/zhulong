# 烛龙浏览器 M8「扩展」增量 PRD

| 项目 | 内容 |
| --- | --- |
| 文档版本 | v1.1（2026-12-05；按主理人裁定 D-30~D-36 回写，第 6 节七项问题全部落定，无待裁定项） |
| 作者 | 许清楚（产品经理） |
| 文档性质 | **增量 PRD**。上位文档为 `docs/01-prd.md`（PRD v1.0）与 `docs/02-architecture.md`（架构 v1.3）。本文件**不重写**上位文档，只写 M8 相对 M7 基线的增量：目标、范围、需求池、可验收判据、接口形态、冲突与裁定记录。 |
| 语言 | 简体中文（文档、注释、CLI 输出一律简体中文） |
| 编程语言 | **Rust**，沿用现有 workspace 与分层约定。 |
| 项目名（snake_case） | `zhulong_m8_extensions` |
| 代码基线 | M0–M7 全部完成并结项；HEAD `d8a0785`，工作区干净、与 origin/main 同步；基线 **1912 通过 / 0 失败 / 6 忽略**（`cargo test --workspace --offline` 运行时实测口径，见 `docs/03-progress.md`）；25 个自有 crate、**零第三方依赖**（`Cargo.lock` 中 `source =` 0 行）；核心 crate 一律 `#![forbid(unsafe_code)]`；`unsafe` 白名单仅 `zl-platform/src/win32.rs`（24 处）与 `schannel.rs`（14 处）。 |
| **依赖例外** | 用户**已批准** M8 引入 `wasmi`（纯 Rust Wasm 解释器）作为第一个第三方依赖，**仅限 `zl-wasm` 使用**。其余 crate 仍零第三方依赖：除 wasmi 依赖树外，`Cargo.lock` 的 `source =` 行数**不得新增**。 |
| 规格真相来源 | 架构 **§2.6 图**（zl-api/zl-mcp/zl-wasm 架构位置）、**§2.7**（网络上下文）、**Q9**（MCP 自研 JSON-RPC 2.0 + stdio）、**§3.2**（`zl-api`/`zl-mcp`/`zl-wasm` 三行：文件清单与依赖）、**§5.2**（网络上下文接口）、**§5.4**（语义与知识库接口）、**§7.8**（H01–H07 任务表）、**§12 N5**（令牌熵源）；`01-prd.md` §4.4（主体权限矩阵）、§6.3（扩展机制 E-A1~A6）、§6.4（网络上下文 N-A3/N-A4/N-A6）、§7.1（N-02）、§7.2（M8 完成判据）。本 PRD 的验收编号**全部沿用这些既有编号**，不新造。 |
| 追溯编号 | 需求池以架构 §7.8 的 **H01–H07** 为骨架，逐条映射到 P0/P1/P2；验收判据引用 **E-A1~E-A6、N-A3/N-A4/N-A6、K-A3、K-A5、Q9、N5、N-02、S-A2、Q2** 等既有编号。 |
| 阅读对象 | 主理人、架构师、工程师、QA |
| 裁定状态 | **七项已裁定（D-30~D-36），无待裁定项**（见第 6 节裁定结果表）。规格歧义 A–E 已由主理人定方向（见第 6.2 节），细节由架构师在 `docs/13-m8-design.md` 定稿并回写上位文档。 |

### 约定标记

- **必须 / 应当 / 可以**分别对应验收上的 **强制 / 目标 / 可选**。
- 「可验收判据」只允许出现 QA 可独立判定的事实（可执行断言、可比较的字节、可观测状态）。
- 规格冲突优先级：**用户裁定 > 类型定义 > 验收表 > 散文描述**。本轮七项裁定集中记录在第 6.1 节（D-30~D-36）；规格歧义 A–E 已定方向，细节由架构师定稿。
- 引用代码/文档事实处标注来源章节；**没有实测依据的性能数字一律不写**。

---

## 1. M8 产品目标与范围

### 1.1 一句话交付

**从「烛龙只能被人与内置 CLI 驱动」变成「本机程序与任意 AI 客户端都能经本地 API 与 MCP 安全驱动烛龙执行任务，Wasm 沙箱提取器能在内核内安全扩展语义提取，网络上下文可以带走，知识库 schema 演进可控」。**

### 1.2 基线事实（决定本轮边界）

- M7 已交付语义闭环（快照九分组 / `render_need` / Semantic 执行器 / 模型闸门 / 知识库 / 面板与 CLI）。知识库按主体命名空间隔离（G12–G14），但**没有 schema 版本冲突处理**——同名不同版本的 schema 目前不被拒绝，这是 H07 要补的洞。
- 网络上下文 v1（M3）已有创建 / 销毁 / 克隆（快照带分区键）/ 隔离（N-A1/N-A2/N-A5），但**导出/导入、策略细化、事件日志导出**未做（架构 §2.7：「导入导出、策略细化、事件日志导出在 M8（N-02，H06）」）。
- 内核外部接入面目前只有：人（窗口 / 任务中心）与 CLI 子命令（`open/render/dom/layout/task/taskcenter/ipc/webapi/kb`，`crates/zhulong/src/main.rs:81`）。**外部程序与 AI 客户端没有任何程序化入口**——M8 的 API 与 MCP 补的就是这块。
- `zl-principal` 已有 `ApprovalKind/ApprovalRequest/ApprovalLog/decide`（`approval.rs`）与权限矩阵（M5）；`zl-sched` 已有 `ResourceMeter` trait 与 `QuotaGuard`（`quota.rs`）；`zl-ipc` 已有 13 字节帧协议与 `Transport`/`Endpoint`（M6）——H03/H05 直接复用这些能力，不重造。
- `zl_platform::entropy` **尚不存在**（源码 grep 零命中）：H02 需在 `zl-platform/src/win32.rs` 白名单内新增约 20 行平台熵实现（架构 §12 N5 建议路线）。
- M5 冻结 `TimelineKind` 11 变体与三字段 `StepEvent::LayoutDependency`（裁定 D-18）：M8 的新事件**必须**走既有 `Timeline::push(NetEvent, data.category=...)` 通道，不得修改冻结类型。

### 1.3 产品目标（3 个，正交）

| # | 目标 | 衡量方式 |
| --- | --- | --- |
| **MG1** | **外部可驱动**：本机程序与任意 MCP AI 客户端能用令牌鉴权，经本地 API（stdio / TCP）与 MCP 服务驱动烛龙建任务、执行、取产物；有副作用的动作一律走与 AI 主体相同的审批流 | ① 经 TCP 调用 `task.create` 成功（H03 验收）；② MCP 工具清单可枚举、`snapshot` 返回与 API 导出一致（E-A5）；③ 副作用动作走审批流（E-A6）；④ 无作用域的调用被拒（H02 验收）；⑤ CLI 命令与 API 等价（E-A4） |
| **MG2** | **能力可安全扩展**：Wasm 提取器在内核内沙箱运行，输出并入语义快照并标注来源；越权宿主调用被拒并留痕，资源消耗计入 Task 配额 | ① 输出并入 `extras` 并标注来源（E-A1）；② 未授权宿主调用被拒并写时间线（E-A2）；③ CPU 时间与内存计入所属 Task（E-A3）；④ 全仓 unsafe 白名单不扩大（护栏） |
| **MG3** | **状态可迁移、演进可控**：网络上下文可导出/导入/留痕（为 M9 分布式铺路），知识库 schema 版本冲突被拒绝且迁移路径明确 | ① N-A3（导出含敏感信息需人确认）、N-A4（事件日志）、N-A6（AI 默认新上下文）通过；② 同名 schema 版本不同被拒绝并提示迁移、`migrate` 钩子可用（H07，K-A3 补充测试） |

> **为什么这三个目标正交**：MG1 管「谁进来」（外部接入面），MG2 管「进来之后能扩展什么」（内核内扩展），MG3 管「东西怎么带走与演进」（状态迁移与 schema 演进）。MG1/MG2/MG3 分别对应扩展三件套 **API+MCP / Wasm / 网络上下文+知识库**，三者共享的只有令牌与审批流。

### 1.4 M8 内交付（明确清单）

| 交付物 | 载体 | 架构编号 |
| --- | --- | --- |
| 本地 API 方法表（宏防漏标）、`dispatch(kernel, principal, method, params)`、错误码文档 | 新 crate `zl-api` | H01 |
| 令牌（随机 32 字节 + 作用域 → `Principal(Program)`） | `zl-api/src/tokens.rs`、`zl-principal/src/token.rs` | H02 |
| 本地 API 服务：stdio JSON Lines + TCP localhost，复用 `zl-ipc` 传输；`zhulong api --port` | `zl-api/src/local_server.rs`、`zhulong/src/api_cmd.rs` | H03 |
| MCP 服务：JSON-RPC 2.0 over stdio，`tools/list` 从方法表生成，bin `zhulong-mcp` | 新 crate `zl-mcp` | H04 |
| Wasm 组件：加载、提取器接口 `extract(dom_json) -> records_json`、宿主接口白名单、`ResourceMeter` 计入 Task | 新 crate `zl-wasm`（**唯一可用 `wasmi`**） | H05 |
| 网络上下文完整功能：克隆、导出/导入（导出需人确认）、分区策略生效到 `CookieStore` 键、事件日志导出 | `zl-netctx`、`zl-principal/src/approval.rs` | H06 |
| 知识库 schema 版本冲突拒绝 + `migrate(schema, from, to)` 钩子 | `zl-kb/src/{schema,store}.rs` | H07 |

### 1.5 M8 内**不**交付

见第 7 节「范围边界」。要点：不做 WebExtensions 兼容（Q2）、不接真实大模型（沿用 M7 口径）、不做远端节点（M9 的 I01–I05）、Wasm 仅解释执行（wasmi，不做 JIT）、MCP 只做 stdio 服务端不做远程传输。

---

## 2. 用户故事

> 覆盖 **人 / AI 客户端（MCP）/ 本机程序（API + Wasm 提取器作者）** 三类主体，每类 3 条，均可验收。故事序号 `US-M8-1~9` 为本 PRD 内部编号，不是规格编号。

### 2.1 人（Human）

| # | 故事 | 可验收判据 |
| --- | --- | --- |
| US-M8-1 | 作为任务 owner，AI 客户端经 MCP 替我执行「提交订单」这类副作用动作时，我在任务中心看到待审批动作并批准或拒绝，动作记在该 AI 主体名下。 | 副作用动作走与 AI 主体相同的审批流（**E-A6**，经 M5 `ApprovalLog`/`ApprovalRequest`）；无审批记录的动作不会被执行（P-02）。 |
| US-M8-2 | 作为人，网络上下文导出（含 Cookie 登录态等敏感信息）前必须经我确认，我能确认每一次导出是谁、什么时候发起的。 | 导出产生**人确认事件**并留痕（**N-A3**、PRD §10「安全 · 敏感导出」）；事件可经 `zhulong api` / `zhulong netctx` 口径查询（**N-A4**）。 |
| US-M8-3 | 作为人，我能在任务时间线里看到 Wasm 提取器越权调用宿主接口的拒绝记录，知道哪个组件在什么时候想干什么没被允许的事。 | 未授权宿主调用被拒且拒绝事件写入时间线（**E-A2**）；事件经 `Timeline::push(NetEvent, data.category=...)` 承载（D-18 约束）。 |

### 2.2 AI 客户端（MCP）

| # | 故事 | 可验收判据 |
| --- | --- | --- |
| US-M8-4 | 作为 MCP AI 客户端，我不改任何代码，把 `zhulong-mcp` 挂进客户端配置，就能枚举烛龙暴露的全部工具并理解每个工具的参数与语义。 | 服务启动后 `tools/list` 可被 MCP 客户端枚举，工具清单从 `zl-api` 方法表生成（**E-A5** 前半、H04）；MCP 报文为 JSON-RPC 2.0 over stdio（**Q9**）。 |
| US-M8-5 | 作为 MCP AI 客户端，我调用一次 `snapshot`，拿到的 JSON 与 API 导出逐字节一致，不需要学第二套格式。 | 一次 `snapshot` 调用返回的 JSON 与 API 导出一致（**E-A5** 后半）。 |
| US-M8-6 | 作为 MCP AI 客户端，我用令牌建任务、驱动步进、查询知识库，全程动作与资源都记在我（令牌映射的 `Principal(Program)`）名下。 | 令牌映射到 `Principal(Program)` 且无作用域调用被拒（**H02** 验收）；知识库五操作经令牌作用域鉴权（**K-A3** + M5 权限矩阵）。 |

### 2.3 本机程序（API 使用者 + Wasm 提取器作者）

| # | 故事 | 可验收判据 |
| --- | --- | --- |
| US-M8-7 | 作为自动化脚本作者，我经 `zhulong api`（TCP localhost 或 stdio）用令牌调用 `task.create` 等方法驱动内核，错误码与文档齐全，CLI 能做的事 API 都能做。 | 经 TCP 调用 `task.create` 成功（**H03** 验收）；每个操作有文档与错误码（**E-A4**）；CLI 命令与 API 等价测试通过（H01 `tests/cli_parity.rs`）。 |
| US-M8-8 | 作为 Wasm 提取器作者，我用 Rust 编译一个 `.wasm` 提取器挂到 Task 上，输入 DOM JSON、输出结构化记录，输出直接进入语义快照并标注我的组件来源——不必把整页 HTML 传到外部进程。 | 组件可加载到 Task，输出并入语义快照 `extras` 并标注来源（**E-A1**）；接口为 `extract(dom_json) -> records_json`（H05）。 |
| US-M8-9 | 作为 Wasm 提取器作者，我的组件失控（死循环、内存膨胀）时被计量终止，消耗计入所属 Task，其他 Task 与内核不受影响。 | CPU 时间与内存经 `ResourceMeter` 计入所属 Task 配额（**E-A3**）；超限行为按裁定 **D-34** 两级口径（组件级 trap / Task 级 Failed）；Task 级配额耗尽按 **S-A2** 在 1 秒内终止且不影响其他 Task。 |

---

## 3. 需求池（P0 / P1 / P2）

> **P0** = M8 必做：形成「外部接入（API+令牌+服务+MCP）→ 内核内扩展（Wasm 提取器）→ 状态迁移与演进（网络上下文完整功能 + schema 冲突拒绝）」的最小闭环。此范围与 `01-prd.md` §7.2 的 M8 完成判据（**E-A1~A6、N-A3/A4/A6 通过**）一致，P0 覆盖即达成该判据。
> **P1** = 本里程碑应做、可延到 M8 收尾；**P2** = 延后项，**不在本轮完成判定内**。
> 每条给出用户可见价值与 QA 可独立判定的验收判据；架构追溯列为 §7.8 原编号。

### 3.1 P0 —— 必做闭环（9 条）

| 编号 | 优先级 | 用户可见价值 | 可验收判据（引用既有编号） | 架构追溯 |
| --- | --- | --- | --- | --- |
| **H01** | P0 | 内核全部程序化能力收敛为一张有文档、有错误码、有权限标注的方法表，是 MCP 与 CLI 等价性的唯一事实来源 | 方法表用宏防漏标（名称、参数、`effect`、`caps` 四字段必须齐全，编译期拦截漏写）；`dispatch(kernel, principal, method, params)` 唯一分发入口；错误码文档随方法表生成。**E-A4**：每个操作有文档与错误码；CLI 命令与 API 等价（`tests/cli_parity.rs`） | H01（依赖 E16 G15） |
| **H02** | P0 | 外部程序与 MCP 客户端持令牌接入，权限有边界、动作有归属；无令牌/无作用域的调用一律被拒 | 令牌 = 随机 32 字节（**`zl_platform::entropy`**，实现在 `win32.rs` 白名单内，见 §12 **N5**）+ 作用域；映射到 `Principal(Program)`；**测试：无作用域的调用被拒**；存储与吊销口径已裁定 **D-31**（仅内存态：进程内注册表、不落盘、内核重启即失效；创建时明文仅显示一次；吊销列 P1） | H02（依赖 H01 E12） |
| **H03** | P0 | 本机程序有两个都能用的接入形态：脚本管道用 stdio、常驻集成用 TCP localhost，同一套方法表与鉴权 | stdio **JSON Lines** 模式与 **TCP localhost** 模式，复用 `zl-ipc` 传输；`zhulong api --port` 启动 TCP 模式；**测试：经 TCP 调用 `task.create` 成功**；报文形态见 §4.1；TCP 安全边界已裁定 **D-32**（只绑 `127.0.0.1` + 必须令牌鉴权） | H03（依赖 H02 F03） |
| **H04** | P0 | 任意支持 MCP 的 AI 客户端零代码接入烛龙；工具语义、审批流与 API 完全同源 | JSON-RPC 2.0 over stdio（**Q9**，自研、复用 `zl-json`）；`tools/list` 从 `zl-api` 方法表生成；调用经 `zl-api` 走同一 `dispatch`。**E-A5**：工具清单可枚举，`snapshot` 返回与 API 导出一致；**E-A6**：副作用动作走审批流；工具清单形态见 §4.2 | H04（依赖 H03） |
| **H05** | P0 | 提取逻辑可在内核内沙箱扩展：输出进语义快照、越权即拒、资源可控，不把整页数据搬出进程 | 加载组件；提取器接口 `extract(dom_json) -> records_json`；宿主接口白名单已裁定 **D-33**（首版仅只读时钟一项，**不得**调 `zl-kb`）；CPU/内存经 `ResourceMeter` 计入 Task。**E-A1**：输出并入 `extras` 并标注来源；**E-A2**：未授权宿主调用被拒并写时间线；**E-A3**：CPU 时间与内存计入所属 Task 配额。**`wasmi` 仅此 crate 可用** | H05（依赖 G15 E12 + 用户批准✅） |
| **H06-a** | P0 | 网络上下文可整体克隆，且 Cookie 分区隔离在克隆后不被削弱 | 克隆 = 复制 jar/cache 快照到新 id，**必须带分区键**（`snapshot_cookies_with_partitions()`，架构 §2.7）；分区策略生效到 `CookieStore` 键：不同分区下同名 Cookie 互不覆盖（**N-A4**）；克隆后的上下文满足 N-A1/N-A2 既有隔离测试 | H06（依赖 C09 E09） |
| **H06-b** | P0 | 登录态等敏感状态可以导出带走、在新机器导入还原——M9 分布式的前提；且带 Cookie 的导出必经人确认 | 导出/导入齐备；**导出含敏感信息，需人确认**（**N-A3**、N-02、PRD §10「安全 · 敏感导出」）；确认事件口径已裁定 **D-35**（走既有审批流，`ApprovalKind` 可新增导出确认变体，新增后跑 M5 审批流全量回归）；导出落 `<数据根>/exports/`（D-20 布局）；带人类上下文的 Task 不得迁移（S-A6）的校验输入即本条产物，为 M9 I02 铺路 | H06（依赖 C09 E09） |
| **H06-c** | P0 | 每个上下文「何时被谁绑定、发过什么请求」可整体导出留档，合规审计有据 | 事件日志导出：`NetEventLog`（绑定/请求摘要，环形上限）可导出为 JSON Lines（**N-A4**）；AI 主体默认新上下文、用人的上下文必须审批的既有口径不变（**N-A6**） | H06（依赖 C09 E09） |
| **H07-a** | P0 | 知识库不会被「同名不同版的 schema」悄悄写坏；冲突当场暴露并给出迁移指引 | 同名 schema 版本不同 → **拒绝写入并提示迁移**（错误信息含两版差异摘要与迁移指引）；**K-A3 补充测试**：冲突拒绝路径覆盖插入/更新/查询；`migrate(schema, from, to)` 钩子接口签名在 P0 落地（触发时机已裁定 **D-36**：迁移由人经 CLI 显式触发，不做启动自动迁移） | H07（依赖 G14） |

### 3.2 P1 —— 本里程碑应做、可延到收尾（3 条）

| 编号 | 优先级 | 用户可见价值 | 可验收判据 | 架构追溯 | 延后理由 |
| --- | --- | --- | --- | --- | --- |
| **H07-b** | P1 | 旧数据能按迁移钩子升到新 schema，而不是永远卡在拒绝 | `migrate(schema, from, to)` 可注册、可执行、执行结果可审计（迁移前后记录数一致或 tombstone 正确）；对夹具旧版本数据完成一次真实迁移 | H07（依赖 H07-a） | 触发时机已裁定 **D-36**：迁移由人经 CLI 显式触发（`zhulong kb migrate <namespace>` 形态），AI/程序不可触发，不做启动自动迁移。P0 先落「拒绝 + 提示 + 钩子接口签名」，迁移执行框架在本条补齐。 |
| **H02-b** | P1 | 令牌可被显式吊销，泄漏后能止损；多令牌可管理 | 吊销后的令牌调用立即被拒（测试覆盖）；`zhulong api token list/revoke`（形态待架构师定）可枚举与吊销 | H02（依赖 H02） | 存储与生命周期口径已裁定 **D-31**：首版仅内存态、重启失效，故吊销不阻塞 P0 闭环，列 P1 合理。 |
| **H05-b** | P1 | 提取器能调用受控的只读宿主能力，扩展白名单有先例可循 | 白名单新增项经注册机制进入、未注册调用仍被拒并写时间线（**E-A2** 回归）；新增项逐项有正反测试 | H05（依赖 H05） | 白名单首版已裁定 **D-33**（仅只读时钟一项）；扩展项逐项批准后再排期，不阻塞 P0 闭环。 |

### 3.3 P2 —— 延后（**不在本轮完成判定内**，2 条）

| 编号 | 优先级 | 用户可见价值 | 判定口径 | 架构追溯 | 延后理由 |
| --- | --- | --- | --- | --- | --- |
| **H02-c** | P2 | 令牌跨重启持久（程序/客户端不用每次重配） | 令牌落盘加密存储、重启后仍有效；吊销持久化 | H02 延伸 | 首版令牌仅内存态（裁定 **D-31**），持久化引入加密存储新面（密钥管理、`Cargo.lock` 红线），当前无真实使用方诉求，M9 节点握手（I03「握手 + 令牌」）前落地即可。 |
| **H03-b** | P2 | 非本机进程也能接入（局域网/远程调用 API） | TCP 监听地址可配置 + 传输层鉴权/加密方案落地并有测试 | H03 延伸 | M8 的服务对象是**本机**程序与 AI 客户端；远程接入的安全面（网络暴露、凭据传输）属于 M9 节点化范畴（I03），提前做只会扩大攻击面。 |

---

## 4. 界面/接口设计稿

> 以下为**形态示意**（报文与清单的样子），字段命名细节由架构师在设计文档定稿；`…` 表示省略。

### 4.1 本地 API：`zhulong api` 两种模式（H03）

**启动方式**

| 模式 | 命令 | 面向 |
| --- | --- | --- |
| stdio（JSON Lines） | `zhulong api --stdio --token <令牌>` | 一次性脚本、管道调用 |
| TCP（localhost） | `zhulong api --port 7601 --token <令牌>` | 常驻集成、多客户端 |

**报文形态（每行一个 JSON 对象，请求/响应一一对应）**

```text
→ {"id":1,"method":"task.create","params":{"goal":"巡检 a.com 价格页","mode":"semantic","network_context":"ctx-2"}}
← {"id":1,"ok":true,"result":{"task_id":"T-17","principal":"P-3","state":"Queued"}}

→ {"id":2,"method":"task.step","params":{"task_id":"T-17"}}
← {"id":2,"ok":false,"error":{"code":"E_APPROVAL_REQUIRED","message":"动作「提交订单」等待审批","approval_id":"A-9"}}

→ {"id":3,"method":"auth.whoami"}                     ← 未带有效令牌
← {"id":3,"ok":false,"error":{"code":"E_NO_SCOPE","message":"令牌缺少该方法所需作用域"}}
```

| 报文要素 | 规则 |
| --- | --- |
| `id` | 调用方提供，原样回传；TCP 多客户端下用于配对 |
| `method` | 与 `zl-api` 方法表同名（如 `task.create / task.step / snapshot.get / kb.query`） |
| `result` / `error` | 成功回 `ok:true+result`；失败回 `ok:false+error{code,message}`，`code` 来自 H01 错误码文档，`message` 为简体中文 |
| 鉴权 | TCP 模式每条请求须携带有效令牌（**D-32**：无有效令牌一律 `E_NO_SCOPE` 拒绝，不做无令牌只读例外，不做传输层加密）；stdio 模式由启动参数传入，进程生命周期内生效（**D-31**：令牌仅内存态、明文仅显示一次） |
| 传输 | 复用 `zl-ipc` 的 `Transport` 抽象（stdio = 字节流 Transport、TCP = `std::net` Transport），**不复用** 13 字节帧头——那是脚本进程协议，外部 JSON Lines 更友好（规格歧义 A 已定方向，ABI 细节由架构师定稿） |

**CLI 帮助输出形态**

```text
zhulong api — 本地 API 服务
  --stdio            以标准输入输出运行（JSON Lines，每行一个请求）
  --port <端口>      以 TCP 运行，仅监听 127.0.0.1
  --token <令牌>     接入令牌；缺省时打印生成的随机令牌（仅显示一次）
```

### 4.2 MCP 服务：`zhulong-mcp` 工具清单形态（H04）

**接入**：AI 客户端配置 `{"command":"zhulong-mcp","args":["--token","<令牌>"]}`，stdio JSON-RPC 2.0。

```text
→ {"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"demo"}}}
← {"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2024-11-05","serverInfo":{"name":"zhulong-mcp","version":"0.8.0"},"capabilities":{"tools":{}}}}

→ {"jsonrpc":"2.0","id":2,"method":"tools/list"}
← {"jsonrpc":"2.0","id":2,"result":{"tools":[
    {"name":"task.create","description":"创建任务（需作用域 task:create）","inputSchema":{"type":"object","properties":{"goal":{"type":"string"},"mode":{"enum":["gui","headless","semantic"]}},"required":["goal"]}},
    {"name":"task.step","description":"驱动任务执行一步"},
    {"name":"task.cancel","description":"取消任务（副作用动作需审批）"},
    {"name":"snapshot.get","description":"获取文档的语义快照 JSON"},
    {"name":"kb.query","description":"查询知识库记录（需作用域 kb:read）"},
    "…（与 zl-api 方法表一一对应，由 tools.rs 从方法表生成，不手抄）"
  ]}}

→ {"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"task.create","arguments":{"goal":"…"}}}
← {"jsonrpc":"2.0","id":3,"result":{"content":[{"type":"text","text":"{\"task_id\":\"T-17\",…}"}]}}
```

| 要素 | 规则 |
| --- | --- |
| 工具集 | **与 `zl-api` 方法表一一对应**，由 `zl-mcp/src/tools.rs` 生成（E-A5）；MCP 不新增 API 之外的能力 |
| `inputSchema` | 从方法表的参数标注生成；描述文本简体中文 |
| 副作用 | `effect != Read` 的工具调用经 `dispatch` 走审批流（E-A6），等待期间该 JSON-RPC 请求阻塞或返回「待审批」状态——由架构师按 `ApprovalLog` 的同步/异步形态定 |
| 主体归属 | 令牌 → `Principal(Program)`，全部动作记在该主体名下（H02） |

### 4.3 Wasm 提取器接口示意（H05）

**提取器契约**：组件导出一个函数 `extract(dom_json) -> records_json`，均为 UTF-8 JSON 字符串（或线性内存 + 长度对，由架构师按 wasmi ABI 定）。

```text
┌────────────────────────────────────────────────────────────────────┐
│ 内核（Task T-17，Semantic 步）                                      │
│                                                                    │
│  1. 取当前 DOM 序列化 JSON（输入形态已定：规格歧义 C → DOM JSON）    │
│     {"doc_id":1,"revision":7,"nodes":[                             │
│        {"path":"html>body>table[0]","tag":"table","cells":[…]}, …]}│
│                                                                    │
│  2. 调用组件 extract(dom_json)  ←—— wasmi 解释执行，白名单宿主接口  │
│     │                                                              │
│     │  越权调用（如尝试调用未注册的 kb.write）                       │
│     │  → 拒绝 + 时间线事件（E-A2）                                  │
│     │  CPU/内存用量 → ResourceMeter → Task 配额（E-A3）             │
│     ▼                                                              │
│  3. records_json                                                   │
│     {"records":[{"schema":"ticket_rule",                           │
│                  "fields":{"退票费":"票面20%","改签费":"免费"}}]}    │
│                                                                    │
│  4. 记录并入语义快照 extras 分组，来源标注：                          │
│     Source{task_id:"T-17", extractor:"wasm:fare-rules@1.0.0", …}   │
│     （E-A1：extras 内新增 wasm 提取分组，每条可回溯到组件名与版本）   │
└────────────────────────────────────────────────────────────────────┘
```

| 要素 | 规则 |
| --- | --- |
| 输入 | `dom_json`：只读 DOM 序列化 JSON；组件**默认无**网络、存储、DOM 直接访问（PRD §6.3 权限模型） |
| 输出 | `records_json`：记录数组，每条带 `schema` 名；schema 校验沿用 `zl-kb` `validate()`（K-A5），不合规记录整批拒绝并给原因 |
| 宿主接口 | 白名单机制：组件只能调用显式注册的宿主函数；未注册 → 拒绝 + 时间线事件（E-A2）。首版白名单已裁定 **D-33**：仅只读时钟一项（E-A2 因此有「白名单内正例调用成功 + 未注册调用被拒」的双向测试）；**不得**调 `zl-kb`，扩展项进 P1（H05-b）逐项批准 |
| 计量 | CPU/内存经 `ResourceMeter` 计入 Task；超限行为已裁定 **D-34**（两级口径，见下） |
| 失败 | 组件 trap / 输出不合规 → 该次提取返回错误并写时间线，不影响文档与快照其余分组 |

**D-34 计量超限两级口径**：① **组件级超限** → 组件 trap、本次提取失败、写时间线事件，Task **不必然失败**（提取器是可选增强）；② **Task 级配额耗尽** → Task `Failed`（原因：配额耗尽），沿用 **S-A2**（1 秒内终止且不影响其他 Task）。

---

## 5. 硬约束（全部可验证）

| # | 约束 | 验证方式 |
| --- | --- | --- |
| C1 | **`wasmi` 是唯一被批准的第三方依赖，仅限 `zl-wasm` 的 `Cargo.toml` 引用**；其余 crate 仍零第三方依赖 | 除 wasmi 依赖树外，`Cargo.lock` 的 `source =` 行数相对基线**不新增**；CI 检查 |
| C2 | 核心 crate 一律 `#![forbid(unsafe_code)]`；`unsafe` 仅允许出现在 `zl-platform/src/win32.rs`（现 24 处）与 `schannel.rs`（现 14 处）；**H02 的 `zl_platform::entropy` 平台实现只能写进 `win32.rs`（约 +20 行），不得新增白名单文件**；`zl-wasm` 属核心 crate，**自身零 unsafe**（wasmi 内部不受限，Q8 口径） | §9.6 静态护栏 + `SAFETY` 注释计数（M5/M6/M7 沿用口径） |
| C3 | 所有代码注释、文档、CLI 输出用简体中文 | 人工审查 + 现有约定 |
| C4 | 测试基线**只增不减**：起点 **1912 通过 / 0 失败 / 6 忽略**（HEAD `d8a0785`，运行时实测口径） | `CARGO_INCREMENTAL=0 cargo test --workspace --offline`，对全部 `test result:` 行求和 |
| C5 | M5 冻结类型（`TimelineKind` 11 变体、三字段 `StepEvent::LayoutDependency`）**不得修改**；M8 新事件（Wasm 越权拒绝、组件计量、上下文导出确认、令牌事件等）一律走既有 `Timeline::push(NetEvent, data.category=...)` 的 `category`/数据字段承载（D-18 沿用） | 对冻结文件的 diff 审查 + 事件 `category` 值回归测试 |
| C6 | M0–M7 既有公开 API 与 CLI 行为零回退（1912 基线即该承诺的载体）；`zhulong` 新增子命令（`api`）与新 bin（`zhulong-mcp`）不改既有子命令输出 | `tests/cli_parity.rs` + 既有 CLI 测试全绿 |
| C7 | 零遥测：API/MCP 服务不向任何外部地址发送数据（TCP 模式仅监听 127.0.0.1，见 **D-32**） | 代码审查 + 监听地址断言测试 |

---

## 6. 待确认问题 → 裁定结果

> 原 7 项待裁定问题（Q-M8-1~Q-M8-7）已全部由主理人裁定为 **D-30~D-36**，无待裁定项。

### 6.1 裁定结果表（D-30~D-36）

| 裁定 | 原问题 | 裁定内容 | 影响条目 |
| --- | --- | --- | --- |
| **D-30** | Q-M8-1 wasmi 版本与特性 | 采纳建议：钉精确版本（`=`）、关闭非必需特性（SIMD/threads 默认关）。**实测事实**：主理人已用独立探针实测 `wasmi = "0.32"` 在本机 `cargo fetch` 成功（约 3 分半，依赖树含 hashbrown/libc/spin/smallvec/wasmi_collections 等），网络通路可行。最终版本由架构师在 `docs/13-m8-design.md` 给出方案与依赖树清单，主理人批准后工程师执行 | H05、C1、§8 判定 3 |
| **D-31** | Q-M8-2 令牌存储与吊销 | 采纳建议：首版**仅内存态**——令牌进程内注册表、不落盘、内核重启即失效；创建时明文仅显示一次；吊销列 P1（H02-b）；持久化列 P2（H02-c）不变 | H02、H02-b、H02-c、§4.1 鉴权 |
| **D-32** | Q-M8-3 TCP 安全边界 | 采纳建议：只绑 `127.0.0.1`（源码级断言 + 测试），必须令牌鉴权，无有效令牌一律 `E_NO_SCOPE` 拒绝，**不做无令牌只读例外**，不做传输层加密 | H03、C7、§4.1 鉴权 |
| **D-33** | Q-M8-4 宿主接口白名单 | 首版白名单裁定为**仅只读时钟一项**（不给空集）——E-A2 因此有「白名单内正例调用成功 + 未注册调用被拒」的双向测试，护栏更立体；**不得调 `zl-kb`**；扩展项进 P1（H05-b）逐项批准 | H05、H05-b、§4.3 宿主接口 |
| **D-34** | Q-M8-5 计量超限行为 | 两级口径：**组件级超限** → 组件 trap、本次提取失败、写时间线事件，Task 不必然失败；**Task 级配额耗尽** → Task `Failed`（原因：配额耗尽），沿用 **S-A2** | H05、US-M8-9、§4.3 计量 |
| **D-35** | Q-M8-6 导出人确认 | 采纳建议：走既有审批流，复用 `ApprovalRequest/ApprovalLog`；`ApprovalKind` **不在 D-18 冻结名单**（冻结的只有 `TimelineKind` 11 变体与 `StepEvent::LayoutDependency` 三字段），架构师核实后可新增导出确认变体，但**新增变体后要跑 M5 审批流全量回归确认零回退** | H06-b、C5（冻结范围澄清） |
| **D-36** | Q-M8-7 migrate 触发时机 | 采纳建议：冲突时拒绝 + 指引，迁移由人经 CLI 显式触发（`zhulong kb migrate <namespace>` 形态，AI/程序不可触发），不做启动自动迁移；P0 落「拒绝 + 提示 + migrate 钩子接口签名」，H07-b（P1）落迁移执行 | H07-a、H07-b |

### 6.2 规格歧义 A–E（已定方向，细节由架构师在 `docs/13-m8-design.md` 定稿并回写上位文档）

| # | 歧义 | 已定方向 |
| --- | --- | --- |
| A | H03 报文信封与 `zl-ipc` 复用口径 | 采纳 PM 倾向：`zl-api` 用轻量信封（§4.1），复用 `zl-ipc` 的 `Transport` 抽象，**不复用** 13 字节帧头（那是脚本进程协议，外部 JSON Lines 更友好） |
| B | `zl-wasm` 文件清单两处不一致 | 以 §7.8 为准（`lib.rs` 存在）；架构师回写架构文档 §3.2 |
| C | `extract(dom_json)` 的输入形态 | 采纳：**DOM 序列化 JSON**（提取器面对原始 DOM，语义引擎面对快照，职责分离） |
| D | snapshot 方法命名口径 | 架构师在 H01 方法表定稿时统一命名，MCP 工具名 = API 方法名 |
| E | H02 依赖 E12 的语义 | 架构师澄清并在设计文档中写明，回写架构文档 |

---

## 7. 范围边界（明确不做）

| 不做 | 理由 | 归属 |
| --- | --- | --- |
| **WebExtensions 兼容**（manifest、content script、background page） | Q2 已定 P2：先把 Wasm + API + MCP 做出来；用户原话是「加 wasm + api + mcp」，未提扩展兼容 | M8 后单独评估 |
| **接真实大模型** | 沿用 M7 口径：`LanguageModel` trait 注入、`NoModel` 默认；远端模型客户端 G11 仍是 P2 | M8 不涉及 |
| **远端节点 / 分布式**（I01–I05：节点注册表、Task 迁移、远端代理、断线处理、多节点选择） | M9 范围；H06-b 的导出/导入是它的输入，但迁移执行、握手、代理都不在本轮 | M9 |
| **Wasm JIT** | 仅 wasmi 解释执行（先要正确与隔离，后要速度）；不含 WASI、不含 component-model 二进制 | 后续按需评估 |
| **MCP 远程传输**（HTTP/SSE/WebSocket 服务端） | Q9 已定 stdio；服务对象是本机 AI 客户端；远程接入属 M9 | M9 / 后续 |
| **API 网络暴露**（非 127.0.0.1 监听、传输加密） | 本机程序是唯一服务对象（D-32）；远程接入的安全面属 M9（H03-b） | M9 |
| **知识库跨主体共享/发布**（K-04，P2） | 与 H07 无依赖，需求未出现 | 后续 |
| **修改 M5 冻结类型**（`TimelineKind` 11 变体、`StepEvent::LayoutDependency`） | D-18 冻结约束（C5） | 永不（本轮） |

---

## 8. 完成判定（M8 结项条件）

1. **P0 全部 9 条**的验收判据逐条通过（H01–H05、H06-a/b/c、H07-a），即 `01-prd.md` §7.2 的 M8 完成判据 **E-A1~A6、N-A3/N-A4/N-A6** 全部满足；H07-a 覆盖 K-A3 补充测试。
2. 全量测试基线 ≥ **1912** 且 0 失败（运行时实测口径）。
3. `Cargo.lock`：wasmi 依赖树之外 `source =` 0 新增；`unsafe` 仅 `win32.rs`/`schannel.rs` 白名单内且计数变化可解释（`win32.rs` 允许 +entropy 的增量）。
4. 冻结文件（C5）零 diff；既有 CLI 与公开 API 零回退。
5. P1/P2 不阻塞结项，但延后理由须与第 3.2/3.3 节一致；第 6 节七项裁定（D-30~D-36）已全部落定并回写本文件（v1.1）。

---

## 9. 给架构师的移交清单（本 PRD 的边界承诺）

1. **信任既有能力，不重造**：审批流（`zl-principal/src/approval.rs`）、配额（`zl-sched/src/quota.rs` 的 `ResourceMeter/QuotaGuard`）、传输（`zl-ipc/src/transport.rs`）、JSON（`zl-json`）、KB 校验（`zl-kb` `validate()`）都已落地，M8 是**接线与暴露**，不是重写。
2. **裁定与歧义的落地口径**：七项裁定 **D-30~D-36** 已定（第 6.1 节）；规格歧义 A–E 已定方向（第 6.2 节），需要你在 `docs/13-m8-design.md` 中定稿细节，并回写架构文档（B：§3.2 的 `zl-wasm` 文件清单；E：H02 依赖 E12 的语义）。D-30 的 wasmi 版本方案与依赖树清单须先给你批准链上的主理人确认，再交工程师执行。D-33 裁定的白名单首版含**只读时钟一项**，注意 E-A2 的双向测试设计（正例 + 反例）。D-35 若新增 `ApprovalKind` 变体，**必须跑 M5 审批流全量回归确认零回退**。
3. **C1/C2 是最容易踩的红线**：wasmi 只进 `zl-wasm`；entropy 只进 `win32.rs`。P08 护栏的静态检查会盯着这两处。
4. 事件落点遵循 D-18：新事件走 `category`，不碰冻结类型（C5）。
