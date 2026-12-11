# 烛龙「GUI 外壳消费 M4 增量渲染 API」增量架构设计（第二组）

| 项目 | 内容 |
| --- | --- |
| 文档版本 | v1.0（2026-12-11） |
| 作者 | 高见远（架构师） |
| 文档性质 | **增量架构设计**。唯一需求真相源：`docs/18-shell-incremental-prd.md`。本文件**不重写、不回写**任何历史文档，只在 §0 登记覆盖关系与历史冲突处置。 |
| 上位文档 | `docs/00-overview.md`、`docs/01-prd.md`、`docs/02-architecture.md`（§7.11.1 / §9.10）、`docs/03-progress.md`、`docs/16-layout-prd.md`、`docs/17-layout-design.md`（D-70 / D-71 / D-73）、`docs/18-shell-incremental-prd.md` |
| 项目名（snake_case） | `zhulong_shell_incremental_paint` |
| 语言 | 简体中文（文档、注释、CLI 输出、错误文本、状态标签一律简体中文） |
| 编程语言 | Rust，沿用现有 workspace 与分层约定；**无 GUI 框架变更、不动 X11、不动平台层** |
| 代码基线 | 全量 **2299 通过 / 0 失败 / 6 忽略**（2026-12-09 实测）；30 个自有 crate + 两枚已批准闭包（`wasmi = "=0.32.3"` / `boa_engine = "=0.22.0"`）；`Cargo.lock` `source =` **157 行**；真 `unsafe` 仅 `zl-platform/src/win32.rs`（25 处 `// SAFETY:`）与 `schannel.rs`（14 处）；10 页 PNG 基线在 `crates/zhulong/tests/snapshots/`。 |
| 本轮新增依赖 | **无**。不改 `Cargo.toml`、不改 `Cargo.lock` 任何 `source =` 行。 |
| 新裁定编号 | **D-77 起**（D-55～D-76 已用），止于 D-90。 |
| 交付范围 | **只做第二组**：GUI 窗口路径消费 M4 增量渲染 API。第三/第四组、代理、M9、X11、CLI 增量化、平台部分上屏均不在本轮完成判定内。 |
| 阅读对象 | 主理人、工程师、QA |

> **规格冲突优先级**：用户裁定 > 冻结签名/类型 > 验收表 > 散文描述。本设计凡与 PRD §6 十条「推荐默认值」不一致处，均显式标出理由并留裁定（§6、§7）。

---

## 0. 覆盖登记与历史冲突处置

### 0.1 覆盖关系（承接 PRD §1.2 八项，历史原文一律不改写）

| # | 旧文档位置 | 本轮取代为 | 本设计留痕位置 |
| --- | --- | --- | --- |
| 1 | `02-architecture.md` §7.11.1 J 节 Q2（第 2767 行）外壳「不接」 | 「另开的一项」即本轮；B10/B12 快照零改动仍作硬边界 C4 | §0.3、§6 D-88 |
| 2 | §7.11.1 C 节兼容口径（第 2582 行）`set_scroll` 「不要求外壳接入」 | 后续项本轮执行；公开签名零改、基线零回退按 C7/C4 守 | §0.3、§8 |
| 3 | §7.11.1 K 节已知边界③（第 2795 行）外壳未接增量 | 该条结项；GUI 消费后由主理人收尾另记指针，原文不改写 | §0.3 |
| 4 | `03-progress.md` §现在不能（第 81 行） | 移出「不能」；提速不写具体数字 | §12 |
| 5 | `03-progress.md` §已知缺口（第 94 行） | 执行该建议；快照零变化为默认目标，评审留痕 | §12 |
| 6 | `03-progress.md` §下一步建议第 4 条（第 274 行） | 本轮唯一交付主线 | §10 |
| 7 | `16-layout-prd.md` §1.2 / `17-layout-design.md` D-71「容器滚动不进 wheel」 | 已由 `0ab2929` 事实取代：`wheel()` 已按指针分派容器；本轮以此为新基线并要求增量覆盖容器路径 | §0.3、§6 D-88 |
| 8 | `17-layout-design.md` D-73「仅改偏移 → `relayout_dirty()` 返回 ZERO」 | 内核语义不变；GUI 侧必须给出容器偏移的脏区计算，不得借 ZERO 跳过重绘 | §5、§6 D-81 |

### 0.2 用户裁定（最高优先级，承接 PRD §1.1）

| 编号 | 裁定 | 本设计如何落实 |
| --- | --- | --- |
| U-G2-1 | 不用代理、不动 M9，完善内核渲染与解析 | 本轮只把 M4 已有能力接到 GUI，内核侧仅做**加法式**封装 |
| U-G2-2 | 四组全选但一组一组做 | 只交付第二组；任务列表逐条对照 12 条 P0，范围外零改动（§10、§8 C6） |
| U-G2-3 | 第二组 = GUI 消费 M4 增量 API | 架构 Q2「不接」被取代（§0.3）；基线保护升级为硬边界（§8） |
| U-G2-4 | 以 2299 为新基线，只增不减；wheel 判脏与容器分派不得回退 | `render_incremental` 保留 `self.scroll != previous` 判脏键；不改 `wheel()`（§6 D-85） |

### 0.3 两处历史冲突的明确处置

1. **架构 §7.11.1 Q2「外壳不接增量」**（第 2767 行 / K 节第 2795 行 / C 节第 2582 行）：**只留追记，不改原文**。本设计作为「另开的一项」落地；历史原文由主理人在收尾时按惯例另记指针（裁定 D-88）。
2. **D-71「容器滚动不进 `wheel`/`key`」**（`17-layout-design.md` 第 46/86 行）：**只登记覆盖关系，不改原文**。事实提交 `0ab2929` 已让 `wheel()` 按指针分派容器滚动；本轮以该新基线为准，并要求增量覆盖容器滚动路径。D-71 的历史表述不再作为本轮范围依据（裁定 D-88）。
3. **D-70 绘制/命中同源换算**（`viewport = doc + tx + view`）与 §9.10 四条：**继续有效，本设计直接沿用，不另立口径**（§4.4、§6 D-82）。

---

## 1. 代码事实核对（架构师独立复核，修正 PRD 两处表述）

> 下表逐条在代码中核实；凡与 PRD §1.3 表述有出入者，以**实际代码**为准并说明架构结论。行号基于当前 HEAD `591e0b6`。

