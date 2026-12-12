# 烛龙 grid 布局 架构设计（七批次之批次 1）

## 0. 文档效力与输入基线

| 项 | 内容 |
| --- | --- |
| 本文角色 | `docs/27-grid-prd.md` 的实现方案与任务分解；只定义设计，不含实现代码、不提交 git |
| 上游规格 | PRD 的范围裁决、U-G6-1～U-G6-9、C1～C9 为验收规格；主理人对 C1～C9 的裁定（全部批准推荐默认值）为最终裁定，本文不再重开 |
| 主理人加码硬约束 | ① 穷尽匹配点清单逐条给「改前→改后」；② `auto` 轨道测量口径冻结（探测 0 / 10000px，与 D-137 一致，负数/非有限优雅降级）；③ 增量安全门覆盖 grid 是硬要求，`can_reuse` 仍只放行 Block |
| 既有裁定 | `docs/17-layout-design.md`（D-55～D-76 表格/flex 裁定）、`docs/25-render-gaps-design.md`（D-133～D-148）继续有效，只做加法、不推翻；O-1 覆盖的 C6「grid 不做」除外 |
| 决策编号 | 承接上一组最高 D-148，本组从 **D-149** 起，到 **D-167**；每条决策均写取舍理由 |
| 技术栈 | Rust workspace 既有 crate 分层；零新依赖（`Cargo.lock` 的 `source =` 仍 157 行）；不涉及 Vite/React/云服务 |
| 语言纪律 | 本文、新增代码注释、新增测试名、新增用户可见文案一律简体中文；Rust 标识符沿用既有英文命名惯例 |

**本轮做 ①～⑥ + ⑧ 共 8 项 P0（合并编号 U-G6-1～U-G6-9，QA 守门单列）**：`display:grid`/`inline-grid`、显式轨道（px/%/fr/auto）+ 单值 `gap`、顺序自动放置、显式 `grid-column`/`grid-row` 的「起始」/`span n`、网格项 stretch 放置与 `Flow` 输出、增量安全门；⑦ 不加 `FragmentKind`；⑨～⑫ 明确不做。

### 0.1 设计期发现的两处既有断言冲突（主理人已裁定，详见 §14）

| 编号 | 冲突点 | 性质 | 主理人裁定 / 本文处置 |
| --- | --- | --- | --- |
| **X-1** | `crates/zhulong/tests/qa_yan_g5_attrs.rs:110-116` 断言 `display:grid → Display::Block`、`inline-grid → Display::InlineBlock` | 与 U-G6-1「重映射到新变体」**直接冲突**；该断言正是 D-146「grid 不做」的锁，被 O-1 覆盖 | **已裁定：批准更正**——期望改为 `Display::Grid`/`InlineGrid` 并同步注释，同时补验既有 6 变体解析结果与 HEAD 逐项一致；测试强度不下降、测试函数计数不变；注释须写明「依 D-149/O-1 更正，非迁就实现」。这是本组**唯一允许改**的历史断言 |
| **X-2** | `crates/zhulong/tests/qa_yan_g5_attrs.rs:130-135` 断言 `Style::to_json` 精确 **38 键**及 `overflow→table_layout→border_collapse→flex_direction` 键序 | C5 默认「导出新键」会使该断言失败；PRD 点名的 `qa_m5_a10_to_json.rs` 实际**不做** style 顶层精确键集比较，真正的闸门是此处 | **已裁定：走退路**——`Style::to_json` 逐字零改、38 键不变，不为导出字段删改历史护栏（详见 §9.3）；display 键声明 grid 时自然输出 `Grid`/`InlineGrid` 属既有键新值，可接受 |

---

## 1. 实现方案

### 1.1 核心难点与取舍（逐项源码实读）

| 难点 | 事实依据（源码实读） | 设计取舍 |
| --- | --- | --- |
| **公开 `Display` 变体是用户唯一批准的契约变更，但牵动多处匹配** | `style.rs:37-53` 六变体（无 `repr`，判别值随声明序）；穷尽 `match` 仅两处：`style.rs:265-272`(fmt)、`lib.rs:857-867`(inline_item)；`matches!` 三处：`lib.rs:421`(is_block)、`incremental.rs:47`、`lib.rs:434`(can_reuse)；`p_display` 在 `style.rs:617-630` | 新变体**追加末尾**（既有判别值不变），逐条补丁见 §5；`p_display` 只替换 `grid`/`inline-grid` 两个关键字，`flow-root`/`list-item`/`table` 等臂逐字保留（D-149、D-153） |
| **`Style` 是公开 `Copy` 类型，禁止 `Vec`/`String`** | `style.rs:118-197`、`:199-240`；外部字面量普遍 `..Style::INITIAL`（`lib.rs:656-670`）；上一组函数指针快照先例 | 定长 `Copy` 结构：`TrackList{[TrackSize;8], len}`、`GridPlacement{Option<i16>,Option<u16>}`；上限 N=8，越界整条忽略（C1、D-150、D-151） |
| **新能力只在显式声明时触发，11 页几何零变化** | `examples/*.html`（10 页）+ `m2-table.html` 逐文件检索无 `grid` 字样；`children()` 分派 `lib.rs:628-638`（table→flex→行内/混合）；UA `ua.rs:7-36` 无 grid 规则 | grid 守卫分支插在 flex **之后**（`:638` 与 `:640` 之间），`is_grid_container` 恒 false 时控制流与 HEAD 逐指令一致；block/flex/table/float/positioned/overflow 主体零改（D-155、D-164） |
| **`auto` 轨道口径必须与 D-137 表格列宽同源，否则两套 auto 语义** | `intrinsic_width()` 在 `lib.rs:890-902` 取子树右边界近似 max-content；`block()` 在 `:458` 接受显式包含块宽；D-137 冻结 `MAX_CONTENT_PROBE=10000.0` / `WIDTH_EPS=0.001`，min=内容盒宽 0 探测、max=10000px 探测 | grid `auto` 直接复用同一对常量与同一 `block()`+`intrinsic_width()` 探测，无第二套文本接口；负数/非有限一律 clamp 0 或退化，不 panic、不产生 NaN（D-157） |
| **增量安全门漏登记会整树误复用 grid 子树** | `incremental.rs:31-66` 的 `:47` `matches!` 现含 `Flex\|InlineFlex\|InlineBlock`；`can_reuse`（`lib.rs:430-455`）`:434` 只放行 `Display::Block`；快照走 `Page::load` 全量（`zl-engine/src/lib.rs:73-75`） | `:47` 追加 `Grid\|InlineGrid`；`can_reuse` 保持 Block-only 并补注释锁死；QA 三类变更逐字节对照全量（D-163，硬要求） |
| **`to_json` 新键会撞既有精确键集断言** | `qa_yan_g5_attrs.rs:130-135` 精确断言 38 键与键序；`qa_m5_a10_to_json.rs:281,323-326` 只对 `['node','style']` 外壳与片段 11 键做精确比较，**不对 style 顶层精确比较** | 按 C5 退路不导出新键，既有 38 键零变化；复核路径见 §9.3（D-152、X-2） |
| ** QA 向量与基线不能互相污染** | `qa_l1_redline.rs:13-70`、`render_regression.rs:17-59`、`qa_l1_table_snapshot.rs:25-41` | QA 向量落两个独立测试文件，`rgba8()` 逐字节比较且只对新造内存画布，不落盘、不新增 PNG（D-166） |

### 1.2 框架与库选择（零新依赖）

- **不引入任何第三方库**：`Cargo.lock` 的 `source = ` 行数保持 **157**；`qa_l1_redline::c2_cargo_lock_source行数与依赖闭包冻结` 逐字不变。
- **样式层**：复用 `longhands!` 宏（`style.rs:800-857`）的 `is_inherited` / `copy_field` / `apply_field` 三件套；四个新属性登记为 `inherited = false`，无需改宏本身；`fr` 走词法器既有 `Unit::Other("fr")`（`parser.rs:33,53,531-544`），不改词法器。
- **序列化层**：`Style::to_json`（`style.rs:369-429`）本轮**不加键**（C5 退路，X-2）；`display` 键仍用 `format!("{:?}")` 输出，新变体自然得 `"Grid"`/`"InlineGrid"`。
- **布局层**：新增 `zl-layout/src/grid.rs`；复用 `Layouter::block()`（`lib.rs:458`）、`intrinsic_width()`（`:890-902`）、`translate()`/`shift_flow()`（`:123-140`）；不新增文本引擎接口、不新增 `Fragment` 字段、不加 `FragmentKind`。
- **绘制层**：`draw_border` / `border_rects` / `paint_fragment` / `paint_z` / `paint_tree_region(_scrolled)` / `Page::paint` **一行不改**；无新 Kind ⇒ `paint_fragment`（`zl-paint/src/lib.rs:369-468`，仅 `:402` 判 `Text`）无新增穷尽点。
- **引擎层**：`Page::load` / `relayout_dirty` / `repaint_region` / `snapshot` 零改；增量降级只改布局层安全门。
- **架构模式**：计算样式驱动的「加法式 `Copy` 字段 + 显式守卫分支」；grid 求解为「定长轨道求解 + row-major sparse 自动放置 + 复用 `block()` 测量 + 槽位原点平移」四段式；契约层「末尾追加变体 + 逐条补丁穷尽点」。

---

