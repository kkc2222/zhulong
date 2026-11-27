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
//! # 预留位
//!
//! **GB18030 与 GBK 已经进入字符集枚举，但解码表尚未实现**（计划在 M3 的
//! P05 落地）。之所以先占位而不是等 P05 再加，是为了避免把「支持哪些
//! 字符集」写死成 ASCII 系：国产操作系统的网页与本地文件大量使用
//! GB18030/GBK，枚举里没有这两个名字的话，调用方只能把
//! 「gb2312」「cp936」之类的别名当成完全未知的编码丢掉。
//!
//! 占位期间的行为是：
//!
//! - [`decode_checked`] 明确返回 [`CharsetError::Unsupported`]，
//!   调用方能区分「这个字符集内核不支持」与「解码过程失败」；
//! - [`decode`] 宽容地退回 UTF-8 容错解码，至少不会把页面整个丢掉；
//! - [`Charset::is_supported`] 为 `false`，[`Charset::is_reserved`] 为 `true`，
//!   [`Charset::is_recognized`] 为 `true`——名字认得出来，表还没有。
//!
//! Big5、Shift_JIS 等其它东亚编码暂时仍归入「认识但不支持」一类。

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
    /// GB18030（**预留位**：解码表计划在 M3 的 P05 实现）。
    Gb18030,
    /// GBK / GB2312（**预留位**：解码表计划在 M3 的 P05 实现）。
    Gbk,
    /// 认识但不支持的字符集。
    Unsupported(String),
}

impl Charset {
    /// 字符集的规范名字。
    pub fn name(&self) -> &str {
        match self {
            Charset::Utf8 => "utf-8",
            Charset::Utf16 => "utf-16",
            Charset::Utf16Le => "utf-16le",
            Charset::Utf16Be => "utf-16be",
            Charset::Windows1252 => "windows-1252",
            Charset::Gb18030 => "gb18030",
            Charset::Gbk => "gbk",
            Charset::Unsupported(name) => name,
        }
    }

    /// 解码表是不是已经实现了。
    ///
    /// GB18030 与 GBK 是预留位，当前仍然返回 `false`。
    pub fn is_supported(&self) -> bool {
        !matches!(self, Charset::Gb18030 | Charset::Gbk | Charset::Unsupported(_))
    }

    /// 这个字符集是不是「名字认得出来、但解码表还没做」的预留位。
    pub fn is_reserved(&self) -> bool {
        matches!(self, Charset::Gb18030 | Charset::Gbk)
    }

    /// 内核是不是认识这个字符集的名字。
    ///
    /// 「认识」不等于「能解码」：GB18030 与 GBK 是认识的，
    /// [`Charset::Unsupported`] 里那些才是完全陌生的名字。
    pub fn is_recognized(&self) -> bool {
        !matches!(self, Charset::Unsupported(_))
    }
}

/// 字符集解码失败。
///
/// 目前只有一种情况：**这个字符集内核还没有解码表**。
/// 把它单独做成错误类型（而不是笼统的 `String`），是为了让调用方
/// 能把「不支持」和「解码失败」区分开——两者的处置方式完全不同。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CharsetError {
    /// 字符集认识，但内核还没有实现它的解码表。
    Unsupported {
        /// 字符集名字。
        charset: String,
        /// 说明。
        message: String,
    },
}

impl std::fmt::Display for CharsetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported { charset, message } => write!(f, "暂不支持的字符集：{charset}（{message}）"),
        }
    }
}

impl std::error::Error for CharsetError {}

/// 按名字解析字符集；名字大小写不敏感。
pub fn parse_charset(name: &str) -> Charset {
    let name = name.trim().to_ascii_lowercase();
    match name.as_str() {
        "utf-8" | "utf8" | "unicode-1-1-utf-8" => Charset::Utf8,
        "utf-16" | "utf16" | "unicode" => Charset::Utf16,
        "utf-16le" | "utf16le" => Charset::Utf16Le,
        "utf-16be" | "utf16be" => Charset::Utf16Be,
        "windows-1252" | "cp1252" | "iso-8859-1" | "latin1" | "latin-1" => Charset::Windows1252,
        // GB 系：名字认得出来，但解码表还没做（预留位，见模块文档）。
        "gb18030" => Charset::Gb18030,
        "gbk" | "gb2312" | "x-gbk" | "cp936" | "ms936" => Charset::Gbk,
        _ => Charset::Unsupported(name),
    }
}

/// 用指定字符集解码字节；字符集暂时没有解码表时返回 [`CharsetError::Unsupported`]。
///
/// 这是「严格」入口：调用方能明确知道「这个字符集内核不支持」，
/// 而不是拿到一段被悄悄改过编码的文本。
pub fn decode_checked(bytes: &[u8], charset: &Charset) -> Result<String, CharsetError> {
    match charset {
        Charset::Utf8 => Ok(String::from_utf8_lossy(bytes).into_owned()),
        Charset::Utf16 => {
            if bytes.starts_with(&[0xff, 0xfe]) {
                Ok(decode_utf16(&bytes[2..], true))
            } else if bytes.starts_with(&[0xfe, 0xff]) {
                Ok(decode_utf16(&bytes[2..], false))
            } else {
                Ok(decode_utf16(bytes, true))
            }
        }
        Charset::Utf16Le => Ok(decode_utf16(bytes, true)),
        Charset::Utf16Be => Ok(decode_utf16(bytes, false)),
        Charset::Windows1252 => Ok(decode_windows1252(bytes)),
        Charset::Gb18030 | Charset::Gbk => Err(CharsetError::Unsupported {
            charset: charset.name().to_string(),
            message: "内核还没有实现该字符集的解码表（计划在 M3 的 P05 落地）".to_string(),
        }),
        Charset::Unsupported(name) => Err(CharsetError::Unsupported {
            charset: name.clone(),
            message: "未知的字符集名称".to_string(),
        }),
    }
}

