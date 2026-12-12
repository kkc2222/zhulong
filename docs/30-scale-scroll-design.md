# 烛龙 批次 2 架构设计：页面缩放 + 滚动条滑块拖动 + 整数滚动接缝根治

## 0. 文档效力与输入基线

| 项 | 内容 |
| --- | --- |
| 本文角色 | `docs/29-scale-scroll-prd.md` 的实现方案、契约定义与任务分解；**只定义设计，不含实现代码、不提交 git** |
| 上游规格 | PRD 的范围裁决、U-G7-1～U-G7-12、C1～C10 为验收规格；主理人对 **C1 / C2 / C5 / C6 / C8 / C9 / C10** 的裁定为最终裁定，本文照此执行、不再重开 |
| 承接裁定 | `docs/17-layout-design.md` D-69（10px 灰条 v1）、`docs/25-render-gaps-design.md` D-143 与 §6.3（判据与修法解耦、G5 绘制层零 diff）、`docs/28-grid-design.md` D-149～D-167 继续有效，只做加法 |
| 决策编号 | 承接上一组最高 **D-167**，本组从 **D-168** 起，至 **D-184** 止；每条决策均写取舍理由（§5） |
| 基线 | HEAD `36fff6f`；全量 **2516 通过 / 0 失败 / 6 忽略**（只增不减）；11 张 PNG（10 页 + `layout_l1/m2-table.png`）逐字节零变化；`Cargo.lock` `source =` 仍 **157** 行；unsafe 白名单 win32 **25** / schannel **14** 不增 |
| 硬红线 | 零新依赖；核心 crate 根部 `#![forbid(unsafe_code)]` 不变；既有公开签名零删改（`Key`/`Event` 只能末尾追加）；UA/CSS/DOM/`to_json` 38 键/TimelineKind 11 变体零漂移；其它五批次零夹带 |
| 语言纪律 | 本文、新增代码注释、新增测试名、新增用户可见文案一律**简体中文**；Rust 标识符沿用既有英文命名惯例 |
| 落点纪律 | 主理人指定唯一落点 `docs/30-scale-scroll-design.md`；本文不新增 `docs/system_design.md`、不新增独立 mermaid 文件、不新增/更新 PNG 基线；两张 Mermaid 图内嵌于 §3.9、§4 |

### 0.1 主理人裁定落地对照（不再讨论）

| 编号 | 主理人裁定 | 本文落地位置 |
| --- | --- | --- |
| C1 | 批准位图重采样缩放；非 1.0 走外壳离屏画布重采样，字号/布局不动；默认 1.0 逐字节走原路径 | D-168、D-170、§3.3 |
| C2 | 0.5–2.0、步进 0.1、`Ctrl+0` 复位 1.0、越界夹取 | D-169、§3.2 |
| C5 | **强制静态零变化**：否决内核静态绘制滑块；滑块与拖动只在交互态叠加于外壳画布；`Page::paint` 与 `render_incremental()` 静态帧不得含滑块；`qa_l1_scroll.rs:89` 灰条断言保持 | D-173、D-174、§6.2 |
| C6 | 默认不做 `Cursor` 变体，保持 `Arrow`；光标反馈列 P1 | D-175、§12 |
| C8 | **书面解禁 G5「绘制层零 diff」**，但**仅限增量 region 分支**；全量路径（`region=None`）逐字节不变，11 张 PNG 零变化 | D-177、D-180、§7 |
| C9 | 批准最近邻重采样；双线性留 P1 | D-170、§3.3 |
| C10 | 缩放跨导航保持；导航不复位，`Ctrl+0` 才复位 | D-169、§3.4 |

---

## 1. 实现方案

### 1.1 核心难点与取舍（逐项源码实读）

| 难点 | 事实依据（源码实读） | 设计取舍 |
| --- | --- | --- |
| **全仓不存在可复用的缩放因子** | `zl-engine` / `zl-layout` / `zl-css` / `zhulong/src` 检索 `zoom`/`scale_factor`/`device_scale` 零命中；字号唯一来源 `Style.font_size`（`zl-css/src/style.rs:168,253,517-524,577-605`），文本绘制直接传入（`zl-paint/src/lib.rs:411-417`）；所谓「缩放」测试其实是 `resize()` | 缩放置于**外壳层**：逻辑视口重排 + 离屏画布 + 最近邻重采样 + 进入内核前的坐标反算；内核字号/布局/命中/脏区算法一行不改（D-168） |
| **`render_with_overlays` 是窗口循环唯一入口，且被源码断言锁死** | `qa_yan_g4_overlays.rs:31-40` 断言 `run_window_loop` 体内 `render_with_overlays` 恰好 **2** 次、`render_incremental` **0** 次；入口在 `zhulong/src/lib.rs:2270,2300` | **不改两个调用点、不改方法签名**；在 `render_with_overlays` 内部按 `zoom_is_default()` 分流到既有冻结路径或新增缩放路径；`render_incremental()` 函数体保持原样且缩放态绝不调用（D-170、D-173） |
| **默认帧字节是硬基线** | `qa_yan_g4_overlays.rs:42-50` 断言无查找/无浮层时 `render_incremental` 与 `render_with_overlays` 逐字节相等且统计相等；11 张 PNG 走 `Page::snapshot`→`Page::paint` 全量 | 默认 `zoom_percent=100` 时所有新增分支走**原表达式/原函数**；滑块仅在 `scroll_hover.is_some() || scroll_drag.is_some()` 时落笔；早退条件加一个默认恒 false 的合取项，字节与统计均不变（§6.1、§6.2） |
| **缩放下「看到与点到一致」要覆盖全部交互点** | 外壳入口：`wheel():816-833`、`key():840-944`、`is_hand_cursor():1305-1313`、`mouse_down():1233-1302`；内核：`hit_test`/`link_at`/`scrollable_container_at`（`zl-engine/src/lib.rs:401-413,435-446`）；查找高亮在 `render_with_overlays:1607-1632` 自行换算 | 全部统一走 `screen_to_logical()`：用**实际重采样比例** `src_w/dst_w`、`src_h/dst_h` 反算，而不是名义 `zoom()`；查找高亮矩形改由同一 `logical_rect_to_screen()` 生成；滚轮指针先反算再分派（D-171、§3.7） |
| **缩放态不能用增量脏区** | 脏区在文档坐标、经 `-scroll` 回视口（`zl-paint/src/region.rs:38-49`）；缩放后物理像素与逻辑像素不再 1:1，脏区换算会多出一套比例 | 缩放态一律 `page.paint` 全量到逻辑尺寸离屏画布再重采样；不写持久 `content`、不调用 `set_scroll`/`repaint_region`/`relayout_dirty`；回 1.0 时 `content=None` + `bump_paint_generation()` 强制重建（D-170） |
| **滑块不能进入内核静态帧，但绘制与命中必须同源** | 灰条由 `zl-paint/src/lib.rs:448-467` 调用 `zl_layout::overflow::scrollbar`（`overflow.rs:8-9,25-33`）绘制；位置按**未滚动**内容算、固定 clip 右缘；`zhulong` **不直接依赖** `zl-layout`（见 `crates/zhulong/Cargo.toml`） | 新增 `Page::scrollbar_rects(scroll) -> Vec<(NodeId, Rect)>` 只读几何 API（内核**有** `zl-layout` 依赖），用与 `paint_fragment` 完全相同的 `(dx,dy,view)` 递归算出**视口坐标灰条矩形**；外壳滑块绘制、悬停、按下、拖动全部复用这一份矩形，绝不改灰条绘制（D-174、D-176） |
| **拖动需要 MouseUp，但 `Event` 只有 5 变体** | `zl-platform/src/lib.rs:97-127` 无 `MouseUp`；`win32.rs:683-690` 未处理 `WM_LBUTTONUP`；`run_window_loop:2273-2297` 事件匹配需补臂；`zl-taskcenter/src/app.rs:69` 用 `let else` 不受影响 | `Event::MouseUp{x,y}` **末尾追加**；win32 新增 `WM_LBUTTONUP` 常量与纯逻辑 `push_back`，**不新增 `// SAFETY:` 注释**；拖动状态机放外壳，内核滚动 API 不变（D-174、§3.2） |
| **缩放三键不能插入字符，且要穿透所有上下文** | `BrowserShell::key():842` 的 `matches!` 只拦三键；编辑态 `:846-891`、页面态 `:900-943`、查找态 `:984-1053`、浮层态 `:1058-1105` 四处穷尽 `match`；`global_key():947-980` 有 `_` 兜底 | 三键并入最高优先 `global_key`；`:842` 的 `matches!` 扩为六键；四处穷尽臂补 `Key::ZoomIn \| ZoomOut \| ZoomReset` 不可达 `None`，注释改为「已拦截六键」；win32 在 `WM_CHAR` 中仅当 Ctrl 按下且字符属于 `= + - 0` 时吞掉，避免插入字符（D-169、D-181） |
| **接缝根因已定位到绘制层脏区裁剪** | `zl-paint/src/lib.rs:421-425` 先把盒与 `own_clip` 相交再与 `region` 相交；`:430` 把**裁剪后**的 `paint_rect` 传给 `draw_border`；`border_rects`（`:216-224`）以 `inner.bottom()` 反推下边框，脏区截断处即被当成盒底 → 末行 1px 差。全量 `region=None` 时 `paint_rect` 是完整盒，不受影响；11 PNG 走全量 | 新增私有 `draw_border_region`：**边框几何取未裁剪盒**，各边条通过 `ClippedSink` **裁落笔到脏区**；`draw_border` 公开签名与函数体逐字不动；仅 `region=Some` 分支改调用点（D-176、D-177） |
| **虚线相位不能被裁剪破坏** | `dashed()`（`zl-paint/src/lib.rs:248-260`）从边条起点按 `on+off` 递推；若先把边条裁到脏区再画虚线，脏区边界会重置相位，导致增量与全量像素不同 | 保持 `dashed()` 在**未裁剪边条**上递推，只把 `&mut Canvas` 改为 `&mut dyn PixelSink`，由 `ClippedSink::fill_rect` 裁每一段实线；`draw_border` 的调用点因 `&mut Canvas → &mut dyn PixelSink` 自动强转，源码与字节均不变（D-177） |
| **QA 向量与基线不可互相污染** | `qa_yan_g5_scroll.rs:37-49` 已有 320×100 / 8 段 / 23px / 交替 `border-bottom` 夹具；`qa_l1_redline.rs`、`render_regression.rs`、`qa_yan_g4_overlays.rs` 为冻结守门 | QA 落**独立新测试文件**，参数与工程师夹具不同；纯内存 `rgba8()` 逐字节断言、不落盘、不新增 PNG；工程师自测不代替 QA 结论（D-179） |

