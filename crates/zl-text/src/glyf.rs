//! `glyf` 表的字形轮廓解码：简单字形与复合字形，以及二次贝塞尔曲线的折线化。
//!
//! 坐标全部保持字体单位、y 轴向上，缩放与翻转到像素坐标留给调用方
//! （见 [`crate::TrueTypeFont`]）。复合字形通过 [`Sfnt::glyph_data`] 递归解析，
//! 嵌套深度上限为 [`MAX_DEPTH`]，循环引用因此不会无限递归。

use crate::sfnt::{Sfnt, read_f2dot14, read_i16, read_u16};
use crate::{FontError, FontResult};

/// 复合字形的最大嵌套深度（简单字形为 0 层）。
pub const MAX_DEPTH: u32 = 8;
/// 一个字形展开后的总点数上限。DAG 型复合字形（每层多次引用同一部件）即使不循环，
/// 也会随层数指数膨胀；超过这个上限直接报错，而不是先吃光内存。
pub const MAX_EXPANDED_POINTS: usize = 65_536;

/// 展平曲线时允许的最大递归细分次数，防止病态曲线无限细分。
const MAX_SUBDIVIDE: u32 = 16;

// 简单字形坐标标志
const ON_CURVE: u8 = 0x01;
const X_SHORT: u8 = 0x02;
const Y_SHORT: u8 = 0x04;
const REPEAT: u8 = 0x08;
const X_SAME: u8 = 0x10;
const Y_SAME: u8 = 0x20;

// 复合字形部件标志
const ARG_1_AND_2_ARE_WORDS: u16 = 0x0001;
const ARGS_ARE_XY_VALUES: u16 = 0x0002;
const MORE_COMPONENTS: u16 = 0x0020;
const WE_HAVE_A_SCALE: u16 = 0x0008;
const X_AND_Y_SCALE: u16 = 0x0040;
const TWO_BY_TWO: u16 = 0x0080;
const SCALED_COMPONENT_OFFSET: u16 = 0x0800;
const UNSCALED_COMPONENT_OFFSET: u16 = 0x1000;

/// 轮廓上的一个点：在曲线上（on-curve）或是二次贝塞尔的控制点。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CurvePoint {
    /// x（字体单位）。
    pub x: f32,
    /// y（字体单位，向上为正）。
    pub y: f32,
    /// 是否在曲线上。
    pub on_curve: bool,
}

/// 解码后的字形：若干条闭合轮廓，每条是按绘制顺序排列的点列。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Outline {
    /// 轮廓列表；空字形是空列表。
    pub contours: Vec<Vec<CurvePoint>>,
}

/// 展平后的路径：每条轮廓是一个多边形顶点列（隐式闭合）。
pub type Path = Vec<Vec<(f32, f32)>>;

/// 2×2 仿射变换（TrueType 的行向量约定：`x' = a·x + c·y`，`y' = b·x + d·y`）。
#[derive(Debug, Clone, Copy, PartialEq)]
struct Transform {
    a: f32,
    b: f32,
    c: f32,
    d: f32,
}

impl Transform {
    const IDENTITY: Transform = Transform { a: 1.0, b: 0.0, c: 0.0, d: 1.0 };

    fn apply(&self, x: f32, y: f32) -> (f32, f32) {
        (self.a * x + self.c * y, self.b * x + self.d * y)
    }
}

/// 从 `glyf` 表读出字形 `glyph` 的轮廓（嵌套深度从 0 起算）。
pub fn load(sfnt: &Sfnt, glyph: u16) -> FontResult<Outline> {
    load_at_depth(sfnt, glyph, 0)
}

/// 从指定的嵌套层数开始读字形轮廓：复合字形的每个部件都以 `depth + 1` 进入，
/// 这样 [`MAX_DEPTH`] 在整条递归链上累计，循环引用不可能无限递归。
fn load_at_depth(sfnt: &Sfnt, glyph: u16, depth: u32) -> FontResult<Outline> {
    let data = sfnt.glyph_data(glyph).ok_or_else(|| FontError::Invalid(format!("字形 {glyph} 的 loca/glyf 数据越界")))?;
    decode(data, depth, &mut |component, child_depth| load_at_depth(sfnt, component, child_depth))
}

