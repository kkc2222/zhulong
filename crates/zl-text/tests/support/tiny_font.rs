//! 程序化生成的最小 TrueType 字体：测试夹具 `tests/fixtures/tiny.ttf` 的来源。
//!
//! 纯 Rust、零依赖，按 OpenType 规范逐字节拼出 `head/hhea/maxp/hmtx/cmap/loca/glyf/kern/name`，
//! 不包含任何第三方字体的数据，所以没有许可问题。字形只有 8 个，但覆盖了
//! 解析器的全部路径：带二次曲线的简单字形、短坐标增量编码、复合字形（偏移 / 缩放 / 两层嵌套 / 点匹配）、
//! `kern` 格式 0、cmap 格式 4。
//!
//! 重新生成夹具文件：`cargo run -p zl-text --example gen_tiny_fixture`。

/// 一条轮廓：`(x, y, 是否在曲线上)`，坐标为字体单位、y 向上。
pub type Contour = Vec<(i16, i16, bool)>;

/// 一个字形的定义。
pub enum GlyphDef {
    /// 没有轮廓，只有步进。
    Empty {
        /// 步进（字体单位）。
        advance: u16,
    },
    /// 简单字形：若干条轮廓。
    Simple {
        /// 步进（字体单位）。
        advance: u16,
        /// 轮廓列表；外圈与内圈方向相反即成孔。
        contours: Vec<Contour>,
    },
    /// 复合字形：若干部件。
    Composite {
        /// 步进（字体单位）。
        advance: u16,
        /// 部件列表。
        components: Vec<Component>,
    },
}

/// 复合字形的一个部件。
pub struct Component {
    /// 部件引用的字形编号。
    pub glyph: u16,
    /// 显式偏移（`point_match` 为 `None` 时生效）。
    pub dx: i16,
    /// 显式偏移的 y 分量。
    pub dy: i16,
    /// 缩放 `(x, y)`；相等时编码成单个缩放系数，不等时编码成 x/y 两个系数。
    pub scale: Option<(f32, f32)>,
    /// 点匹配 `Some((复合点索引, 部件点索引))`；此时忽略 `dx/dy`。
    pub point_match: Option<(u16, u16)>,
}

/// 一份字体的完整定义。
pub struct FontSpec {
    /// `unitsPerEm`。
    pub units_per_em: u16,
    /// `hhea.ascender`。
    pub ascender: i16,
    /// `hhea.descender`（负数）。
    pub descender: i16,
    /// `hhea.lineGap`。
    pub line_gap: i16,
    /// `name` 表里的家族名。
    pub family: String,
    /// 字形 0 必须是 `.notdef`。
    pub glyphs: Vec<GlyphDef>,
    /// `(码点, 字形编号)`，不必有序。
    pub cmap: Vec<(u32, u16)>,
    /// `kern` 格式 0 的字距对 `(左, 右, 值)`，值以 1/64 单位计。
    pub kern: Vec<(u16, u16, i16)>,
}

