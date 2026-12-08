# 烛龙 M6B「真实 JS 引擎接入」增量架构设计与任务分解

| 项目 | 内容 |
| --- | --- |
| 文档版本 | v1.0（2026-12-07） |
| 作者 | 高见远（架构师） |
| 文档性质 | **增量设计**。唯一需求真相源：`docs/14-m6b-prd.md`（272 行）。本文**不重写**任何历史文档，只按 PRD §1.2 登记覆盖与追记。 |
| 上游 | `docs/14-m6b-prd.md`、`docs/02-architecture.md` §2.9/§3.2/§7.6、`docs/09-m6-design.md`、`docs/08-m6-prd.md`、`docs/12-m8-prd.md`/`docs/13-m8-design.md`（D-30~D-42） |
| 代码基线 | HEAD `b7c1d22`，Rust 1.100.0 stable；全量 2123 通过 / 0 失败 / 6 忽略；`Cargo.lock` 41 行 `source =`，全部在 `WASMI_CLOSURE`；unsafe 白名单仅 `win32.rs`(25)/`schannel.rs`(14) |
| 裁定编号 | 历史最高 **D-42**（M8）；本文新增裁定自 **D-43** 起编号 |
| 语言 | 简体中文（文档、注释、CLI 输出一律简体中文） |

> **约定**：本文出现的「必须 / 应当 / 可以」对应 PRD 的「强制 / 目标 / 可选」。凡引用代码或 crates.io 事实处均标注来源；没有实测依据的性能数字一律不写。历史裁定原文保留，本文只登记「谁取代了谁」。

---

## 1. 用户裁定落地与历史追记

### 1.1 三条最高优先级裁定

| 编号 | 裁定 | 本文落地位置 |
| --- | --- | --- |
| U-M6B-1 | 引擎 = Boa 0.22 纯 Rust；逐项批准 `boa_engine = "=0.22.0"` 及全部传递依赖进 `Cargo.lock` | §3.1 特性、§3.2 闭包清单、T01/T02 |
| U-M6B-2 | M6-19 + M6-20 + M6-21 三项一起做，均提为 P0 | §10 任务列表覆盖 10 条 P0 |
| U-M6B-3 | 白名单扩为「wasmi 闭包 ∪ boa 闭包」双闭包，不放宽为任意放行 | §3.8、D-45、T01 |

### 1.2 PRD §1.2 十九项覆盖关系的追记方式

本文按 PRD §1.2 第 1–19 行逐项**承认覆盖**，采用统一追记格式，不回写旧文档：

- 追记表登记在 `docs/15-m6b-design.md` §1.3（本节），列「旧文位置 / 历史原文要点 / 本轮取代值 / 依据」四列，与 PRD §1.2 一一对应。
- 历史原文（含 `08-m6-prd.md` C-01~C-04、`09-m6-design.md` C-01、架构 §7.6 F06/F12/F15 的旧措辞）**一律不动**；收尾时由主理人按惯例在各旧文档追加一行指针「本项已被 `docs/15-m6b-design.md` §1.3 取代」。

### 1.3 覆盖追记表（19 项，与 PRD §1.2 对齐）

| # | 旧文位置 | 历史要点 | 本轮取代 | 依据 |
| --- | --- | --- | --- | --- |
| 1 | `08-m6-prd.md` §1.2 | 引擎延后，Boa 仅候选 | Boa 0.22 已定并落地适配器 | U-M6B-1 |
| 2 | `08-m6-prd.md` M6-19 | P2、待批准、三选一 | P0、Boa 0.22 已批准 | U-M6B-1+2 |
| 3 | `08-m6-prd.md` M6-20 | P2 延后 | P0 内联脚本自动执行；诚实口径继续有效 | U-M6B-2 |
| 4 | `08-m6-prd.md` M6-21 | P2 延后、不预设数字 | P0 冒烟+基线，不预设数字 | U-M6B-2 |
| 5 | `08-m6-prd.md` C-01 | 引擎延后 | 保留原文，本轮新建 `zl-js-boa` | U-M6B-1 |
| 6 | `08-m6-prd.md` C-02 | Boa 推荐不作开工依据 | 以用户批准为开工依据 | U-M6B-1 |
| 7 | `08-m6-prd.md` C-04 | `--engine` 只能 `stub\|fake` | 扩为 `stub\|fake\|boa` | U-M6B-1 |
| 8 | `08-m6-prd.md` Q1 | 不选型 | Q1 关闭 | U-M6B-1 |
| 9 | `08-m6-prd.md` §5/§8/§9 | 零第三方依赖 | 先 D-37 wasmi 单闭包，本轮双闭包 | U-M6B-3 |
| 10 | `08-m6-prd.md` §9 | 完成判定中 Q1 未定 | 按 PRD §10 判定 | U-M6B-1 |
| 11 | `01-prd.md` §11 Q1 | 团队推荐 Boa，覆盖未核实 | 推荐转批准；未核实作为 R-3/R-4 风险保留 | U-M6B-1 |
| 12 | `01-prd.md` §7.2 | 「页面脚本可运行」随引擎拆分 | 有限 v1 范围内恢复为判据 | U-M6B-2 |
| 13 | `00-overview.md` 第 54 行 | 团队推荐集成 Boa | 转为用户批准执行项 | U-M6B-1 |
| 14 | `00-overview.md` 第 56 行 | 逐项批准 boa/wasmi | wasmi 已批（D-37），boa 本轮批 | U-M6B-1 |
| 15 | `02-architecture.md` §7.6 F06/F12/F15、§3.2 | F06 需批准、F12 `boa\|fake` | 解除延后，命名/文件清单沿用 | U-M6B-1+2 |
| 16 | `09-m6-design.md` C-01 | 「本设计不建 `zl-js-boa`」 | **只留追记、不改原文**：本轮新建，见本节 | U-M6B-1 |
| 17 | `03-progress.md` 第 246 行 | 须批准后才开工 | 已拍板、已批准 | U-M6B-1 |
| 18 | `03-progress.md` 第 79 行 | 引擎本体未接 | 历史事实保留；结项后由主理人另记指针 | U-M6B-2 |
| 19 | `12-m8-prd.md` C1 | wasmi 是唯一获批依赖 | 扩为 wasmi + boa 两枚闭包 | U-M6B-3 |

> **C-01 专项追记（PRD §12 第 3 条点名）**：`docs/09-m6-design.md` §2.2 第 69 行的 C-01 原文「**引擎延后**：Boa 仅为未来候选……本设计不建 `zl-js-boa`」在历史语境下成立（当时用户裁定为「先搭骨架」）。本轮 U-M6B-1 取代该裁定，故**新建 `crates/zl-js-boa/`**。**不得修改 `09-m6-design.md` 原文**；只在本文 §1.3 第 16 行登记取代关系。

### 1.4 本设计新增裁定汇总（D-43 起）

| 编号 | 裁定主题 | 结论摘要 |
| --- | --- | --- |
| **D-43** | Boa 0.22 特性组合 | `default-features = false`，零额外特性；ICU 核心由 `boa_parser` 无条件引入，不可裁剪 |
| **D-44** | `BOA_CLOSURE` 实测口径 | 以 `cargo tree -p boa_engine --target all` 在 D-43 配置下的 **133 个包名**为显式清单，逐包名抄录，禁用前缀/通配 |
| **D-45** | `deps_allowlist` 计数断言 | 从 `== 41` 改为「`outside_allowlist` 为空 + 双闭包各自命中可解释计数」；假包两条负例保留 |
| **D-46** | 宿主回调桥接 | `thread_local! + Rc<RefCell<dyn HostContext>>` 作用域 + `NativeFunction::from_copy_closure`（Copy 捕获 `HostFn`），**零 unsafe**；`engine()` 返回私有 `EngineFacade` |
| **D-47** | GC 根与句柄 | 隐藏全局根数组 `__ZL_ROOTS` + Rust 侧 `HandleTable`；`unwrap` 读 Rust 表，不依赖 `kept_alive`（`pub(crate)`） |
| **D-48** | 脚本收集公开接口 | `zl_html::script_sources(&Dom) -> Vec<ScriptSource>`，沿用架构 §3.2 的 `script_sources` 命名 |
| **D-49** | 单段失败边界 | 单段脚本失败只写时间线，**不**升级 `Task::Failed`；只有墙钟/配额超限仍走既有 `Failed(Quota)` |
| **D-50** | 端到端夹具层级 | M6-20-b④ 的「可见差异」夹具落在 `zl-kernel` 集成层（内核 Document → revision → PNG）；CLI 通路另由 `zhulong` 集成测试覆盖 |
| **D-51** | CLI 与未知值 | `--engine` 扩为 `stub\|fake\|boa`；既有负例测试改用 `--engine nope`，只改该测试文件 |
| **D-52** | 产物文件名 | `docs/m6b-compat-smoke.md`、`docs/m6b-timing-baseline.md`、`examples/js_smoke.html` |
| **D-53** | `set_interrupt` | Boa 0.22 安全 API 无循环边界钩子，**保持默认空实现**；终止仍靠 Job Object + 墙钟 |

---

## 2. 实现方案（难点与技术选型）

### 2.1 总体判断：这是「接线 + 新适配器」，不是重写

PRD §12 已明确，且代码实证支持：