/// 用指定字符集解码字节；字符集暂时没有解码表时退回 UTF-8 容错解码。
///
/// 这是「宽容」入口：宁可给出一段编码不完美的文本，也不要让整个页面打不开。
pub fn decode(bytes: &[u8], charset: &Charset) -> String {
    decode_checked(bytes, charset).unwrap_or_else(|_| String::from_utf8_lossy(bytes).into_owned())
}

/// 从 `Content-Type` 里取出字符集；没有 `charset` 参数时按 UTF-8。
pub fn content_type_charset(content_type: &str) -> Charset {
    crate::mime::MimeType::parse(content_type)
        .and_then(|mime| mime.param("charset").map(parse_charset))
        .unwrap_or(Charset::Utf8)
}

/// 按 `Content-Type` 里的 `charset` 参数解码；没有参数时按 UTF-8。
pub fn decode_content_type(content_type: &str, bytes: &[u8]) -> String {
    decode(bytes, &content_type_charset(content_type))
}

/// 按 `Content-Type` 里的 `charset` 参数解码；字符集暂时没有解码表时返回错误。
pub fn decode_content_type_checked(content_type: &str, bytes: &[u8]) -> Result<String, CharsetError> {
    decode_checked(bytes, &content_type_charset(content_type))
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
        assert!(matches!(parse_charset("big5"), Charset::Unsupported(_)));
    }

    #[test]
    fn recognises_gb_charset_names() {
        // GB 系是预留位：名字认得出来，但解码表还没做。
        assert_eq!(parse_charset("gb18030"), Charset::Gb18030);
        assert_eq!(parse_charset("GB18030"), Charset::Gb18030);
        assert_eq!(parse_charset("gbk"), Charset::Gbk);
        assert_eq!(parse_charset("gb2312"), Charset::Gbk);
        assert_eq!(parse_charset("cp936"), Charset::Gbk);
        for charset in [Charset::Gb18030, Charset::Gbk] {
            assert!(charset.is_recognized(), "{:?} 应当被认识", charset);
            assert!(charset.is_reserved(), "{:?} 应当是预留位", charset);
            assert!(!charset.is_supported(), "{:?} 暂时还不能解码", charset);
        }
    }

    #[test]
    fn unknown_charset_is_neither_recognized_nor_supported() {
        let charset = parse_charset("shift_jis");
        assert!(!charset.is_recognized());
        assert!(!charset.is_supported());
        assert!(!charset.is_reserved());
        assert_eq!(charset.name(), "shift_jis");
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

    #[test]
    fn content_type_charset_defaults_to_utf8() {
        assert_eq!(content_type_charset("text/html"), Charset::Utf8);
        assert_eq!(content_type_charset("text/html; charset=GBK"), Charset::Gbk);
    }

    #[test]
    fn checked_decode_reports_unsupported_charset() {
        let error = decode_checked(b"abc", &Charset::Gb18030).unwrap_err();
        assert_eq!(error, CharsetError::Unsupported {
            charset: "gb18030".to_string(),
            message: "内核还没有实现该字符集的解码表（计划在 M3 的 P05 落地）".to_string(),
        });
        let text = error.to_string();
        assert!(text.contains("暂不支持"), "{text}");
        assert!(text.contains("gb18030"), "{text}");
    }

    #[test]
    fn checked_decode_reports_unknown_charset() {
        let error = decode_checked(b"abc", &Charset::Unsupported("shift_jis".to_string())).unwrap_err();
        match error {
            CharsetError::Unsupported { charset, .. } => assert_eq!(charset, "shift_jis"),
        }
    }

    #[test]
    fn checked_decode_succeeds_for_supported_charsets() {
        assert_eq!(decode_checked("烛龙".as_bytes(), &Charset::Utf8).unwrap(), "烛龙");
        assert_eq!(decode_checked(&[0x80], &Charset::Windows1252).unwrap(), "€");
    }

    #[test]
    fn lenient_decode_falls_back_to_utf8_for_reserved_charsets() {
        // 宽容入口不报错：GBK 的字节被当作 UTF-8 容错解码。
        let text = decode(&[0x61, 0xff, 0x62], &Charset::Gbk);
        assert_eq!(text, "a\u{fffd}b");
    }

    #[test]
    fn checked_decode_by_content_type_reports_unsupported() {
        let error = decode_content_type_checked("text/html; charset=gb2312", b"abc").unwrap_err();
        assert!(error.to_string().contains("gbk"), "{error}");
    }
}