/// 测试夹具的定义：1000 upem，8 个字形。
///
/// | 字形 | 字符 | 内容 |
/// | --- | --- | --- |
/// | 0 | — | `.notdef`：带孔的方框 |
/// | 1 | `A` | 简单字形，顶部是二次曲线 |
/// | 2 | `V` | 简单字形，6 个点 |
/// | 3 | `Ä` | 复合：`A` + 两个 `■`（偏移） |
/// | 4 | `■` | 简单：实心正方形 (0,0)-(400,400) |
/// | 5 | `a` | 复合：`■` 缩放 0.5 |
/// | 6 | `b` | 复合：引用 `Ä`（两层嵌套） |
/// | 7 | `d` | 复合：`V` + 点匹配放置的 `■` |
///
/// `kern`：`A V` = -150。
pub fn tiny_spec() -> FontSpec {
    let on = |pts: &[(i16, i16)]| pts.iter().map(|&(x, y)| (x, y, true)).collect::<Contour>();
    FontSpec {
        units_per_em: 1000,
        ascender: 1200,
        descender: -300,
        line_gap: 50,
        family: "Tiny".to_string(),
        glyphs: vec![
            GlyphDef::Simple {
                advance: 600,
                contours: vec![
                    on(&[(100, -200), (900, -200), (900, 800), (100, 800)]),
                    // 内圈反向 → 孔
                    on(&[(200, -100), (200, 700), (800, 700), (800, -100)]),
                ],
            },
            GlyphDef::Simple {
                advance: 1000,
                contours: vec![vec![
                    (0, 0, true),
                    (350, 700, true),
                    (500, 1000, false),
                    (650, 700, true),
                    (1000, 0, true),
                    (750, 0, true),
                    (600, 350, true),
                    (400, 350, true),
                    (250, 0, true),
                ]],
            },
            GlyphDef::Simple { advance: 1000, contours: vec![on(&[(0, 700), (500, 0), (1000, 700), (800, 700), (500, 250), (200, 700)])] },
            GlyphDef::Composite {
                advance: 1000,
                components: vec![
                    Component { glyph: 1, dx: 0, dy: 0, scale: None, point_match: None },
                    Component { glyph: 4, dx: 50, dy: 1150, scale: None, point_match: None },
                    Component { glyph: 4, dx: 550, dy: 1150, scale: None, point_match: None },
                ],
            },
            GlyphDef::Simple { advance: 500, contours: vec![on(&[(0, 0), (400, 0), (400, 400), (0, 400)])] },
            GlyphDef::Composite {
                advance: 250,
                components: vec![Component { glyph: 4, dx: 0, dy: 0, scale: Some((0.5, 0.5)), point_match: None }],
            },
            GlyphDef::Composite {
                advance: 1000,
                components: vec![Component { glyph: 3, dx: 0, dy: 0, scale: None, point_match: None }],
            },
            GlyphDef::Composite {
                advance: 1400,
                components: vec![
                    Component { glyph: 2, dx: 0, dy: 0, scale: None, point_match: None },
                    // 把 ■ 的 0 号点对到 V 的 2 号点 (1000, 700) 上
                    Component { glyph: 4, dx: 0, dy: 0, scale: None, point_match: Some((2, 0)) },
                ],
            },
        ],
        cmap: vec![(0x41, 1), (0x56, 2), (0xC4, 3), (0x25A0, 4), (0x61, 5), (0x62, 6), (0x64, 7)],
        kern: vec![(1, 2, -150)],
    }
}

/// 生成夹具字体的字节（与 `tests/fixtures/tiny.ttf` 相同）。
pub fn build_tiny() -> Vec<u8> {
    build(&tiny_spec(), 0)
}

/// 生成夹具字体，但 `loca` 使用给定格式（0 短、1 长）。
pub fn build_tiny_with_loca_format(loca_format: i16) -> Vec<u8> {
    build(&tiny_spec(), loca_format)
}

// ---------- 编码辅助 ----------

fn push_u8(out: &mut Vec<u8>, v: u8) {
    out.push(v);
}

fn push_u16(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_be_bytes());
}

fn push_i16(out: &mut Vec<u8>, v: i16) {
    out.extend_from_slice(&v.to_be_bytes());
}

fn push_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_be_bytes());
}

/// `⌊log2(n)⌋`。
fn log2_floor(n: usize) -> u32 {
    if n == 0 { 0 } else { n.ilog2() }
}

/// 生成器自己遍历部件的最大层数：夹具定义若写成循环引用，就在这里停下（当作空字形），不会无限递归。
const MAX_SPEC_DEPTH: usize = 16;

/// 字形的全部轮廓点（已应用复合变换），用于包围盒。
fn outline_points(spec: &FontSpec, glyph: usize) -> Vec<Vec<(i32, i32)>> {
    outline_points_at(spec, glyph, 0)
}

