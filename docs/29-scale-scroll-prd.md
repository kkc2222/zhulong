# 批次 2 PRD：缩放 + 滚动条滑块拖动 + 整数滚动 1px 接缝根治

> 文档级别：产品需求文档（PM 产出，不含实现代码、不含 git 提交）
> 语言纪律：本文、新增代码注释、新增测试名、新增用户可见文案一律**简体中文**
> 承接：设计编号从 **D-168** 起（上一组最高 D-167）；需求编号 **U-G7-1…**（承接 U-G6）
> 基线：HEAD `36fff6f`，全量 **2516 通过 / 0 失败 / 6 忽略**；11 张 PNG（10 页 + m2-table）逐字节基线
> 范围：**仅这三项**；不做 M9 / 代理 / 多窗口 / X11 / 脚本链路 / M7 / M8 / R31 / CSS 表格剩余项 / grid 增强

---

## 0. 一句话结论与范围裁决（最重要）

| 候选 | 裁决 | 关键条件 | 对 11 张 PNG / 冻结断言的影响 |
| --- | --- | --- | --- |
| 1. 页面缩放 Ctrl+±/0 | **有条件做**（本轮做「外壳层位图缩放」最小方案） | 主理人接受非 1.0 时文字为**位图重采样 + 视口重排**（非内核字号重栅格化，见 C1）；CLI 不缩放 | 默认 1.0：11 PNG 逐字节零变化；非 1.0 为交互帧、不产 PNG → **无必然变化** |
| 2. 滚动条滑块与拖动 | **有条件做**（灰条占位保留，滑块**只在交互叠加层 `render_with_overlays`** 出现） | 必须走「静态零变化」路线（见 C5） | 推荐路线：11 PNG + 5 处冻结断言**零变化**；若被改为主理人不能接受的「内核静态绘制滑块」，则**必然改** `m2-overflow.html.png` + 至少 `qa_l1_scroll:89`（详见 §2.2 与 §7 上报） |
| 3. 整数滚动 1px 接缝根治 | **做（P0）** | 需主理人**解禁** G5「绘制层零 diff」承诺（见 C8）；根因已定位、改动局限在增量 region 路径 | 全量路径逐字不变 → 11 PNG 零变化；M4 既有「增量=全量」测试须实跑确认全绿 |

**给主理人的明确上报（不擅自改基线）：**

1. **没有任何一项「必然」修改 PNG 基线**——前提是采纳本 PRD 的推荐路线。
2. 唯一会**必然改基线**的分支：滚动条若改在内核静态绘制滑块，则 `crates/zhulong/tests/snapshots/m2-overflow.html.png` 必改，且至少 `qa_l1_scroll.rs:89` 冻结断言失效，并可能波及 `qa_indep_scroll.rs:101-102`、`qa_g2_independent.rs:513`、`qa_g2_incremental.rs:275`、`qa_m2_shell.rs:341`（共 5 处）。**本 PRD 不建议该分支，也不擅自改基线，请主理人裁定。**
3. 接缝根治会修改 `paint_fragment` 的 region 分支与新增绘制辅助函数，推翻 G5「绘制层零 diff」承诺——这是**护栏解禁**而非基线变更，需主理人书面裁定（C8）。

---

## 1. 目标与非目标

### 1.1 目标

- **G-A 缩放**：默认 1.0 对既有渲染零影响；显式 `Ctrl+ +` / `Ctrl+ -` / `Ctrl+0` 改变页面显示比例，范围 0.5–2.0、步进 0.1、复位 1.0（数值待 C2 确认）。
- **G-B 滚动条**：静态灰条占位外观逐字节不变；仅在交互态（悬停/拖动）叠加可见滑块，支持按下—拖动—释放、点击轨道翻页；与容器滚动、滚轮分派协同。
- **G-C 接缝**：根治「整数绝对滚动量下增量与全量在视口末行的 1px 差异」，判据为 QA 自造边框夹具下增量与全新 `Page::paint` **逐字节相等**。
- **G-D 守门**：基线 2516/0/6 只增不减；11 PNG 零变化；公开签名、Key 旧 21 变体、Event 旧变体、`to_json` 38 键等冻结锚点零漂移；零新依赖；unsafe 白名单 25/14 不增。

### 1.2 非目标（明确不做）

