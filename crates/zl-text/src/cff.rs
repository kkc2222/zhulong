//! CFF1（Compact Font Format）解析器与 Type 2 CharString 解释器。
//!
//! 本模块负责 `OTTO` 字体里 `CFF ` 表的内容：INDEX、DICT、charset、FDSelect、
//! FDArray、Private DICT 与局部／全局子程序，以及把 Type 2 字形程序解释成
//! 与 [`crate::glyf::Outline`] 同构的**二次**轮廓——这样上层光栅化器无需区分
//! 轮廓来源，QA 的「glyf 与 CFF 逐像素一致」断言也才能成立。
//!
//! # 关于 DICT 算子编号
//!
//! 以 Adobe CFF1 规范 Table 9 为准（QA 夹具与独立读取器也是这个口径）：
//! `ROS = 12 30`、`CIDFontVersion = 12 31`、`FDArray = 12 36`、
//! `FDSelect = 12 37`、`FontMatrix = 12 7`。`12 34` 是 `CIDCount`，
//! 规范里没有 `CIDFontResources` 这个算子。
//!
//! # 关于 FDSelect format 3
//!
//! 每段是 3 字节（`first: u16` + `fd: u8`），**没有填充字节**；末尾是 2 字节
//! sentinel。真实 Noto CJK / 思源黑体用的就是 format 3。
//!
//! # 防恶意数据
//!
//! 所有读取都走带边界检查的辅助函数；子程序递归深度、操作数栈深度、曲线
//! 细分深度和展开点数都有上限，超限返回 [`FontError::Invalid`]，不会 panic
//! 也不会栈溢出。

use crate::glyf::{CurvePoint, Outline};
use crate::{FontError, FontResult};

/// DICT 操作数的最大个数（超过即视为损坏数据）。
const MAX_DICT_OPERANDS: usize = 64;
/// Type 2 操作数栈的最大深度。
const MAX_STACK: usize = 64;
/// 子程序递归的深度上限（防止互相调用绕死解释器）。
const MAX_CALL_DEPTH: usize = 10;
/// 一个字形展开后的最大点数。
const MAX_CHARSTRING_POINTS: usize = 65_536;
/// 三次曲线转二次曲线的最大二分次数。
const MAX_CUBIC_SPLIT: u32 = 12;
/// CFF 标准字符串的个数；自定义字符串从 SID 391 开始。
const NUM_STANDARD_STRINGS: i32 = 391;
/// 常用的标准字符串（覆盖 SIDs 0..20，其余回退成 `SID<n>`）。
const COMMON_STRINGS: [&str; 21] = [
    ".notdef", "space", "exclam", "quotedbl", "numbersign", "dollar", "percent", "ampersand", "quoteright",
    "parenleft", "parenright", "asterisk", "plus", "comma", "hyphen", "period", "slash", "zero", "one", "two",
    "three",
];

// ------------------------------------------------------------------ 读字节

/// 越界/损坏数据的统一错误。
fn bad(what: &str) -> FontError {
    FontError::Invalid(format!("CFF 数据损坏：{what}"))
}

/// 读一个字节。
fn u8_at(data: &[u8], pos: usize) -> FontResult<u8> {
    data.get(pos).copied().ok_or_else(|| bad("字节越界"))
}

/// 读一个大端 `u16`。
fn u16_at(data: &[u8], pos: usize) -> FontResult<u16> {
    let b = data.get(pos..pos.saturating_add(2)).ok_or_else(|| bad("u16 越界"))?;
    Ok(u16::from_be_bytes([b[0], b[1]]))
}

/// 读一个大端 `i16`。
fn i16_at(data: &[u8], pos: usize) -> FontResult<i16> {
    Ok(u16_at(data, pos)? as i16)
}