## 2. 文件清单（相对仓库根 `zhulong/`）

### 2.1 本轮修改文件（4 个）

| 路径 | 修改内容 | 关联需求 |
| --- | --- | --- |
| `crates/zl-css/src/style.rs` | `Display` 末尾追加 `Grid`/`InlineGrid`；`p_display`（`:617-630`）重映射 grid 两关键字；`fmt::Display`（`:265-272`）加两臂；新增 `TrackSize`/`TrackList`/`GridPlacement`；`Style` 加 4 个 `Copy` 字段 + `INITIAL`；4 个解析函数；`longhands!`（`:817-857`）登记 4 属性；`to_json` **零改**（C5 退路） | U-G6-1、U-G6-2 |
| `crates/zl-css/src/lib.rs` | `:19-21` 的 `pub use style::{...}` 追加 `GridPlacement` / `TrackList` / `TrackSize`（`Display` 已导出，无需重复） | U-G6-1 ⑦、U-G6-2 |
| `crates/zl-layout/src/lib.rs` | `:16-22` 模块声明追加 `mod grid;`；`is_block`（`:420-422`）加 `Grid`；`inline_item`（`:857-867`）加两臂；`children()`（`:638` 与 `:640` 之间）插入 grid 分派守卫；`can_reuse`（`:430-455`）补注释（逻辑零改，仍只放行 Block） | U-G6-1、U-G6-4、U-G6-5、U-G6-6、U-G6-7 |
| `crates/zl-layout/src/incremental.rs` | `:47` 的 `matches!` 追加 `Display::Grid \| Display::InlineGrid`（整树降级） | U-G6-7（硬要求） |

### 2.2 本轮新增文件（3 个）

| 路径 | 内容 | 关联需求 |
| --- | --- | --- |
| `crates/zl-layout/src/grid.rs` | `is_grid_container` / `grid_children` / `solve_tracks` / `measure_track_content` / `place_items` / `PlacedItem`；轨道三分支求解、auto 探测（0/10000）、row-major sparse 放置、C3 钳制、项平移与 `Flow` 输出 | U-G6-3～U-G6-6 |
| `crates/zl-layout/tests/qa_g6_grid.rs` | QA 自造几何向量：6 种轨道值、gap、自动放置、显式跨格、越界/非法降级、`inline-grid`、与 flex/table 嵌套、未声明对照、三类增量一致性 | U-G6-9 |
| `crates/zhulong/tests/qa_g6_grid_render.rs` | QA 自造渲染向量：`rgba8()` 逐字节对照（内存画布，不落盘），`ROUTE: NoOne` 判据 | U-G6-7、U-G6-9 |

### 2.3 本轮「读/跑但零改」文件（守门面）

`crates/zl-paint/src/lib.rs`、`crates/zl-css/src/ua.rs`、`crates/zl-css/src/parser.rs`、`crates/zl-css/src/flex.rs`（`p_gap` 零改）、`crates/zl-layout/src/table.rs`、`crates/zl-layout/src/flex.rs`、`crates/zl-layout/src/float.rs`、`crates/zl-layout/src/positioned.rs`、`crates/zl-layout/src/overflow.rs`、`crates/zl-engine/src/lib.rs`、`crates/zhulong/src/lib.rs`、`crates/zhulong/tests/qa_l1_redline.rs`、`crates/zhulong/tests/render_regression.rs`、`crates/zhulong/tests/qa_l1_table_snapshot.rs`、`crates/zhulong/tests/qa_yan_g5_attrs.rs`（**X-1 已裁定：仅 :110-116 一处可更正且须加强；X-2 的 :130-135 键集断言零改，见 §14**）、`crates/zl-layout/tests/qa_m5_a10_to_json.rs`、`examples/*.html`（10 页）、`examples/m2-table.html`、`Cargo.lock`、`crates/zhulong/tests/snapshots/**.png`。

> 团队主理人指定唯一落点 `docs/28-grid-design.md`；本文不新增 `docs/system_design.md`、不新增/更新 mermaid 独立文件、不新增 PNG 基线。两张 Mermaid 图内嵌于本文 §4、§5.1。

---

## 3. 数据结构与接口（精确签名）

### 3.1 `Display` 两个新变体（末尾追加，判别值不变）

```rust
/// `display`。既有六变体的名称、顺序、`#[default]` 全部零改；新变体追加末尾（C9）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Display {
    #[default]
    Inline,       // 判别值 0（不变）
    Block,        // 1（不变）
    InlineBlock,  // 2（不变）
    Flex,         // 3（不变）
    InlineFlex,   // 4（不变）
    None,         // 5（不变）
    Grid,         // 6（新增）
    InlineGrid,   // 7（新增）
}
```

- 普通枚举无 `repr(Rust)` 稳定判别承诺，但「追加末尾」保证既有六变体的调试串与既有 `match` 臂语义不变；`is_rendered()`（`style.rs:257-260`）只判 `None`，语义不变。
- **不新增 `FragmentKind` / `LayoutTree` 变体**；grid 容器与项一律 `FragmentKind::Block`。

### 3.2 三个新 `Copy` 数据类型

```rust
/// 单条显式轨道尺寸（Style 为 Copy，故定长 Copy；D-150）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TrackSize {
    /// 关键字 auto：按该轨道项的 max-content 近似求解（探测口径见 §6）。
    Auto,
    /// 绝对像素（解析期钳到 ≥0）。
    Px(f32),
    /// 百分数（相对网格内容宽，解析期仅存数值）。
    Percent(f32),
    /// 弹性系数：来自 `1fr` 的 `Value::Dimension(n, Unit::Other("fr"))`；≤0 整条忽略。
    Fr(f32),
}

/// 显式轨道列表：定长上限 N=8；len 为有效条数（0..=8）；超过 8 条整条声明忽略（C1）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrackList {
    /// 有效轨道条数。
    pub len: usize,
    /// 定长槽位；仅前 len 项有意义，其后为 `TrackSize::Auto` 占位。
    pub slots: [TrackSize; 8],
}

impl TrackList {
    /// 空轨道列表（Style::INITIAL 默认值）。
    pub const EMPTY: TrackList = TrackList { len: 0, slots: [TrackSize::Auto; 8] };
}

/// 网格项单轴显式放置（1 基）；None 表示由自动游标决定（D-150）。
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct GridPlacement {
    /// 起始网格线（1 基）；None ⇒ 自动游标。
    pub start: Option<i16>,
    /// 跨越轨道数（≥1）；None 等价 span 1。
    pub span: Option<u16>,
}
```

- `TrackList::EMPTY` 为 `const`，`slots` 用 `[TrackSize::Auto; 8]` 占位以满足定长初始化；`len=0` 时求解器直接走空轨道路径，不进入任何新分支。
- `GridPlacement::default()` = `{start:None, span:None}`，即自动放置。

### 3.3 `Style` 新增字段、`INITIAL` 与 `longhands!` 登记

```rust
// Style 结构体末尾（gap 之后）追加四个 Copy 字段；既有字段相对顺序零改。
/// grid 显式列轨道；不继承。
pub grid_template_columns: TrackList,
/// grid 显式行轨道；不继承。
pub grid_template_rows: TrackList,
/// 网格项列方向显式放置；不继承。
pub grid_column: GridPlacement,
/// 网格项行方向显式放置；不继承。
pub grid_row: GridPlacement,

// Style::INITIAL（保持 const）
grid_template_columns: TrackList::EMPTY,
grid_template_rows: TrackList::EMPTY,
grid_column: GridPlacement::default(),
grid_row: GridPlacement::default(),
```

```rust
// longhands! 追加四行（均 inherited=false）；与 compute_one 三遍层叠共用，无第二套算法。
("grid-template-columns", false, grid_template_columns, p_track_list);
("grid-template-rows",    false, grid_template_rows,    p_track_list);
("grid-column",           false, grid_column,           p_grid_placement);
("grid-row",              false, grid_row,              p_grid_placement);
```

- `inherited()`（`style.rs:242-255`）零改：四个新属性均不继承。

### 3.4 四个解析函数签名（实现口径见 §7.1）

```rust
/// 解析显式轨道列表（`grid-template-columns` / `grid-template-rows`）。
/// 超过 8 条或任一 token 非法 ⇒ 整条返回 None（保留旧值/默认，C1）。
fn p_track_list(v: &[Value], ctx: &Ctx) -> Option<TrackList>;

/// 解析单条轨道：`auto` / `<length>`（px/%/em…，走既有 px_length 口径）/ `<number>fr`。
/// `fr` 来自 `Value::Dimension(n, Unit::Other("fr"))`；非有限或 ≤0 ⇒ None。
fn p_track_size(x: &Value, ctx: &Ctx) -> Option<TrackSize>;

/// 解析 `grid-column` / `grid-row`：`起始` / `span n` / `起始 / span n`（Delim('/')）。
/// 0、负数、非整数、非有限 ⇒ None（整条忽略，C3）。
fn p_grid_placement(v: &[Value], _ctx: &Ctx) -> Option<GridPlacement>;

