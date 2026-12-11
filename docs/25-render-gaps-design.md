# 烛龙内核渲染/解析缺口补齐 架构设计

## 0. 文档效力与输入基线

| 项 | 内容 |
| --- | --- |
| 本文角色 | `docs/24-render-gaps-prd.md` 的实现方案与任务分解；只定义设计，不含实现代码、不提交 git |
| 上游规格 | PRD 的范围裁决、U-G5-1～U-G5-5、C1～C7 为验收规格；主理人对 C1～C7 的裁定为最终裁定，本文不再重开 |
| 既有裁定 | `docs/17-layout-design.md` 的 D-56～D-70 继续有效；表格「按元素标签识别（`dom.tag()`）+ 占位语义」、两遍法、`th` UA 加粗居中、独立表格 PNG 目录、滚动条 v1 全高灰条一律不推翻 |
| 决策编号 | 承接上一组最高 D-132，本组从 **D-133** 起，到 **D-148**；每条决策均写取舍理由 |
| 技术栈 | Rust workspace 既有 crate 分层；零新依赖；本轮不涉及 Vite/React 栈、不涉及云服务 |
| 语言纪律 | 本文、新增代码注释、新增测试名、新增用户可见文案一律简体中文 |

**本轮严格三项 P0**：U-G5-1 两属性全链路、U-G5-2 `table-layout:auto` 内容自适应列宽、U-G5-3 `border-collapse:collapse` 共享边合并、U-G5-4 1px 接缝修复，以及 U-G5-5 QA 自造向量与基线守门（设计只给判据）。**grid 与滚动条滑块/拖动不做**，登记 P1（D-146）。

---

## 1. 实现方案

### 1.1 核心难点与取舍

| 难点 | 事实依据（源码实读） | 设计取舍 |
| --- | --- | --- |
| **新能力不能动既有几何一个字节** | `table.rs:49-50` 列宽恒为 `(width / columns as f32).max(0.0)`；`examples/` 全目录检索无 `table-layout` / `border-collapse` 声明，`m2-table.html` 与 10 页 `PAGES` 均无 | 默认枚举值取 `Fixed` / `Separate`（C1），并让 `Fixed` 分支**原样保留原表达式与原调用顺序**；新算法只在显式 `auto` 分支进入（D-133、D-139） |
| **`Style` 是公开 `Copy` 类型** | `style.rs:97-172`，外部字面量均用 `..Style::INITIAL`，`qa_m5_a3_behavior.rs:61`、`styled_document.rs:98` 有函数指针快照 | 只加法式新增两个 `Copy` 枚举字段与 `INITIAL` 默认值；`Display` 不加变体、`p_display` 映射零改；公开方法签名零改（D-135、D-144） |
| **测量口径必须先冻结，否则 QA 与实现各写一套** | `intrinsic_width()` 在 `zl-layout/src/lib.rs:891-902` 取子树右边界；`block()` 在 `:458` 接受显式包含块宽 | 复用这两个既有 API，冻结探测常量 0 / 10000px、三分支分配公式、`colspan` 均摊与残差吸收（D-137、D-138、D-147） |
| **边框冲突必须可独立复算** | `border_rects` / `draw_border` 在 `zl-paint/src/lib.rs:216-245`；局部重绘会先把 `rect` 裁到脏区再由 `draw_border` 重算边条（`:421-430`） | 不改绘制层；在布局阶段对**边框副本**按冻结判据改写，再把改写后的 `Style` 传给 `block()`，让 `Fragment.border/style/color` 由既有路径自然派生（D-140、D-141） |
| **1px 接缝根因落在守卫而非绘制层** | `Page::set_scroll` 守卫 `zl-engine/src/lib.rs:254` 只查 `Δ` 是否整数；`clamp_scroll` 不做取整（`zl-engine/src/paint.rs:79-95`） | 在守卫中追加「绝对滚动量两轴均为整数」条件，且不改变「同位置返回 `Rect::ZERO`」的顺序；绘制层零改（D-143） |
| **QA 向量与基线不能互相污染** | `qa_l1_redline.rs`、`render_regression.rs:17-28`、`qa_l1_table_snapshot.rs:1-41` | QA 向量落独立测试文件 `qa_g5_render_gaps.rs`，纯断言、`rgba8()` 逐字节对照；不新增、不更新任何 PNG（C7、D-145） |

### 1.2 框架与库选择（零新依赖）

- **不引入任何第三方库**：`Cargo.lock` 的 `source = ` 行数保持 **157**，`qa_l1_redline::c2_cargo_lock_source行数与依赖闭包冻结` 逐字不变。
- **样式层**：复用 `longhands!` 宏（`style.rs:747-762`）提供 `is_inherited` / `copy_field` / `apply_field` 三件套；新增属性登记为 `inherited = false`，无需改宏本身。
- **序列化层**：复用 `zl_json::Value::Object(Vec<(String, Value)>)` 的插入序语义（`zl-json/src/value.rs:3-5, 25-26`），新键用 `out.insert` 追加，既有键相对顺序不变。
- **布局层**：复用 `Layouter::block()`（`lib.rs:458`）与 `Layouter::intrinsic_width()`（`lib.rs:891`），不新增文本引擎接口、不新增 `Fragment` 字段。
- **绘制层**：`draw_border` / `border_rects` / `paint_fragment` / `paint_tree_region(_scrolled)` 一行不改；合并结果通过 `Fragment` 的既有字段传递。
- **引擎层**：`Page::paint` 全量路径作为正确性的唯一参照；`set_scroll` 只加守卫条件，函数签名与返回语义不变。
- **架构模式**：计算样式驱动的「加法式字段 + 显式开关分支」；表格侧为「槽位网格（既有）+ 边框副本改写（新增）+ 列宽求解（新增）」三段式；引擎侧为「正确性优先的降级守卫」。

---

## 2. 文件清单（相对仓库根 `zhulong/`）

### 2.1 本轮修改文件（仅 4 个）

| 路径 | 修改内容 | 关联需求 |
| --- | --- | --- |
| `crates/zl-css/src/style.rs` | 新增 `TableLayout` / `BorderCollapse` 枚举；`Style` 加法式字段；`INITIAL`；解析函数；`longhands!` 登记；`to_json` 两个新键 | U-G5-1 |
| `crates/zl-css/src/lib.rs` | 第 19-21 行 `pub use style::{...}` 追加两个类型名 | U-G5-1 |
| `crates/zl-layout/src/table.rs` | 模块内新增 `EdgeBorder` / `CellBorders` 与列宽求解、边框合并辅助函数；`table_children` 增加分支，不改其签名 | U-G5-2、U-G5-3 |
| `crates/zl-engine/src/lib.rs` | `Page::set_scroll`（241-304）函数体内追加绝对滚动量整数守卫；签名、返回值、其余分支零改 | U-G5-4 |

### 2.2 本轮新增文件（仅 1 个）

| 路径 | 内容 | 关联需求 |
| --- | --- | --- |
| `crates/zhulong/tests/qa_g5_render_gaps.rs` | QA 自造对抗向量：两属性解析/继承/键集、列宽三分支与 `colspan`、边框冲突三规则与组合矩阵、小数滚动逐字节、整数滚动仍局部、未声明即不变 | U-G5-5（C7） |

### 2.3 本轮「读/跑但零改」文件（守门面）

`crates/zl-css/src/ua.rs`、`crates/zl-css/src/parser.rs`、`crates/zl-layout/src/lib.rs`、`crates/zl-layout/src/incremental.rs`、`crates/zl-paint/src/lib.rs`、`crates/zl-paint/src/region.rs`、`crates/zhulong/src/lib.rs`、`crates/zhulong/tests/qa_l1_redline.rs`、`crates/zhulong/tests/render_regression.rs`、`crates/zhulong/tests/qa_l1_table_snapshot.rs`、`crates/zl-layout/tests/qa_m5_a10_to_json.rs`、`crates/zl-engine/tests/m4_incremental.rs`、`crates/zhulong/tests/qa_m4_incremental.rs`、`crates/zhulong/tests/qa_g2_incremental.rs`、`examples/m2-table.html`、`examples/*.html`（10 页）、`Cargo.lock`、`crates/zhulong/tests/snapshots/**.png`。

