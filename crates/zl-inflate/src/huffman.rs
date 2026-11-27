#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! 规范 Huffman 码表的构造与解码，以及 DEFLATE 的固定表。
//!
//! 这里用的是 zlib `puff` 那套「按码长计数 + 按码长排序的符号表」的表示法：
//! 解码时逐位累积码字，用码长计数直接算出符号在表里的位置。
//! 好处是内存占用只跟码表里有多少个符号有关，与码长无关，
//! 不需要像查表法那样为 15 位码准备三万多项的查找表。

use crate::InflateError;

/// Huffman 码长的上限（RFC 1951 规定码长最多 15 位）。
pub const MAX_BITS: usize = 15;

/// 固定 Huffman 块的字面量/长度码长表（RFC 1951 §3.2.6）。
///
/// 0..=143 是 8 位，144..=255 是 9 位，256..=279（末尾块与部分长度码）是 7 位，
/// 280..=287 是 8 位。
pub fn fixed_literal_lengths() -> [u8; 288] {
    let mut lengths = [0u8; 288];
    for (symbol, slot) in lengths.iter_mut().enumerate() {
        *slot = match symbol {
            0..=143 => 8,
            144..=255 => 9,
            256..=279 => 7,
            _ => 8,
        };
    }
    lengths
}

/// 固定 Huffman 块的距离码长表：32 个码字，每个 5 位。
pub fn fixed_distance_lengths() -> [u8; 32] {
    [5u8; 32]
}

/// 一棵规范 Huffman 码表。
#[derive(Debug, Clone)]
pub struct Huffman {
    /// `counts[len]` 是码长恰好为 `len` 的码字个数（`counts[0]` 恒为 0）。
    counts: [u16; MAX_BITS + 1],
    /// 按（码长升序，同码长按符号升序）排列的符号表。
    symbols: Vec<u16>,
    /// 码长集合是否恰好构成一棵完整的树（没有「空位」）。
    complete: bool,
}

impl Huffman {
    /// 用一组码长构造码表。
    ///
    /// 码长为 0 表示该符号没有码字。码长超过 15 位或码长集合超额分配
    /// （同一个前缀被分配给太多码字）都会返回错误。
    /// 码长集合不完整（存在空位）不算错误——DEFLATE 允许距离表为空，
    /// 也允许只含一个 1 位码字；是否可用由调用方用 [`Huffman::is_complete`] 判断。
    pub fn new(lengths: &[u8]) -> Result<Huffman, InflateError> {
        let mut counts = [0u16; MAX_BITS + 1];
        for &len in lengths {
            if len as usize > MAX_BITS {
                return Err(InflateError::InvalidHuffmanTable("码长超过 15 位"));
            }
            counts[len as usize] += 1;
        }

        // 从最短的码长开始，每层可用的前缀翻倍，再减去这一层实际用掉的码字。
        // 最后剩下的正数就是「空位」个数，负数说明超额分配。
        //
        // 注意：这一层必须**走到码长 15**（`1..=MAX_BITS`）。
        // 少走一层就会漏掉「1 位码字已经占满前缀空间、却又出现 15 位码字」
        // 这类超额分配——两个 1 位码字用掉了全部 1 位前缀，
        // 此时任何更长的码字都无处安放。
        let mut left: i32 = 1;
        for &count in &counts[1..=MAX_BITS] {
            left <<= 1;
            left -= i32::from(count);
            if left < 0 {
                return Err(InflateError::InvalidHuffmanTable("码长集合超额分配"));
            }
        }

        // 按码长把符号排好序：先按码长升序，同码长内按符号升序。
        let mut offsets = [0u16; MAX_BITS + 2];
        for len in 1..=MAX_BITS {
            offsets[len + 1] = offsets[len] + counts[len];
        }
        let total = lengths.iter().filter(|&&len| len != 0).count();
        let mut symbols = vec![0u16; total];
        for (symbol, &len) in lengths.iter().enumerate() {
            if len != 0 {
                let slot = &mut offsets[len as usize];
                symbols[*slot as usize] = symbol as u16;
                *slot += 1;
            }
        }

        Ok(Huffman { counts, symbols, complete: left == 0 })
    }

    /// 码长集合是否构成完整的树。
    pub fn is_complete(&self) -> bool {
        self.complete
    }

    /// 码表里有多少个符号。
    pub fn symbol_count(&self) -> usize {
        self.symbols.len()
    }

    /// 码表里是否只有一个码长为 1 的码字。
    ///
    /// DEFLATE 只在这种情况下允许「不完整」的码表（`puff` 的判定口径）。
    pub fn is_single_one_bit_code(&self) -> bool {
        self.symbols.len() == 1 && self.counts[1] == 1
    }

