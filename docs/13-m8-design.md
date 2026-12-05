# 烛龙浏览器 M8「扩展」增量架构设计

| 项目 | 内容 |
| --- | --- |
| 文档版本 | v1.0（2026-12-05） |
| 作者 | 高见远（架构师） |
| 文档性质 | **增量设计**。上位文档为 `docs/02-architecture.md`（架构 v1.3）与 `docs/12-m8-prd.md`（PRD v1.1）。本文件不重写上位文档，只写 M8 相对 M7 基线（HEAD `d8a0785`，1912 通过 / 0 失败 / 6 忽略）的增量实现方案与任务分解。 |
| 裁定状态 | PRD 第 6.1 节 **D-30~D-36 七项裁定全部落地对照**见 §1.2；规格歧义 A–E 的细节定稿结论见 §1.3；本设计新发现的 5 项待明确事项（原 U-01~U-05）已由主理人于 2026-12-05 全部裁定为 **D-37~D-41**（对照表见 §11）；Wasm ABI 因工程师 T04 实证发现的规格冲突修订为 **i64 打包返回**（裁定 **D-42**，见 §5.6），**无遗留阻塞项**。 |
| 语言 | 简体中文（文档、注释、CLI 输出、错误文案一律简体中文） |
| 阅读对象 | 主理人、工程师、QA |

### 约定标记

- **必须 / 应当 / 可以**分别对应验收上的 **强制 / 目标 / 可选**。
- 引用代码事实处标注来源文件与行号附近位置；**没有实测依据的性能数字一律不写**。
- 验收判据全部引用 PRD 与架构的既有编号（E-A1~E-A6、N-A3/N-A4/N-A6、K-A3/K-A5、H01–H07、Q9、N5、N-02、S-A2、Q2、C1–C7、D-30~D-36），**不新造**。

### 修订记录

| 版本 | 内容 |
| --- | --- |
| v1.0 | 首版：九项 H 任务的设计定稿、wasmi 0.32.3 版本方案、三个新 crate 文件清单、5 任务分解与依赖图。 |
| v1.1 | 主理人裁定 D-37~D-41 回写（原 U-01~U-05 全部落定）：wasmi `=0.32.3` 批准、`win32.rs` N1 阈值豁免一轮、TCP 串行 P0 口径显式约束、`Capability::StepTask` 批准、`.wasm` 夹具产出方式批准；§11 改为裁定对照表。 |
| v1.2 | 主理人裁定 **D-42** 回写：Wasm ABI 由「多值返回 `(out_ptr, out_len)`」修订为「`extract(in_ptr, in_len) -> i64`，返回值打包 `(out_ptr << 32) | out_len`（两值均按 u32 语义解释）」。**实证依据（工程师 T04）**：wasm32-unknown-unknown 稳定工具链下，`extern "C" fn extract(i32,i32) -> (i32,i32)` 被 rustc 降级为 sret 隐藏指针约定（导出签名实为 `params [i32,i32,i32] results []`）；Rust 对 wasm 多值返回的支持（rust-lang/rust#90130）至今未落地稳定版——原设计与 D-41「rustc 一次性编译夹具」无法同时满足。方案 A（依赖 rustc sret 内部约定，跨版本不稳）与方案 C（手写字节夹具，违背 D-41 意图）已否决；组件导出面不变（`memory/alloc/extract`），宿主调用从「多值返回」改为「i64 打包解包」 |

---

## 1. 设计总述与裁定落地

### 1.1 一段话

M8 是**接线与暴露**，不是重写：审批流复用 `zl-principal` 的 `ApprovalKind/ApprovalLog/decide/verify_approval`（M5 已落地），配额复用 `zl-sched` 的 `ResourceMeter/QuotaGuard`（E12/E13 已落地），传输形态复用 `zl-ipc` 的 `Transport` 抽象**形态**（阻塞、`Send`、按连接独占、可拆读半句柄）但**不复用 13 字节帧头**（歧义 A 已定方向），JSON 复用 `zl-json`，KB 校验复用 `zl-kb::schema::validate`（K-A5）。新增三个 crate：`zl-api`（方法表 + dispatch + 令牌 + 本地服务）、`zl-mcp`（JSON-RPC 2.0 over stdio，bin `zhulong-mcp`）、`zl-wasm`（wasmi 解释执行提取器，**全仓唯一第三方依赖所在 crate**）；改造 `zl-platform`（entropy）、`zl-principal`（token 模型 + 审批变体）、`zl-netctx`（导出/导入）、`zl-kb`（schema 冲突拒绝 + migrate 钩子签名）、`zl-kernel`（wasm 桥接 + 主体接线）、`zhulong`（`api` 子命令）。

### 1.2 主理人裁定 D-30~D-36 落地对照

| 裁定 | 落地位置 | 落地方式 |
| --- | --- | --- |
| **D-30** wasmi 版本与特性 | §2.2 | 钉 `wasmi = "=0.32.3"`（0.32 系列最新、未 yanked，2024-06-06 发布，MSRV 1.77）；0.32.x 的特性面只有 `std` 与 `no-hash-maps`，**SIMD/threads 特性在 0.32.x 中不存在**（wasmi 0.32 起明确不支持 SIMD，threads 未实现），无从关闭——「关非必需特性」在该版本上**自动满足**；`no-hash-maps` 不启用（本机 std 环境有随机源）。完整依赖树清单见 §2.2/§8，**已由主理人批准**（裁定 **D-37**，2026-12-05：`source =` 新增行必须全部落在 wasmi 树内，QA 按此口径验收） |
| **D-31** 令牌首版仅内存态 | §5.3 | `TokenRegistry` 进程内注册表、不落盘；明文 hex 仅在创建返回时出现一次（内存中只存 32 字节原值 + 注册项，无 hex 缓存）；重启即失效；吊销列 P1（H02-b）、持久化列 P2（H02-c），本轮只留内部扩展位 |
| **D-32** TCP 安全边界 | §5.4 | 监听地址硬编码常量 `LOCAL_BIND = "127.0.0.1"`（`zl-api/src/line.rs`），无「可配置地址」入口；专项测试断言 `TcpListener::bind` 只被该常量调用；必须令牌鉴权：TCP 模式每条请求携带 `token` 字段，无有效令牌一律 `E_NO_SCOPE`，**不做无令牌只读例外**；不做传输加密 |
| **D-33** 宿主白名单首版仅只读时钟 | §5.6 | `HostWhitelist` 注册表首版仅 `zhulong_clock_ms() -> i64` 一项；组件**不得**依赖 `zl-kb`（依赖闭包上 `zl-wasm` 不依赖 `zl-kb`，导入白名单上首版无任何 kb 入口）；E-A2 双向测试：白名单内正例调用成功 + 未注册导入/调用被拒并写时间线 |
| **D-34** 计量超限两级 | §5.6 | 组件级：wasmi fuel 耗尽或线性内存超限 → trap → 本次提取失败 + 时间线事件（`category="wasm_meter"`），Task **不必然失败**；Task 级：提取的 CPU/内存折算进 `Task.usage`，步边界 `QuotaGuard::checkpoint` 判定，耗尽 → Task `Failed(Quota)`，沿用既有 runner 行为（S-A2，1 秒内终止且不影响其他 Task） |
| **D-35** 导出确认走既有审批流 | §5.7 | 复用 `ApprovalRequest/ApprovalLog/decide/verify_approval`；**已核实 `ApprovalKind` 不在 D-18 冻结名单**（冻结的只有 `TimelineKind` 11 变体与三字段 `StepEvent::LayoutDependency`），新增变体 `ExportNetworkContext`（中文 label「导出网络上下文」），全仓对该 enum 的穷尽 match 只有 `label()` 一处（`zl-principal/src/approval.rs:32`）；**新增变体后必须跑 M5 审批流全量回归确认零回退**（列进 T01 验收） |
| **D-36** schema 冲突拒绝 + 人触发迁移 | §5.8 | 同名 schema 版本不同 → `KbError::SchemaConflict` 拒绝写入，错误信息含两版字段差异摘要与迁移指引（「请由人执行 `zhulong kb migrate <命名空间>`」）；P0 落 `Migration` 钩子**接口签名**与注册表；迁移执行框架与 CLI `zhulong kb migrate` 属 H07-b（P1），AI/程序不可触发（dispatch 方法表中**没有**任何 migrate 方法） |

### 1.3 规格歧义 A–E 定稿结论（含上位文档回写清单）

| 歧义 | 定稿结论 | 回写动作 |
| --- | --- | --- |
| **A** 信封与传输复用口径 | `zl-api` 用 PRD §4.1 的轻量信封（`{id, method, params, token}` → `{id, ok, result|error}`）；传输层新增 `LineTransport` trait（`zl-api/src/line.rs`）：阻塞、`Send`、`shutdown()`、按连接独占——**形态对齐** `zl-ipc::Transport`，但按「一行一个 JSON」收发，**不复用** 13 字节帧头（帧协议是脚本进程协议，`Frame` 类型无法承载 JSON Lines 语义）；**不修改 `zl-ipc` 任何文件**（PRD H03 文件清单不含 zl-ipc，且 M6 公开 API 零回退约束 C6 下不动它最稳）。`LineTransport::reader_half` 不设——P0 服务循环单线程逐连接串行处理，无读写分离需求（裁定 D-39） | 无需回写（§4.1 已写「ABI 细节由架构师定稿」） |
| **B** `zl-wasm` 文件清单 | 以架构 §7.8 为准：`lib.rs、host.rs、component.rs、meter.rs` 四文件齐备，另加 `Cargo.toml` 与测试 | **回写架构 §3.2**：`zl-wasm` 行文件清单补 `lib.rs`（本次一并完成） |
| **C** `extract` 输入形态 | DOM 序列化 JSON（歧义 C 已定方向）：`{"doc_id":…,"revision":…,"nodes":[{"path":…,"tag":…,"text":…,"attrs":…}, …]}`；字段面 v1 取 `zl-dom` 的节点路径（`node_path`）+ 标签 + 文本 + 少量属性，具体以 T04 落地时的夹具字节锁定为准 | 无需回写 |
| **D** 方法命名口径 | 方法名统一为**点分小写**（`task.create / task.step / snapshot.get / kb.query / netctx.export / approval.list`），MCP 工具名 = API 方法名（由 `zl-mcp/src/tools.rs` 从方法表生成，不手抄）；`snapshot` 语义定为 `snapshot.get`（PRD §4.1 样例已用此名） | 无需回写 |
| **E** H02 依赖 E12 的语义 | **实锚已核实**：架构 §7.5 的 E12 行「要做的事」一栏**早已把 `entropy` 列进签名清单**（§2.3 签名块 `pub fn entropy(bytes: &mut [u8]) -> Result<(), PlatformError>`），M5 只实现了 `thread_cpu_time / process_memory / JobObject`，entropy 留空。**H02 依赖 E12 的语义 = 补齐 E12 清单中预留未实现的 entropy 项**（安全 facade 在 `zl-platform/src/quota.rs`，unsafe 实现只进 `win32.rs` 白名单内约 +20 行，降级路径在 `stub.rs`），**不是**依赖整个配额框架（`QuotaGuard/ResourceMeter` M5 已齐备） | **回写架构 §7.8**：表后加一句澄清（本次一并完成） |