> 本文件 `docs/25-render-gaps-design.md` 为设计产物；不新增 `docs/system_design.md`、不新增/更新 mermaid 独立文件、不新增 PNG 基线（团队主理人指定的落点优先于架构师默认模板）。

---

## 3. 数据结构与接口

### 3.1 `zl-css` 两个新枚举（精确签名）

```rust
/// `table-layout`（裁定 C1：默认 `fixed`，保留既有均分几何）。
/// 有意偏离 CSS 规范默认值 `auto`，理由见 D-133。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TableLayout {
    /// 既有均分口径：列宽 = 表格内容宽 / 列数。
    #[default]
    Fixed,
    /// 按内容测量列宽；只在作者显式声明时进入。
    Auto,
}

/// `border-collapse`（默认 `separate`，等价 HEAD 现状）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BorderCollapse {
    /// 相邻单元格各画各的边（现状）。
    #[default]
    Separate,
    /// 相邻单元格共享边合并为一条；仅处理内边。
    Collapse,
}
```

- 变体名与 Default 冻结：QA 断言用 `{:?}` 得到 `"Fixed"` / `"Auto"` / `"Separate"` / `"Collapse"`。
- **不新增 `Display` 变体**；`p_display`（`style.rs:588-599`）中 `grid → Display::Block`、`inline-grid → Display::InlineBlock`、`table → Block`、`table-cell → InlineBlock` 的既有映射逐字保留。

### 3.2 `Style` 新增字段、`INITIAL` 与解析登记

```rust
// Style 结构体：在 overflow 字段之后、flex_direction 之前插入两个 Copy 字段
/// 表格列宽策略；不继承。
pub table_layout: TableLayout,
/// 表格内边框合并策略；不继承。
pub border_collapse: BorderCollapse,

// Style::INITIAL（保持 const）
table_layout: TableLayout::Fixed,
border_collapse: BorderCollapse::Separate,

// 解析函数签名（放在 style.rs 值解析区，紧邻 p_display）
/// 解析 `table-layout`：`auto` → Auto；`fixed` 与非法值 → None（沿用 INITIAL 的 Fixed）。
fn p_table_layout(v: &[Value], _ctx: &Ctx) -> Option<TableLayout>;

/// 解析 `border-collapse`：`collapse` → Collapse；`separate` 与非法值 → None（沿用 INITIAL 的 Separate）。
fn p_border_collapse(v: &[Value], _ctx: &Ctx) -> Option<BorderCollapse>;
```

解析实现口径（伪代码，大小写不敏感，复用既有 `is_keyword`）：

```rust
fn p_table_layout(v, _ctx) -> Option<TableLayout> {
    let x = single(v)?;                        // 只接受单值，空值/多值 → None
    if is_keyword(x, "auto") { Some(TableLayout::Auto) }
    else if is_keyword(x, "fixed") { Some(TableLayout::Fixed) }
    else { None }                              // 非法值 → apply_field 不写回，保持 Fixed
}

fn p_border_collapse(v, _ctx) -> Option<BorderCollapse> {
    let x = single(v)?;
    if is_keyword(x, "collapse") { Some(BorderCollapse::Collapse) }
    else if is_keyword(x, "separate") { Some(BorderCollapse::Separate) }
    else { None }                              // 非法值 → 保持 Separate
}
```

`longhands!` 属性表（`style.rs:764-802`）在 `("overflow", false, overflow, p_overflow);` 之后追加两行：

```rust
("table-layout", false, table_layout, p_table_layout);
("border-collapse", false, border_collapse, p_border_collapse);
```

- 两个 `inherited` 均为 `false`：`Style::inherited()`（`style.rs:216-228`）**不增加赋值行**，因此子元素（含 `td`）默认仍是 `Fixed` / `Separate`，`inherit` / `unset` / `revert` 全局关键字经 `copy_field` 自动可用且语义正确。
- `zl-css/src/lib.rs` 第 19-21 行改为：

```rust
pub use style::{
    compute_styles, compute_styles_dirty, BorderCollapse, BorderStyle, Display, Length, LineHeight,
    Style, StyleTree, TableLayout, TextAlign, WhiteSpace,
};
```

### 3.3 `Style::to_json` 新键（C2 有条件批准）

在 `out.insert("overflow", ...)` 之后、`out.insert("flex_direction", ...)` 之前追加：

```rust
out.insert("table_layout", Value::String(format!("{:?}", self.table_layout)));
out.insert("border_collapse", Value::String(format!("{:?}", self.border_collapse)));
```

- 只追加两个键，既有 **36 个键**的名称、相对顺序、值类型（`Int` / `Float` / 颜色四键顺序）零改。
- 非法输入不会进入计算样式，因此导出值只可能是上述四个字符串。
- QA 复核路径与结论见 **第 7 节**；若全量测试出现任何精确键集断言命中，按 C2 **改为不导出这两个键**（`Style` 字段仍保留），且不得删改既有断言。

### 3.4 `table.rs` 列宽求解（C4 冻结口径）

#### 3.4.1 冻结常量

```rust
/// 最大内容探测宽度：max-content 近似口径（C4 / D-137）。
const MAX_CONTENT_PROBE: f32 = 10_000.0;
/// 分母/浮点比较保护阈值；不参与列宽分配结果，仅防 NaN 与除零。
const WIDTH_EPS: f32 = 0.001;
```

#### 3.4.2 固定口径分支（默认，逐字节保基线）

```rust
// 与 HEAD `table.rs:49-50` 保持同一表达式、同一位置、同一调用顺序
let col_widths = vec![(width / columns as f32).max(0.0); columns];
```
该分支不得调用任何测量函数，不得改变 `slots` 的构造顺序与 `block()` 的调用次数。

#### 3.4.3 `auto` 口径分支

```rust
/// 某个单元格在第 c 列起、跨 span 列所占的列宽之和；越界列按 0 处理。
fn span_width(widths: &[f32], start: usize, span: usize) -> f32 {
    widths.iter().skip(start).take(span).sum()
}

/// 自动列宽：先量每个单元格的 min/max，再按 C4 三分支求解每列宽度。
fn auto_column_widths(
    &self,
    slots: &[CellSlot],
    borders: &[CellBorders],   // collapse=false 时为空切片
    width: f32,                // 表格内容盒宽
    columns: usize,
) -> Vec<f32> {
    let mut mins = vec![0.0f32; columns];
    let mut maxs = vec![0.0f32; columns];

    for (i, slot) in slots.iter().enumerate() {
        // 边框合并会改变盒模型 extras，因此测量必须用「改写后的有效 Style」
        let mut effective = slot.style;
        if let Some(edge) = borders.get(i) { edge.apply_to(&mut effective); }

        // min：包含块宽 0；max：包含块宽 MAX_CONTENT_PROBE。复用既有 block + intrinsic_width。
        let min_frag = self.block(0.0, 0.0, Some(slot.node), &effective,
                                  ContainingBlock { width: 0.0, height: None }, &[]);
        let max_frag = self.block(0.0, 0.0, Some(slot.node), &effective,
                                  ContainingBlock { width: MAX_CONTENT_PROBE, height: None }, &[]);
        let lo = self.intrinsic_width(&min_frag).max(0.0).min(MAX_CONTENT_PROBE);
        let hi = self.intrinsic_width(&max_frag).max(lo).min(MAX_CONTENT_PROBE);

        // colspan=n：min/max 各除以 n 均摊到所跨列（D-138）
        let n = slot.colspan.max(1) as f32;
        let end = (slot.col_start + slot.colspan).min(columns);
        for c in slot.col_start..end {
            mins[c] += lo / n;
            maxs[c] += hi / n;
        }
    }

    let available = width.max(0.0);
    let sum_min: f32 = mins.iter().sum();
    let sum_max: f32 = maxs.iter().sum();
    let mut out = vec![0.0f32; columns];

    if sum_max <= available {
        // A：可用宽 ≥ Σmax → 取 max，余量按列数平分（C4）
        let spare = (available - sum_max) / columns as f32;
        for c in 0..columns { out[c] = maxs[c] + spare; }
    } else if sum_min <= available && sum_max - sum_min > WIDTH_EPS {
        // B：Σmin ≤ 可用宽 < Σmax → 以 min 为底，按 (max-min) 比例分配增量池
        let pool = available - sum_min;
        let span = sum_max - sum_min;
        for c in 0..columns { out[c] = mins[c] + pool * (maxs[c] - mins[c]) / span; }
    } else {
        // C：Σmin > available（约束不可满足，PRD ③ 括号授权的比例收缩例外）
        //    或 max/min 几乎相等但装不下：整体按比例缩放，保证有限值与总和守恒。
        let scale = if sum_min > WIDTH_EPS { available / sum_min } else { 0.0 };
        for c in 0..columns { out[c] = mins[c] * scale; }
    }

    // 末列吸收残差，保证 Σ列宽 == 表格内容宽（允许 QA 0.5px 容差，实际应精确）
    if columns > 0 {
        let head: f32 = out[..columns - 1].iter().sum();
        out[columns - 1] = (available - head).max(0.0);
    }
    for w in &mut out {
        if !w.is_finite() { *w = available / (columns.max(1) as f32); }
    }
    debug_assert!(out.iter().all(|w| w.is_finite() && *w >= 0.0));
    out
}
```

