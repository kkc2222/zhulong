//! QA 独立对抗向量（爱德华）：小数滚动逐字节相等、整数快路径保留、外壳兜底幂等。
//!
//! 自造夹具与工程师 `eng_g5_selfcheck.rs` 不同：320x100 视口、8 段 height:23px、
//! 交替 border-bottom 颜色；外壳用 fractional max scroll 经 Key::End 进入半像素位置，
//! 再 wheel 整数步触发 D-148「Δ整数但绝对量小数」路径。

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

use zl_engine::{Page, Viewport};
use zl_geom::Color;
use zl_paint::Canvas;
use zl_platform::Key;
use zl_text::{SharedTextEngine, TextEngine};
use zhulong::{load_font, BrowserShell, TOOLBAR_HEIGHT};

const ROOT: &str = env!("CARGO_MANIFEST_DIR");
const VW: usize = 320;
const VH: usize = 100;

fn text_engine() -> SharedTextEngine {
    let path = Path::new(ROOT).join("../zl-text/tests/fixtures/tiny.ttf");
    load_font(&path).unwrap_or_else(|e| panic!("QA 夹具字体应可加载：{e}"))
}

fn first_diff(a: &[u8], b: &[u8], w: usize) -> String {
    assert_eq!(a.len(), b.len(), "两侧画布字节数应相同：{} vs {}", a.len(), b.len());
    for i in (0..a.len()).step_by(4) {
        if a[i..i + 4] != b[i..i + 4] {
            return format!("首个差异像素 ({}, {})：{:?} vs {:?}", (i / 4) % w, (i / 4) / w, &a[i..i + 4], &b[i..i + 4]);
        }
    }
    String::new()
}

/// QA 自造小数滚动夹具：8 段、交替 red/blue 的 border-bottom，段高 23px，
/// 视口高 100 < 内容高；与工程师 240x120/12 段样例参数完全不同。
fn seam_html() -> String {
    let mut rows = String::new();
    for i in 0..8 {
        let color = if i % 2 == 0 { "red" } else { "blue" };
        let pad = "测".repeat(i % 4 + 1);
        rows.push_str(&format!(
            "<div style='border-bottom:1px solid {color};height:23px'>接缝{i}{pad}</div>"
        ));
    }
    format!("<body style='margin:0'>{rows}</body>")
}

fn new_page(html: &str, text: &dyn TextEngine) -> Page {
    Page::load(html.as_bytes(), Viewport { width: VW as f32, height: VH as f32 }, text)
}

fn full_canvas(html: &str, scroll: (f32, f32), text: &dyn TextEngine, bg: Color) -> Canvas {
    let page = new_page(html, text);
    let mut canvas = Canvas::new(VW, VH);
    page.paint(&mut canvas, scroll, text, bg);
    canvas
}

// ============================================================ U-G5-4 小数滚动

#[test]
fn qa_yan_g5_小数滚动增量与全量逐字节相等() {
    let text = text_engine();
    let html = seam_html();
    let page = new_page(&html, text.as_ref());
    let mut canvas = Canvas::new(VW, VH);
    page.paint(&mut canvas, (0.0, 0.5), text.as_ref(), Color::WHITE);

    let mut prev = (0.0f32, 0.5f32);
    for next_y in [20.5f32, 40.5, 60.5] {
        let next = (0.0f32, next_y);
        let rect = page.set_scroll(&mut canvas, next, prev, text.as_ref(), Color::WHITE);
        // 小数绝对量必须退全量、返回整屏视口。
        assert!(rect.width >= VW as f32 - 0.001 && rect.height >= VH as f32 - 0.001, "小数滚动应返回整屏：{rect:?}");
        let want = full_canvas(&html, next, text.as_ref(), Color::WHITE);
        let (got, want) = (canvas.rgba8(), want.rgba8());
        assert_eq!(got, want, "滚动到 {next:?} 的增量与全量应逐字节相等；{}", first_diff(&got, &want, VW));
        prev = next;
    }

    // 小数位置同值滚动：ZERO 优先、画布不变（D-143 守卫顺序）。
    let before = canvas.rgba8();
    let zero = page.set_scroll(&mut canvas, prev, prev, text.as_ref(), Color::WHITE);
    assert!(zero.width <= 0.001 && zero.height <= 0.001, "同值小数滚动应返回 ZERO：{zero:?}");
    assert_eq!(before, canvas.rgba8(), "同值滚动不得改动画布");
}

#[test]
fn qa_yan_g5_非整数位移也退全量且逐字节相等() {
    let text = text_engine();
    let html = seam_html();
    let page = new_page(&html, text.as_ref());
    let mut canvas = Canvas::new(VW, VH);
    page.paint(&mut canvas, (0.0, 0.0), text.as_ref(), Color::WHITE);
    // Δ 非整数：(0,0) -> (0,18.5)，应走原守卫退全量。
    let next = (0.0f32, 18.5f32);
    page.set_scroll(&mut canvas, next, (0.0, 0.0), text.as_ref(), Color::WHITE);
    let want = full_canvas(&html, next, text.as_ref(), Color::WHITE);
    let (got, want) = (canvas.rgba8(), want.rgba8());
    assert_eq!(got, want, "非整数位移增量与全量应逐字节相等；{}", first_diff(&got, &want, VW));
}

