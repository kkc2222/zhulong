//! QA 独立验收：DEFLATE / gzip / zlib 解码器的攻击面测试。
//!
//! 这一份**不复用** `tests/vectors.rs` 的任何向量，全部自己构造字节，
//! 目的是从「解码器必须拒绝什么」的角度独立压一遍：
//!
//! - 解压炸弹（`max_out` 必须在分配巨量内存**之前**生效）；
//! - 逐字节截断（任何截断都不能 panic、也不能静默产出部分数据）；
//! - 随机字节翻转（任何损坏都不能 panic）；
//! - gzip 的 CRC-32 / ISIZE 校验、多成员、全部可选字段；
//! - zlib 的 Adler-32 校验，以及「裸 deflate 喂给 zlib 必须报错」；
//! - Huffman 码表的非法形态（超额分配、码长表不完整、重复码越界、
//!   距离码越界、长度码越界）。
//!
//! 注意：本文件末尾的 `码长_15_这一层的超额分配必须被拒绝` 是**缺陷 D-03 的复现断言**；
//! 缺陷已于 M3 批次 B 修好——`zl-inflate/src/huffman.rs` 的超额分配检查
//! 现在会走到码长 15 那一层，这条断言现在是绿的。
//!

use zl_inflate::{
    adler32, crc32, gunzip, inflate, inflate_prefix, is_gzip, zlib_decompress, Huffman,
    InflateError,
};

// ---------------------------------------------------------------------------
// 位流写入器：用来自己造 DEFLATE 字节。
// ---------------------------------------------------------------------------

/// DEFLATE 的位流是「低位在前」；但 Huffman 码字本身是「高位在前」。
/// 这个写入器两种都能写。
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

/// 固定 Huffman 表里某个字面量/长度码的码字与长度（RFC 1951 §3.2.6）。
fn fixed_literal_code(symbol: u16) -> (u32, u32) {
    match symbol {
        0..=143 => (0x30 + u32::from(symbol), 8),
        144..=255 => (0x190 + u32::from(symbol) - 144, 9),
        256..=279 => (u32::from(symbol) - 256, 7),
        _ => (0xc0 + u32::from(symbol) - 280, 8),
    }
}

/// 固定 Huffman 表里某个距离码的码字与长度。
fn fixed_distance_code(symbol: u16) -> (u32, u32) {
    (u32::from(symbol), 5)
}

/// 一个「解压炸弹」：1 个字面量 + N 次「长度 258、距离 1」的匹配。
///
/// 展开后是 `1 + N * 258` 个字节，压缩后只有 `N * 13 / 8` 字节左右。
fn deflate_bomb(repeats: u32) -> Vec<u8> {
    let mut writer = BitWriter::new();
    writer.push(1, 1, false); // BFINAL = 1
    writer.push(1, 2, false); // BTYPE = 01（固定表）
    let (code, bits) = fixed_literal_code(b'A' as u16);
    writer.push(code, bits, true);
    let (length_code, length_bits) = fixed_literal_code(285); // 长度 258
    let (distance_code, distance_bits) = fixed_distance_code(0); // 距离 1
    for _ in 0..repeats {
        writer.push(length_code, length_bits, true);
        writer.push(distance_code, distance_bits, true);
    }
    let (end_code, end_bits) = fixed_literal_code(256);
    writer.push(end_code, end_bits, true);
    writer.finish()
}

/// 一个只含字面量与末尾块的最小固定块。
fn deflate_literals(payload: &[u8]) -> Vec<u8> {
    let mut writer = BitWriter::new();
    writer.push(1, 1, false);
    writer.push(1, 2, false);
    for &byte in payload {
        let (code, bits) = fixed_literal_code(u16::from(byte));
        writer.push(code, bits, true);
    }
    let (end_code, end_bits) = fixed_literal_code(256);
    writer.push(end_code, end_bits, true);
    writer.finish()
}

