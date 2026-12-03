# 烛龙浏览器 M6「脚本骨架」增量架构设计

| 项目 | 内容 |
| --- | --- |
| 文档版本 | **v1.0**（2026-12-03） |
| 作者 | 高见远（架构师，Gao） |
| 文档性质 | **M6 增量设计**。上位文档为 `docs/01-prd.md`（PRD v1.0）、`docs/02-architecture.md`（架构 v1.3）、`docs/08-m6-prd.md`（M6 增量 PRD v1.0，许清楚，194 行）。本文件**不重写**上位文档，只写 M6 相对 M5 基线的增量：**裁定追记、crate 选型、依赖图、文件清单、数据结构与接口、调用流程、任务分解、共享约定**。 |
| 上游输入 | `docs/08-m6-prd.md`（12 条 P0 / 6 条 P1 / 3 条 P2，冲突 C-01~C-07，待确认 Q1~Q7）；主理人裁定 D-15/D-16/D-17；用户裁定「先搭骨架，引擎延后」。 |
| 代码基线 | M5 已结项（`05a6786`）：19 个自有 crate、**1687 通过 / 0 失败 / 6 忽略**（`docs/03-progress.md` 运行时实测口径）、**零第三方依赖**（`Cargo.lock` 中 `source =` **0 行**）、`unsafe` 仅 `crates/zl-platform/src/win32.rs`（24 处 `// SAFETY:`）与 `schannel.rs`（14 处）。 |
| 本轮范围 | **只写 `docs/09-m6-design.md` 这一个文件**。不改任何 `.rs`、不改任何 `Cargo.toml`、不动 PRD / 架构 / 进度文档。 |
| 阅读对象 | 工程师（照此批量写码）、QA（照此验收）、主理人（拍板 §10 待明确项） |

### 约定标记

- **必须 / 应当 / 可以**分别对应验收上的 **强制 / 目标 / 可选**。
- 规格冲突优先级：**用户裁定 > 主理人裁定 > 类型定义 > 验收表 > 散文描述**。本文引用的代码事实均已打开源码核对，标注 `文件:行`。
- 类型 / 字段 / 方法名用英文 `snake_case` / `CamelCase`（与现有代码一致）；**所有文档、注释、CLI 输出、错误文案用简体中文**。
- 本文的「裁定」（D 编号）是架构师的最终结论；与 PRD §6 的「建议裁定」（C 编号）冲突时**以本文为准**，需回写 PRD 的列在 §2.5 / §10.3，不动 PRD 文件本身。

### 修订记录（本设计新增裁定）

| # | 裁定摘要 | 起因 | 影响章节 |
| --- | --- | --- | --- |
| **D-15** | IPC 帧头 = **13 字节**（`4+1+1+2+1+4`），不是 12 | 架构 §2.4 第 334/342 行与 PRD M6-01 写「12 字节」为算术笔误；主理人裁定纠正，F01 验收按 13 字节 | §2.3、§6.1、§9.1、§2.5 追记 |
| **D-16** | `unsafe` 白名单**不扩大**：仅 `win32.rs` / `schannel.rs`；不新增 `x11.rs`，不为「未来 x11」留自动例外 | 架构 §2.3 v1.3 追记把边界放宽到「目录」并提「x11 未来」；主理人裁定 M6 收紧 | §2.3、§3.3、§9.6、§2.5 追记 |
| **D-17** | 基线判据改为「**原有 1687 全部保持通过（通过数只增不减）、0 失败、既有 6 个忽略项不新增未处理项**」 | PRD M6-12④ / §5 / §9 写「1687 通过」与新测试冲突；主理人裁定纠正措辞 | §2.3、§8、§9.7、§2.5 追记 |
| **D-18** | 脚本事件（布局依赖 / 崩溃 / 超时）落痕**不新增 `TimelineKind` 变体**：写进 `Timeline::push` 的 `data: Json`，含 `category` 判别字段；`kind` 复用 `TimelineKind::NetEvent`。布局依赖同时产 `StepEvent::LayoutDependency{api,doc,node}`（字段不变）供 M7 消费 | `qa_m5_a4_a7.rs:869/891` 硬断言 `TimelineKind` 恰好 11 个变体；`:998` 按三字段构造 `LayoutDependency`。加变体 / 加字段都会让 1687 基线回退 | §2.4、§6.4、§7.2、§9.4、§10.1 |

> D-15~D-17 是主理人裁定的落地；D-18 是本设计在核对 M5 护栏源码后新增的裁定，**不改变任何裁定结论、不降低任何验收强度**，只确定骨架事件的可实现落点。

---

## 1. M6 设计总述

**一段话**：M6 在 M5 任务内核之上，交付一段**与具体引擎无关的脚本通路**。它包含四个可独立替换的环节——自研 IPC 协议（`zl-ipc`）、可注入的 `ScriptEngine` trait 与诚实桩实现（`zl-js`）、带「需要布局」强制标注的 Web API 绑定骨架（`zl-webapi`）、独立脚本进程（`zl-scripthost` / `zhulong-script`）——并把 IPC 接入内核 `Kernel::pump`、把崩溃/超时/布局依赖落痕到 Task 时间线（`zl-kernel` 改造）。**引擎本体本轮不接**：`ScriptEngine` 藏在 trait 后面，桩实现明确拒绝真实 JS（`UnsupportedByStub`），换实现只改工厂/启动参数，不改绑定层与内核侧。全部新增代码遵守既有三条铁律：**零第三方依赖**、**`unsafe` 只在 `zl-platform/src/{win32,schannel}.rs`**、**内核层零平台分支、无 GUI 变更**。

**四环节解耦的判据（对应 MG2）**：

| 环节 | Owned by | 换它时不动谁 |
| --- | --- | --- |
| 帧协议 / 传输 / 端点 | `zl-ipc` | 引擎、绑定、内核业务逻辑 |
| 引擎 trait + 桩 | `zl-js` | 绑定层只认 `Value`/`ObjectHandle`/`ScriptEngine` |
| 绑定元数据 + dispatch | `zl-webapi` | 内核（内核不见绑定表）、脚本进程只按名字 dispatch |
| 脚本进程形态 | `zl-scripthost` | 内核只经 `Endpoint` 通信，不解引用引擎对象 |

**M6 与 M5 的真实接口只有两处**：① `Kernel::pump` 在既有窗口/任务处理之外多调一次 `Endpoint::pump`（无脚本进程时行为逐字节等同 M5，M6-11③）；② 内核侧 `ScriptDispatcher` 处理 `Host_LayoutQuery` 时复用既有 `zl-task::Document::ensure_layout` 与 `StepEvent::LayoutDependency`（不新增类型、不改既有类型字段）。

---

## 2. 裁定与冲突追记（核心产出）

> 本章逐条回应用户裁定、主理人裁定 D-15~D-17、PRD 冲突 C-01~C-07，并登记本设计新增的 C-08 / D-18。**这是本文最重要的对账章节**。

### 2.1 用户裁定落地：先搭骨架，引擎延后

用户裁定原文要点（PRD §1.2）：M6 只交付「进程隔离 + 自研消息协议 + 可注入 `ScriptEngine` trait + 桩实现 + Web API 绑定骨架」；引擎本体（Boa / QuickJS / 自研）留待拍板；trait 必须能随时替换实现，骨架不得绑死具体引擎。**优先于** `01-prd.md` §11 Q1 与 `00-overview.md` 第 54 行的「集成 Boa」推荐。

落地方式：

1. `zl-js` 的公开依赖表中**不出现任何引擎 crate**（依赖仅 `zl-ipc` + `zl-json`，见 §4）；`ScriptEngine` 是唯一公开引擎 trait，**不保留 `JsEngine` 双 trait**（C-05）。
2. 引擎实例由工厂函数 `EngineFactory` 产生，`zhulong-script` 的 `--engine` 参数**只有 `stub` / `fake`**（C-04），默认值 `stub`。
3. 桩实现 `StubScriptEngine` 只接受预注册桩指令，未知源码返回 `UnsupportedByStub`，CLI 输出含「桩实现，不执行真实 JavaScript」字样（M6-06）。
4. Boa 等候选**不进入本轮任何 crate 的 Cargo.toml**，仅在 §10 作为待明确项登记。

### 2.2 冲突追记 C-01~C-08（PRD §6 逐条 + 本设计新增 C-08）

