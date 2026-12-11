# 烛龙「浏览器实用小功能」增量架构设计（第四组）

| 项目 | 内容 |
| --- | --- |
| 文档版本 | v1.0（2026-12-11） |
| 作者 | 高见远（架构师） |
| 文档性质 | **增量架构设计**。上位需求真相源：`docs/22-browser-utilities-prd.md`（261 行 / 6 条 P0 / 3 条 P1 / C1–C9 / 9 问）。本文件**不重写**任何历史文档，只在 §0.1 登记覆盖关系。 |
| 代码基线 | 第一组 + 第二组（`render_incremental`/`PaintStats`/脏区重绘）+ 第三组（字体回退 + GPOS）+ 地址栏输入（`WM_CHAR`/`AddressEditor`/Ctrl+L）+ 外链 CSS + 滚轮分派，均已结项；全量 **2373 通过 / 0 失败 / 6 忽略**（`final_baseline_g3.log` 实测求和）；HEAD `b1978b7`；`Cargo.lock` 中 `source =` **157 行**；`// SAFETY:` 注释计数 `win32.rs` **25** / `schannel.rs` **14**（宽松 `grep unsafe` 口径为 29 / 19，**以 SAFETY 注释数为准**）；10 页 PNG 基线在 `crates/zhulong/tests/snapshots/`。 |
| 新裁定编号 | **D-109 起**（D-77～D-108 已用，上一组最高 D-108）。 |
| 交付范围 | **只做第四组**：① 页面内查找（`Ctrl+F`，P0）；② 本地收藏（`Ctrl+D`，P0）；③ 历史记录下拉（`Ctrl+H`，P1，C7 裁定本组交付）。缩放、多窗口/任务切换、跨片段查找、页面源码、Tab 焦点、滚动条一律不夹带（P2）。 |
| 语言 | 简体中文（文档、代码注释、状态提示、错误文本一律简体中文）。 |
| 阅读对象 | 主理人、工程师、QA。 |
| 硬红线 | 零第三方依赖；核心 crate `#![forbid(unsafe_code)]`；基线 2373/0/6 只增不减；全中文；不推翻既有公开签名；P2 项零夹带。 |

---

## 0. 覆盖登记、用户裁定与规格优先级

### 0.1 覆盖关系（承接 PRD §1 全量事实，历史原文一律不改写）

> 本设计只**登记**「谁落实为什么」，历史原文由主理人在收尾时按惯例另记指针。

| # | PRD 位置 | 历史要点 | 本设计落实为 | 实现落点 |
| --- | --- | --- | --- | --- |
| 1 | PRD §1.1 | `Key` 18 变体，Ctrl 仅 `Ctrl+L` | 末尾追加 `Find/Bookmark/History`（18→21），旧变体零 diff | §2.2、D-110、T01 |
| 2 | PRD §2 / C2 | 缩放不做（resize ≠ zoom） | 登记 P2 遗留，零夹带 | D-109、D-131、§15 |
| 3 | PRD §2 / C3 | 多窗口/任务切换不做 | 登记 P2 遗留，`run_window_loop` 不改为多窗口循环 | D-109、D-131 |
| 4 | PRD §1.5 | `LayoutTree::fragments()` + `FragmentKind::Text` 公开 | `find.rs` 纯函数做**片段内子串匹配**，整片段矩形命中 | D-112、§4.2 |
| 5 | PRD §4.2 U-G4-9 / C4 | 跨片段匹配为条件项 | **作废**（主理人裁定收窄），列 P2 遗留 | D-112、D-131 |
| 6 | PRD §3.3 / C5 | 高亮走新绘制入口 | 新增 `render_with_overlays`，冻结函数零 diff；**强制** `run_window_loop` 两处切换 | D-113、D-114、§5.5 |
| 7 | PRD §1.6 / C6 | `data_dir()` + `zl-json` + `Location` + `status` 现成 | 收藏落 `data_dir()/bookmarks.json`，测试用 `ZHULONG_DATA_DIR` | D-116、§4.3 |
| 8 | PRD §4.2 / C7 | 历史下拉 P1 是否交付 | **本组交付**，与 P0 六条一起 QA | D-118 |
| 9 | PRD §3.3 / C8 | 查找态 Escape 双语义 | 查找/浮层/编辑态 Escape 只关上下文，页面态仍 Quit（冻结） | D-119、§6.4 |
| 10 | PRD §5 / C9 | 去重按 `display()` 精确相等 | 不做 URL 规范化，精确相等 | D-117 |
| 11 | 主理人加码 1 | unsafe 口径以 `// SAFETY:` 注释数为准 | 25/14 冻结，win32 新 arm 纯逻辑不碰 unsafe | D-111 |
| 12 | 主理人加码 2 | Ctrl+D 编辑态不插 `'d'` | `WM_CHAR` 的 U+0004 被 `CharDecoder::is_control()` 丢弃 | D-125、§5.6 |
| 13 | 主理人加码 3 | 浮层互斥 | 查找态与历史浮层打开时互相关闭对方 | D-120、§6.3 |

### 0.2 用户裁定与主理人拍板（最高优先级，不可再问）

| 编号 | 裁定 | 本设计如何执行 |
| --- | --- | --- |
| C1 | 接受最小平台增量 | `Key` 末尾追加 3 变体、`win32.rs` 加 3 个纯逻辑 match arm；unsafe 注释数 25/14 不变（D-110/D-111） |
| C2 | 缩放确认不做 | P2 遗留 U-G4-10，零夹带（D-109/D-131） |
| C3 | 多窗口/任务切换确认不做 | P2 遗留 U-G4-11，零夹带（D-109/D-131） |
| C4 | **收窄**：P0 只做片段内匹配 | 跨片段 U-G4-9 **作废**，不做字节→矩形映射，列 P2 遗留（D-112） |
| C5 | 接受新绘制入口，但**强制**真实窗口切换 | `render_with_overlays` + `run_window_loop` 两处必须改，QA 验此路径（D-113/D-114） |
| C6 | 收藏落 `data_dir()/bookmarks.json` | `ZHULONG_DATA_DIR` 覆盖，权限失败只提示不崩（D-116） |
| C7 | 交 P1 历史下拉 | U-G4-7/8 与 P0 一起 QA（D-118） |
| C8 | 接受上下文相关 Escape | 查找/浮层/编辑态只关上下文，页面态 Quit 冻结（D-119） |
| C9 | 接受精确相等去重 | URL 大小写/尾斜杠差异视为不同条目（D-117） |

### 0.3 规格冲突优先级

`用户裁定/主理人加码 > 冻结签名与类型（PRD §1.7） > 验收判据（§6/§13 数值） > 散文描述`。凡本设计散文与上层冲突，以上层为准。

---

## 1. 代码事实核对（架构师独立复核，均已实读源码）

