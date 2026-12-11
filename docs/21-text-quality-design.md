# 烛龙「字体与文本质量」增量架构设计（第三组）

| 项目 | 内容 |
| --- | --- |
| 文档版本 | v1.0（2026-12-11） |
| 作者 | 高见远（架构师） |
| 文档性质 | **增量架构设计**。上位需求真相源：`docs/20-text-quality-prd.md`（318 行 / 12 条 P0 / C1–C9 / 11 问）。本文件**不重写**任何历史文档，只在 §0.1 登记覆盖关系。 |
| 代码基线 | M0–M8 + M6B + 第一组 + 可用性第一批 + 第二组完成；全量 **2330 通过 / 0 失败 / 6 忽略**；`Cargo.lock` 中 `source =` **157 行**；真 `unsafe` 仅 `zl-platform/src/win32.rs`（25 处）与 `schannel.rs`（14 处）；10 页 PNG 基线在 `crates/zhulong/tests/snapshots/`。 |
| 新裁定编号 | **D-91 起**（D-77～D-90 已用）。 |
| 交付范围 | **只做第三组**：① 按字符/按家族的**字体回退链**；② **GPOS 定位最小子集**（PairPos format 1 + MarkToBase format 1）。第四组、代理、M9、X11、内核 1px 接缝、GSUB 全部不夹带。 |
| 语言 | 简体中文（文档、注释、CLI 输出、错误文本一律简体中文）。 |
| 阅读对象 | 主理人、工程师、QA。 |

---

## 0. 覆盖登记、用户裁定与规格优先级

### 0.1 覆盖关系（承接 PRD §1.2 全 14 项，历史原文一律不改写）

> 本设计只**登记**「谁取代了谁」，逐条给出实现层的落点；历史原文由主理人在收尾时按惯例另记指针（D-107）。

| # | 旧文档/代码位置 | 历史原文要点 | 本设计取代/落实为 | 实现落点 |
| --- | --- | --- | --- | --- |
| 1 | `03-progress.md` §现在不能（第 82 行） | 「字体回退链、GPOS 整形」属不能 | 回退链 + GPOS 最小子集移出「不能」；GSUB 与 GPOS 其余 Lookup 仍在 | §2、§4、T01–T04 |
| 2 | `03-progress.md` 第 83 行 | 本机无真实 CFF 中文字体，需真机验证 | 自造夹具做可测部分；真机仍 R31/N21，不冒充 | D-105、§12 |
| 3 | `03-progress.md` 第 286 行 | 第三组可先做可测部分 | 可测部分固定为 PRD §5.1/§5.2 范围表 | §2.3、§8 |
| 4 | `02-architecture.md` §7.1 A04（第 1836 行） | 单字体缺字回 `.notdef` | 单字体语义完全保留；链下先逐字体试，全链失败回链首 `.notdef` | D-92、D-97、§5.2 |
| 5 | `02-architecture.md` §7.1 A05（第 1837 行） | `shape()`（`kern` 格式 0） | `kern` 格式 0 冻结；GPOS PairPos 为独立新增解析路径，二者永不双算 | D-96、D-102、§4.4 |
| 6 | `crates/zl-text/src/shape.rs:3` | 「M1 没有 OpenType 整形器（GPOS/GSUB）」 | GPOS PairPos/MarkToBase 落地；GSUB 连字仍不做 | D-100、实现时追记注释（§3） |
| 7 | `crates/zl-text/src/lib.rs:12` | 能力清单含 `kern` 字距调整 | 能力清单**加法式**扩为含回退链、GPOS 最小子集，旧能力不删 | §3 修改 `lib.rs` |
| 8 | `crates/zl-text/src/font.rs:122` | 家族名只是「按家族名回退」线索 | 家族名升为可按名选字体输入；不自动注入默认路径 | D-91、D-98、§2.3 |
| 9 | `crates/zl-text/src/truetype.rs:355` | `glyph_index('中')==0` 缺字回 `.notdef` | 单字体断言冻结；链场景下由次字体提供真实字形，主字体不变 | D-92、§6 A2/A3 |
| 10 | `02-architecture.md` §3.4/§5.6 | P02/P03 发现与 CFF 解析已落地 | 回退链**复用** `FontLocator`/`family_names`/`load_font_bytes`/CFF 门面作输入，不重造 | D-91、§2.2 |
| 11 | `02-architecture.md` §7.1 M1 偏差裁定 1（第 1844 行） | 不为样式加第三个带样式方法 | 不为 GPOS/回退加带样式方法；五方法签名冻结，新增一律带默认实现或不加 | D-94 |
| 12 | `16-layout-prd.md` §3.3 L1-P04 | 字体回退链/GPOS 属第二至第四组 | 现为第三组执行；第一、二组交付物零改动 | §12 |
| 13 | `18-shell-incremental-prd.md` §3.3 G2-P20 | 第三组/第四组属后两组 | 现轮到第三组；`render(&self)`/`shell_canvas()`/`PaintStats` 冻结，10 页 PNG 零变化 | §12、D-108 |
| 14 | `03-progress.md` 第二组遗留（第 282 行） | 内核 1px 接缝，QA 避开夹具 | 本轮**不修、不碰、不引入新回归** | D-108、§12 |

### 0.2 用户裁定与主理人拍板（最高优先级，不可再问）

| 编号 | 裁定 | 本设计如何执行 |
| --- | --- | --- |
| U-G3-1 | 不用代理、不动 M9，完善内核解析/渲染 | §12 范围锁定，代理/M9 零改动 |
| U-G3-2 | 四组全选但一组一组做 | 本轮只交付第三组 |
| U-G3-3 | 第三组 = 字体回退链 + GPOS 最小子集 + 字距调整；旧 `kern` 冻结 | D-96：GPOS PairPos 增量、旧 kern 冻结不改名 |
| U-G3-4 | 以 2330 为新基线，只增不减；第二组交付物零回退 | D-108、§12 |
| U-G3-5 | 本机无真实 CFF 中文字体，可先做可测部分 | D-105：自造夹具验收，真机 R31/N21 不承诺 |
| **主理人拍板 Q-G3-8** | 默认 `resolve_text_engine` **不装配**回退链，链由调用方显式构造 | D-98：签名与行为冻结；若装配改动基线即判失败 |
| **主理人拍板 Q-G3-10** | GSUB 连字（`liga`）**不纳入本轮**，维持 P2 | D-100：`liga` 属 GSUB 非 GPOS，不重命名充数 |

### 0.3 规格冲突优先级

`用户裁定/主理人拍板 > 冻结签名与类型（C6） > 验收判据（§6 数值、§8 硬边界） > 散文描述`。凡本设计散文与上述冲突，以上层为准。

---

## 1. 代码事实核对（架构师独立复核，均已读源码）

