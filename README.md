# Zhulong（烛龙）

一个用 Rust 从零编写的浏览器渲染内核。目标是**用更少的复杂度做出更安全、更容易看懂的内核**，
而不是在现有内核上打补丁。

> 当前状态：**M0–M8 与 M6B 全部完成**（均 QA `ROUTE: NoOne` 结项；M7 远端模型客户端等按需排期）。
> 完整渲染流水线、带工具栏与历史栈的最小浏览器窗口、自研 TrueType/CFF 文本引擎、
> HTTP/1.1 客户端与按主体隔离的网络上下文（Cookie / 缓存 / HSTS / 重定向）、GB18030/GBK 解码、
> Windows SChannel TLS 后端、无窗口 headless 降级、跨平台静态护栏，以及
> **增量渲染**（DOM 脏集 → 增量样式 → 增量布局 → 增量绘制）均已实现。
> **`http://` 与 `https://` 均已实测可访问公网**（HTTPS 走 Windows SChannel 系统信任链）；
> 非 Windows 平台继续明确报 `Unsupported`。
> M5 已落地：自研零依赖 JSON（`zl-json`）、任务状态机与权限/审批（`zl-task` / `zl-principal`）、
> 引擎两层化（`StyledDocument`）、任务 Document / 就绪队列 / 配额 / 步执行器、
> 任务内核与 Headless / 多窗口 / CLI `task` 六子命令 / 任务中心 / 模式切换。
> M6 已落地：脚本独立进程 + 自研 13 字节帧 IPC（`zl-ipc`）、可注入 `ScriptEngine` trait + 诚实桩（`zl-js`）、
> Web API 绑定与 R-L1-a 布局依赖标注（`zl-webapi`）、脚本宿主进程（`zhulong-script`）、崩溃隔离。
> M6B 已落地：**Boa 0.22 真实 JS 引擎**（`zl-js-boa`，`boa_engine =0.22.0` 为第二枚获批第三方闭包）——
> `--engine boa` 执行真实 JavaScript；页面内联 `<script>` 按文档顺序自动执行、单段失败隔离、
> 可写回内核 DOM；`--no-js` 一键关闭；兼容冒烟与耗时基线已落盘。
> M7 已落地：自研语义快照与规则提取（`zl-semantic`）、`render_need` 升级规则与 Semantic 执行器、
> 模型注入闸门（`NoModel` 默认，不接真实大模型）、按主体隔离的追加式知识库（`zl-kb`）、
> 任务中心语义面板与 `zhulong kb query/export`；语义模式默认跳过布局与绘制。
> M8 已落地：本地 API（`zhulong api` stdio/TCP + 令牌 + 方法表 + 异步审批）、MCP 工具面（`zhulong-mcp`）、
> Wasm 沙箱提取器（`zl-wasm` + `wasmi =0.32.3`，唯一获批第三方依赖）、网络上下文导出导入与事件日志、
> KB schema 冲突拒绝；`zhulong kb query/export/insert/update/delete` 均可经 API 调用。
> 当前进度、实测与遗留问题见 [docs/03-progress.md](docs/03-progress.md) 与
> [docs/07-m0-m5-open-issues.md](docs/07-m0-m5-open-issues.md)。

## 快速开始

```bash
cargo build --release

# 把示例页面渲染成 PNG（--full 输出整篇文档）
target/release/zhulong render examples/demo.html --width 800 --height 600 --full --out demo.png

# 中文 / 中英混排 / 粗体 / 大字号
target/release/zhulong render examples/cjk.html --width 800 --full --out output/cjk.png

# 打开浏览器窗口（不带文件名时打开中文首页 examples/index.html）
target/release/zhulong open

# 也可以直接打开某个页面
target/release/zhulong open examples/demo.html

# 真发一个公网请求（经过网络上下文，Cookie 按上下文隔离）
target/release/zhulong open http://example.com

# 离屏渲染：无图形会话时 open 也会自动降级成这一形态
target/release/zhulong open examples/index.html --headless --width 800 --out preview.png

# 指定字体（TrueType 轮廓的 .ttf，或 .ttc 集合）；不指定时自动在系统字体目录里找
target/release/zhulong render examples/cjk.html --font C:/Windows/fonts/simhei.ttf --out cjk.png

# 把任意阶段"冻结"下来排查
target/release/zhulong dom    examples/demo.html
target/release/zhulong layout examples/demo.html --width 800

# 本地 API 服务（令牌仅在进程内存有效，重启失效；--token 缺省时只打印一次）
target/release/zhulong api --stdio
target/release/zhulong api --port 7601 --token <令牌>

# MCP 工具面（挂进任意支持 MCP 的 AI 客户端：command = zhulong-mcp）
target/release/zhulong-mcp --token <令牌>
# 知识库 schema 冲突盘点与迁移指引（迁移执行属 P1，本版只给指引）
target/release/zhulong kb migrate <命名空间>
```

运行测试：`cargo test --workspace --offline`（含 6 个默认忽略的用例：窗口上屏、平台 trait 占位、SChannel 握手等）。窗口上屏自检需要桌面会话：
`cargo test -p zhulong --test window_smoke -- --ignored`；TLS 握手自检：
`cargo test -p zl-net --test tls_schannel_handshake -- --ignored`（需 Windows 与可用网络）。
当前基线为 2617 通过 / 0 失败 / 7 忽略（2026-12-13 可用性修复后实测，含批次 3 的 g8 QA 套件；
上一版结项口径 2558/0/6 见 `docs/03-progress.md`）。读不到系统字体的机器上，
`zl-text` 里验证真实字体的几个测试会跳过而不是失败。渲染回归基线在 `crates/zhulong/tests/snapshots/`，
改动布局后用 `UPDATE_SNAPSHOTS=1 cargo test -p zhulong --test render_regression` 显式更新。

### 窗口操作

