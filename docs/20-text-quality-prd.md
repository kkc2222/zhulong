# 烛龙「字体与文本质量」增量 PRD（第三组）

| 项目 | 内容 |
| --- | --- |
| 文档版本 | v1.0（2026-12-11） |
| 作者 | 许清楚（产品经理） |
| 文档性质 | **增量 PRD**。上位文档：`docs/00-overview.md`、`docs/01-prd.md`、`docs/02-architecture.md`、`docs/03-progress.md`、`docs/16-layout-prd.md`、`docs/18-shell-incremental-prd.md`。本文件**不重写**任何历史文档，只在第 1.2 节登记覆盖关系。 |
| 项目名（snake_case） | `zhulong_text_quality_group3` |
| 语言 | 简体中文（文档、注释、CLI 输出、错误文本一律简体中文） |
| 编程语言 | **Rust**，沿用现有 workspace 与分层约定；无 GUI/前端技术栈变更，不动平台层。 |
| 阅读对象 | 主理人、架构师（高见远）、工程师、QA |
| 代码基线 | M0–M8 + M6B + 第一组 + 可用性第一批 + 第二组完成；全量测试 **2330 通过 / 0 失败 / 6 忽略**（2026-12-11 运行时实测，见 `03-progress.md` 第 11 行）；30 个自有 crate + 两枚已批准第三方闭包（`wasmi = "=0.32.3"` 仅 `zl-wasm`、`boa_engine = "=0.22.0"` 仅 `zl-js-boa`）；`Cargo.lock` 中 `source =` **157 行**；真 `unsafe` 仅 `zl-platform/src/win32.rs`（25 处 `// SAFETY:`）与 `schannel.rs`（14 处）；10 页 PNG 基线在 `crates/zhulong/tests/snapshots/`。 |
| **本轮新增依赖** | **无**。不得新增第三方依赖，不得改 `Cargo.lock` 的 `source =` 行；两枚存量闭包仅维持现状。 |
| 交付范围 | **只做第三组：字体与文本质量**。两块能力：① **按字符/按家族的字体回退链**；② **GPOS 定位的可用最小子集**（PairPos `kern` + MarkToBase `mark`）。第四组「浏览器实用小功能」、代理、M9、X11、内核 1px 接缝、前两组交付物均不夹带。 |
| 交付节奏 | 用户 2026-12-08 裁定：四组全选，**一组一组做、先做透一组再交付**。第一组（2290）、第二组（2330）均已 QA `ROUTE: NoOne` 结项并推送；本轮只做第三组。 |
| 追溯编号 | 沿用 **P02 / P03 / R31 / N21 / A04 / A05 / M1 偏差裁定 1**；本 PRD 不新造 D 编号，留给架构师在设计中自历史最高 **D-90** 之后编号。 |

### 约定标记

- **必须 / 应当 / 可以**对应验收上的 **强制 / 目标 / 可选**；「可验收判据」只允许 QA 可独立判定的事实（具体字形编号、`advance` 数值、`x_offset/y_offset` 数值、`rgba8()` 逐字节比较、可观测 API 返回值）。**禁止「看起来对」**。
- 规格冲突优先级：**用户裁定 > 冻结签名/类型 > 验收表 > 散文描述**。本轮用户裁定见 1.1。
- 凡引用代码/文档事实处标注来源；**没有实测依据的性能数字一律不写**。
- 历史裁定原文一律保留，本文件只登记「谁取代了谁」，不回写旧文档。
- **「GPOS 整形」在本 PRD 严格限定为第 5.2 节列出的最小子集**；不把既有 `kern` 格式 0 改名成 GPOS 充数（第 5.3 节）。
- 本机**无真实 CFF 中文字体**可用于真机验证；本轮验收一律基于**自造字体夹具**的可测事实，**不承诺真机字体覆盖**（R31 / N21 单独排期）。

---

## 1. 本轮用户裁定与覆盖登记

### 1.1 用户裁定（最高优先级）

| 编号 | 裁定内容 | 效力 |
| --- | --- | --- |
| **U-G3-1** | 用户 2026-12-08 拍板：**不用代理、不动 M9，完善现在内核，尤其渲染和解析**。 | 字体与文本质量作为内核解析/渲染补齐项推进；本轮不涉及代理与 M9。 |
| **U-G3-2** | 四组方向全选，但 **一组一组做，先做透一组再交付**。 | 本轮只交付第三组；第四组不得夹带。 |
| **U-G3-3** | 第三组 = **字体与文本质量**：字体回退链、GPOS 整形、字距调整。 | 「字体回退链」与「GPOS 最小子集」从「现在不能」提升为 P0；**既有 kern 格式 0 冻结保留**，字距调整本轮只做 GPOS PairPos 增量，不重做旧表。 |
| **U-G3-4** | 第一组（2290）与第二组（2330）均已 QA `ROUTE: NoOne` 结项并推送。 | 本轮以 **2330** 为新基线，只增不减；第二组的 `render_incremental` / `PaintStats` / 10 页 PNG 零回退。 |
| **U-G3-5** | 本机无真实 CFF 中文字体；第三组**可先做可测部分**，真机验证单独排期（R31 / N21）。 | 验收以自造字体夹具为准；不承诺 Noto CJK / 思源黑体真机覆盖。 |

### 1.2 覆盖表（只登记覆盖关系，历史原文保留不改写）