/// 组装一个 gzip 成员。
fn gzip_member(
    deflate_bytes: &[u8],
    payload: &[u8],
    flags: u8,
    extra: Option<&[u8]>,
    name: Option<&str>,
    comment: Option<&str>,
    header_crc: bool,
) -> Vec<u8> {
    let mut out = vec![0x1f, 0x8b, 0x08, flags];
    out.extend_from_slice(&[0, 0, 0, 0]); // MTIME
    out.push(0x00); // XFL
    out.push(0xff); // OS = unknown
    if let Some(extra) = extra {
        out.extend_from_slice(&(extra.len() as u16).to_le_bytes());
        out.extend_from_slice(extra);
    }
    if let Some(name) = name {
        out.extend_from_slice(name.as_bytes());
        out.push(0);
    }
    if let Some(comment) = comment {
        out.extend_from_slice(comment.as_bytes());
        out.push(0);
    }
    if header_crc {
        // FHCRC：低 16 位的 CRC-32（RFC 1952 §2.3.1）。
        let crc = crc32(&out);
        out.extend_from_slice(&(crc as u16).to_le_bytes());
    }
    out.extend_from_slice(deflate_bytes);
    out.extend_from_slice(&crc32(payload).to_le_bytes());
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out
}

/// 组装一个 zlib 容器（存储块）。
fn zlib_stored(payload: &[u8]) -> Vec<u8> {
    let mut out = vec![0x78, 0x01];
    let mut rest = payload;
    while !rest.is_empty() {
        let take = rest.len().min(65535);
        let (block, tail) = rest.split_at(take);
        let final_block = tail.is_empty();
        out.push(u8::from(final_block));
        out.extend_from_slice(&(take as u16).to_le_bytes());
        out.extend_from_slice(&(!(take as u16)).to_le_bytes());
        out.extend_from_slice(block);
        rest = tail;
    }
    out.extend_from_slice(&adler32(payload).to_be_bytes());
    out
}

// ---------------------------------------------------------------------------
// A. 解压炸弹
// ---------------------------------------------------------------------------

#[test]
fn 炸弹在超过上限时立刻报错而不是把内存吃光() {
    // 展开后约 1 MiB，压缩后只有几 KiB。
    let bomb = deflate_bomb(4000);
    assert!(bomb.len() < 16 * 1024, "炸弹的压缩体积应当很小：{}", bomb.len());
    let expanded = 1 + 4000 * 258;
    assert_eq!(expanded, 1_032_001);

    // 上限 1 KiB：必须在产出 1 KiB 出头时就停下并报错。
    let error = inflate(&bomb, 1024).expect_err("超过上限必须报错");
    assert!(
        matches!(error, InflateError::OutputTooLarge { limit: 1024 }),
        "实际是：{error}"
    );
}

#[test]
fn 炸弹的上限判定发生在分配巨量内存之前() {
    // 用一个「声明了 64 KiB 存储块、但实际上没有数据」的畸形块来验证：
    // 上限 100 字节时，判定必须发生在「把 64 KiB 拷进输出」之前。
    // 如果实现先拷贝再判定，这里会得到 Truncated（它真的去读了数据）；
    // 正确行为是先判定上限，立刻返回 OutputTooLarge。
    let malformed = [0x01u8, 0xff, 0xff, 0x00, 0x00];
    let error = inflate(&malformed, 100).expect_err("必须报错");
    assert!(
        matches!(error, InflateError::OutputTooLarge { limit: 100 }),
        "上限判定必须在拷贝之前，实际是：{error}"
    );
}

#[test]
fn 炸弹在上限之内能完整解开() {
    // 反向验证：构造本身是对的，不是「怎么解都报错」。
    let bomb = deflate_bomb(4000);
    let out = inflate(&bomb, 2 * 1024 * 1024).expect("上限够大时应当能解开");
    assert_eq!(out.len(), 1 + 4000 * 258);
    assert!(out.iter().all(|&byte| byte == b'A'));
}