/// 从单个 Value 读取 1 基正整数（起始线或 span 计数）；供 p_grid_placement 复用。
fn p_grid_line_number(x: &Value) -> Option<i16>;
```

### 3.5 `to_json` 决策（C5 退路，X-2）

- `Style::to_json`（`style.rs:369-429`）：**不加任何新键**，既有 38 键的名称、顺序、类型、键值零变化。
- `display` 键仍用 `format!("{:?}")`；未声明 grid 的页面取值与 HEAD 逐字相同；声明 grid 的页面自然输出 `"Grid"`/`"InlineGrid"`（既有键的新值，非新键）。
- 复核路径见 §9.3。

### 3.6 `grid.rs` 函数签名（`impl<'a> Layouter<'a>` 私有扩展）

```rust
/// 该样式是否生成 grid 容器。
pub(super) fn is_grid_container(&self, style: &Style) -> bool;

/// 布局 grid 容器子项；输出与 flex/table 同口径的 Flow。
pub(super) fn grid_children(&self, node: Option<NodeId>, style: &Style, width: f32, x: f32, y: f32, cb: ContainingBlock) -> Flow;

/// 求解一条轴的轨道尺寸（px/% 先定、fr 分配、auto 近似、末轨吸收残差）。
fn solve_tracks(&self, tracks: &TrackList, inner: f32, measured_auto: &[f32]) -> Vec<f32>;

/// 复用 block()+intrinsic_width() 量某轨道的 max-content 近似（探测 0 / 10000，见 §6）。
fn measure_track_content(&self, node: NodeId, style: &Style, cb: ContainingBlock) -> f32;

/// 顺序自动放置：显式项先占槽，游标 row-major、sparse、不回退；返回带槽位坐标的项。
fn place_items(&self, kids: &[NodeId], cols: usize, rows: usize) -> Vec<PlacedItem>;
```

```rust
/// 一个已定位的网格项：节点、行列槽位、跨行列数。
struct PlacedItem {
    node: NodeId,
    row: usize,
    col: usize,
    span_row: usize,
    span_col: usize,
}
```

### 3.7 类图（Mermaid `classDiagram`）

```mermaid
classDiagram
    class Display {
        <<enumeration>>
        Inline
        Block
        InlineBlock
        Flex
        InlineFlex
        None
        Grid
        InlineGrid
    }

    class TrackSize {
        <<enumeration>>
        Auto
        Px
        Percent
        Fr
    }

    class TrackList {
        +usize len
        +TrackSize[8] slots
        +TrackList EMPTY
    }

    class GridPlacement {
        +Option~i16~ start
        +Option~u16~ span
    }

    class Style {
        +Display display
        +f32 gap
        +TrackList grid_template_columns
        +TrackList grid_template_rows
        +GridPlacement grid_column
        +GridPlacement grid_row
        +to_json() Value
    }

    class Layouter {
        +is_grid_container(style Style) bool
        +grid_children(node, style, width, x, y, cb) Flow
        -solve_tracks(tracks, inner, measured_auto) Vec~f32~
        -measure_track_content(node, style, cb) f32
        -place_items(kids, cols, rows) Vec~PlacedItem~
        +block(x, y, node, style, cb, floats) Fragment
        +intrinsic_width(frag Fragment) f32
        +children(node, style, width, x, y, cb, floats) Flow
    }

    class PlacedItem {
        +NodeId node
        +usize row
        +usize col
        +usize span_row
        +usize span_col
    }

    class Flow {
        +Vec~Fragment~ fragments
        +f32 height
        +Option~f32~ first_top
        +f32 last_bottom
    }

    class Fragment {
        +FragmentKind kind
        +Rect rect
        +f32 baseline
        +Option~Rect~ clip
    }

    class incremental {
        <<module>>
        +reusable_document() bool
    }

    TrackList "1" *-- "8" TrackSize : 定长槽位
    Style "1" *-- "2" TrackList : 列/行轨道
    Style "1" *-- "2" GridPlacement : 列/行放置
    Style ..> Display : 使用
    Layouter ..> Style : 读取
    Layouter ..> TrackList : 求解
    Layouter ..> PlacedItem : 生成
    Layouter ..> Flow : 输出
    Layouter ..> Fragment : 复用 block()
    Flow "1" *-- "*" Fragment
    incremental ..> Display : 安全门 matches!
```

---

## 4. 程序调用流程（Mermaid `sequenceDiagram`）

覆盖：初始化、显式 grid 全链路、auto 测量、增量降级、未声明对照。

```mermaid
sequenceDiagram
    actor A as 页面作者/浏览器
    participant E as zl-engine Page::load
    participant C as zl-css compute_styles
    participant P as parser 词法/解析
    participant L as zl-layout Layouter
    participant G as grid.rs
    participant I as incremental.rs
    participant PT as zl-paint

    A->>E: 载入含 display:grid 的 HTML
    E->>C: compute_styles(dom, css)
    C->>P: parse_value("grid") / parse_value("1fr")
    P-->>C: Ident("grid") / Dimension(1, Other("fr"))
    C->>C: p_display → Display::Grid
    C->>C: p_track_list → TrackList{len, slots}
    C->>C: p_grid_placement → GridPlacement{start, span}
    C-->>E: StyleTree（Grid 字段已填）

    E->>L: layout_viewport → document()
    L->>L: children() 分派 table→flex→grid 守卫
    L->>G: is_grid_container(style) == true
    G->>G: grid_children(node, style, width, x, y, cb)
    G->>G: solve_tracks(列/行轨道, inner, measured_auto)
    alt 含 auto 轨道
        G->>L: measure_track_content → block(w=0)+intrinsic_width (min)
        G->>L: measure_track_content → block(w=10000)+intrinsic_width (max)
        L-->>G: clamp 后 max-content 近似
    end
    G->>G: place_items：显式项先占槽 + row-major sparse 游标
    loop 每个 PlacedItem
        G->>L: block(槽位宽, 原点, item) 测量
        G->>G: translate/shift_flow 子片段+baseline+clip 到槽位原点
    end
    G-->>L: Flow{fragments, height(仅显式行轨道), None, 0.0}
    L-->>E: LayoutTree（FragmentKind::Block，无新 Kind）

    A->>E: 改文本/改 style/插删节点（脏增量）
    E->>I: reusable_document(dom, styles, dirty, prev, vw)
    I->>I: matches! 命中 Grid|InlineGrid ⇒ false（整树降级）
    I-->>E: 走 layout_viewport 全量重排
    Note over E,L: 增量与全量共用 document()，dump/content/rgba8 逐字节相同

    E->>PT: snapshot → paint_tree → paint_fragment
    PT->>PT: paint_fragment 仅判 Text；paint_z 树序；零改动
    PT-->>A: rgba8() 像素（grid 页面新造画布，不落盘）
```

---

## 5. 穷尽匹配点逐条改动表（主理人硬约束①）

> 加变体后，`match`（穷尽）漏改会**编译失败**；`matches!`（非穷尽）漏改会**静默行为错**。逐条核对，编译只能兜住前一类。

| 序号 | 代码位置 | 类型 | 改前 | 改后 | 漏改后果 |
| --- | --- | --- | --- | --- | --- |
| 1 | `zl-css/src/style.rs:37-53` | 枚举定义 | 六变体（Inline…None） | 末尾追加 `Grid`、`InlineGrid`（既有六项逐字不动） | 无编译错；解析无处可取 |
| 2 | `zl-css/src/style.rs:617-630` `p_display` | 关键字映射 | `grid`→`Block`（`:621` 与 block/flow-root 同臂）；`inline-grid`→`InlineBlock`（`:626`） | `grid` 独立臂→`Display::Grid`；`inline-grid` 独立臂→`Display::InlineGrid`；`flow-root`/`list-item`/`table`/`table-cell` 等臂逐字保留 | X-1 断言失败；语义不符 |
| 3 | `zl-css/src/style.rs:265-272` `fmt::Display for Style` | **穷尽 match** | 六臂：`inline`/`block`/`inline-block`/`flex`/`inline-flex`/`none` | 追加 `Display::Grid => "grid"`、`Display::InlineGrid => "inline-grid"`；既有六臂输出串不变 | **编译失败**（non-exhaustive） |
| 4 | `zl-layout/src/lib.rs:857-867` `inline_item` | **穷尽 match** | `None\|Block\|Flex => None`；`InlineBlock\|InlineFlex => Atomic`；`Inline => …` | `None\|Block\|Flex\|Grid => None`；`InlineBlock\|InlineFlex\|InlineGrid => Atomic`；`Inline` 臂不变 | **编译失败**（non-exhaustive） |
| 5 | `zl-layout/src/lib.rs:420-422` `is_block` | `matches!` | `matches!(s.display, Block \| Flex)` | `matches!(s.display, Block \| Flex \| Grid)`（InlineGrid **不加**，保持行内原子） | 静默：grid 容器在混合上下文被当行内处理 |
| 6 | `zl-layout/src/incremental.rs:47` | `matches!`（安全门） | `Flex \| InlineFlex \| InlineBlock` | `Flex \| InlineFlex \| InlineBlock \| Grid \| InlineGrid` | **静默整树误复用**，几何错（硬要求） |
| 7 | `zl-layout/src/lib.rs:434` `can_reuse` | `matches!` | `matches!(style.display, Block)` | **零改**，仅补注释「grid 片段天然不可复用」；不放行 Grid/InlineGrid | 放行使 grid 子树被复用（错） |
| 8 | `zl-css/src/lib.rs:19-21` | 再导出 | `pub use style::{…Display…}` | 追加 `GridPlacement, TrackList, TrackSize`（`Display` 已导出） | 新类型不可见，外部无法引用 |
| 9 | `zl-layout/src/lib.rs:16-22` | 模块声明 | `pub mod flex; … pub mod table;` | 追加 `mod grid;`（`pub(super)` 方法足够，可选 `pub mod`） | grid.rs 未编入 crate |
| 10 | `zl-paint/src/lib.rs:369-468` `paint_fragment` | `if` 判定（非穷尽） | `if frag.kind == FragmentKind::Text` | **零改**（无新 Kind） | 无；改则扩大改动面 |
| 11 | `zl-layout/src/lib.rs:190-198` `fmt::Display for Fragment` | 穷尽 match（FragmentKind） | 7 臂 | **零改**（FragmentKind 零变体） | 无 |

> 全仓额外检索：`table.rs:390`、`zl-semantic/visibility.rs:17` 均为 `== Display::None` 的非穷尽判定，语义不变，**零改**；测试文件 `qa_m2.rs`/`qa_m2_round2.rs`/`qa_css` 仅用 `Display::X` 常量断言，加变体不破坏编译（除 X-1 的取值断言）。

### 5.1 契约边界校验（编译后机械核对）

```bash
# 穷尽 match 由编译器兜底；matches! 靠以下 grep 人工核对
grep -n "matches!(.*display\|match .*display" \
  crates/zl-css/src/style.rs crates/zl-layout/src/lib.rs crates/zl-layout/src/incremental.rs
