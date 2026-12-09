# 烛龙「CSS 布局补齐（第一组）」增量架构设计与任务分解

| 项目 | 内容 |
| --- | --- |
| 文档版本 | v1.0（2026-12-08） |
| 作者 | 高见远（架构师） |
| 文档性质 | **增量架构设计 + 任务分解**。唯一需求真相源为 `docs/16-layout-prd.md`；上位文档 `docs/00-overview.md`、`docs/01-prd.md`、`docs/02-architecture.md`、`docs/03-progress.md` 的历史原文**一律不改写**，本文只留追记。 |
| 代码基线 | M0–M8 + M6B 全部完成；`2230 通过 / 0 失败 / 6 忽略`；30 个自有 crate + 两枚已批准第三方闭包；`Cargo.lock` 中 `source =` **157 行**；真 `unsafe` 只在 `zl-platform/src/win32.rs`（25）与 `schannel.rs`（14），合计 39 处 `// SAFETY:`。 |
| 本轮新增依赖 | **无**。所有新增类型均为 workspace 内 Rust 代码；不改任何 `Cargo.toml` 依赖行，`Cargo.lock` 零 diff。 |
| 交付范围 | 第一组三项：① 表格布局 B09；② flex reverse + `align-self` / R21（R15）；③ 容器内滚动 v1（R14）。**后三组（GUI 增量 API、字体文本、浏览器小功能）、代理、M9、X11 一律不夹带。** |
| 交付顺序 | **T → F → S**（PRD Q-L1-9 采纳）：表格先落地并验 PNG，再 flex，最后滚动容器；任一阶段发现 10 页 PNG 回退**立即停**。 |
| 裁定编号 | 历史最高 **D-54**（M6B 收尾）。本文新增裁定自 **D-55** 起，至 **D-76** 止。 |
| 语言 | 简体中文（文档、注释、CLI 输出、错误文本一律简体中文）。 |

> **本文只做设计**：不改任何 `.rs`、`Cargo.toml`、测试或其他文档；`docs/class-diagram.mermaid` / `docs/sequence-diagram.mermaid` 为历史产物，**不覆盖**，本轮两张 Mermaid 图只嵌在本文第 5、6 节。

---

## 1. 用户裁定落地、两处事实纠偏与覆盖追记

### 1.1 四条最高裁定（不可推翻）

| 编号 | 内容 | 本文落点 |
| --- | --- | --- |
| U-L1-1 | 不用代理、不动 M9，完善内核渲染与解析（当前主线） | §2.1；§8 C6 |
| U-L1-2 | 四组方向全选，但**一组一组做、先做透一组** | §0 交付范围；D-74 |
| U-L1-3 | 第一组 = 表格 + flex reverse/`align-self` + 容器滚动，三项从欠账提升为 P0 | §9 任务列表 |
| U-L1-4 | 代理接线与 M9 云端明确不做 | §8 C6；§13 |

### 1.2 两处事实纠偏（必须写进设计，禁止按旧文档假设）

**（1）`align-self` 全仓 `.rs` 零命中。** 本设计已逐文件复核：

- `crates/zl-css/src/flex.rs:62-76` 只有 `AlignItems` 枚举；`148-163` 只有 `p_align_items`；**没有** `AlignSelf` 类型与 `p_align_self`。
- `crates/zl-css/src/style.rs:9` 的 `use crate::flex::{...}` 不含 `AlignSelf`；`:167` 只有 `align_items: AlignItems`；`:208` 只有 `align_items: AlignItems::Stretch`；`:793` 的 `longhands!` 表只有 `("align-items", …)`。
- `crates/zl-css/src/lib.rs:15` 的再导出只列 `AlignItems, FlexDirection, FlexWrap, JustifyContent`。
- `crates/zl-layout/src/flex.rs:146,149` 只读 `style.align_items`（容器），不读 item 的覆盖值。

**结论**：架构 R15 原文（§10 第 2996 行）「已核对 `zl-css` 解析齐全」**只对 reverse 三个值成立，对 `align-self` 不成立**。L1-F03 必须包含「枚举定义 + 解析器 + `Style` 字段 + `Style::INITIAL` + `inherited()` 不继承 + `longhands!` 登记 + `lib.rs` 再导出 + `to_json` + 布局消费」**全链路**，任何只改布局侧的实现一律判不通过（D-61）。

**（2）平台 `Event::MouseWheel { delta }` 无光标坐标。** 本设计复核：

- `crates/zl-platform/src/lib.rs:114-118`：变体只有 `delta: i32`（注释「向上滚动为正」），没有 `x/y`。
- `crates/zhulong/src/lib.rs:607`：`BrowserShell::wheel(&mut self, delta: i32)`；`:1262` 的事件分派仅 `Event::MouseWheel { delta } => repaint = shell.wheel(delta)`。

**结论**：把滚轮路由到「鼠标下的容器」必须改平台公开事件与外壳，属后续组。**容器滚动 v1 只走内核 API，不进入外壳 `wheel()` / `key()` 路径**（架构 §7.11.1 Q2 继续有效，D-71）。外壳既有 20 条 `wheel/clamp` 行为断言零回退。

### 1.3 PRD §1.2 十七项覆盖关系追记（历史原文不改写）

| # | 旧文档位置（摘要） | 本文追记位置 |
| --- | --- | --- |
| 1 | `02-architecture.md` §7.2 裁定 1（第 1877 行）B09「接受，本轮范围外」 | §1.4 D-56；§3.2 |
| 2 | `02-architecture.md` §7.2 任务表 B09（第 1866 行）`table.rs` 未创建 | §4.1 新增 `table.rs`；T02/T03 |
| 3 | `02-architecture.md` §7.2 裁定 4（第 1880 行）reverse 已知限制 | §3.5；D-63；T05 |
| 4 | `02-architecture.md` §10 R15（第 2996 行）「同批补齐」 | §1.2（1）；D-61；T04 |
| 5 | `02-architecture.md` §10 R21（第 3002 行）stretch 覆盖显式交叉尺寸 | §3.6；D-64（含历史断言显式裁定） |
| 6 | `02-architecture.md` §10 R14（第 2995 行）「给 Fragment 加偏移」建议 | §3.9 采用 Page 侧表（D-66），**不**给 `Fragment` 加字段 |
| 7 | `02-architecture.md` §11 N16（第 3039 行）补齐窗口排期 | D-74：T→F→S，同批交付 |
| 8–10 | `00-overview.md` 第 26/58/84 行 M2 延后与事实 | §1.2；§0 交付范围 |
| 11–12 | `07-m0-m5-open-issues.md` §一 第 8 行 / 建议顺序第 6 条 | §9 任务 T01–T12；无跨里程碑混入 |
| 13–14 | `03-progress.md` 第 82/276 行「不能」与下一步建议 | §14 完成判定；X11 与本地首页外链仍顺延 |
| 15 | `03-progress.md` 第 141 行「容器内滚动不支持」 | §3.9–3.11 内核 API 级 v1；外壳未接边界继续有效 |
| 16 | `02-architecture.md` §7.11.1 Q2（第 2767 行）外壳不接增量 API | D-71；T09 验收① |
| 17 | `02-architecture.md` §9.10 第 4 条（第 2974 行）滚动是视图变换 | §3.10 逐片段视图变换叠加在页面偏移之上 |

### 1.4 本设计新增裁定汇总（D-55 起）

| 编号 | 主题 | 裁定摘要 |
| --- | --- | --- |
| **D-55** | 表格片段表达（Q-L1-1） | **新增** `FragmentKind::{Table,Row,Cell}` 三个显式变体；`Fragment` 公开字段零删改；`dump()` 映射 `table/row/cell` |
| **D-56** | 表格识别口径 | 按**元素标签**（`table`/`tr`/`th`/`td`，行组 `thead/tbody/tfoot` 穿透但不穿嵌套 table），不改 UA 的 `display:block` |
| **D-57** | span 夹取（Q-L1-5） | `0`/负数/非整数→`1`；`colspan` 夹到剩余列，`rowspan` 夹到剩余行；全程有限值 |
| **D-58** | `th` 样式落点（Q-L1-3） | 进 `zl-css/src/ua.rs`；规则数断言 `17 → 18`；加粗沿用 R13 合成加粗，不加载真实粗体 face |
| **D-59** | 表格 PNG 基线（Q-L1-4） | `examples/m2-table.html` + 独立快照目录 `tests/snapshots/layout_l1/`，**不进** 10 页 `PAGES` |
| **D-60** | 表格算法接口 | 两遍法（槽位网格 → 行高/跨行高）；单元格内容走既有 `Layouter::block()`，复用 B11/盒模型 |
| **D-61** | `align-self` 全链路 | 按 §1.2（1）纠偏：类型/解析/字段/`INITIAL`/`inherited`/longhand/再导出/布局消费缺一不可 |
| **D-62** | `AlignSelf` 取值面 | `Auto, Start, Center, End, Stretch, Baseline`；`flex-start/start`→Start；`flex-end/end`→End；`baseline` 按起点（L1-F05 列 P1） |
| **D-63** | reverse 算法 | **逻辑位置正向算一遍 + 物理坐标单次镜像**；`Line.items` 保 DOM 顺序；justify 不重复反转 |
| **D-64** | R21 `cross_size` 与历史断言 | 仅「有效对齐 = Stretch **且**交叉轴尺寸为 `auto`」才拉伸；`qa_m2.rs:333-334` 旧断言按 L1-F04 显式作废并替换为规范断言，禁止静默删/改弱 |
| **D-65** | `to_json`（Q-L1-7） | 导出 `align_self`，键位在 `align_items` 之后、`gap` 之前；断言失败处置流程见 §3.8 |
| **D-66** | 滚动偏移存储（Q-L1-2） | 存 `Page` 侧 `ContainerScroll = HashMap<NodeId,(f32,f32)>`；`LayoutTree` 保持纯布局产物；`zl-layout` 提供类型别名 |
| **D-67** | 滚动 API 命名 | `set_container_scroll` / `container_scroll` / `scroll_range` 三方法加法式新增；18 个旧方法零改动 |
| **D-68** | 可滚范围 | `max = (内容并集边 − clip 边).max(0)`；`hidden` 恒 `(0,0)`；`visible` 无 clip 不参与 |
| **D-69** | 滚动条 v1（Q-L1-6） | 保持 B07 全高 10px 灰条 `rgb8(222,222,222)`；基于**未滚动**内容算，固定 clip 右缘，不随位移、不显示滑块比例 |
| **D-70** | 绘制/命中同源换算 | 统一公式 `viewport = doc + tx + view`；`view = −Σ容器偏移`；子层 `view_child = view − 本偏移`；clip 同坐标系相交 |
| **D-71** | 外壳边界（纠偏 2） | 容器滚动**不进** `wheel()`/`key()`；QA 断言外壳既有测试恒绿 |
| **D-72** | 增量安全门（Q-L1-8） | 文档级发现表格标签或旧树含 `Table/Row/Cell` 片段即整树降级；跨格片段禁止复用 |
| **D-73** | 脏区与偏移表维护 | 仅改容器偏移 → `relayout_dirty()` 返回 `Rect::ZERO`；重绘走全量 paint 或以容器 clip 为脏区；relayout 后过滤失效 node |
| **D-74** | 交付顺序（Q-L1-9） | T→F→S；任一阶段 10 页 PNG 回退立即停、上报、不静默改基线 |
| **D-75** | 历史裁定处置 | R14/R15/R21 以「关闭」留追记；裁定原文只留追记不改；旧断言变更须 D 编号显式裁定 |
| **D-76** | 测试与基线口径 | 几何 `near()` 0.05px；既有 10 页 PNG 逐字节 0 差；新夹具基线一次性显式生成并提交；2230/0/6 只增不减 |

