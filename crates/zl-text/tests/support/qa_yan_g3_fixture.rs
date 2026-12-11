//! QA（严过关）第三组独立夹具：自造字节，不复用工程师的 `g3_fixture.rs`。
//!
//! 与工程师样例刻意区分：
//!   - PairPos 命中对为 `(gid1=A, gid7=d)`，XAdvance = −250（工程师是 (1,2)=−200）；
//!   - 旧 kern 同时保留 `(1,2)=−120`、`(1,7)=−100`、`(2,7)=−80`，用于「命中让位 / 未命中仍生效 / 三值区分」；
//!   - GPOS 表结构不同：LookupList 三条 lookup（第一条 SinglePos 应被跳过），
//!     PairPos 用 Coverage **格式 2**（工程师用格式 1），valueFormat2=0（工程师为 XAdvance）；
//!   - MarkToBase 锚点改为 base(600,900) / mark(400,150)，mark 步进 0。
//! 预期：advance("Ad")=2150（GPOS）、2300（仅 kern）、2050（错误双算）；
//!       shape("A\u{0301}") 的 x_offset=−800.0、y_offset=750.0。

#[path = "tiny_font.rs"]
#[allow(dead_code)]
mod tiny_font;

pub use tiny_font::{GlyphDef, tiny_spec};

/// 写 u16 到指定位置。
fn patch(buf: &mut [u8], at: usize, value: u16) {
    if at + 2 <= buf.len() {
        buf[at..at + 2].copy_from_slice(&value.to_be_bytes());
    }
}

/// 大端 u16 序列。
fn words(values: &[u16]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_be_bytes()).collect()
}