| # | PRD 表述 | 实际代码核实 | 架构结论 |
| --- | --- | --- | --- |
| F1 | `shell_canvas(...)` 纯函数，每帧全量 `page.paint` | `crates/zhulong/src/lib.rs:1033–1051`：新建 frame + 新建 content，`page.paint(&mut content, scroll, text, BACKGROUND)`，再 `blit_canvas(&content, 0, 48)`，后画工具栏 | 冻结为全量 oracle；新增 `render_incremental` 复用同一工具栏绘制顺序 |
| F2 | `render(&self)` 被不可变绑定调用，改 `&mut self` 会编译破坏 | `qa_m2_shell.rs:79–95`、`browser_shell.rs:26–29`、`save_shell_png` `lib.rs:1154`、窗口循环 `lib.rs:1351/1381` 均在不可变绑定上调用 | **绝不改 `render(&self)` 签名**；新增 `render_incremental(&mut self)`（D-77） |
| F3 | `BrowserShell` 无持久画布/绘制状态 | `lib.rs:501–520`：字段仅 `page/path/location/history/index/scroll/width/height/status/session/editor/pointer` | 新增 7 个私有字段（§4.1），`Page` 不加画布字段 |
| F4 | `Page::set_scroll(&self, ...)` 返回视口坐标脏区 | `zl-engine/src/lib.rs:204–267`：`&self`；非整数位移/半透明 → 全量 `paint` 并返回整视口；否则 `scroll_by` + 清理 + `paint_tree_region(_scrolled)`；`dirty.translate(nx,ny)` 作为文档坐标传入 | 直接复用；`prev_scroll` 必须传 `painted_scroll`（D-85） |
| F5 | `relayout_dirty` 返回相对 scroll 0 的视口坐标脏区 | `zl-engine/src/lib.rs:115–137` + `dirty_rect_from`（`:269–298`）：文档脏区 → `-1px` 外扩 → clamp 到 `(0,0,vw,vh)` | 换算到当前视口需 `- scroll`（§4.4、D-82） |
| F6 | `paint_tree_region` 用文档坐标；`container_scroll` 私有、**无 getter** | `zl-paint/src/region.rs:19–49`：`region` 为文档坐标，内部 `region.translate(-scroll)`；**修正**：`Page` 有**逐节点 getter** `container_scroll(node)`（`zl-engine/src/lib.rs:191`）、`scroll_range(node)`（`:196`）、`set_container_scroll`（`:170`）、`scrollable_container_at`（`:356`），但**无整表 getter** | 缺的是「把整张 `ContainerScroll` 交给 `paint_tree_region_scrolled`」的能力；故 **`Page::repaint_region` 加法式封装仍必需**（D-80）。整表枚举新增 `container_scroll_entries`（D-81） |
| F7 | 外壳 `src/` 中 `dom_mut()` 零命中；导航一律重建 `Page` | 全仓 `dom_mut` 仅测试；`navigate_to/reload/go_back/go_forward/home/from_page` 均重建 `Page` | 首帧/导航/resize 一律全量并重置基准（D-78）；内容变化结算点只定义不造入口（Q-G2-4） |
| F8 | 滚轮已按指针分派容器；判脏键 `self.scroll != previous` | `lib.rs:681–701`；`tests/wheel_container.rs:37–93`；提交 `0ab2929` | 不改 `wheel()`；容器偏移变化不因 `relayout_dirty()==ZERO` 跳过（D-81/D-85） |
| F9 | 窗口 `present` 只有整帧 blit | `zl-platform/src/traits.rs:83`、`lib.rs:157`、`win32.rs:425–440` | 增量只省 `Page::paint` 整树遍历；平台层零改动（Q-G2-6） |
| F10 | `TextEngine` 可注入 trait（含 `advance/draw/draw_styled`） | `zl-text/src/lib.rs:122–135`；`draw_styled` 默认转调 `draw` | QA 计数代理须在代理层计数一次，避免默认实现二次计数（§10 W11） |
| F11 | CLI 一次性渲染 `page.paint` 全量 | `crates/zhulong/src/main.rs:346–356`（`render()` 内，EOF 处） | 保持原样；CLI 排除登记 P1（D-87） |
| F12 | 基线事实 | `Cargo.lock` `source =` **157 行**；win32 `// SAFETY:` **25**、schannel **14**；`Rect` 为 `Debug, Clone, Copy, PartialEq`（无 `Eq`/`Default`）；`zl-engine` 重导出 `Rect/Color/NodeId/Canvas` | `PaintStats.last_dirty: Rect` 只能 `PartialEq`、`Default` 手写（§4.2）；C1/C2 可直接机检 |

---

## 2. 实现方案（Implementation Approach）

### 2.1 核心难点

1. **冻结签名下的「加法式」落点**：`render(&self)` 与 `shell_canvas()` 被不可变绑定调用且是全量 oracle；不能改 `&mut self`、不能改行为、不能引入 `RefCell`（会破坏纯函数契约与线程约定）。
2. **坐标系三处口径统一**：`relayout_dirty` 给 scroll-0 视口坐标、`set_scroll` 给当前视口坐标、`paint_tree_region(_scrolled)` 收文档坐标。任何一处漏换算都会产生「残影 / 错位 / 二次合成变暗」。
3. **容器滚动脏区缺口**：`relayout_dirty()==ZERO` 时容器偏移仍变；`paint_tree_region_scrolled` 需要整张 `ContainerScroll`，而 `Page` 只暴露逐节点 getter。
4. **「真走增量」可独立验证**：必须防止「把全量改个名字」的假绿——统计钩子要在真实绘制调用点计数，且需 QA 独立 `TextEngine` 计数代理 + 脏区面积三方交叉。
5. **冻结类型/零依赖/PNG 基线**：任何改动不得扩大 unsafe 白名单、不得动 `Cargo.lock`、不得让 10 页 PNG 变 1 字节。

### 2.2 技术选型与架构模式

| 维度 | 选择 | 理由 |
| --- | --- | --- |
| 增量入口 | `BrowserShell::render_incremental(&mut self, text) -> Canvas` 新增；`render(&self)` / `shell_canvas()` 零改动 | 加法式；避免 R-G2-1 编译破坏；保持 oracle 独立（F2） |
| 状态容器 | 全部放 `BrowserShell` 私有字段；`Page` 只加两个**只读/加法式**方法 | 沿用 M4 E05 边界：`Page` 不加画布/滚动副本字段（Q-G2-2） |
| 工具栏分层 | 内容画布与工具栏画布分离；新增**逐字复制**的私有 `compose_toolbar`，`shell_canvas` 零 diff | 满足「冻结零 diff」；QA 用首帧 `render_incremental()==render()` 兜住复制偏差（D-79） |
| 容器脏区 | 新增 `Page::repaint_region`（内部用 `self.container_scroll` + `paint_tree_region_scrolled`）；新增 `Page::container_scroll_entries`（基线比对） | 最小加法；不改任何既有公开签名（D-80/D-81） |
| 统计 | 公开只读 `paint_stats() -> PaintStats`，在 `render_incremental` 的真实 `page.paint`/`set_scroll`/`repaint_region` 调用点旁计数 | 不在事件入口自报；纯 `render()` 路径不计（D-83） |
| 判定策略 | 保守降级优先：alpha<1 / 非整数 / 脏区≥视口 50% / 无法对齐 / 缺 API / API 异常 → 全量 | 「宁可全量，不可算错」；不设性能数字（D-84） |
| 架构模式 | 分层：窗口循环（事件）→ 外壳（增量决策 + 统计 + 工具栏合成）→ `zl-engine::Page`（脏区绘制封装）→ `zl-paint`（区域重绘）→ `zl-platform`（整帧 blit，零改动） | 与现有分层一致；增量止于内容画布 |

### 2.3 数据流（文本形态，落实 PRD §5）

```text
窗口事件（wheel / key / resize / 导航 / mouse_down）
  → shell 修改自身 scroll 或容器偏移 / 或 bump paint_generation
  → render_incremental(&mut self, text):
       ├─ 结构性变化？（content=None ∨ painted_size≠当前 ∨ generation≠快照）
       │     └─ 是 → page.paint 全量进 content → 重置基准（painted_scroll/size/gen/容器快照）→ full_paints+1
       └─ 否 → 内容画布定位分支（互斥、按序）:
             ① self.scroll ≠ painted_scroll → 降级前置检查 → page.set_scroll（prev=painted_scroll）
             ② 容器偏移快照变化 → 逐节点取 clip 文档盒→视口 → page.repaint_region
             ③ 否则 page.relayout_dirty(text)：ZERO→skipped+1；非 ZERO→repaint_region
  每条分支在真实绘制调用点写 last_dirty / last_path / 计数
  → compose_toolbar：整帧画布 blit content (0,48) + 按 shell_canvas 同序画工具栏/地址栏/提示语/插入符
  → Window::present(&frame)（整帧 blit，平台层零改动）
```