| 既有能力 | 位置 | 本轮动作 |
| --- | --- | --- |
| `ScriptEngine` trait（9 方法）+ `HostFn`/`HostContext`/`EngineFactory` | `crates/zl-js/src/{engine,value}.rs` | **零改动**，仅新增实现 |
| 13 字节帧 + `MessageKind::ScriptEval`(=3) + 结果信封 | `crates/zl-ipc/src/{frame,msg,endpoint}.rs` | 零改动，复用 |
| `ScriptSession`/`ScriptDispatcher`/`push_script_timeline` | `crates/zl-kernel/src/script_host.rs` | 仅补 `DomSet` 处理分支与时间线事件，公开签名不变 |
| `<script>` raw text 解析 + 属性保留 | `crates/zl-html/src/{tokenizer,lib}.rs` | 只**新增只读收集模块** `scripts.rs` |
| Job Object + 墙钟终止 | `crates/zl-kernel/src/script_host.rs`、`crates/zl-platform` | 零改动 |
| 桩诚实拒绝 | `crates/zl-js/src/stub.rs` | 零改动，作为双引擎对照负例 |

**架构模式**：端口-适配器（Hexagonal）。`zl-js` 是端口，桩/替身/Boa 是三个适配器；绑定层 `zl-webapi` 只认端口类型；进程边界用既有 IPC。这直接满足 US-M6B-1（换引擎只改工厂与启动参数）。

### 2.2 难点清单与对策

| # | 难点 | 对策 | 裁定 |
| --- | --- | --- | --- |
| N1 | Boa 特性面与依赖闭包规模 | 实测 `cargo info`/`cargo tree`，按包名显式列白名单 | D-43/D-44 |
| N2 | `HostFn` 函数指针 ↔ Boa 原生函数签名不同，且 `Context` 非 `Send` | `from_copy_closure` + thread_local 宿主上下文作用域；全安全 Rust | D-46 |
| N3 | `JsObject` 是 GC 指针，Rust `HashMap` 持有不构成 GC 根 | 隐藏全局根数组 + 句柄表 | D-47 |
| N4 | `Value` 与 `JsValue` 双向转换，不支持类型不得静默丢失 | 显式映射表 + 中文 `JsError` | §3.5 |
| N5 | 页面脚本收集与执行顺序、属性语义 | 只读收集 + 单一编排器按文档顺序发送 | D-48/§3.6 |
| N6 | 既有负例与硬编码断言与新 CLI 冲突 | 最小改动（换未知值、改断言式） | D-45/D-51 |
| N7 | 单段失败是否升级 Task 失败 | 失败隔离，只有外部配额机制失败 | D-49 |

### 2.3 为什么不用其它方案（否决记录）

| 方案 | 否决理由 |
| --- | --- |
| 把 `JsValue`/`JsObject` 放进 `ScriptEngine` 签名 | 违反 C2（公开接口零 diff）与架构 §2.9；换引擎要重写绑定层 |
| `unsafe` 把 `!Send` 的 `Context` 包成 `Send` | 违反 C1；架构 §2.9 明确「得不偿失」 |
| `NativeFunction::from_closure`（非 Copy 捕获） | 该 API 为 `unsafe fn`，需在本 crate 写 `unsafe`；违反 C1。且 `Rc<RefCell<T>>` 不实现 `Trace`，无法走 `from_copy_closure_with_captures`（实测 `boa_gc` 0.22 仅对 `Rc<str>` 等实现 `Trace`） |
| 直接用 `Context::kept_alive` 做根 | 该字段是 `pub(crate)`（`boa_engine` 0.22 `src/context/mod.rs:108`），外部不可访问 |
| 开 `intl`/`temporal`/`float16` 特性换兼容 | 五类夹具与 Promise 微任务不依赖这些；开特性会多拉 16 个包（含 `temporal_rs`/`icu_calendar`/`timezone_provider`），与 D-43 目标冲突 |
| `--engine boa` 负例测试直接删除 | 降低负例强度，违反 M6-19-c⑤；改为 `--engine nope` |

---

## 3. 关键技术设计

### 3.1 Boa 0.22 特性裁剪（Q-M6B-2 的实测依据）

**实测来源**：`cargo info boa_engine@0.22.0`（本机在线成功）、`cargo generate-lockfile` + `cargo tree -p boa_engine --target all`（临时探针 crate，为本轮分析在仓库外 `/tmp/boa_probe` 建立，**未改动本仓库任何文件**）。

`cargo info` 给出的特性面（原文摘录）：

```text
version: 0.22.0
license: Unlicense OR MIT
rust-version: 1.91.0
features:
 +default          = [float16, xsum, temporal]
  float16          = [dep:float16]
  temporal         = [dep:icu_calendar, dep:temporal_rs, dep:timezone_provider, timezone_provider/experimental_tzif]
  xsum             = [dep:xsum]
  annex-b          = [boa_ast/annex-b, boa_parser/annex-b]
  deser            = [...]
  intl             = [...]
  intl_bundled     = [intl, dep:boa_icu_provider]
  js               = [...]
  jsvalue-enum     = []
  ...
```

**关键观察**：不存在名为 `eval` 的特性。PRD Q-M6B-2 中「只保留 `eval`/所需语法能力」的措辞是基于旧版本猜测；0.22 的求值器、解析器、内建对象（算术、字符串、数组、`map`/`join`、闭包、Promise）均为**无条件编译**，`float16`/`xsum`/`temporal` 只是数值精度与日期 API 的增量特性。

**默认 vs 关闭的实测差异**（同一探针，仅改 `default-features`）：

| 配置 | `Cargo.lock` `source =` 行数 | 包名数 | 差异包 |
| --- | --- | --- | --- |
| `default-features = false` | 135 | 133 | —（基线） |
| 默认（`+float16,+xsum,+temporal`） | 149 | 147 | 多 16 个：`calendrical_calculations`、`core_maths`、`float16`、`icu_calendar`、`icu_calendar_data`、`icu_locale_fallback`、`icu_locale_fallback_data`、`ixdtf`、`libm`、`rustc_version`、`semver`、`temporal_rs`、`timezone_provider`、`xsum` 等 |

**仍无法裁掉的 ICU**：即使在 `default-features = false` 下，`boa_parser` **无条件依赖** `icu_properties`（实测 `cargo tree` 中 `boa_parser v0.22.0 → icu_properties v2.3.0`，用于标识符/Unicode 属性判定），连带 `icu_collections`/`icu_normalizer`/`icu_properties_data`/`icu_provider`/`icu_locale_core` 等。架构 §7 风险表「关闭 ICU 特性」的建议在 0.22 上只能裁掉 `temporal` 带的 `icu_calendar` 链，**不能裁掉解析器核心 ICU**。此为实现现实，如实登记，不作为验收失败项。

**最终 `Cargo.toml` 决定（D-43）**：

```toml
# crates/zl-js-boa/Cargo.toml（新增）
[package]
name = "zl-js-boa"
description = "烛龙 Boa 0.22 真实 JS 引擎适配器（零 unsafe）"
version.workspace = true
edition.workspace = true
license.workspace = true

[dependencies]
zl-js.workspace = true
# 用户逐项批准（U-M6B-1）；关闭默认特性以裁掉 temporal/float16/xsum 共 16 包（D-43）。
# 注意：boa_parser 无条件依赖 icu_properties，ICU 核心无法裁剪。
boa_engine = { version = "=0.22.0", default-features = false }

[lints]
workspace = true
```

**版本约束**：`=0.22.0` 精确钉版本（0.x 有破坏性变更）；MSRV 1.91.0 < 本机 1.100.0，满足（R-2）。workspace edition 仍 2021，不因 Boa 仓库自身 edition 2024 而变更（那只影响给 Boa 贡献代码的人，架构 §2.9 已核）。

**运行期取证边界（诚实登记）**：本机探针已完成依赖解析与 `Context::eval(Source::from_bytes(...))` 的 API 编译校验；链接阶段因沙箱 `dlltool.exe` CreateProcess 失败未跑通（属本机 mingw 工具链缺口，仓库既有基线 2123 通过证明真实工具链可用）。因此「`default-features=false` 能否跑通五类夹具」的**运行期证据由 T06 的 `crates/zl-js-boa/tests/smoke.rs` 在真实仓库工具链上给出**。若任一夹具因缺少特性失败，唯一允许的修复是：按失败项启用**最小命名特性**，重跑 `cargo tree -p boa_engine --target all` 并同步扩充 `BOA_CLOSURE`（D-44），不得整体打开 `default`。

### 3.2 `BOA_CLOSURE` 显式清单（D-44）

实测命令（在 D-43 配置下）：

```bash
cargo tree -p boa_engine --target all        # 排除 dev/build 之外的目标差异
cargo generate-lockfile && grep -c '^source = ' Cargo.lock   # 135
cargo tree -p boa_engine --target all --offline \
  | grep -oE '[a-zA-Z0-9_-]+ v[0-9]' | sed -E 's/ v[0-9].*//' | sort -u   # 133 包名
```

**133 个包名（逐包名抄录，禁用前缀/通配，`names.len()` 允许重复）**：

