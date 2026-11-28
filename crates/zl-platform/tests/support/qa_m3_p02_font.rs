//! QA 自造的**最小 TrueType 字体**构造器（P02 验收用）。
//!
//! # 为什么要自己造
//!
//! P02 要验的是「按家族名回退扫描目录」这条链路能不能真的找到字体，
//! 而「找到一个能加载的字体」需要一份**能通过 `zl-text` 加载器**的字节。
//! 仓库里没有系统字体的拷贝，工程师的 `zl-text/tests/support/tiny_font.rs`
//! 是**他写的**夹具——直接复用它，我的验收就与被验收方的夹具共享了同一个
//! 假设，万一他的构造器有错，我的绿色就证明不了任何事。
//!
//! 所以这里**从零写一份**：只拼 `head/hhea/maxp/hmtx/cmap/loca/glyf/name`
//! 八张表，两个字形（0 号空，1 号一个三角形），`cmap` 用格式 4，
//! `name` 表用平台 3（Windows）/ 编码 1（UTF-16BE）/ 语言 0x409。
//!
//! 字节口径全部按 OpenType 规范逐字段对齐，不抄任何现成实现。

/// 一份最小字体的定义。
#[derive(Clone, Debug)]
pub struct FontSpec {
    /// `head.unitsPerEm`。
    pub units_per_em: u16,
    /// `name` 表（nameID 1）里的家族名。
    pub family: String,
    /// `cmap` 里 `U+0041`（`A`）映射到的字形编号。
    pub glyph_for_a: u16,
}

impl Default for FontSpec {
    fn default() -> FontSpec {
        FontSpec {
            units_per_em: 1000,
            family: "QaP02Fixture".to_string(),
            glyph_for_a: 1,
        }
    }
}

fn push_u16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_be_bytes());
}

fn push_i16(out: &mut Vec<u8>, value: i16) {
    out.extend_from_slice(&value.to_be_bytes());
}

fn push_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_be_bytes());
}

/// `name` 表（format 0）：一条 nameID 1 的记录，平台 3 / 编码 1 / 语言 0x409。
fn name_table(family: &str) -> Vec<u8> {
    let utf16: Vec<u16> = family.encode_utf16().collect();
    let mut out = Vec::new();
    push_u16(&mut out, 0); // format
    push_u16(&mut out, 1); // count
    push_u16(&mut out, 6 + 12); // stringOffset
    push_u16(&mut out, 3); // platformID：Windows
    push_u16(&mut out, 1); // encodingID：Unicode BMP
    push_u16(&mut out, 0x0409); // languageID：英语（美国）
    push_u16(&mut out, 1); // nameID：Font Family
    push_u16(&mut out, (utf16.len() * 2) as u16); // length
    push_u16(&mut out, 0); // offset
    for unit in utf16 {
        push_u16(&mut out, unit);
    }
    out
}

/// `cmap` 表：一张平台 3 / 编码 1 的格式 4 子表。
///
/// 两段：`U+0041` 映射到 `glyph_for_a`；`U+FFFF` 收尾段映射到 0。
fn cmap_table(glyph_for_a: u16) -> Vec<u8> {
    // idDelta 让 (码点 + idDelta) mod 65536 得到字形编号。
    let id_delta = glyph_for_a.wrapping_sub(0x0041);
    let mut sub = Vec::new();
    push_u16(&mut sub, 4); // format
    push_u16(&mut sub, 32); // length
    push_u16(&mut sub, 0); // language
    push_u16(&mut sub, 4); // segCountX2：两段
    push_u16(&mut sub, 4); // searchRange
    push_u16(&mut sub, 1); // entrySelector
    push_u16(&mut sub, 0); // rangeShift
    push_u16(&mut sub, 0x0041); // endCode[0]
    push_u16(&mut sub, 0xFFFF); // endCode[1]
    push_u16(&mut sub, 0); // reservedPad
    push_u16(&mut sub, 0x0041); // startCode[0]
    push_u16(&mut sub, 0xFFFF); // startCode[1]
    push_u16(&mut sub, id_delta); // idDelta[0]
    push_u16(&mut sub, 1); // idDelta[1]：0xFFFF → 0
    push_u16(&mut sub, 0); // idRangeOffset[0]
    push_u16(&mut sub, 0); // idRangeOffset[1]

    let mut out = Vec::new();
    push_u16(&mut out, 0); // version
    push_u16(&mut out, 1); // numTables
    push_u16(&mut out, 3); // platformID
    push_u16(&mut out, 1); // encodingID
    push_u32(&mut out, 12); // 子表偏移
    out.extend_from_slice(&sub);
    out
}

