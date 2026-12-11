//! QA（严过关）第三组 GPOS 独立对抗验证：假 GPOS 证伪（D-96/C9）。
//!
//! 不复用工程师 `g3_fixture.rs`；一切向量来自 `support/qa_yan_g3_fixture.rs`。
//! 重点：① GPOS 命中时 advance 精确等于「步进和 + 我的 PairPos 值」，
//! 且既不等于旧 kern 结果也不等于二者相加；② GPOS 未命中字形对旧 kern 仍生效；
//! ③ 二进制改写坏 GPOS 优雅降级、与无 GPOS 逐字节一致；④ MarkToBase 精确落点。

#![forbid(unsafe_code)]

#[path = "support/qa_yan_g3_fixture.rs"]
#[allow(dead_code)]
mod yan;

use std::panic::{AssertUnwindSafe, catch_unwind};

use zl_geom::Color;
use zl_text::{PixelSink, ShapedGlyph, TextEngine, TextStyle, TrueTypeFont};

const BLACK: Color = Color::rgb8(0, 0, 0);

fn gpos_font() -> TrueTypeFont {
    TrueTypeFont::from_bytes(yan::build_gpos_y()).expect("加载自造 GPOS 字体")
}

fn no_gpos_font() -> TrueTypeFont {
    TrueTypeFont::from_bytes(yan::build_no_gpos_y()).expect("加载无 GPOS 对照字体")
}

/// 记录 blit 落点、尺寸与墨量。
#[derive(Default)]
struct Recorder(Vec<(i32, i32, usize, usize, f32)>);

impl PixelSink for Recorder {
    fn fill_rect(&mut self, _: f32, _: f32, _: f32, _: f32, _: Color) {}
    fn blit_mask(&mut self, mask: &[u8], width: usize, height: usize, x: i32, y: i32, _: Color) {
        self.0.push((x, y, width, height, mask.iter().map(|&m| f32::from(m)).sum::<f32>() / 255.0));
    }
}

/// 把自造 GPOS 字节装进同规格无 GPOS 字体的副本，用于负例变形。
fn font_with(table: &[u8]) -> TrueTypeFont {
    let bytes = yan::append_table_y(&yan::build_no_gpos_y(), b"GPOS", table);
    TrueTypeFont::from_bytes(bytes).expect("坏 GPOS 不应阻止字体加载")
}

/// 逐方法比较两枚字体的可观测行为，证明「坏 GPOS == 无 GPOS」逐字节一致。
fn assert_behavior_equal(a: &TrueTypeFont, b: &TrueTypeFont, texts: &[&str], sizes: &[f32]) {
    for &size in sizes {
        for &text in texts {
            assert_eq!(a.advance(text, size), b.advance(text, size), "advance 漂移：{text:?} @{size}");
            assert_eq!(a.shape(text, size), b.shape(text, size), "shape 漂移：{text:?} @{size}");
            let mut sa = Recorder::default();
            let mut sb = Recorder::default();
            a.draw_styled(&mut sa, text, 3.0, 40.0, size, BLACK, TextStyle::BOLD);
            b.draw_styled(&mut sb, text, 3.0, 40.0, size, BLACK, TextStyle::BOLD);
            assert_eq!(sa.0, sb.0, "绘制 blit 漂移：{text:?} @{size}");
        }
    }
}

/// 只含不涉及 mark 的文本：坏 PairPos 时这些应与无 GPOS 逐字节一致。
/// 注意：某些变形只废掉 PairPos 而 MarkToBase 仍有效（属正确的按类型收集），
/// 故 mark 场景另设专门用例，不在此处混比。
const TEXTS: &[&str] = &["", "A", "V", "d", "AV", "Ad", "VA", "Vd", "AVA", "中A", "aAb"];
const SIZES: &[f32] = &[10.0, 100.0];

