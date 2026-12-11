# 烛龙「浏览器实用小功能」增量 PRD（第四组）

| 项目 | 内容 |
| --- | --- |
| 文档版本 | v1.0（对应第三组结项基线 2026-12-11） |
| 作者 | Alice（产品经理） |
| 文档性质 | **增量 PRD**。上位文档：`docs/00-overview.md`、`docs/01-prd.md`、`docs/02-architecture.md`、`docs/03-progress.md`、`docs/18-shell-incremental-prd.md`（第二组）、`docs/20-text-quality-prd.md`（第三组）。本文件**不重写**任何历史文档，只在第 1 节登记能力边界与覆盖关系。 |
| 项目名（snake_case） | `zhulong_browser_utilities_group4` |
| 语言 | 简体中文（文档、代码注释、状态提示、错误文本一律简体中文） |
| 编程语言 | **Rust**，沿用现有 workspace 与分层约定；无 GUI/前端技术栈变更；只外壳层 + 平台层最小增量，不动内核冻结类型。 |
| 阅读对象 | 主理人、架构师（高见远）、工程师、QA |
| 代码基线 | 第一组（表格/flex/容器滚动）+ 第二组（`render_incremental` / `PaintStats` / 脏区重绘）+ 第三组（字体回退链 + GPOS 最小子集）+ 地址栏输入（WM_CHAR 通路 / `AddressEditor` / Ctrl+L / Enter 导航 / 中文字符边界）+ 外链 CSS + 滚轮按指针分派，均已结项。全量测试 **2373 通过 / 0 失败 / 6 忽略**，HEAD `b1978b7`（用户给定，QA 实测口径见 `03-progress.md` 与 `final_baseline_g3.log`）。 |
| **本轮新增依赖** | **无**。不得新增第三方依赖，不得改 `Cargo.lock` 的 `source =` 行；两枚存量闭包（`wasmi = "=0.32.3"`、`boa_engine = "=0.22.0"`）仅维持现状。 |
| 交付范围 | **只做第四组：浏览器实用小功能**。本 PRD 最终立项 **2 个 P0 功能（页面内查找、本地收藏）** 与 **1 个 P1 功能（历史记录下拉）**；用户点名的「缩放」「多窗口/任务切换增强」经调研**明确不做**（见第 2 节裁决）。其余候选一律不夹带。 |
| 追溯编号 | 沿用既有裁定（不新造 D 编号）。架构师在设计中自历史最高编号之后顺延。 |

### 约定标记

- **必须 / 应当 / 可以**对应验收上的 **强制 / 目标 / 可选**；「可验收判据」只允许 QA 可独立判定的事实（具体返回值、`rgba8()` 逐字节比较、JSON 往返一致、中文提示文本、API 签名 diff）。**禁止「看起来对」**。
- 规格冲突优先级：**用户裁定 > 冻结签名/类型 > 验收表 > 散文描述**。
- 凡引用代码/文档事实处标注来源；**没有实测依据的性能数字一律不写**。
- 本文档**只读代码、不改代码、不提交 git**；实现与编号由架构师在设计中落地。

---

## 1. 现状事实（决定边界，均可在代码中核实）

本节是"先调研、不凭空设计"的落点。每条都给出代码位置，架构师与 QA 可逐条复核。

### 1.1 快捷键现状（`zl-platform/src/lib.rs:51-88`、`win32.rs:688-720`）

