//! P03 实现侧验收：用 `zl-text` 的公开 API 加载 QA 的 CFF/CID-keyed 夹具。
//!
//! 这个测试文件**只读取** QA 的夹具生成器（`support/qa_m3_p03_fixture.rs`），
//! 不碰它的独立读取器，也不改 QA 的任何文件——它验证的是「引擎实现」这一侧：
//! `OTTO` 自动选到 CFF 解析器、家族名能读出、CID-keyed 的 ROS 正确解析、
//! 轮廓与夹具定义一致，以及 glyf 与 CFF 逐像素一致（容差 0）。

#[path = "support/qa_m3_p03_fixture.rs"]
mod fixture;

use std::path::Path;

use zl_geom::Color;
use zl_text::{FontError, PixelSink, TextEngine, TextStyle, TrueTypeFont, family_names, load_font_bytes};

/// 归一化后的线段：`(终点 x, 终点 y, 控制点)`；直线没有控制点。
type Normalized = (f32, f32, Option<(f32, f32)>);

/// 把公开 API 读出的轮廓归一化成「起点 + 逐段终点与控制点」。
///
/// 二次曲线段是「控制点(off) + 终点(on)」两个点，直线段是单个 on-curve 点。
fn normalize(contour: &[zl_text::CurvePoint]) -> (Normalized, Vec<Normalized>) {
    assert!(!contour.is_empty(), "轮廓不该是空点列");
    assert!(contour[0].on_curve, "轮廓起点必须是曲上点");
    let start = (contour[0].x, contour[0].y, None);
    let mut segments: Vec<Normalized> = Vec::new();
    let mut index = 1usize;
    while index < contour.len() {
        let point = contour[index];
        if point.on_curve {
            segments.push((point.x, point.y, None));
            index += 1;
        } else {
            let end = contour.get(index + 1).expect("控制点后必须有曲上终点");
            assert!(end.on_curve, "控制点后必须是曲上终点");
            segments.push((end.x, end.y, Some((point.x, point.y))));
            index += 2;
        }
    }
    (start, segments)
}

/// 按夹具定义展开出期望的轮廓：`(起点, 逐段终点与控制点)`。
fn expected_glyphs() -> Vec<((f32, f32), Vec<Normalized>)> {
    let spec = fixture::qa_p03_spec();
    let mut out = Vec::new();
    for (gid, glyph) in spec.glyphs.iter().enumerate() {
        let contour = &glyph.contours[0];
        let expanded = fixture::expand_segments(&spec, spec.glyph_fd[gid], &contour.segments);
        let mut segments: Vec<Normalized> = Vec::new();
        for segment in expanded {
            match segment {
                fixture::Segment::Line { to } => segments.push((to.x as f32, to.y as f32, None)),
                fixture::Segment::Quad { control, to } => {
                    segments.push((to.x as f32, to.y as f32, Some((control.x as f32, control.y as f32))));
                }
                fixture::Segment::CallLocalSubr { .. } | fixture::Segment::CallGlobalSubr { .. } => {
                    panic!("展开后不该再有子程序调用")
                }
            }
        }
        out.push(((contour.start.x as f32, contour.start.y as f32), segments));
    }
    out
}

/// 打开 OTTO 夹具（应当自动选到 CFF 解析器，而不是 Unsupported）。
fn open_otto() -> TrueTypeFont {
    TrueTypeFont::from_bytes(fixture::build_otto_font()).expect("OTTO 夹具应当能通过公开 API 加载")
}

/// 打开 glyf 夹具（同一套轮廓数据）。
fn open_glyf() -> TrueTypeFont {
    TrueTypeFont::from_bytes(fixture::build_glyf_font()).expect("glyf 夹具应当能加载")
}

#[test]
fn otto_自动选到_cff_解析器而非_unsupported() {
    let bytes = fixture::build_otto_font();
    // 门面入口：非 Unsupported。
    let engine = load_font_bytes(Path::new("qa.otf"), bytes.clone()).expect("门面应当加载 OTTO");
    assert!(std::sync::Arc::strong_count(&engine) >= 1);
    // 直接入口：识别为 CFF 且字形程序数量正确。
    let font = open_otto();
    assert!(font.is_cff(), "OTTO 字体应识别为 CFF");
    assert_eq!(font.cff_num_glyphs(), Some(5));
    assert_eq!(font.num_glyphs(), 5);
    assert_eq!(font.units_per_em(), 1000);
    // 老的「裸 OTTO 魔数」残片依旧是 Unsupported，不能被误当成合法字体。
    assert!(matches!(
        TrueTypeFont::from_bytes(b"OTTO\x00\x00\x00\x00".to_vec()),
        Err(FontError::Unsupported(_))
    ));
}

