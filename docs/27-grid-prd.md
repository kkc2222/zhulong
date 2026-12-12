# 烛龙 grid 布局 PRD（七批次之批次 1）

## 项目信息

| 项 | 内容 |
| --- | --- |
| Language | 简体中文（文档、注释、测试名、用户可见文案一律中文） |
| Programming Language | Rust（沿用既有 workspace 分层；零新依赖；本 PRD 不涉及 Vite/React 栈） |
| Project Name | `zhulong_grid_layout` |
| 上游基线 | HEAD `ba42ac8`；全量 **2461 通过 / 0 失败 / 6 忽略**；M0–M8 + M6B + 四组增强 + 内核渲染缺口补齐均已 QA `ROUTE: NoOne` 结项 |
| 原始需求复述 | 用户已明确拍板本轮**要做 grid 布局**，并接受改动公开 `Display` 枚举（这是上一轮砍掉 grid 的唯一原因）。本轮是七个剩余批次中的第 1 批，只做 grid，不夹带缩放、多窗口、滚动条、X11 等其它项。要求先深读代码、再裁决范围、最后写 PRD；P0 必须可测可验收；既有 10 页 PNG 与 `m2-table.png` 逐字节零变化。 |
| 本文效力 | 本 PRD 只定义范围、需求与验收，**不含实现代码与 git 提交**。实现方案由架构文档与设计裁定落实，本组设计编号从 **D-149** 起（承接上一组最高 D-148）。历史裁定 `docs/16-layout-prd.md` / `17-layout-design.md`（D-55～D-76）与 `docs/24-render-gaps-prd.md` / `25-render-gaps-design.md`（D-133～D-148）继续有效，只做加法，不推翻。 |

---

## 1. 用户裁定与覆盖登记

| 编号 | 事项 | 处置 |
| --- | --- | --- |
| **O-1** | `docs/24-render-gaps-prd.md` §5 **C6「grid 不做」** | **被用户新裁定覆盖**：本轮做 grid，且接受公开 `Display` 枚举加变体。原 C6 的其余理由（契约面变化大、QA 面无界）仍然有效，因此本 PRD 用「最小可用子集 + 加法式改动 + 零基线变化」三条硬边界把范围收紧。 |
| **O-2** | `docs/24-render-gaps-prd.md` §4.2 **U-G5-6（grid P1 登记）** | 本轮**提升为 P0** 并按本文重新编号 U-G6-1～U-G6-9；其余 U-G5-6 原文保留不改写。 |
| **O-3** | 24 号 PRD 的 C1～C5、C7 | 继续有效，本轮不重开；尤其 C2（`to_json` 加法式新键）、C7（QA 自造向量、不新增/不更新 PNG）沿用。 |
| **O-4** | 七批次边界 | 只做 grid。缩放 / 多窗口 / 滚动条完善 / X11 / M9 / 代理 / CLI 脚本 DOM 回灌一律零夹带。 |

---

## 2. 范围裁决（先调研、后定范围）

> 裁决口径：**做最小的、对得起「grid 布局」名字的真二维子集**；只加分支不改写既有分支；默认行为与既有 6 种 `Display` 语义完全不变；新能力只在显式声明 grid 时生效。