- `Key` 枚举共 **18 个变体**：`Up / Down / PageUp / PageDown / Home / End / Escape / Back(Alt+←) / Forward(Alt+→) / Left / Right / Enter / Backspace / Delete / Char(char) / FocusAddress(Ctrl+L) / Reload(F5) / HomePage(Alt+Home)`。
- win32 翻译在 `WM_KEYDOWN` 用 `(alt, ctrl, wparam)` 三元组匹配：Ctrl 只处理了 `Ctrl+L`（`VK_L`），Alt 处理 `←/→/Home`，其余为无修饰键。中文字符经 `WM_CHAR` + `CharDecoder` 进入 `Key::Char`（`win32.rs:721-729`）。
- **已有**：后退、前进、刷新、首页、退出（`Escape`）、Ctrl+L 聚焦地址栏、↑↓ 滚动、PgUp/PgDn 翻页、Home/End 到顶/底。
- **确认没有**：`Ctrl+F`（页面查找）、`Ctrl+±/0`（缩放）、`Ctrl+T / Ctrl+Tab`（多窗口/任务切换）、`Tab`（焦点导航）、`Ctrl+D`（收藏）、`Ctrl+H`（历史）。`README.md:82-83` 的快捷键清单与此一致。

### 1.2 缩放现状（**关键：不存在**）

- `Page::set_viewport`（`zl-engine/src/lib.rs:338`）只改视口并重排；`BrowserShell::resize`（`zhulong/src/lib.rs:730`）扣工具栏高度。字号来自 CSS 的 `Style.font_size`（`zl-css/src/style.rs:107`，默认 16.0），**全链路没有 zoom / scale 因子**。
- 测试与 README 中出现的「缩放」字样（如 `qa_g2_incremental.rs:360` 的 `导航与缩放恰走一次全量`）指的是**窗口 resize**，不是内容缩放。不能拿 resize 冒充 Ctrl+/- 缩放。
- 真缩放要么给内核布局的长度/字号乘因子（动内核冻结管线），要么做画布像素重采样（`Canvas` 只有 `get`/`blit_canvas`/`fill_rect`，无 resample 接口，且命中坐标需整体反算）。两者都超出"小功能"。→ **不做**。

### 1.3 滚动与滚动条现状

- 整页滚动：`BrowserShell.scroll`、`wheel`（`lib.rs:750`，容器优先 + 链式）、`Page::clamp_scroll` / `set_scroll`（脏区增量）、键盘 `scroll_by`。
- 容器滚动：`scrollable_container_at` / `container_scroll` / `set_container_scroll` / `container_scroll_entries`（`zl-engine/src/lib.rs:170-233,393`）。
- **滚动条未绘制**：全仓库无滚动条图元；`container_dirty` 注释里"右缘 10px 滚动条占位"只是几何约定。→ 本轮不新增滚动条绘制（见 U-G4-14）。

### 1.4 多窗口 / 任务切换现状

- 平台层有 `WindowSet`（`zl-platform/src/window_set.rs`，E15a）：`open` / `poll_any` / `close` / `keys` / `window_mut`，已可聚合多窗口。
- 但 **GUI 外壳 `run_window_loop`（`zhulong/src/lib.rs:1767`）是单窗口循环**：持有一个 `BrowserShell`，`poll_event` 一次只处理一个窗口；`WindowSet` 尚未被 GUI 消费（任务中心的多窗口是 CLI/HTML 视图，不是浏览器标签页）。
- 要做任务切换须重写事件循环为多窗口 + 每窗口一个 shell + 活动窗口路由 + 新键位，动主干、基线敏感。→ **不做**。

### 1.5 命中测试接口（**公开可用**）

- `Page::hit_test(x, y, scroll) -> Option<Hit>`、`Page::link_at(...)`、`Page::scrollable_container_at(...)` 均为 public（`zl-engine/src/lib.rs:393,427,433`；`Hit { node, rect }` 为 public 结构，`lib.rs:49-55`）。
- `BrowserShell::button_at(x, y)`、`BrowserShell::page() -> &Page`、`address_bar_rect(...)` 均为 public（`zhulong/src/lib.rs:665,717,1407`）。
- 布局片段公开：`LayoutTree::fragments() -> Vec<&Fragment>`（`zl-layout/src/lib.rs:163`）；`Fragment { kind, node, style, rect, text, baseline, clip }` 全 public（`zl-layout/src/lib.rs:63-91`），`FragmentKind::Text` 明确定义为"一行里的一段文本"。**这是页面查找可纯函数实现的直接依据。**

### 1.6 持久化与本地化能力（已有，零新依赖）