---

## 3. 文件清单（精确相对路径，相对仓库根 `zhulong/`）

| 路径 | 状态 | 职责 | 关联任务 |
| --- | --- | --- | --- |
| `crates/zhulong/src/lib.rs` | **修改** | `BrowserShell` 新增 7 私有字段；新增 `render_incremental`、`paint_stats`、`compose_toolbar`、`bump_paint_generation`；在结构性方法中 bump generation；新增 `PaintStats` 结构 | W01–W08 |
| `crates/zl-engine/src/lib.rs` | **修改（加法式）** | 新增 `Page::repaint_region`、`Page::container_scroll_entries`；既有公开方法零删改 | W05–W06 |
| `crates/zhulong/tests/qa_g2_incremental.rs` | **新增（QA 侧）** | 三方交叉、降级、首帧/resize/导航、工具栏分层、容器/叠加、CLI 排除等独立对抗验收 | W11–W12 |
| `crates/zhulong/tests/snapshots/*.png`（10 页） | **零改动** | 逐字节基线；未设 `UPDATE_SNAPSHOTS` | 全阶段检查点 |
| `crates/zhulong/src/main.rs` | **零改动** | CLI `render()` 仍 `page.paint` 全量（D-87） | W12 |
| `crates/zl-platform/src/{traits,lib,win32,stub}.rs` | **零改动** | `present` 仍整帧 blit；X11 零新增文件 | C1 / C7 |
| `Cargo.toml`、`Cargo.lock`、各 crate `Cargo.toml` | **零改动** | 零新增依赖，`source =` 157 行不变 | C2 |
| `docs/18-shell-incremental-prd.md`、`docs/02-architecture.md`、`docs/17-layout-design.md`、`docs/03-progress.md` | **零改动** | 覆盖关系只在本文件登记；历史原文不改写 | D-88 |

> **不在清单**：`CRATES` 增删、`TextEngine`/`PixelSink`/`Dom`/`LayoutTree`/冻结类型改动、脚本/代理/M9/X11/平台部分上屏相关文件——一律零改动（C1/C2/C6/C7）。

---

## 4. 数据结构与接口（Data Structures and Interfaces）

### 4.1 `BrowserShell` 新增私有字段（全部加法式，Q-G2-2）

| 字段 | 类型 | 语义 |
| --- | --- | --- |
| `content` | `Option<Canvas>` | 持久内容画布，尺寸 `width × content_height(height)`；`None` = 下次必须全量重建 |
| `painted_scroll` | `(f32, f32)` | 上次**实际用于绘制内容**的滚动值；`set_scroll` 的 `prev_scroll` 唯一来源（D-85） |
| `painted_size` | `(u32, u32)` | 上次绘制的 `(width, content_height)`；尺寸变化 → 全量重置 |
| `paint_generation` | `u64` | 结构性变化计数；在 `open`/`open_location`/`from_page`/`navigate_to`/`go_back`/`go_forward`/`reload`/`home`/`resize`/`reload_stylesheets`（若外壳将来接入）中 +1 |
| `painted_generation` | `u64` | 上次绘制时的 `paint_generation` 快照；不等 → 全量 |
| `painted_container_scroll` | `Vec<(NodeId, (f32, f32))>` | 容器偏移基线快照，来自 `Page::container_scroll_entries()`；用于检测「仅容器偏移变化」 |
| `stats` | `PaintStats` | 绘制统计（§4.2） |

> 既有字段（`page/path/location/history/index/scroll/width/height/status/session/editor/pointer`）**不变**；`render(&self)` 与 `shell_canvas()` 只读这些原字段，故零 diff。

### 4.2 `PaintStats`（新增公开只读）

```rust
/// 绘制统计：只在增量入口 `render_incremental` 的真实绘制调用点更新。
/// 纯 `render()` / `shell_canvas()` 路径不计数，CLI 不计数。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PaintStats {
    /// 全量 `page.paint` 次数（首帧 / resize / 导航 / 降级），每次 +1。
    pub full_paints: u64,
    /// 局部区域重绘次数：`set_scroll` / `repaint_region` 真正落笔（脏区非 ZERO）时 +1。
    pub region_paints: u64,
    /// 本帧无任何内容变化、跳过重绘的次数（仅在真正零变化时 +1）。
    pub skipped: u64,
    /// 最近一次实际重绘的视口坐标脏区；无绘制时维持上次值。
    pub last_dirty: Rect,
    /// 最近路径标签：`full_paint` / `full_fallback` / `region_scroll` /
    /// `region_container` / `region_relayout` / `skipped` / `idle`（简体中文语义，英文枚举值稳定）。
    pub last_path: &'static str,
}
// 手写 Default：last_dirty = Rect::ZERO，last_path = "idle"（Rect 无 Default，F12）
```

### 4.3 精确方法签名（加法式）

```rust
// ===== crates/zhulong/src/lib.rs（修改，既有签名零改动）=====
impl BrowserShell {
    /// 增量绘制：只更新内容画布脏区，再按 shell_canvas 同序合成工具栏。
    /// 首帧 / resize / 导航 / 降级走全量并重置基准。纯函数 `render()` 不受影响。
    pub fn render_incremental(&mut self, text: &dyn TextEngine) -> Canvas;

    /// 只读绘制统计快照（integration tests 可调用）。
    pub fn paint_stats(&self) -> PaintStats;

    // 私有：逐字复制 shell_canvas 的工具栏段，供 render_incremental 复用。
    fn compose_toolbar(
        frame: &mut Canvas,
        path: &Path,
        width: u32,
        height: u32,
        status: Option<&str>,
        history_flags: (bool, bool),
        editor: Option<&AddressEditor>,
        text: &dyn TextEngine,
    );
    // 私有：结构性变化计数 +1（在导航/resize 等方法中调用）。
    fn bump_paint_generation(&mut self);
}

// ===== crates/zl-engine/src/lib.rs（修改，18+ 既有公开方法零改动）=====
impl Page {
    /// 按视口坐标脏区做一次局部重绘（Q-G2-3）。
    /// `region_viewport` 为视口坐标（相对当前 scroll 的屏幕像素矩形，与 set_scroll 返回同口径）。
    /// 内部：以背景色填满该矩形 → 换算到文档坐标（+scroll） → 用本页 container_scroll
    /// 调 paint_tree_region_scrolled 一次性重绘（先清底、只调一次，避免二次合成）。
    /// 返回实际重绘的视口矩形（已 clamp 到视口）；脏区为空返回 Rect::ZERO。
    /// 非整数位移 / 半透明底色由调用方先降级全量；本方法不自动降级。
    pub fn repaint_region(
        &self,
        canvas: &mut Canvas,
        scroll: (f32, f32),
        text: &dyn TextEngine,
        background: Color,
        region_viewport: Rect,
    ) -> Rect;

    /// 只读枚举当前所有容器滚动偏移（顺序不保证），供外壳维护增量基线快照。
    /// 不暴露内部 HashMap 类型，零新增依赖。
    pub fn container_scroll_entries(&self) -> Vec<(NodeId, (f32, f32))>;
}
```

### 4.4 坐标系单一口径（本轮最易错处，D-82）