### 1.2 框架与库选择（零新依赖）

- **不引入任何第三方库**：`Cargo.lock` diff 为 0、`source =` 行数仍 **157**；`qa_l1_redline::c2_cargo_lock_source行数与依赖闭包冻结` 不修改。
- **复用既有 crate**：`zl_paint::Canvas` / `PixelSink::fill_rect` / `rgba8()`；`zl_engine::Page::{set_viewport,paint,scroll_range,container_scroll,set_container_scroll,link_at,hit_test,scrollable_container_at}`；`zl_geom::{Rect,Color,Edges}`；`zl_platform::{Key,Event,Cursor,Window}`；`zl_layout::overflow::scrollbar`（经内核只读 API 间接复用）。
- **新模块均为自有 crate 内私有模块**：`zhulong/src/zoom.rs`、`zhulong/src/scrollbar_overlay.rs`，`#![forbid(unsafe_code)]` 随 crate 根继承。
- **架构模式**：外壳「状态机 + 纯函数几何」；内核「只读几何 + 既有滚动 API」；绘制层「全量通道 / 增量通道双实现、共用边框几何」；契约层「末尾追加变体 + 穷尽点逐条补丁」。
- **不涉及** Vite / React / 云服务 / 数据库；默认技术栈条款在本仓库不适用（Rust workspace 既有分层优先）。

---

## 2. 文件清单（相对仓库根 `zhulong/`）

### 2.1 本轮修改文件（5 个必改 + 1 个可选注释登记）

| 路径 | 修改内容 | 关联需求 |
| --- | --- | --- |
| `crates/zl-platform/src/lib.rs` | `Key` 末尾追加 `ZoomIn`/`ZoomOut`/`ZoomReset`；`Event` 末尾追加 `MouseUp{x,y}`；补中文文档注释。旧变体名称、顺序、字段零改 | U-G7-1、U-G7-3 |
| `crates/zl-platform/src/win32.rs` | 新增 4 个常量（`WM_LBUTTONUP`、`VK_OEM_PLUS`、`VK_OEM_MINUS`、`VK_0`）；`WM_KEYDOWN` 增三条纯逻辑 arm；`WM_LBUTTONUP` 增纯逻辑 arm；`WM_CHAR` 增 Ctrl+`=+-0` 吞字判断。**不新增 unsafe 块 / `// SAFETY:` 注释** | U-G7-1、U-G7-3 |
| `crates/zhulong/src/lib.rs` | 模块声明 + `BrowserShell` 三字段 + `zoom()`/`zoom_is_default()`/`apply_zoom()`/`logical_viewport()`/`content_scale()`/`screen_to_logical()`/`logical_rect_to_screen()`；`key`/四穷尽臂/`global_key` 补丁；`resize`/`navigate_to`/`wheel`/`mouse_down`/`is_hand_cursor`/`set_pointer` 缩放与拖动分支；`mouse_up()`；`render_with_overlays` 分流与滑块叠加；`render_scaled_full()`；`run_window_loop` 补 `MouseUp` 与拖动重绘分支。`render()`/`render_incremental()`/`compose_frame()`/`compose_toolbar()`/`shell_canvas()` 主体零改 | U-G7-1～U-G7-3 |
| `crates/zl-engine/src/lib.rs` | **新增只读** `Page::scrollbar_rects(&self, scroll) -> Vec<(NodeId, Rect)>` 及模块内私有递归辅助；既有 18+ 公开方法签名与行为零改；灰条绘制路径零改 | U-G7-3 |
| `crates/zl-paint/src/lib.rs` | **仅增量 region 分支**：`paint_fragment` 增 `box_rect` 变量并把 `region=Some` 的边框调用改为 `draw_border_region`；新增私有 `draw_border_region`；`dashed` 参数类型改 `&mut dyn PixelSink`（内部 `fill_rect` 调用语义不变）；`draw_border` / `border_rects` / `intersect_rect` / `ClippedSink` / 滚动条占位绘制零改 | U-G7-4，C8 |
| `crates/zhulong/tests/qa_l1_redline.rs` | **仅文档注释补一行**：说明本批新增 `full_zoom` 路径标签属既有统计字段的静态串值，不改断言、不改计数、不放宽任何判据 | U-G7-5（守门登记） |

> 说明：`qa_l1_redline.rs` 的改动是注释登记；若 QA 认为连注释都不必动，可不改，设计不依赖它。除此之外本轮**不改任何既有测试断言**。

### 2.2 本轮新增文件（4 个）

| 路径 | 内容 | 关联需求 |
| --- | --- | --- |
| `crates/zhulong/src/zoom.rs` | 私有纯函数：`logical_viewport_size(percent,width,height)`、`resample_nearest(src,dst_w,dst_h)`、`screen_to_logical(x,y,src_w,dst_w,src_h,dst_h)`、`logical_to_screen(x,y,src_w,dst_w,src_h,dst_h)`、`logical_rect_to_screen(...)`；全中文注释 | U-G7-2、U-G7-9 |
| `crates/zhulong/src/scrollbar_overlay.rs` | 私有纯函数：`thumb_rect(bar,max_scroll,current_scroll)`、`classify_hit(bar,thumb,x,y)`、`track_page_step(bar)`、`clamp_scroll_y(v,max)`；`ScrollbarPart` 私有枚举；全中文注释 | U-G7-3 |
| `crates/zhulong/tests/qa_g7_scale_scroll.rs` | QA 自造向量：缩放三键/边界/复位/跨导航、三命中接口 + 滚轮 + 查找高亮一致性、默认 1.0 逐字节、滑块交互态/静态帧、拖动与滚轮协同 | U-G7-5 |
| `crates/zhulong/tests/qa_g7_seam.rs` | QA 自造接缝夹具：交替色 + 多种 `border-bottom` + 多档整数 `dy`，增量与全新 `Page::paint` 逐字节；脏区外不落笔；与工程师夹具参数不同 | U-G7-4、U-G7-5 |

### 2.3 本轮「读/跑但零改」文件（守门面）

`crates/zl-css/src/style.rs`（`Style::to_json` 38 键、`Display` 8 变体、字号解析零改）、`crates/zl-css/src/ua.rs`、`crates/zl-dom/**`、`crates/zl-layout/src/overflow.rs`（`SCROLLBAR_WIDTH=10`、`scrollbar()` 单测零改）、`crates/zl-paint/src/region.rs`（`paint_tree_region(_scrolled)` 签名与返回语义零改）、`crates/zl-engine/src/paint.rs`、`crates/zhulong/src/address_bar.rs`（编辑态零改）、`crates/zhulong/tests/qa_l1_scroll.rs`、`qa_indep_scroll.rs`、`qa_g2_independent.rs`、`qa_g2_incremental.rs`、`qa_m2_shell.rs`（5 处灰条断言零改）、`qa_yan_g4_overlays.rs`、`qa_yan_g5_scroll.rs`、`render_regression.rs`、`qa_l1_table_snapshot.rs`、`qa_yan_g5_attrs.rs`、`qa_m5_a10_to_json.rs`、`Cargo.lock`、`examples/*.html`、`examples/m2-table.html`、`crates/zhulong/tests/snapshots/**.png`。

---

## 3. 数据结构与接口（精确签名）

### 3.1 `Key` / `Event` 新变体（末尾追加，旧判别值零改）

```rust
/// 按键。既有 21 变体的名称、顺序零改；三个缩放键追加在末尾（D-169）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Up, Down, PageUp, PageDown, Home, End, Escape,
    Back, Forward, Left, Right, Enter, Backspace, Delete,
    Char(char), FocusAddress, Reload, HomePage, Find, Bookmark,
    History,          // 旧第 21 项，判别值不变
    ZoomIn,           // 新增第 22 项：Ctrl+=（或 Ctrl++）
    ZoomOut,          // 新增第 23 项：Ctrl+-
    ZoomReset,        // 新增第 24 项：Ctrl+0
}

/// 窗口事件。既有 5 变体零改；鼠标释放追加在末尾（D-174）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Event {
    Resize { width: u32, height: u32 },
    MouseMove { x: f32, y: f32 },
    MouseDown { x: f32, y: f32 },
    MouseWheel { delta: i32 },
    Key(Key),
    MouseUp { x: f32, y: f32 },   // 新增：WM_LBUTTONUP 纯逻辑翻译
}
```

- `Cursor` 保持 `Arrow` / `Hand` 两变体（C6）；缩放与滚动条悬停**不新增**变体。
- `Key` 的 4 处穷尽 `match` 与 1 处 `matches!` 补丁见 §3.8；`Event` 的 1 处穷尽 `match`（`run_window_loop`）补丁见 §3.9。

### 3.2 `BrowserShell` 新增字段与缩放常量

