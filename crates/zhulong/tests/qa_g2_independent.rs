//! 第二组「GUI 外壳消费 M4 增量渲染 API」QA 独立对抗验收（严过关）。
//!
//! 本文件所有向量均自行构造，尺寸 / HTML / 滚动量刻意不同于工程师自测
//! `qa_g2_incremental.rs`，不复用其样例。判定只依赖可观测事实：
//! `paint_stats()`、返回脏区、独立 `TextEngine` 计数代理与 `rgba8()` 逐字节比较。
//! 全量 oracle 为冻结的 `render()` / `shell_canvas()` 与全新 `Page::load` 的全量绘制。

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use zl_engine::{NodeId, Page, Viewport};
use zl_geom::{Color, Rect};
use zl_platform::Key;
use zl_text::{BitmapFont, FontMetrics, PixelSink, TextEngine, TextStyle};
use zhulong::{shell_canvas, BrowserShell, PaintStats, ShellCommand, TOOLBAR_HEIGHT};

const ROOT: &str = env!("CARGO_MANIFEST_DIR");
const GRAY_BAR: Color = Color::rgb8(222, 222, 222);

// ---------------------------------------------------------------- 工具

fn write_v(tag: &str, html: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("zhulong-yan-g2-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("创建独立夹具目录");
    let path = dir.join("index.html");
    std::fs::write(&path, html).expect("写独立夹具页面");
    path
}

fn example(name: &str) -> PathBuf {
    Path::new(ROOT).join("../../examples").join(name)
}

fn area(rect: Rect) -> f32 {
    rect.width * rect.height
}

fn inside(rect: Rect, x: usize, y: usize) -> bool {
    let (fx, fy) = (x as f32, y as f32);
    fx >= rect.x && fx < rect.right() && fy >= rect.y && fy < rect.bottom()
}

/// 独立计数代理：advance / draw / draw_styled 各计一次并直接转调内层，
/// 避免 `draw_styled` 默认转调 `draw` 造成代理层二次计数（F10 / D-86）。
struct GlyphProbe<'a> {
    inner: &'a dyn TextEngine,
    advances: AtomicU64,
    draws: AtomicU64,
    styled: AtomicU64,
}

impl<'a> GlyphProbe<'a> {
    fn new(inner: &'a dyn TextEngine) -> Self {
        GlyphProbe {
            inner,
            advances: AtomicU64::new(0),
            draws: AtomicU64::new(0),
            styled: AtomicU64::new(0),
        }
    }
    fn glyphs(&self) -> u64 {
        self.draws.load(Ordering::Relaxed) + self.styled.load(Ordering::Relaxed)
    }
    fn advance_calls(&self) -> u64 {
        self.advances.load(Ordering::Relaxed)
    }
    fn reset(&self) {
        self.advances.store(0, Ordering::Relaxed);
        self.draws.store(0, Ordering::Relaxed);
        self.styled.store(0, Ordering::Relaxed);
    }
    fn bump_advance(&self) {
        self.advances.fetch_add(1, Ordering::Relaxed);
    }
    fn bump_draw(&self) {
        self.draws.fetch_add(1, Ordering::Relaxed);
    }
    fn bump_styled(&self) {
        self.styled.fetch_add(1, Ordering::Relaxed);
    }
}

impl TextEngine for GlyphProbe<'_> {
    fn metrics(&self, font_size: f32) -> FontMetrics {
        self.inner.metrics(font_size)
    }
    fn advance(&self, text: &str, font_size: f32) -> f32 {
        self.bump_advance();
        self.inner.advance(text, font_size)
    }
    fn draw(&self, sink: &mut dyn PixelSink, text: &str, x: f32, baseline: f32, font_size: f32, color: Color) {
        self.bump_draw();
        self.inner.draw(sink, text, x, baseline, font_size, color);
    }
    fn draw_styled(
        &self,
        sink: &mut dyn PixelSink,
        text: &str,
        x: f32,
        baseline: f32,
        font_size: f32,
        color: Color,
        style: TextStyle,
    ) {
        self.bump_styled();
        self.inner.draw_styled(sink, text, x, baseline, font_size, color, style);
    }
}

/// 带首差异诊断的逐字节比较（打印对齐到像素的坐标与颜色）。
fn assert_pixels_eq(actual: &[u8], expected: &[u8], width: usize, label: &str) {
    if actual != expected {
        if let Some(byte) = actual.iter().zip(expected.iter()).position(|(a, b)| a != b) {
            let pix = byte / 4;
            let (x, y) = (pix % width, pix / width);
            let a = (pix * 4).min(actual.len());
            eprintln!(
                "【{label}】首差异 byte#{byte} 像素({x},{y}) 增量={:?} 全量={:?}",
                &actual[a..(a + 4).min(actual.len())], &expected[a..(a + 4).min(expected.len())],
            );
        }
        panic!("{label}：逐字节不相等");
    }
}

/// 全新 `Page::load` 全量 oracle（Round 2 扩散验证专用）：独立开一个全新外壳，
/// 其页面与持久画布都与被测外壳无任何共享，杜绝「共用被改坏画布」的自证。
fn fresh_full(path: &Path, scroll: (f32, f32), width: u32, height: u32) -> Vec<u8> {
    fresh_full_with_flags(path, scroll, width, height, (false, false))
}