| 来源 / 目标 | 坐标口径 | 换算 |
| --- | --- | --- |
| `Page::relayout_dirty()` 返回 | scroll-0 视口坐标（数值上 = 文档坐标 clamp 到首屏） | → 当前视口：`rect.translate(-scroll.0, -scroll.1)` |
| `Page::set_scroll()` 返回 | **当前视口坐标** | 直接用于 `last_dirty` 与计数面积 |
| `Page::repaint_region(region_viewport)` 入参 | **当前视口坐标** | 内部 `region_doc = region_viewport.translate(scroll.0, scroll.1)` |
| `paint_tree_region(_scrolled)` 的 `region` | **文档坐标** | 内部 `viewport = region.translate(-scroll.0, -scroll.1)`；与上行互为逆运算 |
| 容器 clip（`Fragment.clip`，公开字段） | 文档坐标（`page.layout().fragments()` 可读） | → 当前视口：`clip.translate(-scroll.0, -scroll.1)` |
| 不变式 | 视口 = 文档 − scroll；文档 = 视口 + scroll；`clamp` 不 wrap（§9.10 第 4 条 / D-70） | 与 `clamp_scroll` 同源；子层 `view = −Σ祖先容器偏移` 由 `paint_tree_region_scrolled` 内部处理，外壳不重复实现 |

### 4.5 类图（Mermaid）

```mermaid
classDiagram
    class BrowserShell {
        -Page page
        -PathBuf path
        -(f32,f32) scroll
        -u32 width
        -u32 height
        -Option~AddressEditor~ editor
        -Option~Canvas~ content
        -(f32,f32) painted_scroll
        -(u32,u32) painted_size
        -u64 paint_generation
        -u64 painted_generation
        -Vec~tuple~ painted_container_scroll
        -PaintStats stats
        +open(path,w,h,text) BrowserShell
        +render(text) Canvas
        +render_incremental(text) Canvas
        +paint_stats() PaintStats
        +wheel(delta) bool
        +key(key,text) ShellCommand
        +resize(w,h,text) void
        +navigate_to(target,text,push) void
        -compose_toolbar(frame,path,w,h,status,flags,editor,text) void
        -bump_paint_generation() void
    }
    class PaintStats {
        +u64 full_paints
        +u64 region_paints
        +u64 skipped
        +Rect last_dirty
        +str last_path
    }
    class Page {
        -StyledDocument styled
        -LayoutTree layout
        -ContainerScroll container_scroll
        +relayout_dirty(text) Rect
        +set_scroll(canvas,scroll,prev_scroll,text,bg) Rect
        +paint(canvas,scroll,text,bg) void
        +repaint_region(canvas,scroll,text,bg,region_viewport) Rect
        +container_scroll_entries() Vec
        +container_scroll(node) tuple
        +layout() LayoutTree
    }
    class LayoutTree {
        +fragments() Vec~Fragment~
    }
    class Fragment {
        +Option~NodeId~ node
        +Option~Rect~ clip
        +Rect rect
    }
    class TextEngine {
        <<interface>>
        +advance(text,size) f32
        +draw(sink,text,x,baseline,size,color) void
        +draw_styled(sink,text,x,baseline,size,color,style) void
    }
    class CountingTextEngine {
        -dyn TextEngine inner
        -Cell~u64~ draw_calls
        +advance(text,size) f32
        +draw(...) void
        +draw_styled(...) void
    }
    class WindowBackend {
        <<interface>>
        +present(canvas) void
    }

    BrowserShell "1" *-- "1" PaintStats : stats (新增)
    BrowserShell "1" *-- "1" Page : page (既有)
    BrowserShell ..> Page : set_scroll / repaint_region / container_scroll_entries
    Page "1" *-- "1" LayoutTree : layout
    LayoutTree "1" *-- "*" Fragment
    BrowserShell ..> TextEngine : render_incremental(text)
    CountingTextEngine ..|> TextEngine : QA 计数代理
    BrowserShell ..> WindowBackend : present(&frame) 整帧 blit（平台零改动）
```

---

## 5. 程序调用时序（Program Call Flow）

### 5.1 主时序图（Mermaid）

```mermaid
sequenceDiagram
    autonumber
    participant Win as Window 事件循环
    participant Shell as BrowserShell
    participant Stats as PaintStats
    participant Page as zl_engine::Page
    participant Paint as zl_paint::region
    participant CA as content Canvas
    participant Plat as WindowBackend::present

    Note over Win,Shell: 启动 / 首帧
    Win->>Shell: render_incremental(text)
    Shell->>Shell: content=None → 结构性全量分支
    Shell->>CA: Canvas::new(width, content_h)
    Shell->>Page: paint(&mut content, scroll, text, BACKGROUND)
    Page-->>Shell: 全量绘制完成
    Shell->>Stats: full_paints+=1, last_path="full_paint", last_dirty=视口
    Shell->>Shell: 重置 painted_scroll/size/gen/容器快照
    Shell->>Shell: compose_toolbar（blit content @ (0,48) + 工具栏同序）
    Shell-->>Win: frame Canvas
    Win->>Plat: present(&frame)（整帧 blit）

    Note over Win,Shell: 页面级滚动
    Win->>Shell: wheel(delta) → true
    Win->>Shell: render_incremental(text)
    Shell->>Shell: generation/size 不变 → 内容定位分支
    Shell->>Shell: self.scroll ≠ painted_scroll
    alt 降级命中（alpha<1 / 非整数 / 脏区≥50% / 无法对齐 / 异常）
        Shell->>Page: paint(&mut content, scroll, text, bg) 全量
        Shell->>Stats: full_paints+=1, last_path="full_fallback"
    else 安全增量
        Shell->>Page: set_scroll(&mut content, new, painted_scroll, text, bg)
        Page->>CA: scroll_by + 清脏底 + paint_tree_region(_scrolled)
        Page-->>Shell: 视口脏区 Rect
        Shell->>Stats: region_paints+=1, last_path="region_scroll", last_dirty=Rect
    end
    Shell->>Shell: painted_scroll = self.scroll
    Shell->>Shell: compose_toolbar → frame
    Win->>Plat: present(&frame)

    Note over Win,Shell: 容器滚动（relayout_dirty==ZERO 也不跳过）
    Win->>Shell: wheel(delta) 命中容器 → set_container_scroll → true
    Win->>Shell: render_incremental(text)
    Shell->>Page: container_scroll_entries()
    Page-->>Shell: 当前偏移表；与 painted_container_scroll 比对 → 变化节点
    Shell->>Page: layout().fragments() 取变化节点 clip（文档坐标）
    Shell->>Shell: clip_viewport = clip.translate(-scroll)；面积<50% 判定
    Shell->>Page: repaint_region(&mut content, scroll, text, bg, clip_viewport)
    Page->>CA: 填底 + region_doc=clip_viewport+scroll + paint_tree_region_scrolled(整表)
    Page-->>Shell: 视口脏区 Rect
    Shell->>Stats: region_paints+=1, last_path="region_container", last_dirty=Rect
    Shell->>Shell: painted_container_scroll = 当前快照
    Shell->>Shell: compose_toolbar → frame
    Win->>Plat: present(&frame)

    Note over Win,Shell: 无变化（地址栏编辑/失焦/鼠标移动）
    Win->>Shell: render_incremental(text)
    Shell->>Page: relayout_dirty(text)
    Page-->>Shell: Rect::ZERO
    Shell->>Stats: skipped+=1, last_path="skipped"（region_paints 不增）
    Shell->>Shell: compose_toolbar（仅工具栏变化）
    Win->>Plat: present(&frame)
```

### 5.2 `render_incremental` 判定流程图（Mermaid）