```text
aligned-vec, allocator-api2, arrayvec, async-channel, autocfg, bitflags,
boa_ast, boa_engine, boa_gc, boa_interner, boa_macros, boa_parser, boa_string,
bytemuck, bytemuck_derive, cfg-if, chacha20, concurrent-queue, cow-utils,
cpufeatures, crossbeam-utils, dashmap, deranged, displaydoc, dynify,
dynify-macros, either, equator, equator-macro, equivalent, event-listener,
event-listener-strategy, fast-float2, fastrand, fixedbitset, foldhash,
futures-concurrency, futures-core, futures-io, futures-lite, getrandom,
hashbrown, heck, icu_collections, icu_locale_core, icu_normalizer,
icu_normalizer_data, icu_properties, icu_properties_data, icu_provider,
indexmap, intrusive-collections, itertools, itoa, libc, litemap, lock_api,
memchr, num-bigint, num-conv, num-integer, num-traits, num_enum,
num_enum_derive, num_threads, once_cell, oneshot, parking, parking_lot_core,
pastey, phf, phf_generator, phf_macros, phf_shared, pin-project,
pin-project-internal, pin-project-lite, portable-atomic, potential-utf,
powerfmt, proc-macro-crate, proc-macro2, quote, r-efi, rand, rand_core,
redox_syscall, regress, rustc-hash, rustversion, ryu-js, scopeguard, serde,
serde_core, serde_derive, serde_json, siphasher, small_btree, smallvec,
stable_deref_trait, static_assertions, strum, strum_macros, syn, synstructure,
tag_ptr, tap, thin-vec, thiserror, thiserror-impl, time, time-core,
time-macros, tinystr, toml_datetime, toml_edit, toml_parser, unicode-ident,
utf16_iter, utf8_iter, utf_types, windows-link, winnow, write16, writeable,
yoke, yoke-derive, zerofrom, zerofrom-derive, zerotrie, zerovec,
zerovec-derive, zmij
```

**与 `WASMI_CLOSURE` 的交集（18 个包名）**：`arrayvec`、`autocfg`、`cfg-if`、`getrandom`、`hashbrown`、`libc`、`num-traits`、`once_cell`、`proc-macro2`、`quote`、`r-efi`、`rustversion`、`serde`、`serde_core`、`serde_derive`、`smallvec`、`syn`、`unicode-ident`。交集只影响「分闭包可解释计数」，不影响 `outside_allowlist` 判定（并集去重即可）。

> 工程实施时须在真实 workspace 加入 `zl-js-boa` 后**重新实测** `cargo tree -p boa_engine --target all` 与 `cargo tree -p wasmi --target all`，核对本清单；如因 workspace 版本统一（如 `hashbrown` 合并版本）导致条目数变化，**以真实实测为准**并在 `docs/m6b-compat-smoke.md` 记录命令与输出。

### 3.3 宿主回调桥接（关键难点，D-46）

#### 3.3.1 问题精确表述

- `HostFn`（`crates/zl-js/src/engine.rs:14`）：
  `fn(&mut dyn HostContext, this: ObjectHandle, args: &[Value]) -> Result<Value, JsError>` —— **普通函数指针**，无捕获状态。
- Boa 0.22 原生函数（`boa_engine/src/native_function/mod.rs:41`）：
  `type NativeFunctionPointer = fn(&JsValue, &[JsValue], &mut Context) -> JsResult<JsValue>`。
- `HostContext` 需要 `engine() -> &mut dyn ScriptEngine` 与 `host_request(kind, params) -> Result<Json, IpcError>`。
- `Context` 非 `Send`（架构 §2.9）；`eval` 期间 `&mut self` 已被占用，**不能再构造第二个 `&mut BoaEngine`**，否则别名冲突。

#### 3.3.2 零 unsafe 方案

三层结构：

```
(zhulong-script 主线程)
  OwnedHostContext { endpoint: Endpoint, conn: ConnId, facade: EngineFacade }
        │  Rc<RefCell<dyn HostContext>>
        ▼
thread_local! HOST_CTX: RefCell<Option<Rc<RefCell<dyn HostContext>>>>
        │  NativeFunction::from_copy_closure(move |this,args,ctx| invoke(host_fn,...))
        ▼
HostFn(ctx: &mut dyn HostContext, this: ObjectHandle, args: &[Value])
```

1. **宿主侧拥有上下文**：`zl-scripthost` 在调用 `engine.eval()` 前，用 `Endpoint::clone_handle()` 与 `conn` 构造一个 **自有** `OwnedHostContext`（`'static`，不借用引擎）。`HostContext::host_request` 沿用 `ScriptHostContext` 的既有映射表（`Host.LayoutQuery`/`Dom.Get`/`Dom.Set`/`Net.Fetch`/`Timer.Now` → `MessageKind`，超时 2 秒）。
2. **thread_local 作用域**：`zl-js-boa` 暴露
   `pub fn host_scope(ctx: Rc<RefCell<dyn HostContext>>, f: impl FnOnce())`（RAII  guard 在退出时清空槽位）。因 `Context` 与脚本进程都绑定同一线程（架构 §2.9），thread_local 既满足生命周期又无需 `Send`，**不使用任何 unsafe**。
3. **`define_class` 注册原生方法**：对每个 `(&str, HostFn)`，用
   `NativeFunction::from_copy_closure(move |this, args, context| host_bridge::invoke(host_fn, this, args, context))`。
   `host_fn` 是 `fn` 指针（`Copy + 'static`），闭包满足 `F: Fn + Copy + 'static`；`from_copy_closure` 是**安全函数**（其内部 `unsafe` 属于 Boa crate，不计入本 crate 的 C1 统计，`crates/zl-js-boa/src/*.rs` 中 `unsafe` 出现 0 次）。
4. **`EngineFacade`**：`HostContext::engine()` 返回私有 `EngineFacade`，它持有与 `BoaEngine` **共享**的 `Rc<RefCell<HandleTable>>`：
   - `unwrap(&self, h)` 读 Rust 句柄表（只读，无别名冲突）→ 满足 `zl-webapi::registry::dispatch` 在 `Needs::Layout` 分支的 `ctx.engine().unwrap(this)` 用法；
   - `eval/call/define_*/get_property` 返回 `JsError::new(JsErrorKind::Internal, "脚本回调期间不支持该引擎操作")`；`run_microtasks` 为空操作。
   - **边界登记**：v1 绑定不调用回调内 `eval`/`call`（已核对 `zl-webapi` 现有 handler 只用 `engine().unwrap()` 与 `host_request`）；若未来需要递归求值须新裁定。

#### 3.3.3 生命周期、借用冲突规避与失败路径

| 主题 | 设计 |
| --- | --- |
| 生命周期 | `OwnedHostContext` 由 `zl-scripthost` 的函数栈持有；`Rc` 克隆进 thread_local 仅覆盖一次 `eval`；`guard` 下拉清空槽位，避免跨回合悬挂 |
| 借用冲突 ① | 不构造第二个 `&mut BoaEngine`；`invoke` 只借用 thread_local 的 `&mut dyn HostContext` |
| 借用冲突 ② | `EngineFacade::unwrap` 用 `RefCell::borrow()`（读），与 `wrap` 的 `borrow_mut()` 不重叠；`invoke` 内在调用 `HostFn` 前完成 `this`/`args` 转换并释放表借用 |
| 借用冲突 ③ | 单个 `HostFn` 内若再次触发脚本回调（重入），thread_local `RefCell` 会 `borrow_mut` 冲突 → 统一转中文错误「宿主回调重入暂不支持」，不 panic（用 `try_borrow_mut()`） |
| 失败路径 | 槽位为空 → 中文 `JsError(Internal)`；`HostFn` 返回 `Err(JsError)` → 映射为 Boa `JsNativeError::custom().with_message(中文)`；值转换失败 → `JsErrorKind::Type` 中文错误；IPC 超时 → 由 `host_request` 原样返回 `IpcError` |
| 错误文案 | 全部简体中文，不裸写 `JsErrorKind`/`UnsupportedByStub`（复用 `JsErrorKind::label()` 与 `JsError::Display`） |

### 3.4 句柄与 GC 根（D-47）

```rust
// zl-js-boa/src/handles.rs（新增）
struct HandleTable {
    next: u64,                              // 从 1 起，0 保留为「无对象」
    objects: BTreeMap<u64, JsObject>,       // handle -> GC 对象（用于 get_property/call）
    natives: BTreeMap<u64, u64>,            // handle -> native:u64（用于 unwrap）
    by_native: BTreeMap<u64, u64>,          // native -> handle（wrap 幂等）
}
```

- **`wrap(class, native)`**：查 `by_native`，命中则直接返回既有 `ObjectHandle`（幂等）；否则用 `JsObject::from_proto_and_data(proto, payload)` 构造对象，`payload` 内只存 `native: u64` 的副本与 `class` 编号；分配 handle，写三张表，把 `JsObject` 推入隐藏全局根数组 `__ZL_ROOTS`，返回 `ObjectHandle`。
- **`unwrap(handle)`**：只查 `natives`（`&self` 方法，符合 trait），命中返回 `Some(native)`；未命中返回 `None`。**往返断言**：`wrap(c, 0x5A5A) → h`，`unwrap(h) == Some(0x5A5A)`，`wrap(c, 0x5A5A) == h`（幂等）。
- **GC 根**：`Context::kept_alive` 是 `pub(crate)`（实测），不可外部访问。改用 `context.global_object()` 上挂一个隐藏数组 `__ZL_ROOTS`，每个受管 `JsObject` 至少被该数组强引用；`JsObject` 实现 `Trace`/`Eq`（实测 `boa_engine` 0.22 `object/jsobject.rs:1168` 起），可被 GC 正确追踪。Rust 侧 `BTreeMap` 只是索引，不被当作 GC 根。
- **句柄增长上界（P0 正确语义）**：单回合内句柄**只增不减**，正确性由 `__ZL_ROOTS` 保活保证；回合结束调用 `trim_handles` 的 P1 优化**不进本轮**（M6-19-e 登记延后）。为防指数膨胀，`wrap` 幂等（按 `native` 去重）已消除最常见的重复包装；长脚本回合内存增长是可观测但非正确性问题，写入 `docs/m6b-compat-smoke.md` 的「已知边界」。
- **线程归属**：`HandleTable` 与 `Context` 同线程创建/使用/销毁；不向 trait 加 `Send`（C2）。