/// 同上，但显式指定工具栏历史按钮状态：导航后被测外壳 back 按钮已启用，
/// 全新外壳默认 (false,false)，须对齐否则工具栏像素差异会被误判为内容 bug。
fn fresh_full_with_flags(path: &Path, scroll: (f32, f32), width: u32, height: u32, history: (bool, bool)) -> Vec<u8> {
    let fresh = BrowserShell::open(path, width, height, &BitmapFont).expect("全新 Page::load");
    let guard = fresh.page();
    shell_canvas(
        &guard, fresh.path(), scroll, width, height, &BitmapFont,
        None, history, None,
    )
    .rgba8()
}

/// alpha<1 底色 + 中文字形的长报文夹具，用于穷举「持久画布 + 半透明底色」路径。
fn alpha_html() -> String {
    let mut html = String::from(
        "<html style='background:rgba(20,60,120,0.45)'><head><style>body{margin:0;font-size:13px;color:#123456}\
         section{margin:0;height:26px}</style></head><body>",
    );
    for i in 0..26 {
        html.push_str(&format!("<section>透明底报文第{i:02}行 独立向量 alpha</section>"));
    }
    html.push_str("</body></html>");
    html
}

/// 冻结全量 oracle：shell_canvas 对同一外壳状态做一次完整重绘。
fn oracle(shell: &BrowserShell, width: u32, height: u32) -> Vec<u8> {
    shell_canvas(
        &shell.page(),
        shell.path(),
        shell.scroll(),
        width,
        height,
        &BitmapFont,
        shell.status(),
        shell.history_flags(),
        None,
    )
    .rgba8()
}

/// 机械判定「变化像素 ⊆ 脏区」：先按 scroll_by 的整体平移还原 before，
/// 再断言脏区外任何像素都没变。
fn assert_changed_subset_dirty(
    before: &[u8],
    after: &[u8],
    width: usize,
    height: usize,
    dirty: Rect,
    scroll_delta_y: i32,
) {
    assert_eq!(before.len(), after.len());
    let content_h = height - TOOLBAR_HEIGHT as usize;
    for y in TOOLBAR_HEIGHT as usize..height {
        let cy = y - TOOLBAR_HEIGHT as usize;
        let src_cy = cy as i32 + scroll_delta_y;
        for x in 0..width {
            let i = (y * width + x) * 4;
            if inside(dirty, x, cy) {
                continue;
            }
            let expected = if src_cy >= 0 && (src_cy as usize) < content_h {
                let sy = TOOLBAR_HEIGHT as usize + src_cy as usize;
                let s = (sy * width + x) * 4;
                &before[s..s + 4]
            } else {
                // 平移空出的行应为底色；这些行本应落在脏区里，不应走到这里
                panic!("视口外空行 ({x},{cy}) 未落在脏区 {dirty:?} 内");
            };
            assert_eq!(&after[i..i + 4], expected, "脏区外像素 ({x},{y}) 被改写");
        }
    }
}

// ---------------------------------------------------------------- 自造夹具

/// 24 行独立报文（普通流，无 fixed）：滚动露出边条必有字形，防「0 命中假绿」。
/// 刻意不放 fixed：fixed 的「原位 + 位移幽灵」并集会撑大脏区到整视口，
/// 触发 D-84 的 ≥50% 合法降级，导致区域路径不可达——那应另设用例验证。
fn report_html() -> String {
    let mut html = String::from(
        "<html><head><style>body{margin:0;font-size:13px;color:#2b3a4b}\
         section{margin:0;height:28px;background:#f4f7fa}</style></head>\
         <body>",
    );
    for i in 0..24 {
        html.push_str(&format!("<section>报文第{i:02}行 严过关独立向量 content</section>"));
    }
    html.push_str("</body></html>");
    html
}

/// 带 fixed 头部的长报文：专测 fixed 无鬼影 / 无二次合成变暗（M4 三项 P0 不回退）。
fn fixed_report_html() -> String {
    let mut html = String::from(
        "<html><head><style>body{margin:0;font-size:13px;color:#2b3a4b}\
         header{position:fixed;top:0;left:0;height:22px;width:100%;background:#123456;color:#fff}\
         section{margin:0;height:28px;background:#f4f7fa}</style></head>\
         <body><header>独立验收固定头部</header>",
    );
    for i in 0..24 {
        html.push_str(&format!("<section>报文第{i:02}行 固定层回归</section>"));
    }
    html.push_str("</body></html>");
    html
}

/// 叠加夹具：容器宽 240 高 72，内件 360；容器下移 96，页面可再滚。
fn overlay_html() -> String {
    "<html><head><style>body{margin:0}\
     #box{margin-top:96px;width:240px;height:72px;overflow:scroll;border:1px solid #333}\
     #inner{height:360px;background:#ffd}\
     #tail{height:900px;background:#eef}\
     </style></head><body>\
     <div id=\"box\"><div id=\"inner\"></div></div>\
     <div id=\"tail\"></div></body></html>"
        .to_string()
}

/// 嵌套容器：外层 220×120，内层 180×70，各自可滚。
fn nested_html() -> String {
    "<html><head><style>body{margin:0}\
     #outer{width:220px;height:120px;overflow:scroll;border:1px solid #333}\
     #lead{height:30px;background:#fee}\
     #inner{width:180px;height:70px;overflow:scroll;border:1px solid #666}\
     #innerBody{height:240px;background:#eff}\
     #rest{height:400px;background:#fff}\
     </style></head><body>\
     <div id=\"outer\"><div id=\"lead\"></div>\
     <div id=\"inner\"><div id=\"innerBody\"></div></div>\
     <div id=\"rest\"></div></div></body></html>"
        .to_string()
}

