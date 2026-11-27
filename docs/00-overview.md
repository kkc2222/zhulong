# Zhulong（烛龙）任务型浏览器 — 设计阶段汇总

| 项目 | 内容 |
| --- | --- |
| 日期 | 2026-11-26 |
| 阶段 | 开发中。M1 文本、M2 布局均已完成；**M3 批次 A（C01–C07 + 跨平台地基）已结项**（`37c090f`/`ecd434e`/`239a4fa`，未 push）——QA 独立验收 **ROUTE: NoOne**，报出的 D-01～D-06 六条缺陷全部关闭并复现验证（修复于 `7f2cca5`，同一提交补齐 D-02、D-03；D-04 / D-06 按 v1.3 追记 B 的裁定实现后 QA 另写了 13 条独立断言验证通过）；**批次 B（C08–C10 + P01/P04）已交付**（`5c90b35`，未 push；架构师逐项核对源码后完成 12 条对账，见架构文档 §7.10「批次 B 落地对账与 v1.3 追记 C」），批次 C（P02/P03/P05/P06/P07/**P08**）待开工。**代码基线 867 通过 / 0 失败 / 2 忽略（实测口径，截至 2026-11-27、批次 A 结项时）**（M2 交付时为 339 通过 / 0 失败 / 1 忽略，QA 独立 107 例已入库；**基线一律取 `cargo test --workspace` 的运行时实测值**，见架构文档 §7.10 批次纪律第 8 条）；M2 的 B09 表格按指令延后，最小浏览器外壳（B12）已落地，偏差裁定共 11 项见 `02-architecture.md` §7.2 |
| 文档 | `01-prd.md` 产品需求（许清楚）· `02-architecture.md` 架构与任务分解（高见远，v1.3）· `class-diagram.mermaid` / `sequence-diagram.mermaid` 平台层图 · 本页 汇总与待决清单（齐活林） |

## 这轮做了什么

用户把产品从"渲染网页的内核"重新定义为"以 Task 为核心、人和 AI 与程序共用的浏览器"，共九个转向。团队据此产出：

- **PRD**（648 行）：新旧浏览器逐项对比、竞品走到哪一步、Task 生命周期与状态机、执行主体权限矩阵、GUI / Headless / Semantic 三种模式及 Semantic 的升级规则、各子系统需求与验收标准、需求池与里程碑、GUI 线框。
- **架构设计**（v1.3）：新增 20 个 crate、现有 9 个的改造清单、9 张图、**104 项任务**（A01–I05 共 93 项，另含 M1 追记 A06、M2 追记 B12；**v1.3 新增 P 段 P01–P11 跨平台适配**；细到文件级）、依赖包清单、跨文件约定、**30 条风险**（R1–R30）、**21 项待明确**（N1–N21，其中 N4 已裁定）。v1.1/v1.2 分别按 M1/M2 已落地代码回写了状态与偏差裁定；v1.2 另补 QA 复核后的布局几何/层级/裁剪约定（§9.10）与第 11 项裁定。
- **跨平台与国产 OS 适配（v1.3 新增）**：把平台层正式拆成**内核层（零平台分支）/ 平台抽象层（trait）/ 平台实现层（唯一允许 `unsafe`）** 三层；新增 `WindowBackend`/`EventSink`/`EventSource`/`FontLocator`/`TlsProvider` 五个 trait；新增 **Linux / 国产 OS 适配矩阵**（统信 UOS、银河麒麟、openEuler、Anolis OS、OpenCloudOS、Deepin）与**构建目标矩阵**（x86_64-gnu / aarch64 / musl 静态 / loongarch64 龙芯）；新任务 P01–P11；新风险 R22–R29（**追记 D 再加 R30**）；新待明确 N18–N21。

## 设计主线（一句话）

纯函数流水线 + 不可变快照 + 一个单线程的任务内核：解析、样式、布局、光栅化保持现状，之上新建 `zl-kernel` 持有全部可变状态；现有 `Page` 拆出 `StyledDocument`（停在样式之后，不布局），公开接口一个不变。

## 里程碑

| 里程碑 | 交付 | 任务数 | 需要第三方依赖 |
| --- | --- | --- | --- |
| M1 文本 | TrueType 解析与光栅化，中文可显示 —— **已完成**（A01–A05 + A06 追记） | 5（+A06 追记） | 无 |
| M2 布局 | 外边距合并、定位、浮动、单轴 flex、溢出裁剪、断行机会修正、10 页回归基线、最小浏览器外壳 —— **已完成**（`979b0e7` 交付 → `5f55ebf` 修 QA 的 10 条缺陷 → `449602c` 修 2 条 → `89d67f0` 入库 QA 107 例，339 测试 / 0 失败 / 1 忽略；B09 表格按指令延后；11 项偏差裁定见架构文档 §7.2） | 11 + B12 追记（B09 本轮范围外） | 无 |
| M3 网络 | HTTP/1.1、URL、网络上下文 v1 —— **开工中**（批次 A：C01–C07 ✅；批次 B：C08–C10 + 跨平台地基 P01/P04 ✅；批次 C：P02/P03/P05/P06/P07/**P08 静态护栏**）。**含跨平台地基**：平台层 trait 抽象、字体发现跨平台、路径与 `file://` 跨平台、GB18030、TLS Provider 抽象 + Windows SChannel、无窗口 headless 降级、**六条规则**的静态检查护栏 | 11（C01–C11，C11 由 P06 承接）+ **11（P01–P11）** | 无（TLS 用 Windows SChannel，零第三方；跨平台 TLS 后置） |
| M4 增量 | 脏集与增量样式/布局/绘制 | 4 | 无 |
| M5 任务内核 | Task 模型、权限与审批、调度与配额、Headless、任务中心 | 18 | 无 |
| M6 脚本 | 独立进程 + 自研 IPC + 自研 Web API 绑定 | 15 | JS 引擎（待批准） |
| M7 语义 | Semantic 模式、语义快照、知识库 | 15 | 无 |
| M8 扩展 | 本地 API、MCP、Wasm 组件 | 7 | Wasm 运行时（待批准） |
| M9 云端 | 节点注册、任务迁移、分布式调度 | 5 | 无 |

## 跨平台与国产操作系统适配（v1.3 新增）

| 项 | 内容 |
| --- | --- |
| **分层** | **内核层**（zl-html/dom/css/layout/paint/text/engine 等）零平台分支、零 `unsafe` → **平台抽象层**（`zl-platform`：`WindowBackend`/`EventSink`/`EventSource`/`FontLocator`/`TlsProvider` 五个 trait，零 `extern`）→ **平台实现层**（`zl-platform/src/` 下的 `win32.rs` / `schannel.rs` / 未来的 `x11.rs` / `stub.rs`，**唯一允许 `unsafe`**） |
| **对 M2 外壳的影响** | **零**：`zl_platform::Window` 的七个方法与 `Window::open` 返回类型 `Result<Window, String>` 一个不变；`Event`/`Key`/`Cursor` 不变；`zhulong::system_font_dirs()` 与 `FONT_CANDIDATES` 迁到 `zl-platform` 后由 `zhulong` 再导出，调用点不变 |
| **目标发行版** | 统信 UOS（桌面/服务器）、银河麒麟 Kylin（桌面/服务器）、openEuler（含 Embedded）、Anolis OS、OpenCloudOS、Deepin —— 共同点：以 Linux 内核为基（一份源码覆盖全部）、服务器端多为 headless（**与内核 Headless 模式天然契合，是卖点**）、架构多样（x86_64/aarch64/loongarch64） |
| **最可能出问题的三处** | ① **中文字体「找得到但读不懂」**：Noto Sans CJK / 思源黑体的 OTC/OTF 是 **CFF 轮廓**，当前 `zl-text` 只支持 glyf → 中文全是方框（对策 **P03**）；② **GB18030/GBK 缺失** → 国内站点乱码（对策 **P05**）；③ **无图形会话**（服务器版国产 OS / 容器 / CI）→ 窗口不可用（对策 **P07**：降级为离屏渲染出 PNG，退出码 0，与 M7 Semantic 同源） |
| **构建目标** | `x86_64-unknown-linux-gnu`（直接支持）、`aarch64-unknown-linux-gnu`（鲲鹏/飞腾）、`x86_64-unknown-linux-musl`（**静态链接，国产环境离线部署主推**）、`loongarch64-unknown-linux-gnu`（龙芯）。**零第三方依赖 → 交叉编译只需 `rustup target add` + 一个 C 链接器，不联网、不拉包、不 vendoring**，这是国产化部署的显著优势 |
| **CI 展望** | 矩阵构建（windows / linux / musl 容器 / aarch64 交叉 / loongarch64 交叉）、静态检查护栏（`unsafe` 边界、平台分支边界、`cargo tree` 白名单、平台环境变量、系统调用绑定边界、**`unsafe` 块安全说明**——**六条规则统一落在 `crates/zl-platform/tests/cross_platform.rs`，批次 A 已落地雏形，批次 C 扩完**；规则 ①②④⑤⑥ 由 CI 作业 **`check-platform`** 跑，规则 ③ 由 **`check-deps`** 单独跑）、渲染基线跨机复核（夹具字体，跨机一致） |
| **本轮边界** | 本轮只做**地基**（trait 抽象 + 字体/路径跨平台化 + 静态护栏）；**X11 后端独立立项**（P11，约 800–1200 行手写 FFI），不在 M3 内；**TLS 抽象先行**，Windows 用 SChannel，**Linux 本轮明确报错**（有意识的取舍） |

## 需要你决定的事

### 一、影响近期开工，请先定

| # | 问题 | 团队推荐 | 不定的后果 |
| --- | --- | --- | --- |
| 1 | 下一个做哪个里程碑 | **M3 网络**：M1/M2 已完成（当前基线 **867 通过 / 0 失败 / 2 忽略**，实测口径，截至 2026-11-27）；C01–C10 不依赖第三方，已开工（批次 A/B/C）；TLS 已定（N4：Windows SChannel） | 无法派工 |
| 2 | JS 引擎怎么来（Q1） | 集成 Boa 0.22（纯 Rust），用 `JsEngine` trait 隔离；不自研 | M6 无法启动。注意第三方基准称它比 V8 慢约两个数量级（未复测），重框架页面可能不可用，备选 QuickJS |
| 3 | M5 的任务是否要硬配额（N2） | 先用线程 + 阶段边界检查；脚本从 M6 起能硬杀；M9 整体进程化 | 若要 M5 就硬保证，需把 IPC 提前，M5 多约三成工作量 |
| 4 | 零依赖的例外清单（Q7、Q8） | 逐项批准：`boa_engine`、`wasmi`；**TLS 已定（N4）**：本轮 Windows 用 SChannel（零第三方），跨平台 TLS（`rustls`+`ring`）后置 | 批准前不能跑 JS、不能跑 Wasm；国产环境要用 HTTPS 则需补批跨平台 TLS |
| 5 | 里程碑顺序（Q6） | 任务内核（M5）排在脚本之前，语义（M7）排在脚本之后 | 顺序一变，任务依赖图要重排 |
| 6 | M2 补齐窗口要不要排（N16） | B09 表格 + flex reverse/`align-self` 建议排在 M3 之后、M4 之前；真滚动容器（R14）、浮动迭代（R18）按需 | 不排则顺延到首次需要时再做，届时 B10 快照更新面更大；**不阻塞 M3 开工** |
| 7 | `<button>` 居中何时恢复（N17） | 先修 `intrinsic_width` 为未对齐口径再恢复 `text-align:center`，随 flex 补齐一并做 | M2 维持去掉 center（`width:auto` 按钮视觉无差异），不阻塞 M3 |
| 8 | **CFF/OTTO 轮廓支持是否纳入 M3**（N19） | **建议纳入（P03）**：它是「Linux/国产 OS 上中文能不能显示」的**唯一决定因素**（Noto Sans CJK / 思源黑体都是 CFF 轮廓）；`zl-text` 公开接口不变，对 M2 零冲击 | 若不做，Linux 端中文永远是方框，国产化目标实质延期；需你拍板 |
| 9 | **Linux 窗口后端的目标形态**（N20） | **建议先只做 X11**（P11 立项文档对比 X11 / X11+XWayland / Wayland 原生三条路线）；Wayland 原生需第三方 crate | 形态不定则 P11 无法开工；国产桌面版有 Wayland 倾向，这个假设本项目控制不了 |
| 10 | **国产 OS 验收环境**（N21） | 需要你方提供：≥1 台国产 OS 桌面机（字体/窗口实测）+ ≥1 台服务器版或容器环境（headless 实测）+ 可接受的发行版与版本清单 | 没有验收机，P02/P03/P07/P09 只能靠仓库内夹具与可跳过测试推进，无法确认“真机上能用” |

### 二、可按推荐先走，有异议再改

| # | 问题 | 推荐 |
| --- | --- | --- |
| Q2 | 是否兼容 Chrome 扩展 | 不做（P2 再评估） |
| Q3 | 语义引擎的模型从哪来 | 不内置；trait 注入，v1 只接远端接口 |
| Q4 | 云端/分布式首期范围 | 手动注册节点 + 整任务迁移 |
| Q5 | 知识库范围 | 只存任务提取的知识，不替代 localStorage/IndexedDB |
| Q9 | MCP 实现 | 自研 JSON-RPC 2.0 |
| Q10 | AI 能否默认用人的登录态 | 默认给全新网络上下文，用人的要审批 |
| Q11 | Semantic 默认给谁 | AI 与程序默认 Semantic，人默认 GUI |
| Q12 | 任务中心怎么做 | 用内核自己的 HTML/CSS 引擎渲染 |

### 三、细节，架构师已定，知会即可

Q13 名称仍为工作名；N1 `unsafe` 仍只在 `zl-platform` 的平台实现层文件内（v1.3 修订：白名单 = `win32.rs` / `schannel.rs` / 未来的 `x11.rs`）；N3 Semantic 标称视口 1280×800；N5 随机数走平台层；N6 数据目录 `%LOCALAPPDATA%\zhulong\`（Linux 改用 `$XDG_DATA_HOME/zhulong`）；N7 脚本访问 DOM 先用每次 IPC 往返；N8 每 Task 一个脚本进程；N9 "逐像素一致"按画布字节比；N10 给 HTML 解析器补全 `<html>/<head>/<body>`；N11 隐藏元素保留在快照里并标注；N12 `localStorage` 先给内存实现；N13 时间线产物上限 64 MiB；N14 Boa 钉 `=0.22.0`；**N4 TLS 已裁定为「抽象先行 + Windows SChannel，Linux 后置」**；M2 新增 11 项偏差裁定与 R14–R19、N16–N17 见架构文档 §7.2、§10、§11；**v1.3 新增 R22–R30 与 N18–N21，见架构文档 §3.4–§3.6、§5.6、§7.10、§10、§11**。

## 核实情况

- 架构文档引用的 `Page` 字段与方法、`win32.rs` 行数，已对照源码核对一致。
- **M2（v1.2，2026-11-26）**：架构师逐项核对 `979b0e7` 源码——`layout/layout_viewport` 双签名、`overflow` 仅裁剪+占位、flex reverse 解析但正向布局、`align-self` 缺失、UA button 无 `text-align:center`、回归基线夹具字体、`BrowserShell`/`shell_canvas`/`Key` 四枚举与 Alt 翻译，均与工程师报告一致；7 项偏差裁定写入 §7.2。
- **M2 修复复核（v1.2，2026-11-26）**：QA 独立测试 67 例报出 10 条源码缺陷，工程师修复于 `5f55ebf`；QA 再攻出 2 条（列向 flex 主轴尺寸、多层外边距合并文档高），修复于 `449602c`，定向验证 ROUTE NoOne。架构师核对源码——`Fragment.flow_rect`（流几何/视觉几何分离，兄弟合并与 cursor 用 `flow_rect`）、`zl_paint::paint_z()`（绘制升序、命中降序）、clip 统一文档坐标且 fixed 偏移归零、clearfix 式浮动撑高默认、断言 96→80 与 3 张受影响快照均已确认；追加第 11 项裁定与 §9.10 跨文件约定，风险增至 21 条，全仓 339 测试 / 0 失败 / 1 忽略，QA 独立用例 107 例已入库 `89d67f0`。
- Boa 0.22.0 的版本、发布日期、Test262 95.60% 已核实；其 `Context` 不是 `Send`、无跨线程中断两点来自第三方资料，已据此改了设计（去掉 `Send`、终止靠 Job Object），F06 时再确认。
- PRD 竞品部分的若干事实来自百科与媒体报道（如 Atlas 关停），文档内已逐条标注"已核实"或"判断"。
- **跨平台（v1.3，2026-11-26）**：架构师先核对源码现状——`zl-platform/src/lib.rs` 的 `#[cfg(windows)] pub use win32::Window` / `#[cfg(not(windows))] pub use stub::Window` 两处分支、`stub.rs` 的全空实现与旧错误文案「当前平台暂不支持窗口（M0 只实现了 Windows）」、`win32.rs` 是全仓唯一含 `unsafe` 的文件（`#![allow(unsafe_code)]` + 每个 `unsafe` 块前有 `// SAFETY:`）、全仓 `cfg(...)` 仅出现在 `zl-platform/src/lib.rs` 的两处（其余 9 个 crate 零平台分支）、`zhulong/src/lib.rs` 的 `system_font_dirs()` 硬编码 `C:\Windows\Fonts` 与 `FONT_CANDIDATES` 的 Windows 名单、`zl-text/src/truetype.rs` 只支持 glyf 轮廓（CFF `OTTO`/WOFF 报 `Unsupported`）——均与转述一致。设计产出：三层分层与 5 个 trait（§3.4）、Linux/国产 OS 适配矩阵与「最可能出问题的三处」（§3.5）、构建目标矩阵与 CI 展望（§3.6）、平台抽象层接口与两张图（§5.6）、P01–P11 任务（§7.10）、R22–R30 与 N18–N21、以及 N4 的正式裁定。
- 核对中发现的**一处重要事实**（已写入 R28 与 P03）：Linux 桌面版最常见的中文字体 Noto Sans CJK 与思源黑体的 OTC/OTF 发行版是 **CFF 轮廓**，而 `zl-text` 只支持 glyf → 即使字体文件在 `/usr/share/fonts` 里也会加载失败并回退到点阵字体 → 中文全是方框。过渡期可用文泉驿微米黑/正黑（TrueType 轮廓）。
- **M3 批次 A 对账（v1.3 追记 A，2026-11-27）**：工程师交付批次 A（`37c090f`/`ecd434e`/`239a4fa`，未 push）。架构师逐项核对源码后确认四条与 v1.3 原设计有出入，并按「设计服从已落地事实」修订规格（**不要求工程师回改批次 A 的代码**）：① `zl-net/src/url.rs` 删除了 `Url::file_path()`/`from_file_path()`，改为 `scheme`/`host`/`path` 三段分开保存——**接受且更好**（路径↔URL 转换是平台知识，归 `zl-platform::path`），P04 规格随之改写；② `zhulong` 新增 `FontLoadError { NotFound, Unsupported, Invalid }` + `load_font_detailed()`，note 分三档——**接受**（这正是 §3.5.3 表 1 与 R28 说的「问题被掩盖成一行 note」的解法），`FontLocator` 签名从 `Option` 改为 `Result<_, FontLoadError>`，`FontLoadError` 与 `load_font_detailed` 随 P02 从 `zhulong` 移进 **`zl-text::font`**（`Unsupported`/`Invalid` 属字体格式层面，与 `zl_text::FontError` 同源；`zl-platform` 只能向下依赖 `zl-text`），`zhulong` 再导出；③ `zl-net/src/charset.rs` 已把 `Charset::Gb18030`/`Gbk` 预留进枚举——**接受，范围收窄**，P05 只需实现解码表；④ `crates/zl-platform/tests/cross_platform.rs` 已落地护栏雏形——**接受，改为扩展而非另起**，P08 在同一文件上扩出五条规则（新增第 5 条「系统调用绑定边界」；**v1.3 追记 D 起为六条**，新增第 6 条「`unsafe` 块安全说明」）。另回答工程师关于 P06 白名单的提问：**§9.6 的白名单本来就含 `schannel.rs`，P06 不会被拦**；但 P06 落地时**必须**把该文件加进 `cross_platform.rs` 的豁免名单。详见架构文档 §7.10「批次 A 落地对账与 v1.3 追记」。
- **M3 批次 A 验收对账（v1.3 追记 B，2026-11-27）**：QA 对批次 A 做独立验收，报出 5 个源码缺陷，主理人逐条核实属实并派回工程师修复。架构师据此同步三处规格：① **D-04（Cookie 罐的键）**——`zl-netctx/src/store.rs` 的 `CookieKey::of()` 把 `secure` 放进了键里，导致 `sid=1` 与 `sid=2; Secure` 变成**两条同名 Cookie**、`Cookie:` 头变成 `sid=1; sid=2`；RFC 6265 §5.3 第 2 步的替换键是 `(name, domain, path)`，**不含 `secure`**（`secure` 是属性不是身份）→ 键裁定为 **`(domain, path, name, partition)`**，`insert` 是**替换**不是追加，已写入架构文档 §2.7 / §5.2 / §7.3 C07；② **D-06（主体 ID 唯一性）**——代码不改描述，但补进 §9.1 共享约定：「主体 ID 在注册表内唯一；`PrincipalId::HUMAN`（0 号）是人的固定 ID，重复登记**视为更新**」，`zl-kernel` 主体表与 `zl-netctx` 的 `owner` 字段都依赖这条；③ **护栏实测漏报 G1–G5**——QA 用故意违规的**孤儿 `.rs`** 实测 `crates/zl-platform/tests/cross_platform.rs`（机制**确实会失败**，10 个违规模式抓到 5 个），漏报是 G1 字面量换行、G2 `Path :: new` 带空格、G3 `MAIN_SEPARATOR`、G4 `windows_sys` 下划线写法、G5 原始字符串盘符路径 → 全部写进 P08 任务书，并加一条验收：违规样例必须被护栏抓住，**且样例本身不能被 `cargo test` 当成测试编译**；④ **批次调整**：**P08 从「M3 收尾」提前到批次 C**（批次 C 要动的 `zl-platform/src/{font,schannel}.rs` 正是护栏要豁免的文件，先扩完再豁免少返工一次），依赖改为 P01 + P02 + P06。详见架构文档 §7.10「QA 批次 A 复核对账与 v1.3 追记 B」。**修复状态（2026-11-27 更新）**：D-01～D-06 六条缺陷已由 `7f2cca5` 修复（同一提交补齐 D-02、D-03），QA Round 2 回归 **ROUTE: NoOne**，**批次 A 已结项**。
- **M3 批次 B 落地对账（v1.3 追记 C，2026-11-27）**：工程师交付批次 B（`5c90b35`，未 push；C08–C10 + P01 + P04），报出 8 处与规格有出入，架构师逐项核对源码后完成 **12 条对账**：① **P04 补百分号编码**——原规格只写「解码」，但只解码不编码拼出的 `file:` URL 本身不合法（空格/中文）；新增 `percent_encode_path`，口径按 RFC 3986，且 **`%` 必须编码**（否则「文件名里本来就有 `%`」与转义混淆、往返不是同一路径），P04 验收补「双向都做编解码」——**接受**；② **新 crate `zl-kernel` 落地**（C10）——§4 文件列表原把它整体归到 M5–M9，现标注 M3 已落 `lib/kernel/loader` + `tests/document_loader.rs`，依赖方向 `zl-kernel → {zl-netctx, zl-net, zl-principal, zl-platform}` 全部向下——**接受**；③ **绑定策略多两个状态**（`DenyReason::NotFound` / `BindDecision::Gone`）——「上下文**不存在**」与「上下文**已销毁**（墓碑）」语义完全不同，必须分开报错；**`Gone` 不是拒绝的一种**——**接受**；④ **`NetError::Gone` + `is_gone()`**——上下文销毁后迟到请求用它失败——**接受**；⑤ **两个同名 `Clock` trait**——**不接受重复**：全局只留一个，trait 定义在 `zl-netctx`、`zl-kernel` 用 `pub use` 转出，删掉 `ContextClock` 适配层，**依赖图不变、不动任何 `Cargo.toml`**（**已落地：`5901521`**）；⑥ **`Clock` 只有 `now_ms()`、缺 `monotonic_ns()`**——墙钟会被 NTP 校正跳变，M5 时间预算与时间线 `t_mono_ns` 不能靠墙钟累加，**必须补**（加法式改动；**已落地：`5901521`**，与 ⑤ 同批）；⑦ **§9.3 的 `clippy::disallowed_methods` lint 尚未配置**——「禁止直接调用 `std::time`」目前只是文字约定，列为已知缺口；⑧ **`User-Agent` 优先级**——改为「请求头优先、客户端默认值兜底」，这实际是**修 bug**：原行为让 `ClientIdentity.user_agent` 完全失效——**接受**；⑨ **`NetworkContext::now_ms()` / `set_clock()`**（时钟透传）——**接受**；⑩ **分区感知的快照**（`snapshot_with_partitions()`）——克隆上下文必须保住 Cookie 分区键，丢键等于绕过 N-A4 的分区隔离——**接受**；⑪ **`WindowBackend: EventSource` + `wait_event` 用 `PeekMessageW` + 1ms 轮询**——原阻塞的 `GetMessageW` 让超时形同虚设；两条硬约束写进 §5.6.2——**接受**；⑫ **P06 依赖方向提问**——(a) `zl-platform → zl-net` **排除**（方向反了）；(b) 的方向对，但 **trait 落位原规格已定**（`TlsProvider` 在 `zl-net/src/tls.rs`、FFI 在 `zl-platform/src/schannel.rs`、适配器在 `zl-net/src/tls/schannel.rs`），**批次 C 按 P06 任务书原样执行即可**。详见架构文档 §7.10「批次 B 落地对账与 v1.3 追记 C」。
- **QA 复核对账（v1.3 追记 D，2026-11-27）**：QA 对 M3 批次 A 的独立验收**通过（ROUTE: NoOne）**，D-01～D-06 六条缺陷全部关闭并复现验证（D-04/D-06 按 v1.3 追记 B 的裁定实现后，QA 另写了 13 条独立断言验证通过）。验收中 QA 另外报出**两条文档层面**的事项，架构师逐条核对源码后完成 4 条对账：① **`NetError` 变体清单漂移**——文档漏了代码里早已存在的 `BodyTooLarge`，**补进清单**；② **D-02 修复把请求侧错误误分类成 `InvalidUrl`**（「请求头名不合法」渲染成「URL 非法：请求头名不合法」）——**采纳 QA 建议，新增 `NetError::InvalidRequest(String)`**，把「请求方法/请求目标/请求头名/请求头值不合法」分出来。**依据是 §9.2 的错误分类从两类扩到三类**：可恢复 / 不可恢复 / **调用方错误**——调用方错误重试没有意义，上层不该按「换个地址重试」处置。`NetError` 是 `zl-net` 的公开 API，M3 尚未发布，此刻做破坏性变体变更最便宜；③ **中文路径 / 中文查询参数的 URL 发不出去**（`http://example.com/中文` → 「请求目标里不能出现非 ASCII 字符」）——**这是产品级缺口**：中文站点 URL 带中文路径/参数非常常见。根因是 `Url::path_and_query()` 直接返回原始 path/query，而 `zl_net::url::percent_encode(text, EncodeSet)` **早就存在**却没接上。裁定：**URL 层负责编码、HTTP 层只负责拒绝**；落点是 `Url::parse` 解析 path/query 时用**已有的** `percent_encode` 规范化（**零新增依赖、零新增编码器**；**主理人随后追加三条补充——编码顺序、fragment 一并规范化、缓存键等值性硬断言，见下一条**）。**为什么必须在解析时规范化而不是发请求时才编**——`CacheStore` 用 `url.to_string()` 作缓存键，`/中文` 与 `/%E4%B8%AD` 若不等价，同一个资源会占两条缓存条目；④ **两个百分号编码器不是重复**——`zl_net::url::percent_encode`（URL 分段规范化，`%` 保留）与 `zl_platform::path::percent_encode_path`（原始文件路径 → `file:` URL，`%` 编成 `%25`）**保留字符集完全一致，唯一差别是 `%` 的处理，而那正是契约差异**；已在 §5.2 写清两个契约，防止后人「统一」时改错。详见架构文档 §7.10「QA 复核对账与 v1.3 追记 D」。
- **Clock 合并与单调时钟已落地（2026-11-27，`5901521`）**：工程师把两个同名 `Clock` trait 合并成一个——trait 定义留在 `zl-netctx/src/context.rs`，`zl-kernel` 用 `pub use zl_netctx::{Clock, FixedClock, SystemClock};` **原样转出**（`zl_kernel::Clock` 路径不变，既有调用点零改动），`zl-kernel/src/kernel.rs` 里重复的 trait 与两份实现、以及 `ContextClock` 适配层**全部删除**，`zl_netctx::Clock` **补上 `Sync`**，`NetworkContext::set_clock` 与 `Kernel::set_clock` 改收 **`Arc<dyn Clock>`**（内核与上下文持有同一个时钟对象）；同时补了 `monotonic_ns()`（`SystemClock` 用 `OnceLock<Instant>` 存进程起点基线）。**不动任何 `Cargo.toml`，依赖图不变**；架构师已逐项核对源码与提交。**一处差异已裁定**：`monotonic_ns()` 的返回类型——**实现取 `u64`**，规格原写 `u128`；**主理人 2026-11-27 裁定：按 `u64` 定稿**（理由：u64 纳秒 ≈ 584 年回绕、实际风险为零；同一 trait 里两个时间单位不该用不同整数宽度；`u128` 在跨平台与序列化上更麻烦，而这个值不出进程边界），**§9.3 已按落地事实改定，不留悬空状态**。
- **Q3 补充与批次纪律追加（v1.3 追记 D 补充，2026-11-27）**：主理人对 Q3（中文 URL）追加三条补充，已写进架构文档 §5.2「URL 的百分号编码不变式」与 §7.10 的「Q3 的三条补充」——① **编码顺序**：**先 `normalize_path`（去点段、special scheme 的 `\`→`/`）再做 `percent_encode`**（点段在前、编码在后，WHATWG 口径）——**顺序不是正确性的前提，而是与浏览器对齐的选择**（Path 编码集不含 `.` 与 `/`、点段消解只认字面 `..`，故两种顺序结果相同；**早先版本写错的因果已在架构文档 §5.2 更正**，工程师亦已同步修正源码注释 `30743c4`）；`resolve_relative` 的 `merge_paths(&base.path, &parts.path)` 拼接后要**再走一次这两步**（此时 `base.path` 已是编码后的形态）；② **fragment 一并规范化**（`EncodeSet::Fragment`；`Url` 的 `Display` 是对外的序列化口，fragment 不编码会输出带裸空格的非法 URL）——**连带**：`pub path` / `pub query` / `pub fragment` 三个字段的文档注释从「保持百分号编码的原样」改成「**已百分号编码**」，这是**对外可见的字段语义变更**，源码必须同步；③ **缓存键等值性硬断言**：`parse("http://a/中文")` 与 `parse("http://a/%E4%B8%AD")` 的 `to_string()` **必须相同**（这是缓存键不分裂的直接证明，比「编码正确」更好验）。同时在架构文档 §7.10「批次纪律」补入**工具禁令**（禁止 `git checkout -- .` / `git restore .` / `git checkout -q <commit> -- .` / `git reset --hard`；查历史版本用 `git show` / `git diff`）、**提交节奏**（每个可独立验收的模块立即用精确路径提交；禁止 `git add -A`）、**成员分工的操作边界**（文档提交与代码提交分离到不同时间片；同一时间片只有一个成员改动工作区）三条，并写下 **2026-11-27 执行 `50d9eeb` 时误用 `git checkout -q <commit> -- .` 冲掉工程师在途改动的事故案例**。
- **任务书校对的裁定落地（v1.3 追记 D 补充，2026-11-27，主理人裁定）**：架构师对批次 C 任务书做最后一遍校对，报出 P03 / P06 / P08 三处验收不够硬，主理人**全部批准**并追加一条，已写进架构文档：① **P03 必须支持 CID-keyed CFF**——Noto Sans CJK / 思源黑体实际发行的是 **CID-keyed CFF**（Top DICT 带 `ROS`，需解析 `CIDSystemInfo` / `FDArray` / `FDSelect`），**只做 name-keyed 的话 P03 做完 Linux 上中文照样是方框**；**范围收窄**：`zl-text` **M1 就已支持 TTC/OTC 集合**（`MAGIC_TTCF`、`face_count`、`face_offset`、`parse(data, face_index)`，`msyh.ttc`/`simsun.ttc`/`wqy-microhei.ttc` 现在都能加载），故 `NotoSansCJK-Regular.ttc` **只差两项**，且 **cmap 已有（格式 4/12），P03 不需要额外做 cmap**；验收改为「**同一套轮廓数据**分别生成 glyf 夹具与 CFF 夹具，断言**逐像素一致（容差 0）**」与「**目标码点墨迹覆盖率 > 0 且不在 `.notdef`**」。② **P06**：写进「**适配器 `zl-net/src/tls/schannel.rs` 不在规则①（`unsafe` 白名单）里**，出现任何 `unsafe` 都会让 `check-platform` 失败；适配器不算平台层、不得豁免」；`#[ignore]` 的 TLS 握手测试**必须在本机手动跑通一次并留记录**（CI 不执行 `#[ignore]` 测试）。③ **P08**：验收②兜底改为**方案 A/B 二选一**（方案 A 推荐：样例放 `tests/fixtures/` + 防呆断言「该目录下无 `main.rs`」）；补上「**扫描器按内容输入**（`scan_source(&str, path) -> Vec<Violation>`），样例逐个喂入」；验收③改为**「逐条命中」**——每个样例声明**期望命中的规则编号**，断言比对的不是「非空」而是「命中的编号集合包含它专属的那一条」（**这正是 G1–G5 当初能漏过去的根因**）；**追加第 6 条护栏规则「`unsafe` 块前必须紧邻 `// SAFETY:` 注释」**（§9.5 早有约定但无护栏在管，`win32.rs` 已守住，补进去即成全仓回归防线），§3.4.6 / §3.6.3 / §9.6 同步。另：**`monotonic_ns()` 返回类型定稿为 `u64`**（主理人裁定，规格已按落地事实改定，不留悬空状态）。
- **R30 与依赖声明口径（v1.3 追记 D 追加，2026-11-27，主理人核实）**：主理人核实依赖图时发现——`zl-platform` 依赖 `zl-paint` 的**唯一原因是 `Canvas` 类型**（`traits.rs:19` / `win32.rs:22` / `stub.rs:9` / `lib.rs:23` 四处 `use zl_paint::Canvas;`，供 `WindowBackend::present` 与 `read_pixel` 用），于是 P06 采纳的 `zl-net → zl-platform` 会**传递拖进整条渲染栈**（`zl-net → zl-platform → zl-paint → {zl-text, zl-layout, zl-css} → zl-geom`）。**方向本身没错**（适配器在 `zl-net` 侧，依赖方向是必然的），**真正的问题是 `zl-platform` 这个 crate 内部混了 L2 抽象层（`path.rs` / `traits.rs`，纯 std）与 L3 实现层（`win32.rs` / `stub.rs` / 未来的 `schannel.rs` / `x11.rs`，需要 `Canvas`）两层职责。已登记为 **R30**（等级：中，**本轮仅登记不处置**；将来若要拆成 `zl-platform` + `zl-window` 两个 crate，**属范围变更，须经主理人批准**）。**同时定下依赖声明口径**：P02 与 P06 **都只需在各 crate 自己的 `Cargo.toml` 里加一行 `xxx.workspace = true`，根 `Cargo.toml` 无需改动**（`zl-platform` 与 `zl-text` 都已在根 `[workspace.dependencies]` 里声明）——**批次 C 六个任务一个都不需要动根 `Cargo.toml`**，等于把本批次最大的共享改动点风险直接消掉。
- **Q3 与 Q2 已落地（2026-11-27，`2ab75b8`）**：工程师交付「URL 的路径与查询按 RFC 3986 做规范化百分号编码」。架构师逐项核对源码，**与 Q3 裁定及三条补充逐条对齐**：落点确为**解析阶段**（`Url::parse` / `resolve_relative`，不是发送阶段）；`pub path` / `pub query` / `pub fragment` 三个字段的文档注释已改成「**已百分号编码**」；fragment 按 `EncodeSet::Fragment` **一并规范化**；顺序确为**先 `normalize_path` 再 `percent_encode`**（封装为 `normalize_and_encode_path`），且 `resolve_relative` 的 `merge_paths` 之后**再走一次两步**；**缓存键等值性有独立断言**（`裸中文与已编码写法得到同一个串_缓存键不分裂`，比对 `to_string()`）；合法 `%XX` 不二次编码。**Q2 也同批落地**：`NetError::InvalidRequest(String)` 已加，`Display` 渲染「请求非法：{message}」，另加 `is_caller_error()` 供上层按 §9.2 的第三类分流，原 4 处请求侧错误已改报 `InvalidRequest`。
- **QA 的验收资产规模（v1.3 追记 D 追加，2026-11-27）**：QA 这轮的独立验收资产是 **11 个文件 / 195 条用例 / 2792 行**，且**全部自造字节**（自写位流写入器 + xorshift64* PRNG），**不复用工程师的 `vectors.rs` 向量**——这是「**验收独立性**」的可查证据：**测试向量不共享，就不会与实现共享同一个错误假设**。详见架构文档 §7.10「QA 复核对账与 v1.3 追记 D」。
- **基线数字口径写死（v1.3 追记 D 追加，2026-11-27，主理人定）**：同一批测试曾报出 811 / 812 / 825 三个数——**三个都不算错，但不是同一个东西**：811 是 **cargo 运行时实测**，812 是 `git grep -c "#\[test\]"` 的**静态**计数，825 是静态计数再拼上 doc-test。差的根子是**同时带 `#[test]` 与 `#[ignore]` 的用例**会被静态计数算进测试总数、而 cargo 运行时把它算进 `ignored`（当前 2 条：`zhulong/tests/window_smoke.rs:18` 与 `zl-platform/tests/platform_traits.rs:54`）。**口径定为：验收基线一律用运行时实测值**（`cargo test --workspace` 的 `passed`/`failed`/`ignored` 求和），**不用静态计数拼基线**。已定稿的锚点：`5c90b35` **774 / 0 / 2**、`7f2cca5` **811 / 0 / 2**、当前（截至 2026-11-27，批次 A 结项时）**867 / 0 / 2**；339 是 M2 收尾时的数字，只留在历史语境里。见架构文档 §7.10 批次纪律第 8 条。
- 设计阶段只新增了 `docs/` 下三个文件，没有改动任何代码；M0/M1/M2 实现阶段由工程师改代码，架构师本轮（v1.3）同样只改 `docs/`（新增 `class-diagram.mermaid` / `sequence-diagram.mermaid` 两张图）。

## 另外提醒

`zhulong/` 已是 git 仓库，**已提交的成果可回退**（但**在途未提交的改动不保险**——见架构文档 §7.10「批次纪律」第 5–7 条）。**提交链（快照截至 `a935bf4`；`main` 领先 `origin/main` 14 个提交，全部未 push；此后新增提交以 `git log --oneline` 为准）**：`2e09421`（M0+M1）→ `979b0e7`（M2 布局与最小浏览器外壳）→ `5f55ebf`（M2 布局缺陷修复）→ `5a18c6d`（文档：同步 M2 完成状态与跨文件布局约定）→ `449602c`（列向 flex 与多层边距修复）→ `89d67f0`（QA 验收用例入库）→ `5a15814`（M2 定向修复文档）→ `612c5c2`（文档：跨平台与国产操作系统适配设计 v1.3）→ `37c090f` / `ecd434e` / `239a4fa`（M3 批次 A：C01–C07 + 跨平台地基）→ `20d6707`（文档：批次 A 落地对账 v1.3 追记 A）→ `5dbbadc`（文档：补写批次纪律，清理 `zl-platform/src/tls.rs` 规格残留）→ `527785a`（文档：同步 D-04/D-06 裁定，重写批次 C 任务书，P08 提前到批次 C）→ `5c90b35`（M3 批次 B：C08–C10 + P01/P04）→ `0977c6e`（文档：批次 B 落地对账 v1.3 追记 C）→ `7f2cca5`（修 QA 报的 D-01～D-06 六个缺陷）→ `50d9eeb`（文档：QA 复核对账 v1.3 追记 D，4 条裁定）→ `5901521`（合并重复的 `Clock` trait 并补单调时钟，同时带上 QA 严过关为 D-04/D-06 收口的四个验收文件）→ `84c7783`（文档：补 Q3 三条补充与批次纪律防事故条款）→ `a935bf4`（文档：定稿 `monotonic_ns` 为 `u64`，落实 P03/P06/P08 修订并追加第 6 条护栏规则）。**QA 对 M3 批次 A 的独立验收已完成：ROUTE NoOne，D-01～D-06 六条缺陷全部关闭并复现验证**；QA 对 M3 的整体验收仍在进行。