- 内核级真缩放（`Style.font_size` × 因子并贯穿布局尺寸、字形重栅格化）——本轮列 P2（U-G7-10），除非 C1 裁定改走该路。
- 静态/全量渲染里的滑块外观（会改 PNG 基线）。
- 水平滚动条滑块、系统原生滚动条外观、触摸板惯性滚动（P2）。
- 其它批次项：多窗口 / X11 / 脚本链路 / M7 / M8 / R31 / M9 云端 / 表格 `border-spacing` 等。
- 缩放数值的持久化（跨会话保存），本轮仅在单次会话内有效。

---

## 2. 现状事实与代码位置（实读，不凭空设计）

### 2.1 缩放：全链路无 scale 因子

| 事实 | 位置 |
| --- | --- |
| 全仓检索 `zoom` / `scale_factor` / `device_scale` 于 zl-engine、zl-layout、zl-css、zhulong/src **无任何命中** | — |
| 字号唯一来源是 `Style.font_size`（默认 `16.0`），经 `compute_styles` 按 em/rem/%/关键字相对父级与根字号计算 | `crates/zl-css/src/style.rs:168,253,517-524,577-605` |
| 文本绘制直接用 `frag.style.font_size` 传入 `draw_styled`，无缩放入口 | `crates/zl-paint/src/lib.rs:411-417` |
| 布局以视口尺寸驱动：`layout_viewport(&dom,&styles,width,height,text)`；改视口 = 一次正常重排 | `crates/zl-engine/src/styled.rs:96,125,196` |
| 测试/README 中所谓「缩放」实为 `resize()` | `crates/zhulong/tests/qa_g2_incremental.rs:360`、`qa_g2_independent.rs:696` |
| `Key` 现 21 变体，无缩放键；新增为**末尾追加**，旧变体判别值零改 | `crates/zl-platform/src/lib.rs:51-94` |
| `Event` 只有 Resize/MouseMove/MouseDown/MouseWheel/Key，**无 MouseUp**；win32 未处理 WM_LBUTTONUP | `crates/zl-platform/src/lib.rs:97-127`；`win32.rs:40-42,679-690` |
| win32 `WM_KEYDOWN` 已把 Ctrl+F/D/H/L 翻译为纯逻辑 arm，无新 unsafe | `crates/zl-platform/src/win32.rs:691-727` |
| `BrowserShell::key` 四个上下文（编辑/查找/浮层/页面）均为穷尽 match；全局三键走最高优先 `global_key` | `crates/zhulong/src/lib.rs:840-1055` |
| 渲染入口：`render()`（冻结全量）、`render_incremental()`、 `render_with_overlays()`；窗口循环**恰好 2 次** `render_with_overlays`、0 次 `render_incremental`（编译期源码断言） | `lib.rs:1591,2270-2303`；`qa_yan_g4_overlays.rs` |
| CLI/快照无按键路径，全部走 `Page::paint`/`render()` | `crates/zhulong/tests/render_regression.rs:1-28` |

**结论**：不存在可复用的缩放因子。最小改动面是**外壳层**（视口换算 + 画布重采样 + 坐标反算），内核字号/布局/命中/脏区算法零改。

### 2.2 滚动条：占位灰条 + 5 处冻结断言

| 事实 | 位置 |
| --- | --- |
| `scrollbar()` 只返回占位矩形：竖向 = clip 右缘 10px 全高，横向 = clip 下缘 10px 全宽 | `crates/zl-layout/src/overflow.rs:8-9,25-33` |
| 灰条在内容之上用 `fill_rect(rgb(222,222,222))` 绘制；位置按**未滚动**内容算、固定 clip 右缘、不随位移 | `crates/zl-paint/src/lib.rs:448-467`（配合 `D-69`） |
| 无滑块、无命中、无拖动；`overflow::scrollbar` 单测锁定几何 | `overflow.rs:47-53` |
| 命中链：`hit_test → scrollable_container_at → link_at`；滚轮按指针命中容器分派 | `zl-engine/lib.rs:401-413,435-446`；`zhulong/lib.rs:809-833` |
| 容器滚动 API 已具备：`set_container_scroll` / `container_scroll` / `scroll_range`（公开） | `zl-engine/src/lib.rs:170,191,233` |

**5 处冻结断言锁定内容（均为「特定采样点是纯 222 灰」）：**