- 顶部工具栏四个按钮：**< 后退 / > 前进 / R 刷新 / H 首页**；地址栏显示「页面标题 — 本地路径」。
- 滚轮（向上为正）：指针停在 `overflow:auto|scroll` 的容器上就滚那个容器，否则滚整页；
  容器滚到头后余量交给页面（链式），不会卡死在容器里。
- 快捷键：`Alt+←/→` 后退/前进、`F5` 刷新、`Alt+Home` 首页；`↑↓` 滚动、`PgUp/PgDn` 翻页、
  `Home/End` 到顶/底、`Esc` 退出（在查找态或历史浮层里只关闭浮层，不退出程序）。
- 快捷键（第四组）：`Ctrl+F` 页面内查找（再按一次跳到下一命中）、`Ctrl+D` 收藏/取消收藏当前页（落在本机数据目录）、`Ctrl+H` 打开/关闭历史浮层（`↑↓` 选择、`Enter` 跳转、`Esc` 关闭，也可点击条目直达）。
- 缩放与滚动条：`Ctrl+ +` / `Ctrl+-` 放大/缩小（0.5–2.0，步进 0.1）、`Ctrl+0` 复位 100%，状态栏显示当前百分比且跨导航保持；缩放走外壳层画布重采样，命令行渲染与 PNG 快照不受影响。滚动条在鼠标悬停/拖动时显示可拖动滑块，点击轨道翻页（静态截图仍是灰条占位）。
- 点击网页中的本地链接会压入历史栈（最多 100 条）。窗口都带网络会话：页面里的 `http(s)` 链接可以直接点开，地址栏也能直接输网址。
- 地址栏按「浏览器」口径解析：`www.baidu.com`、`example.com/a?b=1` 这类没写协议的输入会补 `https://`；真实存在的文件路径、盘符路径、`demo.html` 这种文件名仍按本地文件打开。命令行 `zhulong open` 的口径不变（没协议就是文件）。
- 换地址的两种写法都会跟随：HTTP `301/302/303/307/308`（网络上下文最多 5 跳）与
  `<meta http-equiv="refresh" content="0;url=…">` 的 0 秒桩页（最多 4 跳，环形有中文提示）。
  百度对非浏览器 UA 回的就是一页 meta 桩页，不认它用户只会看到白页；5 秒以上的 meta 刷新
  属于正文，不抢跳。改道落地后地址栏记的是真正加载成功的那个地址。
- 取页是同步的：按回车后窗口先贴一帧「正在打开，请稍候…」再发请求，慢站点不会像卡死；
  单个候选地址最多等 4 秒（域名常有 2 条 AAAA + 2 条 A），IPv4 优先尝试。
- 鼠标悬停在按钮或链接上会变成手形指针。`zhulong open` 不带文件名时打开中文首页。

### 双击即用的打包版

`dist\` 里的 `烛龙浏览器.exe` 是同一个内核的「浏览器入口」：可执行文件名里含
`browser` 或 `烛龙浏览器` 时，第一个参数不是子命令就自动补 `open`，所以双击 exe
（没有参数）会直接开窗，`烛龙浏览器.exe https://example.com` 也等价于
`zhulong.exe open https://…`。`zhulong.exe` 自己的行为一字未改：无参数仍然打印用法。

打包目录约定（`examples\` 必须与 exe 同目录，首页是 `examples\index.html`）：

```
dist\
  烛龙浏览器.exe      双击即开窗；也可带网址/文件当命令行用
  zhulong.exe         纯命令行入口（open/render/dom/layout/kb/api…）
  zhulong-script.exe  页面脚本进程（仅 --engine boa 需要）
  examples\           首页与示例页
  使用说明.txt        给使用者的能力边界与快捷键
```

### 字体

- `render` / `open` / `layout` 都接受 `--font <路径>`。文件不存在、被截断、不是字体，
  或是 WOFF / Variable 等不支持的格式时，命令会以一句中文说明退出，不会崩溃。
  TrueType（`.ttf`/`.ttc`）与 CFF 轮廓的 OpenType（含 CID-keyed CFF、`.otf`/`.ttc`）都能解析；
  本机缺少真实 CFF 中文字体，真机验证仍待国产 OS 环境（见 R31 / N21）。
- 不指定 `--font` 时，按 `simhei.ttf`、`Deng.ttf`、`msyh.ttc`、`simsun.ttc`、`arial.ttf`
  （以及 Linux / macOS 上几个常见的开源字体）的顺序，在**当前平台的**系统字体目录里
  找第一个能加载的文件；`.ttc` 取第一个能用的 face。目录按平台分：
  Windows 是 `%WINDIR%\Fonts` 与 `%LOCALAPPDATA%\Microsoft\Windows\Fonts`，
  Linux 与国产 OS 是 `/usr/share/fonts`、`/usr/local/share/fonts`、`~/.fonts`、`~/.local/share/fonts`，
  macOS 是 `/System/Library/Fonts`、`/Library/Fonts`。
- 都找不到时回退到内置的 5×7 点阵字体，并在 stderr 提示一句；此时中文仍是方框。
- 字体文件只在运行时读取，仓库里没有任何系统字体的拷贝。

## 它想解决什么

现有内核的"底层短板"不是某个功能缺失，而是**复杂度本身**：数千万行代码互相纠缠，
任何一次改动都要在整个内核里推理后果。Zhulong 用四条规则把这个成本压下去：

| 短板 | 做法 | 落实方式 |
| --- | --- | --- |
| 内存安全靠人 | **核心里不允许 `unsafe`** | 29 个 crate 的源码里都有 `#![forbid(unsafe_code)]`（`zl-platform` 的抽象层另加 `deny`）；真实 `unsafe` 只在平台实现层的两个文件：`zl-platform/src/win32.rs`（25 处，M8 新增 1 处 RtlGenRandom 熵源）与 `zl-platform/src/schannel.rs`（14 处，每处带 `// SAFETY:`） |
| 依赖树失控 | **零第三方依赖（M8 起一个例外）** | HTML、CSS、字体、布局、光栅化、PNG 编码全部手写；M0–M7 的 25 个 crate 零依赖，M8 新增的 4 个 crate 中只有 `zl-wasm` 使用用户批准的 `wasmi = "=0.32.3"`；`Cargo.lock` 共 29 个自有包 + 40 个 wasmi 闭包包，`source =` 41 行全部落在 wasmi 闭包内（`deps_allowlist` 护栏逐包核验） |
| 状态纠缠、难以并行 | **每个阶段都是输入的纯函数** | 样式、布局都不修改 DOM、不保存可变状态；同一份样式树可以用不同视口在多个线程上并行布局 |
| 出问题时看不到中间结果 | **每个阶段的产物都是不可变快照，可导出** | `Page::dom()` / `styles()` / `layout()` / `snapshot()`，命令行可直接打印 DOM 树与布局树 |

