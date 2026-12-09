# 烛龙「CSS 布局补齐」增量 PRD（第一组）

| 项目 | 内容 |
| --- | --- |
| 文档版本 | v1.0（2026-12-08） |
| 作者 | 许清楚（产品经理） |
| 文档性质 | **增量 PRD**。上位文档：`docs/00-overview.md`、`docs/01-prd.md`、`docs/02-architecture.md`、`docs/03-progress.md`、`docs/07-m0-m5-open-issues.md`。本文件**不重写**任何历史文档，只在第 1.2 节登记覆盖关系。 |
| 项目名（snake_case） | `zhulong_layout_completion_group1` |
| 语言 | 简体中文（文档、注释、CLI 输出一律简体中文） |
| 编程语言 | **Rust**，沿用现有 workspace 与分层约定；无 GUI/前端技术栈变更。 |
| 阅读对象 | 主理人、架构师（高见远）、工程师、QA |
| 代码基线 | M0–M8 + M6B 全部完成；全量测试 **2230 通过 / 0 失败 / 6 忽略**（2026-12-08 合并后实测，见 `docs/03-progress.md` 第 11 行）；30 个自有 crate + 两枚已获批第三方闭包（`wasmi = "=0.32.3"` 仅 `zl-wasm`、`boa_engine = "=0.22.0"` 仅 `zl-js-boa`）；`Cargo.lock` 中 `source =` **157 行**；真 `unsafe` 仍只在 `zl-platform/src/win32.rs`（25 处 `// SAFETY:`）与 `schannel.rs`（14 处）；既有 10 页 PNG 回归基线在 `crates/zhulong/tests/snapshots/`。 |
| **本轮新增依赖** | **无**。不得新增任何第三方依赖，不得改 `Cargo.lock` 的 `source =` 行；两枚存量闭包仅维持现状。 |
| 交付范围 | **只做第一组「CSS 布局补齐」三项**：① 表格布局 B09；② flex reverse 与 `align-self` / R21（R15）；③ 容器内滚动 v1（R14 / 架构 §M4 遗留）。三项一次交付。 |
| 交付节奏 | 用户 2026-12-08 裁定：四组方向全选，但**一组一组做、先做透一组再交付**。后续三组（GUI 消费增量 API / 字体与文本质量 / 浏览器小功能）不在本轮完成判定内。 |
| 追溯编号 | 沿用 **B09 / B06 / B07 / R14 / R15 / R21 / N16** 与架构 §7.2 裁定 1/3/4；不新造规格编号。 |

### 约定标记

- **必须 / 应当 / 可以**对应验收上的 **强制 / 目标 / 可选**；「可验收判据」只允许出现 QA 可独立判定的事实（具体 px 断言、逐字节比较、可观测 API 返回值）。
- 规格冲突优先级：**用户裁定 > 类型定义 > 验收表 > 散文描述**。本轮用户裁定见第 1.1 节。
- 凡引用代码/文档事实处标注来源；**没有实测依据的性能数字一律不写**。
- 历史裁定原文一律保留，本文件只登记「谁取代了谁」，不回写旧文档。

---

## 1. 本轮用户裁定与覆盖登记

### 1.1 用户裁定（最高优先级）

| 编号 | 裁定内容 | 效力 |
| --- | --- | --- |
| **U-L1-1** | 用户 2026-12-08 看缺口清单后拍板：**「不用代理，正常上网就行，先不动 m9，完善现在内核，尤其渲染和解析等，还有浏览器的优化可用的小功能」**。 | 解除「延后到首次需要时再做」的默认节奏；内核渲染与解析成为当前工作主线。 |
| **U-L1-2** | 四组方向**全选**，但交付节奏 **一组一组做，先做透一组再交付**。 | 本轮只交付第一组；后三组不得夹带。 |
| **U-L1-3** | 第一组 = **CSS 布局补齐**，含表格布局、flex reverse/`align-self`、容器内滚动三项。 | 三项均从「存量欠账 / 已知限制」提升为 P0。 |
| **U-L1-4** | **代理接线与 M9 云端明确不做**。 | 第 4 节 C6 硬边界；本 PRD 任何条目不得涉及代理或 M9。 |

### 1.2 覆盖表（只登记覆盖关系，历史原文保留不改写）

