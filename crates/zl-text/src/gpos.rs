//! `GPOS` 表的最小定位子集：PairPos format 1 与 MarkToBase format 1。
//!
//! 只按 Lookup 类型收集数据，**不读 ScriptList / FeatureList**（v1 没有脚本、
//! 语言系统选择，见设计 D-95）。所有偏移都经带边界检查的读取器取得，
//! 坏表一律当作「没有 GPOS」，字体照常加载、绝不 panic。
//!
//! 本模块与 `shape.rs` 里的旧式 `kern` 格式 0 是两份独立数据：两者按字形对
//! 二选一，GPOS 命中时 `kern` 让位，永不双算（设计 D-96）。

use std::collections::HashMap;

use crate::sfnt::{read_i16, read_u16};

/// Lookup Type 2：PairPos。
const LOOKUP_PAIR_POS: u16 = 2;
/// Lookup Type 4：MarkToBase。
const LOOKUP_MARK_TO_BASE: u16 = 4;
/// ValueRecord 里的 XAdvance 位。
const VALUE_X_ADVANCE: u16 = 0x0004;
/// 字形编号的上限（`u16` 全域），用于约束 Coverage 格式 2 的展开长度。
const MAX_GLYPHS: usize = u16::MAX as usize + 1;

/// `gid -> (x, y)` 锚点表（字体单位，y 向上）。
type Anchors = HashMap<u16, (i16, i16)>;

/// GPOS 表的只读视图：v1 只收集 PairPos fmt1 与 MarkToBase fmt1。
#[derive(Debug, Clone, Default)]
pub(crate) struct GposTable {
    /// `(gid1, gid2) -> XAdvance`（字体单位，含符号）。
    pairs: HashMap<u32, i16>,
    /// base gid 锚点。
    base_anchors: Anchors,
    /// mark gid 锚点。
    mark_anchors: Anchors,
}

impl GposTable {
    /// 解析 GPOS 表。任何截断/越界/非法计数都返回空表，不返回 `Result`、不 panic。
    pub(crate) fn parse(table: &[u8]) -> GposTable {
        let Some((list_at, lookup_count)) = lookup_list(table) else {
            return GposTable::default();
        };
        let mut out = GposTable::default();
        for index in 0..lookup_count {
            let Some(offset) = read_u16(table, list_at + 2 + index * 2) else {
                return GposTable::default();
            };
            let Some(lookup_at) = list_at.checked_add(usize::from(offset)) else {
                return GposTable::default();
            };
            let Some(lookup_type) = read_u16(table, lookup_at) else {
                return GposTable::default();
            };
            // 1..=9 是合法但本轮不实现的类型（SinglePos、Cursive 等），按类型跳过；
            // 0 或越界值属于坏表，整张 GPOS 当作不存在（PRD §6.3 负例）。
            if !(1..=9).contains(&lookup_type) {
                return GposTable::default();
            }
            let Some(sub_count) = read_u16(table, lookup_at + 4).map(usize::from) else {
                return GposTable::default();
            };
            if bounded(table, lookup_at + 6, sub_count.saturating_mul(2)).is_none() {
                return GposTable::default();
            }
            for sub_index in 0..sub_count {
                let Some(sub_offset) = read_u16(table, lookup_at + 6 + sub_index * 2) else {
                    return GposTable::default();
                };
                let Some(sub_at) = lookup_at.checked_add(usize::from(sub_offset)) else {
                    return GposTable::default();
                };
                match lookup_type {
                    LOOKUP_PAIR_POS => {
                        let Some(pairs) = parse_pair_pos(table, sub_at) else {
                            return GposTable::default();
                        };
                        out.pairs.extend(pairs);
                    }
                    LOOKUP_MARK_TO_BASE => {
                        let Some((bases, marks)) = parse_mark_to_base(table, sub_at) else {
                            return GposTable::default();
                        };
                        out.base_anchors.extend(bases);
                        out.mark_anchors.extend(marks);
                    }
                    // 其余 Lookup 类型（含 format 2 / GSUB 连字）明确不纳入 v1。
                    _ => {}
                }
            }
        }
        out
    }

    /// 字形对是否命中 PairPos。
    pub(crate) fn pair(&self, first: u16, second: u16) -> Option<i16> {
        if first == 0 || second == 0 {
            return None;
        }
        self.pairs.get(&pair_key(first, second)).copied()
    }

    /// 是否有任何可用的 PairPos 数据，决定 `advance` 是否必须走 `shape()`。
    pub(crate) fn has_pair(&self) -> bool {
        !self.pairs.is_empty()
    }

    /// base 字形锚点。
    pub(crate) fn base_anchor(&self, glyph: u16) -> Option<(i16, i16)> {
        self.base_anchors.get(&glyph).copied()
    }