> 该兜底分支只在异常输入（NaN）时触发，QA 以「无非有限值」判定；正常输入不会走到。

#### 3.4.4 `table_children` 的分支结构（签名不变）

```rust
pub(super) fn table_children(&self, table: NodeId, width: f32, x: f32, y: f32) -> Flow {
    // ① 原样：collect_rows / 空表返回 / table_columns / build_grid
    let rows = self.collect_rows(table);
    if rows.is_empty() { /* 与 HEAD 逐字一致 */ }
    let columns = self.table_columns(&rows);
    let slots = self.build_grid(&rows, columns);

    // ② 新增：只从表格自身计算样式读一次开关（不继承）
    let table_style = *self.style_of(table);
    let auto = table_style.table_layout == TableLayout::Auto;
    let collapse = table_style.border_collapse == BorderCollapse::Collapse;

    // ③ 新增：collapse 时在测量前生成边框副本；否则不分配、不改写
    let borders = if collapse { merge_table_borders(&slots) } else { Vec::new() };

    // ④ 列宽：默认走原表达式；auto 走测量求解
    let col_widths = if auto {
        self.auto_column_widths(&slots, &borders, width, columns)
    } else {
        vec![(width / columns as f32).max(0.0); columns]
    };

    // ⑤ 原两遍法的第二遍：row_heights / measured / row_tops / 放置
    //    唯一变化：把 &slot.style 换成 &effective（由 borders[i] 改写，或原值）
    //    cell_box_w = span_width(&col_widths, slot.col_start, slot.colspan)
    //    nx         = x + span_width(&col_widths, 0, slot.col_start)
    // ⑥ 原样：row_rect / baseline / height / debug_assert / Flow 返回
}
```

- 行高、跨行高、`rowspan` 夹取、隐藏节点过滤、`th` UA 样式、嵌套表格处理全部沿用 D-56 / D-57 / D-60，一行不改。
- `auto` 与 `collapse` **正交**：四个组合（均未声明、只 auto、只 collapse、同时声明）走同一段分支结构，互不读对方状态（D-142）。

### 3.5 `border-collapse` 边框副本与冲突判据（C3 冻结）

#### 3.5.1 数据结构（定义在 `table.rs` 模块内，均为私有）

```rust
/// 单条边的最终边框描述（宽度/样式/颜色一起绑定，避免三者来自不同胜者）。
#[derive(Clone, Copy, Debug, PartialEq)]
struct EdgeBorder {
    width: f32,
    style: BorderStyle,
    color: Color,
}

/// 一个单元格四条边的最终边框；下标约定：0=上 1=右 2=下 3=左。
#[derive(Clone, Copy)]
struct CellBorders {
    top: EdgeBorder,
    right: EdgeBorder,
    bottom: EdgeBorder,
    left: EdgeBorder,
}

impl EdgeBorder {
    /// 从计算样式取一条边；样式为 None 时宽度按 compute_one 的归零语义视为 0。
    fn from_style(width: f32, style: BorderStyle, color: Color) -> Self;
}

impl CellBorders {
    /// 由单元格计算样式构造初始副本（此时与 HEAD 完全等价）。
    fn from_style(style: &Style) -> Self;
    /// 读/写一条边。
    fn get(&self, side: usize) -> EdgeBorder;
    fn set(&mut self, side: usize, edge: EdgeBorder);
    /// 败者置 0：宽度 0、样式 None、颜色保留（绘制层按宽度/样式跳过，颜色不再参与）。
    fn clear(&mut self, side: usize);
    /// 把副本写回计算样式副本，供 block() 生成 Fragment.border/style/color。
    fn apply_to(self, style: &mut Style);
}
```

`apply_to` 只用 `zl_geom::Edges::new(top, right, bottom, left)` 写回三组既有 `Edges`，**不新增 `Style` 字段、不改 `Fragment` 结构**。

#### 3.5.2 合并时机与遍历

1. 时机：在 `build_grid()` 之后、**任何 `block()` 测量之前**，一次性生成 `Vec<CellBorders>`（长度 = `slots.len()`）。
2. 输入：`CellSlot` 的 `row / col_start / colspan / rowspan` 与 `slot.style`；不读取 DOM 以外状态。
3. 输出：改写后的副本数组；只用于本表的测量与放置，不写回 `StyleTree`（保证样式树与 HEAD 一致）。

#### 3.5.3 可独立复算的判据（QA 直接照此实现）

**邻接前置条件（不满足即不合并，夹具必须避开）**：

- 水平共享边：两槽位 `row` 相同 **且** `rowspan` 相同，且 `A.col_start + A.colspan == B.col_start`（A 在左、B 在右）。
- 垂直共享边：两槽位 `col_start` 相同 **且** `colspan` 相同，且 `A.row + A.rowspan == B.row`（A 在上、B 在下）。
- 不满足上述条件的跨行/"错位 colspan"边界一律不合并；表外框（首行上、末行下、最左列左、最右列右）**永不参与合并**，保持原样。
- 只有「双方该边 `width > 0` 且 `style != BorderStyle::None`」时才参与比较；双方都无权边框则无需改写。

**胜者规则（逐字冻结）**：

```text
1. 宽者胜：edge_a.width > edge_b.width + WIDTH_EPS → a 胜；
            edge_b.width > edge_a.width + WIDTH_EPS → b 胜；
2. 平局：右/下侧单元格胜（水平对取 b，垂直对取 b）；
3. 胜者保留整条边（width/style/color 全部取胜者）；败者对应边 clear()；
4. 每条边独立裁决：一个单元格的上边归胜者、右边归败者互不影响；
5. 胜者画整条：败者置 0 后不存在半像素双线；不改 draw_border 的绘制顺序与颜色取样。
```

**伪代码**：

```rust
fn merge_table_borders(slots: &[CellSlot]) -> Vec<CellBorders> {
    let mut edges: Vec<CellBorders> = slots.iter().map(|s| CellBorders::from_style(&s.style)).collect();
    for i in 0..slots.len() {
        for j in 0..slots.len() {
            if i == j { continue; }
            let (a, b) = (&slots[i], &slots[j]);
            // 水平：a.right 对 b.left，平局 b（右）胜
            if a.row == b.row && a.rowspan == b.rowspan
                && a.col_start + a.colspan == b.col_start {
                resolve(&mut edges[i], &mut edges[j], 1, 3); // 1=右, 3=左
            }
            // 垂直：a.bottom 对 b.top，平局 b（下）胜
            if a.col_start == b.col_start && a.colspan == b.colspan
                && a.row + a.rowspan == b.row {
                resolve(&mut edges[i], &mut edges[j], 2, 0); // 2=下, 0=上
            }
        }
    }
    edges
}

fn resolve(winners: &mut CellBorders, losers: &mut CellBorders, side_a: usize, side_b: usize) {
    let a = winners.get(side_a);
    let b = losers.get(side_b);
    if a.width <= 0.0 && b.width <= 0.0 { return; }
    let a_wins = a.width > b.width + WIDTH_EPS;
    // 平局（含差值 ≤ WIDTH_EPS）时 b 胜：水平=右，垂直=下
    if a_wins { losers.clear(side_b); } else { winners.clear(side_a); }
}
```

