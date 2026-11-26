//! 覆盖率光栅化：扫描线非零环绕填充，输出 8 位覆盖度掩码。
//!
//! 每个像素行在竖直方向取 [`SAMPLES`] 个采样行；每个采样行上，与轮廓的交点按 x 排序后
//! 用非零环绕数得到区间，区间与像素列的重叠长度就是精确的水平覆盖率。
//! 于是水平方向是解析精确的，竖直方向有 4 级近似，对 12px 以上的文字足够平滑。
//! 外接框 50% 覆盖恰好得到 128（见测试）。

/// 每个像素行的竖直采样数。
pub const SAMPLES: u32 = 4;
/// 掩码单边上限（像素）；超出视为病态字形，拒绝分配。
const MAX_SIDE: usize = 4096;
/// 掩码总像素上限。
const MAX_PIXELS: usize = 4 << 20;

/// 8 位覆盖度掩码：`data[y * width + x]`，0 为透明、255 为不透明。
///
/// `left / top` 是掩码左上角相对绘制原点（笔位置、基线）的像素偏移，
/// 可以是负数（字形向左上方超出原点是常态）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mask {
    /// 宽度（像素）。
    pub width: usize,
    /// 高度（像素）。
    pub height: usize,
    /// 左上角相对原点的 x 偏移。
    pub left: i32,
    /// 左上角相对原点的 y 偏移。
    pub top: i32,
    /// 覆盖度，行优先。
    pub data: Vec<u8>,
}

impl Mask {
    /// 空掩码（没有任何像素）。
    pub fn empty() -> Mask {
        Mask { width: 0, height: 0, left: 0, top: 0, data: Vec::new() }
    }

    /// 是否为空。
    pub fn is_empty(&self) -> bool {
        self.width == 0 || self.height == 0
    }

    /// 相对掩码左上角的覆盖度；越界返回 0。
    pub fn coverage(&self, x: i32, y: i32) -> u8 {
        if x < 0 || y < 0 || x as usize >= self.width || y as usize >= self.height {
            return 0;
        }
        self.data[y as usize * self.width + x as usize]
    }
}

/// 一条非水平边：从 (x0, y0) 到 (x1, y1)，`dir` 为 +1（向上走，y 增大）或 -1。
struct Edge {
    x0: f32,
    y0: f32,
    dx: f32,
    dy: f32,
    ymin: f32,
    ymax: f32,
    dir: i32,
}

/// 把像素坐标（y 向下）的闭合路径填充成掩码。路径为空或只有水平边（没有面积）时返回空掩码；
/// 外接框退化成零宽/零高、坐标不是有限数、或超过 [`MAX_SIDE`] / [`MAX_PIXELS`]（病态坐标）时返回 `None`。
pub fn fill_path(path: &[Vec<(f32, f32)>]) -> Option<Mask> {
    let mut edges: Vec<Edge> = Vec::new();
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for contour in path {
        if contour.len() < 3 {
            continue;
        }
        for i in 0..contour.len() {
            let (x0, y0) = contour[i];
            let (x1, y1) = contour[(i + 1) % contour.len()];
            if !(x0.is_finite() && y0.is_finite() && x1.is_finite() && y1.is_finite()) {
                return None;
            }
            min_x = min_x.min(x0).min(x1);
            min_y = min_y.min(y0).min(y1);
            max_x = max_x.max(x0).max(x1);
            max_y = max_y.max(y0).max(y1);
            if y0 != y1 {
                edges.push(Edge {
                    x0,
                    y0,
                    dx: x1 - x0,
                    dy: y1 - y0,
                    ymin: y0.min(y1),
                    ymax: y0.max(y1),
                    dir: if y1 > y0 { 1 } else { -1 },
                });
            }
        }
    }
    if edges.is_empty() {
        return Some(Mask::empty());
    }
    let left = min_x.floor();
    let top = min_y.floor();
    let width = (max_x.ceil() - left) as usize;
    let height = (max_y.ceil() - top) as usize;
    if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE || width * height > MAX_PIXELS {
        return None;
    }

    let mut data = vec![0u8; width * height];
    let mut acc = vec![0f32; width];
    let mut crossings: Vec<(f32, i32)> = Vec::new();
    let samples = SAMPLES as f32;
    for py in 0..height {
        acc.iter_mut().for_each(|v| *v = 0.0);
        for k in 0..SAMPLES {
            let y = top + py as f32 + (k as f32 + 0.5) / samples;
            crossings.clear();
            for e in &edges {
                if e.ymin <= y && y < e.ymax {
                    let t = (y - e.y0) / e.dy;
                    crossings.push((e.x0 + t * e.dx, e.dir));
                }
            }
            crossings.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut winding = 0i32;
            let mut start = 0.0;
            for &(x, dir) in &crossings {
                if winding == 0 {
                    start = x;
                }
                winding += dir;
                if winding == 0 {
                    accumulate(start, x, left, &mut acc);
                }
            }
        }
        let row = &mut data[py * width..(py + 1) * width];
        for (px, v) in acc.iter().enumerate() {
            if *v > 0.0 {
                row[px] = coverage_byte(*v / samples);
            }
        }
    }
    Some(Mask { width, height, left: left as i32, top: top as i32, data })
}

