# 烛龙内核渲染/解析缺口补齐 PRD

## 项目信息

| 项 | 内容 |
| --- | --- |
| Language | 简体中文（文档、注释、测试名、提示文案一律中文） |
| Programming Language | Rust（沿用既有 workspace 分层，不引入任何第三方依赖；本 PRD 不涉及 Vite/React 栈） |
| Project Name | `zhulong_render_gaps` |
| 上游基线 | HEAD `f3efc58`；全量 **2439 通过 / 0 失败 / 6 忽略**；M0–M8 与四组并行增强均已 QA `ROUTE: NoOne` 结项 |
| 原始需求复述 | 用户本轮选择「内核渲染/解析缺口」方向。候选缺口为：① grid 布局完全未做；② 表格列宽均分、`rowspan/colspan` 仅占位、`border-collapse` 未做；③ 容器内滚动 v1 只有 10px 灰条占位、无滑块无拖动；④ M4 遗留 `border-bottom` + 非对齐滚动量 1px 接缝。要求先深读代码、裁决范围、再写 PRD；砍掉超出「缺口补齐」定义或基线风险不可控的项，明确写「不做」；不夹带 M9、代理、缩放、多窗口。 |
| 本文效力 | 本 PRD 只定义范围与验收，不含实现代码；实现方案由架构文档与设计裁定落实。历史裁定 `docs/16-layout-prd.md` / `docs/17-layout-design.md`（D-56～D-70）继续有效，本文只在其上做加法式补齐，不推翻表格「标签识别 + 占位语义」与滚动条 v1 的既有裁定。 |

---

## 1. 范围裁决（先调研、后定范围）

> 裁决口径：**只补「已有路径上的缺口」，不新开完整子系统**；默认以「既有页面逐字节不变、新能力只在显式声明时生效」为硬门槛。