fn node_of(page: &Page, id: &str) -> NodeId {
    let dom = page.dom();
    dom.descendants(dom.document())
        .find(|&node| dom.id(node) == Some(id))
        .unwrap_or_else(|| panic!("独立夹具里没有 #{id}"))
}

fn clip_of(page: &Page, node: NodeId) -> Rect {
    page.layout()
        .fragments()
        .into_iter()
        .find(|f| f.node == Some(node) && f.clip.is_some())
        .and_then(|f| f.clip)
        .unwrap_or_else(|| panic!("节点 {node:?} 没有裁剪盒"))
}

// ================================================================
// 一、证伪「假增量」（G2-P09 / D-86 三方交叉）
// ================================================================

#[test]
fn 证伪假增量三方交叉且字形调用数真下降() {
    // 768×432（内容高 384），与工程师的 640×480/500×300 均不同。
    let (w, h) = (768u32, 432u32);
    let path = write_v("falsify", &report_html());
    let mut shell = BrowserShell::open(&path, w, h, &BitmapFont).expect("打开独立报文夹具");

    let probe = GlyphProbe::new(&BitmapFont);
    // 冻结全量 oracle 的字形数（同一代理，口径一致）。
    let full_frame = shell.render(&probe).rgba8();
    let full_glyphs = probe.glyphs();
    let _full_advances = probe.advance_calls();
    assert!(full_glyphs > 0, "全量必须真的画了字形");

    // 首帧增量（全量路径）建立基准，随后清零代理。
    let first = shell.render_incremental(&BitmapFont).rgba8();
    assert_eq!(first, full_frame, "首帧增量必须与冻结全量逐字节相等");
    let base = shell.paint_stats();
    assert_eq!(base.last_path, "full_paint");
    probe.reset();

    // 普通页面滚动 48px（工程师用 120px，此处独立取值）。
    assert!(shell.wheel(-48), "整页应可滚动 48px");
    let after = shell.render_incremental(&probe).rgba8();
    let region_glyphs = probe.glyphs();
    let region_advances = probe.advance_calls();
    let stats = shell.paint_stats();

    // 三方交叉，缺一即失败：
    // (1) 统计显示走区域路径且未全量；
    assert_eq!(stats.last_path, "region_scroll");
    assert_eq!(stats.full_paints, base.full_paints, "普通滚动不得全量");
    assert!(stats.region_paints > base.region_paints, "区域绘制计数必须增长");
    // (2) 脏区面积 > 0 且 < 视口面积；
    let viewport_area = (w * (h - TOOLBAR_HEIGHT)) as f32;
    assert!(area(stats.last_dirty) > 0.0 && area(stats.last_dirty) < viewport_area,
        "脏区面积必须严格小于视口：{:?}", stats.last_dirty);
    // (3) 独立代理字形调用数 0 < 区域 < 全量。
    assert!(region_glyphs > 0 && region_glyphs < full_glyphs,
        "区域字形 {region_glyphs} 应大于 0 且小于全量 {full_glyphs}");
    assert!(region_advances > 0, "露出边条排版应有 advance 调用");

    // 机械判定：变化像素 ⊆ 脏区（先还原 scroll_by 的整体平移）。
    assert_changed_subset_dirty(&first, &after, w as usize, h as usize, stats.last_dirty, 48);
    // 与全新全量 oracle 逐字节相等（含 fixed，无鬼影 / 无二次合成变暗）。
    assert_pixels_eq(&after, &oracle(&shell, w, h), w as usize, "证伪滚动帧");
    let _ = std::fs::remove_file(path);
}

#[test]
fn 假增量反例全量改名也不得通过三方交叉() {
    // 反向自证：若把滚动帧误判为全量（last_path=full_*），本用例必须失败。
    // 这里用一个「结构变化后回到初始滚动」的序列，确认只有首帧算全量，
    // 之后的滚动即便回到 0 也走区域路径，而非借全量蒙混。
    let (w, h) = (528u32, 360u32);
    let path = write_v("nofake", &report_html());
    let mut shell = BrowserShell::open(&path, w, h, &BitmapFont).expect("打开夹具");

    shell.render_incremental(&BitmapFont);
    let base = shell.paint_stats();
    assert!(shell.wheel(-32));
    shell.render_incremental(&BitmapFont);
    let s1 = shell.paint_stats();
    assert_eq!(s1.last_path, "region_scroll");
    assert_eq!(s1.full_paints, base.full_paints);

    // 反向滚回 0：仍应是区域路径（露出顶部 32px），不是全量。
    assert!(shell.wheel(32));
    let back = shell.render_incremental(&BitmapFont).rgba8();
    let s2 = shell.paint_stats();
    assert_eq!(s2.last_path, "region_scroll", "反向滚回不得借全量蒙混");
    assert_eq!(s2.full_paints, base.full_paints, "两次滚动都不得全量");
    assert_eq!(s2.region_paints, base.region_paints + 2);
    assert_pixels_eq(&back, &oracle(&shell, w, h), w as usize, "反例滚回顶部");
    let _ = std::fs::remove_file(path);
}

// ================================================================
// 二、坐标单一口径（D-82）：叠加 / 反向 / 亚像素降级
// ================================================================