| # | 事实 | 依据（已实读） | 对本轮的意义 |
| --- | --- | --- | --- |
| F1 | `Key` 枚举 **18** 变体，`Up..HomePage`，`#[derive(Debug,Clone,Copy,PartialEq,Eq)]`，末尾 `HomePage` | `zl-platform/src/lib.rs:49-88` | 追加 3 变体即可，旧变体顺序/判别值零 diff |
| F2 | win32 `WM_KEYDOWN` 用 `(alt, ctrl, w)` 三元组 match，`_ => None` 兜底；Ctrl 仅 `(false,true,VK_L)` | `zl-platform/src/win32.rs:688-720` | 新 arm 为纯逻辑（读 `ctrl`+`w` 返回 `Some(Key)`），不写 unsafe |
| F3 | `WM_CHAR` 走 `decoder.push(w as u16)` → `Event::Key(Key::Char(ch))` | `win32.rs:721-729` | Ctrl 组合键的可打印副作用经此路，须靠解码器丢弃 |
| F4 | `CharDecoder::push`：高代理暂存/低代理合并；普通码元 `char::from_u32(u).filter(|ch| !ch.is_control())` | `zl-platform/src/text_input.rs:33-48` | **Ctrl+D → WM_CHAR U+0004（EOT）→ `is_control()==true` → 丢弃**，不会产生 `'d'`（D-125） |
| F5 | `zhulong/src/lib.rs` 第 3 行 `#![forbid(unsafe_code)]`；模块声明 `pub mod address_bar/script_runner` | `zhulong/src/lib.rs:3,6-7` | 新增 `find.rs`/`bookmarks.rs` 继承 forbid，禁止 unsafe |
| F6 | `BrowserShell` 现有 19 个字段（`editor`/`history`/`content`/`stats` 等），三个构造函数（open/open_location/from_page）逐一初始化 | `zhulong/src/lib.rs:531-564,568-662` | 加 3 字段，三处构造加法式初始化，不改任何构造签名 |
| F7 | `key()` 先 `if let Some(editor)=self.editor.as_mut()` 穷尽 match，再 `match key` 穷尽 match，均无通配 arm | `lib.rs:774-863` | 加 3 变体后**两个穷尽 match 都必须补 arm**，否则编译失败（D-121） |
| F8 | `render()` / `render_incremental()` / `compose_frame()` / `compose_toolbar()` / `shell_canvas()` | `lib.rs:1033,1050,1222,1242,1451` | 全部冻结零 diff；新入口另写，不改其一 |
| F9 | `paint_stats()` 只读，`PaintStats` 5 字段；stats 只在 `render_incremental` 内更新 | `lib.rs:40-52,1211-1213` | 新入口复用 `render_incremental`，叠加层不碰 stats → 计数口径不变 |
| F10 | `run_window_loop` 两处 `window.present(&shell.render_incremental(text))`（1769 / 1799） | `lib.rs:1767-1803` | **C5 强制条件**：两处须切到新入口，否则高亮真实窗口不可见 |
| F11 | `Location::{File,Url}` + `display()`；`navigate_to(target,text,push)` | `lib.rs:308-328,975-998` | 收藏去重键 = display 原文；历史跳转复用 `navigate_to(...,false)` |
| F12 | `history: Vec<Location>` + `index`；`HISTORY_LIMIT=100`；`history_flags()` | `lib.rs:538-539,218,712-714` | 历史下拉取最近 ≤20 条；`history_flags()` 冻结不碰 |
| F13 | `TOOLBAR_HEIGHT=48`；`content_height(height)=height.saturating_sub(48)` | `lib.rs:211,1399-1401` | 内容区 y∈[48,height)；叠加层全部 y≥48，不覆盖工具条 |
| F14 | `Fragment` 全字段 public；`rect` 为**页面坐标**；`FragmentKind::Text` =「一行里的一段文本」；`fragments()` 先序遍历 | `zl-layout/src/lib.rs:39-91,161-173` | 纯函数整片段匹配，命中矩形取 `frag.rect`，无需字节级映射（C4 收窄收益） |
| F15 | `Page::layout() -> &LayoutTree`；`Page::paint(canvas,scroll,text,bg)` | `zl-engine/src/lib.rs:365,409` | 外壳可直接取 fragments；高亮用文档坐标 − scroll 平移 |
| F16 | `Canvas::{new,get,blit_canvas,fill,scroll_by,rgba8}`；`fill_rect` 来自 `PixelSink` trait；`draw_border` 可用 | `zl-paint/src/lib.rs:32-120,144,339` | 叠加层只用公开绘制 API，零新增依赖 |
| F17 | `Rect::{new,translate,union,right,bottom,...}` | `zl-geom/src/lib.rs` | 裁剪用矩形求交，不新增几何类型 |
| F18 | `zl-json`：`parse(&str)->Result<Value,ParseError>`、`to_string(&Value)`、`Value::{object,insert,get,as_str,as_i64,as_array,String,Array,Int}`；保持插入序 | `zl-json/src/{parse,value,write}.rs:52,12-100,13` | 收藏 JSON 落盘/读回零新依赖，输出字节稳定 |
| F19 | `data_dir() -> Result<PathBuf, PathError>`，`ZHULONG_DATA_DIR` 非空即覆盖 | `zl-platform/src/path.rs:335-355` | `bookmarks.json` 路径 = `data_dir()?.join("bookmarks.json")` |
| F20 | `zl-platform` crate 根 `#![deny(unsafe_code)]`；其余核心 crate（含 `zhulong`）`#![forbid(unsafe_code)]` | 各 `src/lib.rs:1` / `zhulong:3` | 新模块继承 forbid；win32 实现层用 `#![allow]` 局部覆盖 |
| F21 | `// SAFETY:` 计数 win32 **25** / schannel **14**；宽松 `grep unsafe` 为 29 / 19；`source =` 157 行 | 本轮实测 `grep -c` | unsafe 口径与红线以 SAFETY 注释数为准（D-111） |
| F22 | `ShellCommand::{None,Repaint,Quit}`（穷尽三变体） | `zhulong/src/lib.rs:254-263` | 新增键位沿用三值，不新增变体 |
| F23 | `AddressEditor` 全方法 public，插入符按字符下标、中文字符边界安全 | `zhulong/src/address_bar.rs:12-116` | 查找框复用其字符边界语义，中文退格不乱码 |
| F24 | README 快捷键仅列 Alt←/→、F5、Alt+Home、↑↓、PgUp/PgDn、Home/End、Esc 退出 | `README.md:82-83` | T01 追加一行 Ctrl+F/D/H 说明（不改既有行） |

**复核结论**：PRD §1 事实与源码逐条一致，无需修正。三个易错点已澄清——(a) 新 Key 变体使 `key()` 内两处穷尽 `match` 必须同步加 arm，否则编译失败（D-121）；(b) `WM_CHAR` 在 Ctrl+D 下送 U+0004 控制字符，被 `CharDecoder` 丢弃，这是「编辑态不插 d」的真正机制（D-125）；(c) 高亮若直接画进持久 `content` 画布会污染增量基准，必须只画在 `render_incremental()` 返回的新帧上（D-114）。

---

## 2. 实现方案（Implementation Approach）

### 2.1 核心难点

| 难点 | 后果 | 本设计对策 |
| --- | --- | --- |
| N1 冻结签名下加三个快捷键 | 改 `Key` 会触发 `key()` 两处穷尽 match 与 win32 翻译表遗漏 | 追加变体 + 三处补 arm（编辑态 match/页面态 match/win32 match），`_=>None` 兜底保留；公开方法签名零改（D-110/D-121） |
| N2 高亮可见性 vs 基线保护 | 改 `render()`/`render_incremental()` 会动 10 页 PNG 与 PaintStats | 新入口 `render_with_overlays` 复用冻结入口产帧后叠加；强制 `run_window_loop` 两处切换（D-113/D-114） |
| N3 叠加层污染增量基准 | 高亮画进持久 content → 下一次增量帧残留、stats 错乱 | 只在新帧 Canvas 落笔，不写 `self.content`（D-114） |
| N4 坐标错位与遮挡工具条 | 文档坐标段直接画到窗口会偏移/盖住工具栏 | `wy = TOOLBAR_HEIGHT + rect.y − scroll.y`，矩形与内容区求交后画，y≥48（D-115） |
| N5 Ctrl+D 编辑态漏插 `'d'` | 收藏同时地址栏/查询串多出一个 d | 依赖 `CharDecoder` 丢弃 U+0004 + `Key::Bookmark` arm 不调 `editor.insert`（D-125） |
| N6 浮层叠加 | 查找态与历史浮层同屏互相遮挡 | 打开一个自动关另一个；地址栏编辑态亦与二者互斥（D-120） |
| N7 收藏写盘失败/坏 JSON | 静默丢数据或 panic | 内存态回滚 + 中文 status；坏 JSON 空列表 + 中文原因（D-124） |

### 2.2 技术选型与架构模式

- **模式**：**外壳装饰器（Shell Decorator）**。`find.rs`/`bookmarks.rs` 是两个纯逻辑模块（无 IO 副作用或仅文件 IO），`BrowserShell` 用新增字段持有状态、用新增只读访问器暴露快照；既有公开方法签名与行为（非查找/非浮层路径）完全冻结。
- **查找匹配**：`zl_layout::Fragment` 的 `text` + `rect` 直接做子串匹配（`to_lowercase()` 比较，ASCII 大小写不敏感、中文原样），命中即取**整片段矩形**——不做字节→矩形拆分，这是 C4 收窄的直接收益，规避复杂映射。
- **绘制叠加**：新增 `render_with_overlays(&mut self, text)`，内部先调冻结的 `render_incremental(text)` 得基础帧，再按「高亮→查找框→历史浮层」顺序用 `Canvas::fill_rect`/`draw_border`/`TextEngine::draw` 叠加；只用既有 API，零新依赖。
- **持久化**：`zl-json`（既有依赖）手工构造/解析 `{"items":[{"display":"..."}],"version":1}`，`data_dir()/bookmarks.json`，`ZHULONG_DATA_DIR` 覆盖。
- **架构分层不变**：`zl-platform`（按键翻译，最小增量）→ `zhulong`（find/bookmarks 模块 + shell 集成 + 叠加绘制）。`zl-engine`/`zl-layout`/`zl-paint`/`zl-json`/`zl-text` 全部零改动。
- **不加任何依赖**（硬红线）：`Cargo.lock` 的 `source =` 157 行零变化。

### 2.3 数据流

```
[按键] WM_KEYDOWN(Ctrl+F/D/H) → win32 match 新 arm → Event::Key(Key::Find/Bookmark/History)
   └─ Ctrl+D 的 WM_CHAR(U+0004) → CharDecoder::push → is_control()==true → 丢弃（不插 d）

[查找] Ctrl+F → BrowserShell::key → global_key → FindState::new(上次 query)
   → 每次 Char/Backspace/Delete → FindState::recompute(fragments)
   → collect_find_matches(&[&Fragment], query) → Vec<FindMatch>{node,rect}
   → Enter → current=(current+1)%N → status「第 i/N 项」

[绘制] run_window_loop → render_with_overlays
   → render_incremental()（冻结，stats 照旧）→ 基础帧
   → 叠加：高亮(rect−scroll+TOOLBAR_H, 内容区裁剪) → 查找框 → 历史浮层
   → 无 find 且无浮层 → 直接返回基础帧（逐字节相等）

[收藏] Ctrl+D → toggle_bookmark(&mut bookmarks, location.display())
   → 先改内存 → save_bookmarks(data_dir()/bookmarks.json)
   → 成功 status「已收藏：<display>」/「已取消收藏」；失败回滚 + 中文原因

[历史] Ctrl+H → HistoryOverlay::new(history 最近 ≤20) → ↑↓ 选 → Enter navigate_to(...,false) → 关浮层
```

---

## 3. 文件清单（精确相对路径，相对仓库根 `zhulong/`）

> 图例：**[新]** 新增文件；**[改]** 修改文件（只做加法式改动）；**[冻结]** 零 diff。

