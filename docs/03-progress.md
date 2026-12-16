# 烛龙浏览器 — 当前进度与断档对账

> 这份文档是多次「积分不足导致会话断档」之后的**单一真相来源**。
> 数字只认运行时实测，不认静态计数或成员自报；事实只认提交与代码，不认文档转述。

| 项 | 值 |
| --- | --- |
| 快照日期 | 2026-12-16 |
| 当前 HEAD | 「AI 和人可以用的一期」结项：PRD `33-phase1-prd.md` → 设计 `34-phase1-design.md`（D-199~D-222）→ 工程师 T01~T04 八批 `a35423f`…`bf978bb` → QA 自造 `qa_yan_t05_*` 40 例 `ROUTE: NoOne`；见 `git log -1` |
| 远程 | `origin/main` 原同步至批次 3 结项 `32805ae`（基线 2617）；本次收尾把一期工程师 8 批 + QA 向量 + 文档整体推送同步 |
| 全量测试基线 | **2689 通过 / 0 失败 / 7 忽略**（2026-12-16 `RUSTFLAGS='--cfg getrandom_backend="windows_legacy"' cargo test --workspace --offline -j 2` 实测、退出码 0；批次 3 结项 2617 → 一期工程师 T01/T02/T03 +11 = 2628 → T04 四批 +21 = 2649 → QA 自造 40 例 = 2689；忽略项 7 不增。QA 用 worktree 检出一期起点 `32805ae` 跑出 105 行单窗行为指纹，当前 HEAD 逐字相等；12 张受控 PNG（zhulong 11 + taskcenter 1）`git hash-object` 全 SAME） |
| 里程碑 | **M0–M8 全部完成**（均 QA `ROUTE: NoOne` 结项）；**M6B 完成**（2026-12-07：用户批准 `boa_engine = "=0.22.0"`，Boa 0.22 真实 JS 引擎适配器 + 页面内联 `<script>` 自动执行 + `--no-js` + 兼容冒烟与耗时基线；QA 自造 21 例对抗，Round 1 `ROUTE: NoOne`）；M7 语义完成；M8 扩展完成；**四组并行增强全部完成**（CSS 布局补齐 / GUI 消费增量 API / 字体文本质量 / 浏览器实用小功能，均 QA `ROUTE: NoOne`）；**内核渲染/解析缺口补齐完成**（表格 auto 列宽 + border-collapse + 1px 接缝小数滚动修复，QA 自造 17 例 `ROUTE: NoOne`）；**批次 1 grid 布局完成**（Display 末尾追加 Grid/InlineGrid + 显式 px/%/fr/auto 轨道 + gap + 自动/显式放置 + 增量安全门；QA Round1 抓 1 个真 P0「fr/auto 混合收缩固定轨」→ 修复 → Round2 10 例扩散全绿，`ROUTE: NoOne`）；**批次 2 缩放/滚动条/接缝根治完成**（Ctrl+±/0 外壳层位图缩放 + 交互态滑块拖动 + 整数滚动接缝根治，G5 绘制层零 diff 承诺书面解禁仅限增量 region 分支；QA 25 例 + 三档运行时拖动 4 例 `ROUTE: NoOne`）；剩余批次（多窗口/X11、CLI 脚本 DOM 回灌、M7/M8 遗留、R31/N21 真机）按用户裁定继续；G11 远端模型客户端、M8 的 H07-b 迁移执行 / H05-b 白名单扩展为 P1/P2 未做；M9 未开工 |
| 依赖 | 30 个自有 crate + **用户批准的两枚第三方闭包**：`wasmi = "=0.32.3"`（仅 `zl-wasm`）与 **`boa_engine = "=0.22.0"`（仅 `zl-js-boa`，U-M6B-1）**；`Cargo.lock` 里 `source =` 157 行，逐包核验全部落在 wasmi ∪ boa 双闭包内（D-44/D-45 判定口径；QA 用自写解析器独立核对 + 假包负例拦截实证） |
| `unsafe` 白名单 | 仅 `zl-platform/src/win32.rs`（25 处 `// SAFETY:`，M8 新增 1 处 RtlGenRandom 熵源）与 `zl-platform/src/schannel.rs`（14 处 `// SAFETY:`）；白名单外实际 unsafe 代码 0 处；M7/M8/M6B 新增 crate 全部 `forbid(unsafe_code)`（含 `zl-js-boa`，宿主回调走 D-46 零 unsafe 桥接） |

## 一句话结论

浏览器已经能在桌面上打开窗口，**明文 `http://` 与加密 `https://` 都实测可访问公网**；网络上下文（Cookie / 缓存 / HSTS / 重定向 / 主体隔离）、GB18030 中文解码、CFF 字体解析、无窗口 headless 降级均已落地。2026-11-28 补上了 TLS 生产接线（`NetworkContext::new()` 装 `zl_net::tls::provider()`，走系统信任链），并顺带修好了公网证书链跨 TCP 段时的握手残帧丢失问题。**2026-11-29 完成 M4 增量渲染**（DOM 脏集 → 增量样式 → 增量布局 → 增量绘制），增量结果经 QA 独立对抗验收与全量逐节点/逐字节/逐像素相等。**2026-12-03 完成 M5 任务内核**：三批（JSON / 状态机 / 权限审批 → Document / 就绪队列 / 配额 / 步执行器 → Kernel / Headless / 多窗口 / CLI task / 任务中心 / 模式切换）全部 QA `ROUTE: NoOne` 结项。**2026-12-03 完成 M6 脚本骨架**（用户裁定「先搭骨架、引擎延后」）：4 个新 crate（`zl-ipc` 13 字节帧协议 / `zl-js` ScriptEngine trait + 诚实桩 / `zl-webapi` R-L1-a 布局标注绑定 / `zl-scripthost`）+ 内核 IPC 集成与崩溃隔离，QA Round 1 抓出 2 个真实缺陷（spawn 漏握手、JobObject 挂载无降级）修复后 Round 2 `ROUTE: NoOne`，基线 1780 / 0 / 6。**2026-12-05 完成 M7 语义**：两个新 crate（`zl-semantic` 规则提取/快照/模型闸门、`zl-kb` 追加式 JSONL 知识库）+ `render_need` 规则引擎 + Semantic 执行器/人接管 + 面板/CLI；QA 自造 52 例对抗，Round 1 抓出 5 个真实源码缺陷（快照编号回链、NeedsLayout 误判、模型预算跨步、连续升级计数、升级原因码）修复后 Round 2 `ROUTE: NoOne`，基线 1912 / 0 / 6。**2026-12-07 完成 M8 扩展**：用户批准唯一第三方依赖 `wasmi`（`=0.32.3`），三个新 crate（`zl-api` 方法表/令牌/本地服务、`zl-mcp` JSON-RPC 工具面、`zl-wasm` 沙箱提取器）+ 网络上下文导出导入 + KB schema 冲突处理；QA 自造 72 例对抗 + 14 个 wasm 夹具，Round 1 抓出 1 个真实源码缺陷（kb 读写授权串线）与 3 项口径/CI 问题，修复后 Round 2 `ROUTE: NoOne`，基线 2123 / 0 / 6。**2026-12-07 完成 M6B 真实 JS 引擎**：用户批准第二枚第三方闭包 `boa_engine =0.22.0`（仅 `zl-js-boa`），适配器 `forbid(unsafe_code)`、宿主回调 thread_local 零 unsafe 桥接（D-46）、GC 根 + 句柄表（D-47）；页面内联 `<script>` 按文档顺序经既有 IPC 自动执行，单段失败隔离，可经 `Dom.Set` 写回内核 DOM；`--no-js` 可关；兼容冒烟与耗时基线落盘（未复测第三方基准）；QA 自造 21 例对抗，Round 1 `ROUTE: NoOne`，基线 2145 / 0 / 6。**2026-12-08 打通脚本 DOM 与渲染**（`doubao` 分支）：脚本写回后的 DOM 不再丢弃，`open`（窗口 / 离屏）与 `render` 统一用 `Page::from_dom` 在这棵树上布局绘制；容器与脚本来源改从内核文档自身的 DOM 取，消除"再解析一遍导致节点编号错位"的隐患；新增 3 条合流回归（改 DOM 必变产物、静默脚本逐字节一致、离屏同样生效），本轮实测 2226 / 0 / 6。剩余最大缺口是**代理未接**与**GUI 外壳尚未消费增量 API**。**2026-12-08 出初始可分发版**：`dist\` 打包 `烛龙浏览器.exe`（可执行文件名含 `browser`/`烛龙浏览器` 时，首参不是子命令就自动补 `open`，双击即开窗，也可带网址或文件）、`zhulong.exe`、`zhulong-script.exe` 与 `examples\`；解压到仓库外独立目录实测开窗并渲染本地首页与 `https://example.com`，`zhulong.exe` 无参数仍打印用法（`qa_m6_cli` 4 条与 `m6b_script_dom_merge` 3 条回归全绿）。**2026-12-08 修地址栏打不开裸域名**（用户报「输入 www.baidu.com 无法打开」）：根因是地址栏沿用了命令行 `resolve_target` 的「没协议就是文件」口径，且本地页起的窗口没有网络会话；新增 `resolve_address_input`（裸域名补 `https://`、真实文件与盘符路径仍按文件）供地址栏与浏览器入口使用，`open` 命令改为窗口形态一律带会话；新增 `m7_address_input` 4 条回归（含本机 TCP 服务器实证本地窗口经地址栏打开网址），`qa_m2_shell` 20 条与 `qa_address_bar` 18 条全绿。**2026-12-09 L1 布局补齐第一组落地并完成独立复核**（`7eb9ce0`，PRD `docs/16-layout-prd.md` / 设计 `docs/17-layout-design.md`）：表格（标签识别、行组穿透、`colspan`/`rowspan` 占位、span 夹取、嵌套表格、`th` 默认加粗居中）、flex `align-self` 全链路与 `row-reverse`/`column-reverse`/`wrap-reverse`（正向算逻辑坐标、物理单次镜像、`Line.items` 保 DOM 序）、容器滚动 API（偏移存 `Page`，绘制与命中共用视图变换，滚动条仍 10px 占位）。复核口径：全量 **2290 / 0 / 6**（231 套件，含工程师 2263 与 QA 独立 27 例）；十页 `PAGES` 未加表格页、PNG 逐字节零变化；表格 PNG 独立基线缺文件即失败；`qa_l1_redline` 锁 `Cargo.lock` 157 行与白名单外零 unsafe；另用 release 二进制独立渲染 `examples/m2-table.html` 与自造探针（row-reverse 红块 x=268 贴右、绿块 x=208 在其左；滚动容器 200×80 子层 200 高被裁、横向 300 宽溢出）确认几何与绘制一致。已知边界：表格为**占位语义**（列宽均分、`rowspan` 高=所跨行高之和、跨行内容不重排，内容超高会溢出），表格/滚动容器在增量路径整树降级。**2026-12-09 可用性第一批落地**（`0ab2929`）：外链样式表——`<link rel="stylesheet">` 支持本地相对路径、绝对 URL 与 `file://`，URL 页按 `final_url` 解析并经会话加载，按文档顺序与 `<style>` 合并层叠，`media=print` / `disabled` 跳过，取不到静默降级，`reload_stylesheets` 用首次取到的原文重放、不在重排时再发网络请求；脚本写回 DOM 的 `page_from_dom_with_css_for_window` 同样带解析器。滚轮按指针分派——`Page::scrollable_container_at` 沿 DOM 祖先链找最内层可竖滚容器，容器优先、到头把余量交给整页（外壳已接，不再是「滚轮仍滚整页」）。复核中发现并修掉一个老 bug：`wheel` 用「夹取后的值」跟「已改过的 `self.scroll`」自比，恒为 false，窗口从不因滚轮重绘（等于滚轮失效）。实测全量 **2299 / 0 / 6**（233 套件，新增 asset_css 5 条 + wheel_container 4 条），十页 PNG 逐字节零变化；release 二进制独立渲染本地外链探针、`examples/m2-style.html` 与 `https://www.ruanyifeng.com/blog/`（浅黄底与标题来自站点 CSS）确认生效。已知边界：`@import` 与复杂 `@media` 未实现，`body` 背景不铺满画布（只认 `html` 背景），`border-radius` 不出圆角。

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
| 2026-11-28 | 工作区 | 重新构建 release（旧包是 M3 之前的）；桌面启动验证；公网 HTTP 实测；**HTTPS 生产接线 + 握手残帧修复** |
| 2026-11-28 | 提交 | `0d1e20c`（HTTPS 代码）、`1d8d54a`（文档：新增本页、README 同步到 M3） |
| 2026-11-29 | M4 | 架构设计 §7.11.1（架构师）；D01–D04 实现（工程师，`c29ffaa`）；QA 独立对抗验收 Round 1 抓出 3 个 P0 → 修复 → Round 2 全绿，`ROUTE: NoOne` |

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
| `cargo test --workspace --offline` | 1102 通过 / 0 失败 / 3 忽略（3 条 ignored：窗口上屏、平台 trait 占位、P06 SChannel 握手）；M4 前基线 1071，净增 31 |