# 期望：style.rs:265(match)、lib.rs:421/434/857(match)、incremental.rs:47 全部已含 Grid/InlineGrid（can_reuse 保持 Block）
```

---

## 6. `auto` 轨道测量口径冻结（主理人硬约束②）

> 与上一组 **D-137** 表格列宽口径**完全一致**，避免两套 `auto` 语义。复用同一对常量、同一 `block()`+`intrinsic_width()` 探测，不新增文本接口。

### 6.1 冻结常量（与 D-137 同名同值）

```rust
/// 最大内容探测宽度：max-content 近似口径（C4 / D-137 / D-157）。
const MAX_CONTENT_PROBE: f32 = 10_000.0;
/// 分母/浮点比较保护阈值；不参与轨道分配结果，仅防 NaN 与除零。
const WIDTH_EPS: f32 = 0.001;
```

### 6.2 探测口径（逐字对应 D-137）

```rust
/// 量某节点在指定包含块宽下的 max-content 近似（与 table.rs auto_column_widths 同源）。
fn measure_track_content(&self, node: NodeId, style: &Style, cb: ContainingBlock) -> f32 {
    // min：包含块宽 0；max：包含块宽 MAX_CONTENT_PROBE。复用既有 block + intrinsic_width。
    let min_frag = self.block(0.0, 0.0, Some(node), style, ContainingBlock { width: 0.0, height: None }, &[]);
    let max_frag = self.block(0.0, 0.0, Some(node), style, ContainingBlock { width: MAX_CONTENT_PROBE, height: None }, &[]);
    let lo = self.intrinsic_width(&min_frag).max(0.0).min(MAX_CONTENT_PROBE);
    let hi = self.intrinsic_width(&max_frag).max(lo).min(MAX_CONTENT_PROBE);
    hi // auto 轨道的 max-content 近似
}
```

- 一轨道含多个项时，取各项 `hi` 的**最大值**作为该轨道 `measured_auto`。
- 探测调用次数：每个 `auto` 轨道的每项最多 2 次 `block()`（min/max），与 D-137 的 3 次同量级；小网格可接受，大网格优化登记 P2。

### 6.3 负数/非有限值优雅降级（硬约束）

| 输入 | 处置 | 保证 |
| --- | --- | --- |
| `fr` 权重 ≤0 或非有限 | 解析期 `p_track_size` 返回 `None`（整条忽略） | 求解期 `fr` 分子恒 >0 且 finite |
| `%` / `px` 负数或非有限 | 解析期钳到 ≥0；求解期再 `.max(0.0)` | 轨道宽恒 ≥0 |
| `inner`（可用内容宽）≤0 或非有限 | 求解前 `if !inner.is_finite() \|\| inner < 0.0 { inner = 0.0 }` | 除零保护，结果 finite |
| `measured_auto` 非有限 | `if !v.is_finite() { 0.0 }` 后再 `.max(0).min(MAX_CONTENT_PROBE)` | 不产生 NaN 几何 |
| 正 `free` 分配后浮点残差 | 末轨吸收：`slots[last] += inner - Σslots - total_gap`，再 `.max(0.0)` | Σ轨道+gap == inner（≤0.5px，实际精确） |
| 负剩余（欠约束） | 先压 `auto`（clamp 0），再按比例压 `%`/`px`（均 ≥0），`fr` 取 0 | 所有轨道 finite 且 ≥0 |

- **禁止 `unwrap` 算术、禁止可 panic 的索引**：`place_items` 的列/行下标先经 C3 钳制到 `[0, n)` 再索引。
- QA 边界向量（§12）逐项断言 `is_finite()` 与 ≥0。

---

## 7. 求解与放置伪代码

### 7.1 解析口径

```text
p_track_list(v, ctx):
    if v.len == 0 or v.len > 8: return None          # C1：超过 8 条整条忽略
    for x in v:
        size = p_track_size(x, ctx)
        if size is None: return None                  # 任一条非法 ⇒ 整条忽略
        slots[i] = size
    return TrackList{ len: v.len, slots }

p_track_size(x, ctx):
    if x is Ident("auto"): return Auto
    if x is Dimension(n, Other("fr")) and n.finite and n > 0: return Fr(n)
    if x is Dimension/Number:                          # px/%/em… 走既有 px_length 口径
        px = px_length(x, ctx.font_size, 0.0, ctx)
        if px is None or !px.finite: return None
        return Percent(px) if x is Percent else Px(px.max(0))
    return None

p_grid_placement(v, _ctx):
    # 支持：Number / span n / Number / span n（Delim('/')）
    lhs = parse_track_or_span(v[0])                   # 复用 p_grid_line_number
    if v has Delim('/'):
        rhs = parse_track_or_span(v[2])
        # P0 只接受「起始 + span n」；纯「起始 / 起始」（终止线）归 P1(U-G6-11) ⇒ None
        if lhs.start is Some and rhs.span is Some: return {start: lhs.start, span: rhs.span}
        if lhs.span is Some and rhs.start is Some: return {start: rhs.start, span: lhs.span}
        return None
    return lhs                                        # 单值：起始线 或 span n（无起始）
```

### 7.2 轨道求解三分支（`solve_tracks`，C4 / D-156）

```text
solve_tracks(tracks, inner, measured_auto):
    n = tracks.len
    if n == 0: return []
    inner = finite_or_zero(inner)                            # §6.3
    gap = style.gap.max(0.0)                                 # 单值，行列共用（C6）
    total_gap = gap * (n - 1)
    avail = (inner - total_gap).max(0.0)

    # 分支①：px/% 先定
    sizes = [0.0; n]
    fr_idx = []; auto_idx = []
    for i in 0..n:
        match tracks.slots[i]:
            Px(px)     => sizes[i] = px.max(0.0)
            Percent(p) => sizes[i] = (avail * p / 100.0).max(0.0)
            Fr(_)      => fr_idx.push(i)
            Auto       => auto_idx.push(i)

    fixed_sum = Σ sizes[i] for i not in fr_idx and not in auto_idx
    free = avail - fixed_sum

    # 分支②：正剩余优先按权重给 fr
    if free > WIDTH_EPS and not fr_idx.is_empty():
        wsum = Σ tracks.slots[i].fr for i in fr_idx        # 均 >0
        for i in fr_idx:
            sizes[i] = free * fr_i / wsum
        free = 0.0
    elif not fr_idx.is_empty():
        for i in fr_idx: sizes[i] = 0.0                    # 负剩余：fr 取 0

    # 分支③：auto 近似
    if not auto_idx.is_empty():
        if free > WIDTH_EPS:
            if fr_idx.is_empty():
                # 无 fr：剩余均分给 auto（C4）
                share = free / auto_idx.len()
                for i in auto_idx: sizes[i] = share
            else:
                # 有 fr 已吸收剩余：auto 取 max-content 近似，受 avail 约束
                for i in auto_idx: sizes[i] = measured_auto[i].min(avail)
        else:
            # 负剩余：先压 auto 到 0
            for i in auto_idx: sizes[i] = 0.0
    # 欠约束再按比例压 %/px（均 ≥0），保证 Σ ≤ avail —— 见下方 normalize

    # 归一化 + 末轨吸收残差
    if Σ sizes > avail and Σ sizes > WIDTH_EPS:
        scale = avail / Σ sizes
        for i: sizes[i] = sizes[i] * scale                 # 有限值等比收缩
    last = n - 1
    residual = avail - Σ sizes
    sizes[last] = (sizes[last] + residual).max(0.0)         # 末轨吸收残差
    assert all(s.finite and s >= 0.0 for s in sizes)        # debug_assert
    return sizes