fn outline_points_at(spec: &FontSpec, glyph: usize, level: usize) -> Vec<Vec<(i32, i32)>> {
    if level > MAX_SPEC_DEPTH {
        return Vec::new();
    }
    match &spec.glyphs[glyph] {
        GlyphDef::Empty { .. } => Vec::new(),
        GlyphDef::Simple { contours, .. } => contours.iter().map(|c| c.iter().map(|&(x, y, _)| (i32::from(x), i32::from(y))).collect()).collect(),
        GlyphDef::Composite { components, .. } => {
            let mut out: Vec<Vec<(i32, i32)>> = Vec::new();
            let mut assembled: Vec<(i32, i32)> = Vec::new();
            for comp in components {
                let (sx, sy) = comp.scale.unwrap_or((1.0, 1.0));
                let part: Vec<Vec<(i32, i32)>> = outline_points_at(spec, usize::from(comp.glyph), level + 1)
                    .iter()
                    .map(|c| c.iter().map(|&(x, y)| ((x as f32 * sx).round() as i32, (y as f32 * sy).round() as i32)).collect())
                    .collect();
                let flat: Vec<(i32, i32)> = part.iter().flatten().copied().collect();
                let (dx, dy) = match comp.point_match {
                    None => (i32::from(comp.dx), i32::from(comp.dy)),
                    Some((p, q)) => {
                        let t = assembled[usize::from(p)];
                        let s = flat[usize::from(q)];
                        (t.0 - s.0, t.1 - s.1)
                    }
                };
                for c in &part {
                    for &(x, y) in c {
                        assembled.push((x + dx, y + dy));
                    }
                }
                out.extend(part.iter().map(|c| c.iter().map(|&(x, y)| (x + dx, y + dy)).collect()));
            }
            out
        }
    }
}

/// 复合字形的嵌套深度（简单字形为 0）。
fn depth_of(spec: &FontSpec, glyph: usize, level: usize) -> usize {
    if level > MAX_SPEC_DEPTH {
        return level;
    }
    match &spec.glyphs[glyph] {
        GlyphDef::Composite { components, .. } => components.iter().map(|c| depth_of(spec, usize::from(c.glyph), level + 1)).max().unwrap_or(level),
        _ => level,
    }
}

/// 点列的包围盒 `(x_min, y_min, x_max, y_max)`；空点列为 (0, 0, 0, 0)。
fn bbox(contours: &[Vec<(i32, i32)>]) -> (i16, i16, i16, i16) {
    let mut b = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    for &(x, y) in contours.iter().flatten() {
        b.0 = b.0.min(x);
        b.1 = b.1.min(y);
        b.2 = b.2.max(x);
        b.3 = b.3.max(y);
    }
    if b.0 > b.2 { (0, 0, 0, 0) } else { (b.0 as i16, b.1 as i16, b.2 as i16, b.3 as i16) }
}

/// 单个坐标增量的标志位与写入方式：0 用 *_SAME，短增量用 *_SHORT，否则 i16。
enum Coord {
    Same,
    Short(u8),
    Wide(i16),
}

fn coord(delta: i32, short_flag: u8, same_flag: u8) -> (u8, Coord) {
    if delta == 0 {
        (same_flag, Coord::Same)
    } else if (-255..=255).contains(&delta) {
        (short_flag | if delta > 0 { same_flag } else { 0 }, Coord::Short(delta.unsigned_abs() as u8))
    } else {
        (0, Coord::Wide(delta as i16))
    }
}

fn write_coord(out: &mut Vec<u8>, c: &Coord) {
    match c {
        Coord::Same => {}
        Coord::Short(byte) => push_u8(out, *byte),
        Coord::Wide(v) => push_i16(out, *v),
    }
}