| # | 旧文档/代码位置 | 历史原文要点（摘要，非改写） | 本轮取代为 | 依据 |
| --- | --- | --- | --- | --- |
| 1 | `03-progress.md` §现在不能（第 82 行） | 「完整 ES 兼容与 Test262 全量承诺、表格布局、flex reverse / `align-self`、容器内滚动、GPU 合成、**字体回退链、GPOS 整形**」 | **字体回退链**与 **GPOS 最小子集**（PairPos/MarkToBase）移出「不能」；GSUB、GPOS 其余 Lookup 类型仍在「不能」。历史原文保留，结项后由主理人另记指针 | U-G3-3 + G3-P01/P06/P07 |
| 2 | `03-progress.md` 第 83 行 | 「本机无真实 CFF 中文字体，Noto Sans CJK / 思源黑体需国产 OS 真机验证（R31 / N21）」 | 本轮以自造夹具做可测部分；真机验证仍按 R31/N21 单独排期，**不以夹具结果冒充真机覆盖** | U-G3-5 + C9 |
| 3 | `03-progress.md` §下一步建议第 1 条（第 286 行） | 「**第三组：字体与文本质量**：字体回退链、GPOS 整形、字距调整；本机无真实 CFF 中文字体，可先做可测部分，真机验证单独排期（R31/N21）」 | 本轮执行该建议；可测部分固定为第 5.1、5.2 节的范围表 | U-G3-3 + U-G3-5 |
| 4 | `02-architecture.md` §7.1 A04（第 1836 行） | 「cmap 格式 4 / 12 查找；`hmtx` 步进；**缺字回退 `.notdef`**」 | **单字体语义完全保留**；多字体链下先按字符跨字体尝试，全链失败才回主字体 `.notdef`（5.1） | G3-P02 |
| 5 | `02-architecture.md` §7.1 A05（第 1837 行） | 「覆盖 `shape()`（**`kern` 格式 0**）与 `draw_styled()`（合成加粗）」 | `kern` 格式 0 的实现与断言**冻结**；GPOS PairPos 是独立新增解析路径，二者按 5.3 去重，不替换、不双算 | U-G3-3 + G3-P06 |
| 6 | `crates/zl-text/src/shape.rs:3` | 「**M1 没有 OpenType 整形器（GPOS/GSUB）**，所以整形只做两件事：每个字符查一个字形，再按 `kern` 表调整相邻字形的间距」 | GPOS PairPos（`kern` 特性）与 MarkToBase（`mark` 特性）落地；**GSUB 连字替换仍不做**。该注释由架构师在设计中追记，本 PRD 不改源码 | U-G3-3 + G3-P06/P07 |
| 7 | `crates/zl-text/src/lib.rs:12` | 「支持 TTC 集合、简单/复合字形、cmap 4/12、**`kern` 字距调整**与合成加粗」 | 能力清单**加法式**扩为含「字体回退链、GPOS PairPos/MarkToBase 最小子集」；旧能力一条不删 | G3-P01/P06/P07 |
| 8 | `crates/zl-text/src/font.rs:122` | 「家族名只是『**按家族名回退**』这条策略用的线索，读不到只是说明这条线索不可用」 | 家族名从「线索」升为**可按名选字体**的输入；仍限于平台发现/链构造层，**不自动注入默认渲染路径**（Q-G3-8） | G3-P03 |
| 9 | `crates/zl-text/src/truetype.rs:355` | 「`assert_eq!(font.glyph_index('中'), 0, "缺字回退 .notdef")`」 | 单字体断言继续成立（冻结）；链场景下由次字体提供 `中` 的真实字形，主字体不变 | G3-P02/P05 |
| 10 | `02-architecture.md` §3.4 FontLocator（第 643 行）/ §5.6（第 720–721 行） | P02 字体发现（文件名候选 + 家族名回退）、P03 CFF/CID-keyed 解析已落地 | 回退链**复用**既有 `FontLocator` / `family_names` / `load_font_bytes` / CFF 门面作为输入，不重造发现与解析 | G3-P03/P09 |
| 11 | `02-architecture.md` §7.1 M1 偏差裁定 1（第 1844 行） | 「以后新增的文本样式加进 `TextStyle` 的字段，**不再加第三个带样式的方法**」 | 本轮遵守：不为 GPOS/回退新增带样式绘制方法；`TextEngine` 现有五方法签名与语义冻结，新增一律带默认实现 | C6 + G3-P10 |
| 12 | `16-layout-prd.md` §3.3 L1-P04（第 140 行） | 「字体回退链、GPOS 整形、GUI 消费增量 API、浏览器小功能 — 属第二至第四组，本轮不夹带」 | 现为第三组，本轮执行；第一、二组交付物零改动 | U-G3-2 + C7 |
| 13 | `18-shell-incremental-prd.md` §3.3 G2-P20（第 132 行） | 「第三组『字体与文本质量』、第四组『浏览器小功能』 — 属后两组，本轮不夹带」 | 现轮到第三组；`render(&self)` / `shell_canvas()` / `PaintStats` 冻结，10 页 PNG 零变化 | U-G3-4 + C4 |
| 14 | `03-progress.md` 第二组遗留（第 282 行） | 「内核 `Page::set_scroll` 对 `border-bottom` 元素 + 非对齐滚动量存在 1px 接缝；QA 调整夹具避开，不阻断结项」 | 本轮**不修、不碰、不引入新回归**；若需处理由主理人单独裁定 | C7 |

### 1.3 基线事实（决定本轮边界，均可在代码中核实）

| 事实 | 依据 |
| --- | --- |
| `TextEngine: Send + Sync` 公开五方法：`metrics` / `advance` / `draw` / `draw_styled`（默认转调 `draw`）/ `shape`（默认走 `default_shape`）。`SharedTextEngine = Arc<dyn TextEngine + Send + Sync>` 是布局与绘制共用的唯一注入点。 | `crates/zl-text/src/lib.rs:121-148` |
| `ShapedGlyph { cluster, ch, glyph: Option<u16>, advance, x_offset, y_offset }` 已带 `x_offset/y_offset`，但当前 `TrueTypeFont::shape` 恒写 `0.0`；`glyph: None` 表示点阵字体。 | `src/shape.rs:11-26`；`src/truetype.rs:309-325` |
| `kern` 格式 0 已完整实现并冻结：`KernTable::parse` 只认版本 0 的格式 0 水平非交叉流子表，`adjust(left,right)` 多子表相加；缺字/损坏时当没有字距，字体照常加载。 | `src/shape.rs:60-123`；`src/truetype.rs:75-76,315-321` |
| 既有数值断言：`advance("AV",1000)==1850`（A/V 各 1000，kern −150）、`advance("VA",1000)==2000`、`advance("AVA",1000)==2850`、`advance("AAV",1000)==2850`、`advance("A V",1000)==2600`、`advance("AVAV",1000)==3700`、`shape("AV")=[850,1000]`；`advance("中",1000)==600`（`.notdef` 步进）。 | `src/truetype.rs:374-386`；`tests/qa_m1.rs:996-1024` |
| 夹具 `tiny.ttf`：1000 upem、8 字形、家族名 `Tiny`；cmap `A→1, V→2, Ä→3, ■→4, a→5, b→6, d→7`，`中→0`（`.notdef`）；步进 `0:600, 1:1000, 2:1000, 3:1000, 4:500, 5:250, 6:1000, 7:1400`；`kern (1,2)=−150`。生成器零依赖、逐字节拼装，入库夹具与生成器输出一致。 | `tests/support/tiny_font.rs:84-145`；`tests/fixture.rs` |
| 现有一切「缺字」路径的语义都是 `cmap.glyph(ch)==0 → .notdef`；**没有**任何按字符换字体的实现，`advance` / `shape` / `draw` 三者共用同一 `TrueTypeFont`。 | `src/cmap.rs:80-85`；`src/truetype.rs:292-325` |
| `family_names()` 只读 `name` 表 nameID 1/16，TTC 逐 face 收集；`FontLoadError` 三分类；`SystemFontLocator::{locate, locate_by_family}` 已在平台层实现「文件名候选 → 家族名扫描」；`resolve_text_engine` 两者都失败才回 `BitmapFont` 并给出中文原因。 | `src/font.rs:119-145`；`crates/zl-platform/src/font.rs:145-214`；`crates/zhulong/src/lib.rs:98-132` |
| 平台字体发现与 CFF `OTTO` 解析**已完成**（P02/P03）：`OTTO` 自动走 `cff.rs`，TTC 多 face 可逐个 `from_face`；QA 已有自造 CFF/CID-keyed 夹具生成器 `support/qa_m3_p03_fixture.rs`，不依赖真实中文字体。 | `src/truetype.rs:79-86`；`tests/cff_otto.rs`；`tests/qa_m3_p03_impl.rs` |
| 10 页 PNG 基线固定用 `load_font(tiny.ttf)` 单引擎；`render_regression.rs` 的 `PAGES` 为 `index/demo/hello/cjk/m2-margin/m2-position/m2-float/m2-flex/m2-overflow/m2-inline`，含 `cjk.html.png`。 | `crates/zhulong/tests/render_regression.rs:17-40`；`tests/snapshots/` |
| QA 已有可复用的计数/夹具范式：`qa_m1.rs` 的 `Minimal` 引擎（只实现三老方法即可编译）、`Grid`/`Recorder` PixelSink、`replace_glyph`/`replace_cmap` 字节改写；第二组 `GlyphProbe` 逐方法计数代理。 | `tests/qa_m1.rs:1213-1243,131-198`；`crates/zhulong/tests/qa_g2_independent.rs` |
| `advance` 与 `shape` 的一致性已是既有不变量：QA fuzz 对大量文本/字号断言 `|advance − Σshape.advance| < 1e-3×size`。新增任何路径都不得破坏。 | `tests/qa_m1.rs:1440-1450` |
| 冻结类型零 diff：`TimelineKind` 11 变体、三字段 `StepEvent::LayoutDependency`、`SemanticSnapshot` SCHEMA（M7 护栏）。 | `03-progress.md` 第 11 行；`docs/18-shell-incremental-prd.md` C3 |