| 断言 | 锁定点 |
| --- | --- |
| `qa_l1_scroll.rs:89` | 滚动后 `(95,10)` 仍是灰条；紧邻 `(89,30)` 是内容红（条固定在 x=90、宽 10） |
| `qa_indep_scroll.rs:101-102` | 滚动前后 `(75,10)` 同为灰条（x=70 右缘，不随位移） |
| `qa_g2_independent.rs:513` | 全量该点为 `[222,222,222,255]` 且 `render_incremental` 同点 `GRAY_BAR` |
| `qa_g2_incremental.rs:275` | `render_incremental` 的灰条点仍为 `rgb(222,222,222)` |
| `qa_m2_shell.rs:341` | 40px 宽容器，`get(35,10)` 近灰（条 x=30..40） |

**关键判断**：`qa_l1_scroll`/`qa_indep_scroll`/`qa_m2_shell` 走内核 `Page::paint`；`qa_g2_*` 走 `shell.render_incremental()`。**只要滑块不进入这两条路径、只在窗口循环实际使用的 `render_with_overlays` 交互叠加层绘制，上述 5 处与 11 PNG 全部零变化。** 其中 `qa_l1_scroll:89` 若在内层静止绘制滑块（内容 200/视口 80 → 滑块约 32px 覆盖 y=0..32），采样点 y=10 必落在滑块上 → 断言必失败，这就是「必然改基线」的具体出处。

### 2.3 整数接缝：根因在绘制层脏区换算（已实读推导，非猜测）

| 事实 | 位置 |
| --- | --- |
| `set_scroll` 已修「Δ 整数但绝对量小数 → 退全量」；整数绝对量仍走快路径 `scroll_by(dx,dy)` + 边条重绘 | `zl-engine/src/lib.rs:254-311`；D-143 |
| `paint_fragment` 先把自身矩形与 `own_clip` 相交，再**与 region 相交**得 `paint_rect` | `crates/zl-paint/src/lib.rs:421-425` |
| 随后把**已裁到脏区的** `paint_rect` 传给 `draw_border` | `crates/zl-paint/src/lib.rs:430` |
| `border_rects` 以传入矩形的 `inner.bottom()` 反推下边框位置；全量 region=None 时是完整盒底，增量时被脏区截断 → 下边框被搬到截断处，视口末行多/少 1px | `crates/zl-paint/src/lib.rs:216-224` |
| QA 夹具证据：320×100 / 8 段 / 23px / 交替 `border-bottom`；`dy` 整数时脏区 `Rect(0,90-dy,200,dy)`，首差恒在 `(0,89)`：增量黑、全量白；BASE 与 HEAD 同 | `qa_yan_int_diff_HEAD.txt`、`qa_yan_int_diff_BASE.txt`；`crates/zhulong/tests/qa_yan_g5_scroll.rs:3-5,37-49` |
| 全量绘制 region=None，`paint_rect` 是完整盒 → 不受影响；11 PNG 走全量 | `zl-paint/src/lib.rs:422-425`；`render_regression.rs` |
| M4 既有「整数滚动增量=全量逐字节」夹具用纯背景 div，边框宽度为 0，`draw_border` 直接 continue → 修复前后都不受影响 | `crates/zl-engine/tests/m4_incremental.rs:156-171`；`zl-paint/lib.rs:234` |

**根因判定**：**是「`paint_fragment` 先裁 rect 再 `draw_border`、`border_rects` 以裁剪后矩形重算下边框位置」**，不是脏区换算漏 1px。修复方向：让边框**几何位置**取自未裁脏区的盒（`rect ∩ own_clip`），再在填充时把各边条裁到 region；背景仍按现方式裁到 region。新增一个 region-aware 的边框绘制辅助函数，**冻结的公开 `draw_border` 签名零改**。

---

## 3. 需求池

### 3.1 P0（必须，可测可验收）