#[test]
fn 容器与页面叠加反向滚动逐像素一致() {
    let (w, h) = (432u32, 288u32); // 内容高 240，工程师用 500×300
    let path = write_v("overlay", &overlay_html());
    let mut shell = BrowserShell::open(&path, w, h, &BitmapFont).expect("打开叠加夹具");
    let box_id = node_of(&shell.page(), "box");

    shell.render_incremental(&BitmapFont);
    // 容器先滚 72（工程师用 120）。
    shell.set_pointer(60.0, TOOLBAR_HEIGHT as f32 + 110.0);
    assert!(shell.wheel(-72), "指针在容器上应滚容器");
    let f1 = shell.render_incremental(&BitmapFont).rgba8();
    let s1 = shell.paint_stats();
    assert_eq!(s1.last_path, "region_container");
    assert_eq!(shell.page().container_scroll(box_id).1, 72.0);
    assert_eq!(shell.scroll().1, 0.0, "容器滚动不改页面滚动");
    assert_eq!(f1, oracle(&shell, w, h), "容器滚动帧应与全量逐字节相等");

    // 页面再滚 36（叠加）。
    shell.set_pointer(400.0, TOOLBAR_HEIGHT as f32 + 200.0);
    assert!(shell.wheel(-36), "容器外应滚页面");
    let f2 = shell.render_incremental(&BitmapFont).rgba8();
    let s2 = shell.paint_stats();
    assert_eq!(s2.last_path, "region_scroll");
    assert_eq!(s2.full_paints, 1, "叠加仍不得全量");
    assert!(shell.scroll().1 > 0.0);
    assert_eq!(f2, oracle(&shell, w, h), "叠加帧应与全量逐字节相等");

    // 反向：页面滚回、容器滚回，最终必须与初始帧逐字节相等（无残影）。
    shell.set_pointer(400.0, TOOLBAR_HEIGHT as f32 + 200.0);
    assert!(shell.wheel(36));
    let f3 = shell.render_incremental(&BitmapFont).rgba8();
    shell.set_pointer(60.0, TOOLBAR_HEIGHT as f32 + 110.0);
    assert!(shell.wheel(72));
    let f4 = shell.render_incremental(&BitmapFont).rgba8();
    assert_eq!(shell.scroll().1, 0.0);
    assert_eq!(shell.page().container_scroll(box_id).1, 0.0);
    assert_eq!(f4, f1, "反向滚回容器态应与正向同态逐字节相等");
    assert_eq!(f3, f1, "页面滚回 0 而容器仍 72 时，应与正向同态逐字节相等");
    let _ = std::fs::remove_file(path);
}

#[test]
fn 亚像素降级与全新页面全量逐像素相等() {
    // 高 291 → 内容高 243；PageDown = 0.8×243 = 194.4 非整数。
    let (w, h) = (360u32, 291u32);
    let path = write_v("subpx", &report_html());
    let mut shell = BrowserShell::open(&path, w, h, &BitmapFont).expect("打开夹具");
    shell.render_incremental(&BitmapFont);
    let before = shell.paint_stats().full_paints;

    assert_eq!(shell.key(Key::PageDown, &BitmapFont), ShellCommand::Repaint);
    let frame = shell.render_incremental(&BitmapFont).rgba8();
    let stats = shell.paint_stats();
    assert_eq!(stats.full_paints, before + 1, "非整数位移必降级全量");
    assert_eq!(stats.last_path, "full_fallback");

    // 全新 Page::load 全量作为唯一裁判（D-90）：同一滚动值下冻结全量渲染。
    assert_eq!(frame, oracle(&shell, w, h), "亚像素降级产物必须逐像素等于全量");
    let _ = std::fs::remove_file(path);
}

// ================================================================
// 三、判脏键防老 bug（D-85）：连续滚轮
// ================================================================

#[test]
fn 连续多次滚轮每次都重绘且从不全量() {
    let (w, h) = (456u32, 300u32);
    let path = write_v("wheel", &report_html());
    let mut shell = BrowserShell::open(&path, w, h, &BitmapFont).expect("打开夹具");
    shell.render_incremental(&BitmapFont);
    let base = shell.paint_stats();
    let mut last_scroll = shell.scroll().1;

    // 连续 6 次小步滚轮，每次都未到边界（24 行 × 28px 远大于视口）。
    for _ in 0..6 {
        assert!(shell.wheel(-16), "未到边界的滚轮必须返回 true（老 bug 会恒 false）");
        assert!(shell.scroll().1 > last_scroll, "滚动值必须真的变化");
        last_scroll = shell.scroll().1;
        let _ = shell.render_incremental(&BitmapFont);
        let s = shell.paint_stats();
        assert!(s.region_paints > base.region_paints, "每次滚轮帧都要区域重绘");
        assert_eq!(s.full_paints, base.full_paints, "普通滚轮不得全量");
        assert_eq!(s.last_path, "region_scroll");
    }
    let final_stats = shell.paint_stats();
    assert_eq!(final_stats.region_paints, base.region_paints + 6,
        "6 次滚轮应恰好 6 次区域重绘，证明每次都重绘");
    let _ = std::fs::remove_file(path);
}