```

- `gap` 同时作行距与列距（C6）：相邻列起点差 = 列宽 + `gap`；相邻行起点差 = 行高 + `gap`。
- `%` 相对**网格内容宽**（`inner`），与 `block()` 的 `resolve()` 口径一致。

### 7.3 自动放置算法（`place_items`，C2 / C3 / D-158、D-159）

```text
place_items(kids, cols, rows):
    occupied = HashSet<(row,col)>                          # sparse 占用表
    placed = []
    cursor = (0, 0)                                        # row-major 起点，只前进不回退

    # 第一遍：显式项先占槽（DOM 序）
    for node in kids:
        cp = styles[node].grid_column; rp = styles[node].grid_row
        if cp.start is None and rp.start is None and cp.span is None and rp.span is None:
            continue                                       # 纯自动项，留给第二遍
        start_col = clamp(cp.start.unwrap_or(1) - 1, 0, cols-1)
        start_row = clamp(rp.start.unwrap_or(1) - 1, 0, rows-1)
        span_col  = clamp(cp.span.unwrap_or(1), 1, cols - start_col)
        span_row  = clamp(rp.span.unwrap_or(1), 1, rows - start_row)
        # 无起始的 span n：从 cursor 找首个可容纳空位（下方 scan 复用）
        if cp.start is None: (start_col, start_row) = scan_from(cursor, span_col, span_row, occupied, cols, rows)
        mark(occupied, start_row, start_col, span_row, span_col)
        placed.push(PlacedItem{node, row:start_row, col:start_col, span_row, span_col})
        # 游标只前进：显式项也推进到其后（不回退）

    # 第二遍：自动项按 DOM 序，游标 row-major、sparse、不回退
    for node in kids:
        if 已在 placed: continue
        (r, c) = scan_from(cursor, 1, 1, occupied, cols, rows)
        # scan_from 从 (row0,col0) 向右扫，行末换行；跳过占用格；走到末尾则钳到最后合法格
        mark(occupied, r, c, 1, 1)
        placed.push(PlacedItem{node, row:r, col:c, span_row:1, span_col:1})
        cursor = (r, c + 1); if cursor.col >= cols: cursor = (r+1, 0)   # 只前进

    return placed

scan_from(cursor, sc, sr, occupied, cols, rows):
    for r in cursor.row .. rows:
        c0 = if r == cursor.row { cursor.col } else { 0 }
        for c in c0 ..= cols - sc:
            if 区域 [r..r+sr, c..c+sc] 全空闲 and 未越界: return (r, c)
    return (rows-1, cols-sc)        # 找不到 ⇒ 钳到最后合法格（C3：允许重叠，不丢项，不生成轨道）
```

- **C3 降级三条铁律**：① 不生成新轨道；② 不丢弃任何项（越界项钳到最后一格，可重叠）；③ 容器高度只由显式行轨道决定（自动项不影响高度）。
- 同格多项目允许叠加（C8）：均按 DOM 序生成 `Block` 片段，绘制顺序沿用 `paint_z()` + 树序，不引入 grid 专属层叠。

### 7.4 网格项放置与 `Flow` 输出（D-160）

```text
grid_children(node, style, width, x, y, cb):
    cols_tracks = style.grid_template_columns; rows_tracks = style.grid_template_rows
    col_widths  = solve_tracks(cols_tracks, width, auto_measures)
    row_heights = solve_tracks(rows_tracks, container_height, auto_measures)
    cols = cols_tracks.len; rows = rows_tracks.len
    placed = place_items(kids, cols, rows)
    out = []
    for item in placed:
        # 包含块宽 = 所属轨道总宽（跨列 = Σ列宽 + 中间 gap）
        item_w = Σ col_widths[item.col .. item.col+item.span_col] + gap*(item.span_col-1)
        item_h = Σ row_heights[item.row .. item.row+item.span_row] + gap*(item.span_row-1)
        frag = self.block(0.0, 0.0, Some(item.node), item_style,
                          ContainingBlock{width:item_w, height:Some(item_h)}, &[])
        # width/height:auto ⇒ stretch 到轨道宽/高（由 block 在 definite 包含块下自然产出）
        # 平移到槽位原点（照 flex.rs:199-210）
        origin_x = x + Σ col_widths[0..item.col] + gap*item.col
        origin_y = y + Σ row_heights[0..item.row] + gap*item.row
        (dx, dy) = (origin_x - frag.rect.x, origin_y - frag.rect.y)
        for child in &mut frag.children: translate(child, dx, dy)
        frag.baseline += dy
        if frag.clip: frag.clip = Some(frag.clip.translate(dx, dy))
        shift_flow(&mut frag, dx, dy)
        out.push(frag)
    height = Σ row_heights + gap*(rows-1)                  # 仅显式行轨道（C3）
    return Flow{ fragments: out, height: height.max(0.0), first_top: None, last_bottom: 0.0 }
