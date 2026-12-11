//! 整形：把文本拆成带位置的字形序列，以及 `kern` 表格式 0 的字距调整。
//!
//! 本模块只负责两件老本行：每个字符查一个字形，再按旧式 `kern` 格式 0
//! 调整相邻字形的间距（实现冻结）。GPOS 的 PairPos / MarkToBase 最小子集
//! 已独立落在 `crate::gpos`，GSUB 连字仍不支持。[`default_shape`] 是所有
//! 引擎的兜底实现。

use std::sync::Arc;

use crate::sfnt::read_u16;
use crate::{FontError, FontResult};

/// 整形后的一个字形。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShapedGlyph {
    /// 起始字节在原文本里的偏移（`char_indices` 的口径）。
    pub cluster: usize,
    /// 对应的字符。
    pub ch: char,
    /// 字形编号；不提供字形编号的引擎（如点阵字体）为 `None`。
    pub glyph: Option<u16>,
    /// 本字形占用的步进（px），已含与前一个字形的字距调整。
    pub advance: f32,
    /// 绘制位置相对笔位置的偏移（px）。
    pub x_offset: f32,
    /// 绘制位置相对基线的偏移（px）。
    pub y_offset: f32,
}

/// 整形结果的排布宽度。
pub fn shaped_width(glyphs: &[ShapedGlyph]) -> f32 {
    glyphs.iter().map(|g| g.advance).sum()
}

/// 默认整形：每个字符一个字形，步进由 `advance(char)` 给出，无字距调整。
/// 这是 [`TextEngine::shape`] 默认实现的主体，供不想自己整形的引擎复用。
pub fn default_shape(text: &str, mut advance: impl FnMut(char) -> f32) -> Vec<ShapedGlyph> {
    text.char_indices()
        .map(|(cluster, ch)| ShapedGlyph { cluster, ch, glyph: None, advance: advance(ch), x_offset: 0.0, y_offset: 0.0 })
        .collect()
}

/// `kern` 表里所有可用的格式 0 子表（水平字距、非交叉流）。
#[derive(Debug, Clone, Default)]
pub struct KernTable {
    data: Arc<[u8]>,
    subtables: Vec<Format0>,
}

/// 一个格式 0 子表：按 `(left, right)` 升序排列的三元组。
#[derive(Debug, Clone, Copy)]
struct Format0 {
    pairs: usize,
    count: usize,
}

// kern 覆盖字节的标志位
const HORIZONTAL: u16 = 0x0001;
const CROSS_STREAM: u16 = 0x0004;
const OVERRIDE: u16 = 0x0008;

impl KernTable {
    /// 解析 `kern` 表。只认版本 0（Microsoft/Apple 旧式布局）的格式 0 子表；
    /// 其余子表静默跳过。没有任何可用子表时返回空表。
    pub fn parse(table: &[u8]) -> FontResult<KernTable> {
        let version = read_u16(table, 0).ok_or_else(|| FontError::Invalid("kern 表不完整".to_string()))?;
        if version != 0 {
            // 版本 1 是 Apple AAT 布局，结构不同；当作没有字距信息
            return Ok(KernTable::default());
        }
        let count = read_u16(table, 2).ok_or_else(|| FontError::Invalid("kern 表不完整".to_string()))? as usize;
        let mut subtables = Vec::new();
        let mut pos = 4usize;
        for _ in 0..count {
            let sub_version = read_u16(table, pos).ok_or_else(bad_kern)?;
            let length = read_u16(table, pos + 2).ok_or_else(bad_kern)? as usize;
            let coverage = read_u16(table, pos + 4).ok_or_else(bad_kern)?;
            let horizontal = coverage & HORIZONTAL != 0;
            let format = coverage >> 8;
            let ignored = coverage & (CROSS_STREAM | OVERRIDE) != 0;
            let pairs = read_u16(table, pos + 6).ok_or_else(bad_kern)? as usize;
            if sub_version != 0 || length < 14 || pos + length > table.len() || (format == 0 && pos + 14 + pairs * 6 > table.len()) {
                return Err(bad_kern());
            }
            if format == 0 && horizontal && !ignored {
                subtables.push(Format0 { pairs: pos + 14, count: pairs });
            }
            pos += length.max(6);
        }
        Ok(KernTable { data: Arc::from(table), subtables })
    }

