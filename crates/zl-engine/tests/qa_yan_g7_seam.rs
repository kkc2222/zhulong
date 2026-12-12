//! QA 独立对抗向量（批次 2 / U-G7-4、C8）：整数滚动接缝根治。
//!
//! 夹具完全自造，参数刻意不同于工程师的 240×100 / 6 段 / 31px：
//! 用 320×110 / 9 段 / 21px 与 27px 交替 / 边框宽度 1~3px 交替，
//! 并额外覆盖工程师样例缺失的「向上滚动」与「虚线相位」两类高风险路径。

#![forbid(unsafe_code)]

use zl_engine::{Page, Viewport};
use zl_geom::{Color, Rect};
use zl_paint::Canvas;
use zl_text::{BitmapFont, PixelSink};

const WIDTH: u32 = 320;
const HEIGHT: u32 = 110;

/// 自造交替色夹具：段高 21/27 交替，下边框宽 1/2/3 交替，上边框宽 1/2 交替。
fn alternating_html() -> String {
    let colors = ["#1a2b3c", "#4d5e6f", "#7a8b9c"];
    let mut rows = String::new();
    for index in 0..9 {
        let height = if index % 2 == 0 { 21 } else { 27 };
        let bottom_width = 1 + index % 3;
        let top_width = 1 + index % 2;
        let color = colors[index % 3];
        rows.push_str(&format!(
            "<div style='height:{height}px;border-top:{top_width}px solid #a1b2c3;border-bottom:{bottom_width}px solid {color}'>QA段{index}</div>"
        ));
    }
    format!("<body style='margin:0'>{rows}</body>")
}

/// 自造虚线夹具：四边不同样式，虚线相位跨脏区边界。
fn dashed_html() -> String {
    let mut rows = String::new();
    for index in 0..8 {
        let height = 18 + index % 4;
        rows.push_str(&format!(
            "<div style='height:{height}px;border-top:2px dashed #123456;border-bottom:2px dashed #654321;border-left:1px dotted #112233;border-right:1px dashed #445566'>虚{index}</div>"
        ));
    }
    format!("<body style='margin:0'>{rows}</body>")
}

fn fresh_page(html: &str) -> Page {
    Page::load(
        html.as_bytes(),
        Viewport { width: WIDTH as f32, height: HEIGHT as f32 },
        &BitmapFont,
    )
}

fn fresh_canvas(html: &str, scroll: (f32, f32)) -> Canvas {
    let page = fresh_page(html);
    let mut canvas = Canvas::new(WIDTH as usize, HEIGHT as usize);
    canvas.fill(Color::WHITE);
    page.paint(&mut canvas, scroll, &BitmapFont, Color::WHITE);
    canvas
}

/// FNV-1a 64 位：用于锁定全量 region=None 路径与改动前基线逐字节一致。
fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    for byte in bytes {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x100000001b3u64);
    }
    hash
}

fn first_diff(a: &[u8], b: &[u8]) -> String {
    for i in (0..a.len()).step_by(4) {
        if a[i..i + 4] != b[i..i + 4] {
            return format!(
                "首差 ({}, {})：{:?} vs {:?}",
                (i / 4) % WIDTH as usize,
                (i / 4) / WIDTH as usize,
                &a[i..i + 4],
                &b[i..i + 4]
            );
        }
    }
    String::new()
}

fn assert_incremental_equals_full(html: &str, steps: &[f32], start: f32, descending: bool) {
    let page = fresh_page(html);
    let mut canvas = fresh_canvas(html, (0.0, start));
    let mut current = start;
    for &step in steps {
        let next = if descending { current - step } else { current + step };
        let dirty = page.set_scroll(&mut canvas, (0.0, next), (0.0, current), &BitmapFont, Color::WHITE);
        assert!(dirty.width > 0.0 && dirty.height > 0.0, "整数档 {next} 应走局部快路径");
        let want = fresh_canvas(html, (0.0, next));
        let (got_bytes, want_bytes) = (canvas.rgba8(), want.rgba8());
        assert_eq!(
            got_bytes,
            want_bytes,
            "起始 {start} 到 {next} 的增量应逐字节等于全量；{}",
            first_diff(&got_bytes, &want_bytes)
        );
        current = next;
    }
}

