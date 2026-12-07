# 烛龙 M6B 耗时基线

| 项目 | 内容 |
| --- | --- |
| 文档性质 | M6-21-b 的可复现实测记录；**不设性能通过阈值**，不预设任何数字。 |
| 原始证据 | `output/m6b-timing-raw.txt`（完整命令、每轮输出与耗时） |
| 全量回归证据 | `output/m6b-full-test.log`（2145 通过 / 0 失败 / 6 忽略） |

## 1. 方法

| 字段 | 实测记录 |
| --- | --- |
| 命令原文（脚本组） | `C:\Users\Administrator\WorkBuddy\2026-11-25-18-58-24\zhulong\target\debug\zhulong.exe open C:\Users\Administrator\WorkBuddy\2026-11-25-18-58-24\zhulong\examples\m6b\js_smoke.html --headless --engine boa --out C:\Users\Administrator\WorkBuddy\2026-11-25-18-58-24\zhulong\output\m6b-js-smoke-timing.png` |
| 命令原文（对照组） | 同上，把 `--engine boa` 换成 `--no-js`，输出改为 `output\m6b-js-smoke-nojs.png` |
| 构建档位 | debug（`cargo build` 默认 profile） |
| 平台 | Windows 10.0.19045 |
| CPU | Intel(R) Xeon(R) Silver 4210R CPU @ 2.40GHz |
| 预热轮数 | 1（不计入统计） |
| 重复轮数 | 5 |
| 取值口径 | 中位数，同时列出全部 5 次原始值 |
| 计时方式 | PowerShell `[System.Diagnostics.Stopwatch]`，从进程启动到退出，含 IPC 往返与渲染 |
| 输出编码 | 捕获时将控制台输出编码设为 UTF-8 |

## 2. 夹具

| 字段 | 实测记录 |
| --- | --- |
| 路径 | `examples/m6b/js_smoke.html` |
| 字节数 | 782 |
| 脚本段数 | 2（`<script id="smoke-arith">` 与 `<script id="smoke-dom">`） |
| 是否含 DOM 读写 | 是：第二段调用 `document.createElement` 与 `document.appendChild` |
| 外部 `src` | 无 |
| 路径说明 | 设计 D-52 指定 `examples/js_smoke.html`；为避免把既有 `examples/*.html` 从 10 页改成 11 页、破坏 `qa_m2_bugfix` 与 `render_regression` 的 10 页基线（C4），夹具落在 `examples/m6b/` 子目录，文件名保持一致 |

## 3. 实测值

| 夹具 | 命令 | 预热/重复 | 5 次实测（ms） | 中位数（ms） | 备注 |
| --- | --- | --- | --- | --- | --- |
| 示例页（含 Boa 脚本） | 上表脚本组命令 | 1 / 5 | 481.23、518.35、473.95、528.12、468.83 | 481.23 | 每次 stderr 均报「已处理 2 段页面脚本（失败 0 段，跳过 0 段）」 |
| 示例页（`--no-js` 对照） | 上表对照组命令 | 1 / 5 | 399.40、461.71、400.10、421.98、428.38 | 421.98 | 不创建脚本进程，不发送 `ScriptEval` |

> 以上为真实实测值；`--engine boa` 相对 `--no-js` 的差值包含脚本进程启动、握手、两段 IPC 往返与求值，**本轮不拆分 IPC 占比**，也不据此设阈值。

## 4. 固定声明与风险口径

- 未复测第三方基准；架构 R3 提及的公开 ADR 数字仅为历史风险提示，不是本轮目标或结论。
- 不承诺 Test262 全量通过；不承诺重框架页面流畅。
- 不设性能通过阈值。若后续实测触发架构 R3 的历史提示，按 PRD §9 风险流程处理，不改本轮验收判据。
- 本机工具链缺口与取证时的本机替换见 `docs/m6b-compat-smoke.md` §4；原始命令与输出见 `output/m6b-timing-raw.txt`，QA 可原样重跑。
