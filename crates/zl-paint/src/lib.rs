#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! 绘制：把不可变的布局树光栅化到画布，并编码为 PNG。
//!
//! 画布是直线 alpha（非预乘）的 RGBA 浮点像素。所有图元都按 1 个像素宽的盒式滤波器
//! 做抗锯齿，因此分数坐标的边缘不会被硬切。这里没有任何 GPU 或系统调用依赖，
//! 输出的字节流交给 [`zl_platform`] 去上屏或落盘。

use std::ops::Range;
use std::path::Path;

use zl_css::BorderStyle;
use zl_geom::{Color, Edges, Rect};
use zl_layout::{ContainerScroll, Fragment, FragmentKind, LayoutTree};
use zl_text::{PixelSink, TextEngine};

pub mod region;

pub use region::{paint_tree_region, paint_tree_region_scrolled};

/// 像素矩形画布。
#[derive(Debug, Clone)]
pub struct Canvas {
    width: usize,
    height: usize,
    pixels: Vec<Color>,
}

impl Canvas {
    /// 创建全透明画布。
    pub fn new(width: usize, height: usize) -> Self {
        Canvas { width, height, pixels: vec![Color::TRANSPARENT; width * height] }
    }

    /// 宽度（像素）。
    pub fn width(&self) -> usize {
        self.width
    }

    /// 高度（像素）。
    pub fn height(&self) -> usize {
        self.height
    }

    /// 整体填充。
    pub fn fill(&mut self, color: Color) {
        if color.is_transparent() {
            return;
        }
        if color.a >= 1.0 {
            self.pixels.fill(color);
            return;
        }
        for p in &mut self.pixels {
            *p = color.over(*p);
        }
    }

    /// 读取一个像素；越界返回透明。
    pub fn get(&self, x: usize, y: usize) -> Color {
        if x < self.width && y < self.height {
            self.pixels[y * self.width + x]
        } else {
            Color::TRANSPARENT
        }
    }

    /// 把另一张画布叠到本画布的 `(x, y)` 处；越界部分自动裁掉。
    ///
    /// 浏览器外壳用它把网页内容贴到工具栏下方，避免为拼图引入第三方库。
    pub fn blit_canvas(&mut self, other: &Canvas, x: i32, y: i32) {
        for row in 0..other.height {
            let py = y + row as i32;
            if py < 0 || py as usize >= self.height {
                continue;
            }
            for col in 0..other.width {
                let px = x + col as i32;
                if px < 0 || px as usize >= self.width {
                    continue;
                }
                let src = other.pixels[row * other.width + col];
                if src.is_transparent() {
                    continue;
                }
                let dst = &mut self.pixels[py as usize * self.width + px as usize];
                *dst = if src.a >= 1.0 { src } else { src.over(*dst) };
            }
        }
    }

    /// 整幅画布按整数像素平移；空出的边条置为透明，由调用方填底色。
    pub fn scroll_by(&mut self, dx: i32, dy: i32) {
        if dx == 0 && dy == 0 {
            return;
        }
        let (width, height) = (self.width as i32, self.height as i32);
        let old = self.pixels.clone();
        for row in 0..height as usize {
            for col in 0..width as usize {
                let sx = col as i32 - dx;
                let sy = row as i32 - dy;
                self.pixels[row * self.width + col] = if sx >= 0 && sy >= 0 && sx < width && sy < height {
                    old[sy as usize * self.width + sx as usize]
                } else {
                    Color::TRANSPARENT
                };
            }
        }
    }