| 候选 | 裁决 | 依赖接口与改动落层 | 对既有 10 页 PNG / `m2-table.png` 的影响 | 理由与边界 |
| --- | --- | --- | --- | --- |
| **① `display:grid` / `inline-grid`** | **做，P0（U-G6-1）** | `zl-css/src/style.rs:37-53` 公开枚举**末尾追加** `Grid`/`InlineGrid`（既有 6 变体判别值不变）；`:617-630` `p_display` 把 `grid`/`inline-grid` 从 `Block`/`InlineBlock` 改映射到新变体，`flow-root` 等其余关键字不动；`:263-272` `fmt::Display` 加两个臂；`zl-css/src/lib.rs:19-21` 再导出；`zl-layout/src/lib.rs:420-422` `is_block` 加 `Grid`、`:857-867` `inline_item` 加 `Grid→None`/`InlineGrid→Atomic`。 | **零变化**：11 个夹具页面已逐文件检索，无一处出现 `grid` 字样；新映射只对 grid 关键字触发，既有 6 变体的解析串与语义逐字不改；`Style::INITIAL.display` 仍为 `Inline`。 | 这是用户已拍板接受的唯一公开契约变更，必须追加在枚举末尾并在设计文档登记判别值不变。 |
| **② `grid-template-columns` / `grid-template-rows` 显式轨道（`px` / `%` / `fr` / `auto`）** | **做，P0（U-G6-2、U-G6-3）** | `zl-css`：`Style` 加两个 `Copy` 的定长轨道描述（推荐 `TrackList{[TrackSize; N]; len}`，`TrackSize::Auto/Px/Percent/Fr`），`INITIAL` 为空；`longhands!`（`style.rs:800-857`）登记两个新属性；`p_track_list` 从 `Value::Dimension(n, Unit::Other("fr"))`（`parser.rs:33,53,538`）与 `length()`（`:503-508`）取值；`to_json` 加法式新键。`zl-layout`：新增 `grid.rs` 模块求解轨道宽/高，复用 `Layouter::block()`（`:458`）与 `intrinsic_width()`（`:890-902`）做 `auto` 测量。 | **零变化**：新属性当前被静默丢弃，11 页均未声明；默认空轨道列表不进入新分支。 | `fr` 走 `Unit::Other("fr")`，无需改词法器。定长上限与越界处理见 C1。 |
| **③ `gap`（单值，行列共用）** | **做，P0（U-G6-3 内）** | 直接复用 `Style::gap: f32`（`style.rs:196`）与 `p_gap`（`zl-css/src/flex.rs:203-209`），`gap`/`row-gap`/`column-gap` 三个属性名继续沿用 HEAD 的同一个标量口径（`style.rs:854-856`），grid 求解时同一值同时作行距与列距。 | **零变化**：`gap` 字段、解析与 flex 路径一字未改。 | 若把 `row-gap`/`column-gap` 拆成独立字段，会改变未声明 grid 页面的计算样式，触碰「计算样式与 HEAD 一致」硬约束，因此**降级为 P1（U-G6-10）**。 |
| **④ 顺序自动放置（row-major、sparse）** | **做，P0（U-G6-4）** | `zl-layout/src/lib.rs:608-638` 的分派链中，在 table、flex 分支**之后**插入 `is_grid_container(style)` 新分支，调 `grid_children()`；游标按 DOM 序从 `(行1,列1)` 向右、向下找空槽，跳过已占用槽位，游标不回退。 | **零变化**：新分支有显式守卫且排在既有分支之后；11 页无 grid 容器，`is_grid_container` 恒 false，控制流与 HEAD 逐指令一致。 | 规则必须冻结，否则 QA 无法复算（见 C2）。 |
| **⑤ 显式 `grid-column` / `grid-row`：`起始` / `span n`** | **做，P0（U-G6-5）** | `zl-css`：新增两个 `Copy` 的 `GridPlacement`（推荐 `{start: Option<i16>, span: Option<u16>}`），`longhands!` 登记；解析 `Value::Number`（起始线，1 基）、`Ident("span") + Number`、`Number / span Number`（`Value::Delim('/')`，见 `style.rs:783` 既有用法）。`zl-layout`：显式项先占槽，再跑 U-G6-4 自动放置。 | **零变化**：两属性现被直接丢弃，11 页未声明。 | 终止线写法 `<整数> / <整数>` 归 P1（U-G6-11），避免滑向完整网格线模型。越界/冲突降级见 C3。 |
| **⑥ 网格项放置与对齐（仅默认 `stretch`）** | **做，P0（U-G6-6）** | 每项复用 `Layouter::block()` 以「轨道宽」为包含块宽测量，再按槽位原点平移；子片段同步 `translate()`/`shift_flow()`/`clip` 与 `baseline`（照 `flex.rs:188-210` 的既有写法）；`width`/`height:auto` 的项拉满所属轨道（默认 stretch）；输出 `Flow{fragments,height,first_top:None,last_bottom:0.0}`（与 `flex.rs:221`、`table.rs:273` 同口径），外边距合并与裁剪仍由 `block()` 负责。 | **零变化**：不改 `block()`、不改 flex/table/positioned/float/overflow 任何分支。 | **不新增 `FragmentKind`**（见 ⑦），`justify-items`/`align-items` 的复杂值不做。 |
| **⑦ `FragmentKind` / `LayoutTree` 变体** | **不做（本轮）** | grid 容器与网格项一律复用 `FragmentKind::Block`（`inline-grid` 参与行内排版时与 `inline-block` 同口径，产出 `Block` 片段，见 `lib.rs:1517-1529` 既有断言）。`zl-paint/src/lib.rs` **零改动**（`paint_fragment` 只判 `Text`，`:402`；无穷尽匹配）。 | **零变化**：绘制树结构与 HEAD 同源；`qa_m5_a10_to_json.rs:323-326` 的片段精确键集断言不受影响。 | 新 Kind 会牵动 `lib.rs:187-216` 的穷尽 `dump()` 匹配与绘制/命中分支，收益仅为调试标签，不值得。若 QA 需识别 grid 容器，读 `Fragment.style.display == Display::Grid` 即可。 |
| **⑧ 增量安全门覆盖 grid** | **做，P0（U-G6-7，硬要求）** | `zl-layout/src/incremental.rs:31-66` 的 `reusable_document` 在 `:47` 的 `matches!` 中**追加** `Display::Grid \| Display::InlineGrid`；`lib.rs:430-455` 的 `can_reuse` 仅放行 `Display::Block`，grid 片段天然不可复用（补注释与测试锁死）。全量/增量共用 `Layouter::document()`（`:1272-1307`）的既有不变式不动。 | **零变化**：11 页无 grid 节点，安全门判定与 HEAD 完全一致；快照走 `Page::load` 全量路径（`zl-engine/src/lib.rs:73-75`），本就不经增量。 | 不登记就会把旧 grid 子树整体复用、算错几何——这是一票否决项，不是可选优化。 |
| **⑨ `repeat()` / `minmax()` / `fit-content()` / `auto-fill` / `auto-fit`** | **不做，P1（U-G6-12）** | 词法器已能产出 `Value::Function`（`parser.rs:81`），但本轮不解释函数。 | 无。 | 轨道函数会把求解器从「定长列表」变成「动态展开」，QA 面无界。 |
| **⑩ 命名网格线、`grid-template-areas`、命名区域** | **不做，P1（U-G6-13）** | 不新增字符串标识到 `Style`（`Style` 为 `Copy`，命名区会破坏该约束）。 | 无。 | 与定长 `Copy` 数据结构直接冲突。 |
| **⑪ 隐式网格轨道自动生成（`grid-auto-rows` / `grid-auto-columns`）** | **不做**；超出显式轨道的降级规则见 C3 | 不生成新轨道、不改变容器高度公式（高度仍由显式行轨道求解结果决定）。 | 无。 | 必须写清降级，否则自动放置遇到「孩子比格子多」时行为不可复算。 |
| **⑫ `subgrid`、`justify-items`/`align-items` 复杂值、网格项 `z-index` 新语义** | **不做，P2（U-G6-14）** | 对齐固定为默认 `stretch`；绘制层级继续复用 `paint_z()`（`zl-paint/src/lib.rs:288-298`）。 | 无。 | 保持本轮范围封闭。 |