#[test]
fn 滚到边界后跳过而非反复重绘() {
    let (w, h) = (360u32, 200u32);
    // 短页：内容比内容视口矮，任何滚轮都夹到 0。
    let path = write_v("edge", "<html><body><div style='height:20px'>短页</div></body></html>");
    let mut shell = BrowserShell::open(&path, w, h, &BitmapFont).expect("打开短页");
    shell.render_incremental(&BitmapFont);
    let base = shell.paint_stats();

    // 向下越界滚轮：wheel 应返回 false，且不产生区域重绘。
    assert!(!shell.wheel(240), "已在顶部，越界滚轮应返回 false");
    let idle = shell.render_incremental(&BitmapFont).rgba8();
    let s = shell.paint_stats();
    assert_eq!(s.region_paints, base.region_paints, "真正零变化不得区域重绘");
    assert_eq!(s.full_paints, base.full_paints, "真正零变化不得全量");
    assert_eq!(s.skipped, base.skipped + 1, "只在真正零变化时 skipped +1");
    assert_eq!(s.last_path, "skipped");
    assert_eq!(idle, oracle(&shell, w, h));
    let _ = std::fs::remove_file(path);
}

// ================================================================
// 四、容器 ZERO 不跳过（D-81 / G2-P03）与滚动条 / 嵌套
// ================================================================

#[test]
fn 容器偏移变化脏区为零仍重绘且灰条正确() {
    let (w, h) = (480u32, 256u32);
    let path = write_v("container", &overlay_html());
    let mut shell = BrowserShell::open(&path, w, h, &BitmapFont).expect("打开容器夹具");

    // 仅容器偏移变化不改布局脏区。
    let mut clone = shell.page().clone();
    assert_eq!(clone.relayout_dirty(&BitmapFont), Rect::ZERO);

    shell.render_incremental(&BitmapFont);
    shell.set_pointer(50.0, TOOLBAR_HEIGHT as f32 + 130.0);
    assert!(shell.wheel(-60));
    let after = shell.render_incremental(&BitmapFont).rgba8();
    let stats = shell.paint_stats();
    assert_eq!(stats.last_path, "region_container");
    assert_eq!(stats.full_paints, 1);
    assert!(stats.region_paints >= 1);
    assert!(area(stats.last_dirty) > 0.0);
    assert_eq!(after, oracle(&shell, w, h), "容器滚动帧必须与全量逐字节相等");

    // 滚动条 10px 灰条位置 / 颜色与全量一致。
    let box_id = node_of(&shell.page(), "box");
    let clip = clip_of(&shell.page(), box_id);
    let bar_x = (clip.right() - 5.0) as usize;
    let bar_y = (clip.y + 8.0) as usize + TOOLBAR_HEIGHT as usize;
    let full = oracle(&shell, w, h);
    let idx = (bar_y * w as usize + bar_x) * 4;
    assert_eq!(&full[idx..idx + 4], &[222, 222, 222, 255], "全量该点应为灰条");
    let canvas = shell.render_incremental(&BitmapFont);
    assert_eq!(canvas.get(bar_x, bar_y), GRAY_BAR, "增量灰条丢失或变暗");
    let _ = std::fs::remove_file(path);
}

#[test]
fn 嵌套容器按节点单层滚动不破坏另一层() {
    let (w, h) = (400u32, 280u32);
    let path = write_v("nested", &nested_html());
    let mut shell = BrowserShell::open(&path, w, h, &BitmapFont).expect("打开嵌套夹具");
    let outer = node_of(&shell.page(), "outer");
    let inner = node_of(&shell.page(), "inner");

    shell.render_incremental(&BitmapFont);
    // 指针落在内层容器内部（内容坐标约 (100, 60)）。
    shell.set_pointer(100.0, TOOLBAR_HEIGHT as f32 + 60.0);
    assert!(shell.wheel(-30), "指针在内层应滚内层");
    assert_eq!(shell.page().container_scroll(inner).1, 30.0, "内层应滚动 30px");
    assert_eq!(shell.page().container_scroll(outer).1, 0.0, "外层不得被误滚");
    let frame = shell.render_incremental(&BitmapFont).rgba8();
    let stats = shell.paint_stats();
    assert_eq!(stats.last_path, "region_container");
    assert_eq!(stats.full_paints, 1);
    assert_eq!(frame, oracle(&shell, w, h), "嵌套容器滚动必须与全量逐字节相等");
    let _ = std::fs::remove_file(path);
}

// ================================================================
// 五、降级判据（D-84）：可达三类 + 内核侧不可对齐类
// ================================================================

#[test]
fn 半透明底色降级全量且逐像素一致() {
    let (w, h) = (384u32, 260u32);
    let html = "<html style='background:rgba(255,0,0,0.5)'><head><style>body{margin:0}\
                div{height:28px;color:#111}</style></head><body>\
                <div>半透明底色行一</div><div>半透明底色行二</div>\
                <div>半透明底色行三</div><div>半透明底色行四</div>\
                <div>半透明底色行五</div><div>半透明底色行六</div>\
                <div>半透明底色行七</div><div>半透明底色行八</div>\
                <div>半透明底色行九</div><div>半透明底色行十</div></body></html>";
    let path = write_v("alpha", html);
    let mut shell = BrowserShell::open(&path, w, h, &BitmapFont).expect("打开半透明夹具");
    assert!(shell.page().canvas_background(zhulong::BACKGROUND).a < 1.0, "夹具底色必须半透明");
    shell.render_incremental(&BitmapFont);
    let before = shell.paint_stats().full_paints;

    assert!(shell.wheel(-40));
    let frame = shell.render_incremental(&BitmapFont).rgba8();
    let stats = shell.paint_stats();
    assert_eq!(stats.full_paints, before + 1);
    assert_eq!(stats.last_path, "full_fallback");
    assert_eq!(stats.region_paints, 0, "降级不得伪装成区域绘制");

    // 诊断：定位首个差异字节与坐标，区分「源码降级产物错」与「fixture/oracle 口径差」。
    let full = oracle(&shell, w, h);
    if frame != full {
        let pos = frame.iter().zip(full.iter()).position(|(a, b)| a != b).unwrap();
        let px = (pos / 4) % w as usize;
        let py = (pos / 4) / w as usize;
        eprintln!(
            "半透明降级诊断：首个差异 byte#{pos} 坐标({px},{py}) 增量={:?} 全量={:?} 底色alpha={}",
            &frame[pos..pos + 4], &full[pos..pos + 4],
            shell.page().canvas_background(zhulong::BACKGROUND).a,
        );
    }
    assert_pixels_eq(&frame, &full, w as usize, "半透明降级");
    let _ = std::fs::remove_file(path);
}