---

## 2. 实现方案与选型

### 2.1 难点与方案

| 难点 | 方案 | 为什么 |
| --- | --- | --- |
| 外部接入面从零到一，且权限要与 M5 矩阵同源 | 方法表宏 + 唯一 `dispatch(kernel, principal, method, params)`；令牌 → `Principal(Program)` + `Grant`，判定走既有 `decide()` 三态（Allow/NeedApproval/Deny） | 若 API 自建一套权限判断，33 条矩阵规则会在两处分叉——M5 的 `decide` 是纯函数，直接复用 |
| 审批的同步/异步形态（PRD §4.2 留给架构师） | **异步**：`dispatch` 遇 `NeedApproval` 时登记 `ApprovalLog::request` 并立即返回 `E_APPROVAL_REQUIRED`（附 `approval_id`），调用方轮询 `task.get` / `approval.list`；人经任务中心（既有 `Kernel::decide`）裁决 | 与 PRD §4.1 样例报文逐字段一致（`ok:false + error.code=E_APPROVAL_REQUIRED + approval_id`）；同步阻塞会占死单线程服务循环 |
| Wasm 字符串 ABI（线性内存 + 长度对 vs UTF-8 JSON 字符串） | **线性内存 + 长度对 + i64 打包返回**（裁定 D-42）：数据一律 UTF-8 JSON 字节；组件必须导出 `memory`、`alloc(len: i32) -> i32`、`extract(in_ptr: i32, in_len: i32) -> i64`，返回值打包 `(out_ptr << 32) | out_len`（两值均按 u32 语义解释）；宿主写输入、读输出均做越界检查，越界按 trap 处理 | 长度对避免了「宿主猜输出缓冲大小」的往返；i64 打包让 `(ptr, len)` 一次带回且**可被稳定版 rustc 直接产出**（多值返回在 wasm32-unknown-unknown 稳定工具链下被 rustc 降级为 sret 约定，见 §5.6 与 D-42） |
| 组件级与 Task 级两级计量（D-34） | 组件级用 wasmi 内建 **fuel**（每条指令近似 1 fuel）+ `StoreLimits` 线性内存上限，超限 → trap；Task 级 CPU 用既有 `PlatformMeter::thread_cpu_time` 精确读数（组件运行在同一线程），内存峰值与 fuel 消耗在步边界折算进 `Task.usage` 走 `QuotaGuard::checkpoint` | fuel 是**组件级守门**手段，不冒充 CPU 精确计量；Task 级口径诚实标注：CPU = 线程 CPU 时间（E12 既有），内存 = 线性内存字节数估算。不写任何未实测的性能数字 |
| schema 版本冲突（D-36） | `KnowledgeBase` 打开时从既有记录重建「schema 名 → 最新版本」映射；写入时版本不符 → `KbError::SchemaConflict`（含字段差异摘要 + 迁移指引）；`Migration` 钩子只落签名 | 冲突检测不需要新存储——JSONL 记录自带 `schema_version`，索引重建顺手收集 |
| 网络上下文导出/导入 | `NetworkContext` 增 `export_json()` / `import_json()`（jar 带分区键 / cache / hsts / identity / policy / log），`Registry` 增 `export_context / import_context`；导出落 `<数据根>/exports/netctx/<上下文 id>.json` | 既有 `snapshot_cookies_with_partitions / restore_cookies / restore_cache / export_log` 已齐（`zl-netctx/src/context.rs:375-425`），缺的只是「整体 JSON 组装 + 落盘 + 审批接线」 |

### 2.2 wasmi 版本方案（D-30；已由主理人批准，裁定 D-37）

- **精确版本**：`wasmi = "=0.32.3"`。选 0.32 系列的理由：① 主理人探针实测 `wasmi = "0.32"` 本机 `cargo fetch` 成功（约 3 分半），网络通路与版本区间已验证——`"0.32"` 语义版本解析的正是 0.32.3（0.32.0~0.32.2 已全部 yanked，crates.io 实测确认）；② 0.33+ 引入新翻译器重构、0.41+ 变更面更大，0.32 是「已验证可用 + 停在旧 API」的交集；③ 审计背书：wasmi 0.31.0 经 SRLabs 审计，0.32 与 0.31 同引擎代际。
- **特性**：`default-features = true`（即 `std`）。0.32.x 特性面只有 `std` 与 `no-hash-maps`，**无 SIMD/threads 特性可关**（D-30 的「关非必需特性」自动满足）；不启用 `no-hash-maps`。
- **MSRV 兼容性结论**：wasmi 0.32.3 声明 `rust-version = 1.77`（crates.io 实测）；依赖树内其余 crate 的 MSRV 均不高于 1.77 量级（ahash 0.8 为 1.72，num-traits/smallvec/spin 更老）。本机工具链 **Rust 1.100.0 stable-x86_64-pc-windows-gnu ≥ 1.77 → 兼容，无 MSRV 风险**。wasmi 0.32.3 为 edition 2021，与本仓 `edition.workspace = true` 一致。
- **依赖树规模**：**约 17 个第三方 crate**（wasmi 自身 + 9 个直接依赖 + 7 个传递依赖），逐包清单见 §8。dev-dependencies（`wat/wast/criterion/anyhow/assert_matches`）**不进**我们的 `Cargo.lock`（第三方 crate 的 dev-deps 不参与下游解析）。最终锁定版本以工程师 `cargo tree -p wasmi` 实测为准并记录；`Cargo.lock` 的 `source =` 行数预期新增 ≈17 行（C1 判定口径）。
- **红线**：`wasmi` 字符串只允许出现在 `crates/zl-wasm/Cargo.toml`（C1）；`zl-wasm` 自身 `#![forbid(unsafe_code)]`（C2，Q8 口径：wasmi 内部不受限）。

### 2.3 架构模式

- 沿用全仓模式：**单线程内核状态拥有者**（`Kernel`）+ 注入式 trait + 纯函数判定 + 时间线/审批留痕。`zl-api`/`zl-mcp` 是内核的**进程内服务外壳**（每个服务进程拥有自己的 `Kernel` 实例），不是独立 daemon。
- 服务循环：`zhulong api` 与 `zhulong-mcp` 都是「构造 Kernel → 注册主体与令牌 → 阻塞读一行 → dispatch → 写一行」的同步循环；P0 **逐连接串行服务**（裁定 D-39），不引入 `Arc<Mutex<Kernel>>`。
- `zl-wasm` 与内核的接缝是 `zl-kernel/src/wasm_bridge.rs`：内核不直接触碰 wasmi 类型，桥接层把「加载、调用、计量、拒绝事件」翻译成内核语言（`Task.usage`、`Timeline::push`、`ExtraRecord`）。

---

## 3. crate 依赖图与 workspace 登记方案（**只设计，不改 Cargo.toml**）

### 3.1 M8 完成后的 crate 依赖图（只画 M8 涉及部分；箭头 = 依赖）

```mermaid
graph TD
    subgraph M8 新增
        zl_api[zl-api]
        zl_mcp[zl-mcp]
        zl_wasm[zl-wasm]
    end
    zhulong_mcp_bin[bin zhulong-mcp]
    zl_mcp --> zl_api
    zl_api --> zl_kernel
    zl_api --> zl_json
    zl_api --> zl_principal
    zl_principal -- approval.rs 新变体 / token.rs 新文件 --> zl_api
    zl_wasm -- wasmi（唯一第三方） --> wasmi_pkg[wasmi =0.32.3]
    zl_wasm --> zl_json
    zl_wasm --> zl_task
    zl_kernel -- 新增 wasm_bridge --> zl_wasm
    zl_kernel --> zl_netctx
    zl_netctx -- 导出/导入 --> zl_json
    zl_kb -- schema 冲突 --> zl_json
    zhulong_bin[bin zhulong] -- api_cmd.rs --> zl_api
    zl_platform -- quota.rs entropy facade --> zl_api
```

依赖方向核查：`zl-wasm → {zl-json, zl-task}` 与架构 §3.2 一致（不依赖 `zl-kb`——D-33 的依赖闭包保证）；`zl-kernel → zl-wasm` 与 §3.2 的「M8 起 zl-kernel 依赖 zl-wasm」一致；无环。

### 3.2 根 `Cargo.toml` `[workspace.dependencies]` 待登记项（工程师实现时执行，本文不改）

```toml
# M8 扩展：三个新增 crate。wasmi 是全仓唯一第三方依赖，只允许出现在 zl-wasm 的
# Cargo.toml（裁定 D-30 + C1；版本方案与依赖树见 docs/13-m8-design.md §2.2/§8）。
zl-api = { path = "crates/zl-api" }
zl-mcp = { path = "crates/zl-mcp" }
zl-wasm = { path = "crates/zl-wasm" }
```

成员仍是 `members = ["crates/*"]`，新增 crate 自动纳入。`unused_workspace_dependencies = "allow"` 已在根 `Cargo.toml` 打开，提前声明不会误报。

---

## 4. 文件清单（相对路径，逐文件职责）

### 4.1 新增 crate `crates/zl-api`