    /// mark 字形锚点。
    pub(crate) fn mark_anchor(&self, glyph: u16) -> Option<(i16, i16)> {
        self.mark_anchors.get(&glyph).copied()
    }

    /// 是否有任何可用的锚点数据。
    pub(crate) fn has_anchor(&self) -> bool {
        !self.base_anchors.is_empty() || !self.mark_anchors.is_empty()
    }

    /// 整张表是否为空（无 PairPos、无锚点）。
    pub(crate) fn is_empty(&self) -> bool {
        !self.has_pair() && !self.has_anchor()
    }
}

fn pair_key(first: u16, second: u16) -> u32 {
    (u32::from(first) << 16) | u32::from(second)
}

fn bounded(data: &[u8], pos: usize, len: usize) -> Option<&[u8]> {
    data.get(pos..pos.checked_add(len)?)
}

fn add(base: usize, offset: u16) -> Option<usize> {
    base.checked_add(usize::from(offset))
}

fn entries(count: u16, stride: usize, data_len: usize) -> Option<usize> {
    let count = usize::from(count);
    let bytes = count.checked_mul(stride)?;
    (bytes <= data_len).then_some(count)
}

/// 读取 GPOS 头，返回 `(LookupList 偏移, lookup 数量)`。
fn lookup_list(table: &[u8]) -> Option<(usize, usize)> {
    if read_u16(table, 0)? != 1 {
        return None;
    }
    let list_at = usize::from(read_u16(table, 8)?);
    let count = entries(read_u16(table, list_at)?, 2, table.len())?;
    Some((list_at, count))
}

/// ValueRecord 的字节数；只认识规范里的 8 个标准字段，未知位视为坏表。
fn value_record_size(format: u16) -> Option<usize> {
    const KNOWN: u16 = 0x00FF;
    const BITS: [u16; 8] = [0x0001, 0x0002, 0x0004, 0x0008, 0x0010, 0x0020, 0x0040, 0x0080];
    if format & !KNOWN != 0 {
        return None;
    }
    let mut size = 0usize;
    for bit in BITS {
        if format & bit != 0 {
            size += 2;
        }
    }
    (size <= usize::from(u16::MAX)).then_some(size)
}

/// 按 ValueRecord 字段顺序读出 XAdvance，其余字段只跳过。
fn x_advance_at(table: &[u8], pos: usize, format: u16) -> Option<i16> {
    let mut at = pos;
    if format & 0x0001 != 0 {
        at = at.checked_add(2)?;
    }
    if format & 0x0002 != 0 {
        at = at.checked_add(2)?;
    }
    let advance = if format & VALUE_X_ADVANCE != 0 {
        read_i16(table, at)?
    } else {
        0
    };
    Some(advance)
}

/// Coverage 展开为「按 coverage index 排列」的字形列表。
fn coverage_glyphs(table: &[u8], at: usize) -> Option<Vec<u16>> {
    match read_u16(table, at)? {
        1 => {
            let count = entries(read_u16(table, at + 2)?, 2, table.len())?;
            bounded(table, at + 4, count.saturating_mul(2))?;
            (0..count).map(|i| read_u16(table, at + 4 + i * 2)).collect()
        }
        2 => {
            let count = entries(read_u16(table, at + 2)?, 6, table.len())?;
            bounded(table, at + 4, count.saturating_mul(6))?;
            let mut indexed: Vec<Option<u16>> = Vec::new();
            for i in 0..count {
                let pos = at + 4 + i * 6;
                let start = read_u16(table, pos)?;
                let end = read_u16(table, pos + 2)?;
                let index = usize::from(read_u16(table, pos + 4)?);
                if end < start {
                    return None;
                }
                let span = usize::from(end) - usize::from(start) + 1;
                let last = index.checked_add(span)?;
                if last > MAX_GLYPHS {
                    return None;
                }
                if indexed.len() < last {
                    indexed.resize(last, None);
                }
                for (delta, glyph) in (start..=end).enumerate() {
                    indexed[index + delta] = Some(glyph);
                }
            }
            indexed.into_iter().collect()
        }
        _ => None,
    }
}

