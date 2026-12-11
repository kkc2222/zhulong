# 烛龙「GUI 外壳消费 M4 增量渲染 API」增量 PRD（第二组）

| 项目 | 内容 |
| --- | --- |
| 文档版本 | v1.0（2026-12-11） |
| 作者 | 许清楚（产品经理） |
| 文档性质 | **增量 PRD**。上位文档：`docs/00-overview.md`、`docs/01-prd.md`、`docs/02-architecture.md`、`docs/03-progress.md`、`docs/16-layout-prd.md`、`docs/17-layout-design.md`。本文件**不重写**任何历史文档，只在第 1.2 节登记覆盖关系。 |
| 项目名（snake_case） | `zhulong_shell_incremental_paint` |
| 语言 | 简体中文（文档、注释、CLI 输出、错误文本一律简体中文） |
| 编程语言 | **Rust**，沿用现有 workspace 与分层约定；无 GUI 框架、无前端技术栈变更、不动 X11。 |
| 阅读对象 | 主理人、架构师（高见远）、工程师、QA |
| 代码基线 | M0–M8 + M6B + 第一组 + 可用性第一批完成；全量测试 **2299 通过 / 0 失败 / 6 忽略**（2026-12-09 实测，见 `03-progress.md` 第 11 行）；30 个自有 crate + 两枚已批准第三方闭包（`wasmi = "=0.32.3"` 仅 `zl-wasm`、`boa_engine = "=0.22.0"` 仅 `zl-js-boa`）；`Cargo.lock` 中 `source =` **157 行**；真 `unsafe` 仅 `zl-platform/src/win32.rs`（25 处 `// SAFETY:`）与 `schannel.rs`（14 处）；10 页 PNG 基线在 `crates/zhulong/tests/snapshots/`。 |
| **本轮新增依赖** | **无**。不得新增第三方依赖，不得改 `Cargo.lock` 的 `source =` 行；两枚存量闭包仅维持现状。 |
| 交付范围 | **只做第二组：GUI 外壳（窗口路径）消费 M4 增量渲染 API**。第三组「字体与文本质量」、第四组「浏览器小功能」、代理、M9、X11、CLI 绘制增量化均不在本轮完成判定内（CLI 排除理由见 3.3 / Q-G2-9）。 |
| 交付节奏 | 用户 2026-12-08 裁定：四组全选，**一组一组做、先做透一组再交付**。第一组（`ROUTE: NoOne`，基线 2290）与可用性第一批（基线 2299）已收尾；本轮只做第二组。 |
| 追溯编号 | 沿用 **M4 / D01–D04 / 架构 §7.11.1 Q2 / §9.10 第 4 条 / D-67 / D-73**；本 PRD 不新造 D 编号，留给架构师在设计中自历史最高 **D-76** 之后编号。 |

### 约定标记

- **必须 / 应当 / 可以**对应验收上的 **强制 / 目标 / 可选**；「可验收判据」只允许 QA 可独立判定的事实（具体 px 断言、逐字节/逐像素比较、可观测 API 返回值与调用计数）。
- 规格冲突优先级：**用户裁定 > 冻结签名/类型 > 验收表 > 散文描述**。本轮用户裁定见 1.1。
- 凡引用代码/文档事实处标注来源；**没有实测依据的性能数字一律不写**。
- 历史裁定原文一律保留，本文件只登记「谁取代了谁」，不回写旧文档。
- 「增量」在本 PRD 中严格指**内容画布的局部更新**（避免全量 `Page::paint` 整树遍历/整幅重画）；窗口上屏 `Window::present(&Canvas)` 仍是整帧 blit，平台层（win32/stub，X11 未实现）零改动，见 3.2 / Q-G2-6。

---

## 1. 本轮用户裁定与覆盖登记

### 1.1 用户裁定（最高优先级）

| 编号 | 裁定内容 | 效力 |
| --- | --- | --- |
| **U-G2-1** | 用户 2026-12-08 拍板：**不用代理、不动 M9，完善现在内核，尤其渲染和解析**。 | 内核渲染兑现成为主线；本轮把 M4 已有能力接到 GUI。 |
| **U-G2-2** | 四组方向全选，但 **一组一组做，先做透一组再交付**。 | 本轮只交付第二组；第三/第四组与代理、M9 不得夹带。 |
| **U-G2-3** | 第二组 = **GUI 外壳消费 M4 增量渲染 API**（`relayout_dirty` / `set_scroll` / `paint_tree_region`）。 | 架构 Q2「外壳不接」被取代；但基线保护升级为硬边界（第 4 节）。 |
| **U-G2-4** | 第一组 12-09 QA `ROUTE: NoOne` 结项（基线 2290）；随后可用性第一批（外链样式表 + 滚轮按指针分派容器滚动，基线 2299）已收尾。 | 本轮以 **2299** 为新基线，只增不减；刚修好的 wheel 判脏与容器分派必须保留、不得回退为全量重绘。 |

### 1.2 覆盖表（只登记覆盖关系，历史原文保留不改写）

