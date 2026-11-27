//! P03 夹具生成器：CID-keyed CFF1 与 glyf（TrueType）两套字体，**同一套轮廓数据**。
//!
//! # 为什么自己写字节
//!
//! 本机没有任何真实的 CFF 字体（`C:\Windows\Fonts` 里的 `.ttc` 全是 glyf 轮廓，
//! 全盘 `.otf` 零结果），所以「拿一份真字体当参照」这条路是断的。这里按
//! Adobe CFF 规范（CFF1）逐字节拼出夹具，再用一份**独立写出来的最小结构读取器**
//! （`qa_m3_p03_reader.rs`）回头验证这份字节确实符合规范。
//!
//! # DICT 算子编号（这份夹具的唯一权威口径）
//!
//! 编号以 Adobe CFF 规范 Table 9（Top DICT）与 Table 23（Private DICT）为准，
//! 并与三个互相独立的实现交叉核对过（fontTools `cffLib`、Rust `read_fonts`、
//! Rust `cosmic-text` 的 `postscript/dict.rs`）：
//!
//! | 算子 | 编号 | 位置 |
//! | --- | --- | --- |
//! | `FontBBox` | 5 | Top DICT |
//! | `charset` | 15 | Top DICT |
//! | `CharStrings` | 17 | Top DICT |
//! | `ROS` | **12 30** | Top DICT（CID-keyed 必备） |
//! | `CIDFontVersion` | **12 31** | Top DICT（CID-keyed） |
//! | `FDArray` | **12 36** | Top DICT（CID-keyed） |
//! | `FDSelect` | **12 37** | Top DICT（CID-keyed） |
//! | `Subrs` | 19 | Private DICT |
//! | `defaultWidthX` | 20 | Private DICT |
//! | `nominalWidthX` | 21 | Private DICT |
//!
//! 两处容易记错的地方，这里写死：
//!
//! - **`ROS` 是 `12 30`，`CIDFontVersion` 是 `12 31`**——两者不能互换；
//! - **不存在 `CIDFontResources` 这个算子**（三个实现里都查不到这个名字）。
//!   CID 字体的「资源」指的是 `FDArray` + `FDSelect` + `CharStrings` 这一组结构。
//!
//! # 轮廓数据为什么能「逐像素一致」
//!
//! 坐标全是整数（upem = 1000）：glyf 侧是 F2Dot14 定点、TrueType 二次曲线，
//! CFF 侧是 Type 2 算子的整数增量、同样是二次曲线。同一组整数在两边都**精确**
//! 可表示，所以「两份字体的同一个字渲染出来逐像素相同」是可以被证伪的断言，
//! 而不是靠舍入误差蒙混过去的。

// ------------------------------------------------------------------ 数据模型

/// 轮廓点（字体单位，y 向上）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Point {
    /// x 坐标（字体单位）。
    pub x: i32,
    /// y 坐标（字体单位）。
    pub y: i32,
}

impl Point {
    /// 造一个点。
    pub const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }
}

/// 轮廓上的一段。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Segment {
    /// 直线段：从当前点走到 `to`。
    Line {
        /// 终点。
        to: Point,
    },
    /// 二次曲线段：控制点 `control`，终点 `to`。
    Quad {
        /// 控制点。
        control: Point,
        /// 终点。
        to: Point,
    },
    /// 调用本 FD 私有的局部子程序（子程序内部用绝对坐标描述）。
    CallLocalSubr {
        /// 子程序编号（在该 FD 的局部子程序表里的下标）。
        index: usize,
    },
    /// 调用全局子程序（子程序内部用绝对坐标描述）。
    CallGlobalSubr {
        /// 子程序编号（全局子程序表里的下标）。
        index: usize,
    },
}

/// 一条轮廓。**不写显式的闭合线段**——两种格式都是隐式闭合的，
/// 这样 glyf 的点列与 CFF 的算子序列才能一一对上。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Contour {
    /// 起点（必须是曲线上的点）。
    pub start: Point,
    /// 依次相接的线段。
    pub segments: Vec<Segment>,
}

/// 一个字形。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Glyph {
    /// 步进宽度（字体单位）。
    pub advance: u16,
    /// 轮廓列表。
    pub contours: Vec<Contour>,
}

/// 一个子程序（局部或全局）。段用**绝对坐标**描述，
/// 相对增量由调用点的当前位置决定——本夹具里每个子程序只被调用一次，
/// 所以「绝对坐标 + 调用点」是无歧义的。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Subr {
    /// 子程序里的线段。
    pub segments: Vec<Segment>,
}

/// 夹具的完整定义：glyf 夹具与 CFF 夹具共用这一份。
#[derive(Clone, Debug)]
pub struct FixtureSpec {
    /// `unitsPerEm`。
    pub units_per_em: u16,
    /// `hhea.ascender`。
    pub ascender: i16,
    /// `hhea.descender`（负数）。
    pub descender: i16,
    /// 家族名。
    pub family: String,
    /// 字形列表（0 号是 `.notdef`）。
    pub glyphs: Vec<Glyph>,
    /// 每个字形属于哪个 FD。
    pub glyph_fd: Vec<u16>,
    /// 每个 FD 的局部子程序。
    pub local_subrs: Vec<Vec<Subr>>,
    /// 全局子程序。
    pub global_subrs: Vec<Subr>,
    /// cmap：`(码点, 字形编号)`。
    pub cmap: Vec<(u32, u16)>,
}

