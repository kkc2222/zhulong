//! 第三组 GPOS 最小子集工程师自测：PairPos 与 kern 永不双算、
//! MarkToBase 锚点坐标、坏表优雅降级、旧 kern 断言逐条不变。
//!
//! 夹具 `support/g3_fixture.rs` 独立生成，`tiny.ttf` 与 `tiny_font.rs` 零变化。

#![forbid(unsafe_code)]

#[path = "support/tiny_font.rs"]
#[allow(dead_code)]
mod tiny_font;

#[path = "support/g3_fixture.rs"]
#[allow(dead_code)]
mod g3_fixture;

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use zl_geom::Color;
use zl_text::{PixelSink, ShapedGlyph, TextEngine, TextStyle, TrueTypeFont};

const BLACK: Color = Color::rgb8(0, 0, 0);

fn tiny() -> TrueTypeFont {
    TrueTypeFont::from_bytes(tiny_font::build_tiny()).expect("加载冻结夹具")
}

fn gpos() -> TrueTypeFont {
    TrueTypeFont::from_bytes(g3_fixture::build_gpos()).expect("加载 GPOS 夹具")
}

/// 记录 blit 落点与掩码尺寸；用于断言 mark 相对笔位置/基线的偏移。
#[derive(Default)]
struct Recorder(Vec<(i32, i32, usize, usize, f32)>);

impl PixelSink for Recorder {
    fn fill_rect(&mut self, _: f32, _: f32, _: f32, _: f32, _: Color) {}

    fn blit_mask(&mut self, mask: &[u8], width: usize, height: usize, x: i32, y: i32, _: Color) {
        self.0.push((x, y, width, height, mask.iter().map(|&m| f32::from(m)).sum::<f32>() / 255.0));
    }
}

/// 把一段 GPOS 字节装进冻结 Tiny 的副本，用于负例变形。
fn font_with_gpos(table: &[u8]) -> TrueTypeFont {
    let bytes = g3_fixture::append_table(&tiny_font::build_tiny(), b"GPOS", table);
    TrueTypeFont::from_bytes(bytes).expect("坏 GPOS 不应影响字体加载")
}

fn frozen_old_assertions_still_hold() {
    let font = tiny();
    assert_eq!(font.advance("AV", 1000.0), 1850.0, "A1");
    assert_eq!(font.advance("VA", 1000.0), 2000.0);
    assert_eq!(font.advance("AVA", 1000.0), 2850.0);
    assert_eq!(font.advance("AAV", 1000.0), 2850.0);
    assert_eq!(font.advance("A V", 1000.0), 2600.0);
    assert_eq!(font.advance("AVAV", 1000.0), 3700.0);
    assert_eq!(font.advance("中", 1000.0), 600.0, "A2");
    let advances: Vec<f32> = font.shape("AV", 1000.0).iter().map(|g| g.advance).collect();
    assert_eq!(advances, [850.0, 1000.0]);
}

#[test]
fn old_kern_values_are_frozen_after_gpos_was_added() {
    frozen_old_assertions_still_hold();
    assert_eq!(tiny().family_name().as_deref(), Some("Tiny"));
    assert_eq!(tiny().glyph_index('中'), 0);
}

#[test]
fn pairpos_beats_kern_and_never_double_counts() {
    let font = gpos();
    assert_eq!(font.family_name().as_deref(), Some("Tiny-GPOS"));
    assert_eq!(font.advance("A", 1000.0), 1000.0, "单字符不走 PairPos");
    assert_eq!(font.advance("AV", 1000.0), 1800.0, "A6：GPOS −200");
    assert_eq!(font.advance("VA", 1000.0), 2000.0, "A7：无对不调整");
    assert_eq!(font.advance("AVA", 1000.0), 2800.0);
    // 三值钉死：1800（GPOS）/ 1850（旧 kern）/ 1650（错误双算）
    assert_ne!(font.advance("AV", 1000.0), 1850.0);
    assert_ne!(font.advance("AV", 1000.0), 1650.0);
    let advances: Vec<f32> = font.shape("AV", 1000.0).iter().map(|g| g.advance).collect();
    assert_eq!(advances, [800.0, 1000.0]);
    assert_eq!(font.advance("中中", 1000.0), 1200.0, ".notdef 不参与 PairPos");
}