    /// 8 位 RGBA 字节流（自上而下，每像素 4 字节）。
    pub fn rgba8(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.pixels.len() * 4);
        for p in &self.pixels {
            let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
            out.extend_from_slice(&[q(p.r), q(p.g), q(p.b), q(p.a)]);
        }
        out
    }

    /// 8 位 BGRA 字节流，供 Windows 的 DIB（小端 32 位像素）直接上屏。
    pub fn bgra8(&self) -> Vec<u8> {
        let mut out = self.rgba8();
        for px in out.as_chunks_mut::<4>().0 {
            px.swap(0, 2);
        }
        out
    }

    /// 编码为 PNG。
    pub fn to_png(&self) -> Vec<u8> {
        encode_png(self.width as u32, self.height as u32, &self.rgba8())
    }

    /// 保存为 PNG 文件。
    pub fn save_png(&self, path: &Path) -> std::io::Result<()> {
        std::fs::write(path, self.to_png())
    }
}

impl PixelSink for Canvas {
    fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: Color) {
        if color.is_transparent() || w <= 0.0 || h <= 0.0 {
            return;
        }
        for row in span(y, y + h, self.height) {
            let cy = coverage(y, y + h, row);
            if cy <= 0.0 {
                continue;
            }
            for col in span(x, x + w, self.width) {
                let c = cy * coverage(x, x + w, col);
                if c <= 0.0 {
                    continue;
                }
                let i = row * self.width + col;
                if c >= 1.0 && color.a >= 1.0 {
                    self.pixels[i] = color;
                } else {
                    self.pixels[i] = color.with_alpha(color.a * c).over(self.pixels[i]);
                }
            }
        }
    }

    fn blit_mask(&mut self, mask: &[u8], width: usize, height: usize, x: i32, y: i32, color: Color) {
        if color.is_transparent() {
            return;
        }
        for r in 0..height {
            let Some(py) = (y + r as i32).to_usize(self.height) else { continue };
            for c in 0..width {
                let m = mask[r * width + c];
                if m == 0 {
                    continue;
                }
                let Some(px) = (x + c as i32).to_usize(self.width) else { continue };
                let i = py * self.width + px;
                if m == 255 && color.a >= 1.0 {
                    self.pixels[i] = color;
                } else {
                    self.pixels[i] = color.with_alpha(color.a * (m as f32 / 255.0)).over(self.pixels[i]);
                }
            }
        }
    }
}

/// 把整数像素坐标限制在 `0..limit` 内。
trait ToPixelIndex {
    fn to_usize(self, limit: usize) -> Option<usize>;
}

impl ToPixelIndex for i32 {
    fn to_usize(self, limit: usize) -> Option<usize> {
        usize::try_from(self).ok().filter(|&v| v < limit)
    }
}

/// 与区间 `[start, end)` 相交的像素下标。
fn span(start: f32, end: f32, limit: usize) -> Range<usize> {
    let lo = (start.floor().max(0.0) as usize).min(limit);
    let hi = (end.ceil().max(0.0) as usize).min(limit);
    lo..hi.max(lo)
}

/// 像素 `i` 被区间 `[start, end)` 覆盖的比例。
fn coverage(start: f32, end: f32, i: usize) -> f32 {
    let lo = i as f32;
    (end.min(lo + 1.0) - start.max(lo)).clamp(0.0, 1.0)
}

/// 边框盒四个边各自占据的矩形（上、右、下、左）。
fn border_rects(rect: Rect, width: Edges<f32>) -> [Rect; 4] {
    let inner = Rect::new(rect.x + width.left, rect.y + width.top, rect.width - width.sum_h(), rect.height - width.sum_v());
    [
        Rect::new(rect.x, rect.y, rect.width, width.top),
        Rect::new(inner.right(), inner.y, width.right, inner.height),
        Rect::new(rect.x, inner.bottom(), rect.width, width.bottom),
        Rect::new(rect.x, inner.y, width.left, inner.height),
    ]
}