### 3.5 值转换（§M6-19-d ④ 支撑）

`zl_js::Value`（`crates/zl-js/src/value.rs`）为 `Undefined | Null | Bool | Int(i64) | Float(f64) | String(String) | Object(ObjectHandle)`。Boa `JsVariant`（`boa_engine/src/value/variant.rs:11`）为 `Null | Undefined | Boolean | String(JsString) | Float64 | Integer32 | BigInt | Object | Symbol`。

| `Value` → `JsValue` | 规则 |
| --- | --- |
| `Undefined`/`Null`/`Bool` | 直译 `JsValue::undefined()/null()/new(bool)` |
| `Int(i64)` | 落在 `i32` 内 → `Integer32`；否则 `Float64(f64)`（>2^53 精度损失在文档注明） |
| `Float(f64)` | `JsValue::new(f64)` |
| `String(String)` | `JsString::from(s.as_str())`（Boa 内部 UTF-16，转换由 Boa 承担） |
| `Object(h)` | 查 `HandleTable`，命中取 `JsObject` → `JsValue`；未命中返回中文 `JsError(Internal)` |

| `JsValue` → `Value` | 规则 |
| --- | --- |
| `undefined`/`null`/`Boolean` | 直译 |
| `Integer32`/`Float64` | 整数值且落在 `i64` → `Int`；其余 → `Float` |
| `String` | `JsString::to_std_string_lossy()` → `String` |
| `Object` 且由 `wrap` 托管 | `Object(ObjectHandle)`（按句柄表反查） |
| `Object` 为宿主类实例 | 用 `Runtime::Object` 的 `native` 属性还原为 `ObjectHandle` |
| **BigInt / Symbol / 其它对象（ArrayBuffer/TypedArray/函数裸对象等）** | **返回中文 `JsError(Type)`：「暂不支持的值类型：大整数/符号/二进制缓冲等，已拒绝而非静默转换」**，绝不静默丢失 |

`JsString` 转换需用 `&mut Context`（内部化），因此 `invoke` 全程持有 `&mut Context`，与 §3.3 方案一致。`run_microtasks` 用 `Context::run_jobs()`（实测 `boa_engine/src/context/mod.rs:499`）实现；Promise 夹具验证顺序；若 0.22 行为与预期不符，登记为不支持而非失败（M6-19-d③）。

### 3.6 页面 `<script>` 接线（M6-20）

#### 3.6.1 收集（`zl-html/src/scripts.rs`，新增，D-48）

```rust
/// 脚本来源类别。
pub enum ScriptKind {
    /// 无 src 的内联脚本。
    Inline,
    /// 带 src 的外部脚本（P0 只识别，不执行）。
    External,
}

/// 一段 `<script>` 的只读快照。
pub struct ScriptSource {
    /// 回链到 DOM 的节点编号。
    pub node: zl_dom::NodeId,
    /// 来源类别。
    pub kind: ScriptKind,
    /// 内联源码（External 时为空串）。
    pub code: String,
    /// 外部地址原值（Inline 时为 None）。
    pub src: Option<String>,
    /// type 属性原值；None 表示默认 JS。
    pub script_type: Option<String>,
    /// 是否带 defer（v1 与内联同义）。
    pub defer: bool,
    /// 是否带 async（v1 明确忽略，留中文事件）。
    pub is_async: bool,
}

/// 按文档顺序收集 `<script>`；不修改 DOM，不执行脚本。
pub fn script_sources(dom: &zl_dom::Dom) -> Vec<ScriptSource>;
```

实现要点（均有单测，M6-20-a②）：
- 遍历 `dom.descendants(dom.document())`，先序即文档顺序；`tokenizer` 已将标签名与属性名转小写（实测 `tokenizer.rs` 的 `lower(...)`），大小写用例天然通过。
- 内联源码取 `zl_html::element_text(dom, node)`（raw text 原样保留）；HTML 注释中的 `<script>` 字面量不产生节点（`Token::Comment(_) => {}`），不会被误收。
- 空脚本保留为条目但在编排阶段跳过并留中文事件（避免「静默丢弃」）。
- `type` 非空且非 JS MIME（白名单：`application/javascript`、`text/javascript`、`module` 之外的字符串按非 JS 处理）→ 编排阶段跳过并留中文原因事件。
- `zl_html::parse`/`parse_document` 签名与 DOM 输出**零变化**（本模块纯只读，`pub use` 新增不触碰既有导出）。

#### 3.6.2 执行编排（新增 `crates/zhulong/src/script_runner.rs`）

**为什么不改 `run_window_or_headless_at` 的签名**：C4/§7 要求未带新选项时行为逐字节一致；保持既有 7 参数函数原样，新增编排入口，由 `main.rs` 仅在 `--engine boa` 或 `--no-js` 出现时调用。

调用链（`zhulong open <target> --engine boa [--headless]`）：

1. `main.rs::parse_args` 解析 `--engine` 与 `--no-js`（`Options` 增 2 字段），`USAGE` 只列已实现选项。
2. `script_runner::run_page_scripts(html, opts)`：
   a. `zl_html::parse_document(html)` → `Dom`；`zl_html::script_sources(&dom)` 取列表。
   b. 建任务与文档：`Kernel::create_task` + `Kernel::attach_document`（沿用 `script_integration.rs` 既有模式）。
   c. 起脚本进程：`Kernel::spawn_script_process(task_id, Command::new("zhulong-script").arg("--engine").arg("boa"), timeout)`；`--no-js` 时**完全跳过此步**。
   d. 逐段：`Endpoint::request(conn, MessageKind::ScriptEval, {"source":..., "name":"<inline#N>", "node":NodeId}, 超时)`。
   e. 时间线：`push_script_timeline(task, "ScriptSegmentStart"/"ScriptSegmentFailed"/"AsyncIgnored"/"ExternalSkipped"/"EmptyScriptSkipped"/"NonJsTypeSkipped", data, mono_ns)` —— 内部走 `Timeline::push(TimelineKind::NetEvent, data, mono_ns, None)`，**冻结类型零 diff**；`data.category` 由 D-18 通道保证存在。
   f. `source` 摘要 = 源码字节数的十进制字符串 + 前 32 字节的十六进制前缀（避免把整段源码写进时间线）。
3. `NodeId` 通过 params 回传；脚本侧如需定位 DOM 节点，由 `document` 全局对象的 `native=(doc, node)` 包装承接（见 §3.6.3）。
4. 单段失败：`request` 返回错误信封 → 只记时间线，**继续下一段**（D-49）；不调用 `fail_task`。
5. `defer` 与无属性同义（都进同一有序列表）；`async` 忽略并在 e 步留 `AsyncIgnored` 中文事件（不静默丢弃）；`src` 外部脚本只留 `ExternalSkipped` 事件（P1 才加载，M6-20-e 登记延后）。
6. 脚本改 DOM 后，窗口按 `Kernel::pump` 下一个周期自然刷新（Q-M6B-7 推荐默认值），**不做强制即时重绘**，避免触碰 GUI 像素基线。

#### 3.6.3 DOM 写入闭环（M6-20-b④ 的必要补全，C2 内修改）

代码实证：`crates/zl-webapi/src/dom.rs:63` 的 `append_child` 当前是 P1 骨架，返回 `UnsupportedByStub`；`crates/zl-kernel/src/script_host.rs:204` 对 `DomGet|DomSet|NetFetch|TimerNow` 返回「本轮只提供骨架，暂不处理」。要满足 M6-20-b④，必须补一条最小闭环，**且不改任何公开签名**：

1. **保持签名不变**，改 `zl_webapi::dom::append_child` 函数体：把 `this` 的 `ObjectHandle` 经 `ctx.engine().unwrap(this)` 得 `native=(doc,node)`，取参数里的节点/标签，调用 `ctx.host_request("Dom.Set", params)`；参数格式 `{"op":"insert","doc":u32,"parent":u32,"tag":String,"text":String}`。
2. **保持 `ScriptDispatcher::on_request` 签名不变**，新增 `MessageKind::DomSet` 分支：解析 `params`，`documents.get_mut(&(task_id.0, doc))` → `doc.dom_mut().alloc(NodeKind::Element(...))` + `append(parent, child)`（`zl-dom` 的 `alloc/append` 各使 `revision` +1，实测 `zl-dom/src/dirty.rs`），写 `category="ScriptDomSet"` 时间线，回 ack `{"ok":true,"node":...}`。失败返回明确中文错误，**不伪造成功**。
3. **安装绑定**：`zl-scripthost` 在构造 Boa 引擎后调用 `define_class("Element", None, &[("appendChild", zl_webapi::dom::append_child)])` 与 `define_class("Document", None, &[("createElement", create_element_host)])`，并用 `define_global("document", Value::Object(wrap(...)))` 注入文档包装；`create_element_host` 是本轮在 `zl-scripthost` 内新增的内部 `HostFn`，只构造节点描述，不直接写 DOM。
4. **端到端夹具层级（D-50）**：`crates/zl-kernel/tests/script_dom_e2e.rs`（新增）用内存传输驱动真实 `Endpoint`/`ScriptDispatcher`，断言 `Document::revision()` 增加且导出 PNG 与无脚本对照**逐字节不同**；CLI 通路另由 `crates/zhulong/tests/js_cli.rs` 断言 `--engine boa --no-js` 不创建脚本进程、产物与无脚本对照逐字节一致。

