# 烛龙 M6B 引擎兼容性冒烟清单

| 项目 | 内容 |
| --- | --- |
| 文档性质 | M6-21-a 的逐项结果记录；唯一需求真相源为 `docs/14-m6b-prd.md`，技术依据为 `docs/15-m6b-design.md`。 |
| 引擎 | Boa 0.22.0（`boa_engine = "=0.22.0"`，`default-features = false`）。 |
| 夹具源码 | `crates/zl-js-boa/tests/smoke.rs`（10 条测试）、`crates/zl-kernel/tests/script_dom_e2e.rs`、`crates/zhulong/tests/js_cli.rs`。 |
| 原始输出 | `output/m6b-full-test.log`（全工作区 2145 通过 / 0 失败 / 6 忽略）；`output/m6b-boa-tree-names.txt`（依赖闭包实测包名）。 |

## 1. 固定声明

- 未复测第三方基准；架构 R3 提及的公开 ADR 数字仅为历史风险提示，不是本轮目标或结论。
- 不承诺 Test262 全量通过；不承诺重框架页面流畅。
- QA 必须使用**自造对抗向量**独立复验，不复用工程师样例（M6-21-a④）。

## 2. 逐项冒烟表

| 用例编号 | 类别 | 脚本摘要 | --engine boa 期望值 | boa 实测 | --engine stub 期望 | stub 实测 | 结论 | 证据输出路径 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| M6-19-d① | 算术 | `1 + 2 * 3` | `Int(7)` | `Int(7)`，通过 | `UnsupportedByStub` + 中文文案 | `UnsupportedByStub`，通过 | 通过 | `output/m6b-full-test.log` |
| M6-19-d② | 字符串 | `'ab'.concat('cd')` | `String("abcd")` | `String("abcd")`，通过 | `UnsupportedByStub` | `UnsupportedByStub`，通过 | 通过 | `output/m6b-full-test.log` |
| M6-19-d③ | 数组 | `[1,2,3]` 改写下标 1 后 `map(x=>x*2).join('-')` | `String("2-18-6")` | `String("2-18-6")`，通过 | `UnsupportedByStub` | `UnsupportedByStub`，通过 | 通过 | `output/m6b-full-test.log` |
| M6-19-d④ | 函数调用 | 递归 `fact(5)` | `Int(120)` | `Int(120)`，通过 | `UnsupportedByStub` | `UnsupportedByStub`，通过 | 通过 | `output/m6b-full-test.log` |
| M6-19-d⑤ | 宿主回调 | `define_class` 注册 `Probe.read`，回传 `native:u64` | `Int(0x5A5A)` | `Int(0x5A5A)`，通过 | `UnsupportedByStub` | `UnsupportedByStub`，通过 | 通过 | `output/m6b-full-test.log` |
| M6-19-d③ | Promise 微任务 | `Promise.resolve().then(...)` 后 `order.join(',')` | 先 `2`，微任务后 `2,1` | `2` → `2,1`，通过 | `UnsupportedByStub` | `UnsupportedByStub`，通过 | 通过 | `output/m6b-full-test.log` |
| M6-19-b④ | 句柄往返 | `wrap(c,0x5A5A)` → `unwrap` → 再 `wrap` | `Some(0x5A5A)` 且句柄幂等 | 断言通过 | 桩也支持句柄但不执行脚本 | 桩断言通过 | 通过 | `output/m6b-full-test.log` |
| M6-19-d② | 不支持类型 | `1n` / `Symbol('x')` | 中文 `Type` 错误 | 中文 `Type` 错误，通过 | `UnsupportedByStub` | `UnsupportedByStub`，通过 | 通过 | `output/m6b-full-test.log` |
| M6-19-d② | 语法错误 | `let x = ;` | 中文 `Eval` 错误 | 中文 `Eval` 错误，通过 | `UnsupportedByStub` | `UnsupportedByStub`，通过 | 通过 | `output/m6b-full-test.log` |
| M6-20-b④ | 混合 DOM 读写 | `createElement('p')` + `appendChild` → `revision` 增加、PNG 差异 | 修订号增加且 PNG 不同 | 3 条内核集成断言全部通过 | 桩不执行页面脚本 | 未作为引擎通过项 | 通过 | `output/m6b-full-test.log` |
| M6-20-b③ | 失败隔离 | 第一段抛错、第二段纯算术 | 2 段均发送，失败 1 段，CLI 成功 | `已处理 2 段页面脚本（失败 1 段，跳过 0 段）` | 桩不执行页面脚本 | 未作为引擎通过项 | 通过 | `output/m6b-full-test.log` |
| M6-20-c | `--no-js` 对照 | 同一页开/关脚本 | 零脚本进程、PNG 逐字节相同 | CLI 断言通过 | 语义不变 | 语义不变 | 通过 | `output/m6b-full-test.log` |