/// P03 夹具的定义。
///
/// | 字形 | 字符 | FD | 内容 | 覆盖的算子 |
/// | --- | --- | --- | --- | --- |
/// | 0 | — | 0 | 方框 | `rmoveto` + `rlineto` |
/// | 1 | `A` | 0 | 三角形 | `rmoveto` + `rlineto` |
/// | 2 | `B` | 0 | 带一条二次曲线 | `rrcurveto` |
/// | 3 | `C` | 1 | 曲线画在局部子程序里 | `callsubr` |
/// | 4 | `D` | 1 | 曲线画在全局子程序里 | `callgsubr` |
///
/// FD0 **没有**局部子程序（它的 Private DICT 里没有 `Subrs` 算子），
/// FD1 有一个——这样「同一个字落在不同 FD」和「有的 FD 有子程序、有的没有」
/// 两条路径都被覆盖到。
pub fn qa_p03_spec() -> FixtureSpec {
    let p = Point::new;
    FixtureSpec {
        units_per_em: 1000,
        ascender: 800,
        descender: -200,
        family: "QaCidFixture".to_string(),
        glyphs: vec![
            Glyph {
                advance: 600,
                contours: vec![Contour {
                    start: p(60, 0),
                    segments: vec![
                        Segment::Line { to: p(540, 0) },
                        Segment::Line { to: p(540, 700) },
                        Segment::Line { to: p(60, 700) },
                    ],
                }],
            },
            Glyph {
                advance: 600,
                contours: vec![Contour {
                    start: p(100, 0),
                    segments: vec![Segment::Line { to: p(500, 0) }, Segment::Line { to: p(300, 700) }],
                }],
            },
            Glyph {
                advance: 600,
                contours: vec![Contour {
                    start: p(100, 0),
                    segments: vec![
                        Segment::Line { to: p(400, 0) },
                        Segment::Quad { control: p(700, 201), to: p(400, 402) },
                        Segment::Line { to: p(100, 402) },
                    ],
                }],
            },
            Glyph {
                advance: 600,
                contours: vec![Contour {
                    start: p(100, 0),
                    segments: vec![
                        Segment::Line { to: p(500, 0) },
                        Segment::CallLocalSubr { index: 0 },
                    ],
                }],
            },
            Glyph {
                advance: 600,
                contours: vec![Contour {
                    start: p(100, 0),
                    segments: vec![
                        Segment::Line { to: p(500, 0) },
                        Segment::CallGlobalSubr { index: 0 },
                    ],
                }],
            },
        ],
        glyph_fd: vec![0, 0, 0, 1, 1],
        local_subrs: vec![
            // FD0：没有局部子程序。
            Vec::new(),
            // FD1：一个局部子程序，画一条二次曲线再收一条直线。
            vec![Subr {
                segments: vec![
                    Segment::Quad { control: p(800, 201), to: p(500, 402) },
                    Segment::Line { to: p(100, 402) },
                ],
            }],
        ],
        global_subrs: vec![Subr {
            segments: vec![
                Segment::Quad { control: p(800, 201), to: p(200, 402) },
                Segment::Line { to: p(100, 402) },
            ],
        }],
        cmap: vec![(0x41, 1), (0x42, 2), (0x43, 3), (0x44, 4)],
    }
}

/// 把子程序调用**展开**成具体线段（glyf 侧没有子程序，必须展开）。
///
/// 展开结果同时用作「CFF 侧与 glyf 侧轮廓是否真的同一份」的对照基准。
pub fn expand_segments(spec: &FixtureSpec, fd: u16, segments: &[Segment]) -> Vec<Segment> {
    let mut out = Vec::new();
    expand_into(spec, fd, segments, 0, &mut out);
    out
}

/// 展开时的递归深度上限：夹具定义里若写成循环引用，就在这里停下（当作空段）。
const MAX_EXPAND_DEPTH: usize = 8;

fn expand_into(spec: &FixtureSpec, fd: u16, segments: &[Segment], depth: usize, out: &mut Vec<Segment>) {
    if depth > MAX_EXPAND_DEPTH {
        return;
    }
    for segment in segments {
        match *segment {
            Segment::CallLocalSubr { index } => {
                let Some(subrs) = spec.local_subrs.get(fd as usize) else { continue };
                let Some(subr) = subrs.get(index) else { continue };
                expand_into(spec, fd, &subr.segments, depth + 1, out);
            }
            Segment::CallGlobalSubr { index } => {
                let Some(subr) = spec.global_subrs.get(index) else { continue };
                expand_into(spec, fd, &subr.segments, depth + 1, out);
            }
            other => out.push(other),
        }
    }
}

// ------------------------------------------------------------- CFF 字节编码

/// CFF DICT 里的整数编码（规范 Table 4）。
fn dict_int(value: i32, out: &mut Vec<u8>) {
    if (-107..=107).contains(&value) {
        out.push((value + 139) as u8);
    } else if (108..=1131).contains(&value) {
        let rest = value - 108;
        out.push(((rest >> 8) + 247) as u8);
        out.push((rest & 0xFF) as u8);
    } else if (-1131..=-108).contains(&value) {
        let rest = -value - 108;
        out.push(((rest >> 8) + 251) as u8);
        out.push((rest & 0xFF) as u8);
    } else if (-32768..=32767).contains(&value) {
        out.push(28);
        out.extend_from_slice(&(value as i16).to_be_bytes());
    } else {
        out.push(29);
        out.extend_from_slice(&((i64::from(value)) << 16).to_be_bytes());
    }
}

/// CFF DICT 里的实数编码（规范 Table 4 的 `b0 = 30`）。
///
/// 只支持 `0 <= value < 1` 且最多 6 位小数——本夹具只需要 `0.001`。
fn dict_real(value: f64, out: &mut Vec<u8>) {
    assert!((0.0..1.0).contains(&value), "实数编码只覆盖 [0, 1)");
    let text = format!("{value:.6}");
    let text = text.trim_end_matches('0');
    let text = text.trim_end_matches('.');
    let mut nibbles: Vec<u8> = Vec::new();
    for ch in text.chars() {
        match ch {
            '0'..='9' => nibbles.push(ch as u8 - b'0'),
            '.' => nibbles.push(10),
            _ => panic!("实数编码不支持的字符：{ch}"),
        }
    }
    nibbles.push(15);
    out.push(30);
    let mut index = 0;
    while index < nibbles.len() {
        let high = nibbles[index];
        let low = if index + 1 < nibbles.len() { nibbles[index + 1] } else { 15 };
        out.push((high << 4) | low);
        index += 2;
    }
}

/// CFF1 的 INDEX：`count(Card16)` + `offSize(Card8)` + `(count + 1)` 个偏移 + 数据。
///
/// 偏移是相对于「偏移数组最后一个字节」计算的（规范：第一个偏移恒为 1，
/// 指向数据区的第一个字节）。
fn cff_index(items: &[Vec<u8>]) -> Vec<u8> {
    if items.is_empty() {
        return vec![0, 0];
    }
    let mut ends: Vec<usize> = Vec::with_capacity(items.len() + 1);
    let mut acc = 1usize;
    ends.push(acc);
    for item in items {
        acc += item.len();
        ends.push(acc);
    }
    let last = *ends.last().unwrap_or(&1);
    let off_size = if last <= 0xFF {
        1
    } else if last <= 0xFFFF {
        2
    } else if last <= 0xFF_FFFF {
        3
    } else {
        4
    };
    let mut out = Vec::new();
    out.extend_from_slice(&(items.len() as u16).to_be_bytes());
    out.push(off_size as u8);
    for end in &ends {
        let bytes = (*end as u32).to_be_bytes();
        out.extend_from_slice(&bytes[4 - off_size..]);
    }
    for item in items {
        out.extend_from_slice(item);
    }
    out
}

/// Type 2 charstring 里的整数编码：与 DICT 整数同构，只是没有 16.16 定长形式。
fn cs_int(value: i32, out: &mut Vec<u8>) {
    assert!((-32768..=32767).contains(&value), "charstring 整数超出范围：{value}");
    dict_int(value, out);
}

// Type 2 charstring 算子编号（规范 Table 6 / Type 2 规范）。
const OP_RLINETO: u8 = 5;
const OP_RRCURVETO: u8 = 8;
const OP_CALLSUBR: u8 = 10;
const OP_RETURN: u8 = 11;
const OP_ENDCHAR: u8 = 14;
const OP_RMOVETO: u8 = 21;
const OP_CALLGSUBR: u8 = 29;