```rust
/// 缩放百分比：50..=200，步进 10，默认 100（C2）。用整数避免 f32 累加漂移。
const ZOOM_MIN_PERCENT: u16 = 50;
const ZOOM_MAX_PERCENT: u16 = 200;
const ZOOM_STEP_PERCENT: u16 = 10;
/// 滑块最小长度（逻辑像素）；短于此按轨道全长处理（细项调参列 P1）。
const THUMB_MIN_LEN: f32 = 12.0;
/// 点击轨道一次翻页的比例，与页面态 PageUp 的 0.8 同口径。
const TRACK_PAGE_RATIO: f32 = 0.8;

pub struct BrowserShell {
    // ……既有字段逐一保持原顺序、原类型、原名……
    /// 缩放百分比（默认 100 = 1.0）；跨导航保持，仅 Ctrl+0 复位（C10）。
    zoom_percent: u16,
    /// 指针当前悬停的滚动条所属容器；只在叠加层使用，不影响内核命中。
    scroll_hover: Option<zl_engine::NodeId>,
    /// 滑块拖动状态；`None` 表示未拖动。
    scroll_drag: Option<ScrollDrag>,
}
```

三个构造函数（`open` / `open_location` / `from_page`）在**原有字段列表末尾**追加三行：`zoom_percent: 100, scroll_hover: None, scroll_drag: None`；其余字段初始值逐字不变。

#### 3.2.1 `BrowserShell` 新增/改动方法精确签名

```rust
impl BrowserShell {
    /// 只读缩放因子：100%→1.0；跨导航保持（C10）。
    pub fn zoom(&self) -> f32;
    /// 是否处于默认 1.0；默认时所有新增分支必须走 HEAD 原路径。
    fn zoom_is_default(&self) -> bool;
    /// 夹取到 50..=200、写状态栏、重排逻辑视口并强制下次全量。
    fn apply_zoom(&mut self, percent: u16, text: &dyn TextEngine) -> ShellCommand;
    /// 逻辑视口尺寸：(floor(W/s), floor(content_h/s))，每轴至少 1。
    fn logical_viewport(&self) -> (u32, u32);
    /// 实际重采样比例 (src_w/dst_w, src_h/dst_h)；默认态为 (1.0, 1.0)。
    fn content_scale(&self) -> (f32, f32);
    /// 屏幕（含工具栏）坐标 → 视口逻辑坐标；默认态逐字走旧式。
    fn screen_to_logical(&self, x: f32, y: f32) -> (f32, f32);
    /// 视口逻辑矩形 → 屏幕矩形（查找高亮与滑块命中共用）。
    fn logical_rect_to_screen(&self, rect: Rect) -> Rect;
    /// 基础帧：默认态直调 `render_incremental`；缩放态走 `render_scaled_full`。
    fn base_frame(&mut self, text: &dyn TextEngine) -> Canvas;
    /// 缩放态全量离屏绘制 + 最近邻重采样 + 原生工具栏合成；不写 self.content。
    fn render_scaled_full(&mut self, text: &dyn TextEngine) -> Canvas;
    /// 鼠标释放：清拖动状态、重算悬停；返回是否需要重绘。
    pub fn mouse_up(&mut self, x: f32, y: f32) -> bool;
    /// 灰条/滑块命中：先 `scrollbar_rects`，再 `logical_rect_to_screen`，再 `classify_hit`。
    fn hit_scrollbar(&self, x: f32, y: f32) -> Option<ScrollbarHit>;
    /// 由指针位置刷新 `scroll_hover`（不影响 `Cursor`、不影响内核命中）。
    fn update_scroll_hover(&mut self);
    /// 交互态叠加滑块；无悬停且无拖动时一行不落笔。
    fn draw_scrollbar_overlay(&self, frame: &mut Canvas);
}
```

- `render_with_overlays(&mut self, text: &dyn TextEngine) -> Canvas` **签名不变**；仅顶部新增 `apply_zoom` 已处理好的分流与早退条件合取项，原查找/浮层叠加逻辑保留。
- `wheel(&mut self, delta: i32) -> bool` / `mouse_down(&mut self, x, y, text) -> bool` / `is_hand_cursor(&self, x, y) -> bool` / `set_pointer(&mut self, x, y)` / `resize(&mut self, width, height, text)` / `navigate_to(&mut self, target, text, push)` **签名全部不变**，只在缩放态分支内改变坐标/视口来源。

### 3.3 缩放纯函数（`zhulong/src/zoom.rs`，签名冻结为本轮契约）

```rust
/// 由窗口像素尺寸与缩放百分比求逻辑视口尺寸；每轴 floor 后至少 1。
pub(crate) fn logical_viewport_size(percent: u16, width: u32, content_h: u32) -> (u32, u32);

/// 最近邻重采样：目标像素 (x,y) 取源像素
///     sx = ((x + 0.5) * src_w / dst_w).floor().min(src_w - 1)
///     sy = ((y + 0.5) * src_h / dst_h).floor().min(src_h - 1)
/// 透明源像素不落笔；输出画布尺寸恒为 (dst_w, dst_h)（C9）。
pub(crate) fn resample_nearest(src: &Canvas, dst_w: usize, dst_h: usize) -> Canvas;

/// 屏幕坐标 → 逻辑坐标：x' = (x + 0.5) * src_w / dst_w；
/// y' = (y + 0.5 - TOOLBAR_HEIGHT) * src_h / dst_h（像素中心口径）。
pub(crate) fn screen_to_logical(
    x: f32, y: f32,
    src_w: usize, dst_w: usize, src_h: usize, dst_h: usize,
) -> (f32, f32);

/// 逻辑坐标 → 屏幕坐标：x = lx * dst_w / src_w；
/// y = TOOLBAR_HEIGHT + ly * dst_h / src_h。
pub(crate) fn logical_to_screen(
    lx: f32, ly: f32,
    src_w: usize, dst_w: usize, src_h: usize, dst_h: usize,
) -> (f32, f32);

/// 逻辑矩形 → 屏幕矩形（缩放态查找高亮与滑块命中共用）。
pub(crate) fn logical_rect_to_screen(
    rect: Rect,
    src_w: usize, dst_w: usize, src_h: usize, dst_h: usize,
) -> Rect;
```

- `src_w/src_h` 是离屏逻辑画布尺寸，`dst_w/dst_h` 是物理内容尺寸；**实际比例**由两者相除得到，不使用名义 `zoom()`，以吸收 `floor` 取整误差（见 §3.7）。
- 缩放态每帧新建离屏画布与结果画布，不缓存、不写 `self.content`；`resample_nearest` 为纯函数，便于 QA 直接向量化（通过行为入口间接覆盖）。

### 3.4 滚动条交互类型与几何（`zhulong/src/scrollbar_overlay.rs`）

```rust
/// 命中滚动条的哪一段。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ScrollbarPart {
    /// 滑块本体。
    Thumb,
    /// 滑块之前的轨道（点击向上翻页）。
    TrackBefore,
    /// 滑块之后的轨道（点击向下翻页）。
    TrackAfter,
}

/// 一次命中的完整信息；`bar` / `thumb` 均为**视口坐标的逻辑像素**（未加工具栏、未缩放）。
#[derive(Debug, Clone, Copy)]
pub(crate) struct ScrollbarHit {
    pub(crate) node: zl_engine::NodeId,
    pub(crate) part: ScrollbarPart,
    pub(crate) bar: Rect,
    pub(crate) thumb: Rect,
}

/// 拖动锚点：窗口坐标按下点 + 逻辑滚动基线。
#[derive(Debug, Clone, Copy)]
pub(crate) struct ScrollDrag {
    pub(crate) node: zl_engine::NodeId,
    /// 按下点相对滑块顶部的逻辑像素偏移。
    pub(crate) grab_dy: f32,
    /// 按下时该容器的滚动量。
    pub(crate) start_scroll_y: f32,
    /// 按下时的窗口 y（屏幕像素）。
    pub(crate) start_pointer_y: f32,
}

/// 滑块矩形：t = max_scroll，v = 容器视口高（= bar.height），
/// len = clamp(v * v / (v + t), THUMB_MIN_LEN, v)，
/// y = bar.y + (bar.height - len) * (current / t)（t<=0 时取 bar.y）。
pub(crate) fn thumb_rect(bar: Rect, max_scroll: f32, current_scroll: f32) -> Rect;

/// 判定**视口逻辑坐标**（已减工具栏、已缩放反算、未加 toolbar）点落在滑块 /
/// 前轨道 / 后轨道；轨道宽 10px 之外返回 None。屏幕坐标必须先经
/// `screen_to_logical()` 再调用本函数（§3.7）。
pub(crate) fn classify_hit(bar: Rect, thumb: Rect, x: f32, y: f32) -> Option<ScrollbarPart>;

/// 点击轨道翻页步长：bar.height * TRACK_PAGE_RATIO。
pub(crate) fn track_page_step(bar: Rect) -> f32;

/// 容器滚动量夹取到 [0, max_scroll]，非有限值一律回 0。
pub(crate) fn clamp_scroll_y(value: f32, max_scroll: f32) -> f32;
```

### 3.5 `Page` 新增只读几何 API（`zl-engine`，加法式）

```rust
impl Page {
    /// 只读枚举当前视口内所有滚动条占位矩形（**逻辑像素、视口坐标、未加工具栏**）。
    ///
    /// 递归口径与 `paint_fragment` 完全一致：`(dx,dy,view)` 逐层传递；
    /// `fixed` 盒的 `tdx/tdy` 归零；仅 `overflow:scroll|auto` 且存在
    /// `container_scroll` 有效 clip 的片段计入；`zl_layout::overflow::scrollbar`
    /// 的输入同样是「未滚动子片段并集 + clip」，因此与内核灰条**严格同位置同尺寸**。
    /// 本方法不绘制、不缓存、不改任何状态，既有 `paint`/`hit_test` 零影响。
    pub fn scrollbar_rects(&self, scroll: (f32, f32)) -> Vec<(NodeId, Rect)>;
}
```

递归伪码（工程师照此实现，勿另起一套）：