---

## 2. 实现方案（难点与技术选型）

### 2.1 总体判断：补齐 + 接线，不是重写布局引擎

PRD §11 已明确「信任既有能力」。本设计的三条主线分别是：

1. **表格**：新增一个纯布局模块 `table.rs`，**复用** `Layouter::block()` 作为单元格内容测量器（自动获得 B11 断行、padding/border 盒模型、嵌套包含块），只在 `children()` 增加一个按标签的分派分支。
2. **flex**：在既有 `flex_children` 的行/交叉轴循环里补三处逻辑（镜像、`align_self` 选择、`cross_size` 判定），**不新建布局引擎**。
3. **滚动**：偏移存 `Page`，绘制/命中两侧各加一个 `view` 换算参数，新增三个公开 API 与两个「带滚动」自由函数，**旧签名全部保留为薄封装**。

架构模式维持现有 `Layouter`（不可变快照 + `RefCell` 仅用于定位盒登记）与 `Page`（解析→样式→布局→绘制的不可变流水线）；不引入 MVC/MVVM 等新范式。

### 2.2 核心难点与对策

| 难点 | 根因（代码事实） | 对策 | 裁定 |
| --- | --- | --- | --- |
| 表格片段与既有 4 种 `FragmentKind` 共存 | `lib.rs:179-184` 的 `Display` match 是穷举；`intrinsic_width` 用 `_` 兜底 | 加 3 变体 + 更新 `Display` 映射；`Fragment` 字段只增不删（本轮其实**零字段改动**） | D-55 |
| `rowspan` 跨行高依赖尚未算出的行高 | 行高来自单元格内容测量，跨行格要覆盖多行 | **两遍法**：先定槽位网格，再测行高，最后按起始行累加跨行高 | D-60 |
| 表格识别不能靠 computed display | `ua.rs:8-15` 把 table 系全设 `display:block` | 按 `dom.tag()` 识别；`thead/tbody/tfoot` 穿透；`display:none` 仍先过滤 | D-56 |
| flex main 反转易与 justify 重复反转 | `flex.rs:132` 的 `justify_offsets` 已是正向语义 | 正向算逻辑坐标，末尾单次物理镜像；`Line.items` 不重排 | D-63 |
| R21 修复会撞历史 QA 断言 | `qa_m2.rs:333-334` 把「显式 `height:10px` 被拉到 60」写成期望 | 显式裁定旧断言作废并换成规范断言；保留 start/end 断言；QA 独立复验 | D-64 |
| 容器滚动两侧漏加偏移就「看到≠点到」 | `paint_fragment`（`zl-paint:341`）与 `hit`（`zl-engine/paint.rs:101`）各有一套 dx/dy | 两侧共用 `viewport = doc + tx + view` 公式与同一份 `ContainerScroll`；加逐像素/逐命中对照测试 | D-70 |
| 滚动条位移会改 PNG 基线 | `zl-paint:393-410` 按 `child.rect.translate(ddx,ddy)` 算内容并集 | 内容并集改在**未滚动** doc 坐标算；条位置用容器 `tx + view`（不含自身偏移） | D-69 |
| 增量误复用跨格/滚动片段 | `incremental.rs:31-58` 只挡 flex/裁剪等 | 文档级门加表格标签 + 旧树片段类型检测；滚动由 `overflow.clips()` 已覆盖，显式登记 | D-72 |

### 2.3 否决方案记录（为什么不用别的）

| 否决方案 | 否决理由 |
| --- | --- |
| 表格：复用 `Block` + 新增角色字段 | 需要给 `Fragment` 加字段并改所有构造点；`dump()` 仍要按角色分支，收益不抵显式变体；且 QA 无法用 `kind` 直接断言 |
| 表格：按 computed `display:table` 识别 | UA 把 table 系设为 `block`，本轮不改 UA 的 display；按标签识别才不冲击 10 页基线 |
| 表格：`rowspan` 做「真正跨格内容重排」 | PRD §5 固定为「占位」；超范围实现会引发验收争议 |
| 滚动偏移存 `Fragment` 字段 | `Fragment` 是布局纯产物，`relayout_dirty` 会因滚动失效；`Page::paint` 需要统一传参，存 Page 更干净 |
| 滚动：把偏移塞进 `Page::set_scroll` | §9.10 第 4 条明确页面级语义不变；18 个旧方法不可改 |
| 滚动：外壳 `wheel()` 按鼠标坐标路由 | 平台事件无坐标（§1.2（2）），需改公开事件与外壳，属后续组 |
| `align-self` 只改布局侧 | 事实纠偏：解析与字段根本不存在，只改布局永不生效 |
| R21：改测试迁就实现 | 项目纪律：宁可暴露问题也不让实现迁就测试；旧断言按 D-64 显式裁定 |

---

## 3. 关键技术设计

### 3.1 表格片段表达与 `dump()`（D-55，Q-L1-1）

**决定：新增显式变体。** 在 `crates/zl-layout/src/lib.rs:39-48` 的 `FragmentKind` 追加三项：

```rust
pub enum FragmentKind {
    Block, AnonymousBlock, InlineBox, Text,
    /// 表格盒（由 <table> 生成）
    Table,
    /// 行盒（由 <tr> 生成，含行组穿透）
    Row,
    /// 单元格盒（由 <td>/<th> 生成）
    Cell,
}
```

- **加法式**：既有四变体顺序与语义不变；`Fragment` 的 11 个公开字段（`kind/node/style/rect/margin/padding/border/children/text/baseline/clip/flow_rect`）**零删改、零新增**。
- `fmt::Display for Fragment`（`lib.rs:176-202`）的穷举 match 补 `"table"` / `"row"` / `"cell"` 三个 6 字符宽字符串，保持 `kind:6` 对齐；`LayoutTree::dump()` 因此可直接区分表格与块，QA 用 `dump()` 文本断言「表格页至少出现 1 个 `table`、每 `tr` 一个 `row`、每 `td/th` 一个 `cell`」。
- `intrinsic_width`（`lib.rs:861-880`）已有 `_` 兜底，新变体自动走 `fragment_right`，**无需改动**。
- 增量安全门 `incremental.rs:98` 只复用 `FragmentKind::Block`，新变体天然不进入复用候选；另按 D-72 在文档级整树降级。

### 3.2 表格识别与两遍网格算法（D-56 / D-57 / D-60）

**识别入口**：`Layouter::children()`（`lib.rs:585`）在 flex 分支之前插入：

```rust
if node.and_then(|n| self.dom.tag(n)) == Some("table") {
    return self.table_children(node, style, width, x, y, cb, inherited_floats);
}
```

- `<table>` 自身的 margin/border/padding 仍走 `Layouter::block()`（`lib.rs:444`），`children()` 只产出 `Table` 片段的**子片段**；`Table` 片段的 `kind` 在 `block()` 里按标签覆写为 `FragmentKind::Table`。
- `tr` 收集：遍历 `<table>` 直接子节点，取 `tag == "tr"`；若遇 `thead/tbody/tfoot`（UA 为 `display:block`）则穿透其 `tr` 子节点；**遇到嵌套 `<table>` 立即停止穿透**，避免内层行混入外层网格。
- `display:none` 的节点（含 `col/colgroup`）在收集阶段就过滤，不生成盒子（L1-T01 ④）。
- `th/td` 由 `self.styles.get(node)` 取计算样式；`th` 的 UA 加粗/居中由 D-58 保证。

**网格与夹取**：

```
rows = 依上述规则收集的行
columns = max(1, max over rows of Σ declared_colspan(cell))     // 声明值，未夹取前先按 D-57 规范化
col_width = content_width / columns                              // f32，不取整
```

D-57 精确夹取顺序（对 `colspan` / `rowspan` 各调一次）：
1. 读 DOM 属性字符串；`parse::<i32>()` 失败、或 `<= 0` → `1`；
2. `colspan`：上限 = `columns - 当前起始列`，`clamp(1, 上限)`；
3. `rowspan`：上限 = `rows.len() - 当前行号`，`clamp(1, 上限)`；
4. 全程 `f32` 运算后断言 `Rect` 四字段 `is_finite()`；不 panic、不产生负尺寸或 NaN。

**两遍法**：