/// Type 2 charstring 的构造器：维护当前点。
struct CharString {
    /// 已编码的字节。
    bytes: Vec<u8>,
    /// 当前点。
    cur: Point,
}

impl CharString {
    /// 新建一个 charstring，当前点在原点。
    fn new() -> Self {
        Self { bytes: Vec::new(), cur: Point::new(0, 0) }
    }

    /// `rmoveto`；`width` 只在第一次调用时给出（宽度是第一个清栈算子的额外操作数）。
    fn moveto(&mut self, to: Point, width: Option<i32>) {
        if let Some(width) = width {
            cs_int(width, &mut self.bytes);
        }
        cs_int(to.x - self.cur.x, &mut self.bytes);
        cs_int(to.y - self.cur.y, &mut self.bytes);
        self.bytes.push(OP_RMOVETO);
        self.cur = to;
    }

    /// `rlineto`。
    fn lineto(&mut self, to: Point) {
        cs_int(to.x - self.cur.x, &mut self.bytes);
        cs_int(to.y - self.cur.y, &mut self.bytes);
        self.bytes.push(OP_RLINETO);
        self.cur = to;
    }

    /// `rrcurveto`（**三次**贝塞尔：两个控制点 + 终点）。
    ///
    /// Type 2 的曲线是三次的，而轮廓数据（以及 TrueType 那边）是二次的，
    /// 所以这里先做二次→三次的换算。换算必须整除，否则夹具就不是「精确可表示」的。
    fn curveto(&mut self, control: Point, to: Point) {
        let (c1, c2) = quad_to_cubic(self.cur, control, to);
        cs_int(c1.x - self.cur.x, &mut self.bytes);
        cs_int(c1.y - self.cur.y, &mut self.bytes);
        cs_int(c2.x - c1.x, &mut self.bytes);
        cs_int(c2.y - c1.y, &mut self.bytes);
        cs_int(to.x - c2.x, &mut self.bytes);
        cs_int(to.y - c2.y, &mut self.bytes);
        self.bytes.push(OP_RRCURVETO);
        self.cur = to;
    }

    /// `callsubr`。
    fn call_subr(&mut self, index: usize, bias: i32) {
        // 操作数是带偏置的索引：规范要求「操作数加上偏置」才是真正的下标，
        // 所以写进文件里的是 index - bias（下标 0 在偏置 107 时写成 -107）。
        // 写成 index + bias 是最常见的错法，字体工具链会直接报「子程序越界」。
        cs_int(index as i32 - bias, &mut self.bytes);
        self.bytes.push(OP_CALLSUBR);
    }

    /// `callgsubr`。
    fn call_gsubr(&mut self, index: usize, bias: i32) {
        // 偏置口径与 callsubr 相同。
        cs_int(index as i32 - bias, &mut self.bytes);
        self.bytes.push(OP_CALLGSUBR);
    }

    /// `endchar`。
    fn endchar(&mut self) {
        self.bytes.push(OP_ENDCHAR);
    }
}

/// 二次贝塞尔 → 三次贝塞尔（Type 2 的 `rrcurveto` 是三次的）。
///
/// `c1 = p0 + 2/3 (q - p0)`、`c2 = p3 + 2/3 (q - p3)`；两个换算必须整除，
/// 夹具的数据就是照这个约束挑的。
fn quad_to_cubic(p0: Point, q: Point, p3: Point) -> (Point, Point) {
    assert_eq!((q.x - p0.x) % 3, 0, "控制点横向偏移必须是 3 的倍数：{p0:?} {q:?}");
    assert_eq!((q.y - p0.y) % 3, 0, "控制点纵向偏移必须是 3 的倍数：{p0:?} {q:?}");
    assert_eq!((q.x - p3.x) % 3, 0, "控制点横向偏移必须是 3 的倍数：{p3:?} {q:?}");
    assert_eq!((q.y - p3.y) % 3, 0, "控制点纵向偏移必须是 3 的倍数：{p3:?} {q:?}");
    let c1 = Point::new(p0.x + (q.x - p0.x) * 2 / 3, p0.y + (q.y - p0.y) * 2 / 3);
    let c2 = Point::new(p3.x + (q.x - p3.x) * 2 / 3, p3.y + (q.y - p3.y) * 2 / 3);
    (c1, c2)
}

/// 子程序调用的偏置（bias）：取决于子程序表的长度（Type 2 规范）。
fn subr_bias(count: usize) -> i32 {
    if count < 1240 {
        107
    } else if count < 33_900 {
        1131
    } else {
        32768
    }
}

/// 一个字形编译出来的 charstring，以及它对子程序的调用记录。
struct BuiltGlyph {
    /// charstring 字节。
    program: Vec<u8>,
    /// 对局部子程序的调用：`(FD, 子程序编号, 调用点)`。
    local_calls: Vec<(u16, usize, Point)>,
    /// 对全局子程序的调用：`(子程序编号, 调用点)`。
    global_calls: Vec<(usize, Point)>,
}

/// 把一个���形编译成 Type 2 charstring。
fn build_glyph_program(spec: &FixtureSpec, gid: usize) -> BuiltGlyph {
    let glyph = &spec.glyphs[gid];
    let fd = spec.glyph_fd[gid];
    let local_bias = subr_bias(spec.local_subrs[fd as usize].len());
    let global_bias = subr_bias(spec.global_subrs.len());
    let mut cs = CharString::new();
    let mut local_calls = Vec::new();
    let mut global_calls = Vec::new();
    let mut first = true;
    for contour in &glyph.contours {
        let width = if first { Some(i32::from(glyph.advance)) } else { None };
        cs.moveto(contour.start, width);
        first = false;
        for segment in &contour.segments {
            match *segment {
                Segment::Line { to } => cs.lineto(to),
                Segment::Quad { control, to } => cs.curveto(control, to),
                Segment::CallLocalSubr { index } => {
                    local_calls.push((fd, index, cs.cur));
                    cs.call_subr(index, local_bias);
                }
                Segment::CallGlobalSubr { index } => {
                    global_calls.push((index, cs.cur));
                    cs.call_gsubr(index, global_bias);
                }
            }
        }
    }
    cs.endchar();
    BuiltGlyph { program: cs.bytes, local_calls, global_calls }
}

/// 把一个子程序编译成 charstring：相对增量按调用点的当前位置算。
fn build_subr_program(subr: &Subr, at: Point) -> Vec<u8> {
    let mut cs = CharString::new();
    cs.cur = at;
    for segment in &subr.segments {
        match *segment {
            Segment::Line { to } => cs.lineto(to),
            Segment::Quad { control, to } => cs.curveto(control, to),
            Segment::CallLocalSubr { .. } | Segment::CallGlobalSubr { .. } => {
                panic!("本夹具的子程序里不再嵌套调用")
            }
        }
    }
    cs.bytes.push(OP_RETURN);
    cs.bytes
}