### 3.7 两处历史冲突的处置

| 冲突 | 文件与行 | 处置 |
| --- | --- | --- |
| `--engine boa` 被拒负例 | `crates/zl-kernel/tests/qa_m6_crash_isolation.rs:276–291` | **只改该测试文件**：`arg("boa")` → `arg("nope")`；注释从「C-04：本轮只有 stub\|fake」改为「未知引擎值必须被拒」；保留 `stderr.contains("stub\|fake")` 与 `stderr.contains("未知引擎")` 两条断言（新错误文案含 `stub\|fake\|boa`，仍包含子串 `stub\|fake`）。负例强度不降低，其余测试零改动 |
| `deps_allowlist` 41 硬断言 | `crates/zl-platform/tests/deps_allowlist.rs:93–100` | 见 §3.8 / D-45 |

### 3.8 依赖护栏改造（D-45）

```rust
const WASMI_CLOSURE: &[&str] = &[ /* 原 40 包名，不动 */ ];
const BOA_CLOSURE: &[&str] = &[ /* §3.2 的 133 包名，逐条抄录 */ ];

fn outside_allowlist(lock: &str) -> Vec<String> {
    sourced_packages(lock)
        .into_iter()
        .filter(|name| !WASMI_CLOSURE.contains(&name.as_str())
                     && !BOA_CLOSURE.contains(&name.as_str()))
        .collect()
}

#[test]
fn 真实依赖锁只含双闭包白名单包() {
    let names = sourced_packages(&lock);
    let wasmi_hits = names.iter().filter(|n| WASMI_CLOSURE.contains(&n.as_str())).count();
    let boa_hits   = names.iter().filter(|n| BOA_CLOSURE.contains(&n.as_str())).count();
    assert!(wasmi_hits >= 41, "wasmi 闭包命中不得少于基线 41 条目：{wasmi_hits}");
    assert!(boa_hits   >= 1,  "boa 闭包必须命中：{boa_hits}");
    assert_eq!(names.len(), wasmi_hits + boa_hits,
               "每一行 source= 必须归入两闭包之一，实测总数 {names.len()}");
    let outside = outside_allowlist(&lock);
    assert!(outside.is_empty(), "白名单外第三方依赖必须拦截：{outside:?}");
}
```

- 关键性质：`assert_eq!(names.len(), wasmi_hits + boa_hits)` **等效于**「outside 为空」，但把总数写成**分闭包可解释**形式；具体总数由实测自然得出（PRD 不预设数字）。
- 假包负例 `白名单外的假包名被拦截` **原样保留**：单独假包 + `wasmi` 真包混合两侧都必须精确报出 `some-unapproved-crate`。
- **禁止**前缀匹配、`starts_with`、`contains("boa")` 等模糊放行；新增包必须人工改 `BOA_CLOSURE` 并经裁定。
- CI：`.github/workflows/cross-platform.yml` 的 `check-deps` 已调用 `cargo test --offline -p zl-platform --test deps_allowlist`（实测第 32 行），**检查入口无需改写**；只更新注释为「双闭包白名单」并确认 Boa 依赖在离线镜像可用（R-1：若拉取失败按镜像/离线 vendoring 流程处理，不改变 U-M6B-1）。

---

## 4. 文件清单（新增 / 修改）

### 4.1 新增文件

| 路径 | 用途 | 追溯 |
| --- | --- | --- |
| `crates/zl-js-boa/Cargo.toml` | 新 crate 清单，`boa_engine = "=0.22.0", default-features = false` | M6-19-a/b、F06 |
| `crates/zl-js-boa/src/lib.rs` | `#![forbid(unsafe_code)]` + 模块导出 + `boa_factory` | M6-19-b① |
| `crates/zl-js-boa/src/engine.rs` | `BoaEngine` 实现 `ScriptEngine` 九方法 + `EngineFacade` + `host_scope` | M6-19-b②⑥、D-46 |
| `crates/zl-js-boa/src/handles.rs` | `HandleTable`、`__ZL_ROOTS` 根管理 | M6-19-b④、D-47 |
| `crates/zl-js-boa/src/convert.rs` | `Value ↔ JsValue` 双向转换与不支持类型中文错误 | M6-19-d② |
| `crates/zl-js-boa/tests/smoke.rs` | 五类夹具 + Promise + `native:u64` 往返 | M6-19-d①④⑤ |
| `crates/zl-html/src/scripts.rs` | `ScriptSource`/`ScriptKind`/`script_sources` + 单测 | M6-20-a、D-48 |
| `crates/zhulong/src/script_runner.rs` | 页面脚本编排、时间线、失败隔离、`--no-js` 分支 | M6-20-b/c/d |
| `crates/zl-kernel/tests/script_dom_e2e.rs` | DOM 写入闭环端到端夹具（revision + PNG 差异） | M6-20-b④、D-50 |
| `crates/zhulong/tests/js_cli.rs` | `--engine boa`/`--no-js` CLI 集成与字节对照 | M6-19-c、M6-20-c |
| `examples/js_smoke.html` | 纯算术 + DOM 读写两段脚本夹具 | M6-21-b、D-52 |
| `docs/m6b-compat-smoke.md` | 兼容性冒烟清单与逐项结果 | M6-21-a、D-52 |
| `docs/m6b-timing-baseline.md` | 耗时基线方法/夹具/实测记录 | M6-21-b、D-52 |
| `docs/15-m6b-design.md` | 本文 | — |

### 4.2 修改文件

| 路径 | 修改内容 | 公开接口 diff |
| --- | --- | --- |
| `Cargo.toml`（根） | `[workspace.dependencies]` 增 `zl-js-boa = { path = "crates/zl-js-boa" }` + 双闭包注释 | 0 |
| `Cargo.lock` | `cargo` 生成，新增 Boa 闭包条目 | 不适用 |
| `crates/zl-scripthost/Cargo.toml` | 增 `zl-js-boa.workspace = true` | 0 |
| `crates/zl-scripthost/src/session.rs` | `engine_factory` 增 `ENGINE_BOA`；`parse_args`/`--help` 文案；构造 `OwnedHostContext` + `host_scope` + 安装绑定 | 0（`run` 与 `engine_factory` 签名不变） |
| `crates/zl-html/src/lib.rs` | `pub mod scripts;` + `pub use scripts::{script_sources, ScriptSource, ScriptKind};` | **新增导出**（既有导出零变化；`parse`/`parse_document` 签名与 DOM 输出零 diff） |
| `crates/zl-webapi/src/dom.rs` | `append_child` 函数体改为经 `host_request("Dom.Set")` 写 DOM | 0（签名不变） |
| `crates/zl-kernel/src/script_host.rs` | `ScriptDispatcher::on_request` 增 `DomSet` 分支 + 中文时间线事件 | 0（`ScriptSession`/`ScriptDispatcher`/`push_script_timeline`/`Kernel` 公开签名均不变） |
| `crates/zhulong/Cargo.toml` | 增 `zl-html`/`zl-js`/`zl-ipc`/`zl-task` 依赖 | 0 |
| `crates/zhulong/src/lib.rs` | `pub mod script_runner;`（仅新增模块导出） | 既有函数签名 0 |
| `crates/zhulong/src/main.rs` | `Options` 增 `engine`/`no_js`；`parse_args`/`USAGE`；`open` 分支调用编排器 | 私有结构体，0 |
| `crates/zl-platform/tests/deps_allowlist.rs` | 增 `BOA_CLOSURE`、双闭包断言 | 测试文件，0 |
| `.github/workflows/cross-platform.yml` | 注释改「双闭包白名单」 | 非代码 |
| `crates/zl-kernel/tests/qa_m6_crash_isolation.rs` | 仅负例值 `boa` → `nope` 与该注释 | 测试文件，0 |

> **公开接口零 diff 的审查方法（C2）**：
> 1. 对 `zl-js`/`zl-webapi`/`zl-kernel` 三 crate，改前/改后各跑一次 `cargo public-api`（若仓库未装该工具，则以 `cargo rustdoc -- --output-format json` 或 `rustdoc JSON` 的公开项清单替代），对比 `pub` 项名称、签名、trait 方法集，diff 必须为空。
> 2. `ScriptEngine` 必须仍是 9 方法、无 `Send`；`HostFn` 签名逐字不变；`EngineFactory` 仍是 `fn() -> Box<dyn ScriptEngine>`。
> 3. QA 自造最小 `ScriptEngine` 实现注入工厂（`crates/zl-js/tests/qa_m6_stub_honesty.rs:200+` 已有先例），编译通过即证明 trait 未漂移。
> 4. `zl-html`/`zhulong` 只做**新增导出/模块**；对既有导出做「旧清单是子集」断言，不要求整体相等。

---

## 5. 数据结构与接口（类图）