#[test]
fn 声明长度巨大但实际数据很少的畸形块会报错() {
    // LEN = 0xFFFF、NLEN = 0x0000（互为补码，合法），但后面没有数据。
    let malformed = [0x01u8, 0xff, 0xff, 0x00, 0x00];
    let error = inflate(&malformed, 1 << 20).expect_err("必须报错");
    assert!(matches!(error, InflateError::Truncated), "实际是：{error}");

    // 再加上 100 个字节的数据：仍然不够 65535 个，必须报错而不是 panic。
    let mut partial = malformed.to_vec();
    partial.extend_from_slice(&[0u8; 100]);
    let error = inflate(&partial, 1 << 20).expect_err("必须报错");
    assert!(matches!(error, InflateError::Truncated), "实际是：{error}");
}

#[test]
fn 上限为零时不会产出任何字节() {
    let bomb = deflate_bomb(10);
    let error = inflate(&bomb, 0).expect_err("上限为 0 时必须报错");
    assert!(matches!(error, InflateError::OutputTooLarge { limit: 0 }), "实际是：{error}");
}

// ---------------------------------------------------------------------------
// B. 逐字节截断
// ---------------------------------------------------------------------------

#[test]
fn 固定块在每个字节位置截断都会报错() {
    let raw = deflate_literals(b"AAAA");
    for cut in 0..raw.len() {
        let prefix = &raw[..cut];
        let result = inflate(prefix, 1024);
        assert!(
            result.is_err(),
            "截断到 {cut} 字节时应当报错，实际是：{:?}",
            result.map(|out| out.len())
        );
    }
}

#[test]
fn 炸弹在每个字节位置截断都会报错() {
    let bomb = deflate_bomb(50);
    for cut in 0..bomb.len() {
        let prefix = &bomb[..cut];
        let result = inflate(prefix, 1 << 20);
        assert!(
            result.is_err(),
            "截断到 {cut} 字节时应当报错，实际是：{:?}",
            result.map(|out| out.len())
        );
    }
}

#[test]
fn gzip在每个字节位置截断都会报错() {
    let payload = b"hello gzip";
    let member = gzip_member(&deflate_literals(payload), payload, 0x00, None, None, None, false);
    for cut in 0..member.len() {
        let prefix = &member[..cut];
        let result = gunzip(prefix, 1024);
        assert!(
            result.is_err(),
            "截断到 {cut} 字节时应当报错，实际是：{:?}",
            result.map(|out| out.len())
        );
    }
}

#[test]
fn zlib在每个字节位置截断都会报错() {
    let payload = b"hello zlib";
    let container = zlib_stored(payload);
    for cut in 0..container.len() {
        let prefix = &container[..cut];
        let result = zlib_decompress(prefix, 1024);
        assert!(
            result.is_err(),
            "截断到 {cut} 字节时应当报错，实际是：{:?}",
            result.map(|out| out.len())
        );
    }
}

#[test]
fn 截断不会静默产出部分数据() {
    // 截断之后如果居然「成功」了，产出的内容必须与原文一致，
    // 不能是「解了一半」的部分数据。
    let payload: Vec<u8> = (0u8..=255).cycle().take(1000).collect();
    let raw = zlib_stored(&payload);
    for cut in 0..raw.len() {
        match zlib_decompress(&raw[..cut], 1 << 20) {
            Err(_) => {}
            Ok(out) => assert_eq!(
                out, payload,
                "截断到 {cut} 字节时居然成功，但内容与原文不符"
            ),
        }
    }
}

// ---------------------------------------------------------------------------
// C. 随机损坏
// ---------------------------------------------------------------------------

/// xorshift64* 伪随机数发生器（固定种子，零依赖）。
struct Xorshift64Star {
    state: u64,
}

impl Xorshift64Star {
    fn new(seed: u64) -> Xorshift64Star {
        Xorshift64Star { state: if seed == 0 { 0x9E37_79B9_7F4A_7C15 } else { seed } }
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.state;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.state = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, bound: usize) -> usize {
        if bound == 0 {
            0
        } else {
            (self.next_u64() % bound as u64) as usize
        }
    }
}