/// `head` 表（54 字节）。
fn head_table(units_per_em: u16, x_min: i16, y_min: i16, x_max: i16, y_max: i16) -> Vec<u8> {
    let mut out = Vec::new();
    push_u32(&mut out, 0x0001_0000); // version
    push_u32(&mut out, 0x0001_0000); // fontRevision
    push_u32(&mut out, 0); // checkSumAdjustment（装配时回填）
    push_u32(&mut out, 0x5F0F_3CF5); // magicNumber
    push_u16(&mut out, 0); // flags
    push_u16(&mut out, units_per_em);
    push_u32(&mut out, 0); // created（高）
    push_u32(&mut out, 0); // created（低）
    push_u32(&mut out, 0); // modified（高）
    push_u32(&mut out, 0); // modified（低）
    push_i16(&mut out, x_min);
    push_i16(&mut out, y_min);
    push_i16(&mut out, x_max);
    push_i16(&mut out, y_max);
    push_u16(&mut out, 0); // macStyle
    push_u16(&mut out, 8); // lowestRecPPEM
    push_i16(&mut out, 2); // fontDirectionHint
    push_i16(&mut out, 0); // indexToLocFormat：0 = 短格式
    push_i16(&mut out, 0); // glyphDataFormat
    out
}

/// `hhea` 表（36 字节）。
fn hhea_table(ascender: i16, descender: i16, num_glyphs: u16) -> Vec<u8> {
    let mut out = Vec::new();
    push_u32(&mut out, 0x0001_0000); // version
    push_i16(&mut out, ascender);
    push_i16(&mut out, descender);
    push_i16(&mut out, 0); // lineGap
    push_u16(&mut out, 1000); // advanceWidthMax
    push_i16(&mut out, 0); // minLeftSideBearing
    push_i16(&mut out, 0); // minRightSideBearing
    push_i16(&mut out, 1000); // xMaxExtent
    push_i16(&mut out, 1); // caretSlopeRise
    push_i16(&mut out, 0); // caretSlopeRun
    push_i16(&mut out, 0); // caretOffset
    for _ in 0..4 {
        push_i16(&mut out, 0); // reserved
    }
    push_i16(&mut out, 0); // metricDataFormat
    push_u16(&mut out, num_glyphs); // numberOfHMetrics
    out
}

/// `maxp` 表（32 字节，版本 1.0）。
fn maxp_table(num_glyphs: u16, max_points: u16) -> Vec<u8> {
    let mut out = Vec::new();
    push_u32(&mut out, 0x0001_0000); // version
    push_u16(&mut out, num_glyphs);
    push_u16(&mut out, max_points);
    push_u16(&mut out, 1); // maxContours
    for _ in 0..11 {
        push_u16(&mut out, 0);
    }
    out
}

/// `hmtx` 表：每个字形一项（步进 + 左跨距）。
fn hmtx_table(advances: &[u16]) -> Vec<u8> {
    let mut out = Vec::new();
    for advance in advances {
        push_u16(&mut out, *advance);
        push_i16(&mut out, 0); // leftSideBearing
    }
    out
}

/// `glyf` 表：0 号空字形 + 1 号三角形（简单字形，坐标用 16 位增量）。
fn glyf_table() -> Vec<u8> {
    let mut out = Vec::new();
    // 1 号字形：一个简单字形，3 个点。
    let mut glyph = Vec::new();
    push_i16(&mut glyph, 1); // numberOfContours
    push_i16(&mut glyph, -400); // xMin
    push_i16(&mut glyph, 0); // yMin
    push_i16(&mut glyph, 500); // xMax
    push_i16(&mut glyph, 400); // yMax
    push_u16(&mut glyph, 2); // endPtsOfContours[0]
    push_u16(&mut glyph, 0); // instructionLength
    for _ in 0..3 {
        glyph.push(0x01); // flag：在曲线上，x/y 都是 16 位增量
    }
    for delta in [100i16, 400, -500] {
        push_i16(&mut glyph, delta);
    }
    for delta in [0i16, 400, -400] {
        push_i16(&mut glyph, delta);
    }
    if glyph.len() % 2 == 1 {
        glyph.push(0);
    }
    out.extend_from_slice(&glyph);
    out
}

/// `loca` 表（短格式：偏移除以 2）。
///
/// `offsets[i]` 是第 i 个字形在 `glyf` 里的起点；表长是 `字形数 + 1` 项。
fn loca_table(offsets: &[u32]) -> Vec<u8> {
    let mut out = Vec::new();
    for offset in offsets {
        push_u16(&mut out, (offset / 2) as u16);
    }
    out
}