/// 编码一个字形的数据（不含对齐填充）。
fn encode_glyph(spec: &FontSpec, glyph: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let b = bbox(&outline_points(spec, glyph));
    match &spec.glyphs[glyph] {
        GlyphDef::Empty { .. } => {}
        GlyphDef::Simple { contours, .. } => {
            push_i16(&mut out, contours.len() as i16);
            for v in [b.0, b.1, b.2, b.3] {
                push_i16(&mut out, v);
            }
            let mut count = 0usize;
            for contour in contours {
                count += contour.len();
                push_i16(&mut out, (count - 1) as i16);
            }
            push_u16(&mut out, 0); // instructionLength
            // 增量与标志分开写：先所有标志，再所有 x，再所有 y
            let mut deltas = Vec::new();
            let mut on_curve = Vec::new();
            let (mut px, mut py) = (0i32, 0i32);
            for contour in contours {
                for &(x, y, on) in contour {
                    deltas.push((i32::from(x) - px, i32::from(y) - py));
                    px = i32::from(x);
                    py = i32::from(y);
                    on_curve.push(on);
                }
            }
            let mut xs = Vec::new();
            let mut ys = Vec::new();
            for (i, &(dx, dy)) in deltas.iter().enumerate() {
                let (fx, cx) = coord(dx, 0x02, 0x10);
                let (fy, cy) = coord(dy, 0x04, 0x20);
                push_u8(&mut out, fx | fy | if on_curve[i] { 0x01 } else { 0 });
                xs.push(cx);
                ys.push(cy);
            }
            for c in &xs {
                write_coord(&mut out, c);
            }
            for c in &ys {
                write_coord(&mut out, c);
            }
        }
        GlyphDef::Composite { components, .. } => {
            const MORE_COMPONENTS: u16 = 0x0020;
            const ARG_1_AND_2_ARE_WORDS: u16 = 0x0001;
            const ARGS_ARE_XY_VALUES: u16 = 0x0002;
            const WE_HAVE_A_SCALE: u16 = 0x0008;
            const X_AND_Y_SCALE: u16 = 0x0040;
            push_i16(&mut out, -1);
            for v in [b.0, b.1, b.2, b.3] {
                push_i16(&mut out, v);
            }
            for (i, comp) in components.iter().enumerate() {
                let mut flags = 0u16;
                if i + 1 < components.len() {
                    flags |= MORE_COMPONENTS;
                }
                let (a1, a2) = match comp.point_match {
                    None => {
                        flags |= ARGS_ARE_XY_VALUES;
                        (comp.dx, comp.dy)
                    }
                    Some((p, q)) => (p as i16, q as i16),
                };
                let words = a1.unsigned_abs() > 127 || a2.unsigned_abs() > 127;
                if words {
                    flags |= ARG_1_AND_2_ARE_WORDS;
                }
                let mut scale = None;
                match comp.scale {
                    Some((sx, sy)) if sx == sy => {
                        flags |= WE_HAVE_A_SCALE;
                        scale = Some(vec![sx]);
                    }
                    Some((sx, sy)) => {
                        flags |= X_AND_Y_SCALE;
                        scale = Some(vec![sx, sy]);
                    }
                    None => {}
                }
                push_u16(&mut out, flags);
                push_u16(&mut out, comp.glyph);
                if words {
                    push_i16(&mut out, a1);
                    push_i16(&mut out, a2);
                } else {
                    push_u8(&mut out, a1 as i8 as u8);
                    push_u8(&mut out, a2 as i8 as u8);
                }
                for s in scale.unwrap_or_default() {
                    push_i16(&mut out, (s * 16384.0).round() as i16);
                }
            }
        }
    }
    out
}

/// `head` 表（54 字节）；校验和调整量先写 0，最后回填。
fn head_table(units_per_em: u16, loca_format: i16, bounds: (i16, i16, i16, i16)) -> Vec<u8> {
    let mut t = Vec::new();
    push_u32(&mut t, 0x0001_0000); // version
    push_u32(&mut t, 0x0001_0000); // fontRevision
    push_u32(&mut t, 0); // checkSumAdjustment
    push_u32(&mut t, 0x5F0F_3CF5); // magicNumber
    push_u16(&mut t, 0); // flags
    push_u16(&mut t, units_per_em);
    push_u32(&mut t, 0); // created（8 字节，拆成两个 u32）
    push_u32(&mut t, 0);
    push_u32(&mut t, 0); // modified
    push_u32(&mut t, 0);
    for v in [bounds.0, bounds.1, bounds.2, bounds.3] {
        push_i16(&mut t, v);
    }
    push_u16(&mut t, 0); // macStyle
    push_u16(&mut t, 8); // lowestRecPPEM
    push_i16(&mut t, 2); // fontDirectionHint
    push_i16(&mut t, loca_format);
    push_i16(&mut t, 0); // glyphDataFormat
    t
}