**U-G7-1 缩放状态与快捷键**
- 在 `Key`（21 变体末尾）追加 `ZoomIn`/`ZoomOut`/`ZoomReset` 三变体；旧 21 变体零 diff。
- win32 `WM_KEYDOWN` 增三条**纯逻辑** arm：`Ctrl+=`（VK_OEM_PLUS）→ `ZoomIn`、`Ctrl+-`（VK_OEM_MINUS）→ `ZoomOut`、`Ctrl+0`（VK_0）→ `ZoomReset`；不新增 unsafe / `// SAFETY:` 注释（仍 25/14）。
- `BrowserShell` 增私有缩放字段（默认 `1.0`）与只读 `zoom()`；缩放键并入 `global_key` 最高优先级（编辑态/查找态/浮层态均可缩放，且不插入 `+`/`-`/`0` 字符），在其余 4 处穷尽 match 补不可达 arm，沿用「① 已拦截 N 键」注释范式，不得 `unreachable!`/panic。
- 缩放时把比例写入状态栏（复用 `self.status`，格式如 `缩放 120%`，全中文）；`Ctrl+0` 显示 `缩放 100%`。默认态 status 仍为原值。
- 验收：`Key` 追加前后旧变体映射一致；三键在三种上下文均返回 `ShellCommand::Repaint` 且不产生 `Key::Char` 插入；`zoom()` 钳制与步进符合 C2。

**U-G7-2 缩放渲染与命中接线（默认 1.0 逐字零变化）**
- `s == 1.0`：`render()` / `render_incremental()` / `render_with_overlays()` 与 HEAD 逐字节相等，绘制统计一致，增量路径不改。
- `s != 1.0`：外壳以逻辑视口 `(W/s, H/s)` 走既有 `Page::set_viewport`（一次正常重排），渲染到离屏画布后用新增的纯函数重采样到 `W×H` 合成；该态下**一律全量重绘**（不跑增量、不产生脏区坐标换算）。
- 命中坐标反算：所有进入内核的鼠标/滚动坐标先除以 `s`——`mouse_down`（`link_at`）、`is_hand_cursor`、`wheel`（`scrollable_container_at` 与滚动量）；缩放态下 `link_at` 与显示像素一致（QA 向量）。
- CLI 路径（`render()` / PNG 快照 / headless）**不感知缩放**，输出零变化。
- 窗口 `resize` 在缩放态下以新尺寸套用当前 `s`。
- 验收：1.0 全路径逐字节 + 统计相等；非 1.0 下 link 命中/滚轮容器分派与缩放显示一致；QA 向量 `link_at` 反算精度。

**U-G7-3 滚动条交互态滑块与拖动（静态零变化）**
- 保留内核灰条占位绘制与几何**一行不改**；11 PNG 与 5 处冻结断言零变化。
- 新增 `Event::MouseUp`（追加变体，旧变体零 diff）；win32 增 `WM_LBUTTONUP` 纯逻辑 arm 产生该事件；窗口循环 match 增加对应分支。
- 在 `render_with_overlays` 交互叠加层绘制滑块：仅当指针悬停于灰条轨道或处于拖动状态时叠加；无悬停/无拖动时该函数与 `render_incremental` **逐字节相等**（保持现有叠加断言）。
- `BrowserShell` 增加拖动状态（拖动锚点、当前容器/页面滚动目标）；`MouseDown` 命中滑块 → 进入拖动；`MouseMove` 拖动中 → 按位移换算滚动量并调用 `set_container_scroll`（容器）或页滚动；`MouseUp` → 退出拖动。点轨道上/下方 → 翻一页（PageUp/PageDown 量）。
- 命中优先级：滑块/轨道优先于内容链接（先判灰条矩形，再走 `link_at`）；不得改变未悬停时的链接命中结果。
- 验收：静止帧与冻结 oracle 逐字节相等；拖动改变容器滚动且绘制/命中同源；滚轮分派与拖动互不破坏（`qa_l1_scroll`/`qa_indep_scroll` 命中用例仍绿）。

**U-G7-4 整数接缝根治（全量路径零变化）**
- 定位并修复 §2.3 根因：新增 region-aware 边框绘制辅助函数，边框位置用未裁脏区的盒几何，各边条填充时裁到 region；背景仍按现方式裁到 region。
- 仅改 `paint_fragment` 的 `region=Some` 分支；`region=None`（全量）分支输入输出逐字不变；**公开 `draw_border` 签名零改**。
- 验收：QA 自造夹具逐档 `dy` 增量与全新 `Page::paint` 逐字节相等；`region_repaint_never_writes_outside_window` 仍绿（不得写脏区外）；M4 全部既有「增量=全量」测试实跑全绿。