| 候选 | 裁决 | 依赖接口与改动落层 | 对既有 10 页 PNG / 表格 PNG 基线的影响 | 风险与收益 / 裁决理由 |
| --- | --- | --- | --- | --- |
| **① grid 布局** | **不做（本轮）**，登记 P1；若主理人坚持须单独立项并先裁定 C6 | `zl-css/src/style.rs:588-599` 现把 `grid` 静默映射为 `Display::Block`、`inline-grid` 映射为 `InlineBlock`；`grid-template-*` 未见任何解析（`style.rs:764-802` 属性表无登记），属**直接丢弃**。要做需：给公开枚举 `Display` 加 `Grid/InlineGrid`、给 `Copy` 的 `Style` 加可复制的轨道描述、`longhands!` 登记、`lib.rs` 再导出、`to_json` 加键；`zl-layout/src/lib.rs:857-866` 的 `inline_item()`、`:420-422` 的 `is_block()`、`:628-638` 的分派、`:434` 的复用门全部要加分支；`incremental.rs:31-65` 安全门要加降级；CSS 值解析要吃 `repeat()` 等 `Value::Function`（`parser.rs:81`）。`zl-dom` 的 `Element.attrs`（`zl-dom/src/lib.rs:32-43`）能承载轨道属性，不是瓶颈。 | 技术上可做到 10 页与表格页零变化（现有 `examples/` 与 10 页无一处声明 `display:grid`，已检索确认）；但**契约面**变化大：公开枚举变体、`Style` 字段、`to_json` 键、所有 `Display` 穷尽匹配点。`Style` 现有字面量均用 `..Style::INITIAL`，加字段不会编译断裂，但仍属公开类型变更。 | 这是**全新布局模式**，不是已有布局的缺口补齐：无既有网格代码可加法式扩展，最小可用集仍要同时定义轨道、自动放置、跨格、gap、对齐与增量降级，QA 面无界，直接冲击「冻结公开签名」与「简洁可验收」。收益不足以抵消范围膨胀。若后续立项，建议最小子集仅：`display:grid` + 显式 `grid-template-columns/rows`（px/%/fr）+ 现有 `gap` + 顺序自动放置；不做 `repeat/minmax`、命名区域、隐式轨道、`grid-column/row` 跨格与真对齐。 |
| **②-a 表格内容自适应列宽** | **本轮做（P0，显式 `table-layout:auto` 触发）** | `zl-css/src/style.rs`：新增 `TableLayout` 枚举（默认 `fixed`）、`Style` 加法式字段、`INITIAL`、不继承、`longhands!` 登记（`style.rs:764-802`）、`zl-css/src/lib.rs:19-21` 再导出、`to_json` 加法式新键；`zl-layout/src/table.rs:49-50`（当前 `列宽 = 表格内容宽 / 列数`）改为按测量后的列宽计算，复用 `Layouter::block()`（`:458`）与 `intrinsic_width()`（`lib.rs:891-902`）；`incremental.rs:37-40` 已对表格整树降级，**无需改增量**。 | `examples/m2-table.html` 与 10 页 `PAGES` 均未声明 `table-layout`，默认仍走原均分路径 → **11 张 PNG 全部零变化**；新能力只在显式 `table-layout:auto` 的页面生效。若 `to_json` 新键触发既有 CLI 精确键集断言，按 C2 上报，不得静默删断言。 | 低风险、高收益：真实报表列宽可用；测量口径与 `colspan` 分摊须冻结（C4）。默认值取 `fixed` 是有意偏离 CSS 规范默认 `auto`，为保基线，须在文档与 C1 中显式登记。 |
| **②-b `border-collapse`** | **本轮做（P0，显式 `border-collapse:collapse` 触发，仅合并相邻单元格共享边）** | `zl-css/src/style.rs`：新增 `BorderCollapse` 枚举（默认 `separate`，等价于现状）、`Style` 加法式字段、`INITIAL`、不继承、`longhands!` 登记、再导出、`to_json` 加法式新键；`zl-layout/src/table.rs:56-90`：测量前按邻居改写该单元格的边框（`Style` 副本传入 `block()`），放置时把结果写回 `Fragment.border/border_color/border_style`；`zl-paint/src/lib.rs:216-245` 的 `border_rects`/`draw_border` **不改**。 | 该属性现被直接丢弃 → 未声明页面逐字节不变；声明后只改变该表。与 ②-a 可组合，组合矩阵须 QA 覆盖；11 张既有 PNG 零变化。 | 中风险、中收益：冲突规则必须冻结（C3），否则实现与 QA 各写一套。明确不做 `border-spacing`、`caption`、`colgroup/col`、表外框与单元格边框合并、跨行基线对齐，避免滑向 CSS Table 完整规范。 |
| **③ 容器内滚动完善（滑块 + 拖动）** | **不做（本轮）**，维持 v1 口径 | 滑块要改 `zl-layout/src/overflow.rs:25-33` 的 `scrollbar()` 与 `zl-paint/src/lib.rs:448-466` 的灰条绘制；拖动还要外壳鼠标事件坐标与 `Page::set_container_scroll`（`zl-engine/src/lib.rs:170-188`）接线。 | **必然改基线**：`m2-overflow.png` 的 10px 灰条外观会变；且至少 `qa_l1_scroll.rs:89`、`qa_indep_scroll.rs:101-102`、`qa_g2_independent.rs:513`、`qa_g2_incremental.rs:275`、`qa_m2_shell.rs:341` 等冻结断言需同步改，属不可控扩散。 | 属**外观 + 交互改版**，不是内核解析/渲染缺口补齐；`docs/16-layout-prd.md` L1-S04 与 `03-progress.md` 已裁定为 P1/P2，并写明「改外观须显式批准更新 `m2-overflow.png`」。本轮不夹带；保持 10px `rgb8(222,222,222)` 固定灰条、不响应拖动。 |
| **④ M4 遗留 1px 接缝** | **本轮做（P0，最小降级修复，不重写 M4 主路径）** | 只动 `zl-engine/src/lib.rs:241-304` 的 `Page::set_scroll` 快路径守卫；`Page::paint` 全量路径、`zl-paint::paint_tree_region_scrolled`、`paint_fragment`（`zl-paint/src/lib.rs:369-468`）与 `Canvas::scroll_by`（`zl-paint/src/lib.rs:94-111`）不改。 | 全量绘制零改动 → 10 页与表格 PNG 零变化；整数滚动快路径保持（防性能回退），只让小数绝对滚动量退化为全量。 | 真 bug、小改动、可证伪。疑似根因：守卫（`:254`）只检查 Δ 是否为整数；当 `prev=(0,0.5)`、`next=(0,20.5)` 时 Δ=20 仍走 `scroll_by` + 边条重绘，但脏区换算带小数，`paint_fragment:421-430` 先按脏区裁 `rect` 再交给 `draw_border`，`border_rects`（`zl-paint:216-224`）以裁剪后的矩形重算 1px 下边框位置，与全量路径不一致。该假设须由 QA 自造向量确认或证伪；**P0 判据与具体修法解耦**，只要增量与全量逐字节相等即可。 |