| # | 状态 | 路径 | 职责 |
| --- | --- | --- | --- |
| 1 | **[改]** | `crates/zl-platform/src/lib.rs` | `Key` 末尾追加 `Find/Bookmark/History` 三变体（18→21）+ 中文文档注释；旧变体零 diff |
| 2 | **[改]** | `crates/zl-platform/src/win32.rs` | `WM_KEYDOWN` match 加 3 个纯逻辑 arm：`(false,true,VK_F/VK_D/VK_H)`；不新增 unsafe、`// SAFETY:` 仍 25 |
| 3 | **[新]** | `crates/zhulong/src/find.rs` | `FindMatch`、`collect_find_matches`（纯函数）、`FindState`、`FindSnapshot`；继承 crate 根 forbid(unsafe_code) |
| 4 | **[新]** | `crates/zhulong/src/bookmarks.rs` | `Bookmark`、`bookmark_path`、`load_bookmarks`、`save_bookmarks`、`toggle_bookmark`；中文错误 |
| 5 | **[改]** | `crates/zhulong/src/lib.rs` | `pub mod find/bookmarks`；`BrowserShell` 加 3 字段 + 三构造初始化；`key()` 两处 match 补 arm + 全局键路由；新增 `render_with_overlays` 与 4 个只读访问器；`mouse_down` 加浮层命中分支；`run_window_loop` 两处切入口 |
| 6 | **[改]** | `README.md` | 窗口操作段落追加一行中文快捷键说明（既有行不改） |
| 7 | **[新]** | `crates/zhulong/tests/qa_g4_find.rs` | 查找纯函数（中文/大小写/空串/超长/多行/命中矩形）单测 |
| 8 | **[新]** | `crates/zhulong/tests/qa_g4_interaction.rs` | 查找态键位（Ctrl+F/Esc 双语义/中文退格/循环）、Ctrl+D 编辑态不插 d、浮层互斥、三只读访问器 |
| 9 | **[新]** | `crates/zhulong/tests/qa_g4_bookmarks.rs` | JSON 往返、重复 toggle、三种坏 JSON、坏目录、ZHULONG_DATA_DIR 覆盖 |
| 10 | **[新]** | `crates/zhulong/tests/qa_g4_overlays.rs` | 新入口逐字节相等、高亮像素坐标、工具条不变、PaintStats 口径、10 页 PNG 零变化对照 |
| 11 | **[新]** | `crates/zhulong/tests/qa_g4_history.rs` | 历史下拉快照、↑↓/Enter 跳转、单条提示、浮层绘制不遮工具条 |
| 12 | **[新]** | `docs/23-browser-utilities-design.md` | 本设计文档 |

**明确零改动（改动即判失败）**：`crates/zl-engine/**`、`crates/zl-layout/**`、`crates/zl-paint/**`、`crates/zl-text/**`、`crates/zl-json/**`、`crates/zl-platform/src/{path.rs,text_input.rs,schannel.rs,lib.rs 除 Key 外}`、`Cargo.lock`、`Cargo.toml`、第一/二/三组全部测试与快照、`docs/00~22-*.md`、`crates/zhulong/src/address_bar.rs`。冻结函数 `render/shell_canvas/render_incremental/compose_frame/compose_toolbar/paint_stats/key(非新键路径)/mouse_down(非浮层路径)` 零 diff。

---

## 4. 数据结构与接口（Data Structures and Interfaces）

### 4.1 冻结契约（零 diff，硬判据）

```rust
// zl-platform/src/lib.rs —— Key 只追加三变体；Event 五变体、Window 七方法零改
pub enum Key {
    /* 18 个既有变体，顺序与判别值不变 */
    Up, Down, PageUp, PageDown, Home, End, Escape, Back, Forward, Left, Right,
    Enter, Backspace, Delete, Char(char), FocusAddress, Reload, HomePage,
    // ↓ 本轮追加（末尾）
    Find,       // Ctrl+F：页面内查找
    Bookmark,   // Ctrl+D：收藏当前页
    History,    // Ctrl+H：历史下拉
}

// zhulong/src/lib.rs —— 既有公开签名全部冻结
pub fn render(&self, text: &dyn TextEngine) -> Canvas;              // 冻结
pub fn render_incremental(&mut self, text: &dyn TextEngine) -> Canvas; // 冻结
pub fn paint_stats(&self) -> PaintStats;                            // 冻结
pub fn key(&mut self, key: Key, text: &dyn TextEngine) -> ShellCommand; // 签名冻结
pub fn mouse_down(&mut self, x: f32, y: f32, text: &dyn TextEngine) -> bool; // 签名冻结
pub fn shell_canvas(/*既有 9 参*/) -> Canvas;                        // 冻结
pub fn address_bar_rect(window_width: u32) -> Rect;                 // 冻结
pub fn history_flags(&self) -> (bool, bool);                        // 冻结
pub fn navigate_to(&mut self, target: &Location, text: &dyn TextEngine, push: bool); // 冻结
// AddressEditor / ToolbarButton / PaintStats / Location 全部字段与方法冻结
```

**冻结审查方法（硬判据）**：对 `render/render_incremental/paint_stats/shell_canvas/address_bar_rect/history_flags/navigate_to/AddressEditor` 的公开签名做 `git diff` 审查为空；第二组 `qa_g2_*`、第三组 `qa_g3_*`、`qa_address_bar*`、`qa_m2_shell` 原样全绿；`// SAFETY:` 计数 win32 25 / schannel 14、宽松 `unsafe` 词频 29/19 均不增。

### 4.2 新增：`find.rs`（纯函数 + 查找状态）

```rust
//! 页面内查找：片段内子串匹配（纯函数）与查找态（无绘制、无 IO）。
use crate::AddressEditor;
use zl_dom::NodeId;
use zl_geom::Rect;
use zl_layout::{Fragment, FragmentKind};

/// 查询串长度上限（按字符计）；超过由状态层拦截，不重算。
pub const FIND_QUERY_MAX: usize = 256;

/// 一处命中：命中片段的 DOM 节点与**页面坐标**矩形（整片段，非字节级）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FindMatch {
    pub node: Option<NodeId>,
    pub rect: Rect,
}

/// 纯函数：片段内子串匹配，按先序遍历顺序稳定返回。
/// - query 为空或超长 → 返回空集（防御性）；
/// - ASCII 大小写不敏感（to_lowercase 比较），中文按原样；
/// - 只遍历 FragmentKind::Text；跨片段拼接不做（C4 收窄）。
pub fn collect_find_matches(fragments: &[&Fragment], query: &str) -> Vec<FindMatch>;

/// 查找态：持有查询编辑器（复用 AddressEditor 中文字符边界）+ 命中集 + 当前项。
#[derive(Debug, Clone)]
pub struct FindState {
    query: AddressEditor,          // 查询串，字符下标插入符
    matches: Vec<FindMatch>,       // 最近一次 recompute 的命中集
    current: usize,                // 当前命中下标（0..N-1），无命中为 0
}

impl FindState {
    /// 进入查找态：预填上次查询（首次为空），插入符在行尾。
    pub fn new(prefill: &str) -> Self;
    /// 只读查询串。
    pub fn query(&self) -> &str;
    /// 查询编辑器只读引用（供查找框绘制用）。
    pub fn editor(&self) -> &AddressEditor;
    /// 查询编辑器可变引用（供查找态键位编辑用；大小写/退格边界由 AddressEditor 保证）。
    pub fn editor_mut(&mut self) -> &mut AddressEditor;
    /// 命中快照。
    pub fn matches(&self) -> &[FindMatch];
    /// 当前命中下标。
    pub fn current(&self) -> usize;
    /// 查询变更后重算：返回给外壳写 status 的中文文案。
    /// 空串→"请输入查找内容"；超长→"查找内容过长"；无 Text 片段→"本页没有可查找的文本"；
    /// 无命中→"未找到「query」"；有命中→"第 1/N 项"。
    pub fn recompute(&mut self, fragments: &[&Fragment]) -> String;
    /// Enter=下一个命中，末尾回绕首个；返回"第 i/N 项"。
    pub fn next(&mut self) -> Option<String>;
    /// 当前命中的矩形（供叠加层绘制深框）。
    pub fn current_rect(&self) -> Option<Rect>;
}

/// 只读快照（find_state() 返回，避免暴露可变内部）。
#[derive(Debug, Clone)]
pub struct FindSnapshot {
    pub query: String,
    pub total: usize,
    pub current: usize,
    pub current_rect: Option<Rect>,
}
```

### 4.3 新增：`bookmarks.rs`（JSON + 路径）

```rust
//! 本地收藏：JSON 落盘与去重（纯逻辑 + 文件 IO，零新依赖）。
use std::path::{Path, PathBuf};

/// 一条收藏：仅存显示文本（去重键），复用 Location::display() 原文。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bookmark {
    pub display: String,
}

/// 默认路径 data_dir()/bookmarks.json；data_dir() 缺失时返回中文 Err。
pub fn bookmark_path() -> Result<PathBuf, String>;

/// 读回收藏：文件不存在→(空, None)；好数据→(列表, None)；
/// 坏数据（非法语法/缺 items/类型错误）→(空, Some(中文原因))。绝不 panic。
pub fn load_bookmarks(path: &Path) -> (Vec<Bookmark>, Option<String>);

/// 写盘：先序列化为稳定字节再写；失败返回带上下文的中文 Err（位置+原因）。
pub fn save_bookmarks(path: &Path, items: &[Bookmark]) -> Result<(), String>;

/// 去重切换：display 精确相等命中即移除返回 false；否则追加返回 true。
/// 保持加入顺序；按 C9 不做 URL 规范化。
pub fn toggle_bookmark(items: &mut Vec<Bookmark>, display: &str) -> bool;
```

JSON 形态（字节稳定，`zl-json::Value` 保持插入序）：