/// 绘制一圈边框。`rect` 是边框盒。
pub fn draw_border(canvas: &mut Canvas, rect: Rect, width: Edges<f32>, style: Edges<BorderStyle>, color: Edges<Color>) {
    let rects = border_rects(rect, width);
    let widths = [width.top, width.right, width.bottom, width.left];
    let styles = [style.top, style.right, style.bottom, style.left];
    let colors = [color.top, color.right, color.bottom, color.left];
    for i in 0..4 {
        let (w, c) = (widths[i], colors[i]);
        if w <= 0.0 || c.is_transparent() || matches!(styles[i], BorderStyle::None) {
            continue;
        }
        let r = rects[i];
        let horizontal = i == 0 || i == 2;
        match styles[i] {
            BorderStyle::Dashed => dashed(canvas, r, horizontal, 3.0 * w, 3.0 * w, c),
            BorderStyle::Dotted => dashed(canvas, r, horizontal, w, w, c),
            _ => canvas.fill_rect(r.x, r.y, r.width, r.height, c),
        }
    }
}

/// 沿一条边按「实段 / 空段」交替绘制。
///
/// 接收 `&mut dyn PixelSink` 是为了让增量路径把每一段实线裁到脏区，同时虚线相位
/// 仍在**未裁剪的完整边条**上递推；全量路径传入 `&mut Canvas` 自动强转，源码与字节不变。
fn dashed(sink: &mut dyn PixelSink, r: Rect, horizontal: bool, on: f32, off: f32, color: Color) {
    let (start, end, cross, thickness) = if horizontal { (r.x, r.right(), r.y, r.height) } else { (r.y, r.bottom(), r.x, r.width) };
    let mut s = start;
    while s < end {
        let e = (s + on).min(end);
        if horizontal {
            sink.fill_rect(s, cross, e - s, thickness, color);
        } else {
            sink.fill_rect(cross, s, thickness, e - s, color);
        }
        s = e + off;
    }
}

/// 增量脏区专用边框绘制：几何取**未被 region 裁剪**的边框盒，落笔裁到脏区。
///
/// 公开 [`draw_border`] 的签名与函数体逐字不动；全量 `region=None` 仍调用它。
/// 这里用 `ClippedSink` 裁每一条边，避免 `border_rects` 以脏区截断后的矩形反推
/// 下边框位置，从而根治整数滚动时视口末行 1px 的接缝。
fn draw_border_region(
    canvas: &mut Canvas,
    rect: Rect,
    region: Rect,
    width: Edges<f32>,
    style: Edges<BorderStyle>,
    color: Edges<Color>,
) {
    let rects = border_rects(rect, width);
    let widths = [width.top, width.right, width.bottom, width.left];
    let styles = [style.top, style.right, style.bottom, style.left];
    let colors = [color.top, color.right, color.bottom, color.left];
    let mut sink = ClippedSink { canvas, clip: region };
    for i in 0..4 {
        let (w, c) = (widths[i], colors[i]);
        if w <= 0.0 || c.is_transparent() || matches!(styles[i], BorderStyle::None) {
            continue;
        }
        let r = rects[i];
        let horizontal = i == 0 || i == 2;
        match styles[i] {
            BorderStyle::Dashed => dashed(&mut sink, r, horizontal, 3.0 * w, 3.0 * w, c),
            BorderStyle::Dotted => dashed(&mut sink, r, horizontal, w, w, c),
            _ => sink.fill_rect(r.x, r.y, r.width, r.height, c),
        }
    }
}

/// 把布局树画到画布上。
///
/// `scroll` 是滚动偏移（从布局坐标里减去）；布局是整篇文档的，滚动不触发重新布局。
/// 画布底色不在这里处理：文档自己的背景就是根元素盒子的背景。
pub fn paint_tree(tree: &LayoutTree, text: &dyn TextEngine, canvas: &mut Canvas, scroll: (f32, f32)) {
    paint_tree_scrolled(tree, text, canvas, scroll, &ContainerScroll::new());
}

