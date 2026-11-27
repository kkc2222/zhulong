//! DEFLATE / gzip 的测试向量。
//!
//! 向量来源：全部由 Python 3 的 `zlib`（zlib 与 gzip 的参考实现）生成，
//! 具体参数写在每个常量旁边。选 Python 而不是自己手写字节，是为了让向量
//! 独立于本仓库的实现——手写向量如果和解码器出自同一份理解，就测不出理解偏差。

/// 把十六进制字符串解成字节（忽略空白）。
fn hex(text: &str) -> Vec<u8> {
    let cleaned: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    assert!(cleaned.len().is_multiple_of(2), "十六进制长度必须是偶数");
    (0..cleaned.len() / 2)
        .map(|i| u8::from_str_radix(&cleaned[i * 2..i * 2 + 2], 16).expect("十六进制字面量非法"))
        .collect()
}

/// 存储块（BTYPE = 00）：`zlib.compressobj(0, DEFLATED, -15)` 对 b"AAAA"。
const STORED_AAAA: &str = "010400fbff41414141";

/// 固定 Huffman 块（BTYPE = 01）：`zlib.compressobj(9, DEFLATED, -15)` 对 b"AAAA"。
const FIXED_AAAA: &str = "737474740400";

/// 动态 Huffman 块（BTYPE = 10）：对 [`dynamic_mixed_source`] 的内容，
/// 用 `zlib.compressobj(9, DEFLATED, -15)` 压缩（Python 在这个规模上会选动态表）。
const DYNAMIC_MIXED: &str = "\
85964d4a03411085af32571332c6c030912004dc8a0aba7223882e3c4640cc696282b710a66b66eaab7a1d37c9f45fd5ab57afaa7bbbde748b66d55f7617376d73fa7e397d7d34576dd7ad9bb65faefa765adb0e3b97b7abeb694a2c1d764f87ddf3f1f5311eff79b83f7eeea6e1a6ed17ed661acec78aadd3ddfbeffe6dfc2b7882fd6118ac9acfb0d37ccd1301c4b0ddbe8b2be3c1dc0feb65613ca93d389c95380350835f6246e4a476f6347f19c6b861f04ef3211308d1f02100e7c3f35f7e8b3fb35c41e3d3c07c7a7dc1b84f055cc0a2cdd99fcb8bce87ed63a8362947598ef317709ac998d67135e9864874b6325de3298e8a0d3b0454dc61c7c0e6e0831654acb61b7d2050e49157a468b1000de80034b3857cb3e86c52371649128c81da11791925e5043da5ae46a7b22952f2aae053f5fc9f183046ed7ae4be54a95872c8dc44ad2b1d11a92c3e6c2c827334397ce72a4ab64168288156cd457680742475b34a25f05682c65cf1569ac2d91610cf3001489d1ce90614484410da9a4b545443ba15482ac592188d8a4fa920772cfcccb46a7bc938b184a702fd31fe242dafe28ae06280673415c292e989eccb27569d5e7913d414c806af9a32d311f0fb4af74f29f43a240c6dd9df7e4874e5e9241e6d92c1581215b054c01f";

/// gzip 容器：同一段动态内容的 gzip 形式（`zlib.compressobj(9, DEFLATED, 31)`）。
const GZIP_DYNAMIC: &str = "\
1f8b080000000000020a85964d4a03411085af32571332c6c030912004dc8a0aba7223882e3c4640cc696282b710a66b66eaab7a1d37c9f45fd5ab57afaa7bbbde748b66d55f7617376d73fa7e397d7d34576dd7ad9bb65faefa765adb0e3b97b7abeb694a2c1d764f87ddf3f1f5311eff79b83f7eeea6e1a6ed17ed661acec78aadd3ddfbeffe6dfc2b7882fd6118ac9acfb0d37ccd1301c4b0ddbe8b2be3c1dc0feb65613ca93d389c95380350835f6246e4a476f6347f19c6b861f04ef3211308d1f02100e7c3f35f7e8b3fb35c41e3d3c07c7a7dc1b84f055cc0a2cdd99fcb8bce87ed63a8362947598ef317709ac998d67135e9864874b6325de3298e8a0d3b0454dc61c7c0e6e0831654acb61b7d2050e49157a468b1000de80034b3857cb3e86c52371649128c81da11791925e5043da5ae46a7b22952f2aae053f5fc9f183046ed7ae4be54a95872c8dc44ad2b1d11a92c3e6c2c827334397ce72a4ab64168288156cd457680742475b34a25f05682c65cf1569ac2d91610cf3001489d1ce90614484410da9a4b545443ba15482ac592188d8a4fa920772cfcccb46a7bc938b184a702fd31fe242dafe28ae06280673415c292e989eccb27569d5e7913d414c806af9a32d311f0fb4af74f29f43a240c6dd9df7e4874e5e9241e6d92c1581215b054c01fb0bf3e7a0f0b0000";