| # | 旧文档位置 | 历史原文要点（摘要，非改写） | 本轮取代为 | 依据 |
| --- | --- | --- | --- | --- |
| 1 | `02-architecture.md` §7.11.1 J 节 Q2（第 2767 行） | 「**不接**：外壳保持 `Page::paint` 原路径，B10/B12 快照零改动；API 先落地并由 QA 独立验，外壳接入另开一项」 | 「另开的一项」即本轮：GUI 窗口路径接增量；B10/B12 快照零改动仍作硬边界 C3 | U-G2-3 |
| 2 | `02-architecture.md` §7.11.1 C 节兼容口径（第 2582 行） | 「`set_scroll` **不要求**外壳立刻接入……外壳改用它是独立后续项，避免动 B12 基线」 | 后续项本轮执行；公开签名零改、B12 基线零回退按 C3/C4 守 | U-G2-3 |
| 3 | `02-architecture.md` §7.11.1 K 节已知边界③（第 2795 行） | 「外壳未接 `relayout_dirty`/`set_scroll`（Q2 裁定），M4 能力目前只作为内核 API 存在」 | 该条结项；GUI 消费后由主理人在收尾时另记指针，原文不改写 | U-G2-3 |
| 4 | `03-progress.md` §现在不能（第 81 行） | 「**GUI 外壳尚未消费增量 API**：外壳仍走全量 `Page::paint`，界面上看不到增量带来的提速」 | 本轮移出「不能」；窗口滚动/交互改走增量，提速不写具体数字 | U-G2-3 |
| 5 | `03-progress.md` §已知缺口按优先级（第 94 行） | 「GUI 外壳未消费增量 API……把外壳的『内容变化』路径切到 `relayout_dirty` + `set_scroll`；快照基线需同步评审」 | 本轮执行该建议；快照零变化为默认目标（C3），评审留痕 | U-G2-3 |
| 6 | `03-progress.md` §下一步建议第 4 条（第 274 行） | 「**GUI 外壳消费增量 API**：M4 的 `relayout_dirty` / `set_scroll` 目前只作内核 API，界面仍走全量绘制」 | 本轮落地；作为第二组唯一交付主线 | U-G2-3 |
| 7 | `16-layout-prd.md` §1.2 第 16 行 / `17-layout-design.md` D-71 | 「本轮继续遵守：容器滚动**不进入**外壳 `wheel()` 路径，不改变 B10/B12 基线」 | 已由可用性第一批（`0ab2929`）事实取代：`wheel()` 已按指针分派到容器；本轮以此为新基线，并要求增量覆盖容器滚动路径 | U-G2-4 + 代码事实 |
| 8 | `17-layout-design.md` D-73 | 「仅改容器偏移 → `relayout_dirty()` 返回 `Rect::ZERO`；重绘走全量 paint 或以容器 clip 为脏区；relayout 后过滤失效 node」 | 内核语义不变；GUI 侧必须给出「容器偏移变化」的脏区计算与重绘策略（G2-P03），不得借 `Rect::ZERO` 跳过重绘 | U-G2-3 + G2-P03 |

### 1.3 基线事实（决定本轮边界，均可在代码中核实）

