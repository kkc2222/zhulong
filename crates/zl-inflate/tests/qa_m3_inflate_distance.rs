//! QA 独立验收：动态块里的**距离码表**是否被校验（缺陷 D-03 的延伸）。
//!
//! 工程师在 `7f2cca5` 里给距离码表也加了一道可用性检查：
//! 只有「空表」「恰好一个 1 位码字」「完整码」允许，其余（留了空位的
//! 不完整码表）一律拒绝，报 `InvalidHuffmanTable("距离码表不完整")`。
//!
//! 这一份**完全自造字节**：码长字母表用「符号 0..=15 各占 4 位」——
//! 16 个 4 位码正好占满 2^4 的码空间，是一个完整码，于是「码长值 L」
//! 就是符号 L 的 4 位码字（0000..1111），写起来不必查任何表；
//! 字面量/长度表用「255 个 8 位码 + 2 个 9 位码」，Kraft 和恰好为 1，
//! 也是一个完整码。距离码表由调用方给，用来造出各种形态。
//!
//! 与工程师自己的 `qa_m3_d03_distance_table.rs` 相互独立。

use zl_inflate::{inflate, InflateError};

// ---------------------------------------------------------------------------
// 位流写入器
// ---------------------------------------------------------------------------

/// DEFLATE 的位流是「低位在前」；Huffman 码字本身是「高位在前」。
struct BitWriter {
    bytes: Vec<u8>,
    /// 最后一个字节里已经用掉的位数。
    used: u8,
}

impl BitWriter {
    fn new() -> BitWriter {
        BitWriter { bytes: Vec::new(), used: 0 }
    }

    /// 写 `count` 位。`msb_first` 为真时高位先出（Huffman 码字），
    /// 否则低位先出（块头、额外位）。
    fn push(&mut self, value: u32, count: u32, msb_first: bool) {
        for step in 0..count {
            let bit = if msb_first {
                (value >> (count - 1 - step)) & 1
            } else {
                (value >> step) & 1
            };
            if self.used == 0 {
                self.bytes.push(0);
            }
            let index = self.bytes.len() - 1;
            self.bytes[index] |= (bit as u8) << self.used;
            self.used += 1;
            if self.used == 8 {
                self.used = 0;
            }
        }
    }

    fn finish(self) -> Vec<u8> {
        self.bytes
    }
}

// ---------------------------------------------------------------------------
// Huffman 码表工具
// ---------------------------------------------------------------------------

/// 按 RFC 1951 §3.2.2 的「规范码」算法，给每个符号算出码字与码长。
///
/// 返回的下标就是符号号；码长为 0 的符号返回 `(0, 0)`（表示没有码字）。
fn canonical_codes(lengths: &[u8]) -> Vec<(u32, u32)> {
    const MAX_BITS: usize = 15;
    let mut count = [0u32; MAX_BITS + 1];
    for &length in lengths {
        assert!((length as usize) <= MAX_BITS, "码长不能超过 15");
        if length > 0 {
            count[length as usize] += 1;
        }
    }
    // next_code[bits]：长度为 bits 的第一个码字。
    let mut next_code = [0u32; MAX_BITS + 1];
    let mut code = 0u32;
    for bits in 1..=MAX_BITS {
        code = (code + count[bits - 1]) << 1;
        next_code[bits] = code;
    }
    let mut result = vec![(0u32, 0u32); lengths.len()];
    for (symbol, &length) in lengths.iter().enumerate() {
        if length > 0 {
            result[symbol] = (next_code[length as usize], u32::from(length));
            next_code[length as usize] += 1;
        }
    }
    result
}

/// 一个**完整**的字面量/长度码表：255 个 8 位码（符号 0..=254）
/// 加 2 个 9 位码（符号 255 与结束符 256）。
///
/// Kraft 和 = 255/256 + 2/512 = 1，恰好占满码空间，是完整码。
fn complete_literal_lengths() -> Vec<u8> {
    let mut lengths = vec![8u8; 257];
    lengths[255] = 9;
    lengths[256] = 9;
    lengths
}

/// 写一串码长。
///
/// 码长字母表用的是「符号 0..=15 各占 4 位」，因此码长值 L 就是符号 L
/// 的 4 位码字（`0000`..`1111`）。
fn write_code_lengths(writer: &mut BitWriter, lengths: &[u8]) {
    for &length in lengths {
        writer.push(u32::from(length), 4, true);
    }
}