#[test]
fn 自造交替边框夹具多档向下滚动增量等于全量() {
    let html = alternating_html();
    let page = fresh_page(&html);
    assert!(page.content_size().1 > HEIGHT as f32 + 40.0, "夹具内容应足够高");
    assert_incremental_equals_full(&html, &[1.0, 3.0, 7.0, 11.0, 20.0, 23.0, 31.0], 0.0, false);
}

#[test]
fn 自造交替边框夹具多档向上滚动增量等于全量() {
    let html = alternating_html();
    let page = fresh_page(&html);
    let max_scroll = page.clamp_scroll((0.0, 10000.0)).1;
    assert!(max_scroll > 40.0, "夹具应有可上滚空间");
    assert_incremental_equals_full(
        &html,
        &[1.0, 3.0, 7.0, 11.0, 20.0, 23.0, 31.0],
        max_scroll,
        true,
    );
}

#[test]
fn 非首帧起始位置的多档滚动仍逐字节相等() {
    let html = alternating_html();
    assert_incremental_equals_full(&html, &[5.0, 13.0, 29.0], 12.0, false);
    assert_incremental_equals_full(&html, &[2.0, 9.0, 17.0], 30.0, true);
}

#[test]
fn 虚线边框相位在向下滚动增量中逐字一致() {
    let html = dashed_html();
    assert_incremental_equals_full(&html, &[1.0, 3.0, 7.0, 11.0, 20.0, 23.0], 0.0, false);
}

#[test]
fn 虚线边框相位在向上滚动增量中逐字一致() {
    let html = dashed_html();
    let max_scroll = fresh_page(&html).clamp_scroll((0.0, 10000.0)).1;
    assert_incremental_equals_full(&html, &[1.0, 3.0, 7.0, 11.0, 20.0], max_scroll, true);
}

#[test]
fn 窄脏区重绘不得越界且不破坏虚线相位() {
    let html = dashed_html();
    let page = fresh_page(&html);
    let mut canvas = fresh_canvas(&html, (0.0, 13.0));
    let before = canvas.rgba8();
    let region = Rect::new(0.0, 24.0, WIDTH as f32, 7.0);
    // 先把脏区清成底色，模拟 set_scroll 的调用前置。
    canvas.fill_rect(region.x, region.y, region.width, region.height, Color::WHITE);
    let painted = page.repaint_region(&mut canvas, (0.0, 13.0), &BitmapFont, Color::WHITE, region);
    assert_eq!(painted, region);
    let after = canvas.rgba8();
    for y in 0..HEIGHT as usize {
        for x in 0..WIDTH as usize {
            let inside = (x as f32) >= region.x && (x as f32) < region.right()
                && (y as f32) >= region.y && (y as f32) < region.bottom();
            if inside {
                continue;
            }
            let i = (y * WIDTH as usize + x) * 4;
            assert_eq!(after[i..i + 4], before[i..i + 4], "脏区外 ({x},{y}) 被改写");
        }
    }
    // 脏区内必须与全量同源。
    let oracle = fresh_canvas(&html, (0.0, 13.0));
    let want = oracle.rgba8();
    for y in region.y as usize..region.bottom() as usize {
        for x in 0..WIDTH as usize {
            let i = (y * WIDTH as usize + x) * 4;
            assert_eq!(after[i..i + 4], want[i..i + 4], "脏区内 ({x},{y}) 与全量不一致");
        }
    }
}

#[test]
#[allow(non_snake_case)]
fn 全量region为None路径的字节指纹与改动前基线一致() {
    // 常量取自改动前基线 36fff6f 上同一自造夹具的全量绘制结果。
    // 由 QA 在基线 worktree 实跑导出，非实现方提供的数字。
    const BASELINE_FULL_HASH: u64 = 3128810966947808853;
    let html = alternating_html();
    let full = fresh_canvas(&html, (0.0, 23.0));
    let hash = fnv1a(&full.rgba8());
    assert_eq!(hash, BASELINE_FULL_HASH, "全量 region=None 路径字节必须与改动前基线一致");
}