## 架构

```
bytes ──► zl-html ──► zl-dom ──► zl-css ──► zl-layout ──► zl-paint ──► zl-platform ──► 屏幕
           解析        树        样式计算      布局            光栅化        Win32 上屏
                                            │
                                            └── zl-text（TrueType 解析、字体度量与字形光栅化）
zl-geom：矩形、颜色      zl-engine：把以上串成 Page（加载、重绘、滚动、命中测试）
zhulong：命令行与最小浏览器窗口

URL ──► zl-kernel（文档加载器：file: 与 http:）──► zl-netctx（网络上下文：Cookie / 缓存 / 重定向）
              │
              └── zl-net（URL / MIME / 字符集 / HTTP 客户端）──► zl-inflate（DEFLATE / gzip / zlib）
```

| crate | 职责 | 代码行数 |
| --- | --- | --- |
| `zl-geom` | 轴对齐矩形、sRGB 颜色与 Porter-Duff 合成、四边值 | 216 |
| `zl-dom` | arena 存储的 DOM 树（`NodeId` 索引，无生命周期纠缠） | 306 |
| `zl-html` | 手写 HTML5 子集词法分析器与容错的树构建 | 757 |
| `zl-css` | CSS 词法/语法、选择器与特指度、层叠、计算样式、定位/flex 属性、UA 样式表 | 3179 |
| `zl-text` | 文本引擎接口；手写 TrueType 解析（sfnt/TTC、glyf、cmap、kern）与覆盖率光栅化；内置 5×7 点阵字体作兜底 | 2582 |
| `zl-layout` | 块级堆叠、外边距合并、定位、浮动、单轴 flex、溢出裁剪、行内格式化上下文 | 2062 |
| `zl-paint` | 抗锯齿矩形填充、边框、布局树光栅化（含裁剪与 z-index）、画布拼接、PNG 编码 | 542 |
| `zl-engine` | `Page`：加载、视口变化、滚动、绘制、命中测试 | 369 |
| `zl-inflate` | 自研 DEFLATE / gzip / zlib 解码（RFC 1951、1952、1950） | 947 |
| `zl-net` | URL 解析、MIME 与字符集、请求头、Cookie、HTTP/1.1 客户端 | 2987 |
| `zl-principal` | 主体身份（人 / AI / 程序）与 ID 分配 | 247 |
| `zl-netctx` | 网络上下文：Cookie 罐、HTTP 缓存、HSTS 表、上下文与注册表、绑定策略 | 2065 |
| `zl-kernel` | 内核雏形：主体表、上下文表、可注入时钟、文档加载器（`file:` / `http:`） | 604 |
| `zl-platform` | 平台抽象层（窗口 trait、路径与 `file:` URL 转换）与 Win32 实现（唯一的 `unsafe`） | 1556 |
| `zhulong` | 命令行、浏览器外壳（工具栏/历史/地址栏）、字体查找 | 1247 |

（表中行数为 M2 收尾时的统计，M3 之后未重算，仅作规模参考。）

M5 新增 crate（零第三方依赖，均 `#![forbid(unsafe_code)]`）：`zl-json`（自研 JSON 编解码）、
`zl-task`（Task 模型 / 状态机 / 时间线导出 / Document）、`zl-principal`（主体 / 能力 / 权限矩阵 / 审批），
`zl-sched`（就绪队列 / 配额计量 / 步执行器）、`zl-taskcenter`（任务中心 HTML/动作/视图）。
`zl-kernel` 从 M3 的文档加载器扩展为 M5 任务内核；`zhulong` 增加 `task` 六子命令。

M6 新增 crate（同样零第三方依赖、`forbid(unsafe_code)`）：`zl-ipc`（13 字节帧协议 / Transport / Endpoint）、
`zl-js`（`ScriptEngine` trait + 诚实桩 + `FakeEngine`，不绑死任何引擎）、
`zl-webapi`（绑定元数据 + `bindings!` 三道防线 + R-L1-a 布局依赖标注）、
`zl-scripthost`（bin `zhulong-script`：握手 → 装桩 → 桩指令）。
`zl-kernel` 接入脚本会话与崩溃隔离；`zhulong` 增加 `ipc --trace` / `webapi --list` 子命令。
M7 新增两个同样零依赖的 crate：`zl-semantic`（语义快照 v1 / 八组规则提取 / 模板提取 / `LanguageModel` trait + `NoModel` + `ModelGate`）、
`zl-kb`（Schema 校验 / 追加式 JSONL / 启动重建索引 / 查询鉴权导出）；`zl-task` 增加 `render_need`，
`zl-kernel` 增加 Semantic 执行器、人接管与知识库桥接，`zl-taskcenter` 增加语义面板，
`zhulong` 增加 `kb query/export`。共 25 个自有 crate，`Cargo.lock` 里 `source =` 0 行。

