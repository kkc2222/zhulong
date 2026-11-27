#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! 自研的 DEFLATE（RFC 1951）解码器，以及 gzip（RFC 1952）/ zlib（RFC 1950）容器解析。
//!
//! 本 crate **不依赖任何第三方库**：Huffman 码表的构造与解码、码长顺序
//! （code length alphabet）、长度/距离码表全部手写。之所以不用 `flate2` / `miniz_oxide`，
//! 是因为整个内核遵循「零第三方依赖」的纪律（架构 §9.6），而 HTTP 的
//! `Content-Encoding: gzip/deflate` 只需要解码方向，不需要压缩。
//!
//! # 输出上限
//!
//! [`inflate`] 的第二个参数 `max_out` 是硬上限：输出字节数一旦超过它就立刻返回
//! [`InflateError::OutputTooLarge`]。解码过程按块增量追加输出，
//! **不会**先按压缩比预分配内存，因此面对「解压炸弹」（几百字节膨胀成几百兆）时，
//! 内存占用最多涨到上限就被中止。
//!
//! # 用法
//!
//! ```
//! # use zl_inflate::{gunzip, inflate};
//! // 裸 DEFLATE：固定 Huffman 块，解出来是 "AAAA"。
//! let raw = [0x73, 0x74, 0x74, 0x74, 0x04, 0x00];
//! assert_eq!(inflate(&raw, 1024).unwrap(), b"AAAA");
//!
//! // gzip 容器：自带 CRC-32 与长度校验。
//! let gz = [0x1f, 0x8b, 0x08, 0x00, 0x00, 0x00, 0x00, 0x00, 0x02, 0x0a,
//!          0x73, 0x74, 0x74, 0x74, 0x04, 0x00, 0xf1, 0x08, 0x0d, 0x9b, 0x04, 0x00, 0x00, 0x00];
//! assert_eq!(gunzip(&gz, 1024).unwrap(), b"AAAA");
//! ```

pub mod gzip;
pub mod huffman;

pub use gzip::{gunzip, is_gzip};
pub use huffman::{BitReader, Huffman};

use std::fmt;

use huffman::{fixed_distance_lengths, fixed_literal_lengths};

/// 长度码 257..=285 对应的基础长度。
const LENGTH_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
/// 长度码的额外位数。
const LENGTH_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
/// 距离码 0..=29 对应的基础距离。
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049,
    3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
/// 距离码的额外位数。
const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13,
];
/// 码长码的排列顺序（RFC 1951 §3.2.7）。
const CODE_LENGTH_ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

/// 解压失败的原因。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InflateError {
    /// 输入为空：里面没有任何块。
    EmptyInput,
    /// 数据在块中间被截断。
    Truncated,
    /// 块类型既不是 00（存储）也不是 01（固定）也不是 10（动态）。
    InvalidBlockType(u8),
    /// 存储块的 LEN 与 NLEN 不是互为补码。
    InvalidStoredLength,
    /// Huffman 码长集合非法（超额分配或集合不完整）。
    InvalidHuffmanTable(&'static str),
    /// 码字流里出现了无法识别的 Huffman 码。
    InvalidHuffmanCode,
    /// 长度码越界（合法范围是 257..=285）。
    InvalidLengthCode(u16),
    /// 距离码越界（合法范围是 0..=29）。
    InvalidDistanceCode(u16),
    /// 距离引用了输出里还不存在的位置。
    DistanceTooFar {
        /// 请求的距离。
        distance: u32,
        /// 当时已经产生的输出长度。
        output_len: usize,
    },
    /// 输出超过 `max_out` 上限。
    OutputTooLarge {
        /// 上限是多少字节。
        limit: usize,
    },
    /// gzip 头部的魔数不对。
    BadGzipMagic,
    /// gzip 的压缩方法不是 8（deflate）。
    UnsupportedCompressionMethod(u8),
    /// gzip 的标志位里有未定义的位。
    InvalidGzipFlags(u8),
    /// gzip 容器不完整（头部或尾部被截断）。
    GzipTruncated,
    /// 校验和不匹配（gzip 用 CRC-32，zlib 用 Adler-32）。
    ChecksumMismatch {
        /// 容器里记录的期望值。
        expected: u32,
        /// 实际算出来的值。
        actual: u32,
    },
    /// zlib 头部不合法。
    BadZlibHeader,
}