| # | 旧文档位置 | 历史原文要点（摘要，非改写） | 本轮取代为 | 依据 |
| --- | --- | --- | --- | --- |
| 1 | `02-architecture.md` §7.2 §7.2 裁定 1（第 1877 行） | B09 表格按指令延后，「**接受，本轮范围外**」；补齐前 `table/tr/td` 按块级显示、`rowspan/colspan` 不生效属预期 | B09 本轮补齐，`table.rs` 落地；块级显示与占位失效不再是预期 | U-L1-1 + U-L1-3 |
| 2 | `02-architecture.md` §7.2 任务表 B09（第 1866 行） | 「`zl-layout/src/table.rs`（本轮未创建）」「**本轮延后（裁定 1，排期见 N16）**」；验收仅「单测 + PNG 基线」 | 新建 `table.rs`；验收按本文件第 3.1 节 5 条 P0 细化 | U-L1-3 |
| 3 | `02-architecture.md` §7.2 裁定 4（第 1880 行） | flex reverse 只解析不生效、`align-self` 未实现，「接受为已知限制，满足 B06 原验收；记为风险 R15」；建议与 B09 同批在补齐窗口处理 | 本轮兑现 reverse 与 `align-self`，R15 关闭；「同批」即本轮 | U-L1-3 + U-L1-4 |
| 4 | `02-architecture.md` §10 R15（第 2996 行） | 「建议随 B09 在 M2 补齐窗口处理（见 N16），量级小」 | 随 B09 在本轮处理；**注意**：`align-self` 解析实际不存在（见 1.3），工作量不只布局侧 | U-L1-3 + 1.3 代码事实 |
| 5 | `02-architecture.md` §10 R21（第 3002 行） | stretch 覆盖 item 显式交叉轴尺寸；「后续若支持 `align-self`，此项应一并处理」 | 本轮与 `align-self` 一并处理：显式交叉轴尺寸不再被 stretch 覆盖 | U-L1-3 |
| 6 | `02-architecture.md` §10 R14（第 2995 行） | `overflow:auto/scroll` 只有裁剪 + 占位，无拖动/独立滚动；「若未来要真滚动容器，需给 `Fragment` 加滚动偏移并在绘制/命中两侧同时换算，工作量按 N16 评估」 | 本轮定义并实现**内核级 v1**：容器滚动偏移 + 绘制/命中同步换算；拖动与外壳接线仍不做（第 6 节） | U-L1-3 + 第 6 节 |
| 7 | `02-architecture.md` §11 N16（第 3039 行） | 建议 B09/R15 排在 M3 之后、M4 之前；R14 单列评估倾向 M4 之后；R18 按需；是否保留补齐窗口由用户拍板 | 用户已拍板：保留补齐窗口且**先做第一组**；R14 与 B09/R15 同批；R18 不在本轮 | U-L1-2 + U-L1-3 |
| 8 | `00-overview.md` 第 26 行 | M2「B09 表格按指令延后」「B09 本轮范围外」 | 本轮补齐；历史表格行原文保留 | U-L1-3 |
| 9 | `00-overview.md` 第 58 行 | N16 推荐「B09 + flex reverse/`align-self` 排在 M3 之后、M4 之前；真滚动容器、浮动迭代按需」 | 节奏改为「一组一组做」，且 R14 与 B09/R15 同批进入第一组 | U-L1-2 |
| 10 | `00-overview.md` 第 84 行 | M2 复核事实：flex reverse 解析但正向布局、`align-self` 缺失、overflow 仅裁剪+占位 | 历史事实保留；本轮补齐后由主理人在收尾时另记指针 | U-L1-3 |
| 11 | `07-m0-m5-open-issues.md` §一 第 8 行 | 「M2 布局欠账：B09 表格布局、flex reverse / `align-self`、容器内滚动；按指令延后」 | 三项本轮一次清账 | U-L1-3 |
| 12 | `07-m0-m5-open-issues.md` §建议处理顺序第 6 条 | 「存量缺口独立排期：…… B09 布局欠账……」 | 本轮独立排期并交付第一组，不混入其他里程碑 | U-L1-2 |
| 13 | `03-progress.md` §现在不能（第 82 行） | 「不能：完整 ES 兼容……表格布局、flex reverse / `align-self`、容器内滚动……」 | 三项移出「不能」；历史原文保留，结项后由主理人在该页另记指针 | U-L1-3 |
| 14 | `03-progress.md` §下一步建议第 6 条（第 276 行） | 「存量缺口独立排期：X11、本地首页外链、B09 表格布局、flex reverse / `align-self`、容器内滚动」 | B09、flex reverse/`align-self`、容器内滚动本轮交付；X11 与本地首页外链仍顺延 | U-L1-3 + C6 |
| 15 | `03-progress.md` §M4 明细已知边界（第 141 行） | 「容器内滚动是既有不支持项」 | 内核 API 级 v1 支持；「外壳未接增量 API」边界继续有效 | 第 6 节 + 架构 Q2 |
| 16 | `02-architecture.md` §7.11.1 Q2（第 2767 行） | 外壳不接 `relayout_dirty`/`set_scroll`，避免动 B10/B12 基线 | 本轮继续遵守：容器滚动**不进入**外壳 `wheel()` 路径，不改变 B10/B12 基线 | 架构 Q2 + C4 |
| 17 | `02-architecture.md` §9.10 第 4 条（第 2974 行） | 「滚动是绘制/命中的视图变换，不是重新布局」；页面级 `scroll` 三处共用 | 页面级语义不变；容器滚动新增**逐片段**偏移，叠加在页面偏移之上，二者不得互相替代 | 第 6 节 |

### 1.3 基线事实（决定本轮边界，均可在代码中核实）