| 文件 | 职责 |
| --- | --- |
| `Cargo.toml` | 依赖：`zl-json`、`zl-principal`、`zl-kernel`、`zl-platform`（entropy facade）。**不得出现 wasmi**（C1）。零第三方 |
| `src/lib.rs` | crate 根：`#![forbid(unsafe_code)]`、`#![warn(missing_docs)]`；模块声明与再导出（`dispatch`、`MethodSpec`、`TokenRegistry`、信封与错误码） |
| `src/envelope.rs` | 轻量信封：`ApiRequest{id, method, params, token}`、`ApiResponse{Ok{id,result} / Err{id,error}}`、JSON Lines 序列化/反序列化（复用 `zl-json`）；单行超长上限常量（默认 1 MiB） |
| `src/errors.rs` | `ApiErrorCode` 十枚（§5.1 全表）+ 中文文案 + 「错误码文档随方法表生成」的导出函数 `error_code_doc() -> String`（E-A4） |
| `src/methods.rs` | 方法表宏 `api_methods!`（名称、参数、`effect`、`caps`、`scope` 五要素**编译期强制齐全**，漏写编译失败）+ 全部方法登记 + `MethodSpec`/`Effect`；T02 先落 task/kb/system/approval/netctx.create/destroy，T05 用 `api_methods_extend!` 补 netctx.clone/export/import/events |
| `src/dispatch.rs` | 唯一分发入口 `dispatch(kernel, principal, method, params) -> Result<Value, ApiError>`：查表 → 鉴权（token scope + `decide()`）→ 副作用审批登记（E-A6）→ 调内核 → 错误映射 |
| `src/tokens.rs` | `TokenRegistry`（D-31 内存态）：注册、按 hex 常数时间查找、P1 吊销位（`revoked: bool`，P0 无吊销方法）；令牌 → `Principal(Program)` + scopes → `Grant` 的映射逻辑 |
| `src/line.rs` | `LineTransport` trait + `StdioLineTransport` + `TcpLineTransport`；`LOCAL_BIND = "127.0.0.1"` 常量与绑定断言（D-32） |
| `src/local_server.rs` | 服务循环：`serve_stdio(kernel, tokens)` / `serve_tcp(kernel, tokens, port)`（accept → 逐连接串行处理至 EOF）；每请求鉴权 + 逐行回包 |
| `tests/token_scope.rs` | H02 验收：无作用域的调用被拒（`E_NO_SCOPE`）；令牌明文不落盘（内存注册表无文件写入） |
| `tests/cli_parity.rs` | E-A4：CLI `task`/`kb` 子命令的动作与 API 方法一一对应；每个方法四要素齐全；错误码文档非空 |
| `tests/dispatch_approval.rs` | E-A6：副作用动作返回 `E_APPROVAL_REQUIRED`+`approval_id`，人裁决（`Kernel::decide`）后动作可执行且只执行一次（`verify_approval` 的 `AlreadyExecuted` 口径） |
| `tests/tcp_task_create.rs` | H03 验收：经 TCP 调用 `task.create` 成功；D-32：绑定地址断言 + 无令牌请求被拒 |
| `tests/netctx_api.rs` | T05：`netctx.export` 需审批（N-A3）、`netctx.clone` 带分区键、`netctx.events` 可导出（N-A4） |

### 4.2 新增 crate `crates/zl-mcp`

| 文件 | 职责 |
| --- | --- |
| `Cargo.toml` | 依赖：`zl-api`、`zl-json`。`[[bin]] name = "zhulong-mcp"`。零第三方 |
| `src/lib.rs` | crate 根 + 再导出 |
| `src/jsonrpc.rs` | JSON-RPC 2.0 **最小实现面**（Q9）：请求/响应结构、`-32700/-32600/-32601/-32602` 四个标准错误码、通知（无 id）不回包；**不实现** batch、subscription、HTTP/SSE（范围边界 §7） |
| `src/tools.rs` | 方法表 → `tools/list` 的 `inputSchema` 生成（E-A5 前半）；MCP 工具名 = API 方法名，描述文本简体中文 |
| `src/server.rs` | stdio 服务循环：`initialize`（`protocolVersion: "2024-11-05"`）、`tools/list`、`tools/call`（转 `zl-api::dispatch`）、`ping`；`tools/call` 的 API 错误以 `result.content` + `isError:true` 回传 |
| `src/main.rs` | bin `zhulong-mcp`：`--token <令牌>` 参数解析 → 构造 Kernel 与令牌注册表 → `server::run` |
| `tests/mcp_tools.rs` | E-A5 前半：`tools/list` 可枚举、与 `zl-api` 方法表一一对应、`initialize` 握手 |
| `tests/snapshot_parity.rs` | E-A5 后半：`tools/call snapshot.get` 返回与 API `snapshot.get` 逐字节一致 |

### 4.3 新增 crate `crates/zl-wasm`

| 文件 | 职责 |
| --- | --- |
| `Cargo.toml` | 依赖：`zl-json`、`zl-task`；`wasmi = "=0.32.3"`（**全仓唯一第三方**）；dev-dependencies：无 |
| `src/lib.rs` | crate 根：`#![forbid(unsafe_code)]`（C2）；`WasmExtractor` 加载入口、`ExtractorSpec{name, version, wasm_bytes 路径, schema}`、`ExtractorError` |
| `src/host.rs` | `HostWhitelist`：宿主函数注册表（D-33 首版仅 `zhulong_clock_ms() -> i64` 只读时钟）；未注册导入 → 拒绝 + 拒绝事件数据（E-A2）；**不含任何 zl-kb 入口** |
| `src/component.rs` | wasmi 封装：`Store` + `Linker` + `Module` 加载校验、ABI（§5.6）、fuel 注入与消耗读取、`StoreLimits` 内存上限、trap 分类 |
| `src/meter.rs` | `WasmMeter` 实现 `zl_sched::ResourceMeter`（fuel 消耗 → CPU 估算、线性内存 → memory_bytes）+ `WasmLimits{fuel_limit, memory_limit}`；超限 → trap（D-34 组件级） |
| `tests/extractor.rs` | E-A1：加载夹具提取器，`extract(dom_json) -> records_json` 往返；不合规记录整批拒绝并给原因 |
| `tests/whitelist.rs` | E-A2 双向：白名单内 `zhulong_clock_ms` 正例成功；夹具 `overreach.wasm`（导入未注册函数）实例化被拒 + 拒绝事件数据可取 |
| `tests/meter.rs` | D-34：死循环夹具 fuel 耗尽 → trap + 提取失败（Task 不失败）；内存膨胀夹具 → trap；`WasmMeter` 读数进 `QuotaGuard::checkpoint` 的折算口径测试 |
| `tests/fixtures/*.wasm` | 预编译字节夹具 3 个：`fare_rules.wasm`（合法提取器）、`trap.wasm`（死循环）、`overreach.wasm`（越权导入）。**产出方式（裁定 D-41，已批准）**：工程师本机一次性用 `rustc --target wasm32-unknown-unknown`（工具链自带，无第三方构建依赖）编译后把字节提交入库，**提交信息须注明夹具来源与编译命令以保证可复现**；`.rs` 源码之外不得入库任何构建脚本；CI 与后续构建只读字节，不再编译 |

### 4.4 既有 crate 改造

| 文件 | 改动 | 里程碑追溯 |
| --- | --- | --- |
| `crates/zl-platform/src/quota.rs` | 后端 trait 增 `fn entropy(&self, bytes: &mut [u8]) -> Result<(), PlatformError>`（默认返回 `Unsupported`）；安全 facade `pub fn entropy(bytes: &mut [u8]) -> Result<(), PlatformError>` 走 `quota_backend()`（与 `thread_cpu_time` 同模式） | E12 预留项、N5、H02 |
| `crates/zl-platform/src/win32.rs` | entropy 的 Win32 实现（`SystemFunction036`/`RtlGenRandom` 或 `BCryptGenRandom`，按现有 FFI 声明风格定，约 +20 行），**每处 `unsafe` 带 `// SAFETY:` 注释**；不新增白名单文件（C2） | N5、C2 |
| `crates/zl-platform/src/stub.rs` | 降级后端 entropy 返回中文 `Unsupported` 错误（非 Windows 明确报错，与 R27 同口径） | E12 |
| `crates/zl-principal/src/token.rs`（新） | `Token([u8; 32])`：`generate()`（调 `zl_platform::entropy`——zl-principal 新增对 zl-platform 的依赖，方向向下、无环）、`to_hex()`（创建时一次性显示）、`matches_hex()`（常数时间比较）；`TokenScopes` | H02、D-31 |
| `crates/zl-principal/src/lib.rs` | `mod token;` + 再导出；Cargo.toml 增 `zl-platform` | H02 |
| `crates/zl-principal/src/approval.rs` | `ApprovalKind` 增变体 `ExportNetworkContext`（label「导出网络上下文」）；**落地后跑 M5 审批流全量回归**（D-35） | D-35、H06-b |
| `crates/zl-principal/src/policy.rs` | `Capability` 增变体 `StepTask`（`decide()` 的 Program/Ai 分支落到既有 `_ =>` 授权核对，33 条矩阵既有格不变形）；落地后跑 M5 权限矩阵回归 | H01 |
| `crates/zl-kernel/src/kernel.rs` | 增 `register_program_with_grants(name, scopes) -> Principal`（注册 Program 主体 + 授予 Grant，供令牌接线用）；其余公开签名不动（C6） | H01/H02 |
| `crates/zl-task/src/task.rs` | `Task` 增 `extractor: Option<ExtractorBinding>`（`None` 默认，既有测试与导出字节不受影响；`ExtractorBinding` 定义在 `zl-wasm` 还是 `zl-task` 见 §5.6——**定义在 `zl-task`**（`TaskId/DocId` 所在层），避免反向依赖 | H05、E-A1 |
| `crates/zl-kernel/src/wasm_bridge.rs`（新） | 挂载提取器（校验 schema 与 KB 冲突口径）、语义步执行提取、输出转 `ExtraRecord`（`Source.extractor = "wasm:<名>"`）并入 `extras`、时间线事件（`category = "wasm_denied"/"wasm_meter"/"wasm_extract"`）、Task 级用量折算 | H05、E-A1/A2/A3、D-34 |
| `crates/zl-kernel/src/lib.rs` / `Cargo.toml` | mod 登记；依赖增 `zl-wasm`（架构 §3.2 预告过） | H05 |
| `crates/zl-kernel/src/semantic.rs` | 语义步末尾接入 wasm_bridge 的提取调用（有提取器才调；失败不影响快照其余分组） | H05 |
| `crates/zl-netctx/src/context.rs` | `export_json() -> Value`（jar 带分区键/cache/hsts/identity/policy/log/epoch）+ `import_json(Value) -> Result<(), RegistryError>`（复用既有 `restore_*`） | H06-b |
| `crates/zl-netctx/src/registry.rs` | `export_context(id) -> Result<Value, RegistryError>`、`import_context(owner, Value) -> Result<NetworkContextId, RegistryError>`；导出写 `<数据根>/exports/netctx/<id>.json` 由调用方（dispatch/CLI）落盘，Registry 只出数据 | H06-a/b |
| `crates/zl-netctx/src/log.rs` | 导出口径统一为 `zl-json` 序列化（现手写 `export()` 保持签名不变、内部改用 `zl-json`，字节面不变则不改；**以不破坏既有测试为准**） | H06-c、N-A4 |
| `crates/zl-kb/src/error.rs` | `KbError` 增 `SchemaConflict { schema, stored, incoming, diff }` 变体（中文文案含两版差异摘要与迁移指引） | H07-a、D-36 |
| `crates/zl-kb/src/schema.rs` | `Migration` 钩子**签名**：`pub type MigrationFn = fn(&[Record]) -> Result<Vec<RecordInput>, KbError>`、`pub struct Migration { schema, from, to, run }`；P0 只落类型与注册表 trait，执行框架 H07-b（P1） | H07-a/b、D-36 |
| `crates/zl-kb/src/store.rs` | 打开时重建 `schema 版本表`；`insert` 前冲突检测（同名不同版 → `SchemaConflict` 拒绝）；`update` 补丁不换版本；迁移钩子注册位 | H07-a、K-A3 |
| `crates/zhulong/src/api_cmd.rs`（新） | `zhulong api` 子命令：`--stdio` / `--port <端口>` / `--token <令牌>`（缺省时生成并**仅打印一次**）；构造 Kernel → `TokenRegistry` → 进入 `local_server` | H03 |
| `crates/zhulong/src/main.rs` | 命令白名单数组增 `"api"`、USAGE 增两行（PRD §4.1 帮助形态）；**既有子命令输出一字不改**（C6） | H03 |
| `crates/zhulong/src/kb_cmd.rs` | （H07-b，P1）`zhulong kb migrate <命名空间>`——**不在 P0** | D-36 |