## 3. 依赖闭包实测

| 项目 | 实测 |
| --- | --- |
| 命令 | `cargo tree -p boa_engine --target all --offline \| grep -oE '[a-zA-Z0-9_-]+ v[0-9]' \| sed -E 's/ v[0-9].*//' \| sort -u` |
| `Cargo.lock` `source =` 行数 | 157 |
| `BOA_CLOSURE` 条目数 | 133（按设计 §3.2 逐包名抄录） |
| 与 `WASMI_CLOSURE` 交集 | 18 个包名 |
| 工作区 `cargo tree -p boa_engine` 实测包名 | 143；多出的 10 个（如 `ahash`/`wasm-bindgen` 链）已全部落在 `WASMI_CLOSURE` 内，属 workspace 特性统一 |
| 拼写修正 | 设计 §3.2 写作 `potential-utf`，真实 crates.io 包名为 `potential_utf`；按 §3.2「以真实实测为准」修正 |
| 假包负例 | `some-unapproved-crate` 两个负例仍精确报包名 |
| `check-deps` 入口 | `cargo test --offline -p zl-platform --test deps_allowlist` 通过 |

## 4. 本机工具链取证边界（如实登记）

架构师的仓库外探针与本仓库首次构建均遇到 Windows GNU 工具链缺口：`raw-dylib` 需要 `dlltool.exe` 调用 `as.exe`，本机没有可用的 GNU 汇编器，报 `CreateProcess`。为完成 T05 运行期取证，在**本机 cargo 注册表缓存**（仓库外）做了两处仅用于取证的替换，并在测试命令加一个 cfg：

1. `windows-link v0.2.1` 的 `link!` 宏由 `kind = "raw-dylib"` 改为普通 `#[link(name = $library)]`；
2. `parking_lot_core v0.9.12` 的 `kernel32.dll` 链接名改为 `kernel32`；
3. 命令前缀 `RUSTFLAGS='--cfg getrandom_backend="windows_legacy"'`，让 `getrandom` 走 `advapi32` 传统后端。

上述三项**均未写入仓库**：`Cargo.toml`、`Cargo.lock`、`src/` 与 CI 配置保持原样；Boa 选型、`default-features = false` 与五类夹具的运行期结果不依赖任何新增特性。具备完整 binutils 的机器可直接用普通 `cargo test --workspace --offline` 复现，无需这些本机替换。

## 5. 已知边界（不进本轮判定）

- 外部 `src` 只识别并留 `ExternalSkipped` 中文事件，不加载（P1）。
- `async` 忽略但留 `AsyncIgnored` 中文事件；严格 `defer` 时点与 `DOMContentLoaded`/`load` 不做（P2）。
- `__ZL_ROOTS` 是适配器私有隐藏全局数组；页面脚本主动读写它属越界用法。
- 句柄单回合只增不减，`trim_handles` 延后（M6-19-e）。
- `i64` 超出 2^53 转 `f64` 时精度可能损失；五类夹具不涉及该范围。
- CLI 路径仍按既有加载器渲染 PNG；DOM 写入闭环的可视差异由内核集成夹具验证（D-50）。
- 测试向量由工程师自造；按固定声明，QA 必须用自造对抗向量独立复验。