```json
{"version":1,"items":[{"display":"/path/a.html"},{"display":"https://example.com/"}]}
```

### 4.4 新增：`BrowserShell` 字段与只读访问器（`lib.rs`）

```rust
pub struct BrowserShell {
    /* ... 19 个既有字段冻结 ... */
    /// 查找态；None 表示非查找态。
    find: Option<crate::find::FindState>,
    /// 历史浮层；None 表示关闭。
    history_overlay: Option<HistoryOverlay>,
    /// 收藏列表（内存真相源，加入顺序）。
    bookmarks: Vec<crate::bookmarks::Bookmark>,
    /// 上次查询串（关闭查找后保留，供下次 Ctrl+F 预填）。
    last_query: String,
}

/// 历史浮层内部状态（定义在 lib.rs，外壳内部类型，不导出）。
struct HistoryOverlay {
    entries: Vec<Location>,   // 最近 ≤20 条
    selected: usize,          // 当前选中下标
}
impl HistoryOverlay {
    fn new(history: &[Location], index: usize) -> Self; // 取尾部 ≤20，selected=index 在窗口中的位置
}

impl BrowserShell {
    /// 查找态只读快照；非查找态 None。
    pub fn find_state(&self) -> Option<crate::find::FindSnapshot>;
    /// 收藏只读快照（加入顺序）。
    pub fn bookmarks(&self) -> &[crate::bookmarks::Bookmark];
    /// 历史只读快照（全栈顺序，与 location() 一致）。
    pub fn history_entries(&self) -> Vec<Location>;
    /// 当前历史下标。
    pub fn history_index(&self) -> usize;
    /// 【新绘制入口】在冻结增量帧上叠加高亮/查找框/历史浮层。
    pub fn render_with_overlays(&mut self, text: &dyn TextEngine) -> Canvas;
}
```

> 三个构造函数 `open/open_location/from_page` 只需各加 4 行初始化（`find: None, history_overlay: None, bookmarks: Vec::new(), last_query: String::new()`），签名与既有初始化语句零改。启动时调用一次 `load_bookmarks(&bookmark_path()?)`：结果写入 `bookmarks`，`Some(中文原因)` 写入 `status`（如「收藏文件已损坏，已按空列表处理：……」）。

### 4.5 类图（Mermaid）

```mermaid
classDiagram
    class BrowserShell {
        <<改·加法式>>
        -page: Page
        -editor: Option~AddressEditor~
        -history: Vec~Location~
        -find: Option~FindState~
        -history_overlay: Option~HistoryOverlay~
        -bookmarks: Vec~Bookmark~
        -last_query: String
        +render(text) Canvas 冻结
        +render_incremental(text) Canvas 冻结
        +render_with_overlays(text) Canvas 新增
        +key(key, text) ShellCommand 签名冻结
        +find_state() Option~FindSnapshot~
        +bookmarks() BookmarkSlice
        +history_entries() Vec~Location~
        +history_index() usize
    }
    class FindState {
        <<新增·find.rs>>
        -query: AddressEditor
        -matches: Vec~FindMatch~
        -current: usize
        +new(prefill) FindState
        +editor_mut() AddressEditorMut
        +recompute(fragments) String
        +next() Option~String~
        +current_rect() Option~Rect~
    }
    class FindMatch {
        <<新增>>
        +node: Option~NodeId~
        +rect: Rect
    }
    class FindSnapshot {
        <<新增·只读>>
        +query: String
        +total: usize
        +current: usize
        +current_rect: Option~Rect~
    }
    class AddressEditor {
        <<冻结·复用字符边界>>
        +insert(ch) void
        +backspace() void
        +delete() void
    }
    class collectFindMatches {
        <<新增·纯函数>>
        +collect_find_matches(fragments, query) Vec~FindMatch~
    }
    class Fragment {
        <<冻结·zl-layout>>
        +kind: FragmentKind
        +text: String
        +rect: Rect 页面坐标
    }
    class Bookmark {
        <<新增·bookmarks.rs>>
        +display: String
    }
    class BookmarksModule {
        <<新增·纯逻辑+文件IO>>
        +bookmark_path() Result~PathBuf,String~
        +load_bookmarks(path) tuple
        +save_bookmarks(path, items) Result
        +toggle_bookmark(items, display) bool
    }
    class HistoryOverlay {
        <<新增·外壳内部>>
        -entries: Vec~Location~
        -selected: usize
        +new(history, index) HistoryOverlay
    }
    class Key {
        <<改·末尾追加3变体>>
        +Find
        +Bookmark
        +History
    }
    class WindowLoop {
        <<改·强制切换绘制入口>>
        +run_window_loop()
    }

    BrowserShell *-- FindState : holds
    BrowserShell *-- HistoryOverlay : holds
    BrowserShell *-- Bookmark : holds
    BrowserShell ..> Key : routes
    BrowserShell ..> BookmarksModule : toggle/save/load
    FindState *-- AddressEditor : reuses
    FindState o-- FindMatch : emits
    BrowserShell ..> FindSnapshot : find_state()
    collectFindMatches ..> Fragment : reads
    collectFindMatches ..> FindMatch : emits
    FindState ..> collectFindMatches : recompute calls
    WindowLoop ..> BrowserShell : render_with_overlays
    BrowserShell ..> Canvas : overlays draw
```

---

## 5. 程序调用时序（Program Call Flow）

### 5.1 进入查找态与实时重算（Ctrl+F / 中文输入 / 退格）

```mermaid
sequenceDiagram
    participant U as 用户
    participant W as win32 WM_KEYDOWN/CHAR
    participant S as BrowserShell.key
    participant G as global_key
    participant F as FindState
    participant FN as collect_find_matches
    participant P as Page/fragments
    U->>W: Ctrl+F
    W->>S: Event::Key(Key::Find)
    S->>G: 全局键优先拦截
    G->>G: 若历史浮层开→关闭；若地址栏编辑态→清空 editor
    G->>F: FindState::new(last_query)
    F->>FN: recompute 首次（若预填非空）
    FN->>P: page.layout().fragments()
    FN-->>F: Vec~FindMatch~
    S-->>U: ShellCommand::Repaint
    U->>W: 键入「烛」
    W->>S: Event::Key(Key::Char('烛'))
    S->>F: editor_mut().insert('烛')（字符边界安全）
    S->>F: recompute(fragments)
    S-->>U: status「第 1/N 项」或「未找到「烛」」
    U->>W: Backspace
    W->>S: Event::Key(Key::Backspace)
    S->>F: editor_mut().backspace()（中文整字符删除）
    S->>F: recompute(fragments)
```

### 5.2 查找态 Enter / Escape / 再按 Ctrl+F

```mermaid
sequenceDiagram
    participant S as BrowserShell.key
    participant F as FindState
    alt Enter（下一个命中）
        S->>F: next() → current=(current+1)%N
        F-->>S: status「第 i/N 项」
        S-->>S: Repaint（高亮切到当前命中）
    else 查找态再按 Ctrl+F
        S->>F: next() + editor_mut().move_home/move_end（全选语义）
    else Escape（查找态上下文关闭，不退出）
        S->>S: last_query=query; find=None
        S-->>S: Repaint（清高亮与查找框）
    else 页面态 Escape（既有冻结）
        S-->>S: ShellCommand::Quit
    end
```

### 5.3 Ctrl+D 收藏（含编辑态防漏）

```mermaid
sequenceDiagram
    participant W as win32
    participant S as BrowserShell.key
    participant B as bookmarks 模块
    participant FS as 文件系统
    U->>W: Ctrl+D 同时触发 WM_KEYDOWN + WM_CHAR
    W->>W: WM_KEYDOWN (false,true,VK_D) → Key::Bookmark
    W->>W: WM_CHAR U+0004 → CharDecoder::push → is_control()==true → 丢弃（无 Char('d')）
    W->>S: Event::Key(Key::Bookmark)
    S->>S: global_key 拦截（编辑态/查找态/浮层态/页面态统一）
    S->>B: toggle_bookmark(&mut bookmarks, location.display())
    alt 新增成功
        B-->>S: true
        S->>B: save_bookmarks(path, &bookmarks)
        alt 落盘成功
            S->>S: status「已收藏：<display>」
        else 落盘失败
            S->>S: 回滚内存（移除刚加项）+ status 中文原因
        end
    else 已存在→移除
        B-->>S: false
        S->>B: save_bookmarks(path, &bookmarks)
        S->>S: status「已取消收藏」
    end
    Note over S: 全程不经 editor.insert，编辑态不产生 'd'
```

### 5.4 历史下拉（Ctrl+H / ↑↓ / Enter）

```mermaid
sequenceDiagram
    participant S as BrowserShell.key
    participant O as HistoryOverlay
    participant N as navigate_to(冻结)
    S->>S: global_key(Key::History)：若查找态开→关闭并清高亮
    S->>O: HistoryOverlay::new(&history, index) 取最近≤20
    S-->>S: Repaint（浮层绘制并入新入口）
    U->>S: ↑ / ↓
    S->>O: selected 上下移动（夹取）
    U->>S: Enter
    S->>O: target = entries[selected].clone()
    S->>N: navigate_to(&target, text, false)（不改历史栈）
    S->>S: history_overlay=None; Repaint
    Note over S: 单条历史→status「没有更早的访问记录」；失败沿用 navigate_to 中文提示且关浮层
```

### 5.5 新绘制入口与强制窗口切换（C5）