- `zl_platform::path::data_dir()` 已实现跨平台数据目录（`path.rs:335`，支持 `ZHULONG_DATA_DIR` 覆盖，便于测试自造目录）。
- `zl-json` 已是 `zhulong` 的既有依赖（`zhulong/Cargo.toml:24`），提供 `parse` / `to_string` / `Value::{object,insert,get,as_str,as_array}`（`zl-json/src/{parse,value,write}.rs`）。
- `Location::{File,Url}` 与 `Location::display()` 已有（`zhulong/src/lib.rs:315-328`），收藏条目可直接复用位置文本。
- 中文失败提示范式已就绪：`LoadFailure::message()`（同文件 454-462）、`BrowserShell.status`（工具条红色"提示："文案，`compose_toolbar` 1274-1310）。

### 1.7 冻结清单（本轮零 diff）

`Window` 七方法 + `Window::open` 返回类型、`Event` 五个现有变体、`Key` 18 个现有变体、`Page` 20 个既有公开方法签名、`BrowserShell::render` / `render_incremental` / `paint_stats` / `key` / `mouse_down` / `wheel` 签名、`shell_canvas()`、`PaintStats`、`ToolbarButton` 4 变体、`AddressEditor` 全部方法——**签名与行为零变化**。本轮只允许**新增**（新模块、新 Key 变体、新公开只读方法、新绘制入口）。

---

## 2. 范围裁决（先定再开工）

对点名候选与自挑候选逐项裁决。"为什么现在能做 / 为什么不做"必须落到 1 节的既有接口。

| 候选 | 裁决 | 依据 |
| --- | --- | --- |
| 页面内查找 `Ctrl+F` | **入选 P0** | 已有 `LayoutTree::fragments()` + `FragmentKind::Text{text,rect}`（1.5）可纯函数匹配；命中框可经公开 `Canvas::fill_rect` 叠加；查询串编辑可复用 `AddressEditor`（已处理中文字符边界）。只加外壳模块 + 最小键位，不动内核冻结类型。 |
| 缩放 `Ctrl+±/0` | **不做（P2，非承诺）** | 1.2：全链路无 scale 因子，真缩放要改内核布局或画布重采样 + 命中坐标反算；测试里的"缩放"是 resize 别名。超出"小功能"，基线敏感。留待用户单独立项（C2）。 |
| 多窗口 / 任务切换增强 | **不做（P2，非承诺）** | 1.4：`WindowSet` 未被 GUI 消费，外壳是单窗口循环；须重写事件循环 + 活动窗口路由 + 新键位。超出"小功能"（C3）。 |
| 收藏 / 书签本地化（自挑） | **入选 P0** | 1.6：`data_dir()` + `zl-json` + `Location` + `status` 全部现成；新模块做 JSON 落盘与去重即可，零新依赖、可自造目录测试。不与地址栏/历史栈重复（历史是"去过哪"，收藏是"用户标记"）。 |
| 历史记录下拉（自挑） | **入选 P1** | `history: Vec<Location>` + `index` 已在 shell（`lib.rs:538-539`），但只有 `history_flags()` 只读、无列表接口；加只读快照 + 浮层 + 选中跳转即可。与后退/前进共享数据但不重复交互（列表直达 vs 单步）。 |
| 页面源码查看（自挑落选） | **不做（P2）** | 无 DOM→HTML 序列化器，需新写并决定面板/落盘形态，非"小功能"。 |
| 键盘无障碍 Tab 焦点导航（自挑落选） | **不做（P2）** | 内核无可聚焦元素模型与焦点环，需新增语义与绘制，非"小功能"。 |
| 滚动条绘制（顺带项） | **不做（P2）** | 1.3：无图元，绘制会改所有 PNG 基线快照，收益与风险不匹配。 |

**范围不变式**：本轮只交付 **查找 / 收藏 / 历史下拉** 三块；第 2 节表格中标"不做"的项，设计中不得夹带、不得改名重做、不得顺手改。

---

## 3. 产品目标与用户故事

### 3.1 产品目标（3 个，正交）