---

## 5. 数据结构与接口签名

### 5.1 信封与错误码（`zl-api`，H01/H03）

```rust
// crates/zl-api/src/envelope.rs
/// 一条 API 请求（JSON Lines 中的一行）。
#[derive(Debug, Clone, PartialEq)]
pub struct ApiRequest {
    /// 调用方提供，原样回传；TCP 多客户端下用于配对。
    pub id: Value,
    /// 方法名，与方法表同名（点分小写）。
    pub method: String,
    /// 参数对象；无参数时为空对象。
    pub params: Value,
    /// 接入令牌（hex）；TCP 模式每条请求必须携带（D-32）；
    /// stdio/MCP 模式由启动参数传入，此字段可省。
    pub token: Option<String>,
}

/// 一条 API 响应。
#[derive(Debug, Clone, PartialEq)]
pub enum ApiResponse {
    /// 成功：`{"id":…,"ok":true,"result":…}`。
    Ok { id: Value, result: Value },
    /// 失败：`{"id":…,"ok":false,"error":{code,message,…}}`。
    Err { id: Value, error: ApiErrorBody },
}

/// 错误体；`extra` 承载 `approval_id` 等补充字段。
#[derive(Debug, Clone, PartialEq)]
pub struct ApiErrorBody {
    pub code: ApiErrorCode,
    pub message: String,
    pub extra: Vec<(String, Value)>,
}
```

错误码全表（`errors.rs`，E-A4 的「错误码文档」来源）：

| code | 语义 | 典型来源 |
| --- | --- | --- |
| `E_NO_SCOPE` | 无有效令牌或令牌缺少该方法所需作用域（D-32：无令牌一律此码） | `TokenRegistry` / scope 核对 |
| `E_UNKNOWN_METHOD` | 方法不在方法表 | 方法表查表 |
| `E_INVALID_PARAMS` | 参数缺失、类型不符或超出限制 | 参数解析 |
| `E_APPROVAL_REQUIRED` | 需人审批；`extra` 附 `approval_id`（E-A6） | `decide()` → `NeedApproval` |
| `E_NOT_FOUND` | 任务 / 上下文 / 记录不存在 | `KernelError::NotFound` 等 |
| `E_CONFLICT` | schema 版本冲突；`extra` 附差异摘要与迁移指引（D-36） | `KbError::SchemaConflict` |
| `E_QUOTA` | 配额 / 计量超限（D-34 Task 级） | `QuotaExceeded` |
| `E_KERNEL` | 内核业务错误（Task/Registry/KB 等，`message` 为中文原文） | `KernelError` 其余变体 |
| `E_IO` | 落盘读写失败 | 导出/导入 |
| `E_INTERNAL` | 未预期内部错误（含模块线索，属 bug 线索） | 兜底 |

### 5.2 方法表宏与唯一分发入口（H01，歧义 D 命名定稿）

```rust
// crates/zl-api/src/methods.rs
/// 审批种类的区别仅用于 effect；caps 指向 M5 权限矩阵的既有能力。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    /// 只读。
    Read,
    /// 改状态（可能触发既有矩阵的 NeedApproval）。
    Write,
    /// 必须经人确认的敏感动作（D-35 导出确认）。
    Approval(ApprovalKind),
}

/// 一个方法的完整规格；宏强制五要素齐全，漏写编译失败。
#[derive(Debug, Clone)]
pub struct MethodSpec {
    /// 方法名（点分小写）。
    pub name: &'static str,
    /// 中文一句话说明（E-A4、MCP 描述文本来源）。
    pub doc: &'static str,
    /// 必需作用域（冒分小写，如 "task:create"）。
    pub scope: &'static str,
    /// 效果分类。
    pub effect: Effect,
    /// 对应 M5 权限矩阵的能力（可为空，如纯查询自证方法）。
    pub caps: &'static [Capability],
}

/// 方法表登记宏：编译期拦截漏标（H01 验收）。
macro_rules! api_methods {
    ( $( $name:literal => { doc: $doc:literal, scope: $scope:literal,
        effect: $effect:expr, caps: $caps:expr } ),* $(,)? ) => { /* … */ };
}

/// 唯一分发入口（架构 §7.8 H01 的既定签名）。
pub fn dispatch(
    kernel: &mut Kernel,
    principal: PrincipalId,
    method: &str,
    params: Value,
) -> Result<Value, ApiError>;
```

方法表全量（23 个；T02 落 1–17，T05 补 18–21 并用 `api_methods_extend!` 追加）：

| # | 方法 | scope | effect | caps | 内核入口 |
| --- | --- | --- | --- | --- | --- |
| 1 | `system.whoami` | `auth` | Read | — | 主体与 grants 只读自证 |
| 2 | `task.create` | `task:create` | Write | CreateTask | `create_task` |
| 3 | `task.submit` | `task:submit` | Write | CreateTask | `submit_task` |
| 4 | `task.step` | `task:step` | Write | StepTask（新增） | `run_step` |
| 5 | `task.pause` | `task:pause` | Write | PauseTask | `pause_task` |
| 6 | `task.resume` | `task:resume` | Write | ResumeTask | `resume_task` |
| 7 | `task.cancel` | `task:cancel` | Write | CancelTask | `cancel_task` |
| 8 | `task.get` | `task:read` | Read | — | `task()` |
| 9 | `task.list` | `task:read` | Read | — | `tasks()` |
| 10 | `task.export` | `task:read` | Read | — | `export_task` |
| 11 | `snapshot.get` | `snapshot:read` | Read | ReadSnapshot | `semantic_snapshot` + `to_json` |
| 12 | `kb.query` | `kb:read` | Read | KbRead | KB 查询 |
| 13 | `kb.insert` | `kb:write` | Write | KbWrite | KB 插入 |
| 14 | `kb.update` | `kb:write` | Write | KbWrite | KB 更新 |
| 15 | `kb.delete` | `kb:write` | Write | KbWrite | KB 删除 |
| 16 | `kb.export` | `kb:read` | Read | KbRead | KB 全量导出 |
| 17 | `netctx.create` | `netctx:create` | Write | CreateContext | `create_context_with_policy` |
| 18 | `netctx.destroy` | `netctx:destroy` | Write | DestroyContext | `destroy_context` |
| 19 | `netctx.clone` | `netctx:create` | Write | CreateContext | `clone_context`（带分区键，H06-a） |
| 20 | `netctx.export` | `netctx:export` | Approval(ExportNetworkContext) | — | `export_context`（N-A3，D-35） |
| 21 | `netctx.import` | `netctx:create` | Write | CreateContext | `import_context` |
| 22 | `netctx.events` | `netctx:read` | Read | — | `export_log`（N-A4，H06-c） |
| 23 | `approval.list` | `approval:read` | Read | — | `approvals_of` / `approval_log` |

CLI 等价映射（E-A4，`tests/cli_parity.rs` 的比对表）：CLI `task` 子命令 ↔ 方法 2–10；CLI `kb` 子命令 ↔ 方法 12–16；`open/render/dom/layout/taskcenter/ipc/webapi` 是 GUI/演示命令，不在 API 等价范围内（与 PRD §1.2「外部程序化入口」口径一致）。

### 5.3 令牌（H02，D-31）与熵（N5）

```rust
// crates/zl-principal/src/token.rs
/// 32 字节随机令牌；明文 hex 仅在创建返回时出现一次（D-31）。
pub struct Token(pub [u8; 32]);

impl Token {
    /// 用 `zl_platform::entropy` 生成（N5；失败即错，不用降级伪随机）。
    pub fn generate() -> Result<Token, PlatformError>;
    /// 创建时一次性显示的 hex（64 字符）。
    pub fn to_hex(&self) -> String;
    /// 常数时间比较（防时序旁路；逐字节异或累加）。
    pub fn matches_hex(&self, hex: &str) -> bool;
}

// crates/zl-api/src/tokens.rs
/// 一条令牌注册项（进程内存态，D-31：不落盘、重启即失效）。
pub struct TokenEntry {
    pub token: Token,
    pub principal: PrincipalId,   // 映射到 Principal(Program)（H02）
    pub scopes: Vec<String>,      // 作用域串，与方法表 scope 同名空间
    pub label: String,            // 人可读的用途标注
    pub revoked: bool,            // P1（H02-b）吊销位；P0 恒 false 且无吊销入口
}

/// 进程内令牌注册表。
pub struct TokenRegistry { entries: Vec<TokenEntry> }

impl TokenRegistry {
    /// 生成并注册一个令牌，返回 (token_hex, principal_id)——hex 由调用方
    /// 立即打印一次，注册表不缓存 hex 形式。
    pub fn create(&mut self, kernel: &mut Kernel, label: &str, scopes: Vec<String>)
        -> Result<(String, PrincipalId), ApiError>;
    /// 按 hex 认证；未命中 / 已吊销 → None（调用方回 E_NO_SCOPE）。
    pub fn authenticate(&self, hex: &str) -> Option<&TokenEntry>;
}
```

熵（E12 预留项补齐，歧义 E 的实锚）：

```rust
// crates/zl-platform/src/quota.rs —— 安全 facade，与 thread_cpu_time 同模式
pub fn entropy(bytes: &mut [u8]) -> Result<(), PlatformError>;

// 后端 trait（quota.rs 内）新增：
fn entropy(&self, bytes: &mut [u8]) -> Result<(), PlatformError>;
// win32.rs：Win32 实现（RtlGenRandom / BCryptGenRandom 二选一，按现有 FFI 风格定，
// 约 +20 行，每处 unsafe 带 // SAFETY: 注释；不新增白名单文件）。
// stub.rs：返回中文 Unsupported（非 Windows 明确报错，R27 口径）。
```