---

## 2. 产品目标与用户故事

### 2.1 产品目标（3 个，正交）

| # | 目标 | 衡量方式 |
| --- | --- | --- |
| **MG1** | **混合文字缺字能回退到可用字体**：一段文本中某字符在主字体无字形时，按确定优先级在链中换字体，而不是一律画 `.notdef` 方框。 | G3-P02～P05 全通过；自造双字体夹具中 `中` 由次字体提供非零字形、`advance("中",1000)` 由 `600`（`.notdef`）变为夹具约定值（如 `800`），且 `advance == Σshape.advance` 逐例成立。 |
| **MG2** | **GPOS 定位让复杂文字排版更准**：GPOS PairPos 与 MarkToBase 的最小子集能从真实 GPOS 字节读出字距与锚点，写入 `ShapedGlyph` 的 `advance/x_offset/y_offset`，且与既有 `kern` 格式 0 不重复计。 | G3-P06～P08 全通过；`advance("AV",1000)` 在 GPOS 夹具上精确等于约定值（如 `1800`，三值区分：GPOS 值 / 旧 kern 值 / 二者相加），mark 字形 `x_offset/y_offset` 按锚点差精确断言。 |
| **MG3** | **可测、可验、零回退**：QA 用自造字体夹具独立验证两条能力；既有字形/步进/像素与 2330 基线零变化。 | G3-P09～P12 全通过；10 页 PNG 与全部字体回归测试零变化；2330/0/6 只增不减；QA 判定 `ROUTE: NoOne` 后结项。 |

### 2.2 用户故事（5 条）

| # | 角色 | 故事 | 可验收判据 |
| --- | --- | --- | --- |
| **US-G3-1** | 页面使用者 | 作为使用者，我希望中文混排时某个字主字体没有也能从候选字体补上，而不是满屏方框。 | G3-P02/P05；自造夹具 `advance("中",1000)` 与 `shape("A中")` 的 `glyph` 分别取自两字体，`draw` 的 blit 位置/墨量证明来源不同。 |
| **US-G3-2** | 页面作者 | 作为页面作者，我希望 `font-family` 列表的顺序真正决定回退顺序，而不是内核只认一个字体。 | G3-P03；两字体互换声明顺序后同一字符的 `glyph/advance` 随之交换，重复家族名去重、未知家族名跳过。 |
| **US-G3-3** | 页面使用者 | 作为使用者，我希望带附件符号与紧排的文本位置更准（附件落在基字锚点、字距只算一次）。 | G3-P06/P07；mark 字形 `x_offset/y_offset` 按锚点差精确断言；`AV` 只取 GPOS 值不与旧 `kern` 叠加。 |
| **US-G3-4** | QA / 验收者 | 作为 QA，我希望两条能力都能用**自造字体夹具**独立复验（字形编号、advance 数值、png 字节），不依赖本机有没有装中文字体。 | G3-P12；QA 自造次字体与 GPOS 夹具（不复用工程师样例），判定 `ROUTE: NoOne` 后结项。 |
| **US-G3-5** | 维护者 | 作为维护者，我希望 `TextEngine` 既有实现一行不改仍能编译，点阵/最小引擎不受影响，10 页 PNG 与先两组交付物零回退。 | G3-P10/P11；`qa_m1.rs` 的 `Minimal` 引擎原样编译通过；冻结签名零 diff；C1–C9 逐条成立。 |

---

## 3. 需求池（P0 / P1 / P2）

> **P0 = 本轮必做，共 12 条**｜**P1 = 本轮明确不做、登记为后续组候选**｜**P2 = 明确不承诺项**。
> 每条判据只写 QA 可独立判定的事实；数值口径见第 6 节夹具契约。几何/步进容差统一 `|实测 − 期望| < 1e-3`（字号 1000 夹具），像素比较以 `Canvas::rgba8()` 为准。

### 3.1 P0 —— 必做（12 条）