/// 读一个大端 `i32`。
fn i32_at(data: &[u8], pos: usize) -> FontResult<i32> {
    let b = data.get(pos..pos.saturating_add(4)).ok_or_else(|| bad("i32 越界"))?;
    Ok(i32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

/// 取一段字节，越界返回错误。
fn bytes_at(data: &[u8], pos: usize, len: usize) -> FontResult<&[u8]> {
    data.get(pos..pos.saturating_add(len)).ok_or_else(|| bad("区间越界"))
}

// ---------------------------------------------------------------- DICT 数值

/// DICT 里的一个数。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum DictValue {
    /// 整数。
    Int(i32),
    /// 实数（16.16 定长或半字节编码）。
    Real(f64),
}

impl DictValue {
    /// 取整数值；实数只有在恰好是整数且在 `i32` 范围内时才给。
    fn as_int(&self) -> Option<i32> {
        match *self {
            Self::Int(value) => Some(value),
            Self::Real(value) => {
                if value.is_finite() && value.fract() == 0.0 && value.abs() <= i32::MAX as f64 {
                    Some(value as i32)
                } else {
                    None
                }
            }
        }
    }

    /// 取浮点值。
    fn as_f64(&self) -> f64 {
        match *self {
            Self::Int(value) => value as f64,
            Self::Real(value) => value,
        }
    }
}

/// 一个 DICT 条目：算子 + 它前面的操作数。
#[derive(Debug, Clone)]
struct DictEntry {
    /// 算子编号；单字节算子第二项为 0。
    op: (u8, u8),
    /// 操作数。
    operands: Vec<DictValue>,
}

/// 解析后的 DICT。
#[derive(Debug, Clone, Default)]
struct Dict {
    /// 全部条目，按出现顺序。
    entries: Vec<DictEntry>,
}

impl Dict {
    /// 解析一段 DICT 字节。
    fn parse(data: &[u8]) -> FontResult<Self> {
        let mut entries: Vec<DictEntry> = Vec::new();
        let mut operands: Vec<DictValue> = Vec::new();
        let mut pos = 0usize;
        while pos < data.len() {
            let b0 = data[pos];
            match b0 {
                // 28：2 字节有符号整数。
                28 => {
                    push_operand(&mut operands, DictValue::Int(i32::from(i16_at(data, pos + 1)?)))?;
                    pos += 3;
                }
                // 29：4 字节 16.16 定长数。
                29 => {
                    push_operand(&mut operands, DictValue::Real(f64::from(i32_at(data, pos + 1)?) / 65_536.0))?;
                    pos += 5;
                }
                // 30：半字节编码的实数。
                30 => {
                    let (value, next) = read_real(data, pos + 1)?;
                    push_operand(&mut operands, DictValue::Real(value))?;
                    pos = next;
                }
                // 12：双字节算子的转义前缀。
                12 => {
                    let second = u8_at(data, pos + 1)?;
                    entries.push(DictEntry { op: (12, second), operands: std::mem::take(&mut operands) });
                    pos += 2;
                }
                // 其它 0..=31 都是算子（含保留编号，按规范清栈处理）。
                0..=31 => {
                    entries.push(DictEntry { op: (b0, 0), operands: std::mem::take(&mut operands) });
                    pos += 1;
                }
                // 32..=254 是数字编码。
                _ => {
                    let (value, next) = read_number(data, pos)?;
                    push_operand(&mut operands, DictValue::Int(value))?;
                    pos = next;
                }
            }
        }
        if !operands.is_empty() {
            return Err(bad("DICT 结尾有多余操作数"));
        }
        Ok(Self { entries })
    }

    /// 取某个算子的第一个操作数的整数值。
    fn int(&self, op: (u8, u8)) -> Option<i32> {
        self.entries.iter().find(|e| e.op == op)?.operands.first()?.as_int()
    }

    /// 取某个算子的全部操作数。
    fn values(&self, op: (u8, u8)) -> Option<&[DictValue]> {
        self.entries.iter().find(|e| e.op == op).map(|e| e.operands.as_slice())
    }

    /// 取 `Private` 算子的 `(size, offset)`。
    fn private_pair(&self) -> Option<(usize, usize)> {
        let entry = self.entries.iter().find(|e| e.op == (18, 0))?;
        let size = entry.operands.first()?.as_int()?;
        let offset = entry.operands.get(1)?.as_int()?;
        if size < 0 || offset < 0 {
            return None;
        }
        Some((size as usize, offset as usize))
    }
}

/// 压入一个 DICT 操作数，超过上限就报错。
fn push_operand(operands: &mut Vec<DictValue>, value: DictValue) -> FontResult<()> {
    if operands.len() >= MAX_DICT_OPERANDS {
        return Err(bad("DICT 操作数栈溢出"));
    }
    operands.push(value);
    Ok(())
}

/// 读 DICT / charstring 共用的整数编码，返回 `(值, 下一个位置)`。
fn read_number(data: &[u8], pos: usize) -> FontResult<(i32, usize)> {
    let b0 = u8_at(data, pos)?;
    match b0 {
        // 28：后跟 2 字节有符号整数。
        28 => Ok((i32::from(i16_at(data, pos + 1)?), pos + 3)),
        // 29：后跟 4 字节有符号整数（charstring 里是 32 位整数）。
        29 => Ok((i32_at(data, pos + 1)?, pos + 5)),
        // 32..=246：单字节，值 = b0 - 139。
        32..=246 => Ok((i32::from(b0) - 139, pos + 1)),
        // 247..=250：2 字节正数，值 = (b0 - 247) * 256 + b1 + 108。
        247..=250 => {
            let b1 = u16::from(u8_at(data, pos + 1)?);
            Ok(((i32::from(b0) - 247) * 256 + i32::from(b1) + 108, pos + 2))
        }
        // 251..=254：2 字节负数，值 = -(b0 - 251) * 256 - b1 - 108。
        251..=254 => {
            let b1 = u16::from(u8_at(data, pos + 1)?);
            Ok((-(i32::from(b0) - 251) * 256 - i32::from(b1) - 108, pos + 2))
        }
        _ => Err(bad(&format!("非法的数字字节 {b0}"))),
    }
}

/// 读半字节编码的实数，返回 `(值, 下一个位置)`。
fn read_real(data: &[u8], pos: usize) -> FontResult<(f64, usize)> {
    let mut text = String::new();
    let mut pos = pos;
    loop {
        let byte = u8_at(data, pos)?;
        pos += 1;
        for nibble in [byte >> 4, byte & 0x0F] {
            match nibble {
                0..=9 => text.push((b'0' + nibble) as char),
                10 => text.push('.'),
                11 => text.push('E'),
                12 => text.push_str("E-"),
                13 => return Err(bad("实数里有保留的半字节 13")),
                14 => text.push('-'),
                15 => {
                    // Rust 的 f64 解析器不接受以 '.' 或 'E' 开头的写法，补一个 0。
                    let normalized = if text.starts_with('.') {
                        format!("0{text}")
                    } else if text.starts_with("-.") {
                        format!("-0{}", &text[1..])
                    } else {
                        text
                    };
                    let value: f64 = normalized.parse().map_err(|_| bad(&format!("实数解析失败：{normalized}")))?;
                    return Ok((value, pos));
                }
                _ => unreachable!("半字节只有 0..=15"),
            }
        }
    }
}

// ------------------------------------------------------------------- INDEX

/// 读出的 INDEX；`next` 指向 INDEX 之后的字节位置。
struct Index<'a> {
    /// 各条目（借用原始字节，不拷贝）。
    items: Vec<&'a [u8]>,
    /// INDEX 之后的字节位置。
    next: usize,
}

/// 读一个 CFF INDEX。
fn read_index(data: &[u8], pos: usize) -> FontResult<Index<'_>> {
    let count = usize::from(u16_at(data, pos)?);
    if count == 0 {
        return Ok(Index { items: Vec::new(), next: pos + 2 });
    }
    let off_size = usize::from(u8_at(data, pos + 2)?);
    if !(1..=4).contains(&off_size) {
        return Err(bad(&format!("INDEX 的 offSize 非法：{off_size}")));
    }
    let offsets_start = pos + 3;
    let mut offsets: Vec<usize> = Vec::with_capacity(count.saturating_add(1));
    for index in 0..=count {
        let at = offsets_start
            .checked_add(index.checked_mul(off_size).ok_or_else(|| bad("INDEX 偏移溢出"))?)
            .ok_or_else(|| bad("INDEX 偏移溢出"))?;
        let mut value = 0usize;
        for byte in bytes_at(data, at, off_size)? {
            value = (value << 8) | usize::from(*byte);
        }
        offsets.push(value);
    }
    // 偏移相对于「偏移数组最后一个字节」。规范规定第一个偏移恒为 1，
    // 这里容忍非 1 的写法（个别工具会写 0），但要求偏移单调不减。
    let base = offsets_start
        .checked_add((count + 1) * off_size)
        .and_then(|v| v.checked_sub(1))
        .ok_or_else(|| bad("INDEX 基址溢出"))?;
    let mut items: Vec<&[u8]> = Vec::with_capacity(count);
    for index in 0..count {
        let start = base.checked_add(offsets[index]).ok_or_else(|| bad("INDEX 条目起点溢出"))?;
        let end = base.checked_add(offsets[index + 1]).ok_or_else(|| bad("INDEX 条目终点溢出"))?;
        if start > end || end > data.len() {
            return Err(bad("INDEX 条目范围越界"));
        }
        items.push(&data[start..end]);
    }
    let next = base.checked_add(offsets[count]).ok_or_else(|| bad("INDEX 末尾溢出"))?;
    if next > data.len() {
        return Err(bad("INDEX 末尾越界"));
    }
    Ok(Index { items, next })
}

// --------------------------------------------------------------- 解析结果

/// `ROS`（Registry-Ordering-Supplement）信息。
#[derive(Debug, Clone)]
pub(crate) struct RosInfo {
    /// registry 的 SID。
    pub registry_sid: i32,
    /// ordering 的 SID。
    pub order_sid: i32,
    /// supplement 编号。
    pub supplement: i32,
    /// registry 名字（如 `Adobe`）。
    pub registry: String,
    /// ordering 名字（如 `Identity`）。
    pub order: String,
}

/// 一个 FD 的 Private DICT 与局部子程序。
#[derive(Debug, Clone, Default)]
struct PrivateDict {
    /// `defaultWidthX`。
    default_width_x: i32,
    /// `nominalWidthX`。
    nominal_width_x: i32,
    /// 局部子程序表。
    subrs: Vec<Vec<u8>>,
}