/// 解析一段字形数据。复合字形的部件通过 `resolve` 递归取得。
///
/// `depth` 是当前嵌套层数：简单字形进入时为 0；复合字形嵌套超过 [`MAX_DEPTH`] 层即报错。
/// 调用部件时 `resolve` 收到的第二个参数是 `depth + 1`——深度由本函数递增并传下去，
/// 调用方只需把它原样交给自己下一层的 `decode`，不会在中间被重置。
pub fn decode(data: &[u8], depth: u32, resolve: &mut dyn FnMut(u16, u32) -> FontResult<Outline>) -> FontResult<Outline> {
    if data.is_empty() {
        return Ok(Outline::default());
    }
    let num_contours = read_i16(data, 0).ok_or_else(|| bad_glyph("连轮廓数都读不到"))?;
    if num_contours >= 0 {
        return decode_simple(data, num_contours as usize);
    }
    if depth >= MAX_DEPTH {
        return Err(FontError::Invalid(format!("复合字形嵌套超过 {MAX_DEPTH} 层（可能是循环引用）")));
    }
    decode_composite(data, depth, resolve)
}

fn bad_glyph(what: &str) -> FontError {
    FontError::Invalid(format!("glyf 表损坏：{what}"))
}

/// 简单字形：终点数组、指令长度、坐标标志与增量编码的坐标。
fn decode_simple(data: &[u8], num_contours: usize) -> FontResult<Outline> {
    let ends_at = 10;
    let mut ends = Vec::with_capacity(num_contours);
    for i in 0..num_contours {
        let end = read_u16(data, ends_at + i * 2).ok_or_else(|| bad_glyph("终点数组不完整"))?;
        if end as usize >= 1 << 16 || ends.last().is_some_and(|&prev: &u16| end <= prev) {
            return Err(bad_glyph("终点数组不是严格递增的"));
        }
        ends.push(end);
    }
    let num_points = ends.last().map_or(0, |&e| usize::from(e) + 1);
    let instr_len_at = ends_at + num_contours * 2;
    let instr_len = read_u16(data, instr_len_at).ok_or_else(|| bad_glyph("指令长度不完整"))? as usize;
    let mut pos = instr_len_at + 2 + instr_len;
    if pos > data.len() {
        return Err(bad_glyph("指令数据不完整"));
    }

    // 标志：REPEAT 表示下一个字节是重复次数
    let mut flags = Vec::with_capacity(num_points);
    while flags.len() < num_points {
        let flag = *data.get(pos).ok_or_else(|| bad_glyph("坐标标志不完整"))?;
        pos += 1;
        flags.push(flag);
        if flag & REPEAT != 0 {
            let count = *data.get(pos).ok_or_else(|| bad_glyph("标志重复次数不完整"))?;
            pos += 1;
            if flags.len() + count as usize > num_points {
                return Err(bad_glyph("标志重复次数超出点数"));
            }
            flags.resize(flags.len() + count as usize, flag);
        }
    }

    // x、y 各自是一串增量：短标志用 u8（符号由 *_SAME 位给出），否则 i16；先全部 x，再全部 y
    let read_axis = |flags: &[u8], short_bit: u8, same_bit: u8, pos: &mut usize| -> FontResult<Vec<i32>> {
        let (mut value, mut out) = (0i32, Vec::with_capacity(flags.len()));
        for &flag in flags {
            let (short, same) = (flag & short_bit != 0, flag & same_bit != 0);
            let delta: i32 = if short {
                let byte = *data.get(*pos).ok_or_else(|| bad_glyph("坐标数据不完整"))? as i32;
                *pos += 1;
                if same { byte } else { -byte }
            } else if same {
                0
            } else {
                let v = read_i16(data, *pos).ok_or_else(|| bad_glyph("坐标数据不完整"))?;
                *pos += 2;
                i32::from(v)
            };
            value += delta;
            out.push(value);
        }
        Ok(out)
    };
    let xs = read_axis(&flags, X_SHORT, X_SAME, &mut pos)?;
    let ys = read_axis(&flags, Y_SHORT, Y_SAME, &mut pos)?;
    let points: Vec<CurvePoint> = xs
        .iter()
        .zip(&ys)
        .zip(&flags)
        .map(|((&x, &y), &flag)| CurvePoint { x: x as f32, y: y as f32, on_curve: flag & ON_CURVE != 0 })
        .collect();

    let mut outline = Outline::default();
    let mut start = 0;
    for end in ends {
        let end = usize::from(end) + 1;
        outline.contours.push(points[start..end].to_vec());
        start = end;
    }
    Ok(outline)
}