#[test]
fn 随机翻转字节不会让解码器崩溃() {
    let payload: Vec<u8> = (0u8..=255).cycle().take(2000).collect();
    let raw = zlib_stored(&payload);
    let gzip = gzip_member(&deflate_literals(b"AAAA"), b"AAAA", 0x00, None, None, None, false);
    let mut rng = Xorshift64Star::new(0x1234_5678_9ABC_DEF0);

    for _ in 0..500 {
        let mut broken = raw.clone();
        for _ in 0..1 + rng.below(3) {
            let index = rng.below(broken.len());
            broken[index] ^= 1 << rng.below(8);
        }
        // 只要求「不 panic」；解出来什么内容都可以。
        let _ = zlib_decompress(&broken, 1 << 20);
        let _ = inflate(&broken, 1 << 20);
        let _ = gunzip(&broken, 1 << 20);
    }

    for _ in 0..500 {
        let mut broken = gzip.clone();
        for _ in 0..1 + rng.below(3) {
            let index = rng.below(broken.len());
            broken[index] ^= 1 << rng.below(8);
        }
        let _ = gunzip(&broken, 1 << 20);
    }
}

#[test]
fn 随机字节不会让解码器崩溃() {
    let mut rng = Xorshift64Star::new(0xDEAD_BEEF_CAFE_F00D);
    for _ in 0..500 {
        let length = rng.below(64);
        let bytes: Vec<u8> = (0..length).map(|_| rng.next_u64() as u8).collect();
        let _ = inflate(&bytes, 1 << 16);
        let _ = gunzip(&bytes, 1 << 16);
        let _ = zlib_decompress(&bytes, 1 << 16);
    }
}

#[test]
fn gzip解出来的内容一定通过_crc32_校验() {
    // 损坏的 gzip 如果「解成功了」，CRC 必须是对得上的——
    // 否则说明校验被绕过了。
    let payload = b"the quick brown fox";
    let member = gzip_member(&deflate_literals(payload), payload, 0x00, None, None, None, false);
    let mut rng = Xorshift64Star::new(0x0BAD_C0DE_0BAD_C0DE);
    for _ in 0..300 {
        let mut broken = member.clone();
        let index = rng.below(broken.len());
        broken[index] ^= 1 << rng.below(8);
        if let Ok(out) = gunzip(&broken, 1 << 20) {
            let trailer = broken.len() - 8;
            let expected = u32::from_le_bytes([
                broken[trailer],
                broken[trailer + 1],
                broken[trailer + 2],
                broken[trailer + 3],
            ]);
            assert_eq!(crc32(&out), expected, "解出来的内容与 CRC 对不上");
        }
    }
}

// ---------------------------------------------------------------------------
// D. gzip 容器
// ---------------------------------------------------------------------------

#[test]
fn gzip的_crc32_不匹配会报错() {
    let payload = b"crc test";
    let mut member = gzip_member(&deflate_literals(payload), payload, 0x00, None, None, None, false);
    let trailer = member.len() - 8;
    member[trailer] ^= 0xff;
    let error = gunzip(&member, 1024).expect_err("CRC 不匹配必须报错");
    assert!(
        matches!(error, InflateError::ChecksumMismatch { .. }),
        "实际是：{error}"
    );
}

#[test]
fn gzip的_isize_不匹配会报错() {
    let payload = b"isize test";
    let mut member = gzip_member(&deflate_literals(payload), payload, 0x00, None, None, None, false);
    let trailer = member.len() - 4;
    member[trailer] ^= 0xff;
    let error = gunzip(&member, 1024).expect_err("ISIZE 不匹配必须报错");
    assert!(
        matches!(error, InflateError::ChecksumMismatch { .. }),
        "实际是：{error}"
    );
}

#[test]
fn 多个_gzip_成员会被全部解开() {
    let first = gzip_member(&deflate_literals(b"first"), b"first", 0x00, None, None, None, false);
    let second = gzip_member(&deflate_literals(b"second"), b"second", 0x00, None, None, None, false);
    let third = gzip_member(&deflate_literals(b"third"), b"third", 0x00, None, None, None, false);
    let mut joined = first.clone();
    joined.extend_from_slice(&second);
    joined.extend_from_slice(&third);
    let out = gunzip(&joined, 1024).expect("多成员应当能解开");
    assert_eq!(out, b"firstsecondthird");
}

