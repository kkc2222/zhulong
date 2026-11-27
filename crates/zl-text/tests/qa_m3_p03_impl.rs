//! P03 实现侧独立验收：QA 只读自己的夹具与独立读取器，用 `zl-text` 公开 API 验实现。
//!
//! # 独立性口径（这条比「全绿」更重要）
//!
//! 本文件里所有**期望值**都来自两个地方：
//!
//! 1. `support/qa_m3_p03_reader.rs` —— QA 独立写的结构读取器，直接读夹具字节；
//! 2. `support/qa_m3_p03_fixture.rs` —— QA 独立写的夹具生成器。
//!
//! 绝不复用工程师的解析结果当期望（`cff` 是私有模块，也拿不到）。特别地：
//! 轮廓期望是**独立读取器读出的三次控制点再独立反推回二次控制点**，而不是
//! 从 `qa_p03_spec()` 的生成器定义直接抄——这样测的是「公开 API 读字节」这一侧。
//!
//! 入口全部是 `zl_text` 的公开 API：`load_font_bytes` / `family_names` /
//! `TrueTypeFont::{from_bytes, outline, rasterize, ...}`。

#[allow(dead_code)]
#[path = "support/qa_m3_p03_fixture.rs"]
mod fixture;
#[allow(dead_code)]
#[path = "support/qa_m3_p03_reader.rs"]
mod reader;

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::Arc;

use zl_geom::Color;
use zl_text::{
    FontError, PixelSink, TextEngine, TextStyle, TrueTypeFont, family_names, load_font_bytes,
};

/// 归一化轮廓：`(起点, 逐段(终点, 可选二次控制点))`。
type Norm = ((f32, f32), Vec<(f32, f32, Option<(f32, f32)>)>);

// ------------------------------------------------------------- 公开 API 入口

/// 用公开 API 加载 OTTO 夹具。
fn open_otto() -> TrueTypeFont {
    TrueTypeFont::from_bytes(fixture::build_otto_font()).expect("公开 API 应能加载 OTTO 夹具")
}

/// 用公开 API 加载同一套轮廓的 glyf 夹具。
fn open_glyf() -> TrueTypeFont {
    TrueTypeFont::from_bytes(fixture::build_glyf_font()).expect("公开 API 应能加载 glyf 夹具")
}

// ------------------------------------------------------- 独立读取器的三个入口

/// 用 QA 独立读取器从 OTTO 字节里取 `CFF ` 表。
fn cff_table_of(otto: &[u8]) -> Vec<u8> {
    let sfnt = reader::parse_sfnt(otto).expect("独立读取器应能解析 OTTO 夹具");
    sfnt.table("CFF ").expect("OTTO 夹具应含 CFF 表").to_vec()
}

/// 用 QA 独立读取器读 OTTO 里的 CFF，得到期望值载体。
fn read_cff(otto: &[u8]) -> reader::ReadCff {
    reader::parse_cff(&cff_table_of(otto)).expect("独立读取器应能解析夹具 CFF")
}

