//! 第三组字体回退链工程师自测：单元素等价、按字符回退、来源验证、
//! 链防护、不变量 fuzz、TTC / CFF 协同。
//!
//! 所有夹具在 `support/g3_fixture.rs` 独立生成，冻结的 `tiny.ttf` 与
//! `tiny_font.rs` 一行不改。

#![forbid(unsafe_code)]

#[path = "support/tiny_font.rs"]
#[allow(dead_code)]
mod tiny_font;

#[path = "support/g3_fixture.rs"]
#[allow(dead_code)]
mod g3_fixture;

#[path = "support/qa_m3_p03_fixture.rs"]
#[allow(dead_code)]
mod p03_fixture;

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use zl_geom::Color;
use zl_text::{FontFallbackChain, FontMetrics, PixelSink, SharedTextEngine, ShapedGlyph, TextEngine, TextStyle, TrueTypeFont};

const BLACK: Color = Color::rgb8(0, 0, 0);

fn tiny() -> SharedTextEngine {
    Arc::new(TrueTypeFont::from_bytes(tiny_font::build_tiny()).expect("加载 Tiny 夹具")) as SharedTextEngine
}

fn cjk() -> SharedTextEngine {
    Arc::new(TrueTypeFont::from_bytes(g3_fixture::build_cjk()).expect("加载 Tiny-CJK 夹具")) as SharedTextEngine
}

/// 记录 blit 序列与总墨量；用整数/浮点混合元组便于与整串绘制逐项比对。
#[derive(Default, Clone, Debug)]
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

/// 只计 `advance` 的计数代理；`shape` 直接转发，避免默认实现把代理计数放大。
struct AdvanceProbe {
    inner: SharedTextEngine,
    advances: AtomicU64,
}

impl AdvanceProbe {
    fn new(inner: SharedTextEngine) -> Self {
        Self { inner, advances: AtomicU64::new(0) }
    }

    fn calls(&self) -> u64 {
        self.advances.load(Ordering::Relaxed)
    }
}

impl TextEngine for AdvanceProbe {
    fn metrics(&self, font_size: f32) -> FontMetrics {
        self.inner.metrics(font_size)
    }
    fn advance(&self, text: &str, font_size: f32) -> f32 {
        self.advances.fetch_add(1, Ordering::Relaxed);
        self.inner.advance(text, font_size)
    }
    fn draw(&self, sink: &mut dyn PixelSink, text: &str, x: f32, baseline: f32, font_size: f32, color: Color) {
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
        self.inner.draw_styled(sink, text, x, baseline, font_size, color, style);
    }
    fn shape(&self, text: &str, font_size: f32) -> Vec<ShapedGlyph> {
        self.inner.shape(text, font_size)
    }
}

/// 两枚 face 的 cmap 互补的 TTC：face0 映射 `A`，face1 映射 `中`。
fn ttc_complementary() -> Vec<u8> {
    let rebase = |font: &[u8], base: u32| -> Vec<u8> {
        let mut copy = font.to_vec();
        let count = u16::from_be_bytes([copy[4], copy[5]]) as usize;
        for index in 0..count {
            let at = 12 + index * 16 + 8;
            let offset = u32::from_be_bytes([copy[at], copy[at + 1], copy[at + 2], copy[at + 3]]) + base;
            copy[at..at + 4].copy_from_slice(&offset.to_be_bytes());
        }
        copy
    };

    let mut latin = tiny_font::tiny_spec();
    latin.cmap = vec![(0x41, 1)];
    let mut han = tiny_font::tiny_spec();
    han.cmap = vec![(0x4E2D, 4)];
    han.glyphs[4] = tiny_font::GlyphDef::Simple {
        advance: 800,
        contours: vec![vec![(0, 0, true), (200, 0, true), (200, 200, true), (0, 200, true)]],
    };
    let first = tiny_font::build(&latin, 0);
    let second = tiny_font::build(&han, 0);
    let mut ttc = Vec::new();
    ttc.extend_from_slice(b"ttcf");
    ttc.extend_from_slice(&0x0001_0000u32.to_be_bytes());
    ttc.extend_from_slice(&2u32.to_be_bytes());
    ttc.extend_from_slice(&(20u32 + first.len() as u32).to_be_bytes());
    ttc.extend_from_slice(&20u32.to_be_bytes());
    ttc.extend(rebase(&first, 20));
    ttc.extend(rebase(&second, 20 + first.len() as u32));
    ttc
}

