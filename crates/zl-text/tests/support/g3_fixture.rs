//! 第三组工程师自测夹具：独立于冻结的 `tiny.ttf`，用既有零依赖生成器
//! 拼出「缺中文的次字体」与「带 GPOS 的字体」，再追加一张 GPOS 表。
//!
//! 夹具只服务于开发期自测；QA 按设计 §14-U5 另造数值等价但实现独立的夹具。

#[path = "tiny_font.rs"]
#[allow(dead_code)]
mod tiny_font;

use tiny_font::{GlyphDef, tiny_spec};

/// 次字体：家族名 `Tiny-CJK`，只映射 `中` 到 gid4（步进 800、200×200 实心块），
/// 不映射 `A`/`V`，也不带 `kern`，用来证明回退真的换了字形且跨字体没有字距。
pub fn build_cjk() -> Vec<u8> {
    let mut spec = tiny_spec();
    spec.family = "Tiny-CJK".to_string();
    spec.cmap = vec![(0x4E2D, 4)];
    spec.kern = Vec::new();
    spec.glyphs[4] = GlyphDef::Simple {
        advance: 800,
        contours: vec![vec![(0, 0, true), (200, 0, true), (200, 200, true), (0, 200, true)]],
    };
    tiny_font::build(&spec, 0)
}

/// 与 [`build_cjk`] 同时映射 `中` 的竞品字体，用来验证链声明顺序真正生效。
pub fn build_other_cjk() -> Vec<u8> {
    let mut spec = tiny_spec();
    spec.family = "Tiny-Other".to_string();
    spec.cmap = vec![(0x4E2D, 5)];
    spec.kern = Vec::new();
    spec.glyphs[5] = GlyphDef::Simple {
        advance: 900,
        contours: vec![vec![(0, 0, true), (300, 0, true), (300, 300, true), (0, 300, true)]],
    };
    tiny_font::build(&spec, 0)
}

/// GPOS 字体：`Tiny` 的字形/字距 + gid8 的 U+0301 附件 + 一张 GPOS 表。
///
/// GPOS 表含两条 lookup：PairPos fmt1 `(gid1,gid2) → XAdvance −200`；
/// MarkToBase fmt1 `base gid1 (500,800)`、`mark gid8 (500,100)`。
/// 旧 `kern (1,2) = −150` 保留，用于三值区分 `1800 / 1850 / 1650`。
pub fn build_gpos() -> Vec<u8> {
    let mut spec = tiny_spec();
    spec.family = "Tiny-GPOS".to_string();
    spec.cmap.push((0x0301, 8));
    spec.glyphs.push(GlyphDef::Simple {
        advance: 0,
        contours: vec![vec![(0, 0, true), (100, 0, true), (100, 100, true), (0, 100, true)]],
    });
    append_table(&tiny_font::build(&spec, 0), b"GPOS", &gpos_bytes())
}

/// 返回 GPOS 表本体，供负例夹具做截断/篡改后重新装进字体。
pub fn gpos_bytes() -> Vec<u8> {
    // 布局（相对 GPOS 表首字节）：
    //   0  头 10 字节；10 ScriptList(count=0)；12 FeatureList(count=0)；
    //   14 LookupList(2 项)；20 PairPos lookup；28 PairPos fmt1；40 PairSet；
    //   48 Coverage(A)；54 MarkToBase lookup；62 MarkToBase fmt1；
    //   74 mark Coverage；80 base Coverage；86 MarkArray；92 mark Anchor；
    //   98 BaseArray；102 base Anchor。总计 108 字节。
    let mut t = vec![0u8; 108];
    put_u16(&mut t, 0, 1); // majorVersion
    put_u16(&mut t, 2, 0); // minorVersion
    put_u16(&mut t, 4, 10); // scriptListOffset（本轮不读，只给合法值）
    put_u16(&mut t, 6, 12); // featureListOffset（同上）
    put_u16(&mut t, 8, 14); // lookupListOffset

    put_u16(&mut t, 10, 0); // ScriptList count
    put_u16(&mut t, 12, 0); // FeatureList count

    put_u16(&mut t, 14, 2); // lookupCount
    put_u16(&mut t, 16, 6); // PairPos lookup 偏移（相对 LookupList）
    put_u16(&mut t, 18, 40); // MarkToBase lookup 偏移

    put_u16(&mut t, 20, 2); // lookupType = 2 PairPos
    put_u16(&mut t, 22, 0); // lookupFlag
    put_u16(&mut t, 24, 1); // subTableCount
    put_u16(&mut t, 26, 8); // PairPos fmt1 相对 lookup 的偏移

    // PairPosFormat1 字段序按 OpenType 规范：format / coverageOffset /
    // valueFormat1 / valueFormat2 / pairSetCount / pairSetOffsets[]。
    put_u16(&mut t, 28, 1); // posFormat = 1
    put_u16(&mut t, 30, 20); // coverageOffset → 48
    put_u16(&mut t, 32, 0x0004); // valueFormat1：XAdvance
    put_u16(&mut t, 34, 0x0004); // valueFormat2：XAdvance
    put_u16(&mut t, 36, 1); // pairSetCount
    put_u16(&mut t, 38, 12); // PairSet 偏移 → 40
    put_u16(&mut t, 40, 1); // PairSet pairValueCount
    put_u16(&mut t, 42, 2); // secondGlyph = V(gid2)
    put_i16(&mut t, 44, -200); // value1.xAdvance
    put_i16(&mut t, 46, 0); // value2.xAdvance

    put_u16(&mut t, 48, 1); // Coverage format 1
    put_u16(&mut t, 50, 1); // glyphCount
    put_u16(&mut t, 52, 1); // gid A

    put_u16(&mut t, 54, 4); // lookupType = 4 MarkToBase
    put_u16(&mut t, 56, 0);
    put_u16(&mut t, 58, 1);
    put_u16(&mut t, 60, 8); // MarkToBase fmt1 相对 lookup 的偏移

    put_u16(&mut t, 62, 1); // posFormat = 1
    put_u16(&mut t, 64, 12); // markCoverageOffset → 74
    put_u16(&mut t, 66, 18); // baseCoverageOffset → 80
    put_u16(&mut t, 68, 1); // markClassCount
    put_u16(&mut t, 70, 24); // markArrayOffset → 86
    put_u16(&mut t, 72, 36); // baseArrayOffset → 98

    put_u16(&mut t, 74, 1); // mark Coverage format 1
    put_u16(&mut t, 76, 1);
    put_u16(&mut t, 78, 8); // mark gid

    put_u16(&mut t, 80, 1); // base Coverage format 1
    put_u16(&mut t, 82, 1);
    put_u16(&mut t, 84, 1); // base gid

    put_u16(&mut t, 86, 1); // markCount
    put_u16(&mut t, 88, 6); // markAnchorOffset → 92
    put_u16(&mut t, 90, 0); // markClass = 0

    put_u16(&mut t, 92, 1); // anchorFormat 1
    put_i16(&mut t, 94, 500); // mark x
    put_i16(&mut t, 96, 100); // mark y

    put_u16(&mut t, 98, 1); // baseCount
    put_u16(&mut t, 100, 4); // baseAnchorOffset[0] → 102

    put_u16(&mut t, 102, 1); // anchorFormat 1
    put_i16(&mut t, 104, 500); // base x
    put_i16(&mut t, 106, 800); // base y
    t
}

