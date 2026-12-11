//! QA（严过关）第三组回退链独立对抗验证：三路径漂移证伪（D-92/D-103）。
//!
//! 自造两枚字体 Yan-Latin / Yan-Han（数值与结构均不同于工程师样例），
//! 断言 advance == Σshape（fuzz 多文本/多字号），并用计数代理证明
//! draw/draw_styled 确实委托给正确字体、跨字体边界字距为 0。

#![forbid(unsafe_code)]

#[path = "support/qa_yan_g3_fixture.rs"]
#[allow(dead_code)]
mod yan;

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicU64, Ordering};

use zl_geom::Color;
use zl_text::{FontFallbackChain, FontMetrics, FontRunInfo, PixelSink, SharedTextEngine, ShapedGlyph, TextEngine, TextStyle, TrueTypeFont};

const BLACK: Color = Color::rgb8(0, 0, 0);

fn latin() -> SharedTextEngine {
    Arc::new(TrueTypeFont::from_bytes(yan::build_latin_y()).expect("Yan-Latin")) as SharedTextEngine
}

fn han() -> SharedTextEngine {
    Arc::new(TrueTypeFont::from_bytes(yan::build_han_y()).expect("Yan-Han")) as SharedTextEngine
}

fn other() -> SharedTextEngine {
    Arc::new(TrueTypeFont::from_bytes(yan::build_other_y()).expect("Yan-Other")) as SharedTextEngine
}

/// 记录 blit 与墨量。
#[derive(Default)]
struct Recorder(Vec<(i32, i32, usize, usize, f32)>);
impl Recorder {
    fn ink(&self) -> f32 {
        self.0.iter().map(|item| item.4).sum()
    }
}
impl PixelSink for Recorder {
    fn fill_rect(&mut self, _: f32, _: f32, _: f32, _: f32, _: Color) {}
    fn blit_mask(&mut self, mask: &[u8], width: usize, height: usize, x: i32, y: i32, _: Color) {
        self.0.push((x, y, width, height, mask.iter().map(|&m| f32::from(m)).sum::<f32>() / 255.0));
    }
}

/// 只数 fill_rect 的接收器，用于空链塞 BitmapFont 的出字断言。
#[derive(Default)]
struct RectCounter(usize);
impl PixelSink for RectCounter {
    fn fill_rect(&mut self, _: f32, _: f32, _: f32, _: f32, _: Color) {
        self.0 += 1;
    }
    fn blit_mask(&mut self, _: &[u8], _: usize, _: usize, _: i32, _: i32, _: Color) {}
}

/// 独立计数代理：分别记录 advance 与 draw_styled 收到的文本切片。
struct GlyphProbe {
    inner: SharedTextEngine,
    advances: AtomicU64,
    drawn: Mutex<Vec<String>>,
}
impl GlyphProbe {
    fn new(inner: SharedTextEngine) -> Self {
        Self { inner, advances: AtomicU64::new(0), drawn: Mutex::new(Vec::new()) }
    }
    fn advance_calls(&self) -> u64 {
        self.advances.load(Ordering::Relaxed)
    }
    fn drawn_texts(&self) -> Vec<String> {
        self.drawn.lock().expect("锁").clone()
    }
}
impl TextEngine for GlyphProbe {
    fn metrics(&self, size: f32) -> FontMetrics {
        self.inner.metrics(size)
    }
    fn advance(&self, text: &str, size: f32) -> f32 {
        self.advances.fetch_add(1, Ordering::Relaxed);
        self.inner.advance(text, size)
    }
    fn draw(&self, sink: &mut dyn PixelSink, text: &str, x: f32, y: f32, size: f32, color: Color) {
        self.inner.draw(sink, text, x, y, size, color);
    }
    fn draw_styled(&self, sink: &mut dyn PixelSink, text: &str, x: f32, y: f32, size: f32, color: Color, style: TextStyle) {
        self.drawn.lock().expect("锁").push(text.to_string());
        self.inner.draw_styled(sink, text, x, y, size, color, style);
    }
    fn shape(&self, text: &str, size: f32) -> Vec<ShapedGlyph> {
        self.inner.shape(text, size)
    }
}