| 事实 | 依据 |
| --- | --- |
| `shell_canvas(page, path, scroll, width, height, text, status, history_flags, editor) -> Canvas` 是**纯函数**，每帧新建画布、新建内容画布，`page.paint(&mut content, scroll, text, BACKGROUND)` **全量**后 `blit_canvas` 到工具栏下方。 | `crates/zhulong/src/lib.rs:1033–1051` |
| `BrowserShell::render(&self, text) -> Canvas` 是 `&self` 的纯查询；QA 断言 `render()` 与 `shell_canvas(...)` **逐字节相等**。既有测试在**不可变绑定**上调用 `render()`（`let shell = …; shell.render(…)`）。 | `lib.rs:966–978`；`tests/qa_m2_shell.rs:79–95`；`tests/browser_shell.rs:26–29` |
| `BrowserShell` 无持久内容画布、无绘制状态字段；字段为 `page/path/location/history/index/scroll/width/height/status/session/editor/pointer`。 | `lib.rs:501–520` |
| 窗口循环每次事件都 `window.present(&shell.render(text))` 整帧重建；`Window::present(&Canvas)` 只有整帧 blit（win32 存整帧像素供 `WM_PAINT`），**没有部分上屏 API**。 | `lib.rs:1349–1383`；`zl-platform/src/lib.rs:157`；`zl-platform/src/win32.rs:425–440` |
| `Page::set_scroll(&self, canvas, scroll, prev_scroll, text, background) -> Rect`：`&self` 不变页面状态；非整数位移或半透明底色**自动降级全量 `paint`**；否则 `canvas.scroll_by` + 清脏 + `paint_tree_region(_scrolled)`；返回**视口坐标**脏区。`prev_scroll` 必须是上一帧实际使用的同一值。 | `zl-engine/src/lib.rs:200–267` |
| `Page::relayout_dirty(&mut self, text) -> Rect` 返回**相对滚动 0 的视口坐标**脏区（超集），无变更返回 `Rect::ZERO`；调用方负责先填底色再按同矩形重绘。 | `zl-engine/src/lib.rs:115–137` |
| `paint_tree_region` / `paint_tree_region_scrolled` 在 `zl-paint` 公开；`region` 用**文档坐标**，`paint_tree_region_scrolled` 另收 `&ContainerScroll`。**`Page` 未公开任何「按脏区重绘」的封装**，且 `container_scroll` 映射是 `Page` 私有字段、无 getter。 | `zl-paint/src/region.rs:19–49`；`zl-engine/src/lib.rs:68,105,328` |
| 外壳 `src/` 中 `dom_mut()` **零命中**：窗口路径今天没有原地改 DOM 的调用方；`navigate_to` / `reload` / `go_back` / `home` 一律重建 `Page`（首帧全量）。 | `lib.rs:903–963`；全仓 `dom_mut` 命中仅在测试 |
| 滚轮已按指针分派到容器：`wheel()` 先 `scrollable_container_at` → `set_container_scroll`，否则页面级滚动；老 bug（用夹取后的值与已改的 `self.scroll` 自比恒 false）已修为 `self.scroll != previous`（判脏键是**滚动前的值**）。 | `lib.rs:681–701`；`tests/wheel_container.rs:37–93`；`0ab2929` |
| 滚动是绘制/命中的视图变换而非重新布局；`paint` / `hit_test` / `link_at` 共用同一 `scroll` 并各自 `clamp_scroll`。脏区在 `Page`↔调用方用视口坐标、`Page`→`zl_paint` 用文档坐标（减 scroll + clamp，同源 §9.10）。 | `02-architecture.md` §9.10 第 4 条；`02-architecture.md` §7.11.1 H 节第 3 条 |
| 滚动条是 `zl-paint` 绘制的 10px 灰条 `rgb8(222,222,222)`，随内容但在容器 clip 内；`m2-overflow.html` 的 PNG 基线含该灰条。 | `zl-paint` 滚动条绘制；`tests/snapshots/m2-overflow.html.png` |
| `TextEngine` 是可注入 trait（`Send + Sync`，含 `advance` / `draw` / `draw_styled`），QA 可包一层计数代理，独立统计绘制期字形调用次数。 | `zl-text/src/lib.rs:122–135` |
| CLI 绘制（一次性，无前置画布）：`page.paint` 全量；不在本轮切换。 | `crates/zhulong/src/main.rs:346–356` |

---

## 2. 产品目标与用户故事

### 2.1 产品目标（3 个，正交）

| # | 目标 | 衡量方式 |
| --- | --- | --- |
| **MG1** | **滚动/交互只更新脏区**：窗口滚动（页面级与容器级）不再每帧全量 `Page::paint`；内容画布按脏区局部重绘，未变像素不被重写。 | G2-P01～P07 全通过；QA 独立断言普通滚动 `full_paints == 0`、`region_paints ≥ 1`、绘制字形调用数少于全量。 |
| **MG2** | **增量与全量逐像素一致**：同一外壳状态下增量产物与既有全量 `render()`/`shell_canvas()` 逐字节相等，无残影、无 fixed 鬼影、无二次合成变暗、滚动条不丢。 | G2-P08/P11 全通过；10 页 PNG 与外壳像素基线零变化；2299/0/6 只增不减。 |
| **MG3** | **「真走增量」可独立验证**：QA 不靠工程师自报，用计数钩子 + 独立 `TextEngine` 计数代理 + 脏区返回值三方交叉判定。 | G2-P09/P12 全通过；QA 自造对抗向量判定 `ROUTE: NoOne` 后结项。 |

### 2.2 用户故事（5 条）

| # | 角色 | 故事 | 可验收判据 |
| --- | --- | --- | --- |
| **US-G2-1** | 页面使用者 | 作为使用者，我希望在长页面滚动时内核只重画新露出的部分，界面不因整页重绘而卡顿。 | G2-P02/P09；QA 断言滚动帧 `full_paints == 0` 且脏区面积 < 视口面积。 |
| **US-G2-2** | 页面使用者 | 作为使用者，我希望鼠标停在可滚容器上滚动时，容器内容更新也走增量，且滚动条与裁剪边界正确。 | G2-P03/P07；`wheel_container` 既有 4 例零回退，`m2-overflow` PNG 零字节变化。 |
| **US-G2-3** | 页面使用者 | 作为使用者，我希望第一次打开、窗口缩放、跳转页面时仍显示正确完整画面，不被增量残影污染。 | G2-P01/P05；首帧/resize/导航均为全量并与 `shell_canvas()` 逐字节相等。 |
| **US-G2-4** | QA / 验收者 | 作为 QA，我希望有可观测证据证明「真的走了增量」，而不是把全量重绘改个名字。 | G2-P09/P12；计数钩子 + `TextEngine` 计数代理 + 脏区矩形三方一致，`ROUTE: NoOne`。 |
| **US-G2-5** | 维护者 | 作为维护者，我希望本轮完全不碰平台层、依赖与冻结类型，177 项既有外壳行为与 PNG 基线零回退。 | G2-P12；C1–C8 逐条成立。 |

---

## 3. 需求池（P0 / P1 / P2）