## 现在能 / 现在不能

**能**
- 本地 HTML/CSS 渲染、中文显示、窗口交互、PNG 导出、`dom` / `layout` 快照导出
- `http://` 与 `https://` 真请求，经过网络上下文；Cookie、缓存、HSTS、重定向（最多 5 跳、跨域剥 Cookie）、主体隔离
- HTTPS 走 Windows SChannel **系统信任链**（`skip_certificate_validation: false`，生产路径零调用 `for_local_test`）；非 Windows 继续明确报 `Unsupported`
- 中文路径/查询的百分号规范化编码；GB18030/GBK 解码；gzip / DEFLATE / zlib 解压
- 从本地文件启动的窗口：本地链接可以自由跳转
- 无图形会话时自动降级为离屏渲染（退出码 0）
- **增量渲染（内核 API）**：DOM 脏集 → 增量样式 → 增量布局 → 增量绘制；
  `Page::relayout_dirty()` 返回需重绘的视口矩形，`Page::set_scroll()` 只重画露出区域；
  增量结果与全量逐节点/逐字节/逐像素相等（QA 独立对抗验收，10 例全绿）
- **任务内核（M5）**：`zhulong task` 六子命令、Task 状态机与终态、时间线导出、权限矩阵与审批流、
  就绪队列、配额计量、任务 Document、Headless 渲染、多窗口与任务中心
- **脚本骨架（M6）**：脚本在独立进程运行（`zhulong-script`），与内核经自研 13 字节帧 IPC 协议通信；
  `ScriptEngine` trait 可注入（`stub|fake|boa` 三实现可选，桩对未知 JS 明确报 `UnsupportedByStub` 不假成功）；
  Web API 绑定层强制元数据（`zhulong webapi --list` 可查），R-L1-a 布局依赖全名单标注，
  几何调用在内核留痕（`LayoutDependency` + 原因码，M7 语义引擎的输入）；
  **脚本进程崩溃不影响内核与 GUI**（QA 真实 kill 进程实测）；`zhulong ipc --trace` 可打印帧
- **语义引擎（M7）**：`SemanticSnapshot` v1 九分组（标题/地标/大纲/正文/链接/表单/表格/图片/附加），每条带 `NodeLocator{doc,node,revision,path}` 可回链 DOM；规则提取不接大模型（`LanguageModel` trait 注入、`NoModel` 默认、三调用点零请求），模板几何需求走 `NeedsLayout` 升级信号；`render_need` 按 R-L1-a~e / R-L2-a~c 八规则决定 Semantic→L2 临时升级、步末降级，命中规则时行为与 Headless 逐字节一致；人可经任务中心「在窗口中打开」接管而不改状态；知识库按主体命名空间隔离、追加式 JSONL + 启动重建索引、五操作齐备、记录可回溯到快照与节点；`zhulong kb query/export` 可查可导。语义模式默认跳过布局与绘制，不触发规则的页面导出无 `layout.json`/`frame.png`
- **扩展体系（M8）**：`zhulong api --stdio/--port 7601 --token <令牌>` 提供本地 JSON Lines 服务（TCP 只绑 127.0.0.1、必须令牌鉴权）；方法表宏编译期强制「名称/参数/副作用/能力/作用域」五要素，`dispatch` 为唯一分发入口，副作用走异步审批；`zhulong-mcp`（bin）提供 JSON-RPC 2.0 stdio 工具面，`tools/list` 从方法表生成；`zl-wasm` 用 wasmi 0.32.3 解释执行 Wasm 提取器（只读时钟白名单、越权导入加载期拒绝、fuel/内存计量入 Task 配额），输出并入语义快照 `extras`；网络上下文可克隆/导出/导入（导出走人审批）+ 事件日志 JSON Lines；KB 同名 schema 版本冲突拒绝并提示迁移，记录在 API 五方法均已接线；`zhulong kb migrate` 仅人显式触发（P0 阶段给指引，迁移执行属 P1）
- **真实 JS 引擎（M6B）**：`--engine boa` 用 Boa 0.22（纯 Rust，用户批准的第三方闭包）执行真实 JavaScript；
  页面内联 `<script>` 由 `zl-html::script_sources` 按文档顺序收集、经既有 IPC 送脚本进程执行，
  单段失败隔离（只写时间线、不升级 Task 失败）；`defer` 同义、`async`/外部 `src`/非 JS MIME 一律留中文事件不静默丢弃；
  脚本可经 `document.createElement/appendChild` 写回内核 DOM（`Document.revision` 增加）；
  `zhulong open --no-js` 一键关闭且产物与无脚本对照逐字节一致；
  兼容冒烟与耗时基线见 `docs/m6b-compat-smoke.md` / `docs/m6b-timing-baseline.md`（未复测第三方基准、不设性能阈值）

**不能（明确边界，不是「不知道」）**
- 代理：你给的 `http://127.0.0.1:7890` 只在 `ProxyConfig` 数据结构里，HTTP 客户端 v1 明确不支持代理；实测能通是当前环境直连可达
- 从**本地首页**点 `http(s)` 外链：因为没有网络会话，只提示「暂不支持网络，无法打开」；只有用 URL 启动的窗口才能继续点外链
- **GUI 外壳尚未消费增量 API**：外壳仍走全量 `Page::paint`，界面上看不到增量带来的提速（M4 只交付了内核能力）
- 完整 ES 兼容与 Test262 全量承诺、表格布局、flex reverse / `align-self`、容器内滚动、GPU 合成、字体回退链、GPOS 整形
- Linux 真机窗口（X11 后端 P11 未实现）；本机无真实 CFF 中文字体，Noto Sans CJK / 思源黑体需国产 OS 真机验证（R31 / N21）
- **M5 已全部完成**（批次 A/B/C 均结项）：任务内核、Headless、多窗口、CLI `task` 六子命令、任务中心、模式切换、审批鉴权均已落地并通过 QA 独立验收
- **M6 引擎边界已解除**（M6B）：历史边界「引擎本体未接、仅 `stub|fake`」自 `9a891cc` 起不复存在；M6B 遗留 P1 为外部脚本 `src` 真实加载（M6-20-e）、句柄/启动优化（M6-19-e）、兼容矩阵扩展（M6-21-d）
- M8 已完成；H07-b 迁移执行、H05-b 白名单扩展为 P1 未做，Wasm 单次提取 ABI 不支持图灵完备逻辑（已登记口径）；M9 云端——未开工；M7 的 G11 远端模型客户端与 `zhulong model test` 为 P2 明确未做（本轮不接真实大模型）

## 已知缺口按优先级

| 优先级 | 缺口 | 影响 | 建议 |
| --- | --- | --- | --- |
| ~~高~~ **已修复** | ~~HTTPS 后端未装配~~ | 已解决：接线点在 `NetworkContext::new()`（`crates/zl-netctx/src/context.rs:307`），不是 `DocumentLoader`；附带修复 `crates/zl-platform/src/schannel.rs` 的握手残帧丢失 | 已提交 `0d1e20c` |
| 高 | 代理未接 | 需要代理的环境无法上网 | HTTP 客户端实现 `ProxyConfig`，至少支持 HTTP CONNECT 隧道 |
| 中 | **GUI 外壳未消费增量 API** | M4 能力无法在界面上兑现，交互改动仍是全量重排 | 把外壳的「内容变化」路径切到 `relayout_dirty` + `set_scroll`；快照基线需同步评审 |
| 中 | 本地首页外链不可点 | 演示体验割裂 | 本地启动时也建一个 `Session`，或点外链时按需建会话 |
| 中 | R31 真机验证缺口 | P03 只证明自造 CFF 字节可解析 | 需要 ≥1 台国产 OS 桌面机 + ≥1 台服务器/容器环境（N21） |
| 中 | X11 后端未做 | Linux 桌面版无法开窗（headless 可用） | P11 独立立项，约 800–1200 行手写 FFI |
| 低 | README 与架构文档口径滞后 | 误导后来者 | 本页 + README 已按本次整理更新；架构文档的裁定原文保留，不重写历史 |
| 低 | QA 观察到的握手边界理论风险 | 未触发，无失败证据 | `SEC_E_INCOMPLETE_MESSAGE` 分支先 drain 完整记录再 continue；若握手消息跨多条 TLS 记录且 SSPI 要求重发先前字节，理论上有风险。遇到分片握手站点失败时优先排查此处 |

## HTTPS 修复明细（2026-11-28，已提交 `0d1e20c`）

| 文件 | 改动 |
| --- | --- |
| `crates/zl-netctx/src/context.rs` | `NetworkContext::new()` 里 `HttpClient::new().set_tls_provider(zl_net::tls::provider())`——所有网络上下文 client 的唯一构造点；**不改 `HttpClient::new()` 默认无后端语义**，保留原有 Unsupported 测试 |
| `crates/zl-platform/src/schannel.rs` | 握手记录对齐：按 TLS 记录头（5 字节）切分，只把完整记录喂给 ISC，残帧留存拼接；补 `SEC_E_INCOMPLETE_MESSAGE`；新增两个纯安全辅助函数 `read_handshake_bytes` / `take_complete_records`，**未新增 unsafe 块** |
| `crates/zl-kernel/tests/document_loader.rs` | 「https → Unsupported」测试改为先 `set_client(HttpClient::new())` 显式换回无后端客户端，保留错误分类护栏的原意，不再依赖平台/网络 |

**为什么需要第二处修复**：接线后公网 https 仍稳定失败 `0x80090308`。诊断发现一次 TCP 读只拿到 ServerHello + 半条 Certificate 记录，旧循环 `pending.clear()` 丢掉残帧，下一轮 SSPI 收到证书中间字节而非 TLS 记录头。修复前 10 次仅 3 次成功，修复后工程师 12/12、QA 8/8、主理人 1/1 成功。

**验收**：全量测试 1071 / 0 / 3 不回退；零第三方依赖（15 包、`source =` 0 行）；unsafe 仍在白名单内；公开 API 零改动；QA 对 TLS 记录边界做了 14 项断言（含畸形长度、残帧跨读、2000 条零长记录不死循环），`ROUTE: NoOne`。**非 Windows 未实机验证**——本机只装了 `x86_64-pc-windows-gnu` target，该项依据是静态源码检查 + 未改动的桩代码 + 原有测试全绿。