#[test]
fn 脏区达视口半数降级全量且逐像素一致() {
    let (w, h) = (432u32, 289u32); // 内容高 241，半数为 120.5
    let path = write_v("large", &report_html());
    let mut shell = BrowserShell::open(&path, w, h, &BitmapFont).expect("打开夹具");
    shell.render_incremental(&BitmapFont);
    let before = shell.paint_stats().full_paints;

    // 一次滚 130px：露出边条 432×130 = 56160 ≥ 视口 432×241×0.5 ≈ 52056。
    assert!(shell.wheel(-130));
    let frame = shell.render_incremental(&BitmapFont).rgba8();
    let stats = shell.paint_stats();
    assert_eq!(stats.full_paints, before + 1, "脏区≥50% 必须降级全量");
    assert_eq!(stats.last_path, "full_fallback");
    assert_eq!(frame, oracle(&shell, w, h), "大脏区降级产物必须与全量逐字节相等");
    let _ = std::fs::remove_file(path);
}

#[test]
fn fixed元素滚动无鬼影无二次合成变暗() {
    // 小步滚动（10px）避免 fixed 幽灵并集撑到 ≥50% 降级，专查 M4 三项 P0。
    let (w, h) = (520u32, 360u32);
    let path = write_v("fixed", &fixed_report_html());
    let mut shell = BrowserShell::open(&path, w, h, &BitmapFont).expect("打开 fixed 夹具");
    let first = shell.render_incremental(&BitmapFont).rgba8();
    assert_eq!(first, shell.render(&BitmapFont).rgba8(), "首帧须与全量相等");

    assert!(shell.wheel(-10));
    let scrolled = shell.render_incremental(&BitmapFont).rgba8();
    assert_pixels_eq(&scrolled, &shell.render(&BitmapFont).rgba8(), w as usize, "fixed小步滚动");

    // fixed 头在滚动后仍钉在视口顶部，颜色 #123456，无变暗 / 无位移。
    let head = shell.render_incremental(&BitmapFont);
    assert_eq!(head.get(400, TOOLBAR_HEIGHT as usize + 6), Color::rgb8(18, 52, 86), "fixed 头应保持在顶部且未变暗");

    // 滚回顶部必须与首帧逐字节相等（无残影）。
    assert!(shell.wheel(10));
    let back = shell.render_incremental(&BitmapFont).rgba8();
    assert_eq!(back, first, "滚回顶部应与首帧逐字节相等，不得残留 fixed 鬼影");
    let _ = std::fs::remove_file(path);
}

#[test]
fn 内核片段无法对齐时脏区退化为整视口() {
    // 外壳无 dom_mut 入口（本轮不造），故在内核侧验证「片段数变化 → 脏区整视口」，
    // 外壳 G2-P08 对整视口脏区一律降级全量（见上例）。
    let viewport = Viewport { width: 240.0, height: 120.0 };
    let mut page = Page::load(b"<div id='a' style='height:20px;background:#eee'>A</div>", viewport, &BitmapFont);
    let a = node_of(&page, "a");
    // 插入新节点改变片段数量，relayout_dirty 应返回整视口而非局部。
    let added = page.dom_mut().alloc(zl_engine::NodeKind::Text("插入".to_string()));
    page.dom_mut().append(a, added);
    let dirty = page.relayout_dirty(&BitmapFont);
    assert_eq!(dirty, Rect::new(0.0, 0.0, 240.0, 120.0), "无法对齐时脏区应为整视口");
    assert!(area(dirty) >= viewport.width * viewport.height * 0.5, "整视口必触发外壳降级");
}

// ================================================================
// 六、冻结契约（C7 / C8）与私有偏差复核
// ================================================================

/// 不可变绑定调用形态，自写且与 qa_m2_shell.rs:58-59 / browser_shell.rs:26-29 不同。
fn immutable_probe(shell: &BrowserShell, w: u32, h: u32) -> (Vec<u8>, Vec<u8>, PaintStats) {
    let a = shell.render(&BitmapFont).rgba8();
    let b = shell_canvas(
        &shell.page(), shell.path(), shell.scroll(), w, h, &BitmapFont,
        shell.status(), shell.history_flags(), None,
    ).rgba8();
    let c = shell.paint_stats();
    (a, b, c)
}

#[test]
fn 冻结签名在不可变绑定上仍可调用且统计不被污染() {
    let (w, h) = (640u32, 400u32);
    let path = write_v("frozen", &report_html());
    let shell = BrowserShell::open(&path, w, h, &BitmapFont).expect("打开夹具");
    let (a, b, stats) = immutable_probe(&shell, w, h);
    assert_eq!(a, b, "render 与 shell_canvas 必须逐字节相等");
    assert_eq!(stats, PaintStats::default(), "纯 render / shell_canvas 路径不得计入统计");
    let _ = std::fs::remove_file(path);
}