**裁决结果一句话**：本轮做 **①～⑥ + ⑧** 共 8 项 P0（合并编号为 U-G6-1～U-G6-9，其中 QA 守门单列），⑦ 明确「不加 Kind」，⑨～⑫ 明确「不做」。

---

## 3. 产品定义

### 3.1 目标（3 个正交目标）

| 编号 | 目标 | 可度量口径 |
| --- | --- | --- |
| **G1** | 从「`display:grid` 被静默降级成 block」补齐为「真二维网格布局」 | U-G6-1～U-G6-6 逐条通过；QA 自造向量能断言列宽、行高、槽位原点与跨列/跨行几何 |
| **G2** | 新能力只在显式声明时生效，既有页面逐字节不变 | 10 页 `PAGES` 与 `layout_l1/m2-table.png` 逐字节零变化；未声明 grid 的页面每个 `Style` 字段与 HEAD 一致 |
| **G3** | 契约与基线加法式落地 | 全量 ≥2461/0/6；`Display` 只加变体不改既有；`FragmentKind`/`LayoutTree` 零变体；零新依赖；unsafe 白名单不增；增量安全门覆盖 grid |

### 3.2 用户故事

1. 作为页面作者，我希望写 `display:grid; grid-template-columns: 120px 1fr 80px; gap: 8px` 就能得到真正的三列布局，而不是被当成普通块。
2. 作为页面作者，我希望不写 `grid-column` 时子项按 DOM 顺序自动填满一行行格子，这样常见卡片列表不需要逐项定位。
3. 作为页面作者，我希望写 `grid-column: 2 / span 2` 能让一个卡片横跨两列，且越界时行为确定、不生成意外轨道。
4. 作为内核使用者，我希望 grid 页面的脏增量布局与全量布局像素完全一致，避免滚动/改文本后出现错位残影。
5. 作为主理人，我希望这轮公开类型变更是加法式的，既有 2461 个测试与 11 张 PNG 无需任何「合理变化」豁免。

### 3.3 非目标（明确不做）

- 不新增 `FragmentKind` / `LayoutTree` 变体；`zl-paint` 零改动。
- 不做 `repeat()` / `minmax()` / `fit-content()` / `auto-fill` / `auto-fit`。
- 不做命名线、命名区域、`grid-template-areas`、`subgrid`。
- 不做隐式轨道自动生成、`grid-auto-rows` / `grid-auto-columns`。
- 不做 `justify-items` / `align-items` / `justify-self` / `align-self` 在 grid 上的复杂取值；对齐固定默认 `stretch`。
- 不拆分 `row-gap` / `column-gap`（保持 HEAD 的单一 `gap` 标量）。
- 不改 UA 样式表（`:7-36` 无 grid 规则，保持零改）。
- 不夹带滚动条完善、缩放、多窗口、X11、M9、代理、CLI 脚本 DOM 回灌。
- 不更新任何 PNG 基线，不改任何既有测试断言；不使用 `UPDATE_SNAPSHOTS=1`。

---

## 4. 现状事实与代码位置（调研结论）