```mermaid
sequenceDiagram
    participant L as run_window_loop
    participant S as BrowserShell.render_with_overlays
    participant R as render_incremental(冻结)
    participant C as Canvas
    L->>L: 首帧 present(&shell.render_with_overlays(text))
    loop 事件循环
        L->>S: repaint 时 render_with_overlays(text)
        S->>R: 冻结入口产基础帧（stats 计数照旧）
        R-->>S: frame（新 Canvas，非 self.content）
        alt 无查找 且 无历史浮层
            S-->>L: 直接返回 frame（与 render_incremental 逐字节相等）
        else 有叠加
            S->>C: ① 高亮：rect.translate(-scroll)+TOOLBAR_H，内容区裁剪
            S->>C: ② 查找框（y≥TOOLBAR_H，内容区顶部）
            S->>C: ③ 历史浮层（与查找框互斥，不会同屏）
            S-->>L: frame（只在帧上落笔，不写 self.content）
        end
        L->>L: present(&frame)
    end
    Note over L: 两处 present 必须都是 render_with_overlays；QA grep 判据
```

### 5.6 Ctrl+D 编辑态防漏机制（主理人加码 2 详述）

```mermaid
sequenceDiagram
    participant OS as Windows 消息循环
    participant KD as WM_KEYDOWN 翻译
    participant CH as WM_CHAR 翻译
    participant DC as CharDecoder
    participant S as BrowserShell
    OS->>KD: Ctrl+D（VK_CONTROL + VK_D）
    KD->>KD: (alt=false,ctrl=true,w=VK_D) → Some(Key::Bookmark)
    KD->>S: Event::Key(Key::Bookmark) → global_key → 收藏
    OS->>CH: TranslateMessage 生成 WM_CHAR，wParam=U+0004（EOT）
    CH->>DC: decoder.push(0x0004)
    DC->>DC: char::from_u32(4) = '\u{4}' → is_control()==true → filter 丢弃 → None
    DC-->>CH: None（不产生 Event::Key(Key::Char('d'))）
    Note over S: 结论：编辑态/查找态查询串均无 'd' 插入；'d' 单键(0x64)仍可正常输入
```

---

## 6. 状态机、优先级与键位路由

### 6.1 三态与优先级

| 上下文 | 载体字段 | 优先级 | 说明 |
| --- | --- | --- | --- |
| 全局快捷键 | `Key::Find/Bookmark/History` | **最高**（在一切上下文编辑之前处理） | 保证 Ctrl+D 不进 `editor.insert`；三键互相可切换 |
| 地址栏编辑态 | `editor: Option<AddressEditor>` | 次高 | 既有语义冻结；进入查找/浮层时先清空 editor |
| 查找态 | `find: Option<FindState>` | 中 | 查询编辑复用 `AddressEditor` 字符边界 |
| 历史浮层态 | `history_overlay: Option<HistoryOverlay>` | 中（与查找态**互斥**） | 打开一个自动关另一个 |
| 页面态 | 无上述状态 | 最低 | 既有 `key()` 行为逐条冻结 |

### 6.2 状态转换表

| 当前态 \ 事件 | Ctrl+F | Ctrl+D | Ctrl+H | Escape | Enter | Char/退格 | ↑↓/PgUp/PgDn |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 页面态 | →查找态（预填上次查询） | 收藏当前页 | →历史浮层 | **Quit**（冻结） | 无动作（冻结） | 无动作（冻结） | 页面滚动（冻结） |
| 地址栏编辑态 | →查找态（清 editor） | 收藏（不插 d） | →历史浮层（清 editor） | 失焦（冻结） | 导航（冻结） | 编辑地址栏（冻结） | 吞掉（冻结） |
| 查找态 | 下一命中 + 全选 | 收藏（不插 d） | →历史浮层（关查找清高亮） | **关查找**（不退出） | 下一命中（循环） | 编辑查询串 + 重算 | 吞掉（不滚页） |
| 历史浮层态 | →查找态（关浮层） | 收藏（不插 d） | **关浮层**（再按关闭） | **关浮层**（不退出） | 跳转选中项 + 关浮层 | 吞掉 | 移动选中项 |

### 6.3 浮层互斥（主理人加码 3）

- **规则 R1**：`global_key(Key::Find)` 进入/刷新查找态前，若 `history_overlay.is_some()` 则先 `history_overlay=None`。
- **规则 R2**：`global_key(Key::History)` 打开浮层前，若 `find.is_some()` 则先清查找态（`last_query=query`、`find=None`，高亮随之消失）。
- **规则 R3**：进入地址栏编辑态（`Ctrl+L`/点地址栏）时，`find=None`、`history_overlay=None`（焦点唯一）。
- **QA 判据**：`Ctrl+H` 开浮层后 `Ctrl+F` → `find_state().is_some()` 且新绘制帧无浮层像素；查找态中 `Ctrl+H` → 浮层出现且 `find_state()==None`、无高亮像素；同屏叠加计为失败。

### 6.4 Escape 双语义（C8）

| 上下文 | Escape 行为 | 依据 |
| --- | --- | --- |
| 查找态 | 关查找、`last_query` 保留、清高亮、`Repaint`，**不退出** | C8 / PRD §3.3 |
| 历史浮层态 | 关浮层、**不跳转**、不退出 | PRD §3.3 |
| 地址栏编辑态 | 失焦（既有冻结） | F7 / PRD §1.1 |
| 页面态 | `ShellCommand::Quit`（既有冻结） | F7 / PRD §1.7 |

### 6.5 `key()` 分支路由顺序（伪代码，工程师照此实现）

```rust
pub fn key(&mut self, key: Key, text: &dyn TextEngine) -> ShellCommand {
    // ① 全局快捷键最高优先：三键在任何上下文编辑前统一处理
    if matches!(key, Key::Find | Key::Bookmark | Key::History) {
        return self.global_key(key, text);
    }
    // ② 地址栏编辑态（既有语义逐条冻结）
    if let Some(editor) = self.editor.as_mut() {
        match key {
            Key::Escape => { self.editor = None; return ShellCommand::Repaint; }
            Key::Char(ch) => { editor.insert(ch); return ShellCommand::Repaint; }
            Key::Backspace => { editor.backspace(); return ShellCommand::Repaint; }
            Key::Delete => { editor.delete(); return ShellCommand::Repaint; }
            Key::Left|Key::Right|Key::Home|Key::End => { /* 既有移动 */ return ShellCommand::Repaint; }
            Key::Enter => return self.commit_address(text),
            Key::FocusAddress => { /* 既有重清 */ return ShellCommand::Repaint; }
            Key::Up|Key::Down|Key::PageUp|Key::PageDown => return ShellCommand::None,
            Key::Back|Key::Forward|Key::Reload|Key::HomePage => {} // 落到页面态分支
            // ③ 查找/浮层态：①已拦截三键，此处仅满足穷尽（不可达、安全不 panic）
            Key::Find|Key::Bookmark|Key::History => return ShellCommand::None,
        }
    }
    // ④ 查找态（次优先于全局键、地址栏）
    if self.find.is_some() { return self.find_key(key, text); }
    // ⑤ 历史浮层态
    if self.history_overlay.is_some() { return self.overlay_key(key, text); }
    // ⑥ 页面态：既有 match 逐条冻结，仅为三键补 arm
    match key {
        Key::Escape => ShellCommand::Quit, /* 其余既有 arm 原样 */
        Key::Find|Key::Bookmark|Key::History => unreachable!("①已拦截"), // 或 None（不可达）
        // ...
    }
}
```

> **编译硬约束**：F7 两处 `match key` 都是穷尽的，新增三变体后必须在两处都补 arm；`unreachable!` 分支由 ① 保证不可达，QA 以现有 `qa_address_bar*`/`qa_m2_shell` 全绿 + 三新键注入测试确认无 panic。为绝对安全，可用 `ShellCommand::None` 替代 `unreachable!`。

### 6.6 查询重算时机

- `Char/Backspace/Delete` 修改查询串后**立即** `recompute(fragments)` 一次，重置 `current=0`、写 status。
- `Left/Right/Home/End` 只动插入符，**不重算**。
- `Enter`/查找态 `Ctrl+F` 只移 `current`，**不重算**。
- 导航/`resize`/页面 relayout 后，下一帧绘制前若查找态仍开，需以新 fragments 重算一次（防止命中矩形过期）；复用 `render_with_overlays` 入口内检测 `paint_generation` 变化触发（细节由工程师实现，QA 以「导航后高亮落在新页命中」验证）。

---

## 7. 失败路径

| 场景 | 处理 | 中文提示 | QA 判据 |
| --- | --- | --- | --- |
| 查询串 >256 字符 | `recompute` 返回提示、**不重算**、保留原 matches，不崩 | 「查找内容过长」 | 注入 257 字符，命中数不变、status 含该串 |
| 空查询串 | 返回空集、清高亮 | 「请输入查找内容」 | 输入后全删，`find_state().total==0` |
| 页内无 `Text` 片段 | 命中集空 | 「本页没有可查找的文本」 | 自造纯图片/空 HTML 夹具 |
| 无命中 | 命中集空、保持查找态 | 「未找到「query」」 | 查 "不存在" |
| `data_dir()` 缺失 | `bookmark_path()` 返回中文 Err，收藏不执行 | 「无法写入收藏：数据目录不可用」 | 清空相关环境变量（非 Windows）指向不存在目录 |
| 目录不可写 | `save_bookmarks` Err → **回滚内存态** | 「无法写入收藏：<路径>：<原因>」 | `ZHULONG_DATA_DIR` 指只读目录，`bookmarks()` 不变 |
| 坏 JSON（非法语法） | `load_bookmarks` → (空, Some 原因)，按空列表启动 | 「收藏文件已损坏，已按空列表处理：<原因>」 | 写非法串后重启/重建 shell |
| 坏 JSON（缺 items） | 同上 | 同上 | `{"version":1}` |
| 坏 JSON（类型错误） | 同上 | 同上 | `{"items":"不是数组"}` |
| 重复收藏 | `toggle_bookmark` 返回 false → 移除 | 「已取消收藏」 | 按两次 Ctrl+D，`bookmarks()` 空 |
| 历史仅 1 条 | 浮层提示不跳转 | 「没有更早的访问记录」 | 新建 shell 即 Ctrl+H |
| 历史跳转失败 | 沿用 `navigate_to` 既有中文提示、关浮层 | （既有提示） | 指向不存在文件后 Enter |

