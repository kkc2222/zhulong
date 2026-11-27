//! sfnt 容器解析：表目录、TTC 集合，以及 TrueType 必需表（`head/hhea/maxp/loca/hmtx`）的校验。
//!
//! 解析只记录每张表在文件里的偏移与长度，字节本体由 [`Arc`] 共享、按需切片，
//! 所以加载一个 10MB 的中文字体不会多拷贝一份数据。所有读取都经过
//! [`read_u16`] 一类的带边界检查的函数：任何越界都变成 [`FontError::Invalid`]，绝不 panic。

use std::sync::Arc;

use crate::{FontError, FontResult};

/// `0x00010000`：TrueType 与 OpenType 的标准版本号。
pub const VERSION_1_0: u32 = 0x0001_0000;
/// Apple 旧式 TrueType 文件使用的魔数 `"true"`。
const MAGIC_TRUE: u32 = 0x7472_7565;
/// TrueType 集合（TTC）的魔数 `"ttcf"`。
const MAGIC_TTCF: u32 = 0x7474_6366;
/// CFF 轮廓的 OpenType 的魔数 `"OTTO"`。
const MAGIC_OTTO: u32 = 0x4F54_544F;
/// WOFF 压缩字体的魔数 `"wOFF"`。
const MAGIC_WOFF: u32 = 0x774F_4646;
/// TTC 头的版本 2.0（多出两个 DSIG 字段）。
const TTC_VERSION_2_0: u32 = 0x0002_0000;

const TAG_HEAD: &[u8; 4] = b"head";
const TAG_HHEA: &[u8; 4] = b"hhea";
const TAG_MAXP: &[u8; 4] = b"maxp";
const TAG_HMTX: &[u8; 4] = b"hmtx";
const TAG_LOCA: &[u8; 4] = b"loca";
const TAG_GLYF: &[u8; 4] = b"glyf";
const TAG_CMAP: &[u8; 4] = b"cmap";

/// `unitsPerEm` 的合法范围（OpenType 规范）。
const MIN_UNITS_PER_EM: u16 = 16;
/// `unitsPerEm` 的合法范围（OpenType 规范）。
const MAX_UNITS_PER_EM: u16 = 16384;
/// 表数量上限：规范允许到 65535，但真实字体不超过几百张，超出视为损坏数据。
const MAX_TABLES: usize = 4096;

// ---------- 大端读取 ----------

/// 读一个大端 `u16`；越界返回 `None`。
pub(crate) fn read_u16(data: &[u8], pos: usize) -> Option<u16> {
    let b = data.get(pos..pos.checked_add(2)?)?;
    Some(u16::from_be_bytes([b[0], b[1]]))
}

/// 读一个大端 `i16`；越界返回 `None`。
pub(crate) fn read_i16(data: &[u8], pos: usize) -> Option<i16> {
    read_u16(data, pos).map(|v| v as i16)
}