| 事实 | 代码位置 | 对范围的影响 |
| --- | --- | --- |
| `Display` 现有 6 变体（`Inline/Block/InlineBlock/Flex/InlineFlex/None`），`#[default]` 为 `Inline` | `crates/zl-css/src/style.rs:37-53` | 新变体追加在末尾，`is_rendered()`（`:257-260`）逻辑不变 |
| `p_display` 现把 `grid`→`Block`、`inline-grid`→`InlineBlock`，`flow-root`→`Block` | `style.rs:617-630` | **唯一必须改的解析行为**；只替换 grid 两个关键字，其余分支逐字保留 |
| `fmt::Display for Style` 对 `Display` 穷尽匹配 | `style.rs:263-272` | 加两个臂输出 `grid` / `inline-grid`；既有臂输出不变 |
| `Style` 为 `Copy`，`INITIAL`（`:199-240`）与 `inherited()`（`:242-255`）集中定义；外部字面量普遍用 `..Style::INITIAL` | `style.rs:118-261`、`zl-layout/src/lib.rs:656-670` | 新增字段必须 `Copy`；推荐定长数组 + `len`，禁用 `Vec`/`String` |
| `longhands!` 宏登记属性、`apply_field`/`copy_field`/`is_inherited` 同源 | `style.rs:800-857` | 新属性在此登记；与 `compute_one` 三遍层叠（`:1110-1190`）天然共用，无第二套算法 |
| 现有 `gap: f32` 一个标量，`gap`/`row-gap`/`column-gap` 三个属性名都映射到它 | `style.rs:196`、`style.rs:854-856`、`zl-css/src/flex.rs:203-209` | P0 直接复用，保证未声明 grid 页面计算样式零变化 |
| `Value` 有 `Ident`/`Function`/`Number`/`Dimension`/`Delim('/')`；`fr` 落入 `Unit::Other("fr")`，单位名已小写化 | `crates/zl-css/src/parser.rs:75-92`、`:33,53`、`:538` | `p_track_list` 可直接吃现有 token，不改词法器、不引依赖 |
| DOM 属性为 `Vec<(String,String)>`，`set_attr` 会进 `DomEdit.attr_changed` → 脏样式 | `crates/zl-dom/src/lib.rs:30-54`、`:208-227`；`crates/zl-dom/src/dirty.rs:30,78-83,120` | 属性模型能承载任意属性；但 grid 是 CSS 声明不是 DOM 属性，DOM 层**零改** |
| UA 样式表无任何 grid 规则 | `crates/zl-css/src/ua.rs:7-36` | UA 零改，避免 11 页默认样式漂移 |
| `FragmentKind` 7 变体，`fmt::Display for Fragment` 对它穷尽匹配 | `crates/zl-layout/src/lib.rs:37-54`、`:187-216` | 本轮**不加变体**，省掉所有穷尽匹配与绘制分支改动 |
| `is_block()` 只认 `Block\|Flex`；`inline_item()` 对 `Display` 穷尽匹配 | `lib.rs:420-422`、`:851-867` | 加法式补 `Grid` / `InlineGrid` 两个臂；不改既有臂 |
| `children()` 分派顺序：table（按标签）→ flex → 行内/混合 | `lib.rs:608-638`（table `:628-633`、flex `:634-638`） | grid 分支插在 flex **之后**，条件 `is_grid_container`，既有分支零改 |
| 块布局 `block()` 输出盒模型/裁剪/外边距合并；`intrinsic_width()` 取子树右边界近似 max-content | `lib.rs:458-603`、`:890-902` | grid 项测量与 `auto` 轨道直接复用，无需新文本引擎接口 |
| flex 两遍法：先按 basis 分行/列，再按 `justify_content` 与交叉轴对齐放置；平移时同步子片段与 `flow_rect` | `crates/zl-layout/src/flex.rs:34-222`（平移 `:199-210`） | grid 与之协调：同用 `Flow`、同用 `block()` 测量、同用 `translate`/`shift_flow`；不推翻单轴 flex |
| 表格两遍法：先扫槽位网格，再测内容、算行高、按跨行高之和定位；列宽求解按 Σmin/Σmax 三分支且末列吸收残差 | `crates/zl-layout/src/table.rs:170-274`、`:276-363` | grid 轨道求解沿用「有限值 + 末轨吸收残差」的可复算风格，但**不改** table.rs |
| `can_reuse` 仅放行 `Display::Block`，且检查 margin/clip/position/float/clear | `lib.rs:430-455` | grid 项天然不复用；仍需文档与测试锁死 |
| 增量文档级安全门按属性与片段类型整树降级；`:47` 的 `matches!` 现含 `Flex\|InlineFlex\|InlineBlock` | `crates/zl-layout/src/incremental.rs:31-66` | **必须在此追加 `Grid\|InlineGrid`**，否则旧 grid 子树被误复用 |
| `paint_fragment` 只判 `FragmentKind::Text`，无 `FragmentKind` 穷尽匹配；`paint_z` 按 position/z-index 分层 | `crates/zl-paint/src/lib.rs:369-468`、`:288-298` | 不加 Kind ⇒ zl-paint 零改动 |
| `Page::load` → `StyledDocument` → `ensure_layout`；`snapshot()` 用 `content_size()` + `paint()` | `crates/zl-engine/src/lib.rs:73-75`、`:102-106`、`:426-432` | PNG 快照走全量路径，增量降级不影响 PNG；`relayout_dirty`/`repaint_region`（`:120-137`、`:212-230`）保持零改 |
| 基线测试：`render_regression.rs` 固定 10 页；`qa_l1_table_snapshot.rs` 独立 `m2-table.png` | `crates/zhulong/tests/render_regression.rs:17-28,39-59`；`qa_l1_table_snapshot.rs:25-41` | 本轮不新增/不改基线文件，两条测试必须原样绿 |
| `qa_m5_a10_to_json.rs` 对片段键集与 DOM 键集精确比较，但**不**对 `style` 对象做精确键集比较 | `crates/zl-layout/tests/qa_m5_a10_to_json.rs:281,320-326` | `Style::to_json` 可加法式加键；片段字段一个都不能加 |
| 红线：`Cargo.lock` 的 `source =` 需仍 157 行；unsafe 仅 win32 25 / schannel 14；4 个核心 crate 根部 `forbid(unsafe_code)` | `crates/zhulong/tests/qa_l1_redline.rs:13-70` | 硬指标，零增；冻结锚点不涉及 `Display`/`Style` |
| 10 页与表格页均无 `grid` 字样（逐文件检索确认）；设计编号上一组止于 D-148 | `examples/*.html`；`docs/25-render-gaps-design.md:646-668` | 基线零变化可证；本组设计从 D-149 起 |

---

## 5. 需求池

> **P0 = 本轮必做，共 9 条**（U-G6-1～U-G6-9）；每条必须可测、可验收。**P1/P2 = 登记项，不进本轮完成判定。**

### 5.1 P0 —— 必做