| 编号 | 归属 | 用户可见价值 | 可验收判据（QA 可独立判定） | 追溯 |
| --- | --- | --- | --- | --- |
| **G3-P01** | 字体回退链的加法式落点 | 有链可用，且不破坏任何既有引擎 | ① **加法式新增**一个实现 `TextEngine` 的链类型（推荐 `FontFallbackChain`，持有 `Vec<SharedTextEngine>`），`metrics/advance/draw/draw_styled/shape` 按第 5.1 节逐字符分派；② `TextEngine` 现有五方法签名与语义**冻结**，`BitmapFont`/`TrueTypeFont`/QA 的 `Minimal` 引擎一行不改仍编译通过；③ 单元素链 `[tiny]` 的 `advance/draw/shape/metrics` 与直接调用 `tiny` **逐方法同值、绘制逐字节同像素**（`Grid::ink()` 与 blit 序列一致）；④ 不改 `Page` / `zl-paint` / 平台层任何公开签名。 | U-G3-3；1.3 `TextEngine` 事实；C6 |
| **G3-P02** | 按字符回退触发条件 | 缺字先换字体，不再只有方框 | ① 触发条件为「该字体 `cmap` 对码点**无映射**（`glyph_index==0` 且非字体真实映射）」；链内按序试各字体，取**第一个有真实字形**的字体；② 全链失败时回落到**链首字体**的 `.notdef`（与既有单字体行为一致），禁止画多个 `.notdef`、禁止空串；③ 自造夹具：链 `[Tiny, Tiny-CJK]`，`advance("中",1000)` 等于次字体约定步进（如 `800`）而非 `Tiny` 的 `600`；`shape("中")` 的 `glyph == 次字体约定编号`（如 `Some(4)`）；④ 单字体 `Tiny` 的 `glyph_index('中')==0`、`advance("中",1000)==600` 冻结不变。 | A04；`truetype.rs:355`；6.2 |
| **G3-P03** | 按家族名选择与优先级来源 | `font-family` 顺序真正生效 | ① 链的字体顺序来源固定为：**CSS `font-family` 计算值列表（作者 > UA）→ 平台字体发现（`FontLocator::locate` 文件名候选 → `locate_by_family` 家族名扫描）→ 内置 `BitmapFont` 兜底**；② `family_names()` 匹配大小写/空白不敏感、双向包含（复用 `matches_family` 口径），同名家族去重；③ 自造夹具把两字体名互换声明顺序，同一 `中` 的 `glyph/advance` 随之交换；未知家族名跳过不 panic；④ 链构造失败（一个字体都不可用）时必须返回中文错误或明确回 `BitmapFont`，不得静默产生空引擎。 | `font.rs:122`；`zl-platform/src/font.rs`；5.1 |
| **G3-P04** | 循环与长度防护 | 坏链不死循环、不膨胀 | ① 链长度**上限 8**（超出截断并记中文诊断，不 panic）；② 按字体身份去重（同一 `Arc`/同一家族名+文件路径只留一次）；③ 若次字体对 `中` 也映射为 `.notdef`，必须继续试下一个，全失败回链首 `.notdef`，**不得无限重试**；④ 固定种子自造畸形链（空链、全 `.notdef` 链、8+ 元素链、自引用包装）逐例在有限时间返回确定结果，`catch_unwind` 不 panic。 | 5.1；QA M1 fuzz 范式 |
| **G3-P05** | 多字体合并后的 advance/shape/draw 一致性 | 量宽、布局、绘制三者不漂移 | ① `advance(text)`、`shape(text)`、`draw(text)` 对**每个字符使用同一字体选择结果**；`Σshape.advance == advance(text)` 对所有夹具文本成立（沿用 qa_m1 fuzz 的 `1e-3×size` 容差）；② 字形来源可观测：QA 用两个计数代理引擎（第二组 `GlyphProbe` 范式）包住链内各字体，断言 `中` 只在次字体上计一次 `advance`、主字体上计 0；③ **跨字体相邻字形不做 kern/GPOS 调整**（`A中` 的 `advance == A步进 + 中步进`，夹具约定如 `1800`）；④ 逐字符叠加绘制的墨量与整串绘制在 2% 容差内（同 `qa_m1.rs:1393-1407` 范式）。 | `lib.rs:6-7`；`qa_m1.rs:1440-1450`；G3-P06 |
| **G3-P06** | GPOS PairPos（`kern` 特性）最小实现 | 真 GPOS 字距生效，且不把旧 `kern` 改名 | ① **新增独立解析路径**读 `GPOS` 表的 LookupList，实现 **Lookup Type 2 PairPos format 1**（水平 `XAdvance`；format 2 列 P1）；② 自造 GPOS 夹具：`advance("AV",1000)` 精确为 GPOS 约定值（推荐 `1800` = `1000 + (1000−200)`），**不得**为旧 kern 的 `1850`、也不得为二者相加的 `1650`；`advance("VA",1000)==2000`（无对不调整）；③ 与既有 `kern` 格式 0 的去重规则按 5.3 实现：**同一字形对 GPOS 命中时旧 kern 让位，未命中时旧 kern 仍可用，永不双算**；④ 既有 `kern` 格式 0 的全部断言（`1850/2000/2850/2600/3700`、`[850,1000]`）逐条不变，`kern_table()` 生成器与 `tiny.ttf` 字节不变。 | `shape.rs:3,41-123`；`truetype.rs:374-386`；5.2/5.3 |
| **G3-P07** | GPOS MarkToBase（`mark` 特性）最小实现 | 附件符号按锚点落到基字上 | ① 实现 **Lookup Type 4 MarkToBase format 1**：读 base/mark Coverage 与 Anchor 表，把差值写入 mark 字形的 `x_offset/y_offset`（px，相对当前笔位置与基线）；② 自造夹具（基字 `A` gid1 锚点 `(500,800)`、mark gid8 锚点 `(500,100)`、mark 步进 0）：`shape("A\u{0301}",1000)` 的 `glyph == [Some(1), Some(8)]`、`advance == [1000, 0]`、`x_offset == -1000.0`、`y_offset == 700.0`（口径见 6.3，QA 可换数值但必须逐字段精确断言）；③ `advance("A\u{0301}",1000) == Σshape.advance == 1000`；④ mark 字形单独 `draw` 的 blit 落点与 `pen + x_offset` / `baseline − y_offset` 一致（`Recorder` 位置断言）。 | `shape.rs:11-26`；5.2；6.3 |
| **G3-P08** | GPOS 健壮性与优雅降级 | 坏 GPOS 不拖垮字体加载 | ① 无 `GPOS` 表 / 版本不支持 / LookupList 偏移越界 / Coverage 越界 / 锚点数据截断 → **当作没有 GPOS**，字体照常加载、旧行为逐字节不变；② 固定种子变形夹具（截断到 0..len 的若干点、篡改 offset/lookupType/count 为 0/0xFFFF）全部返回 `Err` 或安全空结果，**绝不 panic**；③ `.notdef` 字形不参与 GPOS 定位；④ 单字符文本不尝试 PairPos（与旧 `advance` 快路径一致），但 mark 仍可单独定位。 | `truetype.rs:75-76,292-299`；`qa_m1.rs` fuzz 范式 |
| **G3-P09** | TTC / CFF 与回退链协同 | 集合字体与 CFF 也能当回退源 | ① 自造两 face TTC（复用 `qa_m1.rs:208-229` 的拼装范式）中两个 face 的 cmap 覆盖不同字符，链按 face 逐个 `from_face` 加入，断言缺字从另一 face 补齐；② QA 已有自造 CFF/CID-keyed 字节夹具可作为一个链元素加载，`family_names()` 能读出家族名，`glyph_index/advance` 与单独加载同值；③ CFF 链元素与 `glyf` 元素混排时 `Σshape.advance == advance` 仍成立；④ 不依赖任何真实系统 CFF 中文字体（本机没有），也不修改 P02/P03 既有测试。 | P02/P03；`cff_otto.rs`；`qa_m3_p03_fixture.rs`；U-G3-5 |
| **G3-P10** | `TextEngine` 公开接口加法式不破坏 | 老实现零改动 | ① 五方法签名与默认实现语义零 diff；任何新增 trait 方法**必须带默认实现**，以 `qa_m1.rs:1213-1243` 的 `Minimal`（只实现 `metrics/advance/draw`）原样编译为硬判据；② `ShapedGlyph` 的**现有字段集合冻结**（不得新增必填字段导致外部 struct literal 编译失败）；若需标记字形来源，用链类型自己的加法式返回值/方法，不改 `ShapedGlyph`；③ `TextStyle` 不为本轮新增字段；④ 公开接口 diff 审查通过，`SharedTextEngine` 注入点（`Kernel::new`、`StyledDocument`、`Document::elevate/ensure_layout`）零改动。 | M1 偏差裁定 1；C6；Q-G3-4 |
| **G3-P11** | 渲染基线与字体回归零变化 | 看到的结果不变 | ① 10 页 PNG（`index/demo/hello/cjk/m2-margin/m2-position/m2-float/m2-flex/m2-overflow/m2-inline`）逐字节一致，未设 `UPDATE_SNAPSHOTS` 时 `render_regression` 1/1 通过，**含 `cjk.html.png`**；② `qa_m1` / `qa_m1_round2` / `cff_otto` / `qa_m3_p03_impl` / `qa_m3_p03_fixture` / `system_fonts` / `font_api` / `font_render` 既有断言逐条绿，不删断言、不改夹具规避；③ `tests/fixtures/tiny.ttf` 与生成器 `tiny_font.rs` 输出逐字节一致且不变；④ 第二组 `qa_g2_incremental`/`qa_g2_independent` 与 `render(&self)`/`shell_canvas()` 逐字节相等断言零回退。 | C4/C5；`render_regression.rs`；U-G3-4 |
| **G3-P12** | 红线守门与独立验收 | 结项时全部硬约束可验证 | ① 全量 `CARGO_INCREMENTAL=0 cargo test --workspace --offline` ≥ **2330 通过 / 0 失败 / 6 忽略**，只增不减；② 第 4 节 C1–C9 逐条成立；③ QA 用**自造次字体 + 自造 GPOS 夹具**（不复用工程师样例）独立复验 G3-P01～P11，判定 `ROUTE: NoOne` 后结项；④ 第 1.2 节 14 项覆盖关系已在架构设计文档留追记，历史原文未改写。 | 第 4 节 / QA 范式 |