/// 带容器滚动偏移的整树绘制。
///
/// `container_scroll` 是文档坐标下的正向滚动量；页面级 `scroll` 语义不变。
/// 没有容器偏移时与 [`paint_tree`] 逐像素一致。
pub fn paint_tree_scrolled(
    tree: &LayoutTree,
    text: &dyn TextEngine,
    canvas: &mut Canvas,
    scroll: (f32, f32),
    container_scroll: &ContainerScroll,
) {
    paint_fragment(&tree.root, text, canvas, -scroll.0, -scroll.1, (0.0, 0.0), None, None, container_scroll);
}

/// 绘制 / 命中共用的层级键：数值越小越先画，命中时按相反的次序取。
///
/// 普通流块在第 0 层；`position != static` 且 z-index:auto/0 的定位盒在第 1 层；
/// 显式 z-index 按数值顺延。这样定位盒盖住普通流块与 z-index 排序共用同一把尺子（S10）。
pub fn paint_z(frag: &Fragment) -> i32 {
    if matches!(frag.style.position, zl_css::Position::Static) {
        0
    } else if frag.style.z_index == 0 {
        1
    } else if frag.style.z_index > 0 {
        frag.style.z_index.saturating_add(1)
    } else {
        frag.style.z_index
    }
}

/// 按层级键升序、同层按树序绘制子片段；`region` 为视口坐标的绘制窗口。
// 绘制递归的参数都是独立坐标/裁剪输入，合成结构体没有额外收益。
#[allow(clippy::too_many_arguments)]
fn paint_children(
    frag: &Fragment,
    text: &dyn TextEngine,
    canvas: &mut Canvas,
    dx: f32,
    dy: f32,
    view: (f32, f32),
    clip: Option<Rect>,
    region: Option<Rect>,
    container_scroll: &ContainerScroll,
) {
    let mut indices: Vec<usize> = (0..frag.children.len()).collect();
    indices.sort_by_key(|&i| (paint_z(&frag.children[i]), i as i64));
    for i in indices {
        paint_fragment(&frag.children[i], text, canvas, dx, dy, view, clip, region, container_scroll);
    }
}

/// 盒式抗锯齿宽 1 像素：相交判定把被绘制矩形外扩 1 像素。
fn intersects_region(rect: Rect, region: Rect) -> bool {
    rect.x - 1.0 < region.right()
        && rect.y - 1.0 < region.bottom()
        && rect.right() + 1.0 > region.x
        && rect.bottom() + 1.0 > region.y
}

/// 文本绘制的输出代理：把字形的 `fill_rect` / `blit_mask` 严格限制在脏区内。
///
/// `TextEngine` 已经以 `&mut dyn PixelSink` 为输出，因此无需改公开 trait；
/// 非文本分支同样把背景/边框/滚动条裁到 region，两边口径一致。
struct ClippedSink<'a> {
    canvas: &'a mut Canvas,
    clip: Rect,
}

impl PixelSink for ClippedSink<'_> {
    fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: Color) {
        let r = intersect_rect(Rect::new(x, y, w, h), self.clip);
        if r.width > 0.0 && r.height > 0.0 {
            self.canvas.fill_rect(r.x, r.y, r.width, r.height, color);
        }
    }

    fn blit_mask(&mut self, mask: &[u8], width: usize, height: usize, x: i32, y: i32, color: Color) {
        let left = self.clip.x.ceil() as i32;
        let top = self.clip.y.ceil() as i32;
        let right = self.clip.right().floor() as i32;
        let bottom = self.clip.bottom().floor() as i32;
        let (x0, y0) = (x.max(left), y.max(top));
        let (x1, y1) = ((x + width as i32).min(right), (y + height as i32).min(bottom));
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let (sx, sy) = ((x0 - x) as usize, (y0 - y) as usize);
        let (w, h) = ((x1 - x0) as usize, (y1 - y0) as usize);
        let clipped: Vec<u8> = (sy..sy + h)
            .flat_map(|row| mask[row * width + sx..row * width + sx + w].iter().copied())
            .collect();
        self.canvas.blit_mask(&clipped, w, h, x0, y0, color);
    }
}

