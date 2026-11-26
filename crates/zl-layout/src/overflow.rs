//! 溢出裁剪的纯几何辅助：裁剪矩形相交、滚动条占位。
//!
//! 真正把裁剪应用到绘制与命中测试分别在 `zl-paint` 与 `zl-engine` 里做；
//! 这里只提供不依赖布局树的计算，便于单测。

use zl_geom::Rect;

/// 滚动条宽度（px）：够看清又不挤占内容。
pub const SCROLLBAR_WIDTH: f32 = 10.0;

/// 把 `child` 限制在 `clip` 内；不相交时返回 `None`。
pub fn intersect(child: Rect, clip: Option<Rect>) -> Option<Rect> {
    let Some(clip) = clip else { return Some(child) };
    if child.width <= 0.0 || child.height <= 0.0 || clip.width <= 0.0 || clip.height <= 0.0 {
        return None;
    }
    let x = child.x.max(clip.x);
    let y = child.y.max(clip.y);
    let right = child.right().min(clip.right());
    let bottom = child.bottom().min(clip.bottom());
    (right > x && bottom > y).then_some(Rect::new(x, y, right - x, bottom - y))
}

/// 内容是否溢出裁剪盒，以及滚动条占位的矩形（先画在内容之上）。
pub fn scrollbar(clip: Rect, content: Rect) -> Option<Rect> {
    if content.bottom() > clip.bottom() + 0.5 {
        return Some(Rect::new(clip.right() - SCROLLBAR_WIDTH, clip.y, SCROLLBAR_WIDTH, clip.height));
    }
    if content.right() > clip.right() + 0.5 {
        return Some(Rect::new(clip.x, clip.bottom() - SCROLLBAR_WIDTH, clip.width, SCROLLBAR_WIDTH));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clip_intersection() {
        let clip = Rect::new(10.0, 10.0, 100.0, 100.0);
        assert_eq!(intersect(Rect::new(0.0, 0.0, 30.0, 30.0), Some(clip)), Some(Rect::new(10.0, 10.0, 20.0, 20.0)));
        assert_eq!(intersect(Rect::new(200.0, 0.0, 30.0, 30.0), Some(clip)), None);
        assert_eq!(intersect(Rect::new(0.0, 0.0, 30.0, 30.0), None), Some(Rect::new(0.0, 0.0, 30.0, 30.0)));
    }

    #[test]
    fn scrollbar_placeholder() {
        let clip = Rect::new(0.0, 0.0, 100.0, 50.0);
        assert_eq!(scrollbar(clip, Rect::new(0.0, 0.0, 100.0, 40.0)), None);
        assert_eq!(scrollbar(clip, Rect::new(0.0, 0.0, 100.0, 80.0)), Some(Rect::new(90.0, 0.0, 10.0, 50.0)));
        assert_eq!(scrollbar(clip, Rect::new(0.0, 0.0, 160.0, 50.0)), Some(Rect::new(0.0, 40.0, 100.0, 10.0)));
    }
}