- `resolve` 中胜者的边**不做任何修改**，因此胜者画整条；败者 `clear()` 后 `block()` 的 `border_width` 为 0、`border_style` 为 `None`，`draw_border` 自然跳过。
- 由于 `Style` 副本是 `Copy`，上面的双重循环不会污染 `StyleTree`，也不会污染其他表格或单元格。
- 与 `auto` 组合时，边框副本同时参与 min/max 探测（盒模型 extras 一致），保证几何与边框同一套真相（D-142）。

### 3.6 类图（Mermaid）

```mermaid
classDiagram
    class Style {
        +Display display
        +Edges~f32~ border_width
        +Edges~BorderStyle~ border_style
        +Edges~Color~ border_color
        +Overflow overflow
        +TableLayout table_layout
        +BorderCollapse border_collapse
        +INITIAL Style
        +inherited(parent Option~Style~) Style
        +to_json() Value
    }
    class TableLayout {
        <<enumeration>>
        Fixed
        Auto
    }
    class BorderCollapse {
        <<enumeration>>
        Separate
        Collapse
    }
    class Display {
        <<enumeration>>
        Inline
        Block
        InlineBlock
        Flex
        InlineFlex
        None
    }
    class CellSlot {
        -NodeId node
        -Style style
        -usize row
        -usize col_start
        -usize colspan
        -usize rowspan
    }
    class EdgeBorder {
        -f32 width
        -BorderStyle style
        -Color color
    }
    class CellBorders {
        -EdgeBorder top
        -EdgeBorder right
        -EdgeBorder bottom
        -EdgeBorder left
        +from_style(Style) CellBorders
        +get(side usize) EdgeBorder
        +set(side usize, edge EdgeBorder) void
        +clear(side usize) void
        +apply_to(style Style) void
    }
    class Layouter {
        -Dom dom
        -StyleTree styles
        -dyn TextEngine text
        +table_children(table NodeId, width f32, x f32, y f32) Flow
        -auto_column_widths(slots, borders, width, columns) Vec~f32~
        -span_width(widths, start, span) f32
        -block(x, y, node, style, cb, floats) Fragment
        -intrinsic_width(frag Fragment) f32
    }
    class Page {
        -StyleTree styled
        -LayoutTree layout
        +paint(canvas, scroll, text, background) void
        +set_scroll(canvas, scroll, prev_scroll, text, background) Rect
        +clamp_scroll(scroll) (f32,f32)
    }
    class Canvas {
        +scroll_by(dx i32, dy i32) void
        +fill_rect(x, y, w, h, color) void
        +rgba8() Vec~u8~
    }

    Style --> TableLayout : 加法字段/默认 Fixed
    Style --> BorderCollapse : 加法字段/默认 Separate
    Style --> Display : 既有枚举零变体
    Layouter --> CellSlot : build_grid 产出
    CellSlot --> Style : 携带计算样式副本
    CellBorders --> EdgeBorder : 四条边
    Layouter --> CellBorders : collapse 时改写副本
    Layouter --> Style : 有效样式传入 block
    Page --> Canvas : 整数快路径 scroll_by / 降级 paint
```

---

## 4. 程序调用流

### 4.1 时序图（Mermaid）

```mermaid
sequenceDiagram
    participant A as 页面作者 CSS
    participant C as zl-css::compute_styles
    participant S as Style/INITIAL/longhands
    participant L as zl-layout::Layouter
    participant T as table.rs
    participant P as zl-paint::draw_border
    participant E as zl-engine::Page::set_scroll
    participant V as QA 向量

    A->>C: table-layout:auto / border-collapse:collapse
    C->>S: apply_field(longhands, false 不继承)
    S-->>C: TableLayout::Auto / BorderCollapse::Collapse
    S->>V: to_json 追加 table_layout/border_collapse 两键
    C->>L: StyleTree（既有字段逐字节不变）
    L->>T: table_children(table, width, x, y)
    T->>T: collect_rows → table_columns → build_grid（D-56/57/60 原样）
    T->>T: 读表格自身开关（未声明 → Fixed/Separate）
    alt collapse
        T->>T: merge_table_borders：宽者胜/平局右下胜/败者 clear
    end
    alt auto
        T->>L: block(width=0) + intrinsic_width → min
        T->>L: block(width=10000) + intrinsic_width → max
        T->>T: colspan 均摊 + 三分支求解 + 末列残差
    else fixed（默认）
        T->>T: col_width = (width/columns).max(0)（与 HEAD 同表达式）
    end
    loop 每个 CellSlot（原第二遍顺序）
        T->>L: block(..., 有效 Style, 列宽和) → Fragment
        T->>T: row_heights / row_tops / translate / rect 写回
    end
    L-->>E: LayoutTree（Fragment.border/style/color 已含合并结果）
    E->>P: 全量 paint（Page::paint，零改）
    V->>E: set_scroll((0,20.5),(0,0.5))
    E->>E: Δ 整数但绝对量非整数 → 退全量 paint
    E-->>V: 返回整屏 Rect；rgba8 与全新 Page::load 全量逐字节相等
    V->>E: set_scroll((0,20),(0,0))
    E->>E: 两轴绝对量整数 → scroll_by + 边条/fixed 重绘（快路径保留）
    E-->>V: 返回局部脏区 Rect
```

### 4.2 关键调用点说明

1. `compute_styles` → `compute_one` 三遍顺序（font-size → color → 其余）不变；新属性只在第三遍经 `apply_field` 写回，随后既有「`border-style:none` 宽度归零」逻辑照常执行。
2. `Layouter::children` 的表格分派（`lib.rs:628-633`）只需按标签识别 `table`，无需新增 `Display` 分支；D-56 继续有效。
3. `table_children` 仍是布局层唯一表格入口；`incremental.rs:37-40` 继续对表格整树降级，新能力**不进入增量复用门**，无需改增量布局。
4. 边框合并结果通过有效 `Style` 进入 `block()`，`block()` 在第 460 行取 `border = style.border_width`，第 571-584 行写入 `Fragment`；绘制层只读这些字段，因此 `draw_border` / `border_rects` 无需改动。
5. `Page::set_scroll` 的降级路径调用的是同一个 `self.paint(...)`（`lib.rs:255`），因此与全新 `Page::load` 的全量绘制同源；这是「逐字节相等」判据可证的根本原因。

---

## 5. 基线保护论证（逐项为何零变化）

| 基线 | 保护机制 | 验证方式 |
| --- | --- | --- |
| 10 页 PNG（`render_regression.rs:17-28`） | `examples/*.html` 全目录无 `table-layout` / `border-collapse` 声明 → 计算样式为 `Fixed`/`Separate` → `table_children` 取默认分支；`Page::paint` 与绘制层零改 | `render_regression` 逐字节比较既有 PNG；不得设置 `UPDATE_SNAPSHOTS` |
| `layout_l1/m2-table.png` | 该夹具只写了 `width` / `margin`，无新属性；默认分支使用与 HEAD **同一表达式**的列宽，且测量函数在默认分支**一次都不调用**；`collect_rows`/`build_grid`/`block` 调用顺序与次数不变 | `qa_l1_table_snapshot` 逐字节比较；SHA256 与 11 张清单不变 |
| 未声明新属性的表格几何 | `Style::INITIAL` 新字段为 `Fixed`/`Separate`；`inherited()` 不新增赋值；`longhands!` 仅登记新属性名，既有属性解析路径零改；`borders` 为空切片时 `apply_to` 不被调用 | QA 向量：`style_of("<table>...")` 断言枚举为默认且片段矩形与 HEAD 对照；`m2-table.png` 零变化 |
| `Style::to_json` 既有键 | 新键只追加在 `overflow` 之后，既有 36 键名/顺序/类型零改；`zl_json::Value::Object` 保持插入序，两次调用仍逐字节相同 | `style_to_json_键序固定且同输入字节相同` + Python 交叉验证全绿；详见第 7 节 |
| CLI / 函数指针快照 | `Page::paint` / `Page::set_scroll` / `set_container_scroll` 等公开签名零改；`qa_m5_a3_behavior.rs:61`、`styled_document.rs:98` 仍编译 | `cargo test --workspace --offline` 全量通过 |
| 增量表格 | `incremental.rs:37-40` 表格整树降级保持；新属性不改变标签识别，也不改变复用门输入 | `qa_m4_incremental` / `qa_g2_incremental` 全绿；QA 增量 vs 全量逐字节对照 |
| 依赖 / unsafe / 中文 | 零新依赖；核心 crate `forbid(unsafe_code)` 保留；`win32.rs` 25 / `schannel.rs` 14 处 `// SAFETY:` 不动；新增文案全中文 | `qa_l1_redline` 四项全绿；`Cargo.lock` diff 为 0、`source = ` 仍 157 |
| 测试基线 | 不删/不改弱任何既有断言；只新增独立 QA 文件 | 通过数 ≥ 2439 / 0 失败 / 忽略 ≤ 6（只增不减） |