// ---------------------------------------------------------------- T01：单元素等价与防护

#[test]
fn single_font_chain_matches_direct_engine_on_all_five_methods() {
    let direct = tiny();
    let chain = FontFallbackChain::new(vec![Arc::clone(&direct)]);
    assert_eq!(chain.len(), 1);
    for size in [10.0, 16.0, 100.0] {
        assert_eq!(chain.metrics(size), direct.metrics(size));
        assert_eq!(chain.advance("AV 中a", size), direct.advance("AV 中a", size));
        assert_eq!(
            chain.shape("AV 中a", size).into_iter().collect::<Vec<_>>(),
            direct.shape("AV 中a", size).into_iter().collect::<Vec<_>>()
        );
        for text in ["", "A", "AV中", "a中 d"] {
            let mut expected = Recorder::default();
            let mut actual = Recorder::default();
            direct.draw_styled(&mut expected, text, 3.0, 40.0, size, BLACK, TextStyle::BOLD);
            chain.draw_styled(&mut actual, text, 3.0, 40.0, size, BLACK, TextStyle::BOLD);
            assert_eq!(actual.0, expected.0, "单元素链绘制逐 blit 等价：{text}");
            let mut expected_draw = Recorder::default();
            let mut actual_draw = Recorder::default();
            direct.draw(&mut expected_draw, text, 0.0, 20.0, size, BLACK);
            chain.draw(&mut actual_draw, text, 0.0, 20.0, size, BLACK);
            assert_eq!(actual_draw.0, expected_draw.0);
        }
    }
}

#[test]
fn malformed_chains_are_bounded_and_never_panic() {
    let empty = FontFallbackChain::new(Vec::new());
    assert!(empty.is_fallback_only());
    assert_eq!(empty.len(), 1);

    let one = tiny();
    let duplicate = FontFallbackChain::new(vec![Arc::clone(&one), Arc::clone(&one)]);
    assert_eq!(duplicate.len(), 1, "按 Arc 身份去重");

    let many: Vec<SharedTextEngine> = (0..12).map(|_| cjk()).collect();
    let truncated = FontFallbackChain::new(many);
    assert_eq!(truncated.len(), 8, "链长上限 8");

    // 两枚字体都没有中文：有限步回链首 .notdef，不空串、不重画多个方框。
    let second = Arc::new(TrueTypeFont::from_bytes(p03_fixture::build_glyf_font()).unwrap()) as SharedTextEngine;
    let all_missing = FontFallbackChain::new(vec![tiny(), second]);
    assert_eq!(all_missing.advance("中", 1000.0), 600.0);
    let shaped = all_missing.shape("中", 1000.0);
    assert_eq!(shaped.len(), 1);
    assert_eq!(shaped[0].glyph, Some(0));

    let result = catch_unwind(AssertUnwindSafe(|| {
        let mut sink = Recorder::default();
        for size in [f32::NAN, f32::INFINITY, 0.0, -1.0] {
            assert!(!chain_number_is_nan(&truncated, size));
            truncated.draw(&mut sink, "中A", 0.0, 10.0, size, BLACK);
            assert!(truncated.shape("中A", size).iter().all(|g| g.advance.is_finite()));
        }
        truncated.font_runs("", 10.0);
        empty.advance("A中", 10.0);
    }));
    assert!(result.is_ok(), "畸形参数下不得 panic");
}