#[test]
fn my_own_numeric_contract_and_cross_font_boundary_has_zero_kerning() {
    let chain = FontFallbackChain::new(vec![latin(), han()]);
    // A(1000) + 中(750) = 1750；Yan-Han 的 kern (1,4)=−500 绝不能套到 A(gid1) 上。
    assert_eq!(chain.advance("中", 1000.0), 750.0);
    assert_eq!(chain.advance("A中", 1000.0), 1750.0, "跨字体边界字距必须为 0");
    assert_eq!(chain.advance("A", 1000.0), 1000.0, "首字体有字不换");
    // 段内 kern 仍生效：中文同为 Yan-Han，(4,5)=−60 → 750−60+850=1540。
    assert_eq!(chain.advance("中文", 1000.0), 1540.0, "段内 kern 仍生效");
    assert_eq!(chain.shape("中A", 1000.0).iter().map(|g| g.glyph).collect::<Vec<_>>(), [Some(4), Some(1)]);
    assert_eq!(chain.shape("中A", 1000.0).iter().map(|g| g.cluster).collect::<Vec<_>>(), [0, 3]);
    // 单字体 Yan-Latin 的冻结行为仍在：AV 旧 kern −120。
    let direct = TrueTypeFont::from_bytes(yan::build_latin_y()).unwrap();
    assert_eq!(direct.glyph_index('中'), 0);
    assert_eq!(direct.advance("中", 1000.0), 600.0);
    assert_eq!(direct.advance("AV", 1000.0), 1880.0);
}

#[test]
fn runs_expose_source_and_family_order_swaps_winner() {
    let chain = FontFallbackChain::new(vec![latin(), han()]);
    assert_eq!(
        chain.font_runs("A中文字A", 1000.0),
        vec![
            FontRunInfo { font_index: 0, start: 0, end: 1 },
            FontRunInfo { font_index: 1, start: 1, end: 10 },
            FontRunInfo { font_index: 0, start: 10, end: 11 },
        ]
    );
    let ab = FontFallbackChain::new(vec![han(), other()]);
    let ba = FontFallbackChain::new(vec![other(), han()]);
    assert_eq!(ab.advance("中", 1000.0), 750.0);
    assert_eq!(ba.advance("中", 1000.0), 950.0);
    assert_eq!(ab.shape("中", 1000.0)[0].glyph, Some(4));
    assert_eq!(ba.shape("中", 1000.0)[0].glyph, Some(5));
    // 未知家族等价缺字：两字体都不映射 q → 回链首 .notdef，不 panic。
    assert_eq!(ab.advance("中q", 1000.0), 750.0 + 600.0);
}

#[test]
fn glyph_probe_proves_advance_and_draw_delegate_to_correct_font() {
    let main = Arc::new(GlyphProbe::new(latin()));
    let han_probe = Arc::new(GlyphProbe::new(han()));
    let chain = FontFallbackChain::new(vec![Arc::clone(&main) as SharedTextEngine, Arc::clone(&han_probe) as SharedTextEngine]);

    // 缺字换字体：'中' 只在次字体量宽一次，主字体 0 次。
    assert_eq!(chain.advance("中", 1000.0), 750.0);
    assert_eq!(main.advance_calls(), 0, "主字体没有参与 '中' 的量宽");
    assert_eq!(han_probe.advance_calls(), 1, "次字体量宽一次");

    // 首字体有字不换：'A' 只在主字体量宽。
    assert_eq!(chain.advance("A", 1000.0), 1000.0);
    assert_eq!(main.advance_calls(), 1);
    assert_eq!(han_probe.advance_calls(), 1, "次字体没有新增量宽");

    // draw_styled 委托：混排串里主字体只收到 "A"，次字体只收到 "中"。
    let mut sink = Recorder::default();
    chain.draw_styled(&mut sink, "A中", 0.0, 100.0, 20.0, BLACK, TextStyle::BOLD);
    assert_eq!(main.drawn_texts(), vec!["A".to_string()]);
    assert_eq!(han_probe.drawn_texts(), vec!["中".to_string()]);

    // 来源查询 font_runs 不再触发量宽/绘制。
    let before_main = main.advance_calls();
    let before_han = han_probe.advance_calls();
    let _ = chain.font_runs("中", 1000.0);
    assert_eq!(main.advance_calls(), before_main);
    assert_eq!(han_probe.advance_calls(), before_han);
}