```

- 与 `flex.rs:221`、`table.rs:273` 的 `Flow` 口径一致：`first_top: None`、`last_bottom: 0.0`。
- 外边距合并、裁剪仍由 `block()` 负责；不改 `block()`/flex/table/positioned/float/overflow 任何分支。
- `inline-grid` 作为原子盒：`inline_item` 命中 `InlineGrid → Item::Atomic`，复用既有 `atomic()`（`lib.rs:873-888`）收缩适配，与 `inline-block` 断言（`lib.rs:1516-1529`）同口径。

---

## 8. 增量安全门（主理人硬约束③）

- `reusable_document`（`incremental.rs:31-66`）：在 `:47` 的 `matches!` 中追加 `Display::Grid | Display::InlineGrid`。含任一 grid 节点的文档 ⇒ 返回 `false` ⇒ `relayout_dirty` 整树降级到 `layout_viewport`。
- `can_reuse`（`lib.rs:430-455`）：**保持** `matches!(style.display, Display::Block)`，仅补一行中文注释「grid/flex/table 片段均不可按纯平移复用」；逻辑零改，不放行 Grid/InlineGrid。
- 全量/增量共用 `Layouter::document()`（`lib.rs:1272-1307`）不变式不动；快照走 `Page::load` 全量（`zl-engine/src/lib.rs:73-75`），本不经增量。
- **QA 硬判据**（U-G6-7 ③）：对 grid 页面做三类变更——改文本 / 改 style / 插删节点——断言 `layout_incremental().dump()`、`content_width`、`content_height` 与全量**逐字节相同**，且 `rgba8()` 逐字节相同；既有 `qa_g2_incremental` / `qa_g3_incremental` / 增量单测全绿。

---

## 9. 基线保护逐环节论证

> 结论先行：**11 张 PNG 必须逐字节零变化**。PRD §8 的每一环节都能逐项证明不触发；实现若触碰任一「零改清单」立即判失败。

### 9.1 快照字节链路

`render_regression.rs:49-57` / `qa_l1_table_snapshot.rs:30-40`
→ `Page::load`（`zl-engine/src/lib.rs:73-75`）→ `StyledDocument::load` → `zl-css::compute_styles`（`style.rs:1195-1217`）
→ `ensure_layout` → `zl-layout::layout_viewport`（`lib.rs:1318-1329`）→ `LayoutTree`
→ `Page::snapshot`（`:427-432`）→ `Page::paint` → `zl-paint::paint_tree`
→ `paint_fragment`（`zl-paint/src/lib.rs:369-468`）→ `Canvas::to_png()`（`:133-140`）。

只要 ①计算样式、②布局树结构与坐标、③绘制代码 三者同时不变，PNG 就逐字节不变。

### 9.2 逐环节证明

| 环节 | 本轮改动 | 为何对 11 页不触发 |
| --- | --- | --- |
| CSS 解析 | `p_display` 的 `grid`/`inline-grid` 两关键字改映射 | 10 页 + `m2-table.html` 已逐文件 `grep -i grid` 确认零命中；`flow-root` 等其余臂逐字保留 |
| `Display` 枚举 | 末尾追加两变体 | 既有六变体名称/顺序/判别值不变；`Style::INITIAL.display` 仍 `Inline`；`is_rendered()`（`:257-260`）只判 `None` |
| `Style` 结构与 `to_json` | 加 4 个 `Copy` 字段；`to_json` **零改** | 新字段默认空/自动，11 页逐字段值等于 HEAD；`to_json` 不加键，38 键零变化（§9.3） |
| `fmt::Display for Style` | 加两匹配臂 | 既有六臂输出串逐字不改 |
| UA 样式表 | **零改** | 无 grid 规则，11 页默认样式来源完全不变 |
| DOM 层 | **零改** | grid 属性走 CSS 声明而非 DOM 属性；属性模型 `Vec<(String,String)>` 本就能承载任意键 |
| 布局分派 | `children()` 在 flex 分支后插 grid 守卫 | 11 页无 grid 容器 ⇒ 守卫恒 false ⇒ 控制流与 HEAD 逐指令一致；不改 table/flex 分支顺序与条件 |
| `is_block()` / `inline_item()` | 加法式补两臂 | 只对新变体生效；既有臂逐字不改，11 页节点的判定结果不变 |
| `block()` / flex / table / float / positioned / overflow | **零改** | grid 只新增独立模块复用它们；`gap` 字段与 `p_gap` 零改，flex `:63` 读取口径不变 |
| `FragmentKind` / `Fragment` / `LayoutTree` | **零变体、零字段** | 布局树结构与坐标字段完全同源；`fmt::Display for Fragment`（`:187-216`）与片段键集（`qa_m5_a10_to_json.rs:323-326`）不受影响 |
| `zl-paint` | **零改** | 无新增 Kind，`paint_fragment` 的 `Text` 判定、`border_rects`、`draw_border`、`paint_z` 全部原样 |
| 增量安全门 | `matches!` 追加两变体 | 11 页无 grid 节点 ⇒ `reusable_document` 返回值与 HEAD 相同；快照走全量路径，不经增量 |
| `zl-engine` | **零改** | `Page::load`、`relayout_dirty`、`repaint_region`、`snapshot` 签名与行为保持 |
| 测试与基线文件 | **零新增 PNG；`qa_yan_g5_attrs.rs` 仅按 X-1 裁定改那一处（X-2 键集断言零改）** | 两条 PNG 回归测试原样运行，`UPDATE_SNAPSHOTS=1` 不使用；X-1 的断言更正不含 PNG、`display` 既有六变体解析仍逐项等于 HEAD（并在断言中补验） |

### 9.3 `to_json` 新键复核路径（C5，X-2）

1. **PRD 假设核对**：PRD §4 称「`qa_m5_a10_to_json.rs` 不对 style 顶层做精确键集比较」——实读 `qa_m5_a10_to_json.rs:281`（`['node','style']` 外壳 2 键）、`:320`（layout 顶层 3 键）、`:323-326`（片段 11 键）确认属实；**新键不会冲击该文件**。
2. **真正闸门发现**：`qa_yan_g5_attrs.rs:130-135` 的 Rust 测试 `assert_eq!(keys.len(), 38)` 与键序断言（overflow→table_layout→border_collapse→flex_direction）会对 `Style::to_json` 的**顶层键数做精确比较**。C5 默认「导出新键」（+4 键 ⇒ 42）必然使其失败。
3. **按 C5 裁定处置（已定稿）**：主理人已裁定「走退路，不导出新键」——`Style::to_json` 逐字零改、既有 38 键与键值零变化，**不为导出字段删改历史护栏**。C5 的触发条件（精确 38 键断言）已满足，退路是预授权结果，不构成「静默删断言」。`display` 键声明 grid 时自然输出 `Grid`/`InlineGrid`，属既有键的新值、可接受，非新增键。
4. **复核命令**（实现后由 QA 执行，断言行数不删改）：
   ```bash
   cargo test -p zhulong --test qa_yan_g5_attrs --offline   # 38 键断言须原样绿
   cargo test -p zl-layout --test qa_m5_a10_to_json --offline
   ```
5. **留痕**：X-2 反向选择（导出新键并更正 `:132` 断言）主理人已明确不取，`Style::to_json` 本轮零改动定稿；grid 的四项声明仍完整写入 `Style` 并参与布局，仅不进 JSON 导出面。

### 9.4 主动防守的「看似会变」的点

1. 不顺手修 `gap` 语义：`row-gap`/`column-gap` 拆字段会改变未声明 grid 页面计算样式 ⇒ 归 P1（U-G6-10）。
2. 不把 grid 分支插到 table/flex 之前或放宽条件：`display:flex` 容器不能被 `is_grid_container` 命中；顺序必须 table → flex → grid → 行内/混合。
3. 不给 `FragmentKind` 加 `Grid`：牵动穷尽匹配与绘制分支、放大改动面 ⇒ 已裁决不做（C9）。
4. 不改 UA：给某标签加 `display:grid` 会让 11 页默认样式立即漂移。
5. 不用「合理变化」更新快照：任何 PNG diff 判失败，先查是否误触上面四点。
6. `qa_yan_g5_attrs.rs` 只做主理人裁定的 X-1 那一处断言更正（期望改 `Grid`/`InlineGrid` + 补验既有 6 变体 + 注释注明依 D-149/O-1），X-2 的 38 键断言逐字不动；工程师不得越范围改任何其它断言以「让测试变绿」。

---

## 10. 冻结清单（零 diff API 与语义，逐项）

1. **`Display` 既有六变体**：名称、顺序、`#[default]` 零改；仅末尾追加两变体；`is_rendered()` 零改。
2. **`Style` 既有字段**：名称、相对顺序、类型、默认值、`PartialEq`/`Copy`/`Debug` 派生零改；`inherited()` 继承集合零改；新字段只追加在末尾且默认空。
3. **`Style::to_json` 既有 38 键**：名称、顺序、类型、颜色四键与边距四键顺序零改；本轮不加键（C5 退路）。
4. **`FragmentKind`（7 变体）/ `Fragment`（字段）/ `LayoutTree`**：零变体、零字段；`fmt::Display for Fragment`（`lib.rs:187-216`）、片段导出键集（`qa_m5_a10_to_json.rs:323-326`）零 diff。
5. **布局既有分支**：`block()`（`lib.rs:458`）、flex（`flex.rs:34-222`）、table（`table.rs:170-363`）、float、positioned、overflow（`overflow.rs:25-33`）全部零改；`gap` 与 `p_gap`（`zl-css/src/flex.rs:203-209`）零改。
6. **增量**：`can_reuse`（`lib.rs:430-455`）逻辑零改、仍只放行 Block；`reusable_document`（`incremental.rs:31-66`）仅 `:47` 追加两变体；全量/增量共用 `document()` 不变。
7. **绘制层**：`Canvas::scroll_by` / `fill_rect` / `rgba8` / `to_png`、`border_rects` / `draw_border` / `paint_fragment` / `paint_children` / `paint_tree_region` / `paint_tree_region_scrolled` / `fixed_region` / `paint_z` 全部零改。
8. **`Page` 公开方法**：`paint` / `repaint_region` / `set_container_scroll` / `container_scroll` / `scroll_range` / `clamp_scroll` / `content_size` / `snapshot` / `set_scroll` 等签名与行为零改。
9. **UA 样式**：`zl-css/src/ua.rs:7-36` 规则数与内容零改（无 grid 规则）。
10. **DOM 层**：`zl-dom` 全部零改；grid 走 CSS 声明通道。
11. **测试断言**：既有断言不删、不改弱、不放宽容差；唯一例外是主理人已裁定的 X-1（`qa_yan_g5_attrs.rs:110-116` 更正期望 + 补验 6 变体 + 注释注明依 D-149/O-1，强度不降、函数计数不变），X-2 的 38 键断言逐字不动。
12. **PNG 基线**：10 页 `PAGES` + `layout_l1/m2-table.png` 共 11 张逐字节零变化，不新增基线、不使用 `UPDATE_SNAPSHOTS=1`。
13. **红线**：`Cargo.lock` 的 `source =` 仍 157 行；unsafe 仅 win32 25 / schannel 14 不增；4 个核心 crate 根部 `forbid(unsafe_code)`；冻结类型锚点（`qa_l1_redline`）零 diff；零新依赖。
14. **范围**：缩放 / 多窗口 / 滚动条完善 / X11 / M9 / 代理 / CLI DOM 回灌零夹带；16/17/24/25 号文档既有裁定不被推翻（O-1 覆盖项除外）。

---

## 11. 决策编号清单（D-149 ～ D-167）