#[test]
fn mark_to_base_writes_exact_offsets_and_blit_origin() {
    let font = gpos();
    let shaped: Vec<ShapedGlyph> = font.shape("A\u{0301}", 1000.0);
    assert_eq!(shaped.len(), 2);
    assert_eq!(shaped[0].glyph, Some(1));
    assert_eq!(shaped[1].glyph, Some(8));
    assert_eq!(shaped.iter().map(|g| g.advance).collect::<Vec<_>>(), [1000.0, 0.0]);
    assert_eq!(shaped[0].x_offset, 0.0);
    assert_eq!(shaped[0].y_offset, 0.0);
    assert_eq!(shaped[1].x_offset, -1000.0, "A8 x_offset");
    assert_eq!(shaped[1].y_offset, 700.0, "A8 y_offset");
    assert_eq!(shaped.iter().map(|g| g.cluster).collect::<Vec<_>>(), [0, 1]);
    assert_eq!(font.advance("A\u{0301}", 1000.0), 1000.0, "附件步进为 0");

    let mask = font.rasterize(8, 1000.0, TextStyle::NORMAL).expect("mark 掩码");
    let mut sink = Recorder::default();
    font.draw_styled(&mut sink, "A\u{0301}", 0.0, 1000.0, 1000.0, BLACK, TextStyle::NORMAL);
    assert_eq!(sink.0.len(), 2, "基字与附件各 blit 一次");
    let mark = &sink.0[1];
    assert_eq!(mark.0, mask.left, "origin_x = pen(1000) + x_offset(-1000)");
    assert_eq!(mark.1, 1000 + mask.top - 700, "origin_y = baseline - y_offset");
    assert_eq!((mark.2, mark.3), (mask.width, mask.height));
}

#[test]
fn broken_gpos_tables_degrade_without_panicking() {
    let good = g3_fixture::gpos_bytes();
    assert_eq!(good.len(), 108);
    // 截断点覆盖头、LookupList、PairSet 与尾部。
    let mut cases: Vec<Vec<u8>> = [0, 1, 8, 14, 20, 40, 62, 92, 107].iter().map(|&n| good[..n].to_vec()).collect();
    // lookupType、lookupCount、Coverage / PairSet / Anchor 偏移与计数篡改。
    for (at, value) in [
        (14usize, 0xFFFFu16),
        (20, 0),
        (20, 5),
        (20, 9),
        (24, 0xFFFF),
        (30, 0xFFFF),
        (32, 0xFFFF),
        (34, 0xFFFF),
        (36, 0xFFFF),
        (38, 0xFFFF),
        (58, 0xFFFF),
        (64, 0xFFFF),
        (70, 0xFFFF),
        (88, 0xFFFF),
        (100, 0xFFFF),
    ] {
        let mut broken = good.clone();
        broken[at..at + 2].copy_from_slice(&value.to_be_bytes());
        cases.push(broken);
    }
    for case in &cases {
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            let font = font_with_gpos(case);
            assert_eq!(font.advance("AV", 1000.0), 1850.0, "坏 GPOS 时旧 kern 原样生效");
            assert_eq!(font.advance("VA", 1000.0), 2000.0);
            let shaped = font.shape("AV", 1000.0);
            let advances: Vec<f32> = shaped.iter().map(|g| g.advance).collect();
            assert_eq!(advances, [850.0, 1000.0]);
            assert!(shaped.iter().all(|g| g.x_offset == 0.0 && g.y_offset == 0.0));
        }));
        assert!(outcome.is_ok(), "坏 GPOS 变形不得 panic");
    }
    // 完全无 GPOS 表时行为与冻结夹具一致（frozen_old_assertions 再次确认）。
    frozen_old_assertions_still_hold();
    let _ = Arc::new(gpos()) as Arc<dyn TextEngine + Send + Sync>;
}

#[test]
fn gpos_font_keeps_advance_shape_invariant_and_no_ligatures() {
    let font = gpos();
    for size in [8.0, 12.0, 100.0, 1000.0] {
        for text in ["AV", "VA", "AVA", "A\u{0301}", "A\u{0301}A", "中A", "aAb", ""] {
            let shaped = font.shape(text, size);
            let sum: f32 = shaped.iter().map(|g| g.advance).sum();
            assert!((font.advance(text, size) - sum).abs() < 1e-3 * size, "文本 {text:?}");
        }
    }
    // GSUB 连字明确不纳入：两个字符仍是两个字形。
    assert_eq!(gpos().shape("fi", 1000.0).len(), 2);
}