/// `hhea` 表（36 字节）。
fn hhea_table(spec: &FontSpec, advances: &[u16]) -> Vec<u8> {
    let mut t = Vec::new();
    push_u32(&mut t, 0x0001_0000);
    push_i16(&mut t, spec.ascender);
    push_i16(&mut t, spec.descender);
    push_i16(&mut t, spec.line_gap);
    push_u16(&mut t, advances.iter().copied().max().unwrap_or(0));
    push_i16(&mut t, 0); // minLeftSideBearing
    push_i16(&mut t, 0); // minRightSideBearing
    push_i16(&mut t, advances.iter().copied().max().unwrap_or(0) as i16); // xMaxExtent
    push_i16(&mut t, 1); // caretSlopeRise
    push_i16(&mut t, 1); // caretSlopeRun
    push_i16(&mut t, 0); // caretOffset
    for _ in 0..4 {
        push_i16(&mut t, 0);
    }
    push_i16(&mut t, 0); // metricDataFormat
    push_u16(&mut t, advances.len() as u16);
    t
}

/// `maxp` 表（32 字节，版本 1.0）。
fn maxp_table(num_glyphs: usize, max_points: usize, max_contours: usize, max_depth: usize) -> Vec<u8> {
    let mut t = Vec::new();
    push_u32(&mut t, 0x0001_0000);
    push_u16(&mut t, num_glyphs as u16);
    for v in [max_points, max_contours, max_points, max_contours] {
        push_u16(&mut t, v as u16);
    }
    push_u16(&mut t, 2); // maxZones
    for _ in 0..6 {
        push_u16(&mut t, 0);
    }
    push_u16(&mut t, 2); // maxComponentElements
    push_u16(&mut t, max_depth as u16);
    t
}

/// cmap 表：一张格式 4 的 (3, 1) 子表。
fn cmap_table(entries: &[(u32, u16)]) -> Vec<u8> {
    let mut sorted: Vec<(u32, u16)> = entries.iter().copied().filter(|&(cp, _)| cp < 0xFFFF).collect();
    sorted.sort();
    // 分段：码点连续且字形增量相同
    let mut segs: Vec<(u32, u32, u16)> = Vec::new(); // (start, end, idDelta)
    for (cp, glyph) in sorted {
        let extend = matches!(segs.last_mut(), Some(last) if cp == last.1 + 1 && (cp.wrapping_add(u32::from(last.2))) & 0xFFFF == u32::from(glyph));
        if extend {
            segs.last_mut().unwrap().1 = cp;
        } else {
            segs.push((cp, cp, glyph.wrapping_sub(cp as u16)));
        }
    }
    segs.push((0xFFFF, 0xFFFF, 1));
    let n = segs.len();
    let es = log2_floor(n);
    let sr = 2usize << es;
    let mut sub = Vec::new();
    push_u16(&mut sub, 4); // format
    push_u16(&mut sub, 0); // length，回填
    push_u16(&mut sub, 0); // language
    push_u16(&mut sub, (n * 2) as u16);
    push_u16(&mut sub, sr as u16);
    push_u16(&mut sub, es as u16);
    push_u16(&mut sub, (n * 2 - sr) as u16);
    for s in &segs {
        push_u16(&mut sub, s.1 as u16);
    }
    push_u16(&mut sub, 0); // reservedPad
    for s in &segs {
        push_u16(&mut sub, s.0 as u16);
    }
    for s in &segs {
        push_u16(&mut sub, s.2);
    }
    for _ in &segs {
        push_u16(&mut sub, 0); // idRangeOffset
    }
    let length = sub.len() as u16;
    sub[2..4].copy_from_slice(&length.to_be_bytes());

    let mut t = Vec::new();
    push_u16(&mut t, 0); // version
    push_u16(&mut t, 1); // numTables
    push_u16(&mut t, 3); // platformID = Windows
    push_u16(&mut t, 1); // encodingID = Unicode BMP
    push_u32(&mut t, 12); // offset
    t.extend(sub);
    t
}

