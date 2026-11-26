//! 相对 / 绝对 / 固定定位的几何计算。
//!
//! 包含块的判定规则：
//! - `fixed`：初始包含块（视口），不随滚动与祖先而变；
//! - `absolute`：最近的 `position != static` 祖先的**内边距盒**，否则退化为初始包含块；
//! - `relative`：正常流位置本身，只按四边偏移平移。

use zl_css::{Length, Style};
use zl_geom::Edges;

/// 解析四边偏移：`auto` 视作 0（静态位置由布局阶段另外给出）。
pub fn insets(edges: Edges<Length>, basis_w: f32, basis_h: f32) -> Edges<f32> {
    let resolve = |l: Length, basis: f32| match l {
        Length::Auto => 0.0,
        Length::Px(v) => v,
        Length::Percent(p) => basis * p / 100.0,
    };
    Edges::new(resolve(edges.top, basis_h), resolve(edges.right, basis_w), resolve(edges.bottom, basis_h), resolve(edges.left, basis_w))
}

/// 相对定位的位移：`left - right`，`top - bottom`。
pub fn relative_offset(style: &Style, basis_w: f32, basis_h: f32) -> (f32, f32) {
    let i = insets(style.insets, basis_w, basis_h);
    let x = match (style.insets.left, style.insets.right) {
        (Length::Auto, Length::Auto) => 0.0,
        _ => i.left - i.right,
    };
    let y = match (style.insets.top, style.insets.bottom) {
        (Length::Auto, Length::Auto) => 0.0,
        _ => i.top - i.bottom,
    };
    (x, y)
}

/// 绝对定位盒子在包含块内的左上角。
///
/// `static` 是它本来会出现在正常流里的位置；四边都是 `auto` 时使用它。
pub fn absolute_origin(style: &Style, cb: (f32, f32, f32, f32), size: (f32, f32), static_pos: (f32, f32)) -> (f32, f32) {
    let (cb_x, cb_y, cb_w, cb_h) = cb;
    let i = insets(style.insets, cb_w, cb_h);
    let x = match (style.insets.left, style.insets.right) {
        (Length::Auto, Length::Auto) => static_pos.0,
        (Length::Auto, _) => cb_x + cb_w - i.right - size.0,
        _ => cb_x + i.left,
    };
    let y = match (style.insets.top, style.insets.bottom) {
        (Length::Auto, Length::Auto) => static_pos.1,
        (Length::Auto, _) => cb_y + cb_h - i.bottom - size.1,
        _ => cb_y + i.top,
    };
    (x, y)
}

#[cfg(test)]
mod tests {
    use super::*;
    use zl_css::Position;

    #[test]
    fn relative_offsets() {
        let style = Style { position: Position::Relative, insets: Edges::new(Length::Px(4.0), Length::Px(9.0), Length::Px(2.0), Length::Px(7.0)), ..Style::INITIAL };
        assert_eq!(relative_offset(&style, 100.0, 50.0), (-2.0, 2.0));
        let style = Style { insets: Edges::new(Length::Percent(10.0), Length::Auto, Length::Auto, Length::Auto), ..Style::INITIAL };
        assert_eq!(relative_offset(&style, 100.0, 50.0), (0.0, 5.0));
    }

    #[test]
    fn absolute_resolves_against_containing_block() {
        let style = Style { position: Position::Absolute, insets: Edges::new(Length::Px(10.0), Length::Auto, Length::Auto, Length::Px(20.0)), ..Style::INITIAL };
        assert_eq!(absolute_origin(&style, (50.0, 60.0, 200.0, 100.0), (30.0, 15.0), (0.0, 0.0)), (70.0, 70.0));
        let style = Style {
            position: Position::Absolute,
            insets: Edges::new(Length::Auto, Length::Px(8.0), Length::Px(4.0), Length::Auto),
            ..Style::INITIAL
        };
        assert_eq!(absolute_origin(&style, (50.0, 60.0, 200.0, 100.0), (30.0, 15.0), (0.0, 0.0)), (212.0, 141.0));
        let style = Style { position: Position::Absolute, ..Style::INITIAL };
        assert_eq!(absolute_origin(&style, (50.0, 60.0, 200.0, 100.0), (30.0, 15.0), (7.0, 9.0)), (7.0, 9.0));
    }
}