| 编号 | 决策 | 取舍理由 |
| --- | --- | --- |
| **D-149** | `Display` 末尾追加 `Grid`/`InlineGrid`；`is_rendered()` 零改；穷尽点逐条补丁（§5 表） | O-1 用户已批准的唯一公开契约变更；末尾追加保证既有六变体判别值/串不变；逐条补丁清单是可机械核对的评审检查表（C9） |
| **D-150** | 新增定长 `Copy` 类型 `TrackSize`/`TrackList{[TrackSize;8],len}`/`GridPlacement`；N=8，越界整条忽略 | `Style: Copy` 硬约束，禁用 Vec/String；8 条覆盖绝大多数常见布局；整条忽略而非截断，避免静默产生与作者意图不符的轨道（C1） |
| **D-151** | `Style` 末尾加 4 字段 + `INITIAL` + `longhands!`（4 属性均 `inherited=false`）+ `lib.rs` 再导出；`inherited()` 零改 | 追加末尾不破坏既有字段相对顺序与外部 `..INITIAL` 字面量；新属性不继承，避免 `td`/子项被父 grid 声明意外影响；与 `compute_one` 层叠共用零第二套算法 |
| **D-152** | `to_json` 定稿为**不导出新键**（逐字零改、既有 38 键零变化）；display 键仍用 `{:?}`，声明 grid 时自然输出 `Grid`/`InlineGrid` 属既有键新值 | C5 触发条件已满足（`qa_yan_g5_attrs.rs:132` 精确 38 键断言），主理人已裁定走退路、不为导出字段删改历史护栏（X-2 已定稿）；PNG 路径不经 JSON，无基线风险 |
| **D-153** | `p_display` 只把 `grid`→`Grid`、`inline-grid`→`InlineGrid`；`flow-root`/`list-item`/`table`/`table-cell` 等臂逐字保留 | 唯一必须改的解析行为；保留其余臂保证未声明 grid 页面解析结果逐字等于 HEAD；X-1 历史断言已获主理人批准更正并补验 6 变体（§14），测试强度不降 |
| **D-154** | 单值 `gap` 同时作行距与列距；`row-gap`/`column-gap` 保持 HEAD 同一标量映射 | 拆字段会改变未声明 grid 页面计算样式，违反硬约束；归 P1（U-G6-10、C6） |
| **D-155** | grid 守卫分支插在 `children()` 的 flex 分支**之后**（`:638` 与 `:640` 之间）；`is_grid_container` 显式守卫 | 顺序必须 table→flex→grid→行内/混合；11 页无 grid 容器 ⇒ 守卫恒 false ⇒ 控制流与 HEAD 逐指令一致 |
| **D-156** | 轨道求解三分支：px/% 先定、正剩余优先给 `fr`、无 `fr` 均分给 `auto`、负剩余先压 `auto` 再比例压 %/px、末轨吸收残差 | C4 冻结顺序是 QA 可复算的前提；末轨吸收沿用 `table.rs:351-355` 风格，保证 Σ轨道+gap==内容宽；全部钳 ≥0 且 finite |
| **D-157** | `auto` 测量冻结：`block(w=0)+intrinsic_width` 取 min、`block(w=10000)+intrinsic_width` 取 max；常量 10000/0.001 与 D-137 同源；负数/非有限 clamp 0 | 主理人硬约束②：与表格列宽同一套 auto 语义，避免两套口径；复用既有 API 零新文本接口/零新依赖；优雅降级保证无 NaN 几何 |
| **D-158** | 自动放置 row-major + sparse：游标从 (1,1) 右行下移、跳过占用格、只前进不回退；显式项先占槽 | C2 冻结规则使 QA 槽位断言可复算；dense 回填会改变 DOM 序与视觉序对应，本轮不做 |
| **D-159** | 越界/跨格降级：起始线钳到 `1..=轨道数`，span 钳到 `1..=(轨道数−起始+1)`；不生成轨道、不丢项、允许重叠；容器高度只由显式行轨道决定 | C3 冻结「不做隐式轨道」的可复算口径；钳制而非报错省掉第二套错误恢复逻辑；高度公式固定使 QA 可断言 |
| **D-160** | 网格项复用 `block()`（包含块宽=轨道宽）、槽位原点平移（子片段+baseline+clip+flow_rect 同步），`Flow{..., None, 0.0}` | 照 `flex.rs:188-210` 既有写法，避免「子片段留在测量坐标」错位；与 flex/table 同 `Flow` 口径；不新增 Kind，`zl-paint` 零改 |
| **D-161** | `inline-grid` 走 `inline_item` 的 `InlineGrid→Atomic`，复用 `atomic()` 收缩适配；`is_block` 只加 `Grid` 不加 `InlineGrid` | 与 `inline-block`（`lib.rs:1516-1529`）同口径；`InlineGrid` 保持行内原子不能被当块级，否则混合上下文排布错 |
| **D-162** | `FragmentKind`/`LayoutTree` 零变体；grid 项为 `Block` 片段；绘制顺序沿用 `paint_z()`+树序 | 新 Kind 牵动穷尽匹配与绘制分支，收益仅调试标签；`qa_m5_a10_to_json` 片段键集不受影响（C8、C9） |
| **D-163** | `reusable_document:47` 追加 `Grid\|InlineGrid` 整树降级；`can_reuse` 仍 Block-only；QA 三类变更逐字节对照全量 | 主理人硬约束③：漏登记会静默整树误复用算错几何，是一票否决项不是可选优化；`Page::load` 快照走全量，不影响 PNG |
| **D-164** | 基线保护逐环节论证（§9）：解析/枚举/Style/to_json/fmt/UA/DOM/分派/匹配点/block/flex/table/float/positioned/overflow/Kind/paint/增量/engine/测试逐项零触发 | PRD §8 逐环节可证是「11 页零变化」的充分条件；任何「顺手优化」都可能使回归面积失控 |
| **D-165** | 冻结清单（§10）逐项零 diff；既有公开签名零删改；核心 crate `forbid(unsafe_code)`；零新依赖；红线 157/25/14 不增 | 2461/0/6 与 11 张 PNG 是硬基线；冻结清单是工程师Self-check与 QA 红线 diff 的共同锚点 |
| **D-166** | QA 向量落独立 `qa_g6_grid.rs` + `qa_g6_grid_render.rs`；`rgba8()` 逐字节对照、不落盘、不新增 PNG；工程师自测不代替 QA | C7 已裁定；几何断言 + 内存中像素对照可做机械判定；`ROUTE: NoOne` 才结项 |
| **D-167** | X-1/X-2 由主理人裁定并落 §14：X-1 批准更正 `qa_yan_g5_attrs.rs:111-115` 期望 + 补验 6 变体 + 注明依 D-149/O-1（唯一允许改的历史断言）；X-2 走退路、`to_json` 零改；其余 4 项低优先级留痕保留 | PRD §7「既有断言不删改」与 O-1/U-G6-1、C5 的冲突已由主理人显式裁定消解；X-1 更正同时加强测试，不降强度、不增函数计数，避免「静默改断言让测试变绿」 |

---

## 12. QA 移交判据（自造向量清单）

> 工程师**不得**代写 QA 向量；以下判据由 QA 在独立文件中实现，逐条可测，`ROUTE: NoOne` 才结项。

### 12.1 功能与几何向量（`qa_g6_grid.rs`）

| 类别 | 向量 | 断言要点 |
| --- | --- | --- |
| 正常·轨道值 | `100px 20% 1fr 1fr auto` @ 内容宽 800，含 `gap:8px` | Σ列宽 + gap == 800（误差 ≤0.5px，实际精确）；`fr` 按权重分正剩余；`%` 相对内容宽 |
| 正常·auto | 仅 auto 轨道 + 富余/不足两档 | 富余时按 D-137 探测口径取 max-content；无 `fr` 时剩余均分给 auto；探测调用 `block(0)`/`block(10000)` |
| 正常·放置 | 3 列 2 行 + 6 子项 | DOM 序落 (1,1)…(2,3)，列/行原点严格等于轨道起点累加 |
| 正常·跨格 | `grid-column:2 / span 2`、`grid-row:span 2`、`grid-column:3` | 跨列宽 = 两轨宽 + gap；跨行高 = 两行高 + gap；`grid-column:3` == `3 / span 1` |
| 正常·inline-grid | 行内文本夹 `display:inline-grid` | 作为 `Item::Atomic`，行为对齐 `inline-block`（`lib.rs:1516-1529`）；产出 `Block` 片段 |
| 边界·上限 | 8 条轨道 / 9 条轨道 | 8 条正常解析；9 条**整条忽略**，保留 INITIAL 空轨道（C1） |
| 边界·残差 | 浮点不可整除的 `fr`/`%` 组合 | 末轨吸收残差；所有轨道 `is_finite()` 且 ≥0；Σ+gap == 内容宽 |
| 边界·负剩余 | 固定轨道之和 > 可用宽 | 先压 auto→0、`fr`→0、比例压 %/px；无非有限、无负宽 |
| 非法·解析 | `span 0` / 负数 / 非整数 / 非有限 / `fr=0` / 纯终止线 `1 / 4` | 整条忽略，保留旧值/默认；结果确定可复算；不 panic |
| 非法·越界 | 起始线 > 轨道数、span 超出、格数少于项数 | C3 钳制到最后一格；不生成轨道、不丢项、允许重叠；坐标有限 |
| 组合·嵌套 | grid 内嵌 flex/table；flex 内嵌 grid | 各自分派守卫独立；grid 不误命中 `is_flex_container`，flex 不误命中 `is_grid_container` |
| 组合·同格叠加 | 两项显式占同一格 | 均按 DOM 序生成 `Block` 片段，绘制顺序沿用 `paint_z()`+树序，不报错 |
| 未声明对照 | 10 页 + `m2-table.html` 各节点计算样式 | 逐字段等于 HEAD 导出的 `styles.json` oracle；`Display` 既有六变体语义零改 |
| 未声明对照 | 未声明 grid 的 flex 页面 `gap` 行为 | 与 HEAD 完全一致 |

### 12.2 增量一致性向量（U-G6-7，硬要求）

- 对含 grid 页面的三类变更：**改文本 / 改 style / 插删节点**。
- 每类断言：`layout_incremental().dump()`、`content_width`、`content_height` 与全量**逐字节相同**；`rgba8()` 逐字节相同。
- `can_reuse` 仍只放行 `Block`：grid 片段零复用。
- 既有 `qa_g2_incremental` / `qa_g3_incremental` / 增量单测全绿。

### 12.3 渲染与守门向量（`qa_g6_grid_render.rs`）

- 只对新造**内存画布**做 `rgba8()` 比较并打印首个差异位置；**不落盘、不新增 PNG**。
- 11 张 PNG 回归（10 页 `render_regression` + `m2-table.png`）逐字节零变化，`UPDATE_SNAPSHOTS=1` 不使用。
- 红线 `qa_l1_redline` 四项全绿：157 / win32 25 / schannel 14 / 冻结锚点零 diff。
- 全量 `cargo test --workspace --offline` ≥2461 通过 / 0 失败 / 6 忽略（忽略项只减不增）。

### 12.4 QA 可执行命令与 oracle 生成

```bash
# 全量基线
cargo test --workspace --offline
# PNG 回归（零变化）
cargo test -p zhulong --test render_regression --test qa_l1_table_snapshot --offline
# 红线
cargo test -p zhulong --test qa_l1_redline --offline
# to_json 复核（X-2）
cargo test -p zhulong --test qa_yan_g5_attrs --offline
cargo test -p zl-layout --test qa_m5_a10_to_json --offline
# 机械核对穷尽点（§5.1）
grep -n "matches!(.*display\|match .*display" crates/zl-css/src/style.rs crates/zl-layout/src/lib.rs crates/zl-layout/src/incremental.rs
```