#[test]
fn pairpos_hit_is_exactly_gpos_value_not_kern_not_double_count() {
    let font = gpos_font();
    assert_eq!(font.family_name().as_deref(), Some("Yan-GPOS"));
    // A(1000) + d(1400) = 2400；GPOS (1,7)=−250 → 2150。
    // 旧 kern (1,7)=−100 → 2300（旧行为）；二者相加 −350 → 2050（错误双算）。
    assert_eq!(font.advance("Ad", 1000.0), 2150.0, "A6 等价：必须用 GPOS 值");
    assert_ne!(font.advance("Ad", 1000.0), 2300.0, "不能退化成旧 kern");
    assert_ne!(font.advance("Ad", 1000.0), 2050.0, "不能把 kern 与 GPOS 相加双算");
    let shaped: Vec<ShapedGlyph> = font.shape("Ad", 1000.0);
    assert_eq!(shaped.iter().map(|g| g.advance).collect::<Vec<_>>(), [750.0, 1400.0]);
    assert_eq!(shaped.iter().map(|g| g.glyph).collect::<Vec<_>>(), [Some(1), Some(7)]);
    // 单字符不尝试 PairPos。
    assert_eq!(font.advance("A", 1000.0), 1000.0);
    assert_eq!(font.advance("d", 1000.0), 1400.0);
    // .notdef 不参与 PairPos。
    assert_eq!(font.advance("中中", 1000.0), 1200.0);
}

#[test]
fn kern_still_lives_on_unhit_pairs_and_without_gpos() {
    let font = gpos_font();
    let plain = no_gpos_font();
    // (1,2) 在 GPOS 中无对：旧 kern −120 仍生效（证明没被删除/改名）。
    assert_eq!(font.advance("AV", 1000.0), 1880.0);
    // (2,7) 在 GPOS 中无对：旧 kern −80 仍生效。
    assert_eq!(font.advance("Vd", 1000.0), 2320.0);
    // 无 GPOS 对照字体三值同旧行为。
    assert_eq!(plain.advance("AV", 1000.0), 1880.0);
    assert_eq!(plain.advance("Vd", 1000.0), 2320.0);
    assert_eq!(plain.advance("Ad", 1000.0), 2300.0);
    // 未命中对上，带 GPOS 字体与无 GPOS 字体逐方法一致。
    for text in ["AV", "Vd", "VA", "AVA", "AVAV"] {
        assert_eq!(font.advance(text, 1000.0), plain.advance(text, 1000.0), "{text}");
    }
    // 旧 kern 数值断言（换成我的规格口径）逐条成立。
    assert_eq!(plain.shape("AV", 1000.0).iter().map(|g| g.advance).collect::<Vec<_>>(), [880.0, 1000.0]);
}

#[test]
fn mark_to_base_writes_my_exact_offsets_and_blit_origin() {
    let font = gpos_font();
    let shaped: Vec<ShapedGlyph> = font.shape("A\u{0301}", 1000.0);
    assert_eq!(shaped.len(), 2);
    assert_eq!(shaped[0].glyph, Some(1));
    assert_eq!(shaped[1].glyph, Some(8));
    assert_eq!(shaped.iter().map(|g| g.advance).collect::<Vec<_>>(), [1000.0, 0.0]);
    assert_eq!(shaped[0].x_offset, 0.0);
    assert_eq!(shaped[0].y_offset, 0.0);
    // base(600,900) − mark(400,150) = (200,750)；x_offset = 200 − base_advance(1000) = −800。
    assert_eq!(shaped[1].x_offset, -800.0, "QA 独立数值：x_offset");
    assert_eq!(shaped[1].y_offset, 750.0, "QA 独立数值：y_offset");
    assert_eq!(shaped.iter().map(|g| g.cluster).collect::<Vec<_>>(), [0, 1]);
    assert_eq!(font.advance("A\u{0301}", 1000.0), 1000.0, "mark 步进 0");

    let mask = font.rasterize(8, 1000.0, TextStyle::NORMAL).expect("mark 掩码");
    let mut sink = Recorder::default();
    font.draw_styled(&mut sink, "A\u{0301}", 0.0, 1000.0, 1000.0, BLACK, TextStyle::NORMAL);
    assert_eq!(sink.0.len(), 2, "基字与附件各 blit 一次");
    let mark = &sink.0[1];
    // pen(1000)+x_offset(−800)=200；origin_x=200 经 split_subpixel 后再叠加 mask.left。
    assert_eq!(mark.0, 200 + mask.left, "origin_x = pen + x_offset");
    assert_eq!(mark.1, 1000 + mask.top - 750, "origin_y = baseline − y_offset");
    assert_eq!((mark.2, mark.3), (mask.width, mask.height));
    // advance == Σshape 在 mark 场景同样成立。
    let sum: f32 = shaped.iter().map(|g| g.advance).sum();
    assert_eq!(font.advance("A\u{0301}", 1000.0), sum);
}