| # | 事实 | 依据（已实读） | 对本轮的意义 |
| --- | --- | --- | --- |
| F1 | `TextEngine: Send + Sync` 五方法：`metrics/advance/draw/draw_styled(默认转draw)/shape(默认default_shape)`；`SharedTextEngine = Arc<dyn TextEngine + Send + Sync>` | `zl-text/src/lib.rs:121-148` | 唯一注入点；五方法签名冻结，链作为新实现接入 |
| F2 | `ShapedGlyph { cluster, ch, glyph: Option<u16>, advance, x_offset, y_offset }`；`glyph: None` 表示点阵 | `shape.rs:11-26` | **字段集合冻结**；GPOS 用既有 `x_offset/y_offset` 承载 |
| F3 | `TrueTypeFont::shape` 恒写 `x_offset=0.0, y_offset=0.0`；kern 调整记在前一字形 `advance` | `truetype.rs:309-325` | GPOS 集成点：kern 后叠加 PairPos/MarkToBase，并写偏移 |
| F4 | `advance` 快路径：`kern` 为空或单字符直接累加，否则 `shaped_width(shape())` | `truetype.rs:292-299` | 有可用 PairPos 时多字符必须走 shape（D-104） |
| F5 | `Cmap::glyph()/lookup()` 对「无映射」与「映射到 gid0」都返回 0；格式 4 查段、格式 12 查组 | `cmap.rs:80-135` | 新增 `pub(crate) contains()` 判别，不改公开行为 |
| F6 | `KernTable::parse` 只认版本 0 格式 0 水平非交叉流；`adjust(left,right)` 多子表相加；坏表当没有 | `shape.rs:60-123`；`truetype.rs:75-76` | 冻结；GPOS 命中时让位、未命中仍可用（D-96） |
| F7 | `family_names()` 读 nameID 1/16、TTC 逐 face、排序去重；`FontLocator::{locate,locate_by_family}` 已实现 | `font.rs:119-145`；`zl-platform/src/font.rs:145-213` | 链顺序由调用方按此结果构造；不改平台签名 |
| F8 | `OTTO` 自动走 CFF、TTC 逐 `from_face`；QA 有自造 CFF/CID-keyed 夹具 | `truetype.rs:79-86`；`tests/cff_otto.rs`；`support/qa_m3_p03_fixture.rs` | 链元素可含 CFF/TTC face（T05/W10） |
| F9 | `Page::load(html, viewport, text: &dyn TextEngine)` 已接受引擎注入 | `zl-engine/src/lib.rs:71-75` | QA 直接 `Page::load(html, vp, &chain)`，无需改 `Page` |
| F10 | `resolve_text_engine(path: Option<&Path>)` 文件名候选→家族名→BitmapFont | `zhulong/src/lib.rs:98-132` | 冻结默认行为（D-98） |
| F11 | `qa_m1.rs` 的 `Minimal` 只实现 `metrics/advance/draw` 即编译通过 | `tests/qa_m1.rs:1213-1243` | 公开接口冻结的硬判据 |
| F12 | fuzz 不变量 `|advance − Σshape.advance| < 1e-3×size` | `qa_m1.rs:1436-1450` | 链与 GPOS 两条新路径都须成立 |
| F13 | 第二组 `GlyphProbe` 逐方法原子计数、避免 `draw_styled` 默认转调双计 | `qa_g2_independent.rs:45-110` | 复用于字形来源验证（D-93） |
| F14 | 10 页 PNG 固定用 `load_font(tiny.ttf)` 单引擎，含 `cjk.html.png` | `render_regression.rs:17-40`；`tests/snapshots/` | 默认不装配链 → 单引擎路径零变化 |
| F15 | `sfnt::read_u16/read_u32` 为 `pub(crate)`，`Sfnt::table(tag)` 可见 | `sfnt.rs:42-53,205` | `gpos.rs` 可复用同款安全读字节工具 |
| F16 | `tiny_font.rs` 生成器不写 GPOS 表；冻结不可改 | `support/tiny_font.rs:84-155` | GPOS 夹具需独立新增生成器（D-105） |

**复核结论**：PRD §1.3 基线事实与源码一致，无需要修正之处；两处易错点已澄清——(a) 链无需改 `Page` 即可端到端（F9）；(b) `has_glyph` 判别必须同时处理 `Some(0)`（TrueType 缺字）与 `None`（点阵无 gid）两种语义（D-92）。

---

## 2. 实现方案（Implementation Approach）

### 2.1 核心难点

| 难点 | 后果 | 本设计对策 |
| --- | --- | --- |
| N1 公开接口冻结下的「字形覆盖查询」 | 加必填 trait 方法或改 `ShapedGlyph` 会破坏 `Minimal` 与外部 struct literal | **run 分段委托模型**（D-103）+ `Cmap::contains` 内部方法（D-92）：trait 零新增、字段零改 |
| N2 回退决策三路径一致性 | `advance/shape/draw` 各写一套 → 量宽与绘制错位 | 共享唯一 `plan()`，三路径都从同一 `Vec<FontRun>` 出发（D-92/D-103） |
| N3 跨字体字距误用 | 把 A 字体的 kern/GPOS 套到 B 字体的 gid 上 → advance 漂移 | run 边界天然不调 kern/GPOS；段内委托字体自身 shape（D-103） |
| N4 GPOS 与 kern 双算 | 值相加 → 假「GPOS 完成」且 advance 错 | 按字形对二选一：GPOS 命中让位 kern（D-96），AV 三值钉死 |
| N5 基线保护 | 默认装配链或改 `tiny.ttf` → 10 页 PNG 变化 | 默认不装配（D-98）；夹具独立新增、Tiny 冻结（D-105）；五阶段 PNG 检查点（§12） |
| N6 坏 GPOS 数据 | 截断/越界 panic 或 NaN | 全程 `Option`/`read_u16` 兜底，坏表当没有（D-95、G3-P08） |

### 2.2 技术选型与架构模式

- **模式**：**装饰器/组合（Composite）**——`FontFallbackChain` 实现了 `TextEngine`，对一组 `SharedTextEngine` 做逐字符分派；对上层（`Page`/`zl-paint`）而言它就是一个普通引擎，透明替换。
- **GPOS 解析**：手写零依赖字节解析（`pub(crate) read_u16/read_u32`），落在**新模块 `src/gpos.rs`**，与 `src/shape.rs`（kern）并列——职责分离，且**不复用、不改名** kern 代码（D-102）。
- **架构分层不变**：`zl-text`（回退链 + GPOS）→ `zl-engine`（`Page` 仅作为注入点，零改签名）→ `zl-platform`（发现层复用，零改签名）→ `zhulong`（默认解析冻结）。
- **不加任何依赖**（C2）：`Cargo.lock` 的 `source =` 157 行零变化。

### 2.3 数据流（落实 PRD §5）

```
[构造期] CSS font-family 计算值列表（作者>UA）
   → 调用方用 FontLocator::locate（文件名候选）→ locate_by_family（家族名扫描）
   → load_font_detailed/load_font_bytes（含 CFF/TTC 门面）→ Vec<SharedTextEngine>
   → FontFallbackChain::new(vec)（上限 8 + Arc 身份去重 + 空链塞 BitmapFont 兜底）
   → Page::load(html, viewport, &chain)     ← 显式注入，默认路径不装配（D-98）

[运行期·唯一决策] chain.plan(text, size) -> Vec<FontRun>
   逐字符：对链中字体按序判别 has_glyph → 第一有字形者；全失败回链首 .notdef
   把「连续同 font_index」的字符合并为一个 FontRun（段内委托、段间字距=0）

[三路径共用 plan]
   shape  = Σ 各 run 的 engine.shape(slice)（cluster 加段起点）
   advance= Σ 各 run 的 engine.advance(slice)（== Σ shape.advance）
   draw   = 逐 run engine.draw_styled(slice, pen, ...)，pen += run 宽度
```

---

## 3. 文件清单（精确相对路径，相对仓库根 `zhulong/`）

> 图例：**[新]** 新增文件；**[改]** 修改文件（只做加法式改动）。`tiny.ttf`、`tiny_font.rs`、`Cargo.lock`、平台层、第一/二组交付物**不在**改动清单内。

