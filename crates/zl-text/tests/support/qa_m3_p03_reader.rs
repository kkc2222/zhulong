//! 独立的最小结构读取器：验证 P03 夹具自身符合 OpenType CFF / TrueType 规范。
//!
//! 这份读取器**不依赖**生成器（`qa_m3_p03_fixture.rs`）的任何一行代码：
//! 它只按 Adobe CFF 规范（CFF1）与 TrueType 规范，重新实现一遍「读」的那一半，
//! 用来回答一个问题——生成器写出来的这份字节，到底是不是合法的字体数据。
//!
//! 引擎里的解析器（`crates/zl-text/src/`）是**第三个**互不相干的实现。
//! 三方读出来的东西一致，才说明这份夹具是对的；只对上两边没有意义。

use std::collections::BTreeMap;

// ------------------------------------------------------------------ 基础类型

/// DICT 里的一个数。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DictValue {
    /// 整数。
    Int(i32),
    /// 实数。
    Real(f64),
}

impl DictValue {
    /// 当作整数取（实数只在整数意义上相等时才给）。
    pub fn as_int(&self) -> Option<i32> {
        match self {
            DictValue::Int(value) => Some(*value),
            DictValue::Real(value) => {
                if value.fract() == 0.0 && value.abs() <= i32::MAX as f64 {
                    Some(*value as i32)
                } else {
                    None
                }
            }
        }
    }
}

/// DICT 里的一个条目：算子 + 它前面的操作数。
#[derive(Clone, Debug, PartialEq)]
pub struct DictEntry {
    /// 算子编号；单字节算子用 `(编号, 0)`，两字节转义用 `(12, 第二字节)`。
    pub op: (u8, u8),
    /// 算子前的操作数。
    pub values: Vec<DictValue>,
}

/// 轮廓上的一个点（读取器自己的类型，不与生成器共用）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReadPoint {
    /// x 坐标。
    pub x: i32,
    /// y 坐标。
    pub y: i32,
    /// 是否在曲线上（曲线上的点是曲线段的端点）。
    pub on_curve: bool,
}

/// 轮廓上的一段。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadSegment {
    /// 直线段。
    Line {
        /// 终点。
        to: ReadPoint,
    },
    /// 二次曲线段（TrueType 侧：on / off / on 三个点）。
    Quad {
        /// 控制点。
        control: ReadPoint,
        /// 终点。
        to: ReadPoint,
    },
    /// 三次曲线段（CFF / Type 2 侧：on / off / off / on 四个点）。
    Cubic {
        /// 第一个控制点。
        c1: ReadPoint,
        /// 第二个控制点。
        c2: ReadPoint,
        /// 终点。
        to: ReadPoint,
    },
}

/// 一条轮廓：起点 + 一串线段。
#[derive(Clone, Debug, PartialEq)]
pub struct ReadContour {
    /// 起点。
    pub start: ReadPoint,
    /// 线段列表。
    pub segments: Vec<ReadSegment>,
}

/// 一个字形解出来的轮廓。
#[derive(Clone, Debug, PartialEq)]
pub struct ReadGlyph {
    /// 步进宽度（读不到时为 `None`）。
    pub advance: Option<i32>,
    /// 轮廓列表。
    pub contours: Vec<ReadContour>,
}

/// 一个 FD 的私有字典与局部子程序。
#[derive(Clone, Debug, PartialEq)]
pub struct ReadPrivate {
    /// `defaultWidthX`。
    pub default_width_x: Option<i32>,
    /// `nominalWidthX`。
    pub nominal_width_x: Option<i32>,
    /// 局部子程序表。
    pub subrs: Vec<Vec<u8>>,
}