### 3.2 P1 —— 本轮不做，登记为后续组候选

| 编号 | 需求 | 判定口径 | 归属 |
| --- | --- | --- | --- |
| **G3-P13** | GP0S PairPos **format 2**（类对类字距） | v1 只做 format 1；format 2 需 ClassDef 解析，夹具可造但超出「最小子集」 | 后续字体组 |
| **G3-P14** | GPOS **SinglePos**（Lookup Type 1：XPlacement/YPlacement/XAdvance/YAdvance） | 可做、可测，但本轮优先 PairPos/MarkToBase；如架构师证明夹具成本更低可申请提 P0 | 后续字体组 |
| **G3-P15** | GPOS **Cursive**（`curs`, Lookup Type 3）附件 | 需入口/出口锚点链与基线接续；本轮不承诺 | 后续字体组 |
| **G3-P16** | **GSUB 连字替换**（`liga`/`ccmp`/`locl`/`rlig` 等） | `liga` 属 **GSUB** 而非 GPOS（5.2）；本轮明确不承诺，除非用户/主理人显式裁定并证明夹具可测 | 后续字体组 |
| **G3-P17** | 脚本 / 语言系统（ScriptList/FeatureList）的按需特性开关 | v1 忽略脚本语言选择，直接按 Lookup 类型收集（5.2）；正确选择属 OpenType Layout 完整工程 | 后续字体组 |
| **G3-P18** | 外壳/CLI 自动装配多字体链（新 `--fallback-font` 或多个 `--font`） | 本轮只交付内核链类型 + QA 端到端 `Page::load(chain)` 验证；默认 `resolve_text_engine` 签名与行为冻结，见 Q-G3-8 | 后续外壳/CLI 组 |

### 3.3 P2 —— 明确不承诺（不在本轮完成判定内）

| 编号 | 不承诺项 | 口径 |
| --- | --- | --- |
| **G3-P19** | GPOS Contextual / Chaining Contextual / Extension / Variation（Lookup Type 7–9）与 MarkToLigature / MarkToMark（Type 5/6） | 无任何实现或验证计划；v1 范围表见 5.2。 |
| **G3-P20** | 真机 CFF 中文字体覆盖（Noto Sans CJK / 思源黑体 / 国产 OS） | 本机无字体、R31/N21 未排期；本轮不承诺真机结果，只承诺自造夹具事实。 |
| **G3-P21** | 代理接线、M9 云端、第四组小功能、X11、内核 1px 接缝 | 用户 U-G3-1/U-G3-2 及覆盖表第 14 项明确不做。 |
| **G3-P22** | 性能阈值（如「回退链量宽提速 xx%」） | 无实测依据不写；本轮不设任何性能数字。 |
| **G3-P23** | 可变字体（`fvar/gvar`）、合成斜体、完整 HarfBuzz 级整形 | 无任何实现或验证计划。 |

---

## 4. 硬性边界（不可协商，全部写进验收）