| # | 状态 | 路径 | 职责 |
| --- | --- | --- | --- |
| 1 | **[新]** | `crates/zl-text/src/fallback.rs` | `FontFallbackChain`、`FontRunInfo`、`plan()` 唯一决策、字符覆盖判别、链长/去重防护 |
| 2 | **[新]** | `crates/zl-text/src/gpos.rs` | `GposTable` 解析：PairPos fmt1、MarkToBase fmt1、Anchor、坏表优雅降级 |
| 3 | **[改]** | `crates/zl-text/src/lib.rs` | `mod fallback; mod gpos;` + `pub use` 加法式导出；能力清单文档追记（第 12 行）；公开接口零破坏 |
| 4 | **[改]** | `crates/zl-text/src/cmap.rs` | 新增 `pub(crate) fn contains(codepoint:u32)->bool`（段/组覆盖且 gid≠0）；`glyph()/lookup()` 公开行为零改 |
| 5 | **[改]** | `crates/zl-text/src/truetype.rs` | 新增私有 `gpos` 字段、`from_face` 解析、`shape()` 集成 PairPos/MarkToBase、`advance()` 快路径改造；顶部注释加法式追记 |
| 6 | **[改]** | `crates/zl-text/src/shape.rs` | 仅第 3 行注释追记「已有 GPOS 最小子集，GSUB 仍不做」；`KernTable`/`ShapedGlyph`/`default_shape` 零改 |
| 7 | **[新]** | `crates/zl-text/tests/support/g3_fixture.rs` | 工程师自测夹具：`build_cjk()`（中→gid4/步进800）、`build_gpos()`（PairPos−200 + MarkToBase 锚点） |
| 8 | **[新]** | `crates/zl-text/tests/qa_g3_chain.rs` | 工程师自测：单元素等价、A3/A4/A5、链长去重、全 `.notdef`、不变量 fuzz |
| 9 | **[新]** | `crates/zl-text/tests/qa_g3_gpos.rs` | 工程师自测：A6/A7/A8、三值区分、坏 GPOS 变形 fuzz、旧 kern 断言不变 |
| 10 | **[新]** | `crates/zhulong/tests/qa_g3_incremental.rs` | 工程师端到端：`Page::load(html,vp,&chain)` 布局/绘制，默认 `resolve_text_engine` 冻结断言 |
| 11 | **[新]** | `docs/21-text-quality-design.md` | 本设计文档（追记 14 项覆盖关系，不改历史文档） |

**明确零改动（改动即判失败）**：`crates/zhulong/src/lib.rs`、`crates/zl-engine/**`、`crates/zl-paint/**`、`crates/zl-platform/**`、`crates/zl-text/tests/support/tiny_font.rs`、`crates/zl-text/tests/fixtures/tiny.ttf`、`Cargo.lock`、`Cargo.toml`、第一/二组全部测试与快照、`docs/00~20-*.md`。

---

## 4. 数据结构与接口（Data Structures and Interfaces）

### 4.1 冻结契约（零 diff，硬判据）

```rust
// lib.rs —— 五方法签名与默认语义完全不动；不新增任何 trait 方法
pub trait TextEngine: Send + Sync {
    fn metrics(&self, font_size: f32) -> FontMetrics;
    fn advance(&self, text: &str, font_size: f32) -> f32;
    fn draw(&self, sink: &mut dyn PixelSink, text: &str, x: f32, baseline: f32, font_size: f32, color: Color);
    fn draw_styled(&self, /*同 draw*/, style: TextStyle) { self.draw(/*...*/); } // 默认转调不变
    fn shape(&self, text: &str, font_size: f32) -> Vec<ShapedGlyph> { /* default_shape 不变 */ }
}
pub type SharedTextEngine = Arc<dyn TextEngine + Send + Sync>;

// shape.rs —— ShapedGlyph 字段集合冻结（不得新增字段）
pub struct ShapedGlyph {
    pub cluster: usize, pub ch: char, pub glyph: Option<u16>,
    pub advance: f32, pub x_offset: f32, pub y_offset: f32,
}
// cmap.rs —— Cmap::glyph()/lookup() 公开行为冻结
```

**公开接口冻结审查方法（硬判据）**：`crates/zl-text/tests/qa_m1.rs:1213-1243` 的 `Minimal`（只实现 `metrics/advance/draw`）**原样、零改动**编译通过并绿；对 `lib.rs`/`shape.rs`/`cmap.rs` 的公开签名做 `git diff` 审查，除 §3 允许的加法式导出/文档追记外为空。

### 4.2 新增：`FontRunInfo`（字形来源的加法式表达，不改 `ShapedGlyph`）

```rust
/// 链整形时一个「连续同字体」区段，供 QA/诊断读取字形来源。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FontRunInfo {
    /// 选中字体在链中的下标（0 = 链首）。
    pub font_index: usize,
    /// 该段在原文本中的起始字节偏移（char_indices 口径）。
    pub start: usize,
    /// 该段在原文本中的结束字节偏移（不含）。
    pub end: usize,
}
```

### 4.3 新增：`FontFallbackChain`（实现冻结的 `TextEngine`）

```rust
/// 按字符回退的字体链；对上层就是一个普通 TextEngine。
#[derive(Debug)]
pub struct FontFallbackChain {
    /// 引擎列表，构造后不可变，长度 1..=8，保证非空。
    fonts: Vec<SharedTextEngine>,
}

impl FontFallbackChain {
    /// 构造链：截断到 8、按 Arc 身份去重、空链塞 BitmapFont 兜底。
    pub fn new(fonts: Vec<SharedTextEngine>) -> Self;
    /// 唯一决策：把文本切成「连续同字体」的区段。三路径共用。
    fn plan(&self, text: &str, font_size: f32) -> Vec<PlannedRun>;
    /// 加法式只读：暴露每段的字体来源（QA 用，不改 trait/字段）。
    pub fn font_runs(&self, text: &str, font_size: f32) -> Vec<FontRunInfo>;
    /// 链是否只有兜底点阵字体（诊断用，配合中文提示）。
    pub fn is_fallback_only(&self) -> bool;
    /// 链内字体个数（上限 8）。
    pub fn len(&self) -> usize;
}

/// 单个字符的覆盖判别结果（内部）。
enum Coverage { Missing, Present, NoGid } // Some(0) / Some(n>0) / None

/// plan 内部区段（含切片文本，派生自 FontRunInfo）。
struct PlannedRun { info: FontRunInfo, text: String }
```

### 4.4 新增：`GposTable`（独立解析，不复用 `KernTable`）

```rust
/// GPOS 表视图：v1 只收集 PairPos fmt1 与 MarkToBase fmt1。
#[derive(Debug, Clone, Default)]
pub(crate) struct GposTable {
    /// (gid1, gid2) -> XAdvance（字体单位，含符号）；键 = (u32<<16)|u32。
    pairs: std::collections::HashMap<u32, i16>,
    /// base gid -> (x, y) 锚点（字体单位，y 向上）。
    base_anchors: std::collections::HashMap<u16, (i16, i16)>,
    /// mark gid -> (x, y) 锚点。
    mark_anchors: std::collections::HashMap<u16, (i16, i16)>,
}

impl GposTable {
    /// 解析；坏数据一律返回空表（优雅降级），绝不 panic。
    pub(crate) fn parse(table: &[u8]) -> GposTable;           // 注意：不返回 Result
    /// 字形对是否命中 PairPos（命中即让位 kern，永不双算）。
    pub(crate) fn pair(&self, g1: u16, g2: u16) -> Option<i16>;
    pub(crate) fn has_pair(&self) -> bool;
    pub(crate) fn base_anchor(&self, g: u16) -> Option<(i16,i16)>;
    pub(crate) fn mark_anchor(&self, g: u16) -> Option<(i16,i16)>;
}

// TrueTypeFont 新增私有字段（构造期解析，不出现在公开签名）
//   gpos: Option<GposTable>   // None = 无 GPOS 表或坏表
// 新增 pub(crate) 精确判别（供链优化/QA 断言，不改 glyph_index 语义）
impl Cmap { pub(crate) fn contains(&self, codepoint: u32) -> bool; }
impl TrueTypeFont { pub(crate) fn has_glyph(&self, ch: char) -> bool; }
```

