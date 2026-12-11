//! 字符映射（`cmap`）与水平步进（`hmtx`）。
//!
//! `cmap` 只实现浏览器实际会遇到两种格式：格式 4（BMP，段 + 增量/字形数组）和
//! 格式 12（平面细分，二分查找）。`hmtx` 里前 `numberOfHMetrics` 个字形带左跨距，
//! 其余字形共用最后一项的步进。查不到的字符一律返回字形 0（`.notdef`）。

use std::sync::Arc;

use crate::sfnt::{read_u16, read_u32};
use crate::{FontError, FontResult};

/// 一张 cmap 子表的视图；字节是 cmap 表的副本（通常只有几十到几百 KB）。
#[derive(Debug, Clone)]
pub struct Cmap {
    data: Arc<[u8]>,
    /// 选中的子表在 `data` 里的偏移。
    subtable: usize,
    /// 子表格式（4 或 12）。
    format: u16,
}

/// 一条编码记录（platform, encoding, offset）。
struct EncodingRecord {
    platform: u16,
    encoding: u16,
    offset: usize,
}

impl Cmap {
    /// 解析 cmap 表，挑出最合适的 Unicode 子表。
    pub fn parse(table: &[u8]) -> FontResult<Cmap> {
        let version = read_u16(table, 0).ok_or_else(|| FontError::Invalid("cmap 表不完整".to_string()))?;
        if version != 0 {
            return Err(FontError::Invalid(format!("cmap 版本 {version} 不认识")));
        }
        let count = read_u16(table, 2).ok_or_else(|| FontError::Invalid("cmap 表不完整".to_string()))? as usize;
        let mut records = Vec::with_capacity(count);
        for i in 0..count {
            let pos = 4 + i * 8;
            let platform = read_u16(table, pos).ok_or_else(|| FontError::Invalid("cmap 表不完整".to_string()))?;
            let encoding = read_u16(table, pos + 2).ok_or_else(|| FontError::Invalid("cmap 表不完整".to_string()))?;
            let offset = read_u32(table, pos + 4).ok_or_else(|| FontError::Invalid("cmap 表不完整".to_string()))? as usize;
            records.push(EncodingRecord { platform, encoding, offset });
        }
        // 评分：全 Unicode（3/10、0/4、0/6）> Windows BMP（3/1）> Unicode BMP（0/3）> 旧式 BMP（0/0..0/2）
        let score = |r: &EncodingRecord| -> Option<u8> {
            match (r.platform, r.encoding) {
                (3, 10) | (0, 4) | (0, 6) => Some(4),
                (3, 1) => Some(3),
                (0, 3) => Some(2),
                (0, 0) | (0, 1) | (0, 2) => Some(1),
                _ => None,
            }
        };
        let mut best: Option<(u8, &EncodingRecord)> = None;
        for record in &records {
            let Some(value) = score(record) else { continue };
            let format = read_u16(table, record.offset);
            if !matches!(format, Some(4) | Some(12)) {
                continue;
            }
            if best.is_none_or(|(b, _)| value > b) {
                best = Some((value, record));
            }
        }
        let record = best.map(|(_, r)| r).ok_or_else(|| FontError::Unsupported("cmap 里没有格式 4/12 的 Unicode 子表".to_string()))?;
        let format = read_u16(table, record.offset).unwrap_or(0);
        match format {
            4 => Self::check_format4(table, record.offset)?,
            _ => Self::check_format12(table, record.offset)?,
        }
        Ok(Cmap { data: Arc::from(table), subtable: record.offset, format })
    }

    /// 选中的子表格式（4 或 12）。
    pub fn format(&self) -> u16 {
        self.format
    }

    /// 字符对应的字形编号；没有映射时为 0（`.notdef`）。
    pub fn glyph(&self, ch: char) -> u16 {
        self.lookup(u32::from(ch))
    }

    /// 码点对应的字形编号；没有映射时为 0。公开行为保持冻结。
    pub fn lookup(&self, code: u32) -> u16 {
        self.mapped_glyph(code).unwrap_or(0)
    }