/// `kern` 表：一张格式 0 子表。
fn kern_table(pairs: &[(u16, u16, i16)]) -> Vec<u8> {
    let mut sorted = pairs.to_vec();
    sorted.sort_by_key(|(l, r, _)| (u32::from(*l) << 16) | u32::from(*r));
    let n = sorted.len();
    let es = log2_floor(n);
    // n 为 0 时 searchRange 也为 0，否则 rangeShift 会下溢
    let sr = if n == 0 { 0 } else { 6 * (1usize << es) };
    let mut t = Vec::new();
    push_u16(&mut t, 0); // version
    push_u16(&mut t, 1); // nTables
    push_u16(&mut t, 0); // 子表 version
    push_u16(&mut t, (14 + 6 * n) as u16); // length
    push_u16(&mut t, 0x0001); // coverage：格式 0，水平
    push_u16(&mut t, n as u16);
    push_u16(&mut t, sr as u16);
    push_u16(&mut t, es as u16);
    push_u16(&mut t, (6 * n - sr) as u16);
    for (l, r, v) in sorted {
        push_u16(&mut t, l);
        push_u16(&mut t, r);
        push_i16(&mut t, v);
    }
    t
}

/// `name` 表：家族名一条 Windows Unicode 记录 + 一条 Mac Roman 记录。
fn name_table(family: &str) -> Vec<u8> {
    let utf16: Vec<u16> = family.encode_utf16().collect();
    let mac: Vec<u8> = family.chars().map(|c| c as u32 as u8).collect();
    let strings_at = 6 + 12 * 2;
    let mut t = Vec::new();
    push_u16(&mut t, 0); // format
    push_u16(&mut t, 2); // count
    push_u16(&mut t, strings_at as u16); // stringOffset
    push_u16(&mut t, 3);
    push_u16(&mut t, 1);
    push_u16(&mut t, 0x0409);
    push_u16(&mut t, 1); // nameId = family
    push_u16(&mut t, (utf16.len() * 2) as u16);
    push_u16(&mut t, 0);
    push_u16(&mut t, 1);
    push_u16(&mut t, 0);
    push_u16(&mut t, 0);
    push_u16(&mut t, 1);
    push_u16(&mut t, mac.len() as u16);
    push_u16(&mut t, (utf16.len() * 2) as u16);
    for u in utf16 {
        push_u16(&mut t, u);
    }
    t.extend(mac);
    t
}

/// 表的校验和：按 4 字节大端 u32 求和（末尾补 0 到 4 的倍数）。
fn checksum(data: &[u8]) -> u32 {
    data.chunks(4)
        .map(|c| {
            let mut b = [0u8; 4];
            b[..c.len()].copy_from_slice(c);
            u32::from_be_bytes(b)
        })
        .fold(0u32, |acc, v| acc.wrapping_add(v))
}

