//! 页面缩放的纯几何与位图重采样（外壳层，U-G7-1 / U-G7-2）。
//!
//! 这里的输入 `src_w`/`src_h` 是离屏逻辑画布尺寸，`dst_w`/`dst_h` 是物理内容
//! 尺寸；换算一律使用二者的**实际比例**，不读名义缩放因子，以便吸收向下取整
//! 带来的误差。模块只做计算，不持有任何浏览器状态。

use zl_geom::Rect;
use zl_paint::Canvas;
use zl_text::PixelSink;

use crate::TOOLBAR_HEIGHT;

/// 由窗口像素尺寸与缩放百分比求逻辑视口尺寸；每轴向下取整后至少为 1。
pub(crate) fn logical_viewport_size(percent: u16, width: u32, content_h: u32) -> (u32, u32) {
    let percent = percent.clamp(50, 200).max(1);
    let scale = percent as f32 / 100.0;
    let logical_w = ((width as f32 / scale).floor().max(1.0)) as u32;
    let logical_h = ((content_h as f32 / scale).floor().max(1.0)) as u32;
    (logical_w, logical_h)
}

/// 最近邻重采样：目标像素取源画布中按像素中心映射到的那一个像素。
///
/// 透明源像素不落笔；输出画布尺寸恒为 `(dst_w, dst_h)`。
pub(crate) fn resample_nearest(src: &Canvas, dst_w: usize, dst_h: usize) -> Canvas {
    let mut out = Canvas::new(dst_w, dst_h);
    let (src_w, src_h) = (src.width().max(1), src.height().max(1));
    let (dst_w, dst_h) = (dst_w.max(1), dst_h.max(1));
    for y in 0..dst_h {
        let sy = ((y as f32 + 0.5) * src_h as f32 / dst_h as f32)
            .floor()
            .max(0.0)
            .min((src_h - 1) as f32) as usize;
        for x in 0..dst_w {
            let sx = ((x as f32 + 0.5) * src_w as f32 / dst_w as f32)
                .floor()
                .max(0.0)
                .min((src_w - 1) as f32) as usize;
            let color = src.get(sx, sy);
            if !color.is_transparent() {
                out.fill_rect(x as f32, y as f32, 1.0, 1.0, color);
            }
        }
    }
    out
}

/// 屏幕坐标（含工具栏）→ 内容区逻辑坐标，像素中心口径。
pub(crate) fn screen_to_logical(
    x: f32,
    y: f32,
    src_w: usize,
    dst_w: usize,
    src_h: usize,
    dst_h: usize,
) -> (f32, f32) {
    let rx = src_w.max(1) as f32 / dst_w.max(1) as f32;
    let ry = src_h.max(1) as f32 / dst_h.max(1) as f32;
    ((x + 0.5) * rx, (y + 0.5 - TOOLBAR_HEIGHT as f32) * ry)
}

/// 内容区逻辑坐标 → 屏幕坐标（含工具栏）。
pub(crate) fn logical_to_screen(
    lx: f32,
    ly: f32,
    src_w: usize,
    dst_w: usize,
    src_h: usize,
    dst_h: usize,
) -> (f32, f32) {
    let rx = dst_w.max(1) as f32 / src_w.max(1) as f32;
    let ry = dst_h.max(1) as f32 / src_h.max(1) as f32;
    (lx * rx, TOOLBAR_HEIGHT as f32 + ly * ry)
}

/// 视口逻辑矩形 → 屏幕矩形（查找高亮与滑块叠加共用同一换算）。
pub(crate) fn logical_rect_to_screen(
    rect: Rect,
    src_w: usize,
    dst_w: usize,
    src_h: usize,
    dst_h: usize,
) -> Rect {
    let (x, y) = logical_to_screen(rect.x, rect.y, src_w, dst_w, src_h, dst_h);
    let rx = dst_w.max(1) as f32 / src_w.max(1) as f32;
    let ry = dst_h.max(1) as f32 / src_h.max(1) as f32;
    Rect::new(x, y, rect.width * rx, rect.height * ry)
}