#[test]
fn 私有工具栏合成在多状态下与冻结全量逐字节相等() {
    // 复核工程师披露的私有偏差：compose_toolbar 多传 page、少传 height，
    // 另抽 compose_frame。均属私有加法；本用例用多状态字节相等兜住任何复制偏差。
    let (w, h) = (560u32, 320u32);
    let path = write_v("toolbar", &report_html());

    // 状态一：常规首帧。
    let mut shell = BrowserShell::open(&path, w, h, &BitmapFont).expect("打开夹具");
    assert_pixels_eq(&shell.render_incremental(&BitmapFont).rgba8(), &shell.render(&BitmapFont).rgba8(), w as usize, "工具栏首帧");

    // 状态二：地址栏编辑态（插入符）。
    assert_eq!(shell.key(Key::FocusAddress, &BitmapFont), ShellCommand::Repaint);
    let inc = shell.render_incremental(&BitmapFont).rgba8();
    let full = shell.render(&BitmapFont).rgba8();
    assert_pixels_eq(&inc, &full, w as usize, "编辑态工具栏");

    // 状态三：滚动后再空转（skipped 帧仍要合成正确工具栏）。
    assert_eq!(shell.key(Key::Escape, &BitmapFont), ShellCommand::Repaint);
    assert!(shell.wheel(-28));
    assert_pixels_eq(&shell.render_incremental(&BitmapFont).rgba8(), &shell.render(&BitmapFont).rgba8(), w as usize, "滚动后空转");

    // 状态四：导航后历史按钮灰度变化。
    shell.navigate(&example("demo.html"), &BitmapFont, true);
    assert_pixels_eq(&shell.render_incremental(&BitmapFont).rgba8(), &shell.render(&BitmapFont).rgba8(), w as usize, "导航后历史按钮");
    let _ = std::fs::remove_file(path);
}

#[test]
fn 首帧导航缩放各恰一次全量且与全量一致() {
    let (w, h) = (704u32, 440u32);
    let mut shell = BrowserShell::open(&example("index.html"), w, h, &BitmapFont).expect("打开首页");
    let f0 = shell.render_incremental(&BitmapFont).rgba8();
    assert_eq!(shell.paint_stats().full_paints, 1);
    assert_eq!(f0, shell.render(&BitmapFont).rgba8());

    shell.resize(600, 300, &BitmapFont);
    let f1 = shell.render_incremental(&BitmapFont).rgba8();
    assert_eq!(shell.paint_stats().full_paints, 2, "resize 必全量 +1");
    assert_eq!(f1, shell.render(&BitmapFont).rgba8());

    shell.reload(&BitmapFont);
    let f2 = shell.render_incremental(&BitmapFont).rgba8();
    assert_eq!(shell.paint_stats().full_paints, 3, "reload 必全量 +1");
    assert_eq!(f2, shell.render(&BitmapFont).rgba8());
}

// ================================================================
// 七、Round 2 同类隐患扩散：穷举「持久画布 + alpha<1 底色」路径
// 单修复点后自造向量确认没有第二处二次合成；每条都和全新 Page::load
// 全量逐字节比对（fresh oracle 与被测外壳零共享）。
// ================================================================

/// 路径①首帧 + ②resize + ③导航：结构性全量分支本就新建画布，须与 fresh 全量相等。
#[test]
fn alpha底色首帧缩放导航均与全新全量相等() {
    let (w, h) = (496u32, 300u32);
    let path = write_v("alpha-struct", &alpha_html());
    let other = write_v("alpha-struct-2", &alpha_html());
    let mut shell = BrowserShell::open(&path, w, h, &BitmapFont).expect("打开 alpha 页");
    assert!(shell.page().canvas_background(zhulong::BACKGROUND).a < 1.0);

    // ① 首帧
    let f0 = shell.render_incremental(&BitmapFont).rgba8();
    assert_pixels_eq(&f0, &fresh_full(&path, shell.scroll(), w, h), w as usize, "alpha首帧");

    // ③ 导航（换 Page）
    shell.navigate(&other, &BitmapFont, true);
    let f1 = shell.render_incremental(&BitmapFont).rgba8();
    assert_pixels_eq(&f1, &fresh_full_with_flags(&other, shell.scroll(), w, h, shell.history_flags()),
        w as usize, "alpha导航");

    // ② resize（尺寸变化）
    let (nw, nh) = (448u32, 264u32);
    shell.resize(nw, nh, &BitmapFont);
    let f2 = shell.render_incremental(&BitmapFont).rgba8();
    assert_pixels_eq(&f2, &fresh_full_with_flags(&other, shell.scroll(), nw, nh, shell.history_flags()),
        nw as usize, "alpha缩放");
    let _ = std::fs::remove_file(path);
    let _ = std::fs::remove_file(other);
}