| # | 冲突来源 | 旧文说法 | 本设计处理 | 依据 |
| --- | --- | --- | --- | --- |
| **C-01** | `01-prd.md` §7.2 第 506 行、§11 Q1 | M6 =「JS 引擎（选型见 Q1）在独立进程运行」，Q1 推荐 Boa | **引擎延后**：Boa 仅为未来候选；引擎适配器列 P2（M6-19）并标注「需用户批准依赖」。本设计不建 `zl-js-boa` | 用户裁定 > 旧文推荐 |
| **C-02** | `00-overview.md` 第 30、54 行 | M6 预估 15 模块，团队推荐集成 Boa 0.22 | 架构编号 F01–F15 保留作**追溯**，15 不是交付承诺；F06/F15 延后，新增桩实现任务；Boa 推荐不作开工依据 | 用户裁定 > 散文推荐 |
| **C-03** | `01-prd.md` 第 506 行「怎样算完成」 | 「页面脚本可运行；绑定层标注测试通过」 | 拆分判据：本轮只要求「脚本会话可建立、桩指令可执行、绑定标注测试通过」；**禁止把桩通过写成 JS 可运行** | 用户裁定 + M6-06 诚实桩 |
| **C-04** | `02-architecture.md` §7.6 F12 | `--engine boa\|fake` | 本轮 `--engine` **只有 `stub\|fake`**；`boa` 值在用户批准依赖并实现适配器后再加。未知引擎参数返回中文错误并退出（M6-09④） | 用户裁定 |
| **C-05** | `02-architecture.md` §2.9 第 504 行、§5.3 第 1143 行 | trait 名为 `JsEngine` | 统一称 **`ScriptEngine`**，方法集与线程归属沿用 §2.9；**不保留两套公开 trait**。类图中 `JsEngine` 一律写作 `ScriptEngine` | 用户裁定 > 旧类型名 |
| **C-06** | `01-prd.md` §5.3、`02-architecture.md` §2.2 第 276 行 | R-L1-a 命中后由 `render_need` 给 `(L1, 原因码)` 并升级 | **机制保留、规则延后**：绑定层只发 `Host_LayoutQuery`、记 `LayoutDependency`、直接 `ensure_layout` 升 L1 并标 `R-L1-a`；`render_need` 规则裁决属 M7。**接口形状对 M7 稳定**（见 §7.2、§9.4） | 范围边界 |
| **C-07** | `02-architecture.md` §7.6 F13 | 死循环 1 秒内 Job Object 终止 | 机制不变但降为 **P1**（M6-17）：无真实引擎时由桩进程模拟死循环；崩溃隔离（P0，M6-10）**不依赖该验收**，用桩进程即可 | 用户「先搭骨架」裁定 |
| **C-08** | **本设计新发现**：`02-architecture.md` §2.4 第 334/342 行 + `08-m6-prd.md` M6-01 | 帧头「固定 12 字节」，且偏移标注 `9 12 u32 req_id` | 12 是算术笔误：字段 `4+1+1+2+1+4 = 13`。帧头定 **13 字节**，偏移标注改 `9 13`。由 **D-15** 裁定，F01 验收按 13 字节 | 类型/字段算术 > 散文数字 |

### 2.3 主理人裁定 D-15 ~ D-17（逐条落地）

| # | 裁定（最高优先级） | 本设计落地位置 | 覆盖的旧表述 |
| --- | --- | --- | --- |
| **D-15** | 帧头 = **13 字节**。字段布局与语义不变：`payload_len u32`@0 / `proto_major u8`@4 / `proto_minor u8`@5 / `kind u16`@6 / `flags u8`@8 / `req_id u32`@9，结束偏移 13 | §6.1 `HEADER_LEN = 13`、帧头偏移表；§9.1 字节序约定；§8 T02 验收 | 架构 §2.4 第 334/342 行「12 字节」「`9 12`」；PRD M6-01①「12 字节」 |
| **D-16** | `unsafe` 白名单**不扩大**：仅 `win32.rs`/`schannel.rs`；**不新增 `x11.rs`**，未来 x11 不自动获例外。`PipeTransport` 用 `std::process::Command` + 继承 stdio 等安全 API，不新增含 `unsafe` 的文件 | §3.3、§6.1 `PipeTransport` 用 std 句柄；§9.6 白名单约定；§8 T05 红线验收 | 架构 §2.3 v1.3 追记「边界放宽为一个目录」；PRD §5 表格「`x11.rs(未来)`」 |
| **D-17** | M6-12 改为「原有 **1687 全部保持通过（通过数只增不减）**、0 失败、既有 6 个忽略项**不新增未处理项**」 | §8 T05 验收；§9.7 基线判据；§10.4 待明确 | PRD M6-12④ / §5「不倒退」行 / §9 完成判定第 2 条的「1687 通过」表述 |

### 2.4 本设计新增裁定 D-18：脚本事件的落痕落点

**问题**：Q7 要求「崩溃/超时/布局依赖写 Task 时间线、`task export` 可读回」，而 C-06 要求 `StepEvent::LayoutDependency` 供 M7 消费。核对源码发现两条硬约束：

- `crates/zl-task/tests/qa_m5_a4_a7.rs:869/891` 硬断言 `TimelineKind` **恰好 11 个变体**、discriminants 固定为 `[1,2,3,4,5,6,7,8,11,12,13]`（9/10 是保留空号）。**新增变体 → 基线回退**。
- `qa_m5_a4_a7.rs:998` 按 `StepEvent::LayoutDependency { api, doc, node }` **三字段构造**。给该变体加 `reason` 字段（如 PRD M6-08③「事件带原因码」的字面理解）→ 该测试编译失败 → 基线回退。

**裁定 D-18**：

1. **不改 `TimelineKind`（仍 11 变体）、不改 `StepEvent::LayoutDependency`（仍三字段）**。
2. 脚本事件经 `Timeline::push(kind, data, t_mono_ns, wall_ms)` 写入 Task 时间线（`data: zl_json::Value` 可自由塞字段，签名已存在，`crates/zl-task/src/timeline.rs:110`）。`kind` 统一取 **`TimelineKind::NetEvent`**（脚本事件皆由 IPC 往返产生，语义最贴近；且无需新变体）。`data` **必须**含 `category` 字段，取值：`LayoutDependency` / `ScriptCrashed` / `ScriptTimeout` / `ScriptEval`。
3. 布局依赖的 `data` 含 `category` / `api`（API 名可回读）/ `doc` / `node` / `reason: "R-L1-a"`。因此 PRD M6-08②③「API 名可回读、事件带原因码 R-L1-a」由**时间线 `data`** 满足，而非给 `StepEvent` 加字段。
4. 内核侧**同时**产出 `StepEvent::LayoutDependency{api,doc,node}` 放入当前步的事件缓冲（`Vec<StepEvent>`，`zl-kernel` 新增内部字段），供 M7 `render_need` 消费，**字段结构不变**。这保证 C-06「接口形状对 M7 稳定」。
5. 崩溃/超时分别记 `category=ScriptCrashed` / `ScriptTimeout` 的时间线条目，并驱动 Task 状态机进入失败态（M6-10②）。

> **为什么这样切**：`task export` 的 `Timeline::export()`（`crates/zl-task/src/export.rs:44-63`）导出的正是 `TimelineEvent{seq,t_mono_ns,wall_ms,kind,data}`，`data` 原样写出 → 脚本事件天然「可读回」，**无需改导出格式 v1**（规避 D-12 冻结的字节基线）。M7 若要给脚本事件独立 `TimelineKind` 变体，另立裁定并同步修 `qa_m5_a4_a7.rs`。

### 2.5 追记索引（回写清单，供主理人排期；本轮不改这些文件）

| 目标文件 | 位置 | 回写内容 | 来源 |
| --- | --- | --- | --- |
| `docs/02-architecture.md` | §2.4 第 334 / 342 行 | 「12 字节」→「13 字节」；`9 12` → `9 13` | D-15 / C-08 |
| `docs/02-architecture.md` | §2.9 第 504 行、§5.3 第 1143 行 | `JsEngine` → `ScriptEngine`（全文统一，不留双 trait） | C-05 |
| `docs/02-architecture.md` | §7.6 F12 | `--engine boa\|fake` → `--engine stub\|fake` | C-04 |
| `docs/02-architecture.md` | §2.3 v1.3 追记、§5 表格 | unsafe 白名单措辞收紧为「仅 win32.rs / schannel.rs，x11 未来不构成自动例外」 | D-16 |
| `docs/08-m6-prd.md` | M6-01① / §5 / M6-12④ / §9 | 帧头 13 字节；基线判据按 D-17 措辞；Q3 的「12 字节头」同步 | D-15 / D-17 |
| `docs/01-prd.md` | §11 Q1、§7.2 第 506 行 | 标注「Boa 推荐本轮作废，引擎延后」 | C-01 |

---

## 3. 实现方案与 crate 选型

### 3.1 难点分析与新增 crate 职责