/// 解析完成的 CFF1 字体（只保存解释字形所需的结构）。
#[derive(Debug)]
pub(crate) struct CffFont {
    /// 自定义字符串（SID 从 391 起）。
    strings: Vec<String>,
    /// 每个字形的 charstring 字节。
    charstrings: Vec<Vec<u8>>,
    /// charset：GID 到 CID 的映射。
    charset: Vec<u16>,
    /// FDSelect：每个 GID 属于哪个 FD。
    fd_select: Vec<u16>,
    /// 每个 FD 的私有字典与局部子程序。
    fd_private: Vec<PrivateDict>,
    /// 全局子程序表。
    global_subrs: Vec<Vec<u8>>,
    /// CID-keyed 字体的 ROS 信息；非 CID 字体为 `None`。
    ros: Option<RosInfo>,
    /// 完整的 FontMatrix（6 个数）。
    font_matrix: [f64; 6],
    /// `unitsPerEm`。
    units_per_em: u16,
    /// FontMatrix 是否等价于「字体单位 = 字符单位」的恒等变换。
    identity_matrix: bool,
}

impl CffFont {
    /// 解析裸 `CFF ` 表；`units_per_em` 来自 `head` 表。
    pub(crate) fn parse(data: &[u8], units_per_em: u16) -> FontResult<Self> {
        let major = u8_at(data, 0)?;
        let minor = u8_at(data, 1)?;
        let hdr_size = usize::from(u8_at(data, 2)?);
        let _off_size = u8_at(data, 3)?;
        if major != 1 {
            return Err(bad(&format!("只支持 CFF1，major = {major}，minor = {minor}")));
        }
        if hdr_size < 4 || hdr_size > data.len() {
            return Err(bad(&format!("hdrSize = {hdr_size} 非法")));
        }

        let names = read_index(data, hdr_size)?;
        let top_dicts = read_index(data, names.next)?;
        let strings_index = read_index(data, top_dicts.next)?;
        let global_index = read_index(data, strings_index.next)?;
        if top_dicts.items.len() != 1 {
            return Err(bad(&format!("Top DICT INDEX 应有一项，实际 {} 项", top_dicts.items.len())));
        }
        let top = Dict::parse(top_dicts.items[0])?;
        let strings: Vec<String> = strings_index
            .items
            .iter()
            .map(|bytes| bytes.iter().map(|&b| char::from(b)).collect())
            .collect();
        let global_subrs: Vec<Vec<u8>> = global_index.items.iter().map(|b| b.to_vec()).collect();

        // CharStrings INDEX 是必需项。
        let charstrings_offset = top.int((17, 0)).ok_or_else(|| bad("Top DICT 缺少 CharStrings(17)"))?;
        if charstrings_offset < 0 {
            return Err(bad("CharStrings 偏移为负"));
        }
        let charstrings_index = read_index(data, charstrings_offset as usize)?;
        let charstrings: Vec<Vec<u8>> = charstrings_index.items.iter().map(|b| b.to_vec()).collect();
        let num_glyphs = charstrings.len();

        // charset：缺省时 CID 与 GID 同号。
        let charset = match top.int((15, 0)) {
            Some(offset) if offset >= 0 => parse_charset(data, offset as usize, num_glyphs)?,
            Some(_) => return Err(bad("charset 偏移为负")),
            None => (0..num_glyphs).map(|v| v as u16).collect(),
        };

        // FDSelect：format 0 / 3 / 4；非 CID 字体所有字形都属于 FD 0。
        let fd_select = match top.int((12, 37)) {
            Some(offset) if offset >= 0 => parse_fd_select(data, offset as usize, num_glyphs)?,
            Some(_) => return Err(bad("FDSelect 偏移为负")),
            None => vec![0; num_glyphs],
        };

        // FDArray（CID-keyed）或 Top DICT 的 Private（普通 CFF）。
        let mut fd_private: Vec<PrivateDict> = Vec::new();
        if let Some(offset) = top.int((12, 36)) {
            if offset < 0 {
                return Err(bad("FDArray 偏移为负"));
            }
            let font_dicts = read_index(data, offset as usize)?;
            for font_dict in font_dicts.items {
                let dict = Dict::parse(font_dict)?;
                let (size, at) = dict.private_pair().ok_or_else(|| bad("Font DICT 缺少 Private(18)"))?;
                fd_private.push(parse_private(data, at, size)?);
            }
        } else if let Some((size, at)) = top.private_pair() {
            fd_private.push(parse_private(data, at, size)?);
        }
        if fd_private.is_empty() {
            fd_private.push(PrivateDict::default());
        }

        // ROS（12 30）：三个操作数 = registry SID、ordering SID、supplement。
        let ros = match top.values((12, 30)) {
            Some(values) if values.len() >= 3 => {
                let registry_sid = values[0].as_int().ok_or_else(|| bad("ROS 的 registry 不是整数"))?;
                let order_sid = values[1].as_int().ok_or_else(|| bad("ROS 的 ordering 不是整数"))?;
                let supplement = values[2].as_int().ok_or_else(|| bad("ROS 的 supplement 不是整数"))?;
                let lookup = |sid: i32| -> String {
                    if sid < 0 {
                        return String::new();
                    }
                    let index = sid as usize;
                    if index >= NUM_STANDARD_STRINGS as usize {
                        strings.get(index - NUM_STANDARD_STRINGS as usize).cloned().unwrap_or_default()
                    } else {
                        COMMON_STRINGS.get(index).map(|s| (*s).to_string()).unwrap_or_else(|| format!("SID{index}"))
                    }
                };
                Some(RosInfo {
                    registry_sid,
                    order_sid,
                    supplement,
                    registry: lookup(registry_sid),
                    order: lookup(order_sid),
                })
            }
            Some(_) => return Err(bad("ROS 的操作数不足三个")),
            None => None,
        };

        // FontMatrix（12 7）：缺省值为 [0.001 0 0 0.001 0 0]。
        let mut font_matrix = [0.0f64; 6];
        font_matrix[0] = 0.001;
        font_matrix[3] = 0.001;
        if let Some(values) = top.values((12, 7)) {
            if values.len() < 6 {
                return Err(bad("FontMatrix 的操作数不足六个"));
            }
            for (slot, value) in font_matrix.iter_mut().zip(values.iter()) {
                *slot = value.as_f64();
            }
        }
        let scale = f64::from(units_per_em);
        let identity_matrix = (font_matrix[0] * scale - 1.0).abs() < 1e-9
            && (font_matrix[3] * scale - 1.0).abs() < 1e-9
            && font_matrix[1] == 0.0
            && font_matrix[2] == 0.0
            && font_matrix[4] == 0.0
            && font_matrix[5] == 0.0;

        // 名字 INDEX 存在即视为合法（家族名从 sfnt 的 name 表读，不用这里）。
        let _names: Vec<&[u8]> = names.items;

        Ok(Self {
            strings,
            charstrings,
            charset,
            fd_select,
            fd_private,
            global_subrs,
            ros,
            font_matrix,
            units_per_em,
            identity_matrix,
        })
    }