> **P0 = 本轮必做，共 12 条**｜**P1 = 本轮明确不做、登记为后续组候选**｜**P2 = 明确不承诺项**。
> 每条判据只写 QA 可独立判定的事实；像素比较以 `Canvas::rgba8()` 为准，不依赖跨机 PNG 编码器。

### 3.1 P0 —— 必做（12 条）

| 编号 | 归属 | 用户可见价值 | 可验收判据（QA 可独立判定） | 追溯 |
| --- | --- | --- | --- | --- |
| **G2-P01** | 增量绘制入口与降级判定 | 窗口路径有增量入口，且首帧/降级判据明确 | ① 新增**加法式**方法（推荐 `BrowserShell::render_incremental(&mut self, text) -> Canvas`），窗口事件循环改用它；**`render(&self)` 与 `shell_canvas()` 的签名、行为、逐字节输出全部冻结**，作为 QA 全量 oracle 与既有测试基线；② 内容画布首次建立、尺寸变化、导航/刷新/后退/前进/首页、样式表重载、降级命中时走全量 `page.paint` 并重置增量基准；③ 判据表（G2-P05/P08）每一条都可从可观测钩子读到所走路径；④ 同名 API 加法式新增，不改 `Page` 任何既有公开签名。 | U-G2-3；架构 Q2；1.3 |
| **G2-P02** | 页面级滚动脏区 | 整页滚动只画露出边条与 fixed 区 | ① 窗口滚动（`wheel` 容器外、`key` 的 ↑↓/PgUp/PgDn/Home/End）后，内容画布由 `Page::set_scroll` 以 `prev_scroll = 上一帧实际滚动值` 更新；② 与全新 `Page::load(同 HTML)` 后 `page.paint` 的全量结果逐像素相等（含 `fixed`、`overflow`、CJK 文本页）；③ 返回的视口脏区面积 < 视口面积（10px 滚动时仅边条 + fixed 区），QA 用钩子断言；④ `self.scroll != previous` 判脏修复保留：滚到边界不再重绘（`skipped` 计数 +1），未滚到边界必须重绘。 | M4 D04；§9.10 第 4 条；U-G2-4 |
| **G2-P03** | 容器级滚动脏区与 wheel 协同 | 容器滚动也走增量，且刚修好的分派不回退 | ① 指针在容器上时 `wheel()` 的 `set_container_scroll` 成功后，内容更新走**以容器 clip 为脏区**的局部重绘（内核缺公共封装时按 Q-G2-3 补加法式 API；不得静默退回整帧全量）；② 容器偏移变化不改页面 `scroll`，`relayout_dirty()` 返回 `Rect::ZERO` 时**不得**据此跳过重绘（D-73 新口径）；③ 与页面级滚动叠加（容器 y=80 + 页面 y=20）时，绘制/命中/链接三者一致且与全量逐像素相等；④ `tests/wheel_container.rs` 4 例、`tests/qa_indep_scroll.rs`、`tests/qa_l1_scroll.rs` 既有断言逐条不变；容器到头后余量交页面的链式滚动仍成立。 | D-67/D-73；`0ab2929`；G2-P01 |
| **G2-P04** | `relayout_dirty` 结算点 | 内容变化时按真实脏区重绘，而非整屏 | ① 定义并记录外壳「内容变化」结算点：调用 `Page::relayout_dirty(text)` → 取视口脏区 → 先以 `canvas_background(BACKGROUND)` 填同矩形 → 按同矩形局部重绘；② 当前外壳 `src/` 无 `dom_mut()` 调用方（1.3），本轮**不强行制造**内容变更入口；QA 在内核侧用 `dom_mut()` 造 4 类变更（文本/属性/插入/删除）验证该结算点与全量逐像素相等；③ 视口脏区坐标按 §7.11.1 H 节第 3 条换算（调用方↔`Page` 视口坐标、`Page`→`zl_paint` 文档坐标），不得只改 `rect` 漏 `flow_rect`/clip；④ 空转（`revision` 未变）返回 `Rect::ZERO` 时跳过重绘并计入 `skipped`。 | M4 D01–D03；架构 H 节；1.3 |
| **G2-P05** | 首帧 / resize / 导航全量判据 | 结构性变化永远完整重画 | ① 以下情况**必须全量**：首次打开（含 `open`/`open_location`/`from_page`）、`resize()` 尺寸变化、`navigate_to`/`reload`/`go_back`/`go_forward`/`home` 换 `Page`、`reload_stylesheets`、视口宽高变化；② 每种情况 QA 断言产物与 `shell_canvas()` 同状态全量结果逐字节相等，且 `full_paints` 恰 +1；③ `resize()` 中 `set_viewport` 已做全量 `relayout`，增量基准画布必须同步重置，禁止沿用旧尺寸像素；④ 导航后 `status` 提示语、地址栏编辑态仍正确叠加，全量与增量路径都走同一工具栏合成。 | `lib.rs:665–673,903–963`；架构 E 节 |
| **G2-P06** | 工具栏与内容区分层 | 工具栏不污染内容脏区，内容重绘不擦掉地址栏 | ① 内容画布只承载网页内容（窗口 y ≥ 48），工具栏/地址栏/分隔线/提示语/插入符每帧在整帧画布上按既有 `shell_canvas` 顺序合成；② 页面滚动、容器滚动**不得**重画或改动工具栏像素；地址栏编辑/失焦**不得**触发内容画布重绘（`region_paints` 不增）；③ `qa_address_bar.rs` / `qa_address_bar_edward.rs` / `qa_m2_shell.rs` 工具栏与插入符像素断言逐条不变；④ 内容脏区坐标不得越过 y=48 边界，`blit_canvas` 偏移恒为 `TOOLBAR_HEIGHT`。 | `lib.rs:1033–1090`；`address_bar_rect()` 共用 |
| **G2-P07** | 滚动条区域重绘 | 灰条不丢、不移位、不拖影 | ① 以容器 clip 为脏区时，脏区必须覆盖滚动条占位区（容器右缘 10px 灰条），重绘后灰条颜色 `rgb8(222,222,222)`、位置与全量一致；② `m2-overflow.html` 10 页 PNG 逐字节一致（未设 `UPDATE_SNAPSHOTS`）；③ 容器滚动前后滚动条固定不随内容位移，`qa_m2_shell.rs` 滚动条断言零回退；④ 容器滚到底/到顶时灰条仍可见且不产生半透明叠加变暗。 | D-69；C3 |
| **G2-P08** | 失败降级回全量的判据 | 增量不安全时宁可全量，且可观测 | ① 命中任一条件必须降级整帧 `page.paint`：底色 alpha < 1（`canvas_background`）、非整数像素位移（`set_scroll` 内建）、脏区无法有界/片段无法对齐、脏区面积 ≥ 视口 50%、缺容器滚动脏区 API 且 Q-G2-3 未获批、任何 `Page` 公开 API 返回异常；② 降级路径产物与全量逐像素相等；③ 每次降级在钩子里记 `full_paints +1` 与 `last_path = "full_fallback"` 及原因文本（简体中文），QA 可断言；④ 不设性能硬指标，保守降级属预期，不得因此删测试或降断言。 | 架构 E 节 / Q1；G2-P01 |
| **G2-P09** | 可观测性与「真走增量」证据 | QA 能独立证明不是全量换皮 | ① 新增**公开只读**绘制统计（推荐 `BrowserShell::paint_stats() -> PaintStats`，字段 `full_paints` / `region_paints` / `skipped` / `last_dirty: Rect` / `last_path: &'static str`），在**真实全量与区域绘制调用点**计数，不在事件入口自报；② QA 用独立 `TextEngine` 计数代理（`advance`/`draw`/`draw_styled` 计数）统计一次滚动重绘的字形调用数，断言显著少于同状态全量绘制且 > 0（夹具须在露出边条放文本，避免 0 命中的假绿）；③ 三方交叉：`paint_stats` 显示走区域路径 ∧ 脏区返回值面积 < 视口 ∧ `TextEngine` 计数少于全量，缺一判失败；④ 统计钩子为加法式，不改变 CLI/PNG/既有测试输出，`render()` 纯函数路径不计增量统计。 | U-G2-3；1.3 `TextEngine` 事实；架构 I 节 |
| **G2-P10** | CLI 路径明确排除 | 一次性渲染不受影响、基线零风险 | ① `crates/zhulong/src/main.rs:346–356` 的 `render()` 保持 `page.paint` 全量，**本轮不切换**；② 理由：CLI 每次进程只画一帧、无前置画布与滚动状态可复用（等价于首帧全量，G2-P05），切换无收益且会动 T-02 四命令与 10 页 PNG 基线；③ `cli_compat.rs` / `qa_m1_cli.rs` / `m6b_script_dom_merge.rs` 既有断言逐条不变；④ 该排除登记为 P1（Q-G2-9），不写进本轮完成判定的「已增量」范围。 | 1.3 CLI 事实；C3 |
| **G2-P11** | 增量与全量逐像素相等（硬验收） | 看到的结果与全量完全一致 | ① 对 B10 十页 + QA 自造容器/fixed/CJK 页，逐页做「全量 `render()` → 增量路径同状态 → `rgba8()` 逐字节比较」，含页面滚动整数/亚像素两例、容器滚动一例、叠加一例；② 机械判定「变化像素集合 ⊆ 返回脏区」（跨机不用 PNG 编码比较）；③ 无 fixed 鬼影、无字形二次合成变暗、无滚动条丢失、无裁剪外残留；④ 10 页 PNG 快照零字节变化，未用 `UPDATE_SNAPSHOTS` 消化差异。 | M4 D04 验收；架构 I 节；C3 |
| **G2-P12** | 红线守门与独立验收 | 结项时全部硬约束可验证 | ① 全量 `CARGO_INCREMENTAL=0 cargo test --workspace --offline` ≥ **2299 通过 / 0 失败 / 6 忽略**，只增不减；② 第 4 节 C1–C8 逐条成立；③ QA 用**自造对抗向量**（不复用工程师样例）独立复验 G2-P01～P11，判定 `ROUTE: NoOne` 后结项；④ 覆盖表 8 项已在设计文档留追记，历史原文未改写。 | 第 4 节 / QA 范式 |