**裁决结果一句话**：本轮做 **②-a 自动列宽 + ②-b 内边框合并 + ④ 1px 接缝** 三项 P0；grid 与滚动条完善明确写「不做」。

---

## 2. 产品定义

### 2.1 目标（3 个正交目标）

| 编号 | 目标 | 可度量口径 |
| --- | --- | --- |
| G1 | 表格从「恒均分 + 占位」补齐为「显式声明后按内容定列宽、相邻单元格边框合并」 | U-G5-1～U-G5-3 全部验收通过；未声明新属性的表格几何与 PNG 与基线逐字节一致 |
| G2 | 消除 M4 增量滚动在小数绝对滚动量下的 1px 接缝 | U-G5-4：QA 自造 `border-bottom` + 非对齐滚动向量下，增量画布与全新 `Page::load` 全量画布 `rgba8()` **逐字节相等** |
| G3 | 能力加法式落地，不破坏冻结契约 | 全量测试 ≥ 2439/0/6；11 张 PNG 零变化；公开签名零删改；零新依赖；unsafe 白名单零增；全中文 |

### 2.2 用户故事

1. 作为页面作者，我希望声明 `table-layout:auto` 后长短不一的列按内容取宽，这样本地报表不需要手改 `width` 也能读。
2. 作为页面作者，我希望声明 `border-collapse:collapse` 后相邻单元格只留一条边框，这样表格不会出现粗细不均的双线。
3. 作为内核使用者，我希望小数滚动位置的增量绘制与全量绘制像素完全一致，这样窗口滚动时不会看到 1px 亮缝。
4. 作为主理人，我希望新能力只在显式声明时生效，这样既有 10 页基线与冻结 QA 断言无需改动。

### 2.3 非目标（明确不做）

- **grid 布局**：本轮不新增 `Display::Grid`，不解析 `grid-template-*`，不做轨道放置。
- **滚动条滑块与拖动**：保持 10px 灰条占位；不改 `m2-overflow.png`；不接外壳鼠标路由。
- **CSS 表格完整规范**：不做 `border-spacing`、`caption`、`colgroup/col` 列属性、`display:table*` 匿名表格、单元格 `vertical-align`、跨格内容重排、表外框与单元格边框合并、打印分页。
- **增量复用表格**：继续整树降级到全量布局（`incremental.rs:37-40` 现状不变）。
- **已裁定项零夹带**：M9 云端、代理接线、缩放、多窗口、X11 后端、CLI 脚本 DOM 回灌。
- **不碰字体/GPOS、GUI 增量 API、浏览器小功能**等已结项内容。

---

## 3. 现状事实与代码位置（调研结论）