### 4.5 类图（Mermaid）

```mermaid
classDiagram
    class TextEngine {
        <<trait · 冻结>>
        +metrics(font_size: f32) FontMetrics
        +advance(text: str, font_size: f32) f32
        +draw(sink, text, x, baseline, font_size, color) void
        +draw_styled(...) void
        +shape(text, font_size) Vec~ShapedGlyph~
    }
    class ShapedGlyph {
        <<struct · 字段冻结>>
        +cluster: usize
        +ch: char
        +glyph: Option~u16~
        +advance: f32
        +x_offset: f32
        +y_offset: f32
    }
    class SharedTextEngine {
        <<type alias>>
        Arc~dyn TextEngine + Send + Sync~
    }
    class FontFallbackChain {
        <<新增·实现 TextEngine>>
        -fonts: Vec~SharedTextEngine~
        +new(fonts: Vec~SharedTextEngine~) FontFallbackChain
        -plan(text, font_size) Vec~PlannedRun~
        +font_runs(text, font_size) Vec~FontRunInfo~
        +is_fallback_only() bool
        +len() usize
    }
    class FontRunInfo {
        <<新增·来源表达>>
        +font_index: usize
        +start: usize
        +end: usize
    }
    class TrueTypeFont {
        <<改·gpos 字段新增>>
        -sfnt: Sfnt
        -cmap: Cmap
        -kern: Option~KernTable~
        -gpos: Option~GposTable~
        -advances: Vec~u16~
        -cff: Option~CffFont~
        +shape(text, font_size) Vec~ShapedGlyph~
        +advance(text, font_size) f32
        +has_glyph(ch) bool
    }
    class Cmap {
        <<改·contains 新增>>
        +glyph(ch) u16
        +lookup(code) u16
        +contains(codepoint) bool
    }
    class KernTable {
        <<冻结>>
        +parse(table) FontResult~KernTable~
        +adjust(left, right) i32
    }
    class GposTable {
        <<新增·独立>>
        -pairs: HashMap
        -base_anchors: HashMap
        -mark_anchors: HashMap
        +parse(table) GposTable
        +pair(g1, g2) Option~i16~
        +has_pair() bool
        +base_anchor(g) Option
        +mark_anchor(g) Option
    }
    class BitmapFont {
        <<冻结·兜底>>
    }
    class FontLocator {
        <<平台·冻结·复用为输入>>
        +locate(candidates) PathBuf
        +locate_by_family(families) PathBuf
    }

    TextEngine <|.. FontFallbackChain : implements
    TextEngine <|.. TrueTypeFont : implements
    TextEngine <|.. BitmapFont : implements
    FontFallbackChain "1..8" o-- "1" SharedTextEngine : holds
    SharedTextEngine ..> TextEngine : dyn
    FontFallbackChain ..> FontRunInfo : emits (font_runs)
    FontFallbackChain ..> ShapedGlyph : shape via runs
    TrueTypeFont *-- Cmap
    TrueTypeFont *-- KernTable
    TrueTypeFont *-- GposTable
    GposTable ..> ShapedGlyph : writes x/y_offset
    FontLocator ..> SharedTextEngine : constructs chain input
```

---

## 5. 程序调用时序（Program Call Flow）

### 5.1 端到端：显式装配链并加载页面（Q-G3-8 冻结默认路径之外的唯一装配方式）

```mermaid
sequenceDiagram
    participant QA as QA/调用方
    participant FL as FontLocator(平台·冻结)
    participant LF as load_font_detailed(zl-text)
    participant FC as FontFallbackChain
    participant P as Page(zl-engine·冻结)
    QA->>FL: locate(candidates) / locate_by_family(families)
    FL-->>QA: Vec<PathBuf>（按优先级）
    loop 每个家族路径
        QA->>LF: load_font_detailed(path)
        LF-->>QA: SharedTextEngine（含 CFF/TTC face）
    end
    QA->>FC: new(vec![tiny, cjk])
    FC->>FC: 截断≤8 + Arc身份去重 + 非空保证
    QA->>P: Page::load(html, viewport, &chain)
    P->>FC: advance(text, size)  [布局量宽]
    FC->>FC: plan(text, size) → Vec<PlannedRun>
    P->>FC: draw_styled(...,&chain)  [绘制]
    FC->>FC: plan(text, size)（同一决策）
    Note over FC: 默认 resolve_text_engine 全程未调用，签名/行为冻结
```

### 5.2 核心决策：`plan()` 逐字符回退（三路径唯一决策点）

```mermaid
sequenceDiagram
    participant C as FontFallbackChain
    participant E1 as 主字体(Tiny)
    participant E2 as 次字体(Tiny-CJK)
    C->>C: 遍历 text.char_indices()
    loop 每个字符 ch
        C->>E1: shape(ch, size) → glyph
        alt glyph == Some(n>0) 或 None
            C->>C: 选 E1，Coverage=Present/NoGid
        else glyph == Some(0)（.notdef 缺字）
            C->>E2: shape(ch, size) → glyph
            alt E2 有字形
                C->>C: 选 E2
            else 全链失败
                C->>C: 回链首 E1 的 .notdef
            end
        end
        C->>C: 连续同 font_index 合并为 PlannedRun
    end
    C-->>C: Vec<PlannedRun>（段间字距天然为0）
```

### 5.3 三路径派生（共用 plan，保证 advance == Σshape.advance）

```mermaid
sequenceDiagram
    participant Caller
    participant FC as FontFallbackChain
    participant F as 段内字体引擎
    Caller->>FC: shape(text, size)
    FC->>FC: plan = [run0, run1, ...]
    loop 每段
        FC->>F: shape(slice, size)
        F-->>FC: Vec~ShapedGlyph~（段内 kern/GPOS 已由字体处理）
        FC->>FC: cluster += run.start；拼接
    end
    FC-->>Caller: 拼接后的 Vec~ShapedGlyph~
    Caller->>FC: advance(text, size)
    FC->>FC: plan → Σ 各段 engine.advance(slice)
    Note over FC: == Σ shape.advance（qa_m1 fuzz 不变量）
    Caller->>FC: draw_styled(sink, text, x, baseline, size, color, style)
    loop 每段
        FC->>F: draw_styled(slice, pen, baseline, ...)
        FC->>FC: pen += 该段宽度
    end
```

### 5.4 GPOS 集成：`TrueTypeFont::shape()`（PairPos 让位 kern + MarkToBase 偏移）

```mermaid
sequenceDiagram
    participant TF as TrueTypeFont.shape
    participant GP as GposTable
    participant KN as KernTable
    TF->>TF: 逐字符查 cmap.glyph → gid, 步进
    alt 有前字形且 gid≠0 且 prev.gid≠0
        TF->>GP: pair(prev.gid, gid)
        alt PairPos 命中 Some(v)
            TF->>TF: prev.advance += v*scale（kern 让位，不双算）
        else 未命中 None
            TF->>KN: adjust(prev.gid, gid)
            KN-->>TF: 旧 kern 值（仍可用）
            TF->>TF: prev.advance += kern*scale
        end
    end
    alt 当前 gid 有 mark 锚点 且 前字形有 base 锚点
        TF->>GP: mark_anchor(gid) / base_anchor(prev.gid)
        TF->>TF: x_offset = base.x − mark.x − prev.advance(字体单位换算前基准)
        TF->>TF: y_offset = base.y − mark.y
    end
    TF->>TF: push ShapedGlyph{gid, advance, x_offset, y_offset}
```

---

## 6. 夹具契约与数值断言（QA 可独立判定，禁止「看起来对」）

### 6.1 冻结夹具 Tiny（零变化，`tests/fixtures/tiny.ttf` 与生成器逐字节一致）

