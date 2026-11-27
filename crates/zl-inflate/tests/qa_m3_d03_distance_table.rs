//! 验收 D-03：距离码表必须检查是否可用。
//!
//! 缺陷现象：`dynamic_tables()` 给字面量表与码长表都调了 `require_usable`，
//! 但**距离码表没有调**——不完整的距离码表会被放行。照着这样的表解码，
//! 解出来的距离码是随机的，解压结果就是垃圾（或者越界读）。
//!
//! 依据：zlib 的 `puff` 只允许两种距离表——「空的」（这个块里没有任何匹配）
//! 与「恰好一个 1 位码字」。其余不完整的距离码表一律拒绝。
//!
//! 期望：一个「1 位码字 + 2 位码字」的距离表（留了空位）被拒绝。

use zl_inflate::{inflate, InflateError};

/// 位写入器：DEFLATE 的位流是「低位在前」的。
///
/// 但 **Huffman 码字是「高位在前」**写进位流的，所以码字另有一个方法。
struct BitWriter {
    /// 已经写好的字节。
    bytes: Vec<u8>,
    /// 当前字节里已经用掉的位数。
    bit_offset: u8,
}

impl BitWriter {
    /// 新建一个空的位写入器。
    fn new() -> BitWriter {
        BitWriter { bytes: Vec::new(), bit_offset: 0 }
    }

    /// 写一个位。
    fn write_bit(&mut self, bit: u32) {
        if self.bit_offset == 0 {
            self.bytes.push(0);
        }
        let last = self.bytes.len() - 1;
        self.bytes[last] |= ((bit & 1) as u8) << self.bit_offset;
        self.bit_offset += 1;
        if self.bit_offset == 8 {
            self.bit_offset = 0;
        }
    }

    /// 写 `count` 个位（低位在前，与 DEFLATE 的额外位一个口径）。
    fn write_bits(&mut self, value: u32, count: u32) {
        for index in 0..count {
            self.write_bit((value >> index) & 1);
        }
    }

    /// 写一个 Huffman 码字（**高位在前**）。
    fn write_code(&mut self, code: u32, length: u32) {
        for index in (0..length).rev() {
            self.write_bit((code >> index) & 1);
        }
    }
}

/// 造一个「距离码表不完整」的动态块。
///
/// 结构：
///
/// - 字面量/长度码表：255 个 8 位码字 + 2 个 9 位码字（完整）；
/// - 距离码表：一个 1 位码字 + 一个 2 位码字（留了空位，不完整）。
///
/// 码长码自身用 4 个符号（码长 1、2、3、3）编码。
fn dynamic_block_with_incomplete_distance_table() -> Vec<u8> {
    let mut writer = BitWriter::new();
    writer.write_bits(1, 1); // BFINAL
    writer.write_bits(2, 2); // BTYPE = 2（动态块）
    writer.write_bits(0, 5); // HLIT：257 个字面量/长度码
    writer.write_bits(1, 5); // HDIST：2 个距离码
    writer.write_bits(14, 4); // HCLEN：18 个码长码

    // 码长码的码长，按 CODE_LENGTH_ORDER 的前 18 个排列。
    let order: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];
    let mut code_lengths = [0u8; 19];
    for (index, &symbol) in order.iter().enumerate().take(18) {
        code_lengths[index] = match symbol {
            8 => 3,
            9 => 3,
            2 => 2,
            1 => 1,
            _ => 0,
        };
    }
    for &length in code_lengths.iter().take(18) {
        writer.write_bits(u32::from(length), 3);
    }

    // 码长码的规范码字：符号 1 → "0"，符号 2 → "10"，符号 8 → "110"，符号 9 → "111"。
    for _ in 0..255 {
        writer.write_code(0b110, 3); // 码长 8
    }
    writer.write_code(0b111, 3); // 码长 9
    writer.write_code(0b111, 3); // 码长 9
    writer.write_code(0b0, 1); // 距离码 0 的码长是 1
    writer.write_code(0b10, 2); // 距离码 1 的码长是 2

    writer.bytes
}

#[test]
fn 不完整的距离码表会被拒绝() {
    let data = dynamic_block_with_incomplete_distance_table();
    let error = inflate(&data, 1024).unwrap_err();
    assert!(
        matches!(error, InflateError::InvalidHuffmanTable("距离码表不完整")),
        "实际是：{error}"
    );
}

#[test]
fn 错误文案是中文() {
    let data = dynamic_block_with_incomplete_distance_table();
    let error = inflate(&data, 1024).unwrap_err();
    assert!(error.to_string().contains("距离码表"), "{error}");
}