/// 复合字形：若干部件，各带偏移或点匹配、缩放矩阵；部件轮廓变换后依次拼接。
fn decode_composite(data: &[u8], depth: u32, resolve: &mut dyn FnMut(u16, u32) -> FontResult<Outline>) -> FontResult<Outline> {
    let mut pos = 10;
    let mut outline = Outline::default();
    // 点匹配需要引用「到目前为止拼好的所有点」
    let mut assembled: Vec<CurvePoint> = Vec::new();
    loop {
        let flags = read_u16(data, pos).ok_or_else(|| bad_glyph("部件标志不完整"))?;
        let glyph = read_u16(data, pos + 2).ok_or_else(|| bad_glyph("部件字形编号不完整"))?;
        pos += 4;
        let words = flags & ARG_1_AND_2_ARE_WORDS != 0;
        let (arg1, arg2) = if words {
            let a = read_i16(data, pos).ok_or_else(|| bad_glyph("部件参数不完整"))?;
            let b = read_i16(data, pos + 2).ok_or_else(|| bad_glyph("部件参数不完整"))?;
            pos += 4;
            (i32::from(a), i32::from(b))
        } else {
            let a = *data.get(pos).ok_or_else(|| bad_glyph("部件参数不完整"))? as i8 as i32;
            let b = *data.get(pos + 1).ok_or_else(|| bad_glyph("部件参数不完整"))? as i8 as i32;
            pos += 2;
            (a, b)
        };
        let transform = if flags & WE_HAVE_A_SCALE != 0 {
            let s = read_f2dot14(data, pos).ok_or_else(|| bad_glyph("部件缩放不完整"))?;
            pos += 2;
            Transform { a: s, b: 0.0, c: 0.0, d: s }
        } else if flags & X_AND_Y_SCALE != 0 {
            let sx = read_f2dot14(data, pos).ok_or_else(|| bad_glyph("部件缩放不完整"))?;
            let sy = read_f2dot14(data, pos + 2).ok_or_else(|| bad_glyph("部件缩放不完整"))?;
            pos += 4;
            Transform { a: sx, b: 0.0, c: 0.0, d: sy }
        } else if flags & TWO_BY_TWO != 0 {
            let a = read_f2dot14(data, pos).ok_or_else(|| bad_glyph("部件缩放不完整"))?;
            let b = read_f2dot14(data, pos + 2).ok_or_else(|| bad_glyph("部件缩放不完整"))?;
            let c = read_f2dot14(data, pos + 4).ok_or_else(|| bad_glyph("部件缩放不完整"))?;
            let d = read_f2dot14(data, pos + 6).ok_or_else(|| bad_glyph("部件缩放不完整"))?;
            pos += 8;
            Transform { a, b, c, d }
        } else {
            Transform::IDENTITY
        };

        let component = resolve(glyph, depth + 1)?;
        let transformed: Vec<Vec<CurvePoint>> = component
            .contours
            .iter()
            .map(|contour| {
                contour
                    .iter()
                    .map(|p| {
                        let (x, y) = transform.apply(p.x, p.y);
                        CurvePoint { x, y, on_curve: p.on_curve }
                    })
                    .collect()
            })
            .collect();
        let flat: Vec<CurvePoint> = transformed.iter().flatten().copied().collect();

        // 偏移：要么是显式 (dx, dy)，要么用「拼好的第 arg1 个点对齐部件的第 arg2 个点」
        let (dx, dy) = if flags & ARGS_ARE_XY_VALUES != 0 {
            let scale_offset = flags & UNSCALED_COMPONENT_OFFSET == 0;
            if scale_offset { transform.apply(arg1 as f32, arg2 as f32) } else { (arg1 as f32, arg2 as f32) }
        } else {
            let target = *assembled.get(arg1 as usize).ok_or_else(|| bad_glyph("点匹配的复合点索引越界"))?;
            let source = *flat.get(arg2 as usize).ok_or_else(|| bad_glyph("点匹配的部件点索引越界"))?;
            let offset = (target.x - source.x, target.y - source.y);
            if flags & SCALED_COMPONENT_OFFSET != 0 { transform.apply(offset.0, offset.1) } else { offset }
        };

        for p in transformed.iter().flatten() {
            assembled.push(CurvePoint { x: p.x + dx, y: p.y + dy, on_curve: p.on_curve });
        }
        outline.contours.extend(transformed.into_iter().map(|contour| {
            contour.into_iter().map(|p| CurvePoint { x: p.x + dx, y: p.y + dy, on_curve: p.on_curve }).collect()
        }));
        // 每加一个部件就查一次总点数：DAG 型复合字形的指数膨胀在超过上限的那一层被截断
        if outline.contours.iter().map(Vec::len).sum::<usize>() > MAX_EXPANDED_POINTS {
            return Err(FontError::Invalid(format!("复合字形展开后超过 {MAX_EXPANDED_POINTS} 个点")));
        }
        if flags & MORE_COMPONENTS == 0 {
            return Ok(outline);
        }
    }
}