    /// 从位流里解出一个符号。
    ///
    /// Huffman 码字是「高位在前」写进位流的，与额外位数的「低位在前」相反，
    /// 所以这里逐位累积码字、逐层比较。
    pub fn decode(&self, reader: &mut BitReader) -> Result<u16, InflateError> {
        let mut code: i32 = 0;
        let mut first: i32 = 0;
        let mut index: i32 = 0;
        for len in 1..=MAX_BITS {
            code |= reader.read_bit()? as i32;
            let count = i32::from(self.counts[len]);
            if code - count < first {
                let slot = (index + (code - first)) as usize;
                return self.symbols.get(slot).copied().ok_or(InflateError::InvalidHuffmanCode);
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err(InflateError::InvalidHuffmanCode)
    }
}

/// 位读取器。
///
/// DEFLATE 的位流是「低位在前」的：每个字节的最低位先被读到。
/// 这里用「字节下标 + 字节内已用位数」两个数直接定位，不做位缓冲，
/// 因此「位流用掉了多少字节」可以精确回答——gzip 需要知道 deflate 流在哪里结束。
#[derive(Debug, Clone)]
pub struct BitReader<'a> {
    /// 原始数据。
    data: &'a [u8],
    /// 当前所在字节的下标。
    pos: usize,
    /// 当前字节里已经用掉的位数（0..=7）。
    bit_offset: u8,
}

impl<'a> BitReader<'a> {
    /// 新建一个位读取器。
    pub fn new(data: &'a [u8]) -> BitReader<'a> {
        BitReader { data, pos: 0, bit_offset: 0 }
    }

    /// 读一个位。
    pub fn read_bit(&mut self) -> Result<u32, InflateError> {
        self.read_bits(1)
    }

    /// 读 `count` 个位（`count ≤ 24`），低位在前。
    pub fn read_bits(&mut self, count: u32) -> Result<u32, InflateError> {
        debug_assert!(count <= 24, "一次最多读 24 位");
        let mut value = 0u32;
        let mut remaining = count;
        while remaining > 0 {
            let byte = *self.data.get(self.pos).ok_or(InflateError::Truncated)?;
            let available = 8 - u32::from(self.bit_offset);
            let take = available.min(remaining);
            let mask = (1u32 << take) - 1;
            let chunk = (u32::from(byte) >> self.bit_offset) & mask;
            value |= chunk << (count - remaining);
            self.bit_offset += take as u8;
            remaining -= take;
            if self.bit_offset == 8 {
                self.bit_offset = 0;
                self.pos += 1;
            }
        }
        Ok(value)
    }

    /// 丢弃当前字节里剩下的位，对齐到下一个字节边界。
    pub fn align(&mut self) {
        if self.bit_offset != 0 {
            self.bit_offset = 0;
            self.pos += 1;
        }
    }

    /// 按字节读一个值（先对齐）。
    pub fn read_byte(&mut self) -> Result<u8, InflateError> {
        self.align();
        let byte = *self.data.get(self.pos).ok_or(InflateError::Truncated)?;
        self.pos += 1;
        Ok(byte)
    }

    /// 位流已经用掉了多少个字节。
    ///
    /// 当前字节只要用掉过一位，就算在位流里（它可能是块的最后一位所在的那个字节）。
    pub fn consumed_bytes(&self) -> usize {
        self.pos + usize::from(self.bit_offset > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_tables_cover_all_symbols() {
        let literal = fixed_literal_lengths();
        assert_eq!(literal.len(), 288);
        assert_eq!(literal[0], 8);
        assert_eq!(literal[143], 8);
        assert_eq!(literal[144], 9);
        assert_eq!(literal[255], 9);
        assert_eq!(literal[256], 7);
        assert_eq!(literal[279], 7);
        assert_eq!(literal[280], 8);
        assert_eq!(literal[287], 8);
        assert_eq!(fixed_distance_lengths(), [5u8; 32]);
    }

    #[test]
    fn complete_tree_is_accepted() {
        let tree = Huffman::new(&[1, 2, 2]).expect("码表应当合法");
        assert!(tree.is_complete());
        assert_eq!(tree.symbol_count(), 3);
    }

    #[test]
    fn oversubscribed_tree_is_rejected() {
        // 三个 1 位码字：前缀空间只有两个，放不下三个。
        assert_eq!(
            Huffman::new(&[1, 1, 1]).unwrap_err(),
            InflateError::InvalidHuffmanTable("码长集合超额分配")
        );
    }

    #[test]
    fn oversubscription_at_the_last_code_length_is_rejected() {
        // 两个 1 位码字已经占满 1 位的全部前缀空间，
        // 此时再出现一个 15 位码字就是超额分配。
        // 这一层曾经被漏掉（检查循环只走到码长 14）。
        let mut lengths = [0u8; 16];
        lengths[0] = 1;
        lengths[1] = 1;
        lengths[15] = 15;
        assert_eq!(
            Huffman::new(&lengths).unwrap_err(),
            InflateError::InvalidHuffmanTable("码长集合超额分配")
        );
    }

    #[test]
    fn too_long_code_length_is_rejected() {
        assert_eq!(
            Huffman::new(&[16]).unwrap_err(),
            InflateError::InvalidHuffmanTable("码长超过 15 位")
        );
    }

    #[test]
    fn bit_stream_is_lsb_first() {
        let data = [0b1010_0101, 0b0000_0011];
        let mut reader = BitReader::new(&data);
        assert_eq!(reader.read_bits(4).unwrap(), 0b0101);
        assert_eq!(reader.read_bits(4).unwrap(), 0b1010);
        assert_eq!(reader.read_bits(2).unwrap(), 0b11);
        assert_eq!(reader.read_bits(6).unwrap(), 0);
    }
}