1. **第一遍（槽位）**：维护 `occupied: Vec<Vec<bool>>`（行×列）。逐行逐槽扫描，跳过已占列；为每个单元格记 `CellSlot { node, row, col_start, colspan, rowspan, style }`，并把对应列在 `rowspan` 行范围内标记为占用。
2. **第二遍（测量 + 定位）**：先测每个 cell 的内容尺寸——`self.block(0,0,Some(cell), &cell_style, ContainingBlock{ width: colspan*col_width, height: None }, &[])`，得到的 `Fragment.children` 即为按 B11 断行后的内容；该行的自然行高 = 本行**起始**单元格的内容外高最大值（被 `rowspan` 占位的槽位不再生成重复单元格）。行 `y` = 前序行高之和；单元格 `rect = Rect::new(content_x + col_start*col_width, row_y, colspan*col_width, Σ 本行至 rowspan 末的行高)`，再按既有盒模型加上 border/padding 得到边框盒。
3. 生成 `FragmentKind::Row`（`node = tr`）与 `FragmentKind::Cell`（`node = td/th`）；`flow_rect = rect`；`clip = None`（表格本身不参与 B07 裁剪）。`Flow.height` = 各行高之和，`LayoutTree.content_height` 由 `block()` 既有逻辑覆盖表底（L1-T01 ③、L1-T04 ④）。

**接口约束**：

- 长文本：单元格内容宽 = `colspan*col_width − padding.sum_h() − border.sum_h()`，直接喂给既有 `lines()`，断行由 B11 负责；断言任一文本片段 `rect.right() <= cell.content_rect().right() + 0.5`（L1-T04 ①）。
- 嵌套表格：cell 内容的 `block()` 递归进入 `children()`，遇到内层 `<table>` 标签再走 `table_children`，包含块宽度 = 外层 cell 内容宽（L1-T04 ②）。
- 显式 `padding/border/width`：完全沿用 `block()` 的 `clamp_dim` 与 `content_rect()`，本模块不另立盒模型（L1-T04 ③）。
- `colspan=2` 的 `rect.width == 2*col_width`；`rowspan=2` 的 `rect.height == 行高₁+行高₂`；被占槽位不生成第二份文本（L1-T03）。

### 3.3 `th` 默认样式落点（D-58，Q-L1-3）

在 `crates/zl-css/src/ua.rs:7-34` 的 `UA_STYLESHEET` 增加**一条**规则：

```css
th { font-weight: 700; text-align: center; }
```

- **必须同步**把 `ua.rs:49` 的规则数断言 `ua.rules.len() == 17` 改为 `18`。这是显式断言更新，不是迁就实现；更新理由写入 T01 验收备注。
- 作者样式与行内样式优先级高于 UA（既有层叠机制），`th { font-weight:400; text-align:left }` 可覆盖（L1-T02 ③）。
- `font-weight:700` 的绘制沿用 **R13 合成加粗**（`zl-paint:371`：把掩码水平膨胀 1/24 em），**不加载真实粗体 face**；`advance/metrics/shape` 不变（N15 继续有效）。
- 居中判定：`th` 的文本片段相对单元格**内容盒**水平居中，左右留白差 < 0.5px；`td` 不居中（L1-T02 ②）。

### 3.4 `th` 与 `td` 的 UA display 不改

`ua.rs:8-15` 保持 `table, caption, thead, tbody, tfoot, tr, th, td { display:block }` 与 `col/colgroup { display:none }` 原文不动。表格布局的触发完全由 `dom.tag()` 决定（D-56），因此 `10` 页 B10 基线中任何含块级标签的页面都不受影响。

### 3.5 flex reverse 的镜像算法（D-63）

改 `crates/zl-layout/src/flex.rs:108-180` 的排布循环。**核心约定：主轴与交叉轴都先按现有正向逻辑算出「逻辑坐标」，只在写入 `new_x/new_y` 时做一次物理镜像；`Line.items` 始终保持 DOM 顺序，绝不 `reverse()` 数组。**

记 `rev_main = style.flex_direction.is_reverse()`，`rev_cross = style.flex_wrap == FlexWrap::WrapReverse`；`main_inner` 为 L1-F01 容器主轴内容尺寸；`cross_extent = if align_cross > 0.0 { align_cross } else { (cross_cursor - gap).max(0.0) }`（遍历完所有行后得到，故镜像在行循环结束后统一做，或先算 `cross_extent` 再逐行放置）。

**主轴镜像**（对每个 item，逻辑边框盒起点 `logical_main = main_cursor + m.left|m.top`，尺寸 `main_size = bases[i] − main_margin`）：

```
main_start = if rev_main { main_inner - logical_main - main_size } else { logical_main };
```

**交叉轴镜像**（逻辑边框盒起点 `logical_cross = cross_cursor + cross_offset + m.top|m.left`）：

```
cross_start = if rev_cross { cross_extent - logical_cross - cross_size } else { logical_cross };
```

**写回**：

```
row:      new_x = x + main_start,  new_y = y + cross_start
column:   new_x = x + cross_start, new_y = y + main_start
f.rect = Rect::new(new_x, new_y, main_size, cross_size)
```

`justify_offsets`（`flex.rs:193-210`）与 grow/shrink **完全不改**，因此 `row-reverse + space-between` 得 `x=[280,140,0]`（L1-F01 ③），`wrap-reverse` 得 `y=[20,10,0]`（L1-F02 ①）。`Line.items` 保序 → `dump()` 树序稳定 → 增量对比键（`fragment_key`）不受影响。子片段平移、`baseline` 与 `clip` 的处理沿用 `flex.rs:166-175` 的 `(new_x - old_rect.x, new_y - old_rect.y)` 差值逻辑，镜像后自动生效。

`nowrap` 语义不变（L1-F02 ③）；`row-reverse + wrap` 组合不丢项、不重叠由 L1-F02 ② 的 QA 断言覆盖。

### 3.6 `align-self` 全链路与 `cross_size` 精确逻辑（D-61 / D-62 / D-64）

**新增类型**（`crates/zl-css/src/flex.rs`）：

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AlignSelf {
    #[default] Auto, Start, Center, End, Stretch, Baseline,
}
```

解析器 `p_align_self(v, _ctx)` 与 `p_align_items` 同形，增加 `auto` 分支；`stretch/flex-start|start/center/flex-end|end/baseline` 同名映射；非法值返回 `None`（计算样式保持 `Auto`）。

**全链路清单（缺一不可）**：

| # | 文件 | 改动 |
| --- | --- | --- |
| 1 | `zl-css/src/flex.rs` | `AlignSelf` 枚举 + `p_align_self` |
| 2 | `zl-css/src/style.rs:9` | `use` 增加 `AlignSelf, p_align_self` |
| 3 | `zl-css/src/style.rs:167` 附近 | `pub align_self: AlignSelf`（加法式字段） |
| 4 | `zl-css/src/style.rs:174-210` | `Style::INITIAL` 增 `align_self: AlignSelf::Auto` |
| 5 | `zl-css/src/style.rs:212-224` | `inherited()` **不**加入 `align_self`（保持 `Auto`），与非继承的 `align_items` 一致 |
| 6 | `zl-css/src/style.rs:760-797` | `longhands!` 增 `("align-self", false, align_self, p_align_self)` |
| 7 | `zl-css/src/lib.rs:15` | 再导出列 `AlignSelf` |
| 8 | `zl-css/src/style.rs:339-396` | `to_json` 增键（D-65） |
| 9 | `zl-layout/src/flex.rs:145-154` | 布局消费（`cross_size` / `cross_offset` 见下） |

**`cross_size` 精确逻辑**（替换 `flex.rs:145-154`，这是 R21 的收敛点）：

```rust
// ① 选出本 item 的有效交叉轴对齐：align_self != Auto 时覆盖容器 align_items
let effective_align = if styles[i].align_self == AlignSelf::Auto {
    style.align_items                     // 容器值兜底
} else {
    match styles[i].align_self {          // 枚举映射，Auto 分支不可达
        AlignSelf::Start | AlignSelf::Baseline => AlignItems::Start,
        AlignSelf::Center => AlignItems::Center,
        AlignSelf::End => AlignItems::End,
        AlignSelf::Stretch => AlignItems::Stretch,
        AlignSelf::Auto => unreachable!(),
    }
};

// ② 交叉轴尺寸是否为 auto：必须读「样式」，不能读测量后的 rect
//    （auto 高度的 cell 测出来也可能是非零内容高度）
let cross_is_auto = if row {
    styles[i].height == Length::Auto
} else {
    styles[i].width == Length::Auto
};

// ③ 唯一允许覆盖显式交叉轴尺寸的路径
let mut cross_size = if row { f.rect.height } else { f.rect.width };
if effective_align == AlignItems::Stretch && cross_is_auto {
    cross_size = cross_available;         // cross_available 已扣 cross_margin
}