1. **找得到**：用户在一页长中文/混排内容里，用 `Ctrl+F` 在秒级定位关键词并高亮当前命中，不离开键盘。
2. **留得住**：用户用 `Ctrl+D` 把当前页（本地路径或 URL）标记为收藏，重启进程后仍在，失败时有可读中文提示而非静默丢失。
3. **回得去**：用户用历史下拉直达最近访问项，比连点后退更快，且不影响既有后退/前进语义。

### 3.2 用户故事（5 条）

1. 作为读者，我按 `Ctrl+F` 输入「烛龙」，希望看到命中总数并逐个跳转，当前命中被高亮，这样我能快速读完全文相关段落。
2. 作为中文用户，我在查找框里输入中文并退格修改，希望插入符始终落在字符边界、不出现乱码，这样中文查找和地址栏一样可靠。
3. 作为常访某站的用户，我按 `Ctrl+D` 收藏当前页，希望下次打开还能看到这条收藏，且重复收藏不会产生两条。
4. 作为数据目录不可写环境下的用户，我按 `Ctrl+D` 失败时，希望工具条用中文告诉我原因、当前页面不受影响，而不是崩溃或假装成功。
5. 作为浏览多页的用户，我打开历史下拉，希望看到最近访问列表并直接跳转到其中一项，这样不必连按后退。

### 3.3 交互细节（快捷键 / 焦点 / 状态 / 失败路径 / 中文提示）

**页面内查找（P0）**

- `Ctrl+F`：非查找态进入查找态，查找框预填上一次查询（首次为空）并聚焦；查找态再按 `Ctrl+F` 等同「下一个」并全选查询串（与地址栏 `Ctrl+L` 再按的约定一致）。
- 查找态按键路由优先级：**查找框 > 页面滚动**：`Char/Backspace/Delete/Left/Right/Home/End` 交给查询串编辑（复用 `AddressEditor` 的字符边界语义）；`Enter` = 下一个命中；`Escape` = 关闭查找态、清除高亮、回到页面态（**注意：查找态的 `Escape` 只关闭查找，不退出程序**；非查找态 `Escape` 仍退出，既有行为冻结）。
- 命中循环：到末尾再 `Enter` 回到第一个，提示「第 1/N 项」（中文）；无命中提示「未找到「xxx」」，保持查找态便于修改。
- 查询变更（每次字符增删）实时重算命中：空串视为无查找、无高亮、提示「请输入查找内容」。
- 高亮：所有命中用浅色框，当前命中用深色框；绘制在**内容区坐标**、随 `scroll` 平移，越过视口的部分裁剪；不得覆盖工具条。
- 失败路径：查询串超长（>256 字符）只提示「查找内容过长」，不重算、不崩；页内无 `Text` 片段时提示「本页没有可查找的文本」。

**本地收藏（P0）**

- `Ctrl+D`：把当前 `Location` 加入收藏并落盘；已存在（按 `Location::display()` 归一化去重）则移除并提示「已取消收藏」；成功提示「已收藏：<显示文本>」。
- 只读 API `bookmarks()` 返回当前收藏快照（按加入顺序），供 UI/测试读取；不暴露可写内部。
- 失败路径：`data_dir()` 缺失 / 目录不可写 / JSON 损坏：保留内存态不变，工具条提示中文原因（如「无法写入收藏：数据目录不可用」「收藏文件已损坏，已按空列表处理」），页面与历史不受影响；JSON 损坏时按空列表启动而不是崩溃。
- 进程内先改内存再落盘；落盘失败回滚内存态，保证"提示即状态"。

**历史下拉（P1）**

- `Ctrl+H`：切换历史浮层；列出 `history` 最近 N 条（N<=20），当前项标记；`↑/↓` 移动选择，`Enter` 调用既有 `navigate_to(target, text, false)` 跳转并关闭浮层，`Escape` 关闭不跳转。
- 浮层绘制在内容区顶部，不遮挡工具条；点击浮层条目用既有 `mouse_down` 路由（命中测试复用矩形表）。
- 失败路径：历史仅 1 条时提示「没有更早的访问记录」；跳转失败沿用 `navigate_to` 既有中文提示并保持浮层关闭。