/// 独立构造的 GPOS 表（126 字节）。偏移在构造时按游标计算，避免抄写错误。
pub fn gpos_table_y() -> Vec<u8> {
    let mut b = Vec::new();
    b.extend(std::iter::repeat_n(0u8, 10)); // 头：0 major / 2 minor / 4 script / 6 feature / 8 lookupList

    let script_at = b.len();
    b.extend_from_slice(&0u16.to_be_bytes()); // ScriptList count=0
    let feature_at = b.len();
    b.extend_from_slice(&0u16.to_be_bytes()); // FeatureList count=0

    let lookup_at = b.len();
    b.extend(std::iter::repeat_n(0u8, 2 + 2 * 3)); // lookupCount + 三条偏移

    // ---- lookup[0]：SinglePos（Type 1），v1 必须跳过 ----
    let single_lookup_at = b.len();
    b.extend_from_slice(&1u16.to_be_bytes()); // lookupType=1
    b.extend_from_slice(&0u16.to_be_bytes()); // lookupFlag
    b.extend_from_slice(&1u16.to_be_bytes()); // subTableCount
    let single_sub_off = b.len();
    b.extend(std::iter::repeat_n(0u8, 2));
    let single_sub_at = b.len();
    b.extend_from_slice(&1u16.to_be_bytes()); // SinglePosFmt1 posFormat
    b.extend_from_slice(&0u16.to_be_bytes()); // coverageOffset（解析器不读）
    b.extend_from_slice(&0u16.to_be_bytes()); // valueFormat=0
    patch(&mut b, single_sub_off, (single_sub_at - single_lookup_at) as u16);

    // ---- lookup[1]：PairPos（Type 2, format 1），Coverage 格式 2 ----
    let pair_lookup_at = b.len();
    b.extend_from_slice(&2u16.to_be_bytes());
    b.extend_from_slice(&0u16.to_be_bytes());
    b.extend_from_slice(&1u16.to_be_bytes());
    let pair_sub_off = b.len();
    b.extend(std::iter::repeat_n(0u8, 2));
    let pair_fmt_at = b.len();
    b.extend_from_slice(&1u16.to_be_bytes()); // posFormat=1 @+0
    let pair_cov_off = b.len();
    b.extend(std::iter::repeat_n(0u8, 2)); // coverageOffset @+2（回填）
    // 严格按 OpenType 规范字段序：valueFormat1/2 → pairSetCount → pairSetOffsets[]。
    // （工程师夹具与 gpos.rs 解析器把 pairSetCount 放在了 +4，属非规范布局，QA 不复用。）
    b.extend_from_slice(&0x0004u16.to_be_bytes()); // valueFormat1=XAdvance @+4
    b.extend_from_slice(&0x0000u16.to_be_bytes()); // valueFormat2=0 @+6（与工程师不同）
    b.extend_from_slice(&1u16.to_be_bytes()); // pairSetCount=1 @+8
    let pair_set_off = b.len();
    b.extend(std::iter::repeat_n(0u8, 2)); // pairSetOffsets[0] @+10（回填）

    let pair_cov_at = b.len();
    b.extend_from_slice(&words(&[2, 1, 1, 7, 0])); // Coverage fmt2：gid 1..7 → index 0..6

    let pair_set_at = b.len();
    b.extend_from_slice(&words(&[1, 7])); // pairValueCount=1, secondGlyph=d(gid7)
    b.extend_from_slice(&(-250i16).to_be_bytes()); // value1.xAdvance

    patch(&mut b, pair_sub_off, (pair_fmt_at - pair_lookup_at) as u16);
    patch(&mut b, pair_cov_off, (pair_cov_at - pair_fmt_at) as u16);
    patch(&mut b, pair_set_off, (pair_set_at - pair_fmt_at) as u16);

    // ---- lookup[2]：MarkToBase（Type 4, format 1）----
    let mtb_lookup_at = b.len();
    b.extend_from_slice(&4u16.to_be_bytes());
    b.extend_from_slice(&0u16.to_be_bytes());
    b.extend_from_slice(&1u16.to_be_bytes());
    let mtb_sub_off = b.len();
    b.extend(std::iter::repeat_n(0u8, 2));
    let mtb_fmt_at = b.len();
    b.extend_from_slice(&1u16.to_be_bytes()); // posFormat=1
    let mark_cov_off = b.len();
    b.extend(std::iter::repeat_n(0u8, 2));
    let base_cov_off = b.len();
    b.extend(std::iter::repeat_n(0u8, 2));
    b.extend_from_slice(&1u16.to_be_bytes()); // markClassCount=1
    let mark_arr_off = b.len();
    b.extend(std::iter::repeat_n(0u8, 2));
    let base_arr_off = b.len();
    b.extend(std::iter::repeat_n(0u8, 2));

    let mark_cov_at = b.len();
    b.extend_from_slice(&words(&[1, 1, 8])); // mark Coverage fmt1：gid8

    let base_cov_at = b.len();
    b.extend_from_slice(&words(&[1, 1, 1])); // base Coverage fmt1：gid1(A)

    let mark_arr_at = b.len();
    b.extend_from_slice(&1u16.to_be_bytes()); // markCount=1
    let mark_anchor_off = b.len();
    b.extend(std::iter::repeat_n(0u8, 2));
    b.extend_from_slice(&0u16.to_be_bytes()); // markClass=0
    let mark_anchor_at = b.len();
    b.extend_from_slice(&1u16.to_be_bytes()); // anchorFormat=1
    b.extend_from_slice(&400i16.to_be_bytes()); // mark x
    b.extend_from_slice(&150i16.to_be_bytes()); // mark y
    patch(&mut b, mark_anchor_off, (mark_anchor_at - mark_arr_at) as u16);

    let base_arr_at = b.len();
    b.extend_from_slice(&1u16.to_be_bytes()); // baseCount=1
    let base_anchor_off = b.len();
    b.extend(std::iter::repeat_n(0u8, 2));
    let base_anchor_at = b.len();
    b.extend_from_slice(&1u16.to_be_bytes()); // anchorFormat=1
    b.extend_from_slice(&600i16.to_be_bytes()); // base x
    b.extend_from_slice(&900i16.to_be_bytes()); // base y
    patch(&mut b, base_anchor_off, (base_anchor_at - base_arr_at) as u16);

    patch(&mut b, mtb_sub_off, (mtb_fmt_at - mtb_lookup_at) as u16);
    patch(&mut b, mark_cov_off, (mark_cov_at - mtb_fmt_at) as u16);
    patch(&mut b, base_cov_off, (base_cov_at - mtb_fmt_at) as u16);
    patch(&mut b, mark_arr_off, (mark_arr_at - mtb_fmt_at) as u16);
    patch(&mut b, base_arr_off, (base_arr_at - mtb_fmt_at) as u16);

    patch(&mut b, lookup_at, 3);
    patch(&mut b, lookup_at + 2, (single_lookup_at - lookup_at) as u16);
    patch(&mut b, lookup_at + 4, (pair_lookup_at - lookup_at) as u16);
    patch(&mut b, lookup_at + 6, (mtb_lookup_at - lookup_at) as u16);

    patch(&mut b, 0, 1);
    patch(&mut b, 4, script_at as u16);
    patch(&mut b, 6, feature_at as u16);
    patch(&mut b, 8, lookup_at as u16);
    b
}