- **计算样式 oracle**：从 HEAD（`ba42ac8`）对 11 页导出 `styles.json` 作只读真值；本轮实现后逐节点逐字段对照，不重新生成、不覆盖真值。

---

## 13. 任务分解（按依赖顺序，T01～T05）

> 分组原则：CSS 层 → 求解器层 → 契约/增量补丁层 → QA 向量 → 守门交付。T02/T03 同触 `lib.rs` 但不同函数区，按序执行避免冲突；T03 可与 T02 的 `grid.rs` 部分并行设计，但合并 `lib.rs` 时以 T02 为先。

### T01 — CSS 层全链路（P0，无依赖）

- **源文件**：`crates/zl-css/src/style.rs`（Display 两变体 + p_display + fmt + 三类型 + 4 字段 + INITIAL + 4 解析函数 + longhands 4 行；`to_json` 零改）、`crates/zl-css/src/lib.rs`（再导出三类型）；`crates/zl-css/src/flex.rs`（`p_gap` 只读复用，零改）。
- **自检点**：`cargo test -p zl-css --offline` 全绿；`style_of("display:grid").display == Display::Grid`、`inline-grid == InlineGrid`；`flow-root`/`list-item`/`table`/`table-cell` 等既有关键字解析结果与 HEAD 逐项相同；`Style::INITIAL` 仍 `const`；4 个新属性 `is_inherited()==false`；8/9 条轨道边界（9 条整条忽略）；`to_json` 两次调用字节相同且仍 38 键；§5 表第 1/2/3/8 项补丁到位。
- **PNG 检查点**：CSS 层改动不触布局/绘制；`cargo test -p zhulong --test render_regression --test qa_l1_table_snapshot --offline` 应已零变化。

### T02 — 网格求解器核心与分派挂接（P0，依赖 T01）

- **源文件**：`crates/zl-layout/src/grid.rs`（新建：`is_grid_container`/`grid_children`/`solve_tracks`/`measure_track_content`/`place_items`/`PlacedItem`）、`crates/zl-layout/src/lib.rs`（`:16-22` 加 `mod grid;`；`children()` `:638`/`:640` 之间插 grid 守卫）。
- **自检点**：`cargo test -p zl-layout --offline` 全绿；§7.2 三分支数值断言（含 ≤0.5px 容差与末轨残差）；§6.2 auto 探测口径与 D-137 一致；§7.3 自动放置 DOM 序/跳过占用/游标不回退；§7.4 `Flow{...None,0.0}`；所有轨道 `is_finite()` 且 ≥0；未声明 grid 的 `LayoutTree::dump()` 与 HEAD 对照一致；grid 守卫排在 flex 之后且 `display:flex` 容器不误命中。
- **PNG 检查点**：11 张 PNG 逐字节零变化；不使用 `UPDATE_SNAPSHOTS=1`。

### T03 — 契约补丁与增量安全门（P0，依赖 T01；与 T02 的 grid.rs 可并行，合并 lib.rs 以 T02 为先）

- **源文件**：`crates/zl-layout/src/lib.rs`（`:420-422` is_block 加 Grid；`:857-867` inline_item 加两臂；`:434` can_reuse 补中文注释、逻辑零改）、`crates/zl-layout/src/incremental.rs`（`:47` 追加 `Grid|InlineGrid`）。
- **自检点**：`cargo test -p zl-layout --offline` 全绿；`can_reuse` 仍仅 Block；§5 表第 4/5/6/7 项与 §5.1 grep 机械核对全部到位；`inline-grid` 作为原子盒与 `inline-block` 同口径；含 grid 文档 `reusable_document` 返回 false。
- **PNG 检查点**：11 页无 grid 节点 ⇒ 安全门判定与 HEAD 相同 ⇒ PNG 零变化；`qa_g2_incremental` / `qa_g3_incremental` 全绿。

### T04 — QA 自造对抗向量（P0，依赖 T01、T02、T03）

- **源文件**：`crates/zl-layout/tests/qa_g6_grid.rs`（新建）、`crates/zhulong/tests/qa_g6_grid_render.rs`（新建）。
- **自检点**：§12.1～§12.3 全部向量逐条落地；向量命名全中文；三类增量逐字节对照；`rgba8()` 逐字节比较并打印首个差异位置；工程师自测单独记录、**不代替 QA 结论**；`qa_yan_g5_attrs.rs` 只按 §14 的 X-1 裁定改那一处（并补验 6 变体、注释注明依 D-149/O-1），X-2 的 38 键断言逐字不动。
- **PNG 检查点**：QA 向量不写任何文件、不生成基线；再次确认快照目录 SHA256 不变。

### T05 — 全量守门与交付（P0，依赖 T04）

- **源文件**：仅运行/核对 `qa_l1_redline.rs`、`render_regression.rs`、`qa_l1_table_snapshot.rs`、`qa_yan_g5_attrs.rs`、`qa_m5_a10_to_json.rs`（全部只读）。
- **自检点**：`cargo test --workspace --offline` ≥2461/0/6；`Cargo.lock` diff 为 0、`source =` 157 行；unsafe 白名单 25/14；核心 crate `forbid(unsafe_code)`；新增文件/注释全中文、无 `TODO` 占位；`git diff --stat` 仅含 §2.1/§2.2 清单 + 主理人裁定的 X-1/X-2（若有）；`ROUTE: NoOne` 由主理人/QA 判定。
- **PNG 检查点**：11 张 PNG 逐字节零变化作为结项硬条件。

### 13.1 任务依赖图（Mermaid）

```mermaid
graph TD
    T01["T01 CSS 层全链路<br/>style.rs / zl-css lib.rs / to_json 零改"] --> T02["T02 网格求解器核心与分派<br/>grid.rs(新) / zl-layout lib.rs 守卫"]
    T01 --> T03["T03 契约补丁与增量安全门<br/>lib.rs 匹配点 / incremental.rs:47"]
    T02 --> T03
    T02 --> T04["T04 QA 自造对抗向量<br/>qa_g6_grid.rs / qa_g6_grid_render.rs"]
    T03 --> T04
    T04 --> T05["T05 全量守门与交付<br/>redline / render_regression / table_snapshot"]
```

---

## 14. 主理人裁定（原遗留项 X-1/X-2 已定稿）与低优先级留痕

> X-1/X-2 已由主理人显式裁定，结论落定、不再待拍板；工程师按本节裁定执行，不得越范围改动。其余 4 项为低优先级留痕，照原文保留。

1. **【X-1，已裁定：批准更正且须加强】`qa_yan_g5_attrs.rs:110-116` 历史断言更正**：该测试 `qa_yan_g5_两属性不继承且未声明等于基线值()` 原断言 `display:grid → Display::Block`、`inline-grid → Display::InlineBlock`，是上一组锁死「grid 不做」的历史断言（注释明写「Display 仍 6 变体零新增」），其前提已被用户 O-1 明确覆盖。
   - **裁定内容**：① 将 `:111` 的期望值由 `Display::Block`/`Display::InlineBlock` 更正为 `Display::Grid`/`Display::InlineGrid`，并同步注释；② **必须加强**——在该断言中补一条验证既有 6 变体（`block` / `inline` / `inline-block` / `flex` / `inline-flex` / `none`）解析结果与 HEAD 逐项一致；③ **测试强度不得下降、测试函数计数不变**；④ 注释必须写明「依 D-149/O-1 更正，非迁就实现」。
   - **边界**：这是本组**唯一允许改**的历史断言，仅此一处；X-2 的键集断言及其余任何既有断言一律不动。工程师不得以此为由放宽容差或删弱其它断言。

2. **【X-2，已裁定：走退路不导出新键】`qa_yan_g5_attrs.rs:130-135` 38 键断言**：PRD 点名的风险文件 `qa_m5_a10_to_json.rs` 实际不做 style 顶层精确键集比较，真正闸门是本测试。主理人已裁定按 C5 预授权退路处理：`Style::to_json` **逐字零改、38 键不变**，不为导出字段删改历史护栏（§9.3 定稿）。`display` 键声明 grid 时自然输出 `Grid`/`InlineGrid` 属既有键新值，可接受。反向选择（导出新键并更正 `:132`）不取。

3. **`grid-column: <起始> / <终止>` 纯线对写法**：P0 只接受「起始 + `span n`」；`1 / 4` 形式归 P1（U-G6-11），解析返回 `None` 整条忽略。若 QA 向量需要覆盖该写法的降级，按「非法值整条忽略」断言即可，不视为缺陷。

4. **`auto` 轨道多探测的性能**：每个 auto 轨道每项最多 2 次 `block()`；大网格可能偏慢。本轮 P0 不做缓存，优化登记 P2；QA 向量规模控制在常见卡片列表量级（≤8×8）。

5. **`is_grid_container` 与标签型 table 的优先级**：`children()` 中 table 按标签识别（`dom.tag()=="table"`）先于 grid 分派。若作者对 `<table>` 写 `display:grid`，仍走 table 分支（既有 D-56 裁定优先）。本文按此冻结，QA 向量避免构造该冲突夹具；若要改变须重开裁定。

6. **语言与范围纪律**：所有新增注释/测试名/文案一律简体中文；其它六批次（缩放/多窗口/滚动条/X11/M9/代理/CLI DOM 回灌）零夹带；本轮不实现代码、不提交 git。