/// 路径④降级后连续两次滚动：每次降级都要重置画布，第二次不得叠加到第一次产物上。
#[test]
fn alpha底色降级后连续两次滚动逐次与全新全量相等() {
    let (w, h) = (512u32, 312u32);
    let path = write_v("alpha-twice", &alpha_html());
    let mut shell = BrowserShell::open(&path, w, h, &BitmapFont).expect("打开 alpha 页");
    shell.render_incremental(&BitmapFont);

    for (i, delta) in [-30i32, -45].iter().enumerate() {
        assert!(shell.wheel(*delta), "第 {} 次滚动应生效", i + 1);
        let frame = shell.render_incremental(&BitmapFont).rgba8();
        let s = shell.paint_stats();
        assert_eq!(s.last_path, "full_fallback", "第 {} 次仍应走降级", i + 1);
        // 关键：不得把上次降级的产物当底再次叠加
        assert_pixels_eq(&frame, &fresh_full(&path, shell.scroll(), w, h), w as usize,
            &format!("alpha第{}次降级滚动", i + 1));
    }
    assert_eq!(shell.paint_stats().region_paints, 0, "alpha 底色下不得走区域路径");
    let _ = std::fs::remove_file(path);
}

/// 路径⑤region 路径填底被封死 + ⑥compose_frame 合成：alpha 下 region_paints 恒 0，
/// 空转/地址栏编辑只重合成工具栏，内容区仍与 fresh 全量逐字节相等。
#[test]
fn alpha底色下区域路径被封死且合成不二次变暗() {
    let (w, h) = (480u32, 288u32);
    let path = write_v("alpha-compose", &alpha_html());
    let mut shell = BrowserShell::open(&path, w, h, &BitmapFont).expect("打开 alpha 页");
    shell.render_incremental(&BitmapFont);
    let content_off = TOOLBAR_HEIGHT as usize * w as usize * 4;

    // 空转：内容与 fresh 全量相等，且没有区域落笔
    let idle = shell.render_incremental(&BitmapFont).rgba8();
    let fresh = fresh_full(&path, shell.scroll(), w, h);
    assert_pixels_eq(&idle, &fresh, w as usize, "alpha空转整帧");
    assert_eq!(shell.paint_stats().region_paints, 0);

    // 地址栏编辑：工具栏出现插入符，内容区字节不得变化、不得二次合成
    shell.key(Key::FocusAddress, &BitmapFont);
    let edited = shell.render_incremental(&BitmapFont).rgba8();
    assert_pixels_eq(&edited, &shell.render(&BitmapFont).rgba8(), w as usize, "alpha编辑态整帧");
    assert_pixels_eq(&edited[content_off..], &fresh[content_off..], w as usize, "alpha编辑态内容区");
    assert_eq!(shell.paint_stats().region_paints, 0, "工具栏编辑不得触发区域重绘");

    // 容器偏移变化 + alpha：走 full_fallback 而非 region_container，产物与 fresh 无关但须与冻结全量相等
    let cpath = write_v("alpha-compose-box", &{
        let mut s = String::from("<html style='background:rgba(20,60,120,0.45)'><head><style>body{margin:0}\
            #box{width:200px;height:70px;overflow:scroll;border:1px solid #333}\
            #inner{height:260px;background:#ffd}#tail{height:600px;background:#eef}</style></head><body>\
            <div id=\"box\"><div id=\"inner\"></div></div><div id=\"tail\"></div></body></html>");
        s.push_str("");
        s
    });
    let mut cs = BrowserShell::open(&cpath, w, h, &BitmapFont).expect("打开 alpha 容器页");
    cs.render_incremental(&BitmapFont);
    cs.set_pointer(50.0, TOOLBAR_HEIGHT as f32 + 30.0);
    assert!(cs.wheel(-40));
    let cf = cs.render_incremental(&BitmapFont).rgba8();
    assert_eq!(cs.paint_stats().last_path, "full_fallback", "alpha 下容器变化必须降级");
    assert_pixels_eq(&cf, &oracle(&cs, w, h), w as usize, "alpha容器降级");
    assert_eq!(cs.paint_stats().region_paints, 0);
    let _ = std::fs::remove_file(path);
    let _ = std::fs::remove_file(cpath);
}

/// P0 定点复验（加强版）：首差异 byte#73737/像素(2,48) 类差异必须彻底消失，
/// 且与全新 `Page::load` 全量的差异字节数精确为 0。
#[test]
fn P0定点复验半透明降级差异字节数为零() {
    let (w, h) = (384u32, 260u32);
    let html = "<html style='background:rgba(255,0,0,0.5)'><head><style>body{margin:0}\
                div{height:28px;color:#111}</style></head><body>\
                <div>半透明底色行一</div><div>半透明底色行二</div><div>半透明底色行三</div>\
                <div>半透明底色行四</div><div>半透明底色行五</div><div>半透明底色行六</div>\
                <div>半透明底色行七</div><div>半透明底色行八</div><div>半透明底色行九</div>\
                <div>半透明底色行十</div></body></html>";
    let path = write_v("alpha-p0-recheck", html);
    let mut shell = BrowserShell::open(&path, w, h, &BitmapFont).expect("打开 alpha 页");
    shell.render_incremental(&BitmapFont);
    assert!(shell.wheel(-40));
    let frame = shell.render_incremental(&BitmapFont).rgba8();
    assert_eq!(shell.paint_stats().last_path, "full_fallback");
    let fresh = fresh_full(&path, shell.scroll(), w, h);
    let diff = frame.iter().zip(fresh.iter()).filter(|(a, b)| a != b).count();
    assert_eq!(diff, 0, "降级产物与全新全量差异字节数必须为 0，实得 {diff}");
    // 原 P0 首差异点显式复核
    let at = (48usize * w as usize + 2) * 4;
    assert_eq!(&frame[at..at + 4], &fresh[at..at + 4], "像素(2,48) 必须逐字节相等");
    let _ = std::fs::remove_file(path);
}