/// 重复串（用到了非零距离的匹配）：b"abcdefgh" 重复 30 次。
const REPEATED: &str = "4b4c4a4e494d4bcf481c213400";

/// gzip 容器：`zlib.compressobj(9, DEFLATED, 31)` 对 b"AAAA"。
const GZIP_AAAA: &str = "1f8b080000000000020a737474740400f1080d9b04000000";

/// zlib 容器：`zlib.compress(b"AAAA")`。
const ZLIB_AAAA: &str = "789c737474740400028e0105";

/// 动态块对应的原始内容。
///
/// 用的是一个 32 位 LCG（`state = state * 1103515245 + 12345`，取第 16..=31 位）
/// 从固定词表里挑 400 个词。这是为了让 Rust 侧能**逐字节复现**同一段内容：
/// 生成向量时 Python 用的也是这个 LCG，两边算法完全一致。
fn dynamic_mixed_source() -> Vec<u8> {
    const WORDS: [&str; 10] = [
        "烛龙",
        "内核",
        "hello",
        "world",
        "网络",
        "上下文",
        "render",
        "engine",
        "inflate",
        "gzip",
    ];
    let mut state: u32 = 20_240_917;
    let mut text = String::new();
    for index in 0..400 {
        state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        if index > 0 {
            text.push(' ');
        }
        text.push_str(WORDS[(state >> 16) as usize % WORDS.len()]);
    }
    text.into_bytes()
}

#[test]
fn stored_block_round_trips() {
    let out = zl_inflate::inflate(&hex(STORED_AAAA), 1024).expect("存储块应当能解开");
    assert_eq!(out, b"AAAA");
}

#[test]
fn fixed_block_round_trips() {
    let out = zl_inflate::inflate(&hex(FIXED_AAAA), 1024).expect("固定块应当能解开");
    assert_eq!(out, b"AAAA");
}

#[test]
fn dynamic_block_round_trips() {
    let source = dynamic_mixed_source();
    let out = zl_inflate::inflate(&hex(DYNAMIC_MIXED), 1 << 20).expect("动态块应当能解开");
    assert_eq!(out.len(), source.len());
    assert_eq!(out, source);
}

#[test]
fn dynamic_gzip_container_round_trips() {
    let source = dynamic_mixed_source();
    let out = zl_inflate::gunzip(&hex(GZIP_DYNAMIC), 1 << 20).expect("gzip 应当能解开");
    assert_eq!(out, source);
}

#[test]
fn repeated_string_round_trips() {
    let mut expected = Vec::new();
    for _ in 0..30 {
        expected.extend_from_slice(b"abcdefgh");
    }
    let out = zl_inflate::inflate(&hex(REPEATED), 1024).expect("重复串应当能解开");
    assert_eq!(out, expected);
}

#[test]
fn gzip_round_trips() {
    let out = zl_inflate::gunzip(&hex(GZIP_AAAA), 1024).expect("gzip 应当能解开");
    assert_eq!(out, b"AAAA");
}

#[test]
fn zlib_round_trips() {
    let out = zl_inflate::zlib_decompress(&hex(ZLIB_AAAA), 1024).expect("zlib 应当能解开");
    assert_eq!(out, b"AAAA");
}

#[test]
fn empty_input_is_rejected() {
    assert_eq!(zl_inflate::inflate(&[], 1024), Err(zl_inflate::InflateError::EmptyInput));
}