---

## 4. 需求池（P0 / P1 / P2，编号 U-G4-N）

### 4.1 P0 —— 必做（6 条，全部可测可验收）

**U-G4-1（P0）查找匹配纯函数**
- 新增外壳模块（建议 `crates/zhulong/src/find.rs`，`#![forbid(unsafe_code)]`），公开纯函数 `collect_find_matches(fragments: &[&Fragment], query: &str) -> Vec<FindMatch>`；`FindMatch` 至少含 `node: Option<NodeId>`、`rect: Rect`、`text: String`。
- 遍历 `FragmentKind::Text`，做**片段内子串匹配**；ASCII 大小写不敏感、中文按原样；空 query 返回空集；query 超长（>256 字符）由调用方拦截（本函数可防御性返回空）。
- 命中矩形取片段 `rect`，多命中按文档顺序（`fragments()` 顺序）稳定排列。
- **可验收判据**：自造 HTML 夹具（含中文「烛龙浏览器」、英文 `Zhulong`、跨多行文本），断言命中数量与 `rect` 坐标；空串、`"不存在"`、大小写变体各一组断言；纯函数无 IO、无全局态。

**U-G4-2（P0）查找交互状态机**
- 新增 `FindState { query: String, matches: Vec<FindMatch>, current: usize, open: bool }` 与外壳只读访问器 `find_state() -> Option<FindSnapshot>`（含 query、命中数、当前序号、当前命中矩形）。
- `key()` 内新增查找态分支，路由与循环规则按 3.3；**既有非查找态 `key()` 行为逐条冻结**（QA 用现有 `qa_address_bar.rs` / `browser_shell.rs` 回归）。
- 每次 query 变更调用 U-G4-1 重算并重置 `current=0`。
- **可验收判据**：`Ctrl+F` 进入/退出；中文输入 + 退格中文边界正确；`Enter` 循环 `0..N-1`；无命中与空 query 各返回对应中文提示；查找态 `Escape` 返回 `Repaint` 且 `find_state()` 为 `None`，非查找态 `Escape` 仍返回 `Quit`。

**U-G4-3（P0）查找高亮覆盖层（基线零变化）**
- 新增绘制入口（建议 `render_with_find(&mut self, text) -> Canvas` 或独立叠加函数），在 `render_incremental()` 产出的帧上叠加查找框与高亮；**不得修改 `render()` / `shell_canvas()` / `render_incremental()` 的签名或默认输出**。
- 高亮按当前 `scroll` 平移并裁剪到内容区；当前命中与其余命中用不同颜色；查找框不遮挡工具条按钮。
- 窗口循环改用新绘制入口；`PaintStats` 计数口径不变（叠加层不产生 `full_paints`/`region_paints`）。
- **可验收判据**：无查找态新入口输出与 `render_incremental()` **逐字节相等**；10 页 PNG 快照零变化；有查找态高亮像素出现在命中矩形坐标、工具条区域像素不变；`paint_stats()` 与基线一致。

**U-G4-4（P0）Ctrl+F 最小键位增量**
- `Key` 枚举**新增** `Find` 变体（追加在末尾，18 个现有变体零 diff）；`win32.rs` 的 `(alt, ctrl, wparam)` 匹配新增 `(false, true, 'F' 的 VK)` → `Key::Find`；非 Windows stub 无需改（事件由平台层注入）。
- 不新增 unsafe 块/函数；不新增常量以外的平台代码；`README.md` 窗口操作章节补一行中文快捷键。
- **可验收判据**：枚举变体数由 18 变 19、旧变体顺序不变；win32 `unsafe` 出现次数不增；`cargo test --workspace --offline` 平台层测试通过；测试可直接投递 `Event::Key(Key::Find)` 验证（`window_smoke` 之外无需真机）。

