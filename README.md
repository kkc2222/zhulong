# Zhulong（烛龙）

一个用 Rust 从零编写的浏览器渲染内核。目标是**用更少的复杂度做出更安全、更容易看懂的内核**，
而不是在现有内核上打补丁。

> 当前状态：**M2「布局」**。一条从 HTML 字节到屏幕像素的完整流水线已经跑通，
> 有工具栏、后退/前进/刷新/首页按钮与地址栏的最小浏览器窗口；布局支持外边距合并、
> 定位、浮动、单轴 flex、行内对齐与断行禁则，并且有逐字节的 PNG 回归基线。
> 它还不能用来浏览真实的互联网（见[已知限制](#已知限制)）。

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

# 指定字体（TrueType 轮廓的 .ttf，或 .ttc 集合）；不指定时自动在系统字体目录里找
target/release/zhulong render examples/cjk.html --font C:/Windows/fonts/simhei.ttf --out cjk.png

# 把任意阶段"冻结"下来排查
target/release/zhulong dom    examples/demo.html
target/release/zhulong layout examples/demo.html --width 800
```

运行测试：`cargo test --workspace --offline`（含 1 个窗口上屏测试默认忽略）。窗口上屏自检需要桌面会话：
`cargo test -p zhulong --test window_smoke -- --ignored`。读不到系统字体的机器上，
`zl-text` 里验证真实字体的几个测试会跳过而不是失败。渲染回归基线在 `crates/zhulong/tests/snapshots/`，
改动布局后用 `UPDATE_SNAPSHOTS=1 cargo test -p zhulong --test render_regression` 显式更新。

### 窗口操作

- 顶部工具栏四个按钮：**< 后退 / > 前进 / R 刷新 / H 首页**；地址栏显示「页面标题 — 本地路径」。
- 快捷键：`Alt+←/→` 后退/前进、`F5` 刷新、`Alt+Home` 首页；`↑↓` 滚动、`PgUp/PgDn` 翻页、
  `Home/End` 到顶/底、`Esc` 退出。
- 点击网页中的本地链接会压入历史栈（最多 100 条）；`http(s)` 链接只在地址栏给出中文提示。
- 鼠标悬停在按钮或链接上会变成手形指针。`zhulong open` 不带文件名时打开中文首页。

### 字体

- `render` / `open` / `layout` 都接受 `--font <路径>`。文件不存在、被截断、不是字体，
  或是 CFF 轮廓的 OpenType（`OTTO`、常见的 `.otf`）时，命令会以一句中文说明退出，不会崩溃。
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
| 内存安全靠人 | **核心里不允许 `unsafe`** | 15 个 crate 的源码里都有 `#![forbid(unsafe_code)]`（`zl-platform` 的抽象层另加 `deny`）；全项目只有 `zl-platform/src/win32.rs` 一个文件含 `unsafe`（11 处 `unsafe` 块、5 处 `extern` 绑定） |
| 依赖树失控 | **零第三方依赖** | HTML、CSS、字体、布局、光栅化、PNG 编码全部手写；`Cargo.lock` 里只有自己的 15 个包 |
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

依赖方向严格单向：下层对上层一无所知。文本引擎通过 trait 注入，布局与绘制只认 `TextEngine`，
所以点阵字体和 TrueType 引擎可以互换，将来换别的解析器也不需要改布局代码。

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
  **浮动绕排与 `clear`**、**单轴 flex**（row/column、wrap、grow、align-items、gap）、
  **溢出裁剪与滚动条占位**、`vertical-align: top/middle/baseline/bottom`、`<button>` UA 样式、
  中英标点禁则（`,` 不落行首、`(` 不落行尾）
- **绘制**：抗锯齿矩形与遮罩、背景色、实线/虚线/点线边框、文字、透明度合成、PNG 输出
- **文字**：手写的 TrueType 解析器——sfnt 容器与 TTC 集合、`glyf` 简单/复合字形（偏移、缩放、点匹配，
  嵌套上限 8 层）、cmap 格式 4/12、`hmtx` 步进、`kern` 格式 0 字距；扫描线非零环绕覆盖率光栅化
  （竖直 4 级采样、水平解析精确）、1/4 像素子像素定位、按字形 + 字号缓存的掩码、合成加粗；
  缺字回退 `.notdef`；解析全程带边界检查，坏字体只会得到错误而不会 panic
- **页面**：视口变化重排、滚动、整篇截图、命中测试、链接拾取、根元素背景铺满画布
- **网络**：URL 解析（WHATWG 口径）、MIME 与字符集、请求头、Cookie（RFC 6265）、
  自研 DEFLATE/gzip/zlib 解码、HTTP/1.1 客户端；网络上下文按「jar → cache → http → 回写」
  编排，跟随重定向（上限 5 跳，跨域剥 Cookie），Cookie 罐 / 缓存 / HSTS 表**每个上下文一份**，
  两个上下文之间结构上互不可见；`zhulong open` 接受 `http://` 与 `file://` 地址
- **平台抽象**：窗口后端 trait（`WindowBackend` / `EventSink` / `EventSource`）、
  路径与 `file:` URL 的双向转换（Windows 盘符、POSIX 绝对路径、UNC 三种形态往返一致）、
  数据目录（Windows `%LOCALAPPDATA%\zhulong`，Linux `$XDG_DATA_HOME/zhulong`，
  可用 `ZHULONG_DATA_DIR` 覆盖）

## 平台支持现状

| 平台 | 状态 | 说明 |
| --- | --- | --- |
| **Windows（Win32）** | 已完成 | 窗口上屏、输入事件、系统字体发现都是 Win32 实现，是当前的开发与验收平台。 |
| **Linux / 国产 OS** | 内核层与网络层跨平台可用；**中文字体不可用** | 统信 UOS、麒麟 Kylin、openEuler、Anolis、Deepin 等都是 Linux 内核。渲染流水线（HTML/CSS/布局/绘制/文字）与网络层（URL/HTTP/Cookie/缓存）**只依赖 `std`**，代码里没有任何 Windows 专属 API；系统字体目录按 Linux 口径查找。但 `zl-platform` 在非 Windows 平台只有占位实现，`zhulong open` 还起不了窗口，只能用 `render` / `dom` / `layout` 这些不需要窗口的命令；而且**中文会显示为方框**（见下面的 CFF 说明）。 |
| **macOS** | 未验证 | 代码里没有 macOS 专属分支，也没有在 macOS 上跑过测试。字体目录按 macOS 口径写了（`/System/Library/Fonts`、`/Library/Fonts`），仅此而已。 |

**中文字体与 CFF 轮廓（必须如实说明的现实约束）**：

- **Linux 与国产 OS 上的中文字体主力是 CFF 轮廓**（Noto Sans/Serif CJK、思源黑体等，
  文件头是 `OTTO`）。当前内核的文字引擎**只支持 glyf 轮廓的 TrueType**，
  遇到 `OTTO` 会返回「字体格式暂不支持」并跳过该文件。
- 因此在 Linux 上会出现「字体文件明明在 `/usr/share/fonts` 里，中文却全是方框」的现象：
  字体被找到、被跳过，随后回退到内置的 5×7 点阵字体（只有 ASCII）。
  这不是配置问题，是内核能力边界。
- **CFF 支持属于 M3 的 P03，尚未落地。** 在它落地之前，Linux 上的中文渲染
  只能依赖 TrueType 轮廓的中文字体（文泉驿 `wqy-zenhei.ttc` / `wqy-microhei.ttc`
  是其中最常见的一种），因此字体候选表把文泉驿排在 Noto 与思源之前。
- Windows 不受影响：黑体 `simhei.ttf` 是 glyf 轮廓，排在候选表第一位，
  中文渲染正常，渲染基线不变。

**跨平台护栏**：`crates/zl-platform/tests/cross_platform.rs` 会扫描 `crates/` 下所有 Rust 源码，
断言除 `crates/zl-platform/src/win32.rs`（内核里唯一允许出现 `unsafe` 与 Win32 API 的地方）之外，
没有 `std::os::windows`、`winapi`、`windows-sys`、硬编码的盘符路径，
也没有用反斜杠拼路径或在路径里拼 `.exe`。这条测试是给跨平台适配兜底的，改代码时别把它绕过去。

## 已知限制

- **没有 JavaScript；网络只到「能加载页面」这一层**。`zhulong open` 现在接受
  `http://` 与 `file://` 地址，但**还没有 TLS**：`https://` 会明确报「暂不支持」
  （与「请求失败」分开），TLS 属于 M3 批次 C 的 P06。
  URL 层按 RFC 3986 把路径、查询与片段做**规范化百分号编码**：裸的 UTF-8
  按 UTF-8 编码成 `%XX`（`/中文` → `/%E4%B8%AD%E6%96%87`），空格编码成 `%20`，
  已经合法的 `%XX` 原样保留、不会被二次编码。所以带中文或空格的地址可以直接
  用，请求行里不会出现裸空格或裸的非 ASCII 字符。与 WHATWG 仍有出入的是：
  WHATWG 会把路径里的制表符与换行**删掉**，这里把它们编码成 `%09`、`%0A`
  保留下来。
- **字体**：只支持 TrueType 轮廓（`.ttf`、`.ttc`）；CFF 轮廓的 `.otf`、WOFF、Variable 字体、
  OpenType 整形（GPOS/GSUB、连字、双向文本、印度系文字）都不支持，字距只认旧的 `kern` 表。
  没有字节码 hinting 与 LCD 亚像素渲染；粗体是水平膨胀出来的合成加粗，斜体没有实现；
  只用一个字体文件，缺字直接画 `.notdef`，没有按字符范围切换字体的回退链
  （例如 simhei 里半角 `¥`（U+00A5）不可用，全角 `￥`（U+FFE5）可用）。
  仓库不附带字体，机器上没有可用的系统字体时回退到内置的 5×7 点阵字体（仅 ASCII）。
  **Linux 上的中文字体多为 CFF 轮廓，当前内核加载不了，中文会显示为方框**；
  CFF 支持（M3 的 P03）落地之前，Linux 需要改用 TrueType 轮廓的中文字体
  （例如文泉驿），或用 `--font` 显式指定一个 `.ttf` 文件。
- 解析器是片段模式：不会像浏览器那样自动补全 `<html>/<head>/<body>`。
- 布局不支持：`grid`、**表格**（`table/tr/td` 只按普通块级盒子排列，`rowspan/colspan` 不生效）、
  多层 flex 的交叉轴覆盖（`align-self`）、真正的滚动条拖拽与横向滚动交互。
- `overflow: auto/scroll` 只画滚动条占位，不提供拖动与滚动容器内的独立滚动；页面级滚动由窗口负责。
- `display: inline-flex` 的交叉轴对齐按容器统一处理，不读取单个 item 的覆盖值。
- 没有增量布局与 GPU 合成：每次变化都全量重排，整帧软件光栅化（对当前规模的页面在 10ms 量级）。
- 目前只实现了 Windows 窗口层；其他平台只有占位实现（见[平台支持现状](#平台支持现状)）。

## 路线图

- **M1 文本**（已完成）：TrueType/OpenType 解析与字形光栅化（抗锯齿、中文）、`kern` 字距、合成加粗
- **M2 布局**（已完成）：外边距合并、定位、浮动、单轴 flex、溢出裁剪、行内对齐与断行禁则、渲染基线、浏览器外壳
- **M3 网络**：HTTP/1.1 客户端、URL 解析、编码与 MIME 类型、网络上下文与内核接入
  （进行中：纯函数层、存储层、网络上下文、上下文注册表与内核雏形已完成；
  TLS（SChannel）与字符集解码表在后续批次）
- **M4 增量**：脏区重排、部分光栅化、合成
- **M5 脚本**：在独立进程里运行的解释器，通过消息与页面交互

## 许可

MIT OR Apache-2.0
