//! 局部重绘（D04）：只重画与脏区相交的片段。
//!
//! 遍历顺序与 `paint_children` 完全一致（`(paint_z, 树序)` 升序），只是跳过不相交的片段；
//! 脏区在文档坐标里给出，换算到视口坐标后传给 `paint_fragment`，`fixed` 子树的归零逻辑
//! 因此仍然生效。本函数**不清底色**：调用方先用背景色填同一矩形，再按序重绘。

use zl_geom::Rect;
use zl_layout::{ContainerScroll, LayoutTree};
use zl_text::TextEngine;

use crate::{paint_fragment, Canvas};

/// 只重绘 `region` 与绘制结果相交的片段；`region` 是文档坐标，返回实际重绘的视口矩形。
///
/// 不清底色：调用方先用背景色填同一矩形，随后本函数按 `paint_z` 顺序重绘。
/// **所有写入严格限制在 `region` 换算出的视口矩形内**：片段的相交判定各自外扩 1 像素
/// 以覆盖盒式抗锯齿，但文字/背景/边框/滚动条都被裁到窗口内，绝不写调用方未清的像素。
/// 超出画布的部分 clamp，不 wrap。
pub fn paint_tree_region(
    tree: &LayoutTree,
    text: &dyn TextEngine,
    canvas: &mut Canvas,
    scroll: (f32, f32),
    region: Rect,
) -> Rect {
    paint_tree_region_scrolled(tree, text, canvas, scroll, region, &ContainerScroll::new())
}

/// 带容器滚动偏移的局部重绘；`region` 是文档坐标（含容器偏移），其余同 [`paint_tree_region`]。
pub fn paint_tree_region_scrolled(
    tree: &LayoutTree,
    text: &dyn TextEngine,
    canvas: &mut Canvas,
    scroll: (f32, f32),
    region: Rect,
    container_scroll: &ContainerScroll,
) -> Rect {
    let viewport_region = region.translate(-scroll.0, -scroll.1);
    paint_fragment(
        &tree.root,
        text,
        canvas,
        -scroll.0,
        -scroll.1,
        (0.0, 0.0),
        None,
        Some(viewport_region),
        container_scroll,
    );

    let x0 = viewport_region.x.max(0.0);
    let y0 = viewport_region.y.max(0.0);
    let x1 = viewport_region.right().min(canvas.width() as f32);
    let y1 = viewport_region.bottom().min(canvas.height() as f32);
    Rect::new(x0, y0, (x1 - x0).max(0.0), (y1 - y0).max(0.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use zl_css::compute_styles;
    use zl_geom::Color;
    use zl_html::parse;
    use zl_layout::layout_viewport;
    use zl_text::{BitmapFont, PixelSink};

    /// 先把底色填满再局部重绘一条带，整幅画布必须与全量重绘逐字节相同。
    #[test]
    fn region_repaint_matches_full_repaint() {
        let html = "<div style='height:20px;background:#f00'>a</div><div style='height:20px;background:#0f0'>b</div><div style='height:20px;background:#00f'>c</div>";
        let dom = parse(html.as_bytes());
        let styles = compute_styles(&dom, &[], 100.0, 600.0);
        let tree = layout_viewport(&dom, &styles, 100.0, 600.0, &BitmapFont);
        let mut full = Canvas::new(100, 60);
        full.fill(Color::WHITE);
        crate::paint_tree(&tree, &BitmapFont, &mut full, (0.0, 0.0));

        // 模拟上一帧的完整画布：清掉脏带后只重画这一带。
        let mut partial = full.clone();
        let band = Rect::new(0.0, 19.0, 100.0, 22.0);
        partial.fill_rect(band.x, band.y, band.width, band.height, Color::WHITE);
        let painted = paint_tree_region(&tree, &BitmapFont, &mut partial, (0.0, 0.0), band);
        assert!(painted.width > 0.0 && painted.height > 0.0);
        let (a, b) = (partial.rgba8(), full.rgba8());
        let diff = a.iter().zip(b.iter()).position(|(x, y)| x != y);
        if let Some(i) = diff {
            let (x, y) = ((i / 4) % 100, (i / 4) / 100);
            panic!("首处差异 ({x},{y}): 局部={:?} 全量={:?}", &a[i..i + 4], &b[i..i + 4]);
        }
    }

    #[test]
    fn region_repaint_never_writes_outside_window() {
        // QA BUG-3 回归：跨脏区边界的文本不得在调用方未清的像素上二次合成。
        let html = "<div style='width:100px;height:24px;color:#333;background:#fff'>Zhulong 文本</div>";
        let dom = parse(html.as_bytes());
        let styles = compute_styles(&dom, &[], 100.0, 600.0);
        let tree = layout_viewport(&dom, &styles, 100.0, 600.0, &BitmapFont);
        let mut full = Canvas::new(100, 24);
        crate::paint_tree(&tree, &BitmapFont, &mut full, (0.0, 0.0));
        let original = full.rgba8();

        let band = Rect::new(0.0, 10.0, 100.0, 5.0);
        let painted = paint_tree_region(&tree, &BitmapFont, &mut full, (0.0, 0.0), band);
        assert_eq!(painted, band);
        let after = full.rgba8();
        for y in 0..24 {
            for x in 0..100 {
                if (x as f32) >= band.x && (x as f32) < band.right() && (y as f32) >= band.y && (y as f32) < band.bottom() {
                    continue;
                }
                let i = (y * 100 + x) * 4;
                assert_eq!(&after[i..i + 4], &original[i..i + 4], "窗口外像素 ({x},{y}) 被改写");
            }
        }
    }

    #[test]
    fn scroll_by_moves_pixels_and_keeps_exposed_strips() {
        let mut canvas = Canvas::new(4, 1);
        canvas.fill(Color::WHITE);
        canvas.fill_rect(0.0, 0.0, 1.0, 1.0, Color::BLACK);
        canvas.scroll_by(1, 0);
        assert_eq!(canvas.get(1, 0), Color::BLACK);
        assert_eq!(canvas.get(0, 0), Color::TRANSPARENT, "空出的边条置透明，由调用方填底色");
        canvas.scroll_by(-1, 0);
        assert_eq!(canvas.get(0, 0), Color::BLACK);
    }
}