> 所有错误必须带上下文（哪个路径、什么原因），禁止裸 `Err("failed")`；内存回滚保证「提示即状态」。

---

## 8. 关键设计决策（D-109 起，逐条含依据与否决理由）

| 编号 | 决策 | 依据 | 否决的备选 |
| --- | --- | --- | --- |
| **D-109** | 范围锁定：P0 六条 + P1 历史下拉；缩放/多窗口/源码/Tab/滚动条列 P2 零夹带 | PRD §2 裁决、C2/C3 | 顺手做缩放/多窗口 → 动内核/事件循环、基线失控 |
| **D-110** | C1 平台最小增量：`Key` 末尾追加 `Find/Bookmark/History`（18→21），旧变体零 diff；win32 加 3 个纯逻辑 arm | F1/F2、C1 | 工具栏按钮方案 → 改工具条布局与 10 页 PNG 基线 |
| **D-111** | unsafe 口径以 `// SAFETY:` 注释数为准（win32 25 / schannel 14）；新 arm 纯逻辑、不新增 unsafe 块/常量以外的平台代码 | F20/F21、主理人加码 1 | 按宽松 grep 29/19 计或新增 unsafe → 口径错/越线 |
| **D-112** | C4 收窄：P0 只做片段内子串匹配、整片段矩形命中；跨片段 U-G4-9 **作废**列 P2 | F14/F15、C4 | 字节→矩形映射 + 跨段拼接 → 复杂易错、范围失控 |
| **D-113** | C5 高亮走新绘制入口 `render_with_overlays`；`render/shell_canvas/render_incremental` 零 diff；**强制** `run_window_loop` 两处 present 切换 | F8/F10、C5 | 只在冻结入口画 → 真实窗口看不到高亮（QA 必查） |
| **D-114** | 新入口先调 `render_incremental` 得基础帧再叠加；无查找无浮层逐字节相等；只在返回的新帧落笔、不写 `self.content`；stats 计数口径不变 | F9、N3、PRD §6.7 | 直接改持久 content → 污染增量基准、stats 漂移 |
| **D-115** | 叠加顺序「高亮→查找框→历史浮层」；文档坐标 `rect.y − scroll.y + TOOLBAR_HEIGHT`，与内容区 `[0,width)×[48,height)` 求交后画；全部 y≥48 不遮工具条 | F13/F16/F17、PRD §3.3 | 直接用页面坐标/不裁剪 → 错位或盖工具条 |
| **D-116** | C6 收藏落 `data_dir()/bookmarks.json`，`ZHULONG_DATA_DIR` 覆盖；`zl-json` 落盘字节稳定；权限失败只提示不崩 | F18/F19、C6 | 进程内临时 → 重启丢失；引入 serde → 违反零依赖 |
| **D-117** | C9 去重按 `Location::display()` 精确相等，不做 URL 规范化 | F11、C9 | 规范化大小写/尾斜杠 → 规则复杂、与用户可见文本不符 |
| **D-118** | C7 历史下拉 U-G4-7/8 本组交付，与 P0 一起 QA | C7 | 顺延 P1 → 与裁定冲突 |
| **D-119** | C8 查找/浮层/编辑态 Escape 只关上下文不退出；页面态 Escape 仍 Quit 冻结 | F7、C8、PRD §1.7 | 全局 Escape 一律 Quit → 查找态输入中途误退出 |
| **D-120** | 浮层互斥 R1/R2/R3：开查找自动关浮层、开浮层自动关查找（清高亮）、进地址栏编辑态关二者 | 主理人加码 3、PRD §3.3 | 允许同屏 → 两浮层叠画、焦点歧义 |
| **D-121** | `key()` 路由顺序：全局三键 → 地址栏编辑态 → 查找态 → 浮层态 → 页面态；两处穷尽 match 必补 arm（不可达分支用 `None`） | F7、N1 | 漏补 arm → 编译失败；后置三键 → Ctrl+D 可能被 `Char('d')` 抢先 |
| **D-122** | 查找查询复用 `AddressEditor` 字符边界语义；每次字符增删重算并 `current=0`；查找态 Ctrl+F = 下一个 + 全选 | F23、PRD §3.3 | 自写字符串编辑 → 中文退格乱码 |
| **D-123** | 超长查询（>256 字符）只提示不重算；空串/无 Text/无命中各给中文提示 | PRD §3.3/N7 | 无防御 → 长串 O(n) 卡顿或 panic |
| **D-124** | 收藏失败路径：先内存后落盘、失败回滚；坏 JSON 按空列表 + 中文原因；三种坏数据用例 | F18/F19、PRD §3.3 | 静默失败 → 提示即状态失真；panic → 崩溃 |
| **D-125** | Ctrl+D 编辑态防漏：`WM_CHAR` 的 U+0004 被 `CharDecoder::is_control()` 丢弃，`Key::Bookmark` arm 不调 `editor.insert`；QA 注入事件验 bookmarks 增项且查询串无 `'d'` | F3/F4、主理人加码 2 | 依赖调用方过滤 → 真机漏字符；禁改 CharDecoder（平台冻结） |
| **D-126** | 新增只读访问器 `find_state/bookmarks/history_entries/history_index`，不改既有公开方法、不改私有字段可见性 | PRD §4.1/4.2、F6 | 暴露可变内部或改 `history_flags` → 破坏冻结契约 |
| **D-127** | 模块边界：`find.rs`（纯函数 + FindState）、`bookmarks.rs`（JSON + 路径）与 `BrowserShell` 关系；新模块继承 crate 根 `forbid(unsafe_code)` | F5、PRD §9 | 模块塞进 lib.rs → 职责混淆；写 unsafe → 触红线 |
| **D-128** | 冻结清单逐项零 diff（§9），QA 做签名 diff + 回归全绿判据 | PRD §1.7/§6.2 | 改旧签名 → 破坏 M1–M3 调用点 |
| **D-129** | QA 移交判据清单（§13）覆盖 10 类；基线 2373/0/6 只增不减、10 页 PNG 零变化、`source =`157、unsafe 25/14 | PRD §6、F21 | 只测新增不查回归 → 基线漂移漏检 |
| **D-130** | 全中文：新增提示/错误/注释/README 简体中文，错误带上下文；测试自造向量（temp_dir + ZHULONG_DATA_DIR） | PRD §6.5/6.6 | 裸英文错误/依赖真实用户目录 → 不可验收 |
| **D-131** | P2 遗留登记：U-G4-9（跨片段）、U-G4-10/11（主理人裁定）、U-G4-12/13/14；由主理人追记 `03-progress.md`，本设计不回写历史 | C2/C3/C4、PRD §8 | 本组实现或回写历史 → 越界/违反增量纪律 |
| **D-132** | 历史跳转用 `navigate_to(target,text,false)` 不改历史栈；浮层取最近 ≤20 条；`history_flags()` 冻结 | F11/F12、PRD §3.3 | 跳转 push 改栈 → 破坏后退/前进语义 |

---

## 9. 冻结清单（逐项零 diff，QA 签名 diff 依据）

| 类别 | 冻结项 | 判据 |
| --- | --- | --- |
| 平台类型 | `Event` 五变体、`Window` 七方法 + `Window::open` 返回类型、`Cursor`、`CharDecoder` 全部方法 | `git diff zl-platform/src/{lib.rs,text_input.rs}` 除 Key 追加外为空 |
| Key | 18 个既有变体名称/顺序/判别值 | 变体数 18→21，旧 18 个逐字节不变 |
| 引擎/布局/绘制 | `Page` 20 个既有公开方法、`LayoutTree::fragments`、`Fragment` 全字段、`Canvas` 全方法 | 相关 crate `git diff` 为空 |
| 外壳公开方法 | `BrowserShell::render/render_incremental/paint_stats/key(签名)/mouse_down(签名)/wheel/page/path/location/title/scroll/status/is_editing/editing_text/editing_caret/history_flags/button_at/resize/set_pointer/navigate/navigate_to/go_back/go_forward/reload/home` | 签名 diff 为空；行为在非新键/非浮层路径逐条不变 |
| 外壳纯函数 | `shell_canvas`、`address_bar_rect` | 签名与字节输出 diff 为空 |
| 数据类型 | `PaintStats`（5 字段）、`ToolbarButton`（4 变体）、`AddressEditor`（全方法）、`Location` 两变体 + `display/is_url` | 字段与方法 diff 为空 |
| 依赖 | `Cargo.lock`/`Cargo.toml` | `source =` 仍 157 行，无新增 crate |
| 基线测试 | 第一/二/三组全部测试与 10 页 PNG | 2373/0/6 只增不减；PNG 逐字节一致 |

---

## 10. 硬边界 C1–C9 验收落点