/// 表的校验和：按 4 字节大端 u32 求和（末尾补 0 到 4 的倍数）。
fn checksum(data: &[u8]) -> u32 {
    data.chunks(4)
        .map(|chunk| {
            let mut buffer = [0u8; 4];
            buffer[..chunk.len()].copy_from_slice(chunk);
            u32::from_be_bytes(buffer)
        })
        .fold(0u32, |acc, value| acc.wrapping_add(value))
}

/// 造一份最小 TrueType 字体（`sfntVersion = 0x00010000`）。
///
/// 生成的字体的 `name` 表里家族名是 `spec.family`；
/// `cmap` 把 `U+0041` 映射到 `spec.glyph_for_a`。
pub fn build_minimal(spec: &FontSpec) -> Vec<u8> {
    // 本构造器只造两个字形：0 号空、1 号三角形。`cmap` 的目标字形必须在其中。
    assert!(spec.glyph_for_a >= 1, "本构造器只支持把字符映射到 1 号字形");
    let num_glyphs = 2u16;
    let advances: Vec<u16> = vec![500; usize::from(num_glyphs)];

    let glyf = glyf_table();
    // 字形 0 为空（起止都是 0），字形 1 占满整段 glyf。
    let loca = loca_table(&[0, 0, glyf.len() as u32]);
    // 表目录按标签升序（规范要求；解析器也会自己排）。
    let mut tables: Vec<([u8; 4], Vec<u8>)> = vec![
        (*b"cmap", cmap_table(spec.glyph_for_a)),
        (*b"glyf", glyf.clone()),
        (*b"head", head_table(spec.units_per_em, -400, 0, 500, 400)),
        (*b"hhea", hhea_table(800, -200, num_glyphs)),
        (*b"hmtx", hmtx_table(&advances)),
        (*b"loca", loca),
        (*b"maxp", maxp_table(num_glyphs, 3)),
        (*b"name", name_table(&spec.family)),
    ];
    tables.sort_by_key(|(tag, _)| *tag);

    let num_tables = tables.len() as u16;
    let entry_selector = num_tables.ilog2() as u16;
    let search_range = (1u16 << entry_selector) * 16;
    let range_shift = num_tables * 16 - search_range;

    let mut font = Vec::new();
    push_u32(&mut font, 0x0001_0000); // sfntVersion
    push_u16(&mut font, num_tables);
    push_u16(&mut font, search_range);
    push_u16(&mut font, entry_selector);
    push_u16(&mut font, range_shift);

    // 表目录 + 表数据。先按 4 字节对齐填，最后回填偏移与长度。
    // 布局：sfnt 头(12) + 表目录(16 × 表数) + 表数据。
    let header_size = 12usize;
    let directory_size = 16 * usize::from(num_tables);
    let mut data = vec![0u8; directory_size];
    // 表数据在整份文件里的起点。
    let mut offset = (header_size + directory_size) as u32;
    let mut placed: Vec<([u8; 4], u32, u32, u32)> = Vec::new(); // tag, offset, length, checksum
    for (tag, table) in &tables {
        let padded = (table.len() + 3) / 4 * 4;
        placed.push((*tag, offset, table.len() as u32, checksum(table)));
        offset += padded as u32;
        data.extend_from_slice(table);
        data.extend(std::iter::repeat(0u8).take(padded - table.len()));
    }
    for (index, (tag, table_offset, length, sum)) in placed.iter().enumerate() {
        let base = 16 * index;
        data[base..base + 4].copy_from_slice(tag);
        data[base + 4..base + 8].copy_from_slice(&sum.to_be_bytes());
        data[base + 8..base + 12].copy_from_slice(&table_offset.to_be_bytes());
        data[base + 12..base + 16].copy_from_slice(&length.to_be_bytes());
    }
    font.extend_from_slice(&data);

    // 回填 head.checkSumAdjustment：0xB1B0AFBA - 整份文件的校验和。
    let total = checksum(&font);
    let adjustment = 0xB1B0_AFBAu32.wrapping_sub(total);
    let head_offset = placed
        .iter()
        .find(|(tag, _, _, _)| tag == b"head")
        .map(|(_, head_offset, _, _)| *head_offset as usize)
        .expect("表目录里一定有 head");
    font[head_offset + 8..head_offset + 12].copy_from_slice(&adjustment.to_be_bytes());
    font
}