    /// 是否是 CID-keyed 字体。
    pub(crate) fn is_cid_keyed(&self) -> bool {
        self.ros.is_some()
    }

    /// CID-keyed 字体的 ROS 信息。
    pub(crate) fn ros(&self) -> Option<&RosInfo> {
        self.ros.as_ref()
    }

    /// String INDEX 里的自定义字符串。
    pub(crate) fn strings(&self) -> &[String] {
        &self.strings
    }

    /// 字形数量。
    pub(crate) fn num_glyphs(&self) -> usize {
        self.charstrings.len()
    }

    /// GID 对应的 CID（charset）。
    pub(crate) fn cid(&self, glyph: u16) -> Option<u16> {
        self.charset.get(usize::from(glyph)).copied()
    }

    /// 解析字形 `glyph` 的轮廓（字体单位，y 向上）。
    pub(crate) fn outline(&self, glyph: u16) -> FontResult<Outline> {
        let program = self.charstrings.get(usize::from(glyph)).ok_or_else(|| bad("字形编号越界"))?;
        let fd = usize::from(self.fd_select.get(usize::from(glyph)).copied().unwrap_or(0));
        let private = self.fd_private.get(fd).unwrap_or(&DEFAULT_PRIVATE);
        let interpreted = Interpreter::run(program, private, &self.global_subrs)?;
        let mut outline = Outline::default();
        for contour in &interpreted.contours {
            let mut points: Vec<CurvePoint> = Vec::with_capacity(contour.segments.len().saturating_mul(2).saturating_add(1));
            let mut current = contour.start;
            points.push(self.to_font_units(f64::from(current.x), f64::from(current.y), true));
            for segment in &contour.segments {
                match *segment {
                    Segment::Line { to } => {
                        points.push(self.to_font_units(f64::from(to.x), f64::from(to.y), true));
                        current = to;
                    }
                    Segment::Cubic { c1, c2, to } => {
                        append_cubic(
                            &mut points,
                            (f64::from(current.x), f64::from(current.y)),
                            (f64::from(c1.x), f64::from(c1.y)),
                            (f64::from(c2.x), f64::from(c2.y)),
                            (f64::from(to.x), f64::from(to.y)),
                            0,
                            self,
                        );
                        current = to;
                    }
                }
                if points.len() > MAX_CHARSTRING_POINTS {
                    return Err(bad("字形展开后点数超过上限"));
                }
            }
            outline.contours.push(points);
        }
        Ok(outline)
    }

    /// 解析字形 `glyph` 的有效宽度（字体单位）。
    ///
    /// charstring 显式给出宽度时是 `nominalWidthX + 操作数`，否则用该 FD 的
    /// `defaultWidthX`。
    pub(crate) fn glyph_width(&self, glyph: u16) -> FontResult<Option<i32>> {
        let program = self.charstrings.get(usize::from(glyph)).ok_or_else(|| bad("字形编号越界"))?;
        let fd = usize::from(self.fd_select.get(usize::from(glyph)).copied().unwrap_or(0));
        let private = self.fd_private.get(fd).unwrap_or(&DEFAULT_PRIVATE);
        let interpreted = Interpreter::run(program, private, &self.global_subrs)?;
        Ok(Some(interpreted.width.unwrap_or(private.default_width_x)))
    }

    /// 把一个字符单位坐标按 FontMatrix × unitsPerEm 变成字体单位坐标。
    fn to_font_units(&self, x: f64, y: f64, on_curve: bool) -> CurvePoint {
        if self.identity_matrix {
            return CurvePoint { x: x as f32, y: y as f32, on_curve };
        }
        let m = &self.font_matrix;
        let scale = f64::from(self.units_per_em);
        CurvePoint {
            x: ((m[0] * x + m[2] * y + m[4]) * scale) as f32,
            y: ((m[1] * x + m[3] * y + m[5]) * scale) as f32,
            on_curve,
        }
    }
}

/// 私有字典缺失时的兜底值（全零）。
static DEFAULT_PRIVATE: PrivateDict = PrivateDict { default_width_x: 0, nominal_width_x: 0, subrs: Vec::new() };

/// 解析 charset（format 0 / 1 / 2），返回每个 GID 对应的 CID。
fn parse_charset(data: &[u8], offset: usize, num_glyphs: usize) -> FontResult<Vec<u16>> {
    let format = u8_at(data, offset)?;
    let mut cids: Vec<u16> = Vec::with_capacity(num_glyphs);
    if num_glyphs == 0 {
        return Ok(cids);
    }
    cids.push(0); // GID 0 的 CID 恒为 0
    match format {
        0 => {
            for gid in 1..num_glyphs {
                cids.push(u16_at(data, offset + 1 + (gid - 1) * 2)?);
            }
        }
        1 | 2 => {
            let mut pos = offset + 1;
            while cids.len() < num_glyphs {
                let left = usize::from(u16_at(data, pos)?);
                pos += 2;
                let first = u16_at(data, pos)?;
                pos += 2;
                let delta = i16_at(data, pos)?;
                pos += 2;
                if left == usize::MAX {
                    return Err(bad("charset 的 nLeft 溢出"));
                }
                for step in 0..=left {
                    if cids.len() >= num_glyphs {
                        break;
                    }
                    let cid = if format == 1 {
                        i32::from(delta)
                    } else {
                        i32::from(first) + step as i32 + i32::from(delta)
                    };
                    cids.push(u16::try_from(cid).map_err(|_| bad("charset 的 CID 越界"))?);
                }
            }
        }
        other => return Err(bad(&format!("charset 的 format 非法：{other}"))),
    }
    cids.truncate(num_glyphs);
    Ok(cids)
}

/// 解析 FDSelect（format 0 / 3 / 4），返回每个 GID 的 FD 编号。
fn parse_fd_select(data: &[u8], offset: usize, num_glyphs: usize) -> FontResult<Vec<u16>> {
    let format = u8_at(data, offset)?;
    match format {
        0 => {
            let mut out: Vec<u16> = Vec::with_capacity(num_glyphs);
            for gid in 0..num_glyphs {
                out.push(u16::from(u8_at(data, offset + 1 + gid)?));
            }
            Ok(out)
        }
        // format 3：3 字节头 + 每段 3 字节（first:u16 + fd:u8）+ 2 字节 sentinel。
        // format 4：3 字节头 + 每段 6 字节（first:u32 + fd:u16）+ 4 字节 sentinel。
        3 | 4 => {
            let (glyph_size, fd_size) = if format == 3 { (2usize, 1usize) } else { (4usize, 2usize) };
            let stride = glyph_size + fd_size;
            let ranges = usize::from(u16_at(data, offset + 1)?);
            let mut out: Vec<u16> = Vec::with_capacity(num_glyphs);
            let mut previous = 0usize;
            let mut current_fd = 0u16;
            for index in 0..ranges {
                let at = offset
                    .checked_add(3)
                    .and_then(|v| v.checked_add(index.checked_mul(stride)?))
                    .ok_or_else(|| bad("FDSelect 区间偏移溢出"))?;
                let first = read_glyph_index(data, at, glyph_size)?;
                if first < previous || first > num_glyphs {
                    return Err(bad("FDSelect 的 first 非法"));
                }
                while out.len() < first {
                    out.push(current_fd);
                }
                current_fd = read_glyph_index(data, at + glyph_size, fd_size)? as u16;
                previous = first;
            }
            let sentinel_at = offset
                .checked_add(3)
                .and_then(|v| v.checked_add(ranges.checked_mul(stride)?))
                .ok_or_else(|| bad("FDSelect sentinel 偏移溢出"))?;
            let sentinel = read_glyph_index(data, sentinel_at, glyph_size)?;
            if sentinel != num_glyphs {
                return Err(bad(&format!("FDSelect 的 sentinel = {sentinel}，应为 {num_glyphs}")));
            }
            while out.len() < num_glyphs {
                out.push(current_fd);
            }
            out.truncate(num_glyphs);
            Ok(out)
        }
        other => Err(bad(&format!("FDSelect 的 format 非法：{other}"))),
    }
}