```mermaid
classDiagram
    class Value {
        <<enumeration>>
        Undefined
        Null
        Bool
        Int
        Float
        String
        Object
    }
    class ObjectHandle {
        +u64 value
    }
    class JsError {
        +JsErrorKind kind
        +String message
    }
    class ScriptEngine {
        <<trait>>
        +eval(source, name) Value
        +call(function, this, args) Value
        +define_global(name, value) void
        +define_class(name, proto, methods) ClassId
        +wrap(class, native) ObjectHandle
        +unwrap(object) u64
        +get_property(object, key) Value
        +run_microtasks() void
        +set_interrupt(check) void
    }
    class HostFn {
        <<function pointer>>
        +invoke(ctx, this, args) Value
    }
    class HostContext {
        <<trait>>
        +engine() ScriptEngine
        +host_request(kind, params) Json
    }
    class BoaEngine {
        -Context context
        -Rc~RefCell~HandleTable~~ handles
        -ClassTable classes
        +new() BoaEngine
        +eval(source, name) Value
        +define_class(name, proto, methods) ClassId
        +wrap(class, native) ObjectHandle
    }
    class EngineFacade {
        -Rc~RefCell~HandleTable~~ handles
        +unwrap(object) u64
    }
    class OwnedHostContext {
        -Endpoint endpoint
        -ConnId conn
        -EngineFacade facade
        +host_request(kind, params) Json
    }
    class HandleTable {
        -u64 next
        -BTreeMap objects
        -BTreeMap natives
        -BTreeMap by_native
        +wrap(native) ObjectHandle
        +unwrap(handle) u64
    }
    class ScriptSource {
        +NodeId node
        +ScriptKind kind
        +String code
        +Option~String~ src
        +Option~String~ script_type
        +bool defer
        +bool is_async
    }
    class ScriptRunner {
        +run_page_scripts(html, opts) ScriptReport
        +collect_and_send(dom, endpoint, conn) void
        +push_timeline(task, category, data) void
    }
    class ScriptSession {
        +Endpoint endpoint
        +ConnId conn
        +JobObject job
        +TaskId task_id
        +terminate() void
    }
    class ScriptDispatcher {
        +TaskId task_id
        +on_request(request) Json
        +layout_query(params) Json
        +dom_set(params) Json
    }

    ScriptEngine <|.. BoaEngine : implements
    ScriptEngine <|.. EngineFacade : implements (read-only)
    ScriptEngine <|.. StubScriptEngine : existing
    ScriptEngine <|.. FakeEngine : existing
    HostContext <|.. OwnedHostContext : implements
    BoaEngine *-- HandleTable : owns shared
    EngineFacade *-- HandleTable : shared index
    BoaEngine ..> HostFn : from_copy_closure
    HostFn ..> HostContext : receives
    Value --> ObjectHandle : variant
    Value --> JsError : Result
    ScriptRunner ..> ScriptSource : collects
    ScriptRunner ..> ScriptSession : sends ScriptEval
    ScriptDispatcher ..> ScriptSession : handles requests
```

---

## 6. 程序调用流（时序图）

### 6.1 启动与五类夹具（M6-19）

```mermaid
sequenceDiagram
    participant CLI as zhulong-script main
    participant SH as ScriptHostHandler
    participant F as engine_factory
    participant BE as BoaEngine
    participant TB as thread_local HOST_CTX
    participant NF as NativeFunction
    participant HF as HostFn
    participant EP as Endpoint IPC

    CLI->>SH: run(--engine boa)
    SH->>F: engine_factory("boa")
    F-->>SH: boa_factory (Box~dyn ScriptEngine~)
    SH->>SH: install_bindings(define_class/define_global)
    SH->>SH: OwnedHostContext(endpoint.clone_handle, conn)
    SH->>TB: host_scope(Rc~RefCell~HostContext)
    SH->>EP: accept_handshake + attach
    loop pump 收到 ScriptEval
        EP-->>SH: on_request(ScriptEval, source, name)
        SH->>BE: eval(source, name)
        BE->>BE: context.eval(Source::from_bytes)
        alt 脚本调用宿主绑定
            BE->>NF: native method(this, args, context)
            NF->>TB: try_borrow_mut HOST_CTX
            NF->>HF: HostFn(ctx, this, values)
            HF->>TB: ctx.engine().unwrap(this)
            HF->>EP: ctx.host_request(Dom.Set, params)
            EP-->>HF: ack Json
            HF-->>NF: Ok(Value)
        end
        BE-->>SH: Value
        SH-->>EP: ok_json(value.to_json)
    end
```

### 6.2 页面脚本收集到执行（M6-20）

```mermaid
sequenceDiagram
    participant Main as zhulong main
    participant SR as ScriptRunner
    participant HTML as zl_html::script_sources
    participant K as Kernel
    participant SS as ScriptSession
    participant SP as zhulong-script (Boa)
    participant TL as Task.timeline

    Main->>Main: parse_args(--engine boa, --no-js?)
    alt --no-js
        Main-->>Main: 不创建脚本进程，按基线渲染
    else --engine boa
        Main->>SR: run_page_scripts(html, opts)
        SR->>HTML: parse_document + script_sources(dom)
        HTML-->>SR: Vec~ScriptSource~ 文档顺序
        SR->>K: create_task + attach_document
        SR->>K: spawn_script_process(--engine boa)
        K-->>SR: ScriptSession(conn)
        loop 每段 ScriptSource
            alt 空脚本/非 JS type/外部 src
                SR->>TL: push(NetEvent, category=中文原因)
            else 内联脚本
                SR->>TL: push(NetEvent, category=ScriptSegmentStart)
                SR->>SS: request(ScriptEval, source摘要, node, name)
                SS->>SP: 13 字节帧
                alt 求值成功
                    SP-->>SR: ok_json(value)
                else 求值失败
                    SP-->>SR: error_json(中文 message)
                    SR->>TL: push(NetEvent, category=ScriptSegmentFailed)
                    Note over SR: 不升级 Failed，继续下一段
                end
            end
            alt is_async
                SR->>TL: push(NetEvent, category=AsyncIgnored)
            end
        end
        SR-->>Main: ScriptReport(段数, 失败数)
    end
```

### 6.3 `wrap → unwrap` 往返与 GC 根

```mermaid
sequenceDiagram
    participant Web as zl_webapi::dom
    participant BE as BoaEngine
    participant HT as HandleTable
    participant G as Context.global_object
    participant JS as 脚本

    Web->>BE: wrap(class=Element, native=(doc<<32)|node)
    BE->>HT: by_native 查重
    alt 已存在
        HT-->>BE: 既有 handle
    else 新建
        BE->>BE: JsObject::from_proto_and_data(proto, native)
        BE->>HT: objects/natives/by_native 写入
        BE->>G: __ZL_ROOTS.push(JsObject)
        HT-->>BE: ObjectHandle(next++)
    end
    BE-->>Web: ObjectHandle
    JS->>BE: 读取 element.id（get_property）
    BE->>HT: objects[handle]
    BE->>BE: JsObject.get("id") -> Value
    JS->>BE: unwrap(handle)
    BE->>HT: natives[handle]
    HT-->>JS: Some(native)
```

---

## 7. PRD §11 八个待确认问题的架构决定

| # | 问题 | 架构决定 | 是否采纳推荐默认 | 依据 |
| --- | --- | --- | --- | --- |
| Q-M6B-1 | 适配器命名与公开函数 | 采用 `zl-js-boa` + `src/{lib,engine,handles,convert}.rs`；收集函数定名 `script_sources`（D-48），`parse`/`parse_document` 零改 | **采纳** | 架构 §3.2/F06 原文有 `script_sources`；命名沿用避免新概念 |
| Q-M6B-2 | Boa 特性开关 | `default-features = false`（D-43）。核实结论：0.22 **无 `eval` 特性**；`float16/xsum/temporal` 非必需；`boa_parser` 无条件 ICU 无法裁掉；运行期证据由 T06 给出 | **采纳并修正事实**：推荐默认方向正确，但「关闭 ICU 特性」在 0.22 只能做到部分（裁 `temporal` 链） | §3.1 实测 |
| Q-M6B-3 | `--no-js` 缺省与交互 | 缺省执行（`--engine boa` 且无 `--no-js`）；`--no-js` 一律不创建脚本进程不发送 `ScriptEval`；stub/fake 语义不被改变 | **采纳** | §3.6.2、D-51 |
| Q-M6B-4 | 既有 `--engine boa` 负例 | 改为 `--engine nope`，只改该测试文件、两条断言保留 | **采纳** | §3.7、D-51 |
| Q-M6B-5 | 41 条目硬断言 | 双闭包显式包名 + `outside_allowlist` 空断言 + 分闭包可解释计数；假包负例保留 | **采纳** | §3.8、D-45 |
| Q-M6B-6 | 单段失败是否 Failed | **不**；只写时间线继续后续段；只有墙钟/配额超限走既有 `Failed(Quota)` | **采纳** | §3.6.2 步骤 4、D-49 |
| Q-M6B-7 | 脚本改 DOM 后刷新时机 | 跟随 `Kernel::pump` 下一周期自然刷新，不强制即时重绘 | **采纳** | §3.6.2 步骤 6 |
| Q-M6B-8 | 耗时基线示例页 | 工程师新增 `examples/js_smoke.html`（纯算术 + DOM 读写两段），QA 独立复核字节数与命令可重跑性 | **采纳** | §9.3、D-52 |

**结论**：八个问题均有可执行的架构决定，**无需用户就方向性问题拍板**。唯一需持续关注的条件触发项是 R-4/R-1：若 T06 运行期证明 `default-features=false` 缺能力，或镜像拉取失败，按 §3.1 末尾与 R-1 流程处理并回报主理人，**不改变 U-M6B-1 选型**。

