//! 字体文件的加载、错误分类与家族名读取。
//!
//! 这一层只认「一个字体文件」，不关心它从哪来——从系统目录里找、还是用户
//! 明确指定的路径，是平台层（`zl-platform::font`）的事。
//!
//! # 错误为什么分三类
//!
//! - [`FontLoadError::NotFound`]：文件都读不到——路径写错了、权限不对；
//! - [`FontLoadError::Unsupported`]：文件读到了，但内核不认识这种格式
//!   （最典型的是 WOFF/WOFF2 压缩字体）；
//! - [`FontLoadError::Invalid`]：文件是字体，但数据损坏或被截断。
//!
//! 「没找到」与「格式不支持」必须能分开：前者是**部署问题**，后者是**内核
//! 能力边界**。CFF 轮廓的 `OTTO` 字体（Noto CJK、思源黑体）现在由
//! [`crate::cff`] 解析，能和 TrueType 一样加载；真正不支持的是 WOFF 等
//! 压缩格式。混成一句话就把真问题掩盖掉了。

use std::path::{Path, PathBuf};

use crate::{FontError, SharedTextEngine, TrueTypeFont};

/// 字体加载失败的原因。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FontLoadError {
    /// 读不到字体文件。
    NotFound {
        /// 字体路径。
        path: PathBuf,
        /// 底层原因。
        message: String,
    },
    /// 认识这种格式，但内核还不支持。
    Unsupported {
        /// 字体路径。
        path: PathBuf,
        /// 底层原因。
        message: String,
    },
    /// 文件是字体，但数据损坏或被截断。
    Invalid {
        /// 字体路径。
        path: PathBuf,
        /// 底层原因。
        message: String,
    },
}

impl std::fmt::Display for FontLoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound { path, message } => write!(f, "无法读取字体文件 {}：{message}", path.display()),
            Self::Unsupported { path, message } => write!(f, "无法加载字体 {}：{message}", path.display()),
            Self::Invalid { path, message } => write!(f, "无法加载字体 {}：{message}", path.display()),
        }
    }
}

impl std::error::Error for FontLoadError {}

impl FontLoadError {
    /// 这个错误是不是「内核还不支持这种格式」。
    pub fn is_unsupported(&self) -> bool {
        matches!(self, FontLoadError::Unsupported { .. })
    }

    /// 这个错误是不是「文件都读不到」。
    pub fn is_not_found(&self) -> bool {
        matches!(self, FontLoadError::NotFound { .. })
    }
}

/// 把 `zl-text` 的字体错误翻译成 [`FontLoadError`]。
fn classify_font_error(path: &Path, error: FontError) -> FontLoadError {
    let message = error.to_string();
    match error {
        FontError::Unsupported(_) => FontLoadError::Unsupported { path: path.to_path_buf(), message },
        FontError::Invalid(_) => FontLoadError::Invalid { path: path.to_path_buf(), message },
    }
}

/// 加载一个字体文件（TTF / OTTO / TTC / OTC 的任意 face），返回带原因的错误。
///
/// 门面按 sfnt 版本自动选轮廓解析器：`0x00010000` / `true` 走 `glyf`，
/// `OTTO` 走 CFF（含 CID-keyed）；两者的公开 API 完全一致。
/// 错误分三类（见 [`FontLoadError`]），调用方可以据此区分「没找到字体」与
/// 「找到了但内核不支持这种格式」。
pub fn load_font_detailed(path: &Path) -> Result<SharedTextEngine, FontLoadError> {
    let bytes = std::fs::read(path).map_err(|e| FontLoadError::NotFound {
        path: path.to_path_buf(),
        message: e.to_string(),
    })?;
    load_font_bytes(path, bytes)
}

/// 从已经在内存里的字体数据加载（`path` 只用于报错）。
///
/// 平台层按家族名扫描目录时已经读过了文件，用这个入口可以**只读一次**。
pub fn load_font_bytes(path: &Path, bytes: Vec<u8>) -> Result<SharedTextEngine, FontLoadError> {
    let faces = TrueTypeFont::face_count(&bytes).map_err(|e| classify_font_error(path, e))?;
    let mut first_error: Option<FontError> = None;
    for index in 0..faces {
        match TrueTypeFont::from_face(bytes.clone().into(), index) {
            Ok(font) => return Ok(std::sync::Arc::new(font) as SharedTextEngine),
            Err(e) => {
                first_error.get_or_insert(e);
            }
        }
    }
    // TTC/OTC 里每个 face 都加载失败：给出第一个原因
    Err(match first_error {
        Some(e) => classify_font_error(path, e),
        None => FontLoadError::Invalid {
            path: path.to_path_buf(),
            message: "文件里没有任何 face".to_string(),
        },
    })
}