    /// 内部精确判别：码点被段/组覆盖且映射到的字形编号不为 0。
    ///
    /// 供回退链区分「未映射」与「真实映射到 `.notdef`」；公开查询
    /// [`Cmap::glyph`] / [`Cmap::lookup`] 的语义不变。
    pub(crate) fn contains(&self, code: u32) -> bool {
        self.mapped_glyph(code).is_some_and(|glyph| glyph != 0)
    }

    /// 查表内部结果：`None` 表示没有覆盖，`Some(0)` 表示映射到 `.notdef`。
    fn mapped_glyph(&self, code: u32) -> Option<u16> {
        let t = &self.data;
        let s = self.subtable;
        if self.format == 4 {
            let seg_count = read_u16(t, s + 6).unwrap_or(0) as usize / 2;
            let end_codes = s + 14;
            let start_codes = end_codes + 2 * seg_count + 2;
            let id_deltas = start_codes + 2 * seg_count;
            let id_range_offsets = id_deltas + 2 * seg_count;
            for i in 0..seg_count {
                let end = u32::from(read_u16(t, end_codes + i * 2).unwrap_or(0));
                if code > end {
                    continue;
                }
                let start = u32::from(read_u16(t, start_codes + i * 2).unwrap_or(0));
                if code < start {
                    return None;
                }
                let delta = read_u16(t, id_deltas + i * 2).unwrap_or(0);
                let range_offset_pos = id_range_offsets + i * 2;
                let range_offset = read_u16(t, range_offset_pos).unwrap_or(0);
                if range_offset == 0 {
                    return Some((code as u16).wrapping_add(delta));
                }
                // glyphIndex = *(idRangeOffset[i] + &idRangeOffset[i] + 2*(c - start))
                let address = range_offset_pos + range_offset as usize + 2 * (code - start) as usize;
                let glyph = read_u16(t, address).unwrap_or(0);
                return Some(if glyph == 0 { 0 } else { glyph.wrapping_add(delta) });
            }
            None
        } else {
            let groups = read_u32(t, s + 12).unwrap_or(0) as usize;
            let (mut lo, mut hi) = (0usize, groups);
            while lo < hi {
                let mid = (lo + hi) / 2;
                let pos = s + 16 + mid * 12;
                let start = read_u32(t, pos).unwrap_or(0);
                let end = read_u32(t, pos + 4).unwrap_or(0);
                if code < start {
                    hi = mid;
                } else if code > end {
                    lo = mid + 1;
                } else {
                    let glyph = read_u32(t, pos + 8).unwrap_or(0) + (code - start);
                    return Some(u16::try_from(glyph).unwrap_or(0));
                }
            }
            None
        }
    }

    fn check_format4(table: &[u8], offset: usize) -> FontResult<()> {
        let length = read_u16(table, offset + 2).ok_or_else(bad_cmap)? as usize;
        let seg_count_x2 = read_u16(table, offset + 6).ok_or_else(bad_cmap)? as usize;
        // 头 14 字节 + endCodes + reservedPad + startCodes + idDelta + idRangeOffset
        if seg_count_x2 == 0 || !seg_count_x2.is_multiple_of(2) || offset + length > table.len() || offset + 16 + 3 * seg_count_x2 > table.len() {
            return Err(bad_cmap());
        }
        Ok(())
    }

    fn check_format12(table: &[u8], offset: usize) -> FontResult<()> {
        let length = read_u32(table, offset + 4).ok_or_else(bad_cmap)? as usize;
        let groups = read_u32(table, offset + 12).ok_or_else(bad_cmap)? as usize;
        if offset + length > table.len() || offset + 16 + groups * 12 > table.len() {
            return Err(bad_cmap());
        }
        Ok(())
    }
}

fn bad_cmap() -> FontError {
    FontError::Invalid("cmap 子表数据不完整或损坏".to_string())
}