---

## 8. 硬边界 C1–C6 验收对照

| 边界 | 设计保证 | 验收方法（QA 可独立判定） |
| --- | --- | --- |
| C1 | `zl-js-boa/src/lib.rs` 首行 `#![forbid(unsafe_code)]`；桥接全用安全 API（D-46） | `grep -rn 'unsafe' crates/zl-js-boa/src/` 命中 0；全仓 unsafe 计数仍 `win32.rs` 25 + `schannel.rs` 14；白名单文件不新增 |
| C2 | 不改 `zl-js`/`zl-webapi`/`zl-kernel` 任何公开签名；仅 `DomSet` 分支与函数体 | §4.2 审查方法四条；QA 自造最小实现注入工厂通过 |
| C3 | 双闭包显式包名，禁用前缀/通配 | §3.8；`cargo tree -p wasmi --target all` 与 `-p boa_engine --target all` 实测全表；假包负例精确拦截；CI `check-deps` 通过 |
| C4 | 冻结类型零 diff；未带新选项逐字节一致 | `TimelineKind` 仍 11 变体、`StepEvent::LayoutDependency` 仍三字段；`T-02` 四命令 + `render_regression` 10 页 + `js_cli.rs` 无脚本对照逐字节相等；全量 ≥ 2123/0/6（忽略不增加） |
| C5 | 所有新增文本简体中文；错误不裸写枚举名 | 抽查新增文件；QA 自造非法输入（未知引擎/未知 API/BigInt 值）断言中文 |
| C6 | 仅 10 条 P0；P1 三项登记延后结论，P2 三项明确不做 | §10 任务逐条映射 P0；`docs/m6b-compat-smoke.md` 写明 P1 延后、P2 不在判定内 |

---

## 9. 产物规格

### 9.1 冒烟清单 `docs/m6b-compat-smoke.md`（M6-21-a）

字段（每条一行表格）：`用例编号 | 类别 | 脚本摘要 | --engine boa 期望值 | boa 实测 | --engine stub 期望 | stub 实测 | 结论 | 证据输出路径`。

必含用例（至少）：M6-19-d 五类（算术/字符串/数组 map+join/闭包或递归/宿主回调）+ 一段混合 DOM 读写轻交互脚本 + Promise 微任务顺序（或登记不支持）+ `native:u64` 往返。

**固定声明（逐字写入，不得删改）**：
- 「未复测第三方基准；架构 R3 提及的公开 ADR 数字仅为历史风险提示，不是本轮目标或结论。」
- 「不承诺 Test262 全量通过；不承诺重框架页面流畅。」
- QA 必须使用**自造对抗向量**独立复验，不复用工程师样例（M6-21-a④）。

### 9.2 耗时基线 `docs/m6b-timing-baseline.md`（M6-21-b）

| 字段 | 填写要求 |
| --- | --- |
| 命令原文 | 完整可复制，含 `CARGO_INCREMENTAL=0` 等环境 |
| 构建档位 | debug / release 明确 |
| 平台与 CPU | 型号原文 |
| 预热轮数 / 重复轮数 | 数字 + 取值口径（中位数/均值） |
| 夹具 | `examples/js_smoke.html` 路径、脚本文本节数、是否含 DOM 读写 |
| 实测值 | **执行时填入**；本设计不预设任何数字 |
| 原始证据 | 命令输出落盘路径，QA 可原样重跑 |
| 第三方基准 | 「未复测第三方基准」逐字声明 |

**不设性能通过阈值**；若实测触发 R3 历史提示，按 PRD §9 风险流程处理，不改本轮验收（M6-21-b④）。

### 9.3 夹具 `examples/js_smoke.html`（D-52）

```html
<!-- 字段规格：两段内联脚本，第一段纯算术，第二段含 DOM 读写；不含外部 src。 -->
<script id="smoke-arith">
  // 断言 1+2*3 === 7 与 'ab'.concat('cd') === 'abcd'
</script>
<script id="smoke-dom">
  // createElement + appendChild 插入一个段落，使 Document.revision 增加
</script>
```

字节数、段数由工程师在生成后实测并写入 §9.2 夹具表；QA 独立复核。

---

## 10. 任务列表（有序，12 项）

> 依赖以任务编号表示；优先级 P0 全部为本轮必做。每项「验收判据」均为 QA 可独立判定的事实。

| 编号 | 任务名 | 对应 P0 | 文件（新/改） | 依赖 | 优先级 | 验收判据 |
| --- | --- | --- | --- | --- | --- | --- |
| **T01** | 依赖批准与双闭包护栏 | M6-19-a、M6-21-c⑥ | 改 `Cargo.toml`、`Cargo.lock`、`crates/zl-platform/tests/deps_allowlist.rs`、`.github/workflows/cross-platform.yml` | — | P0 | ① `boa_engine = "=0.22.0"` 只出现在新建 `zl-js-boa/Cargo.toml`；② `BOA_CLOSURE` 为 §3.2 的 133 包名逐条抄录，无前缀/通配；③ `outside_allowlist` 空断言 + 分闭包计数成立；④ 两条假包负例仍精确报包名；⑤ CI `check-deps` 通过 |
| **T02** | `zl-js-boa` crate 骨架与九方法 | M6-19-b①②⑤⑥ | 新 `crates/zl-js-boa/{Cargo.toml,src/lib.rs,src/engine.rs}`；改 `Cargo.toml`（workspace 成员自动纳入） | T01 | P0 | ① 根部 `#![forbid(unsafe_code)]`；② 实现 `ScriptEngine` 全部 9 方法，`set_interrupt` 保持默认空实现；③ `grep -rn 'JsValue\|JsObject\|Context\|boa_gc' crates/zl-js/src crates/zl-webapi/src crates/zl-kernel/src` 命中 0；④ 本 crate `unsafe` 命中 0；⑤ 无 `thread::spawn` 驱动同一引擎 |
| **T03** | 句柄表、GC 根与值转换 | M6-19-b③④、M6-19-d② | 新 `crates/zl-js-boa/src/{handles.rs,convert.rs}` | T02 | P0 | ① `wrap→unwrap` 往返与幂等断言通过；② `__ZL_ROOTS` 对受管对象强引用，长脚本不提前回收；③ BigInt/Symbol/ArrayBuffer 转换返回中文 `JsError(Type)` 且有单测；④ 语法错误 `message` 为简体中文且不裸写枚举名 |
| **T04** | 宿主回调零 unsafe 桥接 | M6-19-d⑤、M6-19-b⑥ | 改 `crates/zl-js-boa/src/{engine.rs,lib.rs}`；改 `crates/zl-scripthost/src/session.rs`、`crates/zl-scripthost/Cargo.toml` | T03 | P0 | ① `HostFn` 经 `define_class` 注册后能被 JS 调用并回传正确 `Value`；② `host_scope` 退出后 thread_local 槽为空；③ 重入/空槽/超时三条失败路径均有中文错误断言；④ 全链路无 `unsafe`；⑤ engine() 仅提供 `unwrap` |
| **T05** | 五类真实 JS 夹具 | M6-19-d①②③④⑤ | 新 `crates/zl-js-boa/tests/smoke.rs` | T04 | P0 | ① 五类各断言**具体返回值**（非「没报错」）；② Promise 微任务顺序验证或登记不支持；③ 同夹具 `--engine stub` 必得 `UnsupportedByStub`；④ 测试文本无「桩通过=JS 能跑」表述 |
| **T06** | 工厂、CLI 引擎选择与负例修正 | M6-19-c①③⑤ | 改 `crates/zl-scripthost/src/session.rs`、`crates/zl-kernel/tests/qa_m6_crash_isolation.rs` | T02 | P0 | ① `--engine` 接受 `stub\|fake\|boa`；② 既有 stub/fake 测试逐条通过、行为不变；③ `--engine nope` 返回中文错误且非零退出、`stderr` 含 `stub\|fake` 与 `未知引擎`；④ 其余测试零改动 |
| **T07** | `<script>` 只读收集 | M6-20-a①②③④ | 新 `crates/zl-html/src/scripts.rs`；改 `crates/zl-html/src/lib.rs` | — | P0 | ① `script_sources` 按文档顺序返回含 `NodeId/src/type/defer/async` 的列表；② 大小写标签/带属性/注释字面量/空脚本/多脚本顺序数量有单测；③ 非 JS MIME 有跳过语义；④ `parse`/`parse_document` 逐节点相等 |
| **T08** | 脚本编排与时间线 | M6-20-b①②⑤、M6-20-c①②、M6-20-d | 新 `crates/zhulong/src/script_runner.rs`；改 `crates/zhulong/src/{main.rs,lib.rs,Cargo.toml}` | T06、T07 | P0 | ① 每段内联脚本经 `ScriptSession` 发 `ScriptEval`；② 时间线事件走 `Timeline::push(NetEvent, data.category=…)`，冻结类型零 diff；③ `async`/外部 `src`/空脚本/非 JS 类型均有中文事件；④ `--no-js` 不创建脚本进程、产物与无脚本对照逐字节一致；⑤ 未带新选项 CLI 逐字节一致 |
| **T09** | DOM 写入闭环与失败隔离 | M6-20-b③④、M6-21-c① | 改 `crates/zl-webapi/src/dom.rs`、`crates/zl-kernel/src/script_host.rs`；新 `crates/zl-kernel/tests/script_dom_e2e.rs` | T08 | P0 | ① 脚本插入节点后内核 `Document.revision` 增加；② 导出 PNG 与对照逐字节不同；③ 单段抛错不阻断后续段且不 `Failed`；④ 公开签名 diff 为 0 |
| **T10** | 历史冲突与冻结类型守门 | M6-19-c⑤、M6-21-c④⑤ | 改 `crates/zl-platform/tests/deps_allowlist.rs`、`crates/zl-kernel/tests/qa_m6_crash_isolation.rs`（均已计入 T01/T06）；本文 §1.3 追记 | T01、T06 | P0 | ① `09-m6-design.md` 原文未改、本文有 C-01 追记；② `TimelineKind` 11 变体、三字段 `LayoutDependency` 零 diff；③ 新增文件中文抽查通过 |
| **T11** | 冒烟清单与耗时基线产物 | M6-21-a①②③④、M6-21-b①②③ | 新 `examples/js_smoke.html`、`docs/m6b-compat-smoke.md`、`docs/m6b-timing-baseline.md` | T05、T09 | P0 | ① 清单覆盖五类 + 混合 DOM 脚本，boa 全通过、桩全 `UnsupportedByStub`；② 三条固定声明逐字存在；③ 基线含方法/夹具/实测/原始输出且无预设数字；④ QA 自造向量独立复验通过 |
| **T12** | 全量回归与红线结项 | M6-21-c①~⑥、C1–C6 | 无新增文件；汇总上述变更 | T01–T11 | P0 | ① `CARGO_INCREMENTAL=0 cargo test --workspace --offline` ≥ 2123/0/6（忽略不增加）；② C1–C6 六条逐条通过；③ 公开接口 diff 为 0；④ 未带新选项 CLI/PNG 逐字节一致；⑤ QA `ROUTE: NoOne` |