## M4 增量渲染明细（2026-11-29，代码已提交 `c29ffaa`）

| 文件 | 改动 |
| --- | --- |
| `crates/zl-dom/src/dirty.rs`（新增） | `DomEdit` / `DirtySet` / `Dom::diff` / `DirtySet::from_edit` / `covers` / `full`；`lineage` 世系号（同世系下标即身份，跨世系整树降级）；`parent_checked` 统一收口父指针边界 |
| `crates/zl-dom/src/lib.rs` | `Node` 加 `PartialEq`；`Dom` 手写 `Default` 注入 `lineage`；新增 `revision()` / `lineage()` / `set_text` / `set_attr` / `remove_attr`；`alloc`/`detach`/`append`/`insert_before` 成功变更后递增 revision |
| `crates/zl-css/src/style.rs` | 抽出私有 `compute_one`（全量与增量共用同一套三遍层叠，杜绝两套算法漂移）；新增 `compute_styles_dirty` |
| `crates/zl-layout/src/incremental.rs`（新增） | `layout_incremental` + `ReuseEntry`；安全门内复用干净子树并平移；文档级发现非零 margin/float/flex/定位/裁剪等即整树全量 |
| `crates/zl-paint/src/region.rs`（新增） | `paint_tree_region` 只重绘脏区；私有 `ClippedSink` 按脏区裁剪文本写入（未改 `TextEngine` 公开 trait） |
| `crates/zl-paint/src/lib.rs` | 文本分支按 region 裁剪（此前只做相交判定，跨边界文本会被二次合成变暗）；`Canvas::scroll_by` |
| `crates/zl-engine/src/lib.rs` | `Page::relayout_dirty()` / `Page::set_scroll()`；私有 `last_dom` / `last_revision` / `styles_dirty` 字段；18 个旧公开方法零改动 |
| `crates/zl-engine/tests/m4_incremental.rs`（新增） | 工程师侧对照测试（B10 十页 × 四类扰动） |
| `crates/zhulong/tests/qa_m4_incremental.rs`（新增） | **QA 独立验收套件**，10 例，裁判为全新 `Page::load` 的全量路径 |

**核心难题的解法**：`Dom` 是 arena（`Vec<Node>` + `NodeId` 下标），节点增删会让旧 `NodeId` 失效，脏集无从对齐。解法是 `lineage` 世系号——同世系内槽位永不回收/重排（源码已满足的不变量），故下标即身份、可做细粒度脏集；跨世系（两次独立解析）直接 `full_rebuild=true` 全量重算，不猜跨 arena 的等价关系。

**设计落地的一处必要偏差**：§7.11.1 假设可「克隆 prev_dom」，但 `Page` 原本没有旧 DOM 快照可取，不带快照时 `diff` 变成「改后的 DOM 与改后的自己比」，实测漏掉全部样式变更。工程师加了私有 `last_dom` 字段补上，公开 API 零改动。

**QA Round 1 抓出并已修复的 3 个 P0**（重复 4 次失败集合稳定，非测试问题）：

1. **孤儿节点 diff 越界 panic**——`alloc` 未 `append` 的孤儿 id == `prev.len()`，`Dom::parent` 裸下标越界。修复：统一走 `parent_checked`，越界按 H 节置 `all=true` 保守降级。
2. **`set_scroll` 残留 fixed 元素鬼影**——`scroll_by` 把 fixed 像素一起搬走，但待重绘区只并入新位置，旧位置没清没补。修复：待重绘区并入「露出边条 ∪ fixed 新位置 ∪ 被搬走的旧落点」，先一次性清底色再只调一次 `paint_tree_region`。
3. **区域外二次绘制文本致像素变暗**——文本分支漏按 region 裁剪，抗锯齿像素被画两遍。修复：私有 `ClippedSink` 按脏区裁剪写入；`paint_tree_region` 去掉「region 外扩 1px」，写入严格限制在调用方传入的 region 内。

**一次夹具纪律的正面案例**：Round 2 中 QA 自己的夹具暴露不等价构造（oracle 侧只改 `<style>` 文本，mutate 侧却新增行内 `style`）。工程师**拒绝**用「实现偷偷忽略 style 属性」凑绿，按纪律报回 QA，由 QA 修正后复验——**宁可暴露问题也不让实现迁就测试**。

**验收**：全量测试 1102 / 0 / 3（M4 前 1071，净增 31）；QA 独立套件 10 例，连续 4 次 10/10；B10 `render_regression` 未设 `UPDATE_SNAPSHOTS` 1/1 通过；零第三方依赖（15 包、`source =` 0 行）；零新增 unsafe；公开 API 零改动；QA `ROUTE: NoOne`。

**已知边界（非缺陷）**：① `Page` 层「跨世系 `relayout_dirty`」不可达——公开 API 没有替换整棵 `Dom` 的入口，只在 D01 层验证；② 容器内滚动是既有不支持项；③ **外壳未接增量 API**（架构裁定 Q2），M4 能力目前只作为内核 API 存在。

## 文档地图

| 文档 | 内容 | 状态 |
| --- | --- | --- |
| `README.md` | 快速开始、能力清单、平台支持、已知限制 | 本次已更新到 M3 口径 |
| `docs/00-overview.md` | 设计阶段汇总、9 个里程碑、待决清单、裁定与对账原文 | 历史裁定保留，顶部状态与提交链本次已同步 |
| `docs/01-prd.md` | PRD：Task 模型、执行主体、三种运行模式、子系统需求 | 需求文档，未随实现改动 |
| `docs/02-architecture.md` | 架构 v1.3、任务分解、§7.10 批次 A/B/C 对账、风险 R1–R31、待明确 N1–N21 | 实现基线，裁定原文保留 |
| `docs/03-progress.md` | **本页**：当前进度、实测、缺口、断档对账 | 每次里程碑收尾时更新 |
| `docs/04-m5-prd.md` | M5 增量 PRD（许清楚，561 行） | 批次 A 依据，已入库 `39e611a` |
| `docs/05-m5-design.md` | M5 增量架构设计（高见远，**v1.3 + D-14**，2524 行） | 三批依据，已入库 `39e611a` |
| `docs/06-m5-batch-a-signoff.md` | M5 批次 A 协调与验收结论（一页纸） | 2026-12-01，已入库 |
| `docs/07-m0-m5-open-issues.md` | M0–M5 遗留问题梳理（23 项，带事实依据） | 2026-12-02，已入库，本页收尾时回写终态 |
| `docs/08-m6-prd.md` | M6 脚本骨架 PRD（12 P0 / 6 P1 / 3 P2） | 已入库 |
| `docs/09-m6-design.md` | M6 架构设计（D-15~D-18） | 已入库 |
| `docs/10-m7-prd.md` | M7 增量 PRD（14 P0 / 1 P2，D-19~D-24 已落地） | 已入库 `d173128` |
| `docs/11-m7-design.md` | M7 架构设计（5 任务 A/B/C，D-25~D-29 追记） | 已入库 `d173128` |
| `docs/12-m8-prd.md` | M8 增量 PRD（9 P0 / 3 P1 / 2 P2，D-30~D-36 已落地） | 已入库 `730915b` |
| `docs/13-m8-design.md` | M8 架构设计（5 任务 A/B/C，D-30~D-42 裁定，v1.2） | 已入库 `730915b`/`bb4d10f` |
| `docs/14-m6b-prd.md` | M6B 增量 PRD（10 P0 / 3 P1 / 3 P2；U-M6B-1~3 用户裁定 + 19 项覆盖表） | 已入库（本次收尾） |
| `docs/15-m6b-design.md` | M6B 架构设计（12 任务 T01–T12，D-43~D-53 裁定，133 包名双闭包清单） | 已入库（本次收尾） |
| `docs/m6b-compat-smoke.md` / `docs/m6b-timing-baseline.md` | M6B 兼容冒烟清单与耗时基线（含已知边界与工具链登记） | 随代码提交 `9a891cc` 入库 |
| `class-diagram.mermaid` / `sequence-diagram.mermaid` | 平台层类图与时序图 | 随 v1.3 产出 |

## M5 批次 A 落地实测（2026-12-02）

| 项 | 实测值 |
| --- | --- |
| 全量测试 | **1482 / 0 / 3**（主理人后台独立跑，awk 遍历 `test result:` 各字段求和，与工程师自报一致） |
| 编译 | `cargo test --workspace --offline --no-run` 零错误（`fefba3c` 修复 429 残留后） |
| 依赖 | `Cargo.lock` 17 包、`source =` **0 行**：零第三方依赖成立 |
| `unsafe` | 仍仅 `zl-platform/src/{win32,schannel}.rs` 白名单内，未新增 |
| 终验缺陷 | D-1（时间刻度 7_000→7_000_000 ns）、D-2（恒真式→真覆盖验证）、护栏过强三项已修；**QA Round 2 判 `ROUTE: NoOne`，批次 A 结项**（判定基于代码审阅 + 三方实测，未做变异实测，详见 `docs/06-m5-batch-a-signoff.md`） |
| 关键缺口 | 审批人鉴权须由内核在 `ApprovalLog::decide()` 前完成（批次 C 补）；任务终止/内存只有阶段边界保证（R-M5-1/2） |

**429 断档处置教训**：连续中断后用「只读核查 `git diff`/`git status` → 精确恢复成员 → 不覆盖工作区」处理，未丢失任何在途改动。中断前成员已写入的修改经逐文件 diff 判断去留，其中两个半成品（函数边界残留、字面量溢出）由工程师精确修复并提交 `fefba3c`。**教训重申**：基线只认运行时实测；任何成员自报都需独立复核后才写进本页。

## M5 批次 B 落地实测（2026-12-02）

| 项 | 实测值 |
| --- | --- |
| 代码提交 | `9d6b57c`（14 文件 / 2003 行）、`4a16b23`（2 测试文件 / 274 行）、`d816349`（注释） |
| QA 独立验收提交 | `49a9dcf`（3 测试文件 / 858 行 / 37 例），判 `ROUTE: NoOne` |
| 全量基线 | 1482 → 1538（批次 B 代码，+56）→ **1575**（+QA 37 例），0 失败 / 3 忽略，主理人 awk 精确求和与 QA 一致 |
| 落地能力 | E10 Document（Semantic 无布局、`ensure_layout` 逐节点等全量、demote 先出产物、elevate 只升不降）、E11 就绪队列（priority desc + seq asc、不抢占、并发峰值）、E12 配额计量（平台测量/调度判定分工、Win32 Job Object、降级路径）、E13 步执行器（D-14 `StepContext` 泛型、每阶段 checkpoint、真实单调时钟验收） |
| 护栏 | `cargo test -p zl-platform --test cross_platform` 13/13；`IMPL_WHITELIST` 一字未改；`quota.rs` 零 unsafe、零平台 cfg |
| 红线 | `Cargo.lock` 18 包 / `source =` 0 行；unsafe 仅 `win32.rs`(25) / `schannel.rs`(12)，每处带 `// SAFETY:` |

**D-14 裁定**（批次 B 开工前，主理人）：`execute_step` 原签名 `&mut KernelState`（L5 `zl-kernel`、批次 C 才存在）与 `zl-sched`（L4）形成反向依赖。改为泛型 `execute_step<S: StepContext>` + `StepContext` trait 由 `zl-sched` 定义，`SchedError` 也在 `zl-sched`；`zl-kernel` 批次 C 实现该 trait。**教训**：派工前先检查签名里的类型在不在允许依赖的 crate 里——设计草稿里的前向引用是坑。