**U-G7-5 QA 自造向量与基线守门**
- QA 在**独立新测试文件**（如 `qa_g7_scale_scroll.rs`）自造向量，参数与工程师夹具不同：缩放命中反算、缩放态 1.0 逐字节、滚动条交互帧/静止帧、接缝交替色夹具多档 `dy`；不新增/更新 PNG。
- 全量 2516/0/6 只增不减；11 PNG SHA256 清单 diff 空；红线/冻结签名断言全绿。

### 3.2 P1（应有，可延后）

- **U-G7-6** 缩放状态改为持久指示（标题栏或工具栏常驻比例），替代临时 status 文案——前提是不触碰 1.0 基线。
- **U-G7-7** 缩放细化：小键盘 `+/-/0`；导航与查找浮层保持当前缩放；滚轮滚动量按 `s` 换算（若 C4 选换算）。
- **U-G7-8** 滚动条细化：轨道点击翻页的步长与最小滑块高度；悬停时指针形状（受 `Cursor` 仅 Arrow/Hand 限制，见 C6）；拖动中离开窗口的释放兜底。
- **U-G7-9** 缩放命中专项：缩放态下 `hit_test` / `scrollable_container_at` / `link_at` 三者与显示一致的组合向量。

### 3.3 P2（登记，本轮不做）

- **U-G7-10** 内核级真缩放：`Style.font_size` × 因子贯穿 em/rem/尺寸与字形重栅格化（改动面大，需独立批次与独立基线裁定）。
- **U-G7-11** 水平滚动条滑块、系统原生外观、惯性滚动。
- **U-G7-12** 接缝兜底：若 U-G7-4 在 QA 无法达成「增量=全量逐字节」，退化为整数滚动也全量重绘（会牺牲 M4 快路径，仅作为最后手段并须主理人裁定）。

---

## 4. 待确认（C 项，需主理人/架构回执）

| 编号 | 问题 | PM 建议默认值 |
| --- | --- | --- |
| **C1** | 缩放接受「外壳层位图重采样 + 视口重排」（非 1.0 文字由重采样得到、可能略糊）还是必须「内核字号重栅格化」？后者改动面与风险显著更大 | 接受外壳层方案（本 PRD 路线）；若必须真缩放，U-G7-1/2 重定义为内核级并单独评审 |
| **C2** | 缩放因子范围与步进 | 0.5–2.0、步进 0.1、`Ctrl+0` 复位 1.0；到达边界后不再变化 |
| **C3** | 缩放状态显示位置与文案 | 复用 status：`缩放 120%` / `缩放 100%`（全中文） |
| **C4** | 缩放态滚轮滚动量是否除以 `s`（物理滚一格滚更多 CSS 像素） | 除以 `s`（与浏览器一致） |
| **C5** | 滚动条是否强制「静态零变化、滑块只在交互叠加层」？若否，必须裁定改 `m2-overflow.html.png` + 5 处冻结断言 | **强制零变化**（推荐路线）；拒绝改基线 |
| **C6** | 悬停滑块时指针形状：`Cursor` 仅 `Arrow`/`Hand`，是否新增 `Resize` 变体（公开枚举追加，旧值零 diff）？ | 本轮保持 `Arrow`，列 P1 |
| **C7** | 缩放键在编辑/查找/浮层态是否生效 | 生效，走 `global_key` 最高优先级，且不插入字符 |
| **C8** | 是否解禁 G5「绘制层零 diff」承诺以根治接缝（U-G7-4） | 解禁，但仅限增量 region 分支；全量路径与公开签名仍零 diff |
| **C9** | 重采样算法：最近邻（更确定、锯齿明显）还是双线性（更平滑、需更多向量） | 最近邻优先，保证确定性与零新依赖 |
| **C10** | 缩放是否跨导航/跨窗口保持 | 单次会话内保持；导航后维持当前比例 |

---

## 5. 验收口径（统一守门）