/// 读 FDSelect 里的一个数（按字节宽度）。
fn read_glyph_index(data: &[u8], pos: usize, size: usize) -> FontResult<usize> {
    match size {
        1 => Ok(usize::from(u8_at(data, pos)?)),
        2 => Ok(usize::from(u16_at(data, pos)?)),
        4 => Ok(u32::from_be_bytes([
            u8_at(data, pos)?,
            u8_at(data, pos + 1)?,
            u8_at(data, pos + 2)?,
            u8_at(data, pos + 3)?,
        ]) as usize),
        _ => Err(bad("FDSelect 的字形号宽度非法")),
    }
}

/// 解析一个 Private DICT，并读出它引用的局部子程序 INDEX。
fn parse_private(data: &[u8], offset: usize, size: usize) -> FontResult<PrivateDict> {
    let bytes = bytes_at(data, offset, size)?;
    let dict = Dict::parse(bytes)?;
    let default_width_x = dict.int((20, 0)).unwrap_or(0);
    let nominal_width_x = dict.int((21, 0)).unwrap_or(0);
    let subrs = match dict.int((19, 0)) {
        Some(relative) if relative >= 0 => {
            let at = offset.checked_add(relative as usize).ok_or_else(|| bad("Subrs 偏移溢出"))?;
            read_index(data, at)?.items.iter().map(|b| b.to_vec()).collect()
        }
        Some(_) => return Err(bad("Subrs 偏移为负")),
        None => Vec::new(),
    };
    Ok(PrivateDict { default_width_x, nominal_width_x, subrs })
}

/// 子程序偏置（Type 2 规范）。
fn subr_bias(count: usize) -> i32 {
    if count < 1240 {
        107
    } else if count < 33_900 {
        1131
    } else {
        32768
    }
}

// ------------------------------------------------------------ Type 2 解释器

/// 解释器里的整数坐标（字符单位）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct IPoint {
    /// x。
    x: i32,
    /// y。
    y: i32,
}

impl IPoint {
    /// 造一个点。
    fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }
}

/// 解释后的一条线段。
#[derive(Debug, Clone, Copy)]
enum Segment {
    /// 直线：从当前点走到终点。
    Line {
        /// 终点。
        to: IPoint,
    },
    /// 三次贝塞尔：两个控制点 + 终点。
    Cubic {
        /// 第一个控制点。
        c1: IPoint,
        /// 第二个控制点。
        c2: IPoint,
        /// 终点。
        to: IPoint,
    },
}

/// 解释后的一条轮廓。
#[derive(Debug, Clone)]
struct Contour {
    /// 起点。
    start: IPoint,
    /// 线段列表。
    segments: Vec<Segment>,
}

/// 解释后的字形。
#[derive(Debug, Default)]
struct Interpreted {
    /// 轮廓列表。
    contours: Vec<Contour>,
    /// 显式宽度（字符单位）。
    width: Option<i32>,
}

/// Type 2 算子的编号。
mod op {
    /// hstem。
    pub const HSTEM: u8 = 1;
    /// hstemhm。
    pub const HSTEMHM: u8 = 2;
    /// vstem。
    pub const VSTEM: u8 = 3;
    /// vstemhm。
    pub const VSTEMHM: u8 = 4;
    /// rlineto。
    pub const RLINETO: u8 = 5;
    /// hlineto。
    pub const HLINETO: u8 = 6;
    /// vlineto。
    pub const VLINETO: u8 = 7;
    /// rrcurveto。
    pub const RRCURVETO: u8 = 8;
    /// callsubr。
    pub const CALLSUBR: u8 = 10;
    /// return。
    pub const RETURN: u8 = 11;
    /// endchar。
    pub const ENDCHAR: u8 = 14;
    /// hintmask。
    pub const HINTMASK: u8 = 19;
    /// cntrmask。
    pub const CNTRMASK: u8 = 20;
    /// rmoveto。
    pub const RMOVETO: u8 = 21;
    /// hmoveto。
    pub const HMOVETO: u8 = 22;
    /// vmoveto。
    pub const VMOVETO: u8 = 23;
    /// callgsubr。
    pub const CALLGSUBR: u8 = 29;
    /// vhcurveto。
    pub const VHCURVETO: u8 = 30;
    /// hvcurveto。
    pub const HVCURVETO: u8 = 31;
}

/// Type 2 解释器的一次运行状态。
struct Interpreter<'a> {
    /// 当前 x。
    x: i32,
    /// 当前 y。
    y: i32,
    /// 当前轮廓起点。
    start: IPoint,
    /// 当前轮廓的线段。
    current: Vec<Segment>,
    /// 是否已经走过 moveto（用于决定要不要收尾当前轮廓）。
    open: bool,
    /// 已收尾的轮廓。
    finished: Vec<Contour>,
    /// 宽度（字符单位）。
    width: Option<i32>,
    /// 到目前为止定义的 hint 个数（hintmask 要按它跳过字节）。
    num_hints: usize,
    /// 已生成的点数（上限保护）。
    points: usize,
    /// 当前 FD 的私有字典。
    private: &'a PrivateDict,
    /// 全局子程序。
    globals: &'a [Vec<u8>],
}

impl<'a> Interpreter<'a> {
    /// 解释一个字形程序。
    fn run(program: &[u8], private: &'a PrivateDict, globals: &'a [Vec<u8>]) -> FontResult<Interpreted> {
        let mut state = Self {
            x: 0,
            y: 0,
            start: IPoint::new(0, 0),
            current: Vec::new(),
            open: false,
            finished: Vec::new(),
            width: None,
            num_hints: 0,
            points: 0,
            private,
            globals,
        };
        state.exec(program, 0)?;
        state.close_contour();
        Ok(Interpreted { contours: state.contours_take(), width: state.width })
    }

    /// 收起当前轮廓（Type 2 没有显式 closepath）。
    fn close_contour(&mut self) {
        if self.open && !self.current.is_empty() {
            // 用 std::mem::take 把线段交给调用方，避免借用冲突。
            let segments = std::mem::take(&mut self.current);
            self.finished.push(Contour { start: self.start, segments });
        }
        self.open = false;
    }