**本批验收口径**：QA-4 做了**变异实测**（自造 37 例独立向量，非复用工程师样例），比批次 A 的代码审阅口径更硬。一处并发假象已排除：QA 首次全量时主理人 cargo 进程同时跑，固定临时目录被并发清理致 1 例瞬态失败；单独重跑 + 两次干净全量均 0 失败，且该文件不在批次 B 提交内。**B-3 子进程终止的完整路径在本机因宿主禁止嵌套 Job 跳过**，QA 用公开 API 独立复现返回值核实跳过诚实（`AssignProcessToJobObject` 返回 `ERROR_ACCESS_DENIED(5)`，非掩盖实现缺陷）；Win32 实现本身完整。

## M5 批次 C 落地实测（2026-12-03，代码终态 `05a6786`）

| 项 | 实测值 |
| --- | --- |
| 代码提交 | `a664114`（19 文件 / +2736，E14–E18 实现）、`e584d9b` + `05a6786`（导出编号与主体身份修复 + 回归）；中间修正 `5421d77`（CLI 持久化 ID） |
| QA 独立验收提交 | `d8c4029`（批次 C 验收用例与任务中心 PNG 基线）、`d7f73f9`（QA5 独立对抗 3 文件 / 1078 行）、`d1b8efd`（M1 CLI 测试并行竞态修复） |
| 全量基线 | 1575 → 1658（批次 C 代码）→ 1684（QA + CLI 编号修复）→ **1687**（导出身份修复 +3 例），0 失败 / 6 忽略；主理人 awk 独立复核与 QA、工程师三方一致 |
| 落地能力 | E14 Kernel 任务内核（`StepContext` / `KernelState` / 11 个入口 + `HeadlessRenderer`）、E15 多窗口（`WindowSet::open/poll_any/close`）、E16 CLI `task` 六子命令、E17 任务中心（纯 div HTML，无脚本外链）、E18 模式切换（`switch_mode` + `ModeChanged{from,to,by}`） |
| 硬验收 | C-1~C-12 全部独立实测通过：GUI 与 Headless PNG **逐字节相等**（4,097,178 B）、T-02 四命令跨版本**逐字节一致**（`32fabc2` 旧二进制 vs 终态）、C-12 无权审批零副作用、M3 Kernel 既有 API 零回退 |
| 两次真实缺陷 | ① 连续 `task create` 都写 T-1（内核 ID 当持久化 ID）→ `5421d77` 修；② `task export T-2` 清单写 1、`--principal 2` 导出变 0 → `e584d9b` 修。均以磁盘落盘字节复验通过 |
| 终验判定 | QA5 Round 1 抓缺陷 ① → Round 2 过关但留 2 条 P2 → 主理人裁定 P2 是 CLI 漏填现成字段、非设计缺口必须现在修 → 定向复验 `ROUTE: NoOne`，**M5 整个里程碑结项** |
| 红线 | `Cargo.lock` 19 包 / `source =` 0 行；白名单外实际 unsafe 0 处（win32 24 / schannel 14 处 `// SAFETY:`）；`quota.rs` 零平台 cfg；`cross_platform` 13/0/0；`IMPL_WHITELIST` 与 `quota.rs` 相对 `32fabc2` diff 0 行 |

**M5 全程教训**：① 规格冲突优先级 = 裁定 > 类型定义 > 验收表 > 散文；② `execute_step` 原签名前向引用 `KernelState` 会从 L4 反向依赖 L5，D-14 用 `StepContext` trait 破解；③ 「写规则的人和测规则的人用同一套样例，全绿只证明自洽」——QA 每批都自造对抗向量，两批各抓出真实源码缺陷；④ 429 断档后用「只读核查 → 精确恢复 → 不覆盖工作区」，未丢任何在途改动。

## M6 脚本骨架落地实测（2026-12-03，QA Round 2 `ROUTE: NoOne`）

| 项 | 实测值 |
| --- | --- |
| 代码提交 | `efdbcc5`（四 crate + 内核集成）、`d4f7394`（工程师测试）、`d6d2294`（QA 对抗向量 7 文件）、`3abd7c8`（缺陷修复）、`52214c8`（spawn 冒烟） |
| 全量基线 | 1687 → **1780**（工程师 44 + QA 独立 47 + 冒烟 2），0 失败 / 6 忽略；工程师、QA、主理人三方实测一致 |
| 新增 crate | `zl-ipc`（13 字节帧协议 / Transport / Endpoint）、`zl-js`（`ScriptEngine` trait + 诚实桩 + `FakeEngine`）、`zl-webapi`（`BindingSpec` 元数据 + `bindings!` 三道防线 + R-L1-a 布局标注）、`zl-scripthost`（bin `zhulong-script`）；共 23 包，`source =` 0 行 |
| 硬验收 | 13 字节帧逐偏移字节断言（D-15）；12 并发请求不串线；R-L1-a 全名单 19 项双向比对零漏标；崩溃隔离真实 kill 进程后内核存活、并行 Task 产物逐字节一致；QA 自制最小 `ScriptEngine` 可注入工厂（引擎可替换性实证）；诚实桩对 11 种未知 JS 形态全部 `UnsupportedByStub` |
| QA Round 1 缺陷 | DEF-1（高）：`spawn_script_process` 漏发握手帧，脚本进程停在握手阶段（阴性对照钉死根因）；DEF-2（中）：JobObject 挂载被拒（宿主已在 job 内，错误码 5）时硬失败无降级。修复后 Round 2 全绿 |
| 裁定落地 | D-15 帧头 13 字节（修正架构 §2.4 历史笔误）；D-16 unsafe 白名单不扩大、M6 零新增 unsafe；D-17 基线「只增不减」口径；D-18 脚本事件走 `Timeline::push(NetEvent, data.category=...)`，不碰 M5 冻结的 `TimelineKind` 11 变体与三字段 `StepEvent::LayoutDependency` |
| 待批准 | JS 引擎本体（Boa / QuickJS / 自研三选一）= M6-19（P2），须用户逐项批准依赖后才开工；批准前通路保持 `stub\|fake` |
| 已知保留 | P1 骨架（DOM/事件/定时器/fetch/导航/TCP 骨架/配额终止/CLI 工具）代码已落（T04/T05），但 P1 判据未做独立逐条验收；P2 三项（M6-19/20/21）延后 |

## M7 语义落地实测（2026-12-05，QA Round 2 `ROUTE: NoOne`）

| 项 | 实测值 |
| --- | --- |
| 文档提交 | `d173128`（M7 增量 PRD + 架构设计 + D-19~D-28 裁定回写，3 文件 1201 行） |
| 代码提交 | 批次 A：`df2bccc`/`3df7834`/`c3bd041`/`a0f9c20`/`8318f2f`；批次 B：`ed0930f`/`46a3b57`/`f2fd871`；批次 C：`f9d8ed3`/`1be5097`/`5a7fb3c`/`b770150` |
| QA 提交 | `b335686`/`857f968`（首版 10 文件 50 例）、`c868c6d`（补验 2 例）、`6063e0d`（5 缺陷修复）、`3627fab`（D-29 兜底） |
| 全量基线 | 1860 → 1905（Round 1 +50 例，5 失败）→ **1912 通过 / 0 失败 / 6 忽略**，工程师、QA、主理人三方独立求和一致 |
| 新增 crate | `zl-semantic`（快照/定位/八组规则提取/模板/模型闸门）、`zl-kb`（Schema/追加式 JSONL/索引/查询/鉴权/导出）；25 包、`source =` 0 行 |
| 硬验收 | 快照九分组 + NodeLocator 四要素 + SCHEMA 双向审计（QA 注入假字段验证审计有效）；D-21 `<title>` 稳定 `html>head>title[0]` 且默认解析逐字节不变；八规则各正负例、无布局帧、`deny` 不伪造零尺寸；模型三调用点 NoModel 零请求/FakeModel 三条 `ModelCall`/按步重置预算；多任务交错事件按 TaskId 不串线；KB 1 万条重开索引一致、截断半行可用、namespace 拒绝不拼路径、跨主体真拒绝；九分组来源全部回填真实快照编号、交错桥接不串号 |
| QA Round 1 缺陷 | ① [高] KB 记录 `snapshot_id=None` 无法回链；② [中] `NeedsLayout` 被误判为运行错误；③ [中] 模型预算跨步累积、第二步静默；④ [中] 连续升级计数每步被清零、建议事件永不触发；⑤ [中] 升级记录缺稳定原因码。五例均有可复现断言与根因，修复后 Round 2 全绿 |
| 裁定落地 | D-19 标称视口 1280×800（按 Task 可覆盖）、D-20 数据目录跨平台、D-21 文档结构补全并列入口、D-22 隐藏元素保留并标注、D-23 `NeedsLayout` 定性为升级信号、D-24 G10 提 P0、D-25 依赖表补两项、D-26 `deny` 不伪造零尺寸、D-27 `title_locator` 入 SCHEMA、D-28 事件缓冲按 TaskId 归属、**D-29 快照编号走内核 `(task,doc)` 映射**（与 QA 护栏冲突时保护栏、不改测试口径） |
| 遗留（不阻塞） | `semantic_snapshot_ids` 内存态、每 `(task,doc)` 只留最新编号且不持久化（D-29 本地节点口径，重启回链/历史步需另做持久化）；`reset_calls()` 只在 `SemanticExecutor::prepare()` 调用，绕过执行器直调需自行重置；U-05 `timeline.rs` 注释「9/10 留给 M7」与 D-18 冻结相抵、按登记遗留不动冻结文件；G11（P2）未做 |

**D-29 的取舍值得记一笔**：主理人最初要求给 `SemanticSnapshot` 尾部加 `snapshot_id` 字段，工程师核实后发现与 QA 的三处护栏（完整 struct literal、16 键序断言、SCHEMA 双向审计）编译级冲突。裁定是**不改测试口径、改用功能等价的内核映射方案**——编号语义由 `Source.snapshot_id` 承载，K-A2 照样满足。这与 M4 的纪律一致：护栏是防漂移资产，不能为了让实现好写就放宽；QA 独立向量优先于实现便利。

## M8 扩展落地实测（2026-12-07，QA Round 2 `ROUTE: NoOne`）