#[test]
fn truncated_fixed_block_is_rejected() {
    let truncated = hex(FIXED_AAAA)[..3].to_vec();
    assert_eq!(zl_inflate::inflate(&truncated, 1024), Err(zl_inflate::InflateError::Truncated));
}

#[test]
fn truncated_gzip_is_rejected() {
    let truncated = hex(GZIP_AAAA)[..12].to_vec();
    assert!(matches!(
        zl_inflate::gunzip(&truncated, 1024),
        Err(zl_inflate::InflateError::GzipTruncated | zl_inflate::InflateError::Truncated)
    ));
}

#[test]
fn exceeding_limit_is_rejected() {
    assert_eq!(
        zl_inflate::inflate(&hex(FIXED_AAAA), 3),
        Err(zl_inflate::InflateError::OutputTooLarge { limit: 3 })
    );
    assert_eq!(
        zl_inflate::gunzip(&hex(GZIP_AAAA), 1),
        Err(zl_inflate::InflateError::OutputTooLarge { limit: 1 })
    );
}

#[test]
fn exact_limit_is_accepted() {
    let out = zl_inflate::inflate(&hex(FIXED_AAAA), 4).expect("输出正好 4 字节应当放行");
    assert_eq!(out, b"AAAA");
}

#[test]
fn corrupted_data_is_detected() {
    // 改动固定块中间的一个字节，让码字流解出别的东西。
    // 裸 DEFLATE 本身没有校验和，所以「损坏」的表现有两种：要么解码报错，
    // 要么解出与原文不同的内容。这里两种都算「发现了损坏」。
    let mut broken = hex(FIXED_AAAA);
    broken[2] = 0xff;
    match zl_inflate::inflate(&broken, 1024) {
        Err(_) => {}
        Ok(out) => assert_ne!(out, b"AAAA", "损坏的数据不能解出原文"),
    }
}

#[test]
fn corrupted_gzip_checksum_is_rejected() {
    let mut broken = hex(GZIP_AAAA);
    let last = broken.len() - 8;
    broken[last] ^= 0xff;
    assert!(matches!(
        zl_inflate::gunzip(&broken, 1024),
        Err(zl_inflate::InflateError::ChecksumMismatch { .. })
    ));
}

#[test]
fn invalid_block_type_is_rejected() {
    // BTYPE = 11 是保留值。
    assert_eq!(
        zl_inflate::inflate(&[0x07, 0x00, 0x00], 1024),
        Err(zl_inflate::InflateError::InvalidBlockType(3))
    );
}

#[test]
fn stored_length_mismatch_is_rejected() {
    // LEN = 4，但 NLEN 写成 0x0000（应当是 0xfffb）。
    assert_eq!(
        zl_inflate::inflate(&hex("01040000004141"), 1024),
        Err(zl_inflate::InflateError::InvalidStoredLength)
    );
}

#[test]
fn distance_beyond_output_is_rejected() {
    // 固定块：先解出一个距离为 1 的匹配，但输出里还没有任何字节。
    // 手工构造：块头(01) + 长度码 257 + 距离码 0（距离 1）。
    // 长度码 257 的固定码是 0000001（7 位），距离码 0 是 00000（5 位）。
    let mut bits: Vec<u8> = Vec::new();
    let mut push = |value: u32, count: u32, msb_first: bool| {
        for step in 0..count {
            let bit = if msb_first {
                (value >> (count - 1 - step)) & 1
            } else {
                (value >> step) & 1
            };
            bits.push(bit as u8);
        }
    };
    push(1, 1, false); // BFINAL = 1
    push(1, 2, false); // BTYPE = 01（固定表），低位在前
    push(1, 7, true); // 长度码 257
    push(0, 5, true); // 距离码 0（距离 1）
    push(0, 7, true); // 末尾块 256
    let mut bytes = Vec::new();
    for chunk in bits.chunks(8) {
        let mut byte = 0u8;
        for (index, bit) in chunk.iter().enumerate() {
            byte |= bit << index;
        }
        bytes.push(byte);
    }
    assert_eq!(
        zl_inflate::inflate(&bytes, 1024),
        Err(zl_inflate::InflateError::DistanceTooFar { distance: 1, output_len: 0 })
    );
}
