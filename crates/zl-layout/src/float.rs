//! 浮动盒子的几何描述与行盒绕排辅助。
//!
//! 这里不负责布局（需要 `Layouter` 与文本引擎），只描述「一行里被浮动占据的左右宽度」，
//! 让行的断行器可以把可用宽度收窄。

use zl_css::Float;
use zl_geom::Rect;

/// 一个已经布局好的浮动盒子对行盒的影响范围。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FloatBox {
    /// 浮动方向。
    pub side: Float,
    /// 占据的顶部（页面坐标）。
    pub top: f32,
    /// 占据的底部（页面坐标）。
    pub bottom: f32,
    /// 占据区间的左边界。
    pub left: f32,
    /// 占据区间的右边界。
    pub right: f32,
}

impl FloatBox {
    /// 由片段矩形与外边距构造。
    pub fn new(side: Float, rect: Rect, margin: zl_geom::Edges<f32>) -> FloatBox {
        FloatBox {
            side,
            top: rect.y - margin.top,
            bottom: rect.bottom() + margin.bottom,
            left: rect.x - margin.left,
            right: rect.right() + margin.right,
        }
    }

    /// 是否与 `[top, bottom)` 这一段行盒重叠。
    pub fn overlaps(&self, top: f32, bottom: f32) -> bool {
        self.bottom > top + 0.01 && self.top < bottom - 0.01
    }
}

/// 计算某一行能用的左右内缩量（相对容器内容区 `[x, x+width)`）。
///
/// 返回 `(左内缩, 右内缩)`。
pub fn insets(floats: &[FloatBox], x: f32, width: f32, top: f32, height: f32) -> (f32, f32) {
    let (mut left, mut right) = (0.0f32, 0.0f32);
    for f in floats {
        if !f.overlaps(top, top + height) {
            continue;
        }
        match f.side {
            Float::Left => left = left.max((f.right - x).min(width)),
            Float::Right => right = right.max((x + width - f.left).min(width)),
            Float::None => {}
        }
    }
    // 两侧加起来不能超过行宽，否则退化成零宽行
    if left + right > width {
        let half = width / 2.0;
        (left.min(half), right.min(half))
    } else {
        (left, right)
    }
}

/// `clear` 要求盒子顶部落到哪：返回所有相关浮动底部之下的位置。
pub fn clear_y(floats: &[FloatBox], cursor: f32, clear: zl_css::Clear) -> f32 {
    let mut bottom = cursor;
    for f in floats {
        let relevant = match clear {
            zl_css::Clear::Left => f.side == Float::Left,
            zl_css::Clear::Right => f.side == Float::Right,
            zl_css::Clear::Both => true,
            zl_css::Clear::None => false,
        };
        if relevant && f.bottom > cursor {
            bottom = bottom.max(f.bottom);
        }
    }
    bottom
}

#[cfg(test)]
mod tests {
    use super::*;
    use zl_css::Clear;

    #[test]
    fn line_insets_wrap_around_floats() {
        let left = FloatBox::new(Float::Left, Rect::new(0.0, 0.0, 40.0, 20.0), zl_geom::Edges::all(0.0));
        let right = FloatBox::new(Float::Right, Rect::new(80.0, 0.0, 20.0, 20.0), zl_geom::Edges::all(0.0));
        assert_eq!(insets(&[left, right], 0.0, 100.0, 0.0, 16.0), (40.0, 20.0));
        assert_eq!(insets(&[left, right], 0.0, 100.0, 24.0, 16.0), (0.0, 0.0), "浮动之下的行占满宽度");
        assert_eq!(insets(&[], 0.0, 100.0, 0.0, 16.0), (0.0, 0.0));
    }

    #[test]
    fn clear_moves_below_floats() {
        let left = FloatBox::new(Float::Left, Rect::new(0.0, 0.0, 40.0, 30.0), zl_geom::Edges::all(0.0));
        assert_eq!(clear_y(&[left], 4.0, Clear::Right), 4.0);
        assert_eq!(clear_y(&[left], 4.0, Clear::Left), 30.0);
        assert_eq!(clear_y(&[left], 4.0, Clear::Both), 30.0);
        assert_eq!(clear_y(&[left], 40.0, Clear::Both), 40.0);
    }
}