/// 把轮廓里的二次贝塞尔曲线展平成折线。
///
/// `tolerance` 是曲线偏离弦的最大允许距离（与坐标同单位）。
/// TrueType 允许轮廓以控制点开头、连续多个控制点相连：相邻控制点的中点是隐含的曲上点。
pub fn flatten(outline: &Outline, tolerance: f32) -> Path {
    let tolerance = if tolerance.is_finite() && tolerance > 0.0 { tolerance } else { 0.25 };
    outline
        .contours
        .iter()
        .filter(|contour| contour.len() >= 2)
        .map(|contour| flatten_contour(contour, tolerance))
        .collect()
}

type Pt = (f32, f32);

fn mid(a: CurvePoint, b: CurvePoint) -> Pt {
    ((a.x + b.x) * 0.5, (a.y + b.y) * 0.5)
}

fn flatten_contour(pts: &[CurvePoint], tolerance: f32) -> Vec<Pt> {
    let n = pts.len();
    // 起点：第一个曲上点；若全是控制点，则取首尾控制点的中点作为隐含起点
    let first_on = pts.iter().position(|p| p.on_curve);
    let (start, begin, count) = match first_on {
        Some(i) => ((pts[i].x, pts[i].y), (i + 1) % n, n - 1),
        None => (mid(pts[n - 1], pts[0]), 0, n),
    };
    let mut out = vec![start];
    let mut prev = start;
    let mut prev_on = true;
    for k in 0..count {
        let p = pts[(begin + k) % n];
        let cur = (p.x, p.y);
        if p.on_curve {
            if prev_on {
                out.push(cur);
            } else {
                push_quad(&mut out, prev, cur, tolerance, 0);
            }
            prev_on = true;
        } else if prev_on {
            prev_on = false;
        } else {
            // 控制点 → 控制点：终点是两者的中点
            let m = (prev.0 * 0.5 + cur.0 * 0.5, prev.1 * 0.5 + cur.1 * 0.5);
            push_quad(&mut out, prev, m, tolerance, 0);
        }
        prev = cur;
    }
    if !prev_on {
        push_quad(&mut out, prev, start, tolerance, 0);
    }
    out
}