// ④ 非 stretch 或显式尺寸时的偏移；Stretch 显式尺寸退化为起点，不二次居中
let cross_offset = match effective_align {
    AlignItems::Stretch => 0.0,
    AlignItems::Center => (cross_available - cross_size) / 2.0,
    AlignItems::End => (cross_available - cross_size).max(0.0),
    AlignItems::Start | AlignItems::Baseline => 0.0,
};
```

- **L1-F03 ②**：容器 `100×60; align-items:center`，a `20×10` 默认→`a.y=25`；b `align-self:flex-end`→`b.y=50`；c 无高 `align-self:stretch`→`cross_is_auto=true`→`c.y=0 && c.height=60`。
- **L1-F04 ①**：列向容器 `width:100px` 默认 stretch，a/b `width:10px`→`cross_is_auto=false`→`width=10`；c 无宽→`width=100`。
- **L1-F04 ③**：`align-self:stretch` 只拉伸交叉轴尺寸为 `auto` 的 item，与上同判据。
- `AlignSelf::Baseline` 映射到 `AlignItems::Start`（与 `AlignItems::Baseline` 现状口径一致，真基线列 P1 L1-F05）。
- `min/max` 交叉轴尺寸本轮**不新增**处理，沿用 `cross_available` 口径（避免超范围）。

### 3.7 历史断言变更的显式裁定（D-64，D-75）

**冲突点（已逐行核对）**：`crates/zl-layout/tests/qa_m2.rs:327-335` 的 `qa_flex_align_items_start_end_stretch`：

- `:329-330`（`flex-start` → `y=0`）与 `:331-332`（`flex-end` → `y=50`）**不受 R21 修复影响，必须逐字保留**。
- `:333-334`：`<span style='width:20px;height:10px'>` 在 `align-items:stretch` 下断言 `rect.height == 60`。该断言**编码了 R21 缺陷本身**（把显式 `height:10px` 拉到 60），与 L1-F04 ①「显式交叉轴尺寸不再被 stretch 覆盖」直接冲突，修复后必然失败。

**裁定**：

1. **不得改测试迁就实现**：本变更不是「测试迁就实现」，而是「旧断言把缺陷写成期望，按 P0 新规格更正」。工程师必须保留测试函数名与 start/end 两条断言；把 stretch 分支的夹具改为**交叉轴尺寸为 auto** 的 item（例如去掉 `height:10px`），断言仍为 `rect.height == 60`（这才是 CSS 规范行为），并**新增**一条独立测试断言「显式 `height:10px` + stretch → `height == 10`」。
2. 旧断言的替换必须在提交说明与 QA 报告中标注 `D-64 / L1-F04`，并由 QA 用**自造对抗向量**独立复验；禁止静默删除、禁止放宽容差、禁止只改期望值不改夹具。
3. `qa_m2_bugfix.rs:87-89` 使用 `align-items:flex-start` 隔离交叉轴，R21 修复后语义不变，**逐字保留、零回退**（L1-F04 ②）。
4. `qa_m2_round2.rs:143-146` 的 `r2_flex_stretch_with_margins` 中 item 无显式高度 → `cross_is_auto=true` → 仍拉伸到 60（扣 margin），**零回退**。
5. `examples/m2-flex.html` 逐元素核对：`.row/.between/.wrap` 的交叉轴均为 `height:auto`（`.wrap span` 的 `width:180px` 是主轴尺寸），修复后仍拉伸；`.col span` 有显式 `width:140px` 但 `.col` 声明 `align-items:center`（本就不拉伸）→ **`m2-flex.png` 预期 0 字节变化**。若实测有变化，按 C4 立即停并上报，不得更新基线掩盖。
6. 架构 §7.2 裁定 4、§10 R15/R21 原文保留；本轮关闭事实只在 §1.3 追记表登记。

### 3.8 `Style::to_json` 是否导出 `align_self`（D-65，Q-L1-7）

**断言面评估（已实测）**：

| 位置 | 断言内容 | 加键是否受影响 |
| --- | --- | --- |
| `zl-css/src/style.rs:1418-1426` | 两次 `Style::INITIAL.to_json()` 逐字节相同 | 否（键序固定即可） |
| `zl-css/src/style.rs:1428-1433` | `StyleTree::to_json` 按节点顺序、非元素为 `null` | 否 |
| `crates/zl-layout/tests/qa_m5_a10_to_json.rs:281-307`（Python 校验器） | `entry` 键序 `['node','style']`；对 `style` 只做**特定键**的类型/值抽查（`font_weight`/`z_index` 为整数，`font_size`/`flex_grow`/`flex_shrink`/`gap` 为浮点，颜色/边距键序），**无 `style` 全键列表断言** | 否 |
| `qa_m5_a10_to_json.rs:469-478` | `styles.json` 条目数、`node` 下标、`font_weight`/`font_size` 类型 | 否 |
| `zl-kernel/src/kernel.rs:1136` | `styled.styles().to_json(styled.dom())` 产出快照字段 | 否（加法式） |
| `zhulong/src/main.rs` CLI 命令 `open/render/dom/layout/...` | 不打印样式 JSON（`layout` 只 `println!("{}", page.layout())`） | 否 |

**决定**：导出 `align_self`，键位固定在 `align_items` 之后、`gap` 之前，值为 `format!("{:?}", self.align_self)`；非法输入保持 `"Auto"`。

**若断言失败的处置流程（强制）**：
1. 立即停止该任务，**不得删除或改弱任何既有断言**；
2. 记录失败断言的文件、行号、期望与实际输出，写进 QA 报告；
3. 上报主理人裁定：是「保留新键并更新对照基线（附显式更新记录）」，还是「`to_json` 不导出新键但 `Style` 仍保留字段」；
4. 方向性选择由主理人拍板，工程师不得自行决定。本轮评估结论是「不会触发」，故无需用户拍板（§13）。

### 3.9 容器滚动状态、API 与可滚范围（D-66 / D-67 / D-68，Q-L1-2）

**存储决定**：在 `Page` 增加**私有字段** `container_scroll: ContainerScroll`。`ContainerScroll` 类型别名定义在 `zl-layout/src/lib.rs`（复用已有的 `use zl_dom::NodeId`，**零新增依赖**）：

```rust
/// 容器滚动偏移表：键为可滚容器节点，值为文档坐标下 (dx, dy) 的正向滚动量。
pub type ContainerScroll = std::collections::HashMap<NodeId, (f32, f32)>;
```

- `LayoutTree` 保持纯布局产物：滚动**不写** `Fragment.rect/clip/flow_rect`；`relayout_dirty()` 不因滚动失效（`Page::paint` 统一传表）。
- `Page::from_styled` 初始化空表；`Page` 的 `#[derive(Clone)]` 自动克隆该表。

**三个新增公开方法**（18 个旧方法签名与行为零改动）：

```rust
/// 设置容器滚动；返回是否产生偏移变化。非可滚节点返回 false。
pub fn set_container_scroll(&mut self, node: NodeId, offset: (f32, f32)) -> bool;
/// 读取容器滚动偏移；未设置或节点不可滚时返回 (0.0, 0.0)。
pub fn container_scroll(&self, node: NodeId) -> (f32, f32);
/// 两轴可滚范围：((min_x, max_x), (min_y, max_y))；不可滚节点返回 ((0,0),(0,0))。
pub fn scroll_range(&self, node: NodeId) -> ((f32, f32), (f32, f32));
```

- `set_container_scroll` 先按 `node` 在 `self.layout.fragments()` 中找片段；仅当 `frag.clip.is_some()` 且 `frag.style.overflow ∈ {Auto, Scroll}` 才接受；再 `clamp` 到 `scroll_range`；`offset` 含 NaN/Inf 时按 `0` 处理；夹取后与既有值相同返回 `false`。
- `overflow:hidden` 有 clip 但范围恒 `((0,0),(0,0))`，设置 API 返回 `false`、不改几何（L1-S01 ③）。`overflow:visible` 无 clip，不参与。
- **可滚范围**（D-68）：取该片段**子片段 rect 的并集** `content`（文档坐标，文档坐标，不含滚动条矩形），`clip = frag.clip`；`max_x = (content.right() - clip.right()).max(0.0)`，`max_y = (content.bottom() - clip.bottom()).max(0.0)`，`min_x = min_y = 0.0`。L1-S01 ① 的夹具得 `clip=(0,0,100,50)`、`content=(0,0,100,200)` → `((0,0),(0,150))`；`(0,1000)` 夹到 `(0,150)`，负值夹到 `0`。
- 容器偏移**不改变** `content_size()` / `clamp_scroll()` / `LayoutTree` 几何——它只是绘制/命中的视图变换（§9.10 第 4 条）。
- **偏移表维护**（D-73）：`relayout()` / `relayout_dirty()` / `set_viewport()` 之后按 `node` 过滤：节点仍在布局树且仍可滚则保留，否则清除；过滤本身不产生脏区。

### 3.10 绘制与命中「同一次换算」（D-70）

**统一公式**（两侧逐字一致，避免一侧漏加）：

```
viewport = doc + tx + view
doc      = viewport - tx - view

tx    = -页面级 scroll（既有 paint_tree / hit_test 的 dx/dy 语义不变）
view  = -Σ 祖先容器滚动偏移  （fixed 子树的 tx 与 view 均归零，沿用 §9.10 第 3 条）
子层：view_child = view - 本容器偏移 c；tx_child = tx（不变）
裁剪盒：本片段 clip 先 translate(view) 进入「偏移后文档坐标」，再与传入的 inherited_clip 相交；
        传给子层的 inherited_clip 再 translate(-c) 进入子层坐标系。
```

**绘制侧**（`crates/zl-paint/src/lib.rs`）：

- 新增公开 `paint_tree_scrolled(tree, text, canvas, scroll, container_scroll: &ContainerScroll)`；既有 `paint_tree(...)` 保留原签名，内部以空表调用新函数。
- 新增公开 `paint_tree_region_scrolled(tree, text, canvas, scroll, region, container_scroll: &ContainerScroll)`；既有 `paint_tree_region` 同法薄封装。
- 私有 `paint_fragment` / `paint_children` 增加 `view: (f32,f32)` 与 `container_scroll` 两个参数：
  - `rect = frag.rect.translate(tx.0 + view.0, tx.1 + view.1)`；
  - `clip_doc = intersect(inherited_clip, frag.clip.map(|c| c.translate(view)))`；
  - `own_clip = inherited_clip.map(|c| c.translate(tx+view))`（只管自身背景/边框，与既有语义一致）；
  - 只有「有 clip 且 `overflow ∈ {Auto,Scroll}` 且表中命中该 node」时 `view_child = view - c`，否则 `view_child = view`；
  - 子层调用传 `clip_doc.translate(-c)`、`view_child`；文本/背景/边框/滚动条逻辑**不改**，只换坐标来源。
- 最终视口位置 = 文档位置 − 容器偏移 − 页面偏移（PRD §7），页面级 `set_scroll` 语义完全不变（D-67）。

**命中侧**（`crates/zl-engine/src/paint.rs`）：

- 新增公开 `hit_test_with_scroll(layout, x, y, scroll, container_scroll: &ContainerScroll) -> Option<Hit>`；既有 `hit_test` 保留原签名，以空表薄封装。
- 私有 `hit(...)` 增 `view` 与 `container_scroll` 参数：每个片段用 `doc_shift = (x - tx - view, y - tx - view)` 做 clip 与自身 rect 比较；子层用 `view_child`、`inherited_clip.translate(-c)` 递归。
- `Page::hit_test(x,y,scroll)` / `Page::link_at(x,y,scroll)` 改为调用 `hit_test_with_scroll(..., &self.container_scroll)`；`Page::paint` 改用 `paint_styled_with_scroll`（新函数，`paint_styled` 保留为空表薄封装）。
- `hit_test` 的层级排序仍严格用 `paint_z` 反向（`zl-engine/paint.rs:109`），顺序与绘制共用同一把尺子（§9.10 第 2 条）。

**可判定事实**：滚动 `(0,80)` 后视口 `(10,10)` 与 `(10,49)` 命中 `t`，`(10,50)` 不命中；页面 y=20 + 容器 y=80 叠加时，绘制内容、`hit_test`、`link_at` 三者给出同一结果（L1-S02 ①②④）。