/// CFF1 顶层结构里的交叉引用位置。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
struct Refs {
    /// charset 的绝对偏移。
    charset: u32,
    /// FDSelect 的绝对偏移。
    fdselect: u32,
    /// CharStrings INDEX 的绝对偏移。
    charstrings: u32,
    /// FDArray INDEX 的绝对偏移。
    fdarray: u32,
    /// 每个 FD 的 Private DICT 绝对偏移。
    fd_private: [u32; 2],
    /// 每个 FD 的 Private DICT 长度。
    fd_private_size: [u32; 2],
    /// 每个 FD 的局部子程序 INDEX 相对其 Private DICT 起点的偏移。
    fd_subrs: [u32; 2],
}

/// 夹具里 FD 的个数。
const NUM_FDS: usize = 2;

/// Top DICT 的字节。
fn top_dict_bytes(spec: &FixtureSpec, refs: &Refs, with_font_matrix: bool) -> Vec<u8> {
    let mut dict = Vec::new();
    // FontBBox (5)
    let (x_min, y_min, x_max, y_max) = spec_bbox(spec);
    for value in [x_min, y_min, x_max, y_max] {
        dict_int(value, &mut dict);
    }
    dict.push(5);
    // charset (15)
    dict_int(refs.charset as i32, &mut dict);
    dict.push(15);
    // CharStrings (17)
    dict_int(refs.charstrings as i32, &mut dict);
    dict.push(17);
    // ROS (12 30)：registry SID、order SID、supplement
    dict_int(391, &mut dict);
    dict_int(392, &mut dict);
    dict_int(0, &mut dict);
    dict.push(12);
    dict.push(30);
    // CIDFontVersion (12 31)
    dict_int(1, &mut dict);
    dict.push(12);
    dict.push(31);
    // FDArray (12 36)
    dict_int(refs.fdarray as i32, &mut dict);
    dict.push(12);
    dict.push(36);
    // FDSelect (12 37)
    dict_int(refs.fdselect as i32, &mut dict);
    dict.push(12);
    dict.push(37);
    if with_font_matrix {
        // FontMatrix (12 7)：[0.001 0 0 0.001 0 0]
        dict_real(0.001, &mut dict);
        for _ in 0..2 {
            dict_int(0, &mut dict);
        }
        dict_real(0.001, &mut dict);
        for _ in 0..2 {
            dict_int(0, &mut dict);
        }
        dict.push(12);
        dict.push(7);
    }
    dict
}

/// FD 的 Font DICT：只有 `Private`（size, offset）。
fn font_dict_bytes(private_size: u32, private_offset: u32) -> Vec<u8> {
    let mut dict = Vec::new();
    dict_int(private_size as i32, &mut dict);
    dict_int(private_offset as i32, &mut dict);
    dict.push(18);
    dict
}

/// Private DICT：`defaultWidthX` + `nominalWidthX`（+ 有局部子程序时的 `Subrs`）。
fn private_dict_bytes(subrs_offset: u32, has_subrs: bool) -> Vec<u8> {
    let mut dict = Vec::new();
    dict_int(0, &mut dict); // defaultWidthX = 0
    dict.push(20);
    dict_int(0, &mut dict); // nominalWidthX = 0
    dict.push(21);
    if has_subrs {
        dict_int(subrs_offset as i32, &mut dict);
        dict.push(19); // Subrs
    }
    dict
}

/// charset（format 0）：CID 与 GID 同号（Adobe-Identity-0 顺序）。
fn charset_bytes(spec: &FixtureSpec) -> Vec<u8> {
    let mut out = vec![0u8];
    for gid in 1..spec.glyphs.len() {
        out.extend_from_slice(&(gid as u16).to_be_bytes());
    }
    out
}

/// FDSelect（format 3）：`format(1) + nRanges(2) + (first(2), fd(1))×n + sentinel(2)`。
fn fdselect_bytes(spec: &FixtureSpec) -> Vec<u8> {
    let mut ranges: Vec<(u16, u8)> = Vec::new();
    for (gid, &fd) in spec.glyph_fd.iter().enumerate() {
        match ranges.last_mut() {
            Some((_, last_fd)) if *last_fd == fd as u8 => {}
            _ => ranges.push((gid as u16, fd as u8)),
        }
    }
    let mut out = vec![3u8];
    out.extend_from_slice(&(ranges.len() as u16).to_be_bytes());
    for (first, fd) in &ranges {
        out.extend_from_slice(&first.to_be_bytes());
        out.push(*fd);
    }
    out.extend_from_slice(&(spec.glyphs.len() as u16).to_be_bytes());
    out
}

/// 全部字形的包围盒。
fn spec_bbox(spec: &FixtureSpec) -> (i32, i32, i32, i32) {
    let mut bounds = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    for (gid, glyph) in spec.glyphs.iter().enumerate() {
        let fd = spec.glyph_fd[gid];
        for contour in &glyph.contours {
            let mut points = vec![contour.start];
            let expanded = expand_segments(spec, fd, &contour.segments);
            for segment in expanded {
                match segment {
                    Segment::Line { to } => points.push(to),
                    Segment::Quad { control, to } => {
                        points.push(control);
                        points.push(to);
                    }
                    Segment::CallLocalSubr { .. } | Segment::CallGlobalSubr { .. } => {}
                }
            }
            for point in points {
                bounds.0 = bounds.0.min(point.x);
                bounds.1 = bounds.1.min(point.y);
                bounds.2 = bounds.2.max(point.x);
                bounds.3 = bounds.3.max(point.y);
            }
        }
    }
    if bounds.0 > bounds.2 {
        (0, 0, 0, 0)
    } else {
        bounds
    }
}