```text
collect(frag, dx, dy, view, inherited_clip, out):
    fixed   = frag.style.position == Fixed
    (tdx,tdy) = fixed ? (0,0) : (dx + view.0, dy + view.1)
    clip_doc = merge(inherited_clip, frag.clip)
    if frag.node 可滚 且 frag.clip 存在:
        content = union(frag.children[*].rect)        // 与 zl-paint:453-457 同源
        if let Some(bar_doc) = scrollbar(frag.clip, content):
            out.push((frag.node, bar_doc.translate(tdx, tdy)))
    own_clip = inherited_clip.map(|c| c.translate(tdx, tdy))
    scrolled = frag.node ∈ container_scroll 且片段可滚 ? offset : None
    child_view = scrolled ? (view - c) : view
    child_clip = scrolled ? clip_doc.translate(c) : clip_doc
    (child_view, child_clip) 在 fixed 时归零（与 zl-paint:439-444 同）
    child_tx = fixed ? (0,0) : (dx,dy)
    for child in paint_z 序: collect(child, child_tx, child_view, child_clip, out)
```

### 3.6 `zl-paint` 新增私有函数与唯一调用点改动（C8 授权范围）

```rust
/// 增量 region 分支专用：边框**几何**取未裁剪边框盒，`rect` 用 draw_border 同源的
/// border_rects 推导；落笔通过 ClippedSink 严格裁到 `region`，保证不写脏区外。
/// 公开 `draw_border` 的签名与函数体零改，全量路径仍调用它。
fn draw_border_region(
    canvas: &mut Canvas,
    rect: Rect,                 // 未与 region 相交的边框盒：rect ∩ own_clip
    region: Rect,               // 视口坐标脏区
    width: Edges<f32>,
    style: Edges<BorderStyle>,
    color: Edges<Color>,
);

/// 仅参数由 `&mut Canvas` 改为 `&mut dyn PixelSink`；递推起点/步长/颜色逐字保留。
/// `draw_border` 内 `dashed(canvas, ...)` 自动强转，源码与字节零变化。
fn dashed(sink: &mut dyn PixelSink, r: Rect, horizontal: bool, on: f32, off: f32, color: Color);
```

`paint_fragment` 唯一改动区块（`zl-paint/src/lib.rs:421-431`）：

```text
原：let paint_rect = intersect_rect(rect, own_clip.unwrap_or(rect));
    let paint_rect = match region { Some(r) => intersect_rect(paint_rect, r), None => paint_rect };
    if in_region && 非零 {
        背景 fill_rect(paint_rect)                       // 零改
        draw_border(canvas, paint_rect, ...)             // 零改（全量路径）
    }

改：let box_rect  = intersect_rect(rect, own_clip.unwrap_or(rect));   // 未裁盒，值同原第一行
    let paint_rect = match region { Some(r) => intersect_rect(box_rect, r), None => box_rect };
    if in_region && 非零 {
        背景 fill_rect(paint_rect)                       // 零改，仍裁到脏区
        match region {
            None => draw_border(canvas, paint_rect, ...),                 // 源码/实参/字节零改
            Some(r) => draw_border_region(canvas, box_rect, r, ...),      // 唯一新增分支
        }
    }
```

### 3.7 坐标换算公式（冻结口径，QA 可复算）

设 `W=shell.width`、`H=content_height(shell.height)`、`s=zoom()`、`(lw,lh)=logical_viewport_size(percent,W,H)`、`rx=lw as f32/W as f32`（源像素/目标像素）、`ry=lh as f32/H as f32`。

| 场景 | 默认 1.0（逐字走旧式） | 缩放态 |
| --- | --- | --- |
| 屏幕 → 逻辑（点） | `(x, y - TOOLBAR_HEIGHT)` | `((x+0.5)*rx, (y+0.5-TOOLBAR_HEIGHT)*ry)`，与 `resample_nearest` 的取样公式互逆 |
| 逻辑 → 屏幕（点） | `(x, y + TOOLBAR_HEIGHT)` | `(x/rx, TOOLBAR_HEIGHT + y/ry)` |
| 文档矩形 → 高亮矩形 | `rect.translate(-scroll.0, TOOLBAR_HEIGHT - scroll.1)` | `Rect::new(rect.x/rx, TOOLBAR_HEIGHT + (rect.y-scroll.1)/ry, rect.width/rx, rect.height/ry)`，再 `clip_to` 内容区 |
| 滚轮步长 | `delta as f32`（零改） | `delta as f32 / s`（PRD C4 默认，见 §12 遗留登记） |
| 拖动位移 | 不涉及 | `dy_logical = (y_now - y_start) / ry` |

- `rx/ry` 用**实际离屏/物理尺寸比**，因此 `s=1.2` 时 `lw=floor(800/1.2)=666`、`rx=666/800`，反算与重采样完全互逆到 1 物理像素内。
- 工具栏按钮、地址栏、查找框、历史浮层是**原生像素 UI，不参与缩放**；只有内容区与内容区内的叠加层走上述换算。
- `hit_test` / `link_at` / `scrollable_container_at` 的内核签名零改；「缩放命中一致性」由**外壳在调用前统一反算**实现，QA 用组合向量验证，不要求内核感知缩放。

### 3.8 `Key` 穷尽匹配点逐条补丁（机械核对表）

| 位置 | 改前 | 改后 |
| --- | --- | --- |
| `zhulong/src/lib.rs:842` | `matches!(key, Key::Find \| Key::Bookmark \| Key::History)` | `matches!(key, Key::Find \| Key::Bookmark \| Key::History \| Key::ZoomIn \| Key::ZoomOut \| Key::ZoomReset)`，注释「全局三键」→「全局六键」 |
| `global_key():948-979` | 三臂 + `_ => None` | 在 `_` 之前插入三臂，各自调用 `apply_zoom(...)` 返回 `ShellCommand::Repaint`；`_` 保持 |
| 编辑态 `:889-890` | `Key::Find \| Bookmark \| History => None` | 追加 `\| ZoomIn \| ZoomOut \| ZoomReset`，注释改「已拦截六键」 |
| 页面态 `:941-942` | 同上 | 同上 |
| 查找态 `:1051-1052` | 同上 | 同上 |
| 浮层态 `:1111-1112` | 同上 | 同上 |

`overlay_key():1066` 的内层 `step` 匹配有 `_` 兜底，不触及；`win32.rs:720` 的 `match key` 处理 `Option<Key>` 有 `None` 臂，不触及。

### 3.9 类图（Mermaid）

```mermaid
classDiagram
    class BrowserShell {
        -page: Page
        -width: u32
        -height: u32
        -scroll: (f32, f32)
        -status: Option~String~
        -content: Option~Canvas~
        -zoom_percent: u16
        -scroll_hover: Option~NodeId~
        -scroll_drag: Option~ScrollDrag~
        +zoom() f32
        +zoom_is_default() bool
        +key(Key, TextEngine) ShellCommand
        +wheel(i32) bool
        +set_pointer(f32, f32)
        +mouse_down(f32, f32, TextEngine) bool
        +mouse_up(f32, f32) bool
        +render() Canvas
        +render_incremental(TextEngine) Canvas
        +render_with_overlays(TextEngine) Canvas
        -apply_zoom(u16, TextEngine) ShellCommand
        -logical_viewport() (u32, u32)
        -render_scaled_full(TextEngine) Canvas
        -hit_scrollbar(f32, f32) Option~ScrollbarHit~
        -draw_scrollbar_overlay(Canvas)
    }
    class Page {
        +paint(Canvas, (f32,f32), TextEngine, Color)
        +repaint_region(Canvas, (f32,f32), TextEngine, Color, Rect) Rect
        +set_scroll(Canvas, (f32,f32), (f32,f32), TextEngine, Color) Rect
        +relayout_dirty(TextEngine) Rect
        +set_viewport(Viewport, TextEngine)
        +link_at(f32, f32, (f32,f32)) Option~String~
        +hit_test(f32, f32, (f32,f32)) Option~Hit~
        +scrollable_container_at(f32, f32, (f32,f32)) Option~NodeId~
        +container_scroll(NodeId) (f32,f32)
        +set_container_scroll(NodeId, (f32,f32)) bool
        +scroll_range(NodeId) ((f32,f32),(f32,f32))
        +scrollbar_rects((f32,f32)) Vec~(NodeId, Rect)~
    }
    class Key {
        <<enumeration>>
        History
        ZoomIn
        ZoomOut
        ZoomReset
    }
    class Event {
        <<enumeration>>
        Resize
        MouseMove
        MouseDown
        MouseWheel
        Key
        MouseUp
    }
    class ScrollDrag {
        -node: NodeId
        -grab_dy: f32
        -start_scroll_y: f32
        -start_pointer_y: f32
    }
    class ScrollbarHit {
        -node: NodeId
        -part: ScrollbarPart
        -bar: Rect
        -thumb: Rect
    }
    class ZoomMath {
        <<module: zhulong/src/zoom.rs>>
        +logical_viewport_size(u16,u32,u32) (u32,u32)
        +resample_nearest(Canvas,usize,usize) Canvas
        +screen_to_logical(f32,f32,usize,usize,usize,usize) (f32,f32)
        +logical_rect_to_screen(Rect,usize,usize,usize,usize) Rect
    }
    class ThumbMath {
        <<module: zhulong/src/scrollbar_overlay.rs>>
        +thumb_rect(Rect,f32,f32) Rect
        +classify_hit(Rect,Rect,f32,f32) Option~ScrollbarPart~
        +track_page_step(Rect) f32
    }
    class PaintApi {
        <<module: zl-paint>>
        +draw_border(Canvas,Rect,Edges,Edges,Edges)
        -draw_border_region(Canvas,Rect,Rect,Edges,Edges,Edges)
        -paint_fragment(..,Option~Rect~,..)
    }
    BrowserShell --> Page : 只读几何/滚动/绘制
    BrowserShell o-- ScrollDrag : 拖动中持有
    BrowserShell ..> ScrollbarHit : 命中时生成
    BrowserShell ..> ZoomMath : 反算与重采样
    BrowserShell ..> ThumbMath : 滑块几何与命中
    BrowserShell ..> Event : run_window_loop 分派
    BrowserShell ..> Key : global_key 拦截
    Page ..> PaintApi : paint / repaint_region
    PaintApi ..> PaintApi : region=Some 才走 draw_border_region
```

---