| 事实 | 依据 |
| --- | --- |
| `FlexDirection::{RowReverse, ColumnReverse}`、`FlexWrap::WrapReverse` 已定义并解析；`is_reverse()` 已存在，但 `zl-layout/src/flex.rs` 只按 `is_row()` 正向排布（`Line.items` 保序、`justify_offsets` 正向推进）。 | `crates/zl-css/src/flex.rs:8-42,83-108`；`crates/zl-layout/src/flex.rs:59,132-177` |
| **`align-self` 全仓 `.rs` 零命中**：`Style` 只有 `align_items`，没有 `AlignSelf` 类型、`align_self` 字段或 `("align-self", …)` longhand。架构 R15「已核对 `zl-css` 解析齐全」只对 reverse 成立，**对 `align-self` 不成立**。本轮必须同时补解析、`Style` 字段与布局消费，不是「只改布局」。 | `crates/zl-css/src/flex.rs:148-163`、`style.rs:167,208,793`；全仓 `grep align-self\|AlignSelf` 仅命中 docs |
| `align_items == Stretch` 时 `cross_size = cross_available` **无条件覆盖** item 的显式交叉轴尺寸（R21 根因）。 | `crates/zl-layout/src/flex.rs:145-154` |
| `crates/zl-layout/src/table.rs` **不存在**；UA 把 `table, caption, thead, tbody, tfoot, tr, th, td` 全设为 `display:block`，`col/colgroup` 为 `display:none`。 | `crates/zl-layout/src/` 文件清单；`crates/zl-css/src/ua.rs:8-15` |
| `Fragment` 只有 `Block/AnonymousBlock/InlineBox/Text` 四种；`clip: Option<Rect>` 为文档坐标；`overflow::scrollbar()` 只返回 10px 灰条占位矩形。 | `crates/zl-layout/src/lib.rs:40-80`；`crates/zl-layout/src/overflow.rs:8-33` |
| 灰条由 `zl-paint` 在内容之上绘制，颜色 `rgb8(222,222,222)`；不随滚动偏移变化（当前无容器偏移）。`examples/m2-overflow.html` 含 `overflow:auto` 长内容，**该页 PNG 基线包含灰条**。 | `crates/zl-paint/src/lib.rs:393-410`；`examples/m2-overflow.html:11-12` |
| `Page::set_scroll` 是页面级整数平移 API（M4），外壳仍走 `Page::paint` 全量路径，未接增量 API；既有 18 个公开方法签名不变。 | `crates/zl-engine/src/lib.rs:127-128`；架构 §7.11.1 C/Q2；`03-progress.md` 第 81 行 |
| 平台 `Event::MouseWheel { delta }` **没有光标坐标**；`BrowserShell::wheel(&mut self, delta)` 也不接收坐标。把滚轮路由到「鼠标下的容器」必须改平台公开事件与外壳，属后续组。 | `crates/zl-platform/src/lib.rs:114-118`；`crates/zhulong/src/lib.rs:606-613` |
| 增量安全门 `reusable_document` 已让 flex / 裁剪 / 非零 margin 等整树降级到全量；新增表格与滚动容器必须同样保守，禁止跨格片段被复用。 | `crates/zl-layout/src/incremental.rs:31-58` |
| 10 页 B10 基线中**没有** `<table>` 页面（`PAGES` 为 index/demo/hello/cjk/m2-margin/m2-position/m2-float/m2-flex/m2-overflow/m2-inline）；表格夹具应另建，不混入这 10 页。 | `crates/zhulong/tests/render_regression.rs:17-28` |
| QA 布局范式已就位：`lay()` 以 `BitmapFont` 全量布局、`frag(id)` 按 DOM id 精确取片段、`near()` 容差 0.05px，可作本轮几何断言模板。 | `crates/zl-layout/tests/qa_m2_round2.rs:17-44` |

---

## 2. 产品目标与用户故事

### 2.1 产品目标（3 个，正交）

| # | 目标 | 衡量方式 |
| --- | --- | --- |
| **MG1** | **表格能正确显示**：页面作者写的 `table/tr/td/th` 按表格网格排布，`th` 有默认强调样式，`rowspan/colspan` 真正占位而非忽略。 | L1-T01～T05 全通过；新增表格夹具的几何断言与独立 PNG/read_pixel 断言成立；既有 10 页 PNG 零字节变化。 |
| **MG2** | **flex 声明与结果一致**：`row/column-reverse`、`wrap-reverse` 的方向语义生效，`align-self` 能逐项覆盖 `align-items`，显式交叉轴尺寸不再被 stretch 吃掉。 | L1-F01～F04 全通过；同一夹具的正向/反向几何有确定差异；`qa_m2*` 既有断言不回退。 |
| **MG3** | **容器内内容可滚、可验、不倒退**：`overflow:auto/scroll` 容器有独立滚动位置，绘制与命中共用同一偏移；与页面级 `set_scroll`、增量渲染边界清楚。 | L1-S01～S03 全通过；增量绘制与全量绘制逐像素相等；2230/0/6 基线只增不减；六条硬边界成立。 |

### 2.2 用户故事（5 条）

| # | 角色 | 故事 | 可验收判据 |
| --- | --- | --- | --- |
| **US-L1-1** | 页面作者 | 作为页面作者，我希望 `table/tr/td/th` 渲染成规整的行列，这样本地 HTML 报表不需要改成 div 也能看。 | L1-T01/T02/T05；3 列 300px 表格的同列单元格 `x` 严格等于 `0/100/200`。 |
| **US-L1-2** | 页面作者 | 作为页面作者，我希望 `colspan/rowspan` 的效果与声明一致（跨出的格子留空、不叠字），这样简单合并表头能正确呈现。 | L1-T03；`colspan=2` 宽度为单列 2 倍，`rowspan=2` 高度为单行 2 倍且下一行对应槽位无重复文本。 |
| **US-L1-3** | 页面作者 | 作为页面作者，我希望写了 `flex-direction:row-reverse` / `align-self:flex-end` 后，实际布局与声明一致，而不用靠反向写 DOM 来 workaround。 | L1-F01/F03；几何坐标按第 3.1 节具体 px 断言。 |
| **US-L1-4** | 页面使用者 | 作为页面使用者，我希望长内容能在固定高度的 `overflow:auto` 容器内滚到可见区，且「看到的位置」等于「点到的元素」。 | L1-S01/S02；`scroll=80` 时同一视口点的 `hit_test` 节点与绘制内容一致，裁剪外零命中。 |
| **US-L1-5** | QA / 验收者 | 作为 QA，我希望三项能力有**自造向量**与确定性判据：几何用 px、像素用 `read_pixel`/基线、行为用 API 返回值，而不是「看起来对」。 | L1-X01；QA 独立复验（不复用工程师样例），判定 `ROUTE: NoOne` 后结项。 |

---

## 3. 需求池（P0 / P1 / P2）