| 编号 | 需求 | 验收判据（必须逐条可测） | 落层 |
| --- | --- | --- | --- |
| **U-G6-1** | `Display` 加法式扩展与 grid 关键字解析 | ① `Display` 末尾追加 `Grid`/`InlineGrid`，既有 6 变体**名称、顺序、判别值**零改，`Inline` 仍为 `default`；② `style_of("<div style='display:grid'>")` 得到 `Grid`，`inline-grid` 得到 `InlineGrid`；③ `flow-root`/`list-item`/`table`/`table-cell`/`inline-block`/`flex` 等既有关键字解析结果与 HEAD 逐项相同；④ 未声明 display 的元素仍为 UA 默认值；⑤ `fmt::Display` 输出 `grid`/`inline-grid`，既有串不变；⑥ `is_rendered()` 语义不变；⑦ `zl-css/src/lib.rs` 再导出新类型与枚举。 | `zl-css` |
| **U-G6-2** | grid CSS 属性全链路与序列化 | ① `grid-template-columns` / `grid-template-rows` / `grid-column` / `grid-row` 在 `longhands!` 登记，可继承性均为 `false`；② 合法值写进 `Style` 的新 `Copy` 字段，非法值整条忽略（保留旧值/默认）；③ 未声明时字段值为默认空/自动，与 HEAD 计算样式逐字段一致；④ `Style::to_json` 以**加法式新键**导出，`display` 新值为 `"Grid"`/`"InlineGrid"`，既有键与键值零变化；⑤ 若任一 CLI/QA 快照出现精确键集断言失败，**上报主理人裁定，不得静默删断言**；⑥ `Style` 仍为 `Copy`，`INITIAL` 默认值齐备。 | `zl-css` |
| **U-G6-3** | 显式轨道求解（`px` / `%` / `fr` / `auto` + `gap`） | ① `grid-template-columns: 100px 20% 1fr 1fr auto` 在 800px 内容宽下四/五条轨道宽度之和（含末轨残差吸收）等于内容宽，误差 ≤0.5px；② `fr` 按权重分配**正**剩余空间；③ `%` 相对网格内容宽解析；④ `auto` 取该列项的 max-content 近似（复用 `intrinsic_width()`），无 `fr` 时剩余空间均分给 `auto` 轨道；⑤ 剩余空间为负时按 C4 收缩，所有轨道宽度有限且 ≥0；⑥ `gap` 同时作行距与列距，`gap:8px` 三列网格相邻列起点差恰为 `列宽+8`；⑦ 未声明 grid 的 flex 页面 `gap` 行为与 HEAD 完全一致。 | `zl-layout/src/grid.rs`（新） |
| **U-G6-4** | 顺序自动放置（row-major、sparse） | ① 3 列 2 行显式网格 + 6 个子项，按 DOM 序落在 `(1,1)…(2,3)`，列/行原点严格等于轨道起点累加；② 只声明部分显式占位的混合场景，游标跳过已占用格、不回退；③ 自动放置不生成新轨道、不改容器高度公式；④ 超出显式格子的项按 C3 钳制降级，坐标有限、不 panic、不丢项；⑤ `display:inline-grid` 参与行内排版时作为原子盒，行为对齐现有 `inline-block`（`lib.rs:1517-1529`）。 | `zl-layout/src/lib.rs` 分派 + `grid.rs` |
| **U-G6-5** | 显式 `grid-column` / `grid-row` 的 `起始` / `span n` | ① `grid-column:2 / span 2` 的项横跨第 2、3 列，宽度为两轨宽 + 中间 gap；② `grid-row:span 2` 的项高度为两行高 + 中间 gap；③ `grid-column:3` 等价 `3 / span 1`；④ `span 2`（无起始）由自动游标找首个可容纳 2 格的空位；⑤ 起始线/span 非法（0、负数、非整数、超界）按 C3 钳制，结果确定且可复算；⑥ 两个项占同一格时均按 DOM 序放置、允许叠加，绘制顺序沿用树序/`paint_z`，不报错。 | `zl-css` + `zl-layout/src/grid.rs` |
| **U-G6-6** | 网格项测量、放置与 `Flow` 输出 | ① 每项复用 `Layouter::block()`，包含块宽=所属轨道宽；`width:auto` 的项拉伸到轨道宽，行高 definite 且 `height:auto` 时拉伸到行高；② 放置时子片段、基线、`clip` 与 `flow_rect` 同步平移（照 `flex.rs:188-210`），无「子片段留在测量坐标」的错位；③ 返回 `Flow{first_top:None,last_bottom:0.0}`，不改外边距合并与裁剪既有口径；④ 不改 `block()`/flex/table/positioned/float/overflow 任何分支；⑤ 不新增 `FragmentKind`，grid 容器与项为 `Block` 片段，`zl-paint` 零改动。 | `zl-layout/src/grid.rs` |
| **U-G6-7** | 增量安全门覆盖 grid（硬要求） | ① `reusable_document` 的 `matches!` 追加 `Display::Grid \| Display::InlineGrid`；② 含 grid 容器的文档在 `relayout_dirty` 时整树降级到 `layout_viewport`；③ QA 对「grid 页面改文本 / 改 style / 插删节点」三类变更，断言 `layout_incremental().dump()`、`content_width`、`content_height` 与全量**逐字节相同**，且 `rgba8()` 逐字节相同；④ `can_reuse` 仍只放行 `Display::Block`，grid 片段零复用；⑤ 既有增量测试（`qa_g2_incremental`、`qa_g3_incremental`、增量单测）全绿。 | `zl-layout/src/incremental.rs` |
| **U-G6-8** | 基线零变化守门 | ① `render_regression` 10 页 PNG 与 `qa_l1_table_snapshot` 的 `m2-table.png` 逐字节零变化，**不使用** `UPDATE_SNAPSHOTS=1`；② 11 页每节点计算样式与 HEAD 逐字段一致（QA 以 HEAD 导出的 `styles.json` 作 oracle 对照）；③ 全量 `cargo test --workspace --offline` ≥2461 通过 / 0 失败 / 6 忽略；④ `qa_l1_redline` 四项全绿：`Cargo.lock` 的 `source =` 157 行、win32 25 / schannel 14、4 个核心 crate 根部 `forbid(unsafe_code)`、冻结类型锚点零 diff；⑤ 零新第三方依赖。 | 全仓守门 |
| **U-G6-9** | QA 自造对抗向量 | ① QA **独立编写**新测试文件（建议 `crates/zl-layout/tests/qa_g6_grid.rs` + `crates/zhulong/tests/qa_g6_grid_render.rs`），覆盖 6 种轨道值、`gap`、自动放置、显式跨格、越界降级、非法值、`inline-grid`、grid 与 flex/table 嵌套、增量对照；② 工程师自测不得代替 QA 向量；③ 渲染断言只对新造内存画布做 `rgba8()` 比较，**不落盘、不新增 PNG**；④ `ROUTE: NoOne` 才结项。 | `tests/`（新增） |