## 4. 程序调用流程（Mermaid）

### 4.1 缩放键 → 缩放帧

```mermaid
sequenceDiagram
    participant W as win32 window_proc
    participant L as run_window_loop
    participant S as BrowserShell
    participant P as Page
    participant Z as zoom.rs
    participant C as Canvas

    W->>L: Event::Key(ZoomIn/ZoomOut/ZoomReset)
    L->>S: key(key, text)
    S->>S: matches! 六键优先 → global_key()
    S->>S: apply_zoom(percent)：夹取 50..200、写状态栏“缩放 N%”
    S->>P: set_viewport(logical_viewport(), text)（每次缩放都重设；100% 时即物理视口）
    S->>S: bump_paint_generation()、content=None、scroll=clamp(scroll)
    S-->>L: ShellCommand::Repaint
    L->>S: render_with_overlays(text)
    alt zoom_percent == 100（默认，逐字节原路径）
        S->>S: render_incremental(text)（函数体零改）
    else 缩放态
        S->>P: paint(offscreen(lw,lh), scroll, text, BACKGROUND)
        S->>Z: resample_nearest(&offscreen, W, H)
        Z-->>S: 物理尺寸画布
        S->>S: compose_frame(物理画布, 工具栏原生像素)
    end
    S->>S: 查找高亮经 logical_rect_to_screen 换算；交互态叠加滑块
    S-->>L: Canvas → window.present()
```

### 4.2 滑块按下 → 拖动 → 释放

```mermaid
sequenceDiagram
    participant W as win32 window_proc
    participant L as run_window_loop
    participant S as BrowserShell
    participant P as Page
    participant T as scrollbar_overlay.rs

    W->>L: Event::MouseDown{x,y}
    L->>S: mouse_down(x,y,text)
    S->>P: scrollbar_rects(scroll) → 视口逻辑灰条矩形
    S->>S: 屏幕点经 screen_to_logical 反算；classify_hit(bar, thumb, lx, ly)
    alt 命中滑块
        S->>T: thumb_rect(bar,max,current) 求 grab_dy
        S->>S: scroll_drag = Some(ScrollDrag{..})，不进 link_at
    else 命中轨道
        S->>P: set_container_scroll(node, ±track_page_step)
    else 未命中滚动条
        S->>P: link_at(反算后的逻辑坐标, scroll)（原路径）
    end
    W->>L: Event::MouseMove{x,y}
    L->>S: set_pointer(x,y) → 更新 scroll_hover
    alt 拖动中
        S->>S: dy_logical = (y - start_pointer_y) / ry
        S->>P: set_container_scroll(node, (x, clamp(start + dy*max/travel)))
        L->>S: render_with_overlays(text)（拖动帧必须重绘）
    else 未拖动
        L->>L: 仅更新 Cursor（保持 Arrow/Hand），continue
    end
    W->>L: Event::MouseUp{x,y}
    L->>S: mouse_up(x,y) → scroll_drag=None，重算 hover
    S-->>L: bool（本次是否需重绘）
```

### 4.3 整数滚动接缝：增量 vs 全量

```mermaid
sequenceDiagram
    participant S as BrowserShell
    participant P as Page
    participant R as zl-paint::region
    participant F as paint_fragment
    participant B as draw_border / draw_border_region
    participant C as Canvas

    Note over S,P: 全量 oracle
    S->>P: paint(canvas_full, scroll, text, BG)
    P->>F: region = None
    F->>F: box_rect = rect ∩ own_clip；paint_rect = box_rect
    F->>B: draw_border(canvas, paint_rect, ...)（原函数体）
    Note over S,P: 增量 region 分支
    S->>P: repaint_region(canvas, scroll, text, BG, region)
    P->>R: paint_tree_region_scrolled(..., viewport_region)
    R->>F: region = Some(viewport_region)
    F->>F: box_rect = rect ∩ own_clip（未裁盒）
    F->>F: paint_rect = box_rect ∩ region（背景与相交判定仍用）
    F->>B: draw_border_region(canvas, box_rect, region, ...)
    B->>B: border_rects(box_rect) 求四边；ClippedSink 裁到 region
    B->>C: fill_rect / dashed 落笔（脏区外零写入）
    Note over C: 两种路径在 region 覆盖处逐字节相等；region=None 帧字节零变化
```

---

## 5. 决策编号清单（D-168 ～ D-184）

| 编号 | 决策 | 取舍理由 |
| --- | --- | --- |
| **D-168** | 缩放走**外壳层**：逻辑视口重排 + 离屏画布最近邻重采样 + 进入内核前坐标反算；内核字号/CSS 计算/布局/命中/脏区算法零改 | 主理人 C1 已批准位图方案；全仓无缩放因子，内核级真缩放需贯穿 em/rem/字形，风险与回归面积过大（U-G7-10 留 P2）；默认 1.0 才有逐字节零变化的可证路径 |
| **D-169** | 范围 0.5–2.0、步进 0.1、`Ctrl+0` 复位 1.0、越界夹取；状态存整数 `zoom_percent:u16`，状态栏显示 `缩放 N%`；跨导航保持 | C2/C3/C10 落地；整数百分比避免 `1.0+0.1*n` 的 f32 漂移，QA 可精确断言 50/…/200；默认态 `status` 仍为原值，PNG 不受影响 |
| **D-170** | 缩放态**一律全量重绘**：逻辑视口离屏 `Page::paint` + `resample_nearest` + `compose_frame`；不写 `content`、不跑增量、不换算脏区；`render_incremental()` 函数体零改且缩放态不调用 | 脏区基于文档坐标，缩放后再引入第二套比例换算会放大「看到≠点到」和越界写入风险；全量与 oracle 同源，判据简单；窗口循环两处 `render_with_overlays` 调用点保持（G4 断言） |
| **D-171** | 统一反算口径：`screen_to_logical()` 用**实际** `src/dst` 比例与像素中心 `(p+0.5)`；覆盖 `link_at` / `is_hand_cursor` / `scrollable_container_at` / 滚轮分派 / 查找高亮 / 滑块命中；滚轮步长按 C4 默认除以 `s` | 名义 `zoom()` 与 `floor` 后的逻辑视口存在偏差，必须用实际比例才能「看到与点到一致」；像素中心与最近邻采样公式互逆；三命中接口若漏一处即一票否决，故列统一入口（U-G7-9） |
| **D-172** | CLI / PNG / 快照路径不感知缩放：`render()` / `shell_canvas()` / `Page::snapshot()` / `Page::paint()` 零改；`zoom` 只存在 `BrowserShell` | 11 张 PNG 全部走全量内核路径；只要这些入口不读 `zoom_percent`，字节恒等（§6.1） |
| **D-173** | 内核灰条占位与 `overflow::scrollbar` **一行不改**；滑块只在 `render_with_overlays` 交互叠加层绘制；无悬停且无拖动时该函数与 `render_incremental` 逐字节相等、统计相等 | C5 强制零变化；`qa_l1_scroll:89` 若内核静止画滑块必落 y=10 而失败，改内核即必改 PNG + 5 断言；叠加入口是窗口循环唯一入口，正好承载交互态（D-69 延续） |
| **D-174** | `Event::MouseUp` 末尾追加 + `WM_LBUTTONUP` 纯逻辑 arm；外壳拖动状态机（按下/拖动/释放/轨道翻页），复用 `set_container_scroll`；命中优先滑块/轨道于链接 | 没有 MouseUp 无法可靠结束拖动；win32 只在既有 unsafe 块内 `push_back` 事件，不新增安全注释；优先级保证拖滑块不会误触链接，未命中滚动条时链接结果与 HEAD 完全一致 |
| **D-175** | 滑块/轨道几何由 `Page::scrollbar_rects` 与 `thumb_rect` 计算；命中用同一份矩形；`Cursor` 保持 `Arrow`（C6），光标反馈列 P1；水平条列 P1 | 绘制和命中同源是「点到即所见」的必要条件；`zhulong` 不直接依赖 `zl-layout`，故几何由内核只读 API 提供；新增 `Cursor` 变体会牵动公开枚举与既有断言，C6 已否决 |
| **D-176** | 接缝根因确认为：`paint_fragment` 先裁 rect 再 `draw_border`、`border_rects` 以裁后矩形 `inner.bottom()` 重算下边框；沿用 D-143 §6.3「判据与修法解耦」 | 主理人 C8 已书面解禁绘制层增量分支，允许把 D-148 时期因 G5 放弃的绘制层修法重新纳入；根因在绘制而非脏区算术，改守卫无法覆盖整数绝对量场景 |
| **D-177** | 新增私有 `draw_border_region`：**未裁盒算边框几何** + `ClippedSink` 裁落笔；`dashed` 改 `&mut dyn PixelSink` 保持相位；`draw_border` 签名与函数体逐字不动；背景仍按 `paint_rect` 裁 | 位置与落笔分离是唯一同时满足「增量=全量逐字节」和「脏区外零写入」的结构；公开 API 零改保护冻结锚点；虚线在完整边上递推避免相位漂移（§3.6） |
| **D-178** | 全量路径 `region=None` 输入/输出逐字不变：调用点实参仍是 `paint_rect`（此时恒等于 `box_rect`），`draw_border` 源码零改；11 PNG 与 10 页计算样式 oracle 空 diff | C8 解禁范围严格限定增量分支；用「同一实参 + 同一函数体」构造字节等价，而非依赖 QA 容差；PNG 走 `region=None`，零变化由构造保证 |
| **D-179** | QA 向量落独立 `qa_g7_scale_scroll.rs` / `qa_g7_seam.rs`，参数异于工程师夹具，纯 `rgba8()` 断言、不落盘、不新增 PNG；工程师自测不代替 QA | 与 D-166 同纪律；自造对抗向量能发现「命中漏一处」「边条相位错」等实现自测盲区 |
| **D-180** | G5 护栏解禁登记：仅 `zl-paint/src/lib.rs` 的 `region=Some` 分支可改绘制层；接缝兜底 U-G7-12（整数也退全量）**不默认启用** | 护栏变更必须有书面边界与 QA 判据（§7）；兜底会牺牲 M4 快路径，只有 QA 证明逐字节不可达时才另请裁定 |
| **D-181** | 三键契约细化：`global_key` 最高优先；四处穷尽臂补不可达 `None`；win32 `WM_CHAR` 在 Ctrl 下吞 `=+-0`，不新增 unsafe / `// SAFETY:` | 编辑/查找/浮层态必须能缩放且不能插入字符；穷尽臂不 panic 是既有纪律（「① 已拦截 N 键」范式）；吞字符放在平台层最贴近输入源，且不影响非 Ctrl 输入 |
| **D-182** | 新增只读 `Page::scrollbar_rects(scroll)`，递归复用绘制层同源换算；既有 `Page` 方法签名与灰条绘制零改 | 外壳无 `zl-layout` 依赖，不能自行调 `overflow::scrollbar`；把几何放在内核可保证滚动条与灰条严格重合；加法式 API 不触碰冻结清单 |
| **D-183** | 冻结清单逐项零 diff（§8）；红线 157/25/14 与 2516/0/6 只增不减；窗口循环源码断言保持 2/0 | 前几组基线是硬约束，任何「顺手优化」都会使回归面积失控；机械核对表让工程师与 QA 使用同一锚点 |
| **D-184** | 任务分解 T01～T05 与阶段门（§10）；任一阶段 11 PNG 有字节变化立即停并上报，不静默更新基线；C4/C6 等细项按 §12 留痕 | 分模块推进、每阶段有 PNG 检查点，可把风险定位到单次提交；「宁可停、不改基线」是项目纪律 |

