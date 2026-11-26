#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! 几何与颜色基础类型。所有坐标单位均为 CSS 像素。

/// 轴对齐矩形。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    /// 左上角 x。
    pub x: f32,
    /// 左上角 y。
    pub y: f32,
    /// 宽度。
    pub width: f32,
    /// 高度。
    pub height: f32,
}

impl Rect {
    /// 零矩形。
    pub const ZERO: Rect = Rect { x: 0.0, y: 0.0, width: 0.0, height: 0.0 };

    /// 构造矩形。
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Rect { x, y, width, height }
    }

    /// 左边界。
    pub fn left(self) -> f32 {
        self.x
    }

    /// 上边界。
    pub fn top(self) -> f32 {
        self.y
    }

    /// 右边界。
    pub fn right(self) -> f32 {
        self.x + self.width
    }

    /// 下边界。
    pub fn bottom(self) -> f32 {
        self.y + self.height
    }

    /// 平移。
    pub fn translate(self, dx: f32, dy: f32) -> Rect {
        Rect::new(self.x + dx, self.y + dy, self.width, self.height)
    }

    /// 并集。空矩形被忽略。
    pub fn union(self, other: Rect) -> Rect {
        if self.width <= 0.0 || self.height <= 0.0 {
            return other;
        }
        if other.width <= 0.0 || other.height <= 0.0 {
            return self;
        }
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        Rect::new(x, y, self.right().max(other.right()) - x, self.bottom().max(other.bottom()) - y)
    }
}

/// sRGB 颜色，直线 alpha（非预乘），分量范围 0..=1。
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Color {
    /// 红。
    pub r: f32,
    /// 绿。
    pub g: f32,
    /// 蓝。
    pub b: f32,
    /// alpha，0 为全透明。
    pub a: f32,
}

impl Color {
    /// 全透明。
    pub const TRANSPARENT: Color = Color { r: 0.0, g: 0.0, b: 0.0, a: 0.0 };
    /// 黑。
    pub const BLACK: Color = Color { r: 0.0, g: 0.0, b: 0.0, a: 1.0 };
    /// 白。
    pub const WHITE: Color = Color { r: 1.0, g: 1.0, b: 1.0, a: 1.0 };

    /// 由 8 位分量构造。
    pub const fn rgba8(r: u8, g: u8, b: u8, a: u8) -> Color {
        Color {
            r: r as f32 / 255.0,
            g: g as f32 / 255.0,
            b: b as f32 / 255.0,
            a: a as f32 / 255.0,
        }
    }

    /// 由 8 位分量构造不透明颜色。
    pub const fn rgb8(r: u8, g: u8, b: u8) -> Color {
        Color::rgba8(r, g, b, 255)
    }

    /// 由 0xRRGGBB 构造不透明颜色。
    pub const fn from_rgb24(rgb: u32) -> Color {
        Color::rgb8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
    }

    /// 由 0xRRGGBBAA 构造颜色。
    pub const fn from_rgba32(rgba: u32) -> Color {
        Color::rgba8((rgba >> 24) as u8, (rgba >> 16) as u8, (rgba >> 8) as u8, rgba as u8)
    }

    /// 替换 alpha。
    pub fn with_alpha(self, a: f32) -> Color {
        Color { a, ..self }
    }

    /// 是否完全透明。
    pub fn is_transparent(self) -> bool {
        self.a <= 0.0
    }

    /// 在 sRGB 空间线性插值。`t` 为 0 时返回 self。
    pub fn lerp(self, other: Color, t: f32) -> Color {
        let m = |a: f32, b: f32| a + (b - a) * t;
        Color { r: m(self.r, other.r), g: m(self.g, other.g), b: m(self.b, other.b), a: m(self.a, other.a) }
    }

    /// Porter-Duff `over`：`self` 以自身的 alpha 盖在 `base` 之上（直线 alpha 的饱和合成）。
    pub fn over(self, base: Color) -> Color {
        let a = self.a;
        let out_a = a + base.a * (1.0 - a);
        if out_a <= 0.0 {
            return Color::TRANSPARENT;
        }
        let mix = |top: f32, bottom: f32| (top * a + bottom * base.a * (1.0 - a)) / out_a;
        Color { r: mix(self.r, base.r), g: mix(self.g, base.g), b: mix(self.b, base.b), a: out_a }
    }
}

/// 四边值（上、右、下、左），用于 margin / padding / border。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Edges<T> {
    /// 上。
    pub top: T,
    /// 右。
    pub right: T,
    /// 下。
    pub bottom: T,
    /// 左。
    pub left: T,
}

impl<T: Copy> Edges<T> {
    /// 四边相同。
    pub const fn all(v: T) -> Self {
        Edges { top: v, right: v, bottom: v, left: v }
    }

    /// 分别指定。
    pub const fn new(top: T, right: T, bottom: T, left: T) -> Self {
        Edges { top, right, bottom, left }
    }

    /// 逐边映射。
    pub fn map<U>(self, mut f: impl FnMut(T) -> U) -> Edges<U> {
        Edges {
            top: f(self.top),
            right: f(self.right),
            bottom: f(self.bottom),
            left: f(self.left),
        }
    }
}

impl Edges<f32> {
    /// 左右之和。
    pub fn sum_h(self) -> f32 {
        self.left + self.right
    }

    /// 上下之和。
    pub fn sum_v(self) -> f32 {
        self.top + self.bottom
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn union_ignores_empty() {
        let a = Rect::new(10.0, 10.0, 5.0, 5.0);
        assert_eq!(a.union(Rect::ZERO), a);
        let b = Rect::new(12.0, 20.0, 5.0, 5.0);
        assert_eq!(a.union(b), Rect::new(10.0, 10.0, 7.0, 15.0));
    }

    #[test]
    fn edges() {
        let e = Edges::new(1.0, 2.0, 3.0, 4.0);
        assert_eq!(e.sum_h(), 6.0);
        assert_eq!(e.sum_v(), 4.0);
        assert_eq!(Edges::all(2.0).map(|v| v as i32), Edges::all(2));
    }

    #[test]
    fn colors() {
        assert_eq!(Color::from_rgb24(0xff0000), Color::rgb8(255, 0, 0));
        assert_eq!(Color::WHITE.over(Color::BLACK), Color::WHITE);
        assert_eq!(Color::TRANSPARENT.over(Color::BLACK), Color::BLACK);
        assert_eq!(Color::rgb8(255, 0, 0).with_alpha(0.5).over(Color::rgb8(0, 0, 255)), Color { r: 0.5, g: 0.0, b: 0.5, a: 1.0 });
        assert!(Color::TRANSPARENT.is_transparent());
    }
}