/// 绘制侧与命中侧共用同一换算：`viewport = doc + tx + view`，`view = −Σ祖先容器偏移`。
/// `inherited_clip` 在「本层偏移后的文档坐标」里；`position: fixed` 的 tx 与 view 都归零（S5）。
// 与 paint_children 同理：坐标、裁剪与偏移表各自独立传入。
#[allow(clippy::too_many_arguments)]
fn paint_fragment(
    frag: &Fragment,
    text: &dyn TextEngine,
    canvas: &mut Canvas,
    dx: f32,
    dy: f32,
    view: (f32, f32),
    inherited_clip: Option<Rect>,
    region: Option<Rect>,
    container_scroll: &ContainerScroll,
) {
    if frag.style.display == zl_css::Display::None || frag.style.visibility == zl_css::Visibility::Hidden {
        return;
    }
    let fixed = frag.style.position == zl_css::Position::Fixed;
    // 裁剪盒始终留在文档坐标；只有写入视口坐标时才叠加 tx + view。
    let (tdx, tdy) = if fixed { (0.0, 0.0) } else { (dx + view.0, dy + view.1) };
    let rect = frag.rect.translate(tdx, tdy);
    let clip_doc = match (inherited_clip, frag.clip) {
        (Some(a), Some(b)) => Some(intersect_rect(a, b)),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    };
    // 自己的背景与边框只受祖先裁剪；自己的 clip 只约束子内容。
    let own_clip = inherited_clip.map(|c| c.translate(tdx, tdy));
    if let Some(c) = own_clip {
        if rect.x >= c.right() || rect.y >= c.bottom() || rect.right() <= c.x || rect.bottom() <= c.y {
            return;
        }
    }
    // 区域过滤只跳过自身绘制，仍要递归子节点：脱流/fixed 子盒可能落在父盒之外。
    let in_region = region.is_none_or(|r| intersects_region(rect, r));
    if frag.kind == FragmentKind::Text {
        if !in_region {
            return;
        }
        let limited = intersect_rect(rect, clip_doc.map(|c| c.translate(tdx, tdy)).unwrap_or(rect));
        if limited.width <= 0.0 || limited.height <= 0.0 {
            return;
        }
        // 字重经由 draw_styled 传递（默认实现忽略它，点阵字体不受影响）
        let style = zl_text::TextStyle { weight: frag.style.font_weight };
        if let Some(r) = region {
            // 字形必须裁到脏区：否则跨边界文本会在调用方未清的像素上二次合成而变暗。
            let mut sink = ClippedSink { canvas, clip: r };
            text.draw_styled(&mut sink, &frag.text, limited.x, frag.baseline + tdy, frag.style.font_size, frag.style.color, style);
        } else {
            text.draw_styled(canvas, &frag.text, limited.x, frag.baseline + tdy, frag.style.font_size, frag.style.color, style);
        }
        return;
    }
    // box_rect 是未与脏区相交的边框盒；全量路径下 paint_rect 与它数值恒等。
    let box_rect = intersect_rect(rect, own_clip.unwrap_or(rect));
    let paint_rect = match region {
        Some(r) => intersect_rect(box_rect, r),
        None => box_rect,
    };
    if in_region && paint_rect.width > 0.0 && paint_rect.height > 0.0 {
        if !frag.style.background.is_transparent() {
            canvas.fill_rect(paint_rect.x, paint_rect.y, paint_rect.width, paint_rect.height, frag.style.background);
        }
        match region {
            None => draw_border(canvas, paint_rect, frag.border, frag.style.border_style, frag.style.border_color),
            Some(r) => draw_border_region(canvas, box_rect, r, frag.border, frag.style.border_style, frag.style.border_color),
        }
    }

    // 只有可滚容器命中偏移表时才换算子层坐标；clip 同步进入子层坐标系（D-70）。
    let scrolled = if !fixed && frag.clip.is_some() && matches!(frag.style.overflow, zl_css::Overflow::Scroll | zl_css::Overflow::Auto) {
        frag.node.and_then(|n| container_scroll.get(&n)).copied()
    } else {
        None
    };
    let (child_view, child_clip) = match scrolled {
        // 内容上移 c 后，可见窗口在内容坐标里下移 c，所以裁剪盒沿文档坐标 +c。
        Some((cx, cy)) => ((view.0 - cx, view.1 - cy), clip_doc.map(|c| c.translate(cx, cy))),
        None => (view, clip_doc),
    };
    let child_view = if fixed { (0.0, 0.0) } else { child_view };
    let child_tx = if fixed { (0.0, 0.0) } else { (dx, dy) };
    paint_children(frag, text, canvas, child_tx.0, child_tx.1, child_view, child_clip, region, container_scroll);

    // 滚动条占位画在内容之上（B07）：内容并集按未滚动 doc 坐标算，条固定在 clip 右缘（D-69）。
    if in_region {
        if let Some(c) = frag.clip {
            if matches!(frag.style.overflow, zl_css::Overflow::Scroll | zl_css::Overflow::Auto) {
                let clip = c.translate(tdx, tdy);
                let mut content = Rect::ZERO;
                for child in &frag.children {
                    content = content.union(child.rect);
                }
                let content = content.translate(tdx, tdy);
                if let Some(bar) = zl_layout::overflow::scrollbar(clip, content) {
                    let bar = match region {
                        Some(r) => intersect_rect(bar, r),
                        None => bar,
                    };
                    canvas.fill_rect(bar.x, bar.y, bar.width, bar.height, zl_geom::Color::rgb8(222, 222, 222));
                }
            }
        }
    }
}