/// 拼出一份完整的 CID-keyed CFF1。
fn assemble_cff(spec: &FixtureSpec, refs: &Refs, with_font_matrix: bool) -> (Vec<u8>, Refs) {
    let built: Vec<BuiltGlyph> = (0..spec.glyphs.len()).map(|gid| build_glyph_program(spec, gid)).collect();

    // 局部子程序：按 (FD, 编号) 找它的调用点。
    let mut local_programs: Vec<Vec<Vec<u8>>> = vec![Vec::new(); NUM_FDS];
    for (fd, index, at) in built.iter().flat_map(|glyph| glyph.local_calls.iter()) {
        let subr = &spec.local_subrs[*fd as usize][*index];
        local_programs[*fd as usize].push(build_subr_program(subr, *at));
    }
    // 全局子程序：同理。
    let mut global_programs: Vec<Vec<u8>> = Vec::new();
    for (index, at) in built.iter().flat_map(|glyph| glyph.global_calls.iter()) {
        global_programs.push(build_subr_program(&spec.global_subrs[*index], *at));
    }

    let mut out = Vec::new();
    // Header：major=1、minor=0、hdrSize=4、offSize=4。
    out.extend_from_slice(&[1, 0, 4, 4]);
    // Name INDEX
    out.extend(cff_index(&[spec.family.as_bytes().to_vec()]));
    // Top DICT INDEX
    out.extend(cff_index(&[top_dict_bytes(spec, refs, with_font_matrix)]));
    // String INDEX（自定义字符串从 SID 391 开始）
    out.extend(cff_index(&[b"Adobe".to_vec(), b"Identity".to_vec()]));
    // Global Subr INDEX
    out.extend(cff_index(&global_programs));

    let charset_offset = out.len() as u32;
    out.extend(charset_bytes(spec));

    let fdselect_offset = out.len() as u32;
    out.extend(fdselect_bytes(spec));

    let charstrings_offset = out.len() as u32;
    let programs: Vec<Vec<u8>> = built.iter().map(|glyph| glyph.program.clone()).collect();
    out.extend(cff_index(&programs));

    let fdarray_offset = out.len() as u32;
    let font_dicts: Vec<Vec<u8>> = (0..NUM_FDS)
        .map(|fd| font_dict_bytes(refs.fd_private_size[fd], refs.fd_private[fd]))
        .collect();
    out.extend(cff_index(&font_dicts));

    // 每个 FD 的 Private DICT 与局部子程序 INDEX。
    let mut private_offset = [0u32; NUM_FDS];
    let mut private_size = [0u32; NUM_FDS];
    let mut subrs_offset = [0u32; NUM_FDS];
    for fd in 0..NUM_FDS {
        private_offset[fd] = out.len() as u32;
        let has_subrs = !local_programs[fd].is_empty();
        let bytes = private_dict_bytes(refs.fd_subrs[fd], has_subrs);
        private_size[fd] = bytes.len() as u32;
        out.extend(bytes);
        if has_subrs {
            subrs_offset[fd] = out.len() as u32 - private_offset[fd];
            out.extend(cff_index(&local_programs[fd]));
        }
    }

    let new_refs = Refs {
        charset: charset_offset,
        fdselect: fdselect_offset,
        charstrings: charstrings_offset,
        fdarray: fdarray_offset,
        fd_private: private_offset,
        fd_private_size: private_size,
        fd_subrs: subrs_offset,
    };
    (out, new_refs)
}

/// 拼出一份完整的 CID-keyed CFF1。
///
/// 布局：`Header → Name INDEX → Top DICT INDEX → String INDEX → Global Subr INDEX
/// → charset → FDSelect → CharStrings INDEX → FDArray INDEX → 各 FD 的 Private DICT
/// 与 Local Subr INDEX`。
pub fn build_cid_cff() -> Vec<u8> {
    build_cid_cff_with(false)
}

/// 拼出一份 CID-keyed CFF1，且 Top DICT 里**显式**写出 `FontMatrix`（用实数编码）。
///
/// 规范里 `FontMatrix` 的缺省值就是 `[0.001 0 0 0.001 0 0]`，所以这个变体与
/// [`build_cid_cff`] 的 upem 完全一致——差别只在「DICT 里出现实数」。
pub fn build_cid_cff_with_font_matrix() -> Vec<u8> {
    build_cid_cff_with(true)
}

fn build_cid_cff_with(with_font_matrix: bool) -> Vec<u8> {
    let spec = qa_p03_spec();
    let mut refs = Refs::default();
    for _ in 0..16 {
        let (bytes, new_refs) = assemble_cff(&spec, &refs, with_font_matrix);
        if new_refs == refs {
            return bytes;
        }
        refs = new_refs;
    }
    panic!("CFF 夹具的偏移布局没有收敛");
}

// ------------------------------------------------------------ sfnt 容器编码

/// 一张 sfnt 表。
type SfntTable = ([u8; 4], Vec<u8>);