| 项 | 实测值 |
| --- | --- |
| 文档提交 | `730915b`（PRD v1.1 + 设计 v1.0 + 架构回写，D-30~D-36）、`bb4d10f`（D-42 Wasm ABI 回写 v1.2）、`dbb615f` + 本页收尾提交 |
| 代码提交 | 批次 A：`536376f`/`c211e6d`；批次 B：`fd79a25`/`5d47898`/`fc47a9a`（D-42）；批次 C：`b85904d`；QA Round 1 修复：`2f58ba4` |
| QA 提交 | `b56e5bc`（13 个自编译 wasm 对抗夹具）、`f453046`（7 文件 69 用例 + 1 ignore）、`6633b68`（Round 2：3 文件 + 新夹具 `qa_bad_utf8`，移除 ignore，新增 3 例） |
| 全量基线 | 1912 → 1964 → 2018 → 2020 → 2046 → 2115（+QA 69/1 ignore）→ 2120（修复 +5）→ **2123 通过 / 0 失败 / 6 忽略**（移除唯一新增 ignore + 3 例回归），工程师、QA、主理人三方独立求和一致 |
| 新增 crate | `zl-api`（方法表宏 + 唯一分发 + 令牌注册表 + 行传输 + 本地服务）、`zl-mcp`（bin `zhulong-mcp`，JSON-RPC 工具面）、`zl-wasm`（wasmi 0.32.3 宿主 + 白名单 + 计量）；29 包、`source =` 41 行（全部在 wasmi 闭包内，QA 用 `deps_allowlist` 逐包核验 + 假包负例） |
| 硬验收 | 13 个自编译 wasm 夹具覆盖越权导入/伪造 ABI/越界读写/内存膨胀/fuel 烧干，全部被拒或计量；`tools/list` 与方法表逐项一致、`snapshot` 双通道逐字节相等（E-A5）；TCP 只绑回环 + 无令牌拒绝 + 超长行断开；令牌熵 48 批不重复、明文一次、无落盘、作用域矩阵双向；schema 冲突三差异三路径、migrate P0 人触发；KB 五方法读写鉴权矩阵；网络上下文导出三态（无审批/批准/拒绝）+ 导入隔离 + 事件日志 |
| QA Round 1 缺陷 | P0-1 [高] kb 读写授权串线：`KbBridge::new` 无条件校验 KbRead，只有 `kb:write` 的令牌调 insert/update/delete 被拒「无权读取知识库」——修复为 `KbAccess::{Read,Write}` 按操作拆分，旧签名保留走 Read；另修 3 项：fuel 消耗值入事件（§5.10）、非 UTF-8 输出归 `wasm_extract`、CI `check-deps` 白名单化 wasmi 闭包；Round 2 全绿 |
| 裁定落地 | D-30 wasmi 钉版本关特性、D-31 令牌仅内存态、D-32 TCP 回环 + 必须鉴权、D-33 Wasm 白名单仅只读时钟且不得直调 KB、D-34 计量两级、D-35 导出走既有审批流、D-36 显式迁移、D-37 批准 wasmi 0.32.3 + 17 包树（实测锁文件 41 行全在闭包）、D-38 win32.rs 不拆分、D-39 TCP 串行是显式约束、D-40 Capability::StepTask、D-41 wasm 夹具 rustc 编译入库、D-42 ABI 改 i64 打包（稳定 Rust 不支持 wasm 多值返回，sret 是编译器内部约定不可依赖） |
| 遗留（不阻塞） | H07-b 迁移执行 / H05-b 白名单扩展（P1）；D-42 ABI 单次 extract 不支持图灵完备逻辑（已登记口径）；引擎路线中期可评估 QuickJS-ng→wasm；R-0 起号、拒绝审批后需新建任务锚点、`kb.insert` 推断规格均为已登记口径；仓库根无 LICENSE 文件（README 声明 MIT OR Apache-2.0，需用户裁定是否补文件） |

## M6B 真实 JS 引擎落地实测（2026-12-07，QA Round 1 `ROUTE: NoOne`）

| 项 | 实测值 |
| --- | --- |
| 文档 | `docs/14-m6b-prd.md`（增量 PRD：U-M6B-1 Boa 0.22 逐项批准 / U-M6B-2 三项一起做 / U-M6B-3 双闭包不放宽 + 19 项覆盖表）、`docs/15-m6b-design.md`（12 任务 T01–T12 + D-43~D-53 裁定），随本次收尾入库 |
| 代码提交 | `9a891cc`（新 crate `zl-js-boa` + `zl-html/src/scripts.rs` + `zhulong/src/script_runner.rs` + `Dom.Set` 闭环 + 双闭包护栏 + CLI `--engine boa` / `--no-js`） |
| QA 提交 | 4 个测试文件 21 例对抗向量（`qa_m6b_vectors` / `qa_m6b_trait_contract` / `qa_m6b_closure` / `qa_m6b_semantics`），随本次收尾入库 |
| 全量基线 | 2123 → **2145 通过 / 0 失败 / 6 忽略**（工程师与 QA 双方独立落日志求和一致，忽略项不增） |
| 新增依赖闭包 | `BOA_CLOSURE` 133 包名逐包名显式清单（无前缀/通配放行）；`Cargo.lock` `source =` 157 行全部落在 wasmi ∪ boa 双闭包；QA 自写解析器独立核对 + 向真实锁文件文本插入假包（单独与三明治夹层两种向量）均被精确报出包名 |
| 硬验收 | 五类真实 JS 夹具逐类断言具体返回值（`default-features=false` 零命名特性即可跑通，运行期证据成立）；QA 自造 21 例（对象字面量属性链 / `Array.reduce` / 模板串 / 双递归 `fib(10)` / 浮点转换分支 / 单次求值多宿主回调 / 未托管对象中文 Type 拒绝）全绿，同夹具 `--engine stub` 全 `UnsupportedByStub`；`zl-js`/`zl-webapi`/`zl-kernel` 公开接口 diff 为 0（QA 自造最小 `ScriptEngine` 经 `EngineFactory` 编译期注入实证可替换）；三段页面失败隔离（退出 0 + 精确中文报告）；`--no-js` PNG 与无脚本对照逐字节一致；`TimelineKind` 11 变体与三字段 `LayoutDependency` 冻结零 diff；全仓真实 unsafe 仍仅 win32(25)/schannel(14)，`zl-js-boa` 零 unsafe |
| 耗时基线 | 工程师：脚本组中位 481.23 ms / `--no-js` 对照 421.98 ms；QA 复跑：508.84 ms / 415.7 ms——量级一致、记录真实可复现（`docs/m6b-timing-baseline.md`；**未复测第三方基准**，不设性能阈值） |
| 裁定落地 | D-43 关默认特性（Boa 0.22 无 `eval` 特性，PRD 旧措辞系版本猜测；`boa_parser` 无条件依赖 `icu_properties` 裁不掉，如实登记）；D-44 BOA_CLOSURE 133 包名；D-45 分闭包计数 + 并集命中口径（双闭包 18 包名交集使恒等式不成立，工程师修正、护栏强度不降）；D-46 thread_local + `Rc<RefCell<dyn HostContext>>` + `from_copy_closure` 零 unsafe 桥接；D-47 隐藏全局根数组 `__ZL_ROOTS` + 句柄表；D-48 `script_sources(&Dom)`；D-49 单段失败只写时间线不升级 `Failed`；D-50 可视差异走内核集成夹具；D-51 `--engine` 扩 `boa` + 负例改 `nope`（kernel 与 `spawn_smoke.rs` 两处，负例强度不降）；D-52 产物文件名；D-53 `set_interrupt` 保持默认空实现 |
| 已知边界 | ① CLI 渲染与脚本 DOM 是两份 DOM：页面脚本的 DOM 修改由内核集成夹具验证（revision + PNG），不回灌 CLI 渲染 PNG（`m6b-compat-smoke.md` §5 已知边界；QA P2 观察建议后续合并，呼应 R-8 用户误解风险）；② 外部脚本 `src` 只识别留中文事件不执行（M6-20-e P1）；③ 本机 Windows GNU 缺 `dlltool`/`as.exe`，工程师与 QA 均在**仓库外**注册表缓存做三处替换 + `RUSTFLAGS` 才可构建（未进仓库，`m6b-compat-smoke.md` §4 登记，具备完整 binutils 的机器可直接构建）；④ M6-19-e / 20-e / 21-d（P1）与 M6-20-f / 21-e / 21-f（P2）未做 |



## 第二组 GUI 增量渲染落地实测（2026-12-11，QA Round 2 `ROUTE: NoOne`）

| 项 | 实测值 |
| --- | --- |
| 文档 | `docs/18-shell-incremental-prd.md`（12 条 P0 / C1–C8 / 10 个待确认问题）、`docs/19-shell-incremental-design.md`（5 阶段 T01–T05 / 12 工作项 W01–W12 / D-77~D-90 裁定） |
| 代码提交 | `b3b069e`（外壳增量入口 `render_incremental` + `PaintStats` + `Page::repaint_region`/`container_scroll_entries` + 9 条自测） → `95cbb13`（P0 修复） |
| QA 提交 | `80aa9db`（15 条独立对抗向量）+ `b690303`（Round 2 同类隐患扩散 4 条），共 19 条 `qa_g2_independent.rs` |
| 全量基线 | 2299 → 2310（工程师 +11）→ 2326（QA +15、修复回归 +1）→ **2330 通过 / 0 失败 / 6 忽略**（QA 扩散 +4），忽略项不增；主理人在最终 HEAD 独立实测一致 |
| 真走增量证伪 | QA 自造 `GlyphProbe`（代理层逐方法计数、避免 `draw_styled` 默认转调二次计数）+ 脏区面积 < 视口 + `paint_stats` 区域路径 + 机械「变化像素 ⊆ 脏区」+ 与 fresh 全量逐字节相等，**三方交叉全成立**；反例确认滚回顶部不借全量蒙混 |
| QA Round 1 P0 | 半透明底色 `rgba(255,0,0,0.5)` 降级走 `full_repaint` 时复用带旧像素的持久画布，`color.over(旧像素)` 二次合成变暗（159376 字节不一致）；修复为 paint 前 `*content = Canvas::new(...)` 丢弃旧像素，与冻结 `render()` 全新画布语义一致；加强版断言与 fresh 全量差异字节数精确为 0 |
| Round 2 扩散证伪 | QA 另造 4 条向量、以全新 `Page::load` 为 oracle（零共享，杜绝共用坏画布自证）：首帧/resize/导航结构性全量、降级后连续两次滚动、`alpha<1` 下 region 路径恒 0 并全落 full_fallback、`compose_frame` 空转与地址栏态——全部逐字节相等，**未发现第二处二次合成**；19 条自造向量全绿 |
| 裁定落地 | D-77 加法式 `render_incremental(&mut self)`、`render(&self)`/`shell_canvas()` 冻结不用 RefCell；D-78 持久状态全放外壳私有字段；D-79 工具栏逐字复制私有 helper；D-80 `Page::repaint_region` 加法式封装（有逐节点 getter 但无整表 getter，封装仍必需）；D-81 容器偏移 ZERO 不跳过、脏区含 10px 灰条；D-82 坐标单一口径（视口=文档−scroll，relayout 脏区先 −scroll、repaint 内部 +scroll）；D-83 统计真实调用点计数；D-84 降级六类→全量并记 full_fallback；D-85 判脏键 `self.scroll != previous`、`prev=painted_scroll`（禁止回退 0ab2929 老 bug）；D-86 三方交叉缺一判失败；D-87 CLI 排除；D-88 历史追记；D-89 平台层零改动；D-90 全量 oracle=全新 Page::load、禁 UPDATE_SNAPSHOTS |
| 边界与红线 | 10 页 PNG 独立 SHA256 逐页零变化；`main.rs`/平台层/`wheel()` 本体 diff 0；`Page` 既有公开签名零删改；`Cargo.lock` diff 0、`source =` 157；unsafe 仅 win32 25/schannel 14；冻结类型零 diff；五处 PNG 检查点 P-1~P-5 全过 |
| 遗留（P2，非本轮引入） | 内核 `Page::set_scroll`（M4 既有代码，本组零改动）对 `border-bottom` 元素 + 非对齐滚动量存在 1px 接缝；QA 调整夹具避开，不阻断结项；是否另立内核 QA 项由主理人裁定 |

## 第三组 字体与文本质量落地实测（2026-12-11，QA Round 2 `ROUTE: NoOne`）