/// `hmtx` 里的步进（字体单位）。`glyph` 超出 `number_of_h_metrics` 的字形共用最后一项的步进
/// （它们在表里只有左跨距）。数据越界时返回 0，而不是 panic。
pub fn hmtx_advance(hmtx: &[u8], number_of_h_metrics: u16, glyph: u16) -> u16 {
    let index = usize::from(glyph.min(number_of_h_metrics.saturating_sub(1)));
    read_u16(hmtx, index * 4).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn be16(values: &[u16]) -> Vec<u8> {
        values.iter().flat_map(|v| v.to_be_bytes()).collect()
    }

    /// 构造一个格式 12 子表：`(起始码点, 结束码点, 起始字形)` 的组列表。
    fn format12(groups: &[(u32, u32, u32)]) -> Vec<u8> {
        let mut out = be16(&[12, 0]);
        out.extend_from_slice(&((16 + 12 * groups.len()) as u32).to_be_bytes());
        out.extend_from_slice(&0u32.to_be_bytes());
        out.extend_from_slice(&(groups.len() as u32).to_be_bytes());
        for (start, end, glyph) in groups {
            out.extend_from_slice(&start.to_be_bytes());
            out.extend_from_slice(&end.to_be_bytes());
            out.extend_from_slice(&glyph.to_be_bytes());
        }
        out
    }

    /// 构造一个格式 4 子表：每段用 idDelta 映射，末尾附上 0xFFFF → 0 的必需段。
    fn format4(segments: &[(u16, u16, u16)]) -> Vec<u8> {
        let mut segs = segments.to_vec();
        segs.push((0xFFFF, 0xFFFF, 1));
        let seg_count = segs.len();
        let mut sub = vec![4u16, 0, 0, (seg_count * 2) as u16];
        // searchRange 等字段按规范计算，但查找不依赖它们
        let entry_selector = seg_count.ilog2() as usize;
        let search_range = (1usize << (entry_selector + 1)) as u16;
        sub.extend_from_slice(&[search_range, entry_selector as u16, (seg_count * 2) as u16 - search_range]);
        sub.extend(segs.iter().map(|s| s.1));
        sub.push(0);
        sub.extend(segs.iter().map(|s| s.0));
        sub.extend(segs.iter().map(|s| s.2));
        sub.extend(std::iter::repeat_n(0, seg_count));
        be16(&sub)
    }

    fn cmap_table(subtables: &[(u16, u16, Vec<u8>)]) -> Vec<u8> {
        let mut out = be16(&[0, subtables.len() as u16]);
        let mut offset = 4 + 8 * subtables.len();
        let mut body = Vec::new();
        for (platform, encoding, data) in subtables {
            out.extend_from_slice(&be16(&[*platform, *encoding]));
            out.extend_from_slice(&(offset as u32).to_be_bytes());
            offset += data.len();
            body.extend_from_slice(data);
        }
        out.extend(body);
        out
    }

    #[test]
    fn format4_lookup_and_notdef() {
        let sub = format4(&[(0x41, 0x5A, 1u16.wrapping_sub(0x41)), (0x4E2D, 0x4E2D, 100u16.wrapping_sub(0x4E2D))]);
        let cmap = Cmap::parse(&cmap_table(&[(3, 1, sub)])).unwrap();
        assert_eq!(cmap.format(), 4);
        assert_eq!(cmap.glyph('A'), 1);
        assert_eq!(cmap.glyph('Z'), 26);
        assert_eq!(cmap.glyph('中'), 100);
        assert_eq!(cmap.glyph('a'), 0, "小写字母不在任何段里 → .notdef");
        assert_eq!(cmap.lookup(0xFFFF), 0);
    }

    #[test]
    fn format12_lookup_and_best_subtable_selection() {
        // 格式 12：两个组，含 BMP 之外的码点
        let sub = format12(&[(0x41, 0x5A, 1), (0x2_0000, 0x2_0002, 500)]);
        let table = cmap_table(&[(0, 3, format4(&[(0x41, 0x41, 7)])), (3, 10, sub)]);
        let cmap = Cmap::parse(&table).unwrap();
        assert_eq!(cmap.format(), 12, "全 Unicode 子表优先于 BMP 子表");
        assert_eq!(cmap.glyph('B'), 2);
        assert_eq!(cmap.lookup(0x2_0001), 501);
        assert_eq!(cmap.lookup(0x2_0003), 0);
        assert_eq!(cmap.glyph('中'), 0);

        // 只有格式 4 可用时退回它；版本号不为 0 则拒绝
        let table = cmap_table(&[(0, 3, format4(&[(0x41, 0x41, 7u16.wrapping_sub(0x41))]))]);
        assert_eq!(Cmap::parse(&table).unwrap().glyph('A'), 7);
        let mut bad = table.clone();
        bad[0..2].copy_from_slice(&1u16.to_be_bytes());
        assert!(Cmap::parse(&bad).is_err());
        assert!(Cmap::parse(&[0, 0, 0, 1, 0, 3, 0, 1, 0, 0, 0, 4, 99]).is_err(), "子表格式不支持");
        assert!(Cmap::parse(&[0]).is_err(), "截断");
    }

    #[test]
    fn contains_distinguishes_notdef_from_missing_without_changing_glyph() {
        // 格式 4：'A'→1，'a'→0（真实映射到 .notdef），'中' 不在任何段里。
        let sub = format4(&[(0x41, 0x41, 1u16.wrapping_sub(0x41)), (0x61, 0x61, 0u16.wrapping_sub(0x61))]);
        let cmap = Cmap::parse(&cmap_table(&[(3, 1, sub)])).unwrap();
        assert_eq!(cmap.glyph('A'), 1);
        assert!(cmap.contains(u32::from('A')));
        assert_eq!(cmap.glyph('a'), 0);
        assert!(!cmap.contains(u32::from('a')), "显式映射到 gid0 不算有字形");
        assert_eq!(cmap.glyph('中'), 0);
        assert!(!cmap.contains(u32::from('中')), "段间隙也没有字形");
        assert!(!cmap.contains(0xFFFF), "必需的终止段映射到 gid0");

        // 格式 12：组内起始字形为 0 的码点同样是「显式 .notdef」。
        let sub = format12(&[(0x41, 0x5A, 1), (0x61, 0x62, 0)]);
        let cmap = Cmap::parse(&cmap_table(&[(3, 10, sub)])).unwrap();
        assert_eq!(cmap.lookup(u32::from('A')), 1);
        assert!(cmap.contains(u32::from('A')));
        assert_eq!(cmap.lookup(u32::from('a')), 0);
        assert!(!cmap.contains(u32::from('a')));
        assert_eq!(cmap.lookup(u32::from('b')), 1);
        assert!(cmap.contains(u32::from('b')));
        assert!(!cmap.contains(u32::from('中')));
    }

    #[test]
    fn tiny_fixture_cmap() {
        let font = crate::Sfnt::from_bytes(crate::tiny_font::build_tiny()).unwrap();
        let cmap = Cmap::parse(font.table(b"cmap").unwrap()).unwrap();
        assert_eq!(cmap.glyph('A'), 1);
        assert_eq!(cmap.glyph('V'), 2);
        assert_eq!(cmap.glyph('Ä'), 3);
        assert_eq!(cmap.glyph('■'), 4);
        assert_eq!(cmap.glyph('中'), 0, "夹具里没有中文");
    }

    #[test]
    fn hmtx_advance_and_lsb() {
        // 3 个字形，前 2 个带度量（步进, 跨距）；glyph 2 共用 glyph 1 的步进 700
        let hmtx = be16(&[600, 10, 700, 20, 30]);
        assert_eq!(hmtx_advance(&hmtx, 2, 0), 600);
        assert_eq!(hmtx_advance(&hmtx, 2, 1), 700);
        assert_eq!(hmtx_advance(&hmtx, 2, 2), 700);
        assert_eq!(hmtx_advance(&hmtx, 2, 9), 700, "越界字形也退回最后一项");
        assert_eq!(hmtx_advance(&[], 1, 0), 0, "空表不 panic");
        assert_eq!(hmtx_advance(&hmtx, 0, 0), 600, "numberOfHMetrics 为 0 时不 panic");
    }
}