### 10.1 P1 / P2 登记（不进本轮完成判定）

| 编号 | 结论 |
| --- | --- |
| M6-19-e | 延后：`trim_handles` 批量回收与启动耗时纳入后续；本轮 `wrap` 幂等已抑制主要重复增长 |
| M6-20-e | 延后：外部 `src` 本轮只识别留事件；P1 接 `NetworkContext` + 相对 URL |
| M6-21-d | 延后：兼容性矩阵扩展按实际页面反馈排期 |
| M6-20-f / M6-21-e / M6-21-f | P2 明确不做：真实 async、QuickJS-NG 评估、Test262 全量与性能承诺 |

---

## 11. 依赖包清单（Required Packages）

```text
# 新增第三方依赖（仅此一项）
- boa_engine@=0.22.0: 纯 Rust JS 引擎，default-features = false（D-43）

# 传递依赖：由 Cargo 解析，完整 133 包名见 §3.2 BOA_CLOSURE；显式登记、
# 不逐条写入 Cargo.toml，由 deps_allowlist.rs 守门（C3）。

# 既有依赖（不变）
- wasmi@=0.32.3: Wasm 提取器（仅 zl-wasm，D-37）
- 29 个自有 crate：均为 workspace path 依赖
```

---

## 12. 共享知识（工程师必读）

1. **所有 API 响应**沿用既有信封：`ok_json(value)` = `{"ok":true,"value":…}`；`error_json(code, message)` = `{"ok":false,"code":N,"message":中文}`（`zl-ipc/src/msg.rs`）。
2. **`JsError` 文案规则**：`message` 一律简体中文，不裸写 `JsErrorKind`/`UnsupportedByStub`/枚举名；复用 `JsErrorKind::label()` 与 `JsError::Display`。
3. **线程归属**：`BoaEngine`/`Context` 只在 `zhulong-script` 主线程创建、使用、销毁；绝不 `thread::spawn` 并行驱动同一实例；不向 trait 加 `Send`。
4. **中断机制**：`set_interrupt` 保持默认空实现（D-53）；失控终止靠 Job Object CPU 时间 + `ScriptSession` 墙钟 + `TerminateJobObject`。
5. **失败分级**：脚本求值/语法错误 = 时间线事件，不升级 Task；墙钟/配额超限 = `Failed(Quota)` + 进程终止；两者不可混用。
6. **冻结类型**：`TimelineKind` 11 变体、`StepEvent::LayoutDependency{api,doc,node}` 三字段；新事件一律 `NetEvent + data.category`，不新增变体、不改字段。
7. **属性语义**：`defer` 与内联同义；`async` 忽略但留中文事件；外部 `src` 只识别不执行；执行顺序 = 文档顺序。
8. **字节一致基线**：`T-02` 四命令、`render_regression` 10 页、`--engine stub/fake` 全部既有测试；任何差异视为回退。
9. **性能数字**：本轮不预设、不承诺；实测值执行时填。
10. **窗口刷新**：脚本改 DOM 后由 `Kernel::pump` 下一周期自然刷新，不做强制重绘。

---

## 13. 任务依赖图

```mermaid
graph TD
    T01[T01 双闭包护栏] --> T02[T02 zl-js-boa 骨架]
    T02 --> T03[T03 句柄与值转换]
    T03 --> T04[T04 宿主桥接]
    T04 --> T05[T05 五类夹具]
    T02 --> T06[T06 工厂与 CLI]
    T06 --> T08[T08 脚本编排]
    T07[T07 script 收集] --> T08
    T08 --> T09[T09 DOM 写入闭环]
    T01 --> T10[T10 冲突与冻结守门]
    T06 --> T10
    T05 --> T11[T11 冒烟与基线]
    T09 --> T11
    T01 --> T12[T12 全量回归]
    T05 --> T12
    T10 --> T12
    T11 --> T12
    T09 --> T12
```

> 关键路径：T01 → T02 → T03 → T04 → T05 → T11 → T12；T07/T08/T09 可与适配器线并行推进，仅在 T11/T12 汇合。

---

## 14. 未明确事项与假设（Anything UNCLEAR）

| # | 事项 | 处理 |
| --- | --- | --- |
| U1 | `default-features=false` 的运行期 eval 能力 | 已由 API/依赖图论证；**以 T06 五类夹具在真实工具链的运行结果为准**。若失败，按 §3.1 末尾最小特性修复 + 重测闭包的流程，回报主理人，不改选型 |
| U2 | `boa_parser` 无条件 ICU | 实现现实，不可裁；如实写入依赖清单与 `m6b-compat-smoke.md`，不计为验收失败 |
| U3 | `__ZL_ROOTS` 隐藏属性名可能与页面脚本冲突 | 采用双下划线前缀 + 仅本适配器写入；页面脚本若主动读写该属性属越界用法，文档登记为已知边界 |
| U4 | `i64` 超出 2^53 转 `f64` 精度损失 | 文档注明；五类夹具不涉及该范围 |
| U5 | 探针链接失败（本机 `dlltool` CreateProcess） | 环境缺口，非 Boa 缺陷；真实仓库基线 2123 通过佐证工具链可用；不写入任何性能数字 |
| U6 | 外部 `src` 真实加载与严格 `defer`/`async` 时点 | P1/P2，明确不在本轮；Q-M6B-6/7 决定已登记 |
| U7 | 耗时基线示例页字节数 | 执行时实测填入，本设计不预设 |

**阻塞点**：无。八个待确认问题全部有架构决定；唯一条件触发项（U1/R-1）按既有风险流程处理，不需要用户就方向性问题重新拍板。

---

> **结语**：本设计严格锁定 M6-19 + M6-20 + M6-21 三项（C6），所有新增裁定自 D-43 起编号，历史原文一字未改。工程师按 §10 的 12 项任务顺序实施；QA 按 §8/§10 判据独立验收。

---

## 15. 追加裁定（2026-12-08）：脚本 DOM 与渲染合流（D-54）

**问题**：M6B 的 `run_page_scripts` 在一棵临时内核 DOM 上执行脚本，拿到段数统计后即销毁；`open` / `render` 再把原文件重新加载一遍。结果是脚本无论写了什么，渲染产物都不变——脚本等于白跑。同时容器节点与脚本来源来自 `parse_document` 的**另一棵树**，与内核 `Document`（`Document::new` → `StyledDocument::load` 的片段解析）节点编号可能错位，插入可能落到别的节点。

**裁定**：

1. 新增 `script_runner::ScriptRun`，把 `report` 与脚本写回后的 `Option<zl_engine::Dom>` 一起返回；`run_page_scripts` 保留为只取统计的兼容入口。
2. 容器节点与脚本来源一律从**内核文档自身的 DOM** 取（`kernel.document(...).styled().dom()`），不另解析一遍——写入与渲染同一棵树、同一套节点编号。
3. `open`（窗口 / 离屏）与 `render` 在 `--engine boa` 且拿到 DOM 时，统一走 `Page::from_dom`；新增 `BrowserShell::from_page` 与 `run_page_or_headless`，不读文件、不改历史栈语义。
4. `stub` 引擎与 `--no-js` 保持原路径：不创建脚本进程，产物逐字节不变。

**验收**：`crates/zhulong/tests/m6b_script_dom_merge.rs` 三条——改 DOM 必变产物、静默脚本逐字节一致、离屏同样生效。全量 2226 / 0 / 6。

**已知边界（P1）**：窗口内导航与刷新仍按文件重载，脚本只在首次加载执行一次；外部 `src` 仍不加载；DOM 只有 `appendChild` 写入，无读取/查询。