### 3.2 P1 —— 本轮不做，登记为后续组候选

| 编号 | 需求 | 判定口径 | 归属 |
| --- | --- | --- | --- |
| **G2-P13** | CLI 绘制增量化 | 一次性渲染无前置画布，见 G2-P10；须单独裁定 T-02/PNG 基线 | 后续内核/CLI 组 |
| **G2-P14** | 平台层部分上屏（局部 `present` / 脏矩形 blit） | 需要改 `WindowBackend::present` 与 win32/stub；X11 未实现，本轮只优化内容画布重绘 | 后续平台组 |
| **G2-P15** | 外壳原地改 DOM 的内容变化路径（`dom_mut` → `relayout_dirty`） | 当前外壳无该调用方（1.3），脚本写回仍走 `from_page` 重建；本轮只定义结算点，不造入口 | 后续脚本/外壳组 |
| **G2-P16** | 容器滚动条滑块比例与拖动 | v1 仅占位灰条；改外观会动 `m2-overflow.png`，须显式裁定 | 后续交互组 |
| **G2-P17** | 增量性能硬指标（如「滚动帧耗时 ≤ 全量 50%」） | 本轮不设阈值、不写推算数字；先保证正确性与可观测性 | 条件触发 |

### 3.3 P2 —— 明确不承诺（不在本轮完成判定内）