```mermaid
flowchart TD
    A["render_incremental(&mut self, text)"] --> B{"content=None ∨ size 变化 ∨ gen≠快照?"}
    B -- 是 --> F["全量：page.paint → 重置全部基准<br/>full_paints+1, path=full_paint"]
    B -- 否 --> C{"self.scroll ≠ painted_scroll?"}
    C -- 是 --> D{"降级判据命中?<br/>alpha<1 / 非整数 / 脏区≥50% / 无法对齐 / 异常"}
    D -- 是 --> FF["全量降级：page.paint<br/>full_paints+1, path=full_fallback"]
    D -- 否 --> RS["page.set_scroll(prev=painted_scroll)<br/>region_paints+1, path=region_scroll"]
    RS --> U1["painted_scroll = self.scroll"]
    C -- 否 --> E{"容器偏移快照变化?"}
    E -- 是 --> EC["clip 文档盒→视口；面积≥50% 或 clip 缺失?"]
    EC -- 是 --> FF
    EC -- 否 --> RC["page.repaint_region(clip_viewport)<br/>region_paints+1, path=region_container<br/>更新容器快照"]
    E -- 否 --> R["page.relayout_dirty(text)"]
    R --> RZ{"Rect::ZERO?"}
    RZ -- 是 --> SK["skipped+1, path=skipped"]
    RZ -- 否 --> RR{"面积≥50%?"}
    RR -- 是 --> FF
    RR -- 否 --> RL["page.repaint_region(relayout 视口脏区)<br/>region_paints+1, path=region_relayout"]
    F --> CT
    FF --> CT
    U1 --> CT
    RC --> CT
    SK --> CT
    RL --> CT
    CT["compose_toolbar：blit content@(0,48) + 工具栏同序"] --> OUT["返回 frame Canvas"]
```

### 5.3 计数插入点边界（精确）

| 计数 | 插入的确切位置 | 边界条件 |
| --- | --- | --- |
| `full_paints +1`，`last_path="full_paint"` | `render_incremental` 结构性分支中，调用 `page.paint(&mut content, ...)` **之后** | 首帧 / resize / 导航 / `content=None` |
| `full_paints +1`，`last_path="full_fallback"` | 降级分支中，调用 `page.paint(&mut content, ...)` **之后** | G2-P08 六类任一命中；含 `set_scroll` 内部降级返回整视口的情形 |
| `region_paints +1`，`last_path="region_scroll"` | `page.set_scroll(...)` 返回**非 ZERO 且非整视口**之后 | 脏区 = 返回 Rect；整视口按 `full_fallback` 计 |
| `region_paints +1`，`last_path="region_container"` | `page.repaint_region(...)` 返回非 ZERO 之后 | 脏区 = 容器 clip 视口矩形（含滚动条占位） |
| `region_paints +1`，`last_path="region_relayout"` | `page.repaint_region(...)`（relayout 分支）返回非 ZERO 之后 | 内核侧 QA 造变更时可达；本轮外壳无 `dom_mut` 入口 |
| `skipped +1`，`last_path="skipped"` | **仅当** `relayout_dirty()==ZERO` 且无滚动/容器/结构性变化 | 地址栏编辑、失焦、鼠标移动、空转帧 |
| 不计数 | `render(&self)`、`shell_canvas()`、`save_shell_png`、`main.rs` CLI | 纯函数路径与 CLI 完全不碰 `stats`（D-83） |

---

## 6. 关键设计决策（D-77 起，逐条含备选口径）

| 编号 | 决策 | 理由 / 取舍 | 备选与否决口径 |
| --- | --- | --- | --- |
| **D-77** | 新增 `BrowserShell::render_incremental(&mut self, text) -> Canvas`；`render(&self)` / `shell_canvas()` **完全冻结**（签名/行为/逐字节输出）；**不用 `RefCell`** | 不可变绑定测试会编译失败（F2/R-G2-1）；保持全量 oracle 独立 | 若改 `render` 为 `&mut self` → 编译破坏 `qa_m2_shell`/`browser_shell`，**否决** |
| **D-78** | 持久状态全放 `BrowserShell` 私有字段；`content: Option<Canvas>` + `generation/size` 双判据；首帧 / resize / 导航 / 样式表重载 / 降级命中一律全量并**重置基准** | 结构性变化必须完整重画；`prev_scroll` 与当前 `scroll` 分离维护（F3/F7/PRD §5） | 不沿用旧尺寸像素；`content` 为 `None` 是重置的唯一入口 |
| **D-79** | 工具栏合成用**逐字复制**的私有 `compose_toolbar`，`shell_canvas` **零 diff**；QA 断言首帧 `render_incremental()==render()==shell_canvas()` | 满足「冻结零 diff」硬约束（C7）；复制偏差由字节相等断言兜住 | **备选**：抽取共享 helper 让 `shell_canvas` 调用——会改冻结函数源码，本轮**否决**；若将来允许重构须主理人裁定 |
| **D-80** | `zl-engine` **加法式**新增 `Page::repaint_region(&self, canvas, scroll, text, background, region_viewport) -> Rect`：填底 + `+scroll` 换算 + `paint_tree_region_scrolled(&self.container_scroll)`；不改任何既有签名 | 逐节点 getter 不足以把整张偏移表交给 `paint_tree_region_scrolled`（F6）；`Page` 内部持表最干净 | 若新增 API 被否决 → **容器滚动明确降级全量**，QA **不得声称容器走增量**，G2-P03 判据失效，须主理人裁定（Q-G2-3） |
| **D-81** | 容器偏移变化即脏：`container_scroll_entries()` 快照比对 → 变化节点 clip（文档坐标）→ `clip - scroll` 视口脏区 → `repaint_region`；`relayout_dirty()==ZERO` **不得**跳过；脏区含滚动条 10px 占位；叠加页面滚动时三者同源 | D-73 新口径；D-70 绘制/命中同源；G2-P07 灰条不丢 | clip 缺失 / 面积≥50% / 无法对齐 → 全量降级（D-84） |
| **D-82** | 坐标单一口径：视口 = 文档 − scroll；`relayout_dirty` 的 scroll-0 视口先 `-scroll`；`repaint_region` 内部 `+scroll` 还原文档坐标；clamp 不 wrap；子层 `view` 由引擎处理 | 三处口径统一，避免漏算/二次合成（F4/F5/F6） | 任何一侧漏加/漏减判失败；QA 用「变化像素 ⊆ 脏区」机械判定 |
| **D-83** | 公开只读 `paint_stats() -> PaintStats`；字段 `full_paints/region_paints/skipped/last_dirty/last_path`；中文文档注释；**真实绘制调用点**计数；纯 `render()` 与 CLI 不计 | QA 能独立证明非换皮（G2-P09/R-G2-7） | 仅在事件入口自报 → 假绿，**否决** |
| **D-84** | 降级判据：底色 alpha<1 / 非整数位移 / 脏区面积≥视口 50% / 脏区无法有界或片段无法对齐 / 缺 D-80 API / 任何 `Page` API 异常 → 全量 `page.paint` + `full_paints+1` + `last_path="full_fallback"`（原因写中文注释） | 「宁可多算，不可算错」；保守降级属预期（R-G2-8） | 不设性能数字（P2-G2-P22）；不得因降级删测试/降断言 |
| **D-85** | 判脏键继续用 `self.scroll != previous`（滚动前的值）；`set_scroll` 的 `prev_scroll` 恒传 `painted_scroll`；容器偏移变化独立按 D-81 检测，不因 ZERO 跳过 | 保留 `0ab2929` 修复；`painted_scroll` 与 `self.scroll` 分离（PRD §9 移交第 4 条） | 用夹取后的值与已改的 `self.scroll` 自比恒 false（老 bug），**禁止回退** |
| **D-86** | 「真走增量」三方交叉（缺一判失败）：① `paint_stats` 显示 region 路径；② 脏区返回值面积 < 视口；③ QA 独立 `TextEngine` 计数代理线段数 < 全量且 > 0。夹具露出边条放文本防假绿 | MG3 / G2-P09③ / R-G2-4 | 代理须避免 `draw_styled` 默认转调 `draw` 的二次计数（F10） |
| **D-87** | CLI 路径明确排除：`main.rs:346–356` 保持 `page.paint` 全量；登记 P1（G2-P13）；不写进本轮「已增量」范围 | 一次性渲染无前置画布，切换无收益且会动 T-02 与 10 页 PNG（G2-P10） | 若用户要求切换须单独裁定 T-02/PNG 基线，本轮**否决** |
| **D-88** | 历史冲突只留追记不改原文：§7.11.1 Q2「不接」与 D-71「容器不进 wheel」均只登记覆盖关系 | 规格冲突优先级与覆盖表纪律（PRD §1.2/§0.3） | 回写旧文档 → **否决** |
| **D-89** | 范围锁定 12 条 P0；C1–C8 写进验收；平台层零改动、零新增依赖、冻结类型零 diff | U-G2-2 / C6 / C7 | 范围外变更须主理人新裁定 |
| **D-90** | 全量 oracle 定义：同一 HTML 走全新 `Page::load` 的全量 `render()`/`shell_canvas()` 是唯一裁判；机械判定「变化像素集合 ⊆ 返回脏区」；10 页 PNG 不得用 `UPDATE_SNAPSHOTS` 消化 | 防止工程师/QA 共用被改坏画布自证（R-G2-4） | 用 `UPDATE_SNAPSHOTS=1` 消化差异 → **否决** |

