# 烛龙浏览器 — 当前进度与断档对账

> 这份文档是多次「积分不足导致会话断档」之后的**单一真相来源**。
> 数字只认运行时实测，不认静态计数或成员自报；事实只认提交与代码，不认文档转述。

| 项 | 值 |
| --- | --- |
| 快照日期 | 2026-11-28 |
| 当前 HEAD | `1cd01ae` |
| 远程 | `origin/main` 已同步到 `1cd01ae` |
| 全量测试基线 | **1071 通过 / 0 失败 / 3 忽略**（`cargo test --workspace --offline` 运行时实测，2026-11-28 复核一致） |
| 里程碑 | **M0–M3 完成**；M4–M9 未开工 |
| 依赖 | 15 个自有 crate，**零第三方依赖**（`Cargo.lock` 里 `source =` 0 行） |
| `unsafe` 白名单 | 仅 `zl-platform/src/win32.rs`（11 处）与 `zl-platform/src/schannel.rs`（12 处，每处带 `// SAFETY:`） |

## 一句话结论

浏览器已经能在桌面上打开窗口，**明文 `http://` 与加密 `https://` 都实测可访问公网**；网络上下文（Cookie / 缓存 / HSTS / 重定向 / 主体隔离）、GB18030 中文解码、CFF 字体解析、无窗口 headless 降级都已落地。2026-11-28 补上了 TLS 生产接线（`NetworkContext::new()` 装 `zl_net::tls::provider()`，走系统信任链），并顺带修好了公网证书链跨 TCP 段时的握手残帧丢失问题。改动**已通过工程师自测 + QA 独立对抗验证，但尚未提交**。剩余最大缺口是代理未接与本地首页外链不可点。

## 断档期间发生了什么

| 阶段 | 关键提交 | 交付 |
| --- | --- | --- |
| M0 + M1 | `2e09421` | 静态页面渲染 + Win32 窗口；自研 TrueType 解析与光栅化，中文可显示 |
| M2 | `979b0e7` → `5f55ebf` → `449602c` → `89d67f0` | 外边距合并、定位、浮动、单轴 flex、溢出裁剪、断行禁则、10 页 PNG 基线、最小浏览器外壳；QA 独立 107 例入库，基线 339 / 0 / 1 |
| M3 批次 A | `37c090f` / `ecd434e` / `239a4fa` | C01–C07：URL / MIME / 字符集 / Cookie / 缓存 / HSTS / 重定向 / 注册表；跨平台地基。QA 报 6 条缺陷，`7f2cca5` 修完 |
| M3 批次 B | `5c90b35` | C08–C10 + P01/P04：主体表、时钟、`zl-kernel` 文档加载器、路径与 `file:` URL 跨平台 |
| 中途修正 | `2ab75b8` → `2879d6f` | 中文 URL 按 RFC 3986 规范化编码；`InvalidRequest` 错误三分类；基线数字口径写死为运行时实测 |
| M3 批次 C | `ddb54ae` → `d27c7f5` | P02 字体发现跨平台、P03 CFF/CID-keyed、P05 GB18030/GBK、P06 SChannel TLS、P07 headless 降级、P08 六规则静态护栏；P08 三处漏报经 QA 对抗验证后修复 |
| 收尾 | `4869349` / `1cd01ae` | 批次 C 对账、基线回写、P08 探针数字口径订正 |
| 2026-11-28 | 工作区 | 重新构建 release（旧包是 M3 之前的）；桌面启动验证；公网 HTTP 实测；**HTTPS 生产接线 + 握手残帧修复**（3 个代码文件，未提交） |

**断档教训（已写进架构文档 §7.10 批次纪律）**：
- 基线只认 `cargo test --workspace` 的运行时 `passed`/`failed`/`ignored`，不用静态 `#[test]` 计数拼。
- 禁止 `git checkout -- .` / `git restore .` / `git reset --hard`；查历史版本用 `git show` / `git diff`。
- 同一时间片只允许一个成员改动工作区；文档提交与代码提交分开；每个可独立验收的模块用精确路径提交，禁止 `git add -A`。
- 护栏这类「自己写、自己验」的资产必须有人用**不共享的向量**独立对抗验证——P08 的三处漏报就是这么抓出来的。