| 编号 | 不承诺项 | 口径 |
| --- | --- | --- |
| **G2-P18** | GPU 合成、双缓冲/三层合成、触摸板惯性滚动 | 无任何实现或验证计划。 |
| **G2-P19** | 代理接线、M9 云端 | 用户 U-G2-1/U-G2-2 明确不做。 |
| **G2-P20** | 第三组「字体与文本质量」、第四组「浏览器小功能」 | 属后两组，本轮不夹带。 |
| **G2-P21** | X11 后端、Linux 真机窗口 | P11 未实现，本轮零改动。 |
| **G2-P22** | 「界面提速 xx 倍 / 省 xx ms」类数字 | 无实测依据不写；只写路径与可观测计数。 |

---

## 4. 硬性边界（不可协商，全部写进验收）

| # | 边界 | 验收方式 |
| --- | --- | --- |
| **C1** | 核心 crate 全部 `#![forbid(unsafe_code)]`；真 `unsafe` 仍**只**在 `zl-platform/src/win32.rs`（25 处）与 `schannel.rs`（14 处），白名单不扩大、不新增文件。 | 静态检查白名单外 unsafe 0 处 + `// SAFETY:` 计数可解释；X11 文件零新增。 |
| **C2** | **零新增依赖**：不得新增第三方依赖，不碰 `Cargo.lock` 的 `source =` 行（157 行）；两枚存量闭包仅维持现状。 | `git diff Cargo.lock` 中 `source =` 行零变化；`cargo tree` 包名集合与基线一致；CI `check-deps` 通过。 |
| **C3** | 全量测试 **2299 通过 / 0 失败 / 6 忽略**（2026-12-09 实测），只增不减；冻结类型零 diff：`TimelineKind` 11 变体、三字段 `StepEvent::LayoutDependency`、`SemanticSnapshot` SCHEMA。 | `CARGO_INCREMENTAL=0 cargo test --workspace --offline` 对全部 `test result:` 行求和；冻结文件 diff 审查。 |
| **C4** | 10 页 PNG 回归基线（`index/demo/hello/cjk/m2-margin/m2-position/m2-float/m2-flex/m2-overflow/m2-inline`）**逐字节一致**；未设 `UPDATE_SNAPSHOTS` 时 `render_regression` 1/1 通过，**不得静默改基线**。 | 未设 `UPDATE_SNAPSHOTS` 跑 `render_regression`；任一字节变化判失败，除非附显式裁定与更新记录（本轮预期零变化）。 |
| **C5** | 外壳既有行为测试零回退：`qa_m2_shell` / `browser_shell` / `qa_address_bar` / `qa_address_bar_edward` / `wheel_container` / `qa_indep_scroll` / `qa_l1_scroll` / `qa_l1_redline` / `qa_m2_round2` / `url_open` / `cli_compat` / `m6b_script_dom_merge` 等逐条绿；`render()` 与 `shell_canvas()` 逐字节相等断言保留。 | 全量测试逐条通过；不删断言、不改测试夹具规避。 |
| **C6** | **增量与全量逐像素相等是硬验收**：首帧/resize/导航/降级允许全量（判据 G2-P05/P08 明确），其余滚动/交互必须增量且产物与全量相同；无残影、无鬼影、无二次合成变暗。 | G2-P11 三方交叉；QA 自造对抗向量独立复验。 |
| **C7** | 交付范围锁定第 3.1 节 **12 条 P0**；不夹带代理、M9、第三/第四组、X11、CLI 增量化、平台部分上屏。 | 逐条对照 P0；范围外变更须主理人新裁定。 |
| **C8** | 所有注释、文档、CLI 输出用**简体中文**；错误文本不裸写枚举名；`render(&self)` / `shell_canvas()` 冻结签名与行为；`Page` 既有公开方法零改动。 | 新增文件抽查；公开接口 diff 审查；CLI 输出对照用例零回退。 |