---

## 7. PRD §6 十条待确认问题——逐条架构决定

> 十条均有默认值记录。以下给出架构决定；**逐条为架构层可决项，无方向性阻塞**。需主理人知悉的条件性事项单列于 §7.1。

| # | 问题 | 架构决定 | 依据 / 裁定 |
| --- | --- | --- | --- |
| Q-G2-1 | 增量入口加法式落点 | **采纳推荐**：新增 `render_incremental(&mut self)`；`render(&self)`/`shell_canvas()` 冻结；不用 `RefCell` | D-77；F2 |
| Q-G2-2 | 持久状态放哪里 | **采纳推荐并补充**：全放 `BrowserShell` 私有字段；`Page` 不加画布字段。**架构补充** 2 个字段（`paint_generation`、`painted_container_scroll`），用于结构性检测与容器脏区（§4.1） | D-78/D-81 |
| Q-G2-3 | 容器脏区缺公共封装 | **批准推荐 API**：新增 `Page::repaint_region`（D-80）。**事实修正**：存在逐节点 getter，但无整表 getter，故封装仍必需（F6）。否决口径见 D-80 | D-80/D-81 |
| Q-G2-4 | `relayout_dirty` 结算点 | **采纳推荐**：本轮无 `dom_mut()` 入口，只在外壳定义结算分支；QA 内核侧造文本/属性/插入/删除四类变更验证 | §5.1 无变化分支；D-83 |
| Q-G2-5 | 统计钩子是否公开 | **采纳推荐**：公开只读 `paint_stats()`，五字段，中文文档注释，真实调用点计数，不计 CLI/输出 | D-83 |
| Q-G2-6 | 平台层部分上屏 | **采纳推荐**：不做；窗口仍整帧 `present(&Canvas)`；win32/stub/X11 零改动 | D-89；F9 |
| Q-G2-7 | 首帧 / resize / 导航是否允许全量 | **采纳推荐**：允许，判据固定为 G2-P05；任何结构性变化全量并重置基准 | D-78 |
| Q-G2-8 | 降级阈值 | **采纳推荐**：alpha<1 / 非整数 / 无法对齐 / 脏区≥50% / 缺 D-80 API / API 异常任一命中即全量；不设性能数字 | D-84 |
| Q-G2-9 | CLI 是否切换 | **采纳推荐**：排除，登记 P1；`main.rs` 保持原样 | D-87；F11 |
| Q-G2-10 | 内部交付顺序 | **采纳推荐**：① 冻结基线+入口/统计钩子；② 页面级滚动；③ 容器级+wheel 协同；④ relayout 结算点+降级判据；⑤ 工具栏分层与红线全量复核。**映射为 §10 的 W01–W12 / T01–T05** | §10 |

### 7.1 需主理人知悉的条件性事项（当前无阻塞，触发时须裁定）

| # | 事项 | 触发条件 | 当前口径 |
| --- | --- | --- | --- |
| B-1 | 容器滚动增量宣称 | QA 判定 D-80 API 无法覆盖滚动条/嵌套容器，或主理人否决新增 API | 触发即容器降级全量、剥夺「容器走增量」宣称、G2-P03 判据失效（D-80 备选） |
| B-2 | `shell_canvas` 冻结范围解释 | 若主理人要求「连源码零 diff」以外的更严格冻结（含新增私有 helper 也不可） | 当前取最保守：逐字复制 helper、`shell_canvas` 零 diff（D-79） |
| B-3 | 工具栏复制 helper 的长期维护 | 若将来工具栏样式变更需改两处 | 本轮锁定；将来若允许抽取共享 helper，须主理人裁定解冻（D-79 备选） |

> 以上三项均**不阻塞开工**：按推荐默认值推进；若被推翻则按主理人裁定改并留痕。

---

## 8. 硬边界 C1–C8 验收落点

| # | 边界 | 本设计落实 | QA 机检方式 |
| --- | --- | --- | --- |
| C1 | 核心 crate `forbid(unsafe_code)`；unsafe 仅 win32(25)/schannel(14)；平台层零改动 | 仅改 `lib.rs`/`zl-engine`，均 `forbid(unsafe_code)`；无 X11 文件 | 白名单外 unsafe 0 处；`// SAFETY:` 计数 25/14 |
| C2 | 零新增依赖；`Cargo.lock` `source =` 157 行 | 不改任何 `Cargo.toml`/`Cargo.lock` | `git diff Cargo.lock` 的 `source =` 零变化；`cargo tree` 包名集合一致 |
| C3 | 全量 2299/0/6 只增不减；冻结类型零 diff | 不碰 `TimelineKind`/`StepEvent::LayoutDependency`/`SemanticSnapshot` | 遍历全部 `test result:` 行求和；冻结文件 diff 审查 |
| C4 | 10 页 PNG 逐字节一致；不得静默改基线 | 新入口不改 `shell_canvas`/CLI；每阶段跑 PNG 检查点 | 未设 `UPDATE_SNAPSHOTS` 跑 `render_regression` 1/1；逐字节比较 |
| C5 | 外壳既有行为测试零回退；`render()==shell_canvas()` 断言保留 | 冻结两函数；不改测试夹具 | `qa_m2_shell`/`browser_shell`/`qa_address_bar*`/`wheel_container`/`qa_indep_scroll`/`qa_l1_scroll` 逐条绿 |
| C6 | 增量与全量逐像素相等；其余路径必须增量 | D-90 oracle；三方交叉；仅首帧/resize/导航/降级允许全量 | 变化像素 ⊆ 脏区；无鬼影/变暗/丢条 |
| C7 | 范围锁定 12 P0；不夹带代理/M9/后两组/X11/CLI/平台部分上屏；`render(&self)`/`shell_canvas()` 冻结；`Page` 既有签名零改 | D-77/D-87/D-89；§3「零改动」清单 | 公开接口 diff 审查；范围外文件 `git diff` 为空 |
| C8 | 简体中文；公开只读钩子、真实调用点计数；三方交叉缺一不可 | D-83/D-86；§4.2 中文注释 | 新增文件抽查；`paint_stats` 返回值 + 代理计数 + 脏区面积三方一致 |