/// 组装表目录、表数据，并回填 `head.checkSumAdjustment`。
fn assemble(mut tables: Vec<(&'static [u8; 4], Vec<u8>)>) -> Vec<u8> {
    tables.sort_by(|a, b| a.0.cmp(b.0));
    let n = tables.len();
    let es = log2_floor(n);
    let sr = 16 * (1usize << es);
    let mut out = Vec::new();
    push_u32(&mut out, 0x0001_0000);
    push_u16(&mut out, n as u16);
    push_u16(&mut out, sr as u16);
    push_u16(&mut out, es as u16);
    push_u16(&mut out, (16 * n - sr) as u16);
    let mut offset = 12 + 16 * n;
    let mut body = Vec::new();
    for (tag, data) in &tables {
        out.extend_from_slice(*tag);
        push_u32(&mut out, checksum(data));
        push_u32(&mut out, offset as u32);
        push_u32(&mut out, data.len() as u32);
        body.extend_from_slice(data);
        let pad = (4 - data.len() % 4) % 4;
        body.resize(body.len() + pad, 0);
        offset += data.len() + pad;
    }
    out.extend(body);
    // 回填 head.checkSumAdjustment，使整个文件的校验和等于 0xB1B0AFBA
    let head_at = 12 + 16 * tables.iter().position(|(tag, _)| *tag == b"head").expect("必须有 head 表");
    let head_offset = u32::from_be_bytes([out[head_at + 8], out[head_at + 9], out[head_at + 10], out[head_at + 11]]) as usize;
    let adjustment = 0xB1B0_AFBAu32.wrapping_sub(checksum(&out));
    out[head_offset + 8..head_offset + 12].copy_from_slice(&adjustment.to_be_bytes());
    out
}

/// 按定义生成完整的 TTF 字节。
pub fn build(spec: &FontSpec, loca_format: i16) -> Vec<u8> {
    // glyf + loca
    let mut glyf = Vec::new();
    let mut loca = vec![0u32];
    for glyph in 0..spec.glyphs.len() {
        glyf.extend(encode_glyph(spec, glyph));
        if glyf.len() % 2 != 0 {
            push_u8(&mut glyf, 0);
        }
        loca.push(glyf.len() as u32);
    }
    let mut loca_bytes = Vec::new();
    if loca_format == 0 {
        for &o in &loca {
            push_u16(&mut loca_bytes, (o / 2) as u16);
        }
    } else {
        for &o in &loca {
            push_u32(&mut loca_bytes, o);
        }
    }
    // hmtx：每个字形一项 (advance, lsb)
    let advances: Vec<u16> = spec
        .glyphs
        .iter()
        .map(|g| match g {
            GlyphDef::Empty { advance } | GlyphDef::Simple { advance, .. } | GlyphDef::Composite { advance, .. } => *advance,
        })
        .collect();
    let mut hmtx = Vec::new();
    for &a in &advances {
        push_u16(&mut hmtx, a);
        push_i16(&mut hmtx, 0);
    }
    // 全局包围盒与 maxp 统计
    let all: Vec<Vec<Vec<(i32, i32)>>> = (0..spec.glyphs.len()).map(|g| outline_points(spec, g)).collect();
    let flat: Vec<Vec<(i32, i32)>> = all.iter().flatten().cloned().collect();
    let bounds = bbox(&flat);
    let (mut max_points, mut max_contours, mut max_depth) = (0usize, 0usize, 0usize);
    for (index, glyph) in spec.glyphs.iter().enumerate() {
        match glyph {
            GlyphDef::Simple { contours, .. } => {
                max_points = max_points.max(contours.iter().map(Vec::len).sum::<usize>());
                max_contours = max_contours.max(contours.len());
            }
            GlyphDef::Composite { .. } => max_depth = max_depth.max(depth_of(spec, index, 0)),
            GlyphDef::Empty { .. } => {}
        }
    }
    let tables: Vec<(&'static [u8; 4], Vec<u8>)> = vec![
        (b"cmap", cmap_table(&spec.cmap)),
        (b"glyf", glyf),
        (b"head", head_table(spec.units_per_em, loca_format, bounds)),
        (b"hhea", hhea_table(spec, &advances)),
        (b"hmtx", hmtx),
        (b"kern", kern_table(&spec.kern)),
        (b"loca", loca_bytes),
        (b"maxp", maxp_table(spec.glyphs.len(), max_points, max_contours, max_depth)),
        (b"name", name_table(&spec.family)),
    ];
    assemble(tables)
}