/// 一份 CFF1 解析出来的全部内容。
#[derive(Clone, Debug)]
pub struct ReadCff {
    /// 头的 major 版本（应当是 1）。
    pub major: u8,
    /// 头的 minor 版本。
    pub minor: u8,
    /// `hdrSize`。
    pub hdr_size: u8,
    /// Name INDEX 里的名字。
    pub names: Vec<String>,
    /// Top DICT 的全部条目。
    pub top_dict: Vec<DictEntry>,
    /// String INDEX 里的自定义字符串（SID 从 391 开始）。
    pub strings: Vec<String>,
    /// charset（format 0）里的 CID。
    pub charset_cids: Vec<u16>,
    /// CharStrings INDEX 的原始字节。
    pub charstrings: Vec<Vec<u8>>,
    /// FDSelect 给出的每个字形所属的 FD。
    pub fd_select: Vec<u16>,
    /// 每个 FD 的私有字典与局部子程序。
    pub fd_private: Vec<ReadPrivate>,
    /// 全局子程序表。
    pub global_subrs: Vec<Vec<u8>>,
    /// 解出来的字形轮廓。
    pub glyphs: Vec<ReadGlyph>,
}

impl ReadCff {
    /// 从 Top DICT 里取某个算子的第一个操作数。
    pub fn top_int(&self, op: (u8, u8)) -> Option<i32> {
        self.top_dict
            .iter()
            .find(|entry| entry.op == op)
            .and_then(|entry| entry.values.first())
            .and_then(DictValue::as_int)
    }

    /// 从 Top DICT 里取某个算子的全部操作数。
    pub fn top_values(&self, op: (u8, u8)) -> Vec<DictValue> {
        self.top_dict
            .iter()
            .find(|entry| entry.op == op)
            .map(|entry| entry.values.clone())
            .unwrap_or_default()
    }
}

// -------------------------------------------------------------- 底层读字节

/// 读一个字节。
fn read_u8(data: &[u8], index: usize) -> Result<u8, String> {
    data.get(index).copied().ok_or_else(|| format!("越界：第 {index} 个字节"))
}

/// 读两个字节（大端）。
fn read_u16(data: &[u8], index: usize) -> Result<u16, String> {
    let bytes = data.get(index..index + 2).ok_or_else(|| format!("越界：第 {index} 个字节起"))?;
    Ok(u16::from_be_bytes([bytes[0], bytes[1]]))
}