---

## 5. Next：滚动/脏区结算流程（文本形态，供架构师落地）

```text
窗口事件（wheel / key / resize / 导航 / mouse_down）
  → 结构性变化？ ── 是 ─→ 全量 page.paint → 重置内容画布与增量基准（full_paints+1）
        │否
        └→ 页面滚动变化？ ─是─→ Page::set_scroll(content, new, prev_painted, …)
        │                         ├─ 非整数/半透明 ─→ 全量降级（G2-P08）
        │                         └─ 视口脏区 → region_paints+1
        └→ 容器偏移变化？ ─是─→ 以容器 clip 为脏区 → 填底 + 区域重绘（G2-P03）
        │                         └─ relayout_dirty()==ZERO 也不跳过
        └→ 无变化 ─→ skipped+1，不重绘
  → 工具栏/地址栏/提示语/插入符按 shell_canvas 同序合成到整帧画布
  → Window::present(&frame)（整帧 blit，平台层零改动）
```

| 要素 | 规则 |
| --- | --- |
| 内容画布 | 大小 `width × (height − TOOLBAR_HEIGHT)`；`blit_canvas` 偏移 `(0, 48)` 恒定。 |
| 滚动基准 | `prev_painted_scroll` 必须是上一帧实际用于绘制的值；与外壳 `self.scroll` 分离维护（新增私有字段）。 |
| 脏区坐标 | 调用方↔`Page` 视口坐标（相对滚动 0）；`Page`→`zl_paint` 文档坐标（加 scroll）；clamp 到视口不 wrap。 |
| 容器脏区 | 容器 clip（文档坐标）∪ 露出内容区；滚动条区必须并入；偏移变化不改文档几何。 |
| 全量 oracle | `render(&self)` / `shell_canvas()` 保持纯函数与全量语义，任何增量结果都与之逐字节比对。 |
| 统计钩子 | 在真实绘制调用点计数；纯 `render()` 路径不计增量统计，避免自证。 |

---

## 6. 待确认问题（仍需架构师 / 用户拍板）

> 每条给出**推荐默认值**；只在用户未否决时作为推进依据，被否决则按用户裁定改。

| # | 问题 | 推荐默认值 | 影响面 |
| --- | --- | --- | --- |
| **Q-G2-1** | 增量入口如何加法式落在外壳上？ | 新增 `BrowserShell::render_incremental(&mut self, text) -> Canvas` + 私有持久画布/基准字段；`render(&self)` 与 `shell_canvas()` **完全冻结**（既有不可变绑定测试不能编译失败）。不改用 `RefCell` 破坏纯函数契约。 | G2-P01/C8 |
| **Q-G2-2** | 持久状态放哪里？ | 全放 `BrowserShell` 私有字段：`content: Option<Canvas>`、`painted_scroll`、`painted_size`、`stats`；`Page` 不加画布/滚动字段（沿用 M4 E05 边界）。 | G2-P01/P05 |
| **Q-G2-3** | 容器滚动脏区缺 `Page` 公共封装（`container_scroll` 私有、无 getter）怎么办？ | **`zl-engine` 加法式新增** `Page::repaint_region(&self, canvas, scroll, text, background, region_viewport) -> Rect`：内部填底 + `paint_tree_region_scrolled` 并用自身 `container_scroll`；不改任何既有签名。若架构师否决，则容器滚动明确降级全量并在文档披露，**QA 不得声称容器滚动走增量**（G2-P03 判据相应失效，须主理人裁定）。 | G2-P03/P08/C6 |
| **Q-G2-4** | `relayout_dirty` 在外壳的结算点何时触发？ | 本轮**无 `dom_mut()` 调用方**，只定义「内容变化 → 结算」方法供后续脚本写回复用；QA 在内核侧造 4 类变更验证。不硬造外壳入口。 | G2-P04/P1-G2-P15 |
| **Q-G2-5** | 统计钩子是否公开？叫什么？ | 公开只读 `paint_stats()`（integration tests 必须能调）；字段用 `full_paints/region_paints/skipped/last_dirty/last_path`，中文文档注释；不计入 CLI/输出基线。 | G2-P09/C8 |
| **Q-G2-6** | 是否做平台层部分上屏？ | **不做**：窗口仍整帧 `present(&Canvas)`，增量只省 `Page::paint` 整树遍历；win32/stub/X11 零改动。 | G2-P01/P1-G2-P14/C7 |
| **Q-G2-7** | 首帧 / resize / 导航是否允许全量？ | 允许，判据固定为 G2-P05 四类；任何结构性变化一律全量并重置基准。 | G2-P05/C6 |
| **Q-G2-8** | 降级回全量的阈值怎么定？ | 脏区 ≥ 视口 50%、无法对齐、非整数位移、半透明底色、缺 Q-G2-3 的 API 任一命中即全量；**不设性能数字**。 | G2-P08/G2-P12 |
| **Q-G2-9** | CLI 绘制是否切换？ | **排除**（G2-P10 四条理由）；登记 P1，若用户要求切换须单独裁定 T-02/PNG 基线。 | G2-P10/C7 |
| **Q-G2-10** | 内部交付顺序？ | ① 冻结基线 + 入口/统计钩子（P01/P09/12）；② 页面级滚动（P02）；③ 容器级 + wheel 协同（P03/P07）；④ relayout 结算点 + 降级判据（P04/P08）；⑤ 工具栏分层与红线全量复核（P05/P06/P11）。任一阶段出现 PNG/像素回退立即停、上报，不静默改基线。 | 全部 P0 |