fn chain_number_is_nan(chain: &FontFallbackChain, size: f32) -> bool {
    chain.advance("A中", size).is_nan()
}

// ---------------------------------------------------------------- T02：按字符回退

#[test]
fn numeric_contract_a3_a4_a5() {
    let chain = FontFallbackChain::new(vec![tiny(), cjk()]);
    assert_eq!(chain.advance("中", 1000.0), 800.0, "A3");
    assert_eq!(chain.advance("A中", 1000.0), 1800.0, "A4：跨字体边界无字距");
    let glyphs: Vec<Option<u16>> = chain.shape("中A", 1000.0).into_iter().map(|g| g.glyph).collect();
    assert_eq!(glyphs, [Some(4), Some(1)], "A5");
    // 单字体断言保持冻结
    let direct = TrueTypeFont::from_bytes(tiny_font::build_tiny()).unwrap();
    assert_eq!(direct.glyph_index('中'), 0);
    assert_eq!(direct.advance("中", 1000.0), 600.0);
}

#[test]
fn runs_are_contiguous_and_expose_font_source() {
    let chain = FontFallbackChain::new(vec![tiny(), cjk()]);
    assert_eq!(
        chain.font_runs("A中A中中", 1000.0),
        vec![
            zl_text::FontRunInfo { font_index: 0, start: 0, end: 1 },
            zl_text::FontRunInfo { font_index: 1, start: 1, end: 4 },
            zl_text::FontRunInfo { font_index: 0, start: 4, end: 5 },
            zl_text::FontRunInfo { font_index: 1, start: 5, end: 11 },
        ]
    );
    let shaped = chain.shape("中A", 1000.0);
    assert_eq!(shaped.iter().map(|g| g.cluster).collect::<Vec<_>>(), [0, 3]);
}

#[test]
fn family_order_changes_which_font_wins() {
    let first = cjk();
    let second = Arc::new(TrueTypeFont::from_bytes(g3_fixture::build_other_cjk()).unwrap()) as SharedTextEngine;
    let ab = FontFallbackChain::new(vec![Arc::clone(&first), Arc::clone(&second)]);
    let ba = FontFallbackChain::new(vec![Arc::clone(&second), Arc::clone(&first)]);
    assert_eq!(ab.advance("中", 1000.0), 800.0);
    assert_eq!(ba.advance("中", 1000.0), 900.0);
    assert_eq!(ab.shape("中", 1000.0)[0].glyph, Some(4));
    assert_eq!(ba.shape("中", 1000.0)[0].glyph, Some(5));
    // 未知家族等价于缺字：链构造不会 panic，选中的仍是能画字的那枚。
    assert_eq!(ab.advance("中q", 1000.0), 800.0 + 600.0, "两字体都不映射 q，回链首 .notdef");
}

#[test]
fn glyph_probe_confirms_advance_uses_only_the_selected_engine() {
    let main = Arc::new(AdvanceProbe::new(tiny()));
    let han = Arc::new(AdvanceProbe::new(cjk()));
    let chain = FontFallbackChain::new(vec![Arc::clone(&main) as SharedTextEngine, Arc::clone(&han) as SharedTextEngine]);
    assert_eq!(chain.advance("中", 1000.0), 800.0);
    assert_eq!(main.calls(), 0, "主字体没有参与 '中' 的量宽");
    assert_eq!(han.calls(), 1, "次字体量宽一次");
    let _ = chain.font_runs("中", 1000.0);
    assert_eq!(han.calls(), 1, "来源查询不再重复量宽");
}

#[test]
fn per_character_ink_matches_whole_string_within_two_percent() {
    let chain = FontFallbackChain::new(vec![tiny(), cjk()]);
    let mut whole = Recorder::default();
    chain.draw(&mut whole, "A中A", 0.0, 100.0, 20.0, BLACK);
    let mut parts = Recorder::default();
    let mut pen = 0.0;
    for ch in "A中A".chars() {
        let piece = ch.to_string();
        chain.draw(&mut parts, &piece, pen, 100.0, 20.0, BLACK);
        pen += chain.advance(&piece, 20.0);
    }
    let tolerance = 0.02 * parts.ink().max(1.0);
    assert!((whole.ink() - parts.ink()).abs() <= tolerance, "整串墨量 {} vs 逐字 {}", whole.ink(), parts.ink());
}