/// 独立字体规格：family=Yan-GPOS，8 个基础字形 + gid8 附件，四组 kern。
fn yan_spec() -> tiny_font::FontSpec {
    let mut spec = tiny_spec();
    spec.family = "Yan-GPOS".to_string();
    spec.cmap.push((0x0301, 8)); // U+0301 → mark gid8
    spec.glyphs.push(GlyphDef::Simple {
        advance: 0,
        contours: vec![vec![(0, 0, true), (100, 0, true), (100, 100, true), (0, 100, true)]],
    });
    // (1,2) 保留旧 kern 证明未改名；(1,7) 与 GPOS 同对用于让位；(2,7) 用于未命中仍生效。
    spec.kern = vec![(1, 2, -120), (1, 7, -100), (2, 7, -80)];
    spec
}

/// 带独立 GPOS 表的字体。
pub fn build_gpos_y() -> Vec<u8> {
    append_table_y(&tiny_font::build(&yan_spec(), 0), b"GPOS", &gpos_table_y())
}

/// 同规格但不带 GPOS 表的字体（负例基线）。
pub fn build_no_gpos_y() -> Vec<u8> {
    tiny_font::build(&yan_spec(), 0)
}

/// QA 自写的 sfnt 表追加器（独立于工程师 `append_table`）：重建目录并回填校验和。
pub fn append_table_y(font: &[u8], tag: &[u8; 4], table: &[u8]) -> Vec<u8> {
    let num = u16::from_be_bytes([font[4], font[5]]) as usize;
    let mut tables: Vec<([u8; 4], Vec<u8>)> = Vec::with_capacity(num + 1);
    for index in 0..num {
        let at = 12 + index * 16;
        if at + 16 > font.len() {
            break;
        }
        let mut name = [0u8; 4];
        name.copy_from_slice(&font[at..at + 4]);
        let offset = u32::from_be_bytes([font[at + 8], font[at + 9], font[at + 10], font[at + 11]]) as usize;
        let length = u32::from_be_bytes([font[at + 12], font[at + 13], font[at + 14], font[at + 15]]) as usize;
        if offset.checked_add(length).is_none_or(|end| end > font.len()) {
            continue;
        }
        tables.push((name, font[offset..offset + length].to_vec()));
    }
    tables.retain(|(name, _)| name != tag);
    tables.push((*tag, table.to_vec()));
    tables.sort_by_key(|(name, _)| *name);

    let count = tables.len();
    let depth = if count == 0 { 0 } else { count.ilog2() as usize };
    let search_range = 16 * (1usize << depth);
    let mut out = font[..4.min(font.len())].to_vec();
    out.resize(12, 0);
    patch(&mut out, 4, count as u16);
    patch(&mut out, 6, search_range.min(u16::MAX as usize) as u16);
    patch(&mut out, 8, depth as u16);
    patch(&mut out, 10, (16 * count).saturating_sub(search_range).min(u16::MAX as usize) as u16);

    let mut offset = 12 + 16 * count;
    let mut body = Vec::new();
    for (name, data) in &tables {
        out.extend_from_slice(name);
        out.extend_from_slice(&checksum_y(data).to_be_bytes());
        out.extend_from_slice(&(offset as u32).to_be_bytes());
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        body.extend_from_slice(data);
        body.resize(body.len() + (4 - data.len() % 4) % 4, 0);
        offset += data.len() + (4 - data.len() % 4) % 4;
    }
    out.extend(body);

    if let Some(head) = tables.iter().position(|(name, _)| name == b"head") {
        let entry = 12 + 16 * head;
        let head_offset = u32::from_be_bytes([out[entry + 8], out[entry + 9], out[entry + 10], out[entry + 11]]) as usize;
        if head_offset + 12 <= out.len() {
            out[head_offset + 8..head_offset + 12].fill(0);
        }
        let adjustment = 0xB1B0_AFBAu32.wrapping_sub(checksum_y(&out));
        if head_offset + 12 <= out.len() {
            out[head_offset + 8..head_offset + 12].copy_from_slice(&adjustment.to_be_bytes());
        }
    }
    out
}

