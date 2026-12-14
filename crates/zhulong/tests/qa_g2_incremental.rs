//! 第二组「GUI 外壳消费 M4 增量渲染 API」工程师自验与对抗夹具。
//!
//! 判据只依赖可观测事实：`paint_stats()`、返回脏区面积、独立 `TextEngine`
//! 计数代理与 `rgba8()` 逐字节比较。全量 oracle 为冻结的 `render()` /
//! `shell_canvas()`，以及同一 HTML 经全新 `Page::load` 的全量绘制。

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use zl_engine::{NodeId, NodeKind, Page, Viewport};
use zl_geom::{Color, Rect};
use zl_paint::Canvas;
use zl_platform::Key;
use zl_text::{BitmapFont, FontMetrics, PixelSink, TextEngine, TextStyle};
use zhulong::{shell_canvas, BrowserShell, PaintStats, ShellCommand, TOOLBAR_HEIGHT};

const ROOT: &str = env!("CARGO_MANIFEST_DIR");

/// 独立的文本引擎计数代理：每个绘制入口只计一次，再转调内层，
/// 避免 `draw_styled` 默认转调 `draw` 造成二次计数（F10 / D-86）。
struct CountingTextEngine<'a> {
    inner: &'a dyn TextEngine,
    calls: AtomicU64,
}

impl<'a> CountingTextEngine<'a> {
    fn new(inner: &'a dyn TextEngine) -> Self {
        CountingTextEngine { inner, calls: AtomicU64::new(0) }
    }

    fn count(&self) -> u64 {
        self.calls.load(Ordering::Relaxed)
    }

    fn reset(&self) {
        self.calls.store(0, Ordering::Relaxed);
    }

    fn bump(&self) {
        self.calls.fetch_add(1, Ordering::Relaxed);
    }
}

impl TextEngine for CountingTextEngine<'_> {
    fn metrics(&self, font_size: f32) -> FontMetrics {
        self.inner.metrics(font_size)
    }

    fn advance(&self, text: &str, font_size: f32) -> f32 {
        self.inner.advance(text, font_size)
    }

    fn draw(&self, sink: &mut dyn PixelSink, text: &str, x: f32, baseline: f32, font_size: f32, color: Color) {
        self.bump();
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
        self.bump();
        self.inner.draw_styled(sink, text, x, baseline, font_size, color, style);
    }
}