### 5.4 本地服务与传输（H03，D-32，歧义 A 定稿）

```rust
// crates/zl-api/src/line.rs
/// TCP 只允许绑定本机回环（D-32：源码级常量 + 断言测试）。
pub const LOCAL_BIND: &str = "127.0.0.1";

/// 行式传输端口：形态对齐 zl-ipc::Transport（阻塞、Send、可关停），
/// 按「一行一个 JSON」收发，不复用 13 字节帧头（歧义 A）。
pub trait LineTransport: Send {
    /// 读一行（含换行符剥除）；对端关闭返回 Closed。
    fn read_line(&mut self) -> Result<String, ServerError>;
    /// 写一行（自动补换行并 flush）。
    fn write_line(&mut self, line: &str) -> Result<(), ServerError>;
    /// 关闭连接（可重复调用）。
    fn shutdown(&mut self);
}

pub struct StdioLineTransport;                  // std::io::stdin/stdout
pub struct TcpLineTransport { stream: TcpStream }  // 只从 LOCAL_BIND 的 listener accept

// crates/zl-api/src/local_server.rs
/// stdio 模式：令牌来自启动参数（或缺省生成并打印一次）。
pub fn serve_stdio(kernel: Kernel, tokens: TokenRegistry) -> Result<(), ServerError>;
/// TCP 模式：bind(LOCAL_BIND:port) → 逐连接串行服务至 EOF → 下一个连接。
pub fn serve_tcp(kernel: Kernel, tokens: TokenRegistry, port: u16) -> Result<(), ServerError>;
```

服务循环纪律：① 每请求先 `TokenRegistry::authenticate`（TCP 模式必须带 `token` 字段；stdio/MCP 用启动参数令牌，请求内 `token` 字段若出现则忽略）；② 单行超长（>1 MiB）直接回 `E_INVALID_PARAMS` 并断开；③ 处理循环内不 panic——`dispatch` 全错误化，`catch_unwind` 不引入（核心 crate 无 unsafe，panic 视为 bug 由 `E_INTERNAL` 兜底不可达）；④ **（显式约束，裁定 D-39）TCP 模式 P0 逐连接串行服务是既定口径**——同一时刻只服务一个连接，连接间并行**不在 M8 范围内**（单线程 `Kernel` 拥有者不变式优先，并发列 M9），QA 不应将「多客户端同时连接时串行等待」报为缺陷。

### 5.5 JSON-RPC 2.0 最小实现面（H04，Q9）与审批形态定稿

```rust
// crates/zl-mcp/src/jsonrpc.rs
pub struct JsonRpcRequest { pub jsonrpc: String, pub id: Option<Value>,
                            pub method: String, pub params: Option<Value> }
pub enum JsonRpcResponse { Ok { id: Value, result: Value },
                           Err { id: Value, code: i64, message: String } }
pub const PARSE_ERROR: i64 = -32700;        // 非法 JSON 行
pub const INVALID_REQUEST: i64 = -32600;    // 结构不符 / jsonrpc 字段缺失
pub const METHOD_NOT_FOUND: i64 = -32601;   // 非 initialize/tools/list/tools/call/ping
pub const INVALID_PARAMS: i64 = -32602;     // tools/call 缺 name / arguments 非对象
```

支持的方法面：`initialize`（`protocolVersion: "2024-11-05"`、`serverInfo{name:"zhulong-mcp"}`、`capabilities{tools:{}}`）、`tools/list`（从方法表生成）、`tools/call`（转 `zl-api::dispatch`）、`ping`（回 `{}`）；`initialized` 等通知（无 `id`）**不回包**。**审批形态定稿（PRD §4.2 留给架构师）**：异步——`tools/call` 遇 `E_APPROVAL_REQUIRED` 时以 `result.content[0].text` 回传中文「动作「…」等待审批，审批编号 A-9」+ `isError: true`，不阻塞 stdio 循环；客户端轮询 `tools/call approval.list` / `task.get`。理由与 §5.2 一致（不占死单线程循环 + 与 API 报文同源）。

### 5.6 Wasm 宿主 ABI、白名单与计量（H05，D-33/D-34）

**组件契约**（全部为 UTF-8 JSON 字节经线性内存，长度对）：

| 项 | 形态 | 说明 |
| --- | --- | --- |
| 必需导出 | `memory`、`alloc(len: i32) -> i32`、`extract(in_ptr: i32, in_len: i32) -> i64`（裁定 D-42） | `alloc` 供宿主写输入缓冲；`extract` 返回值打包 `(out_ptr << 32) | out_len`——`out_ptr`/`out_len` 两值均按 **u32 语义**解释（高 32 位 = `out_ptr as u32`，低 32 位 = `out_len as u32`），宿主解包后照常做越界检查；输出长度上限沿用 §5.4 的单行上限口径（1 MiB） |
| 可导入（白名单） | `zhulong_clock_ms() -> i64` | D-33 首版**仅此一项**（只读时钟，读内核注入时钟，保证冻结时钟下测试可复现）；**无任何 zl-kb 入口** |
| 未注册导入 | 实例化即失败（`Linker` 只定义白名单项） | E-A2 反例：拒绝 + 时间线事件 |
| 越界访问 | trap → 提取失败 | 宿主读写缓冲前做长度校验 |

> **为什么不用多值返回（裁定 D-42，工程师 T04 实证）**：wasm32-unknown-unknown 稳定工具链下，`extern "C" fn extract(i32,i32) -> (i32,i32)` 会被 rustc 降级为 **sret 隐藏指针约定**（组件实际导出签名变成 `params [i32,i32,i32] results []`，与契约不符）；Rust 对 wasm 多值返回的支持（rust-lang/rust#90130）至今未落地稳定版。依赖 sret 内部约定跨版本不稳，手写字节夹具违背 D-41 意图，故统一改为 **i64 打包返回**——组件侧（rustc 编译）与宿主侧（wasmi `TypedFunc<i32, i32>`）都是稳定面，`u32` 语义解释保证两端位宽一致。

```rust
// crates/zl-wasm/src/lib.rs
/// 提取器挂载规格（定义在 zl-task，随 Task 持久；此处为其解释执行方）。
pub struct WasmLimits { pub fuel_limit: u64, pub memory_limit_bytes: u64 }

impl WasmExtractor {
    /// 加载并校验组件（导出面核对、导入面仅白名单）。
    pub fn load(spec: &ExtractorBinding, limits: WasmLimits) -> Result<WasmExtractor, ExtractorError>;
    /// 一次提取：dom_json 进、records_json 出；白名单宿主接口可用；
    /// fuel/内存超限 → trap → ExtractorError::Limit（D-34 组件级）。
    pub fn extract(&mut self, dom_json: &str) -> Result<String, ExtractorError>;
    /// 本次提取的计量读数（fuel 消耗、内存峰值），供 Task 级折算（E-A3）。
    pub fn usage(&self) -> WasmUsage;
}
```

**两级计量（D-34）**：① 组件级——`fuel_limit`（默认常量，防死循环）与 `memory_limit_bytes`（`StoreLimits`），超限 → `Trap::OutOfFuel`/内存 trap → 本次提取失败 + 时间线 `category="wasm_meter"`，**Task 不必然失败**（提取器是可选增强）；② Task 级——`wasm_bridge` 在语义步末把 `WasmUsage` 折算进 `Task.usage`（CPU 主口径 = 既有 `PlatformMeter::thread_cpu_time` 精确读数；fuel 折算值作为组件级守门的诚实标注一并写时间线），步边界 `QuotaGuard::checkpoint` 判定，耗尽 → Task `Failed(Quota)`（S-A2 沿用既有 runner 行为）。

**输出并入 extras（E-A1）**：`records_json = {"records":[{"schema":…,"fields":{…}}, …]}`；`wasm_bridge` 逐条转 `ExtraRecord`，`Source.extractor = "wasm:<组件名>"`、`extractor_version = 组件版本`、`node` 取 dom_json 对应节点（缺失时用文档根定位）；schema 校验用挂载时随附的 `Schema`（K-A5），**不合规整批拒绝**并写 `category="wasm_extract"` 失败事件；挂载时组件 schema 与 KB 存储同名版本冲突按 H07 拒绝挂载。

### 5.7 网络上下文导出 / 导入 / 克隆 / 事件日志（H06，D-35）

```rust
// crates/zl-netctx/src/context.rs
impl NetworkContext {
    /// 整体导出（含 jar 带分区键 / cache / hsts / identity / policy / log / epoch）。
    pub fn export_json(&self) -> Value;
    /// 整体导入（复用既有 restore_cookies / restore_cache）。
    pub fn import_json(&mut self, data: &Value) -> Result<(), RegistryError>;
}

// crates/zl-netctx/src/registry.rs
impl NetworkContextRegistry {
    /// 导出一个上下文的数据（落盘 <数据根>/exports/netctx/<id>.json 由调用方做）。
    pub fn export_context(&mut self, id: NetworkContextId) -> Result<Value, RegistryError>;
    /// 导入为当前主体的新上下文（沿用导入数据内的策略）。
    pub fn import_context(&mut self, owner: &Principal, data: &Value)
        -> Result<NetworkContextId, RegistryError>;
}
```

导出确认流程（N-A3 + D-35）：`netctx.export` → `dispatch` 以 `ApprovalKind::ExportNetworkContext` 登记 `ApprovalLog::request`（action = `"netctx.export:<上下文 id>"`）→ 回 `E_APPROVAL_REQUIRED(approval_id)` → **人**经任务中心（既有 `Kernel::decide`）批准 → 调用方再次发起 → `verify_approval` 通过（含「批准只执行一次」口径）→ 执行导出并写审批留痕。审批记录本身（`decided_by` / `decided_at_ms`）即 N-A3 的「谁、什么时候确认」。

克隆（H06-a）：`Registry::clone_context` **已带分区键**（`snapshot_cookies_with_partitions`，源码 `registry.rs:209-229` 已实现），本轮只补：API 方法 `netctx.clone` + 「克隆后分区隔离不削弱」的专项测试（N-A4 + N-A1/N-A2 回归）。

事件日志（H06-c）：`NetworkContext::export_log` 已存在（`context.rs:365`）；补 API 方法 `netctx.events` 与导出落盘（JSON Lines，N-A4）；N-A6（AI 默认新上下文）既有口径不动。

### 5.8 KB schema 冲突与 migrate 钩子（H07，D-36）