---

## 6. 基线保护逐环节论证

### 6.1 为什么 11 张 PNG 逐字节零变化

| 环节 | 事实 | 保护机制 |
| --- | --- | --- |
| PNG 入口 | `render_regression.rs:47-57` 对 10 页执行 `Page::snapshot()` → `to_png()`；`qa_l1_table_snapshot.rs:31` 对 `m2-table` 同样走 `Page::snapshot()` | `Page::snapshot` → `Page::paint` → `paint::paint_styled_with_scroll` → `paint_tree` → `paint_fragment(region=None)`；本轮 `region=None` 分支调用点实参、被调函数源码均零改 |
| 缩放 | `render()` / `shell_canvas()` / `Page::paint()` 不读 `zoom_percent`；QA/CLI 构造的 shell 默认 `zoom_percent=100` | 即使调用 `render()` 也不会缩放；PNG 测试根本不经过 `render_with_overlays`（D-172） |
| 滑块 | 滑块只在 `render_with_overlays` 的交互条件分支绘制；QA/PNG 路径不触发悬停/拖动，且默认 `scroll_hover=None`、`scroll_drag=None` | 内核 `paint_fragment` 中滚动条占位分支（`:448-467`）逐字不动；灰条颜色 `rgb8(222,222,222)`、`SCROLLBAR_WIDTH=10` 不变 |
| 接缝 | `paint_fragment` 的改动仅在 `region=Some` 时生效；全量 `region=None` 仍调用未改动的 `draw_border` | `box_rect` 与原第一行 `paint_rect` 数值恒等；`None` 分支实参仍写 `paint_rect`；`dashed` 参数强转后仍调用同一 `PixelSink::fill_rect`（D-178） |
| 计算样式 | `zl-css` / `zl-dom` / `zl-layout` 的解析、继承、`to_json` 38 键、`Display` 8 变体零改；新增 `Page::scrollbar_rects` 只读 | 10 页 `styles.json` oracle（HEAD `36fff6f` 导出）逐节点逐字段对照零差异；UA 规则数零改 |

**结论**：11 PNG 零变化不是「跑一遍看没变」，而是由入口隔离 + 分支隔离 + 实参恒等三条构造性保证，QA 再以 SHA256 清单做机械复核。

### 6.2 为什么 5 处滚动条断言仍绿

| 断言 | 路径 | 保护机制 |
| --- | --- | --- |
| `qa_l1_scroll.rs:89`（滚动后 `(95,10)` 纯 222 灰） | 内核 `Page::paint` | 灰条矩形按**未滚动内容**算、固定 clip 右缘 x=90..100；新 API 只读不改几何；滑块不进入内核 |
| `qa_indep_scroll.rs:101-102`（`(75,10)` 滚动前后同灰） | 内核 `Page::paint` | 同上；`set_scroll` / `clamp_scroll` 零改 |
| `qa_g2_independent.rs:513,515`（全量与增量同点为 `GRAY_BAR`） | `shell.render_incremental()` | 函数体零改；`scrollbar` 填充在 `region` 分支亦零改；滑块只在 `render_with_overlays` |
| `qa_g2_incremental.rs:275`（增量灰条仍 222） | `shell.render_incremental()` | 同上 |
| `qa_m2_shell.rs:341`（40px 容器 `(35,10)` 近灰） | 内核 `Page::paint` | `overflow::scrollbar` 与 `zl-paint` 零改 |

补充论证：

1. **内核静止帧不含滑块**：`draw_scrollbar_overlay` 只由 `render_with_overlays` 在交互条件下调用，且是新帧上的落笔，不写 `self.content`，所以 `render_incremental` 的持久画布与返回帧都不含滑块。
2. **新 `Page::scrollbar_rects` 不改状态**：不写 `layout` / `styled` / `container_scroll`，不可触发重排或脏区。
3. **新增 `Key`/`Event` 变体不影响旧输入**：旧键仍映射到旧变体；旧事件仍产生旧分支；编辑态对旧字符的插入逻辑零改。
4. **status 默认原值**：`zoom_percent=100` 且未按缩放键时 `self.status` 不被写入，地址栏文案与 PNG 完全一致。

### 6.3 冻结锚点与红线

- `Key` 旧 21 变体、`Event` 旧 5 变体、`Cursor` 2 变体、`Display` 8 变体、`Style::to_json` 38 键及键序、`TimelineKind` 11 变体、`LayoutDependency` 3 字段：全部零漂移，只允许末尾追加 `Key` 3 项与 `Event` 1 项。
- `Cargo.lock` `source =` 仍 157 行、diff 0；核心 crate 根部 `#![forbid(unsafe_code)]` 不变；`// SAFETY:` win32 25 / schannel 14（宽松词频 29/19 不增）；新 win32 注释不出现 `unsafe` / `SAFETY` 字样。
- `qa_yan_g4_overlays.rs:31-40`：`run_window_loop` 中 `render_with_overlays` 仍恰好 2 次、`render_incremental` 仍 0 次；新增 `MouseUp` 分支不得引入新的 present 调用。
- `qa_yan_g4_overlays.rs:42-50`：默认 shell（无查找/无浮层/无悬停/无拖动）两入口逐字节且统计相等。
- `region_repaint_never_writes_outside_window` / `m4_incremental.rs` / `qa_g2_*` / `qa_yan_g5_scroll` 全绿；若出现新增失败，按 §10 阶段门停机上报，禁止改断言消化。

---

## 7. 护栏变更登记（C8 书面解禁）

| 项 | 内容 |
| --- | --- |
| 原承诺 | G5「绘制层零 diff」（`docs/25-render-gaps-design.md` §6/§9：`draw_border` / `paint_fragment` / `paint_tree_region(_scrolled)` 一行不改） |
| 解禁依据 | 主理人裁定 C8 + D-143 §6.3「判据不绑定具体手段，更小的绘制层修法可替换」 |
| **允许改动范围** | 仅 `crates/zl-paint/src/lib.rs`：① `paint_fragment` 的 `region=Some` 分支调用点；② 新增私有 `draw_border_region`；③ 私有 `dashed` 的 sink 参数类型；④ 相应中文注释与模块内单测 |
| **禁止改动范围** | `draw_border` 签名与函数体、`border_rects`、`intersect_rect`、`ClippedSink`、滚动条占位绘制、`paint_children`、`paint_z`、`paint_tree`、`paint_tree_scrolled`、`paint_tree_region(_scrolled)`、所有 `region=None` 路径、`zl-engine` 既有绘制方法 |
| 判据一 | QA 交替色夹具在**所有整数 `dy` 档位**下，`set_scroll` 后画布与全新 `Page::paint` 的 `rgba8()` **逐字节相等**；首差 `(0,89)` 类差异消失 |
| 判据二 | `region_repaint_never_writes_outside_window` 仍绿（脏区外零写入）；M4 既有「增量=全量」测试全绿 |
| 判据三 | 全量路径逐字节不变：11 张 PNG SHA256 前后 diff 空；10 页计算样式 oracle 一致；`render_regression` 1/1 通过；未设 `UPDATE_SNAPSHOTS` |
| 判据四 | 零新依赖（157 行）、unsafe 25/14 不增、既有公开签名零删改、中文纪律 |
| 兜底 | U-G7-12（整数滚动也退全量）**不默认启用**；只有 QA 证明逐字节判据不可达时，另请主理人裁定取舍 M4 快路径 |

---

## 8. 冻结清单（逐项零 diff API 与锚点）