#[test]
fn 空内容的_gzip_成员能解开成空() {
    let member = gzip_member(&deflate_literals(b""), b"", 0x00, None, None, None, false);
    let out = gunzip(&member, 1024).expect("空成员应当能解开");
    assert!(out.is_empty());
}

#[test]
fn gzip_的可选字段的各种组合都能处理() {
    let payload = b"optional fields";
    let deflate = deflate_literals(payload);
    /// (标志位, FEXTRA, FNAME, FCOMMENT, FHCRC)
    type Combination = (u8, Option<&'static [u8]>, Option<&'static str>, Option<&'static str>, bool);
    let combinations: Vec<Combination> = vec![
        (0x00, None, None, None, false),
        (0x04, Some(b"AB"), None, None, false),
        (0x08, None, Some("name.txt"), None, false),
        (0x10, None, None, Some("comment"), false),
        (0x02, None, None, None, true),
        (0x1e, Some(b"XY"), Some("n"), Some("c"), true),
        (0x1c, Some(b"XY"), Some("n"), Some("c"), false),
        (0x06, Some(b"XY"), None, None, true),
    ];
    for (flags, extra, name, comment, hcrc) in combinations {
        let member = gzip_member(&deflate, payload, flags, extra, name, comment, hcrc);
        assert!(is_gzip(&member), "flags = {flags:#04x} 应当被认成 gzip");
        let out = gunzip(&member, 1024)
            .unwrap_or_else(|e| panic!("flags = {flags:#04x} 应当能解开：{e}"));
        assert_eq!(out, payload, "flags = {flags:#04x} 解出来的内容不对");
    }
}

#[test]
fn gzip_的保留标志位会被拒绝() {
    let payload = b"reserved";
    for flags in [0x20u8, 0x40, 0x80, 0xe0] {
        let member = gzip_member(&deflate_literals(payload), payload, flags, None, None, None, false);
        let error = gunzip(&member, 1024).expect_err("保留位必须被拒绝");
        assert!(
            matches!(error, InflateError::InvalidGzipFlags(_)),
            "flags = {flags:#04x} 实际是：{error}"
        );
    }
}

#[test]
fn gzip_的魔数不对会被拒绝() {
    let payload = b"magic";
    let mut member = gzip_member(&deflate_literals(payload), payload, 0x00, None, None, None, false);
    member[0] = 0x00;
    let error = gunzip(&member, 1024).expect_err("魔数不对必须报错");
    assert!(matches!(error, InflateError::BadGzipMagic), "实际是：{error}");
    assert!(!is_gzip(&member));
}

#[test]
fn gzip_的压缩方法不支持会被拒绝() {
    let payload = b"method";
    let mut member = gzip_member(&deflate_literals(payload), payload, 0x00, None, None, None, false);
    member[2] = 0x07;
    let error = gunzip(&member, 1024).expect_err("方法不支持必须报错");
    assert!(
        matches!(error, InflateError::UnsupportedCompressionMethod(7)),
        "实际是：{error}"
    );
}

// ---------------------------------------------------------------------------
// E. zlib 容器
// ---------------------------------------------------------------------------

#[test]
fn zlib_的_adler32_不匹配会报错() {
    let payload = b"adler test";
    let mut container = zlib_stored(payload);
    let last = container.len() - 1;
    container[last] ^= 0xff;
    let error = zlib_decompress(&container, 1024).expect_err("Adler-32 不匹配必须报错");
    assert!(
        matches!(error, InflateError::ChecksumMismatch { .. }),
        "实际是：{error}"
    );
}

#[test]
fn 裸_deflate_喂给_zlib_必须报错() {
    // 裸 deflate 的第一个字节是 0x73（BFINAL=1、BTYPE=01），
    // 它不是合法的 zlib 头（CM 必须是 8）。
    let raw = deflate_literals(b"AAAA");
    assert_eq!(raw[0] & 0x0f, 0x03, "构造的裸 deflate 第一个字节应当不是 CM=8");
    let error = zlib_decompress(&raw, 1024).expect_err("裸 deflate 必须被拒绝");
    assert!(matches!(error, InflateError::BadZlibHeader), "实际是：{error}");
}

#[test]
fn zlib_的头部不合法会被拒绝() {
    // CM 不是 8。
    let mut container = zlib_stored(b"hello");
    container[0] = 0x79;
    assert!(matches!(
        zlib_decompress(&container, 1024),
        Err(InflateError::BadZlibHeader)
    ));
    // 头部校验位不对（(CMF<<8|FLG) 必须能被 31 整除）。
    let mut container = zlib_stored(b"hello");
    container[1] ^= 0xff;
    assert!(matches!(
        zlib_decompress(&container, 1024),
        Err(InflateError::BadZlibHeader)
    ));
    // FDICT（预设字典）不支持。
    let mut container = zlib_stored(b"hello");
    container[1] |= 0x20;
    let error = zlib_decompress(&container, 1024).expect_err("预设字典必须被拒绝");
    assert!(matches!(error, InflateError::BadZlibHeader), "实际是：{error}");
}

#[test]
fn zlib_的存储块能往返() {
    let payload = "烛龙内核的往返测试：中文也要原样还原".repeat(20);
    let bytes = payload.as_bytes();
    let container = zlib_stored(bytes);
    let out = zlib_decompress(&container, 1 << 20).expect("应当能解开");
    assert_eq!(out, bytes);
}

#[test]
fn zlib_的多个存储块能往返() {
    // 超过 65535 字节会分成多个存储块。
    let payload: Vec<u8> = (0u8..=255).cycle().take(200_000).collect();
    let container = zlib_stored(&payload);
    let out = zlib_decompress(&container, 1 << 21).expect("应当能解开");
    assert_eq!(out, payload);
}

// ---------------------------------------------------------------------------
// F. Huffman 码表的非法形态
// ---------------------------------------------------------------------------

#[test]
fn 距离引用超出输出起点会报错() {
    // 固定块：先解出一个字面量 'A'（输出长度 1），再解一个距离为 5 的匹配。
    let mut writer = BitWriter::new();
    writer.push(1, 1, false);
    writer.push(1, 2, false);
    let (code, bits) = fixed_literal_code(b'A' as u16);
    writer.push(code, bits, true);
    let (length_code, length_bits) = fixed_literal_code(257); // 长度 3
    writer.push(length_code, length_bits, true);
    let (distance_code, distance_bits) = fixed_distance_code(4); // 距离 5
    writer.push(distance_code, distance_bits, true);
    let (end_code, end_bits) = fixed_literal_code(256);
    writer.push(end_code, end_bits, true);
    let raw = writer.finish();

    let error = inflate(&raw, 1024).expect_err("越界的距离必须报错");
    assert!(
        matches!(error, InflateError::DistanceTooFar { distance: 5, output_len: 1 }),
        "实际是：{error}"
    );
}

#[test]
fn 距离码越界会报错() {
    // 固定表的距离码有 32 个（0..=31），但 RFC 只定义 0..=29。
    let mut writer = BitWriter::new();
    writer.push(1, 1, false);
    writer.push(1, 2, false);
    let (length_code, length_bits) = fixed_literal_code(257);
    writer.push(length_code, length_bits, true);
    let (distance_code, distance_bits) = fixed_distance_code(30);
    writer.push(distance_code, distance_bits, true);
    let (end_code, end_bits) = fixed_literal_code(256);
    writer.push(end_code, end_bits, true);
    let raw = writer.finish();

    let error = inflate(&raw, 1024).expect_err("越界的距离码必须报错");
    assert!(
        matches!(error, InflateError::InvalidDistanceCode(30)),
        "实际是：{error}"
    );
}

#[test]
fn 长度码越界会报错() {
    // 固定表里有 286、287 两个保留的长度码，RFC 只定义 257..=285。
    let mut writer = BitWriter::new();
    writer.push(1, 1, false);
    writer.push(1, 2, false);
    let (length_code, length_bits) = fixed_literal_code(286);
    writer.push(length_code, length_bits, true);
    let (end_code, end_bits) = fixed_literal_code(256);
    writer.push(end_code, end_bits, true);
    let raw = writer.finish();

    let error = inflate(&raw, 1024).expect_err("越界的长度码必须报错");
    assert!(
        matches!(error, InflateError::InvalidLengthCode(286)),
        "实际是：{error}"
    );
}

/// 造一个动态块的头部，返回「码长字母表」的写入器与剩余部分。
///
/// `code_length_lengths` 的下标是码长字母表的符号（0..=18），
/// 值为该符号的码长；值 0 表示这个符号没有码字。
fn dynamic_block(
    hlit: u32,
    hdist: u32,
    code_length_lengths: &[u8; 19],
    body: impl FnOnce(&mut BitWriter),
) -> Vec<u8> {
    // 需要写多少个码长码：CODE_LENGTH_ORDER 里出现过的最大下标 + 1。
    const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];
    // RFC 1951 §3.2.7：码长码的个数至少是 4。
    let hclen = ORDER
        .iter()
        .rposition(|&symbol| code_length_lengths[symbol] != 0)
        .map(|index| index + 1)
        .unwrap_or(0)
        .max(4);
    assert!(hclen <= 19, "码长码的个数最多是 19");

    let mut writer = BitWriter::new();
    writer.push(1, 1, false); // BFINAL = 1
    writer.push(2, 2, false); // BTYPE = 10（动态表）
    writer.push(hlit - 257, 5, false);
    writer.push(hdist - 1, 5, false);
    writer.push(hclen as u32 - 4, 4, false);
    for &symbol in ORDER.iter().take(hclen) {
        writer.push(u32::from(code_length_lengths[symbol]), 3, false);
    }
    body(&mut writer);
    writer.finish()
}