M8 新增三个 crate：`zl-api`（方法表宏 + 唯一分发 + 内存令牌 + 行式本地服务）、`zl-mcp`（bin `zhulong-mcp`，JSON-RPC 2.0 stdio 工具面）、
`zl-wasm`（wasmi 0.32.3 宿主、只读时钟白名单、fuel/内存计量）——**`wasmi` 是唯一获用户批准的第三方依赖，仅限 `zl-wasm`**；
`zl-kernel` 增加 API 门面与 Wasm 桥接、`zl-netctx` 增加导出/导入/事件日志、`zl-kb` 增加 schema 冲突拒绝与迁移钩子签名，
`zhulong` 增加 `api` 与 `kb migrate` 子命令。共 29 个自有 crate，`Cargo.lock` `source =` 41 行全部落在 wasmi 闭包内。

M6B 新增 crate：`zl-js-boa`（Boa 0.22 宿主：`ScriptEngine` 九方法、thread_local + `Rc<RefCell>` 零 unsafe 宿主回调桥接、
GC 根 + 句柄表、值双向转换；根部 `#![forbid(unsafe_code)]`）——**`boa_engine =0.22.0` 是第二枚获用户批准的第三方闭包，仅限 `zl-js-boa`**；
`zl-html` 增加 `script_sources` 脚本收集，`zl-webapi` 的 `appendChild` 改走 `Dom.Set` 真实写 DOM（签名不变），
`zl-kernel` 增加 `DomSet` 分支与脚本时间线，`zhulong` 增加 `open --engine boa` 与 `--no-js`。
共 30 个自有 crate，`Cargo.lock` `source =` 157 行全部落在 wasmi ∪ boa 双闭包内（逐包名显式清单 + 假包负例护栏）。

依赖方向严格单向：下层对上层一无所知。文本引擎通过 trait 注入，布局与绘制只认 `TextEngine`，
所以点阵字体、TrueType 与 CFF 引擎可以互换，将来换别的解析器也不需要改布局代码。

## 已支持

- **HTML**：标签、属性、注释、字符引用（命名/十进制/十六进制）、`<script>`/`<style>` 原始文本、
  常见的容错（`<li>`/`<p>`/`<td>`/`<tr>` 隐式结束、未闭合标签、错位结束标签）
- **CSS**：类型/`*`/class/id/属性选择器，后代与子代组合器，特指度与层叠顺序，`!important`，行内样式，
  `<style>` 元素；`rgb()/rgba()/hsl()/hsla()`、十六进制、148 个命名颜色；`em/rem/vw/vh/%`、`currentcolor`；简写属性；
  `font-weight`（数字与 `bold` / `bolder` / `lighter`，`<b>` / `<strong>` / `<h1>`–`<h6>` 默认加粗）
- **布局**：块级堆叠、盒模型、`auto` 外边距居中、`min/max-width|height`、行内格式化上下文
  （断行、基线对齐、`<br>`、嵌套行内盒跨行拆分、匿名块）、`inline-block` 收缩适配、
  中日韩文字按字断行与行首行尾禁则、超长单词紧急断行、`text-align`、`line-height`、`white-space`、
  **外边距合并**（相邻/父子/负边距，`inline-block` 不合并）、**相对/绝对/固定定位**与 z-index 绘制顺序、
  **浮动绕排与 `clear`**、**单轴 flex**（row/column、wrap、grow、align-items、`align-self`、gap、
  `row-reverse`/`column-reverse`/`wrap-reverse`）、
  **表格**（按标签识别 `table`/`thead`/`tbody`/`tfoot`/`tr`/`td`/`th`，默认列宽均分，`colspan`/`rowspan` 占槽位，
  嵌套表格、`th` 默认加粗居中；显式声明 `table-layout:auto` 时按内容自适应列宽、`border-collapse:collapse` 时合并相邻单元格共享边）、
  **grid 布局**（`display:grid`/`inline-grid`，显式 `grid-template-columns/rows` 的 px/%/fr/auto 轨道与 `gap`，
  row-major 自动放置 + `grid-column/row` 的 `起始`/`span n`；不做 `repeat()`/`minmax()`/命名区域/隐式轨道）、
  **溢出裁剪与滚动条占位**、
  **容器滚动 API**（`Page::set_container_scroll` / `container_scroll` / `scroll_range`、
  `scrollable_container_at`，绘制与命中共享同一视图变换）、
  **外链样式表**（`<link rel="stylesheet">`，本地相对路径与绝对 URL，网络经会话加载；
  `media` 只认屏幕、`disabled` 跳过；取不到就按空样式降级，不影响页面打开）、
  `vertical-align: top/middle/baseline/bottom`、`<button>` UA 样式、
  中英标点禁则（`,` 不落行首、`(` 不落行尾）
- **绘制**：抗锯齿矩形与遮罩、背景色、实线/虚线/点线边框、文字、透明度合成、PNG 输出
- **文字**：手写的 TrueType 解析器——sfnt 容器与 TTC 集合、`glyf` 简单/复合字形（偏移、缩放、点匹配，
  嵌套上限 8 层）、cmap 格式 4/12、`hmtx` 步进、`kern` 格式 0 字距；扫描线非零环绕覆盖率光栅化
  （竖直 4 级采样、水平解析精确）、1/4 像素子像素定位、按字形 + 字号缓存的掩码、合成加粗；
  缺字回退 `.notdef`；解析全程带边界检查，坏字体只会得到错误而不会 panic
- **字体回退链与 GPOS**：`FontFallbackChain` 可按字符/家族逐字形选字体（需显式装配，默认保持单字体行为）；
  GPOS PairPos format 1 字距 + MarkToBase format 1 附着定位，与旧 `kern` 按字形对二选一不双算，
  坏表整体降级为无 GPOS；GSUB/liga 与真机 CFF 中文字体覆盖未做