1. **内核绘制 API**：`Page::paint` / `repaint_region` / `set_scroll` / `relayout_dirty` / `set_viewport` / `snapshot` / `canvas_background` / `clamp_scroll` / `content_size` / `dom` / `dom_mut` / `styles` / `layout` / `viewport` / `title` / `reload_stylesheets` / `container_scroll` / `container_scroll_entries` / `set_container_scroll` / `scroll_range` / `hit_test` / `link_at` / `scrollable_container_at` 的签名与行为零改（仅**新增** `scrollbar_rects`）。
2. **绘制层公开 API**：`draw_border` / `paint_tree` / `paint_tree_scrolled` / `paint_tree_region` / `paint_tree_region_scrolled` / `paint_z` / `Canvas::{new,fill,get,blit_canvas,scroll_by,rgba8,bgra8,to_png,save_png}` 签名零改；`draw_border` **函数体也逐字零改**。
3. **外壳既有入口**：`render()` / `render_incremental()` / `render_with_overlays()` / `compose_frame()` / `compose_toolbar()` / `shell_canvas()` / `viewport()` / `BrowserShell::{open,open_location,from_page,page,path,navigate,navigate_to,go_back,go_forward,reload,home,paint_stats,find_state,bookmarks,history_entries,history_index,title}` 签名零改；`render_incremental()` 函数体零改。
4. **窗口循环源码断言**：`run_window_loop` 中 `render_with_overlays` 恰好 2 次、`render_incremental` 0 次（保持 `qa_yan_g4_overlays.rs` 机械断言）。
5. **契约枚举**：`Key` 旧 21 变体、`Event` 旧 5 变体、`Cursor` 旧 2 变体、`Display` 8 变体、`BorderStyle` / `Overflow` / `Position` 零变体；`Key`/`Event` 只允许末尾追加。
6. **序列化与 UA/DOM**：`Style::to_json` 仍 38 键且键序不变；`zl-css/src/ua.rs:7-36` 规则零改；`zl-dom` 全部零改；`title_of` / `location_display_path` 零改。
7. **测试断言**：既有断言不删、不改弱、不放宽容差；5 处滚动条灰条断言、overlay 2/0 与逐字节断言、红线四项全绿；无历史断言需要更正（本轮无 X 类冲突）。
8. **PNG 基线**：10 页 + `layout_l1/m2-table.png` 共 11 张逐字节零变化；不使用 `UPDATE_SNAPSHOTS=1`。
9. **红线**：`Cargo.lock` diff 0 且 `source =` 157 行；unsafe 白名单 win32 25 / schannel 14；核心 crate `forbid(unsafe_code)`；冻结类型锚点（`TimelineKind` 11 / `LayoutDependency` 3 / `SCHEMA.md`）零 diff。
10. **范围**：M9 / 代理 / 多窗口 / X11 / 脚本链路 / M7 / M8 / R31 / CSS 表格剩余项 / grid 增强零夹带；真缩放（U-G7-10）、水平滚动条（U-G7-11）、双线性重采样、`Cursor` 新变体均列 P1/P2，本轮不实现。

---

## 9. QA 移交判据（自造向量清单）

> 工程师不得代写 QA 向量；以下由 QA 在 `qa_g7_scale_scroll.rs` / `qa_g7_seam.rs` 独立实现，逐条可测，`ROUTE: NoOne` 才结项。所有新增测试名、注释、失败信息全中文；不落盘、不新增 PNG。

### 9.1 缩放命中一致性（U-G7-2、U-G7-9）

| 向量 | 断言要点 |
| --- | --- |
| 三键 × 三上下文 | 地址栏编辑态 / 查找态 / 浮层态下 `ZoomIn`/`ZoomOut`/`ZoomReset` 均返回 `ShellCommand::Repaint`；编辑器文本与插入符不变；不产生 `Key::Char` 插入 |
| 命中三接口 | 在 `s ∈ {0.5, 0.8, 1.2, 1.5, 2.0}` 下，用 QA 自造 HTML（链接矩形 + 可滚容器 + 普通文本），屏幕点 `P` 经 `(P+0.5)*rx` 反算后：`link_at` 命中同一 `<a>`；`hit_test` 节点一致；`scrollable_container_at` 返回同一 `NodeId`。与显示像素的对应误差 ≤1 物理像素 |
| 滚轮分派 | 指针位于缩放后的容器灰条外的容器内容上，`wheel(±120)` 只改该容器 `container_scroll`；指针位于容器外则改页面滚动；两种情况下都不误判 |
| 查找高亮 | 查找命中的屏幕矩形与内容区实际高亮像素一致：取高亮矩形中心点反算后 `hit_test` 仍落在同一文本节点；缩放态高亮不越内容区 |
| 地址栏/工具栏 | 缩放态地址栏与按钮几何、文字位置逐像素不变（原生 UI 不缩放） |

### 9.2 缩放边界、复位、跨导航与默认态（U-G7-1、C2、C10）

- 从 100% 连续 `ZoomIn` 12 次：序列 `110…200,200,…`，钳在 200；连续 `ZoomOut` 20 次钳在 50；`ZoomReset` 回 100，`zoom()==1.0`、状态含 `缩放 100%`。
- 状态栏文案包含 `缩放 ` 与整数百分号；中文断言。
- 导航 / 后退 / 前进 / 刷新后 `zoom()` 与缩放前一致；缩放态下新页面按逻辑视口加载，不出现旧视口残留。
- 缩放态 `resize()` 后按新窗口尺寸重算逻辑视口；回 1.0 后一次全量重建，帧与同状态新建 shell 的 `render_incremental` 逐字节相等。
- **默认 1.0 逐字节**：两台相同 shell，一台从未触发缩放、一台经历 `100→150→100`，回 100 后 `render()` / `render_incremental()` / `render_with_overlays()` 三者 `rgba8()` 与 `paint_stats()` 逐字节/逐字段相等；11 PNG SHA256 diff 空。

### 9.3 滑块交互态与静态帧（U-G7-3、C5）

| 向量 | 断言要点 |
| --- | --- |
| 静态零变化 | 无悬停、无拖动时：`render_with_overlays` 与 `render_incremental` 逐字节相等且统计相等；内核 `Page::paint` 的 `(bar_x, y)` 采样点仍为 `rgb(222,222,222)` 纯灰条（无滑块色） |
| 悬停显示 | `set_pointer` 到灰条内部后，`render_with_overlays` 与该点之外的像素产生差异；差异**只在**灰条矩形内；`render_incremental` 同点仍为纯灰 |
| 拖动 | 按下滑块→移动到轨道下方→释放：`container_scroll` 单调增加且被 `[0,max]` 夹取；滑块矩形随滚动量移动到新位置；释放后再移动指针不再改变滚动量 |
| 轨道翻页 | 点击滑块上方/下方轨道：滚动量变化约 `bar.height*0.8`（受 max 夹取），方向正确 |
| 命中优先级 | 指针在灰条矩形内且下方有链接：按下只进入拖动/翻页，不导航；指针移出灰条后同一链接仍可正常点击 |
| 与滚轮协同 | 拖动释放后再滚轮，容器/页面分派与未拖动前一致；既有 `qa_l1_scroll` / `qa_indep_scroll` / `wheel_container` 全绿 |
| 光标 | 悬停滑块仍为 `Cursor::Arrow`（C6）；无 `Cursor` 新变体 |

### 9.4 整数接缝（U-G7-4）

- QA 自造夹具与工程师不同：例如 240×100 / 6 段 / 31px / 交替 `border-bottom:1px solid <alternating>` + `border-top`/四边框混合组；逐档 `dy ∈ {1,3,7,11,20,23,31}`。
- 每档以 `set_scroll(&mut canvas, (0,dy), (0,0), …)` 走增量，与全新 `Page::paint(scroll=(0,dy))` 的 `rgba8()` **逐字节相等**；打印首差坐标与颜色。
- 同夹具用 `Page::repaint_region` 指定窄脏区：脏区外像素与 repaint 前**逐字节相同**（不越界写入）。
- 全量 oracle 与 HEAD 导出字节一致：`region=None` 时 `draw_border` 输出零变化。
- `region_repaint_matches_full_repaint`、`region_repaint_never_writes_outside_window`、`qa_yan_g5_scroll` 全部既有测试、`m4_incremental.rs` 全部既有测试全绿。

### 9.5 红线与守门命令

```bash
cargo test --workspace --offline                         # ≥2516 通过 / 0 失败 / 6 忽略，忽略项不增
cargo test -p zhulong --test render_regression --test qa_l1_table_snapshot --offline
cargo test -p zhulong --test qa_l1_redline --offline
cargo test -p zhulong --test qa_yan_g4_overlays --offline
cargo test -p zhulong --test qa_g7_scale_scroll --test qa_g7_seam --offline
diff qa_yan_g6_r2_png_after.sha256 <(新清单)             # 期望 diff 空
git diff -- Cargo.lock                                  # 期望 0
# 机械核对：Key/Event 追加位置、穷尽臂、win32 安全注释计数、run_window_loop 2/0
grep -n "matches!(.*Key::Find\|Key::Find | Key::Bookmark" crates/zhulong/src/lib.rs
grep -c "// SAFETY:" crates/zl-platform/src/win32.rs
grep -n "render_with_overlays\|render_incremental" crates/zhulong/src/lib.rs
```

- **计算样式 oracle**：沿用 HEAD `36fff6f` 对 10 页导出的 `styles.json`，逐节点逐字段对照，不重新生成、不覆盖真值（承接 D-166 纪律）。

---

## 10. 任务分解（按依赖顺序，T01～T05）

> 本仓库为既有 workspace，无新 crate/配置文件/入口文件；按 `docs/25` T01 先例，「基础设施任务」由**平台契约 + 外壳公共入口**承担。每个任务均带 PNG 检查点；任一阶段出现 11 PNG 字节变化立即停机上报（D-184）。

### T01 — 契约层与缩放状态（P0，无依赖）

- **源文件**：`crates/zl-platform/src/lib.rs`（`Key` +3、`Event` +1）、`crates/zl-platform/src/win32.rs`（4 常量 + 4 纯逻辑 arm + `WM_CHAR` 吞字）、`crates/zhulong/src/lib.rs`（模块声明、`BrowserShell` 三字段与三构造初始化、`zoom()` / `zoom_is_default()` / `apply_zoom()`、`key` 六键 `matches!`、`global_key` 三臂、四穷尽臂、`resize`/`navigate_to` 逻辑视口分支）、`crates/zhulong/src/address_bar.rs`（只读复核编辑态零改）。
- **自检点**：`Key` 24 / `Event` 6 且旧变体逐项相同；三键在编辑/查找/浮层/页面四态均 `Repaint` 且文本不变；边界 50/200 夹取、`Ctrl+0` 回 100；`// SAFETY:` win32 仍 25；`cargo test -p zl-platform -p zhulong --offline` 全绿；`run_window_loop` 尚未新增分支时 2/0 断言仍绿。
- **PNG 检查点**：`render_regression` + `qa_l1_table_snapshot` 零变化（缩放状态尚未接入渲染）。