---

## 6. 1px 接缝：根因、修法与判据解耦

### 6.1 根因链（实读推导）

1. `Page::set_scroll` 先夹取滚动值：`(nx, ny) = clamp(scroll)`、`(px, py) = clamp(prev_scroll)`（`zl-engine/src/lib.rs:250-251`）；`clamp` 只做 `[0, max]` 夹取，**不吸附到整数像素**（`zl-engine/src/paint.rs:93-95`）。
2. 守卫（`:254`）只检查位移差 `fx = px - nx`、`fy = py - ny` 是否整数，不检查两轴**绝对滚动量**是否整数。
3. 场景 `prev=(0,0.5) → next=(0,20.5)`：`fy = 0.5 - 20.5 = -20.0`，判定为整数 → 走快路径 `canvas.scroll_by(0, -20)`。
4. 但快路径的脏区用 `dirty.translate(nx, ny)` 还原到文档坐标（`zl-engine/src/lib.rs:298`），`ny = 20.5` 带 0.5 小数；`paint_tree_region_scrolled` 再以 `-scroll` 换算回视口（`zl-paint/src/region.rs:38,43-44`），视口脏区带小数边界。
5. `paint_fragment` 先把自身矩形与脏区相交得到 `paint_rect`（`zl-paint/src/lib.rs:421-425`），再调用 `draw_border(canvas, paint_rect, ...)`（`:430`）；`border_rects`（`:216-224`）以**裁后的** `paint_rect` 重新推导下边框位置 `inner.bottom()`。
6. 全量绘制时 `region=None`，`paint_rect` 是完整盒，下边框落在盒底；增量时被小数脏区截断的盒其下边框被搬到截断处，与全量相差 1px → 亮缝/暗缝。整数滚动时奇偶相位一致、截断边与盒边重合，所以现状测试全绿，缺陷只在「绝对量小数 + Δ 整数」的组合下显形。

### 6.2 修法（只动守卫，D-143）

在 `:254` 的整数位移守卫之后、`:262` 的 `canvas.scroll_by` 之前插入绝对量守卫；**保持同位置零矩形返回在原位置**，避免小数位置的无操作滚动被误判为全量：

```rust
let bg = self.canvas_background(background);
let (fx, fy) = (px - nx, py - ny);
// ① 原守卫逐字保留：半透明底色 / 非整数位移 → 全量
if bg.a < 1.0 || (fx - fx.round()).abs() > 0.001 || (fy - fy.round()).abs() > 0.001 {
    self.paint(canvas, (nx, ny), text, background);
    return viewport;
}
let (dx, dy) = (fx.round() as i32, fy.round() as i32);
// ② 原「同位置不重绘」逐字保留（小数绝对量下的 no-op 也必须返回 ZERO）
if dx == 0 && dy == 0 { return Rect::ZERO; }
// ③ 新增：快路径要求 prev/next 两轴绝对滚动量均为整数像素（C5 / D-143）
let aligned = [nx, ny, px, py].iter().all(|v| (v - v.round()).abs() <= 0.001);
if !aligned {
    self.paint(canvas, (nx, ny), text, background);
    return viewport;
}
canvas.scroll_by(dx, dy);
// 后续脏区/fixed/重绘代码逐字不动
```

- **为什么用 `nx/ny/px/py` 四个值**：`Δ` 整数只说明相位相同，仍可能整体落在半像素；四个值都检查能覆盖 `prev` 或 `next` 任一侧带小数的情况，且对「两轴都整数」的常规滚动零影响。
- **为什么不改「脏区换算」或 `paint_fragment`**：那会触碰被冻结的绘制主路径（`draw_border` / `paint_fragment` / `paint_tree_region(_scrolled)` 零 diff），并可能改变 M4 已通过的整数滚动、fixed 幽灵、字形二次合成语义；风险远大于收益。按 C5「不确定时宁取退全量」。
- **性能取舍**：亚像素绝对滚动退化全量，代价是正确性换性能；整数滚动仍走局部脏区（U-G5-4 ④）。主理人已接受此取舍。

### 6.3 P0 判据与修法解耦（强制）

- **唯一验收判据**：QA 自造 `border-bottom:1px solid black` + 非对齐滚动向量，比较 `set_scroll` 后的 `rgba8()` 与全新 `Page::load` 全量绘制的 `rgba8()`，**逐字节相等**；连续滚动多步也必须相等；整数滚动仍返回局部脏区；既有增量测试全绿。
- 判据不绑定「必须退全量」这一具体手段：若后续发现更小的正确修法（例如只在绘制层修正脏区换算），只要满足同一逐字节判据且不触碰冻结清单，仍可替换；本轮按 C5 取退全量，因为它与全量 oracle 同源，判据由构造保证。
- **附带观察（非本轮改动）**：外壳 `zhulong/src/lib.rs:1441-1454` 的 `unsafe_scroll` 预判据也只查 `Δ`；当外壳以小数绝对量滚动时，`set_scroll` 内部退全量并返回整屏 `Rect`，外壳随后再 `full_repaint` 一次。底色不透明时两次全量结果幂等、像素仍与 oracle 一致，只是多一次全量绘制。本轮**不改外壳**，登记为观察项（D-148），避免扩大改动面。

---

## 7. `to_json` 新键 QA 复核结论（架构师亲自复核）

**结论：按 C2 导出两个新键；未发现会命中新键的精确键集断言，预期不破坏任何既有测试。**

复核路径与事实（逐文件实读）：

| 位置 | 断言内容 | 是否枚举 Style 全字段 |
| --- | --- | --- |
| `crates/zl-layout/tests/qa_m5_a10_to_json.rs:130-149` | `styles_truth()` 只取 **index / has_style / display** 三键 | 否 |
| 同文件 `:281` | `list(got.keys()) == ['node','style']` —— 这是 **styles 条目**的顶层键序，不是 Style 对象本身 | 否 |
| 同文件 `:286-307` | 按**名字**抽查 `font_weight`/`z_index` 为 `Int`、`font_size`/`flex_grow`/`flex_shrink`/`gap` 为 `Float`，边距/颜色子对象键序 | 否（只按名取值） |
| 同文件 `:320` | `list(layout.keys()) == ['content_width','content_height','root']` —— **layout 顶层**键序 | 否 |
| 同文件 `:326` | `expected_keys` 是 **Fragment** 的 11 个键（kind/node/rect/...），与 Style 无关 | 否 |
| `crates/zl-css/src/style.rs:1423-1430` | 两次 `Style::INITIAL.to_json()` 字节相同 + `display`/`margin`/`flex_grow` 存在性 | 否 |
| `crates/zl-css/src/style.rs:1433-1440` | `StyleTree::to_json` 条目数、下标、非元素为 `null` | 否 |
| 全仓 `keys()` 检索 | 命中项均在 DOM 节点、属性、layout、窗口/IPC 等对象；**没有任何 `Style` 对象全键列表/键数断言** | 否 |
| `zl-json/src/value.rs:3-5,25-26,38-41` | `Object(Vec<(String,Value)>)` 保持插入序，`insert` 追加不覆盖 | 不适用 |

**处置约定（不因本结论放松）**：