#[test]
fn otto_的家族名能读出() {
    let bytes = fixture::build_otto_font();
    assert!(
        family_names(&bytes).iter().any(|name| name == "QaCidFixture"),
        "门面应当从 name 表读出家族名：{:?}",
        family_names(&bytes)
    );
    assert_eq!(open_otto().family_name().as_deref(), Some("QaCidFixture"));
}

#[test]
fn cid_keyed_的_ros_正确解析() {
    let font = open_otto();
    assert!(font.is_cid_keyed(), "夹具应当是 CID-keyed 字体");
    assert_eq!(font.ros(), Some(("Adobe".to_string(), "Identity".to_string(), 0)));
    // 规范编号：ROS = 12 30，registry/ordering 的 SID 是 391/392。
    assert_eq!(font.ros_sids(), Some((391, 392, 0)));
    assert_eq!(font.cff_custom_strings(), &["Adobe".to_string(), "Identity".to_string()]);
    // charset：CID 与 GID 同号。
    for gid in 0..5u16 {
        assert_eq!(font.cff_cid(gid), Some(gid));
    }
}

#[test]
fn cff_字形轮廓与夹具定义一致() {
    let font = open_otto();
    let expected = expected_glyphs();
    for (gid, glyph) in expected.iter().enumerate() {
        let outline = font.outline(gid as u16).expect("轮廓应当能解析");
        assert_eq!(outline.contours.len(), 1, "字形 {gid} 应当只有一条轮廓");
        let (start, segments) = normalize(&outline.contours[0]);
        assert_eq!(start.0, glyph.0 .0, "字形 {gid} 起点 x");
        assert_eq!(start.1, glyph.0 .1, "字形 {gid} 起点 y");
        assert_eq!(segments, glyph.1, "字形 {gid} 的轮廓与夹具定义不一致");
    }
}

#[test]
fn cff_字形宽度与_cmap_一致() {
    let font = open_otto();
    for gid in 0..5u16 {
        assert_eq!(font.cff_glyph_width(gid), Some(600), "字形 {gid} 的宽度");
        assert_eq!(font.advance_units(gid), 600, "hmtx 步进");
    }
    // cmap：A/B/C/D → GID 1/2/3/4；缺字回退 0。
    assert_eq!(font.glyph_index('A'), 1);
    assert_eq!(font.glyph_index('B'), 2);
    assert_eq!(font.glyph_index('C'), 3);
    assert_eq!(font.glyph_index('D'), 4);
    assert_eq!(font.glyph_index('中'), 0);
}

/// 把 `build_otto_font()` 里的 `CFF ` 表替换成任意 CFF 字节，重建一个 OTTO 容器。
///
/// 只重排表目录与数据，校验和填 0（`zl-text` 的解析器不校验校验和）。
fn otto_with_cff(cff: Vec<u8>) -> Vec<u8> {
    let source = fixture::build_otto_font();
    let num_tables = u16::from_be_bytes([source[4], source[5]]) as usize;
    let mut tables: Vec<([u8; 4], Vec<u8>)> = Vec::new();
    for index in 0..num_tables {
        let at = 12 + index * 16;
        let mut tag = [0u8; 4];
        tag.copy_from_slice(&source[at..at + 4]);
        let offset = u32::from_be_bytes([source[at + 8], source[at + 9], source[at + 10], source[at + 11]]) as usize;
        let length = u32::from_be_bytes([source[at + 12], source[at + 13], source[at + 14], source[at + 15]]) as usize;
        let data = if &tag == b"CFF " { cff.clone() } else { source[offset..offset + length].to_vec() };
        tables.push((tag, data));
    }
    tables.sort_by_key(|entry| entry.0);
    let mut out = Vec::new();
    out.extend_from_slice(&0x4F54_544Fu32.to_be_bytes()); // OTTO
    out.extend_from_slice(&(num_tables as u16).to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes()); // searchRange
    out.extend_from_slice(&0u16.to_be_bytes()); // entrySelector
    out.extend_from_slice(&0u16.to_be_bytes()); // rangeShift
    let cursor = 12 + num_tables * 16;
    let mut offsets: Vec<usize> = Vec::new();
    let mut position = cursor;
    for (_, data) in &tables {
        offsets.push(position);
        position += data.len();
        position = (position + 3) & !3;
    }
    for (index, (tag, data)) in tables.iter().enumerate() {
        out.extend_from_slice(tag);
        out.extend_from_slice(&0u32.to_be_bytes()); // checksum
        out.extend_from_slice(&(offsets[index] as u32).to_be_bytes());
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    }
    for (index, (_, data)) in tables.iter().enumerate() {
        while out.len() < offsets[index] {
            out.push(0);
        }
        out.extend_from_slice(data);
    }
    out
}