```rust
// crates/zl-kb/src/error.rs
pub enum KbError {
    // …既有变体不动…
    /// 同名 schema 版本冲突（D-36）：拒绝写入，附差异摘要与迁移指引。
    SchemaConflict { schema: String, stored: u16, incoming: u16, diff: String },
}

// crates/zl-kb/src/schema.rs —— P0 只落签名与注册位（H07-b 才实现执行）
/// 迁移函数：旧版本记录集合 → 新版本记录输入集合。
pub type MigrationFn = fn(&[Record]) -> Result<Vec<RecordInput>, KbError>;
/// 一条迁移路径（由人经 CLI 显式触发，AI/程序不可触发——方法表中无 migrate 方法）。
pub struct Migration { pub schema: String, pub from: u16, pub to: u16, pub run: MigrationFn }

// crates/zl-kb/src/store.rs
impl KnowledgeBase {
    /// 注册迁移路径（幂等；同 (schema,from,to) 重复注册报冲突）。
    pub fn register_migration(&mut self, migration: Migration) -> Result<(), KbError>;
    /// 【H07-b 落执行】按已注册路径迁移；P0 仅签名，返回 E_UNSUPPORTED 类中文错误。
    pub fn migrate(&mut self, schema: &str, from: u16, to: u16) -> Result<MigrationReport, KbError>;
}
```

冲突检测口径：`KnowledgeBase::open` 重建索引时顺手收集「schema 名 → 最新版本」；`insert` 时 `input.schema_version` 与已存版本不同 → `SchemaConflict`，`diff` 含两版 `fields` 集合差（新增/删除/改类型的字段名列表）与固定指引文案「同名 schema 存在版本冲突，请由人执行 zhulong kb migrate <命名空间>」。K-A3 补充测试覆盖**插入 / 更新 / 查询**三条路径的冲突拒绝（查询路径 = 带旧版本 schema 的查询不报错但返回旧版本记录、带冲突版本的写入报错——QA 判定口径见 §7.3 验收映射）。

### 5.9 类图（Mermaid，与架构 §5 对齐并只画 M8 涉及类型）

```mermaid
classDiagram
    direction LR

    class Token {
        +[u8; 32] bytes
        +generate() Result~Token~
        +to_hex() String
        +matches_hex(hex: &str) bool
    }
    class TokenRegistry {
        -entries: Vec~TokenEntry~
        +create(kernel, label, scopes) Result
        +authenticate(hex) Option~TokenEntry~
    }
    class TokenEntry {
        +token: Token
        +principal: PrincipalId
        +scopes: Vec~String~
        +revoked: bool
    }
    class MethodSpec {
        +name: &'static str
        +doc: &'static str
        +scope: &'static str
        +effect: Effect
        +caps: &'static [Capability]
    }
    class ApiRequest {
        +id: Value
        +method: String
        +params: Value
        +token: Option~String~
    }
    class ApiResponse {
        <<enumeration>>
        Ok
        Err
    }
    class LineTransport {
        <<trait>>
        +read_line() Result~String~
        +write_line(line) Result
        +shutdown()
    }
    class StdioLineTransport
    class TcpLineTransport {
        -stream: TcpStream
    }
    class Kernel {
        +register_program_with_grants(name, scopes) Principal
        +create_task(who, spec) Result~TaskId~
        +run_step(who, id) Result~StepReport~
        +decide(id, outcome, by, at) Result
        +semantic_snapshot(id, doc) Option~SemanticSnapshot~
    }
    class JsonRpcServer {
        +handle(line: &str) Option~String~
    }
    class WasmExtractor {
        +load(spec, limits) Result~WasmExtractor~
        +extract(dom_json) Result~String~
        +usage() WasmUsage
    }
    class HostWhitelist {
        <<D-33 首版仅 clock_ms>>
        +define_clock_ms(linker)
        +denied_imports() Vec~String~
    }
    class WasmMeter {
        +ResourceMeter
        +cpu_time() Duration
        +memory_bytes() u64
    }
    class NetworkContextRegistry {
        +clone_context(id, new_name) Result~NetworkContextId~
        +export_context(id) Result~Value~
        +import_context(owner, data) Result~NetworkContextId~
    }
    class NetworkContext {
        +export_json() Value
        +import_json(data) Result
        +export_log() String
    }
    class KnowledgeBase {
        +insert(schema, input) Result~RecordId~
        +register_migration(m) Result
        +migrate(schema, from, to) Result~MigrationReport~
    }
    class Migration {
        +schema: String
        +from: u16
        +to: u16
        +run: MigrationFn
    }
    class ApprovalLog {
        +request(r) ApprovalId
        +decide(id, outcome, by, at) Result
    }
    class ApprovalKind {
        <<enumeration>>
        Submit Purchase Send Delete Navigate UseHumanContext ExportNetworkContext
    }

    TokenRegistry o-- TokenEntry
    TokenEntry o-- Token
    TokenEntry --> Kernel : principal 注册
    LineTransport <|.. StdioLineTransport
    LineTransport <|.. TcpLineTransport
    ApiRequest --> MethodSpec : dispatch 查表
    MethodSpec --> ApprovalLog : effect=Approval 登记
    ApprovalKind --> ApprovalLog : 审批种类
    JsonRpcServer --> MethodSpec : tools/list 生成
    WasmExtractor o-- HostWhitelist
    WasmExtractor o-- WasmMeter
    WasmMeter ..> Kernel : usage 折算进 Task
    NetworkContextRegistry o-- NetworkContext
    KnowledgeBase o-- Migration
```

### 5.10 冻结类型与新事件落点（D-18 沿用，C5）

- **冻结不动**：`TimelineKind` 11 变体、三字段 `StepEvent::LayoutDependency` **零 diff**。
- 新事件一律走既有 `Timeline::push(kind, data, t_mono_ns, wall_ms)`，在 `data.category` 承载：

| category 值 | 事件内容 | 验收 |
| --- | --- | --- |
| `wasm_denied` | 组件越权导入/调用被拒（组件名、被拒接口名） | E-A2 |
| `wasm_meter` | 组件级超限 trap（fuel / 内存、消耗值） | D-34、E-A3 |
| `wasm_extract` | 提取成功 / 失败摘要（条数、耗时口径、schema 校验结果） | E-A1 |
| `netctx_export` | 上下文导出（上下文 id、审批 id、导出路径） | N-A3 |
| `netctx_import` | 上下文导入（来源文件、新上下文 id） | N-02 |
| `netctx_clone` | 上下文克隆（源 id、新 id、分区键是否随带） | H06-a |

- 令牌事件**不进时间线**（令牌不属于任何 Task，无宿主时间线可挂；N-A3 的人类确认留痕由 `ApprovalLog` 记录承担——`decided_by/decided_at_ms` 满足「谁、什么时候」），令牌认证失败只回 `E_NO_SCOPE`。
- `ApprovalKind` 新增 `ExportNetworkContext` 变体**不在冻结约束内**（D-35 澄清），但须跑 M5 审批流全量回归（T01 验收）。

---

## 6. 程序调用时序图（Mermaid）

### 6.1 ① MCP 客户端 → zhulong-mcp → zl-api dispatch → 审批 → Kernel（H04/E-A6）

```mermaid
sequenceDiagram
    autonumber
    participant M as MCP AI 客户端
    participant S as zhulong-mcp (zl-mcp)
    participant A as zl-api dispatch
    participant T as TokenRegistry
    participant L as ApprovalLog
    participant K as Kernel
    participant H as 人（任务中心）

    Note over S,K: 启动：zhulong-mcp --token <令牌> → 构造 Kernel、
    Note over S,K: 注册 Principal(Program) + Grant（T01/T02 的接线）

    M->>S: {"jsonrpc":"2.0","id":1,"method":"initialize",…}
    S-->>M: result{protocolVersion:"2024-11-05", capabilities:{tools:{}}}
    M->>S: {"method":"tools/list"}
    S->>A: 方法表 → tools 描述
    A-->>S: MethodSpec[]
    S-->>M: result{tools:[task.create, task.step, snapshot.get, …]}

    M->>S: {"method":"tools/call","params":{"name":"task.create","arguments":{…}}}
    S->>A: dispatch(kernel, principal, "task.create", params)
    A->>T: authenticate(启动参数令牌)
    T-->>A: TokenEntry{principal, scopes}
    A->>A: scope 核对 + decide()（M5 矩阵）
    A->>K: create_task(who, spec)
    K-->>A: TaskId(T-17)
    A-->>S: Ok{task_id:"T-17", state:"Queued"}
    S-->>M: result{content:[{type:"text",text:"{\"task_id\":\"T-17\",…}"}]}

    M->>S: tools/call task.step（步内含副作用动作「提交订单」）
    S->>A: dispatch(kernel, principal, "task.step", {task_id:"T-17"})
    A->>K: run_step(...)
    K->>L: request(ApprovalKind::Submit, action="提交订单")
    L-->>K: ApprovalId(A-9)
    K-->>A: Err(E_APPROVAL_REQUIRED, extra{approval_id:"A-9"})
    A-->>S: Err(E_APPROVAL_REQUIRED)
    S-->>M: result{isError:true, text:"动作「提交订单」等待审批，审批编号 A-9"}

    H->>K: 任务中心批准（Kernel::decide(A-9, Approved)）
    L-->>K: ApprovalRecord{decided_by, decided_at_ms}

    M->>S: tools/call task.step（重试）
    S->>A: dispatch(...)
    A->>K: run_step(...) → verify_approval 通过 → 执行动作
    K-->>A: StepReport
    A-->>S: Ok{...}
    S-->>M: result{content:[…]}
```

### 6.2 ② 语义步 → Wasm 提取器 → 白名单 / 计量 → extras（H05/E-A1/A2/A3，D-34）