| 难点 | 方案 | 对应 crate |
| --- | --- | --- |
| 消息边界 + 版本可判 + 防 OOM | 自研 13 字节小端帧头 + `MAX_PAYLOAD` + 主版本不符断开 / 未知 kind 不断开；控制负载走既有 `zl-json`（确定键序、忽略未知键），大块走二进制负载 | `zl-ipc` |
| 本机进程互通且零 `unsafe` | `std::process::Command` 起子进程，继承 stdio 作匿名管道；`Transport: Send` 阻塞式，每条连接一个读线程把帧送 `mpsc`，`Endpoint::pump` 在调用方线程非阻塞分发 | `zl-ipc` |
| 引擎选型待定又要开工 | 句柄式值模型（`Value`/`ObjectHandle(u64)`/`ClassId`）+ `ScriptEngine` trait（不带 `Send`，沿用 §2.9 线程归属）+ `EngineFactory` 工厂；桩与替身实现全部方法 | `zl-js` |
| 新增 API 漏标「需要布局」 | 编译期 `bindings!` 宏强制字段 + 无 `Default`；测试期 R-L1-a 双向比对；运行期 `dispatch` 先查 `needs` 再调 `handler`（三道防线） | `zl-webapi` |
| 崩溃不影响内核与 GUI | 每 Task 一脚本进程，内核持 `JobObject` + 墙钟截止；`Endpoint` 读线程独立 → 内核主线程不阻塞；`on_closed` → 标 `script_crashed` + 时间线 + Task 失败态 | `zl-kernel` + `zl-platform`（既有安全 API） |
| 进程独立启动与可替换引擎 | bin `zhulong-script`：读连接参数 → 握手 → 按 `--engine` 装桩/替身 → 主线程 `Endpoint::pump` | `zl-scripthost` |

**新增 crate 一览（4 个）**：

| crate | 类型 | 职责 | 内部依赖 | 追溯 |
| --- | --- | --- | --- | --- |
| `zl-ipc` | lib | 帧编解码、消息类型/错误码表、`Transport` + `PipeTransport`(+`TcpTransport` 骨架)、握手、`Endpoint`（请求关联/超时/pump） | `zl-json` | F01 F02 F03 F04 / M6-01~04、M6-16 |
| `zl-js` | lib | `Value`/`ObjectHandle`/`ClassId`/`JsError` 值模型；`ScriptEngine` trait + `HostFn`/`HostContext`；`StubScriptEngine` 诚实桩；`FakeEngine` 测试替身 | `zl-ipc` `zl-json` | F05 / M6-05、M6-06 |
| `zl-webapi` | lib | `BindingSpec`/`Needs`/`Effect`/`ApprovalKind` 元数据；`bindings!` 宏 + 注册表 + 宏生成 `dispatch`；R-L1-a 全名单几何绑定；DOM/事件/定时器/fetch/导航 P1 骨架 | `zl-js` `zl-json` | F07 F09 / M6-07、M6-08、M6-13~15 |
| `zl-scripthost` | **bin `zhulong-script`** | 脚本进程入口：参数解析（`--engine stub\|fake`）、握手、装引擎、`Handler` 把 `Script_*` 转引擎调用、`HostContext::host_request` 经 `Endpoint` 回内核 | `zl-ipc` `zl-js` `zl-webapi` `zl-json` | F12 / M6-09 |

**改造的既有 crate（2 个 + CLI）**：`zl-kernel`（`script_host.rs` 脚本会话 + `Kernel::pump` 集成，M6-10/11）、`zhulong`（CLI `ipc --trace` / `webapi --list`，M6-18 P1）。**`zl-platform` 不改**：`JobObject::{create,spawn,terminate}` 已是安全签名，直接复用。

### 3.2 为什么这样切分

1. **`zl-js` 与 `zl-webapi` 分开**：trait/值模型是「引擎无关契约」，绑定表是「Web 语义」。分开后换引擎只动 `zl-js` 下游的适配器（本轮不建），绑定表零改动（MG2③）。
2. **`zl-scripthost` 独立成 bin crate**：脚本进程与内核进程**物理隔离**，它**不依赖 `zl-kernel`**（否则会把整个内核链拉进脚本进程，且违反「内核进程里不出现引擎对象」）。两者只靠 `zl-ipc` 通信。
3. **`zl-ipc` 不依赖任何业务 crate**：协议层若依赖 `zl-task`（为拿 `DocId`）会拉高层次并制造环风险；协议层用 `u32` 表示 doc、JSON 透传即可。
4. **桩与替身放 `zl-js` 而非 `zl-scripthost`**：QA 可在单测里直接构造 `StubScriptEngine`/`FakeEngine` 断言，不必起进程；进程只做工厂选择。

### 3.3 零依赖与 `unsafe` 红线如何保持

- **零第三方依赖**：4 个新 crate 的 `Cargo.toml` 只写内部 `path` 依赖；根 `Cargo.toml` 的 `[workspace.dependencies]` 增加 4 行 path 项。`Cargo.lock` 包数 19 → **23**，`source =` 保持 **0 行**（M6-12①）。JSON 一律复用 `zl-json`，不引入 `serde`；超时/并发用 `std::thread` + `mpsc::recv_timeout`，不引入 `tokio`。
- **`unsafe` 不扩大（D-16）**：4 个新 crate + `zl-kernel` 改造全部零 `unsafe`，根部 `#![forbid(unsafe_code)]`。`PipeTransport` 用 `ChildStdin`/`ChildStdout`（`std::process` 提供，安全）。`TcpTransport` 用 `std::net::TcpStream`。**不新增 `x11.rs`，不为任何「未来」引擎 FFI 开口子**——C/C++ 引擎若将来入选，FFI 落点须单独申请（M6-19②）。
- **中文**：新增文件前两行 `#![forbid(unsafe_code)]` / `#![warn(missing_docs)]`；公开项 `///` 中文注释；错误文案含定位信息、不裸写枚举名。

### 3.4 架构模式

- **分层 + 端口适配器**：`zl-ipc` 是传输端口（`Transport` trait），`zl-js` 是引擎端口（`ScriptEngine` trait），`zl-webapi` 是 Web 语义适配器，内核通过 `Handler` 端口接收脚本请求。双向都是 trait 注入，无具体类型反向依赖。
- **单线程内核 + 独立读线程**：沿用 M5 事件循环模型；`Kernel::pump` 不阻塞等待脚本，脚本侧同步请求在 `pump` 里即时回复（布局微秒~毫秒级）。

---

## 4. crate 依赖图（M6 完成后形态，无环检查）

```mermaid
graph TD
    subgraph L0["L0 · 基础"]
        ZJ["zl-json"]
        ZT["zl-task"]
        ZP["zl-platform"]
        ZTX["zl-text"]
    end
    subgraph L1["L1 · IPC"]
        ZI["zl-ipc"]
    end
    subgraph L2["L2 · 引擎端口"]
        ZJS["zl-js"]
    end
    subgraph L3["L3 · Web 绑定"]
        ZW["zl-webapi"]
    end
    subgraph L4["L4 · 脚本进程"]
        ZSH["zl-scripthost (bin zhulong-script)"]
    end
    subgraph K["内核进程（既有改造）"]
        ZK["zl-kernel"]
        ZH["zhulong (CLI)"]
    end

    ZI --> ZJ
    ZJS --> ZI
    ZJS --> ZJ
    ZW --> ZJS
    ZW --> ZJ
    ZSH --> ZI
    ZSH --> ZJS
    ZSH --> ZW
    ZSH --> ZJ
    ZK --> ZI
    ZK --> ZJ
    ZK --> ZT
    ZK --> ZP
    ZK --> ZTX
    ZH --> ZK
    ZH --> ZI
    ZH --> ZW

    classDef newnode fill:#dff,stroke:#081,stroke-width:2px;
    class ZI,ZJS,ZW,ZSH newnode;
```

**依赖方向表与环检查**：

| crate | 允许的依赖（新增部分） | 禁止依赖 | 环风险与规避 |
| --- | --- | --- | --- |
| `zl-ipc` | `zl-json` | `zl-js`/`zl-webapi`/`zl-task`/`zl-kernel` | 若为了 `DocId` 去依赖 `zl-task` → 拉高层；改用 `u32` 透传 |
| `zl-js` | `zl-ipc`、`zl-json` | `zl-webapi`/`zl-kernel` | **D-14 教训**：`HostContext::host_request` 的 `Json`/`IpcError` 分别在 `zl-json`/`zl-ipc`，二者都是更底层，签名合法无环 |
| `zl-webapi` | `zl-js`、`zl-json` | `zl-kernel`/`zl-scripthost` | 若依赖 `zl-js` 的下游适配器会成环；本轮无适配器 |
| `zl-scripthost` | `zl-ipc`、`zl-js`、`zl-webapi`、`zl-json` | `zl-kernel` | **最高风险点**：一旦依赖 `zl-kernel` 会把内核链拉进脚本进程。脚本进程只经 `Endpoint` 通信 |
| `zl-kernel` | 增 `zl-ipc`、`zl-json`（既有 `zl-task`/`zl-platform`/`zl-text`...） | `zl-js`/`zl-webapi`/`zl-scripthost` | 内核侧不接触引擎/绑定表，`ScriptDispatcher` 只用 `Handler` 接口与 `zl-task::Document` |
| `zhulong` | 增 `zl-ipc`、`zl-webapi`（CLI 用） | — | CLI 是末端，无回边 |