### 3.11 滚动条固定与 10 页 PNG（D-69，Q-L1-6）

- `zl-paint/src/lib.rs:393-410` 的占位条只改**内容并集的坐标系**：在**未滚动 doc 坐标**里取 `frag.children` 的 rect 并集，再与 `frag.clip` 一起 `translate(tx+view)` 到视口；条宽 `SCROLLBAR_WIDTH = 10.0`，颜色 `rgb8(222,222,222)`，位置固定 clip 右缘（例 `x=90`），**不随内容位移**。
- `overflow:hidden` 不画条；`overflow:visible` 无 clip 不参与；不显示滑块比例、不响应拖动（L1-S04 列 P1）。
- 因为 `scroll=0` 且无容器偏移时 `tx+view = tx`，与既有逐字节口径完全一致，`examples/m2-overflow.html` 的 PNG **预期 0 字节变化**。QA 必须在未设 `UPDATE_SNAPSHOTS` 时跑 `render_regression` 1/1 通过。

### 3.12 增量安全门与脏区策略（D-72 / D-73）

- `crates/zl-layout/src/incremental.rs:31-58` 的 `reusable_document` 增加两条**文档级**降级判定：
  1. 任一节点的 `dom.tag(node) ∈ {table, tr, th, td, thead, tbody, tfoot}` → `false`；
  2. `prev.fragments()` 中任一 `kind ∈ {Table, Row, Cell}` → `false`（跨格片段永不复用）。
- 滚动容器已被既有 `style.overflow.clips()` 分支覆盖（`:41`），本轮在注释中显式登记「含滚动容器 → 整树降级」，不改变逻辑分支。
- `can_reuse`（`lib.rs:415-441`）只接受 `FragmentKind::Block`，新变体天然不进入候选；无须改节点级门。
- **仅改容器偏移**：`Page::relayout_dirty()` 返回 `Rect::ZERO`（无 DOM/样式/布局变化）；调用方必须走全量 `paint` 或以容器 clip 换算到视口后的矩形为脏区调 `paint_tree_region_scrolled`（先填底色、再一次性重绘，避免 M4 的「二次合成变暗」回归，L1-S03 ②③）。
- 与页面级 `set_scroll` 叠加时（`zl-engine/src/lib.rs:118-176`）：既有的整数平移快路径不变；容器偏移单独作为绘制参数参与，不写画布位移；QA 断言无 fixed 鬼影、无二次合成变暗。

### 3.13 测试策略与夹具（D-59 / D-76）

| 项 | 口径 |
| --- | --- |
| 表格夹具 | 新增 `examples/m2-table.html`（3 列 300px + `th` + `colspan=2` + `rowspan=2` + 长文本 + 嵌套表格），**不加入** `render_regression.rs` 的 10 页 `PAGES` |
| 表格快照 | `crates/zhulong/tests/snapshots/layout_l1/m2-table.png`（独立目录）；首版用 `UPDATE_SNAPSHOTS=1` 一次性生成并提交，原因写入 T03 验收记录；之后逐字节比较 |
| 几何断言 | QA 用 `lay()/frag(id)/near()` 范式（`qa_m2_round2.rs:17-44`）：`lay()` 以 `BitmapFont` 全量布局、`frag(id)` 按 DOM id 精确取片段、`near(a,b)=|a−b|<0.05px` |
| 像素断言 | 既有 10 页 + 表格基线：**逐字节 0 差**（`UPDATE_SNAPSHOTS` 未设）；`read_pixel` 用于定位具体坐标的纯色（滚动条灰、背景、色块）精确比较，不拿抗锯齿文本像素做精确值断言 |
| 自造向量 | QA 独立复验三项能力，不复用工程师夹具；对抗向量含非法 span 值、嵌套滚动、页面/容器双重滚动、非法 `align-self` 值 |
| 回归基线 | `CARGO_INCREMENTAL=0 cargo test --workspace --offline` ≥ **2230 通过 / 0 失败 / 6 忽略**，只增不减；冻结类型零 diff |
| 停止线 | 任一阶段 10 页 PNG 有字节变化 → 立即停、定位几何原因、上报主理人；不得用 `UPDATE_SNAPSHOTS=1` 消化 |

---

## 4. 文件清单（新增 / 修改）

### 4.1 新增文件

| 路径 | 用途 | 关联任务 |
| --- | --- | --- |
| `crates/zl-layout/src/table.rs` | 表格网格算法（两遍法、span 夹取、标签识别、嵌套接口） | T02 / T03 |
| `examples/m2-table.html` | 表格展示夹具（不进 10 页 `PAGES`） | T01 / T03 |
| `crates/zhulong/tests/snapshots/layout_l1/m2-table.png` | 表格独立 PNG 基线 | T03 |
| `crates/zl-layout/tests/qa_l1_table_geometry.rs` | 工程师表格几何自测（`lay()/frag()/near()`） | T03 |
| `crates/zl-layout/tests/qa_l1_flex.rs` | 工程师 flex 几何自测（reverse / align-self / R21） | T06 |
| `crates/zhulong/tests/qa_l1_scroll.rs` | 滚动 API、绘制/命中同源、增量等价自测 | T11 |
| `crates/zhulong/tests/qa_l1_redline.rs` | C1–C7 红线守门（依赖、unsafe、基线、签名） | T12 |

### 4.2 修改文件

| 路径 | 改动摘要 | 关联任务 |
| --- | --- | --- |
| `crates/zl-css/src/ua.rs` | 增 `th` 规则；规则数断言 17→18 | T01 |
| `crates/zl-css/src/flex.rs` | `AlignSelf` 枚举 + `p_align_self` + 单测 | T04 |
| `crates/zl-css/src/style.rs` | 字段 / `INITIAL` / 不继承 / longhand / `to_json` | T04 / D-65 |
| `crates/zl-css/src/lib.rs` | 再导出 `AlignSelf` | T04 |
| `crates/zl-layout/src/lib.rs` | `FragmentKind` 三变体 + `Display` 映射；`mod table`；`children()` 标签分派；`ContainerScroll` 别名 | T01 / T02 / T07 |
| `crates/zl-layout/src/flex.rs` | main/cross 镜像；`align_self` 消费；`cross_size` 精确逻辑 | T05 |
| `crates/zl-layout/src/incremental.rs` | 表格/滚动整树降级判定 + 注释登记 | T10 |
| `crates/zl-paint/src/lib.rs` | `paint_tree_scrolled` / `paint_tree_region_scrolled`；`view` 参数；滚动条固定坐标 | T08 |
| `crates/zl-engine/src/paint.rs` | `paint_styled_with_scroll` / `hit_test_with_scroll`；`hit` 的 `view` 参数 | T08 / T09 |
| `crates/zl-engine/src/lib.rs` | `Page.container_scroll` 字段 + 3 个新 API；paint/hit/link 接线；偏移表过滤 | T07 / T09 / T10 |
| `crates/zl-layout/tests/qa_m2.rs` | 仅 `:333-334` 按 D-64 显式更正；start/end 断言逐字保留 | T06 |
| `docs/17-layout-design.md` | 本文（由架构师产出，**工程师不改**） | — |

**明确不改**：`Cargo.toml`（依赖行）、`Cargo.lock`、`docs/02-architecture.md` 等历史文档、`crates/zhulong/tests/render_regression.rs` 的 `PAGES` 列表、`zl-platform/src/{lib,win32,schannel}.rs`（含事件与 unsafe 白名单）、外壳 `wheel()/key()`。

---

## 5. 数据结构与接口（类图）

> 图中 `Offset` 为文本简写，代表 `(f32, f32)`；`RangePair` 代表 `((f32, f32), (f32, f32))`。二者不是新增类型，只为规避 Mermaid 对元组写法解析不稳定。

```mermaid
classDiagram
    class Page {
        -styled: StyledDocument
        -layout: LayoutTree
        -container_scroll: ContainerScroll
        +load(html, viewport, text) Page
        +paint(canvas, scroll, text, bg) void
        +hit_test(x, y, scroll) Option~Hit~
        +link_at(x, y, scroll) Option~String~
        +relayout_dirty(text) Rect
        +set_container_scroll(node, offset) bool
        +container_scroll(node) Offset
        +scroll_range(node) RangePair
    }
    note for Page "18 个旧公开方法签名与行为零改动；三个容器滚动方法为加法式新增"

    class ContainerScroll {
        <<type alias HashMap NodeId Offset>>
    }
    class StyledDocument
    class Style {
        +display: Display
        +align_items: AlignItems
        +align_self: AlignSelf
        +font_weight: u16
        +text_align: TextAlign
        +overflow: Overflow
        +to_json() Value
    }
    note for Style "align_self 加法式字段，默认 Auto，不继承"
    class AlignSelf {
        <<enum>>
        Auto
        Start
        Center
        End
        Stretch
        Baseline
    }
    class LayoutTree {
        +root: Fragment
        +content_width: f32
        +content_height: f32
        +fragments() Vec~Fragment~
        +dump() String
    }
    class FragmentKind {
        <<enum>>
        Block
        AnonymousBlock
        InlineBox
        Text
        Table
        Row
        Cell
    }
    note for FragmentKind "后三项本轮新增；Fragment 公开字段零删改"
    class Fragment {
        +kind: FragmentKind
        +node: Option~NodeId~
        +style: Style
        +rect: Rect
        +clip: Option~Rect~
        +flow_rect: Rect
        +children: Vec~Fragment~
        +content_rect() Rect
    }
    class Layouter {
        -dom: Dom
        -styles: StyleTree
        +block(...) Fragment
        +children(...) Flow
        +table_children(...) Flow
        +flex_children(...) Flow
        +intrinsic_width(frag) f32
    }
    class TableLayout {
        <<module zl_layout::table>>
        +collect_rows(dom, node) Vec~NodeId~
        +normalize_span(raw, limit) usize
        +build_grid(rows, styles, col_width) Grid
        +place_cells(grid, layouter) Flow
    }
    class FlexLayout {
        <<module zl_layout::flex>>
        -Line{items,main,cross}
        +justify_offsets(justify, free, count) Offset
        +effective_align(item, container) AlignItems
        +cross_is_auto(style, row) bool
    }
    class IncrementalGate {
        <<module zl_layout::incremental>>
        +reusable_document(...) bool
        +layout_incremental(...) LayoutTree
    }
    class PaintApi {
        <<module zl_paint>>
        +paint_tree(...) void
        +paint_tree_scrolled(...) void
        +paint_tree_region(...) void
        +paint_tree_region_scrolled(...) void
        +paint_z(frag) i32
    }
    class HitApi {
        <<module zl_engine::paint>>
        +hit_test(...) Option~Hit~
        +hit_test_with_scroll(...) Option~Hit~
        +paint_styled_with_scroll(...) void
        +clamp_scroll(...) Offset
    }
    class Overflow {
        <<module zl_layout::overflow>>
        +SCROLLBAR_WIDTH: f32 = 10.0
        +intersect(child, clip) Option~Rect~
        +scrollbar(clip, content) Option~Rect~
    }

    Page *-- StyledDocument
    Page *-- LayoutTree
    Page *-- ContainerScroll
    StyledDocument o-- Style
    LayoutTree *-- Fragment
    Fragment --> FragmentKind
    Fragment --> Style
    Layouter ..> LayoutTree : produces
    Layouter ..> TableLayout : delegates table rows
    Layouter ..> FlexLayout : delegates flex lines
    IncrementalGate ..> LayoutTree : reuse or downgrade
    Page ..> PaintApi : paint
    Page ..> HitApi : hit/link
    PaintApi ..> Fragment : reads
    HitApi ..> Fragment : reads
    PaintApi ..> Overflow : scrollbar rect
    TableLayout ..> Fragment : Table/Row/Cell
    Style --> AlignSelf
    Fragment ..> ContainerScroll : scroll applied outside layout tree
```