> **P0** = 本轮必做，**共 13 条**｜**P1** = 本轮明确不做、登记为后续组候选｜**P2** = 明确不承诺项。
> 每条判据的输入 HTML/CSS 均可直接构造；几何容差统一 `|实测 − 期望| < 0.05px`（沿用 QA M2 范式）。

### 3.1 P0 —— 必做（13 条）

| 编号 | 归属 | 用户可见价值 | 可验收判据（QA 可独立判定） | 追溯 |
| --- | --- | --- | --- | --- |
| **L1-T01** | 表格识别与列宽 | 表格按行列排布，不再是一串块 | ① 输入 `<table style="width:300px"><tr><td id=a>A</td><td id=b>B</td><td id=c>C</td></tr><tr>…</tr></table>`（视口 800×600）：三列等宽，`a/b/c` 的 `rect.x` 分别为 `0/100/200`、`rect.width` 均为 `100`（无 padding/border 的夹具）；② 列数 = 各行 `colspan` 之和的最大值，最小 1；`width:auto` 时列宽 = 表格内容宽 / 列数；③ 同一行单元格 `rect.y` 相等，第 n 行 `y` = 前 n−1 行行高之和，表高 = 各行高之和，`LayoutTree.content_height` ≥ 表底；④ 表名由元素标签识别，`display:none` 仍不生成盒子；`col/colgroup` 仍按 UA 隐藏。 | B09 / §7.2 裁定 1 |
| **L1-T02** | `th` 默认样式 | 表头一眼可辨 | ① `th` 计算样式 `font_weight == 700`、`text_align == Center`；`td` 保持 `400` / `Start`；② 同文本同宽夹具中，`th` 的文本片段相对单元格内容盒水平居中（左右留白差 < 0.5px），`td` 不居中；③ 作者样式（`th{font-weight:400;text-align:left}` 或行内样式）能覆盖 UA；④ 加粗沿用既有合成加粗口径（R13），**不加载真实粗体 face**。 | B09 原规格 |
| **L1-T03** | `rowspan/colspan` 占位 | 合并单元格不再被忽略 | 选型 = **占位**（见第 5 节），判据：① 3 列 300px，`<td colspan=2 id=d>` 的 `rect.x==0 && rect.width==200`，同行下一格 `x==200`；② `<td rowspan=2 id=f>` 的 `rect.height == 行高₁ + 行高₂`，下一行该列槽位被占，后续单元格依次右移（`x==100/200`），`f` 的文本只出现 1 次；③ 任一单元格无 `rect` 与其他单元格 `rect` 相交（容差 0.05px）；④ `colspan/rowspan` 为 `0`、负数、非整数时按 1；超过列数/剩余行数时夹到上限，不 panic、不产生负尺寸或 NaN。 | B09 原规格 |
| **L1-T04** | 嵌套与换行 | 长文本与嵌套表格不撑破单元格 | ① `td` 内长文本按既有 B11 断行规则在单元格内容宽处换行，任何文本片段的 `rect.right()` ≤ 单元格内容盒 `right()` + 0.5px；② `td` 内嵌 `<table style="width:100%">` 时，内层表格用单元格内容宽作包含块，内层列宽 = 该宽 / 内层次数，内外层几何互不重叠；③ 显式 `padding/border/width` 的单元格按既有盒模型口径计算，`content_rect()` 不含 padding/border；④ `content_height` 覆盖最深的嵌套表格底部。 | B09 + B11 |
| **L1-T05** | 表格 PNG 与红线 | 视觉结果可独立复核 | ① 新增 `examples/m2-table.html` 与独立 QA 断言（新快照文件或 `read_pixel`），不加入 `render_regression.rs` 的 10 页 `PAGES` 列表；② 既有 10 页快照逐字节一致（未设 `UPDATE_SNAPSHOTS` 时 `every_example_matches_its_png_baseline` 1/1 通过）；③ 表格页无 panic、无非有限几何（`Rect` 四字段全部 `is_finite()`）。 | B10 / B09 |
| **L1-F01** | `row/column-reverse` | 主轴方向与声明一致 | ① 容器 `width:300px`、3 个 `width:20px` item、`justify-content:flex-start`：`row` 得 `x=[0,20,40]`，`row-reverse` 得 `x=[280,260,240]`；② 容器 `height:60px`、3 个 `height:10px` item：`column` 得 `y=[0,10,20]`，`column-reverse` 得 `y=[50,40,30]`；③ `row-reverse + justify-content:space-between`（同上 3 item）得 `x=[280,140,0]`，证明「顺序反转」与「主轴对齐」未重复反转；④ 既有正向 flex 测试逐条通过。 | R15 / B06 裁定 4 |
| **L1-F02** | `wrap-reverse` | 多行方向从底往上 | ① 容器 `width:50px;flex-wrap:wrap`、3 个 `30×10` item：正向 `y=[0,10,20]`；改 `wrap-reverse` 后 `y=[20,10,0]`，容器高度仍 `30`；② 每行内 item 保持 DOM 顺序（除非同时声明 `row-reverse`，该组合另断言不丢项、不重叠）；③ `nowrap` 语义不变。 | R15 |
| **L1-F03** | `align-self` 解析与生效 | 单个 item 可覆盖容器对齐 | ① `zl-css` 新增 `AlignSelf`（`Auto` 初始值与 `flex-start/start/center/flex-end/end/stretch/baseline`），`Style` 增字段 `align_self` 且**不继承**，longhand 表登记 `align-self`；非法值保持 `Auto`；② 容器 `100×60; align-items:center`，item a `20×10`（默认）、b `20×10; align-self:flex-end`、c 无高 `align-self:stretch`：`a.y==25`、`b.y==50`、`c.y==0 && c.rect.height==60`；③ 列向容器同样的交叉轴断言成立（`x` 替代 `y`）；④ 未声明 `align-self` 的 item 行为与基线逐项一致。 | R15 / 架构 §10 R15 |
| **L1-F04** | R21：显式交叉轴尺寸不被 stretch 覆盖 | 写死的宽度不会被拉满 | ① 容器 `display:flex;flex-direction:column;width:100px`、默认 `align-items:stretch`，item a/b 各 `width:10px;height:40px`、item c 不写宽：`a/b.rect.width==10`，`c.rect.width==100`；② 同一夹具加 `flex-wrap:wrap` 后无列重叠（相邻 item 的 `rect` 不相交），既有 `qa_m2_bugfix.rs:87-89` 用 `align-items:flex-start` 的用例仍绿；③ `align-self:stretch` 只拉伸**交叉轴尺寸为 auto** 的 item（与 L1-F03 ③ 同一判据）；④ `align-items:flex-start/center/end` 的既有断言零回退。 | R21 |
| **L1-S01** | 容器滚动几何 | 溢出内容能滚到、能夹住 | ① 输入 `<div id=s style="width:100px;height:50px;overflow:auto"><div id=t style="height:200px"></div></div>`：容器 `clip == (0,0,100,50)`，可滚范围 `(0..0, 0..150)`；② 新增容器级 API（命名由架构师定，如 `Page::set_container_scroll(node, (dx,dy))` / `container_scroll(node)` / `scroll_range(node)`）在 `offset=(0,80)` 时返回实际生效值 `(0,80)`，`(0,1000)` 夹到 `(0,150)`，负值夹到 `0`；③ `overflow:hidden` 的范围恒为 `(0,0)` 且设置 API 不改几何；`overflow:visible` 不产生 clip；④ 容器偏移**不改变** `Page::content_size()` / `Page::clamp_scroll()` / `LayoutTree` 几何——它是绘制与命中的视图变换，不是重排。 | R14 / 架构 §7.11.1 |
| **L1-S02** | 绘制与命中同步 | 看到哪就点到哪 | ① 容器滚动 80 后 `Page::paint(page_scroll=(0,0))` 中 `t` 的可见像素相对未滚动时上移 80px，超出 `clip` 的部分不可见（`read_pixel` 在 clip 外取背景色）；② `Page::hit_test` 在同一视口点 `(10,10)` 返回 `t`，`(10,49)` 返回 `t`，`(10,50)` 不返回 `t`（裁剪外零命中）；`link_at` 与绘制一致；③ 滚动条仍是 `SCROLLBAR_WIDTH=10` 的 `rgb8(222,222,222)` 占位条，位置固定在容器右边缘（本例 `x=90`），**不随内容滚动位移**；④ 页面级 `set_scroll` 与容器偏移叠加时（页面 y=20 + 容器 y=80），绘制/命中/链接三者给出同一结果。 | R14 / B07 / §9.10 第 4 条 |
| **L1-S03** | 交互边界与增量渲染 | 能力边界清楚、不产生残影 | ① v1 **不进入**外壳 `wheel()`/`key()` 路径（依据 1.3：事件无坐标），容器滚动只通过内核 API 调用；QA 断言外壳既有 `wheel/clamp` 测试逐条不变；② 仅改容器偏移时 `Page::relayout_dirty()` 返回 `Rect::ZERO`（无 DOM/样式/布局变化），调用方必须走全量 `paint` 或以容器 clip 为脏区调 `paint_tree_region`；增量结果与全新 `Page::load` 全量绘制**逐像素相等**；③ 容器偏移变化后再调 `Page::set_scroll`（整数/亚像素两种偏移）仍与全量 paint 逐像素相等，无 fixed 鬼影、无二次合成变暗（M4 三项 P0 修复不回退）；④ 嵌套滚动容器只支持「按 node 显式指定」的单层滚动，不实现事件链式传递。 | R14 / M4 / 架构 Q2 |
| **L1-X01** | 红线守门与独立验收 | 结项时全部硬约束可验证 | ① 全量 `cargo test --workspace --offline` ≥ **2230 通过 / 0 失败 / 6 忽略**，只增不减；② 六条硬边界 C1–C6 + C7 逐条成立；③ 10 页 PNG 逐字节一致；④ 冻结类型零 diff；⑤ QA 用**自造对抗向量**独立复验三项能力（不复用工程师样例），判定 `ROUTE: NoOne` 后结项。 | 第 4 节 / QA 范式 |