| 事实 | 代码位置 | 对范围的影响 |
| --- | --- | --- |
| `Display` 仅 `Inline/Block/InlineBlock/Flex/InlineFlex/None`，无 grid | `crates/zl-css/src/style.rs:37-53` | grid 需动公开枚举，故本轮不做 |
| `display:grid` → `Display::Block`，`inline-grid` → `InlineBlock`；`table-layout`/`border-collapse` 不在 `longhands!` 属性表 | `style.rs:588-599`、`style.rs:764-802` | 两项新属性可加法式登记；默认保持原计算样式 |
| `Style` 为 `Copy`，字段固定；所有外部字面量均用 `..Style::INITIAL` | `style.rs:97-172`、`zl-layout/src/lib.rs:657-670`、`qa_m2.rs:153` 等 | 新增两个 `Copy` 枚举字段不会造成编译断裂；`to_json` 新键按 C2 处理 |
| `to_json` 键序固定，现有断言按键取值、未见精确键集比较 | `style.rs:340-400`、`style.rs:1427` 附近 | 新键为加法式；若 CLI 快照出现键集断言失败须上报 |
| 表格两遍法：先扫槽位网格，再测单元格内容行高；列宽恒 `内容宽 / 列数`；`rowspan` 高 = 跨入行高之和，不做跨格重排 | `crates/zl-layout/src/table.rs:43-113`、`table.rs:165-191` | 自动列宽只替换「列宽」计算，行高与跨行定位继续复用；边框合并需在测量前改写单元格边框 |
| 表格按元素标签识别，UA 仍为 `display:block`；`th` 加粗居中在 UA | `zl-layout/src/lib.rs:562-570`、`crates/zl-css/src/ua.rs:7-36` | 不改 UA、不改标签识别（D-56/D-58 继续有效） |
| 内容宽测量可复用：`intrinsic_width()` 取子树右边界；`block()` 接受显式包含块宽 | `zl-layout/src/lib.rs:891-909`、`lib.rs:458-603` | min/max 内容宽无需新增文本引擎接口 |
| 表格/滚动容器在增量布局安全门中整树降级 | `crates/zl-layout/src/incremental.rs:31-65`（`:37-40` 表格标签、`:46` 裁剪） | 新表格能力不会污染增量复用；无需改增量布局 |
| 裁剪盒由 `overflow.clips()` 生成，按内边距盒记录 | `zl-layout/src/lib.rs:554-561` | 滚动相关能力继续复用，不在本轮改 |
| 边框绘制由 `border_rects` + `draw_border` 完成；局部重绘先把 `rect` 与脏区相交再画 | `crates/zl-paint/src/lib.rs:216-245`、`lib.rs:421-431`；`zl-paint/src/region.rs:19-56` | 1px 接缝的根因假设落在这里，但修复优先放在 `Page::set_scroll` 守卫，保持绘制层零改动 |
| `Page::set_scroll` 快路径仅检查 Δ 为整数；非整数 Δ 或半透明底色退全量 | `crates/zl-engine/src/lib.rs:241-304`（`:254` 守卫） | 接缝修复的最小落点：增加绝对滚动量整数对齐条件 |
| 容器滚动 v1：`set_container_scroll` / `container_scroll` / `scroll_range` / `scrollable_container_at` 已落地；灰条固定 clip 右缘 | `zl-engine/src/lib.rs:139-235`、`zl-paint/src/lib.rs:448-466`、`zl-layout/src/overflow.rs:8-33` | 能力已够本轮定义；滑块与拖动不做 |
| 10 页基线清单固定；表格 PNG 独立目录，不进 `PAGES` | `crates/zhulong/tests/render_regression.rs:17-28`、`qa_l1_table_snapshot.rs:1-41` | 本轮不新增/更新任何 PNG 基线 |
| 全量基线 2439/0/6；红线锁 `Cargo.lock` 157 行 `source =`、unsafe 仅 win32 25 / schannel 14 | `docs/03-progress.md:306`、`crates/zhulong/tests/qa_l1_redline.rs:18-70` | 直接作为验收硬指标 |

---

## 4. 需求池

> **P0 = 本轮必做，共 5 条**；每条必须可测、可验收。**P1/P2 = 登记项，不进本轮完成判定。**

### 4.1 P0 —— 必做