#[test]
fn broken_gpos_bytes_degrade_byte_for_byte_to_no_gpos() {
    let good = yan::gpos_table_y();
    assert_eq!(good.len(), 126);
    let mut cases: Vec<Vec<u8>> = [0, 1, 8, 14, 20, 36, 44, 56, 66, 80, 92, 104, 116, 125].iter().map(|&n| good[..n].to_vec()).collect();
    // 篡改结构字段：这些变形下 PairPos 必须失效（整表丢弃或该 lookup 被跳过），
    // 于是不含 mark 的 TEXTS 应与无 GPOS 字体逐字节一致。
    // 注意：偏移 70 是 valueRecord 数值、122/124 是锚点坐标，属合法数据非坏表；
    // MarkToBase 专属破坏（含把它 lookupType 改成 0 而被跳过、PairPos 仍有效）由下面的专门用例覆盖。
    // (36,5/9) 让 PairPos lookup 因类型不支持被跳过；(44,0xFFFF) 让 posFormat 非 1。
    for (at, value) in [
        (0usize, 0u16), (8, 0xFFFF), (14, 0xFFFF), (16, 0xFFFF), (18, 0xFFFF), (20, 0xFFFF),
        (36, 5u16), (36, 9u16), (40, 0xFFFF), (44, 0xFFFF),
        (46, 0xFFFF), (48, 0xFFFF), (50, 0xFFFF), (54, 0xFFFF),
        (56, 0xFFFF), (58, 0xFFFF),
    ] {
        let mut broken = good.clone();
        broken[at..at + 2].copy_from_slice(&value.to_be_bytes());
        cases.push(broken);
    }
    let plain = no_gpos_font();
    for case in &cases {
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            let font = font_with(case);
            assert_behavior_equal(&font, &plain, TEXTS, SIZES);
        }));
        assert!(outcome.is_ok(), "坏 GPOS 变形不得 panic，长度 {}", case.len());
    }
    // 空表（GPOS 目录存在但长度为 0）也等价无 GPOS。
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        let font = font_with(&[]);
        assert_behavior_equal(&font, &plain, TEXTS, SIZES);
    }));
    assert!(outcome.is_ok(), "0 长度 GPOS 不得 panic");
}

#[test]
fn corrupted_mark_anchors_fall_back_without_ghost_offsets() {
    let good = yan::gpos_table_y();
    // 专门废掉 MarkToBase 的锚点/覆盖偏移；PairPos 保持有效。
    // 只改 MarkToBase 的结构字段/格式/count；锚点坐标本身是合法数据不在此列。
    // 偏移 72 是把 MarkToBase 的 lookupType 改成 0 → 该 lookup 被跳过，PairPos 仍有效：
    // mark 归零但 PairPos 命中不降级，正是「按类型收集、互不牵连」的期望行为。
    for at in [72usize, 80, 82, 84, 88, 90, 92, 98, 104, 106, 110, 116, 118] {
        let mut broken = good.clone();
        broken[at..at + 2].copy_from_slice(&0xFFFFu16.to_be_bytes());
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            let font = font_with(&broken);
            let shaped = font.shape("A\u{0301}", 1000.0);
            assert_eq!(shaped.len(), 2);
            // 坏锚点 → mark 无定位：x_offset/y_offset 归零，但 advance 与字形仍在。
            assert_eq!(shaped[1].x_offset, 0.0, "偏移 {at} 坏锚点不应产生幽灵 x_offset");
            assert_eq!(shaped[1].y_offset, 0.0, "偏移 {at} 坏锚点不应产生幽灵 y_offset");
            assert_eq!(font.advance("A\u{0301}", 1000.0), 1000.0);
        }));
        assert!(outcome.is_ok(), "坏 Anchor 偏移 {at} 不得 panic");
    }
}

#[test]
fn gpos_font_keeps_advance_shape_invariant_and_no_gsub_ligatures() {
    let font = gpos_font();
    for &size in &[8.0, 12.0, 100.0, 1000.0] {
        for text in ["AV", "Ad", "Vd", "ADA", "A\u{0301}", "A\u{0301}A", "中A", "aAb", ""] {
            let shaped = font.shape(text, size);
            let sum: f32 = shaped.iter().map(|g| g.advance).sum();
            assert!((font.advance(text, size) - sum).abs() < 1e-3 * size, "文本 {text:?} @{size}");
        }
    }
    // GSUB 连字明确不实现：两个字母仍两个字形。
    assert_eq!(gpos_font().shape("fi", 1000.0).len(), 2);
    assert_eq!(gpos_font().shape("ffi", 1000.0).len(), 3);
}