**结论：图中无环**。唯一需要在实现时严守的是「脚本进程不依赖 `zl-kernel`、`内核不依赖 `zl-js`/`zl-webapi`」这条双向禁令（§9.8 共享知识再强调）。

---

## 5. 文件清单（相对路径，逐文件）

### 5.1 根与新增 crate 骨架

| 文件 | 动作 | 说明 |
| --- | --- | --- |
| `Cargo.toml` | 改 | `[workspace.dependencies]` 增 `zl-ipc`/`zl-js`/`zl-webapi`/`zl-scripthost` 四个 path 项；**不增第三方依赖** |
| `crates/zl-ipc/Cargo.toml` | 新 | `version/edition/license.workspace = true`；`[lints] workspace = true`；依赖 `zl-json` |
| `crates/zl-ipc/src/lib.rs` | 新 | `#![forbid(unsafe_code)]` + `#![warn(missing_docs)]`；re-export 各模块 |
| `crates/zl-js/Cargo.toml` | 新 | 依赖 `zl-ipc`、`zl-json`；**无引擎 crate** |
| `crates/zl-js/src/lib.rs` | 新 | 同上两行护栏；re-export |
| `crates/zl-webapi/Cargo.toml` | 新 | 依赖 `zl-js`、`zl-json` |
| `crates/zl-webapi/src/lib.rs` | 新 | 同上两行护栏；re-export |
| `crates/zl-scripthost/Cargo.toml` | 新 | 依赖 `zl-ipc`/`zl-js`/`zl-webapi`/`zl-json`；`[[bin]] name = "zhulong-script"` |
| `crates/zl-scripthost/src/main.rs` | 新 | bin 入口（前两行护栏） |

### 5.2 `zl-ipc`

| 文件 | 动作 | 关键内容 |
| --- | --- | --- |
| `crates/zl-ipc/src/frame.rs` | 新 | `HEADER_LEN=13`、`PROTO_MAJOR/MINOR`、`MAX_PAYLOAD`、`Frame`、`FrameError`、`encode`/`decode`（大端? **小端**，见 §9.1） |
| `crates/zl-ipc/src/msg.rs` | 新 | `MessageKind` 显式编号表、`MessageState`、`ErrorCode`、`Hello`/`HelloAck`、JSON 控制负载编解码（忽略未知键） |
| `crates/zl-ipc/src/transport.rs` | 新 | `Transport` trait、`PipeTransport`（stdio 继承，`D-16`）、`TcpTransport` 骨架、`handshake` |
| `crates/zl-ipc/src/endpoint.rs` | 新 | `ConnId`/`ReqId`、`Request`/`Notification`、`Handler` trait、`Endpoint::{attach,request,notify,pump}`、`Pending` 表、`IpcError` |
| `crates/zl-ipc/tests/roundtrip.rs` | 新 | F01：13 字节头往返、超限不分配、截断/错位/版本不符独立错误码、编码确定性（M6-01） |
| `crates/zl-ipc/tests/message.rs` | 新 | F02：未知 kind 返回 `VersionMismatch` 且不断开、JSON 忽略未知键、通知 `req_id==0`（M6-02） |
| `crates/zl-ipc/tests/endpoint.rs` | 新 | F03/F04：echo 子进程握手+往返、10 条并发无串线、超时返回 `Timeout`、关闭回调（M6-03/04） |

### 5.3 `zl-js`

| 文件 | 动作 | 关键内容 |
| --- | --- | --- |
| `crates/zl-js/src/value.rs` | 新 | `Value`/`ObjectHandle(u64)`/`ClassId(u64)`/`JsError`/`JsErrorKind` |
| `crates/zl-js/src/engine.rs` | 新 | `ScriptEngine` trait、`HostFn`、`HostContext`、`EngineFactory` |
| `crates/zl-js/src/stub.rs` | 新 | `StubScriptEngine`：预注册桩指令表、未知返回 `UnsupportedByStub` |
| `crates/zl-js/src/fake.rs` | 新 | `FakeEngine`：记录调用序列（`CallRecord`） |
| `crates/zl-js/tests/trait_contract.rs` | 新 | M6-05④ 编译期断言换实现可注入；`zl-js` 依赖无引擎名；桩拒绝未知 JS（M6-06） |

### 5.4 `zl-webapi`

| 文件 | 动作 | 关键内容 |
| --- | --- | --- |
| `crates/zl-webapi/src/meta.rs` | 新 | `BindingSpec`/`Needs`/`Effect`/`ApprovalKind`/`caps`；无 `Default` |
| `crates/zl-webapi/src/registry.rs` | 新 | `bindings!` 宏、`bindings()`/`lookup()`/宏生成 `dispatch`、三道防线 |
| `crates/zl-webapi/src/geometry.rs` | 新 | R-L1-a 全名单标注；`getBoundingClientRect` 桩 handler；`Host.LayoutQuery` 构造 |
| `crates/zl-webapi/src/dom.rs` | 新 | P1（M6-13）：`Node`/`Element`/`Document`/`NodeList` 包装骨架 |
| `crates/zl-webapi/src/events.rs` | 新 | P1（M6-14）：监听器表骨架 |
| `crates/zl-webapi/src/timer.rs` | 新 | P1（M6-14）：`setTimeout`/`setInterval` + `Timer_Now` 骨架 |
| `crates/zl-webapi/src/fetch.rs` | 新 | P1（M6-15）：`fetch` → `Net_Fetch` 骨架 |
| `crates/zl-webapi/src/navigation.rs` | 新 | P1（M6-15）：`location.href` → `Navigate` 骨架 |
| `crates/zl-webapi/tests/registry.rs` | 新 | F07：完整性测试、R-L1-a 双向比对（M6-07/08）、表外入口不存在 |
| `crates/zl-webapi/tests/geometry.rs` | 新 | M6-08：`getBoundingClientRect` 触发 `Host.LayoutQuery`、needs 先于 handler |

### 5.5 `zl-scripthost` / `zl-kernel` / `zhulong` / QA

| 文件 | 动作 | 关键内容 |
| --- | --- | --- |
| `crates/zl-scripthost/src/session.rs` | 新 | `ScriptHostHandler: Handler`、`ScriptHostContext: HostContext`、`--engine` 工厂分派 |
| `crates/zl-kernel/src/script_host.rs` | 新 | `ScriptSession`、`ScriptDispatcher: Handler`、`Host_LayoutQuery` 处理、`ensure_layout`、崩溃/超时落痕、`step_event_buffer` |
| `crates/zl-kernel/src/loop.rs` | 新 | `Kernel::pump` 集成 `Endpoint::pump`（无脚本进程时逐字节等同 M5） |
| `crates/zl-kernel/src/lib.rs` | 改 | re-export `script_host` / `loop` 的公开项 |
| `crates/zl-kernel/src/kernel.rs` | 改 | `Kernel` 增脚本会话表 + `step_event_buffer` 内部字段；`pump` 调用点（保持既有 11 入口签名不变） |
| `crates/zhulong/src/ipc_cmd.rs` | 新 | P1（M6-18）：`zhulong ipc --trace` |
| `crates/zhulong/src/webapi_cmd.rs` | 新 | P1（M6-18）：`zhulong webapi --list` |
| `crates/zhulong/src/main.rs` | 改 | 注册两个新 CLI 子命令（不改既有输出） |
| `crates/zl-ipc/tests/qa_m6_frame.rs` | 新 | QA 独立：13 字节头对抗向量（错位/截断/版本） |
| `crates/zl-ipc/tests/qa_m6_crash_isolation.rs` | 新 | QA 独立：桩进程崩溃 → 内核存活 + 并行 Task 产物逐字节一致（M6-10） |
| `crates/zl-kernel/tests/qa_m6_layout_dep.rs` | 新 | QA 独立：几何 API → 时间线 `data.api` / `reason=R-L1-a` 可读回（M6-08） |
| `crates/zl-webapi/tests/qa_m6_rl1a.rs` | 新 | QA 独立：自造 R-L1-a 名单对抗（漏标/乱标） |

> **测试文件名以实际落盘为准**（沿用 M5 的 D-13 教训）；QA 套件用 `qa_m6_` 前缀，不共享工程师测试向量。

---

## 6. 数据结构与接口（Rust 签名 + Mermaid 类图）

> 所有签名里的类型均在 §4 允许依赖的 crate 内（D-14 教训：先查类型归属，杜绝前向引用反向依赖）。`Json` 是 `zl_json::Value` 的公开别名，脚本值 `Value` 是 `zl_js::Value`，**两者不同名域，严禁混用**。

### 6.1 `zl-ipc`