/// 表校验和：按大端 u32 逐个累加，尾部不足 4 字节按 0 补齐。
fn table_checksum(data: &[u8]) -> u32 {
    let mut sum: u32 = 0;
    let mut chunks = data.chunks_exact(4);
    for chunk in &mut chunks {
        sum = sum.wrapping_add(u32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
    }
    let rest = chunks.remainder();
    if !rest.is_empty() {
        let mut last = [0u8; 4];
        last[..rest.len()].copy_from_slice(rest);
        sum = sum.wrapping_add(u32::from_be_bytes(last));
    }
    sum
}

/// 拼一个 sfnt 容器（TTF / OTTO）。
fn build_sfnt(sfnt_version: u32, mut tables: Vec<SfntTable>) -> Vec<u8> {
    tables.sort_by(|a, b| a.0.cmp(&b.0));
    let num_tables = tables.len();
    let entry_selector = if num_tables == 0 {
        0usize
    } else {
        (usize::BITS - 1 - num_tables.leading_zeros()) as usize
    };
    let search_range = 16usize << entry_selector;
    let range_shift = num_tables * 16 - search_range;

    let mut out: Vec<u8> = Vec::new();
    out.extend_from_slice(&sfnt_version.to_be_bytes());
    out.extend_from_slice(&(num_tables as u16).to_be_bytes());
    out.extend_from_slice(&(search_range as u16).to_be_bytes());
    out.extend_from_slice(&(entry_selector as u16).to_be_bytes());
    out.extend_from_slice(&(range_shift as u16).to_be_bytes());

    let mut offsets: Vec<usize> = Vec::with_capacity(num_tables);
    let mut cursor = out.len() + num_tables * 16;
    for (_, data) in &tables {
        offsets.push(cursor);
        cursor += data.len();
        cursor = (cursor + 3) & !3;
    }
    for (index, (tag, data)) in tables.iter().enumerate() {
        out.extend_from_slice(tag);
        out.extend_from_slice(&table_checksum(data).to_be_bytes());
        out.extend_from_slice(&(offsets[index] as u32).to_be_bytes());
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    }
    for (index, (_, data)) in tables.iter().enumerate() {
        while out.len() < offsets[index] {
            out.push(0);
        }
        out.extend_from_slice(data);
    }
    // 回填 head 表的 checkSumAdjustment（0xB1B0AFBA - 整个文件的校验和）。
    if let Some(position) = tables.iter().position(|(tag, _)| tag == b"head") {
        let adjustment = 0xB1B0_AFBAu32.wrapping_sub(table_checksum(&out));
        let at = offsets[position] + 8;
        out[at..at + 4].copy_from_slice(&adjustment.to_be_bytes());
    }
    out
}

/// `head` 表（54 字节）。
fn head_table(units_per_em: u16, index_to_loc_format: i16, bbox: (i32, i32, i32, i32)) -> Vec<u8> {
    let mut table = Vec::new();
    table.extend_from_slice(&0x0001_0000u32.to_be_bytes()); // version
    table.extend_from_slice(&0x0001_0000u32.to_be_bytes()); // fontRevision
    table.extend_from_slice(&0u32.to_be_bytes()); // checkSumAdjustment（后面回填）
    table.extend_from_slice(&0x5F0F_3CF5u32.to_be_bytes()); // magicNumber
    table.extend_from_slice(&0u16.to_be_bytes()); // flags
    table.extend_from_slice(&units_per_em.to_be_bytes());
    table.extend_from_slice(&0u64.to_be_bytes()); // created
    table.extend_from_slice(&0u64.to_be_bytes()); // modified
    for value in [bbox.0, bbox.1, bbox.2, bbox.3] {
        table.extend_from_slice(&(value as i16).to_be_bytes());
    }
    table.extend_from_slice(&0u16.to_be_bytes()); // macStyle
    table.extend_from_slice(&8u16.to_be_bytes()); // lowestRecPPEM
    table.extend_from_slice(&2i16.to_be_bytes()); // fontDirectionHint
    table.extend_from_slice(&index_to_loc_format.to_be_bytes());
    table.extend_from_slice(&0i16.to_be_bytes()); // glyphDataFormat
    table
}

/// `hhea` 表（36 字节）。
fn hhea_table(spec: &FixtureSpec, advances: &[u16]) -> Vec<u8> {
    let max_advance = advances.iter().copied().max().unwrap_or(0);
    let mut table = Vec::new();
    table.extend_from_slice(&0x0001_0000u32.to_be_bytes());
    table.extend_from_slice(&spec.ascender.to_be_bytes());
    table.extend_from_slice(&spec.descender.to_be_bytes());
    table.extend_from_slice(&0i16.to_be_bytes()); // lineGap
    table.extend_from_slice(&max_advance.to_be_bytes());
    table.extend_from_slice(&0i16.to_be_bytes()); // minLeftSideBearing
    table.extend_from_slice(&0i16.to_be_bytes()); // minRightSideBearing
    table.extend_from_slice(&(max_advance as i16).to_be_bytes()); // xMaxExtent
    table.extend_from_slice(&1i16.to_be_bytes()); // caretSlopeRise
    table.extend_from_slice(&0i16.to_be_bytes()); // caretSlopeRun
    table.extend_from_slice(&0i16.to_be_bytes()); // caretOffset
    table.extend_from_slice(&[0u8; 8]); // 保留
    table.extend_from_slice(&0i16.to_be_bytes()); // metricDataFormat
    table.extend_from_slice(&(advances.len() as u16).to_be_bytes());
    table
}

/// `hmtx` 表。
///
/// **左边界 bearing 必须等于字形的 `xMin`**：TrueType 的字形数据是绝对的，
/// 而 `hmtx` 的 lsb 会被用来把轮廓挪到正确的位置上（fontTools 就是这么做的：
/// `offset = lsb - xMin`）。lsb 写错，轮廓就会被整体平移。
fn hmtx_table(advances: &[u16], lsbs: &[i16]) -> Vec<u8> {
    let mut table = Vec::new();
    for (advance, lsb) in advances.iter().zip(lsbs.iter()) {
        table.extend_from_slice(&advance.to_be_bytes());
        table.extend_from_slice(&lsb.to_be_bytes());
    }
    table
}

/// 每个字形的左边界 bearing（= 该字形的 `xMin`）。
fn glyph_lsbs(spec: &FixtureSpec) -> Vec<i16> {
    (0..spec.glyphs.len())
        .map(|gid| {
            let gid_bbox = glyph_bbox(spec, gid);
            gid_bbox.0 as i16
        })
        .collect()
}

/// 单个字形的包围盒。
fn glyph_bbox(spec: &FixtureSpec, gid: usize) -> (i32, i32, i32, i32) {
    let glyph = &spec.glyphs[gid];
    let fd = spec.glyph_fd[gid];
    let mut bounds = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    for contour in &glyph.contours {
        let mut points = vec![contour.start];
        for segment in expand_segments(spec, fd, &contour.segments) {
            match segment {
                Segment::Line { to } => points.push(to),
                Segment::Quad { control, to } => {
                    points.push(control);
                    points.push(to);
                }
                Segment::CallLocalSubr { .. } | Segment::CallGlobalSubr { .. } => {}
            }
        }
        for point in points {
            bounds.0 = bounds.0.min(point.x);
            bounds.1 = bounds.1.min(point.y);
            bounds.2 = bounds.2.max(point.x);
            bounds.3 = bounds.3.max(point.y);
        }
    }
    if bounds.0 > bounds.2 {
        (0, 0, 0, 0)
    } else {
        bounds
    }
}

/// `maxp` 表（版本 1.0，glyf 用）。
fn maxp_table(num_glyphs: u16, max_points: u16, max_contours: u16) -> Vec<u8> {
    let mut table = Vec::new();
    table.extend_from_slice(&0x0001_0000u32.to_be_bytes());
    table.extend_from_slice(&num_glyphs.to_be_bytes());
    table.extend_from_slice(&max_points.to_be_bytes());
    table.extend_from_slice(&max_contours.to_be_bytes());
    for _ in 0..11 {
        table.extend_from_slice(&0u16.to_be_bytes());
    }
    table
}

/// `maxp` 表（版本 0.5，CFF 用）。
fn maxp_cff_table(num_glyphs: u16) -> Vec<u8> {
    let mut table = Vec::new();
    table.extend_from_slice(&0x0000_5000u32.to_be_bytes());
    table.extend_from_slice(&num_glyphs.to_be_bytes());
    for _ in 0..13 {
        table.extend_from_slice(&0u16.to_be_bytes());
    }
    table
}

/// `cmap` 表：一张 format 4 子表（平台 3、编码 1）。
fn cmap_table(spec: &FixtureSpec) -> Vec<u8> {
    let mut entries = spec.cmap.clone();
    entries.sort_unstable();
    // 压成「码点连续且字形号也连续」的区间：这样 idDelta 一个数就够用。
    let mut segments: Vec<(u32, u32, i16)> = Vec::new();
    for (code, glyph) in entries {
        let delta = (i32::from(glyph) - code as i32) as i16;
        match segments.last_mut() {
            Some((_, end, last_delta)) if *end + 1 == code && *last_delta == delta => {
                *end = code;
            }
            _ => segments.push((code, code, delta)),
        }
    }
    segments.push((0xFFFF, 0xFFFF, 1));

    let seg_count = segments.len();
    let mut subtable = Vec::new();
    subtable.extend_from_slice(&4u16.to_be_bytes()); // format
    subtable.extend_from_slice(&0u16.to_be_bytes()); // length（后面回填）
    subtable.extend_from_slice(&0u16.to_be_bytes()); // language
    subtable.extend_from_slice(&((seg_count * 2) as u16).to_be_bytes());
    let entry_selector = (usize::BITS - 1 - seg_count.leading_zeros()) as u16;
    let search_range = 2u16 << entry_selector;
    subtable.extend_from_slice(&search_range.to_be_bytes());
    subtable.extend_from_slice(&entry_selector.to_be_bytes());
    subtable.extend_from_slice(&((seg_count as u16 * 2) - search_range).to_be_bytes());
    for (_, end, _) in &segments {
        subtable.extend_from_slice(&(*end as u16).to_be_bytes());
    }
    subtable.extend_from_slice(&0u16.to_be_bytes()); // reservedPad
    for (start, _, _) in &segments {
        subtable.extend_from_slice(&(*start as u16).to_be_bytes());
    }
    for (_, _, delta) in &segments {
        subtable.extend_from_slice(&delta.to_be_bytes());
    }
    for _ in &segments {
        subtable.extend_from_slice(&0u16.to_be_bytes()); // idRangeOffset
    }
    let length = subtable.len() as u16;
    subtable[2..4].copy_from_slice(&length.to_be_bytes());

    let mut table = Vec::new();
    table.extend_from_slice(&0u16.to_be_bytes()); // version
    table.extend_from_slice(&1u16.to_be_bytes()); // numTables
    table.extend_from_slice(&3u16.to_be_bytes()); // platformID
    table.extend_from_slice(&1u16.to_be_bytes()); // encodingID
    table.extend_from_slice(&12u32.to_be_bytes()); // offset
    table.extend_from_slice(&subtable);
    table
}

/// `name` 表（format 0，平台 3、编码 1、语言 0x409）。
fn name_table(spec: &FixtureSpec) -> Vec<u8> {
    let records: [(u16, String); 5] = [
        (1, spec.family.clone()),
        (2, "Regular".to_string()),
        (3, format!("{}; QA P03 fixture", spec.family)),
        (4, format!("{} Regular", spec.family)),
        (6, spec.family.clone()),
    ];
    let mut storage: Vec<u8> = Vec::new();
    let mut entries: Vec<(u16, u16, u16)> = Vec::new();
    for (name_id, text) in &records {
        let offset = storage.len() as u16;
        for unit in text.encode_utf16() {
            storage.extend_from_slice(&unit.to_be_bytes());
        }
        entries.push((*name_id, offset, storage.len() as u16 - offset));
    }
    let mut table = Vec::new();
    table.extend_from_slice(&0u16.to_be_bytes()); // format
    table.extend_from_slice(&(records.len() as u16).to_be_bytes());
    table.extend_from_slice(&((6 + 12 * records.len()) as u16).to_be_bytes()); // stringOffset
    for (name_id, offset, length) in &entries {
        table.extend_from_slice(&3u16.to_be_bytes()); // platformID
        table.extend_from_slice(&1u16.to_be_bytes()); // encodingID
        table.extend_from_slice(&0x0409u16.to_be_bytes()); // languageID
        table.extend_from_slice(&name_id.to_be_bytes());
        table.extend_from_slice(&length.to_be_bytes());
        table.extend_from_slice(&offset.to_be_bytes());
    }
    table.extend_from_slice(&storage);
    table
}

/// `post` 表（版本 3.0，没有字形名）。
fn post_table() -> Vec<u8> {
    let mut table = Vec::new();
    table.extend_from_slice(&0x0003_0000u32.to_be_bytes());
    table.extend_from_slice(&0i32.to_be_bytes()); // italicAngle
    table.extend_from_slice(&(-100i16).to_be_bytes()); // underlinePosition
    table.extend_from_slice(&50i16.to_be_bytes()); // underlineThickness
    table.extend_from_slice(&0u32.to_be_bytes()); // isFixedPitch
    table.extend_from_slice(&0u32.to_be_bytes()); // minMemType42
    table.extend_from_slice(&0u32.to_be_bytes()); // maxMemType42
    table.extend_from_slice(&0u32.to_be_bytes()); // minMemType1
    table.extend_from_slice(&0u32.to_be_bytes()); // maxMemType1
    table
}

/// `OS/2` 表（版本 4，96 字节）。
fn os2_table(spec: &FixtureSpec) -> Vec<u8> {
    let mut table = Vec::new();
    table.extend_from_slice(&4u16.to_be_bytes()); // version
    table.extend_from_slice(&600i16.to_be_bytes()); // xAvgCharWidth
    table.extend_from_slice(&400u16.to_be_bytes()); // usWeightClass
    table.extend_from_slice(&5u16.to_be_bytes()); // usWidthClass
    table.extend_from_slice(&0u16.to_be_bytes()); // fsType
    table.extend_from_slice(&650i16.to_be_bytes()); // ySubscriptXSize
    table.extend_from_slice(&600i16.to_be_bytes()); // ySubscriptYSize
    table.extend_from_slice(&0i16.to_be_bytes()); // ySubscriptXOffset
    table.extend_from_slice(&75i16.to_be_bytes()); // ySubscriptYOffset
    table.extend_from_slice(&650i16.to_be_bytes()); // ySuperscriptXSize
    table.extend_from_slice(&600i16.to_be_bytes()); // ySuperscriptYSize
    table.extend_from_slice(&0i16.to_be_bytes()); // ySuperscriptXOffset
    table.extend_from_slice(&350i16.to_be_bytes()); // ySuperscriptYOffset
    table.extend_from_slice(&50i16.to_be_bytes()); // yStrikeoutSize
    table.extend_from_slice(&250i16.to_be_bytes()); // yStrikeoutPosition
    table.extend_from_slice(&0i16.to_be_bytes()); // sFamilyClass
    table.extend_from_slice(&[0u8; 10]); // panose
    for _ in 0..4 {
        table.extend_from_slice(&0u32.to_be_bytes()); // ulUnicodeRange1..4
    }
    table.extend_from_slice(b"QA  "); // achVendID
    table.extend_from_slice(&0x0040u16.to_be_bytes()); // fsSelection（常规）
    let first = spec.cmap.iter().map(|(code, _)| *code).min().unwrap_or(0);
    let last = spec.cmap.iter().map(|(code, _)| *code).max().unwrap_or(0);
    table.extend_from_slice(&(first as u16).to_be_bytes());
    table.extend_from_slice(&(last as u16).to_be_bytes());
    table.extend_from_slice(&spec.ascender.to_be_bytes());
    table.extend_from_slice(&spec.descender.to_be_bytes());
    table.extend_from_slice(&0i16.to_be_bytes()); // sTypoLineGap
    table.extend_from_slice(&(spec.ascender as u16).to_be_bytes()); // usWinAscent
    table.extend_from_slice(&(-spec.descender as u16).to_be_bytes()); // usWinDescent
    table.extend_from_slice(&0u32.to_be_bytes()); // ulCodePageRange1
    table.extend_from_slice(&0u32.to_be_bytes()); // ulCodePageRange2
    table.extend_from_slice(&500i16.to_be_bytes()); // sxHeight
    table.extend_from_slice(&700i16.to_be_bytes()); // sCapHeight
    table.extend_from_slice(&0u16.to_be_bytes()); // usDefaultChar
    table.extend_from_slice(&32u16.to_be_bytes()); // usBreakChar
    table.extend_from_slice(&1u16.to_be_bytes()); // usMaxContext
    table
}

// ---------------------------------------------------------------- glyf 编码

/// 一个轮廓点（TrueType 视角）。
struct TrueTypePoint {
    /// x 坐标。
    x: i32,
    /// y 坐标。
    y: i32,
    /// 是否在曲线上。
    on_curve: bool,
}

/// 展开一个字形的轮廓点列（每个轮廓一个点列）。
fn true_type_contours(spec: &FixtureSpec, gid: usize) -> Vec<Vec<TrueTypePoint>> {
    let glyph = &spec.glyphs[gid];
    let fd = spec.glyph_fd[gid];
    let mut out = Vec::new();
    for contour in &glyph.contours {
        let mut points = vec![TrueTypePoint { x: contour.start.x, y: contour.start.y, on_curve: true }];
        let expanded = expand_segments(spec, fd, &contour.segments);
        for segment in expanded {
            match segment {
                Segment::Line { to } => points.push(TrueTypePoint { x: to.x, y: to.y, on_curve: true }),
                Segment::Quad { control, to } => {
                    points.push(TrueTypePoint { x: control.x, y: control.y, on_curve: false });
                    points.push(TrueTypePoint { x: to.x, y: to.y, on_curve: true });
                }
                Segment::CallLocalSubr { .. } | Segment::CallGlobalSubr { .. } => {}
            }
        }
        out.push(points);
    }
    out
}

/// 写一个简单字形（不含指令）。
///
/// 布局按 TrueType 规范：`numberOfContours`、`xMin/yMin/xMax/yMax`、
/// `endPtsOfContours[]`、`instructionLength`、标志字节、x 增量、y 增量。
fn encode_simple_glyph(contours: &[Vec<TrueTypePoint>]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&(contours.len() as i16).to_be_bytes());
    let mut x_min = i32::MAX;
    let mut y_min = i32::MAX;
    let mut x_max = i32::MIN;
    let mut y_max = i32::MIN;
    for contour in contours {
        for point in contour {
            x_min = x_min.min(point.x);
            y_min = y_min.min(point.y);
            x_max = x_max.max(point.x);
            y_max = y_max.max(point.y);
        }
    }
    if contours.is_empty() {
        x_min = 0;
        y_min = 0;
        x_max = 0;
        y_max = 0;
    }
    for value in [x_min, y_min, x_max, y_max] {
        out.extend_from_slice(&(value as i16).to_be_bytes());
    }
    let mut total = 0usize;
    for contour in contours {
        total += contour.len();
        out.extend_from_slice(&((total - 1) as u16).to_be_bytes());
    }
    out.extend_from_slice(&0u16.to_be_bytes()); // instructionLength

    // 标志字节与增量：标志里带上「是否短向量」「是否同号」，坐标数组里只放实际值。
    let mut flags: Vec<u8> = Vec::with_capacity(total);
    let mut x_deltas: Vec<i32> = Vec::with_capacity(total);
    let mut y_deltas: Vec<i32> = Vec::with_capacity(total);
    let mut prev_x = 0i32;
    let mut prev_y = 0i32;
    for contour in contours {
        for point in contour {
            let dx = point.x - prev_x;
            let dy = point.y - prev_y;
            prev_x = point.x;
            prev_y = point.y;
            let mut flag = if point.on_curve { 0x01 } else { 0x00 };
            if dx == 0 {
                flag |= 0x10;
            } else if (-255..=255).contains(&dx) {
                flag |= 0x02;
                if dx > 0 {
                    flag |= 0x10;
                }
            }
            if dy == 0 {
                flag |= 0x20;
            } else if (-255..=255).contains(&dy) {
                flag |= 0x04;
                if dy > 0 {
                    flag |= 0x20;
                }
            }
            flags.push(flag);
            x_deltas.push(dx);
            y_deltas.push(dy);
        }
    }
    out.extend_from_slice(&flags);
    for delta in &x_deltas {
        if *delta == 0 {
            continue;
        }
        if (-255..=255).contains(delta) {
            out.push((*delta).unsigned_abs() as u8);
        } else {
            out.extend_from_slice(&(*delta as i16).to_be_bytes());
        }
    }
    for delta in &y_deltas {
        if *delta == 0 {
            continue;
        }
        if (-255..=255).contains(delta) {
            out.push((*delta).unsigned_abs() as u8);
        } else {
            out.extend_from_slice(&(*delta as i16).to_be_bytes());
        }
    }
    out
}