## 运行时实测（2026-11-28，非文档口径）

| 命令 | 结果 |
| --- | --- |
| `target/release/zhulong open` | 窗口出现在桌面，标题「烛龙浏览器 — 烛龙浏览器首页」，能点本地链接、后退/前进/刷新 |
| `open http://example.com --headless --out net-test.png` | **成功**，拿到真实页面并渲染成 PNG，输出见 `outputs/net-test.png` |
| `open https://example.com --headless` | **成功**（2026-11-28 修复后）：产出 2304963 字节 PNG，目视确认真实 Example Domain 页面；QA 独立重复 8/8、主理人复跑 1/1 均成功 |
| `cargo test --workspace --offline` | 1071 通过 / 0 失败 / 3 忽略（3 条 ignored：窗口上屏、平台 trait 占位、P06 SChannel 握手） |

## 现在能 / 现在不能

**能**
- 本地 HTML/CSS 渲染、中文显示、窗口交互、PNG 导出、`dom` / `layout` 快照导出
- `http://` 与 `https://` 真请求，经过网络上下文；Cookie、缓存、HSTS、重定向（最多 5 跳、跨域剥 Cookie）、主体隔离
- HTTPS 走 Windows SChannel **系统信任链**（`skip_certificate_validation: false`，生产路径零调用 `for_local_test`）；非 Windows 继续明确报 `Unsupported`
- 中文路径/查询的百分号规范化编码；GB18030/GBK 解码；gzip / DEFLATE / zlib 解压
- 从本地文件启动的窗口：本地链接可以自由跳转
- 无图形会话时自动降级为离屏渲染（退出码 0）

**不能（明确边界，不是「不知道」）**
- 代理：你给的 `http://127.0.0.1:7890` 只在 `ProxyConfig` 数据结构里，HTTP 客户端 v1 明确不支持代理；实测能通是当前环境直连可达
- 从**本地首页**点 `http(s)` 外链：因为没有网络会话，只提示「暂不支持网络，无法打开」；只有用 URL 启动的窗口才能继续点外链
- JS、表格布局、flex reverse / `align-self`、容器内滚动、增量布局、GPU 合成、字体回退链、GPOS 整形
- Linux 真机窗口（X11 后端 P11 未实现）；本机无真实 CFF 中文字体，Noto Sans CJK / 思源黑体需国产 OS 真机验证（R31 / N21）
- M4 增量、M5 任务内核、M6 脚本、M7 语义、M8 扩展、M9 云端——全部未开工

## 已知缺口按优先级

| 优先级 | 缺口 | 影响 | 建议 |
| --- | --- | --- | --- |
| ~~高~~ **已修复** | ~~HTTPS 后端未装配~~ | 已解决：接线点在 `NetworkContext::new()`（`crates/zl-netctx/src/context.rs:307`），不是 `DocumentLoader`；附带修复 `crates/zl-platform/src/schannel.rs` 的握手残帧丢失 | 改动未提交，见下方「HTTPS 修复明细」 |
| 高 | 代理未接 | 需要代理的环境无法上网 | HTTP 客户端实现 `ProxyConfig`，至少支持 HTTP CONNECT 隧道 |
| 中 | 本地首页外链不可点 | 演示体验割裂 | 本地启动时也建一个 `Session`，或点外链时按需建会话 |
| 中 | R31 真机验证缺口 | P03 只证明自造 CFF 字节可解析 | 需要 ≥1 台国产 OS 桌面机 + ≥1 台服务器/容器环境（N21） |
| 中 | X11 后端未做 | Linux 桌面版无法开窗（headless 可用） | P11 独立立项，约 800–1200 行手写 FFI |
| 低 | README 与架构文档口径滞后 | 误导后来者 | 本页 + README 已按本次整理更新；架构文档的裁定原文保留，不重写历史 |
| 低 | QA 观察到的握手边界理论风险 | 未触发，无失败证据 | `SEC_E_INCOMPLETE_MESSAGE` 分支先 drain 完整记录再 continue；若握手消息跨多条 TLS 记录且 SSPI 要求重发先前字节，理论上有风险。遇到分片握手站点失败时优先排查此处 |