```rust
// ---- frame.rs ----
pub const PROTO_MAJOR: u8 = 1;
pub const PROTO_MINOR: u8 = 0;
pub const MAX_PAYLOAD: usize = 64 << 20;
pub const HEADER_LEN: usize = 13; // D-15：4+1+1+2+1+4

/// 一帧：13 字节头（payload_len 编码时算，版本用常量）+ payload。
pub struct Frame {
    pub kind: u16,      // MessageKind 的 u16 编号
    pub flags: u8,      // bit0：1=二进制负载，0=UTF-8 JSON；其余保留
    pub req_id: u32,    // 请求/响应关联 id；通知为 0
    pub payload: Vec<u8>,
}

pub enum FrameError {
    Truncated,                    // 帧头或负载不足，读线程继续拼包
    Misaligned,                   // proto_major != 1，错位
    PayloadTooLarge(usize),       // 超限，不分配
    VersionMismatch { got: u8 },  // 主版本不符 → 断开连接
    InvalidFlags(u8),
}

/// 编码：向 out 追加 13 字节小端头 + payload；同一 Frame 两次结果逐字节相同。
pub fn encode(frame: &Frame, out: &mut Vec<u8>);
/// 解码：返回 (Frame, 消耗字节数)，供读线程拼包。
pub fn decode(buf: &[u8]) -> Result<(Frame, usize), FrameError>;
```

**帧头字节布局（D-15，严格按此实现）**：

| 偏移 | 长度 | 字段 | 类型 / 字节序 |
| --- | --- | --- | --- |
| 0 | 4 | `payload_len` | `u32` 小端 |
| 4 | 1 | `proto_major` | `u8`（当前 1，不符断开） |
| 5 | 1 | `proto_minor` | `u8`（握手取两端较小值） |
| 6 | 2 | `kind` | `u16` 小端 |
| 8 | 1 | `flags` | `u8`（bit0 负载类型） |
| 9 | 4 | `req_id` | `u32` 小端（通知 0） |
| **合计** | **13** | — | `HEADER_LEN = 13` |

```rust
// ---- msg.rs ----
use zl_json::Value as Json;

/// 消息类型：显式 u16 编号，只增不复用；删除项标「保留」。
#[repr(u16)]
pub enum MessageKind {
    Hello = 1, HelloAck = 2,
    ScriptEval = 3, ScriptCall = 4, ScriptResult = 5, EventDispatch = 6,
    DomGet = 7, DomSet = 8,
    HostLayoutQuery = 10, HostLayoutAck = 11,   // 9 保留
    NetFetch = 12, NetNotify = 13, TimerNow = 14,
    // 新增只追加新号；未知 kind → VersionMismatch，连接不断开（M6-02②）
}
pub enum MessageState { Request, Response, Notification } // 通知 req_id == 0
#[repr(u16)]
pub enum ErrorCode {
    Ok = 0, BadRequest = 1, PermissionDenied = 2, QuotaExceeded = 3,
    NotFound = 4, VersionMismatch = 5, Timeout = 6, Internal = 7,
    UnsupportedByStub = 8, // M6-06② 桩专用可区分错误
}
/// 握手：次版本取两端较小值；features 为字符串数组（"script" 等）。
pub struct Hello { pub proto_major: u8, pub proto_minor: u8,
                   pub kernel_version: String, pub features: Vec<String> }
pub type HelloAck = Hello;
/// JSON 控制负载用 zl_json::Value::Object 按键查找，**忽略未识别键**（M6-02④）。

// ---- transport.rs ----
/// 阻塞式；每条连接一个读线程（Transport: Send）。
pub trait Transport: Send {
    fn send(&mut self, frame: &Frame) -> Result<(), IpcError>;
    fn recv(&mut self) -> Result<Frame, IpcError>;
    fn shutdown(&mut self);
}
/// 本机脚本进程：子进程继承的 stdio（std 提供，零 unsafe，D-16）。
pub struct PipeTransport { /* stdin: ChildStdin, stdout: ChildStdout */ }
impl PipeTransport {
    pub fn from_child(child: &mut std::process::Child) -> Result<Self, IpcError>;
    pub fn from_stdio() -> Result<Self, IpcError>; // 脚本进程侧
}
pub struct TcpTransport { /* stream: TcpStream, peer: String */ } // P1 骨架（M6-16）
/// 握手：返回对端 Hello；次版本取 min(local, remote)，主版本不符 → VersionMismatch 断开。
pub fn handshake(t: &mut dyn Transport, local: &Hello) -> Result<Hello, IpcError>;

// ---- endpoint.rs ----
pub type ConnId = u32;
pub type ReqId = u32;   // 从 1 分配；0 保留给通知（见 §9.3）
pub struct Request  { pub req_id: ReqId, pub kind: MessageKind, pub params: Json }
pub struct Notification { pub kind: MessageKind, pub params: Json }
pub trait Handler {
    fn on_request(&mut self, conn: ConnId, req: &Request) -> Result<Json, IpcError>;
    fn on_notify(&mut self, conn: ConnId, n: &Notification);
    fn on_closed(&mut self, conn: ConnId);
}
pub enum IpcError {
    Frame(FrameError), Io(String), Timeout, Closed, Protocol(String),
}
pub struct Endpoint { /* conns, pending: BTreeMap<ReqId, ReplySlot>, inbound: mpsc::Receiver<(ConnId,Frame)> */ }
impl Endpoint {
    pub fn new() -> Self;
    pub fn attach(&mut self, transport: Box<dyn Transport + Send>) -> ConnId; // 起读线程
    pub fn request(&mut self, conn: ConnId, kind: MessageKind, params: Json, timeout: Duration) -> Result<Json, IpcError>;
    pub fn notify(&mut self, conn: ConnId, kind: MessageKind, params: Json) -> Result<(), IpcError>;
    /// 非阻塞分发一圈：响应唤醒 pending，请求/通知交给 handler；返回处理数。
    pub fn pump(&mut self, handler: &mut dyn Handler, timeout: Duration) -> usize;
}
```

### 6.2 `zl-js`

```rust
pub use zl_json::Value as Json;

// ---- value.rs ----
pub enum Value { Undefined, Null, Bool(bool), Int(i64), Float(f64), String(String), Object(ObjectHandle) }
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)] pub struct ObjectHandle(pub u64);
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)] pub struct ClassId(pub u64);
pub enum JsErrorKind { Eval, UnsupportedByStub, HostCall, Type, Internal }
pub struct JsError { pub kind: JsErrorKind, pub message: String } // message 中文

// ---- engine.rs ----
/// 宿主函数指针：绑定 handler 的形状；引擎用它回调宿主。
pub type HostFn = fn(&mut dyn HostContext, this: ObjectHandle, args: &[Value]) -> Result<Value, JsError>;
/// 宿主上下文：绑定层操作引擎与回内核的唯一通道。
pub trait HostContext {
    fn engine(&mut self) -> &mut dyn ScriptEngine;
    fn host_request(&mut self, kind: &str, params: Json) -> Result<Json, IpcError>;
}
/// 引擎端口。**故意不加 Send**（沿用架构 §2.9 线程归属）：实例只在创建它的线程使用。
pub trait ScriptEngine {
    fn eval(&mut self, source: &str, name: &str) -> Result<Value, JsError>;
    fn call(&mut self, f: ObjectHandle, this: Value, args: &[Value]) -> Result<Value, JsError>;
    fn define_global(&mut self, name: &str, value: Value) -> Result<(), JsError>;
    fn define_class(&mut self, name: &str, proto: Option<ClassId>, methods: &[(&str, HostFn)]) -> Result<ClassId, JsError>;
    fn wrap(&mut self, class: ClassId, native: u64) -> Result<ObjectHandle, JsError>;
    fn unwrap(&self, obj: ObjectHandle) -> Option<u64>;
    fn get_property(&mut self, obj: ObjectHandle, key: &str) -> Result<Value, JsError>;
    fn run_microtasks(&mut self);
    /// 可选能力，默认空实现；不作为配额验收条件（F13/Job Object 才是）。
    fn set_interrupt(&mut self, _check: Box<dyn FnMut() -> bool>) {}
}
/// 工厂：换实现只换工厂/启动参数，绑定层与内核零改动（MG2③）。
pub type EngineFactory = fn() -> Box<dyn ScriptEngine>;

// ---- stub.rs ----
/// 诚实桩：只执行预注册桩指令；未知源码返回 UnsupportedByStub，绝不假成功。
pub struct StubScriptEngine { /* BTreeMap<String, StubAction> 预注册表 */ }
impl StubScriptEngine {
    pub fn new() -> Self;
    pub fn register(&mut self, token: &str, action: StubAction); // 预注册桩指令
}
pub enum StubAction { Return(Value), CallHost { name: String, args: Vec<Value> } }

// ---- fake.rs ----
/// 测试替身：记录宿主调用序列供 QA 断言（M6-06③）。
pub struct FakeEngine { pub calls: Vec<CallRecord> }
pub struct CallRecord { pub name: String, pub args: Vec<Value>, pub this: Option<ObjectHandle> }
```

### 6.3 `zl-webapi`

