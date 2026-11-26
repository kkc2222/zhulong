//! 夹具字体 `tests/fixtures/tiny.ttf`：入库文件与生成器一致，并且能作为文本引擎工作。

#[path = "support/tiny_font.rs"]
#[allow(dead_code)]
mod tiny_font;

use zl_text::{BitmapFont, ShapedGlyph, TextEngine, TrueTypeFont};

/// 入库的夹具：由 `cargo run -p zl-text --example gen_tiny_fixture` 生成，见 `tests/support/tiny_font.rs`。
const TINY_TTF: &[u8] = include_bytes!("fixtures/tiny.ttf");

#[test]
fn committed_fixture_matches_generator() {
    assert_eq!(TINY_TTF, tiny_font::build_tiny().as_slice(), "夹具与生成器不一致，请重新运行 gen_tiny_fixture");
}

#[test]
fn fixture_is_a_working_text_engine() {
    let font = TrueTypeFont::from_bytes(TINY_TTF.to_vec()).expect("加载夹具");
    assert_eq!(font.family_name().as_deref(), Some("Tiny"));
    assert_eq!(font.glyph_index('A'), 1);
    assert_eq!(font.advance("AV", 100.0), 185.0);
    assert_eq!(font.advance("VA", 100.0), 200.0);
    assert_eq!(font.advance("AV", 100.0), font.shape("AV", 100.0).iter().map(|g: &ShapedGlyph| g.advance).sum::<f32>());
    let metrics = font.metrics(10.0);
    assert_eq!((metrics.ascent, metrics.descent, metrics.line_gap), (12.0, 3.0, 0.5));
}

#[test]
fn trait_object_and_default_shape_stay_compatible() {
    let engine: zl_text::SharedTextEngine = std::sync::Arc::new(TrueTypeFont::from_bytes(TINY_TTF.to_vec()).unwrap());
    let engines: [&dyn TextEngine; 2] = [&*engine, &BitmapFont];
    for e in engines {
        let shaped = e.shape("AV 中", 12.0);
        assert_eq!(shaped.len(), 4);
        assert_eq!(shaped.last().unwrap().cluster, 3, "cluster 是字节偏移");
        assert!(e.advance("AV 中", 12.0) > 0.0);
        assert!(e.metrics(12.0).ascent > 0.0);
    }
    assert!(engine.shape("AV", 100.0)[0].glyph.is_some(), "TrueType 引擎给出字形编号");
    assert!(BitmapFont.shape("AV", 100.0)[0].glyph.is_none(), "点阵字体没有字形编号");
}