### 5.2 P1 —— 登记为后续候选，本轮不做

| 编号 | 需求 | 本轮处置 |
| --- | --- | --- |
| **U-G6-10** | `row-gap` / `column-gap` 拆成独立字段，grid 支持双值 `gap: 10px 20px` | 本轮维持 HEAD 单一 `gap` 标量；拆字段会改变未声明 grid 页面的计算样式，须单独裁定 |
| **U-G6-11** | 显式终止线写法 `grid-column: 1 / 4` 及负值线 `-1` | 本轮只做 `起始` / `span n`；完整线模型须重新冻结 C3 |
| **U-G6-12** | `repeat()` / `minmax()` / `fit-content()` / `auto-fill` / `auto-fit` | 本轮不解释 `Value::Function`；需把定长轨道表改成动态展开，QA 面无界 |
| **U-G6-13** | 命名线、命名区域、`grid-template-areas` | 与 `Style: Copy` 的定长表示冲突，需重设数据结构 |
| **U-G6-14** | `justify-items` / `align-items` / `justify-self` / `align-self` 在 grid 上的完整取值、`subgrid` | 本轮只用默认 stretch；复杂对齐须另立批次 |

### 5.3 P2 —— 明确不承诺

- 隐式轨道自动生成与 `grid-auto-rows` / `grid-auto-columns` 求解。
- 网格动画、masonry、打印分页、跨网格基线对齐。
- 任何 PNG 基线的隐式更新；缩放、多窗口、滚动条完善、X11、M9、代理。

---

## 6. 待确认问题（C1～C9）

> 每项给出**推荐默认值**；主理人未否决时按默认值推进，被否决则改按裁定，并在设计文档（D-149 起）留痕。

| 编号 | 问题 | 推荐默认值 | 影响 |
| --- | --- | --- | --- |
| **C1** | 显式轨道数量上限与越界处理（`Style` 为 `Copy`，不能 `Vec`） | 推荐 `N=8`；`grid-template-*` 超过 8 条时**整条声明忽略**（保留旧值/默认），不是截断；QA 用 8 条与 9 条边界向量验收 | 决定数据结构尺寸与解析失败语义；上限过小会让常见布局失效，过大则放大 `Style` 拷贝成本 |
| **C2** | 自动放置算法细节 | **row-major + sparse**：游标从 `(行1,列1)` 起向右扫描，到行末换行，跳过已占用槽；显式项先占槽；游标只前进不回退（不做 dense 回填） | 决定 QA 槽位断言；dense 会改变 DOM 序与视觉序对应关系，本轮不做 |
| **C3** | 超出显式网格、显式线越界、span 非法时的降级 | 显式起始线钳到 `1..=轨道数`；span 钳到 `1..=(轨道数−起始+1)`；无起始的 `span n` 从游标找首个可容纳空位，找不到则钳到最后一格；**不生成新轨道、不丢弃项目、允许重叠**；容器高度只由显式行轨道决定 | 这是「不做隐式轨道」的可复算口径；若主理人更希望「溢出项退化到网格后的普通块流」，须否决本条并另立裁定 |
| **C4** | `fr` / `auto` / 负值剩余的求解顺序 | 先定 px 与 `%`，`auto` 取 max-content 近似；正剩余优先按权重给 `fr`，无 `fr` 时均分给 `auto`；负剩余先压 `auto` 再按比例压 `%`/`px`（均 ≥0）；**最后一条轨道吸收浮点残差**，保证 Σ轨道宽 == 内容宽（沿用 `table.rs:351-355` 风格）；`fr` 在负剩余下取 0 | 决定所有数值断言；不冻结必然出现「实现自证」 |
| **C5** | `Style::to_json` 是否导出 grid 新键 | **导出**（加法式，位置在既有 `gap` 之后）；既有键与键值零变化；若 QA 精确键集断言失败上报，不静默删断言 | 影响 CLI/JSON 输出契约；PNG 路径不经 `to_json`，故与基线无关 |
| **C6** | 行列间距是否分离 | P0 **单值 `gap` 同时作行距与列距**；`row-gap`/`column-gap` 保持 HEAD 的同一标量映射（不改计算样式） | 保住「未声明 grid 页面计算样式与 HEAD 一致」硬约束；分离归入 U-G6-10 |
| **C7** | QA 向量落点与 PNG 策略 | 新增独立测试文件做几何断言 + `rgba8()` 逐字节对照；**不新增、不更新任何 PNG 基线**；不设 `UPDATE_SNAPSHOTS=1` 的使用场景 | 保持 11 张 PNG 清单与 SHA256 不变 |
| **C8** | 同一格多项目与绘制顺序 | 允许叠加，均按 DOM 序生成片段，绘制顺序沿用 `paint_z()` + 树序（`zl-paint/src/lib.rs:303-319`），不引入 grid 专属层叠语义 | 避免为了「冲突报错」而写第二套错误恢复逻辑 |
| **C9** | 公开契约变更登记方式 | `Display` 新变体**追加在枚举末尾**（既有变体判别值不变）；`FragmentKind`/`LayoutTree` 零变体；所有改动为加法式；设计文档须逐项列出新增匹配点清单（至少：`style.rs:265`、`lib.rs:421`、`lib.rs:857`、`incremental.rs:47`） | 漏改任一匹配点会编译失败或增量算错；清单是评审检查表 |