/// 确定性 LCG 生成文本，覆盖回退边界与单/多字体混排。
#[test]
fn advance_equals_sum_of_shape_advance_for_all_chain_fixtures() {
    let chains = [
        FontFallbackChain::new(vec![tiny()]),
        FontFallbackChain::new(vec![tiny(), cjk()]),
        FontFallbackChain::new(vec![cjk(), tiny()]),
    ];
    let alphabet = ['A', 'V', '中', 'a', ' ', '■'];
    let mut seed = 0x2545_F491_4F6C_DD1Du64;
    for size in [8.0, 12.0, 100.0] {
        for _ in 0..120 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let length = 1 + (seed >> 33) as usize % 6;
            let mut text = String::new();
            for _ in 0..length {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                text.push(alphabet[(seed >> 33) as usize % alphabet.len()]);
            }
            for chain in &chains {
                let shaped: Vec<ShapedGlyph> = chain.shape(&text, size);
                let sum: f32 = shaped.iter().map(|g| g.advance).sum();
                assert!((chain.advance(&text, size) - sum).abs() < 1e-3 * size, "文本 {text:?} 字号 {size}");
            }
        }
    }
}

// ---------------------------------------------------------------- T05：TTC / CFF 协同

#[test]
fn ttc_faces_and_cff_font_work_as_chain_elements() {
    let ttc: Arc<[u8]> = ttc_complementary().into();
    let face0 = Arc::new(TrueTypeFont::from_face(Arc::clone(&ttc), 0).unwrap()) as SharedTextEngine;
    let face1 = Arc::new(TrueTypeFont::from_face(Arc::clone(&ttc), 1).unwrap()) as SharedTextEngine;
    let chain = FontFallbackChain::new(vec![face0, face1]);
    assert_eq!(chain.shape("中", 1000.0)[0].glyph, Some(4));
    assert_eq!(chain.advance("中", 1000.0), 800.0);
    assert_eq!(chain.advance("A", 1000.0), 1000.0);
    let sum: f32 = chain.shape("A中", 1000.0).iter().map(|g| g.advance).sum();
    assert_eq!(chain.advance("A中", 1000.0), sum);

    let cff_bytes = p03_fixture::build_otto_font();
    assert!(zl_text::family_names(&cff_bytes).iter().any(|name| name == "QaCidFixture"));
    let cff = Arc::new(TrueTypeFont::from_bytes(cff_bytes.clone()).unwrap()) as SharedTextEngine;
    let standalone = TrueTypeFont::from_bytes(cff_bytes).unwrap();
    let mixed = FontFallbackChain::new(vec![tiny(), Arc::clone(&cff)]);
    assert_eq!(mixed.glyph_index_probe('B'), 2, "CFF 面提供 B 字形");
    assert_eq!(mixed.advance("B", 1000.0), standalone.advance("B", 1000.0));
    assert_eq!(mixed.advance("AB", 1000.0), 1600.0);
    let sum: f32 = mixed.shape("AB", 1000.0).iter().map(|g| g.advance).sum();
    assert_eq!(mixed.advance("AB", 1000.0), sum);
}

/// 链没有 glyph_index 方法（不扩公开接口），这里用 `shape` 的加法式结果读来源。
trait GlyphIndexProbe {
    fn glyph_index_probe(&self, ch: char) -> u16;
}

impl GlyphIndexProbe for FontFallbackChain {
    fn glyph_index_probe(&self, ch: char) -> u16 {
        self.shape(&ch.to_string(), 1000.0).first().and_then(|g| g.glyph).unwrap_or(0)
    }
}