    /// 是否没有任何字距对。
    pub fn is_empty(&self) -> bool {
        self.subtables.is_empty()
    }

    /// 字形对 `(left, right)` 的字距调整（字体单位），没有记录时为 0。
    /// 多个子表的值相加（与 FreeType 的行为一致）。
    pub fn adjust(&self, left: u16, right: u16) -> i32 {
        let key = (u32::from(left) << 16) | u32::from(right);
        let mut sum = 0i32;
        for sub in &self.subtables {
            let (mut lo, mut hi) = (0usize, sub.count);
            while lo < hi {
                let mid = (lo + hi) / 2;
                let entry = sub.pairs + mid * 6;
                let candidate = (u32::from(read_u16(&self.data, entry).unwrap_or(0)) << 16) | u32::from(read_u16(&self.data, entry + 2).unwrap_or(0));
                if candidate < key {
                    lo = mid + 1;
                } else if candidate > key {
                    hi = mid;
                } else {
                    sum += i32::from(read_u16(&self.data, entry + 4).unwrap_or(0) as i16);
                    break;
                }
            }
        }
        sum
    }
}

fn bad_kern() -> FontError {
    FontError::Invalid("kern 表数据不完整或损坏".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TextEngine;

    #[test]
    fn default_shape_matches_advance() {
        let font = crate::BitmapFont;
        let glyphs = default_shape("To 中", |ch| font.advance(&ch.to_string(), 16.0));
        assert_eq!(glyphs.len(), 4);
        assert_eq!(shaped_width(&glyphs), font.advance("To 中", 16.0));
        assert_eq!((glyphs[3].cluster, glyphs[3].ch), (3, '中'));
        assert!(glyphs.iter().all(|g| g.glyph.is_none()));
    }

    fn kern_table(pairs: &[(u16, u16, i16)]) -> Vec<u8> {
        let mut out: Vec<u8> = Vec::new();
        out.extend_from_slice(&[0, 0, 0, 1]); // version 0, 1 个子表
        let length = 14 + 6 * pairs.len();
        out.extend_from_slice(&[0, 0]); // 子表版本 0
        out.extend_from_slice(&(length as u16).to_be_bytes());
        out.extend_from_slice(&[0, 1]); // coverage：格式 0，水平
        out.extend_from_slice(&(pairs.len() as u16).to_be_bytes());
        out.extend_from_slice(&[0; 6]); // searchRange / entrySelector / rangeShift
        for (l, r, v) in pairs {
            out.extend_from_slice(&l.to_be_bytes());
            out.extend_from_slice(&r.to_be_bytes());
            out.extend_from_slice(&v.to_be_bytes());
        }
        out
    }

    #[test]
    fn kern_format0_pairs() {
        let kern = KernTable::parse(&kern_table(&[(1, 2, -150), (1, 3, 40), (5, 6, -20)])).unwrap();
        assert!(!kern.is_empty());
        assert_eq!(kern.adjust(1, 2), -150);
        assert_eq!(kern.adjust(1, 3), 40);
        assert_eq!(kern.adjust(1, 4), 0, "二分查找落空");
        assert_eq!(kern.adjust(5, 6), -20);
        assert_eq!(kern.adjust(2, 1), 0);
        assert!(KernTable::parse(&[0, 0, 0, 0]).unwrap().is_empty(), "没有子表");
        assert!(KernTable::parse(&[0, 1, 0, 0, 0, 0]).unwrap().is_empty(), "版本 1（AAT）当作没有字距");
        assert_eq!(KernTable::parse(&[0, 0, 0, 2]).err(), Some(bad_kern()), "子表被截断");
        // 交叉流 / 覆盖标志的子表被忽略
        let mut ignored = kern_table(&[(1, 2, -150)]);
        ignored[8] = 0x00;
        ignored[9] = 0x05;
        assert!(KernTable::parse(&ignored).unwrap().is_empty());
        let tiny = crate::Sfnt::from_bytes(crate::tiny_font::build_tiny()).unwrap();
        let kern = KernTable::parse(tiny.table(b"kern").unwrap()).unwrap();
        assert_eq!(kern.adjust(1, 2), -150, "夹具里 A V 的字距");
    }
}