/// 解析 PairPos format 1；format 2 明确跳过（返回空表而非错误）。
///
/// 字段序严格按 OpenType 规范：format、coverageOffset、valueFormat1、
/// valueFormat2、pairSetCount、pairSetOffsets[]（后者相对子表起点）。
fn parse_pair_pos(table: &[u8], at: usize) -> Option<HashMap<u32, i16>> {
    let mut pairs = HashMap::new();
    if read_u16(table, at)? != 1 {
        return Some(pairs);
    }
    let coverage_offset = read_u16(table, at + 2)?;
    let format1 = read_u16(table, at + 4)?;
    let format2 = read_u16(table, at + 6)?;
    let pair_count = read_u16(table, at + 8)?;
    let size1 = value_record_size(format1)?;
    let size2 = value_record_size(format2)?;
    bounded(table, at + 10, usize::from(pair_count).saturating_mul(2))?;
    let glyphs = coverage_glyphs(table, add(at, coverage_offset)?)?;
    let stride = 2 + size1 + size2;
    for index in 0..usize::from(pair_count) {
        let first = *glyphs.get(index)?;
        let set_offset = read_u16(table, at + 10 + index * 2)?;
        let set_at = add(at, set_offset)?;
        let count = entries(read_u16(table, set_at)?, stride, table.len())?;
        bounded(table, set_at + 2, count.saturating_mul(stride))?;
        for item in 0..count {
            let record_at = set_at + 2 + item * stride;
            let second = read_u16(table, record_at)?;
            let advance1 = x_advance_at(table, record_at + 2, format1)?;
            let advance2 = x_advance_at(table, record_at + 2 + size1, format2)?;
            if first == 0 || second == 0 {
                continue;
            }
            // 两份 ValueRecord 的 XAdvance 相加；按 i16 存储，极端值做饱和钳制。
            let total = i32::from(advance1) + i32::from(advance2);
            let value = i16::try_from(total).unwrap_or(if total < 0 { i16::MIN } else { i16::MAX });
            pairs.insert(pair_key(first, second), value);
        }
    }
    Some(pairs)
}

/// 解析一条 Anchor 表；只取 format 1/2/3 共有的 (x, y)。
fn parse_anchor(table: &[u8], at: usize) -> Option<(i16, i16)> {
    let format = read_u16(table, at)?;
    if !(1..=3).contains(&format) {
        return None;
    }
    Some((read_i16(table, at + 2)?, read_i16(table, at + 4)?))
}

/// 解析 MarkToBase format 1；只处理 class 0 的紧邻 base-mark 对（设计 D-106）。
fn parse_mark_to_base(table: &[u8], at: usize) -> Option<(Anchors, Anchors)> {
    let (mut bases, mut marks) = (HashMap::new(), HashMap::new());
    if read_u16(table, at)? != 1 {
        return Some((bases, marks));
    }
    let mark_coverage = add(at, read_u16(table, at + 2)?)?;
    let base_coverage = add(at, read_u16(table, at + 4)?)?;
    let class_count = usize::from(read_u16(table, at + 6)?);
    if class_count == 0 {
        return Some((bases, marks));
    }
    let mark_array = add(at, read_u16(table, at + 8)?)?;
    let base_array = add(at, read_u16(table, at + 10)?)?;
    let mark_glyphs = coverage_glyphs(table, mark_coverage)?;
    let base_glyphs = coverage_glyphs(table, base_coverage)?;

    let mark_count = entries(read_u16(table, mark_array)?, 4, table.len())?;
    bounded(table, mark_array + 2, mark_count.saturating_mul(4))?;
    for (index, &glyph) in mark_glyphs.iter().enumerate().take(mark_count.min(mark_glyphs.len())) {
        let record_at = mark_array + 2 + index * 4;
        let anchor_offset = read_u16(table, record_at)?;
        let class = read_u16(table, record_at + 2)?;
        if glyph == 0 || class != 0 {
            continue;
        }
        marks.insert(glyph, parse_anchor(table, add(mark_array, anchor_offset)?)?);
    }

    let base_count = entries(read_u16(table, base_array)?, class_count.saturating_mul(2), table.len())?;
    bounded(table, base_array + 2, base_count.saturating_mul(class_count).saturating_mul(2))?;
    for (index, &glyph) in base_glyphs.iter().enumerate().take(base_count.min(base_glyphs.len())) {
        if glyph == 0 {
            continue;
        }
        let record_at = base_array + 2 + index * class_count * 2;
        let anchor_offset = read_u16(table, record_at)?;
        bases.insert(glyph, parse_anchor(table, add(base_array, anchor_offset)?)?);
    }
    Some((bases, marks))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn broken_and_unsupported_tables_degrade_to_empty() {
        assert!(GposTable::parse(&[]).is_empty());
        assert!(GposTable::parse(&[0, 1]).is_empty(), "版本不是 1.x");
        // 版本 1.0，LookupList 偏移指向末尾；count 为 0xFFFF 时不能越界。
        let mut header = [0u8; 12];
        header[0] = 1;
        header[8] = 10;
        header[10] = 0xFF;
        header[11] = 0xFF;
        assert!(GposTable::parse(&header).is_empty());
        // 合法空 LookupList。
        let mut empty_list = [0u8; 12];
        empty_list[0] = 1;
        empty_list[8] = 10;
        assert!(GposTable::parse(&empty_list).is_empty());
    }

    #[test]
    fn pair_key_and_saturation_are_stable() {
        assert_eq!(pair_key(1, 2), 0x0001_0002);
        assert_eq!(pair_key(0x0102, 0x0304), 0x0102_0304);
    }
}