impl fmt::Display for InflateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyInput => write!(f, "输入为空：里面没有任何压缩块"),
            Self::Truncated => write!(f, "压缩数据被截断"),
            Self::InvalidBlockType(kind) => write!(f, "非法的块类型：{kind}"),
            Self::InvalidStoredLength => write!(f, "存储块的长度与长度取反不一致"),
            Self::InvalidHuffmanTable(reason) => write!(f, "非法的 Huffman 码表：{reason}"),
            Self::InvalidHuffmanCode => write!(f, "遇到无法识别的 Huffman 码"),
            Self::InvalidLengthCode(code) => write!(f, "非法的长度码：{code}"),
            Self::InvalidDistanceCode(code) => write!(f, "非法的距离码：{code}"),
            Self::DistanceTooFar { distance, output_len } => {
                write!(f, "距离 {distance} 超出了当前输出长度 {output_len}")
            }
            Self::OutputTooLarge { limit } => write!(f, "解压输出超过上限 {limit} 字节"),
            Self::BadGzipMagic => write!(f, "gzip 魔数不对"),
            Self::UnsupportedCompressionMethod(method) => {
                write!(f, "gzip 的压缩方法 {method} 不受支持（只支持 8 = deflate）")
            }
            Self::InvalidGzipFlags(flags) => write!(f, "gzip 的标志位 {flags:#04x} 里有未定义的位"),
            Self::GzipTruncated => write!(f, "gzip 容器不完整"),
            Self::ChecksumMismatch { expected, actual } => {
                write!(f, "校验和不匹配：期望 {expected:#010x}，实际 {actual:#010x}")
            }
            Self::BadZlibHeader => write!(f, "zlib 头部不合法"),
        }
    }
}

impl std::error::Error for InflateError {}

/// 解压裸 DEFLATE 数据（RFC 1951）。
///
/// `max_out` 是输出字节数的硬上限；超过就返回
/// [`InflateError::OutputTooLarge`]，并且不会预先申请巨量内存。
pub fn inflate(data: &[u8], max_out: usize) -> Result<Vec<u8>, InflateError> {
    inflate_prefix(data, max_out).map(|(out, _)| out)
}

/// 解压裸 DEFLATE 数据，并返回这段流用掉了多少个字节。
///
/// gzip / zlib 容器需要在流后面紧跟校验和，所以要知道流的确切长度。
/// 返回的字节数**不含**块结束后那些填充位所在的最后一个字节之外的字节，
/// 也就是「真正参与解码的字节数」。
pub fn inflate_prefix(data: &[u8], max_out: usize) -> Result<(Vec<u8>, usize), InflateError> {
    if data.is_empty() {
        return Err(InflateError::EmptyInput);
    }
    let mut decoder = Decoder::new(data, max_out);
    decoder.run()?;
    Ok((decoder.out, decoder.reader.consumed_bytes()))
}

/// 解压 zlib（RFC 1950）封装的数据，并校验尾部的 Adler-32。
pub fn zlib_decompress(data: &[u8], max_out: usize) -> Result<Vec<u8>, InflateError> {
    if data.len() < 2 {
        return Err(InflateError::BadZlibHeader);
    }
    let cmf = data[0];
    let flg = data[1];
    if cmf & 0x0f != 8 {
        return Err(InflateError::BadZlibHeader);
    }
    // CMF 与 FLG 拼成的 16 位数必须能被 31 整除（头部自带校验位）。
    if (u16::from(cmf) << 8 | u16::from(flg)) % 31 != 0 {
        return Err(InflateError::BadZlibHeader);
    }
    if flg & 0x20 != 0 {
        // 预设字典：v1 不支持。
        return Err(InflateError::BadZlibHeader);
    }
    let (out, consumed) = inflate_prefix(&data[2..], max_out)?;
    let end = 2 + consumed;
    if end + 4 > data.len() {
        return Err(InflateError::Truncated);
    }
    let expected = u32::from_be_bytes([data[end], data[end + 1], data[end + 2], data[end + 3]]);
    let actual = adler32(&out);
    if expected != actual {
        return Err(InflateError::ChecksumMismatch { expected, actual });
    }
    Ok(out)
}

/// Adler-32 校验和。
///
/// 代码取自 `crates/zl-paint/src/lib.rs` 的同名函数（zlib 与 PNG 用的就是这个算法）。
/// 这里复制一份而不是让 `zl-paint` 依赖本 crate，是为了不把依赖方向拧成环。
pub fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in data {
        a = (a + u32::from(byte)) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

/// CRC-32（IEEE 多项式，gzip 与 PNG 用的就是这个算法）。
///
/// 代码取自 `crates/zl-paint/src/lib.rs` 的同名函数，理由同 [`adler32`]。
pub fn crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (n, slot) in table.iter_mut().enumerate() {
        let mut c = n as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
        *slot = c;
    }
    let mut c = !0u32;
    for &byte in data {
        c = table[((c ^ u32::from(byte)) & 0xff) as usize] ^ (c >> 8);
    }
    !c
}