```rust
// ---- meta.rs ----
#[derive(Debug, Clone, Copy, PartialEq, Eq)] pub enum Needs { None, Layout }       // 无 Default
#[derive(Debug, Clone, Copy, PartialEq, Eq)] pub enum ApprovalKind { Navigate, Network, DomWrite }
#[derive(Debug, Clone, Copy, PartialEq, Eq)] pub enum Effect { Read, WriteDom, SideEffect(ApprovalKind) } // 无 Default
pub struct BindingSpec {
    pub name: &'static str,
    pub needs: Needs,
    pub effect: Effect,
    pub caps: &'static [&'static str],
    pub handler: HostFn,
}
/// bindings! 宏：要求每个字段出现；dispatch 由宏生成，**不存在表外入口**（三道防线·编译期）。

// ---- registry.rs ----
pub fn bindings() -> &'static [BindingSpec];
pub fn lookup(name: &str) -> Option<&'static BindingSpec>;
/// dispatch：查表 → needs 检查（Layout 先发 Host_LayoutQuery 成功）→ handler（三道防线·运行期）。
pub fn dispatch(ctx: &mut dyn HostContext, name: &str, this: ObjectHandle, args: &[Value]) -> Result<Value, JsError>;

// ---- geometry.rs ----
/// R-L1-a 全名单注册为 needs=Layout；仅 getBoundingClientRect + 一个非几何读 API 有可运行 handler。
/// handler 经 ctx.host_request("Host.LayoutQuery", {api,doc,node,reason:"R-L1-a"}) 发往内核。
```

### 6.4 `zl-scripthost` / `zl-kernel`（内部落痕）

```rust
// ---- zl-scripthost/src/session.rs ----
/// 脚本进程侧 Handler：把 Script_Eval/Call/桩调用转给引擎；同步请求即时回复。
pub struct ScriptHostHandler { engine: Box<dyn ScriptEngine>, /* endpoint, conn */ }
impl Handler for ScriptHostHandler { /* on_request: ScriptEval → engine.eval → ScriptResult */ }
/// HostContext：host_request 经 Endpoint 发往内核（kind 为字符串，如 "Host.LayoutQuery"）。
pub struct ScriptHostContext<'a> { /* &mut Endpoint, conn, &mut dyn ScriptEngine */ }
impl HostContext for ScriptHostContext<'_> { /* ... */ }

// ---- zl-kernel/src/script_host.rs ----
/// 每 Task 一个脚本进程：JobObject（配额）+ Endpoint + 墙钟截止 + 状态。
pub struct ScriptSession { /* endpoint: Endpoint, conn: ConnId, job: Option<JobObject>, state: ScriptStatus */ }
pub enum ScriptStatus { Running, Crashed, TimedOut, Exited }
/// 内核侧 Handler：处理脚本进程的 host_request。
pub struct ScriptDispatcher<'a> { /* task_id, &mut documents, &dyn TextEngine, &mut step_event_buffer */ }
impl Handler for ScriptDispatcher<'_> {
    // Host_LayoutQuery → 记 LayoutDependency（StepEvent + 时间线 data）+ ensure_layout + geometry() 回 Host_LayoutAck
    // Dom_*/Net_*/Timer_* → 本轮 P1 骨架，桩指令可驱动
}
/// 落痕：写 Timeline data（category=...），不新增 TimelineKind 变体（D-18）。
fn push_script_timeline(task: &mut zl_task::Task, category: &str, data: zl_json::Value, mono_ns: u64);

// ---- zl-kernel/src/loop.rs + kernel.rs（改造） ----
// Kernel 增内部字段：script_sessions: BTreeMap<TaskId, ScriptSession>
//                    step_event_buffer: Vec<zl_task::StepEvent>
// Kernel::pump(timeout) 在既有逻辑之外：对每个 session 调 Endpoint::pump(&mut ScriptDispatcher, remaining)
// 未启动脚本进程 → sessions 空 → 行为与 M5 逐字节一致（M6-11③）
```

### 6.5 M6 类图（Mermaid）

```mermaid
classDiagram
    direction LR

    class Frame { +u16 kind +u8 flags +u32 req_id +Vec~u8~ payload }
    class FrameError { <<enumeration>> Truncated Misaligned PayloadTooLarge VersionMismatch InvalidFlags }
    class MessageKind { <<enumeration 显式编号>> Hello HelloAck ScriptEval ScriptCall ScriptResult EventDispatch DomGet DomSet HostLayoutQuery HostLayoutAck NetFetch NetNotify TimerNow }
    class ErrorCode { <<enumeration>> Ok BadRequest PermissionDenied QuotaExceeded NotFound VersionMismatch Timeout Internal UnsupportedByStub }
    class Transport { <<trait>> +send(frame) +recv() +shutdown() }
    class PipeTransport { -ChildStdin stdin -ChildStdout stdout }
    class TcpTransport { -TcpStream stream -String peer }
    class Endpoint {
        -BTreeMap~ReqId,ReplySlot~ pending
        -Receiver inbound
        +attach(transport) ConnId
        +request(conn,kind,params,timeout) Result~Json~
        +notify(conn,kind,params) Result
        +pump(handler,timeout) usize
    }
    class Handler { <<trait>> +on_request(conn,req) +on_notify(conn,n) +on_closed(conn) }
    class IpcError { <<enumeration>> Frame Io Timeout Closed Protocol }

    class Value { <<enumeration>> Undefined Null Bool Int Float String Object }
    class ObjectHandle { <<u64 newtype>> }
    class ClassId { <<u64 newtype>> }
    class JsError { +JsErrorKind kind +String message }
    class ScriptEngine { <<trait>> +eval(src,name) +call(f,this,args) +define_global(name,v) +define_class(name,proto,methods) +wrap(class,native) +unwrap(obj) +get_property(obj,key) +run_microtasks() +set_interrupt(check) }
    class StubScriptEngine { -BTreeMap stubs }
    class FakeEngine { +Vec~CallRecord~ calls }
    class HostFn { <<fn ptr>> invoke(ctx,this,args) }
    class HostContext { <<trait>> +engine() +host_request(kind,params) }
    class EngineFactory { <<fn ptr>> 工厂选择实现 }

    class BindingSpec { +str name +Needs needs +Effect effect +caps +handler : HostFn }
    class Needs { <<enumeration>> None Layout }
    class Effect { <<enumeration>> Read WriteDom SideEffect }
    class Registry { +bindings() +lookup(name) +dispatch(ctx,name,this,args) }

    class ScriptSession { -Endpoint endpoint -ConnId conn -Option~JobObject~ job -ScriptStatus state }
    class ScriptDispatcher { <<Handler>> +handle_HostLayoutQuery() }
    class Kernel { +pump(timeout) KernelEvent -BTreeMap script_sessions -Vec~StepEvent~ step_event_buffer }

    Transport <|.. PipeTransport
    Transport <|.. TcpTransport
    Endpoint o-- "*" Transport
    Endpoint ..> Handler : 分发
    Endpoint ..> Frame : 收发
    Endpoint ..> IpcError
    Frame --> MessageKind
    Frame --> FrameError
    ScriptEngine <|.. StubScriptEngine
    ScriptEngine <|.. FakeEngine
    EngineFactory ..> ScriptEngine : 产生
    ScriptEngine ..> HostFn : 回调
    ScriptEngine ..> Value
    Value --> ObjectHandle
    HostContext ..> ScriptEngine
    HostContext ..> Endpoint : host_request
    BindingSpec --> Needs
    BindingSpec --> Effect
    BindingSpec --> HostFn
    Registry o-- "*" BindingSpec
    Registry ..> HostContext
    ScriptDispatcher ..|> Handler
    ScriptDispatcher ..> Endpoint
    Kernel o-- "*" ScriptSession
    Kernel ..> ScriptDispatcher : pump 分发
    ScriptDispatcher ..> Value : ensure_layout + geometry 回包
```

---

## 7. 程序调用流程（Mermaid 时序图）

### 7.1 时序图一：内核发起桩指令到脚本进程并收到响应（含 `Kernel::pump`）

```mermaid
sequenceDiagram
    autonumber
    participant K as Kernel（内核线程）
    participant EK as Endpoint（内核侧）
    participant RD as 读线程（内核侧）
    participant SP as zhulong-script（脚本进程主线程）
    participant ES as StubScriptEngine
    participant EP as Endpoint（脚本进程侧）

    Note over K,EP: 启动：每 Task 一个脚本进程（Q6）
    K->>K: JobObject::create(limits)（zl-platform 安全 API）
    K->>SP: std::process::Command 起 --engine stub，继承 stdio
    SP->>SP: PipeTransport::from_stdio() + Hello{proto,version,features}
    SP->>EK: Hello 帧（握手）
    EK->>SP: HelloAck{proto, min_minor, features}
    K->>EK: attach(transport) → ConnId，起读线程 RD

    Note over K,ES: 发桩指令（验收：Script_Eval 全程可追踪，M6-09⑤）
    K->>EK: request(conn, ScriptEval, {source:"STUB:rect"}, timeout)
    EK->>EK: 分配 req_id=1，登记 Pending[1]，send 帧
    EK->>SP: Frame{kind=ScriptEval, req_id=1, payload=UTF-8 JSON}
    EP->>SP: 读线程送 mpsc → pump 分发
    SP->>ES: eval("STUB:rect", "<stub>")
    alt 预注册桩指令
        ES-->>SP: Ok(Value)（或 CallHost 触发绑定）
    else 未知源码
        ES-->>SP: Err(JsError{kind:UnsupportedByStub})（不假成功，M6-06②）
    end
    SP->>EK: Frame{kind=ScriptResult, req_id=1, payload=Result JSON}

    Note over RD,K: 响应关联与 pump（M6-04① ③）
    RD->>EK: recv → mpsc
    K->>EK: pump(handler, timeout)
    EK->>EK: req_id=1 命中 Pending → 唤醒请求方
    EK-->>K: Ok(Json)（超时则 Err(Timeout)，不挂起）

    Note over K: 内核不阻塞等待脚本；脚本侧同步请求在 pump 中即时回（M6-11②）
```