/// 把采样行上 `[start, end)` 这段被覆盖的区间按精确长度累加进各像素列（`ox` 是掩码左边的坐标）。
fn accumulate(start: f32, end: f32, ox: f32, acc: &mut [f32]) {
    if end <= start {
        return;
    }
    let first = (start - ox).floor().max(0.0) as usize;
    let last = ((end - ox).ceil() as usize).min(acc.len());
    for (px, slot) in acc.iter_mut().enumerate().take(last).skip(first) {
        let column_start = ox + px as f32;
        let overlap = end.min(column_start + 1.0) - start.max(column_start);
        if overlap > 0.0 {
            *slot += overlap;
        }
    }
}

fn coverage_byte(fraction: f32) -> u8 {
    (fraction * 255.0).round().clamp(0.0, 255.0) as u8
}

/// 水平膨胀掩码（合成加粗）：每个像素取左右 `radius` 像素范围内覆盖度的最大值。
/// 掩码因此左右各加宽 `⌈radius⌉` 像素，`left` 相应左移。
pub fn dilate_h(mask: &Mask, radius: f32) -> Mask {
    if mask.is_empty() || !(radius.is_finite() && radius > 0.0) {
        return mask.clone();
    }
    let whole = radius.floor() as usize;
    let frac = radius - whole as f32;
    let grow = whole + usize::from(frac > 0.0);
    let width = mask.width + 2 * grow;
    let mut data = vec![0u8; width * mask.height];
    let lerp = |a: u8, b: u8, t: f32| -> u8 { (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round() as u8 };
    for row in 0..mask.height {
        let src = &mask.data[row * mask.width..(row + 1) * mask.width];
        let dst = &mut data[row * width..(row + 1) * width];
        let sample = |i: isize| -> u8 {
            if i < 0 || i as usize >= src.len() {
                0
            } else {
                src[i as usize]
            }
        };
        for (x, out) in dst.iter_mut().enumerate() {
            let mx = x as isize - grow as isize;
            let mut best = 0u8;
            for i in mx - whole as isize..=mx + whole as isize {
                best = best.max(sample(i));
            }
            if frac > 0.0 {
                let lo = mx - whole as isize;
                let hi = mx + whole as isize;
                best = best.max(lerp(sample(lo - 1), sample(lo), 1.0 - frac)).max(lerp(sample(hi), sample(hi + 1), frac));
            }
            *out = best;
        }
    }
    Mask { width, height: mask.height, left: mask.left - grow as i32, top: mask.top, data }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(x0: f32, y0: f32, x1: f32, y1: f32) -> Vec<(f32, f32)> {
        vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)]
    }

    #[test]
    fn unit_square_half_coverage_is_128() {
        // 左半边被覆盖
        let mask = fill_path(&[square(0.0, 0.0, 0.5, 1.0)]).unwrap();
        assert_eq!((mask.width, mask.height, mask.left, mask.top), (1, 1, 0, 0));
        assert_eq!(mask.data, [128]);
        // 上半边被覆盖（竖直方向 4 个采样行里正好 2 个）
        let mask = fill_path(&[square(0.0, 0.0, 1.0, 0.5)]).unwrap();
        assert_eq!(mask.data, [128]);
        // 对角线三角形：每个采样行的覆盖长度 1 - y，平均正好一半
        let mask = fill_path(&[vec![(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)]]).unwrap();
        assert_eq!(mask.data, [128]);
        // 整个像素
        let mask = fill_path(&[square(0.0, 0.0, 1.0, 1.0)]).unwrap();
        assert_eq!(mask.data, [255]);
    }

    #[test]
    fn placement_and_edges() {
        let mask = fill_path(&[square(1.0, 1.0, 3.0, 3.0)]).unwrap();
        assert_eq!((mask.width, mask.height, mask.left, mask.top), (2, 2, 1, 1));
        assert!(mask.data.iter().all(|&v| v == 255));
        // 负坐标：外接框从 -2 开始，fractional 边缘有抗锯齿
        let mask = fill_path(&[square(-1.5, -1.5, 0.5, 0.5)]).unwrap();
        assert_eq!((mask.left, mask.top, mask.width, mask.height), (-2, -2, 3, 3));
        assert_eq!(mask.coverage(0, 0), 64, "左上角像素只覆盖 1/4");
        assert_eq!(mask.coverage(1, 1), 255);
        assert_eq!(mask.coverage(2, 2), 64);
        assert_eq!(mask.coverage(-1, 0), 0, "越界为 0");
        assert_eq!(mask.coverage(3, 3), 0);
    }

    #[test]
    fn nonzero_winding_fills_overlap_and_honours_holes() {
        // 两条同向的嵌套正方形：非零规则下内部仍被填满（奇偶规则会挖洞）
        let same = [square(0.0, 0.0, 2.0, 2.0), square(0.5, 0.5, 1.5, 1.5)];
        let mask = fill_path(&same).unwrap();
        assert!(mask.data.iter().all(|&v| v == 255), "{:?}", mask.data);
        // 内圈反向 → 中间是孔
        let hole = [square(0.0, 0.0, 3.0, 3.0), square(1.0, 1.0, 2.0, 2.0).into_iter().rev().collect()];
        let mask = fill_path(&hole).unwrap();
        assert_eq!(mask.data, [255, 255, 255, 255, 0, 255, 255, 255, 255]);
    }

    #[test]
    fn empty_and_oversized_paths() {
        assert!(fill_path(&[]).unwrap().is_empty());
        assert!(fill_path(&[vec![(0.0, 0.0), (1.0, 0.0)]]).unwrap().is_empty(), "两个点没有面积");
        assert!(fill_path(&[vec![(0.0, 0.0), (f32::NAN, 1.0), (1.0, 1.0)]]).is_none(), "NaN 坐标拒绝");
        assert!(fill_path(&[square(0.0, 0.0, 1e9, 1.0)]).is_none(), "超大外接框拒绝");
        let big = square(0.0, 0.0, MAX_SIDE as f32, MAX_SIDE as f32);
        assert!(fill_path(&[big]).is_none(), "超过总像素上限");
    }

    #[test]
    fn horizontal_dilation_widens_mask() {
        let mask = Mask { width: 1, height: 2, left: 5, top: -3, data: vec![255, 128] };
        let wide = dilate_h(&mask, 1.0);
        assert_eq!((wide.width, wide.left, wide.top), (3, 4, -3));
        assert_eq!(wide.data, [255, 255, 255, 128, 128, 128]);
        let sub = dilate_h(&mask, 0.5);
        assert_eq!(sub.width, 3, "0.5 像素也至少加宽一格");
        assert_eq!((sub.coverage(0, 0), sub.coverage(1, 0), sub.coverage(2, 0)), (128, 255, 128));
        assert_eq!(dilate_h(&mask, 0.0), mask, "半径为 0 原样返回");
        assert!(dilate_h(&Mask::empty(), 2.0).is_empty());
    }
}