## HTTPS 修复明细（2026-11-28，未提交）

| 文件 | 改动 |
| --- | --- |
| `crates/zl-netctx/src/context.rs` | `NetworkContext::new()` 里 `HttpClient::new().set_tls_provider(zl_net::tls::provider())`——所有网络上下文 client 的唯一构造点；**不改 `HttpClient::new()` 默认无后端语义**，保留原有 Unsupported 测试 |
| `crates/zl-platform/src/schannel.rs` | 握手记录对齐：按 TLS 记录头（5 字节）切分，只把完整记录喂给 ISC，残帧留存拼接；补 `SEC_E_INCOMPLETE_MESSAGE`；新增两个纯安全辅助函数 `read_handshake_bytes` / `take_complete_records`，**未新增 unsafe 块** |
| `crates/zl-kernel/tests/document_loader.rs` | 「https → Unsupported」测试改为先 `set_client(HttpClient::new())` 显式换回无后端客户端，保留错误分类护栏的原意，不再依赖平台/网络 |

**为什么需要第二处修复**：接线后公网 https 仍稳定失败 `0x80090308`。诊断发现一次 TCP 读只拿到 ServerHello + 半条 Certificate 记录，旧循环 `pending.clear()` 丢掉残帧，下一轮 SSPI 收到证书中间字节而非 TLS 记录头。修复前 10 次仅 3 次成功，修复后工程师 12/12、QA 8/8、主理人 1/1 成功。

**验收**：全量测试 1071 / 0 / 3 不回退；零第三方依赖（15 包、`source =` 0 行）；unsafe 仍在白名单内；公开 API 零改动；QA 对 TLS 记录边界做了 14 项断言（含畸形长度、残帧跨读、2000 条零长记录不死循环），`ROUTE: NoOne`。**非 Windows 未实机验证**——本机只装了 `x86_64-pc-windows-gnu` target，该项依据是静态源码检查 + 未改动的桩代码 + 原有测试全绿。

## 文档地图

| 文档 | 内容 | 状态 |
| --- | --- | --- |
| `README.md` | 快速开始、能力清单、平台支持、已知限制 | 本次已更新到 M3 口径 |
| `docs/00-overview.md` | 设计阶段汇总、9 个里程碑、待决清单、裁定与对账原文 | 历史裁定保留，顶部状态与提交链本次已同步 |
| `docs/01-prd.md` | PRD：Task 模型、执行主体、三种运行模式、子系统需求 | 需求文档，未随实现改动 |
| `docs/02-architecture.md` | 架构 v1.3、任务分解、§7.10 批次 A/B/C 对账、风险 R1–R31、待明确 N1–N21 | 实现基线，裁定原文保留 |
| `docs/03-progress.md` | **本页**：当前进度、实测、缺口、断档对账 | 每次里程碑收尾时更新 |
| `class-diagram.mermaid` / `sequence-diagram.mermaid` | 平台层类图与时序图 | 随 v1.3 产出 |

## 下一步建议

1. **先接 HTTPS 后端**：这是把「能访问网络」从半通变成全通的最小改动，且 Windows 侧零第三方依赖。
2. **再接代理**：让 `http://127.0.0.1:7890` 真正生效，适配需要代理的开发环境。
3. 然后按路线图进入 **M4 增量**（脏集与增量样式/布局/绘制），不依赖第三方。
4. 需要真机验证的项（R31 / N21）单独排期，不要混进代码验收。
5. M6 的 JS 引擎（Boa / QuickJS）与 M8 的 Wasm 运行时**仍需你逐项批准**才能引入第三方依赖。

## 维护约定

- 每次里程碑收尾：**先跑全量测试拿实测数字**，再改本页的「快照日期 / HEAD / 基线 / 里程碑」四行。
- 会话断档后恢复：**先读本页**，再用 `git log --oneline` 和 `cargo test` 验证，不要相信任何转述数字。
- 新裁定写进架构文档 §7.10 并在这里留一行指针，不要只在对话里说。