| 断言 | 期望 | 来源 |
| --- | --- | --- |
| A1 `Tiny.advance("AV",1000)` | `1850.0` | `truetype.rs:377` |
| A2 `Tiny.advance("中",1000)` / `glyph_index('中')` | `600.0` / `0` | `truetype.rs:355,380` |
| 冻结 kern `advance("VA"/"AVA"/"AAV"/"A V"/"AVAV")` | `2000/2850/2850/2600/3700` | PRD §1.3 |
| `shape("AV").advance` | `[850,1000]` | `truetype.rs:384` |

### 6.2 回退夹具 Tiny-CJK（`support/g3_fixture.rs::build_cjk()` 生成，QA 另造独立等价夹具）

| 项 | 值 | 用途 |
| --- | --- | --- |
| 家族名 | `Tiny-CJK` | 家族匹配/去重（调用方按名构造链） |
| `中` → gid4，步进 800，独立轮廓 | — | 与主字体 `.notdef`(600/带孔) 区分 |
| 不映射 `A`/`V` | — | 证明 `A` 仍取自主字体 |
| A3 `[Tiny,Tiny-CJK].advance("中",1000)` | `800.0` | 按字符回退真的换字形 |
| A4 `[Tiny,Tiny-CJK].advance("A中",1000)` | `1800.0` | 跨字体边界无字距 |
| A5 `[Tiny,Tiny-CJK].shape("中A").glyph` | `[Some(4),Some(1)]` | 字形来源双字体 |

### 6.3 GPOS 夹具 Tiny-GPOS（`support/g3_fixture.rs::build_gpos()` 生成）

| 项 | 值 | 用途 |
| --- | --- | --- |
| GPOS 头 | 版本 1.0，LookupList 两条 lookup | 解析入口（不读 Script/Feature） |
| PairPos fmt1 `(gid1=A,gid2=V)` XAdvance | `−200`（字体单位） | A6 |
| 同夹具旧 `kern (1,2)` | `−150`（保留） | 三值区分 |
| A6 `Tiny-GPOS.advance("AV",1000)` | `1800.0`（GPOS）≠`1850.0`（kern）≠`1650.0`（双算） | **永不双算硬判据** |
| A7 `Tiny-GPOS.advance("VA",1000)` | `2000.0` | 无对不调整 |
| MarkToBase：base gid1 锚点 `(500,800)`；mark gid8(U+0301) 锚点 `(500,100)`、步进0 | — | A8 |
| A8 `shape("A\u{0301}",1000)` | `glyph=[Some(1),Some(8)]`、`advance=[1000,0]`、`x_offset=−1000.0`、`y_offset=700.0` | 坐标口径 |
| 负例 | 截断 0/8/20/末尾；lookupType→0/5/9；count→0xFFFF；Coverage/Anchor 越界 | 全返回空结果、不 panic、旧行为不变 |

**坐标口径推导（对齐 `truetype.rs:257-259`）**：`x_offset = base_anchor.x − mark_anchor.x − base_advance`（夹具 `500−500−1000=−1000`，mark 原点落在基字起点，相对推进后的 pen 为 −1000）；`y_offset = base_anchor.y − mark_anchor.y`（`800−100=700`）；绘制时 `origin_x = pen + x_offset`、`origin_y = baseline − y_offset`（D-106）。

### 6.4 必须成立的数值断言清单（最小集，与 PRD §6.4 对齐）

| # | 断言 | 期望 |
| --- | --- | --- |
| A1–A8 | 见 §6.1–§6.3 | 逐字段精确 |
| A9 | 任意夹具/链任意文本 | `advance(text) == Σshape.advance`（`1e-3×size`） |
| A10 | 10 页 PNG + 全部冻结测试 | 逐字节一致 / 全绿 |
| A11 | 单元素链 `[tiny]` 的 `metrics/advance/draw/shape` | 与直接 `tiny` 逐方法同值、绘制逐字节同像素 |
| A12 | `[Tiny,Tiny-CJK]` 用 `GlyphProbe` 包住两引擎 | `中` 只在次字体计一次、主字体计 0 |

---

## 7. 关键设计决策（D-91 起，逐条含备选与否决理由）

| 编号 | 决策 | 依据 | 否决的备选 |
| --- | --- | --- | --- |
| **D-91** | 回退链落 `zl-text`，新增 `FontFallbackChain` 实现 `TextEngine`、持 `Vec<SharedTextEngine>`；不改 `Page`/`zl-paint`/平台层公开签名；QA 以 `Page::load(html,vp,&chain)` 端到端 | Q-G3-1；F1/F9 | 在 `Page`/外壳内装配 → 破坏冻结签名、动 PNG 基线 |
| **D-92** | 「无映射」判别：`Cmap::contains`（pub(crate)，查段/组覆盖且 gid≠0）+ 链黑盒判别（`Some(0)`=缺字回退、`Some(n>0)`=有字形、`None`=引擎无 gid 保守接受）；**唯一 `plan()` 决策**，三路径共用；`glyph()/glyph_index()` 公开行为冻结 | Q-G3-2；F5 | 改 `Cmap::glyph()` 返回语义 → 破坏公开契约与单字体断言 |
| **D-93** | 字形来源不改 `ShapedGlyph`；链加法式 `font_runs()→Vec<FontRunInfo>`；QA 用 `GlyphProbe` 计数代理验证来源 | Q-G3-3；F2/F13 | 给 `ShapedGlyph` 加 `font_index` 必填字段 → 外部 struct literal 编译失败（R-G3-3） |
| **D-94** | `TextEngine` 五方法签名/默认语义零 diff，**不新增任何 trait 方法**；`Minimal` 原样编译为硬判据；不为 GPOS/回退加带样式绘制方法 | Q-G3-4；F11；M1 偏差裁定 1 | 加带默认实现的第六方法 → 虽可编译，但违反「最小加法」且无必要（run 模型已足够） |
| **D-95** | GPOS v1 **不读 ScriptList/FeatureList**，直接扫 LookupList 按类型收集（2→PairPos fmt1、4→MarkToBase fmt1），如实披露无脚本/语言选择 | Q-G3-5；PRD §5.2 | 实现完整 Script/Feature 选择 → 超出最小子集，P1 G3-P17 |
| **D-96** | 与旧 `kern` 格式 0 **永不双算**：按字形对，GPOS 命中→用 GPOS 值、kern 让位；未命中→kern 可用；AV 三值 `1800/1850/1650` 钉死；旧 kern 代码不改名 | Q-G3-6；F6；C9 | 两者相加 → 1650 假实现；把 kern 改名 gpos → 假「GPOS 完成」（R-G3-1） |
| **D-97** | 链长上限 **8**、按 Arc 身份去重（`Arc::ptr_eq`，家族名去重由调用方构造期完成）、全 `.notdef` 链有限步回链首、不 panic/NaN；空链塞 `BitmapFont` 兜底并置 `is_fallback_only()` | Q-G3-7；PRD §5.1 | 自引用包装/无限重试 → 死循环；静默空引擎 → 空串 |
| **D-98** | 默认 `resolve_text_engine(None)` 签名与行为**冻结**，**不装配**回退链；链仅由调用方显式构造 | Q-G3-8（**主理人已拍板**）；F10；C8 | 默认自动装配 → 动 10 页 PNG（含 cjk）与 CLI 输出，判失败 |
| **D-99** | PairPos 只做 **format 1**（水平 XAdvance）；format 2 列 P1（G3-P13） | Q-G3-9；PRD §5.2 | 同时做 format 2 → 需 ClassDef，超最小子集 |
| **D-100** | **GSUB 连字不纳入本轮**；`liga` 属 GSUB 非 GPOS，维持 P2（G3-P16），不重命名充数 | Q-G3-10（**主理人已拍板**）；C9 | 把 `liga` 当 GPOS 做/改名 → 范围造假 |
| **D-101** | 五阶段交付顺序（① 冻结+单元素等价；② 回退；③ PairPos+kern 去重；④ MarkToBase；⑤ TTC/CFF+红线），每阶段 PNG 检查点，任一变化立即停并上报，禁 `UPDATE_SNAPSHOTS` 消化 | Q-G3-11；C4 | 一次性大改 → 无法定位回退来源 |
| **D-102** | GPOS 解析落**新模块 `src/gpos.rs`**，与 `shape.rs`（kern）并列；**不复用、不改名** kern 代码 | PRD §5.2/§5.3；F15 | 塞进 `shape.rs` 混写 → 职责混淆、易误判「kern 即 GPOS」 |
| **D-103** | **run 分段委托模型**：链按「连续同字体」分段，段内委托字体自身 `shape/draw_styled`，段间 kern/GPOS=0；天然保证单元素逐字节等价与 `advance==Σshape.advance` | G3-P01③/P05；C6 | 链内自行用全局 gid 算 kern → 跨字体套错字距表 |
| **D-104** | `advance` 快路径改造：仅当「无可用 PairPos 且 kern 为空」或单字符时直接累加；否则走 `shape()`，保证量宽与绘制一致 | G3-P06/§5.3；F4 | 保留旧快路径 → GPOS 夹具 advance 仍 1850，GPOS 不生效 |
| **D-105** | 夹具策略：Tiny 与 `tiny_font.rs` 冻结零变化；工程师自测夹具独立新增 `support/g3_fixture.rs`；QA 另造独立夹具不复用；不承诺真机 CFF 中文（R31/N21 单独排期） | U-G3-5；F16；C9 | 改 Tiny 塞 GPOS → 破坏全部冻结数值与 PNG |
| **D-106** | MarkToBase 坐标：`x_offset = base.x − mark.x − base_advance`、`y_offset = base.y − mark.y`，绘制 `origin_y = baseline − y_offset`；v1 只处理紧邻 base-mark 对（最小子集，披露） | G3-P07；§6.3；F3 | 用 mark 步进当偏移 → 附件画到错位置（R-G3-7） |
| **D-107** | PRD §1.2 全 14 项覆盖关系只在本设计 §0.1 留追记，历史原文未改写 | PRD §10；C9 | 回写 `02-architecture.md`/`03-progress.md` → 违反增量纪律 |
| **D-108** | C1–C9 写进验收（§8）；范围锁定 12 P0；零新增依赖；冻结类型零 diff；第一/二组交付物零改动；平台层零改动 | C1–C9 | 夹带第四组/代理/M9/1px 接缝 → 范围失控 |