**U-G4-5（P0）收藏核心模块**
- 新增外壳模块（建议 `bookmarks.rs`），公开 `Bookmark { display: String }`、`load_bookmarks(path: &Path) -> Vec<Bookmark>`、`save_bookmarks(path: &Path, &[Bookmark]) -> Result<(), String>`、`toggle_bookmark(list: &mut Vec<Bookmark>, display: &str) -> bool`（返回是否新增）。
- 落盘用 `zl_json`（已是依赖），格式 `{"version":1,"items":[{"display":"..."}]}`；`data_dir()/bookmarks.json` 为默认路径，路径由 `data_dir()` 计算（支持 `ZHULONG_DATA_DIR` 覆盖）。
- 去重按 `display` 精确相等；顺序保持加入序；JSON 损坏/字段缺失按空列表处理并给出中文原因。
- **可验收判据**：自造临时目录（`/tmp`/`std::env::temp_dir()`，零依赖）做 save→load 往返一致；重复 toggle 两次回到空；三种坏 JSON（非法语法、缺 `items`、类型错误）均返回空列表 + 中文原因；坏目录路径返回中文 `Err` 且不 panic。

**U-G4-6（P0）收藏交互与状态提示**
- `BrowserShell` 新增收藏只读快照 `bookmarks() -> &[Bookmark]` 与内部可变列表；`key()` 新增 `Key::Bookmark`（`Ctrl+D`）分支：非编辑态/编辑态均可用（与后退/前进同档），调用 U-G4-5 切换并写中文 `status`。
- 落盘失败回滚内存态；当前页与历史不变。
- `Key` 枚举追加 `Bookmark` 变体、win32 加 `(false,true,'D' 的 VK)` arm（与 U-G4-4 同批平台增量）。
- **可验收判据**：`Ctrl+D` 后 `bookmarks()` 增一项且含当前 `Location::display()`；再按一次移除；`ZHULONG_DATA_DIR` 指向只读/不存在目录时中文提示出现且 `bookmarks()` 不变；编辑态按 `Ctrl+D` 不插入字符 `'d'`。

### 4.2 P1 —— 本轮"应当"，可交付但优先级低于 P0（3 条）

**U-G4-7（P1）历史只读快照**
- `BrowserShell` 新增 `history_entries() -> Vec<Location>`（或 `Vec<&Location>`）与 `history_index() -> usize`；不改变 `history` 私有性、不改 `history_flags()`。
- **可验收**：自造两次导航后快照顺序与 `location()` 一致；后退后 `history_index()` 正确；空/单条历史有确定返回。

**U-G4-8（P1）历史下拉交互与绘制**
- 新增 `Key::History`（`Ctrl+H`）变体与 win32 arm（同批增量）；浮层状态（开/关、选中序号）、`↑/↓` 选择、`Enter` 调 `navigate_to(..., false)`、`Escape` 关闭。
- 浮层绘制并入 U-G4-3 的新绘制入口（同一叠加层），仍不碰冻结函数与快照。
- **可验收**：`Ctrl+H` 显示最近 <=20 条；`Enter` 后 `location()` 变为选中项、浮层关闭；单条历史显示中文提示；无查找态且无浮层时新绘制入口仍与 `render_incremental()` 逐字节相等。

**U-G4-9（P1）查找跨片段策略（条件项）**
- 仅当 C4 裁定"需要跨片段匹配"时实现：把相邻 `Text` 片段按顺序拼接并维护字节→矩形映射，命中跨片段时高亮多个矩形。
- **可验收**：自造被标签拆开的词（如 `烛<span>龙</span>`）能命中并高亮两段；未裁定时本条作废，不得自行开工。



### 4.3 P2 —— 明确不承诺（非本轮完成判定，5 条）

- **U-G4-10（P2）缩放 `Ctrl+±/0`**：不做。理由见 1.2 / 2 节。若用户坚持，另立一组并重开 PRD，本轮不得夹带。
- **U-G4-11（P2）多窗口 / 任务切换增强**：不做。理由见 1.4 / 2 节。
- **U-G4-12（P2）页面源码查看**：不做（无序列化器，非小功能）。
- **U-G4-13（P2）键盘无障碍 Tab 焦点导航**：不做（内核无焦点模型）。
- **U-G4-14（P2）滚动条绘制**：不做（会改 PNG 基线，收益风险不匹配）。