fn write_page(tag: &str, html: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("zhulong-g2-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("创建临时页面目录");
    let path = dir.join("index.html");
    std::fs::write(&path, html).expect("写临时页面");
    path
}

fn example(name: &str) -> PathBuf {
    Path::new(ROOT).join("../../examples").join(name)
}

/// 露出边条放文本：滚 10px 必须重画到字形，避免「0 命中假绿」。
fn scrolling_html() -> String {
    let mut html = String::from(
        "<html><head><style>body{margin:0;font-size:14px;color:#123456}\
         p{margin:0;height:40px;background:#fafafa}</style></head><body>",
    );
    for i in 0..18 {
        html.push_str(&format!("<p>Zhulong strip line {i:02} text 露出边条</p>"));
    }
    html.push_str("</body></html>");
    html
}

const CONTAINER_HTML: &str = "<html><head><style>\
body{margin:0}\
#box{width:200px;height:80px;overflow:scroll;border:1px solid #333}\
#tall{height:200px;background:#ffd}\
#filler{height:600px;background:#eef}\
</style></head><body>\
<div id=\"box\"><div id=\"tall\"></div></div>\
<div id=\"filler\"></div>\
</body></html>";

/// 容器下移到文档 y≈80，配合页面滚动 20px 仍能同时看见两者。
const OVERLAY_HTML: &str = "<html><head><style>\
body{margin:0}\
#box{margin-top:80px;width:200px;height:80px;overflow:scroll;border:1px solid #333}\
#tall{height:200px;background:#ffd}\
#filler{height:600px;background:#eef}\
</style></head><body>\
<div id=\"box\"><div id=\"tall\"></div></div>\
<div id=\"filler\"></div>\
</body></html>";

fn node_of(page: &Page, id: &str) -> NodeId {
    let dom = page.dom();
    dom.descendants(dom.document())
        .find(|&node| dom.id(node) == Some(id))
        .unwrap_or_else(|| panic!("页面里没有 #{id}"))
}

fn area(rect: Rect) -> f32 {
    rect.width * rect.height
}

fn inside(rect: Rect, x: usize, y: usize) -> bool {
    let (fx, fy) = (x as f32, y as f32);
    fx >= rect.x && fx < rect.right() && fy >= rect.y && fy < rect.bottom()
}

/// 全量 oracle：冻结的 `shell_canvas` 对同一页面状态做一次完整重绘。
fn oracle_no_editor(shell: &BrowserShell, width: u32, height: u32) -> Vec<u8> {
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

#[test]
fn 首帧增量与全量逐字节相等且统计为全量() {
    let path = write_page("first", &scrolling_html());
    let mut shell = BrowserShell::open(&path, 640, 480, &BitmapFont).expect("打开页面");
    let full = shell.render(&BitmapFont).rgba8();
    let frozen: PaintStats = shell.paint_stats();
    assert_eq!(frozen, PaintStats::default(), "不可变绑定可读统计，且 render() 不计数");

    let incremental = shell.render_incremental(&BitmapFont).rgba8();
    assert_eq!(incremental, full, "首帧增量必须与冻结全量 oracle 逐字节相等");

    let stats = shell.paint_stats();
    assert_eq!(stats.full_paints, 1);
    assert_eq!(stats.region_paints, 0);
    assert_eq!(stats.skipped, 0);
    assert_eq!(stats.last_path, "full_paint");
    assert_eq!(stats.last_dirty, Rect::new(0.0, 0.0, 640.0, 480.0 - TOOLBAR_HEIGHT as f32));
    let _ = std::fs::remove_file(path);
}

#[test]
fn 页面滚动三方交叉且变化像素不越脏区() {
    let path = write_page("scroll", &scrolling_html());
    let (width, height) = (640usize, 480usize);
    let mut shell = BrowserShell::open(&path, width as u32, height as u32, &BitmapFont).expect("打开页面");
    let proxy = CountingTextEngine::new(&BitmapFont);
    let full_frame = shell.render(&proxy).rgba8();
    let full_calls = proxy.count();
    assert!(full_calls > 0, "全量绘制必须真的画了字形");

    let before = shell.render_incremental(&proxy).rgba8();
    let baseline = shell.paint_stats();
    proxy.reset();
    assert!(shell.wheel(-120), "整页应滚动 120px");
    let after = shell.render_incremental(&proxy).rgba8();
    let stats = shell.paint_stats();
    let region_calls = proxy.count();

    // 三方交叉：统计走区域 ∧ 脏区面积 < 视口 ∧ 计数代理字形调用数 0 < 区域 < 全量。
    assert_eq!(stats.last_path, "region_scroll");
    assert_eq!(stats.full_paints, baseline.full_paints, "普通滚动不得全量");
    assert!(stats.region_paints > baseline.region_paints);
    assert!(area(stats.last_dirty) > 0.0 && area(stats.last_dirty) < (width * (height - TOOLBAR_HEIGHT as usize)) as f32);
    assert!(region_calls > 0 && region_calls < full_calls, "区域绘制字形数 {region_calls} / 全量 {full_calls}");

    // 机械判定要先还原 scroll_by 的整体平移：滚动后 (x,y) 来自滚动前 (x,y+120)。
    let mut shifted = vec![0u8; before.len()];
    for y in 0..height {
        for x in 0..width {
            let i = (y * width + x) * 4;
            if y < TOOLBAR_HEIGHT as usize {
                shifted[i..i + 4].copy_from_slice(&before[i..i + 4]);
            } else {
                let src_y = y + 120;
                if src_y < height {
                    let src = (src_y * width + x) * 4;
                    shifted[i..i + 4].copy_from_slice(&before[src..src + 4]);
                }
            }
        }
    }
    let dirty = stats.last_dirty;
    for y in 0..height {
        for x in 0..width {
            let doc_y = y as f32 - TOOLBAR_HEIGHT as f32;
            if doc_y >= 0.0 && inside(dirty, x, doc_y as usize) {
                continue;
            }
            let i = (y * width + x) * 4;
            assert_eq!(&shifted[i..i + 4], &after[i..i + 4], "脏区外像素 ({x},{y}) 被改写");
        }
    }
    assert_eq!(after, oracle_no_editor(&shell, width as u32, height as u32), "滚动帧必须与全量逐字节相等");
    assert_eq!(after.len(), full_frame.len());
    let _ = std::fs::remove_file(path);
}

#[test]
fn 容器滚动在重排脏区为零时仍走增量() {
    let path = write_page("container", CONTAINER_HTML);
    let (width, height) = (500u32, 300u32);
    let mut shell = BrowserShell::open(&path, width, height, &BitmapFont).expect("打开页面");
    let box_id = node_of(&shell.page(), "box");
    let mut unchanged = shell.page().clone();
    assert_eq!(unchanged.relayout_dirty(&BitmapFont), Rect::ZERO, "仅容器偏移变化不改布局脏区");

    let before = shell.render_incremental(&BitmapFont).rgba8();
    shell.set_pointer(60.0, TOOLBAR_HEIGHT as f32 + 40.0);
    assert!(shell.wheel(-120), "指针在容器上应滚容器");
    let after = shell.render_incremental(&BitmapFont).rgba8();
    let stats = shell.paint_stats();

    assert_eq!(stats.last_path, "region_container");
    assert_eq!(shell.page().container_scroll(box_id).1, 120.0);
    assert_eq!(shell.scroll().1, 0.0, "容器滚动不改页面滚动");
    assert!(area(stats.last_dirty) > 0.0);
    assert_eq!(after, oracle_no_editor(&shell, width, height), "容器滚动帧必须与全量一致");

    let dirty = stats.last_dirty;
    for y in 0..height as usize {
        for x in 0..width as usize {
            let doc_y = y as f32 - TOOLBAR_HEIGHT as f32;
            if doc_y >= 0.0 && inside(dirty, x, doc_y as usize) {
                continue;
            }
            let i = (y * width as usize + x) * 4;
            assert_eq!(&before[i..i + 4], &after[i..i + 4], "容器脏区外像素 ({x},{y}) 被改写");
        }
    }

    // 滚动条灰条必须仍在容器 clip 右缘 10px 内。
    let clip = shell
        .page()
        .layout()
        .fragments()
        .into_iter()
        .find(|fragment| fragment.node == Some(box_id) && fragment.clip.is_some())
        .and_then(|fragment| fragment.clip)
        .expect("容器有裁剪盒");
    let bar_x = (clip.right() - 5.0) as usize;
    let bar_y = (clip.y + 8.0) as usize + TOOLBAR_HEIGHT as usize;
    let pixel = shell.render_incremental(&BitmapFont).get(bar_x, bar_y);
    assert_eq!(pixel, Color::rgb8(222, 222, 222), "滚动条灰条丢失：{pixel:?}");

    let _ = std::fs::remove_file(path);
}

#[test]
fn 容器与页面叠加滚动逐像素一致() {
    let path = write_page("both", OVERLAY_HTML);
    let (width, height) = (500u32, 300u32);
    let mut shell = BrowserShell::open(&path, width, height, &BitmapFont).expect("打开页面");
    shell.render_incremental(&BitmapFont);
    shell.set_pointer(60.0, TOOLBAR_HEIGHT as f32 + 100.0);
    assert!(shell.wheel(-120));
    shell.set_pointer(420.0, TOOLBAR_HEIGHT as f32 + 200.0);
    assert!(shell.wheel(-20));
    let frame = shell.render_incremental(&BitmapFont).rgba8();
    let stats = shell.paint_stats();
    assert!(shell.scroll().1 > 0.0, "页面应当滚动");
    assert_eq!(stats.full_paints, 1, "叠加滚动仍不得全量");
    assert!(stats.region_paints >= 2, "容器与页面各一次区域重绘");
    assert_eq!(frame, oracle_no_editor(&shell, width, height));
    let _ = std::fs::remove_file(path);
}

#[test]
fn 亚像素滚动降级全量且逐像素一致() {
    let path = write_page("fallback", &scrolling_html());
    let (width, height) = (500u32, 300u32);
    let mut shell = BrowserShell::open(&path, width, height, &BitmapFont).expect("打开页面");
    shell.render_incremental(&BitmapFont);
    let before = shell.paint_stats().full_paints;
    // PageDown = 0.8 × 内容视口高度 = 0.8 × 252 = 201.6，非整数位移必降级。
    assert_eq!(shell.key(Key::PageDown, &BitmapFont), ShellCommand::Repaint);
    let frame = shell.render_incremental(&BitmapFont).rgba8();
    let stats = shell.paint_stats();
    assert_eq!(stats.full_paints, before + 1);
    assert_eq!(stats.last_path, "full_fallback");
    assert_eq!(frame, oracle_no_editor(&shell, width, height));
    let _ = std::fs::remove_file(path);
}

#[test]
fn 半透明底色降级全量不得二次合成变暗() {
    let html = scrolling_html().replacen("<html>", "<html style='background:rgba(255,0,0,0.5)'>", 1);
    let path = write_page("alpha", &html);
    let (width, height) = (384u32, 260u32);
    let mut shell = BrowserShell::open(&path, width, height, &BitmapFont).expect("打开页面");
    let first = shell.render_incremental(&BitmapFont).rgba8();
    assert_eq!(first, shell.render(&BitmapFont).rgba8(), "首帧半透明底色只应合成一次");

    shell.wheel(-40);
    let frame = shell.render_incremental(&BitmapFont).rgba8();
    let stats = shell.paint_stats();
    assert_eq!(stats.last_path, "full_fallback");
    assert_eq!(frame, oracle_no_editor(&shell, width, height), "降级复用旧像素导致二次合成变暗");
    let _ = std::fs::remove_file(path);
}

#[test]
fn 空转与地址栏编辑不重画内容() {
    let path = write_page("idle", &scrolling_html());
    let (width, height) = (500u32, 300u32);
    let mut shell = BrowserShell::open(&path, width, height, &BitmapFont).expect("打开页面");
    let first = shell.render_incremental(&BitmapFont).rgba8();
    let baseline = shell.paint_stats();
    let second = shell.render_incremental(&BitmapFont).rgba8();
    let stats = shell.paint_stats();
    assert_eq!(first, second);
    assert_eq!(stats.skipped, baseline.skipped + 1);
    assert_eq!(stats.region_paints, baseline.region_paints);
    assert_eq!(stats.last_path, "skipped");

    shell.key(Key::FocusAddress, &BitmapFont);
    let third = shell.render_incremental(&BitmapFont).rgba8();
    let stats = shell.paint_stats();
    assert_eq!(stats.region_paints, baseline.region_paints, "地址栏编辑不得触发内容重绘");
    let width_bytes = width as usize * 4;
    let toolbar_bytes = TOOLBAR_HEIGHT as usize * width_bytes;
    assert_ne!(&third[..toolbar_bytes], &first[..toolbar_bytes], "工具栏应出现插入符");
    let content_start = toolbar_bytes;
    assert_eq!(&third[content_start..], &first[content_start..], "内容像素不变");
    let _ = std::fs::remove_file(path);
}

#[test]
fn 导航与缩放恰走一次全量() {
    let mut shell = BrowserShell::open(&example("index.html"), 700, 500, &BitmapFont).expect("打开首页");
    shell.render_incremental(&BitmapFont);
    let before = shell.paint_stats().full_paints;

    shell.navigate(&example("demo.html"), &BitmapFont, true);
    let frame = shell.render_incremental(&BitmapFont).rgba8();
    assert_eq!(shell.paint_stats().full_paints, before + 1);
    assert_eq!(shell.paint_stats().last_path, "full_paint");
    assert_eq!(frame, oracle_no_editor(&shell, 700, 500));

    let before = shell.paint_stats().full_paints;
    shell.resize(720, 360, &BitmapFont);
    let frame = shell.render_incremental(&BitmapFont).rgba8();
    assert_eq!(shell.paint_stats().full_paints, before + 1);
    assert_eq!(frame, oracle_no_editor(&shell, 720, 360));
}

/// 内核侧造四类 DOM 变更：文本 / 属性 / 插入 / 删除。
fn apply_change(page: &mut Page, kind: usize) {
    let dom = page.dom_mut();
    let div = dom
        .descendants(dom.document())
        .find(|&node| dom.id(node) == Some("a"))
        .expect("#a 存在");
    let text_node = *dom.children(div).first().expect("#a 有文本子节点");
    match kind {
        0 => {
            dom.set_text(text_node, "Hello changed".to_string());
        }
        1 => {
            dom.set_attr(div, "style", "height:60px;background:#ddd".to_string());
        }
        2 => {
            let added = dom.alloc(NodeKind::Text(" inserted".to_string()));
            dom.append(div, added);
        }
        3 => {
            dom.detach(text_node);
        }
        _ => unreachable!("只有四类变更"),
    }
}

#[test]
fn 内核四类变更的区域重绘与全量逐像素相等() {
    let html = "<div id='a' style='height:60px;background:#eee'>Hello</div>\
                <div style='height:300px;background:#fff'></div>";
    for kind in 0..4 {
        let base = Page::load(html.as_bytes(), Viewport { width: 200.0, height: 100.0 }, &BitmapFont);
        let scroll = (0.0, 10.0);

        let mut oracle_page = base.clone();
        apply_change(&mut oracle_page, kind);
        oracle_page.relayout(&BitmapFont);
        let mut full = Canvas::new(200, 100);
        oracle_page.paint(&mut full, scroll, &BitmapFont, Color::WHITE);

        let mut changed = base.clone();
        apply_change(&mut changed, kind);
        let dirty_0 = changed.relayout_dirty(&BitmapFont);
        assert_ne!(dirty_0, Rect::ZERO, "第 {kind} 类变更必须产生脏区");

        let mut partial = Canvas::new(200, 100);
        base.paint(&mut partial, scroll, &BitmapFont, Color::WHITE);
        // 调用方按 D-82：relayout_dirty 是 scroll-0 视口，先 -scroll 还原当前视口。
        let region = dirty_0.translate(-scroll.0, -scroll.1);
        let painted = changed.repaint_region(&mut partial, scroll, &BitmapFont, Color::WHITE, region);
        assert_ne!(painted, Rect::ZERO, "第 {kind} 类变更必须真的落笔");
        assert_eq!(partial.rgba8(), full.rgba8(), "第 {kind} 类变更区域重绘与全量不一致");
    }
}

#[test]
fn 命令行入口保持全量且未被增量化() {
    let main = std::fs::read_to_string(Path::new(ROOT).join("src/main.rs")).expect("读 main.rs");
    assert!(main.contains("page.paint("), "CLI 仍必须一次性全量绘制");
    assert!(!main.contains("render_incremental"), "CLI 不在本轮增量范围");
}