| # | 边界 | 验收方式 |
| --- | --- | --- |
| **C1** | 核心 crate 全部 `#![forbid(unsafe_code)]`；真 `unsafe` 仍**只**在 `zl-platform/src/win32.rs`（25 处）与 `schannel.rs`（14 处），白名单不扩大、不新增文件。 | 静态检查白名单外 unsafe 0 处 + `// SAFETY:` 计数可解释；新增/修改 crate 根部属性审查。 |
| **C2** | **零新增依赖**：不得新增第三方依赖，不碰 `Cargo.lock` 的 `source =` 行（157 行）；两枚存量闭包仅维持现状。 | `git diff Cargo.lock` 中 `source =` 行零变化；`cargo tree` 包名集合与基线一致；CI `check-deps` 通过。 |
| **C3** | 全量测试 **2330 通过 / 0 失败 / 6 忽略**（2026-12-11 实测），只增不减；冻结类型零 diff：`TimelineKind` 11 变体、三字段 `StepEvent::LayoutDependency`、`SemanticSnapshot` SCHEMA。 | `CARGO_INCREMENTAL=0 cargo test --workspace --offline` 对全部 `test result:` 行求和；冻结文件 diff 审查。 |
| **C4** | 10 页 PNG 回归基线（`index/demo/hello/cjk/m2-margin/m2-position/m2-float/m2-flex/m2-overflow/m2-inline`）**逐字节一致**，含 `cjk.html.png`；未设 `UPDATE_SNAPSHOTS` 时 `render_regression` 1/1 通过，**不得静默改基线**。 | 未设 `UPDATE_SNAPSHOTS` 跑 `render_regression`，逐页 SHA256 比较；任一字节变化判失败。 |
| **C5** | **字体回归快照零变化**：`tiny.ttf` 与生成器输出逐字节一致；`qa_m1` / `qa_m1_round2` / `cff_otto` / `qa_m3_p03_*` / `system_fonts` / `font_api` / `font_render` 既有断言逐条绿；不删断言、不改夹具规避。 | 全量测试逐条通过；`tests/fixtures/tiny.ttf` SHA256 与基线一致；QA 自造负例确认断言未被放宽。 |
| **C6** | `TextEngine` 五方法签名/语义、`ShapedGlyph` 字段集合、`TextStyle` 字段、`SharedTextEngine` 注入点全部冻结；新增一律**加法式**（trait 新方法须带默认实现）；`qa_m1.rs` 的 `Minimal` 引擎原样编译。 | 公开接口 diff 审查；`Minimal` 测试零改动编译通过并绿。 |
| **C7** | 交付范围锁定 3.1 节 **12 条 P0**；不夹带代理、M9、第四组、X11、内核 1px 接缝、第一/二组交付物改动、GSUB、GPOS 范围外表（5.2）。 | 逐条对照 P0；范围外变更须主理人新裁定。 |
| **C8** | 所有注释、文档、CLI 输出与错误文本用**简体中文**；错误文本不裸写枚举名；默认 `resolve_text_engine(None)` 的签名与行为冻结，**不自动注入多字体链**（Q-G3-8）。 | 新增文件抽查；`font_render` / `font_api` 输出断言零回退；CLI 输出对照用例零回退。 |
| **C9** | **范围诚实是验收项**：不得把 `kern` 格式 0 改名成 GPOS 充数；不得宣称 GSUB 连字替换、真机 CFF 中文覆盖或任何性能数字；验收只能用自造字体夹具的可测事实。 | 架构设计逐条对齐 5.1/5.2 范围表；QA 以自造夹具判定；文档措辞审查。 |

---

## 5. 范围选型（诚实口径，先定再开工）

### 5.1 字体回退链：触发条件、优先级、兜底

| 项 | v1 选型 | 判据 / 说明 |
| --- | --- | --- |
| **触发条件（缺字形）** | 该字体的 `cmap` 对码点无映射（`glyph_index==0` 且非字体真实映射到 0）→ 试链中下一个字体 | G3-P02；注意 `cmap.glyph()` 当前把「无映射」与「映射到 gid 0」都返回 0，架构师需给出可判别的内部查询口径，但不许改 `cmap` 公开行为 |
| **触发条件（缺家族）** | CSS `font-family` 列表中的家族名在平台发现中找不到 → 跳过该家族，试下一个 | G3-P03；属链**构造期**决策，与逐字符回退是两个阶段 |
| **优先级来源** | ① CSS `font-family` 计算值（作者 > UA/inherited）② 平台字体发现：`FontLocator::locate` 文件名候选 → `locate_by_family` 家族名扫描 ③ 内置 `BitmapFont` | G3-P03；不得凭文件系统遍历顺序决定优先级 |
| **兜底顺序** | 链中所有字体都缺字 → 回**链首字体**的 `.notdef`（保持既有「单字体缺字画 .notdef」语义）；没有任何可用字体 → `BitmapFont` 并给中文说明 | G3-P02 ②、G3-P03 ④ |
| **kerning/GPOS 跨字体** | **只对同字体相邻字形生效**；跨字体边界（含 `.notdef`）调整量为 0 | G3-P05 ③；防止把 A 字体的字距表套到 B 字体字形编号上 |
| **链长与去重** | 上限 8；按字体身份（Arc 指针 / 家族名+路径）去重；全 `.notdef` 链有限步返回 | G3-P04 |
| **是否自动装配到默认路径** | **否**（本轮）；默认 `resolve_text_engine(None)` 行为冻结，链由调用方显式构造（QA 用 `Page::load(html, viewport, &chain)` 做端到端验证） | C8、Q-G3-8、P1 G3-P18 |

### 5.2 GPOS v1 表/特性矩阵（明确承诺哪些）

> **纠偏**：`liga`（Standard Ligatures）属 **GSUB** 特性，不是 GPOS。用户/派单提到的 `kern/mark/curs/liga` 中，本轮只承诺 GPOS 的 `kern` 与 `mark` 最小子集；`liga` 归 G3-P16 明确不承诺。

| GPOS Lookup 类型 | 常见特性 | v1 结论 | 判据 |
| --- | --- | --- | --- |
| **Type 2 PairPos format 1** | `kern` | **P0 承诺**（水平 XAdvance） | G3-P06；自造字节夹具，精确 advance 数值 |
| **Type 4 MarkToBase format 1** | `mark` | **P0 承诺**（base/mark 单锚点） | G3-P07；精确 `x_offset/y_offset` 数值 |
| Type 2 PairPos format 2 | `kern` | P1（类对类，需 ClassDef） | G3-P13 |
| Type 1 SinglePos | 各类单字定位 | P1 | G3-P14 |
| Type 3 Cursive | `curs` | P1 | G3-P15 |
| Type 5/6 MarkToLigature / MarkToMark | `mark`/`mkmk` | P2 不承诺 | G3-P19 |
| Type 7/8 Contextual / Chaining | `c2pc` 等 | P2 不承诺 | G3-P19 |
| Type 9 Extension / GPOS Variation | — | P2 不承诺 | G3-P19 |
| ScriptList / FeatureList 语言系统选择 | 全部 | v1 **忽略**：直接扫 LookupList 按类型收集 | G3-P17；须在文档中如实披露 |
| **GSUB 全部**（含 `liga`/`ccmp`/`locl`/`rlig`） | — | **P2 明确不承诺** | G3-P16/C9 |

### 5.3 与既有 `kern` 格式 0 的关系（不重命名、不双算）

| 规则 | 口径 |
| --- | --- |
| 独立性 | `kern` 格式 0 表（旧式 Apple/Microsoft 布局）与 `GPOS` 表是**两份不同的数据**；旧实现与断言冻结，GPOS 是新增解析路径。 |
| 优先级 | 同一字形对：**GPOS PairPos 命中 → 用 GPOS 值，旧 `kern` 让位**；GPOS 未命中 → 旧 `kern` 仍可用。 |
| 禁止 | 禁止把两者值相加（会双倍字距）；禁止把旧 `kern` 解析代码改名为 `gpos` 或标记为「GPOS 已完成」。 |
| 快路径 | 旧 `advance()` 在「kern 为空或单字符」时跳过 `shape()`；新增 GPOS 后，若 GPOS 有可用 PairPos，多字符文本必须走 `shape()`，否则 advance 与 draw 不一致。 |
| 可测三值区分 | GPOS 夹具 `AV`：GPOS 值 `1800` / 旧 kern 值 `1850` / 二者相加 `1650`——断言必须精确等于 `1800`，证明既没退化也没双算。 |

