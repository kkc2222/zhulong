#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! gzip（RFC 1952）容器解析。
//!
//! gzip 的结构是「头部 + deflate 流 + CRC-32 + 原始长度」：
//!
//! ```text
//! 0x1f 0x8b  CM  FLG  MTIME(4)  XFL  OS  [EXTRA] [NAME] [COMMENT] [HCRC]  数据  CRC32(4)  ISIZE(4)
//! ```
//!
//! v1 只支持 `CM = 8`（deflate）与 `FLG` 里已定义的可选字段；
//! 尾部同时校验 CRC-32 与 ISIZE，两个都对才算解压成功。
//! 多个 gzip 成员可以首尾相接，本模块会逐个解开并把结果接起来。

use crate::{crc32, inflate_prefix, InflateError};

/// gzip 的魔数（两字节）。
const MAGIC: [u8; 2] = [0x1f, 0x8b];
/// deflate 的压缩方法号。
const METHOD_DEFLATE: u8 = 8;

/// 判断数据是否以 gzip 魔数开头。
pub fn is_gzip(data: &[u8]) -> bool {
    data.len() >= 2 && data[0] == MAGIC[0] && data[1] == MAGIC[1]
}

/// 解压 gzip 数据，并校验尾部的 CRC-32 与原始长度。
///
/// `max_out` 是输出字节数的硬上限。多个 gzip 成员首尾相接时会被逐个解开。
/// 数据开头不是 gzip 魔数时返回 [`InflateError::BadGzipMagic`]。
pub fn gunzip(data: &[u8], max_out: usize) -> Result<Vec<u8>, InflateError> {
    if !is_gzip(data) {
        return Err(InflateError::BadGzipMagic);
    }
    let mut out: Vec<u8> = Vec::with_capacity(max_out.min(64 * 1024));
    let mut rest = data;
    while is_gzip(rest) {
        let (member, tail) = decode_member(rest, max_out.saturating_sub(out.len()))?;
        out.extend_from_slice(&member);
        rest = tail;
    }
    Ok(out)
}

/// 解开一个 gzip 成员，返回解出来的字节与剩下的数据。
fn decode_member(data: &[u8], max_out: usize) -> Result<(Vec<u8>, &[u8]), InflateError> {
    // 最小的合法成员：10 字节头部 + 至少 1 字节数据 + 8 字节尾部。
    if data.len() < 10 {
        return Err(InflateError::GzipTruncated);
    }
    if data[0] != MAGIC[0] || data[1] != MAGIC[1] {
        return Err(InflateError::BadGzipMagic);
    }
    let method = data[2];
    if method != METHOD_DEFLATE {
        return Err(InflateError::UnsupportedCompressionMethod(method));
    }
    let flags = data[3];
    if flags & 0xe0 != 0 {
        // FTEXT / FHCRC / FEXTRA / FNAME / FCOMMENT 之外的位都是保留位，必须为 0。
        return Err(InflateError::InvalidGzipFlags(flags));
    }

    // 魔数(2) + CM(1) + FLG(1) + MTIME(4) + XFL(1) + OS(1) = 10 字节。
    let mut offset = 10usize;
    if flags & 0x04 != 0 {
        // FEXTRA：两字节长度 + 长度那么多个字节。
        if offset + 2 > data.len() {
            return Err(InflateError::GzipTruncated);
        }
        let extra_len = usize::from(u16::from_le_bytes([data[offset], data[offset + 1]]));
        offset += 2 + extra_len;
    }
    if flags & 0x08 != 0 {
        // FNAME：以 NUL 结尾的文件名。
        offset = skip_cstring(data, offset)?;
    }
    if flags & 0x10 != 0 {
        // FCOMMENT：以 NUL 结尾的注释。
        offset = skip_cstring(data, offset)?;
    }
    if flags & 0x02 != 0 {
        // FHCRC：两字节的头部校验和。v1 不校验它，但要知道它占位置。
        offset += 2;
    }
    if offset > data.len() {
        return Err(InflateError::GzipTruncated);
    }

    let (out, consumed) = inflate_prefix(&data[offset..], max_out)?;
    let trailer = offset + consumed;
    if trailer + 8 > data.len() {
        return Err(InflateError::GzipTruncated);
    }
    let expected_crc = u32::from_le_bytes([
        data[trailer],
        data[trailer + 1],
        data[trailer + 2],
        data[trailer + 3],
    ]);
    let expected_size = u32::from_le_bytes([
        data[trailer + 4],
        data[trailer + 5],
        data[trailer + 6],
        data[trailer + 7],
    ]);
    let actual_crc = crc32(&out);
    if actual_crc != expected_crc {
        return Err(InflateError::ChecksumMismatch { expected: expected_crc, actual: actual_crc });
    }
    // ISIZE 是原始长度对 2^32 取模。
    let actual_size = out.len() as u32;
    if actual_size != expected_size {
        return Err(InflateError::ChecksumMismatch { expected: expected_size, actual: actual_size });
    }
    Ok((out, &data[trailer + 8..]))
}