---

## 6. 程序调用流（时序图）

### 6.1 表格布局（T01–T03）

```mermaid
sequenceDiagram
    participant QA as QA/调用方
    participant P as Page::load
    participant S as zl_css::compute_styles
    participant U as ua_stylesheet
    participant L as zl_layout::layout_viewport
    participant B as Layouter::block
    participant C as Layouter::children
    participant T as zl_layout::table
    participant F as B11 lines/block

    QA->>P: load(m2-table.html, viewport, BitmapFont)
    P->>S: compute_styles(dom, sheets, w, h)
    S->>U: ua_stylesheet()
    U-->>S: 18 条规则（含 th 加粗居中）
    S-->>P: StyleTree（th.font_weight=700, text_align=Center）
    P->>L: layout_viewport(dom, styles, w, h, text)
    L->>B: block(table 节点)
    B->>C: children(table, style, content_w, ...)
    C->>C: dom.tag(node) == "table" ?
    C->>T: table_children(...)
    T->>T: collect_rows（穿透 thead/tbody/tfoot，止于嵌套 table）
    T->>T: normalize_span（0/负/非整数→1，夹到剩余列/行）
    T->>T: 第一遍：槽位网格 occupied[row][col]
    T->>F: block(cell, CB=colspan*col_width)
    F-->>T: cell 内容片段（B11 断行 + padding/border）
    T->>T: 第二遍：行高 → rowspan 跨行高 → rect
    T-->>C: Flow{Table>[Row>[Cell>...]]}
    C-->>B: Flow（height = 各行高之和）
    B-->>L: Fragment{kind=Table,...}
    L-->>P: LayoutTree
    P-->>QA: dump() 含 table/row/cell；几何 0/100/200
```

### 6.2 flex reverse + `align-self` / R21（T04–T06）

```mermaid
sequenceDiagram
    participant QA as QA/调用方
    participant L as Layouter::children
    participant F as flex_children
    participant J as justify_offsets
    participant A as align_self 解析
    participant M as 镜像映射

    QA->>L: layout_viewport(flex 夹具)
    L->>F: flex_children(node, style, width, x, y, cb, axis)
    F->>F: 测 items；按 flex_basis 分线（Line.items 保 DOM 顺序）
    F->>J: justify_offsets(justify_content, free, count)
    J-->>F: (before, between) —— 始终正向语义
    F->>F: grow/shrink → bases[i]
    loop 每个 line 的每个 item
        F->>A: styles[i].align_self
        A-->>F: Auto→容器 align_items；否则 item 覆盖
        F->>F: cross_is_auto = (row ? height==Auto : width==Auto)
        F->>F: cross_size = (effective==Stretch && cross_is_auto) ? cross_available : 测量值
        F->>F: cross_offset = Start/Center/End/Stretch→0 等
        F->>M: rev_main / rev_cross ?
        M-->>F: main_start = main_inner - logical_main - main_size（仅反向）
        M-->>F: cross_start = cross_extent - logical_cross - cross_size（仅 wrap-reverse）
        F->>F: f.rect = Rect(new_x,new_y,main_size,cross_size)；平移 children/baseline/clip
    end
    F-->>L: Flow{fragments: out（DOM 顺序）, height}
    L-->>QA: row-reverse x=[280,260,240]；align-self 逐项覆盖；显式宽不被拉满
```

### 6.3 容器滚动的绘制与命中（T07–T11）

```mermaid
sequenceDiagram
    participant QA as QA/调用方
    participant P as Page
    participant E as zl_engine::paint
    participant PA as zl_paint
    participant F as paint_fragment / hit

    QA->>P: set_container_scroll(s, (0,80))
    P->>P: scroll_range(s) = ((0,0),(0,150))；clamp→(0,80)
    P-->>QA: true（产生变化）
    QA->>P: paint(canvas, (0,0), text, bg)
    P->>E: paint_styled_with_scroll(styled, layout, ..., &container_scroll)
    E->>PA: paint_tree_scrolled(tree, text, canvas, (0,0), map)
    PA->>F: paint_fragment(tx=(0,0), view=(0,0), clip=None)
    F->>F: 容器 s：clip_doc = s.clip.translate(view)
    F->>F: view_child = view - (0,80) = (0,-80)
    F->>F: 子内容 rect + (0,-80) → 上移 80；滚动条用未滚动内容算，固定 x=90
    F-->>QA: 视口像素：t 上移 80；clip 外为背景
    QA->>P: hit_test(10,49,(0,0)) / hit_test(10,50,(0,0))
    P->>E: hit_test_with_scroll(..., &container_scroll)
    E->>F: hit(view=(0,-80), inherited_clip.translate(-c))
    F-->>P: (10,49)→Hit{t}；(10,50)→None
    P-->>QA: 看到 = 点到；link_at 一致
```

### 6.4 增量安全门与仅改偏移（T10）

```mermaid
sequenceDiagram
    participant C as 调用方
    participant P as Page
    participant S as StyledDocument
    participant I as layout_incremental
    participant G as reusable_document
    participant L as layout_viewport

    C->>P: set_container_scroll(s, (0,80))
    C->>P: relayout_dirty(text)
    P->>S: restyle_dirty()
    S-->>P: None（无 DOM/样式变化）
    P-->>C: Rect::ZERO（不得由此重排）
    Note over C,P: 重绘走全量 paint 或以容器 clip 换算视口后为脏区调 paint_tree_region_scrolled

    C->>P: dom_mut() 改表格内文本 → relayout_dirty(text)
    P->>S: restyle_dirty() → Some(dirty)
    P->>I: layout_incremental(prev, dom, styles, dirty, w, h, text)
    I->>G: reusable_document(...)
    G->>G: 发现 table/tr/th/td 标签 或 prev 含 Table/Row/Cell
    G-->>I: false
    I->>L: layout_viewport(...) 整树全量降级
    L-->>I: LayoutTree（与全新 Page::load 逐字节一致）
    I-->>P: dirty_rect_from(prev, force_full=true)
    P-->>C: 视口矩形（先填底色再一次性重绘）
```

---

## 7. PRD §8 九个待确认问题的架构决定

> 九项**全部采纳推荐默认值**；无方向性项需要用户拍板（详见 §13）。

| # | 问题 | 架构决定 | 对应裁定 | 落点 |
| --- | --- | --- | --- | --- |
| Q-L1-1 | 表格片段表达 | **新增** `FragmentKind::{Table,Row,Cell}`；`Fragment` 字段加法式（本轮零字段改动），`dump()` 可区分 | D-55 | §3.1 |
| Q-L1-2 | 滚动偏移存哪 | **Page 侧** `ContainerScroll`；`LayoutTree` 保持纯布局产物；`zl-layout` 提供类型别名 | D-66 | §3.9 |
| Q-L1-3 | `th` 样式落点 | 进 `zl-css/src/ua.rs`；规则数 17→18；沿用 R13 合成加粗 | D-58 | §3.3 |
| Q-L1-4 | 表格 PNG 基线 | `examples/m2-table.html` + 独立快照目录，**不进** 10 页 `PAGES` | D-59 | §3.13 |
| Q-L1-5 | span 夹取 | `0`/负/非整数→`1`；夹到「列数 / 剩余行数」；不 panic/NaN | D-57 | §3.2 |
| Q-L1-6 | 滚动条滑块 | **不显示**，保持 B07 全高 10px 灰条；要滑块须显式批准更新 `m2-overflow.png` | D-69 | §3.11 |
| Q-L1-7 | `to_json` 导出 `align_self` | **导出**，键位 `align_items` 之后；断言面已评估无精确键序断言；失败处置流程见 §3.8 | D-65 | §3.8 |
| Q-L1-8 | 增量安全门 | 表格/滚动容器一律整树降级到 `layout_viewport`；跨格片段禁止复用 | D-72 | §3.12 |
| Q-L1-9 | 交付顺序 | **T→F→S**；任一阶段 10 页 PNG 回退立即停 | D-74 | §0 / §9 |

---

## 8. 硬边界 C1–C7 验收对照