```mermaid
sequenceDiagram
    autonumber
    participant K as Kernel（语义步）
    participant B as wasm_bridge (zl-kernel)
    participant E as WasmExtractor (zl-wasm)
    participant W as wasmi Store
    participant Ht as HostWhitelist
    participant Q as QuotaGuard
    participant TL as Task 时间线

    Note over K,E: 步前：render_need → elevate（既有 G08 流程不变）

    K->>B: 语义步末：有 ExtractorBinding？→ 执行提取
    B->>B: 组装 dom_json（歧义 C：DOM 序列化 JSON）
    B->>E: extract(dom_json)
    E->>W: 写入线性内存（alloc → 拷入）
    W->>Ht: 组件调用 zhulong_clock_ms()
    Ht-->>W: 内核注入时钟（白名单正例，D-33）
    W->>Ht: 组件尝试调用未注册导入
    Ht-->>W: 拒绝（未注册）
    E->>TL: category="wasm_denied"（组件名 + 被拒接口，E-A2）
    W->>W: 继续执行；fuel 耗尽或内存超限 → trap
    E->>TL: category="wasm_meter"（超限项 + 消耗值；本次提取失败，D-34 组件级）
    Note over K: Task 不必然失败（提取器是可选增强）

    alt 提取成功
        W-->>E: i64 打包返回（(out_ptr << 32) | out_len，D-42）
        E->>E: 读出 records_json（越界检查）
        E->>B: records_json + WasmUsage{fuel 消耗, 内存峰值}
        B->>B: zl-kb validate() 逐条校验（不合规 → 整批拒绝 + wasm_extract 失败事件）
        B->>B: 转 ExtraRecord（Source.extractor="wasm: fare-rules@1.0.0"）
        B-->>K: 并入 SemanticSnapshot.extras（E-A1）
        B->>Q: Task.usage 折算（CPU=thread_cpu_time；内存=fuel 折算+线性内存）
        Q->>Q: checkpoint 判定（步边界，E-A3）
        alt Task 级配额耗尽
            Q-->>K: QuotaExceeded → Task Failed(Quota)（D-34 Task 级，S-A2）
        end
    end
```

---

## 7. 任务列表（5 个任务，依赖无环；顺序即实现顺序）

### 7.1 任务表

| 任务 ID | 任务名 | 批次 | 涉及文件 | 依赖 | 验收判据（引用既有编号） | 预计规模 |
| --- | --- | --- | --- | --- | --- | --- |
| **T01** | 基础设施：entropy + 令牌 + `zl-api` 骨架（含 wasmi 登记与审批变体） | A | 根 `Cargo.toml`（登记三个新 crate）、`zl-platform/src/{quota,win32,stub}.rs`、`zl-principal/src/{token.rs(新),lib.rs,approval.rs,Cargo.toml}`、`zl-api/{Cargo.toml,src/lib.rs,src/envelope.rs,src/errors.rs,src/tokens.rs}`、`zl-api/tests/token_scope.rs`、`crates/zl-api/tests/fixtures/`（如需） | 无 | **H02**：无作用域的调用被拒；令牌 = 32 字节（`zl_platform::entropy`，N5）+ 作用域，映射 `Principal(Program)`；**D-31**：内存态、明文仅显示一次、无落盘；**D-35**：`ApprovalKind::ExportNetworkContext` 落地 + **M5 审批流全量回归零回退**；**C2**：unsafe 仅 `win32.rs` 增量且每处带 `// SAFETY:`；基线 1912 不减（C4） | ~700 行 / 13 文件 |
| **T02** | 方法表宏 + dispatch + 权限接线 | A | `zl-api/src/{methods.rs,dispatch.rs}`、`zl-principal/src/policy.rs`（+`StepTask`）、`zl-kernel/src/kernel.rs`（+`register_program_with_grants`）、`zl-api/tests/{cli_parity.rs,dispatch_approval.rs}` | T01 | **H01/E-A4**：宏防漏标（名称/参数/effect/caps 编译期强制）；`dispatch(kernel, principal, method, params)` 唯一入口；错误码文档随表生成；CLI 命令与 API 等价测试通过；**E-A6**：副作用动作 → `E_APPROVAL_REQUIRED`+`approval_id` → 人裁决后可执行且一次有效；（裁定 **D-40**）`StepTask` 新变体落地后**必须跑 M5 权限矩阵全量回归**零回退 | ~800 行 / 6 文件 |
| **T03** | 本地 API 服务 + MCP 服务 | B | `zl-api/src/{line.rs,local_server.rs}`、`zhulong/src/{api_cmd.rs(新),main.rs,Cargo.toml}`、`zl-mcp/{Cargo.toml,src/lib.rs,src/jsonrpc.rs,src/tools.rs,src/server.rs,src/main.rs}`、`zl-api/tests/tcp_task_create.rs`、`zl-mcp/tests/{mcp_tools.rs,snapshot_parity.rs}` | T02 | **H03**：stdio JSON Lines + TCP localhost 两模式，经 TCP 调用 `task.create` 成功；`zhulong api --port` 可启动；**D-32**：只绑 `127.0.0.1`（常量 + 断言测试）、无令牌一律 `E_NO_SCOPE`；**H04/Q9**：JSON-RPC 2.0 over stdio，`tools/list` 从方法表生成；**E-A5**：工具清单可枚举、`snapshot` 返回与 API 导出逐字节一致；**C6**：既有 CLI 子命令输出零回退；**C7**：零遥测 | ~1100 行 / 14 文件 |
| **T04** | Wasm 提取器（wasmi）+ 内核桥接 | B | `zl-wasm/{Cargo.toml,src/{lib,host,component,meter}.rs}`、`zl-wasm/tests/{extractor.rs,whitelist.rs,meter.rs}`、`zl-wasm/tests/fixtures/*.wasm`、`zl-kernel/src/{wasm_bridge.rs(新),lib.rs,semantic.rs,Cargo.toml}`、`zl-task/src/task.rs`（`extractor: Option` 默认字段） | T02（可与 T03 并行） | **H05/D-30**：`wasmi = "=0.32.3"` 仅进 `zl-wasm/Cargo.toml`（C1）；`extract(dom_json) -> records_json`；**D-33**：白名单仅只读时钟，E-A2 双向测试（正例成功 + 未注册被拒并写时间线）；**E-A1**：输出并入 `extras` 并标注来源；**E-A3/D-34**：CPU/内存计入 Task（组件级 trap 不必然失败 / Task 级 Failed 沿用 S-A2）；**C2**：`zl-wasm` 自身零 unsafe；**C5**：时间线事件走 `category` | ~900 行 / 14 文件（含夹具字节） |
| **T05** | 网络上下文迁移 + KB schema 冲突 + 集成收尾 | C | `zl-netctx/src/{context.rs,registry.rs,log.rs}`、`zl-netctx/tests/{export_import.rs,clone_partition.rs}`、`zl-kb/src/{error.rs,schema.rs,store.rs}`、`zl-kb/tests/schema_conflict.rs`、`zl-api/src/{methods.rs,dispatch.rs}`（补 netctx 四方法）、`zl-api/tests/netctx_api.rs`、`docs/03-progress.md`（基线登记） | T02、T03、T04 | **H06-a**：克隆带分区键、分区隔离不削弱（N-A4 + N-A1/N-A2 回归）；**H06-b/N-A3/D-35**：导出需人确认（`ExportNetworkContext` 审批留痕）、导出/导入落 `<数据根>/exports/netctx/`；**H06-c/N-A4**：事件日志可导出；N-A6 口径不变；**H07-a/D-36**：同名 schema 版本不同被拒并提示迁移（K-A3 补充测试覆盖插入/更新/查询）、`migrate(schema, from, to)` 钩子签名落地；**C4**：全量基线 ≥1912 且 0 失败；**C1**：`Cargo.lock` `source =` 行数新增仅 wasmi 树（记录盘点值）；M8 完成判定 §8 全项复核 | ~800 行 / 11 文件 |

### 7.2 任务依赖图

```mermaid
graph TD
    T01[T01 基础设施<br/>entropy + 令牌 + zl-api 骨架]
    T02[T02 方法表 + dispatch]
    T03[T03 本地 API 服务 + MCP]
    T04[T04 Wasm 提取器 + 内核桥接]
    T05[T05 网络上下文 + KB 冲突 + 收尾]
    T01 --> T02
    T02 --> T03
    T02 --> T04
    T03 --> T05
    T04 --> T05
```

无环；T03/T04 可并行（T04 只依赖 T02）。批次 A = T01+T02（外部接入的权限地基），批次 B = T03+T04（两条服务/扩展线并行），批次 C = T05（状态迁移与收尾对账）。

### 7.3 验收映射（QA 可独立判定）

| 验收 | QA 判定方式 |
| --- | --- |
| H01 / E-A4 | `cargo test -p zl-api`：`cli_parity.rs` 比对 CLI 动作 ↔ 方法表；宏漏标用负例编译断言（漏 `caps` 字段的登记必须编译失败——以 `#[cfg]` 外的独立测试 crate 或编译失败用例脚本验证） |
| H02 | `token_scope.rs`：无作用域调用 → `E_NO_SCOPE`；令牌注册表无文件写入断言 |
| H03 / D-32 | `tcp_task_create.rs`：TCP 调 `task.create` 成功；绑定地址常量断言；无令牌请求 → `E_NO_SCOPE` |
| H04 / Q9 / E-A5 | `mcp_tools.rs` + `snapshot_parity.rs`：`initialize/tools/list/tools/call` 报文形态断言；`snapshot.get` 两通道输出逐字节相等 |
| H05 / E-A1/A2/A3 / D-33/D-34 | `zl-wasm` 三测试文件 + `zl-kernel` 桥接测试：extras 来源标注、越权拒绝事件、fuel/内存超限 trap、Task 级折算 |
| H06-a/b/c / N-A3/A4 / D-35 | `zl-netctx` 两测试文件 + `netctx_api.rs`：克隆分区键、导出审批流（无审批 → `E_APPROVAL_REQUIRED`，人批准 → 导出成功、二次导出 → `AlreadyExecuted` 拒绝口径）、事件日志 JSONL |
| H07-a / D-36 / K-A3 | `schema_conflict.rs`：插入/更新/查询三路径的冲突拒绝 + 差异摘要文案断言 |
| C1 | `grep -c "source =" Cargo.lock`：基线值 + wasmi 树盘点值（≈17），无其他新增 |
| C2 | `SAFETY` 注释计数：仅 `win32.rs` 增量（+1~2 处，entropy）；其余白名单文件计数不变 |
| C4 | `CARGO_INCREMENTAL=0 cargo test --workspace --offline` 全部 `test result:` 求和 ≥1912 / 0 失败 |
| C5 | 冻结文件 diff 为空；`category` 值回归测试 |
| C6 | 既有 CLI 测试全绿；`main.rs` 老命令解析路径 diff 审查 |

---

## 8. 依赖包列表（C1 判定口径）

**自研 crate 之外，M8 引入的第三方依赖只有 wasmi 依赖树**（其余 crate 仍零第三方）。wasmi 0.32.3 的 normal 依赖闭包（版本要求为 crates.io 实测；最终锁定版本以 `cargo tree` 为准并记录）：