P2 项的验收含义：**不存在**。不得因为"顺手改了"而进入结项；如确需改动必须走新 PRD 和新基线登记。

---

## 5. 待确认问题（C1–C9，需架构师 / 用户拍板）

| 编号 | 问题 | 默认建议 | 影响 |
| --- | --- | --- | --- |
| **C1** | 三个快捷键（`Ctrl+F/D/H`）必须在平台层 `Key` 枚举**追加变体** + `win32.rs` 增加 match arm。这与"平台层零改动优先"冲突；替代方案（工具栏按钮）会改工具栏布局与 10 页 PNG 基线。是否接受**最小平台增量**？ | **接受最小增量**：只加枚举变体 + arm，unsafe 数量不增、公开方法签名零 diff、PNG 基线零变化。 | 决定 U-G4-4/6/8 能否开工。 |
| **C2** | 缩放确认本组不做？测试里"缩放"是 resize 别名，不能被当作已实现。 | **确认不做**，另立后续组。 | 决定 U-G4-10。 |
| **C3** | 多窗口 / 任务切换确认本组不做？ | **确认不做**，另立后续组。 | 决定 U-G4-11。 |
| **C4** | 查找是否要求跨 `Text` 片段匹配（被内联标签拆开的词）？ | **P0 只做片段内匹配**；跨片段列为 P1 条件项（U-G4-9），需确认后才做。 | 决定 U-G4-9 存废。 |
| **C5** | 高亮叠加走"新绘制入口"，`render()` / PNG 快照看不到高亮（只在真实窗口路径可见），是否接受？ | **接受**：冻结函数零 diff 优先；QA 用新入口做逐字节测试。 | 决定 U-G4-3 的测试形态。 |
| **C6** | 收藏落盘位置：用户级 `data_dir()/bookmarks.json` 还是进程内临时？ | **用户级 `data_dir()`**，权限失败只提示不崩；测试用 `ZHULONG_DATA_DIR` 自造目录。 | 决定 U-G4-5 路径与失败用例。 |
| **C7** | 历史下拉（P1）是否本组交付？若团队要更克制可只交 P0 两项。 | **交 P1**，三项一起 QA；如工期紧，P1 顺延但 P0 不受影响。 | 决定 U-G4-7/8 排期。 |
| **C8** | 查找态 `Escape` 关闭查找而非退出程序——是否接受这一"上下文相关 Escape"？ | **接受**（与地址栏编辑态 Esc 只失焦的既有约定同构）。 | 决定 U-G4-2 语义与用例。 |
| **C9** | 收藏去重键用 `Location::display()` 精确相等；URL 大小写/尾斜杠差异视为不同条目，是否接受？ | **接受精确相等**，规则简单可测；规范化留待后续。 | 决定 U-G4-5/6 去重口径。 |

---

## 6. 验收口径（全部写进完成判定）