- **CFF 轮廓**：自研 CFF1 与 CID-keyed CFF（Top DICT 的 `ROS` / `FDArray` / `FDSelect`，
  含真实字体常用的 `FDSelect` format 3）与 Type 2 CharString 解析，`zl-text` 公开 API 不变；
  本机没有真实 CFF 中文字体，只验证了按规范构造的字节可解析（R31）
- **页面**：视口变化重排、滚动、整篇截图、命中测试、链接拾取、根元素背景铺满画布、
  容器滚动偏移（`set_container_scroll`，偏移存 `Page`、不污染布局树）
- **增量渲染**：DOM 脏集（`DomEdit` / `DirtySet` / `diff`，`lineage` 世系号解决 arena 的
  `NodeId` 稳定性）、增量样式（只重算脏子树，祖先选择器触发保守重算）、增量布局
  （安全门内复用干净子树并平移）、增量绘制（只重绘脏区 + 滚动平移画布）；
  `Page::relayout_dirty()` 返回需重绘的视口矩形，`Page::set_scroll()` 只重画露出区域；
  增量结果与全量**逐节点 / 逐字节 / 逐像素相等**（QA 独立对抗验收）。
  GUI 外壳已消费增量 API（`render_incremental` + `PaintStats`，见下文「已知限制」）
- **网络**：URL 解析与百分号规范化编码（中文路径/查询可直接用）、MIME 与字符集
  （自研 GB18030/GBK 解码）、请求头、Cookie（RFC 6265）、自研 DEFLATE/gzip/zlib 解码、
  HTTP/1.1 客户端；TLS 已在生产路径装配（Windows SChannel 走系统信任链，
  非 Windows 保持 `Unsupported` 桩），`https://` 实测可访问公网；网络上下文按
  「jar → cache → http → 回写」编排，跟随重定向（上限 5 跳，跨域剥 Cookie），
  Cookie 罐 / 缓存 / HSTS 表**每个上下文一份**，两个上下文之间结构上互不可见；
  `zhulong open` 接受 `http(s)://` 与 `file://` 地址
- **平台抽象**：窗口后端 trait（`WindowBackend` / `EventSink` / `EventSource`）与字体、
  TLS 后端 trait；路径与 `file:` URL 的双向转换（Windows 盘符、POSIX 绝对路径、UNC 三种形态往返一致）、
  数据目录（Windows `%LOCALAPPDATA%\zhulong`，Linux `$XDG_DATA_HOME/zhulong`，
  可用 `ZHULONG_DATA_DIR` 覆盖）；无窗口平台自动降级为 headless 渲染出 PNG
- **任务内核（M5）**：`zhulong task` 六子命令——`create`（人 / AI / 程序主体，GUI / Headless / Semantic 三模式）、
  `list` / `show` / `cancel` / `export`（导出格式 v1，清单任务编号与 CLI 一致）/ `run`（按步执行，持久化状态与主体）。
  内核侧有 Task 状态机与终态（成功 / 失败 / 拒绝 / 取消）、步 / 动作、时间线导出、权限矩阵与审批流
  （审批人须有 `SideEffect` 能力，无权裁决零副作用）、就绪队列（优先级 + 提交序、不抢占）、
  配额计量（每阶段检查点）、任务 Document（Semantic 模式可跳过布局与绘制）、Headless 渲染、
  多窗口与任务中心 HTML 视图。任务终止与内存上限只在阶段边界检查，无进程级硬顶
- **脚本骨架（M6）**：脚本在独立进程运行（`zhulong-script`），与内核经自研 13 字节帧 IPC 协议
  （`zl-ipc`：小端头 + UTF-8 JSON 控制负载 + 二进制大块，`zhulong ipc --trace` 可打印帧）；
  `ScriptEngine` trait 可注入（`zl-js`：`eval/call/define_global/...`，`stub|fake|boa` 三实现可选，
  桩对未知 JS 明确报 `UnsupportedByStub`，绝不静默假成功）；
  Web API 绑定层（`zl-webapi`）强制元数据：每个 API 必须声明 `needs`（是否需要布局）/`effect`（副作用）
  /`caps`（能力），`zhulong webapi --list` 可查；R-L1-a 布局依赖全名单标注，几何调用
  （`getBoundingClientRect` 等 19 项）在内核留痕（`LayoutDependency` + 原因码，M7 语义引擎的输入）；
  **脚本进程崩溃不影响内核与 GUI**（QA 真实 kill 进程实测），Job Object 挂载失败自动降级普通子进程
- **语义引擎（M7）**：`SemanticSnapshot` v1 九分组（`title/landmarks/headings/blocks/links/forms/tables/images/extras`），
  每条数据带 `NodeLocator{doc,node,revision,path}` 可回链 DOM 节点；规则提取是纯函数、不接大模型，
  三类隐藏元素（`display:none`/`visibility:hidden`/`aria-hidden`）均保留并标 `hidden_reason`，
  `ExtractOptions` 默认剔除前两者、保留 `visibility:hidden`；语义文档入口 `parse_document()` 补全
  `html/head/body`（默认 `parse()` 行为不变）。`render_need` 按 R-L1-a~e / R-L2-a~c 八条规则决定临时升级到布局级，
  步末自动降级，连续升级给改模式建议；几何 API 在 `deny` 策略下报中文错、不伪造零尺寸。
  `LanguageModel` trait 可注入，默认 `NoModel`（三处调用点零请求零时间线），`ModelGate` 每步独立预算、
  网页文本包在「不可信网页内容」分隔符里；不接真实大模型，远端客户端（G11）未做。
  知识库按 `(主体, 命名空间)` 隔离，追加式 JSONL + 启动重建索引，支持插入/查询/更新/删除/导出、
  跨主体读写被拒、截断半行可恢复；`zhulong kb query/export` 可查可导，
  每条记录回链快照编号、URL 与节点路径。任务中心语义面板按 schema 分组、可展开来源，
  「在窗口中打开」可从 Semantic 接管到 GUI 且状态与 DOM 快照不变。
  Semantic 模式默认跳过布局与绘制，不触发规则的页面导出无 `layout.json`/`frame.png`