| # | 边界 | 本设计落点 | QA 判定方法 |
| --- | --- | --- | --- |
| C1 | 最小平台增量 | D-110；Key 18→21、win32 3 arm | 旧 18 变体 diff 空；新 arm 纯逻辑；编译与 `Event::Key` 注入全绿 |
| C2 | 缩放不做 | D-109/D-131 | 范围外 `git diff` 空；README 不写缩放快捷键 |
| C3 | 多窗口不做 | D-109/D-131 | `run_window_loop` 仍单窗口循环（仅换绘制入口） |
| C4 | 片段内匹配、跨片段作废 | D-112 | 自造 `烛<span>龙</span>` 不强制命中（P2）；片段内中文命中成功 |
| C5 | 新绘制入口 + 真实窗口切换 | D-113/D-114/D-129 | `grep -c "render_with_overlays" run_window_loop` == 2；逐字节判据 |
| C6 | bookmarks.json + ZHULONG_DATA_DIR | D-116 | 落盘路径断言、`ZHULONG_DATA_DIR` 覆盖往返一致 |
| C7 | 历史下拉交付 | D-118 | U-G4-7/8 用例全绿 |
| C8 | Escape 双语义 | D-119 | 查找态 Esc→Repaint 且未退出；页面态 Esc→Quit |
| C9 | 精确相等去重 | D-117 | URL 大小写/尾斜杠差异视为两条 |

**主理人三处加码落点**：

| 加码 | 落点 | QA 判据 |
| --- | --- | --- |
| unsafe 口径 SAFETY 注释数 | D-111 / §9 | `grep -c "// SAFETY:"` win32=25、schannel=14；宽松词频 29/19 不增；win32 新 arm 无 unsafe |
| Ctrl+D 编辑态不插 d | D-125 / §5.6 | 编辑态注入 Ctrl+D：`bookmarks()` 增项且查询串无 `'d'`；`CharDecoder::push(0x04)==None` |
| 浮层互斥 | D-120 / §6.3 | Ctrl+F 关浮层、Ctrl+H 关查找清高亮；同屏叠加判失败 |

---

## 11. 依赖包（Required Packages）

```
# 零新增第三方依赖（硬红线）。仅列出本轮直接用到的 workspace 自有 crate 与既有依赖：
zl-platform = workspace 自有（Key 追加变体；win32 加 match arm；data_dir 复用，均零新依赖）
zl-json     = workspace 自有（parse/to_string/Value，已是 zhulong 既有依赖，写盘零新增）
zl-layout   = workspace 自有（Fragment/fragments 只读，零改动）
zl-engine   = workspace 自有（Page::layout 只读，零改动）
zl-paint    = workspace 自有（Canvas/PixelSink::fill_rect/draw_border，零改动）
zl-geom     = workspace 自有（Rect/Color，零改动）
zl-dom      = workspace 自有（NodeId，零改动）
zl-text     = workspace 自有（TextEngine::draw/advance，零改动）
std         = fs / env / path 等标准库

# 两枚存量闭包仅维持现状，本任务不引入、不改动：
# wasmi = "=0.32.3"（仅 zl-wasm）；boa_engine = "=0.22.0"（仅 zl-js-boa）
```

---

## 12. 有序任务列表（按依赖顺序；5 阶段 T01–T05）

> 遵循项目惯例（对齐第三组 T01–T05 五任务结构，满足 5 任务上限）；每阶段挂工作项。每项标注编号/名称/文件/依赖/优先级/QA 验收判据。

### T01 — 平台最小增量、模块骨架与基线快照

| 项 | 名称 | 对应需求 | 涉及文件 | 依赖 | 优先级 | 验收判据 |
| --- | --- | --- | --- | --- | --- | --- |
| W01 | 基线记录 + 冻结 diff 基线 | 全局 | `docs/23-browser-utilities-design.md`、基线日志 | — | P0 | 记录 2373/0/6、`source=`157、SAFETY 25/14、10 页 PNG SHA256 |
| W02 | Key 追加三变体 + win32 三 arm + README | U-G4-4/6/8 前置 | `zl-platform/src/lib.rs`[改]、`win32.rs`[改]、`README.md`[改] | W01 | P0 | 变体 18→21 旧零 diff；三 arm 纯逻辑；SAFETY 仍 25；README 追加中文行 |
| W03 | 模块骨架 + 只读访问器 + 构造初始化 | U-G4-1/5/7 | `zhulong/src/find.rs`[新]、`bookmarks.rs`[新]、`lib.rs`[改] | W02 | P0 | `pub mod` 声明；3 字段 + last_query 初始化；4 只读访问器；crate 根 forbid 继承 |

### T02 — 查找纯函数与交互状态机

| 项 | 名称 | 对应需求 | 涉及文件 | 依赖 | 优先级 | 验收判据 |
| --- | --- | --- | --- | --- | --- | --- |
| W04 | `collect_find_matches` 纯函数 | U-G4-1 | `find.rs`[改]、`qa_g4_find.rs`[新] | W03 | P0 | 中文/大小写/空串/超长/多行；命中矩形 = 片段 rect；顺序稳定 |
| W05 | `FindState` + 查找态键位 + Escape 双语义 | U-G4-2 | `find.rs`[改]、`lib.rs`[改]、`qa_g4_interaction.rs`[新] | W04 | P0 | Ctrl+F/Esc/Enter/中文退格/循环提示；两处 match 补 arm 编译通过 |

### T03 — 新绘制入口、叠加层与窗口切换（C5 强制）

| 项 | 名称 | 对应需求 | 涉及文件 | 依赖 | 优先级 | 验收判据 |
| --- | --- | --- | --- | --- | --- | --- |
| W06 | `render_with_overlays` + 高亮/查找框叠加 | U-G4-3 | `lib.rs`[改]、`qa_g4_overlays.rs`[新] | W05 | P0 | 无叠加逐字节相等；高亮像素坐标随 scroll；工具条不变；stats 口径不变 |
| W07 | `run_window_loop` 两处切换 + 导航后重算 | C5 | `lib.rs`[改]、`qa_g4_overlays.rs`[改] | W06 | P0 | `grep -c render_with_overlays` 在循环内 == 2；导航后高亮落新页命中；**PNG 检查点 P-1** |

### T04 — 收藏模块与交互（失败路径）

| 项 | 名称 | 对应需求 | 涉及文件 | 依赖 | 优先级 | 验收判据 |
| --- | --- | --- | --- | --- | --- | --- |
| W08 | `bookmarks.rs` JSON + 路径 + 三种坏数据 | U-G4-5 | `bookmarks.rs`[改]、`qa_g4_bookmarks.rs`[新] | W03 | P0 | 往返一致、重复 toggle 回空、三种坏 JSON 空列表+中文原因、坏目录中文 Err |
| W09 | 收藏交互 + 写盘回滚 + Ctrl+D 防漏 | U-G4-6 | `lib.rs`[改]、`qa_g4_interaction.rs`[改] | W08 | P0 | Ctrl+D 增/减项、失败回滚、编辑态查询串无 `'d'` |

### T05 — 历史下拉、浮层互斥与红线全量复核

| 项 | 名称 | 对应需求 | 涉及文件 | 依赖 | 优先级 | 验收判据 |
| --- | --- | --- | --- | --- | --- | --- |
| W10 | `HistoryOverlay` + 历史快照 + 跳转 + 浮层绘制 | U-G4-7/8 | `lib.rs`[改]、`qa_g4_history.rs`[新] | W06 | P1 | 最近 ≤20、↑↓/Enter 跳转不 push、单条提示、绘制不遮工具条 |
| W11 | 浮层互斥 R1/R2/R3 + 全红线复核 | 加码 3/全局 | `lib.rs`[改]、`qa_g4_interaction.rs`[改]、全量 workspace | W05,W09,W10 | P0 | 同屏叠加判失败；全量 ≥2373/0/6；PNG 逐字节；`source=`157；SAFETY 25/14；冻结 diff 空；**PNG 检查点 P-2（全量）** |
| W12 | QA 独立复验与判据封版 | 全局 | 本设计 §13 判据（QA 另造夹具） | W11 | P0 | 逐条对照 §13，判定 `ROUTE: NoOne` 后结项 |

### 12.1 任务依赖图（Mermaid）

```mermaid
graph TD
    W01[W01 基线快照/冻结diff] --> W02[W02 Key三变体+win32三arm+README]
    W02 --> W03[W03 模块骨架+只读访问器+构造初始化]
    W03 --> W04[W04 查找纯函数]
    W04 --> W05[W05 FindState+查找态键位+Esc双语义]
    W05 --> W06[W06 绘制入口+高亮/查找框叠加]
    W06 --> W07[W07 run_window_loop两处切换+导航重算 P-1]
    W03 --> W08[W08 bookmarks JSON+坏数据]
    W08 --> W09[W09 收藏交互+回滚+Ctrl+D防漏]
    W06 --> W10[W10 历史下拉+跳转+浮层绘制]
    W05 --> W11[W11 浮层互斥+全红线复核 P-2]
    W09 --> W11
    W10 --> W11
    W11 --> W12[W12 QA独立复验封版]

    subgraph T1[阶段① 平台+骨架]
        W01; W02; W03
    end
    subgraph T2[阶段② 查找]
        W04; W05
    end
    subgraph T3[阶段③ 绘制 C5]
        W06; W07
    end
    subgraph T4[阶段④ 收藏]
        W08; W09
    end
    subgraph T5[阶段⑤ 历史+红线]
        W10; W11; W12
    end
```

### 12.2 PNG 检查点与停止线