1. 工程师若在全量测试中发现任何新增失败，首先停止并比对失败断言；**不得删除或改弱既有断言**（延续 D-65 纪律）。
2. 若确认是精确键集断言命中新键，按 C2 自动切换为「`to_json` 不导出这两个键，`Style` 字段保留」，并回报主理人；不得为了导出而删断言。
3. QA 在 `qa_g5_render_gaps.rs` 中须显式新增**新键存在性与取值**断言，并复核既有 36 键仍在、相对顺序不变。

---

## 8. 决策编号清单（D-133 ～ D-148）

| 编号 | 决策 | 取舍理由 |
| --- | --- | --- |
| **D-133** | 新增 `TableLayout { Fixed(默认), Auto }`；默认 `Fixed` 有意偏离 CSS 规范默认 `auto` | 规范默认会让 `m2-table.png` 与未声明表格全部改形，违反「11 张 PNG 零变化」硬门槛；偏离写入文档即视为已登记的技术债，换来基线绝对稳定（C1） |
| **D-134** | 新增 `BorderCollapse { Separate(默认), Collapse }`，两属性均不继承 | `separate` 与 HEAD 现状逐字节等价；`td` 不继承父表开关，避免作者未预期的全局边框改写（U-G5-1 ③） |
| **D-135** | `Style` 加法式增两字段 + `INITIAL` + `longhands!` 登记 + `lib.rs` 再导出；`inherited()` 零改、`Display` 零变体 | 所有外部 `Style` 字面量用 `..Style::INITIAL`，加 `Copy` 字段不破坏编译；公开函数指针快照与冻结锚点零 diff；`Display` 加变体会波及所有穷尽匹配与增量安全门，坚决不做（D-61 纪律） |
| **D-136** | `to_json` 在 `overflow` 后追加 `table_layout` / `border_collapse` 两键；复核结论为可导出；失败则切回不导出 | 加法式对既有 36 键零影响（第 7 节已逐项复核）；保留「不删断言」的后置闸门，避免为契约漂亮而牺牲 QA 诚信 |
| **D-137** | 列宽口径冻结：`min = 内容盒宽 0 的 intrinsic_width`，`max = 内容盒宽 10000px 的 intrinsic_width`；三分支 A/B/C；常量 10000 / 0.001 | 复用既有 `block()` + `intrinsic_width()`，零新文本接口、零新依赖（C4）；A 保证空间富余时按内容取整，B 保证不足时优先保 min，C 处理 `Σmin > 可用宽` 的不可满足情形——按 PRD ③ 括号授权比例收缩，优先保证有限值与总和守恒 |
| **D-138** | `colspan=n` 的 min/max 各除以 n 均摊；列定位用列宽前缀和；末列吸收残差 | 与 C4 一致且可独立复算；均摊保证跨格不超过所跨列总宽，前缀和保证 `nx` 与列宽同一套真相，残差吸收让「列宽和 == 表格内容宽」在浮点下仍成立（≤0.5px 容差内且实际精确） |
| **D-139** | 默认/非法/`separate` 分支逐字保留 `col_width = (width/columns).max(0)`、两遍法与 `block()` 调用次数 | 任何测量调用或不必要的新分配都可能改变浮点/Rect 边界；逐字保留是 11 张 PNG 零变化的充分条件，也让「未声明即不变」可机械核对 |
| **D-140** | 边框改写数据结构 `EdgeBorder` / `CellBorders`（四边 width+style+color 绑定）；`build_grid` 后、测量前生成副本；经有效 `Style` 传入 `block()` 派生 `Fragment` | 不改 `draw_border` / `border_rects` / `paint_fragment`，不写回 `StyleTree`，不新增 `Fragment` 字段；单一真相避免「布局算一套、绘制画另一套」；颜色随宽度成立即不会拼出混色边 |
| **D-141** | 冲突判据冻结：同排同 rowspan 的水平紧邻 / 同列同 colspan 的垂直紧邻才合并；宽者胜、平局右/下胜、胜者画整条、败者置 0；表外框不参与；跨行/错位 colspan 夹具避开 | C3 要求规则可独立复算；限定「完全对齐」的邻接把部分重叠（跨行/错位跨列）排除出范围，避免定义半条边的归属；表外框不合并避免表格整体轮廓被邻格吞掉 |
| **D-142** | `auto` 与 `collapse` 正交：各自只读表格自身开关；边框副本同时参与 min/max 探测；四个组合共用同一段分支 | 盒模型 extras 影响内容宽，若测量用原边框而放置用合并边框会产生几何漂移；同一有效 `Style` 贯穿测量与放置即可保证组合矩阵正确，且不增加分支数量 |
| **D-143** | `set_scroll` 追加「`prev`/`next` 两轴绝对量均为整数」守卫；同位置 `ZERO` 优先；绘制层零改；判据与修法解耦 | 根因是「Δ 整数但绝对相位小数」误走快路径；守卫从源头消除混合相位，退化到与 oracle 同源的 `self.paint`，逐字节相等由构造保证；不动 M4 主路径语义（C5） |
| **D-144** | 冻结清单（第 9 节）逐项零 diff；公开签名零删改；`Display` 不加变体；核心 crate `forbid(unsafe_code)`；零新依赖 | 前几组已结项的 2439/0/6 与 11 张 PNG 是硬基线；任何「顺手优化」都可能使回归面积失控 |
| **D-145** | QA 向量落独立 `qa_g5_render_gaps.rs`；不新增/更新任何 PNG；工程师自测不代替 QA | C7 已裁定；几何断言 + `rgba8()` 逐字节对照可做机械判定，PNG 清单与 SHA256 保持不变 |
| **D-146** | grid 本轮不做，登记 P1；**不新增 `Display` 变体、不解析 `grid-template-*`** 为红线 | 属全新布局子系统而非缺口补齐；最小可用集仍要轨道/自动放置/跨格/gap/对齐/增量降级，契约面与 QA 面无界（C6） |
| **D-147** | 测量只复用 `block()` / `intrinsic_width()`，不新增文本引擎接口、不新增依赖；`auto` 时每单元格最多 3 次 `block()` | 零新依赖是硬红线；小表格规模下三次布局可接受，性能不在本轮 P0；大表优化登记 P2 |
| **D-148** | 外壳 `unsafe_scroll` 预判据不同步修改；小数绝对滚动可能双重全量，因不透明底色幂等而不改像素 | 保持改动面最小、避免触碰外壳增量统计语义；若后续 QA 发现性能/统计问题，单独立项同步两处判据 |

---

## 9. 冻结清单与硬红线

### 9.1 零 diff API 与语义（逐项）

1. **`Display` 枚举**：六个变体、顺序、`#[default]`、`p_display` 的 `grid`/`inline-grid`/`table`/`table-cell` 映射全部零改。
2. **`Style` 既有字段**：名称、顺序（新字段插在 `overflow` 与 `flex_direction` 之间不改变既有字段相对顺序）、类型、默认值、`PartialEq`/`Copy`/`Debug` 派生、`is_rendered()`、`fmt::Display for Style` 零改；`inherited()` 的继承集合零改。
3. **`Style::to_json` 既有 36 键**：键名、顺序、类型、颜色四键与边距四键顺序零改；只追加两个键（C2 回退场景则连追加也不做）。
4. **`Page` 公开方法**：`paint` / `repaint_region` / `set_container_scroll` / `container_scroll` / `container_scroll_entries` / `scroll_range` / `clamp_scroll` / `content_size` / `snapshot` 等签名与行为零改；`set_scroll` **仅函数体加守卫**，签名、返回 `Rect` 的口径不变。
5. **绘制层**：`Canvas::scroll_by` / `fill_rect` / `rgba8` / `bgra8` / `to_png`、`border_rects` / `draw_border` / `paint_fragment` / `paint_children` / `paint_tree_region` / `paint_tree_region_scrolled` / `fixed_region` / `viewport_outside` 全部零改。
6. **增量安全门**：`zl-layout/src/incremental.rs:31-65`（表格整树降级 `:37-40`）零改；`can_reuse()`（`:430-455`）零改。
7. **表格既有算法**：`normalize_span` / `collect_rows` / `collect_cells` / `is_hidden` / `table_columns` / `build_grid` 的签名、顺序、夹取语义零改（D-56 / D-57 / D-60）。
8. **UA 样式**：`zl-css/src/ua.rs` 规则数 18、`table` 系标签 `display:block`、`th` 加粗居中零改（D-58）。
9. **滚动条 v1**：`zl-layout/src/overflow.rs:25-33` 与 `zl-paint/src/lib.rs:448-466` 的 10px `rgb8(222,222,222)` 灰条零改（D-69）。
10. **PNG 基线**：10 页 `PAGES` + `layout_l1/m2-table.png` 共 11 张逐字节零变化，不新增基线、不使用 `UPDATE_SNAPSHOTS=1`。
11. **测试断言**：既有断言不删、不改弱、不放宽容差；唯一允许的例外是主理人显式裁定的历史断言更正（本轮没有）。
12. **测试基线**：全量通过数 ≥ 2439、失败 0、忽略 ≤ 6。
13. **依赖与 unsafe**：`Cargo.lock` diff 为 0、`source = ` 仍 157；零新第三方依赖；核心 crate `forbid(unsafe_code)`；`// SAFETY:` 仅 win32 25 / schannel 14，白名单外零命中。
14. **语言与范围**：新增内容全中文、无 `TODO` 类占位；grid、滚动条滑块/拖动、M9、代理、缩放、多窗口、X11、CLI DOM 回灌零夹带。