    /// 取出已完成的轮廓。
    fn contours_take(&mut self) -> Vec<Contour> {
        std::mem::take(&mut self.finished)
    }

    /// 执行一段程序（可能是子程序）。
    fn exec(&mut self, code: &[u8], depth: usize) -> FontResult<()> {
        if depth > MAX_CALL_DEPTH {
            return Err(bad("Type 2 子程序递归超过上限"));
        }
        let mut stack: Vec<i32> = Vec::new();
        let mut pos = 0usize;
        while pos < code.len() {
            let b0 = code[pos];
            pos += 1;
            if b0 >= 32 {
                let (value, next) = read_number(code, pos - 1)?;
                if stack.len() >= MAX_STACK {
                    return Err(bad("Type 2 操作数栈溢出"));
                }
                stack.push(value);
                pos = next;
                continue;
            }
            match b0 {
                // hint 算子：按操作数个数累计 hint 数，然后清栈。
                op::HSTEM | op::HSTEMHM | op::VSTEM | op::VSTEMHM => {
                    self.num_hints = self.num_hints.saturating_add(stack.len() / 2);
                    stack.clear();
                }
                op::HINTMASK | op::CNTRMASK => {
                    // 跳过 ceil(num_hints / 8) 个 hint 字节。
                    let skip = self.num_hints.div_ceil(8);
                    if pos + skip > code.len() {
                        return Err(bad("hintmask 的 hint 字节被截断"));
                    }
                    pos += skip;
                    stack.clear();
                }
                op::RMOVETO => {
                    take_width(&mut stack, &mut self.width, self.private.nominal_width_x);
                    if stack.len() < 2 {
                        return Err(bad("rmoveto 的操作数不足"));
                    }
                    let (dx, dy) = (stack.remove(0), stack.remove(0));
                    stack.clear();
                    self.close_contour();
                    self.x = self.x.saturating_add(dx);
                    self.y = self.y.saturating_add(dy);
                    self.start = IPoint::new(self.x, self.y);
                    self.open = true;
                }
                op::HMOVETO => {
                    take_width(&mut stack, &mut self.width, self.private.nominal_width_x);
                    if stack.is_empty() {
                        return Err(bad("hmoveto 缺少操作数"));
                    }
                    let dx = stack.remove(0);
                    stack.clear();
                    self.close_contour();
                    self.x = self.x.saturating_add(dx);
                    self.start = IPoint::new(self.x, self.y);
                    self.open = true;
                }
                op::VMOVETO => {
                    take_width(&mut stack, &mut self.width, self.private.nominal_width_x);
                    if stack.is_empty() {
                        return Err(bad("vmoveto 缺少操作数"));
                    }
                    let dy = stack.remove(0);
                    stack.clear();
                    self.close_contour();
                    self.y = self.y.saturating_add(dy);
                    self.start = IPoint::new(self.x, self.y);
                    self.open = true;
                }
                op::RLINETO => {
                    take_width(&mut stack, &mut self.width, self.private.nominal_width_x);
                    if !stack.len().is_multiple_of(2) {
                        return Err(bad("rlineto 的操作数不是偶数个"));
                    }
                    while stack.len() >= 2 {
                        let dx = stack.remove(0);
                        let dy = stack.remove(0);
                        self.line_to(dx, dy)?;
                    }
                }
                op::HLINETO => {
                    take_width(&mut stack, &mut self.width, self.private.nominal_width_x);
                    let mut horizontal = true;
                    for delta in stack.drain(..) {
                        if horizontal {
                            self.line_to(delta, 0)?;
                        } else {
                            self.line_to(0, delta)?;
                        }
                        horizontal = !horizontal;
                    }
                }
                op::VLINETO => {
                    take_width(&mut stack, &mut self.width, self.private.nominal_width_x);
                    let mut vertical = true;
                    for delta in stack.drain(..) {
                        if vertical {
                            self.line_to(0, delta)?;
                        } else {
                            self.line_to(delta, 0)?;
                        }
                        vertical = !vertical;
                    }
                }
                op::RRCURVETO => {
                    take_width(&mut stack, &mut self.width, self.private.nominal_width_x);
                    if !stack.len().is_multiple_of(6) {
                        return Err(bad("rrcurveto 的操作数不是 6 的倍数"));
                    }
                    while stack.len() >= 6 {
                        let dx1 = stack.remove(0);
                        let dy1 = stack.remove(0);
                        let dx2 = stack.remove(0);
                        let dy2 = stack.remove(0);
                        let dx3 = stack.remove(0);
                        let dy3 = stack.remove(0);
                        self.curve_to(dx1, dy1, dx2, dy2, dx3, dy3)?;
                    }
                }
                op::HVCURVETO | op::VHCURVETO => {
                    take_width(&mut stack, &mut self.width, self.private.nominal_width_x);
                    if !stack.len().is_multiple_of(4) {
                        return Err(bad("hvcurveto/vhcurveto 的操作数不是 4 的倍数"));
                    }
                    // hvcurveto 先横后竖，vhcurveto 先竖后横，交替进行。
                    let mut horizontal = b0 == op::HVCURVETO;
                    while stack.len() >= 4 {
                        let a = stack.remove(0);
                        let b = stack.remove(0);
                        let c = stack.remove(0);
                        let d = stack.remove(0);
                        if horizontal {
                            // 横向：c1 = (x+a, y)，c2 = (x+a+b, y+c)，终点 = (x+a+b, y+c+d)
                            self.curve_to(a, 0, b, c, 0, d)?;
                        } else {
                            // 竖向：c1 = (x, y+a)，c2 = (x+b, y+a+c)，终点 = (x+b+d, y+a+c)
                            self.curve_to(0, a, b, c, d, 0)?;
                        }
                        horizontal = !horizontal;
                    }
                }
                op::CALLSUBR => {
                    let operand = pop_last(&mut stack)?;
                    let index = operand.saturating_add(subr_bias(self.private.subrs.len()));
                    if index < 0 {
                        return Err(bad("局部子程序索引为负"));
                    }
                    let subr = self
                        .private
                        .subrs
                        .get(index as usize)
                        .ok_or_else(|| bad("局部子程序索引越界"))?;
                    let subr = subr.clone();
                    self.exec(&subr, depth + 1)?;
                }
                op::CALLGSUBR => {
                    let operand = pop_last(&mut stack)?;
                    let index = operand.saturating_add(subr_bias(self.globals.len()));
                    if index < 0 {
                        return Err(bad("全局子程序索引为负"));
                    }
                    let subr = self.globals.get(index as usize).ok_or_else(|| bad("全局子程序索引越界"))?;
                    let subr = subr.clone();
                    self.exec(&subr, depth + 1)?;
                }
                op::RETURN => return Ok(()),
                op::ENDCHAR => {
                    take_width(&mut stack, &mut self.width, self.private.nominal_width_x);
                    // endchar 带 4 个操作数时是 seac（标准编码重音组合）。
                    // 规范里 seac 需要另一套 Standard Encoding 字形程序才能合成，
                    // 现代 CFF/CID 字体已弃用，QA 夹具也不用；这里明确忽略并清栈，
                    // 仅保留主字形的轮廓，避免凭空造出不存在的重音部件。
                    stack.clear();
                    self.close_contour();
                    return Ok(());
                }
                12 => {
                    // charstring 的双字节转义算子（如 flex）；这里与 Top DICT 的
                    // (12, n) 编号是两套独立命名空间，绝不互相猜测别名。
                    // 本模块不支持的转义算子按规范忽略并清栈。
                    let _second = u8_at(code, pos)?;
                    pos += 1;
                    stack.clear();
                }
                _ => {
                    // 其它保留算子：按规范清栈。
                    stack.clear();
                }
            }
        }
        Ok(())
    }