| # | 边界 | 设计侧落实 | QA 可判定验收（写进 T12） |
| --- | --- | --- | --- |
| **C1** | 核心 crate `#![forbid(unsafe_code)]`；unsafe 只在 `win32.rs`(25)/`schannel.rs`(14) | 新增/修改文件全部在 `zl-css`/`zl-layout`/`zl-paint`/`zl-engine`，根部属性不动；不新增 unsafe 文件 | 静态检查：白名单外 unsafe 0 处；`// SAFETY:` 总数仍 39；新增 crate 根部属性抽查 |
| **C2** | 零新增依赖，`Cargo.lock` `source =` 157 行零变化 | `ContainerScroll` 用 `std::collections::HashMap`；不碰任何 `Cargo.toml` | `git diff Cargo.lock` 中 `source =` 行 0 变化；`cargo tree` 包名集合不变；CI `check-deps` 通过 |
| **C3** | 2230/0/6 只增不减；冻结类型零 diff | 新断言只新增测试，不改 `TimelineKind` 11 变体、`StepEvent::LayoutDependency` 三字段、`SemanticSnapshot` SCHEMA | `CARGO_INCREMENTAL=0 cargo test --workspace --offline` 对全部 `test result:` 求和 ≥ 基线；冻结文件 `git diff` 为空 |
| **C4** | 10 页 PNG 逐字节一致；变化必须显式裁定 | 表格夹具独立；滚动条外观不变；R21 对 `m2-flex.png` 影响逐元素核对为 0（§3.7 ⑤） | 未设 `UPDATE_SNAPSHOTS` 时 `render_regression` 1/1 通过；任一字节变化 → 立即停 + 上报，未附裁定记录的基线更新判失败 |
| **C5** | 简体中文 | 文档/注释/CLI 输出/错误文本全中文；枚举名在错误文本中不裸写 | 新增文件抽查；QA 自造非法输入（`align-self: bogus`、`colspan=abc`）断言输出为中文提示 |
| **C6** | 范围锁定 13 条 P0 | 无代理/M9/后三组/X11/本地首页外链/R18 | 逐条对照 P0；范围外文件 diff 为空 |
| **C7** | `Page` 18 旧方法签名与行为不变；`Style` 加法式默认 `Auto`；CLI 输出不静默变 | 3 个新方法加法式；`paint_tree`/`paint_styled`/`hit_test` 保留薄封装；`to_json` 新键按 D-65 | `qa_m5_a3_behavior.rs:55-79` 与 `styled_document.rs` 函数指针快照仍编译；CLI 对照用例零回退；`to_json` 断言面按 §3.8 逐项复核 |

---

## 9. 有序任务列表（12 项，T → F → S）

> 每项均含：编号 / 任务名 / 对应 P0 / 涉及文件（**新**＝新增，**改**＝修改）/ 依赖 / 优先级 / QA 可判定验收判据。
> **公开接口零回退审查方法**：每完成任务用 `git diff -U0` 筛出所有 `pub fn` / `pub struct` / `pub enum` / 公开字段行，逐行与 §8 C7 对照；函数指针快照测试（`qa_m5_a3_behavior.rs`、`styled_document.rs`）必须仍编译。
> **检查点**：每个任务结束都跑一次 `cargo test -p zhulong --test render_regression`（不设 `UPDATE_SNAPSHOTS`）；任一字节变化立即停。

| 编号 | 任务名 | 对应 P0 | 涉及文件（相对仓库根） | 依赖 | 优先级 | QA 可判定验收判据 |
| --- | --- | --- | --- | --- | --- | --- |
| **T01** | 表格前置：UA `th` 规则、片段类型与夹具 | L1-T02, L1-T05 | `crates/zl-css/src/ua.rs`（改）、`crates/zl-layout/src/lib.rs`（改：`FragmentKind`+`Display`）、`examples/m2-table.html`（新） | — | P0 | ① `ua.rules.len()==18` 且 `th` 规则含 `font-weight:700` 与 `text-align:center`；② `dump()` 对表格夹具输出含 `table/row/cell` 三词；③ 既有 `Fragment` 字段 0 删改（`git diff` 审查）；④ 10 页 PNG 0 字节变化 |
| **T02** | 表格网格核心：标签识别、列宽、行高与盒模型接口 | L1-T01, L1-T04 | `crates/zl-layout/src/table.rs`（新）、`crates/zl-layout/src/lib.rs`（改：`mod table`+`children()` 分派） | T01 | P0 | ① 3 列 300px 夹具 `a/b/c.rect.x = 0/100/200`、`width=100`；② 同行 `rect.y` 相等、第 n 行 `y` = 前 n−1 行高之和、`content_height ≥ 表底`；③ `display:none` 的 `col/colgroup` 无片段；④ 长文本片段 `rect.right() ≤ cell.content_rect().right()+0.5`；⑤ 嵌套表格列宽 = 单元格内容宽 / 内层次数，内外不重叠 |
| **T03** | 占位语义、span 夹取与表格独立基线 | L1-T03, L1-T05 | `crates/zl-layout/src/table.rs`（改）、`crates/zl-layout/tests/qa_l1_table_geometry.rs`（新）、`crates/zhulong/tests/snapshots/layout_l1/m2-table.png`（新） | T02 | P0 | ① `colspan=2` 宽 200、同行下一格 `x=200`；② `rowspan=2` 高 = 两行高和、下一行该槽无重复文本、后续格 `x=100/200`；③ 任两格 `rect` 不相交（0.05px）；④ `0`/负/非整数/超限 span 均夹取且 `Rect` 四字段 `is_finite()`；⑤ 表格页基线在独立目录，10 页 `render_regression` 1/1 通过 |
| **T04** | `align-self` 全链路 CSS 侧（纠偏事实 1） | L1-F03 | `crates/zl-css/src/flex.rs`（改）、`crates/zl-css/src/style.rs`（改）、`crates/zl-css/src/lib.rs`（改再导出） | T03（节奏） | P0 | ① `AlignSelf` 六值解析，`flex-start/start`→Start、`flex-end/end`→End、非法值→`Auto`；② `Style::INITIAL.align_self==Auto` 且子不继承父的非 Auto 值；③ `longhands!` 含 `("align-self", false, …)`；④ `to_json` 键位在 `align_items` 之后、`gap` 之前；⑤ §3.8 断言面逐项复核无回退 |
| **T05** | flex reverse 与 `align-self`/R21 布局修复 | L1-F01～F04 | `crates/zl-layout/src/flex.rs`（改） | T04 | P0 | ① `row-reverse` x=[280,260,240]、`column-reverse` y=[50,40,30]；② `row-reverse+space-between` x=[280,140,0]（无重复反转）；③ `wrap-reverse` y=[20,10,0] 且容器高 30；④ 容器 `100×60;center` 下 a.y=25、b(`flex-end`).y=50、c(auto+stretch).y=0 且高 60；⑤ 列向显式 `width:10px` 不被拉满、c 无宽→100；⑥ `qa_m2_bugfix.rs:87-89` 与 `qa_m2_round2.rs:143-146` 零回退 |
| **T06** | flex QA 自测与历史断言显式裁定（D-64） | L1-F01～F04, L1-X01 | `crates/zl-layout/tests/qa_l1_flex.rs`（新）、`crates/zl-layout/tests/qa_m2.rs`（改：仅 `:333-334`） | T05 | P0 | ① `qa_m2.rs` start/end 两条断言逐字保留，stretch 分支改为 auto 交叉轴夹具并标注 `D-64`；② 新增「显式尺寸+stretch 不拉伸」独立断言；③ QA 自造向量独立复验四组坐标；④ `m2-flex.png` 0 字节变化；⑤ 10 页 `render_regression` 1/1 通过 |
| **T07** | 容器滚动状态与三个内核 API | L1-S01 | `crates/zl-layout/src/lib.rs`（改：`ContainerScroll` 别名）、`crates/zl-engine/src/lib.rs`（改：字段+3 方法） | T06（节奏） | P0 | ① 夹具 `clip=(0,0,100,50)`、`scroll_range=((0,0),(0,150))`；② `set((0,80))→true` 且 `container_scroll==(0,80)`；③ `(0,1000)` 夹到 `(0,150)`，负值夹到 0；④ `hidden` 范围恒 `(0,0)` 且 API 返回 `false`；⑤ `visible` 无 clip；⑥ 18 个旧方法函数指针快照仍编译，`content_size()/clamp_scroll()` 不受偏移影响 |
| **T08** | 绘制侧同源换算与滚动条固定 | L1-S01, L1-S02 | `crates/zl-paint/src/lib.rs`（改）、`crates/zl-engine/src/paint.rs`（改：`paint_styled_with_scroll`） | T07 | P0 | ① 滚动 80 后 `t` 可见像素上移 80，clip 外取背景色；② 滚动条仍 `SCROLLBAR_WIDTH=10`、`rgb8(222,222,222)`、`x=90` 不动；③ 页面 y=20 + 容器 y=80 叠加时像素位置 = 文档−100；④ 无容器偏移时与全量 `paint` 逐像素相等；⑤ `m2-overflow.png` 0 字节变化 |
| **T09** | 命中/链接侧同源换算与外壳边界 | L1-S02, L1-S03 | `crates/zl-engine/src/paint.rs`（改：`hit_test_with_scroll`）、`crates/zl-engine/src/lib.rs`（改：`hit_test`/`link_at` 接线） | T08 | P0 | ① 滚动 80 后 `(10,10)`/`(10,49)` 命中 `t`，`(10,50)` 不命中；② `link_at` 与绘制一致；③ 页面+容器叠加三者同一结果；④ 外壳既有 `wheel()/clamp` 测试逐条不变，`BrowserShell::wheel` 签名未改；⑤ `paint_z` 层级排序未另立口径 |
| **T10** | 增量安全门与脏区策略 | L1-S03, L1-X01 | `crates/zl-layout/src/incremental.rs`（改）、`crates/zl-engine/src/lib.rs`（改：偏移表过滤） | T07, T02 | P0 | ① 表格页任一 DOM 变更 → `reusable_document` 返回 false、走全量；② 含滚动容器的页整树降级；③ 仅改容器偏移 `relayout_dirty()==Rect::ZERO`；④ 以容器 clip 为脏区的 `paint_tree_region_scrolled` 与全量 `paint` 逐像素相等、无残影/无二次合成变暗；⑤ relayout 后失效 node 的偏移被清除且不产生脏区 |
| **T11** | 滚动 QA 自测与基线复核 | L1-S01～S03 | `crates/zhulong/tests/qa_l1_scroll.rs`（新） | T09, T10 | P0 | ① QA 自造对抗向量（非法偏移、NaN、嵌套容器按 node 单层滚动、双重滚动）；② 整数/亚像素 `set_scroll` 与全量逐像素相等；③ 全量 2230/0/6 只增不减；④ 10 页 PNG 0 字节变化 |
| **T12** | 红线守门与结项对照 | L1-X01, C1–C7 | `crates/zhulong/tests/qa_l1_redline.rs`（新） | T03, T06, T11 | P0 | ① `Cargo.lock` `source =` 行 157 不变、`check-deps` 通过；② 白名单外 unsafe 0、`// SAFETY:` 39；③ 冻结类型零 diff；④ CLI 输出对照零回退、`to_json` 断言面按 §3.8 复核；⑤ 13 条 P0 逐条通过、17 项覆盖追记齐备、`ROUTE: NoOne` 判定由 QA 给出 |