| 编号 | 需求 | 验收判据（必须逐条可测） | 落层 |
| --- | --- | --- | --- |
| **U-G5-1** | 两个 CSS 属性全链路落地且默认行为不变 | ① `style_of("<table style='table-layout:auto'>")` 与 `style_of("<table style='border-collapse:collapse'>")` 分别得到非默认枚举值；② 未声明两属性时计算样式枚举为 `Fixed` / `Separate`，且与该 HEAD 的计算结果一致；③ 两属性**不继承**（子 `td` 默认仍为 `Fixed`/`Separate`）；④ `longhands!` 登记、`zl-css/src/lib.rs` 再导出、`Style::INITIAL` 默认值齐备；⑤ `to_json` 以加法式新增两个键，既有键与键值零变化；若任一 CLI 快照出现键集精确断言失败，**上报主理人裁定，不得静默删改断言**。 | `zl-css` |
| **U-G5-2** | `table-layout:auto` 内容自适应列宽 | ① 视口 800×600、`<table style="width:400px;table-layout:auto">` 一行三格，内容宽分别约 40/160/80px：三列 `Cell.rect.width` 明显不等，且长内容列宽 > 短内容列宽；② 三格内容总宽不足 400px 时按内容取宽并按 C4 规则分配剩余空间，列宽之和（含必要的容差 ≤0.5px）等于表格内容宽；③ 内容总宽超过 400px 时各列不小于其最小内容宽（除总和超出可用宽时按 C4 比例收缩），无非有限值；④ `colspan=2` 的单元格，其 min/max 宽按 C4 均摊到所跨两列；⑤ 未声明 `table-layout:auto` 的表格（含 `examples/m2-table.html`）列宽仍严格等于 `内容宽 / 列数`，`m2-table.png` 逐字节零变化；⑥ 行高、跨行高、`th` 加粗居中、嵌套表格与既有 span 夹取规则全部保持。 | `zl-layout/src/table.rs` |
| **U-G5-3** | `border-collapse:collapse` 相邻单元格内边框合并 | ① 两列相邻单元格各声明 `border:2px solid`：声明 `collapse` 后共享边界只保留一条 2px 边框，未声明时仍是两条（现状）；② 宽度不同的相邻边按 C3 冻结规则取一条，颜色/样式取胜者；③ 只有 `collapse` 生效，`separate`、缺省值、非法值均保持现状；④ 与 `table-layout:auto` 同时声明时两能力正交，几何与边框均正确；⑤ 不改变 `draw_border`/`border_rects`，不改全量绘制路径；⑥ 表外框、`caption`、`colgroup`、跨行边框冲突不在本条范围，夹具必须避开；⑦ 既有表格 PNG 零变化。 | `zl-css` + `zl-layout/src/table.rs` |
| **U-G5-4** | M4 1px 接缝修复 | ① QA 自造 HTML 含 `border-bottom:1px solid black` 的多段块，视口高度小于内容高；② 先全量绘制 `prev=(0,0.5)`，再以 `set_scroll(next=(0,20.5), prev=(0,0.5))` 走增量，与全新 `Page::load` 后全量绘制 `next=(0,20.5)` 的 `rgba8()` **逐字节相等**，不得有 1px 亮缝/暗缝；③ 再连滚若干次（如 `(0,40.5)`、`(0,60.5)`）仍逐字节相等；④ 整数滚动 `(0,0)→(0,20)` 仍返回局部脏区矩形而非整屏，快路径不回退；⑤ 既有 `m4_incremental.rs` / `qa_g2_incremental.rs` 全部通过，无 fixed 鬼影、无二次合成变暗。 | `zl-engine/src/lib.rs` 的 `Page::set_scroll` |
| **U-G5-5** | QA 自造向量与基线守门 | ① QA 独立编写对抗向量（新测试文件），覆盖 U-G5-1～U-G5-4 的正常值、边界值、非法值、组合值与「未声明即不变」对照；工程师自测不得代替 QA 向量；② `qa_l1_redline` 四项依赖/unsafe/中文/冻结锚点全绿；③ `render_regression` 10 页 PNG 与 `qa_l1_table_snapshot` 表格 PNG 均逐字节零变化；④ 全量 `cargo test --workspace --offline` 通过数 ≥ 2439、失败 0、忽略 ≤ 6。 | `tests/`（新增），不碰既有 PNG |

### 4.2 P1 —— 登记为后续候选，本轮不做

| 编号 | 需求 | 本轮处置 |
| --- | --- | --- |
| **U-G5-6** | grid 最小显式子集（`display:grid` + 显式轨道 + 顺序自动放置） | 本轮不做；须主理人先裁定 C6 并单独立项，接受公开枚举/字段变更后再排期 |
| **U-G5-7** | 滚动条滑块比例显示 + 命中拖动 | 本轮不做；必须先裁定 `m2-overflow.png` 基线更新与至少 6 处冻结断言的同步策略 |
| **U-G5-8** | CSS Table 完整规范（`border-spacing`、表外框冲突、`colgroup`、真跨格重排） | 本轮不做；超出「缺口补齐」定义 |

### 4.3 P2 —— 明确不承诺

- 表格大表性能优化指标、打印分页、单元格垂直对齐、跨行基线对齐。
- GPU 合成、触摸板/惯性滚动、原生滚动条外观。
- M9 云端、代理接线、缩放、多窗口、X11 后端、CLI 脚本 DOM 回灌。
- 任何 PNG 基线的隐式更新（`UPDATE_SNAPSHOTS=1` 只许显式裁定后使用，本轮预期完全不用）。

---

## 5. 待确认问题（C1～C7）

> 每项给出**推荐默认值**；主理人未否决时按默认值推进，被否决则改按裁定，并在设计文档留痕。