fn checksum_y(data: &[u8]) -> u32 {
    data.chunks(4)
        .map(|c| {
            let mut b = [0u8; 4];
            b[..c.len()].copy_from_slice(c);
            u32::from_be_bytes(b)
        })
        .fold(0u32, u32::wrapping_add)
}

/// 自造拉丁主字体：family=Yan-Latin，kern (1,2)=−120，不映射中文。
pub fn build_latin_y() -> Vec<u8> {
    let mut spec = tiny_spec();
    spec.family = "Yan-Latin".to_string();
    spec.kern = vec![(1, 2, -120)];
    tiny_font::build(&spec, 0)
}

/// 自造中文次字体：family=Yan-Han，中→gid4(750)、文→gid5(850)、字→gid6(900)，
/// 不映射 A/V；kern (1,4)=−500 用于验证跨字体边界不会误套字距；
/// (4,5)=−60 用于验证段内 kern 仍生效。
pub fn build_han_y() -> Vec<u8> {
    let mut spec = tiny_spec();
    spec.family = "Yan-Han".to_string();
    spec.cmap = vec![(0x4E2D, 4), (0x6587, 5), (0x5B57, 6)];
    spec.kern = vec![(1, 4, -500), (4, 5, -60)];
    spec.glyphs[4] = GlyphDef::Simple {
        advance: 750,
        contours: vec![vec![(0, 0, true), (200, 0, true), (200, 200, true), (0, 200, true)]],
    };
    spec.glyphs[5] = GlyphDef::Simple {
        advance: 850,
        contours: vec![vec![(0, 0, true), (300, 0, true), (300, 300, true), (0, 300, true)]],
    };
    spec.glyphs[6] = GlyphDef::Simple {
        advance: 900,
        contours: vec![vec![(0, 0, true), (400, 0, true), (400, 400, true), (0, 400, true)]],
    };
    tiny_font::build(&spec, 0)
}

/// 另一枚也含 `中` 的竞品字体：family=Yan-Other，中→gid5(950)，用于顺序互换。
pub fn build_other_y() -> Vec<u8> {
    let mut spec = tiny_spec();
    spec.family = "Yan-Other".to_string();
    spec.cmap = vec![(0x4E2D, 5)];
    spec.kern = Vec::new();
    spec.glyphs[5] = GlyphDef::Simple {
        advance: 950,
        contours: vec![vec![(0, 0, true), (250, 0, true), (250, 250, true), (0, 250, true)]],
    };
    tiny_font::build(&spec, 0)
}

#[cfg(test)]
mod self_checks {
    use super::*;

    #[test]
    fn gpos_layout_positions_are_as_designed() {
        let t = gpos_table_y();
        assert_eq!(t.len(), 126, "独立 GPOS 表长度应为 126 字节");
        assert_eq!(u16::from_be_bytes([t[8], t[9]]), 14, "LookupList 偏移");
        assert_eq!(u16::from_be_bytes([t[14], t[15]]), 3, "三条 lookup");
        assert_eq!(u16::from_be_bytes([t[36], t[37]]), 2, "第二条是 PairPos");
        assert_eq!(u16::from_be_bytes([t[44], t[45]]), 1, "PairPos 子表 posFormat=1");
        assert_eq!(u16::from_be_bytes([t[48], t[49]]), 0x0004, "规范字段序：+4 是 valueFormat1");
        assert_eq!(u16::from_be_bytes([t[52], t[53]]), 1, "规范字段序：+8 是 pairSetCount");
        assert_eq!(u16::from_be_bytes([t[56], t[57]]), 2, "Coverage 格式为 2");
        assert_eq!(u16::from_be_bytes([t[72], t[73]]), 4, "第三条是 MarkToBase");
        assert_eq!(i16::from_be_bytes([t[70], t[71]]), -250, "PairPos XAdvance");
        assert_eq!(i16::from_be_bytes([t[112], t[113]]), 400, "mark x");
        assert_eq!(i16::from_be_bytes([t[114], t[115]]), 150, "mark y");
        assert_eq!(i16::from_be_bytes([t[122], t[123]]), 600, "base x");
        assert_eq!(i16::from_be_bytes([t[124], t[125]]), 900, "base y");
    }
}