| 项 | 实测值 |
| --- | --- |
| 文档 | `docs/20-text-quality-prd.md`（12 条 P0 / 6 条 P1 / 5 条 P2）、`docs/21-text-quality-design.md`（D-91~D-108 裁定） |
| 代码提交 | `e5f538c`（字体回退链 `FontFallbackChain` + GPOS PairPos/MarkToBase 最小子集 + 9+5+3 条自测） → `a238fc4`（P0 规范字段序修复 + 整表容错加固 + 夹具按规范重建） |
| QA 提交 | `83a713e`（21 条独立对抗向量：规范 GPOS 夹具 / 三路径一致性 / 契约冻结 / 端到端） |
| 全量基线 | 2330 → **2373 通过 / 0 失败 / 6 忽略**，忽略项不增；主理人在最终 HEAD 独立实测（242 条 `test result:` 行求和、零失败行），与 QA Round 2 日志一致 |
| 能力落地 | 字体回退链按字符 / 家族逐字形选字体（`Arc` 身份去重、链长上限 8、空链 BitmapFont 兜底）；GPOS PairPos format 1 字距 + MarkToBase format 1 附着定位；D-92 唯一 `plan()` 收敛三路径回退决策；D-96 GPOS 与旧 `kern` 按字形对二选一、永不双算；D-103 run 分段委托、跨字体不做 kern/GPOS；D-104 有可用 PairPos 时 `advance` 必走 `shape()`；D-106 MarkToBase 坐标单一口径 |
| QA Round 1 P0 | 假 GPOS 共谋假绿：工程师 `parse_pair_pos` 把 PairPosFormat1 头字段序读错（读成 +4 pairValueCount / +6 offsets / +8,+10 valueFormats），且自造夹具用同一错误布局生成，故自测全绿。QA 按 OpenType 官方规范自造夹具证明 `advance("Ad",1000)` 应为 2150 却退化为旧 kern 的 2300、mark `x_offset` 应为 -800 却为 0。三处权威交叉印证（微软 OpenType 规范 Example 4 / HarfBuzz `PairPosFormat1.hh` / Wine 结构体）后修复：规范字段序为 +4/+6 valueFormat、+8 pairSetCount、+10 pairSetOffsets；`GposTable::parse` 改逐 lookup 容错；夹具按规范重建。Round 2 7/7 全绿，三值 1800/1850/1650 精确 |
| 主理人裁定（口径修订） | 工程师上报「完整逐 lookup 容错」与 QA 断言 `broken_gpos_bytes_degrade_byte_for_byte_to_no_gpos`（坏表整体降级）冲突。裁定保持现状：硬要求 #2 口径修订为「合法类型 1..=9 按类型跳过 + 坏表整体降级」，理由是真实字体最常见的是不支持的 lookupType（已跳过），子表结构损坏与非法 type 属数据明确损坏、整体降级是安全保守语义（P2 非 P0/P1），且不推翻已锁定的 QA Round 2 基线 |
| P2 遗留 | 对等逐 lookup 容错（坏 PairPos 只跳 PairPos、坏 MarkToBase 只跳 MarkToBase）需 QA 先统一两条测试口径（`broken_gpos...` 断言整体相等 vs `corrupted_mark_anchors...` 注释称 PairPos 仍有效），单独立项，不并入本组 |
| 明确不做 | 默认 `resolve_text_engine` 自动装配链（保持既有单字体行为）；GSUB / liga；PairPos format 2；ScriptList / FeatureList 选择；真机 CFF 中文字体覆盖（R31/N21 单独排期） |
| 边界与红线 | `TextEngine` 五方法签名 / `ShapedGlyph` 字段 / `Cmap::glyph()` 公开行为 / `tiny.ttf` 与 `tiny_font.rs` 全部零 diff；10 页 PNG + tiny.ttf 汇总 SHA256 与基线逐字节一致；`Cargo.lock` diff 0、`source =` 157；unsafe 仅 win32 25 / schannel 14；三路径无漂移（显式链、单元素链、默认单字体） |

## 第四组 浏览器实用小功能落地实测（2026-12-11，QA 2 轮 `ROUTE: NoOne`）

| 项 | 实测值 |
| --- | --- |
| 文档 | `docs/22-browser-utilities-prd.md`（6 P0 / 3 P1 / 5 P2，C1–C9）、`docs/23-browser-utilities-design.md`（927 行，D-109~D-132，T01–T05、Q1–Q15） |
| 代码提交 | `0cf1e65`（实现：Key 18→21、find.rs/bookmarks.rs、render_with_overlays、窗口循环切换、收藏与历史交互） → `6ef11cf`（工程师自测 26 例） |
| QA 提交 | `8d72820`（自造 40 例：纯函数 6 / 交互 7 / 收藏 8 / 历史 6 / 叠加像素 7 / 边界扩散 6） |
| 全量基线 | 2373 → 2399（工程师 +26）→ **2439 通过 / 0 失败 / 6 忽略**（QA +40），忽略项不增；主理人在最终 HEAD 独立实测（运行时 `test result:` 行求和，零失败行）与 QA 单进程全量日志一致 |
| 能力落地 | Ctrl+F 页面内查找（`collect_find_matches` 片段内子串匹配，ASCII 不区分大小写 / 中文原样，复用 `AddressEditor` 中文字符边界，Enter 循环、实时重算、中文提示）；Ctrl+D 本地收藏（`zl-json` 落 `data_dir()/bookmarks.json`，display 精确去重，失败回滚 + 中文原因）；Ctrl+H 历史浮层（最近 ≤20 条、↑↓/PgUp/PgDn/Enter/Escape + 点击条目直达）；新绘制入口 `render_with_overlays` 叠加高亮/查找框/浮层，三态互斥 R1/R2/R3 |
| 主理人裁定 | C1 接受平台最小增量（Key 末尾追加三变体 + win32 三纯逻辑 arm，unsafe 不增）；C2/C3 缩放与多窗口重写确认不做移 P2；C4 收窄只做片段内匹配、跨片段作废移 P2；C5 高亮走新入口但**强制窗口循环两处 present 切换**（否则功能不可见）；C6 收藏落 data_dir；C7 历史下拉本组交付；C8 查找态 Esc 只关查找；C9 精确去重。追加裁定：U4 点击跳转必做、U5 编辑态 Ctrl+F 清编辑进查找、**U8 禁用 `unreachable!` 改 `ShellCommand::None`**（软约定可被直构状态绕过，panic 不可接受） |
| QA 对抗要点 | 编译期源码断言窗口循环内 `render_with_overlays` 恰好 2 次、`render_incremental` 0 次；无叠加帧与冻结入口逐字节相等；工具条 760×48 全宽逐像素零覆盖；`CharDecoder.push(0x04)==None` 且 `0x64=='d'`，三态注入 Ctrl+D 增收藏不插 'd'、3 条预置收藏回滚顺序不变；R1/R2/R3 互斥帧与纯参考帧逐字节相等；跨标签词「烛〈span〉照」不命中（C4 成立）；25 次导航浮层只显最近 20 条 |
| QA Round 1 | 抓到 6 个**测试自身缺陷**（同片段期望数错、Rust 字节串禁非 ASCII、Option move、整帧断言过宽、硬编码盘符触发既有跨平台护栏 G5），均自造向量问题、非源码 Bug，QA 自行修正；单进程复跑中途 4 例 cli_compat 失败系并发 cargo 重建竞争，非源码问题 |
| 边界与红线 | 10 页 PNG SHA256 逐页零变化（前后 diff 空、render_regression 1/1）；`Cargo.lock` diff 0、`source =` 157；`// SAFETY:` 计数 win32 25 / schannel 14（宽松词频 29/19 不增）；核心 crate `forbid(unsafe_code)`；冻结公开签名 diff 仅新增 `render_with_overlays`；Key 旧 18 变体零 diff；P2 项（缩放/多窗口/源码/Tab/滚动条）零夹带；`unreachable!` 新代码 0 |
| P2 遗留（本组新增） | 缩放（全链路无 scale 因子，resize ≠ zoom）、多窗口/任务切换（`WindowSet` 未被 GUI 消费，需重写事件循环）、跨片段查找、查找态 Ctrl+F 真选区（AddressEditor 无选区字段）、收藏点击面板、滚动条绘制；均单独立项，不并入本组 |

## 内核渲染/解析缺口补齐落地实测（2026-12-11，QA 2 轮 `ROUTE: NoOne`）

| 项 | 实测值 |
| --- | --- |
| 文档 | `docs/24-render-gaps-prd.md`（范围裁决、U-G5-1~5、C1–C7）、`docs/25-render-gaps-design.md`（821 行，D-133~D-148、列宽三分支、冲突判据、Q1–Q15） |
| 代码提交 | `8da838a`（实现：zl-css/style.rs + lib.rs、zl-layout/table.rs、zl-engine/lib.rs） → `fd1d1f2`（工程师自测 5 例 `eng_g5_selfcheck.rs`） |
| QA 提交 | `00779d4`（12 例：两属性全链路/auto 列宽三分支/collapse 冲突三规则）+ `64ff02d`（5 例：小数滚动逐字节/整数快路径/外壳兜底幂等），共 17 例自造向量 |
| 全量基线 | 2439 → 2444（工程师 +5）→ **2461 通过 / 0 失败 / 6 忽略**（QA +17），忽略项不增；主理人在最终 HEAD 独立复跑退出码 0，与 QA 全量日志一致 |
| 能力落地 | `TableLayout{Fixed(默认),Auto}` 显式声明后按内容定列宽（min/max 两次测量 + A/B/C 三分支 + colspan 均摊 + 末列吸收残差）；`BorderCollapse{Separate(默认),Collapse}` 相邻单元格共享边合并（宽者胜→平局右/下胜→败者整条 clear、表外框不参与、只合并完全对齐邻接）；`Page::set_scroll` 追加 `[nx,ny,px,py]` 两轴整数对齐守卫，小数绝对滚动量退全量、整数快路径保留 |
| 主理人裁定 | C1 默认 Fixed 偏离 CSS 规范（保 11 张 PNG 零变化）；C2 to_json 加法式新键 + 失败即回退不导出的闸门（实未回退）；C3 冲突规则冻结；C4 列宽三分支口径冻结；C5 接缝 P0 判据与修法解耦（QA 只认增量/全量逐字节相等）；C6 grid 不做；C7 QA 向量独立文件不新增 PNG。追加：C4 分支 C 在 Σmin>可用宽时采用比例收缩保总和守恒（原「不收缩到 min 以下」与守恒数学上不可兼得）；外壳 unsafe_scroll 不同步改（D-148）但 QA 须实测兜底 |
| QA 对抗要点 | auto 三分支独立 oracle（text.advance 算 max、长可断行文本验 B 补工程师未覆盖项、nowrap 超长验 C 非负/守恒）；collapse 宽者胜/平局方向/不混色/错位 colspan 不合并/2×2 正交矩阵；小数滚动 (0,0.5)→(20.5)→(40.5)→(60.5) 每步与全新 Page::load 逐字节相等；to_json 38 键既有 36 键零改、`qa_m5_a10_to_json` 5/5 全绿 |
| **重点：整数 1px 差异定性** | 工程师自报在整数滚动夹具发现视口末行 1px 差异却以「不在判据内」移除自测。主理人不接受搁置，要求 QA 定性。QA 以完全不同自造夹具（320×100/8 段/23px 交替色）复现差异（首差 (0,89) 黑 vs 白），三重证据定性 **(A) 既存 M4 行为、本轮不引入不加重**：① 新增守卫仅 8 行插在 ZERO 返回后、`scroll_by` 前，整数路径 aligned=true 不触发、逐字未动；② `git worktree` 检出改动前 `f3efc58` 跑同一探针，两版本输出逐字节一致；③ 绘制层对基线零 diff。判 **P2 遗留**，不阻断 |
| 外壳兜底实测 | 主理人不接受「假设幂等放行」，要求实测：自造 fractional 内容(140.5px) + Key::End + wheel 制造 Δ 整数/绝对量小数，不透明底色（内核退全量→外壳 full_repaint 两次幂等）与半透明底色（外壳自身降级新画布无二次合成变暗）两路径 `render_incremental()` 与冻结 `render()` **逐字节相等**，D-148 假设成立 |
| 边界与红线 | 11 张 PNG（10 页 + m2-table）逐个 `git hash-object` 与 `f3efc58` blob 比对全 SAME；`Cargo.lock` diff 0 / `source =` 157；`// SAFETY:` win32 25 / schannel 14；Display 仍 6 变体；draw_border/paint_tree_region/Page::paint/增量安全门零 diff；核心 crate forbid(unsafe_code)；grid/滚动条滑块/M9/代理/缩放/多窗口零夹带 |
| P2 遗留（本组新增/确认） | 整数绝对滚动量下增量与全量在视口末行的 1px 接缝（M4 既存，跨版本实测一致，根治需改冻结的 `paint_fragment`/`border_rects` 脏区换算，单独立项）；grid 布局；滚动条滑块与拖动（改 `m2-overflow.png` + 5 处冻结断言）；表格 `border-spacing`/caption/colgroup/跨格重排 |