/// 把从上一点出发、控制点 `ctrl`、终点 `end` 的二次曲线按容差细分后追加到 `out`。
fn push_quad(out: &mut Vec<Pt>, ctrl: Pt, end: Pt, tolerance: f32, depth: u32) {
    let start = out[out.len() - 1];
    // 曲线离弦的最大偏差 = 控制点到弦中点距离的一半
    let (mx, my) = ((start.0 + end.0) * 0.5, (start.1 + end.1) * 0.5);
    let deviation = ((ctrl.0 - mx).powi(2) + (ctrl.1 - my).powi(2)).sqrt() * 0.5;
    if depth >= MAX_SUBDIVIDE || deviation <= tolerance {
        out.push(end);
        return;
    }
    // de Casteljau 细分：两段曲线在 p012 处相接
    let p01 = ((start.0 + ctrl.0) * 0.5, (start.1 + ctrl.1) * 0.5);
    let p12 = ((ctrl.0 + end.0) * 0.5, (ctrl.1 + end.1) * 0.5);
    let p012 = ((p01.0 + p12.0) * 0.5, (p01.1 + p12.1) * 0.5);
    push_quad(out, p01, p012, tolerance, depth + 1);
    push_quad(out, p12, end, tolerance, depth + 1);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sfnt;
    use std::cell::Cell;

    const TINY: fn() -> Vec<u8> = crate::tiny_font::build_tiny;

    fn tiny() -> Sfnt {
        Sfnt::from_bytes(TINY()).unwrap()
    }

    fn bbox(path: &Path) -> (f32, f32, f32, f32) {
        let mut b = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for (x, y) in path.iter().flatten() {
            b.0 = b.0.min(*x);
            b.1 = b.1.min(*y);
            b.2 = b.2.max(*x);
            b.3 = b.3.max(*y);
        }
        b
    }

    #[test]
    fn simple_glyph_points_and_bbox() {
        let font = tiny();
        let a = load(&font, 1).unwrap();
        assert_eq!(a.contours.len(), 1);
        assert_eq!(a.contours[0].len(), 9, "'A' 定义了 9 个点");
        assert!(!a.contours[0][2].on_curve, "第 3 个点是曲线的控制点");
        let path = flatten(&a, 5.0);
        assert!(path[0].len() > 9, "曲线应被展平成更多顶点：{}", path[0].len());
        let b = bbox(&path);
        assert_eq!((b.0, b.1, b.2), (0.0, 0.0, 1000.0));
        assert!((b.3 - 850.0).abs() < 6.0, "曲线顶点约在 850：{}", b.3);
        // 容差更小 → 顶点更多
        let fine = flatten(&a, 0.5);
        assert!(fine[0].len() > path[0].len());
    }

    #[test]
    fn empty_and_missing_glyphs() {
        let font = tiny();
        assert_eq!(load(&font, 0).unwrap().contours.len(), 2, ".notdef 是带孔的方框");
        assert!(matches!(load(&font, 8), Err(FontError::Invalid(_))));
    }

    #[test]
    fn composite_glyph_with_offset_and_scale() {
        let font = tiny();
        // 'Ä' = A + 两个方框（偏移）
        let umlaut = load(&font, 3).unwrap();
        assert_eq!(umlaut.contours.len(), 3, "A 的一条轮廓 + 两个方框各一条");
        let square = load(&font, 4).unwrap().contours[0].clone();
        let dx = umlaut.contours[1][0].x - square[0].x;
        let dy = umlaut.contours[1][0].y - square[0].y;
        assert_eq!((dx, dy), (50.0, 1150.0));
        // 'a' = 方框缩放 0.5
        let small = load(&font, 5).unwrap();
        let b = bbox(&flatten(&small, 1.0));
        assert_eq!((b.0, b.1, b.2, b.3), (0.0, 0.0, 200.0, 200.0));
    }

    #[test]
    fn nested_composite_and_depth_limit() {
        let font = tiny();
        // 'b' 引用 'Ä'，而 'Ä' 又引用 A 与方框：两层复合
        let nested = load(&font, 6).unwrap();
        assert_eq!(nested.contours.len(), 3);
        // 点匹配：'d' = V，再把方框的 0 号点对到 V 的 2 号点
        let matched = load(&font, 7).unwrap();
        let square = load(&font, 4).unwrap().contours[0].clone();
        let offset = (matched.contours[1][0].x - square[0].x, matched.contours[1][0].y - square[0].y);
        assert_eq!(offset, (1000.0, 700.0));
    }

    /// 一个只含偏移部件的复合字形（步进 1000）。
    const TOO_DEEP: &str = "复合字形嵌套超过 8 层（可能是循环引用）";

    fn composite_of(parts: &[u16]) -> crate::tiny_font::GlyphDef {
        crate::tiny_font::GlyphDef::Composite {
            advance: 1000,
            components: parts
                .iter()
                .map(|&g| crate::tiny_font::Component { glyph: g, dx: 0, dy: 0, scale: None, point_match: None })
                .collect(),
        }
    }

    #[test]
    fn depth_limit_is_enforced_through_the_public_api() {
        // 自引用：把 'Ä' 的第一个部件改成指向自己，经 TrueTypeFont::outline 必须报错而不是栈溢出
        let bytes = crate::tiny_font::build_tiny();
        let sfnt = crate::Sfnt::from_bytes(bytes.clone()).unwrap();
        let start = sfnt.glyph_range(3).unwrap().start;
        let mut self_ref = bytes;
        self_ref[start + 12..start + 14].copy_from_slice(&3u16.to_be_bytes());
        let font = crate::TrueTypeFont::from_bytes(self_ref).expect("加载不做轮廓解析");
        assert_eq!(font.outline(3).err(), Some(FontError::Invalid(TOO_DEEP.into())));
        assert!(font.rasterize(3, 20.0, crate::TextStyle::NORMAL).is_none());
        // 互引用 A→B→A 同理
        let mut spec = crate::tiny_font::tiny_spec();
        spec.glyphs.extend([composite_of(&[9]), composite_of(&[8])]);
        let font = crate::TrueTypeFont::from_bytes(crate::tiny_font::build(&spec, 0)).unwrap();
        assert_eq!(font.outline(8).err(), Some(FontError::Invalid(TOO_DEEP.into())));
        assert_eq!(font.outline(9).err(), Some(FontError::Invalid(TOO_DEEP.into())));
    }

    fn font_sfnt(spec: &crate::tiny_font::FontSpec) -> crate::Sfnt {
        crate::Sfnt::from_bytes(crate::tiny_font::build(spec, 0)).unwrap()
    }

    /// 在 `spec` 末尾追加一条链：顶层引用下一层……共 `levels` 层，最底下一层引用 `base`。
    /// 返回顶层字形编号。
    fn push_chain(spec: &mut crate::tiny_font::FontSpec, base: u16, levels: usize) -> u16 {
        let mut below = base;
        for _ in 0..levels {
            spec.glyphs.push(composite_of(&[below]));
            below = spec.glyphs.len() as u16 - 1;
        }
        below
    }

    #[test]
    fn linear_nesting_is_allowed_up_to_eight_levels() {
        // 'Ä'（3）本身是 1 层复合；在它上面再叠 7 层 = 8 层，恰好允许
        let mut spec = crate::tiny_font::tiny_spec();
        let eight = push_chain(&mut spec, 3, 7);
        let sfnt = font_sfnt(&spec);
        let outline = load(&sfnt, eight).expect("8 层复合应能展开");
        assert_eq!(outline.contours.len(), 3, "最终展开的是 'Ä' 的 3 条轮廓");
        // 第 9 层复合 → 报错，而不是继续递归
        let nine = push_chain(&mut spec, eight, 1);
        let sfnt = font_sfnt(&spec);
        assert_eq!(load(&sfnt, nine).err(), Some(FontError::Invalid(TOO_DEEP.into())));
    }

    #[test]
    fn dag_composite_is_capped_by_expanded_point_count() {
        // 从 ■（4 个点）起，每层引用下一层 6 次：第 k 层有 4 × 6^k 个点
        let mut spec = crate::tiny_font::tiny_spec();
        let mut below = 4;
        for _ in 0..6 {
            spec.glyphs.push(composite_of(&[below; 6]));
            below = spec.glyphs.len() as u16 - 1;
        }
        let sfnt = font_sfnt(&spec);
        let points = |glyph: u16| load(&sfnt, glyph).map(|o| o.contours.iter().map(Vec::len).sum::<usize>());
        assert_eq!(points(below - 1), Ok(24 * 6usize.pow(4)), "第 5 层 31104 个点仍在限制内");
        assert_eq!(load(&sfnt, below).err(), Some(FontError::Invalid("复合字形展开后超过 65536 个点".into())));
    }

    #[test]
    fn decode_hands_depth_to_resolve() {
        // 复合字形：一个部件、字节参数 (dx, dy) = (0, 0)，指向字形 1
        let data = [0xFF, 0xFF, 0, 0, 0, 0, 0, 0, 0, 0, 0x00, 0x02, 0x00, 0x01, 0, 0];
        // 第 8 层复合（depth = 7）：resolve 收到的是 depth + 1，调用方只需原样转交
        let calls = Cell::new(0);
        let outcome = decode(&data, MAX_DEPTH - 1, &mut |glyph, depth| {
            assert_eq!((glyph, depth), (1, MAX_DEPTH));
            calls.set(calls.get() + 1);
            Ok(Outline::default())
        });
        assert!(outcome.is_ok());
        assert_eq!(calls.get(), 1);
        // 第 9 层复合（depth = 8）：取部件之前就被拒绝，resolve 一次都不会被调到
        assert_eq!(
            decode(&data, MAX_DEPTH, &mut |_, _| panic!("超过深度上限后不应再取部件")).err(),
            Some(FontError::Invalid(TOO_DEEP.into()))
        );
    }

    #[test]
    fn malformed_glyph_data_is_an_error() {
        // 轮廓数 1 但没有任何终点
        assert!(decode(&[0, 1, 0, 0, 0, 0, 0, 0, 0, 0], 0, &mut |_, _| Ok(Outline::default())).is_err());
        // 终点数组不递增
        let data = [0u8, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 5, 0, 3];
        assert!(decode(&data, 0, &mut |_, _| Ok(Outline::default())).is_err());
        // 复合字形：部件数据被截断
        assert!(decode(&[0xFF, 0xFF, 0, 0, 0, 0, 0, 0, 0, 0, 0x20], 0, &mut |_, _| Ok(Outline::default())).is_err());
    }

    #[test]
    fn flatten_handles_off_curve_starts_and_runs() {
        // 全是控制点的三角形：顶点是各中点
        let tri = Outline {
            contours: vec![vec![
                CurvePoint { x: 0.0, y: 0.0, on_curve: false },
                CurvePoint { x: 400.0, y: 0.0, on_curve: false },
                CurvePoint { x: 200.0, y: 300.0, on_curve: false },
            ]],
        };
        let path = flatten(&tri, 1.0);
        assert_eq!(path[0][0], (100.0, 150.0), "起点是首尾控制点的中点");
        let b = bbox(&path);
        assert!(b.2 > 300.0 && b.3 > 200.0, "圆角三角形的包围盒 {b:?}");
        // 以控制点开头、曲上点结尾
        let mixed = Outline {
            contours: vec![vec![
                CurvePoint { x: 100.0, y: 200.0, on_curve: false },
                CurvePoint { x: 200.0, y: 0.0, on_curve: true },
                CurvePoint { x: 0.0, y: 0.0, on_curve: true },
            ]],
        };
        let path = flatten(&mixed, 1.0);
        assert_eq!(path[0][0], (200.0, 0.0), "从第一个曲上点开始");
        assert_eq!(path[0][1], (0.0, 0.0));
        assert!(path[0].len() > 3, "最后一段回到起点应经过控制点");
        assert!(path[0].last().unwrap().0 > 50.0);
    }

    #[test]
    fn sfnt_reader_bounds() {
        let data = [0x12, 0x34, 0x56];
        assert_eq!(sfnt::read_u16(&data, 0), Some(0x1234));
        assert_eq!(sfnt::read_u16(&data, 2), None);
        assert_eq!(sfnt::read_f2dot14(&[0x40, 0x00], 0), Some(1.0));
        assert_eq!(sfnt::read_f2dot14(&[0xC0, 0x00], 0), Some(-1.0));
        assert_eq!(sfnt::read_u32(&[0xFF, 0xFF, 0xFF, 0xFF], 0), Some(u32::MAX));
    }
}