1. **测试基线**：全量 `2516 通过 / 0 失败 / 6 忽略`，忽略项不增；新增测试只增加通过数。主理人在最终 HEAD 独立复跑与 QA 单进程日志一致。
2. **PNG 基线**：11 张（10 页 + m2-table）逐字节零变化；`qa_yan_g6_r2_png_after.sha256` 前后 diff 空；`render_regression` 1/1；未设 `UPDATE_SNAPSHOTS`。**任何 PNG 变化必须附主理人裁定，否则判失败。**
3. **冻结公开签名/锚点**：`draw_border` / `paint_tree_region(_scrolled)` / `Page::paint` / `set_scroll` / `render_with_overlays` 等既有签名零改；`Key` 旧 21 变体、`Event` 旧变体、`Cursor` 旧 2 变体、`Display` 8 变体、`Style::to_json` 38 键、`TimelineKind` 11 变体零漂移（仅允许末尾追加新项）。
4. **窗口循环源码断言**：`render_with_overlays` 恰好 2 次、`render_incremental` 0 次（保持）。
5. **零新依赖**：`Cargo.lock` diff 0、`source =` 行数 157；核心 crate 根部 `#![forbid(unsafe_code)]` 不变。
6. **unsafe 白名单**：`// SAFETY:` 计数 win32 25 / schannel 14（宽松词频 29/19 不增）；白名单外源码无 unsafe 命中。
7. **中文纪律**：文档、代码注释、测试名、用户可见文案全中文。
8. **QA 自造向量**：独立测试文件、与工程师夹具参数不同、纯断言、逐字节对照；不得新增/更新 PNG。
9. **接缝判据**：QA 交替色夹具所有整数 `dy` 档位下增量与全量逐字节相等；首差坐标 `(0,89)` 类差异消失；`region_repaint_never_writes_outside_window` 与 M4 既有测试全绿。

---

## 6. 设计编号建议（供架构师承接，从 D-168 起）

| 编号 | 决策点 |
| --- | --- |
| D-168 | 缩放走外壳层（视口换算 + 离屏重采样 + 坐标反算），内核字号/布局/命中/脏区算法零改 |
| D-169 | 缩放范围/步进/复位与钳制（C2）；状态显示复用 status（C3） |
| D-170 | 缩放态一律全量重绘，避免脏区坐标随 scale 换算 |
| D-171 | 鼠标/滚轮坐标统一在进入内核前除以 `s` 的反算口径（C4/C7） |
| D-172 | CLI/PNG 路径不感知缩放，保证 11 PNG 零变化 |
| D-173 | 滚动条灰条占位保留、滑块只画在 `render_with_overlays` 交互叠加层（静态零变化，C5） |
| D-174 | 拖动事件链：`Event::MouseUp` + WM_LBUTTONUP 纯逻辑 arm + 拖动状态机 |
| D-175 | 滑块/轨道命中优先于内容链接；未悬停时链接结果不变 |
| D-176 | 接缝根因 = `paint_fragment` 先裁 rect 再 `draw_border`、`border_rects` 以裁剪后矩形重算下边框 |
| D-177 | 新增 region-aware 边框辅助：几何取未裁盒、边条裁到 region；公开 `draw_border` 签名零改 |
| D-178 | 全量（region=None）路径输入/输出逐字不变的论证与字节回归 |
| D-179 | QA 向量独立文件、参数异于工程师夹具、不新增 PNG |
| D-180 | 护栏解禁边界：仅增量 region 分支可改绘制层，其余零 diff（C8）；接缝兜底 U-G7-12 不默认启用 |

---

## 7. 风险与上报摘要（给主理人）

- **必然改基线的唯一分支**：滚动条若改内核静态绘制滑块 → `m2-overflow.html.png` + `qa_l1_scroll.rs:89` 必变，并可能波及另 4 处断言。**本 PRD 明确否决该分支，建议采纳「交互叠加层滑块」实现零变化路线；如坚持静态滑块，请先裁定基线更新策略，不得静默改。**
- **护栏变更**：接缝根治推翻 G5「绘制层零 diff」承诺（C8），需书面解禁；解禁范围严格限制在增量 region 分支。
- **缩放体感风险**：位图重采样在 2.0 档可能明显模糊（C1/C9）；若用户不接受，须把缩放升级为内核级真缩放（U-G7-10）并重排期。
- **坐标一致性风险**：缩放态下命中反算若漏一处（尤其 `scrollable_container_at` 与查找高亮），会造成「看到的与点到的不一致」——QA 必须按 U-G7-9 组合向量对抗。
- **叠加层交互风险**：滚动条滑块进入 `render_with_overlays` 后，必须保证「无悬停时与 `render_incremental` 逐字节相等」，否则破坏 G4 叠加断言。
- **不做项复述**：M9、代理、多窗口、X11、脚本链路、M7、M8、R31 及所有非本批三项内容一律零夹带。