### T02 — 缩放渲染与命中反算（P0，依赖 T01）

- **源文件**：`crates/zhulong/src/zoom.rs`（新建）、`crates/zhulong/src/lib.rs`（`logical_viewport()` / `content_scale()` / `screen_to_logical()` / `logical_rect_to_screen()` / `render_scaled_full()`；`base_frame` 分流；`wheel`/`mouse_down`/`is_hand_cursor` 反算；查找高亮矩形换算）、`crates/zhulong/tests/qa_yan_g4_overlays.rs`（只读守门）。
- **自检点**：`s=1.0` 时三条渲染入口与统计逐字节相等；`s∈{0.5,1.2,2.0}` 下 `resample_nearest` 输出尺寸与采样公式一致、无透明洞；三命中接口 + 滚轮 + 查找高亮 QA 向量通过；缩放态 `full_paints` 递增、`region_paints` 不动；`render()` 源码零 diff。
- **PNG 检查点**：11 PNG SHA256 空 diff；`qa_yan_g4_overlays` 2/0 与逐字节断言全绿；未设 `UPDATE_SNAPSHOTS`。

### T03 — 滚动条几何、叠加与拖动（P0，依赖 T01；与 T04 可并行，合并 `zhulong/src/lib.rs` 时以 T02 为先）

- **源文件**：`crates/zl-engine/src/lib.rs`（新增只读 `scrollbar_rects` + 私有递归）、`crates/zhulong/src/scrollbar_overlay.rs`（新建）、`crates/zhulong/src/lib.rs`（`ScrollDrag`/`ScrollbarHit` 字段使用、`set_pointer` 悬停、`mouse_down`/`mouse_up`、拖动换算、`run_window_loop` 的 `MouseUp` 与拖动重绘分支、`draw_scrollbar_overlay`、`render_with_overlays` 早退条件与叠加层）、`crates/zl-layout/src/overflow.rs`（只读复核零改）。
- **自检点**：灰条 `(95,10)` / `(75,10)` / `(35,10)` 等 5 处断言全绿；无悬停时 `render_with_overlays == render_incremental` 逐字节且统计相等；悬停差异只在灰条内；拖动/翻页与 `set_container_scroll` 同源且夹取正确；未命中滚动条时 `link_at` 结果与 HEAD 一致；`Cursor` 仍两变体。
- **PNG 检查点**：`m2-overflow.html.png` 与 `m2-table.png` 零变化；内核灰条绘制代码 `git diff` 为空。

### T04 — 整数接缝根治（P0，无代码依赖，可与 T02/T03 并行；独立提交）

- **源文件**：`crates/zl-paint/src/lib.rs`（`paint_fragment` region 分支、`draw_border_region` 新增、`dashed` sink 参数）、`crates/zl-paint/src/region.rs`（只读守门，确认签名/返回语义零改）、`crates/zl-engine/tests/m4_incremental.rs`（只读守门，跑全量）。
- **自检点**：§7 四判据全满足；`draw_border` 函数体 `git diff` 为空；全量夹具与 HEAD 字节一致；脏区外零写入；`region_repaint_matches_full_repaint` 与 M4 全绿；中文注释齐备。
- **PNG 检查点**：11 PNG 零变化；若发现任何 PNG 字节变化，说明误改 `region=None` 分支，立即回退该提交。

### T05 — QA 自造向量与全量守门（P0，依赖 T02、T03、T04）

- **源文件**：`crates/zhulong/tests/qa_g7_scale_scroll.rs`（新建）、`crates/zhulong/tests/qa_g7_seam.rs`（新建）、`crates/zhulong/tests/qa_l1_redline.rs`（仅可选注释登记）、`crates/zhulong/tests/qa_yan_g4_overlays.rs` / `render_regression.rs` / `qa_l1_table_snapshot.rs`（只读）。
- **自检点**：§9 全部向量逐条落地且参数异于工程师夹具；`cargo test --workspace --offline` ≥2516/0/6；`Cargo.lock` diff 0 / 157 行；unsafe 25/14；核心 crate `forbid`；`git diff --stat` 仅含 §2.1/§2.2 清单；全中文；`ROUTE: NoOne` 由 QA/主理人判定。
- **PNG 检查点**：11 张 PNG SHA256 清单 diff 空作为结项硬条件；不使用 `UPDATE_SNAPSHOTS=1`。

### 10.1 任务依赖图（Mermaid）

```mermaid
graph TD
    T01["T01 契约层与缩放状态<br/>zl-platform lib.rs / win32.rs / zhulong lib.rs 字段与键位"]
    T02["T02 缩放渲染与命中反算<br/>zoom.rs(新) / zhulong lib.rs 分流与反算"]
    T03["T03 滚动条几何叠加与拖动<br/>zl-engine scrollbar_rects / scrollbar_overlay.rs(新) / zhulong lib.rs"]
    T04["T04 整数接缝根治<br/>zl-paint lib.rs region 分支 / draw_border_region"]
    T05["T05 QA 自造向量与全量守门<br/>qa_g7_scale_scroll.rs / qa_g7_seam.rs / 红线与 PNG"]
    T01 --> T02
    T01 --> T03
    T02 --> T03
    T01 --> T04
    T02 --> T05
    T03 --> T05
    T04 --> T05
```

---

## 11. 共享知识（工程师与 QA 共同遵守）

1. **缩放是外壳态，不是内核态**：`zoom_percent` 只在 `BrowserShell`；「内核里所有坐标都是逻辑 CSS 像素，屏幕坐标只在窗口边界换算」是本批第一纪律。
2. **默认即原路径**：`zoom_percent==100`、`scroll_hover==None`、`scroll_drag==None`、`region==None` 四个默认条件任一成立处，都必须走 HEAD 原表达式/原函数；新增分支不得改变统计与字节。
3. **重采样比例不是名义 scale**：一律用 `src/dst` 实际比例；点坐标换算用像素中心 `(p+0.5)`；QA 容差 ≤1 物理像素。
4. **绘制与命中同源**：滚动条灰条矩形由 `Page::scrollbar_rects` 唯一产生，滑块几何由 `thumb_rect` 唯一产生；禁止在绘制与命中处各写一套公式（D-70 延续）。
5. **静态零变化**：内核灰条 `rgb8(222,222,222)` / `SCROLLBAR_WIDTH=10` / D-69 几何一行不改；滑块只画在叠加层，且只画在交互态。
6. **公开契约只加不删**：`Key`/`Event` 只能末尾追加；`draw_border` 函数体零改；既有测试断言一律不改弱；任何历史断言变更必须先有主理人 D 编号裁定（本轮无此类裁定）。
7. **绘制层改动边界（C8）**：只有 `zl-paint/src/lib.rs` 的 `region=Some` 分支可改；`region=None` 分支与全部公开 API 逐字不变；QA 以「全量逐字节 + 11 PNG + 10 页计算样式」三件套复核。
8. **零新依赖与安全**：不修改任何 `Cargo.toml`；win32 新逻辑必须放在既有 `unsafe` 块内且不新增安全注释；核心 crate `#![forbid(unsafe_code)]` 保持。
9. **中文纪律**：新增注释、测试名、失败信息、状态栏文案全中文；标识符沿用既有英文风格；不写 `TODO` 占位。
10. **停线规则**：任一阶段 11 PNG 出现字节差异、红线计数变化、既有断言失败 → 立即停、定位、上报，禁止 `UPDATE_SNAPSHOTS=1` 或改断言消化。

---

## 12. 未明确事项与遗留（含需主理人拍板项）

| 编号 | 事项 | 本文默认处置 | 是否阻塞 P0 |
| --- | --- | --- | --- |
| **Y-1** | **C4 滚轮步长是否除以 `s`**：主理人本轮裁定清单未点名 C4，PRD 建议「除以 `s`」 | 按 PRD 默认实现：缩放态 `delta/s`，默认 1.0 完全不改。若主理人倾向「物理一格始终滚同样逻辑像素」，只需把 `wheel()` 缩放分支的 `/s` 去掉，属一行改动并同步 QA 向量 | **不阻塞**，但请主理人回执确认手感口径 |
| **Y-2** | C6 悬停滑块光标形状 | 保持 `Cursor::Arrow`，不新增变体；列 P1（U-G7-8） | 否（已裁定） |
| **Y-3** | 双线性重采样 | P0 最近邻；双线性列 P1，须另附确定性向量 | 否（已裁定 C9） |
| **Y-4** | 缩放持久化（跨会话） | 不做；仅单次会话内保持（C10） | 否（PRD 非目标） |
| **Y-5** | 水平滚动条滑块、原生外观、惯性滚动 | 不做（U-G7-11，P2）；本轮 `thumb_rect` 仅竖向，结构预留但不生成横向命中 | 否 |
| **Y-6** | 最小滑块长度 `THUMB_MIN_LEN=12` 与翻页比例 `TRACK_PAGE_RATIO=0.8` | 作为 P0 可复算常量冻结；若体感不佳调参列 P1，但须同步 QA 期望 | 否 |
| **Y-7** | 内核级真缩放（字号重栅格化） | 不实现（U-G7-10，P2）；若位图方案体感不可接受须独立批次重排期 | 否（C1 已裁定） |
| **Y-8** | 接缝兜底 U-G7-12 | 不启用；仅当 QA 证明逐字节判据不可达时另行裁定 | 否（D-180） |

> 本文未发现会「必然改基线」的遗留：主理人已否决内核静态滑块分支，C8 已书面解禁绘制层增量分支；除 Y-1 需回执外，工程师可按 T01～T05 直接实施。

**文档结束。** 本设计新增裁定编号为 **D-168 ～ D-184**；工程师按 §10 顺序实施，QA 按 §9 独立判定。本文不含实现代码、未提交 git。