#[test]
fn 码长表自身不完整会报错() {
    // 只给符号 16 一个 2 位码字：这样的码表有「空位」，既不完整，
    // 也不是「恰好一个 1 位码字」，必须被拒绝。
    let mut lengths = [0u8; 19];
    lengths[16] = 2;
    let raw = dynamic_block(257, 1, &lengths, |_| {});
    let error = inflate(&raw, 1024).expect_err("不完整的码长表必须报错");
    assert!(
        matches!(error, InflateError::InvalidHuffmanTable(reason) if reason.contains("码长表")),
        "实际是：{error}"
    );
}

#[test]
fn 码长表超额分配会报错() {
    // 三个符号都用 1 位码字：1 位的空间只有两个，放不下三个。
    let mut lengths = [0u8; 19];
    lengths[0] = 1;
    lengths[1] = 1;
    lengths[2] = 1;
    let raw = dynamic_block(257, 1, &lengths, |_| {});
    let error = inflate(&raw, 1024).expect_err("超额分配的码表必须报错");
    assert!(
        matches!(error, InflateError::InvalidHuffmanTable(_)),
        "实际是：{error}"
    );
}

#[test]
fn 重复码_16_前面没有码长会报错() {
    // 码长字母表：符号 0 与符号 16 各占 1 位（完整）。
    // 第一个解出来的符号就是 16（重复码），此时没有任何码长可以重复。
    let mut lengths = [0u8; 19];
    lengths[0] = 1;
    lengths[16] = 1;
    let raw = dynamic_block(257, 1, &lengths, |writer| {
        writer.push(1, 1, true); // 符号 16 的码字（完整树里符号 16 拿到 "1"）
        writer.push(0, 2, false); // 重复次数的低 2 位
    });
    let error = inflate(&raw, 1024).expect_err("重复码 16 越界必须报错");
    assert!(
        matches!(error, InflateError::InvalidHuffmanTable(reason) if reason.contains("16")),
        "实际是：{error}"
    );
}