| 包 | 版本要求 | 预计锁定 | 引入路径 | 说明 |
| --- | --- | --- | --- | --- |
| `wasmi` | **`=0.32.3`** | 0.32.3 | `zl-wasm` 直接依赖 | 唯一直接依赖；MSRV 1.77 |
| `wasmi_core` | `^0.32.3` | 0.32.3 | wasmi | no-default-features |
| `wasmi_collections` | `^0.32.3` | 0.32.3 | wasmi | no-default-features |
| `wasmparser-nostd` | `^0.100.2` | 0.100.2 | wasmi | no-default-features |
| `spin` | `^0.9` | 0.9.8 | wasmi | features: mutex/spin_mutex/rwlock |
| `smallvec` | `^1.13.1` | 1.15.x | wasmi | feature: union |
| `multi-stash` | `^0.2.0` | 0.2.0 | wasmi | 无依赖 |
| `num-traits` | `^0.2.8` | 0.2.19 | wasmi / wasmi_core | no-default-features |
| `num-derive` | `^0.4` | 0.4.2 | wasmi | 无依赖 |
| `arrayvec` | `^0.7.4` | 0.7.9 | wasmi | no-default-features |
| `downcast-rs` | `^1.2` | 1.2.x | wasmi_core | 无依赖 |
| `libm` | `^0.2.8` | 0.2.x | wasmi_core | 无依赖 |
| `paste` | `^1` | 1.0.x | wasmi_core | 无依赖 |
| `ahash` | `^0.8.11` | 0.8.x | wasmi_collections | no-default-features |
| `hashbrown` | `^0.14` | 0.14.5 | wasmi_collections | features: ahash/inline-more |
| `string-interner` | `^0.17` | 0.17.x | wasmi_collections | features: inline-more/backends |
| `indexmap-nostd` | `^0.4.0` | 0.4.0 | wasmparser-nostd | 无依赖 |

合计 **17 个**。wasmi 的 dev-dependencies（`wat/wast/criterion/anyhow/assert_matches`）不参与下游解析，不进 `Cargo.lock`。主理人探针提到的 `libc`：不在上表（0.32.3 的闭包以 `cargo tree` 实测为准；若实测出现即记录并保持解释性——预期来源是 ahash/平台相关分支，**届时以实测清单更新本表**，C1 的判定是「新增行全部落在 wasmi 树内」而非「恰好 17 个」）。

**其余一切 crate：零第三方依赖**。`zl-api/zl-mcp/zl-wasm/zl-principal` 的新增依赖全部是 workspace 内部路径依赖。

---

## 9. 共享知识（跨文件约定，工程师批量写码的唯一依据）

### 9.1 错误分类与签名纪律

- API 层错误码十枚见 §5.1；**禁止**新造 `E_*` 码（不够用先回报主理人）。
- 内核/子系统错误（`KernelError/KbError/RegistryError/ExtractorError`）各自保留既有变体，M8 新增变体全部带**简体中文**文案；`Display` 文案 = 用户可见文案。
- `dispatch` 是错误映射的唯一汇聚点：子系统错误 → `E_KERNEL/E_IO/E_CONFLICT/E_QUOTA` 的映射表写在 `dispatch.rs` 一处。

### 9.2 时间与复现（D-05/D-06 沿用）

- 时间只有一个入口：`Clock::monotonic_ns()`；时间线 `t_mono_ns` 为**绝对单调纳秒**，`wall_ms` 恒 `None`。
- 令牌 `created` 只记 `monotonic_ns`，不记墙钟（D-31 内存态，重启即失，无需跨进程时间语义）。
- `snapshot.get` / `kb.export` 输出**逐字节可复现**（冻结时钟 + `time_ms: null` 口径不变）——E-A5 的逐字节一致依赖这一点。

### 9.3 JSON 字段名与序列化

- JSON 一律 `zl-json`（snake_case 字段名；对象键序 = 插入序，确定性写出）。
- 方法名点分小写（`task.create`）；作用域冒分小写（`task:create`）；MCP 工具名 = API 方法名。
- 信封字段名与 PRD §4.1 样例**逐字段一致**：`id/method/params/token/ok/result/error{code,message}`；`error.extra` 承载 `approval_id` 等补充键。
- Wasm 数据面：输入 `{"doc_id","revision","nodes":[…]}`，输出 `{"records":[{"schema","fields"}]}`。

### 9.4 事件落点（C5/D-18）

- 新事件 category 值见 §5.10 表；`data` 一律对象、首键 `category`。
- 冻结类型零 diff；`ApprovalKind/Capability` 的新变体不在冻结约束内，但各自要跑 M5 回归。

### 9.5 路径规范（D-20 沿用）

- 数据根：`%LOCALAPPDATA%\zhulong`（`ZHULONG_DATA_DIR` 可覆盖；非 Windows `$XDG_DATA_HOME/zhulong`）。
- KB：`<数据根>/kb/<十进制主体 id>/<命名空间>.jsonl`（人 = 0）。
- **M8 新增**：网络上下文导出落 `<数据根>/exports/netctx/<上下文 id>.json`（D-20 的 `exports/<task_id>/` 是任务产物导出布局，两者并存互不干扰）。
- Wasm 夹具：`crates/zl-wasm/tests/fixtures/*.wasm`（预编译字节入库，见 §4.3）。

### 9.6 命名与中文（C3）

- 所有注释、文档、CLI/MCP 输出、错误文案简体中文；类型/方法名英文 snake_case；测试函数名中文（既有口径）。
- `#![forbid(unsafe_code)]` + `#![warn(missing_docs)]` 是每个新 crate 的前两行。

### 9.7 提交与批次纪律

- 每个任务（T01–T05）独立提交、独立可验收（架构 §7.10 批次纪律精神沿用）；提交信息中文、带任务号。
- 每批次结束跑一次全量基线对账（C4 口径），写进 `docs/03-progress.md`。

---

## 10. 护栏与红线（逐条可验）

| # | 红线 | 验证方式 |
| --- | --- | --- |
| R1 | 测试基线**只增不减**：起点 1912 通过 / 0 失败 / 6 忽略 | C4 口径全量求和，每批次对账 |
| R2 | wasmi 依赖树之外，`Cargo.lock` 的 `source =` 行数**零新增**；`wasmi` 字符串只出现在 `crates/zl-wasm/Cargo.toml` | grep + CI 静态护栏（P08） |
| R3 | `unsafe` 白名单不扩大：仅 `win32.rs`（允许 +entropy 增量，每处带 `// SAFETY:`）与 `schannel.rs`（零改动）；`zl-wasm` 自身零 unsafe | SAFETY 计数 + `#![forbid(unsafe_code)]` 编译期保证 |
| R4 | 冻结类型 D-18 **零 diff**（`TimelineKind` 11 变体、三字段 `StepEvent::LayoutDependency`） | 冻结文件 diff 审查 |
| R5 | M0–M7 公开 API 与 CLI 行为零回退；`zhulong` 新增 `api` 子命令与新 bin `zhulong-mcp` 不改既有子命令输出 | C6：既有测试全绿 + `tests/cli_parity.rs` |
| R6 | TCP 只绑 `127.0.0.1`（常量 + 断言测试）、必须令牌、无传输加密、零遥测（D-32/C7） | `line.rs` 常量断言 + 监听地址测试 |
| R7 | 令牌内存态（D-31）：注册表无落盘路径、明文 hex 不缓存 | 代码审查 + `token_scope.rs` |
| R8 | AI/程序**不可触发** KB 迁移（D-36）：方法表无 migrate 方法；迁移执行（H07-b）只经 CLI 由人触发 | 方法表审查 + dispatch 测试 |
| R9 | `netctx.export` 必经人确认（N-A3/D-35）：无审批记录时 dispatch 一律 `E_APPROVAL_REQUIRED` | `netctx_api.rs` |
| R10 | 全部新代码简体中文注释与文案（C3） | 人工审查 |

---

## 11. 待明确事项 → 裁定结果（原 U-01~U-05，已全部裁定为 D-37~D-41，无遗留阻塞项）

> 2026-12-05 主理人逐条裁定；执行口径以下表为准，正文相关章节已同步标注裁定编号。

| 裁定 | 原编号 | 裁定内容 | 影响位置 |
| --- | --- | --- | --- |
| **D-37** | U-01 | **批准** `wasmi = "=0.32.3"` 与其 17 个第三方 crate 依赖树。依据：① 用户已明确批准 M8 引入 wasmi，依赖树是 wasmi 的固有代价；② 0.32 系列经 crates.io 实测仅 0.32.3 未 yanked、MSRV 1.77 < 工具链 1.100 无兼容风险；③ **判定口径**：`Cargo.lock` 的 `source =` 新增行必须**全部落在 wasmi 树内**（§8 盘点表为准），QA 照此验收。依赖树 17 个包多于此前向用户预估的 5–10 个，主理人向用户汇报时如实说明 | §2.2、§8、T04 验收、红线 R2 |
| **D-38** | U-02 | **批准**：本轮不拆分 `win32.rs`，entropy 落地后约 1009 行可接受，M9 再议拆分。**N1 阈值豁免一轮的理由**：拆分属结构性改动，混进 M8 会扩大回归面；M8 在 `win32.rs` 的增量仅 entropy 约 20 行 | §4.4（zl-platform 行）、红线 R3 |
| **D-39** | U-03 | **批准**：TCP P0 逐连接串行服务（单线程 Kernel 不变式优先），并发列 M9。**「串行是 P0 口径」写为显式约束**，防止 QA 误报「多客户端同时连接时串行等待」为缺陷 | §2.3、§5.4 纪律 ④ |
| **D-40** | U-04 | **批准**新增 `Capability::StepTask` 变体；落地后**必须跑 M5 权限矩阵全量回归**并写进 T02 验收 | §5.2、T02 验收 |
| **D-41** | U-05 | **批准**：工程师本机一次性 `rustc --target wasm32-unknown-unknown` 编译产出 `.wasm` 字节入库，**提交信息注明来源与编译命令**保证可复现；不入库 `.rs` 源码之外的构建脚本 | §4.3（fixtures 行）、§9.5 |
| — | 两处定稿确认 | 审批走**异步**（`E_APPROVAL_REQUIRED` + `approval_id` 立即返回、调用方轮询 `approval.list`）与 Wasm ABI（线性内存 + 长度对 + **i64 打包返回**——原「多值返回」定稿经裁定 **D-42** 修订，见修订记录 v1.2；导出 `memory/alloc/extract`，白名单仅 `zhulong_clock_ms`）均按本设计 §5.5/§5.6 定稿执行，无需再批 | §5.5、§5.6 |

### 11.1 对上位文档的回写（本次一并完成）

1. **架构 §3.2**：`zl-wasm` 行文件清单补 `lib.rs`（歧义 B 定稿：以 §7.8 为准）。
2. **架构 §7.8**：表后补一句歧义 E 的语义澄清（H02 依赖 E12 = 补齐 E12 清单中预留未实现的 `entropy` 项）。
3. 两处回写均为最小增量改动，不动其他内容。