/// 把一张表追加进已有的 sfnt：重建表目录、重算偏移与 `head.checkSumAdjustment`。
pub fn append_table(font: &[u8], tag: &[u8; 4], table: &[u8]) -> Vec<u8> {
    let num = read_u16(font, 4).unwrap_or(0) as usize;
    let mut tables: Vec<([u8; 4], Vec<u8>)> = Vec::with_capacity(num + 1);
    for index in 0..num {
        let at = 12 + index * 16;
        let mut name = [0u8; 4];
        if at + 16 > font.len() {
            break;
        }
        name.copy_from_slice(&font[at..at + 4]);
        let offset = read_u32(font, at + 8).unwrap_or(0) as usize;
        let length = read_u32(font, at + 12).unwrap_or(0) as usize;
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
    let mut out = Vec::new();
    out.extend_from_slice(&font[..4.min(font.len())]);
    out.resize(12, 0);
    put_u16(&mut out, 4, count as u16);
    put_u16(&mut out, 6, search_range.min(u16::MAX as usize) as u16);
    put_u16(&mut out, 8, depth as u16);
    put_u16(&mut out, 10, (16 * count).saturating_sub(search_range).min(u16::MAX as usize) as u16);

    let mut offset = 12 + 16 * count;
    let mut body = Vec::new();
    for (name, data) in &tables {
        out.extend_from_slice(name);
        out.extend_from_slice(&checksum(data).to_be_bytes());
        out.extend_from_slice(&(offset as u32).to_be_bytes());
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        body.extend_from_slice(data);
        let padding = (4 - data.len() % 4) % 4;
        body.resize(body.len() + padding, 0);
        offset += data.len() + padding;
    }
    out.extend(body);

    // head.checkSumAdjustment：先清零再按规范回填，保证整张表目录自洽。
    if let Some(head) = tables.iter().position(|(name, _)| name == b"head") {
        let entry = 12 + 16 * head;
        let head_offset = read_u32(&out, entry + 8).unwrap_or(0) as usize;
        if head_offset + 12 <= out.len() {
            out[head_offset + 8..head_offset + 12].fill(0);
        }
        let adjustment = 0xB1B0_AFBAu32.wrapping_sub(checksum(&out));
        if head_offset + 12 <= out.len() {
            out[head_offset + 8..head_offset + 12].copy_from_slice(&adjustment.to_be_bytes());
        }
    }
    out
}

fn checksum(data: &[u8]) -> u32 {
    data.chunks(4)
        .map(|chunk| {
            let mut bytes = [0u8; 4];
            bytes[..chunk.len()].copy_from_slice(chunk);
            u32::from_be_bytes(bytes)
        })
        .fold(0u32, |acc, value| acc.wrapping_add(value))
}

fn read_u16(data: &[u8], pos: usize) -> Option<u16> {
    let bytes = data.get(pos..pos.checked_add(2)?)?;
    Some(u16::from_be_bytes([bytes[0], bytes[1]]))
}

fn read_u32(data: &[u8], pos: usize) -> Option<u32> {
    let bytes = data.get(pos..pos.checked_add(4)?)?;
    Some(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

fn put_u16(out: &mut [u8], pos: usize, value: u16) {
    if pos + 2 <= out.len() {
        out[pos..pos + 2].copy_from_slice(&value.to_be_bytes());
    }
}

fn put_i16(out: &mut [u8], pos: usize, value: i16) {
    if pos + 2 <= out.len() {
        out[pos..pos + 2].copy_from_slice(&value.to_be_bytes());
    }
}