## 分发版重建与真机验证（2026-12-12）

| 项 | 实测值 |
| --- | --- |
| 文档 | `docs/26-release-verification.md`（分发明细、2 处文案订正、本机真机验证、环境缺口登记） |
| 分发版更新 | `dist/` 从 12-08/09 旧二进制同步到最新：`zhulong.exe` / `烛龙浏览器.exe` 4,539,734 B（sha256 `b98a957b…`）、`zhulong-script.exe` 9,622,415 B、`zhulong-mcp.exe` 3,326,760 B；examples 同步、`使用说明.txt` 全量重写；`target/release` 与 `dist` SHA256 逐字节一致。`dist` 由 `.gitignore` 排除不入库（打包产物约定） |
| 文案订正（零行为变更） | `zhulong/src/main.rs:43-44` 的 `--help` 原写「CFF .otf 当前不支持」与 M3 已完成事实矛盾，改为支持 CFF/CID-keyed CFF 且真机待验证；`zhulong/src/lib.rs:121` 字体提示原写「CFF 需要 M3 P03 支持」（P03 早已完成）改为正确说明，保留测试断言前缀「字体格式暂不支持」。`font_render` 2/2、`qa_m1_cli` 7/7、全量测试退出码 0 |
| README 订正 | 字体回退链（第三组已实现 `FontFallbackChain`，需显式装配）与 GUI 增量（第二组已接通 `render_incremental`）两处过时「未实现」描述订正；路线图补内核渲染缺口条目 |
| 本机真机验证 | 窗口上屏自检 `window_smoke -- --ignored` **1/1 通过**（真实桌面会话绘制后读回像素比对）；新分发版二进制 headless 渲染首页 / 表格页（800×720、11.0ms）/ Boa JS（2 段脚本失败 0）/ HTTPS example.com 全部成功；四张冒烟 PNG SHA256 两两不同，确认真实渲染非空白；CFF 规范夹具 `cff_otto`+`qa_m3_p03_impl` 9/9+9/9 通过 |
| 环境不具备（如实登记） | 中文 CFF 真机显示（R31/N21）：本机 `C:\Windows\Fonts` 152 个字体、**0 个 OTF**，10 个 TTC 均 TrueType 轮廓，无 Linux/国产 OS 桌面环境。只能验证「按规范构造的 CFF 字节可解析」（18/18 夹具），**无法验证** Noto CJK / 思源黑体真实显示，不以夹具通过冒充真机验证 |
| 基线 | 2461/0/6 不变（本轮仅文案 + 文档，零行为变更） |

## 批次 1 grid 布局落地实测（2026-12-12，QA 2 轮 `ROUTE: NoOne`）

| 项 | 实测值 |
| --- | --- |
| 文档 | `docs/27-grid-prd.md`（U-G6-1~14、C1–C9、PNG 零变化论证）、`docs/28-grid-design.md`（868 行，D-149~D-167、穷尽点表、auto 口径、求解/放置伪代码） |
| 范围 | `Display` 末尾追加 `Grid`/`InlineGrid`（既有 6 变体判别值零改）；`grid-template-columns/rows` 显式 px/%/fr/auto 轨道（上限 8）、单值 `gap` 两轴共用、row-major+sparse 自动放置、`grid-column/row` 的 `起始`/`span n`；增量安全门追加两变体。**不做** `repeat()`/`minmax()`/命名区域/隐式轨道/subgrid（P1/P2） |
| 提交链 | 实现 `78dd505` → 自测 + X-1 断言更正 `0ebfb09` → QA Round1 `c2aae1e`（29 例）→ **P0 修复 `2833cfe`** → QA Round2 扩散 `22acd60`（10 例）→ PRD/设计 `36c13a1` |
| **P0 与修复** | QA Round1 抓真 P0：fr/auto 混合时错误收缩固定轨（夹具 `100px 20% 1fr auto`@800 + auto max-content 200，oracle `[100,160,340,200]`，实测 `[80,128,432,160]`）。根因：fr 先吃满 free、auto 后叠加致 Σ>avail，末段全局等比归一化（scale 0.8）把冻结的 px/% 一起缩了。修复为「auto 先预留 max-content、fr 分剩余」，正剩余不触发归一化、负剩余仍走 C4「先压 auto/fr→0 再比例压 %/px」；Round2 针对性 + 10 例扩散（多 auto 超配 / 负剩余 / 四者组合 / 末轨残差）全绿 |
| 主理人裁定 | X-1：`qa_yan_g5_attrs.rs:110-116` 原「grid→Block」是上一组锁死「grid 不做」的历史断言，其前提已被用户新裁定覆盖 → 批准更正为 Grid/InlineGrid，**但**须补一条「既有 6 变体解析与 HEAD 逐项一致」且测试函数计数不变、注释注明「依 D-149/O-1 更正，非迁就实现」；QA 验证强度不降。X-2：`to_json` 38 键的精确断言是历史护栏 → 走 C5 退路**不导出 grid 新键**，`Style::to_json` 逐字零改 |
| 工程师偏离独立验证 | 三处「设计伪代码有误、按正确语义实现」经 QA oracle 独立复算：②Percent 口径正确（`avail×n/100`）、⑤stretch 后处理正确（跨行 rect/flow_rect/clip 同步、不泄漏非 grid）、③fr/auto 原实现**错误**（P0，已修）；其余 ①④⑥⑦ 属加法式、行为正确 |
| 基线守门 | **2516/0/6**（2461 → +16 自测 → +29 QA Round1 → +10 QA Round2）；11 张 PNG 逐字节零变化（前后 sha256 清单 diff 空、`render_regression` + `qa_l1_table_snapshot` 各 1/1、未设 UPDATE_SNAPSHOTS）；Cargo.lock diff 0 / `source =` 157；SAFETY 25/14；`Display` 既有 6 变体、`FragmentKind` 7 变体、`to_json` 38 键、UA/DOM/block/flex/table/float/positioned/overflow/paint 全仓 diff=0；其它六批次零夹带 |
| 经验 | 工程师自判「设计伪代码有误、我按正确语义实现」必须由 QA 用独立 oracle 复算证伪——本次 3 处偏离 2 对 1 错，错的正是最复杂的 fr/auto，且工程师自测因 auto 列为空（measured=0）恰好掩盖了 bug。**自测全绿不等于语义正确，oracle 必须覆盖非零内容边界** |

## 批次 2 缩放/滚动条/接缝根治落地实测（2026-12-12，QA `ROUTE: NoOne`）

| 项 | 实测值 |
| --- | --- |
| 文档 | `docs/29-scale-scroll-prd.md`（U-G7-1~12、C1–C10）、`docs/30-scale-scroll-design.md`（约 810 行，D-168~D-184、坐标换算、C8 护栏边界） |
| 范围 | ①缩放：Ctrl+±/0，外壳层逻辑视口重排 + 离屏最近邻重采样 + 命中坐标反算，内核字号/布局/命中/脏区零改，默认 1.0 走原路径，CLI/PNG 不感知；②滚动条：静态灰条零变化，滑块与拖动只在交互叠加层；③整数滚动接缝根治：改绘制层增量 region 分支 |
| 提交链 | 工程师 `a069c10`（契约）→ `6fb8bcb`（缩放）→ `cb15e3a`（滚动条）→ `808c9b4`（接缝）；QA `6ea6abc`/`466a1f9`/`4ef99fa`（25 例）+ `732abd0`（三档运行时拖动 4 例）；PRD/设计 `97d43c6` |
| **护栏变更登记** | **书面解禁 G5「绘制层零 diff」承诺**，仅限 `zl-paint` 增量 region 分支：新增私有 `draw_border_region`（未裁盒算边框几何 + ClippedSink 裁落笔到脏区）、`dashed` 参数改 `&mut dyn PixelSink` 在未裁边递推保相位；`draw_border` 公开函数/函数体、`border_rects`、`intersect_rect`、ClippedSink、滚动条占位、**全量 region=None 路径逐字不动**。QA diff 仅 2 hunk（dashed 类型 + 新增函数；paint_fragment region 分支），全量指纹与 36fff6f 一致 |
| 主理人裁定与自我纠错 | C1 位图重采样、C2 范围 0.5–2.0、C5 静态零变化、C6 Cursor 保持 Arrow、C8 解禁、C9 最近邻、C10 跨导航保持、Y-1 滚轮 delta/s。**裁定 2（拖动量纲）过程中主理人连续两次判断失误**：先误判 `set_pointer`（pub）可驱动拖动（QA 运行时探针 `set_pointer=0` 后滚动量仍 0，证明拖动由 `run_window_loop@2584` 的 MouseMove 分支显式调用，`set_pointer` 只更新悬停）；再写错期望公式（漏 `max/travel` 滑块传动比，实为 `Δscroll = Δpx × ry × max/travel`）。两次均由 QA 运行时探针与源码实读纠正。最终批准仅追加 `#[cfg(test)] mod qa_yan_g7_drag_runtime`（180 行 0 删除，生产代码/公开 API/行为零改）三档直调私有 `drag_scroll`，以**滑块屏幕位移严格等于指针位移**为「跟随」判据 |
| 基线守门 | **2558/0/6**（2516 → +13 自测 → +25 QA → +4 运行时拖动）；11 张 PNG SHA256 diff 空；5 处灰条断言全绿（qa_l1_scroll 9/9、qa_indep_scroll 9/9、qa_g2_independent 19/19、qa_g2_incremental 10/10、qa_m2_shell 20/20）；Cargo.lock diff 0 / source=157；SAFETY 25/14；Key 24 / Event 6 / Cursor 2 / Display 8 / to_json 38 / TimelineKind 11 零漂移；窗口循环 `render_with_overlays` 2 次 / `render_incremental` 0 次保持；其它五批次零夹带 |
| 经验 | **主理人的判据本身也必须接受实测检验**——本轮我两下指令两次错（可达性看漏函数体、期望公式传动比漏项），若 QA 照错判据写测试会制造假 P0。独立对抗不只验实现，也验派单者的判据；QA 用运行时探针 + 源码实读纠正主理人，是正确的证伪。裁定 2 最终靠 `#[cfg(test)]` 模块直调私有路径拿到真运行时证据，而非静态断言 + 数值 oracle |

## 可用性修复：地址栏输网址打不开（2026-12-13）