---

## 9. 依赖包（Required Packages）

**本轮零新增依赖。** 沿用既有 workspace 依赖，无版本或来源变更：

```
# 仅列出本设计直接用到的既有依赖（均为 workspace 内自有 crate，零第三方新增）
zl-engine.workspace  = true   # Page::repaint_region / container_scroll_entries
zl-paint.workspace   = true   # paint_tree_region_scrolled（已存在）
zl-text.workspace    = true   # TextEngine trait（QA 计数代理）
zl-geom.workspace    = true   # Rect（已由 zl-engine 重导出）
zl-platform.workspace = true  # Window::present（零改动）
# 两枚存量闭包仅维持现状，不引入新任务：
wasmi        = "=0.32.3"   # 仅 zl-wasm
boa_engine   = "=0.22.0"   # 仅 zl-js-boa
```

**不得**新增任何 crate、不得改 `Cargo.lock` 的 `source =` 行（157 行）。

---

## 10. 有序任务列表（按依赖顺序，工程师照此实现）

> **粒度说明**：按项目硬上限组织为 **5 个顶层任务 T01–T05**（对应 Q-G2-10 五阶段），每任务内含 2–3 个有序工作项，共 **12 个工作项 W01–W12**；每项均给出编号、任务名、对应 P0、文件、依赖、优先级、QA 可判定验收判据、新增/修改标记。T01 承担「项目基础设施」角色（冻结基线 + 入口骨架 + 统计钩子一次做完）。

### T01 — 基础设施：冻结基线、增量入口骨架与统计钩子

| 工作项 | 任务名 | 对应 P0 | 文件（相对路径） | 依赖 | 优先级 | 新增/修改 |
| --- | --- | --- | --- | --- | --- | --- |
| W01 | 冻结基线快照与不可变契约核查 | G2-P01、G2-P12 | `crates/zhulong/src/lib.rs`、`crates/zhulong/tests/qa_m2_shell.rs` | 无 | P0 | 修改 |
| W02 | `PaintStats` 结构 + `paint_stats()` + 7 私有字段 | G2-P09 | `crates/zhulong/src/lib.rs` | W01 | P0 | 修改 |
| W03 | `compose_toolbar` 逐字复制 + `render_incremental` 首帧全量骨架 | G2-P01、G2-P05、G2-P06 | `crates/zhulong/src/lib.rs` | W01/W02 | P0 | 修改 |

- **T01 验收（QA 可判定）**：① `render()` 与 `shell_canvas()` 逐字节相等断言通过；② 首帧 `render_incremental()` 与 `render()` **逐字节相等**，`full_paints==1`、`last_path=="full_paint"`、`region_paints==0`、`skipped==0`；③ `paint_stats()` 在不可变绑定上可读；④ `git diff` 显示 `render`/`shell_canvas` 函数体零 diff、无 `RefCell`、无新增依赖。
- **PNG 检查点 P-1**：跑 `render_regression`（未设 `UPDATE_SNAPSHOTS`）1/1 通过、10 页 PNG 逐字节零变化；全量套件 ≥2299/0/6。任一变化→立即停、上报（D-90）。

### T02 — 页面级滚动增量（含降级判据）

| 工作项 | 任务名 | 对应 P0 | 文件 | 依赖 | 优先级 | 新增/修改 |
| --- | --- | --- | --- | --- | --- | --- |
| W04 | `self.scroll != painted_scroll` 判脏分支 + `set_scroll(prev=painted_scroll)` | G2-P02 | `crates/zhulong/src/lib.rs` | T01 | P0 | 修改 |
| W05 | 降级判据表实现（alpha/非整数/≥50%/无法对齐/API 异常 → 全量 + `full_fallback`） | G2-P08 | `crates/zhulong/src/lib.rs` | W04 | P0 | 修改 |

- **T02 验收**：① 整数滚动帧 `region_paints≥1`、`full_paints` 不增、`last_path=="region_scroll"`、脏区面积 < 视口；② 结果与全新 `Page::load(同 HTML)` 全量逐像素相等（含 fixed/overflow/CJK）；③ 滚到边界 `skipped+1`、未到边界必重绘；④ 亚像素/半透明/≥50% 例走 `full_fallback` 且逐像素相等。
- **PNG 检查点 P-2**：同 P-1。

### T03 — 容器级滚动增量与 wheel 协同（关键）

| 工作项 | 任务名 | 对应 P0 | 文件 | 依赖 | 优先级 | 新增/修改 |
| --- | --- | --- | --- | --- | --- | --- |
| W06 | `Page::repaint_region` + `container_scroll_entries` 加法式 API | G2-P03、G2-P04 | `crates/zl-engine/src/lib.rs` | T01（接口契约） | P0 | 修改 |
| W07 | 容器偏移快照比对 + clip 文档→视口脏区 + 滚动条区并入 | G2-P03、G2-P07 | `crates/zhulong/src/lib.rs` | W06/W04 | P0 | 修改 |
| W08 | 页面/容器叠加一致性 + 链式滚动不回退 | G2-P03 | `crates/zhulong/src/lib.rs` | W07 | P0 | 修改 |

- **T03 验收**：① 指针在容器上 `wheel()` 后走 `region_container`，`relayout_dirty()==ZERO` 也不跳过；② 容器 clip 灰条 `rgb8(222,222,222)` 位置/颜色与全量一致、`m2-overflow.png` 零字节变化；③ 容器 y=80 + 页面 y=20 叠加时绘制/命中/链接三者一致且逐像素相等；④ `wheel_container` 4 例、`qa_indep_scroll`、`qa_l1_scroll` 逐条不变；⑤ 若 D-80 被否决则容器降级全量并按要求剥夺宣称（B-1）。
- **PNG 检查点 P-3**：同 P-1，且 `m2-overflow.html.png` 单独逐字节比对。

### T04 — relayout 结算点与失败降级闭环

| 工作项 | 任务名 | 对应 P0 | 文件 | 依赖 | 优先级 | 新增/修改 |
| --- | --- | --- | --- | --- | --- | --- |
| W09 | `relayout_dirty` 结算分支（ZERO→skipped、非 ZERO→repaint_region） | G2-P04 | `crates/zhulong/src/lib.rs` | T03 | P0 | 修改 |
| W10 | 结构性变化 generation bump（导航/resize/样式表重载）+ 基准重置 | G2-P05 | `crates/zhulong/src/lib.rs` | W09 | P0 | 修改 |

- **T04 验收**：① 内核侧 QA 造文本/属性/插入/删除四类变更，结算点与全量逐像素相等，漏 `flow_rect`/clip 即失败；② 空转 `revision` 未变返回 ZERO → `skipped+1`、画布不变；③ 首帧/含 `resize`/`navigate_to`/`reload`/`go_back`/`go_forward`/`home` 各例 `full_paints` 恰 +1 且与 `shell_canvas()` 同状态逐字节相等；④ 导航后状态提示语/地址栏编辑态叠加正确。
- **PNG 检查点 P-4**：同 P-1。

### T05 — 红线全量复核与 QA 独立验收