| 检查点 | 阶段 | 通过条件 |
| --- | --- | --- |
| **P-1** | T03 完成（W07） | 未设 `UPDATE_SNAPSHOTS` 跑 `render_regression` 1/1；10 页 PNG 逐字节零变化 |
| **P-2** | T05 完成（W11） | 全量 `CARGO_INCREMENTAL=0 cargo test --workspace --offline` ≥2373/0/6；PNG 逐字节；`source=`157；SAFETY 25/14；冻结 diff 空 |

**停止线（触发即停并上报主理人）**：① 任一 PNG 一字节差异；② 全量测试数下降或冻结断言删改；③ `Cargo.lock`/依赖变化或 SAFETY 计数上升；④ 范围外文件（`zl-engine/**`、`zl-layout/**`、第一/二/三组交付物、P2 项）出现 `git diff`；⑤ 新入口未在 `run_window_loop` 生效（C5 不满足）。

---

## 13. QA 移交判据清单（逐条可独立判定，禁止「看起来对」）

| # | 判据组 | 判定动作 | 通过条件 |
| --- | --- | --- | --- |
| Q1 | 查找纯函数中文/大小写 | 自造 HTML 含「烛龙浏览器」/`Zhulong`/`zhulong`/多行；调 `collect_find_matches` | 中文命中数/rect 精确；大小写变体命中数一致；命中顺序 = fragments 先序 |
| Q2 | 查找空串/超长 | 传入 `""` 与 257 字符 | 均返回空集；超长状态层 status 含「查找内容过长」、不重算、不 panic |
| Q3 | 查找态键位 | 注入 Ctrl+F/Char('烛')/Backspace/Enter/Escape | 中文退格整字符无乱码；Enter 循环 0..N-1；查找态 Esc→Repaint 且 `find_state()==None` 未退出 |
| Q4 | Escape 双语义 | 查找态、浮层态、编辑态、页面态各注入 Esc | 前三者不退出（仅关上下文/失焦）；页面态返回 `Quit` |
| Q5 | 新绘制入口逐字节 | 无查找无浮层调 `render_with_overlays` 与 `render_incremental` 比 `rgba8()` | 逐字节相等；`paint_stats()` 与基线一致（叠加层不计数） |
| Q6 | 高亮像素与裁剪 | 查找态取命中 rect，算 `wy=48+rect.y−scroll.y` | 命中坐标出现浅/深框像素（当前命中可区分）；越视口部分裁剪；工具条区（y<48）像素不变 |
| Q7 | C5 真实窗口切换 | `grep -c "render_with_overlays" crates/zhulong/src/lib.rs` 且定位 `run_window_loop` | 循环内两处 present 均为新入口、无 `render_incremental` 残留 |
| Q8 | Ctrl+D 编辑态不插字符 | 编辑态注入 Ctrl+D 键序列 + `CharDecoder::push(0x0004)` | `bookmarks()` 增当前 display 项；查询串/地址栏无 `'d'`；`push(0x04)==None` |
| Q9 | 收藏 JSON 往返 | `ZHULONG_DATA_DIR` 指 `temp_dir()`，save→load | 顺序与 display 逐项一致；重复 toggle 两次回空 |
| Q10 | 三种坏 JSON + 坏目录 | 写非法语法/缺 items/类型错误；`ZHULONG_DATA_DIR` 指只读/不存在目录 | 均 (空列表, 中文原因)、需 status 含原因、不 panic；写盘失败内存回滚且 `bookmarks()` 不变 |
| Q11 | 历史下拉跳转 | 两次导航后 Ctrl+H/↑/Enter | 最近 ≤20 条、当前项标记；`location()` 变选中项、浮层关、历史栈未被 push；单条提示 |
| Q12 | 浮层互斥 | Ctrl+H 开浮层→Ctrl+F；查找态→Ctrl+H | 前者 `find_state().is_some()` 且无浮层像素；后者浮层出现且 `find_state()==None` 无高亮；同屏计失败 |
| Q13 | 10 页 PNG 零变化 | 未设 `UPDATE_SNAPSHOTS` 跑 `render_regression` | 1/1 通过；`tests/snapshots/` 下 10 页逐字节一致（含 cjk） |
| Q14 | unsafe/依赖/冻结 diff | `grep -c "// SAFETY:"` ×2；`grep -c "source =" Cargo.lock`；冻结函数/类型签名 diff | SAFETY 25/14、宽松词频 29/19 不增；source=157；§9 签名 diff 空；第二/三组与地址栏回归全绿 |
| Q15 | 基线只增不减 | 全量 `cargo test --workspace --offline` | 通过数 ≥2373、失败 0、忽略 6；新增用例全绿 |

---

## 14. 共享知识（Shared Knowledge，跨文件必须遵守）

1. **接口零破坏**：既有公开签名与行为（非新键/非浮层路径）冻结；新能力一律「新模块 / 新枚举变体（追加）/ 新只读方法 / 新绘制入口」。
2. **新键三处补齐**：加 `Key` 变体必须同步 `key()` 编辑态 match、页面态 match、win32 翻译 match；`_ => None` 兜底保留。
3. **绘制单一入口纪律**：真实窗口只经 `render_with_overlays`；叠加层只画在 `render_incremental()` 返回的新帧，绝不写 `self.content`；冻结绘制函数零 diff。
4. **坐标口径**：高亮窗口坐标 `x=rect.x−scroll.0`、`y=48+rect.y−scroll.1`；与内容区 `[0,width)×[48,height)` 求交后画，交集为空跳过；当前命中深框、其余浅框。
5. **状态互斥**：全局三键优先于一切上下文编辑；查找态与历史浮层互斥；进入任一浮层先关地址栏编辑态。
6. **Escape 上下文**：查找/浮层/编辑态只关上下文不退出；页面态 Escape 仍是 Quit（冻结）。
7. **Ctrl+D 防漏**：收藏由 `WM_KEYDOWN` 的 `Key::Bookmark` 触发；`WM_CHAR` 的 U+0004 由 `CharDecoder::is_control()` 丢弃；`Key::Bookmark` arm 绝不调 `editor.insert`。
8. **失败即状态**：收藏先内存后落盘、失败回滚；坏 JSON 空列表 + 中文原因；所有错误带路径与原因的中文上下文。
9. **零依赖**：只用 workspace 自有 crate 与 std；`Cargo.lock`/`Cargo.toml` 零 diff；`source =`157 行。
10. **unsafe 口径**：以 `// SAFETY:` 注释数（25/14）为准；win32 新 arm 纯逻辑；核心 crate `forbid(unsafe_code)` 不变。
11. **中文纪律**：文档、注释、提示、错误、README 一律简体中文。
12. **范围诚实**：只交付查找/收藏/历史下拉；P2（跨片段、缩放、多窗口、源码、Tab、滚动条）零夹带、零回写历史文档。

---

## 15. Anything UNCLEAR（假设与未决，均已给默认值）

| # | 假设/未决 | 采用的默认值与理由 |
| --- | --- | --- |
| U1 | 查找是否大小写敏感 | ASCII 大小写不敏感（`to_lowercase()` 比较），中文按原样，遵循 PRD U-G4-1；繁简/全角折叠不做（无依据，超范围） |
| U2 | 高亮粒度 | 整 `Text` 片段矩形（C4 收窄直接结果）；同一片段内多次命中画一个框，不拆分字节级子矩形 |
| U3 | 查找框/浮层像素位置与配色 | 内容区顶部、y≥48；配色沿用 `Color::rgb8` 风格（普通浅黄 `255,235,130`、当前深橙 `255,170,40`）；QA 只验「不遮工具条 + 当前可区分 + 默认帧逐字节相等」，具体色值不影响判据 |
| U4 | 历史浮层点击跳转 | PRD §3.3 提及点击；本轮纳入 W10（浮层矩形表命中，复用 `mouse_down`）。**若工期紧，可仅保留键盘 ↑↓/Enter，点击顺延**——此项请主理人知悉（当前按「做」排期） |
| U5 | 编辑态 Ctrl+F 行为 | 设计取「清 editor 进入查找态」（全局键优先）；若主理人要求编辑态忽略 Ctrl+F，需拍板（当前无阻塞） |
| U6 | 收藏是否需要点击跳转 | PRD 未要求；本轮只提供 `bookmarks()` 只读快照，不做收藏面板/点击跳转 |
| U7 | 导航后高亮重算触发点 | 设计建议按 `paint_generation` 变化在新入口内检测；QA 以「导航后高亮落在新页命中矩形」为判据，实现细节由工程师定 |
| U8 | `unreachable!` 分支 | 全局键 ① 已保证三键不可达后续 match；为绝对安全可用 `ShellCommand::None` 替代，QA 以注入测试无 panic 判定 |

> **需主理人知悉的条件性事项**：U4（历史浮层点击是否本轮必做）、U5（编辑态 Ctrl+F 行为）——当前均按默认排期，无阻塞；若裁定变化，仅影响 T05/W10 与 §6 路由，不触碰冻结契约与红线。C2/C3/C4 的「不做/作废」由主理人在收尾时追记 `03-progress.md`（D-131），本设计不回写历史文档。

---

> **交付结语**：本设计只增不改——除 §3 列出的 12 个文件外，仓库其余文件（尤其 `Cargo.lock`、`zl-engine/**`、`zl-layout/**`、平台层除 Key/win32 arm 外、第一/二/三组交付物与历史文档）零改动。工程师按 §12 的 T01–T05 实现，每阶段按 PNG 检查点自验；QA 按 §13 用自造夹具独立复验后判定 `ROUTE: NoOne`。硬红线（零依赖、核心 crate forbid(unsafe_code)、基线 2373/0/6 只增不减、全中文、公开签名零 diff、P2 零夹带）任何一条不满足即视为越界，回退后再评审。