| 项 | 实测值 |
| --- | --- |
| 现象 | 用户在地址栏输 `baidu` / `www.baidu.com` 回车，窗口出来一片白，判定「网页打不开」 |
| 根因 1（主因） | 百度对非浏览器 UA 的 `https` 响应是一页**只有 meta 刷新的桩页**：`<script>location.replace(location.href.replace("https://","http://"))</script>` + `<noscript><meta http-equiv="refresh" content="0;url=http://www.baidu.com/"></noscript>`。本内核不执行 JS，此前也**不认 meta 刷新**，于是白页。3xx 本身由 `zl-netctx` 跟随（最多 5 跳），不是问题所在 |
| 根因 2 | 取页是同步的，且建连沿用系统默认超时逐地址串行：`example.com` 这类被挡的地址要等 22–45 秒，窗口停在旧帧上看着像死机（实测同一台机器 `TcpStream::connect(&[..])` 对 Cloudflare 段 23 s 才失败） |
| 修复 | ①`zl-html` 新增 `refresh::meta_refresh`（只读 DOM，认 `0;url=`、大小写/引号/空格宽松）；②`load_location` 跟随 0 秒桩页（上限 4 跳），并把**真正落地的地址**回写地址栏与历史；③`zl-net`/`schannel` 建连改「IPv4 优先 + 单地址 4 s 上限 + 总时长受 timeout 约束」；④多窗口循环在编辑态回车前先贴一帧「正在打开，请稍候…」 |
| 不改的地方 | 5 秒以上的 meta 刷新不抢跳（那是正文的一部分）；`run_window_loop` 函数体逐字未动（`qa_yan_g8_singlerun` 的参考实现零差异断言保持）；`file://` 地址输入的位置口径不变（仍是 URL 形态），只有 meta 改道才改写位置 |
| 证据 | 真机：`dist\烛龙浏览器.exe` 地址栏输 `www.baidu.com` 回车 → 标题变「百度一下，你就知道」、正文与页脚完整渲染（截图 `zl-baidu-fixed.png`）；命令行 `open https://baidu.com --headless` 从白页变正文，耗时 458 ms → 577 ms；`https://example.com` 22 049 ms → 1 321 ms |
| 回归 | `crates/zhulong/tests/redirect_follow.rs`（3 例：302+meta 链、环形重定向上限、本地文件 meta 刷新）+ `zl-html` 4 例 meta 解析；全量 `cargo test --workspace --offline` **2617 通过 / 0 失败 / 7 忽略** |
| 顺手修的 QA 缺陷 | `qa_yan_g8_tasks.rs:158` 原断言「聚焦未登记的任务应成功」（`focus(丁)`），与本用例「聚焦不存在返回假」自相矛盾，改为聚焦已存在的 `乙`；属批次 3 未提交 QA 文件的笔误，非实现问题 |

## 批次 3：多窗口与任务切换（2026-12-14 结项，`ROUTE: NoOne`）

| 项 | 实测值 |
| --- | --- |
| 提交链 | PRD `docs/31-windows-prd.md` → 设计 `docs/32-windows-design.md`（D-185～D-198，953 行，Y-1/Y-2 主理人已裁定 + H1/H2/H3 三条硬约束）→ 工程师 `0277c95`（T01～T03）→ QA 自造 `qa_yan_g8_*` 31 例 → 结项回写。net 修复 `aa93b05` 在 `0277c95` 之上落地，未触碰本批冻结面 |
| 能力 | 平台层 `Key` 末尾追加 4 变体（NewWindow/CloseWindow/NextWindow/SwitchWindow）+ 纯函数 `translate_key`（旧 23 条映射逐字保留）；`WindowSet` 加法式 `attach`/`poll_any_nonblocking`（非首窗 `wait_event(Duration::ZERO)`，零 `poll_event()`）；GUI 新循环 `run_window_set_loop` 按来源 `WindowKey` 路由、每窗独立外壳与光标；`TaskStrip` 纯状态机（上限 9、open 不夺 active、关当前后一个优先/末尾回绕、越界无副作用）；Ctrl+T 新窗 / Ctrl+Tab / Alt+1..9 / Ctrl+W / 点 X 关窗；关窗不再靠线程级 `WM_QUIT`，退出唯一化为「最后窗口关闭」 |
| 三阻塞点解法 | ①`poll_any` 非首窗阻塞 → 加法式非阻塞轮询（原方法零改）；②`WM_DESTROY` 广播 `WM_QUIT` → `WM_CLOSE` 压 CloseWindow 不交默认过程 + 去广播（unsafe 25/14 不增）；③GUI 无多窗口入口 + 源码断言布局 → 新循环定义于原循环之前、名不以其开头、新代码全在前 |
| 单窗零回归（H1） | QA 用 `git worktree` 检出 `52969cf` **实际跑出 117 行逐字段行为指纹**作金标准，当前 HEAD 逐行比对全绿：旧 24 键×4 上下文（页面/地址编辑/查找/浮层）+ 导航 + 鼠标/滚轮/Resize（含 w=0/h=0、光标、命中/拖动），每行含 ShellCommand/location/history/index/scroll/zoom/find_state/编辑文本/status/PaintStats 全字段/title 逐字节。**源码等价推理不作放行依据** |
| 守门 | 全量 **2617/0/7**（含 net 修复 +7、QA +31）；11 PNG `git hash-object` 与 HEAD blob 全 SAME、SHA256 清单 diff 空；原 `run_window_loop` 函数体与 `52969cf` 逐字零差异（括号配对独立提取）；切片 `render_with_overlays` 2 / `render_incremental` 0 / 含 `Event::MouseUp`；六键字面串 5 处、`已拦截六键` 恰 4、`unreachable!` 0；Cargo.lock diff 0 / source=157；SAFETY 25/14 |
| 环境缺口（不作判据） | GUI 多窗冒烟 `window_multi_smoke.rs` 为 `#[ignore]`、CI 无桌面会话未实跑；`translate_key` 为平台私有函数，§9.2 键位真值表降级为源码断言 + 变体存在性断言（23+4 条逐行核验完整），强度下降已标注 |

## 「AI 和人可以用的一期」（2026-12-16 结项，`ROUTE: NoOne`）

| 项 | 实测值 |
| --- | --- |
| 提交链 | PRD `docs/33-phase1-prd.md`（274 行，五条主理人裁定 Q1~Q5）→ 设计 `docs/34-phase1-design.md`（D-199~D-222，四条裁定 U-01~U-04）→ 工程师 T01 `a35423f` / T02 `d906b64` / T03 `edee20d` / T04 B1 `ea09c60` B2 `33ee4ae` B3 `eed974a` B4 `bf978bb` → QA 自造 `qa_yan_t05_*` 40 例 → 结项。README 口径漂移单独提交 `a338525` |
| 能力 | **AI 读取**：新增 7 个 MCP 工具（page.list/current/snapshot/links、dom.node/query、page.open），方法表 23→30 且 tools/list 机械生成；GUI 主线程持唯一 `SharedPage=Arc<Mutex<Page>>`，MCP stdio 薄桥回环短连读同一份 DOM，零重下载/零重解析；导航/刷新后 revision 严格递增；无 GUI 时中文 E_IO 不伪造空页；只读面 6 工具 + page.open 唯一写。**页面显示**：表单默认样式（W2 搜索框）、视口感知解析（W3 静态主体）、BoxSizing 宽度扣 padding/border（W5 标题/两栏）、视口媒体查询 + GB18030 CSS 解码（W6 导航/正文） |
| 五条裁定落地 | Q1 stdio 薄桥 + 回环只读服务（保留 `{"command":"zhulong-mcp"}`）；Q2 page.list 可枚举 + 缺省活动窗口 + 显式 page_id；Q3 page.open 新窗并活动不打断；Q4 公网脚本不纳入、静态结构验收；Q5 真实站点只存结构断言、不新增 PNG（主理人修正原推荐）。U-01~U-04 同批落定；B4 字符集按裁定 A 走 zl-kernel 一行再导出、Cargo.lock 零 diff |
| 独立对抗核心证据 | QA 自造 40 例（kernel 11 / zhulong 工具 11 / MCP 桥 8 / 单窗指纹 1 / 真实站点 9），参数异于工程师夹具。A1/A2/A3：同页 10 次连读逐字段一致、5 轮导航 revision 严格递增、双窗显式 page_id 不串页、双薄桥并发逐连接串行；A4 用 worktree 在 `bf978bb` 与 `32805ae` 跑同一 105 行行为指纹**逐字相等**；`run_window_loop` 函数体 SHA256 两端同为 `5a3e6388…`；七工具正负例 + 四码错误 + 无令牌 E_NO_SCOPE 全绿 |
| 真实站点（人+AI 双视角） | W1 example.com、W2 百度（title/五导航/15 input）、W3 新浪（links=947/静态分类 12）、W4 财经文章（标题+31600 字正文+76 p）、W5 runoob（标题连续/links=339/可见块 1292）、W6 rust-lang（八导航+5953 字正文）、W7 MDN（功能通过）、W8 本地 boa 夹具（0 失败）全部 headless 退出 0。不可达如实登记：163 403、维基超时，未编造 |
| 守门 | 全量 **2689/0/7**（起点 2617 → 工程师 +32 → QA +40）；12 张受控 PNG 全 SAME；`Cargo.lock` diff 0 / source=157；SAFETY 25/14；SCHEMA.md/23 工具/KNOWN_SCOPES=16/ALL_ERROR_CODES=10/UA 18 条/parse_stylesheet @media 跳过测试零改；main.rs:172-189 diff 0；六键串 5 / 已拦截六键 4 / unreachable! 0 |
| 登记项（非 Bug，不作判据） | ①**W6 人眼侧排版未达标**（rust-lang 导航仍竖排、正文空：站点用 rem/em 与 `screen and` @media，而 `media_width_matches` 仅支持 px/无单位）；主理人裁定按 U-06/U-04 静态结构口径计通过、严格人眼排版列 P1，不为一期动已冻结的 parse_stylesheet。②W5 顶部 logo「菜/鸟」拆行（远端 logo 无 alt），主标题判据一致。③上游改版：example.com 移除 Learn more、百度不再 0 秒 meta 跳 baidu.html，测试按 Q5 如实登记。④文档计数漂移「18 顶层键/九分组」实为 16/8，本轮订正（非回归）。⑤`page.current.url` =request 地址、`final_url`=落地地址，AI 读地址栏应对齐 final_url |

## 下一步建议

> 用户 2026-12-12 裁定：剩余缺口**全部做**。按七批次串行推进，每批走完整 SOP（PM → 架构 → 工程师 → QA 独立对抗 → 文档推送），既有 10 页 PNG 逐字节零变化的原则保持（新能力只在显式声明/触发时生效）。

1. **批次 1 grid 布局**（已完成，见上表）：Display 末尾追加 Grid/InlineGrid + 显式轨道 + 自动/显式放置 + 增量安全门；QA 2 轮 `ROUTE: NoOne`（Round1 抓 1 真 P0 已修）。
2. **批次 2 缩放 + 滚动条拖动 + 整数滚动接缝根治**（已完成，见上表）：外壳层位图缩放（默认 1.0 逐字节走原路径）、交互态滑块拖动（静态帧零变化）、整数接缝根治（G5 书面解禁仅限增量 region 分支）；QA 25 例 + 三档运行时拖动 4 例 `ROUTE: NoOne`。
3. **批次 3 多窗口与任务切换**：重写 GUI 事件循环消费 `WindowSet`，Ctrl+T 新窗口/任务切换。
4. **批次 4 X11 窗口后端**：条件编译新增平台后端；本机 Windows 无 X11 开发库，只能静态/单元验证，真机验证登记环境缺口。
5. **批次 5 脚本链路**：CLI 脚本 DOM 回灌（消除 R-8 观察）、M6B 外部脚本 `src` 真实加载（M6-20-e）。
6. **批次 6 M7/M8 遗留**：M7 快照编号持久化与历史步回链；M8 H07-b 迁移执行框架、H05-b 宿主白名单扩展。
7. **批次 7 R31/N21 验证准备**：CFF 加载链路完整测试 + 可移植验证脚本/清单；真机执行需用户提供国产 OS 桌面机，不以规范夹具冒充。
8. **M9 云端**：节点注册 / Task 迁移 / 分布式调度；用户已裁定本轮不动。

## 维护约定

- 每次里程碑收尾：**先跑全量测试拿实测数字**，再改本页的「快照日期 / HEAD / 基线 / 里程碑」四行。
- 会话断档后恢复：**先读本页**，再用 `git log --oneline` 和 `cargo test` 验证，不要相信任何转述数字。
- 新裁定写进架构文档 §7.10 并在这里留一行指针，不要只在对话里说。