/// DEFLATE 解码器。
struct Decoder<'a> {
    /// 位流。
    reader: BitReader<'a>,
    /// 已经解出来的字节。
    out: Vec<u8>,
    /// 输出上限。
    max_out: usize,
}

impl<'a> Decoder<'a> {
    fn new(data: &'a [u8], max_out: usize) -> Decoder<'a> {
        Decoder {
            reader: BitReader::new(data),
            // 只预留一小块：输出长度事先不可知，而且必须避免按压缩比预分配。
            out: Vec::with_capacity(max_out.min(64 * 1024)),
            max_out,
        }
    }

    fn run(&mut self) -> Result<(), InflateError> {
        loop {
            let is_last = self.reader.read_bit()? == 1;
            let block_type = self.reader.read_bits(2)?;
            match block_type {
                0 => self.stored_block()?,
                1 => {
                    let literal = Huffman::new(&fixed_literal_lengths())?;
                    let distance = Huffman::new(&fixed_distance_lengths())?;
                    self.compressed_block(&literal, &distance)?;
                }
                2 => {
                    let (literal, distance) = self.dynamic_tables()?;
                    self.compressed_block(&literal, &distance)?;
                }
                other => return Err(InflateError::InvalidBlockType(other as u8)),
            }
            if is_last {
                return Ok(());
            }
        }
    }

    /// 存储块（BTYPE = 00）：原样拷贝 LEN 个字节。
    fn stored_block(&mut self) -> Result<(), InflateError> {
        self.reader.align();
        let len = self.reader.read_bits(16)? as usize;
        let inverted = self.reader.read_bits(16)? as usize;
        if len != (!inverted & 0xffff) {
            return Err(InflateError::InvalidStoredLength);
        }
        if self.out.len().saturating_add(len) > self.max_out {
            return Err(InflateError::OutputTooLarge { limit: self.max_out });
        }
        for _ in 0..len {
            let byte = self.reader.read_byte()?;
            self.out.push(byte);
        }
        Ok(())
    }

    /// 读动态块的码长表，返回字面量/长度表与距离表。
    fn dynamic_tables(&mut self) -> Result<(Huffman, Huffman), InflateError> {
        let literal_count = self.reader.read_bits(5)? as usize + 257;
        let distance_count = self.reader.read_bits(5)? as usize + 1;
        let code_length_count = self.reader.read_bits(4)? as usize + 4;

        let mut code_lengths = [0u8; 19];
        for &position in CODE_LENGTH_ORDER.iter().take(code_length_count) {
            code_lengths[position] = self.reader.read_bits(3)? as u8;
        }
        let code_tree = Huffman::new(&code_lengths)?;
        require_usable(&code_tree, "码长表不完整")?;

        let mut lengths = vec![0u8; literal_count + distance_count];
        let mut index = 0usize;
        while index < lengths.len() {
            let symbol = code_tree.decode(&mut self.reader)?;
            match symbol {
                0..=15 => {
                    lengths[index] = symbol as u8;
                    index += 1;
                }
                16 => {
                    if index == 0 {
                        return Err(InflateError::InvalidHuffmanTable("重复码 16 前面没有可重复的码长"));
                    }
                    let previous = lengths[index - 1];
                    let repeat = 3 + self.reader.read_bits(2)? as usize;
                    if index + repeat > lengths.len() {
                        return Err(InflateError::InvalidHuffmanTable("重复码 16 超出了码长表范围"));
                    }
                    for _ in 0..repeat {
                        lengths[index] = previous;
                        index += 1;
                    }
                }
                17 => {
                    let repeat = 3 + self.reader.read_bits(3)? as usize;
                    if index + repeat > lengths.len() {
                        return Err(InflateError::InvalidHuffmanTable("重复码 17 超出了码长表范围"));
                    }
                    index += repeat;
                }
                18 => {
                    let repeat = 11 + self.reader.read_bits(7)? as usize;
                    if index + repeat > lengths.len() {
                        return Err(InflateError::InvalidHuffmanTable("重复码 18 超出了码长表范围"));
                    }
                    index += repeat;
                }
                _ => return Err(InflateError::InvalidHuffmanCode),
            }
        }

        let literal = Huffman::new(&lengths[..literal_count])?;
        require_usable(&literal, "字面量与长度表不完整")?;
        let distance = Huffman::new(&lengths[literal_count..])?;
        require_usable_distance(&distance)?;
        Ok((literal, distance))
    }

    /// 解码一个压缩块（固定表或动态表都用这个）。
    fn compressed_block(&mut self, literal: &Huffman, distance: &Huffman) -> Result<(), InflateError> {
        loop {
            let symbol = literal.decode(&mut self.reader)?;
            match symbol {
                0..=255 => {
                    if self.out.len() >= self.max_out {
                        return Err(InflateError::OutputTooLarge { limit: self.max_out });
                    }
                    self.out.push(symbol as u8);
                }
                256 => return Ok(()),
                _ => {
                    let length_index = symbol as usize - 257;
                    if length_index >= LENGTH_BASE.len() {
                        return Err(InflateError::InvalidLengthCode(symbol));
                    }
                    let length = LENGTH_BASE[length_index] as usize
                        + self.reader.read_bits(u32::from(LENGTH_EXTRA[length_index]))? as usize;

                    let distance_symbol = distance.decode(&mut self.reader)? as usize;
                    if distance_symbol >= DIST_BASE.len() {
                        return Err(InflateError::InvalidDistanceCode(distance_symbol as u16));
                    }
                    let back = DIST_BASE[distance_symbol] as usize
                        + self.reader.read_bits(u32::from(DIST_EXTRA[distance_symbol]))? as usize;

                    if back > self.out.len() {
                        return Err(InflateError::DistanceTooFar {
                            distance: back as u32,
                            output_len: self.out.len(),
                        });
                    }
                    if self.out.len().saturating_add(length) > self.max_out {
                        return Err(InflateError::OutputTooLarge { limit: self.max_out });
                    }
                    // 逐字节拷贝：匹配区间可能与输出区间重叠（重复串），必须边写边读。
                    let start = self.out.len() - back;
                    for offset in 0..length {
                        let byte = self.out[start + offset];
                        self.out.push(byte);
                    }
                }
            }
        }
    }
}

/// 判断一张码表是否可用。
///
/// 口径与 zlib 的 `puff` 一致：不完整的码表只有在「恰好一个 1 位码字」时才允许。
fn require_usable(tree: &Huffman, reason: &'static str) -> Result<(), InflateError> {
    if tree.is_complete() || tree.is_single_one_bit_code() {
        Ok(())
    } else {
        Err(InflateError::InvalidHuffmanTable(reason))
    }
}

/// 判断一张**距离码表**是否可用。
///
/// 口径与 zlib 的 `puff` 一致，但比 [`require_usable`] 多允许一种情形：
/// **空表**（这个块里没有任何匹配，距离码一个都没有）是合法的。
/// 其余不完整的距离码表（例如「一个 1 位码字 + 一个 2 位码字」这种
/// 留了空位的）一律拒绝——照着这样的表解码只会解出乱七八糟的东西。
fn require_usable_distance(tree: &Huffman) -> Result<(), InflateError> {
    if tree.symbol_count() == 0 || tree.is_complete() || tree.is_single_one_bit_code() {
        Ok(())
    } else {
        Err(InflateError::InvalidHuffmanTable("距离码表不完整"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adler32_matches_known_value() {
        assert_eq!(adler32(b"Wikipedia"), 0x11E6_0398);
        assert_eq!(adler32(b""), 1);
    }

    #[test]
    fn crc32_matches_known_value() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
    }

    #[test]
    fn empty_input_is_rejected() {
        assert_eq!(inflate(&[], 1024), Err(InflateError::EmptyInput));
    }

    #[test]
    fn stored_block_round_trips() {
        // BFINAL=1、BTYPE=00，LEN=4、NLEN=0xfffb，然后是 "AAAA"。
        let raw = [0x01, 0x04, 0x00, 0xfb, 0xff, b'A', b'A', b'A', b'A'];
        assert_eq!(inflate(&raw, 1024).unwrap(), b"AAAA");
    }

    #[test]
    fn stored_block_length_mismatch_is_rejected() {
        let raw = [0x01, 0x04, 0x00, 0x00, 0x00, b'A'];
        assert_eq!(inflate(&raw, 1024), Err(InflateError::InvalidStoredLength));
    }

    #[test]
    fn fixed_block_round_trips() {
        let raw = [0x73, 0x74, 0x74, 0x74, 0x04, 0x00];
        assert_eq!(inflate(&raw, 1024).unwrap(), b"AAAA");
    }

    #[test]
    fn output_limit_is_enforced() {
        let raw = [0x73, 0x74, 0x74, 0x74, 0x04, 0x00];
        assert_eq!(inflate(&raw, 3), Err(InflateError::OutputTooLarge { limit: 3 }));
    }

    #[test]
    fn invalid_block_type_is_rejected() {
        let raw = [0x07, 0x00];
        assert_eq!(inflate(&raw, 1024), Err(InflateError::InvalidBlockType(3)));
    }

    #[test]
    fn truncated_data_is_rejected() {
        let raw = [0x73, 0x74];
        assert_eq!(inflate(&raw, 1024), Err(InflateError::Truncated));
    }
}