- **扩展体系（M8）**：`zhulong api --stdio` 或 `zhulong api --port 7601 --token <令牌>` 启动本地 JSON Lines 服务——
  TCP 只绑 `127.0.0.1`、每条请求必须带有效令牌、无令牌回 `E_NO_SCOPE`；令牌 32 字节随机、仅内存态、明文只显示一次。
  方法表宏编译期强制「名称/参数/副作用/能力/作用域」五要素，`dispatch` 是内核唯一分发入口，错误码全中文，
  副作用动作走异步审批（`E_APPROVAL_REQUIRED` + `approval_id`，调用方轮询）。
  `zhulong-mcp` 提供 JSON-RPC 2.0 stdio 工具面（`initialize`/`tools/list`/`tools/call`），工具清单直接从方法表生成，
  不手抄；`snapshot` 经 MCP 与 API 取回的结果逐字节一致。
  `zl-wasm` 用 wasmi 0.32.3 解释执行 Wasm 提取器：宿主白名单首版只有只读时钟 `zhulong_clock_ms`，
  越权导入在加载期拒绝并写时间线；fuel/内存计量入 Task 配额，超限只让本次提取失败（Task 不必然失败）；
  输出并入语义快照 `extras` 且带组件来源。ABI 为 `extract(in_ptr, in_len) -> i64`（`out_ptr<<32|out_len`），
  因为稳定 Rust 的 wasm32 目标不支持多值返回。
  网络上下文可克隆（带 Cookie 分区键）/导出/导入，导出含敏感信息必须经人审批（一次性），
  事件日志可导出 JSON Lines；知识库同名 schema 版本冲突当场拒绝并给迁移指引，
  `zhulong kb migrate` 仅人显式触发（迁移执行属 P1）；`kb.query/insert/update/delete/export` 五方法已全接线并受令牌作用域鉴权。

## 平台支持现状

| 平台 | 状态 | 说明 |
| --- | --- | --- |
| **Windows（Win32）** | 已完成 | 窗口上屏、输入事件、系统字体发现都是 Win32 实现，是当前的开发与验收平台。 |
| **Linux / 国产 OS** | 内核层与网络层跨平台可用；窗口后端待补；中文字体需真机验证 | 统信 UOS、麒麟 Kylin、openEuler、Anolis、Deepin 等都是 Linux 内核。渲染流水线与网络层只依赖 `std`，代码里没有任何 Windows 专属 API；系统字体目录按 Linux 口径查找。CFF 解析器已实现（P03），但本机没有真实 CFF 中文字体，**尚未在国产 OS 真机上验证**（R31 / N21）；过渡期用文泉驿等 TrueType 轮廓字体可正常显示中文。`zhulong open` 在无窗口平台会自动降级为 headless 出 PNG；X11 窗口后端（P11）尚未实现。 |
| **macOS** | 未验证 | 代码里没有 macOS 专属分支，也没有在 macOS 上跑过测试。字体目录按 macOS 口径写了（`/System/Library/Fonts`、`/Library/Fonts`），仅此而已。 |

**中文字体与 CFF 轮廓（已实现，但真机未验证）**：

- Linux / 国产 OS 上的中文字体主力是 CFF 轮廓（Noto Sans/Serif CJK、思源黑体等，
  文件头是 `OTTO`）。P03 已实现 CFF1 与 CID-keyed CFF 解析，包含真实字体常用的
  `FDSelect` format 3；`zl-text` 公开 API 不变，glyf 与 CFF 两套解析器并存。
- **R31 的现实约束**：本机 `C:\Windows\Fonts` 下 189 个 glyf face、0 个 CFF face，
  仓库里也没有真实 CFF 中文字体，因此只验证了「按规范构造的 CFF 字节能被解析」，
  **没有验证真实 Noto Sans CJK / 思源黑体能加载**。这不是靠多加测试能补的，
  需要 N21 国产 OS 真机环境。
- 过渡期仍建议用文泉驿 `wqy-zenhei.ttc` / `wqy-microhei.ttc`（TrueType 轮廓），
  或用 `--font` 显式指定一个 `.ttf` 文件；候选表把文泉驿排在 Noto 与思源之前正是为此。
- Windows 不受影响：黑体 `simhei.ttf` 是 glyf 轮廓，排在候选表第一位，
  中文渲染正常，渲染基线不变。

**跨平台护栏**：`crates/zl-platform/tests/cross_platform.rs` 会扫描 `crates/` 下所有 Rust 源码，
断言除 `crates/zl-platform/src/win32.rs` 与 `crates/zl-platform/src/schannel.rs`
（平台实现层里唯一允许出现 `unsafe` 与系统 API 的两个文件）之外，
没有 `std::os::windows`、`winapi`、`windows-sys`、硬编码的盘符路径，
也没有用反斜杠拼路径或在路径里拼 `.exe`。这条测试是给跨平台适配兜底的，改代码时别把它绕过去。

## 已知限制