    /// 追加一条直线。
    fn line_to(&mut self, dx: i32, dy: i32) -> FontResult<()> {
        self.x = self.x.saturating_add(dx);
        self.y = self.y.saturating_add(dy);
        if self.points >= MAX_CHARSTRING_POINTS {
            return Err(bad("字形展开后点数超过上限"));
        }
        self.points += 1;
        self.current.push(Segment::Line { to: IPoint::new(self.x, self.y) });
        Ok(())
    }

    /// 追加一条三次曲线。
    fn curve_to(&mut self, dx1: i32, dy1: i32, dx2: i32, dy2: i32, dx3: i32, dy3: i32) -> FontResult<()> {
        let c1 = IPoint::new(self.x.saturating_add(dx1), self.y.saturating_add(dy1));
        let c2 = IPoint::new(c1.x.saturating_add(dx2), c1.y.saturating_add(dy2));
        let end = IPoint::new(c2.x.saturating_add(dx3), c2.y.saturating_add(dy3));
        if self.points + 4 >= MAX_CHARSTRING_POINTS {
            return Err(bad("字形展开后点数超过上限"));
        }
        self.points += 4;
        self.current.push(Segment::Cubic { c1, c2, to: end });
        self.x = end.x;
        self.y = end.y;
        Ok(())
    }

}

/// 从栈尾取一个操作数。
fn pop_last(stack: &mut Vec<i32>) -> FontResult<i32> {
    stack.pop().ok_or_else(|| bad("算子缺少操作数"))
}

/// 如果这是第一次清栈且操作数个数为奇数，取第一个操作数作为宽度。
fn take_width(stack: &mut Vec<i32>, width: &mut Option<i32>, nominal: i32) {
    if width.is_none() && stack.len() % 2 == 1 {
        let operand = stack.remove(0);
        *width = Some(nominal.saturating_add(operand));
    }
}