---

## 6. 夹具契约与可测性（禁止「看起来对」）

> 以下数值为**推荐夹具口径**；QA 可自造等价夹具并更换数值，但必须在测试中**逐字形、逐字段断言具体数值**，且能区分「旧行为 / 新行为 / 错误实现」三种结果。

### 6.1 冻结夹具 Tiny（不得修改）

| 字符 | 字形 gid | 步进@1000 | 轮廓 |
| --- | --- | --- | --- |
| `.notdef` | 0 | 600 | 带孔方框 |
| `A` | 1 | 1000 | 顶部二次曲线 |
| `V` | 2 | 1000 | 6 点简单字形 |
| `Ä` | 3 | 1000 | 复合：A + 两个 ■ |
| `■` | 4 | 500 | 实心 400×400 |
| `a` | 5 | 250 | ■ 缩放 0.5 |
| `b` | 6 | 1000 | 两层嵌套复合 |
| `d` | 7 | 1400 | V + 点匹配 ■ |
| `中` | 0（无映射） | 600 | `.notdef` |
| 度量 | ascent 1200 / descent 300 / lineGap 50 | — | `metrics(10.0).normal_line_height()==15.5` |
| kern | `(1,2) = −150` | — | `advance("AV",1000)==1850` |

### 6.2 QA 自造次字体 Tiny-CJK（按字符回退夹具）

| 项 | 推荐值 | 判据用途 |
| --- | --- | --- |
| 家族名 | `Tiny-CJK`（`name` 表 nameID 1，UTF-16BE） | 家族名匹配与去重 |
| `中` 映射 | gid 4（独立轮廓，如 200×200 实心方块） | 与主字体 `.notdef`（带孔 600 步进）和 Tiny `■`（500 步进）均可区分 |
| `中` 步进 | 800 | `advance("中",1000)==800`（主字体为 600）→ 三值区分 |
| 覆盖缺口 | 不映射 `A`/`V` | 证明 `A` 仍取自主字体，`中` 取自次字体 |
| 断言串 | `advance("A中",1000)==1800`（1000+800，跨字体无字距）；`shape("A中").glyph==[Some(1),Some(4)]`；`shape("中A").cluster==[0,3]` | G3-P02/P05 |

### 6.3 QA 自造 GPOS 夹具 Tiny-GPOS（定位夹具）

| 项 | 推荐值 | 判据用途 |
| --- | --- | --- |
| GPOS 头 | 版本 1.0，ScriptList/FeatureList 偏移合法，LookupList 含两条 lookup | 解析入口 |
| PairPos lookup | Type 2 format 1，`(gid1=A, gid2=V)` 的 XAdvance = −200（字体单位） | `advance("AV",1000)==1800`；与旧 kern −150、双算 −300 三值区分 |
| MarkToBase lookup | Type 4 format 1：base gid1 锚点 `(500,800)`；mark gid8（U+0301）锚点 `(500,100)`；gid8 步进 0、100×100 实心轮廓 | `shape("A\u{0301}",1000)`：`glyph=[Some(1),Some(8)]`、`advance=[1000,0]`、`x_offset=−1000.0`、`y_offset=700.0` |
| 坐标口径 | `x_offset` 相对当前笔位置（A 之后 pen=1000，mark 原点=0，故 −1000）；`y_offset` 相对基线向上为正（800−100=700），绘制时 `origin_y=baseline−y_offset` | 与 `truetype.rs:257-259` 现有 `render` 口径一致 |
| 负例 | GPOS 表截断 0/8/20/末尾、lookupType 改为 0/5/9、count 改 0xFFFF、Coverage 越界、Anchor 偏移越界 | 全部返回 Err 或安全空结果，不 panic，旧行为不变 |

### 6.4 必须成立的数值断言清单（最小集）

| # | 断言 | 期望 |
| --- | --- | --- |
| A1 | `Tiny.advance("AV",1000)`（冻结） | `1850.0` |
| A2 | `Tiny.advance("中",1000)`（冻结） | `600.0` |
| A3 | `[Tiny,Tiny-CJK].advance("中",1000)` | `800.0` |
| A4 | `[Tiny,Tiny-CJK].advance("A中",1000)` | `1800.0` |
| A5 | `[Tiny,Tiny-CJK].shape("中A").glyph` | `[Some(4), Some(1)]` |
| A6 | `Tiny-GPOS.advance("AV",1000)` | `1800.0` |
| A7 | `Tiny-GPOS.advance("VA",1000)` | `2000.0` |
| A8 | `Tiny-GPOS.shape("A\u{0301}",1000)` 的 `x_offset/y_offset` | `−1000.0 / 700.0` |
| A9 | 任意夹具任意文本 | `advance(text) == Σshape.advance`（`1e-3×size`） |
| A10 | 10 页 PNG + 全部冻结测试 | 逐字节一致 / 全绿 |

---

## 7. 待确认问题（仍需架构师 / 用户拍板）

> 每条给出**推荐默认值**；只在用户未否决时作为推进依据，被否决则按用户裁定改。