| 工作项 | 任务名 | 对应 P0 | 文件 | 依赖 | 优先级 | 新增/修改 |
| --- | --- | --- | --- | --- | --- | --- |
| W11 | QA 独立对抗验收：`TextEngine` 计数代理 + 脏区面积 + 统计三方交叉 | G2-P09、G2-P11 | `crates/zhulong/tests/qa_g2_incremental.rs`（新增） | T04 | P0 | 新增 |
| W12 | 红线守门：C1–C8、CLI 排除、10 页 PNG、冻结类型、覆盖表追记 | G2-P10、G2-P12 | `crates/zhulong/tests/qa_g2_incremental.rs`、全仓 | W11 | P0 | 新增 |

- **T05 验收**：① QA 自造对抗向量（不复用工程师样例）复验 G2-P01～P11，判 `ROUTE: NoOne`；② 计数代理线段数 `0 < region < full` 且夹具露出边条放文本；③ 全量 ≥2299/0/6、冻结类型零 diff、`Cargo.lock` `source =` 157 行、unsafe 25/14；④ CLI 用例逐条不变；⑤ 覆盖表 8 项已在设计留追记（§0.1）。
- **PNG 检查点 P-5（最终）**：未设 `UPDATE_SNAPSHOTS` 跑 `render_regression` 1/1、10 页逐字节零变化；任一变化判失败。

### 任务依赖图（Mermaid）

```mermaid
flowchart LR
    T01["T01 / 基础设施<br/>W01-W03"] --> T02["T02 / 页面级滚动<br/>W04-W05"]
    T01 --> T03["T03 / 容器级滚动<br/>W06-W08"]
    T02 --> T03
    T03 --> T04["T04 / relayout + 降级<br/>W09-W10"]
    T01 --> T04
    T04 --> T05["T05 / 红线复核 + QA<br/>W11-W12"]
    W06["W06 Page 加法式 API"] -.接口契约.-> T01
```

> 依赖最小化原则：W06 只依赖 T01 的接口契约，可与 T02 并行开工；T05 的 QA 验收在所有实现任务之后。

---

## 11. 共享知识（Shared Knowledge，跨文件必须遵守）

1. **冻结契约**：`render(&self)` / `shell_canvas()` 签名、行为、逐字节输出零改动；`Page` 18+ 既有公开方法零删改；新增一律加法式。
2. **坐标单一口径**：视口 = 文档 − scroll；文档 = 视口 + scroll；`relayout_dirty` 的 scroll-0 视口先 `-scroll`；`repaint_region` 内部 `+scroll` 还原；`clamp` 不 wrap；子层 `view = −Σ祖先容器偏移` 由引擎处理（D-82）。
3. **判脏键**：页面滚动用 `self.scroll != previous`；`set_scroll` 的 `prev_scroll` 恒为 `painted_scroll`；容器偏移变化独立检测，不因 `Rect::ZERO` 跳过（D-81/D-85）。
4. **先清底、只画一次**：所有区域重绘必须先以背景色填同矩形，再调一次 `paint_tree_region(_scrolled)`；避免 M4 已修的「fixed 鬼影 / 字形二次合成变暗」回归。
5. **统计真实性**：计数只在真实全量/区域绘制调用点；纯 `render()` 与 CLI 不计数；`skipped` 仅真正零变化 +1；路径标签取值固定（§5.3）。
6. **全量 oracle**：同一 HTML 全新 `Page::load` 的全量 `render()`/`shell_canvas()` 是唯一裁判；机械判定「变化像素集合 ⊆ 返回脏区」；禁止 `UPDATE_SNAPSHOTS` 消化差异。
7. **状态标签**：`last_path` 用稳定英文枚举值（`full_paint`/`full_fallback`/`region_scroll`/`region_container`/`region_relayout`/`skipped`/`idle`），其语义在中文文档注释中说明；错误/提示文本一律简体中文，不裸写枚举名。
8. **分层边界**：工具栏与内容分层；`blit_canvas` 偏移恒 `(0, TOOLBAR_HEIGHT=48)`；内容脏区不得越过 y=48；地址栏编辑/失焦不触发内容重绘。
9. **基线纪律**：每阶段跑 PNG 检查点；任一字节变化立即停并上报，不静默改；降级属预期，不删测试、不降断言。
10. **范围纪律**：12 条 P0 之外零改动；代理/M9/后两组/X11/CLI 增量/平台部分上屏均不在本轮。
11. **测试范式**：像素比较用 `Canvas::rgba8()` 逐字节（跨机不依赖 PNG 编码器）；纯色用 `read_pixel` 精确断言，不拿抗锯齿文本像素做精确值断言（沿用 §9.9）。

---

## 12. 基线保护与停止线

| 检查点 | 时机 | 判定 | 失败处置 |
| --- | --- | --- | --- |
| P-1 | T01 完成 | `render_regression` 1/1、10 页 PNG 逐字节零变化；`render()==shell_canvas()` 首帧相等 | 立即停、定位、上报主理人 |
| P-2 | T02 完成 | 同 P-1；页面滚动像素一致 | 同上 |
| P-3 | T03 完成 | 同 P-1；`m2-overflow.html.png` 单独零字节变化 | 同上 |
| P-4 | T04 完成 | 同 P-1；导航/resize 与全量逐字节相等 | 同上 |
| P-5 | T05 完成（最终） | 全量 ≥2299/0/6、冻结类型零 diff、`Cargo.lock` 157 行、unsafe 25/14、CLI 用例绿 | 同上；不得以 `UPDATE_SNAPSHOTS` 消化 |

**完成判定**（承接 PRD §8）：12 条 P0 逐条通过；C1–C8 成立；全量 ≥2299/0/6 只增不减；8 项覆盖关系已留追记（§0.1）；QA 自造对抗向量判 `ROUTE: NoOne`；10 问均有默认值记录（§7）；交付物只有第二组。

---

## 13. Anything UNCLEAR（假设与未决）

1. **QA 计数代理的线段数口径**：`TextEngine::draw_styled` 默认转调 `draw`；代理必须在**代理层**对各方法计数一次并转调 `inner`，避免默认实现二次计数（F10/D-86）。夹具须在露出边条放文本保证 `region` 计数 > 0，否则「0 命中假绿」。
2. **降级判定的 `脏区≥50%` 面积基准**：以「内容画布面积 `width × content_height`」为分母；容器分支以「容器 clip 视口矩形面积」与该分母比较。QA 用整数位移夹具证明 region 路径可达，亚像素夹具证明降级可达。
3. **`repaint_region` 非整数/半透明处理**：本设计让外壳先降级（D-84），`repaint_region` 本身不做隐式全量；若 QA 直接对内核调该 API 传入非整数 scroll，行为等同于 `paint_tree_region_scrolled`（文档坐标换算仍成立），但**不承诺**像素一致——需在 QA 文档中写明入口约束。
4. **`reload_stylesheets` 外壳入口**：当前外壳 `src/` 无调用方（F7）；本设计在其将来接入时 bump generation，本轮不造入口（Q-G2-4/P1-G2-P15）。
5. **多容器同时滚动**：`wheel()` 单次只滚动一个容器（到头余量交页面），快照比对按变化节点逐个处理；若 QA 造「一次事件多个容器偏移变化」，当前外壳路径不可达，属后续组候选。
6. **提速数字**：本轮不写任何「快 xx 倍 / 省 xx ms」（P2-G2-P22）；验收只看路径、计数与逐像素相等。
7. **主理人条件性裁定**：B-1（容器增量宣称）/ B-2（冻结范围解释）/ B-3（helper 长期维护）当前按默认推进，触发时须裁定（§7.1）。

---

> 本设计**不改任何代码或其他文档**；覆盖关系只在此登记，历史原文由主理人在收尾时按惯例另记指针。
