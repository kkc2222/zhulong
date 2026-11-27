#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! 字符集解码。
//!
//! v1 支持 UTF-8、UTF-16（带 BOM 与不带 BOM）、windows-1252。
//!
//! - **UTF-8 容错**：非法字节序列替换成 U+FFFD，而不是报错——
//!   真实网页里偶尔会有坏字节，直接失败会让整个页面打不开。
//! - **UTF-16**：带 BOM 时按 BOM 决定字节序，不带 BOM 时按 UTF-16LE 处理
//!   （与 WHATWG 一致）；奇数长度时最后一个字节替换成 U+FFFD。
//! - **windows-1252**：0x80..=0x9F 走 WHATWG 的映射表，其余按 Latin-1。
//!
//! **不支持** GB18030 / GBK / Big5 / Shift_JIS 等东亚编码：这些编码的表很大，
//! 且没有一个「够用」的子集口径，v1 先不引入；中文页面绝大多数会声明 UTF-8。

/// 一个字符集。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Charset {
    /// UTF-8。
    Utf8,
    /// UTF-16（按 BOM 决定字节序，没有 BOM 时按小端）。
    Utf16,
    /// UTF-16 小端。
    Utf16Le,
    /// UTF-16 大端。
    Utf16Be,
    /// windows-1252（西欧）。
    Windows1252,
    /// 认识但不支持的字符集。
    Unsupported(String),
}

impl Charset {
    /// 这个字符集是不是受支持的。
    pub fn is_supported(&self) -> bool {
        !matches!(self, Charset::Unsupported(_))
    }
}

/// 按名字解析字符集；名字大小写不敏感。
pub fn parse_charset(name: &str) -> Charset {
    let name = name.trim().to_ascii_lowercase();
    match name.as_str() {
        "utf-8" | "utf8" | "unicode-1-1-utf-8" => Charset::Utf8,
        "utf-16" | "utf16" | "unicode" => Charset::Utf16,
        "utf-16le" | "utf16le" => Charset::Utf16Le,
        "utf-16be" | "utf16be" => Charset::Utf16Be,
        "windows-1252" | "cp1252" | "iso-8859-1" | "latin1" | "latin-1" => Charset::Windows1252,
        _ => Charset::Unsupported(name),
    }
}

/// 用指定字符集解码字节。
pub fn decode(bytes: &[u8], charset: &Charset) -> String {
    match charset {
        Charset::Utf8 => String::from_utf8_lossy(bytes).into_owned(),
        Charset::Utf16 => {
            if bytes.starts_with(&[0xff, 0xfe]) {
                decode_utf16(&bytes[2..], true)
            } else if bytes.starts_with(&[0xfe, 0xff]) {
                decode_utf16(&bytes[2..], false)
            } else {
                decode_utf16(bytes, true)
            }
        }
        Charset::Utf16Le => decode_utf16(bytes, true),
        Charset::Utf16Be => decode_utf16(bytes, false),
        Charset::Windows1252 => decode_windows1252(bytes),
        Charset::Unsupported(_) => String::from_utf8_lossy(bytes).into_owned(),
    }
}

/// 按 `Content-Type` 里的 `charset` 参数解码；没有参数时按 UTF-8。
pub fn decode_content_type(content_type: &str, bytes: &[u8]) -> String {
    let charset = crate::mime::MimeType::parse(content_type)
        .and_then(|mime| mime.param("charset").map(parse_charset))
        .unwrap_or(Charset::Utf8);
    decode(bytes, &charset)
}

/// UTF-16 解码。
fn decode_utf16(bytes: &[u8], little_endian: bool) -> String {
    let mut units: Vec<u16> = Vec::with_capacity(bytes.len() / 2);
    let mut index = 0usize;
    while index + 1 < bytes.len() {
        let unit = if little_endian {
            u16::from_le_bytes([bytes[index], bytes[index + 1]])
        } else {
            u16::from_be_bytes([bytes[index], bytes[index + 1]])
        };
        units.push(unit);
        index += 2;
    }
    let dangling = index < bytes.len();

    let mut out = String::with_capacity(units.len());
    let mut index = 0usize;
    while index < units.len() {
        let unit = units[index];
        if (0xd800..0xdc00).contains(&unit) {
            // 高位代理：后面必须跟一个低位代理才构成一个码点。
            if let Some(&low) = units.get(index + 1) {
                if (0xdc00..0xe000).contains(&low) {
                    let code = 0x10000
                        + ((u32::from(unit) - 0xd800) << 10)
                        + (u32::from(low) - 0xdc00);
                    out.push(char::from_u32(code).unwrap_or('\u{fffd}'));
                    index += 2;
                    continue;
                }
            }
            out.push('\u{fffd}');
            index += 1;
            continue;
        }
        if (0xdc00..0xe000).contains(&unit) {
            // 落单的低位代理。
            out.push('\u{fffd}');
            index += 1;
            continue;
        }
        out.push(char::from_u32(u32::from(unit)).unwrap_or('\u{fffd}'));
        index += 1;
    }
    if dangling {
        out.push('\u{fffd}');
    }
    out
}

