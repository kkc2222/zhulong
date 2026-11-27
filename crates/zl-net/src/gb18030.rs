//! GB18030 / GBK 解码器：使用仓库内程序化生成的国家标准映射表。
//!
//! 表数据见 [`gb18030_table`]（由 `tests/support/gb18030_gen.rs` 产出）。
//! 解码严格按 GB 18030-2000 的字节结构：
//!
//! - **单字节** `0x00..=0x7F`：直接映射到同值码点（ASCII）；
//! - **双字节**（GBK / GB2312）：首字节 `0x81..=0xFE`，尾字节 `0x40..=0xFE`
//!   但跳过 `0x7F`，共 190 个尾位置；按 `(b0 - 0x81) * 190 + trail_index`
//!   查双字节表；
//! - **四字节**（GB18030 扩展）：`b0 b1 b2 b3`，其中 `b0` 在 `0x81..=0xFE`，
//!   `b1`、`b3` 在 `0x30..=0x39`，`b2` 在 `0x81..=0xFE`；把四字节换算成线性
//!   索引后在区间表里二分查到码点。
//!
//! # 容错
//!
//! 任何截断、孤立尾字节、非法区间都不 panic，按 U+FFFD 替换并继续；这样
//! 坏字节不会让整个页面打不开（与 UTF-8 / windows-1252 入口的口径一致）。

use crate::charset::CharsetError;

/// 双字节表的尾字节位置数：0x40..=0x7E（63 个）+ 0x80..=0xFE（127 个）。
const TRAIL_COUNT: usize = 190;
/// 无映射的哨兵值。
const INVALID: u16 = 0xFFFF;

include!("gb18030_table.rs");

/// 把双字节的尾字节换成 0..=189 的表内下标；不在合法范围返回 `None`。
fn trail_index(byte: u8) -> Option<usize> {
    if (0x40..=0x7e).contains(&byte) {
        Some(usize::from(byte - 0x40))
    } else if (0x80..=0xfe).contains(&byte) {
        Some(usize::from(byte - 0x80) + 63)
    } else {
        None
    }
}

/// 从十六进制串的 `index` 位置读一个 `u16` 码点。
///
/// `TWO_BYTE_SPEC` 是干净的 4 字符一组的大写十六进制（由生成器保证），
/// `index` 由调用方按表大小换算；这里仍做边界检查，坏数据返回哨兵而不是 panic。
fn two_byte_codepoint(index: usize) -> u16 {
    let Some(start) = index.checked_mul(4) else {
        return INVALID;
    };
    let Some(raw) = TWO_BYTE_SPEC.as_bytes().get(start..start + 4) else {
        return INVALID;
    };
    let Ok(text) = std::str::from_utf8(raw) else {
        return INVALID;
    };
    u16::from_str_radix(text, 16).unwrap_or(INVALID)
}

/// 解码一段 GB18030 / GBK 字节。
///
/// `charset` 只用于错误分类：这里恒返回 `Ok`，容错路径不会产生错误；
/// 参数是刻意保留的，方便调用方按统一签名转发。
pub fn decode_gb18030(bytes: &[u8]) -> Result<String, CharsetError> {
    let mut out = String::with_capacity(bytes.len());
    let mut index = 0usize;
    while index < bytes.len() {
        let byte = bytes[index];
        if byte <= 0x7f {
            // ASCII：单字节直通。
            out.push(char::from(byte));
            index += 1;
            continue;
        }
        if (0x81..=0xfe).contains(&byte) {
            // 可能是双字节或四字节，看第二个字节落在哪个区间。
            let Some(&second) = bytes.get(index + 1) else {
                out.push('\u{fffd}'); // 截断的双字节/四字节
                index += 1;
                continue;
            };
            if (0x30..=0x39).contains(&second) {
                // 四字节候选：b0 b1 b2 b3。按 WHATWG 的状态机口径做容错：
                // 已经匹配到候选里的字节一并吞掉，只替换一个 U+FFFD；
                // 第一个不匹配的字节留给下一轮重新解释（可能重新成为序列起点）。
                let Some(&third) = bytes.get(index + 2) else {
                    // 在「第三字节」状态遇到流结束。
                    out.push('\u{fffd}');
                    index += 2;
                    continue;
                };
                if !(0x81..=0xfe).contains(&third) {
                    // 第三字节非法：吞掉 b0、b1，回退到首字节状态重解 third。
                    out.push('\u{fffd}');
                    index += 2;
                    continue;
                }
                let Some(&fourth) = bytes.get(index + 3) else {
                    // 在「第四字节」状态遇到流结束，third 已被吞掉。
                    out.push('\u{fffd}');
                    index += 3;
                    continue;
                };
                if !(0x30..=0x39).contains(&fourth) {
                    // 第四字节非法：吞掉 b0、b1、b2，重解 fourth。
                    out.push('\u{fffd}');
                    index += 3;
                    continue;
                }
                let linear = linear_index(byte, second, third, fourth);
                match four_byte_codepoint(linear) {
                    Some(code) => out.push(char::from_u32(code).unwrap_or('\u{fffd}')),
                    None => out.push('\u{fffd}'),
                }
                index += 4;
                continue;
            }
            if let Some(position) = trail_index(second) {
                let slot = (usize::from(byte - 0x81)) * TRAIL_COUNT + position;
                let code = two_byte_codepoint(slot);
                if code == INVALID {
                    out.push('\u{fffd}');
                } else {
                    out.push(char::from_u32(u32::from(code)).unwrap_or('\u{fffd}'));
                }
                index += 2;
                continue;
            }
            // 首字节合法但尾字节非法：只替换首字节，尾字节留给下一轮处理。
            out.push('\u{fffd}');
            index += 1;
            continue;
        }
        // 孤立的尾字节或 0x7F 之外的非法字节。
        out.push('\u{fffd}');
        index += 1;
    }
    Ok(out)
}

/// 把四字节序列换算成线性索引 0..=1_587_599。
fn linear_index(b0: u8, b1: u8, b2: u8, b3: u8) -> u32 {
    let a = u32::from(b0 - 0x81);
    let c = u32::from(b1 - 0x30);
    let d = u32::from(b2 - 0x81);
    let e = u32::from(b3 - 0x30);
    ((a * 10 + c) * 126 + d) * 10 + e
}

/// 在线性区间表里查码点：区间按起始索引升序，二分查找。
fn four_byte_codepoint(linear: u32) -> Option<u32> {
    let mut low = 0usize;
    let mut high = FOUR_RANGES.len();
    while low < high {
        let middle = low + (high - low) / 2;
        let (start, codepoint, length) = FOUR_RANGES[middle];
        if linear < start {
            high = middle;
        } else if linear >= start + length {
            low = middle + 1;
        } else {
            return Some(codepoint + (linear - start));
        }
    }
    None
}