#[test]
fn 重复码_17_超出码长表范围会报错() {
    // 码长字母表：符号 0 占 1 位，符号 17、18 各占 2 位（完整）。
    // 码长表一共 257 + 1 = 258 项；先填 250 项，再让符号 17 重复 10 项 →
    // 250 + 10 = 260 > 258，必须报错。
    let mut lengths = [0u8; 19];
    lengths[0] = 1;
    lengths[17] = 2;
    lengths[18] = 2;
    let raw = dynamic_block(257, 1, &lengths, |writer| {
        // 符号 18 的码字是 "11"（规范码：0→"0"，17→"10"，18→"11"）。
        writer.push(0b11, 2, true);
        writer.push(127, 7, false); // 重复 11 + 127 = 138 项
        writer.push(0b11, 2, true);
        writer.push(101, 7, false); // 重复 11 + 101 = 112 项 → 已经 250 项
        writer.push(0b10, 2, true); // 符号 17
        writer.push(7, 3, false); // 重复 3 + 7 = 10 项 → 260 > 258
    });
    let error = inflate(&raw, 1024).expect_err("重复码 17 越界必须报错");
    assert!(
        matches!(error, InflateError::InvalidHuffmanTable(reason) if reason.contains("17")),
        "实际是：{error}"
    );
}