---

## 8. PRD §7 十一问——逐条架构决定

> Q-G3-8、Q-G3-10 已由主理人拍板，本设计直接执行并留痕；其余采纳推荐默认值或给出理由。**当前无须用户再拍板的方向性问题**。

| # | 问题 | 架构决定 | 状态 |
| --- | --- | --- | --- |
| Q-G3-1 | 回退链落哪一层 | `zl-text` 新增 `FontFallbackChain` 实现 `TextEngine`、持 `Vec<SharedTextEngine>`；不改 `Page`/`zl-paint`/平台层；QA 用 `Page::load(html,vp,&chain)` | **采纳推荐**（D-91） |
| Q-G3-2 | 「无映射」与「映射到 gid0」如何区分 | `Cmap::contains` 内部判别（段/组覆盖且 gid≠0）+ 链黑盒判别（`Some(0)`→回退、`None`→保守接受）；`Cmap::glyph()` 公开行为冻结；统一走 `plan()` | **采纳推荐并细化**（D-92） |
| Q-G3-3 | 字形来源如何表达 | 不改 `ShapedGlyph` 字段；链加法式 `font_runs()→FontRunInfo`；QA 用 `GlyphProbe` 验证 | **采纳推荐**（D-93） |
| Q-G3-4 | trait 是否加新方法 | **不加**；五方法零 diff；`Minimal` 原样编译为硬判据；不加带样式方法（M1 偏差裁定 1） | **采纳推荐**（D-94） |
| Q-G3-5 | GPOS 是否读 ScriptList/FeatureList | v1 **不读**，扫 LookupList 按类型收集；如实披露无脚本/语言选择 | **采纳推荐**（D-95） |
| Q-G3-6 | GPOS 与旧 kern 冲突 | 按字形对：GPOS 命中让位、未命中 kern 可用、**永不双算**；AV=`1800` | **采纳推荐**（D-96） |
| Q-G3-7 | 链长上限与循环防护 | 上限 8、Arc 身份去重、全 `.notdef` 有限步回链首、不 panic/NaN | **采纳推荐**（D-97） |
| Q-G3-8 | 默认是否自动装配链 | **不装配**，签名/行为冻结；链由调用方显式构造；装配即重审 C4/C8 | **主理人已拍板**（D-98） |
| Q-G3-9 | PairPos 是否做 format 2 | v1 **只做 format 1**，format 2 列 P1（G3-P13） | **采纳推荐**（D-99） |
| Q-G3-10 | GSUB 连字是否纳入 | **不纳入**；`liga` 属 GSUB，维持 P2（G3-P16），不改名充数 | **主理人已拍板**（D-100） |
| Q-G3-11 | 内部交付顺序 | 五阶段顺序 + 每阶段 PNG 检查点，任一变化立即停上报 | **采纳推荐**（D-101） |

### 8.1 需主理人知悉的条件性事项（当前无阻塞，触发时须裁定）

| # | 事项 | 触发条件 |
| --- | --- | --- |
| K1 | 真机 CFF 中文字体覆盖不承诺，R31/N21 单独排期 | 要求 Noto CJK/思源黑体真机验证时 |
| K2 | 外壳/CLI 自动装配多字体链（G3-P18）属后续组 | 用户要求 `--fallback-font` 或默认启用链时，须单独裁定并重审 C4/C8 |
| K3 | ScriptList/FeatureList 语言系统选择（G3-P17）属 P1 | 特定脚本字距错用时 |
| K4 | 性能数字（G3-P22）本轮不设 | 要求回退链量宽提速指标时 |

---

## 9. 硬边界 C1–C9 验收落点

| # | 边界 | 本设计落点 | QA 判定方法 |
| --- | --- | --- | --- |
| C1 | 核心 crate `#![forbid(unsafe_code)]`；unsafe 仅 win32(25)/schannel(14) | 新增 `fallback.rs`/`gpos.rs` 继承 crate 根属性，不写 unsafe | 白名单外 unsafe 0 处、`// SAFETY:` 计数 25/14 不变 |
| C2 | 零新增依赖，`source =` 157 行 | 手写解析、无第三方 crate | `git diff Cargo.lock` 的 `source =` 行零变化 |
| C3 | 全量 2330/0/6 只增不减；冻结类型零 diff | 只加测试不删断言；`TimelineKind`/`StepEvent::LayoutDependency`/`SemanticSnapshot` 不碰 | 全量 `test result:` 求和 ≥2330；冻结文件 diff 空 |
| C4 | 10 页 PNG（含 cjk）逐字节一致 | 默认不装配链（D-98）；Tiny 冻结（D-105）；五检查点（§12） | 未设 `UPDATE_SNAPSHOTS` 跑 `render_regression` 1/1；逐页 SHA256 |
| C5 | Tiny 与生成器逐字节一致；字体回归全绿 | 不改 `tiny.ttf`/`tiny_font.rs`；旧断言逐条保留 | `fixture.rs`/`qa_m1*`/`cff_otto`/`qa_m3_p03_*`/`system_fonts`/`font_api`/`font_render` 全绿 |
| C6 | 五方法/字段/样式/注入点冻结；`Minimal` 原样编译 | D-91/92/93/94；§4.1 硬判据 | 公开接口 diff；`qa_m1.rs` 的 `Minimal` 零改动编译并绿 |
| C7 | 范围锁定 12 P0；不夹带；前两组零改动 | D-108；§3 零改动清单 | 逐条对照 P0；范围外 `git diff` 空 |
| C8 | 简体中文；`resolve_text_engine(None)` 冻结不装配 | D-98；新文件中文注释/诊断 | CLI/输出断言零回退；抽查新增文件 |
| C9 | 不把 kern 改名 GPOS、不宣称 GSUB/真机/性能数字 | D-96/D-100/D-105；§5.2 范围表 | AV 三值夹具；文档措辞审查；QA 自造夹具判定 |