/// 两个矩形的交集；不相交时返回零矩形。
fn intersect_rect(a: Rect, b: Rect) -> Rect {
    let x = a.x.max(b.x);
    let y = a.y.max(b.y);
    let right = a.right().min(b.right());
    let bottom = a.bottom().min(b.bottom());
    Rect::new(x, y, (right - x).max(0.0), (bottom - y).max(0.0))
}

/// 编码为 PNG（8 位 RGBA）。
///
/// zlib 流只用「存储块」（不压缩）：PNG 解码是逐字节确定的格式，用最简单的方式保证
/// 正确性，不引入 deflate 实现。文件会比压缩过的大，但对界面截图完全够用。
pub fn encode_png(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    assert_eq!(rgba.len(), (width as usize) * (height as usize) * 4, "pixel buffer size mismatch");
    let mut out = Vec::new();
    out.extend_from_slice(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);

    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]); // 位深 8，颜色类型 6（RGBA）
    push_chunk(&mut out, b"IHDR", &ihdr);

    // 每行前面一个过滤字节 0（不过滤）
    let stride = width as usize * 4;
    let mut raw = Vec::with_capacity((stride + 1) * height as usize);
    for row in rgba.chunks_exact(stride) {
        raw.push(0);
        raw.extend_from_slice(row);
    }
    push_chunk(&mut out, b"IDAT", &zlib_stored(&raw));
    push_chunk(&mut out, b"IEND", &[]);
    out
}

fn push_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let mut checked = Vec::with_capacity(4 + data.len());
    checked.extend_from_slice(kind);
    checked.extend_from_slice(data);
    out.extend_from_slice(&crc32(&checked).to_be_bytes());
}