| 编号 | 问题 | 推荐默认值 | 影响 |
| --- | --- | --- | --- |
| **C1** | `table-layout` 默认口径。CSS 规范默认 `auto`，但本内核既有行为是均分 | 默认 `fixed`（= 既有均分），只有显式 `auto` 才启用新算法；在文档显式登记此偏离 | 决定 11 张 PNG 是否零变化；若改成规范默认，表格 PNG 必变，须另立裁定 |
| **C2** | `Style::to_json` 是否导出两个新属性键 | **导出**（加法式新键，位置在 `overflow` 之后）；若既有 CLI 快照断言精确比键集则上报，不静默删断言 | 影响 CLI 输出契约与 QA 断言面 |
| **C3** | `border-collapse` 冲突规则 | 只处理**相邻单元格共享边**：取宽度较大者；宽度相同取右/下侧单元格；颜色/样式随胜者；胜者画整条边框，败者对应边置 0；**表外框与单元格边框不合并** | 决定 U-G5-3 实现与 QA 期望是否一致；规则不冻结必然出现「实现自证」 |
| **C4** | 自动列宽的 min/max 测量与 `colspan` 分摊口径 | min：包含块宽 0 的 `block()` 测得 `intrinsic_width`；max：包含块宽取有限上限 10000px 测得 `intrinsic_width`；总和 ≤ 可用宽时按 max 取宽并平分余量，总和 > 可用宽时以 min 为底按比例收缩；`colspan=n` 的 min/max 各除以 n 均摊到所跨列；全程 f32 有限 | 决定 U-G5-2 的具体数值期望；QA 向量按此口径出断言 |
| **C5** | 1px 接缝修法 | `Page::set_scroll` 快路径守卫追加「`prev` 与 `next` 两轴绝对滚动量均为整数」条件，否则退全量；不改 `draw_border` | 亚像素滚动时性能降级为全量；换取像素正确；须确认可接受 |
| **C6** | grid 是否在本轮破例做最小子集 | **不做**；维持第 1 节裁决。若主理人否决，须先接受 `Display` 公开枚举 + `Style` 字段变更，并把 U-G5-6 提升为 P0 重新排期 | 范围大小与契约风险 |
| **C7** | QA 向量落点与是否新增 PNG 基线 | 新增独立测试文件（如 `qa_g5_render_gaps.rs`），纯几何断言 + `rgba8()` 逐字节对照；**不新增、不更新任何 PNG 基线文件** | 保持 11 张 PNG 清单与 SHA256 快照不变 |

---

## 6. 验收口径（硬指标）

| 项 | 判定标准 |
| --- | --- |
| 功能 | 第 4.1 节 U-G5-1～U-G5-5 的每条编号逐条通过；QA 自造向量独立复验，`ROUTE: NoOne` 才结项 |
| 测试基线 | 全量 `cargo test --workspace --offline` **≥ 2439 通过 / 0 失败 / 6 忽略**，忽略项只减不增 |
| PNG 基线 | 10 页 `PAGES` 与 `layout_l1/m2-table.png` **逐字节零变化**；本轮**不允许**任何页面以「合理变化」为由更新快照；如确需变化，必须先由主理人显式裁定并在设计文档留痕，否则判失败 |
| 公开契约 | 既有公开方法签名零删改；`Display` 不新增变体；`Style` 只加法式增字段且默认值保持；`to_json` 只加法式增键；冻结类型锚点（`qa_l1_redline`）零 diff |
| 依赖与 unsafe | `Cargo.lock` diff 为 0、`source = ` 行数仍为 157、零新第三方依赖；核心 crate `forbid(unsafe_code)`；`// SAFETY:` 仍为 win32 25 / schannel 14，白名单外零命中 |
| 语言纪律 | 新增文档/注释/测试名/用户可见文案一律简体中文；无新占位标记（`TODO` 等） |
| 范围纪律 | grid、滚动条滑块/拖动、M9、代理、缩放、多窗口零夹带；`docs/16-layout-prd.md` / `17-layout-design.md` 既有裁定不被推翻 |
| 诚实口径 | 不把「默认均分」写成 CSS 规范默认；不把「占位灰条」写成可拖滚动条；不承诺未列为 P0 的能力 |

---

## 7. 风险登记

| 风险 | 触发条件 | 缓解 |
| --- | --- | --- |
| 自动列宽测量口径与 QA 期望不一致 | min/max 定义未先冻结 | C4 先裁定；QA 用同一口径自造向量，工程师不得自定容差 |
| 边框合并出现「谁画哪条边」双重绘制或漏画 | 胜者/败者边界未统一 | C3 先裁定；整条归胜者、败者置 0，避免半像素边框 |
| `to_json` 新键冲击 CLI 快照 | 存在精确键集断言 | 按 C2 上报主理人，禁止静默删断言 |
| 接缝修复退化性能 | 大量亚像素滚动全走全量 | C5 明确接受正确性优先；整数滚动快路径必须保留（U-G5-4 ④） |
| 表格能力扩散到增量路径 | 复用门误放行表格 | 保持 `incremental.rs:37-40` 整树降级不变；QA 对增量与全量做逐字节对照 |
| 范围膨胀 | grid 或滚动条被夹带 | 第 1 节裁决表与 2.3 非目标为硬边界；任何破例须主理人新裁定 |