### 7.2 时序图二：几何 API → `Host.LayoutQuery` → `ensure_layout` 升 L1 → 记 `LayoutDependency{R-L1-a}`

```mermaid
sequenceDiagram
    autonumber
    participant S as 桩/脚本（脚本进程）
    participant W as zl-webapi::dispatch
    participant HC as ScriptHostContext
    participant EP as Endpoint（脚本进程）
    participant EK as Endpoint（内核）
    participant D as ScriptDispatcher（pump 中）
    participant T as zl-task::Task / Document

    S->>W: dispatch(ctx, "getBoundingClientRect", this, args)
    W->>W: 查 BindingSpec：needs=Layout（三道防线·运行期）
    Note over W: needs 检查发生在 handler 之前（M6-07④）
    W->>HC: host_request("Host.LayoutQuery", {api,doc,node,reason:"R-L1-a"})
    HC->>EP: request(conn, HostLayoutQuery, params, timeout)
    EP->>EK: Frame{kind=HostLayoutQuery, req_id=n}
    EK->>D: pump 分发 on_request（内核线程即时处理，不等待脚本）

    Note over D,T: M6 不跑 render_need，直接 ensure_layout 升 L1（C-06 / M6-08③）
    D->>T: 取 Document（doc_id）；document.ensure_layout(text)
    alt 升级成功
        T-->>D: Arc~LayoutTree~；document.geometry() 得几何
        D->>T: 记 StepEvent::LayoutDependency{api,doc,node} 入 step_event_buffer（M7 消费，字段不变）
        D->>T: Timeline::push(NetEvent, data{category:"LayoutDependency",api,doc,node,reason:"R-L1-a"}, mono_ns, None)（D-18）
        D-->>EK: Host_LayoutAck{geometry JSON}
    else 升级失败 / 无布局文档（Q5：不返回伪造零尺寸）
        T-->>D: Err
        D->>T: Timeline::push(..., data{category:"LayoutDependency",error:"布局升级失败"})
        D-->>EK: Err(IpcError::Protocol "布局升级失败：...")（中文）
    end
    EK->>EP: Frame{kind=HostLayoutAck/错误, req_id=n}
    EP-->>HC: Result~Json~
    HC-->>W: Result~Value~
    W->>W: needs 成功 → 调 handler → 返回几何 Value

    Note over T: task export 读回 data.api 与 reason="R-L1-a"（M6-08②③ / Q7）
```

---

## 8. 任务列表（按实现顺序，覆盖 M6-01~M6-18）

> **5 个任务**，按依赖顺序排列；每个任务列明 PRD 编号与文件范围。T02 与 T03 在 T01 之后可并行；T04 依赖 T03；T05 依赖 T02/T03/T04。工程师按此批量实现。**红线（M6-12）贯穿每任务，T05 做总验收**。

| 任务 | 名称 | PRD 编号 | 源文件范围 | 依赖 | 优先级 |
| --- | --- | --- | --- | --- | --- |
| **T01** | **项目基础设施** | M6-12（部分：新 crate 护栏/零依赖骨架） | 根 `Cargo.toml`；`crates/zl-{ipc,js,webapi,scripthost}/Cargo.toml`；四个 `src/lib.rs`（`forbid(unsafe_code)`/`warn(missing_docs)`/re-export）；`crates/zl-scripthost/src/main.rs` 骨架 | — | P0 |
| **T02** | **zl-ipc：帧协议 + 传输 + 端点** | M6-01、M6-02、M6-03、M6-04、M6-16(P1) | `zl-ipc/src/{frame,msg,transport,endpoint}.rs`；`zl-ipc/tests/{roundtrip,message,endpoint}.rs`（13 字节头 D-15；echo 子进程握手；10 并发无串线；超时；TCP 骨架） | T01 | P0 |
| **T03** | **zl-js：引擎 trait + 诚实桩 + 替身** | M6-05、M6-06 | `zl-js/src/{value,engine,stub,fake}.rs`；`zl-js/tests/trait_contract.rs`（`ScriptEngine` 统一命名 C-05；`UnsupportedByStub`；换实现可注入；依赖无引擎名） | T01 | P0 |
| **T04** | **zl-webapi：绑定元数据 + 三道防线 + R-L1-a** | M6-07、M6-08、M6-13/14/15(P1)、M6-18(P1 部分) | `zl-webapi/src/{meta,registry,geometry,dom,events,timer,fetch,navigation}.rs`；`zl-webapi/tests/{registry,geometry}.rs`；`zhulong/src/webapi_cmd.rs`（`--list`） | T03（+T01） | P0 |
| **T05** | **脚本进程 + 内核集成 + 可观测 + 红线总验收** | M6-09、M6-10、M6-11、M6-12、M6-17(P1)、M6-18(P1 部分) | `zl-scripthost/src/session.rs`；`zl-kernel/src/{script_host,loop,lib,kernel}.rs`；`zhulong/src/{ipc_cmd,main}.rs`；QA 套件 `crates/*/tests/qa_m6_*.rs`（崩溃隔离、布局依赖、13 字节对抗；D-17 基线复核） | T02、T03、T04 | P0 |

### 8.1 任务依赖图

```mermaid
graph LR
    T01["T01 项目基础设施"] --> T02["T02 zl-ipc 协议/传输/端点"]
    T01 --> T03["T03 zl-js trait+桩+替身"]
    T03 --> T04["T04 zl-webapi 绑定骨架"]
    T02 --> T05["T05 进程+内核集成+可观测+红线"]
    T03 --> T05
    T04 --> T05

    classDef p0 fill:#dff,stroke:#081,stroke-width:2px;
    class T01,T02,T03,T04,T05 p0;
```

### 8.2 验收映射（QA 可独立判定）

| PRD | 判据要点（原文见 PRD §3） | 主验任务 |
| --- | --- | --- |
| M6-01 | 帧头 **13 字节**小端；超限不分配；截断/错位/版本不符独立错误码；编码确定 | T02 |
| M6-02 | kind 显式编号；未知 kind → `VersionMismatch` 不断开；三态；JSON 忽略未知键 | T02 |
| M6-03 | `Transport` 三方法；stdio 管道零 unsafe；握手取次版本较小值；echo 子进程往返 | T02 |
| M6-04 | 读线程 + mpsc；`pump` 非阻塞；10 并发无串线；`Timeout`；关闭回调；无异步运行时 | T02 |
| M6-05 | trait 名 `ScriptEngine`；值模型齐备；依赖无引擎名；无 `Send` 约束；换实现可注入 | T03 |
| M6-06 | 桩实现全方法；未知 JS → `UnsupportedByStub`；`FakeEngine` 记录序列；中文「桩实现」字样 | T03 |
| M6-07 | `BindingSpec` 四字段强制；无表外入口；完整性测试；needs 先于 handler | T04 |
| M6-08 | R-L1-a 全名单双向比对；`data.api`/`reason=R-L1-a` 可读回；直接升 L1；失败不伪造零尺寸 | T04 + T05 |
| M6-09 | bin 独立启动；握手→装桩→桩指令；`--engine stub\|fake`；未知参数中文错误 | T05 |
| M6-10 | 桩进程崩溃→内核存活+GUI 一次事件出 PNG；`script_crashed`+时间线；并行 Task 逐字节一致；不依赖引擎 | T05 |
| M6-11 | `Kernel::pump` 调 `Endpoint::pump`；脚本同步请求即时回；无脚本进程时逐字节等同 M5 | T05 |
| M6-12 | `source =` 0 行；新 crate `forbid(unsafe_code)`；白名单不扩大；**D-17 基线**；中文抽查 | 全程 + T05 |
| M6-13~18 | P1：DOM/事件/定时器/fetch/导航骨架、TCP 骨架、配额终止、CLI 两命令 | T04/T05（结论明确：完成或经裁定延后） |

---

## 9. 共享知识（跨文件约定，工程师批量写码的唯一依据）

### 9.1 字节序与帧