#[test]
fn 重复码_18_超出码长表范围会报错() {
    // 码长表 258 项；先填 250 项，再让符号 18 重复 138 项 → 388 > 258。
    let mut lengths = [0u8; 19];
    lengths[0] = 1;
    lengths[17] = 2;
    lengths[18] = 2;
    let raw = dynamic_block(257, 1, &lengths, |writer| {
        writer.push(0b11, 2, true);
        writer.push(127, 7, false); // 138 项
        writer.push(0b11, 2, true);
        writer.push(101, 7, false); // 112 项 → 共 250 项
        writer.push(0b11, 2, true); // 符号 18
        writer.push(127, 7, false); // 138 项 → 388 > 258
    });
    let error = inflate(&raw, 1024).expect_err("重复码 18 越界必须报错");
    assert!(
        matches!(error, InflateError::InvalidHuffmanTable(reason) if reason.contains("18")),
        "实际是：{error}"
    );
}

// ---------------------------------------------------------------------------
// G. inflate_prefix 与其它 API 的基本口径
// ---------------------------------------------------------------------------

#[test]
fn inflate_prefix_报告用掉的字节数() {
    let raw = deflate_literals(b"AAAA");
    let (out, consumed) = inflate_prefix(&raw, 1024).expect("应当能解开");
    assert_eq!(out, b"AAAA");
    assert!(
        consumed <= raw.len() && consumed > 0,
        "用掉的字节数应当在 1..={} 之间，实际是 {consumed}",
        raw.len()
    );
}

#[test]
fn 空输入会被拒绝() {
    assert!(matches!(inflate(&[], 1024), Err(InflateError::EmptyInput)));
    assert!(matches!(gunzip(&[], 1024), Err(InflateError::BadGzipMagic)));
    assert!(matches!(zlib_decompress(&[], 1024), Err(InflateError::BadZlibHeader)));
}

#[test]
fn 校验和函数与参考值一致() {
    assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    assert_eq!(adler32(b"Wikipedia"), 0x11E6_0398);
}

// ---------------------------------------------------------------------------
// H. 缺陷 D-03：码长 15 这一层的超额分配没有被抓住
// ---------------------------------------------------------------------------
//
// 期望：两个 1 位码字已经占满了 1 位的全部前缀空间，此时再出现一个
// 15 位码字就是**超额分配**（zlib 的 puff 会拒绝它，错误是「码长集合超额分配」）。
// 实际：`Huffman::new` 接受了它，并且报告 `is_complete() == true`。
// 位置：crates/zl-inflate/src/huffman.rs 的 `Huffman::new`——
// 「空位/超额」检查的循环只走到了码长 14（`counts.iter().take(MAX_BITS).skip(1)`
// 覆盖的是下标 1..=14），漏掉了码长 15 那一层。

#[test]
fn 码长_15_这一层的超额分配必须被拒绝() {
    // 两个 1 位码字 + 一个 15 位码字：前缀空间放不下。
    let mut lengths = [0u8; 16];
    lengths[0] = 1;
    lengths[1] = 1;
    lengths[15] = 15;
    let error = Huffman::new(&lengths).expect_err("超额分配的码表必须被拒绝");
    assert!(
        matches!(error, InflateError::InvalidHuffmanTable(reason) if reason.contains("超额")),
        "实际是：{error}"
    );
}