- **JavaScript 为有限 v1；网络只到「能加载页面」这一层**。M6B 已接入 Boa 0.22：`--engine boa` 执行真实 JS，
  页面**内联** `<script>` 按文档顺序自动执行、单段失败隔离、可写回内核 DOM，`--no-js` 一键关闭；
  写回后的 DOM 直接参与 `open`（窗口 / 离屏）与 `render` 的布局绘制（2026-12-08 合流）。
  边界：外部脚本 `src` 只识别不执行（P1）；`async` 忽略、`defer` 与内联同义；无 `DOMContentLoaded`/`load` 事件；
  DOM 只有 `appendChild` 插入，尚无读取/查询；不承诺 Test262 全量与重框架页面流畅（**未复测第三方基准**）。`zhulong open` 接受
  `http(s)://` 与 `file://` 地址，两种协议均已实测可访问公网。HTTPS 用 Windows
  SChannel 系统信任链校验服务器证书；非 Windows 平台明确报 `Unsupported`
  （与「请求失败」分开）。HTTP 客户端 v1 不支持代理，也不支持 keep-alive
  （每请求一条连接）；重定向由网络上下文负责，最多 5 跳。
  URL 层按 RFC 3986 把路径、查询与片段做**规范化百分号编码**：裸的 UTF-8
  按 UTF-8 编码成 `%XX`（`/中文` → `/%E4%B8%AD%E6%96%87`），空格编码成 `%20`，
  已经合法的 `%XX` 原样保留、不会被二次编码。所以带中文或空格的地址可以直接
  用，请求行里不会出现裸空格或裸的非 ASCII 字符。与 WHATWG 仍有出入的是：
  WHATWG 会把路径里的制表符与换行**删掉**，这里把它们编码成 `%09`、`%0A`
  保留下来。
- **字体**：支持 TrueType 轮廓（`.ttf`、`.ttc`）与 CFF1 / CID-keyed CFF；
  WOFF、Variable 字体、OpenType 整形（GPOS/GSUB、连字、双向文本、印度系文字）都不支持，
  字距只认旧的 `kern` 表。
  没有字节码 hinting 与 LCD 亚像素渲染；粗体是水平膨胀出来的合成加粗，斜体没有实现；
  默认仍只用单个字体文件、缺字画 `.notdef`；`FontFallbackChain` 可按字符/家族逐字形回退，
  但需嵌入方显式装配（默认不自动装配）。GPOS PairPos/MarkToBase 最小子集已实现并验证。
  仓库不附带字体，机器上没有可用的系统字体时回退到内置的 5×7 点阵字体（仅 ASCII）。
  **本机没有真实 CFF 中文字体可做验证（R31）**，Linux / 国产 OS 真机上能否加载
  Noto Sans CJK / 思源黑体仍需实机确认；过渡期改用 TrueType 轮廓的中文字体
  （例如文泉驿），或用 `--font` 显式指定一个 `.ttf` 文件。
- 默认解析器是片段模式：不会自动补全 `<html>/<head>/<body>`；语义模式走 `parse_document()` 并列入口补全结构（不改变默认行为）。
- 布局不支持：`grid` 的 `repeat()`/`minmax()`/命名区域/隐式轨道/subgrid（显式轨道与自动放置已支持）；表格仍是**占位语义**（`rowspan` 单元格高度取所跨各行行高之和，跨行内容不重排/分配，内容超高会溢出格子）。
  列宽默认均分，显式 `table-layout:auto` 时按内容自适应；`border-collapse:collapse` 合并相邻单元格共享边，
  但只合并完全对齐的邻接，不支持 `border-spacing`/caption/colgroup/跨格内容重排。
- `overflow: auto/scroll` 的**容器滚动已接进外壳**：滚轮按指针位置分派（容器优先、到头链式滚整页），
  滚动条仍是 10px 占位条、不能拖拽，也没有横向滚动交互；嵌套滚动按最内层处理。
- 外链 CSS 只做 `<link rel="stylesheet">`：不处理 `@import`、`@media` 里的复杂条件、`charset` 声明；
  外链 404/超时静默降级为空样式（不影响页面打开），但会让页面少一层样式。
- 表格与滚动容器在增量路径上会整树降级（重排不产生脏区、只改偏移时 `relayout_dirty` 返回 ZERO），不做局部增量。
- 增量渲染的**内核 API 与 GUI 外壳均已接通**（脏集 → 增量样式 → 增量布局 → 增量绘制，
  外壳 `render_incremental` + `PaintStats` 消费脏区重绘），增量结果经 QA 独立对抗验收与全量
  **逐节点/逐字节/逐像素相等**；半透明底色等无法对齐的场景自动降级全量。GPU 合成仍无，
  整帧软件光栅化（对当前规模的页面在 10ms 量级）。