### 9.1 P1 / P2 登记（不进本轮完成判定）

- **P1（5 条）**：`L1-T06`（完整 CSS 表格）、`L1-F05`（真基线对齐）、`L1-S04`（滚动条滑块与拖动）、`L1-S05`（外壳滚轮/键盘路由 + 嵌套链）、`L1-T07`（大表格性能）。
- **P2（4 条）**：`L1-P01`（CSS 表格完整规范）、`L1-P02`（GPU/惯性/原生滚动条）、`L1-P03`（代理/M9）、`L1-P04`（字体回退/GPOS/GUI 增量 API/浏览器小功能）。
- 三者均**不在** T01–T12 的验收内；任何相关代码 diff 按 C6 判越界。

---

## 10. 依赖包清单（Required Packages）

```
# 新增第三方依赖：无（C2 硬边界）
# 新增 workspace 内类型：zl_layout::ContainerScroll（std::collections::HashMap 别名，零依赖）
# 既有依赖（全部不变）：
#   zl-css    → zl-geom, zl-json
#   zl-layout → zl-json, zl-dom, zl-geom, zl-css, zl-text
#   zl-paint  → zl-geom, zl-css, zl-layout, zl-text
#   zl-engine → zl-geom, zl-dom, zl-html, zl-css, zl-text, zl-layout, zl-paint
# 两枚存量闭包仅维持现状：wasmi = "=0.32.3"（仅 zl-wasm）、boa_engine = "=0.22.0"（仅 zl-js-boa）
# Cargo.lock 的 source = 行必须仍为 157 行
```

---

## 11. 共享知识（工程师必读）

1. **布局是纯函数**：`LayoutTree` 只描述整篇文档；滚动是绘制/命中的视图变换，不写回任何 `Fragment` 几何字段。
2. **坐标三件套**：`rect`（视觉）、`flow_rect`（流）、`clip`（文档坐标裁剪盒）；相对定位只动 `rect`，滚动只动 `view`，两者不得互相污染（§9.10 S2/S3）。
3. **绘制/命中共用 `paint_z`**：绘制按 `(paint_z, 树序)` 升序，命中按降序；本轮不得另立排序。
4. **flex 的一个不变量**：`Line.items` 永远保 DOM 顺序；reverse 只镜像坐标，不 `reverse()` 数组。
5. **`cross_size` 唯一判据**：`effective_align == Stretch && cross_is_auto`；`cross_is_auto` 读样式（`Length::Auto`），不是读测量值。
6. **表格语义固定为「占位」**：`colspan/rowspan` 只占槽，不做跨格内容重排、不做跨格边框合并。
7. **滚动条是占位**：10px 灰条 `rgb8(222,222,222)`，不随位移、不显示比例、不响应拖动；任何外观变化都要主理人裁定 + 更新 `m2-overflow.png`。
8. **18 个旧 `Page` 方法零改动**：新能力一律新方法 + 新自由函数；旧自由函数保留为传空表的薄封装。
9. **`Style` 加法式**：`align_self: AlignSelf` 默认 `Auto`、不继承；`to_json` 新键键位固定；CLI 输出不得静默变。
10. **基线纪律**：未设 `UPDATE_SNAPSHOTS` 的 `render_regression` 必须 1/1 通过；任何字节变化立即停、上报、附显式裁定，禁止静默改基线。
11. **QA 纪律**：不得改测试迁就实现；历史断言因规格变化必须改时，须有 D 编号、保留原测试名/未受影响的断言、QA 独立复验。
12. **中文纪律**：所有新增注释、文档、CLI 输出、错误文本用简体中文，错误文本不裸写枚举名。
13. **范围纪律**：只做第一组；后三组、代理、M9、X11、本地首页外链、R18 一律零改动。

---

## 12. 任务依赖图

```mermaid
graph TD
    T01["T01 表格前置：UA th / 片段类型 / 夹具<br/>L1-T02,T05"] --> T02["T02 表格网格核心<br/>L1-T01,T04"]
    T02 --> T03["T03 占位与 span 夹取 + 独立基线<br/>L1-T03,T05"]
    T03 --> T04["T04 align-self 全链路 CSS 侧<br/>L1-F03"]
    T04 --> T05["T05 flex reverse / align-self / R21<br/>L1-F01~F04"]
    T05 --> T06["T06 flex QA + D-64 历史断言裁定<br/>L1-X01"]
    T06 --> T07["T07 滚动状态与 3 个 API<br/>L1-S01"]
    T07 --> T08["T08 绘制侧同源换算 + 滚动条固定<br/>L1-S01,S02"]
    T08 --> T09["T09 命中/链接侧 + 外壳边界<br/>L1-S02,S03"]
    T02 --> T10["T10 增量安全门 + 脏区<br/>L1-S03,X01"]
    T07 --> T10
    T09 --> T11["T11 滚动 QA + 基线复核<br/>L1-S01~S03"]
    T10 --> T11
    T03 --> T12["T12 红线守门 + 结项<br/>C1~C7"]
    T06 --> T12
    T11 --> T12

    classDef table fill:#e8f4f8,stroke:#1d3557;
    classDef flex fill:#fdf2e9,stroke:#b5651d;
    classDef scroll fill:#eaf6ee,stroke:#2a9d8f;
    classDef final fill:#f3e8fb,stroke:#6a1b9a;
    class T01,T02,T03 table;
    class T04,T05,T06 flex;
    class T07,T08,T09,T10,T11 scroll;
    class T12 final;
```

**节奏门**：T01–T03（表格）全绿后才进 T04；T04–T06（flex）全绿后才进 T07；任一阶段 10 页 PNG 有字节变化 → 停全局、上报主理人（D-74）。

---

## 13. 未明确事项与假设（Anything UNCLEAR）

### 13.1 本设计做的假设（已写明，若不成立须回炉）

| # | 假设 | 依据 | 若不成立 |
| --- | --- | --- | --- |
| A1 | 表格识别只需元素标签，不需要 CSS `display:table/table-cell` 匿名表格 | PRD §5 明确不承诺；UA 把 table 系设为 block | 须主理人加范围，P1 `L1-T06` |
| A2 | `rowspan` 高度按「起始行至跨入行的行高之和」计算，行高取本行起始单元格内容最大外高 | L1-T03 ② + §5 占位语义 | QA 对抗向量若给出不同期望，须裁定 |
| A3 | reverse 的 margin 组合不在 13 条 P0 夹具内；按镜像公式仍保证有限、不重叠 | L1-F01/F02 夹具无 margin | 若实测重叠，按 L1-F02 ② 的「不丢项、不重叠」裁定 |
| A4 | `th` 居中按「文本片段相对内容盒」判定，不改 `lines()` 的 `TextAlign` 机制 | 既有 `TextAlign::Center` 已实现（ua.rs:29 center） | 若需改 `lines()`，属超范围，须裁定 |
| A5 | 容器偏移表在 relayout 后按 node 过滤即可，不需要 revision 绑定 | 偏移是视图状态，不是文档状态 | 若 QA 发现节点复用导致偏移串线，改为按 `path` 后备（R8 口径） |
| A6 | `paint_tree`/`hit_test` 等旧自由函数保留为「传空表」薄封装即满足 C7 | 它们不是 `Page` 方法，且空表下行为与旧版逐像素一致 | 若 QA 认为签名也算冻结，须裁定是否改为另有名字的新函数 |
| A7 | 固定定位后代不吃祖先容器滚动（`view` 归零） | §9.10 第 3 条 fixed 子树归零；L1-S03 ③ 无鬼影 | 若 QA 对抗向量要求 fixed 随容器滚，须裁定（属 CSS transform 语义，超出本轮） |

### 13.2 需用户/主理人拍板的项

**无方向性阻塞项。** PRD §8 九问全部有推荐默认值且本文逐条采纳（§7），两处事实纠偏已按代码事实定案（§1.2）。以下为**条件性上报点**（不是方向性决策，仅在触发时按硬边界上报，工程师不得自行处理）：

| 触发条件 | 上报对象 | 处理口径 |
| --- | --- | --- |
| 任一阶段 10 页 PNG 出现字节变化 | 主理人 | 立即停，定位几何原因；不得 `UPDATE_SNAPSHOTS=1` 消化（C4 / D-74） |
| `Style::to_json` 新键导致既有输出断言失败 | 主理人 | 按 §3.8 四步流程，不静默删断言（D-65） |
| QA 对 D-64 历史断言更正提出异议 | 主理人 | 维持「不改测试迁就实现」纪律，由主理人裁定规范口径 |
| QA 发现表格/滚动语义与 §3.2 / §3.10 假设不符 | 主理人 | 回炉设计，不现场改实现 |

---

## 14. 完成判定对照（PRD §10）

| # | 结项条件 | 本文对应 |
| --- | --- | --- |
| 1 | 13 条 P0 逐条通过；P1/P2 登记为后续组 | §9 T01–T12；§9.1 |
| 2 | C1–C7 七条硬边界成立 | §8；T12 |
| 3 | `2230/0/6` 只增不减；冻结类型零 diff；10 页 PNG 逐字节一致 | C3/C4；T11/T12 |
| 4 | 17 项覆盖关系在架构设计文档留追记；历史原文未改写 | §1.3 |
| 5 | QA 自造对抗向量独立复验，判定 `ROUTE: NoOne` | §3.13；T06/T11/T12 |
| 6 | 9 项待确认问题均有默认值记录 | §7；§13.2 |
| 7 | 交付物只有第一组；代理/M9/后三组/X11/本地首页外链零改动 | §0；C6；§4.2「明确不改」 |

---

**文档结束。** 本设计的所有新裁定编号为 **D-55 ～ D-76**；工程师按 §9 的 T01–T12 顺序实施，QA 按 §8/§14 独立判定。