### 9.2 明确不做（P1/P2 登记）

- grid 最小子集（U-G5-6）：不做，不新增 `Display::Grid`，不解析 `grid-template-*`。
- 滚动条滑块与拖动（U-G5-7）：不做，不改 `m2-overflow.png`。
- CSS Table 完整规范（U-G5-8）：不做 `border-spacing` / `caption` / `colgroup,col` / 匿名表格 / `vertical-align` / 跨格内容重排 / 表外框与单元格边框合并 / 打印分页。
- 大表性能优化、打印分页、单元格垂直对齐、GPU 合成、惯性滚动等 P2 不承诺。

---

## 10. QA 移交判据（U-G5-5）

QA 独立编写 `crates/zhulong/tests/qa_g5_render_gaps.rs`（**新增文件，不复用工程师自测**），至少覆盖以下向量；工程师不得用自测代替。

### 10.1 两属性全链路（U-G5-1）

- `style_of("<table style='table-layout:auto'>").table_layout == TableLayout::Auto`；`fixed` / 非法值 / 空声明分别得到 `Fixed`。
- `style_of("<table style='border-collapse:collapse'>").border_collapse == BorderCollapse::Collapse`；`separate` / 非法值得到 `Separate`。
- 未声明时计算样式与 HEAD 一致：两字段为默认；子 `td` 仍为 `Fixed` / `Separate`（**不继承**）；`inherit` 关键字按 `is_inherited=false` 回退初始值。
- `to_json`：新键存在且值为四个冻结字符串；既有 36 键仍在、相对顺序不变；两次导出逐字节相同；Python 交叉验证用例 `qa_m5_a10_to_json` 全绿。

### 10.2 自动列宽（U-G5-2）

- 视口 800×600、`<table style="width:400px;table-layout:auto">` 一行三格，内容宽约 40/160/80px：三列 `Cell.rect.width` 明显不等，长内容列 > 短内容列。
- **分支 A**：`Σmax < 400`（例如三格都很短）→ 各列取 `max + (400-Σmax)/3`，列宽和等于 400（容差 ≤0.5px）。
- **分支 B**：`Σmin ≤ 400 < Σmax` → 每列 `min + (400-Σmin)*(max-min)/(Σmax-Σmin)`，且每列 ≥ min。
- **分支 C**：`Σmin > 400`（极长不可断词）→ 无非有限值、无负宽、列宽和 = 列宽总和口径；**不按 ≥min 判定**（C4 例外，D-137）。
- `colspan=2` 单元格：其 min/max 按 D-138 均摊，跨格 rect 宽 = 两列宽之和；`rowspan` 行高与夹取规则不变。
- 未声明 `table-layout:auto` 的表格（含 `m2-table.html`）列宽严格等于 `内容宽/列数`，PNG 零变化。

### 10.3 边框合并（U-G5-3）

- 两列相邻单元格各 `border:2px solid black`：未声明时两条 2px 边；声明 `collapse` 后共享边只留一条 2px，颜色/样式取胜者。
- **规则一（宽者胜）**：左 `2px 红` vs 右 `4px 蓝` → 共享边取 4px 蓝，左侧右边框 `width=0`；上下同理。
- **规则二（平局右/下胜）**：左右都 2px、颜色不同 → 取右侧颜色；上下都 2px → 取下侧颜色。
- **规则三（胜者画整条、败者置 0）**：QA 直接检查 `Fragment.border` 与共享像素带，不得出现两条半宽线或色彩叠加。
- **表外框不参与**：首行上边、末行下边、最左/最右边保持原样。
- **范围边界**：跨行冲突、错位 colspan、表外框与单元格冲突的夹具必须避开（D-141），不得拿范围外用例判失败。
- `separate` / 缺省 / 非法值：边框绘制与 HEAD 完全一致。

### 10.4 组合矩阵（U-G5-2 × U-G5-3）

| 组合 | 期望 |
| --- | --- |
| 均未声明 | 与 HEAD 逐字节一致 |
| 只 `auto` | 列宽按 C4，边框两条 |
| 只 `collapse` | 列宽均分，共享边一条 |
| 两者同时 | 列宽按 C4 且测量用合并后的边框，共享边一条，无几何漂移 |

### 10.5 小数滚动逐字节（U-G5-4）

- HTML 含多段 `border-bottom:1px solid black`，视口高 < 内容高；夹具字体与 `qa_l1_table_snapshot` 一致。
- `prev=(0,0.5) → next=(0,20.5)`：增量 `rgba8()` 与全新 `Page::load` 后全量绘制 `rgba8()` **逐字节相等**，比较首个差异像素坐标便于定位；不得有 1px 亮缝/暗缝。
- 连续滚动 `(0,40.5)`、`(0,60.5)`：每步均与对应全量 oracle 逐字节相等。
- `prev=(0,0.5) → next=(0,20.5)` 的 `set_scroll` 返回值应为整屏视口（退化全量）；`(0,0)→(0,20)` 应返回局部脏区矩形而非整屏（快路径保留）。
- 小数位置同值滚动（如 `(0,20.5)→(0,20.5)`）应返回 `Rect::ZERO` 且画布不变（D-143 守卫顺序）。
- 既有 `qa_m4_incremental.rs`、`qa_g2_incremental.rs`、`m4_incremental.rs`、`qa_l1_scroll.rs`、`qa_indep_scroll.rs` 全绿，无 fixed 鬼影、无二次合成变暗、无透明洞。

### 10.6 基线守门

- `qa_l1_redline` 四项全绿；`render_regression` 10 页 PNG 与 `qa_l1_table_snapshot` 表格 PNG 逐字节零变化；快照目录文件数与 SHA256 不变。
- `cargo test --workspace --offline`：通过数 ≥ 2439、失败 0、忽略 ≤ 6。
- `git diff --stat` 仅出现第 2.1/2.2 节的 5 个文件 + 本设计文档；任何 PNG / Cargo.lock / 既有测试文件出现 diff 即判失败。

---

## 11. 任务分解（按依赖顺序，T01～T05）

### T01 — 样式基础设施与两属性全链路（P0，无依赖）

- **文件**：`crates/zl-css/src/style.rs`（改：两枚举、`Style` 两字段、`INITIAL`、两解析函数、`longhands!` 两行、`to_json` 两键）；`crates/zl-css/src/lib.rs`（改：再导出）；`crates/zl-css/src/ua.rs`（零改核查）；`crates/zl-css/src/parser.rs`（零改核查，`Value::Ident` 可用）；`Cargo.lock`（零改核查）。
- **说明**：本轮无新 crate/配置文件/入口文件（沿用既有 workspace），故「基础设施任务」由 CSS crate 的公共入口 `lib.rs` + 类型定义 `style.rs` 承担，并在自检中显式证明依赖声明零 diff。
- **自检点**：`cargo test -p zl-css --offline` 全绿；`style_of` 四类取值（auto/fixed/collapse/separate + 非法值）；子 `td` 不继承；`Style::INITIAL` 仍为 `const`；`Display` 枚举与 `p_display` 文本零 diff；`to_json` 两次调用字节相同。
- **PNG 检查点**：`cargo test -p zhulong --test render_regression --test qa_l1_table_snapshot --offline`（此时应已零变化）。