/// 造一个动态块：字面量/长度表与距离表都由调用方给长度数组。
///
/// `data` 负责写块里的数据部分。
fn dynamic_block_with_tables(
    literal_lengths: &[u8],
    distance_lengths: &[u8],
    data: impl FnOnce(&mut BitWriter),
) -> Vec<u8> {
    // RFC 1951 §3.2.7：码长码的排列顺序。
    const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];
    assert!((257..=286).contains(&literal_lengths.len()), "字面量/长度码至少 257 个");
    assert!((1..=32).contains(&distance_lengths.len()), "距离码 1..=32 个");

    let mut writer = BitWriter::new();
    writer.push(1, 1, false); // BFINAL = 1
    writer.push(2, 2, false); // BTYPE = 10（动态表）
    writer.push(literal_lengths.len() as u32 - 257, 5, false); // HLIT
    writer.push(distance_lengths.len() as u32 - 1, 5, false); // HDIST
    // 码长字母表用到符号 0..=15，ORDER 里最后一个是 15 → 要传 19 个码长。
    writer.push(19 - 4, 4, false); // HCLEN
    for &symbol in ORDER.iter() {
        // 只有符号 0..=15 有码字，每个占 4 位。
        let code_length: u8 = if symbol <= 15 { 4 } else { 0 };
        writer.push(u32::from(code_length), 3, false);
    }
    write_code_lengths(&mut writer, literal_lengths);
    write_code_lengths(&mut writer, distance_lengths);
    data(&mut writer);
    writer.finish()
}

/// 数据部分：一个字面量 + 结束符。
fn literal_and_end(literal_lengths: &[u8], literal: u16) -> impl FnOnce(&mut BitWriter) {
    let codes = canonical_codes(literal_lengths);
    move |writer: &mut BitWriter| {
        let (code, bits) = codes[literal as usize];
        writer.push(code, bits, true);
        let (code, bits) = codes[256];
        writer.push(code, bits, true);
    }
}

// ---------------------------------------------------------------------------
// A. 不完整的距离码表必须被拒绝
// ---------------------------------------------------------------------------

#[test]
fn 距离码表留了空位时必须报错() {
    // 一个 1 位码 + 一个 2 位码：Kraft 和 = 0.75，码空间里有空位。
    let literals = complete_literal_lengths();
    let raw = dynamic_block_with_tables(&literals, &[1, 2], literal_and_end(&literals, b'A' as u16));

    let error = inflate(&raw, 1024).expect_err("不完整的距离码表必须报错");
    assert!(
        matches!(error, InflateError::InvalidHuffmanTable(reason) if reason.contains("距离")),
        "实际是：{error}"
    );
}

#[test]
fn 距离码表超额分配时必须报错() {
    // 三个 1 位码：Kraft 和 = 1.5，分配过头。
    let literals = complete_literal_lengths();
    let raw = dynamic_block_with_tables(&literals, &[1, 1, 1], literal_and_end(&literals, b'A' as u16));

    let error = inflate(&raw, 1024).expect_err("超额分配的距离码表必须报错");
    assert!(
        matches!(error, InflateError::InvalidHuffmanTable(_)),
        "实际是：{error}"
    );
}

// ---------------------------------------------------------------------------
// B. 合法形态不能被误伤
// ---------------------------------------------------------------------------

#[test]
fn 距离码表为空时只用字面量的块能解开() {
    // RFC 1951 §3.2.7：没有距离码时，距离表只有一个「长度为 0 的码」。
    let literals = complete_literal_lengths();
    let raw = dynamic_block_with_tables(&literals, &[0], literal_and_end(&literals, b'A' as u16));

    let decoded = inflate(&raw, 1024).expect("没有距离码的块应当能解开");
    assert_eq!(decoded, b"A");
}

#[test]
fn 距离码表是单个一位码时能解开() {
    // puff 口径允许的退化形态：只有一个 1 位码字。
    let literals = complete_literal_lengths();
    let raw = dynamic_block_with_tables(&literals, &[1], literal_and_end(&literals, b'A' as u16));

    let decoded = inflate(&raw, 1024).expect("单个一位码的距离表应当能解开");
    assert_eq!(decoded, b"A");
}

#[test]
fn 距离码表完整时能解开() {
    // 两个 1 位码：Kraft 和 = 1，是完整码。
    let literals = complete_literal_lengths();
    let raw = dynamic_block_with_tables(&literals, &[1, 1], literal_and_end(&literals, b'A' as u16));

    let decoded = inflate(&raw, 1024).expect("完整的距离码表应当能解开");
    assert_eq!(decoded, b"A");
}