/// 读四个字节（大端）。
fn read_u32(data: &[u8], index: usize) -> Result<u32, String> {
    let bytes = data.get(index..index + 4).ok_or_else(|| format!("越界：第 {index} 个字节起"))?;
    Ok(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

/// 读一个变长偏移（`off_size` 字节，大端）。
fn read_offset(data: &[u8], index: usize, off_size: usize) -> Result<usize, String> {
    let bytes = data.get(index..index + off_size).ok_or_else(|| "偏移越界".to_string())?;
    let mut value = 0usize;
    for byte in bytes {
        value = (value << 8) | usize::from(*byte);
    }
    Ok(value)
}

/// 读一个 INDEX，返回每个条目，并把 `pos` 推进到 INDEX 之后。
fn read_index(data: &[u8], pos: &mut usize) -> Result<Vec<Vec<u8>>, String> {
    let count = usize::from(read_u16(data, *pos)?);
    *pos += 2;
    if count == 0 {
        return Ok(Vec::new());
    }
    let off_size = usize::from(read_u8(data, *pos)?);
    *pos += 1;
    if !(1..=4).contains(&off_size) {
        return Err(format!("INDEX 的 offSize 非法：{off_size}"));
    }
    let offsets_start = *pos;
    let mut offsets = Vec::with_capacity(count + 1);
    for index in 0..=count {
        offsets.push(read_offset(data, offsets_start + index * off_size, off_size)?);
    }
    // 偏移是相对于「偏移数组最后一个字节」算的。
    let base = offsets_start + (count + 1) * off_size - 1;
    let mut items = Vec::with_capacity(count);
    for index in 0..count {
        let start = base.checked_add(offsets[index]).ok_or("INDEX 偏移溢出")?;
        let end = base.checked_add(offsets[index + 1]).ok_or("INDEX 偏移溢出")?;
        if start > end || end > data.len() {
            return Err(format!("INDEX 条目 {index} 的范围 [{start}, {end}) 非法"));
        }
        items.push(data[start..end].to_vec());
    }
    *pos = base + offsets[count];
    Ok(items)
}

/// 读 DICT 里的实数（半字节编码）。
fn read_real(data: &[u8], index: usize) -> Result<(f64, usize), String> {
    let mut text = String::new();
    let mut index = index;
    loop {
        let byte = read_u8(data, index)?;
        index += 1;
        for nibble in [byte >> 4, byte & 0x0F] {
            match nibble {
                0..=9 => text.push((b'0' + nibble) as char),
                10 => text.push('.'),
                11 => text.push('E'),
                12 => text.push_str("E-"),
                14 => text.push('-'),
                15 => return finish_real(text, index),
                _ => return Err(format!("实数里有保留的半字节：{nibble}")),
            }
        }
    }
}

fn finish_real(text: String, index: usize) -> Result<(f64, usize), String> {
    let value: f64 = text.parse().map_err(|_| format!("实数解析失败：{text}"))?;
    Ok((value, index))
}

/// 读 DICT / charstring 里的一个数。
fn read_number(data: &[u8], index: usize) -> Result<(i32, usize), String> {
    let b0 = read_u8(data, index)?;
    match b0 {
        28 => {
            let value = i16::from_be_bytes([read_u8(data, index + 1)?, read_u8(data, index + 2)?]);
            Ok((i32::from(value), index + 3))
        }
        29 => {
            let bytes = data.get(index + 1..index + 5).ok_or("16.16 定长数越界")?;
            let value = i32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
            Ok((value >> 16, index + 5))
        }
        32..=246 => Ok((i32::from(b0) - 139, index + 1)),
        247..=250 => {
            let b1 = read_u8(data, index + 1)?;
            Ok(((i32::from(b0) - 247) * 256 + i32::from(b1) + 108, index + 2))
        }
        251..=254 => {
            let b1 = read_u8(data, index + 1)?;
            Ok((-(i32::from(b0) - 251) * 256 - i32::from(b1) - 108, index + 2))
        }
        _ => Err(format!("非法的数字字节：{b0}")),
    }
}

/// 解析一个 DICT。
pub fn parse_dict(data: &[u8]) -> Result<Vec<DictEntry>, String> {
    let mut entries: Vec<DictEntry> = Vec::new();
    let mut operands: Vec<DictValue> = Vec::new();
    let mut index = 0usize;
    while index < data.len() {
        let b0 = data[index];
        match b0 {
            // 28/29/30 是操作数的编码，不是算子。
            28 => {
                let value = i16::from_be_bytes([read_u8(data, index + 1)?, read_u8(data, index + 2)?]);
                operands.push(DictValue::Int(i32::from(value)));
                index += 3;
            }
            29 => {
                let bytes = data.get(index + 1..index + 5).ok_or("16.16 定长数越界")?;
                let value = i32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
                operands.push(DictValue::Real(f64::from(value) / 65536.0));
                index += 5;
            }
            30 => {
                let (value, next) = read_real(data, index + 1)?;
                operands.push(DictValue::Real(value));
                index = next;
            }
            12 => {
                let second = read_u8(data, index + 1)?;
                index += 2;
                entries.push(DictEntry { op: (12, second), values: std::mem::take(&mut operands) });
            }
            0..=31 => {
                index += 1;
                entries.push(DictEntry { op: (b0, 0), values: std::mem::take(&mut operands) });
            }
            _ => {
                let (value, next) = read_number(data, index)?;
                operands.push(DictValue::Int(value));
                index = next;
            }
        }
    }
    if !operands.is_empty() {
        return Err("DICT 结尾有多余的操作数".to_string());
    }
    Ok(entries)
}

// ---------------------------------------------------------------- CFF 解析

/// 解析一份 CFF1（裸 CFF 字节，也就是 sfnt 里 `CFF ` 表的内容）。
pub fn parse_cff(data: &[u8]) -> Result<ReadCff, String> {
    let major = read_u8(data, 0)?;
    let minor = read_u8(data, 1)?;
    let hdr_size = read_u8(data, 2)?;
    let _off_size = read_u8(data, 3)?;
    if major != 1 {
        return Err(format!("只支持 CFF1，major = {major}"));
    }
    if hdr_size < 4 {
        return Err(format!("hdrSize 非法：{hdr_size}"));
    }

    let mut pos = usize::from(hdr_size);
    let names = read_index(data, &mut pos)?;
    let top_dicts = read_index(data, &mut pos)?;
    let strings = read_index(data, &mut pos)?;
    let global_subrs = read_index(data, &mut pos)?;

    if top_dicts.len() != 1 {
        return Err(format!("Top DICT INDEX 里应当只有一项，实际 {}", top_dicts.len()));
    }
    let top_dict = parse_dict(&top_dicts[0])?;

    // 字符串：SID 391 起是自定义字符串。
    let custom_strings: Vec<String> = strings
        .iter()
        .map(|bytes| bytes.iter().map(|byte| char::from(*byte)).collect())
        .collect();

    let charstrings_offset = top_dict
        .iter()
        .find(|entry| entry.op == (17, 0))
        .and_then(|entry| entry.values.first())
        .and_then(DictValue::as_int)
        .ok_or("Top DICT 里没有 CharStrings")? as usize;
    let mut pos = charstrings_offset;
    let charstrings = read_index(data, &mut pos)?;
    let num_glyphs = charstrings.len();

    // charset（只要 format 0 就够本夹具用）。
    let charset_cids = match top_dict.iter().find(|entry| entry.op == (15, 0)) {
        Some(entry) => {
            let offset = entry.values.first().and_then(DictValue::as_int).unwrap_or(0) as usize;
            let format = read_u8(data, offset)?;
            if format != 0 {
                return Err(format!("charset 只支持 format 0，实际 {format}"));
            }
            let mut cids = Vec::with_capacity(num_glyphs);
            cids.push(0u16);
            for index in 0..num_glyphs.saturating_sub(1) {
                cids.push(read_u16(data, offset + 1 + index * 2)?);
            }
            cids
        }
        None => (0..num_glyphs as u16).collect(),
    };

    // FDSelect（本夹具用 format 3）。
    let fd_select = match top_dict.iter().find(|entry| entry.op == (12, 37)) {
        Some(entry) => {
            let offset = entry.values.first().and_then(DictValue::as_int).unwrap_or(0) as usize;
            parse_fd_select(data, offset, num_glyphs)?
        }
        None => vec![0; num_glyphs],
    };

    // FDArray：每个 Font DICT 里只有 Private。
    let mut fd_private: Vec<ReadPrivate> = Vec::new();
    if let Some(entry) = top_dict.iter().find(|entry| entry.op == (12, 36)) {
        let offset = entry.values.first().and_then(DictValue::as_int).unwrap_or(0) as usize;
        let mut pos = offset;
        let font_dicts = read_index(data, &mut pos)?;
        for font_dict in &font_dicts {
            let entries = parse_dict(font_dict)?;
            let private = entries.iter().find(|entry| entry.op == (18, 0));
            let mut info = ReadPrivate { default_width_x: None, nominal_width_x: None, subrs: Vec::new() };
            if let Some(private) = private {
                let size = private.values.first().and_then(DictValue::as_int).unwrap_or(0) as usize;
                let offset = private.values.get(1).and_then(DictValue::as_int).unwrap_or(0) as usize;
                let bytes = data.get(offset..offset + size).ok_or("Private DICT 越界")?;
                let private_entries = parse_dict(bytes)?;
                info.default_width_x = private_entries
                    .iter()
                    .find(|entry| entry.op == (20, 0))
                    .and_then(|entry| entry.values.first())
                    .and_then(DictValue::as_int);
                info.nominal_width_x = private_entries
                    .iter()
                    .find(|entry| entry.op == (21, 0))
                    .and_then(|entry| entry.values.first())
                    .and_then(DictValue::as_int);
                if let Some(subrs) = private_entries.iter().find(|entry| entry.op == (19, 0)) {
                    let relative = subrs.values.first().and_then(DictValue::as_int).unwrap_or(0) as usize;
                    let mut pos = offset + relative;
                    info.subrs = read_index(data, &mut pos)?;
                }
            }
            fd_private.push(info);
        }
    }
    if fd_private.is_empty() {
        fd_private.push(ReadPrivate { default_width_x: None, nominal_width_x: None, subrs: Vec::new() });
    }

    // 逐字形解释 charstring。
    let mut glyphs = Vec::with_capacity(num_glyphs);
    for (gid, program) in charstrings.iter().enumerate() {
        let fd = fd_select.get(gid).copied().unwrap_or(0) as usize;
        let private = fd_private.get(fd).cloned().unwrap_or(ReadPrivate {
            default_width_x: None,
            nominal_width_x: None,
            subrs: Vec::new(),
        });
        glyphs.push(interpret_charstring(program, &private.subrs, &global_subrs, &private)?);
    }

    Ok(ReadCff {
        major,
        minor,
        hdr_size,
        names: names
            .iter()
            .map(|bytes| bytes.iter().map(|byte| char::from(*byte)).collect())
            .collect(),
        top_dict,
        strings: custom_strings,
        charset_cids,
        charstrings,
        fd_select,
        fd_private,
        global_subrs,
        glyphs,
    })
}

/// 解析 FDSelect（format 0 / 3 / 4 都支持）。
fn parse_fd_select(data: &[u8], offset: usize, num_glyphs: usize) -> Result<Vec<u16>, String> {
    let format = read_u8(data, offset)?;
    match format {
        0 => {
            let mut out = Vec::with_capacity(num_glyphs);
            for index in 0..num_glyphs {
                out.push(u16::from(read_u8(data, offset + 1 + index)?));
            }
            Ok(out)
        }
        3 | 4 => {
            let (glyph_size, fd_size) = if format == 3 { (2usize, 1usize) } else { (4usize, 2usize) };
            let n_ranges = usize::from(read_u16(data, offset + 1)?);
            let mut out: Vec<u16> = Vec::with_capacity(num_glyphs);
            let mut previous = 0usize;
            let mut current_fd = 0u16;
            for index in 0..n_ranges {
                let first = read_glyph_index(data, offset + 3 + index * (glyph_size + fd_size), glyph_size)?;
                if first < previous || first > num_glyphs {
                    return Err(format!("FDSelect 的区间 {index} 非法：first = {first}"));
                }
                while out.len() < first {
                    out.push(current_fd);
                }
                previous = first;
                current_fd = read_glyph_index(
                    data,
                    offset + 3 + index * (glyph_size + fd_size) + glyph_size,
                    fd_size,
                )? as u16;
            }
            let sentinel_at = offset + 3 + n_ranges * (glyph_size + fd_size);
            let sentinel = read_glyph_index(data, sentinel_at, glyph_size)?;
            if sentinel < num_glyphs || sentinel > num_glyphs {
                return Err(format!("FDSelect 的 sentinel 非法：{sentinel}（字形数 {num_glyphs}）"));
            }
            while out.len() < sentinel {
                out.push(current_fd);
            }
            Ok(out)
        }
        other => Err(format!("FDSelect 的 format 非法：{other}")),
    }
}

/// 读 FDSelect 里的字形号（format 3 的 fd 是 1 字节，字形号 2 字节；
/// format 4 的 fd 是 2 字节，字形号 4 字节）。
fn read_glyph_index(data: &[u8], index: usize, size: usize) -> Result<usize, String> {
    match size {
        1 => Ok(usize::from(read_u8(data, index)?)),
        2 => Ok(usize::from(read_u16(data, index)?)),
        4 => Ok(read_u32(data, index)? as usize),
        _ => Err(format!("非法的字形号宽度：{size}")),
    }
}

/// 解释一个 Type 2 charstring。
fn interpret_charstring(
    program: &[u8],
    local_subrs: &[Vec<u8>],
    global_subrs: &[Vec<u8>],
    private: &ReadPrivate,
) -> Result<ReadGlyph, String> {
    let local_bias = subr_bias(local_subrs.len());
    let global_bias = subr_bias(global_subrs.len());
    let mut state = CharstringState::default();
    run_charstring(program, &mut state, local_subrs, global_subrs, local_bias, global_bias, private, 0)?;
    state.close_contour();
    Ok(ReadGlyph { advance: state.width, contours: state.contours })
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

/// charstring 解释器的状态。
#[derive(Default)]
struct CharstringState {
    /// 已完成的轮廓。
    contours: Vec<ReadContour>,
    /// 当前轮廓的起点。
    start: ReadPoint,
    /// 当前轮廓的线段。
    current: Vec<ReadSegment>,
    /// 当前 x。
    x: i32,
    /// 当前 y。
    y: i32,
    /// 字形宽度。
    width: Option<i32>,
}

impl CharstringState {
    /// 结束当前轮廓（Type 2 没有 closepath，轮廓是隐式闭合的）。
    fn close_contour(&mut self) {
        if !self.current.is_empty() {
            self.contours.push(ReadContour { start: self.start, segments: std::mem::take(&mut self.current) });
        }
    }
}

/// 递归深度上限：防止子程序互相调用把解释器绕死。
const MAX_CALL_DEPTH: usize = 10;

#[allow(clippy::too_many_arguments)]
fn run_charstring(
    code: &[u8],
    state: &mut CharstringState,
    local_subrs: &[Vec<u8>],
    global_subrs: &[Vec<u8>],
    local_bias: i32,
    global_bias: i32,
    private: &ReadPrivate,
    depth: usize,
) -> Result<(), String> {
    if depth > MAX_CALL_DEPTH {
        return Err("charstring 的子程序调用太深".to_string());
    }
    let mut stack: Vec<i32> = Vec::new();
    let mut index = 0usize;
    while index < code.len() {
        let b0 = code[index];
        index += 1;
        if b0 >= 32 {
            let (value, next) = read_number(code, index - 1)?;
            stack.push(value);
            index = next;
            continue;
        }
        match b0 {
            // rmoveto
            21 => {
                if stack.len() % 2 == 1 {
                    let delta = stack.remove(0);
                    let nominal = private.nominal_width_x.unwrap_or(0);
                    state.width = Some(nominal + delta);
                }
                if stack.len() < 2 {
                    return Err("rmoveto 的操作数不足".to_string());
                }
                let dx = stack.remove(0);
                let dy = stack.remove(0);
                state.close_contour();
                state.x += dx;
                state.y += dy;
                state.start = ReadPoint { x: state.x, y: state.y, on_curve: true };
            }
            // rlineto
            5 => {
                while stack.len() >= 2 {
                    let dx = stack.remove(0);
                    let dy = stack.remove(0);
                    state.x += dx;
                    state.y += dy;
                    state.current.push(ReadSegment::Line {
                        to: ReadPoint { x: state.x, y: state.y, on_curve: true },
                    });
                }
            }
            // rrcurveto
            8 => {
                while stack.len() >= 6 {
                    let dx1 = stack.remove(0);
                    let dy1 = stack.remove(0);
                    let dx2 = stack.remove(0);
                    let dy2 = stack.remove(0);
                    let dx3 = stack.remove(0);
                    let dy3 = stack.remove(0);
                    let c1_x = state.x + dx1;
                    let c1_y = state.y + dy1;
                    let c2_x = c1_x + dx2;
                    let c2_y = c1_y + dy2;
                    let end_x = c2_x + dx3;
                    let end_y = c2_y + dy3;
                    state.current.push(ReadSegment::Cubic {
                        c1: ReadPoint { x: c1_x, y: c1_y, on_curve: false },
                        c2: ReadPoint { x: c2_x, y: c2_y, on_curve: false },
                        to: ReadPoint { x: end_x, y: end_y, on_curve: true },
                    });
                    state.x = end_x;
                    state.y = end_y;
                }
            }
            // callsubr
            10 => {
                let operand = stack.pop().ok_or("callsubr 缺少操作数")?;
                // 规范：操作数**加上**偏置才是真正的下标（bias 为 107/1131/32768）。
                let index = operand + local_bias;
                let subr = local_subrs.get(index as usize).ok_or("局部子程序越界")?;
                run_charstring(subr, state, local_subrs, global_subrs, local_bias, global_bias, private, depth + 1)?;
            }
            // callgsubr
            29 => {
                let operand = stack.pop().ok_or("callgsubr 缺少操作数")?;
                // 规范：操作数**加上**偏置才是真正的下标。
                let index = operand + global_bias;
                let subr = global_subrs.get(index as usize).ok_or("全局子程序越界")?;
                run_charstring(subr, state, local_subrs, global_subrs, local_bias, global_bias, private, depth + 1)?;
            }
            // return
            11 => return Ok(()),
            // endchar
            14 => {
                state.close_contour();
                return Ok(());
            }
            // 其余算子（提示、栈运算等）本夹具不用：忽略并清栈。
            _ => stack.clear(),
        }
    }
    Ok(())
}

// --------------------------------------------------------------- sfnt 解析

/// 一份 sfnt 容器（TTF / OTTO）。
#[derive(Clone, Debug)]
pub struct ReadSfnt {
    /// `sfntVersion`。
    pub sfnt_version: u32,
    /// 表目录：`标签 -> 数据`。
    pub tables: BTreeMap<String, Vec<u8>>,
}

impl ReadSfnt {
    /// 取一张表。
    pub fn table(&self, tag: &str) -> Result<&[u8], String> {
        self.tables
            .get(tag)
            .map(|data| data.as_slice())
            .ok_or_else(|| format!("字体里没有 {tag} 表"))
    }
}

/// 解析 sfnt 容器。
pub fn parse_sfnt(data: &[u8]) -> Result<ReadSfnt, String> {
    let sfnt_version = read_u32(data, 0)?;
    let num_tables = usize::from(read_u16(data, 4)?);
    let mut tables = BTreeMap::new();
    for index in 0..num_tables {
        let base = 12 + index * 16;
        let tag_bytes = data.get(base..base + 4).ok_or("表目录越界")?;
        let tag = String::from_utf8_lossy(tag_bytes).to_string();
        let offset = usize::try_from(read_u32(data, base + 8)?).map_err(|_| "表偏移过大")?;
        let length = usize::try_from(read_u32(data, base + 12)?).map_err(|_| "表长度过大")?;
        let bytes = data.get(offset..offset + length).ok_or(format!("{tag} 表越界"))?;
        tables.insert(tag, bytes.to_vec());
    }
    Ok(ReadSfnt { sfnt_version, tables })
}

/// 从 sfnt 里解出 glyf 轮廓与步进宽度。
pub fn parse_glyf_outlines(sfnt: &ReadSfnt) -> Result<Vec<ReadGlyph>, String> {
    let head = sfnt.table("head")?;
    let index_to_loc_format = i16::from_be_bytes([read_u8(head, 50)?, read_u8(head, 51)?]);
    let loca = sfnt.table("loca")?;
    let glyf = sfnt.table("glyf")?;
    let maxp = sfnt.table("maxp")?;
    let num_glyphs = usize::from(read_u16(maxp, 4)?);
    let advances = parse_hmtx(sfnt)?;

    let mut glyphs = Vec::with_capacity(num_glyphs);
    for gid in 0..num_glyphs {
        let start = read_loca(loca, gid, index_to_loc_format)?;
        let end = read_loca(loca, gid + 1, index_to_loc_format)?;
        let contours = if end <= start {
            Vec::new()
        } else {
            let bytes = glyf.get(start..end).ok_or("glyf 数据越界")?;
            parse_simple_glyph(bytes)?
        };
        glyphs.push(ReadGlyph { advance: advances.get(gid).copied(), contours });
    }
    Ok(glyphs)
}

/// 读 `loca` 的一项。
fn read_loca(loca: &[u8], index: usize, format: i16) -> Result<usize, String> {
    match format {
        0 => Ok(usize::from(read_u16(loca, index * 2)?) * 2),
        1 => Ok(read_u32(loca, index * 4)? as usize),
        other => Err(format!("indexToLocFormat 非法：{other}")),
    }
}

/// 读 `hmtx`，返回每个字形的步进宽度。
fn parse_hmtx(sfnt: &ReadSfnt) -> Result<Vec<i32>, String> {
    let hhea = sfnt.table("hhea")?;
    let num_h_metrics = usize::from(read_u16(hhea, 34)?);
    let hmtx = sfnt.table("hmtx")?;
    let mut out = Vec::with_capacity(num_h_metrics);
    for index in 0..num_h_metrics {
        out.push(i32::from(read_u16(hmtx, index * 4)?));
    }
    Ok(out)
}

/// 解析一个 TrueType 简单字形。
fn parse_simple_glyph(data: &[u8]) -> Result<Vec<ReadContour>, String> {
    let num_contours = i16::from_be_bytes([read_u8(data, 0)?, read_u8(data, 1)?]);
    if num_contours < 0 {
        return Err("复合字形不在本读取器的范围内".to_string());
    }
    let num_contours = usize::from(num_contours as u16);
    let mut ends = Vec::with_capacity(num_contours);
    for index in 0..num_contours {
        ends.push(usize::from(read_u16(data, 10 + index * 2)?));
    }
    let instruction_length = usize::from(read_u16(data, 10 + num_contours * 2)?);
    let mut cursor = 12 + num_contours * 2 + instruction_length;

    let point_count = ends.last().map(|last| last + 1).unwrap_or(0);
    let mut flags = Vec::with_capacity(point_count);
    while flags.len() < point_count {
        let flag = read_u8(data, cursor)?;
        cursor += 1;
        flags.push(flag);
        if flag & 0x08 != 0 {
            let repeat = usize::from(read_u8(data, cursor)?);
            cursor += 1;
            for _ in 0..repeat {
                if flags.len() >= point_count {
                    break;
                }
                flags.push(flag);
            }
        }
    }

    let mut x_deltas = Vec::with_capacity(point_count);
    let mut prev = 0i32;
    for flag in &flags {
        let delta = if flag & 0x02 != 0 {
            let value = i32::from(read_u8(data, cursor)?);
            cursor += 1;
            if flag & 0x10 != 0 {
                value
            } else {
                -value
            }
        } else if flag & 0x10 != 0 {
            0
        } else {
            let value = i16::from_be_bytes([read_u8(data, cursor)?, read_u8(data, cursor + 1)?]);
            cursor += 2;
            i32::from(value)
        };
        prev += delta;
        x_deltas.push(prev);
    }
    let mut y_deltas = Vec::with_capacity(point_count);
    let mut prev = 0i32;
    for flag in &flags {
        let delta = if flag & 0x04 != 0 {
            let value = i32::from(read_u8(data, cursor)?);
            cursor += 1;
            if flag & 0x20 != 0 {
                value
            } else {
                -value
            }
        } else if flag & 0x20 != 0 {
            0
        } else {
            let value = i16::from_be_bytes([read_u8(data, cursor)?, read_u8(data, cursor + 1)?]);
            cursor += 2;
            i32::from(value)
        };
        prev += delta;
        y_deltas.push(prev);
    }

    let mut contours = Vec::with_capacity(num_contours);
    let mut start = 0usize;
    for end in &ends {
        let mut points = Vec::with_capacity(end + 1 - start);
        for index in start..=*end {
            points.push(ReadPoint {
                x: x_deltas[index],
                y: y_deltas[index],
                on_curve: flags[index] & 0x01 != 0,
            });
        }
        contours.push(points_to_contour(&points)?);
        start = end + 1;
    }
    Ok(contours)
}

/// 把 TrueType 的点列还原成线段。
fn points_to_contour(points: &[ReadPoint]) -> Result<ReadContour, String> {
    let Some(first) = points.first() else {
        return Ok(ReadContour { start: ReadPoint { x: 0, y: 0, on_curve: true }, segments: Vec::new() });
    };
    if !first.on_curve {
        return Err("轮廓的起点是曲线外点（隐含中点不在本读取器的范围内）".to_string());
    }
    let mut segments = Vec::new();
    let mut index = 0usize;
    while index < points.len() {
        let Some(next) = points.get(index + 1) else { break };
        if next.on_curve {
            segments.push(ReadSegment::Line { to: *next });
            index += 1;
        } else {
            let Some(end) = points.get(index + 2) else {
                return Err("轮廓以曲线外点结尾".to_string());
            };
            if !end.on_curve {
                return Err("有两个连续的曲线外点".to_string());
            }
            segments.push(ReadSegment::Quad { control: *next, to: *end });
            index += 2;
        }
    }
    Ok(ReadContour { start: *first, segments })
}