- **一切多字节整数小端**（`u16 kind` / `u32 payload_len` / `u32 req_id`），用 `to_le_bytes`/`from_le_bytes`，**不用 unsafe**。帧头严格 **13 字节**（D-15）。
- `payload_len` 只编码不进 `Frame` 结构；版本用常量 `PROTO_MAJOR/MINOR`；`decode` 返回消耗字节数供读线程拼包。
- 主版本不符 → 断开；未知 `kind` → `VersionMismatch` 但**连接不断开**（M6-02②）；`payload_len > 64 MiB` → 先返回 `PayloadTooLarge`，**不分配**。

### 9.2 错误码与错误文案

- **每个 crate 一个错误枚举**：`FrameError`（帧）、`IpcError`（端点/传输）、`JsError`（引擎）、`IpcError` 复用为内核 host_request 错误。实现 `Display` + `std::error::Error`，**不引入 anyhow/thiserror**。
- `ErrorCode` / `MessageKind` 显式 `u16` 编号**只增不复用**，删除项标「保留」并留中文注释；未知 kind 不复用现有号。
- 错误分三类：可恢复（`Timeout`/`UnsupportedByStub`）、不可恢复（`Io`/`Protocol` → 外壳决定退出）、调用方错误（`FrameError::*`）。
- **中文文案格式**：`「无法连接 127.0.0.1:80：连接被拒绝」`——冒号分层，不堆叠；错误含定位信息（doc / req_id / Task ID），禁裸枚举名。

### 9.3 `req_id` 分配与线程归属

- `req_id` **每个 `Endpoint` 内 per-connection 单调递增，从 1 开始；0 保留给通知**；`u32` 回绕时跳过 0。响应复用请求的 `req_id`。超时后清理 `Pending` 槽。
- **引擎不加 `Send`（架构 §2.9 / C-05）**：`ScriptEngine` 实例由脚本进程主线程创建、只在主线程用；`FakeEngine` 遵守同约定；**不得用 `thread::spawn` 并行驱动同一引擎实例**。`set_interrupt` 闭包同样去掉 `Send`。
- 内核侧 `ScriptSession` 线程**只持有 `Endpoint`**，从不接触引擎；内核进程里不出现 `ScriptEngine` 对象。
- `Endpoint` 读线程只把帧送 `mpsc`，不碰引擎；`pump` 在调用方线程分发。

### 9.4 布局依赖落痕（D-18，M7 接口稳定）

- 几何 API 调用产生**两条**记录（不互相替代）：
  1. `StepEvent::LayoutDependency{api,doc,node}`（**三字段不变**）→ `Kernel.step_event_buffer`，供 M7 `render_need` 消费。
  2. `Timeline` 条目：`kind=NetEvent`，`data` 含 `category="LayoutDependency"` / `api` / `doc` / `node` / `reason="R-L1-a"` → `task export` 可读回。
- **不新增 `TimelineKind` 变体、不给 `StepEvent` 加字段**（qa_m5_a4_a7.rs 硬断言，见 §2.4）。
- M6 **不跑 `render_need` 规则**：收到查询即 `ensure_layout` 升 L1 并回答几何；失败返回明确中文错误，**不返回伪造零尺寸**（Q5；零尺寸仅作显式策略选项保留，本轮不启用）。
- R-L1-a 全名单（来自 `01-prd.md` §5.3 / PRD M6-08）：`getBoundingClientRect`、`getClientRects`、`offsetWidth/Height/Top/Left`、`scrollWidth/Height`、读 `scrollTop/Left`、`scrollX/Y`、`elementFromPoint`、`scrollIntoView`、`IntersectionObserver`、`ResizeObserver`、`checkVisibility`、`Range` 几何方法——**全部标 `needs=Layout`**，豁免须显式列表并写中文理由。

### 9.5 命名与中文

| 类别 | 约定 | 反例（禁止） |
| --- | --- | --- |
| crate | 库 `zl-<域名>`；可执行 `zhulong-script` | `jsengine`、`script_engine` |
| 新类型 | newtype + `#[derive(Debug,Clone,Copy,PartialEq,Eq,Hash)]`；含 `f64` 的 `Value` 只派生 `PartialEq` | 给 `Value` 派生 `Eq` ✗ |
| 类型名 | **统一 `ScriptEngine`**，旧 `JsEngine` 作废 | 双 trait 并存 ✗ |
| 中文文案 | 文档/注释/CLI/错误一律简体中文；`message` 不含裸枚举名 | `UnsupportedByStub` 原样给用户 ✗ |
| 测试名 | 简体中文句子（如 `桩拒绝未知脚本`） | 英文名 ✗ |
| 值名域 | `zl_json::Value` 别名 `Json`；脚本值 `zl_js::Value` | 两者混用 ✗ |

### 9.6 平台与 `unsafe`（D-16）

- 4 个新 crate + `zl-kernel` 改造**零平台分支、零 `unsafe`**；`cfg(target_os)` 等只在 `zl-platform/src/`。
- `unsafe` 白名单**仅** `zl-platform/src/win32.rs` / `schannel.rs`，每处带 `// SAFETY:`；**不新增 `x11.rs`，白名单不扩大**。
- `PipeTransport` 用 `std::process::Command` + `ChildStdin`/`ChildStdout`；`TcpTransport` 用 `std::net::TcpStream`——均为安全 API。
- 平台相关测试用 `#[ignore]`（环境不满足跳过而非失败）；`cfg` 测试放 `zl-platform/src/` 的 `#[cfg(test)]` 模块。

### 9.7 零依赖与基线（D-17）

- 新 crate `Cargo.toml` 必带 `version/edition/license.workspace = true`、`[lints] workspace = true`；根部前两行护栏。`Cargo.lock` 包数 19 → 23、`source =` **0 行**。
- 根 `Cargo.toml` 是共享改动点：同一时段只一人改，`git add <具体路径>` 精确暂存，**禁止 `git add -A`**。
- **基线判据**：`cargo test --workspace --offline` 下 **1687 全部保持通过（只增不减）、0 失败、6 忽略不新增未处理项**；数字只认运行时 `test result:` 求和，禁止静态 `#[test]` 计数。Windows 若报 `.rcgu.o 拒绝访问`，加 `CARGO_INCREMENTAL=0` 重跑（非代码问题）。

### 9.8 依赖禁令与提交纪律

- **两条双向禁令**：脚本进程（`zl-scripthost`）**不得依赖 `zl-kernel`**；内核（`zl-kernel`）**不得依赖 `zl-js`/`zl-webapi`**。这是无环与「内核不见引擎」的根基，工程师不得「优化」掉。
- 每完成一个可独立验收的模块立即提交；**文档提交与代码提交分开**；禁止覆盖式命令（`git checkout -- .`/`git restore .`/`git reset --hard`），查历史用 `git show`/`git diff`。
- QA 与工程师**不共享测试向量**；QA 用 `qa_m6_` 前缀自造对抗向量，崩溃隔离用桩进程而非真实引擎。

---

## 10. 待明确事项（是否阻塞开工）

### 10.1 仍需用户/主理人拍板

| # | 问题 | 本文推荐默认值（未否决即作推进依据） | 是否阻塞 P0 开工 |
| --- | --- | --- | --- |
| **Q1** | JS 引擎本体最终选型（Boa/QuickJS/自研） | **本轮不选型**，继续用桩；将来首选 Boa 须逐项批准依赖另立适配器（M6-19） | **否**（不影响 P0/P1） |
| **D-18 追溯** | M7 是否给脚本事件独立 `TimelineKind` 变体 | 本轮复用 `NetEvent` + `data.category`（§2.4）；M7 若要独立变体另立裁定并同步修 `qa_m5_a4_a7.rs` | 否 |

### 10.2 采纳的推进依据（PRD Q2~Q7，非引擎拍板）

- **Q2 Web API**：注册表覆盖 R-L1-a **全名单标注**；可运行 handler 只做「一个非几何读 API + `getBoundingClientRect`」（§6.3）。
- **Q3 IPC**：13 字节头（D-15）+ UTF-8 JSON 控制负载（`zl-json`）+ 二进制大块；本机 stdio 管道，TCP 仅骨架（M6-16）。
- **Q4 桩**：`StubScriptEngine` 只接受预注册桩指令，未知 JS 返回 `UnsupportedByStub`，**不静默假成功**；`FakeEngine` 记录宿主调用序列。
- **Q5 无布局几何查询**：先 `ensure_layout` 再答；失败返回明确错误，**不返回伪造零尺寸**。
- **Q6 进程粒度**：每 Task 一脚本进程，`doc_id` 多路复用，任务结束即退出。
- **Q7 可观测**：崩溃/超时/布局依赖写 Task 时间线、`task export` 可读回；**GUI 不加面板**。

### 10.3 本文对上位文档的回写清单（本轮不做，供主理人排期）

见 §2.5 追记索引表：架构 §2.4（13 字节）、§2.9/§5.3（`ScriptEngine`）、§7.6 F12（`--engine stub|fake`）、§2.3（unsafe 白名单措辞）；PRD M6-01/§5/M6-12④/§9（D-15/D-17 措辞）；01-prd §11 Q1（引擎延后）。**裁定原文保留，不重写历史**。