/// 用存储块封装的 zlib 流。
fn zlib_stored(data: &[u8]) -> Vec<u8> {
    let mut out = vec![0x78, 0x01]; // CMF: deflate, 32K 窗口；FLG: 无字典，检查位通过
    let mut rest = data;
    while !rest.is_empty() {
        let take = rest.len().min(65535);
        let (block, tail) = rest.split_at(take);
        let final_block = tail.is_empty();
        out.push(u8::from(final_block)); // BFINAL + BTYPE 00
        out.extend_from_slice(&(take as u16).to_le_bytes());
        out.extend_from_slice(&(!(take as u16)).to_le_bytes());
        out.extend_from_slice(block);
        rest = tail;
    }
    out.extend_from_slice(&adler32(data).to_be_bytes());
    out
}

/// Adler-32。
pub fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in data {
        a = (a + byte as u32) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

/// CRC-32（PNG / zlib 使用的多项式）。
pub fn crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (n, slot) in table.iter_mut().enumerate() {
        let mut c = n as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
        *slot = c;
    }
    let mut c = !0u32;
    for &byte in data {
        c = table[((c ^ byte as u32) & 0xff) as usize] ^ (c >> 8);
    }
    !c
}

#[cfg(test)]
mod tests {
    use super::*;
    use zl_css::compute_styles;
    use zl_html::parse;
    use zl_layout::layout;
    use zl_text::BitmapFont;

    fn close(a: Color, b: Color) -> bool {
        // 8 位量化的容差
        (a.r - b.r).abs() < 2.0 / 255.0 && (a.g - b.g).abs() < 2.0 / 255.0 && (a.b - b.b).abs() < 2.0 / 255.0 && (a.a - b.a).abs() < 2.0 / 255.0
    }

    /// 从 HTML 渲染到画布。
    pub fn render(html: &str, width: usize) -> Canvas {
        let dom = parse(html.as_bytes());
        let styles = compute_styles(&dom, &[], width as f32, 600.0);
        let tree = layout(&dom, &styles, width as f32, &BitmapFont);
        let mut canvas = Canvas::new(width, tree.content_height.ceil().max(1.0) as usize);
        canvas.fill(Color::WHITE);
        paint_tree(&tree, &BitmapFont, &mut canvas, (0.0, 0.0));
        canvas
    }

    #[test]
    fn fill_is_antialiased_and_clipped() {
        let mut c = Canvas::new(4, 1);
        c.fill(Color::WHITE);
        c.fill_rect(0.5, 0.0, 1.0, 1.0, Color::rgb8(255, 0, 0));
        let half = Color::rgb8(255, 128, 128);
        assert!(close(c.get(0, 0), half), "{:?}", c.get(0, 0));
        assert!(close(c.get(1, 0), half), "{:?}", c.get(1, 0));
        assert!(close(c.get(2, 0), Color::WHITE));
        // 越界不 panic，负坐标被裁掉
        c.fill_rect(-5.0, -5.0, 3.0, 20.0, Color::BLACK);
        c.fill_rect(3.5, 0.0, 10.0, 1.0, Color::rgb8(0, 0, 255));
        assert!(close(c.get(0, 0), half));
        assert!(close(c.get(3, 0), Color::rgb8(128, 128, 255)));
    }

    #[test]
    fn blit_mask_blends() {
        let mut c = Canvas::new(2, 1);
        c.fill(Color::BLACK);
        c.blit_mask(&[255, 128], 2, 1, 0, 0, Color::WHITE);
        assert!(close(c.get(0, 0), Color::WHITE));
        assert!(close(c.get(1, 0), Color::rgb8(128, 128, 128)), "{:?}", c.get(1, 0));
    }