/// 读出一个字体文件里的**家族名**。
///
/// 读 `name` 表的 nameID 1（Font Family）与 16（Typographic Family）。
/// 读不到就返回空列表，**不报错**——家族名只是「按家族名回退」这条策略
/// 用的线索，读不到只是说明这条线索不可用。
///
/// TTC / OTC 集合会把**每个 face** 的家族名都收进来。
pub fn family_names(bytes: &[u8]) -> Vec<String> {
    let Ok(faces) = crate::Sfnt::face_count(bytes) else {
        return Vec::new();
    };
    // 不是集合文件时 face_count 是 1；是集合文件时逐个 face 读。
    let shared: std::sync::Arc<[u8]> = bytes.to_vec().into();
    let mut out: Vec<String> = Vec::new();
    for index in 0..faces.max(1) {
        let Ok(sfnt) = crate::Sfnt::parse(shared.clone(), index) else {
            continue;
        };
        let Some(table) = sfnt.table(b"name") else {
            continue;
        };
        out.extend(parse_name_table(table));
    }
    out.sort();
    out.dedup();
    out
}

/// 解析 `name` 表，取出家族名。
fn parse_name_table(table: &[u8]) -> Vec<String> {
    // 表头：format(u16) count(u16) stringOffset(u16)。
    if table.len() < 6 {
        return Vec::new();
    }
    let count = usize::from(u16::from_be_bytes([table[2], table[3]]));
    let storage = usize::from(u16::from_be_bytes([table[4], table[5]]));
    let mut out: Vec<String> = Vec::new();
    for index in 0..count {
        let base = 6 + index * 12;
        if base + 12 > table.len() {
            break;
        }
        let platform = u16::from_be_bytes([table[base], table[base + 1]]);
        let name_id = u16::from_be_bytes([table[base + 6], table[base + 7]]);
        // 只要家族名（1）与排版家族名（16）。
        if name_id != 1 && name_id != 16 {
            continue;
        }
        let length = usize::from(u16::from_be_bytes([table[base + 8], table[base + 9]]));
        let offset = usize::from(u16::from_be_bytes([table[base + 10], table[base + 11]]));
        let start = storage + offset;
        if start + length > table.len() {
            continue;
        }
        let raw = &table[start..start + length];
        // 平台 0（Unicode）与 3（Windows）用 UTF-16BE，平台 1（Macintosh）
        // 用 MacRoman——后者按 Latin-1 近似即可（家族名里都是 ASCII 字符）。
        let text = match platform {
            0 | 3 => decode_utf16_be(raw),
            _ => String::from_utf8_lossy(raw).into_owned(),
        };
        let text = text.trim().to_string();
        // 家族名里不该有控制字符（有的话说明这条记录本身是坏的）。
        if text.is_empty() || text.chars().any(|ch| ch.is_control()) {
            continue;
        }
        out.push(text);
    }
    out
}

/// 把 UTF-16BE 解码成字符串（长度奇数时丢掉最后一个字节）。
fn decode_utf16_be(bytes: &[u8]) -> String {
    let mut units: Vec<u16> = Vec::with_capacity(bytes.len() / 2);
    let mut index = 0;
    while index + 1 < bytes.len() {
        units.push(u16::from_be_bytes([bytes[index], bytes[index + 1]]));
        index += 2;
    }
    String::from_utf16_lossy(&units)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 造一个最小的 `name` 表：一条记录，nameID 1，UTF-16BE。
    fn name_table(platform: u16, name_id: u16, text: &str) -> Vec<u8> {
        let units: Vec<u16> = text.encode_utf16().collect();
        let mut string_bytes: Vec<u8> = Vec::new();
        for unit in units {
            string_bytes.extend_from_slice(&unit.to_be_bytes());
        }
        let storage = 6u16 + 12u16;
        let mut table: Vec<u8> = Vec::new();
        table.extend_from_slice(&0u16.to_be_bytes()); // format
        table.extend_from_slice(&1u16.to_be_bytes()); // count
        table.extend_from_slice(&storage.to_be_bytes()); // stringOffset
        table.extend_from_slice(&platform.to_be_bytes());
        table.extend_from_slice(&1u16.to_be_bytes()); // encodingID
        table.extend_from_slice(&0x0409u16.to_be_bytes()); // languageID
        table.extend_from_slice(&name_id.to_be_bytes());
        table.extend_from_slice(&(string_bytes.len() as u16).to_be_bytes());
        table.extend_from_slice(&0u16.to_be_bytes()); // offset
        table.extend_from_slice(&string_bytes);
        table
    }

    #[test]
    fn name_表能解出家族名() {
        let table = name_table(3, 1, "Noto Sans CJK SC");
        assert_eq!(parse_name_table(&table), vec!["Noto Sans CJK SC".to_string()]);
    }

    #[test]
    fn name_表只取家族名与排版家族名() {
        let table = name_table(3, 4, "Noto Sans CJK SC Regular");
        assert!(parse_name_table(&table).is_empty(), "nameID 4 不是家族名");
    }

    #[test]
    fn utf16be_解码容错() {
        assert_eq!(decode_utf16_be(&[0x4E, 0x2D]), "中");
        // 长度奇数：丢掉最后一个字节，不 panic。
        assert_eq!(decode_utf16_be(&[0x4E, 0x2D, 0x00]), "中");
    }

    #[test]
    fn 家族名对坏数据返回空列表() {
        assert!(family_names(b"this is not a font at all").is_empty());
        assert!(family_names(&[]).is_empty());
    }
}