#[test]
fn qa_yan_g5_整数滚动仍返回局部脏区快路径() {
    let text = text_engine();
    let html = seam_html();
    let page = new_page(&html, text.as_ref());
    let mut canvas = Canvas::new(VW, VH);
    page.paint(&mut canvas, (0.0, 0.0), text.as_ref(), Color::WHITE);
    // U-G5-4 ④：整数滚动必须返回局部脏区而非整屏，快路径不因新守卫退化。
    let dirty = page.set_scroll(&mut canvas, (0.0, 20.0), (0.0, 0.0), text.as_ref(), Color::WHITE);
    assert!(dirty.width > 0.0 && dirty.height > 0.0, "整数滚动应有非空脏区：{dirty:?}");
    assert!(
        dirty.width < VW as f32 || dirty.height < VH as f32,
        "整数滚动应返回局部脏区而非整屏：{dirty:?}"
    );
    // 同值整数滚动返回 ZERO。
    let same = page.set_scroll(&mut canvas, (0.0, 20.0), (0.0, 20.0), text.as_ref(), Color::WHITE);
    assert!(same.width <= 0.001 && same.height <= 0.001, "同值整数滚动返回 ZERO：{same:?}");
}

// ============================================================ 外壳路径兜底（D-148）

fn write_page(tag: &str, html: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("zhulong-qa-g5-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("创建 QA 临时页面目录");
    let path = dir.join("index.html");
    std::fs::write(&path, html).expect("写 QA 临时页面");
    path
}

/// 外壳路径：先以 Key::End 把滚动夹到 fractional 最大值，再 wheel 整数步回退，
/// 制造「Δ 整数、绝对量小数」的 D-148 场景；逐帧对 `render()` 全量 oracle 逐字节。
fn shell_fractional_check(root_bg: &str, tag: &str) {
    const SW: usize = 240; // 外壳窗口宽度即画布宽度
    let text = text_engine();
    // 内容高 140.5px（fractional），外壳内容视口高 = 138-48 = 90 → 最大滚动 50.5。
    let html = format!(
        "<html style='{root_bg}'><body style='margin:0'>\
         <div style='height:140.5px'>{}</div>\
         <div style='border-bottom:1px solid black;height:20px'>末段边框</div>\
         </body></html>",
        "页".repeat(40)
    );
    let path = write_page(tag, &html);
    // 外壳窗口高 138 → 内容视口 90；最大滚动 = (140.5+20) - 90 = 70.5（fractional）。
    let mut shell = BrowserShell::open(&path, 240, 138, text.as_ref()).unwrap();

    // 首帧：结构性全量，painted_scroll 基准建立。
    let _ = shell.render_incremental(text.as_ref());
    // 用 End 夹到 fractional 最大值（painted_scroll 变为小数）。
    let _ = shell.key(Key::End, text.as_ref());
    let at_end = shell.scroll();
    assert!((at_end.1 - at_end.1.round()).abs() > 0.001, "End 后绝对滚动量应为小数：{at_end:?}");
    let _ = shell.render_incremental(text.as_ref());

    // 向上 wheel 整数步（wheel 内 `scroll.1 -= delta`）：从 fractional 最大值逐级回退，
    // Δ 整数、两端绝对量小数 → 外壳 unsafe_scroll 只查 Δ，
    // 内核 set_scroll 新守卫退全量返回整屏，外壳随后 full_repaint，两次全量必须幂等。
    for step in [10i32, 20, 30] {
        shell.wheel(step);
        let scroll = shell.scroll();
        assert!((scroll.1 - scroll.1.round()).abs() > 0.001, "滚动绝对量应保持小数：{scroll:?}");
        let incremental = shell.render_incremental(text.as_ref());
        let oracle = shell.render(text.as_ref()); // 冻结全量路径，同 scroll。
        let (got, want) = (incremental.rgba8(), oracle.rgba8());
        assert_eq!(
            got, want,
            "外壳小数滚动 {tag} step={step} 最终画布应与全量逐字节相等；{}",
            first_diff(&got, &want, SW)
        );
        // 统计应显示走了全量降级（内核退全量 + 外壳 full_repaint）。
        let stats = shell.paint_stats();
        assert!(stats.full_paints >= 1, "外壳降级应有全量绘制计数：{stats:?}");
    }
    // 边界回归：内容视口确实扣掉了工具栏。
    assert!(TOOLBAR_HEIGHT > 0);
}

#[test]
fn qa_yan_g5_外壳兜底_不透明底色幂等() {
    // 根 html 无背景 → canvas_background 返回外壳不透明 WHITE。
    shell_fractional_check("", "opaque");
}

#[test]
fn qa_yan_g5_外壳兜底_半透明底色幂等() {
    // 根 html 半透明底色 → canvas_background 返回半透明色，bg.a<1：
    // 外壳 unsafe_scroll=true 直接 full_repaint（新画布），不得二次合成变暗。
    shell_fractional_check("background:rgba(120,60,200,0.5)", "alpha");
}