---

## 10. 依赖包（Required Packages）

```
# 零新增第三方依赖（C2）。仅列出本轮直接用到的 workspace 自有 crate 与既有依赖：
zl-text      = workspace 自有（新增 fallback.rs / gpos.rs 模块，无外部依赖）
zl-engine    = workspace 自有（Page 仅作注入点，零改动）
zl-platform  = workspace 自有（FontLocator/family_names 复用，零改动）
zl-geom      = workspace 自有（Color）
std          = HashMap / Arc / Mutex / char_indices 等标准库

# 两枚存量闭包仅维持现状，本任务不引入、不改动：
# wasmi = "=0.32.3"（仅 zl-wasm）；boa_engine = "=0.22.0"（仅 zl-js-boa）
```

---

## 11. 有序任务列表（按依赖顺序；5 阶段 T01–T05 + 12 工作项 W01–W12）

> 结构遵循 PRD Q-G3-11 五阶段顺序；`T` 为阶段任务（对齐项目惯例与 5 任务上限），`W` 为可独立验收的工作项（12 项，落在派单 8–12 项区间）。每项标注：编号 / 任务名 / 对应 P0 / 涉及文件（相对 `zhulong/`）/ 状态 / 依赖 / 优先级 / QA 可判定验收判据 / PNG 检查点。

### T01 — 阶段①：冻结基线、模块骨架与单元素等价（P01/P10/P11）

| 工作项 | 名称 | 对应 P0 | 涉及文件 | 状态 | 依赖 | 优先级 | 验收判据（QA 可判定） |
| --- | --- | --- | --- | --- | --- | --- | --- |
| **W01** | 基线快照与公开接口 diff 基线 | G3-P10/P11 | `docs/21-text-quality-design.md`（本文件）、全量测试基线记录 | 新 | — | P0 | 记录 2330/0/6、10 页 PNG SHA256、`source=`157、unsafe 25/14；`Minimal` 原样编译绿 |
| **W02** | 模块骨架 + 链类型 + 单元素等价 + 防护 | G3-P01/P04/P10 | `src/fallback.rs`[新]、`src/lib.rs`[改]、`tests/qa_g3_chain.rs`[新] | 新/改 | W01 | P0 | `FontFallbackChain` 实现 `TextEngine`；`[tiny]` 五方法与 `tiny` 逐值/逐像素同（A11）；上限8/去重/空链兜底；五方法签名 diff 空，**PNG 检查点 P-1** |

### T02 — 阶段②：按字符回退（P02～P05）

| 工作项 | 名称 | 对应 P0 | 涉及文件 | 状态 | 依赖 | 优先级 | 验收判据 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| **W03** | 内部覆盖判别 + 唯一 `plan()` | G3-P02/P05 | `src/cmap.rs`[改]、`src/fallback.rs`[改]、`tests/qa_g3_chain.rs`[改] | 改 | W02 | P0 | `Cmap::contains` 段/组覆盖且 gid≠0；`glyph()` 公开行为冻结；三路径共用 `plan()`（代码审查 + 计数代理断言）；**PNG 检查点 P-2** |
| **W04** | run 分段 shape/advance/draw + 来源验证 | G3-P05 | `src/fallback.rs`[改]、`tests/qa_g3_chain.rs`[改] | 改 | W03 | P0 | A9 不变量、`A中`=1800（跨字体无字距）、`font_runs()` 来源正确、`GlyphProbe` 双字体计数（A12）、墨量 2% 容差 |
| **W05** | Tiny-CJK 夹具 + 端到端 `Page::load(chain)` | G3-P02/P03/P05 | `tests/support/g3_fixture.rs`[新]、`tests/qa_g3_chain.rs`[改]、`crates/zhulong/tests/qa_g3_incremental.rs`[新] | 新 | W04 | P0 | A3/A4/A5 精确数值；家族顺序互换后 glyph/advance 随之交换；未知家族跳过不 panic；默认 `resolve_text_engine` 冻结断言 |

### T03 — 阶段③：GPOS PairPos + kern 去重（P06/P08）

| 工作项 | 名称 | 对应 P0 | 涉及文件 | 状态 | 依赖 | 优先级 | 验收判据 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| **W06** | `gpos.rs` PairPos fmt1 解析 + 优雅降级 | G3-P06/P08 | `src/gpos.rs`[新]、`src/lib.rs`[改]、`src/truetype.rs`[改] | 新/改 | W02 | P0 | 只收 Type2 fmt1；坏表（截断/越界/count=0xFFFF）返回空表不 panic、旧行为逐字节不变；不读 Script/Feature（披露）；**PNG 检查点 P-3** |
| **W07** | shape 集成 + 永不双算 + 快路径改造 | G3-P06/P08 | `src/truetype.rs`[改]、`tests/qa_g3_gpos.rs`[新]、`tests/support/g3_fixture.rs`[改] | 改/新 | W06 | P0 | A6=`1800`≠`1850`≠`1650`、A7=`2000`；旧 kern 断言（1850 等）逐条不变；单字符不 PairPos；`.notdef` 不参与 |

### T04 — 阶段④：MarkToBase（P07）

| 工作项 | 名称 | 对应 P0 | 涉及文件 | 状态 | 依赖 | 优先级 | 验收判据 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| **W08** | MarkToBase fmt1 + Anchor 解析 | G3-P07 | `src/gpos.rs`[改] | 改 | W06 | P0 | 收 Type4 fmt1 base/mark Coverage 与 Anchor；坏 Anchor/Coverage 越界安全空结果 |
| **W09** | 写 x_offset/y_offset + blit 落点断言 | G3-P07 | `src/truetype.rs`[改]、`tests/qa_g3_gpos.rs`[改]、`tests/support/g3_fixture.rs`[改] | 改 | W08 | P0 | A8 逐字段精确（glyph/advance/x_offset/y_offset）；`Recorder` 断言 blit 落点=`pen+x_offset`、`baseline−y_offset`；`advance==Σshape==1000`；**PNG 检查点 P-4** |

### T05 — 阶段⑤：TTC/CFF 协同与红线全量复核（P09/P12）

| 工作项 | 名称 | 对应 P0 | 涉及文件 | 状态 | 依赖 | 优先级 | 验收判据 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| **W10** | TTC 多 face + CFF 作为链元素协同 | G3-P09 | `tests/qa_g3_chain.rs`[改]（`qa_m3_p03_fixture.rs` 复用为输入，不改）、`src/fallback.rs`[改] | 改/新 | W07,W09 | P0 | 两 face cmap 互补、缺字从另一 face 补；CFF 夹具作链元素 `family_names/glyph_index/advance` 与单独加载同值；混排 `advance==Σshape` |
| **W11** | 红线 C1–C9 全量复核 | G3-P12 | 全量 workspace（只读验证，不改范围外文件） | — | W10 | P0 | 全量 ≥2330/0/6；10 页 PNG 逐字节；`source=`157；unsafe 25/14；冻结类型零 diff；`Minimal` 绿；**PNG 检查点 P-5（全量）** |
| **W12** | QA 独立复验接口与判据封版 | G3-P12 | 本设计 §6 夹具契约 + §8 判据（QA 另造独立夹具，不复用工程师样例） | 新 | W11 | P0 | QA 以自造次字体+自造 GPOS 夹具独立复验 A1–A12；逐条对照 §9；判定 `ROUTE: NoOne` 后结项 |