/// 拼一份 glyf 轮廓的 TrueType 字体（`sfntVersion = 0x00010000`）。
pub fn build_glyf_font() -> Vec<u8> {
    let spec = qa_p03_spec();
    let advances: Vec<u16> = spec.glyphs.iter().map(|glyph| glyph.advance).collect();

    // glyf + loca
    let mut glyf = Vec::new();
    let mut loca: Vec<u32> = Vec::new();
    let mut max_points = 0u16;
    let mut max_contours = 0u16;
    for gid in 0..spec.glyphs.len() {
        loca.push(glyf.len() as u32);
        let contours = true_type_contours(&spec, gid);
        max_points = max_points.max(contours.iter().map(|c| c.len()).sum::<usize>() as u16);
        max_contours = max_contours.max(contours.len() as u16);
        let mut bytes = encode_simple_glyph(&contours);
        if bytes.len() % 2 == 1 {
            bytes.push(0);
        }
        glyf.extend(bytes);
    }
    loca.push(glyf.len() as u32);
    let mut loca_bytes = Vec::new();
    for offset in &loca {
        loca_bytes.extend_from_slice(&offset.to_be_bytes());
    }

    let bbox = spec_bbox(&spec);
    let lsbs = glyph_lsbs(&spec);
    let tables: Vec<SfntTable> = vec![
        (*b"OS/2", os2_table(&spec)),
        (*b"cmap", cmap_table(&spec)),
        (*b"glyf", glyf),
        (*b"head", head_table(spec.units_per_em, 1, bbox)),
        (*b"hhea", hhea_table(&spec, &advances)),
        (*b"hmtx", hmtx_table(&advances, &lsbs)),
        (*b"loca", loca_bytes),
        (*b"maxp", maxp_table(spec.glyphs.len() as u16, max_points, max_contours)),
        (*b"name", name_table(&spec)),
        (*b"post", post_table()),
    ];
    build_sfnt(0x0001_0000, tables)
}

/// 拼一份 OTTO 字体（`sfntVersion = 'OTTO'`，轮廓放在 `CFF ` 表里）。
pub fn build_otto_font() -> Vec<u8> {
    let spec = qa_p03_spec();
    let advances: Vec<u16> = spec.glyphs.iter().map(|glyph| glyph.advance).collect();
    let bbox = spec_bbox(&spec);
    let lsbs = glyph_lsbs(&spec);
    let tables: Vec<SfntTable> = vec![
        (*b"CFF ", build_cid_cff()),
        (*b"OS/2", os2_table(&spec)),
        (*b"cmap", cmap_table(&spec)),
        (*b"head", head_table(spec.units_per_em, 0, bbox)),
        (*b"hhea", hhea_table(&spec, &advances)),
        (*b"hmtx", hmtx_table(&advances, &lsbs)),
        (*b"maxp", maxp_cff_table(spec.glyphs.len() as u16)),
        (*b"name", name_table(&spec)),
        (*b"post", post_table()),
    ];
    build_sfnt(0x4F54_544F, tables)
}