/// windows-1252 解码：0x80..=0x9F 用 WHATWG 的映射表，其余按 Latin-1。
fn decode_windows1252(bytes: &[u8]) -> String {
    const HIGH: [u16; 32] = [
        0x20ac, 0x0081, 0x201a, 0x0192, 0x201e, 0x2026, 0x2020, 0x2021, 0x02c6, 0x2030, 0x0160, 0x2039,
        0x0152, 0x008d, 0x017d, 0x008f, 0x0090, 0x2018, 0x2019, 0x201c, 0x201d, 0x2022, 0x2013, 0x2014,
        0x02dc, 0x2122, 0x0161, 0x203a, 0x0153, 0x009d, 0x017e, 0x0178,
    ];
    let mut out = String::with_capacity(bytes.len());
    for &byte in bytes {
        let code = if (0x80..=0x9f).contains(&byte) { HIGH[usize::from(byte - 0x80)] } else { u16::from(byte) };
        out.push(char::from_u32(u32::from(code)).unwrap_or('\u{fffd}'));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_charset_names() {
        assert_eq!(parse_charset("UTF-8"), Charset::Utf8);
        assert_eq!(parse_charset("utf-8"), Charset::Utf8);
        assert_eq!(parse_charset("UTF-16"), Charset::Utf16);
        assert_eq!(parse_charset("windows-1252"), Charset::Windows1252);
        assert!(matches!(parse_charset("gb18030"), Charset::Unsupported(_)));
    }

    #[test]
    fn decodes_utf8() {
        assert_eq!(decode("烛龙".as_bytes(), &Charset::Utf8), "烛龙");
    }

    #[test]
    fn utf8_is_lossy() {
        // 0xFF 不是合法的 UTF-8 起始字节，应当被替换成 U+FFFD 而不是报错。
        let text = decode(&[0x61, 0xff, 0x62], &Charset::Utf8);
        assert_eq!(text, "a\u{fffd}b");
    }

    #[test]
    fn decodes_utf16_with_bom() {
        let mut bytes = vec![0xff, 0xfe];
        bytes.extend_from_slice(&[0x41, 0x00, 0x42, 0x00]);
        assert_eq!(decode(&bytes, &Charset::Utf16), "AB");
    }

    #[test]
    fn decodes_utf16_big_endian_with_bom() {
        let mut bytes = vec![0xfe, 0xff];
        bytes.extend_from_slice(&[0x00, 0x41, 0x00, 0x42]);
        assert_eq!(decode(&bytes, &Charset::Utf16), "AB");
    }

    #[test]
    fn decodes_utf16_without_bom_as_little_endian() {
        assert_eq!(decode(&[0x41, 0x00, 0x42, 0x00], &Charset::Utf16), "AB");
    }

    #[test]
    fn utf16_keeps_surrogate_pairs() {
        // U+1F600 是代理对 D83D DE00。
        let bytes = [0x3d, 0xd8, 0x00, 0xde];
        assert_eq!(decode(&bytes, &Charset::Utf16Le), "\u{1f600}");
    }

    #[test]
    fn utf16_replaces_dangling_surrogate() {
        let bytes = [0x3d, 0xd8, 0x00];
        assert_eq!(decode(&bytes, &Charset::Utf16Le), "\u{fffd}\u{fffd}");
    }

    #[test]
    fn decodes_windows1252() {
        assert_eq!(decode(&[0x80], &Charset::Windows1252), "€");
        assert_eq!(decode(&[0xe9], &Charset::Windows1252), "é");
        assert_eq!(decode(b"abc", &Charset::Windows1252), "abc");
    }

    #[test]
    fn decodes_by_content_type() {
        assert_eq!(decode_content_type("text/html; charset=utf-8", "烛龙".as_bytes()), "烛龙");
        assert_eq!(decode_content_type("text/html", "烛龙".as_bytes()), "烛龙");
        assert_eq!(decode_content_type("text/html; charset=windows-1252", &[0x80]), "€");
    }
}
