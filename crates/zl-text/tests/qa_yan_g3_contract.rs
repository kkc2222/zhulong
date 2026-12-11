//! QA（严过关）第三组公开契约冻结验证（C6 / D-94）。
//!
//! ① 自写最小 `TextEngine`（只实现三老方法）确认原样编译；
//! ② `ShapedGlyph` 字段集合冻结（六字段 struct literal + 解构必须编译）；
//! ③ `Cmap::glyph()` 对 tiny 夹具逐值不变、`glyph_index('中')==0`；
//! ④ 旧 advance 数值逐条不变（默认无 GPOS 路径）。

#![forbid(unsafe_code)]

#[path = "support/tiny_font.rs"]
#[allow(dead_code)]
mod tiny_font;

use std::sync::Arc;

use zl_geom::Color;
use zl_text::{Cmap, FontMetrics, PixelSink, ShapedGlyph, SharedTextEngine, Sfnt, TextEngine, TextStyle, TrueTypeFont};

/// 只实现三个老方法的最小引擎；任何新的必填 trait 方法都会让本文件编译失败。
struct Minimal;
impl TextEngine for Minimal {
    fn metrics(&self, _: f32) -> FontMetrics {
        FontMetrics { ascent: 0.0, descent: 0.0, line_gap: 0.0 }
    }
    fn advance(&self, text: &str, _: f32) -> f32 {
        text.chars().count() as f32
    }
    fn draw(&self, _: &mut dyn PixelSink, _: &str, _: f32, _: f32, _: f32, _: Color) {}
}

#[test]
fn minimal_engine_compiles_and_uses_default_styled_and_shape() {
    let engine = Minimal;
    let mut buffer = [0u8; 4];
    assert_eq!(engine.advance("ab中", 16.0), 3.0);
    // 默认 draw_styled 转调 draw；默认 shape 每字符一个字形、glyph=None。
    let shaped = engine.shape("ab中", 16.0);
    assert_eq!(shaped.len(), 3);
    assert!(shaped.iter().all(|g| g.glyph.is_none()));
    assert_eq!(shaped.iter().map(|g| g.advance).sum::<f32>(), engine.advance("ab中", 16.0));
    assert_eq!(shaped[2].ch, '中');
    assert_eq!(shaped[2].cluster, 2, "cluster 是字节偏移");
    let _ = buffer;
    let shared: SharedTextEngine = Arc::new(Minimal) as SharedTextEngine;
    assert_eq!(shared.advance("x", 10.0), 1.0);
}

#[test]
fn shaped_glyph_field_set_is_frozen() {
    // 六字段 struct literal 必须编译；字段增删都会破坏此处。
    let g = ShapedGlyph { cluster: 3, ch: '中', glyph: Some(4), advance: 800.0, x_offset: -1.5, y_offset: 2.5 };
    let ShapedGlyph { cluster, ch, glyph, advance, x_offset, y_offset } = g;
    assert_eq!((cluster, ch, glyph, advance, x_offset, y_offset), (3, '中', Some(4), 800.0, -1.5, 2.5));
    // TextStyle 字段冻结：只有 weight。
    let style = TextStyle { weight: 700 };
    assert!(style.is_bold());
    assert_eq!(TextStyle::NORMAL.weight, 400);
}

#[test]
fn cmap_glyph_values_and_frozen_advance_assertions_hold() {
    let sfnt = Sfnt::from_bytes(tiny_font::build_tiny()).expect("tiny sfnt");
    let cmap = Cmap::parse(sfnt.table(b"cmap").expect("cmap")).expect("parse");
    for (ch, gid) in [('A', 1), ('V', 2), ('Ä', 3), ('■', 4), ('a', 5), ('b', 6), ('d', 7), ('中', 0)] {
        assert_eq!(cmap.glyph(ch), gid, "cmap 逐值冻结：{ch}");
    }
    let font = TrueTypeFont::from_bytes(tiny_font::build_tiny()).expect("tiny font");
    assert_eq!(font.glyph_index('中'), 0);
    // 默认无 GPOS 路径（tiny 夹具没有 GPOS 表）旧数值逐条不变。
    assert_eq!(font.advance("AV", 1000.0), 1850.0);
    assert_eq!(font.advance("VA", 1000.0), 2000.0);
    assert_eq!(font.advance("AVA", 1000.0), 2850.0);
    assert_eq!(font.advance("AAV", 1000.0), 2850.0);
    assert_eq!(font.advance("A V", 1000.0), 2600.0);
    assert_eq!(font.advance("AVAV", 1000.0), 3700.0);
    assert_eq!(font.advance("中", 1000.0), 600.0);
    assert_eq!(font.shape("AV", 1000.0).iter().map(|g| g.advance).collect::<Vec<_>>(), [850.0, 1000.0]);
    assert_eq!(font.metrics(10.0).normal_line_height(), 15.5);
}