### 11.1 任务依赖图（Mermaid）

```mermaid
graph TD
    W01[W01 基线快照/接口diff] --> W02[W02 模块骨架+链类型+单元素等价]
    W02 --> W03[W03 覆盖判别+唯一plan]
    W03 --> W04[W04 run分段+来源验证]
    W04 --> W05[W05 Tiny-CJK夹具+端到端]
    W02 --> W06[W06 gpos PairPos解析+降级]
    W06 --> W07[W07 shape集成+永不双算+快路径]
    W06 --> W08[W08 MarkToBase+Anchor]
    W08 --> W09[W09 偏移写入+blit落点]
    W07 --> W10[W10 TTC/CFF协同]
    W09 --> W10
    W10 --> W11[W11 红线C1-C9全量复核]
    W11 --> W12[W12 QA独立复验封版]

    subgraph T1[阶段① 冻结+等价 P-1]
        W01; W02
    end
    subgraph T2[阶段② 回退 P-2]
        W03; W04; W05
    end
    subgraph T3[阶段③ PairPos P-3]
        W06; W07
    end
    subgraph T4[阶段④ MarkToBase P-4]
        W08; W09
    end
    subgraph T5[阶段⑤ 协同+红线 P-5]
        W10; W11; W12
    end
```

---

## 12. 基线保护、PNG 检查点与停止线

### 12.1 五阶段 PNG 检查点（任一变化立即停、上报，禁 `UPDATE_SNAPSHOTS` 消化）

| 检查点 | 阶段 | 判定动作 | 通过条件 |
| --- | --- | --- | --- |
| **P-1** | T01 完成 | 未设 `UPDATE_SNAPSHOTS` 跑 `render_regression` | 1/1 通过、10 页 PNG 逐字节零变化（含 cjk） |
| **P-2** | T02 完成 | 同上 + `qa_m1*` 全绿 | 默认路径未装配链，PNG 零变化；A3/A4/A5 成立 |
| **P-3** | T03 完成 | 同上 + GPOS 单字体夹具以 `Page::load(单引擎)` 渲染 | 默认单引擎渲染零变化；A6/A7 成立 |
| **P-4** | T04 完成 | 同上 | A8 成立；旧 kern 逐字节不变 |
| **P-5** | T05 完成 | 全量 `CARGO_INCREMENTAL=0 cargo test --workspace --offline` | ≥2330/0/6；10 页 PNG 逐字节；`source=`157；unsafe 25/14 |

### 12.2 停止线（触发即停并上报主理人，不静默修复）

1. 任一阶段 PNG 与基线有**一个字节**差异（尤其 `cjk.html.png`）→ 检查是否误装配链或改 Tiny。
2. 全量测试数**下降**或冻结断言被删改 → 回退改动。
3. `Cargo.lock`/`Cargo.toml` 出现差异、unsafe 白名单扩大 → 回退。
4. 任何范围外文件（平台层/第一二组/代理/M9/GSUB）出现 `git diff` → 回退。
5. 若用户后续要求默认装配链 → 属 K2，须单独裁定并重审 C4/C8，不在本轮实现。

---

## 13. 共享知识（Shared Knowledge，跨文件必须遵守）

1. **接口零破坏**：`TextEngine` 五方法签名与默认语义冻结；不新增 trait 方法；`ShapedGlyph` 字段集合冻结；`Cmap::glyph()` 公开行为冻结；`Minimal` 引擎原样编译为硬判据。
2. **单一决策**：回退选择只在 `FontFallbackChain::plan()` 一处发生，`advance/shape/draw/draw_styled` 三路径都从 `plan` 出发，禁止任一路径另写判别。
3. **run 分段**：连续同字体合并为一段；段内委托字体自身 `shape/draw_styled`，段间 kern/GPOS 调整为 0；单元素链等价于直接调用（逐字节）。
4. **GPOS 与 kern**：两份独立数据；按字形对二选一，GPOS 命中让位 kern、未命中 kern 可用、永不双算；旧 kern 代码/断言/生成器零改、不改名。
5. **坐标口径**：`x_offset=base.x−mark.x−base_advance`、`y_offset=base.y−mark.y`；绘制 `origin_x=pen+x_offset`、`origin_y=baseline−y_offset`；字体单位统一乘 `font_size/upem`。
6. **坏数据纪律**：cmap/kern/GPOS 坏表一律当「没有」，字体照常加载；全程 `Option`/安全读字节，不 panic、不 NaN。
7. **数值精度**：几何/步进容差 `|实测−期望| < 1e-3`（字号 1000 夹具）；像素比较以 `Canvas::rgba8()` 为准。
8. **中文纪律**：注释、文档、CLI 输出、错误文本一律简体中文；错误不裸写枚举名。
9. **范围诚实**：只承诺 PairPos fmt1 + MarkToBase fmt1；不承诺 GSUB、真机 CFF 中文、性能数字；GSUB `liga` 不改名充数。
10. **基线纪律**：Tiny 冻结；`tiny.ttf` 与生成器逐字节一致；禁 `UPDATE_SNAPSHOTS` 消化回退。

---

## 14. Anything UNCLEAR（假设与未决，均已给默认值）

| # | 假设/未决 | 采用的默认值与理由 |
| --- | --- | --- |
| U1 | 链元素「同一身份」如何判定 | 用 `Arc::ptr_eq`（胖指针比较）；家族名去重属构造期职责，由调用方按 `family_names` 完成后再传 `Vec`；这样不改 `SharedTextEngine` 类型、不碰平台签名 |
| U2 | 点阵/最小引擎 `glyph=None` 如何参与回退 | 判为 `NoGid`→保守接受（不回退），因为 `None` 表示「无 gid 概念但可绘制」，且 BitmapFont 是兜底；与 `Some(0)`（确定缺字）严格区分 |
| U3 | v1 MarkToBase 的 base-mark 是否必须紧邻 | 默认**只处理紧邻** base-mark 对（夹具即如此）；非紧邻的组合附件属最小子集之外，披露为后续候选 |
| U4 | GPOS PairPos 值的符号方向 | 按 OpenType `XAdvance`：负值收紧字距；夹具 `(1,2)=−200`，`advance("AV")=1800`，与 kern 口径一致 |
| U5 | QA 夹具与工程师夹具关系 | 工程师自测夹具（`g3_fixture.rs`）仅用于开发自测；QA 必须另造数值等价但实现独立的夹具，不复用工程师样例（G3-P12/US-G3-4） |
| U6 | 链在 `advance` 是否重复 `shape` | `advance` 用 `Σ engine.advance(slice)`（走字体快路径），QA 断言其等于 `Σ chain.shape.advance`；两者在 GPOS 改造后一致（D-104） |
| U7 | 真机 CFF 中文覆盖 | 不承诺；本轮所有验收基于自造夹具；R31/N21 单独排期（K1） |

---

> **交付结语**：本设计只增不改——除 §3 列出的 11 个文件外，仓库其余文件（尤其 `Cargo.lock`、`tiny.ttf`、平台层、第一/二组交付物与历史文档）零改动。工程师按 §11 的 12 个工作项实现，每个阶段按 §12 的 PNG 检查点自验；QA 按 §6/§8 用自造夹具独立复验后判定 `ROUTE: NoOne`。