#[test]
fn font_matrix_变体经公开_api_解析后轮廓不变() {
    // QA 夹具的变体在 Top DICT 里显式写了 FontMatrix(12 7)（含实数编码）。
    let variant = otto_with_cff(fixture::build_cid_cff_with_font_matrix());
    let font = TrueTypeFont::from_bytes(variant).expect("FontMatrix 变体应当能加载");
    assert!(font.is_cff());
    let plain = open_otto();
    for gid in 0..5u16 {
        let a = font.outline(gid).expect("变体轮廓");
        let b = plain.outline(gid).expect("原版轮廓");
        assert_eq!(a.contours, b.contours, "字形 {gid} 的轮廓受 FontMatrix 影响变了");
    }
    // 光栅化也必须逐像素一致。
    for gid in 0..5u16 {
        let a = font.rasterize(gid, 20.0, TextStyle::NORMAL).expect("变体掩码");
        let b = plain.rasterize(gid, 20.0, TextStyle::NORMAL).expect("原版掩码");
        assert_eq!(a.data, b.data, "字形 {gid} 的掩码受 FontMatrix 影响变了");
    }
}

/// 只记录每次 `blit_mask` 的完整掩码，供逐像素比较。
#[derive(Default)]
struct MaskRecorder {
    /// `(x, y, width, height, left, top, data)`。
    masks: Vec<(i32, i32, usize, usize, i32, i32, Vec<u8>)>,
}

impl PixelSink for MaskRecorder {
    fn fill_rect(&mut self, _: f32, _: f32, _: f32, _: f32, _: Color) {}

    fn blit_mask(&mut self, mask: &[u8], width: usize, height: usize, x: i32, y: i32, _: Color) {
        // 通过 `zl_text::raster::fill_path` 无法拿到 left/top，但 `Mask` 可以从
        // `rasterize` 直接取；这里只记录位置与覆盖度，用于 draw 路径的对照。
        self.masks.push((x, y, width, height, 0, 0, mask.to_vec()));
    }
}

/// 逐字形比较两份字体的光栅化掩码：位置、尺寸、覆盖度全部精确相等（容差 0）。
#[test]
fn glyf_与_cff_渲染逐像素一致() {
    let otto = open_otto();
    let glyf = open_glyf();
    for font_size in [10.0f32, 16.0, 24.0] {
        for gid in 0..5u16 {
            let a = otto.rasterize(gid, font_size, TextStyle::NORMAL).expect("CFF 掩码");
            let b = glyf.rasterize(gid, font_size, TextStyle::NORMAL).expect("glyf 掩码");
            assert_eq!(a.width, b.width, "字号 {font_size} 字形 {gid} 宽度");
            assert_eq!(a.height, b.height, "字号 {font_size} 字形 {gid} 高度");
            assert_eq!(a.left, b.left, "字号 {font_size} 字形 {gid} 左偏移");
            assert_eq!(a.top, b.top, "字号 {font_size} 字形 {gid} 上偏移");
            assert_eq!(a.data, b.data, "字号 {font_size} 字形 {gid} 覆盖度逐字节不一致");
        }
    }
}

/// `draw` 路径（draw_styled → 掩码 → blit_mask）也应逐像素一致。
#[test]
fn glyf_与_cff_的_draw_输出逐字节一致() {
    let otto = open_otto();
    let glyf = open_glyf();
    let mut from_otto = MaskRecorder::default();
    let mut from_glyf = MaskRecorder::default();
    otto.draw(&mut from_otto, "ABCD", 0.0, 24.0, 24.0, Color::BLACK);
    glyf.draw(&mut from_glyf, "ABCD", 0.0, 24.0, 24.0, Color::BLACK);
    assert_eq!(from_otto.masks.len(), 4);
    assert_eq!(from_otto.masks, from_glyf.masks);
}

/// 合成加粗路径同样共用光栅化器，结果应一致。
#[test]
fn glyf_与_cff_的加粗掩码一致() {
    let otto = open_otto();
    let glyf = open_glyf();
    for gid in 0..5u16 {
        let a = otto.rasterize(gid, 18.0, TextStyle::BOLD).expect("CFF 加粗掩码");
        let b = glyf.rasterize(gid, 18.0, TextStyle::BOLD).expect("glyf 加粗掩码");
        assert_eq!((a.width, a.height, a.left, a.top), (b.width, b.height, b.left, b.top));
        assert_eq!(a.data, b.data, "字形 {gid} 的加粗掩码不一致");
    }
}