---

## 7. 验收口径（硬指标）

| 项 | 判定标准 |
| --- | --- |
| 功能 | U-G6-1～U-G6-9 逐条通过；QA 自造向量独立复验，`ROUTE: NoOne` 才结项 |
| 测试基线 | 全量 `cargo test --workspace --offline` **≥2461 通过 / 0 失败 / 6 忽略**，忽略项只减不增 |
| PNG 基线 | `render_regression` 10 页与 `layout_l1/m2-table.png` **逐字节零变化**；本轮**不允许**任何页面以「合理变化」为由更新快照；如确需变化须主理人显式裁定并在设计文档留痕，否则判失败 |
| 计算样式 | 未声明 grid 的页面逐节点 `Style` 与 HEAD 导出 oracle 逐字段一致；`Display` 既有 6 变体语义零改 |
| 公开契约 | 既有公开方法签名零删改；`Display` 只加变体、追加在末尾；`FragmentKind`/`LayoutTree` 零变体；`Style` 只加 `Copy` 字段且默认值空；冻结类型锚点（`qa_l1_redline`）零 diff |
| 增量安全 | `incremental.rs` 安全门覆盖 `Grid`/`InlineGrid`；含 grid 页面的增量与全量 `dump()`、`content_width/height`、`rgba8()` 逐字节相同 |
| 依赖与 unsafe | `Cargo.lock` diff 为 0、`source = ` 仍 157 行、零新第三方依赖；核心 crate `forbid(unsafe_code)`；`// SAFETY:` 仍 win32 25 / schannel 14，白名单外零命中 |
| 语言纪律 | 新增文档/注释/测试名/用户可见文案一律简体中文；无占位标记（`TODO` 等） |
| 范围纪律 | 缩放 / 多窗口 / 滚动条完善 / X11 / M9 / 代理零夹带；16/17/24/25 号文档既有裁定不被推翻（O-1 覆盖项除外） |
| 诚实口径 | 不把降级钳制写成「规范网格」；不把单值 `gap` 写成行列独立；不承诺未列为 P0 的能力 |

---

## 8. 既有 PNG 零变化论证（逐环节可证）

> 结论先行：**11 张 PNG 必须逐字节零变化**。这不是「预计不变」，而是下面每一环节都能逐项证明不触发。实现若触碰任一「零改清单」，立即判失败。

### 8.1 快照的字节链路

`render_regression.rs:49-57` / `qa_l1_table_snapshot.rs:30-40`
→ `Page::load`（`zl-engine/src/lib.rs:73-75`）→ `StyledDocument::load` → `zl-css::compute_styles`（`style.rs:1195-1217`）
→ `ensure_layout` → `zl-layout::layout_viewport`（`lib.rs:1318-1329`）→ `LayoutTree`
→ `Page::snapshot`（`lib.rs:427-432`）→ `Page::paint` → `zl-paint::paint_tree`
→ `paint_fragment`（`zl-paint/src/lib.rs:369-468`）→ `Canvas::to_png()`（`:133-140`）。

只要 ①计算样式、②布局树结构与坐标、③绘制代码 三者同时不变，PNG 就逐字节不变。

### 8.2 逐环节证明