    #[test]
    fn checksums_match_reference_values() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(adler32(b"Wikipedia"), 0x11E6_0398);
    }

    #[test]
    fn png_layout_is_well_formed() {
        let px = [1, 2, 3, 4, 5, 6, 7, 8];
        let png = encode_png(2, 1, &px);
        assert_eq!(&png[..8], &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
        assert_eq!(&png[8..16], &[0, 0, 0, 13, b'I', b'H', b'D', b'R']);
        assert_eq!(&png[16..24], &[0, 0, 0, 2, 0, 0, 0, 1], "2x1");
        assert_eq!(&png[24..29], &[8, 6, 0, 0, 0]);
        assert_eq!(&png[29..33], &crc32(b"IHDR\x00\x00\x00\x02\x00\x00\x00\x01\x08\x06\x00\x00\x00").to_be_bytes());
        let data = 33 + 8;
        let len = u32::from_be_bytes([png[33], png[34], png[35], png[36]]) as usize;
        let z = &png[data..data + len];
        assert_eq!(&z[..2], &[0x78, 0x01]);
        // 存储块头 5 字节：BFINAL+BTYPE、LEN、NLEN
        assert_eq!(&z[2..7], &[1, 9, 0, 0xF6, 0xFF], "final stored block of 9 bytes");
        assert_eq!(&z[7..16], &[0, 1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(&z[16..], &adler32(&[0, 1, 2, 3, 4, 5, 6, 7, 8]).to_be_bytes());
        let mut checked = b"IDAT".to_vec();
        checked.extend_from_slice(z);
        assert_eq!(&png[data + len..data + len + 4], &crc32(&checked).to_be_bytes());
        assert_eq!(&png[data + len + 4..], &[0, 0, 0, 0, b'I', b'E', b'N', b'D', 0xAE, 0x42, 0x60, 0x82]);
        // 超过 65535 字节时拆成多个存储块：第二块 4465 字节 = 0x1171
        let big = vec![0u8; 70_000];
        let z = zlib_stored(&big);
        assert_eq!(&z[2..7], &[0, 0xFF, 0xFF, 0x00, 0x00]);
        assert_eq!(&z[7 + 65535..12 + 65535], &[1, 0x71, 0x11, 0x8E, 0xEE]);
    }

    #[test]
    fn paints_background_border_and_text() {
        let c = render(
            "<div style='width: 100px; height: 40px; background: rgb(255, 0, 0); border: 4px solid blue; color: white; padding: 10px'>Hi</div>",
            200,
        );
        assert!(close(c.get(50, 20), Color::rgb8(255, 0, 0)), "{:?}", c.get(50, 20));
        assert!(close(c.get(1, 20), Color::rgb8(0, 0, 255)), "left border");
        assert!(close(c.get(50, 1), Color::rgb8(0, 0, 255)), "top border");
        assert!(close(c.get(150, 20), Color::WHITE), "outside");
        // 白字落在红色背景上：文字区域里应存在纯白像素
        let has_white = (15..40).flat_map(|x| (15..35).map(move |y| (x, y))).any(|(x, y)| close(c.get(x, y), Color::WHITE));
        assert!(has_white);
    }

    #[test]
    fn dashed_border_has_gaps() {
        let c = render("<div style='width: 120px; height: 40px; border: 2px dashed black'></div>", 200);
        assert!(close(c.get(1, 1), Color::BLACK), "dash starts at the corner");
        assert!(close(c.get(7, 1), Color::WHITE), "gap after a 6px dash: {:?}", c.get(7, 1));
        assert!(close(c.get(13, 1), Color::BLACK), "second dash");
        assert!(close(c.get(1, 13), Color::WHITE), "gap on the left side too");
    }

    #[test]
    fn scroll_shifts_everything() {
        let dom = parse(b"<div style='height: 20px; background: black'></div><div style='height: 20px; background: red'></div>");
        let styles = compute_styles(&dom, &[], 100.0, 600.0);
        let tree = layout(&dom, &styles, 100.0, &BitmapFont);
        let mut c = Canvas::new(100, 30);
        c.fill(Color::WHITE);
        paint_tree(&tree, &BitmapFont, &mut c, (0.0, 10.0));
        assert!(close(c.get(5, 5), Color::BLACK));
        assert!(close(c.get(5, 15), Color::rgb8(255, 0, 0)));
        assert!(close(c.get(5, 29), Color::rgb8(255, 0, 0)));
    }
}