### T02 — 表格几何两能力：auto 列宽 + collapse 共享边（P0，依赖 T01）

- **文件**：`crates/zl-layout/src/table.rs`（改：常量、`EdgeBorder`/`CellBorders`、`auto_column_widths`、`span_width`、`merge_table_borders`/`resolve`、`table_children` 分支）；`crates/zl-layout/src/lib.rs`（零改核查，`block`/`intrinsic_width` 复用）；`crates/zl-layout/src/incremental.rs`（零改核查，表格整树降级）；`crates/zl-layout/tests/span_规范化` 所在 `table.rs` 内单测（保留并补 Chinese 注释，不删）；`examples/m2-table.html`（零改核查）。
- **自检点**：`cargo test -p zl-layout --offline` 全绿；默认分支与 HEAD 表达式逐字一致；四个组合矩阵走通；`debug_assert` 覆盖所有列宽有限；`colspan` 前缀和定位正确；未声明表格的 `LayoutTree::dump()` 与 HEAD 对照一致。
- **PNG 检查点**：`m2-table.png` 逐字节零变化；10 页 PNG 零变化；不得使用 `UPDATE_SNAPSHOTS=1`。

### T03 — 1px 接缝守卫（P0，依赖 T01；可与 T02 并行）

- **文件**：`crates/zl-engine/src/lib.rs`（改：`set_scroll` 函数体追加绝对量守卫，顺序按 D-143）；`crates/zl-paint/src/lib.rs`（零改核查）；`crates/zhulong/src/lib.rs`（零改核查，外壳 `unsafe_scroll` 不同步改）；`crates/zl-engine/tests/m4_incremental.rs`（零改核查并跑通）。
- **自检点**：`cargo test -p zl-engine --offline` 全绿；`prev=(0,0.5)→next=(0,20.5)` 退全量且返回整屏；`(0,0)→(0,20)` 仍返回局部脏区；小数位置 no-op 返回 `ZERO`；`Page::set_scroll` 函数指针签名未变。
- **PNG 检查点**：全量绘制路径零改 → 11 张 PNG 零变化；`qa_m4_incremental` / `qa_g2_incremental` 全绿。

### T04 — QA 自造对抗向量（P0，依赖 T01、T02、T03）

- **文件**：`crates/zhulong/tests/qa_g5_render_gaps.rs`（新增）；`crates/zl-layout/tests/qa_m5_a10_to_json.rs`（零改，跑通）；`crates/zhulong/tests/qa_m4_incremental.rs`（零改，跑通）；`crates/zhulong/tests/qa_g2_incremental.rs`（零改，跑通）。
- **自检点**：第 10 节全部向量逐条落地；向量命名全中文；`rgba8()` 逐字节比较并打印首个差异位置；工程师自测单独记录，不替代 QA 结论。
- **PNG 检查点**：QA 向量不写任何文件、不生成基线；再次确认快照目录 SHA256 不变。

### T05 — 全量守门与交付（P0，依赖 T04）

- **文件**：`crates/zhulong/tests/qa_l1_redline.rs`（跑，零改）；`crates/zhulong/tests/render_regression.rs`（跑，零改）；`crates/zhulong/tests/qa_l1_table_snapshot.rs`（跑，零改）；`docs/25-render-gaps-design.md`（本设计，校订）。
- **自检点**：`cargo test --workspace --offline` ≥2439/0/≤6；`Cargo.lock` diff 为 0；unsafe 白名单 25/14；新增文件/注释全中文；`git diff --stat` 仅含第 2.1/2.2 节清单；`ROUTE: NoOne` 由主理人/QA 判定。
- **PNG 检查点**：11 张 PNG 逐字节零变化作为结项硬条件。

### 11.1 任务依赖图（Mermaid）

```mermaid
graph TD
    T01["T01 样式基础设施与两属性全链路<br/>style.rs / lib.rs / 零改核查"] --> T02["T02 表格几何两能力<br/>table.rs auto + collapse"]
    T01 --> T03["T03 1px 接缝守卫<br/>zl-engine/lib.rs"]
    T02 --> T04["T04 QA 自造向量<br/>qa_g5_render_gaps.rs"]
    T03 --> T04
    T04 --> T05["T05 全量守门与交付<br/>redline / render_regression / table_snapshot"]
```

---

## 12. 共享知识（工程师必读）

- 所有新增公开类型派生 `Debug, Clone, Copy, PartialEq, Eq, Default`（Default 用 `#[default]` 标注变体）；`Style` 保持 `Copy`，禁止引入 `String`/`Vec` 字段。
- 新属性解析统一用 `single(v)` + `is_keyword(...)`；非法值返回 `None` 让 `apply_field` 不写回，**不要**把非法值映射成「第三种状态」。
- 所有 `Style` 字面量用 `..Style::INITIAL` 结尾；新增字段不需要改既有字面量。
- 浮点比较统一用 `WIDTH_EPS = 0.001`（守卫与边框平局判定同阈值）；列宽结果必须 `is_finite() && >= 0.0`，用 `debug_assert!` 守门。
- 边框下标约定全局统一：0=上、1=右、2=下、3=左；与 `zl-paint::border_rects` 的数组顺序一致，避免左右颠倒。
- 胜者与败者必须来自同一份 `CellBorders` 副本；禁止在测量/放置之间重新读 `StyleTree`（会破坏「同一有效 Style」不变量）。
- `to_json` 用 `format!("{:?}", enum_value)` 导出枚举名，与既有 `display`/`overflow` 风格一致；不要改成小写字符串。
- 不写 `unsafe`；不新增依赖；不修改任何既有断言；不新增 PNG；不写 `TODO` 等占位标记。
- 注释、测试名、断言信息一律中文；英文仅用于标识符与既有 API 名。
- QA 逐字节比较失败时，打印首个差异像素坐标 `(x, y)` 与两侧 RGBA，便于判定是边框错位还是脏区越界。

---

## 13. 未明确事项与假设（需主理人知会，无必须拍板项）

1. **`to_json` 回退闸门**：架构师已完成精确键集复核（第 7 节），结论为可导出；若 QA 全量运行出现未预见的键集断言失败，按 C2 自动切回「不导出两键」。此切换是已授权预案，不需再拍板，但需在主理人处留痕。
2. **列宽分支 C 与 C4 字面的张力**：C4 写「不得收缩到 min 以下」，但 `Σmin > 可用宽` 时该约束与「列宽和 = 可用宽」不可同时满足。本文按 PRD U-G5-2 ③ 括号「总和超出可用宽时按 C4 比例收缩」采用整体比例缩放（D-137 分支 C），QA 对该分支不检查 min 下限。如主理人希望改为「保 min、允许总宽溢出」，需在实现前明确裁定；否则按本文执行。
3. **外壳双重全量（D-148）**：外壳 `unsafe_scroll` 未同步绝对量判据，小数绝对滚动会多一次全量绘制；像素幂等但统计/性能有微小变化。本轮不改；若主理人要求同步，需单独批准改动 `zhulong/src/lib.rs` 并复核相关统计断言。
4. **测量口径边界**：C4 的 `max` 探测在单元格含百分比宽度（如 `td{width:100%}`）时会顶到 10000px 上限；QA 向量应使用自适应的内容宽夹具，避免把探测上限误判为缺陷。
5. **表格范围边界**：水平仅合并同排且 `rowspan` 相同的紧邻；垂直仅合并同 `col_start` 且 `colspan` 相同的紧邻；跨行/错位 colspan/表外框的边框冲突明确不在本轮（D-141），QA 夹具必须避开，不得据此判失败。
6. **设计产物落点**：按主理人指定只写 `docs/25-render-gaps-design.md`，未生成默认模板要求的 `docs/system_design.md` / `class-diagram.mermaid` / `sequence-diagram.mermaid`（类图与时序图已内嵌本文第 3.6、4.1 节）。若后续归档规范要求独立文件，可另行复制，但本轮不新增文件。