### 3.2 P1 —— 本轮不做，登记为后续组候选（5 条）

| 编号 | 需求 | 判定口径 | 归属 |
| --- | --- | --- | --- |
| **L1-T06** | `border-collapse`/`border-spacing`、`caption`、`colgroup/col`、按内容自动列宽（`table-layout:auto`）、`vertical-align` 单元格语义 | 本轮只做「列宽均分 + 占位」，不承诺 CSS 表格完整规范；见第 5 节不承诺表 | 后续布局组 |
| **L1-F05** | `align-self` 的 `baseline` 真基线对齐 | v1 与 `AlignItems::Baseline` 现状一致，按起点处理；不做真基线计算 | 后续布局组 |
| **L1-S04** | 滚动条滑块按比例显示 + 命中拖动 | v1 只画占位灰条、不响应拖动；改变外观会影响 `m2-overflow.png` 基线，须单独裁定 | 后续布局/交互组 |
| **L1-S05** | 外壳滚轮/键盘路由到鼠标下的容器、嵌套容器滚动链 | 平台 `Event::MouseWheel` 无坐标，需改公开事件与外壳；与「GUI 消费增量 API」「浏览器小功能」同组做 | 后续 GUI/小功能组 |
| **L1-T07** | 大表格布局性能优化 | 本轮不设性能阈值、不写推算数字；先保证几何正确 | 条件触发 |