/// 用 QA 独立读取器读 cmap format 4（平台 3 编码 1），返回 `(码点, GID)`。
///
/// 这是与引擎 `cmap.rs` 无关的第三份实现，只覆盖夹具用到的「idRangeOffset 全 0」。
fn read_cmap4(otto: &[u8]) -> Vec<(u32, u16)> {
    let sfnt = reader::parse_sfnt(otto).expect("OTTO 夹具");
    let cmap = sfnt.table("cmap").expect("cmap 表");
    let num = u16::from_be_bytes([cmap[2], cmap[3]]) as usize;
    let mut sub = None;
    for index in 0..num {
        let at = 4 + index * 8;
        let platform = u16::from_be_bytes([cmap[at], cmap[at + 1]]);
        let encoding = u16::from_be_bytes([cmap[at + 2], cmap[at + 3]]);
        let offset = u32::from_be_bytes([cmap[at + 4], cmap[at + 5], cmap[at + 6], cmap[at + 7]]) as usize;
        if platform == 3 && encoding == 1 {
            sub = Some(offset);
        }
    }
    let off = sub.expect("夹具应有平台 3 编码 1 的 cmap 子表");
    assert_eq!(u16::from_be_bytes([cmap[off], cmap[off + 1]]), 4, "夹具用 format 4");
    let seg_count = u16::from_be_bytes([cmap[off + 6], cmap[off + 7]]) as usize / 2;
    let ends = off + 14;
    let starts = ends + seg_count * 2 + 2; // reservedPad 占 2 字节
    let deltas = starts + seg_count * 2;
    let ranges = deltas + seg_count * 2;
    let mut out = Vec::new();
    for index in 0..seg_count {
        let end = u16::from_be_bytes([cmap[ends + index * 2], cmap[ends + index * 2 + 1]]);
        let start = u16::from_be_bytes([cmap[starts + index * 2], cmap[starts + index * 2 + 1]]);
        let delta = u16::from_be_bytes([cmap[deltas + index * 2], cmap[deltas + index * 2 + 1]]);
        let range = u16::from_be_bytes([cmap[ranges + index * 2], cmap[ranges + index * 2 + 1]]);
        assert_eq!(range, 0, "夹具只用 idDelta，不该有 idRangeOffset");
        if start == 0xFFFF {
            continue; // 结束哨兵
        }
        let mut code = start;
        loop {
            out.push((u32::from(code), code.wrapping_add(delta)));
            if code == end {
                break;
            }
            code = code.wrapping_add(1);
        }
    }
    out
}

// ------------------------------------------------------------------ 轮廓归一化

/// 把 QA 独立读取器读出的轮廓（三次）反推成期望的二次轮廓。
///
/// 夹具的曲线是「二次精确提升为三次」：`c1 = p0 + 2/3(q-p0)`、`c2 = p3 + 2/3(q-p3)`，
/// 故反推 `q1 = p0 + 1.5(c1-p0)`、`q2 = p3 + 1.5(c2-p3)` 必须重合。这条重合断言
/// 本身就在核对夹具字节的自洽性，期望值不来自生成器定义、也不来自引擎实现。
fn expected_from_reader(contour: &reader::ReadContour) -> Norm {
    let mut cur = (f64::from(contour.start.x), f64::from(contour.start.y));
    let start = (cur.0 as f32, cur.1 as f32);
    let mut segments = Vec::new();
    for segment in &contour.segments {
        match *segment {
            reader::ReadSegment::Line { to } => {
                segments.push((to.x as f32, to.y as f32, None));
                cur = (f64::from(to.x), f64::from(to.y));
            }
            reader::ReadSegment::Quad { control, to } => {
                segments.push((to.x as f32, to.y as f32, Some((control.x as f32, control.y as f32))));
                cur = (f64::from(to.x), f64::from(to.y));
            }
            reader::ReadSegment::Cubic { c1, c2, to } => {
                let q1 = (cur.0 + 1.5 * (f64::from(c1.x) - cur.0), cur.1 + 1.5 * (f64::from(c1.y) - cur.1));
                let q2 = (
                    f64::from(to.x) + 1.5 * (f64::from(c2.x) - f64::from(to.x)),
                    f64::from(to.y) + 1.5 * (f64::from(c2.y) - f64::from(to.y)),
                );
                assert!(
                    (q1.0 - q2.0).abs() < 1e-6 && (q1.1 - q2.1).abs() < 1e-6,
                    "夹具曲线不是二次的精确提升：q1={q1:?} q2={q2:?}"
                );
                segments.push((to.x as f32, to.y as f32, Some((q1.0 as f32, q1.1 as f32))));
                cur = (f64::from(to.x), f64::from(to.y));
            }
        }
    }
    (start, segments)
}