---

## 7. 风险登记

| # | 风险 | 影响 | 处置 | 是否否定范围 |
| --- | --- | --- | --- | --- |
| R-G2-1 | `render(&self)` 被不可变绑定调用，改成 `&mut self` 会编译失败 | 大面积测试回退 | Q-G2-1：新增 `render_incremental`，冻结 `render`/`shell_canvas` | 否 |
| R-G2-2 | 平台 `present` 只有整帧 blit，「增量」被误读为部分上屏 | 验收争议 | 1.3/3.2 明确定义：增量=内容画布局部更新；Q-G2-6 不上屏层 | 否 |
| R-G2-3 | 容器滚动偏移变化 `relayout_dirty()==ZERO` 被当成「无需重绘」 | 容器内容不更新、用户可见残影 | G2-P03 ② 显式禁止；Q-G2-3 补 API | 否 |
| R-G2-4 | 全量 oracle 与增量共用同一份被改坏的画布，逐像素比较自证 | 「绿」但错 | G2-P11 用全新 `Page::load` 全量作裁判；QA 独立计数代理交叉 | 否 |
| R-G2-5 | fixed 鬼影/字形二次合成变暗 | 视觉回退 | G2-P08/P11；沿用 M4 已修口径（先清整块脏底再只调一次区域绘制） | 否 |
| R-G2-6 | 滚动条灰条不在脏区导致缺口 | `m2-overflow.png` 变化 | G2-P07 脏区并滚动条区；C4 零字节变化 | 否 |
| R-G2-7 | 统计钩子只在事件入口自报，出现「假绿」 | 无法证明真走增量 | G2-P09 在真实绘制调用点计数 + 独立 `TextEngine` 代理 | 否 |
| R-G2-8 | 窗口滚动非整数（如 PgDn 的 0.8×视口）频繁触发全量降级 | 增量覆盖率低但不算失败 | G2-P08 明确降级属预期；QA 夹具另用整数位移证明区域路径 | 否 |
| R-G2-9 | 第一组「容器滚动不进 wheel」旧裁定与本轮冲突 | 范围误判 | 覆盖表第 7 项：`0ab2929` 已事实取代，本轮以新基线为准 | 否 |

---

## 8. 完成判定（第二组结项条件）

1. 第 3.1 节 **12 条 P0** 验收判据逐条通过；P1（5 条）/P2（5 条）明确登记为后续或不承诺。
2. 第 4 节 **C1–C8 八条硬边界**全部成立。
3. 全量 `cargo test --workspace --offline` ≥ **2299 通过 / 0 失败 / 6 忽略**；冻结类型零 diff；10 页 PNG 与全部外壳行为测试零回退。
4. 第 1.2 节 **8 项覆盖关系**已在架构设计文档中留追记；历史文档原文未改写。
5. QA 用**自造对抗向量**独立复验（不复用工程师样例），以计数钩子 + `TextEngine` 计数代理 + 脏区返回值三方判定 `ROUTE: NoOne` 后结项。
6. 第 6 节 **10 项待确认问题**均有默认值记录，被推翻的项有用户/主理人裁定留痕。
7. 交付物只有第二组；代理、M9、第三/第四组、X11、CLI 增量化、平台部分上屏零改动。

---

## 9. 给架构师的移交清单

1. **信任既有能力，不重造**：M4 的 `relayout_dirty` / `set_scroll` / `paint_tree_region(_scrolled)` / `Canvas::scroll_by`、§9.10 四条约定、B10 十页 PNG、QA M2/M4 范式——本轮是**接线与可观测性**，不是重写渲染引擎。
2. **三处设计先定再开工**：① 增量入口加法式落点（Q-G2-1，冻结 `render(&self)`）；② 容器滚动脏区 API（Q-G2-3，缺失则明确降级并剥夺「容器走增量」的宣称）；③ 统计钩子落点（Q-G2-5，真实绘制调用点计数）。
3. **诚实口径是验收项**：不承诺部分上屏、不承诺 CLI 增量、不承诺性能数字；「增量」严格限定为内容画布局部更新。
4. **判脏键别再写错**：wheel 的判脏继续用滚动前的值（`self.scroll != previous`）；容器偏移变化不因 `relayout_dirty()==ZERO` 跳过。
5. **基线纪律**：10 页 PNG 与外壳像素零变化为默认目标；任何变化必须显式裁定 + 更新策略，不得静默。
6. **本 PRD 不修改任何代码或其他文档**；覆盖关系只在此登记，历史原文由主理人在收尾时按惯例另记指针。