| # | 问题 | 推荐默认值 | 影响面 |
| --- | --- | --- | --- |
| **Q-G3-1** | 回退链落哪一层？ | `zl-text` 新增 `FontFallbackChain` 实现 `TextEngine`，持有 `Vec<SharedTextEngine>`；不改 `Page`/`zl-paint`/平台层。QA 以 `Page::load(html, viewport, &chain)` 做端到端。 | G3-P01/P05/C6 |
| **Q-G3-2** | 「无映射」与「映射到 gid 0」如何区分？ | 内部新增**不公开**的 `has_glyph(codepoint)` 查询（查 cmap 段/组是否覆盖且结果非 0）；`Cmap::glyph()` 公开行为冻结；区分不了时保守按「缺字」试下一字体。 | G3-P02/C6 |
| **Q-G3-3** | 字形来源如何在 `shape` 结果中表达？ | **不改 `ShapedGlyph` 字段集合**（加字段会破坏外部 struct literal）；链类型另给加法式方法返回带 `font_index` 的新类型，或由 QA 计数代理验证来源。 | G3-P05/P10/C6 |
| **Q-G3-4** | trait 是否加新方法？ | **不加**。若确需，必须带默认实现且以 `Minimal` 引擎原样编译为硬判据；不为 GPOS/回退新增带样式绘制方法（M1 偏差裁定 1）。 | G3-P10/C6 |
| **Q-G3-5** | GPOS 特性选择要不要读 ScriptList/FeatureList？ | v1 **不读**，直接扫 LookupList 按类型收集 PairPos/MarkToBase；在文档中如实披露「无脚本/语言系统选择」。 | G3-P06/P07/P1-G3-P17 |
| **Q-G3-6** | GPOS 与旧 kern 冲突怎么算？ | 按字形对：**GPOS 命中则旧 kern 让位，未命中旧 kern 仍可用，永不双算**（5.3）；`AV` 夹具精确 `1800`。 | G3-P06/C9 |
| **Q-G3-7** | 链长上限与循环防护取多少？ | 上限 **8**，按字体身份去重，全 `.notdef` 链有限步回链首 `.notdef`；不 panic。 | G3-P04 |
| **Q-G3-8** | 默认 `resolve_text_engine` 是否自动装配多字体链？ | **不装配**（冻结默认行为、保护 10 页 PNG 与 CLI 输出）；链由调用方显式构造。若用户要求默认启用，须单独裁定并重审 C4/C8。 | G3-P01/P11/P1-G3-P18/C8 |
| **Q-G3-9** | PairPos 是否同时做 format 2？ | v1 **只做 format 1**；format 2 列 P1。理由：最小子集 + 夹具可测优先。 | G3-P06/P1-G3-P13 |
| **Q-G3-10** | GSUB 连字替换是否纳入本轮？ | **不纳入**（`liga` 属 GSUB）；除非用户显式裁定且 QA 证明自造夹具可测，否则维持 P2。 | G3-P16/C9 |
| **Q-G3-11** | 内部交付顺序？ | ① 冻结基线与链类型/单元素等价（P01/P10/P11）；② 按字符回退（P02～P05）；③ GPOS PairPos 与 kern 去重（P06/P08）；④ MarkToBase（P07）；⑤ TTC/CFF 协同与红线全量复核（P09/P12）。任一阶段出现 PNG/像素回退立即停、上报，不静默改基线。 | 全部 P0 |

---

## 8. 风险登记

| # | 风险 | 影响 | 处置 | 是否否定范围 |
| --- | --- | --- | --- | --- |
| R-G3-1 | 把旧 `kern` 格式 0 改名为 GPOS 充数 | 假「GPOS 完成」 | 5.3 三值区分断言 `1800/1850/1650`；C9 文档措辞审查 | 否 |
| R-G3-2 | 多字体跨边界套用字距表导致 advance 漂移 | 量宽与绘制错位 | G3-P05 ③ 跨字体调整为 0；A4 精确 1800 | 否 |
| R-G3-3 | `ShapedGlyph` 加必填字段破坏外部 struct literal | 大面积编译失败 | Q-G3-3：字段集合冻结，用链式加法式返回值 | 否 |
| R-G3-4 | 自动注入默认字体路径导致 10 页 PNG（含 cjk）变化 | 静默改基线 | Q-G3-8 默认不装配；C4 逐页 SHA256 | 否 |
| R-G3-5 | 假「按字符回退」：其实只换家族不换字形 | 中文仍是方框 | A3/A5 字形编号与 advance 双断言 + 计数代理来源验证 | 否 |
| R-G3-6 | GPOS 解析 panic（截断/越界/Coverage 坏） | 进程崩溃 | G3-P08 变形夹具 + `catch_unwind`，坏数据当没有 GPOS | 否 |
| R-G3-7 | mark 的 `x_offset/y_offset` 口径与 `render` 不一致 | 附件画到错位置，量宽却对 | G3-P07 ④ 用 `Recorder` 断言 blit 落点 = `pen+x_offset`、`baseline−y_offset` | 否 |
| R-G3-8 | 误以为夹具证明真机 CFF 中文可用 | 对外虚假承诺 | C9/U-G3-5：只承诺夹具事实；R31/N21 单独排期 | 否 |
| R-G3-9 | 无 ScriptList/FeatureList 选择，特定脚本字体字距错用 | 少数语言排版不准 | 5.2 如实披露；P1 G3-P17 后续处理 | 否 |
| R-G3-10 | 性能退化（链逐字符分派）无人量化 | 排期误判 | 本轮不设数字（C9/G3-P22）；仅保证正确性与可测性 | 否 |

---

## 9. 完成判定（第三组结项条件）

1. 3.1 节 **12 条 P0** 验收判据逐条通过；P1（6 条）/P2（5 条）明确登记为后续或不承诺。
2. 第 4 节 **C1–C9 九条硬边界**全部成立。
3. 全量 `cargo test --workspace --offline` ≥ **2330 通过 / 0 失败 / 6 忽略**；冻结类型零 diff；10 页 PNG（含 `cjk.html.png`）逐字节一致。
4. 第 1.2 节 **14 项覆盖关系**已在架构设计文档中留追记；历史文档原文未改写。
5. QA 用**自造次字体 + 自造 GPOS 夹具**（不复用工程师样例）独立复验两条能力，以字形编号、advance 数值、`x_offset/y_offset`、png 字节判定 `ROUTE: NoOne` 后结项。
6. 第 7 节 **11 项待确认问题**均有默认值记录，被推翻的项有用户/主理人裁定留痕。
7. 交付物只有第三组；代理、M9、第四组、X11、内核 1px 接缝、GSUB、GPOS 范围外表、第一/二组交付物零改动。

---

## 10. 给架构师的移交清单

1. **信任既有能力，不重造**：`TextEngine` 五方法契约、`kern` 格式 0、`cmap` 4/12、CFF/P02 门面、`family_names`/`FontLocator`、QA M1 的 `Minimal`/`Grid`/字节改写范式、第二组 `GlyphProbe`——本轮是**补齐增量**，不是重写文本引擎。
2. **三处口径先定再开工**：① 回退链落点与「无映射」判别（Q-G3-1/Q-G3-2）；② `ShapedGlyph` 字段冻结、字形来源表达（Q-G3-3）；③ GPOS 与旧 kern 的去重及坐标口径（Q-G3-6、6.3）。
3. **诚实口径是验收项**：不把 `kern` 格式 0 改名成 GPOS、不承诺 GSUB 连字、不承诺真机 CFF 中文覆盖、不设性能数字；`liga` 属 GSUB 已在 5.2 纠偏。
4. **加法式接口纪律**：trait 新方法必须带默认实现，`Minimal` 引擎原样编译；`ShapedGlyph` 字段集合冻结；默认 `resolve_text_engine` 不自动装配链。
5. **基线纪律**：10 页 PNG（含 cjk）+ `tiny.ttf` + 全部字体回归零变化为默认目标；任何变化必须显式裁定 + 更新策略，不得静默。
6. **本 PRD 不修改任何代码或其他文档**；覆盖关系只在此登记，历史原文由主理人在收尾时按惯例另记指针。