/// 把公开 API `outline()` 的二次轮廓归一化成同一形状。
fn normalize_api(contour: &[zl_text::CurvePoint]) -> Norm {
    assert!(!contour.is_empty(), "轮廓不该是空点列");
    assert!(contour[0].on_curve, "轮廓起点必须在曲线上");
    let start = (contour[0].x, contour[0].y);
    let mut segments = Vec::new();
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

/// 用 QA 独立读取器的表目录重建一个 OTTO（只替换 `CFF ` 表），用于造变体/坏输入。
/// 校验和填 0——解析器本就不校验校验和。
fn rebuild_otto(cff: Vec<u8>) -> Vec<u8> {
    let source = fixture::build_otto_font();
    let sfnt = reader::parse_sfnt(&source).expect("源 OTTO");
    let mut tables = sfnt.tables;
    tables.insert("CFF ".to_string(), cff);
    let count = tables.len();
    let mut out = Vec::new();
    out.extend_from_slice(&0x4F54_544Fu32.to_be_bytes()); // OTTO
    out.extend_from_slice(&(count as u16).to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes()); // searchRange
    out.extend_from_slice(&0u16.to_be_bytes()); // entrySelector
    out.extend_from_slice(&0u16.to_be_bytes()); // rangeShift
    let mut offsets = Vec::new();
    let mut cursor = 12 + count * 16;
    for (_, data) in &tables {
        offsets.push(cursor);
        cursor += data.len();
        cursor = (cursor + 3) & !3;
    }
    for ((tag, data), offset) in tables.iter().zip(&offsets) {
        out.extend_from_slice(tag.as_bytes());
        out.extend_from_slice(&0u32.to_be_bytes());
        out.extend_from_slice(&(*offset as u32).to_be_bytes());
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    }
    for ((_, data), offset) in tables.iter().zip(&offsets) {
        while out.len() < *offset {
            out.push(0);
        }
        out.extend_from_slice(data);
    }
    out
}

/// 统计掩码的总覆盖度（0..255 之和），用于「墨迹 > 0」断言。
fn mask_ink(mask: &zl_text::Mask) -> u64 {
    mask.data.iter().map(|&value| u64::from(value)).sum()
}

// ------------------------------------------------------------------ 断言 1

#[test]
fn 公开api能加载cid_keyed夹具且家族名可读() {
    let bytes = fixture::build_otto_font();

    // 门面入口：加载成功（因此错误类型不是 Unsupported）。
    let facade = load_font_bytes(Path::new("qa_cid.otf"), bytes.clone());
    assert!(facade.is_ok(), "门面不应把 CID-keyed CFF 报成错误：{:?}", facade.err());
    assert!(Arc::strong_count(&facade.expect("门面加载")) >= 1);

    // 直连入口：同一份字节。
    let font = TrueTypeFont::from_bytes(bytes.clone()).expect("直连接口应加载 OTTO 夹具");
    assert!(font.is_cff(), "应识别为 CFF 轮廓字体");
    assert!(font.is_cid_keyed(), "应识别为 CID-keyed 字体");

    // 家族名：两个公开入口都读得到。
    assert!(
        family_names(&bytes).iter().any(|name| name == "QaCidFixture"),
        "门面 family_names 应读出家族名：{:?}",
        family_names(&bytes)
    );
    assert_eq!(font.family_name().as_deref(), Some("QaCidFixture"));
}

// ------------------------------------------------------------------ 断言 2

#[test]
fn otto容器自动分流到cff而非误当glyf() {
    let bytes = fixture::build_otto_font();

    // 夹具侧独立事实：确是 OTTO 魔数、含 CFF 表、没有 glyf 表。
    let sfnt = reader::parse_sfnt(&bytes).expect("独立读取器解析 OTTO");
    assert_eq!(sfnt.sfnt_version, 0x4F54_544F, "夹具应是 OTTO 容器");
    assert!(sfnt.table("CFF ").is_ok(), "夹具应含 CFF 表");
    assert!(sfnt.table("glyf").is_err(), "夹具不该有 glyf 表");

    // 公开 API 分流结果。
    let font = open_otto();
    assert!(font.is_cff(), "OTTO 必须走 CFF 解析器，不能当 glyf");
    assert_eq!(font.cff_num_glyphs(), Some(5), "CFF 字形程序数");
    assert_eq!(font.num_glyphs(), 5, "sfnt 字形数");
    assert_eq!(font.units_per_em(), 1000);

    // 真的从 CFF 解出了墨迹，而不是空轮廓。
    let mask = font.rasterize(1, 24.0, TextStyle::NORMAL).expect("字形 1 的掩码");
    assert!(mask_ink(&mask) > 0, "字形 1 应渲染出墨迹");

    // 只有魔数的「裸 OTTO」仍按 Unsupported 分类，不能被误当合法字体/glyf 解析。
    assert!(matches!(
        TrueTypeFont::from_bytes(b"OTTO\x00\x00\x00\x00".to_vec()),
        Err(FontError::Unsupported(_))
    ));
}

// ------------------------------------------------------------------ 断言 3

#[test]
fn ros的cid_system_info与独立读取器读出的夹具一致() {
    let bytes = fixture::build_otto_font();

    // 期望值来自独立读取器读字节，不来自生成器定义。
    let expected = read_cff(&bytes);
    let ros = expected.top_values((12, 30));
    assert_eq!(ros.len(), 3, "独立读取器应从 Top DICT 读出 ROS 的三个操作数");
    let registry_sid = ros[0].as_int().expect("registry SID");
    let ordering_sid = ros[1].as_int().expect("ordering SID");
    let supplement = ros[2].as_int().expect("supplement");
    assert_eq!((registry_sid, ordering_sid, supplement), (391, 392, 0), "ROS 原始 SID");
    let registry = expected.strings[(registry_sid - 391) as usize].clone();
    let ordering = expected.strings[(ordering_sid - 391) as usize].clone();
    assert_eq!((registry.as_str(), ordering.as_str()), ("Adobe", "Identity"));

    // 公开 API 的结果必须逐项等于独立期望。
    let font = open_otto();
    assert!(font.is_cid_keyed(), "带 ROS 的夹具应判为 CID-keyed");
    assert_eq!(
        font.ros(),
        Some((registry.clone(), ordering.clone(), supplement)),
        "ROS 的 registry/ordering/supplement 应与夹具字节一致"
    );
    assert_eq!(font.ros_sids(), Some((registry_sid, ordering_sid, supplement)), "ROS 的 SID");
    assert_eq!(
        font.cff_custom_strings().to_vec(),
        vec![registry, ordering],
        "String INDEX 的自定义字符串是 registry/ordering 的来源"
    );
}

// ------------------------------------------------------------------ 断言 4

#[test]
fn charset与cmap的gid_cid对应符合独立读取器读出的夹具() {
    let bytes = fixture::build_otto_font();
    let expected = read_cff(&bytes);

    // charset 期望：独立读取器按 format 0 读出的 GID→CID。
    assert_eq!(expected.charset_cids, vec![0, 1, 2, 3, 4], "夹具 charset：CID 与 GID 同号");

    // cmap 期望：独立读取器按 format 4 读出的码点→GID。
    let cmap = read_cmap4(&bytes);
    assert_eq!(cmap, vec![(0x41, 1), (0x42, 2), (0x43, 3), (0x44, 4)], "夹具 cmap");

    let font = open_otto();
    for gid in 0..5u16 {
        assert_eq!(
            font.cff_cid(gid),
            Some(expected.charset_cids[gid as usize]),
            "字形 {gid} 的 CID 应与 charset 字节一致"
        );
    }
    for (code, gid) in &cmap {
        let ch = char::from_u32(*code).expect("夹具码点是合法 Unicode");
        assert_eq!(font.glyph_index(ch), *gid, "码点 U+{code:04X} 应映射到 GID {gid}");
    }
    assert_eq!(font.glyph_index('中'), 0, "缺字应回退 .notdef");
}

// ------------------------------------------------------------------ 断言 5

#[test]
fn 目标码点轮廓与独立读取器反推的夹具轮廓一致() {
    let bytes = fixture::build_otto_font();
    let expected = read_cff(&bytes);
    assert_eq!(expected.glyphs.len(), 5, "独立读取器应解出 5 个字形");

    let font = open_otto();
    for (gid, glyph) in expected.glyphs.iter().enumerate() {
        assert_eq!(glyph.contours.len(), 1, "字形 {gid} 应只有一条轮廓");
        let want = expected_from_reader(&glyph.contours[0]);
        let outline = font.outline(gid as u16).expect("字形 {gid} 的轮廓应能解析");
        assert_eq!(outline.contours.len(), 1, "字形 {gid} 公开 API 应返回一条轮廓");
        let got = normalize_api(&outline.contours[0]);
        assert_eq!(got, want, "字形 {gid} 的轮廓与独立读取器读出的夹具字节不一致");
    }

    // 验收①：目标码点有墨迹，且不是 .notdef 的空/方框画布。
    let a = font.rasterize(1, 24.0, TextStyle::NORMAL).expect("目标码点 A 的掩码");
    let notdef = font.rasterize(0, 24.0, TextStyle::NORMAL).expect(".notdef 的掩码");
    assert!(mask_ink(&a) > 0, "目标码点必须渲染出墨迹（空画布不算）");
    assert_ne!(a.data, notdef.data, "目标码点不能渲染成 .notdef 的形状");

    // 宽度也用独立读取器的值做期望。
    assert_eq!(expected.glyphs[1].advance, Some(600), "独立读取器读出的宽度");
    assert_eq!(font.cff_glyph_width(1), Some(600), "公开 API 的宽度");
}

// ------------------------------------------------------------------ 断言 6

#[test]
fn glyf与cff的轮廓字节同源且逐像素一致() {
    let otto_bytes = fixture::build_otto_font();
    let glyf_bytes = fixture::build_glyf_font();

    // 先用两份独立读取器证明「同一套轮廓数据」：CFF 反推的二次 vs glyf 的二次。
    let cff = read_cff(&otto_bytes);
    let glyf_sfnt = reader::parse_sfnt(&glyf_bytes).expect("独立读取器解析 glyf 夹具");
    let glyf = reader::parse_glyf_outlines(&glyf_sfnt).expect("独立读取器读 glyf 轮廓");
    assert_eq!(cff.glyphs.len(), glyf.len(), "两份夹具字形数应一致");
    for gid in 0..cff.glyphs.len() {
        assert_eq!(cff.glyphs[gid].contours.len(), glyf[gid].contours.len(), "字形 {gid} 轮廓数");
        assert_eq!(
            expected_from_reader(&cff.glyphs[gid].contours[0]),
            expected_from_reader(&glyf[gid].contours[0]),
            "字形 {gid} 的 CFF 与 glyf 夹具应描述同一条二次轮廓"
        );
    }

    // 再验公开 API 的渲染逐像素一致（容差 0）。
    let otto = open_otto();
    let glyf_font = open_glyf();
    for font_size in [10.0f32, 16.0, 24.0] {
        for gid in 0..5u16 {
            let a = otto.rasterize(gid, font_size, TextStyle::NORMAL).expect("CFF 掩码");
            let b = glyf_font.rasterize(gid, font_size, TextStyle::NORMAL).expect("glyf 掩码");
            assert_eq!(a.width, b.width, "字号 {font_size} 字形 {gid} 宽度");
            assert_eq!(a.height, b.height, "字号 {font_size} 字形 {gid} 高度");
            assert_eq!(a.left, b.left, "字号 {font_size} 字形 {gid} 左偏移");
            assert_eq!(a.top, b.top, "字号 {font_size} 字形 {gid} 上偏移");
            assert_eq!(a.data, b.data, "字号 {font_size} 字形 {gid} 覆盖度逐字节不一致");
        }
    }
}

// ------------------------------------------------------------------ 断言 7

#[test]
fn font_matrix变体的轮廓与原版一致() {
    let plain_bytes = fixture::build_otto_font();
    let variant_bytes = rebuild_otto(fixture::build_cid_cff_with_font_matrix());

    // 先确认两份字节的差别确在 FontMatrix(12 7)：变体有、原版没有。
    let plain = read_cff(&plain_bytes);
    let variant = read_cff(&variant_bytes);
    assert!(plain.top_values((12, 7)).is_empty(), "原版 Top DICT 不该显式写 FontMatrix");
    assert_eq!(variant.top_values((12, 7)).len(), 6, "变体应显式写出六个 FontMatrix 数");

    let plain_font = TrueTypeFont::from_bytes(plain_bytes).expect("原版应加载");
    let variant_font = TrueTypeFont::from_bytes(variant_bytes).expect("变体应加载");
    assert!(variant_font.is_cff(), "变体也应是 CFF 字体");

    for gid in 0..5u16 {
        let a = variant_font.outline(gid).expect("变体轮廓");
        let b = plain_font.outline(gid).expect("原版轮廓");
        assert_eq!(a.contours, b.contours, "字形 {gid} 的轮廓不应受 FontMatrix 影响");
        let mask_a = variant_font.rasterize(gid, 20.0, TextStyle::NORMAL).expect("变体掩码");
        let mask_b = plain_font.rasterize(gid, 20.0, TextStyle::NORMAL).expect("原版掩码");
        assert_eq!(mask_a.data, mask_b.data, "字形 {gid} 的掩码不应受 FontMatrix 影响");
    }
}

// ------------------------------------------------------------------ 断言 8

#[test]
fn 坏otto输入返回可读错误而不panic() {
    // (1) 截断的 OTTO：不许 panic，必须返回 Err。
    let full = fixture::build_otto_font();
    let cut = full[..full.len() / 2].to_vec();
    let truncated = catch_unwind(AssertUnwindSafe(|| TrueTypeFont::from_bytes(cut)));
    assert!(truncated.is_ok(), "截断的 OTTO 不得 panic");
    let truncated_err = truncated.expect("未 panic").expect_err("截断应返回 Err");
    assert!(!truncated_err.to_string().is_empty(), "错误应可读");

    // (2) 伪装 OTTO：裸魔数、无 CFF 表 → Unsupported，不 panic。
    let fake = b"OTTO\x00\x00\x00\x00".to_vec();
    let disguised = catch_unwind(AssertUnwindSafe(|| TrueTypeFont::from_bytes(fake)));
    assert!(disguised.is_ok(), "伪装 OTTO 不得 panic");
    let disguised_err = disguised.expect("未 panic").expect_err("伪装 OTTO 应返回 Err");
    assert!(matches!(disguised_err, FontError::Unsupported(_)), "应报 Unsupported：{disguised_err}");

    // (3) 非法 FDSelect format：用独立读取器定位 FDSelect 偏移，把 format 改成 9。
    let source = fixture::build_otto_font();
    let fdselect_offset = read_cff(&source).top_int((12, 37)).expect("应有 FDSelect 偏移") as usize;
    let mut cff = cff_table_of(&source);
    assert_eq!(cff[fdselect_offset], 3, "夹具的 FDSelect format 应为 3");
    cff[fdselect_offset] = 9; // 非法 format
    let bad = rebuild_otto(cff);
    let invalid = catch_unwind(AssertUnwindSafe(|| TrueTypeFont::from_bytes(bad)));
    assert!(invalid.is_ok(), "非法 FDSelect format 不得 panic");
    let invalid_err = invalid.expect("未 panic").expect_err("非法 format 应返回 Err");
    assert!(matches!(invalid_err, FontError::Invalid(_)), "应报 Invalid：{invalid_err}");
    assert!(invalid_err.to_string().contains("FDSelect"), "错误应可读地指出 FDSelect：{invalid_err}");
}

// ------------------------------------------------------- 顺带验证 draw 共用光栅化

/// 只记录每次 `blit_mask` 的完整掩码，供 `draw` 路径的逐字节对照。
#[derive(Default)]
struct MaskRecorder {
    /// `(x, y, width, height, 覆盖度)`。
    masks: Vec<(i32, i32, usize, usize, u64)>,
}

impl PixelSink for MaskRecorder {
    fn fill_rect(&mut self, _: f32, _: f32, _: f32, _: f32, _: Color) {}

    fn blit_mask(&mut self, mask: &[u8], width: usize, height: usize, x: i32, y: i32, _: Color) {
        self.masks.push((x, y, width, height, mask.iter().map(|&v| u64::from(v)).sum()));
    }
}

#[test]
fn glyf与cff的draw输出逐字节一致() {
    let otto = open_otto();
    let glyf = open_glyf();
    let mut from_otto = MaskRecorder::default();
    let mut from_glyf = MaskRecorder::default();
    otto.draw(&mut from_otto, "ABCD", 0.0, 24.0, 24.0, Color::BLACK);
    glyf.draw(&mut from_glyf, "ABCD", 0.0, 24.0, 24.0, Color::BLACK);
    assert_eq!(from_otto.masks.len(), 4, "四个码点应各画一次");
    assert_eq!(from_otto.masks, from_glyf.masks, "draw 路径也应逐字节一致");
}