### 3.3 P2 —— 明确不承诺（不在本轮完成判定内）

| 编号 | 不承诺项 | 口径 |
| --- | --- | --- |
| **L1-P01** | CSS 表格完整规范 | 见第 5 节「不承诺项」表。 |
| **L1-P02** | GPU 合成、触摸板/惯性滚动、原生滚动条外观 | 无任何实现或验证计划。 |
| **L1-P03** | 代理接线、M9 云端 | 用户 U-L1-4 明确不做。 |
| **L1-P04** | 字体回退链、GPOS 整形、GUI 消费增量 API、浏览器小功能 | 属第二至第四组，本轮不夹带。 |

---

## 4. 硬性边界（不可协商，全部写进验收）

| # | 边界 | 验收方式 |
| --- | --- | --- |
| **C1** | 核心 crate 全部 `#![forbid(unsafe_code)]`；真 `unsafe` 仍**只**在 `zl-platform/src/win32.rs`（25 处）与 `schannel.rs`（14 处），白名单不扩大、不新增文件。 | 静态检查：新增/修改 crate 根部属性 + 白名单外 unsafe 0 处 + `// SAFETY:` 计数可解释。 |
| **C2** | **零第三方依赖本轮不放松**：不得新增依赖，不碰 `Cargo.lock` 的 `source =` 行（当前 157 行）；两枚存量闭包 wasmi/boa 仅维持存量使用。 | `git diff Cargo.lock` 中 `source =` 行零变化；`cargo tree` 包名集合与基线一致；CI `check-deps` 通过。 |
| **C3** | 全量测试 **2230 通过 / 0 失败 / 6 忽略**（2026-12-08 合并后实测），只增不减；冻结类型零 diff：`TimelineKind` 11 变体、三字段 `StepEvent::LayoutDependency`、`SemanticSnapshot` SCHEMA。 | `CARGO_INCREMENTAL=0 cargo test --workspace --offline`，对全部 `test result:` 行求和；冻结文件 diff 审查。 |
| **C4** | 既有 10 页 PNG 回归基线：若新行为导致差异，**必须有明确裁定与显式更新策略**（`UPDATE_SNAPSHOTS=1` + 变化文件随交付提交 + 原因写入设计文档），**不得静默改基线掩盖回退**；未涉及页面逐字节一致。本轮预期：10 页全部零变化（表格夹具另建，滚动条外观不变）。 | 未设 `UPDATE_SNAPSHOTS` 时 `render_regression` 1/1 通过；若任一 PNG 变更，审查提交中是否含显式裁定记录，否则判失败。 |
| **C5** | 所有注释、文档、CLI 输出用**简体中文**；错误文本不裸写枚举名。 | 新增文件抽查 + QA 自造非法输入断言。 |
| **C6** | 交付范围锁定为第 3.1 节 **13 条 P0**；不夹带代理、M9、字体回退/GPOS、GUI 增量 API、浏览器小功能、X11、本地首页外链、R18 浮动绕排迭代。 | 逐条对照 P0；范围外变更须主理人新裁定。 |
| **C7** | 既有 `Page` 18 个公开方法签名与行为不变；`Style` 新增 `align_self` 为**加法式**字段，默认值 `Auto`；`Style::to_json` 是否暴露新键按第 8 节 Q-L1-7 裁定，不得静默改变 CLI 输出基线。 | 公开接口 diff 审查；`styled_document.rs` / `qa_m5_a3_behavior.rs` 的函数指针断言仍编译通过；CLI 输出对照用例零回退。 |

---

## 5. 表格范围选型：明确「占位」而非「真正跨格」

| 项 | 本轮选型 | 含义与验收 |
| --- | --- | --- |
| **整体规格** | 沿用架构 §7.2 B09 原文：**列宽均分、`th` 加粗居中、`rowspan/colspan` 占位**。 | 不扩写为 CSS Table 完整算法。 |
| **列宽** | 均分：列数 = `max(各行 colspan 之和)`，`列宽 = 表格内容宽 / 列数`（f32，不取整）。 | L1-T01 ①② |
| **`colspan=n`** | **槽位占位**：该单元格 `rect.width = n × 列宽`，覆盖 n 个连续列槽；被覆盖槽位标记占用，同行后续单元格右移；内容只在该单元格内排版一次。 | L1-T03 ①③ |
| **`rowspan=n`** | **槽位占位**：该单元格 `rect.height = 连续 n 行行高之和`；下方 n−1 行的对应列槽位标记占用，不生成重复单元格；后续行单元格依次右移。 | L1-T03 ②③ |
| **不承诺** | 不做「跨格内容重排/单元格合并」：不把一个格子的内容流入被占槽位，不做跨行基线对齐、不做跨格边框合并。 | L1-T03 ④、P1 L1-T06 |

**明确不承诺项（按需列 P1/P2，不写进本轮验收）**

| 特性 | 结论 |
| --- | --- |
| `border-collapse` / `border-spacing` / 独立边框冲突解析 | 不承诺（P1） |
| `caption` 的表格外定位、`colgroup/col` 的列属性 | 不承诺（P1）；UA 仍隐藏 `col/colgroup` |
| `table-layout: fixed/auto` 区分、按内容自动列宽、最小/最大内容宽约束 | 不承诺（P1）；本轮恒为均分 |
| `thead/tbody/tfoot` 的重复与层级语义 | 不承诺；按普通行组处理（UA 仍是 `display:block`） |
| 单元格 `vertical-align`、跨行文本基线对齐 | 不承诺（P1） |
| 由 CSS `display:table/table-cell` 形成的匿名表格 | 不承诺；本轮只按元素标签识别 |
| 表格跨页分段（print fragmentation） | 不承诺 |