1. **基线只增不减**：`cargo test --workspace --offline` 全绿，**2373 通过 / 0 失败 / 6 忽略** 为下限，新增用例只增不减；读不到系统字体时既有跳过规则不变。
2. **冻结公开签名**：第 1.7 节清单零 diff；本轮新增一律为"新模块 / 新枚举变体（追加）/ 新公开只读方法 / 新绘制入口"，不得以任何理由改旧签名或旧行为。
3. **平台层最小改动**：`Key` 只追加变体，`win32.rs` 只加 match arm；`zl-platform/src/lib.rs` 仍 `#![deny(unsafe_code)]`；真 `unsafe` 仅 `win32.rs` / `schannel.rs` 且数量不增（基线：`win32.rs` `unsafe` 29 行、`schannel.rs` 19 行，`grep unsafe` 口径，以结项实测为准）。
4. **零第三方依赖**：`Cargo.lock` 中 `source =` 行数不变；`zl-json` / `zl-platform` 均为既有依赖。
5. **中文文案**：所有新增状态提示、错误、注释、README 段落一律简体中文；错误必须带上下文（哪个位置、什么原因），禁止裸 `Err("failed")`。
6. **测试自造向量**：查找夹具用自造 HTML（含中文、多行、内联拆分），收藏用 `std::env::temp_dir()` + `ZHULONG_DATA_DIR` 覆盖；不依赖外网、真实用户目录、真机字体、桌面会话（窗口相关用例沿用 `--ignored` 约定）。
7. **像素基线**：默认无查找、无浮层态下，新绘制入口输出与 `render_incremental()` 逐字节相等；`crates/zhulong/tests/snapshots/` 下 10 页 PNG 零变化；`PaintStats` 计数口径不变。
8. **不做项零夹带**：U-G4-10..14 不得以任何形式进入 diff；发现夹带即视为越界，回退后再评审。

---

## 7. 风险登记

| 风险 | 影响 | 缓解 |
| --- | --- | --- |
| 新增 Key 变体触发 win32 翻译表遗漏 | 快捷键在某些修饰组合下失效 | win32 match 保留 `_ => None` 兜底；QA 用 `Event::Key` 注入测试，不依赖真机 |
| 高亮叠加改到冻结函数 | PNG 基线漂移、G2/G3 回归 | 只走新绘制入口；QA 逐字节比对 10 页 PNG 与新入口默认帧 |
| 查找命中 `rect` 与滚动坐标错位 | 高亮错位 | 高亮用文档坐标 + 当前 `scroll` 平移 + 视口裁剪；自造夹具断言像素坐标 |
| 收藏写盘权限/损坏 | 静默丢数据或崩溃 | 内存态回滚 + 中文提示；坏 JSON 按空列表启动；临时目录测试覆盖 |
| 「缩放/resize」术语混淆 | 把 resize 当缩放交付、验收扯皮 | 文档与用例统一：resize ≠ zoom；zoom 明确不做（C2） |

---

## 8. 完成判定（第四组结项条件）

- P0 六条（U-G4-1…U-G4-6）全部满足可验收判据；P1（U-G4-7/8）按 C7 裁定交付或顺延。
- 第 6 节八条验收口径逐条通过，QA 给出 `ROUTE: NoOne`。
- C1–C9 全部有明确裁定；C2/C3 的"不做"登记进 `03-progress.md`（由主理人追记，不在本 PRD 回写历史文档）。
- 不夹带第 2 节标"不做"的任何项；不提交 git、不在本 PRD 阶段改代码。

---

## 9. 给架构师的移交清单

1. 按 C1 结论决定是否启用 `Key::Find / Bookmark / History` 三个变体；若否决则回到工具栏按钮方案并重开 PRD（基线影响需重评）。
2. 设计新模块边界：`find.rs`（纯函数 + `FindState`）、`bookmarks.rs`（JSON + 路径）与外壳 `BrowserShell` 的字段/只读访问器；保持 `BrowserShell` 既有公开方法签名零 diff。
3. 明确新绘制入口与冻结函数的关系：`render()` / `shell_canvas()` / `render_incremental()` 不改，叠加层单独实现；给出高亮 + 查找框 + 历史浮层的绘制顺序与裁剪规则。
- 高亮颜色与工具条配色沿用现有 `Color::rgb8` 风格；具体色值由设计自定，但当前命中必须视觉可区分。
4. 设计文件请沿用历史编号顺延，登记"新增 vs 冻结"清单，供 QA 做签名 diff。
5. QA 用例清单至少包含：查找纯函数（含中文/大小写/空串/超长）、查找态键位（含中文退格、`Escape` 双语义）、高亮叠加逐字节、收藏 JSON 往返与三种坏数据、历史下拉跳转、快照零变化。
6. 所有新代码 `#![forbid(unsafe_code)]` 或继承 workspace lint；不新增第三方 crate。
