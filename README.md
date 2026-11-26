# Zhulong（烛龙）

一个用 Rust 从零编写的浏览器渲染内核。目标是**用更少的复杂度做出更安全、更容易看懂的内核**，
而不是在现有内核上打补丁。

> 当前状态：**M1「文本」**。一条从 HTML 字节到屏幕像素的完整流水线已经跑通，
> 可以打开窗口、滚动、点击本地链接；文字由手写的 TrueType 解析器与覆盖率光栅化器画出，
> 中英文都能正常显示。它还不能用来浏览真实的互联网（见[已知限制](#已知限制)）。

## 快速开始

```bash
cargo build --release

# 把示例页面渲染成 PNG（--full 输出整篇文档）
target/release/zhulong render examples/demo.html --width 800 --height 600 --full --out demo.png

# 中文 / 中英混排 / 粗体 / 大字号
target/release/zhulong render examples/cjk.html --width 800 --full --out output/cjk.png

# 打开窗口浏览本地页面（↑↓ 滚动、PgUp/PgDn 翻页、Esc 退出）
target/release/zhulong open examples/demo.html

# 指定字体（TrueType 轮廓的 .ttf，或 .ttc 集合）；不指定时自动在系统字体目录里找
target/release/zhulong render examples/cjk.html --font C:/Windows/fonts/simhei.ttf --out cjk.png

# 把任意阶段"冻结"下来排查
target/release/zhulong dom    examples/demo.html
target/release/zhulong layout examples/demo.html --width 800
```

运行测试：`cargo test --workspace`（109 个，其中 1 个窗口上屏测试默认忽略）。窗口上屏自检需要桌面会话：
`cargo test -p zhulong --test window_smoke -- --ignored`。读不到系统字体的机器上，
`zl-text` 里验证真实字体的几个测试会跳过而不是失败。

### 字体

- `render` / `open` / `layout` 都接受 `--font <路径>`。文件不存在、被截断、不是字体，
  或是 CFF 轮廓的 OpenType（`OTTO`、常见的 `.otf`）时，命令会以一句中文说明退出，不会崩溃。
- 不指定 `--font` 时，按 `simhei.ttf`、`Deng.ttf`、`msyh.ttc`、`simsun.ttc`、`arial.ttf`
  （以及 Linux / macOS 上几个常见的开源字体）的顺序，在 `%WINDIR%\Fonts` 等系统字体目录里
  找第一个能加载的文件；`.ttc` 取第一个能用的 face。
- 都找不到时回退到内置的 5×7 点阵字体，并在 stderr 提示一句；此时中文仍是方框。
- 字体文件只在运行时读取，仓库里没有任何系统字体的拷贝。

## 它想解决什么

现有内核的"底层短板"不是某个功能缺失，而是**复杂度本身**：数千万行代码互相纠缠，
任何一次改动都要在整个内核里推理后果。Zhulong 用四条规则把这个成本压下去：

| 短板 | 做法 | 落实方式 |
| --- | --- | --- |
| 内存安全靠人 | **核心里不允许 `unsafe`** | 9 个核心 crate 全部 `#![forbid(unsafe_code)]`；全项目只有 `zl-platform` 的 `win32.rs` 一个文件含 `unsafe`（约 20 条 Win32 声明） |
| 依赖树失控 | **零第三方依赖** | HTML、CSS、字体、布局、光栅化、PNG 编码全部手写；`Cargo.lock` 里只有自己的 10 个包 |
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
```

| crate | 职责 | 代码行数 |
| --- | --- | --- |
| `zl-geom` | 轴对齐矩形、sRGB 颜色与 Porter-Duff 合成、四边值 | 216 |
| `zl-dom` | arena 存储的 DOM 树（`NodeId` 索引，无生命周期纠缠） | 306 |
| `zl-html` | 手写 HTML5 子集词法分析器与容错的树构建 | 757 |
| `zl-css` | CSS 词法/语法、选择器与特指度、层叠、计算样式、UA 样式表 | 2523 |
| `zl-text` | 文本引擎接口；手写 TrueType 解析（sfnt/TTC、glyf、cmap、kern）与覆盖率光栅化；内置 5×7 点阵字体作兜底 | 2479 |
| `zl-layout` | 块级堆叠、行内格式化上下文、`inline-block` | 937 |
| `zl-paint` | 抗锯齿矩形填充、边框、布局树光栅化（含文字掩码合成）、PNG 编码 | 450 |
| `zl-engine` | `Page`：加载、视口变化、滚动、绘制、命中测试 | 332 |
| `zl-platform` | Win32 窗口、消息循环、输入事件（唯一的 `unsafe`） | 638 |
| `zhulong` | `open` / `render` / `dom` / `layout` 命令行；`--font` 与系统字体查找 | 413 |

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
  中日韩文字按字断行与行首行尾禁则、超长单词紧急断行、`text-align`、`line-height`、`white-space`
- **绘制**：抗锯齿矩形与遮罩、背景色、实线/虚线/点线边框、文字、透明度合成、PNG 输出
- **文字**：手写的 TrueType 解析器——sfnt 容器与 TTC 集合、`glyf` 简单/复合字形（偏移、缩放、点匹配，
  嵌套上限 8 层）、cmap 格式 4/12、`hmtx` 步进、`kern` 格式 0 字距；扫描线非零环绕覆盖率光栅化
  （竖直 4 级采样、水平解析精确）、1/4 像素子像素定位、按字形 + 字号缓存的掩码、合成加粗；
  缺字回退 `.notdef`；解析全程带边界检查，坏字体只会得到错误而不会 panic
- **页面**：视口变化重排、滚动、整篇截图、命中测试、链接拾取、根元素背景铺满画布

## 已知限制

- **没有网络、没有 JavaScript**。只能打开本地文件，`http(s)` 链接点击后仅提示。
- **字体**：只支持 TrueType 轮廓（`.ttf`、`.ttc`）；CFF 轮廓的 `.otf`、WOFF、Variable 字体、
  OpenType 整形（GPOS/GSUB、连字、双向文本、印度系文字）都不支持，字距只认旧的 `kern` 表。
  没有字节码 hinting 与 LCD 亚像素渲染；粗体是水平膨胀出来的合成加粗，斜体没有实现；
  只用一个字体文件，缺字直接画 `.notdef`，没有按字符范围切换字体的回退链
  （例如 simhei 里半角 `¥`（U+00A5）不可用，全角 `￥`（U+FFE5）可用）。
  仓库不附带字体，机器上没有可用的系统字体时回退到内置的 5×7 点阵字体（仅 ASCII）。
- 解析器是片段模式：不会像浏览器那样自动补全 `<html>/<head>/<body>`。
- 布局不支持：外边距合并、浮动、定位（`absolute`/`fixed`）、`flex`、`grid`、表格、溢出裁剪与横向滚动。
- 没有增量布局与 GPU 合成：每次变化都全量重排，整帧软件光栅化（对当前规模的页面在 10ms 量级）。
- 目前只实现了 Windows 窗口层；其他平台只有占位实现。

## 路线图

- **M1 文本**（已完成）：TrueType/OpenType 解析与字形光栅化（抗锯齿、中文）、`kern` 字距、合成加粗
- **M2 布局**：外边距合并、浮动、定位，然后是 `flex`
- **M3 网络**：HTTP/1.1 客户端、URL 解析、编码与 MIME 类型
- **M4 增量**：脏区重排、部分光栅化、合成
- **M5 脚本**：在独立进程里运行的解释器，通过消息与页面交互

## 许可

MIT OR Apache-2.0