/// 跳过一段以 NUL 结尾的字符串，返回它之后的位置。
fn skip_cstring(data: &[u8], offset: usize) -> Result<usize, InflateError> {
    let mut index = offset;
    while index < data.len() {
        if data[index] == 0 {
            return Ok(index + 1);
        }
        index += 1;
    }
    Err(InflateError::GzipTruncated)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `gzip -9` 对 "AAAA" 的输出（十六进制）。
    const GZIP_AAAA: [u8; 24] = [
        0x1f, 0x8b, 0x08, 0x00, 0x00, 0x00, 0x00, 0x00, 0x02, 0x0a, 0x73, 0x74, 0x74, 0x74, 0x04, 0x00,
        0xf1, 0x08, 0x0d, 0x9b, 0x04, 0x00, 0x00, 0x00,
    ];

    #[test]
    fn magic_number_is_detected() {
        assert!(is_gzip(&GZIP_AAAA));
        assert!(!is_gzip(b"not gzip"));
        assert!(!is_gzip(&[0x1f]));
    }

    #[test]
    fn single_member_is_decoded() {
        assert_eq!(gunzip(&GZIP_AAAA, 1024).unwrap(), b"AAAA");
    }

    #[test]
    fn bad_magic_is_rejected() {
        let mut broken = GZIP_AAAA;
        broken[0] = 0x00;
        assert_eq!(gunzip(&broken, 1024), Err(InflateError::BadGzipMagic));
    }

    #[test]
    fn unsupported_method_is_rejected() {
        let mut broken = GZIP_AAAA;
        broken[2] = 0x07;
        assert_eq!(
            gunzip(&broken, 1024),
            Err(InflateError::UnsupportedCompressionMethod(7))
        );
    }

    #[test]
    fn reserved_flag_bits_are_rejected() {
        let mut broken = GZIP_AAAA;
        broken[3] = 0x20;
        assert_eq!(gunzip(&broken, 1024), Err(InflateError::InvalidGzipFlags(0x20)));
    }

    #[test]
    fn checksum_mismatch_is_rejected() {
        let mut broken = GZIP_AAAA;
        broken[16] ^= 0xff;
        assert!(matches!(
            gunzip(&broken, 1024),
            Err(InflateError::ChecksumMismatch { .. })
        ));
    }

    #[test]
    fn truncated_trailer_is_rejected() {
        let broken = &GZIP_AAAA[..20];
        assert_eq!(gunzip(broken, 1024), Err(InflateError::GzipTruncated));
    }

    #[test]
    fn concatenated_members_are_decoded() {
        let mut joined = GZIP_AAAA.to_vec();
        joined.extend_from_slice(&GZIP_AAAA);
        assert_eq!(gunzip(&joined, 1024).unwrap(), b"AAAAAAAA");
    }
}