- 目前只实现了 Windows 窗口层；其他平台只有占位实现（见[平台支持现状](#平台支持现状)）。

## 路线图

- **M1 文本**（已完成）：TrueType/OpenType 解析与字形光栅化（抗锯齿、中文）、`kern` 字距、合成加粗
- **M2 布局**（已完成）：外边距合并、定位、浮动、单轴 flex、溢出裁剪、行内对齐与断行禁则、渲染基线、浏览器外壳
  - **L1 布局补齐**（第一组，2026-12-09）：表格（占位语义 + 嵌套 + `th` 默认样式）、flex
    `align-self` / `row-reverse` / `column-reverse` / `wrap-reverse`、容器滚动 API；
    十页 PNG 逐字节零变化，表格 PNG 独立基线；全量 2290 / 0 / 6
  - **内核渲染缺口补齐**（2026-12-11）：表格 `table-layout:auto` 内容自适应列宽、
    `border-collapse:collapse` 共享边合并、小数滚动 1px 接缝修复（退全量）；
    11 张 PNG 逐字节零变化，全量 2461 / 0 / 6
  - **grid 布局**（批次 1，2026-12-12）：`display:grid`/`inline-grid` 新车、显式 px/%/fr/auto
    轨道 + `gap` + 自动/显式放置 + 增量安全门；QA 2 轮 `ROUTE: NoOne`（Round1 抓 1 真 P0 已修）；
    11 张 PNG 逐字节零变化，全量 2516 / 0 / 6
  - **缩放/滚动条/接缝根治**（批次 2，2026-12-12）：Ctrl+±/0 外壳层位图缩放（默认 1.0 走原路径）、
    交互态滑块拖动（静态帧零变化）、整数滚动 1px 接缝根治（G5 绘制层零 diff 书面解禁仅限增量 region 分支）；
    QA 25 例 + 三档运行时拖动 4 例 `ROUTE: NoOne`；11 张 PNG 逐字节零变化，全量 2558 / 0 / 6
- **M3 网络**（已完成，2026-11-28）：HTTP/1.1 客户端、URL 解析与编码、GB18030/GBK 解码、
  网络上下文与内核接入、CFF 字体、SChannel TLS 后端、headless 降级、跨平台护栏；
  批次 A/B/C 全部交付，基线 1071 / 0 / 3，HTTPS 生产接线与握手残帧修复同日完成。
  **缺口**：代理未接（见 `docs/03-progress.md`）
- **M4 增量**（已完成，2026-11-29）：DOM 脏集（`DomEdit`/`DirtySet`/`diff`）、增量样式、
  增量布局（安全门内复用干净子树）、增量绘制（局部重绘 + 滚动平移）；
  全量测试 1102 / 0 / 3，QA 独立对抗验收 `ROUTE: NoOne`。
  **缺口**：GUI 外壳尚未消费增量 API（仍走全量 `Page::paint`），增量能力暂为内核 API
- **M5 任务内核**（已完成，2026-12-03，基线 1687 / 0 / 6，三批均 `ROUTE: NoOne`）：
  - 批次 A（已结项）：自研零依赖 JSON 编解码、Task 状态机与步/动作、时间线导出（格式 v1）、
    主体权限矩阵与审批流、引擎两层化（`StyledDocument`）。
  - 批次 B（已结项）：任务 Document（Semantic 可跳过布局）、就绪队列（优先级 + 不抢占）、
    配额计量（平台测量 + 调度判定、Win32 Job Object）、步执行器（每阶段检查点、超限转 Failed）。
  - 批次 C（已结项）：Kernel 与 Headless、多窗口、CLI `task` 六子命令、任务中心、模式切换，
    以及审批人鉴权（内核在 `decide()` 前校验 `SideEffect` 能力，无权主体零副作用）。
  设计见 `docs/05-m5-design.md`（v1.3 + D-14），批次 A 结论见 `docs/06-m5-batch-a-signoff.md`。
  **剩余边界**：任务终止与内存只有阶段边界保证（1 秒终止只对阶段边界成立，无进程级内存硬顶）。
- **M6 脚本**（骨架 2026-12-03，基线 1780 / 0 / 6，QA Round 2 `ROUTE: NoOne`；**引擎接入 M6B 2026-12-07 完成**，基线 2145 / 0 / 6，QA Round 1 `ROUTE: NoOne`）：
  骨架交付：脚本独立进程 + 自研 13 字节帧 IPC（`zl-ipc`）、可注入 `ScriptEngine` trait + 诚实桩（`zl-js`）、
  Web API 绑定与 R-L1-a 布局依赖标注（`zl-webapi`）、脚本宿主 `zhulong-script`、崩溃隔离与 Job Object 降级、
  `zhulong ipc --trace` / `webapi --list`。骨架设计见 `docs/09-m6-design.md`（含 D-15~D-18 裁定），PRD 见 `docs/08-m6-prd.md`。
  M6B 交付（用户批准 Boa 0.22）：`zl-js-boa` 适配器（`--engine boa`）、页面内联 `<script>` 自动执行（M6-20）、
  兼容冒烟与耗时基线（M6-21）、`--no-js`；PRD 见 `docs/14-m6b-prd.md`（U-M6B-1~3），设计见 `docs/15-m6b-design.md`（D-43~D-53）。
  2026-12-08 补合流：脚本写回的 DOM 直接供 `open`/`render` 布局绘制，容器与脚本来源改取内核文档自身的 DOM（同源节点编号）。
  **未做**：外部脚本 `src` 真实加载（M6-20-e，P1）、句柄/启动优化（M6-19-e，P1）、真实 `async` 并发与严格 `defer`（M6-20-f，P2）。
- **M7 语义**（已完成，2026-12-05，基线 1912 / 0 / 6，QA Round 1 抓 5 缺陷修复后 Round 2 `ROUTE: NoOne`）：
  语义快照 v1 与 DOM 路径互转（`zl-semantic`）、八组规则提取与模板、模型闸门（`NoModel` 默认）、
  `render_need` 八规则与 Semantic 执行器、人机接管、追加式知识库（`zl-kb`）、面板与 `zhulong kb query/export`。
  PRD 见 `docs/10-m7-prd.md`（14 P0），设计见 `docs/11-m7-design.md`（D-19~D-29 裁定）。
  **未做**：G11 远端模型客户端与 `zhulong model test`（P2，本轮不接真实大模型）；
  快照编号为内存态、每 `(task,doc)` 只留最新值且不持久化，重启后回链/历史步查询需另做持久化
- **M8 扩展**（已完成，2026-12-07，基线 2123 / 0 / 6，QA Round 1 抓 1 个源码缺陷修复后 Round 2 `ROUTE: NoOne`）：
  本地 API（`zhulong api` + 令牌 + 方法表 + 异步审批）、MCP 工具面（`zhulong-mcp`）、Wasm 沙箱提取器（`zl-wasm` + wasmi 0.32.3）、
  网络上下文导出导入与事件日志、KB schema 冲突拒绝；PRD 见 `docs/12-m8-prd.md`（9 P0），设计见 `docs/13-m8-design.md`（D-30~D-42）。
  **未做**：H07-b 迁移执行、H05-b 宿主白名单扩展（P1）；Wasm 单次提取 ABI 不支持图灵完备逻辑（已登记口径）。
- **M9 云端**（未开工）：节点注册、任务迁移、分布式调度；H06 的网络上下文导出已为其铺路

## 许可

双许可 `MIT OR Apache-2.0`，可任选其一：

- `LICENSE-MIT`：MIT 许可证全文
- `LICENSE-APACHE`：Apache License 2.0 全文

对外分发时请随附对应许可证文件。