/// 读一个大端 `u32`；越界返回 `None`。
pub(crate) fn read_u32(data: &[u8], pos: usize) -> Option<u32> {
    let b = data.get(pos..pos.checked_add(4)?)?;
    Some(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

/// 读一个 2.14 定点数（`i16 / 16384`）；越界返回 `None`。
pub(crate) fn read_f2dot14(data: &[u8], pos: usize) -> Option<f32> {
    read_i16(data, pos).map(|v| v as f32 / 16384.0)
}

/// 把四字节标签显示成 ASCII，用于错误消息。
fn tag_name(tag: &[u8; 4]) -> String {
    tag.iter().map(|&b| if b.is_ascii_graphic() { b as char } else { '?' }).collect()
}

// ---------- 表目录与 Sfnt ----------

/// 表目录里的一项。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TableRecord {
    /// 四字节标签，如 `b"glyf"`。
    pub tag: [u8; 4],
    /// 表的校验和（原样保留，解析时不校验）。
    pub checksum: u32,
    /// 表数据在文件里的字节偏移。
    pub offset: u32,
    /// 表数据的字节长度。
    pub length: u32,
}

/// 解析后的一个 sfnt 字体：一个 TTF 文件，或 TTC 集合中的一个 face。
#[derive(Debug, Clone)]
pub struct Sfnt {
    /// 表目录，按标签升序排列。
    pub tables: Vec<TableRecord>,
    /// 字形数量（`maxp.numGlyphs`），至少为 1（含 `.notdef`）。
    pub num_glyphs: u16,
    /// 一个 em 对应的字体单位数（`head.unitsPerEm`）。
    pub units_per_em: u16,
    /// `loca` 的格式：0 为 `u16`（实际偏移 = 值 × 2），1 为 `u32`。
    pub index_to_loc_format: i16,
    /// `hhea` 的上升部（字体单位）。
    pub ascender: i16,
    /// `hhea` 的下降部（字体单位，通常为负数）。
    pub descender: i16,
    /// `hhea` 的行间距（字体单位）。
    pub line_gap: i16,
    /// `hmtx` 里带左跨距的度量项数量（`hhea.numberOfHMetrics`）。
    pub num_h_metrics: u16,
    /// 轮廓来源：`true` 表示 `CFF ` 表（`OTTO`），`false` 表示 `glyf`/`loca`。
    is_cff: bool,
    /// 整个文件（或 TTC）的字节；所有表都从这里切片。
    data: Arc<[u8]>,
}

impl Sfnt {
    /// 解析字体文件的第一个 face。
    pub fn from_bytes(data: impl Into<Arc<[u8]>>) -> FontResult<Self> {
        Self::parse(data, 0)
    }

    /// 解析字体文件的第 `face_index` 个 face；普通 TTF 只接受 0。
    pub fn parse(data: impl Into<Arc<[u8]>>, face_index: u32) -> FontResult<Self> {
        let data: Arc<[u8]> = data.into();
        let base = face_offset(&data, face_index)?;
        let num_tables = read_u16(&data, base + 4).ok_or_else(|| truncated("表目录"))?;
        if num_tables == 0 || num_tables as usize > MAX_TABLES {
            return Err(FontError::Invalid(format!("表数量 {num_tables} 不合理")));
        }
        let mut tables = Vec::with_capacity(num_tables as usize);
        for i in 0..num_tables as usize {
            let pos = base + 12 + i * 16;
            let raw_tag = data.get(pos..pos + 4).ok_or_else(|| truncated("表目录"))?;
            let mut tag = [0u8; 4];
            tag.copy_from_slice(raw_tag);
            let checksum = read_u32(&data, pos + 4).ok_or_else(|| truncated("表目录"))?;
            let offset = read_u32(&data, pos + 8).ok_or_else(|| truncated("表目录"))?;
            let length = read_u32(&data, pos + 12).ok_or_else(|| truncated("表目录"))?;
            // 表数据必须完整地落在文件里；`offset + length` 本身也不许溢出
            offset
                .checked_add(length)
                .filter(|&end| end as usize <= data.len())
                .ok_or_else(|| FontError::Invalid(format!("表 {} 越界或文件被截断", tag_name(&tag))))?;
            tables.push(TableRecord { tag, checksum, offset, length });
        }
        // 规范要求按标签升序；个别字体不守规矩，自己排一次以便二分查找，重复标签保留第一个
        tables.sort_by_key(|r| r.tag);
        tables.dedup_by(|a, b| a.tag == b.tag);

        let mut sfnt = Sfnt {
            tables,
            num_glyphs: 0,
            units_per_em: 0,
            index_to_loc_format: 0,
            ascender: 0,
            descender: 0,
            line_gap: 0,
            num_h_metrics: 0,
            is_cff: read_u32(&data, base) == Some(MAGIC_OTTO),
            data,
        };
        sfnt.read_head()?;
        sfnt.read_hhea()?;
        sfnt.read_maxp()?;
        if sfnt.is_cff {
            // CFF 轮廓：没有 glyf/loca，改由 `CFF ` 表提供字形程序。
            sfnt.table(b"CFF ").ok_or_else(|| missing(b"CFF "))?;
            for tag in [TAG_HMTX, TAG_CMAP] {
                sfnt.table(tag).ok_or_else(|| missing(tag))?;
            }
            sfnt.check_hmtx()?;
        } else {
            for tag in [TAG_LOCA, TAG_GLYF, TAG_HMTX, TAG_CMAP] {
                sfnt.table(tag).ok_or_else(|| missing(tag))?;
            }
            sfnt.check_loca()?;
            sfnt.check_hmtx()?;
        }
        Ok(sfnt)
    }

    /// 文件里有几个 face（普通 TTF 为 1）。只读取文件头，不校验各 face 的内容。
    pub fn face_count(data: &[u8]) -> FontResult<u32> {
        match read_u32(data, 0) {
            Some(MAGIC_TTCF) => read_u32(data, 8).ok_or_else(|| truncated("TTC 头")),
            Some(VERSION_1_0) | Some(MAGIC_TRUE) => Ok(1),
            // OTTO 是单字体文件（CFF 轮廓的集合是 OTC，以 `ttcf` 开头）。
            // 只有表目录完整且含 `CFF ` 表才算可识别；裸魔数仍是不支持的格式。
            Some(MAGIC_OTTO) => {
                if otto_directory_ok(data, 0) {
                    Ok(1)
                } else {
                    Err(FontError::Unsupported(CFF_MESSAGE.to_string()))
                }
            }
            Some(MAGIC_WOFF) => Err(FontError::Unsupported("WOFF/WOFF2 压缩字体".to_string())),
            Some(other) => Err(FontError::Unsupported(format!("不是 TrueType/OpenType 字体（魔数 0x{other:08x}）"))),
            None => Err(truncated("文件头")),
        }
    }

    /// 整个文件的字节。
    pub fn data(&self) -> &[u8] {
        &self.data
    }

    /// 轮廓是否来自 `CFF ` 表（`OTTO` 字体）。
    pub fn is_cff(&self) -> bool {
        self.is_cff
    }

    /// 按标签取表数据；没有该表返回 `None`。
    pub fn table(&self, tag: &[u8; 4]) -> Option<&[u8]> {
        let index = self.tables.binary_search_by(|r| r.tag.cmp(tag)).ok()?;
        let record = self.tables[index];
        let start = record.offset as usize;
        Some(&self.data[start..start + record.length as usize])
    }

    /// 字形 `gid` 在 `glyf` 里的字节范围；空字形返回空切片，越界或 `loca` 损坏返回 `None`。
    pub fn glyph_range(&self, glyph: u16) -> Option<std::ops::Range<usize>> {
        if glyph >= self.num_glyphs {
            return None;
        }
        let loca = self.table(TAG_LOCA)?;
        let glyf_start = self.table_offset(TAG_GLYF)?;
        let glyf_len = self.table(TAG_GLYF).map_or(0, |t| t.len());
        let entry = |i: usize| -> Option<usize> {
            if self.index_to_loc_format == 0 {
                read_u16(loca, i * 2).map(|v| usize::from(v) * 2)
            } else {
                read_u32(loca, i * 4).map(|v| v as usize)
            }
        };
        let start = entry(usize::from(glyph))?;
        let end = entry(usize::from(glyph) + 1)?;
        if start > end || end > glyf_len {
            return None;
        }
        Some(glyf_start + start..glyf_start + end)
    }

    /// 表数据在文件里的起始偏移；没有该表返回 `None`。
    pub fn table_offset(&self, tag: &[u8; 4]) -> Option<usize> {
        let index = self.tables.binary_search_by(|r| r.tag.cmp(tag)).ok()?;
        Some(self.tables[index].offset as usize)
    }

    /// 字形 `gid` 在 `glyf` 里的数据；空字形是空切片，越界返回 `None`。
    pub fn glyph_data(&self, glyph: u16) -> Option<&[u8]> {
        let range = self.glyph_range(glyph)?;
        Some(&self.data[range])
    }

    /// 解析 `head`：版本、`unitsPerEm`、`indexToLocFormat`。
    fn read_head(&mut self) -> FontResult<()> {
        let head = self.table(TAG_HEAD).ok_or_else(|| missing(TAG_HEAD))?;
        if head.len() < 54 {
            return Err(truncated("head 表"));
        }
        if read_u32(head, 0) != Some(VERSION_1_0) {
            return Err(FontError::Invalid("head 表版本不是 1.0".to_string()));
        }
        let units_per_em = read_u16(head, 18).ok_or_else(|| truncated("head 表"))?;
        if !(MIN_UNITS_PER_EM..=MAX_UNITS_PER_EM).contains(&units_per_em) {
            return Err(FontError::Invalid(format!("head.unitsPerEm = {units_per_em}，应在 16..=16384")));
        }
        let loc_format = read_i16(head, 50).ok_or_else(|| truncated("head 表"))?;
        if loc_format != 0 && loc_format != 1 {
            return Err(FontError::Invalid(format!("head.indexToLocFormat = {loc_format}，只能是 0 或 1")));
        }
        self.units_per_em = units_per_em;
        self.index_to_loc_format = loc_format;
        Ok(())
    }

    /// 解析 `hhea`：版本、度量与 `numberOfHMetrics`。
    fn read_hhea(&mut self) -> FontResult<()> {
        let hhea = self.table(TAG_HHEA).ok_or_else(|| missing(TAG_HHEA))?;
        if hhea.len() < 36 {
            return Err(truncated("hhea 表"));
        }
        if read_u32(hhea, 0) != Some(VERSION_1_0) {
            return Err(FontError::Invalid("hhea 表版本不是 1.0".to_string()));
        }
        let (ascender, descender, line_gap, num_h_metrics) = (
            read_i16(hhea, 4).unwrap_or(0),
            read_i16(hhea, 6).unwrap_or(0),
            read_i16(hhea, 8).unwrap_or(0),
            read_u16(hhea, 34).unwrap_or(0),
        );
        self.ascender = ascender;
        self.descender = descender;
        self.line_gap = line_gap;
        self.num_h_metrics = num_h_metrics;
        Ok(())
    }

    /// 解析 `maxp`：版本与 `numGlyphs`。
    fn read_maxp(&mut self) -> FontResult<()> {
        let maxp = self.table(TAG_MAXP).ok_or_else(|| missing(TAG_MAXP))?;
        let version = read_u32(maxp, 0).ok_or_else(|| truncated("maxp 表"))?;
        // 0x00005000 是 CFF 版 maxp（没有 TrueType 字段），这里只要 numGlyphs
        if version != VERSION_1_0 && version != 0x0000_5000 {
            return Err(FontError::Invalid(format!("maxp 表版本 0x{version:08x} 不认识")));
        }
        let need = if version == VERSION_1_0 { 32 } else { 6 };
        if maxp.len() < need {
            return Err(truncated("maxp 表"));
        }
        let num_glyphs = read_u16(maxp, 4).unwrap_or(0);
        if num_glyphs == 0 {
            return Err(FontError::Invalid("maxp.numGlyphs 为 0".to_string()));
        }
        self.num_glyphs = num_glyphs;
        if self.num_h_metrics == 0 || self.num_h_metrics > num_glyphs {
            return Err(FontError::Invalid(format!("hhea.numberOfHMetrics = {}，应在 1..={num_glyphs}", self.num_h_metrics)));
        }
        Ok(())
    }

    /// `loca` 必须有 `numGlyphs + 1` 项，且最后一项不超出 `glyf`。
    fn check_loca(&self) -> FontResult<()> {
        let loca = self.table(TAG_LOCA).ok_or_else(|| missing(TAG_LOCA))?;
        let glyf = self.table(TAG_GLYF).ok_or_else(|| missing(TAG_GLYF))?;
        let entry_size = if self.index_to_loc_format == 0 { 2 } else { 4 };
        let needed = (usize::from(self.num_glyphs) + 1) * entry_size;
        if loca.len() < needed {
            return Err(truncated("loca 表"));
        }
        let last = if self.index_to_loc_format == 0 {
            usize::from(read_u16(loca, needed - 2).unwrap_or(0)) * 2
        } else {
            read_u32(loca, needed - 4).unwrap_or(0) as usize
        };
        if last > glyf.len() {
            return Err(FontError::Invalid(format!("loca 最后一项 {last} 超出 glyf 表长度 {}", glyf.len())));
        }
        Ok(())
    }

    /// `hmtx` 必须容得下 `numberOfHMetrics` 个完整项和其余字形的步进。
    fn check_hmtx(&self) -> FontResult<()> {
        let hmtx = self.table(TAG_HMTX).ok_or_else(|| missing(TAG_HMTX))?;
        let needed = usize::from(self.num_h_metrics) * 4 + usize::from(self.num_glyphs - self.num_h_metrics) * 2;
        if hmtx.len() < needed {
            return Err(truncated("hmtx 表"));
        }
        Ok(())
    }
}

/// 只有魔数、没有 `CFF ` 表的 `OTTO` 残片：沿用旧的「不支持」分类。
pub(crate) const CFF_MESSAGE: &str = "CFF 轮廓的 OpenType（OTTO）字体缺少完整的 CFF 表，无法解析";

/// 检查 `base` 处的 OTTO 是否有一个完整、且含 `CFF ` 表的表目录。
///
/// 这样既能让真正的 OTTO 走 CFF 路径，又能让「裸魔数」或「把 glyf 字体
/// 的表目录改写成 OTTO」这类残片继续按不支持处理（保持 M1 的既有语义）。
fn otto_directory_ok(data: &[u8], base: usize) -> bool {
    let Some(num_tables) = read_u16(data, base + 4) else {
        return false;
    };
    if num_tables == 0 || num_tables as usize > MAX_TABLES {
        return false;
    }
    let Some(end) = (base + 12).checked_add(num_tables as usize * 16) else {
        return false;
    };
    if end > data.len() {
        return false;
    }
    for index in 0..num_tables as usize {
        let pos = base + 12 + index * 16;
        if &data[pos..pos + 4] == b"CFF " {
            return true;
        }
    }
    false
}

/// 定位第 `face_index` 个 face 的表目录在文件里的偏移。
fn face_offset(data: &[u8], face_index: u32) -> FontResult<usize> {
    let magic = read_u32(data, 0).ok_or_else(|| truncated("文件头"))?;
    match magic {
        VERSION_1_0 | MAGIC_TRUE => {
            if face_index != 0 {
                return Err(FontError::Invalid(format!("普通 TTF 文件只有一个 face，不存在第 {face_index} 个")));
            }
            Ok(0)
        }
        // 完整的 OTTO（表目录含 `CFF `）交给 `Sfnt::parse` 走 CFF 路径；
        // 裸魔数或只是把别的表伪装成 OTTO 的残片沿用旧的 Unsupported 分类。
        MAGIC_OTTO => {
            if !otto_directory_ok(data, 0) {
                return Err(FontError::Unsupported(CFF_MESSAGE.to_string()));
            }
            if face_index != 0 {
                return Err(FontError::Invalid(format!("普通 OTTO 文件只有一个 face，不存在第 {face_index} 个")));
            }
            Ok(0)
        }
        MAGIC_WOFF => Err(FontError::Unsupported("WOFF/WOFF2 压缩字体".to_string())),
        MAGIC_TTCF => {
            let version = read_u32(data, 4).ok_or_else(|| truncated("TTC 头"))?;
            if version != VERSION_1_0 && version != TTC_VERSION_2_0 {
                return Err(FontError::Invalid(format!("TTC 版本 0x{version:08x} 不认识")));
            }
            let count = read_u32(data, 8).ok_or_else(|| truncated("TTC 头"))?;
            if count == 0 {
                return Err(FontError::Invalid("TTC 集合里没有任何 face".to_string()));
            }
            if face_index >= count {
                return Err(FontError::Invalid(format!("TTC 集合只有 {count} 个 face，不存在第 {face_index} 个")));
            }
            let offset = read_u32(data, 12 + 4 * face_index as usize).ok_or_else(|| truncated("TTC 头"))?;
            let base = offset as usize;
            if base + 12 > data.len() {
                return Err(FontError::Invalid(format!("TTC 第 {face_index} 个 face 的偏移 {base} 越界")));
            }
            match read_u32(data, base) {
                Some(VERSION_1_0) | Some(MAGIC_TRUE) => Ok(base),
                // OTC 容器里的 OTTO face：表目录相对整个文件，base 即为起点，
                // 且必须含 `CFF ` 表；否则是被误标的 face，仍按不支持处理。
                Some(MAGIC_OTTO) => {
                    if otto_directory_ok(data, base) {
                        Ok(base)
                    } else {
                        Err(FontError::Unsupported(format!("TTC 第 {face_index} 个 face 是 {CFF_MESSAGE}")))
                    }
                }
                _ => Err(FontError::Invalid(format!("TTC 第 {face_index} 个 face 的版本不认识"))),
            }
        }
        other => Err(FontError::Unsupported(format!("不是 TrueType/OpenType 字体（魔数 0x{other:08x}）"))),
    }
}

/// 「缺少必需的表」错误。
fn missing(tag: &[u8; 4]) -> FontError {
    FontError::Invalid(format!("缺少必需的 {} 表", tag_name(tag)))
}

/// 「数据被截断」错误。
pub(crate) fn truncated(what: &str) -> FontError {
    FontError::Invalid(format!("{what}数据不完整（文件被截断）"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TINY: fn() -> Vec<u8> = crate::tiny_font::build_tiny;

    #[test]
    fn parses_tiny_fixture_directory() {
        let font = Sfnt::from_bytes(TINY()).expect("解析夹具");
        assert_eq!(font.units_per_em, 1000);
        assert_eq!(font.num_glyphs, 8);
        assert_eq!(font.index_to_loc_format, 0);
        assert_eq!(font.num_h_metrics, 8);
        assert_eq!(font.ascender, 1200);
        assert_eq!(font.descender, -300);
        let tags: Vec<String> = font.tables.iter().map(|t| String::from_utf8_lossy(&t.tag).into_owned()).collect();
        assert_eq!(tags, ["cmap", "glyf", "head", "hhea", "hmtx", "kern", "loca", "maxp", "name"]);
        for tag in [TAG_HEAD, TAG_HHEA, TAG_MAXP, TAG_HMTX, TAG_LOCA, TAG_CMAP] {
            let table = font.table(tag).unwrap_or_else(|| panic!("缺少 {}", tag_name(tag)));
            let record = font.tables.iter().find(|r| r.tag == *tag).unwrap();
            assert_eq!(table.len(), record.length as usize);
            assert_eq!(table.as_ptr() as usize - font.data().as_ptr() as usize, record.offset as usize);
        }
    }

    #[test]
    fn glyph_ranges_follow_loca() {
        let font = Sfnt::from_bytes(TINY()).unwrap();
        let a = font.glyph_data(1).unwrap();
        assert!(!a.is_empty(), "'A' 不是空字形");
        assert_eq!(read_i16(a, 0), Some(1), "'A' 只有一条轮廓");
        assert_eq!(font.glyph_data(8), None, "越界的字形编号");
    }

    #[test]
    fn long_loca_format_is_accepted() {
        let font = Sfnt::from_bytes(crate::tiny_font::build_tiny_with_loca_format(1)).unwrap();
        assert_eq!(font.index_to_loc_format, 1);
        assert!(!font.glyph_data(1).unwrap().is_empty());
    }

    #[test]
    fn ttc_collection_faces() {
        // TTC 里的表偏移是相对整个文件的：把夹具的两份拷贝分别挪到各自的位置
        let rebase = |tiny: &[u8], base: u32| -> Vec<u8> {
            let mut copy = tiny.to_vec();
            let num_tables = read_u16(&copy, 4).unwrap() as usize;
            for i in 0..num_tables {
                let at = 12 + i * 16 + 8;
                let offset = read_u32(&copy, at).unwrap() + base;
                copy[at..at + 4].copy_from_slice(&offset.to_be_bytes());
            }
            copy
        };
        let tiny = TINY();
        let mut ttc = Vec::new();
        ttc.extend_from_slice(b"ttcf");
        ttc.extend_from_slice(&VERSION_1_0.to_be_bytes());
        ttc.extend_from_slice(&2u32.to_be_bytes());
        // 头：标签 4 + 版本 4 + 数量 4 + 两个偏移 8 = 20 字节
        ttc.extend_from_slice(&(20u32 + tiny.len() as u32).to_be_bytes());
        ttc.extend_from_slice(&20u32.to_be_bytes());
        ttc.extend_from_slice(&rebase(&tiny, 20));
        ttc.extend_from_slice(&rebase(&tiny, 20 + tiny.len() as u32));
        assert_eq!(Sfnt::face_count(&ttc).unwrap(), 2);
        assert_eq!(Sfnt::parse(ttc.clone(), 1).unwrap().num_glyphs, 8);
        assert_eq!(Sfnt::parse(ttc.clone(), 0).unwrap().units_per_em, 1000);
        assert_eq!(Sfnt::parse(ttc.clone(), 2).err(), Some(FontError::Invalid("TTC 集合只有 2 个 face，不存在第 2 个".into())));
        assert_eq!(Sfnt::from_bytes(ttc.clone()).unwrap().num_glyphs, 8, "默认取第一个 face");
        assert!(matches!(Sfnt::parse(ttc, 0x_FFFF_FFFF), Err(FontError::Invalid(_))));
    }

    #[test]
    fn rejects_bad_magic_truncation_and_versions() {
        assert_eq!(Sfnt::from_bytes(Vec::new()).err(), Some(truncated("文件头")));
        assert!(matches!(Sfnt::from_bytes(b"OTTO\x00\x00\x00\x00".to_vec()), Err(FontError::Unsupported(_))));
        assert!(matches!(Sfnt::from_bytes(b"wOFF\x00\x00\x00\x00".to_vec()), Err(FontError::Unsupported(_))));
        assert!(matches!(Sfnt::from_bytes(b"PK\x03\x04not a font at all".to_vec()), Err(FontError::Unsupported(_))));

        let tiny = TINY();
        for cut in [0, 4, 12, 40, tiny.len() / 2] {
            assert!(matches!(Sfnt::from_bytes(tiny[..cut].to_vec()), Err(FontError::Invalid(_))), "截断到 {cut} 字节应报错");
        }
        // 表偏移越界
        let mut bad = tiny.clone();
        let first_table = 12 + 8;
        bad[first_table + 8..first_table + 12].copy_from_slice(&0x7FFF_FFFFu32.to_be_bytes());
        assert!(matches!(Sfnt::from_bytes(bad), Err(FontError::Invalid(_))));

        // unitsPerEm 越界、indexToLocFormat 非法：直接改 head 表
        let head_offset = |bytes: &[u8]| -> usize {
            let num_tables = read_u16(bytes, 4).unwrap() as usize;
            (0..num_tables).map(|i| 12 + i * 16).find(|&p| &bytes[p..p + 4] == b"head").map(|p| read_u32(bytes, p + 8).unwrap() as usize).unwrap()
        };
        let mut bad = tiny.clone();
        let h = head_offset(&bad);
        bad[h + 18..h + 20].copy_from_slice(&7u16.to_be_bytes());
        assert!(matches!(Sfnt::from_bytes(bad), Err(FontError::Invalid(_))));
        let mut bad = tiny.clone();
        let h = head_offset(&bad);
        bad[h + 50..h + 52].copy_from_slice(&2i16.to_be_bytes());
        assert!(matches!(Sfnt::from_bytes(bad), Err(FontError::Invalid(_))));
    }

    #[test]
    fn missing_required_table_is_an_error() {
        // 把 kern 的标签改成 loca 之外的未知标签不影响；把 cmap 改名则必须失败
        let mut bytes = TINY();
        let num_tables = read_u16(&bytes, 4).unwrap() as usize;
        let cmap_entry = (0..num_tables).map(|i| 12 + i * 16).find(|&p| &bytes[p..p + 4] == b"cmap").unwrap();
        bytes[cmap_entry..cmap_entry + 4].copy_from_slice(b"zzzz");
        // 表目录不再有序：解析器会自己排序；但 cmap 缺失应当报错
        assert_eq!(Sfnt::from_bytes(bytes).err(), Some(FontError::Invalid("缺少必需的 cmap 表".into())));
    }
}