#[test]
fn chain_guards_clamp_dedup_and_finite_notdef_fallback() {
    // 9 个不同身份 → 夹到 8。
    let many: Vec<SharedTextEngine> = (0..9).map(|_| han()).collect();
    assert_eq!(FontFallbackChain::new(many).len(), 8, "链长上限 8");
    // 重复身份去重。
    let one = latin();
    let same = Arc::clone(&one);
    assert_eq!(FontFallbackChain::new(vec![one, same]).len(), 1);
    // 全 .notdef 链：有限步回链首，不空串、不重画多个方框。
    let plain = Arc::new(TrueTypeFont::from_bytes(yan::build_no_gpos_y()).unwrap()) as SharedTextEngine;
    let all_missing = FontFallbackChain::new(vec![latin(), plain, han()]);
    // han 有 '中'，所以这里用一个都缺的字 'q'。
    assert_eq!(all_missing.advance("q", 1000.0), 600.0);
    let shaped = all_missing.shape("q", 1000.0);
    assert_eq!(shaped.len(), 1);
    assert_eq!(shaped[0].glyph, Some(0));

    // 空链塞 BitmapFont 正常出字（点阵用 fill_rect）。
    let empty = FontFallbackChain::new(Vec::new());
    assert!(empty.is_fallback_only());
    assert_eq!(empty.len(), 1);
    let mut counter = RectCounter::default();
    empty.draw(&mut counter, "A", 0.0, 20.0, 16.0, BLACK);
    assert!(counter.0 > 0, "空链兜底点阵字体应绘制出可见像素");

    // 畸形参数不 panic、不 NaN。
    let result = catch_unwind(AssertUnwindSafe(|| {
        let mut sink = Recorder::default();
        for size in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.0, -1.0] {
            assert!(!FontFallbackChain::new(vec![latin(), han()]).advance("A中", size).is_nan());
            let _ = FontFallbackChain::new(vec![latin(), han()]).shape("A中", size);
            let _ = FontFallbackChain::new(vec![latin(), han()]).font_runs("A中", size);
            FontFallbackChain::new(vec![latin(), han()]).draw(&mut sink, "A中", f32::NAN, 10.0, size, BLACK);
        }
    }));
    assert!(result.is_ok(), "畸形链参数下不得 panic");
}

#[test]
fn advance_equals_sum_of_shape_across_fuzz_texts_sizes_and_chains() {
    let chains = [
        FontFallbackChain::new(vec![latin()]),
        FontFallbackChain::new(vec![latin(), han()]),
        FontFallbackChain::new(vec![han(), latin()]),
        FontFallbackChain::new(vec![latin(), han(), other()]),
    ];
    let alphabet = ['A', 'V', 'd', '中', '文', '字', 'a', ' '];
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    for &size in &[8.0, 12.0, 100.0, 1000.0] {
        for _ in 0..150 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let len = 1 + (seed >> 33) as usize % 7;
            let mut text = String::new();
            for _ in 0..len {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                text.push(alphabet[(seed >> 33) as usize % alphabet.len()]);
            }
            for chain in &chains {
                let shaped: Vec<ShapedGlyph> = chain.shape(&text, size);
                let sum: f32 = shaped.iter().map(|g| g.advance).sum();
                assert!((chain.advance(&text, size) - sum).abs() < 1e-3 * size, "文本 {text:?} 字号 {size}");
                // cluster 必须单调递增且落在字节边界。
                let mut prev = 0usize;
                for glyph in &shaped {
                    assert!(glyph.cluster >= prev, "cluster 不单调：{text:?}");
                    assert!(text.is_char_boundary(glyph.cluster), "cluster 不在字符边界：{text:?}");
                    prev = glyph.cluster;
                }
            }
        }
    }
}

#[test]
fn per_character_ink_matches_whole_string_within_two_percent() {
    let chain = FontFallbackChain::new(vec![latin(), han()]);
    let mut whole = Recorder::default();
    chain.draw(&mut whole, "A中A文", 0.0, 100.0, 20.0, BLACK);
    let mut parts = Recorder::default();
    let mut pen = 0.0;
    for ch in "A中A文".chars() {
        let piece = ch.to_string();
        chain.draw(&mut parts, &piece, pen, 100.0, 20.0, BLACK);
        pen += chain.advance(&piece, 20.0);
    }
    let tolerance = 0.02 * parts.ink().max(1.0);
    assert!((whole.ink() - parts.ink()).abs() <= tolerance, "整串墨量 {} vs 逐字 {}", whole.ink(), parts.ink());
}