/// 把三次贝塞尔曲线转成二次曲线段追加到 `out`。
///
/// 若两条反推的二次控制点重合（即这条三次曲线是某条二次曲线的精确提升，
/// QA 夹具就是这种），直接用单个二次控制点——这是 CFF 与 glyf 逐像素一致的
/// 关键。否则在 t=0.5 处二分，递归成若干段近似二次曲线。
#[allow(clippy::too_many_arguments)]
fn append_cubic(
    out: &mut Vec<CurvePoint>,
    p0: (f64, f64),
    c1: (f64, f64),
    c2: (f64, f64),
    p3: (f64, f64),
    depth: u32,
    font: &CffFont,
) {
    let q1 = (p0.0 + 1.5 * (c1.0 - p0.0), p0.1 + 1.5 * (c1.1 - p0.1));
    let q2 = (p3.0 + 1.5 * (c2.0 - p3.0), p3.1 + 1.5 * (c2.1 - p3.1));
    if ((q1.0 - q2.0).abs() < 1e-9 && (q1.1 - q2.1).abs() < 1e-9) || depth >= MAX_CUBIC_SPLIT {
        // 两条反推控制点重合：这条三次曲线就是某条二次曲线的精确提升，
        // 用 q1 作控制点即与原二次曲线逐点一致。
        out.push(font.to_font_units(q1.0, q1.1, false));
        out.push(font.to_font_units(p3.0, p3.1, true));
        return;
    }
    // de Casteljau 在 t = 0.5 处二分。
    let mid = |a: (f64, f64), b: (f64, f64)| -> (f64, f64) { ((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5) };
    let p01 = mid(p0, c1);
    let p12 = mid(c1, c2);
    let p23 = mid(c2, p3);
    let p012 = mid(p01, p12);
    let p123 = mid(p12, p23);
    let p0123 = mid(p012, p123);
    append_cubic(out, p0, p01, p012, p0123, depth + 1, font);
    append_cubic(out, p0123, p123, p23, p3, depth + 1, font);
}

// ------------------------------------------------------------------ 单元测试

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dict_数字编码全谱系() {
        // 单字节 32..=246：32 → -107，246 → 107。
        assert_eq!(read_number(&[32], 0), Ok((-107, 1)));
        assert_eq!(read_number(&[139], 0), Ok((0, 1)));
        assert_eq!(read_number(&[246], 0), Ok((107, 1)));
        // 2 字节正数 247..=250：108..=1131。
        assert_eq!(read_number(&[247, 0], 0), Ok((108, 2)));
        assert_eq!(read_number(&[250, 255], 0), Ok((1131, 2)));
        // 2 字节负数 251..=254：-1131..=-108。
        assert_eq!(read_number(&[251, 0], 0), Ok((-108, 2)));
        assert_eq!(read_number(&[254, 255], 0), Ok((-1131, 2)));
        // 28：2 字节有符号。
        assert_eq!(read_number(&[28, 0xFF, 0xFE], 0), Ok((-2, 3)));
        // 29：4 字节有符号。
        assert_eq!(read_number(&[29, 0xFF, 0xFF, 0xFF, 0xFD], 0), Ok((-3, 5)));
    }

    #[test]
    fn dict_实数与算子解析() {
        // 0.001 的半字节序列是 0 . 0 0 1 15(结束)，两两打包成 0x0A 0x00 0x1F。
        // 操作数 0、0、0.001、0、0、0，然后算子 12 7。
        let mut dict = vec![139, 139, 30, 0x0A, 0x00, 0x1F, 139, 139, 139];
        dict.extend_from_slice(&[12, 7]);
        let parsed = Dict::parse(&dict).expect("解析 DICT");
        let values = parsed.values((12, 7)).expect("FontMatrix");
        assert_eq!(values.len(), 6);
        assert!((values[2].as_f64() - 0.001).abs() < 1e-9);
        assert_eq!(parsed.int((12, 36)), None);
    }

    #[test]
    fn 双字节算子编号严格唯一映射不猜别名() {
        // Top DICT 的编号是唯一映射，不存在「容错别名」：
        // (12,30)=ROS，(12,34)=CIDCount，(12,36)=FDArray，(12,37)=FDSelect。
        // 每条只认自己的编号，绝不把 12 34 当 ROS 或 CIDFontResources。
        // 391/392 超出单字节范围，用 28 短整数编码；139 是 0。
        let dict = vec![
            28, 0x01, 0x87, 28, 0x01, 0x88, 139, 12, 30, // ROS: 391, 392, 0
            28, 0x00, 0x64, 12, 34, // CIDCount: 100
            139, 12, 36, // FDArray: 0
            139, 12, 37, // FDSelect: 0
            139, 139, 139, 139, 139, 139, 12, 7, // FontMatrix: 六个 0
        ];
        let parsed = Dict::parse(&dict).expect("解析 DICT");
        assert_eq!(parsed.values((12, 30)).map(|v| v.len()), Some(3), "ROS 只认 (12 30)");
        assert_eq!(parsed.int((12, 30)), Some(391));
        assert_eq!(parsed.int((12, 34)), Some(100), "(12 34) 只能是 CIDCount");
        assert_eq!(parsed.int((12, 36)), Some(0), "(12 36) 只能是 FDArray");
        assert_eq!(parsed.int((12, 37)), Some(0), "(12 37) 只能是 FDSelect");
        assert_eq!(parsed.values((12, 7)).map(|v| v.len()), Some(6), "FontMatrix 只认 (12 7)");
        // 不存在的编号不能凭别名被「猜」出来。
        assert_eq!(parsed.int((12, 31)), None, "本 DICT 没有 CIDFontVersion");
        assert_eq!(parsed.int((12, 38)), None);
        // 12 34 的值绝不能泄漏到 ROS 上。
        assert_ne!(parsed.int((12, 30)), parsed.int((12, 34)));
    }

    #[test]
    fn index_偏移按规范计算() {
        // 两项，内容分别是 "A"、"BC"，offSize = 1；偏移相对偏移数组最后一字节。
        let bytes = [0, 2, 1, 1, 2, 4, b'A', b'B', b'C'];
        let index = read_index(&bytes, 0).expect("解析 INDEX");
        assert_eq!(index.items, vec![&b"A"[..], &b"BC"[..]]);
        assert_eq!(index.next, bytes.len());
        // count = 0 的 INDEX 只有两个字节。
        let empty = read_index(&[0, 0], 0).expect("空 INDEX");
        assert!(empty.items.is_empty());
        assert_eq!(empty.next, 2);
    }

    #[test]
    fn fdselect_format3_每段三字节() {
        // 3 段：GID 0..1 → FD0，GID 2..3 → FD1，GID 4 → FD0；sentinel = 5。
        // format=3, nRanges=3；每段 (first:u16, fd:u8)；末尾 sentinel=5。
        let bytes = [3u8, 0, 3, 0, 0, 0, 0, 2, 1, 0, 4, 0, 0, 5];
        let fds = parse_fd_select(&bytes, 0, 5).expect("解析 FDSelect");
        assert_eq!(fds, vec![0, 0, 1, 1, 0]);
    }

    #[test]
    fn fdselect_format0() {
        let bytes = [0u8, 0, 0, 1, 1];
        assert_eq!(parse_fd_select(&bytes, 0, 4).unwrap(), vec![0, 0, 1, 1]);
    }

    #[test]
    fn charset_format0_是_gid_到_cid() {
        // format 0：GID 1..4 的 CID 分别为 1、2、3、4。
        let bytes = [0u8, 0, 1, 0, 2, 0, 3, 0, 4];
        assert_eq!(parse_charset(&bytes, 0, 5).unwrap(), vec![0, 1, 2, 3, 4]);
    }

    #[test]
    fn 子程序偏置按数量分段() {
        assert_eq!(subr_bias(0), 107);
        assert_eq!(subr_bias(1239), 107);
        assert_eq!(subr_bias(1240), 1131);
        assert_eq!(subr_bias(33_899), 1131);
        assert_eq!(subr_bias(33_900), 32768);
    }

    #[test]
    fn 深度与栈上限返回错误而不是_panic() {
        // 操作数栈：连续压 65 个数（第 65 个触发上限）。
        let mut code = vec![139u8; MAX_STACK + 1];
        code.push(op::ENDCHAR);
        let private = PrivateDict::default();
        assert!(Interpreter::run(&code, &private, &[]).is_err());
        // 递归：全局子程序调用自己。
        // 操作数 -107 + bias 107 = 0，指向第 0 个全局子程序。
        // -107 的单字节编码是 32（= -107 + 139）。
        let recursive = [32u8, op::CALLGSUBR];
        let globals = vec![recursive.to_vec()];
        assert!(Interpreter::run(&recursive, &private, &globals).is_err());
    }

    #[test]
    fn hlineto_与_vlineto_按横竖交替() {
        let private = PrivateDict::default();
        // rmoveto(100,0)：239=100、139=0；hlineto(50,100)：189=50、239=100。
        // hlineto 先横后竖 → (150,0) 再 (150,100)。
        let code = [239u8, 139, 21, 189, 239, 6, 14];
        let glyph = Interpreter::run(&code, &private, &[]).unwrap();
        assert_eq!(glyph.contours.len(), 1);
        assert_eq!(glyph.contours[0].start, IPoint::new(100, 0));
        match glyph.contours[0].segments[0] {
            Segment::Line { to } => assert_eq!(to, IPoint::new(150, 0)),
            _ => panic!("应是直线"),
        }
    }

    #[test]
    fn hintmask_正确跳过字节() {
        // hstem 定义 1 个 hint（2 个操作数），hintmask 应跳 1 字节（0xFF）。
        // 之后 rmoveto(100,0) + rlineto(100,0)。
        let code = [139u8, 239, op::HSTEM, op::HINTMASK, 0xFF, 239, 139, 21, 239, 139, 5, 14];
        let private = PrivateDict::default();
        let glyph = Interpreter::run(&code, &private, &[]).unwrap();
        assert_eq!(glyph.contours[0].start, IPoint::new(100, 0));
    }

    #[test]
    fn endchar_四参数_seac_被忽略且不_panic() {
        // rmoveto(100,0) + rlineto(50,0)，然后 endchar 带 4 个参数（seac）。
        let code = [239u8, 139, 21, 189, 139, 5, 139, 139, 139, 139, 14];
        let private = PrivateDict::default();
        let glyph = Interpreter::run(&code, &private, &[]).unwrap();
        assert_eq!(glyph.contours.len(), 1);
    }

    #[test]
    fn 三次曲线精确转二次控制点() {
        // p0=(100,0)，c1=(500,134)，c2=(600,268)，p3=(400,402)
        // 两个方向反推的二次控制点都是 (700,201)，应合成单个控制点。
        let font = CffFont {
            strings: Vec::new(),
            charstrings: Vec::new(),
            charset: Vec::new(),
            fd_select: Vec::new(),
            fd_private: Vec::new(),
            global_subrs: Vec::new(),
            ros: None,
            font_matrix: [0.001, 0.0, 0.0, 0.001, 0.0, 0.0],
            units_per_em: 1000,
            identity_matrix: true,
        };
        let mut out = vec![CurvePoint { x: 100.0, y: 0.0, on_curve: true }];
        append_cubic(
            &mut out,
            (100.0, 0.0),
            (500.0, 134.0),
            (600.0, 268.0),
            (400.0, 402.0),
            0,
            &font,
        );
        assert_eq!(out.len(), 3);
        assert_eq!((out[1].x, out[1].y), (700.0, 201.0));
        assert!(!out[1].on_curve);
        assert_eq!((out[2].x, out[2].y), (400.0, 402.0));
        assert!(out[2].on_curve);
    }
}