---

## 6. 容器内滚动 v1 范围表（按现有代码现实能力定）

| 特性 | v1 结论 | 判据 / 说明 |
| --- | --- | --- |
| `overflow: hidden` | **支持（既有行为不变）** | 只裁剪、无滚动范围；L1-S01 ③ |
| `overflow: auto / scroll` | **支持内核级滚动偏移** | 可滚范围 = 内容包围盒 − clip；API 夹取；L1-S01 ①② |
| `overflow: visible` | 不产生 clip、不参与滚动 | 既有语义不变 |
| **滚动条** | **保持 B07 占位外观**：10px 灰条 `rgb8(222,222,222)`，固定在 clip 右边缘，**不随滚动位移、不显示滑块比例** | 保证 `m2-overflow.png` 逐字节一致；滑块与拖动列 P1（L1-S04） |
| **滚动条命中拖动** | **不支持** | 无命中逻辑；QA 断言点击灰条不改变滚动位置 |
| **滚轮 / 触摸板 / 惯性** | **不支持容器内路由** | `Event::MouseWheel` 无坐标（1.3），外壳 `wheel()` 保持页面级；列 P1（L1-S05） |
| **键盘滚动容器** | **不支持** | 外壳 `key()` 页面级语义不变 |
| **进入外壳 `wheel()` 路径** | **不进入** | 架构 §7.11.1 Q2 继续有效，避免动 B10/B12 基线 |
| **嵌套容器** | **支持按 node 显式滚动单个容器**；不支持事件链式传递 | L1-S03 ④ |
| **`Page::set_scroll` 语义** | **完全不变**：页面级整数平移 + 露出边条/fixed 区重绘；18 个旧方法零改动 | 容器偏移与之独立、叠加关系见 L1-S02 ④；不得用容器偏移替代 `set_scroll` |
| **与增量渲染关系** | 仅改容器偏移 = 无 DOM/样式/布局变化，`relayout_dirty()` 返回 `Rect::ZERO`；重绘走全量 paint 或以容器 clip 为脏区的 `paint_tree_region` | L1-S03 ②③；禁止出现「看到的与点到的不一致」或残影 |

---

## 7. 接口 / 夹具设计稿（文本形态，无 GUI 变更）

**不适用 GUI 变更**：工具栏、窗口外壳、地址栏、线框与像素基线全部保持 M8/M6B 状态。新增只有内核 API、CSS 样式字段、测试夹具。

```text
// 行为约定；具体命名与落点由架构师定（见第 8 节 Q-L1-2）
Page::set_container_scroll(node: NodeId, offset: (f32, f32)) -> bool   // 是否产生偏移变化；夹取到 scroll_range
Page::container_scroll(node: NodeId) -> (f32, f32)
Page::scroll_range(node: NodeId) -> ((f32, f32), (f32, f32))            // 两个轴的 [min, max]

zl_css::AlignSelf { Auto, Start, Center, End, Stretch, Baseline }       // 初始值 Auto，不继承
Style::align_self: AlignSelf
```

| 要素 | 规则 |
| --- | --- |
| 容器偏移坐标系 | 文档坐标下的「子内容相对 clip 左上角的位移」，正值表示内容向上/左滚；绘制与命中两侧做同一次换算，禁止一侧漏加。 |
| 页面级 `scroll` | 仍用架构 §9.10 的 `(dx, dy)` 元组；最终视口位置 = 文档位置 − 容器偏移 − 页面偏移。 |
| 表格片段 | 新增表格/行/单元格的片段角色（新增 `FragmentKind` 变体或复用 `Block` + 角色标记，由架构师定）；必须保证 `LayoutTree::dump()` 可区分表格与块。 |
| 测试夹具 | `examples/m2-table.html`（表格展示页，不进 10 页 `PAGES`）；容器滚动夹具由 QA 自造，几何断言用 `lay()/frag(id)` 范式，像素断言用 `read_pixel`。 |
| 既有输出 | 未涉及页面时 `open/render/dom/layout/task/ipc/webapi/kb/api` 输出逐字节不变；`Style::to_json` 新增键按 Q-L1-7 处理。 |

---

## 8. 待确认问题（仍需架构师 / 用户拍板）

> 每条给出**推荐默认值**；只在用户未否决时作为推进依据，被否决则按用户裁定改。