| 环节 | 本轮改动 | 为何对 11 页不触发 |
| --- | --- | --- |
| CSS 解析 | `p_display` 的 `grid`/`inline-grid` 两个关键字改映射 | 10 页 + `m2-table.html` 已逐文件 `grep -i grid` 确认零命中；`flow-root` 等其余关键字分支逐字保留，解析结果不变 |
| `Display` 枚举 | 末尾追加 `Grid`/`InlineGrid` | 既有 6 变体名称、顺序、判别值不变；`Style::INITIAL.display` 仍 `Inline`；`is_rendered()`（`:257-260`）只判 `None`，语义不变 |
| `Style` 结构与 `to_json` | 加 `Copy` 的轨道/放置字段与加法式键 | 新字段默认空/自动，11 页没有对应声明，逐字段值等于 HEAD；`to_json` 新增键不影响 PNG 链路（PNG 不读 JSON），且现有 QA 未对 `style` 顶层做精确键集断言（`qa_m5_a10_to_json.rs:281` 只管 `['node','style']` 外壳） |
| `fmt::Display for Style` | 加两个匹配臂 | 既有 6 臂输出串逐字不改 |
| UA 样式表 | **零改** | 无 grid 规则，11 页默认样式来源完全不变 |
| DOM 层 | **零改** | grid 属性走 CSS 声明而非 DOM 属性；属性模型 `Vec<(String,String)>` 本就能承载任意键 |
| 布局分派 | `children()` 在 flex 分支**之后**插入 `is_grid_container` 守卫分支 | 11 页无 grid 容器 ⇒ 守卫恒 false ⇒ 控制流与 HEAD 逐指令一致；不改 table/flex 分支顺序与条件 |
| `is_block()` / `inline_item()` | 加法式补两个匹配臂 | 只对新变体生效；既有臂逐字不改，11 页节点的 `is_block` / `inline_item` 结果不变 |
| `block()` / flex / table / float / positioned / overflow | **零改** | grid 只新增独立模块复用它们，不写回它们的行为；`gap` 字段与 `p_gap` 零改，flex 的 `:63` 读取口径不变 |
| `FragmentKind` / `Fragment` / `LayoutTree` | **零变体、零字段** | 布局树结构与坐标字段完全同源；`fmt::Display for Fragment`（`lib.rs:187-216`）与 `to_json` 片段键集（`qa_m5_a10_to_json.rs:323-326`）不受影响 |
| `zl-paint` | **零改** | 无新增 `FragmentKind`，`paint_fragment` 的 `Text` 判定、`border_rects`、`draw_border`、`paint_z` 全部原样 |
| 增量安全门 | `matches!` 追加两个变体 | 11 页无 grid 节点 ⇒ `reusable_document` 返回值与 HEAD 相同；且 `Page::load`/`snapshot` 走全量路径，不经增量 |
| `zl-engine` | **零改** | `Page::load`、`relayout_dirty`、`repaint_region`、`snapshot` 签名与行为保持；Shell 快照来源不变 |
| 测试与基线文件 | **零改、零新增 PNG** | 两条 PNG 回归测试原样运行，`UPDATE_SNAPSHOTS=1` 不使用 |

### 8.3 需要主动防守的「看似会变」的点

1. **不要顺手修 `gap` 语义**：`row-gap`/`column-gap` 若拆字段，会让声明过它们的页面计算样式变化，直接违反硬约束 → 归 P1。
2. **不要把 grid 分支插到 table/flex 之前或放宽条件**：`display:flex` 的容器不能被 `is_grid_container` 命中；分派顺序必须 table → flex → grid → 行内/混合。
3. **不要给 `FragmentKind` 加 `Grid`**：会牵动穷尽匹配与绘制分支，且 `qa_m5_a10_to_json` 的片段键集虽不受影响，但改动面无谓扩大 → 已裁决不做。
4. **不要改 UA**：一旦给某标签加 `display:grid`，11 页默认样式立即漂移。
5. **不要用「合理变化」更新快照**：任何 PNG diff 都判失败，先查是否误触上面四点。

---

## 9. 风险登记

| 风险 | 触发条件 | 缓解 |
| --- | --- | --- |
| 漏改 `Display` 穷尽匹配点导致编译失败或语义错位 | 新变体加了但某 `match` 未补臂 | C9 清单逐项核对：`style.rs:265`、`lib.rs:421`、`lib.rs:857`、`incremental.rs:47`；编译器会兜底穷尽 `match`，`matches!` 不会，须人工复核 |
| 增量误复用 grid 子树算错几何 | 安全门未登记 `Grid`/`InlineGrid` | U-G6-7 硬要求；QA 三类变更逐字节对照全量；`can_reuse` 仍只放行 Block |
| 轨道求解数值不稳定（NaN / 残差） | `fr` 权重为 0、可用宽为 0、负剩余 | C4 冻结顺序与末轨吸收残差；所有轨道钳到 ≥0 且 `is_finite()`，QA 边界向量覆盖 |
| 公开契约变更被误判为「破坏冻结」 | `Display` 变体数变化 | O-1 已登记用户裁定；追加在末尾保证既有判别值不变；`qa_l1_redline` 冻结锚点不涉及 `Display`/`Style` |
| `to_json` 新键冲击 CLI/QA 快照 | 存在精确键集断言 | C5 上报机制；已确认 `qa_m5_a10_to_json` 不对 `style` 顶层做精确键集比较；禁止静默删断言 |
| 范围滑向完整 CSS Grid | `repeat()` / 命名线 / 隐式轨道被「顺手做掉」 | 第 2 节 ⑨～⑫ 与 3.3 非目标为硬边界；破例须主理人新裁定 |
| 计算样式 oracle 对照不充分 | 只比 PNG 不比 `Style` | U-G6-8 ② 要求逐节点字段对照 HEAD oracle，PNG 与样式双保险 |

---

## 10. 给架构师的移交

1. 设计文档从 **D-149** 起编号，逐条写取舍理由；本 PRD 的 C1～C9 必须逐项冻结，不得留「实现时再定」。
2. 设计文档必须给出：新 `Copy` 数据类型的精确签名（含 `N` 上限）、`longhands!` 登记项、`to_json` 新键及位置、`children()` 分支的确切插入点、`grid_children()` 的求解伪代码、增量安全门补丁。
3. 设计文档 §基线保护论证须逐环节复述本文 §8，并给出 QA 可执行的对照命令与 oracle 生成方式。
4. QA 自造向量独立成文件，工程师不得代写；`ROUTE: NoOne` 后才允许报结项。
5. 不实现代码、不提交 git；本 PRD 落地后由主理人分派架构师与工程师。