| # | 问题 | 推荐默认值 | 影响面 |
| --- | --- | --- | --- |
| **Q-L1-1** | 表格片段表达：新增 `FragmentKind::{Table,Row,Cell}` 还是复用 `Block` 加角色标记？ | 新增显式变体，便于 `dump()` 与 QA 断言；`Fragment` 公开字段保持加法式，不删改既有字段。 | L1-T01～T05、增量安全门 |
| **Q-L1-2** | 容器滚动偏移存在哪里：`Page` 侧 `HashMap<NodeId,(f32,f32)>` 还是 `Fragment` 字段？ | 存 `Page` 侧：`LayoutTree` 保持纯布局产物，`relayout_dirty` 不因滚动而失效；`Page::paint` 统一传入偏移。 | L1-S01～S03、C7 |
| **Q-L1-3** | `th` 加粗居中放 UA 样式表还是布局/样式计算里按标签硬编码？ | 加进 `zl-css/src/ua.rs` 的 UA 规则（`th { font-weight:700; text-align:center }`），保持「样式由样式表决定」；注意 UA 规则数断言需同步更新。 | L1-T02 |
| **Q-L1-4** | 表格 PNG 基线放哪？ | 新增 `examples/m2-table.html` + 独立 QA 测试/独立快照目录，**不加入** `render_regression.rs` 的 10 页 `PAGES`，避免 B10 基线数量变化。 | L1-T05、C4 |
| **Q-L1-5** | `rowspan/colspan` 超限夹取上限怎么定？ | 夹到「列数 / 剩余行数」；`0`、负数、非整数按 `1`；不 panic、不产生 NaN。 | L1-T03 |
| **Q-L1-6** | 滚动条 v1 是否显示滑块比例？ | **不显示**，保持 B07 全高灰条占位，滚动位置只由内容位移体现；若用户要求滑块，须显式批准更新 `m2-overflow.png`。 | L1-S02、C4 |
| **Q-L1-7** | `Style::to_json` 是否导出 `align_self`？ | 导出（加法式新键），并先跑 CLI 输出对照；若既有输出断言因此失败，由主理人裁定是否保留新键，**不得静默删断言**。 | L1-F03、C7 |
| **Q-L1-8** | 表格与滚动容器在增量布局安全门中的策略？ | 一律整树降级到 `layout_viewport`（与 flex/overflow 现状一致），宁可少复用，不冒险复用跨格片段。 | L1-X01、M4 回归 |
| **Q-L1-9** | 三项的交付顺序（一次交付但内部先后）？ | 按 T → F → S：表格先落地并验 PNG，再 flex（可复用既有 QA 夹具），最后滚动容器（依赖绘制/命中两侧改造）；任一阶段发现基线回退立即停。 | 全部 P0 |

---

## 9. 风险登记

| # | 风险 | 影响 | 处置 | 是否否定范围 |
| --- | --- | --- | --- | --- |
| R-L1-1 | 派单假设「`align-self` 解析已齐全」与代码事实不符（1.3） | 只改布局会导致 `align-self` 永不生效 | 需求池 L1-F03 已含解析/`Style`/longhand，按代码事实执行 | 否 |
| R-L1-2 | UA 把 `table/tr/td/th` 设为 `display:block`，布局识别需按标签而非 computed display | 若改 UA 可能影响既有块级页面基线 | 推荐按标签识别 + UA 仅加 `th` 规则；表格页不进 10 页基线 | 否 |
| R-L1-3 | `rowspan/colspan` 被误做成「真正跨格」 | 超范围实现、验收争议 | 第 5 节选型固定为「占位」，不承诺项单列 | 否 |
| R-L1-4 | 滚动条外观变化冲击 `m2-overflow.png` | 静默改基线即判失败 | v1 保持占位外观；Q-L1-6 | 否 |
| R-L1-5 | 增量复用跨格/滚动片段导致「增量≠全量」 | 残影、几何错乱 | Q-L1-8 整树降级；L1-S03 ②③ 像素对照 | 否 |
| R-L1-6 | 外壳无法路由滚轮到容器（事件无坐标） | 用户误以为容器可滚 | 第 6 节明确 v1 边界，文档/帮助不承诺；列 P1 | 否 |
| R-L1-7 | `Style` 加字段影响 `to_json` / CLI 输出 | 既有输出断言失败 | Q-L1-7 先裁定再改；不静默删断言 | 否 |
| R-L1-8 | 大表格布局耗时不确定 | 排期误判 | 本轮不设性能阈值、不写推算数字；L1-T07 列 P1 | 否 |

---

## 10. 完成判定（第一组结项条件）

1. 第 3.1 节 **13 条 P0** 验收判据逐条通过；P1（5 条）明确登记为后续组，P2 明确不在判定内。
2. 第 4 节 **C1–C7 七条硬边界**全部成立。
3. 全量 `cargo test --workspace --offline` ≥ **2230 通过 / 0 失败 / 6 忽略**；冻结类型零 diff；10 页 PNG 逐字节一致（或变更处附有显式裁定与更新记录）。
4. 第 1.2 节 **17 项覆盖关系**已在架构设计文档中留追记；历史文档原文未改写。
5. QA 使用**自造对抗向量**独立复验三项能力（不复用工程师样例），判定 `ROUTE: NoOne` 后结项。
6. 第 8 节 **9 项待确认问题**均有默认值记录，被推翻的项有用户/主理人裁定留痕。
7. 交付物只有第一组；代理、M9、后三组方向与 X11/本地首页外链零改动。

---

## 11. 给架构师的移交清单

1. **信任既有能力，不重造**：B11 断行器、`overflow::intersect`/`scrollbar`、B07 裁剪与命中、M4 `relayout_dirty`/`set_scroll`/`paint_tree_region`、QA M2 的 `lay()/frag(id)/near()` 范式——本轮是**补齐与接线**，不是重写布局引擎。
2. **两处事实纠偏要写进设计**：① `align-self` 解析实际不存在（R15 原文只对 reverse 成立）；② 平台 `MouseWheel` 事件无坐标，容器滚动不能进外壳路径。
3. **三项选型先定再开工**：表格「占位」语义（第 5 节）、滚动条 v1 外观（Q-L1-6）、增量安全门降级策略（Q-L1-8）。
4. **诚实口径是验收项**：不承诺 CSS 表格完整规范、不承诺滚动条拖动、不承诺性能数字、不把「占位滚动条」写成「可拖滚动条」。
5. **基线纪律**：10 页 PNG 零变化为默认目标；任何变化必须显式裁定 + 更新策略，不得静默。
6. **本 PRD 不修改任何代码或其他文档**；覆盖关系只在此登记，历史原文由主理人在收尾时按惯例另记指针。
