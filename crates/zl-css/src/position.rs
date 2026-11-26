//! 定位类属性：`position`、四边偏移、`z-index`、`vertical-align`、`visibility`，
//! 以及布局需要的 `float` / `clear` / `overflow`。
//!
//! 这里只做「字符串 → 计算样式」这一步；百分比Offset保留到布局阶段再解析，
//! 因为包含块的尺寸只有布局时才知道。

use zl_geom::Edges;

use crate::parser::Value;
use crate::style::{px_length, Ctx, Length};

/// `position`。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Position {
    /// 正常流。
    #[default]
    Static,
    /// 相对自身正常位置偏移，仍然占位。
    Relative,
    /// 相对最近的定位祖先偏移，脱离正常流。
    Absolute,
    /// 相对视口偏移，脱离正常流。
    Fixed,
}

/// `vertical-align`。本内核只实现最常用的几个关键字。
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum VerticalAlign {
    /// 基线与父盒基线对齐（默认）。
    #[default]
    Baseline,
    /// 盒顶与行盒顶对齐。
    Top,
    /// 盒中与行盒基线附近的中间对齐。
    Middle,
    /// 盒底与行盒底对齐。
    Bottom,
    /// 上标。
    Super,
    /// 下标。
    Sub,
    /// 固定的上下偏移。
    Length(Length),
}

/// `visibility`。`hidden` 仍占位，只是不绘制。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Visibility {
    /// 可见。
    #[default]
    Visible,
    /// 不可见但占位。
    Hidden,
    /// 折叠，表格行列的特殊值，这里与 `hidden` 同义。
    Collapse,
}

/// `float`。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Float {
    /// 不浮动。
    #[default]
    None,
    /// 靠左浮动。
    Left,
    /// 靠右浮动。
    Right,
}

/// `clear`。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Clear {
    /// 不清除。
    #[default]
    None,
    /// 清除左浮动。
    Left,
    /// 清除右浮动。
    Right,
    /// 清除两侧浮动。
    Both,
}

/// `overflow`。单个值同时作用于横纵两个方向，够覆盖本里程碑的裁剪场景。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Overflow {
    /// 不裁剪。
    #[default]
    Visible,
    /// 裁剪且不提供滚动条。
    Hidden,
    /// 裁剪并画滚动条占位。
    Scroll,
    /// 溢出时才画滚动条占位。
    Auto,
}

impl Overflow {
    /// 是否裁剪子内容。
    pub fn clips(self) -> bool {
        matches!(self, Overflow::Hidden | Overflow::Scroll | Overflow::Auto)
    }
}

fn ident(v: &[Value], word: &str) -> bool {
    matches!(v, [Value::Ident(k)] if k.eq_ignore_ascii_case(word))
}

/// 解析 `position`。
pub(crate) fn p_position(v: &[Value], _ctx: &Ctx) -> Option<Position> {
    Some(if ident(v, "relative") {
        Position::Relative
    } else if ident(v, "absolute") {
        Position::Absolute
    } else if ident(v, "fixed") {
        Position::Fixed
    } else if ident(v, "static") {
        Position::Static
    } else {
        return None;
    })
}

/// 解析单个偏移值（`auto` 表示「按静态位置」）。
pub(crate) fn p_inset_single(x: &Value, ctx: &Ctx) -> Option<Length> {
    if matches!(x, Value::Ident(k) if k.eq_ignore_ascii_case("auto")) {
        return Some(Length::Auto);
    }
    match x {
        Value::Dimension(n, crate::parser::Unit::Percent) => Some(Length::Percent(*n)),
        _ => px_length(x, ctx.font_size, 0.0, ctx).map(Length::Px),
    }
}

/// 解析 `top` / `right` / `bottom` / `left` 的单个值。
pub(crate) fn p_inset(v: &[Value], ctx: &Ctx) -> Option<Length> {
    p_inset_single(v.first()?, ctx)
}

/// 解析 `inset` 简写。
pub(crate) fn p_insets(v: &[Value], ctx: &Ctx) -> Option<Edges<Length>> {
    let values: Vec<Length> = v.iter().filter(|x| !matches!(x, Value::Delim(_))).map(|x| p_inset_single(x, ctx)).collect::<Option<_>>()?;
    let (t, r, b, l) = match values.as_slice() {
        [a] => (*a, *a, *a, *a),
        [v, h] => (*v, *h, *v, *h),
        [t, h, b] => (*t, *h, *b, *h),
        [t, r, b, l] => (*t, *r, *b, *l),
        _ => return None,
    };
    Some(Edges::new(t, r, b, l))
}

/// 解析 `z-index`：无单位整数，`auto` 等同 0。
pub(crate) fn p_z_index(v: &[Value], _ctx: &Ctx) -> Option<i32> {
    match v {
        [Value::Number(n)] => Some(n.round() as i32),
        [Value::Ident(k)] if k.eq_ignore_ascii_case("auto") => Some(0),
        _ => None,
    }
}

/// 解析 `vertical-align`。
pub(crate) fn p_vertical_align(v: &[Value], ctx: &Ctx) -> Option<VerticalAlign> {
    if let [Value::Ident(k)] = v {
        let align = match k.to_ascii_lowercase().as_str() {
            "baseline" => VerticalAlign::Baseline,
            "top" => VerticalAlign::Top,
            "middle" => VerticalAlign::Middle,
            "bottom" => VerticalAlign::Bottom,
            "super" => VerticalAlign::Super,
            "sub" => VerticalAlign::Sub,
            _ => return None,
        };
        return Some(align);
    }
    p_inset(v, ctx).map(VerticalAlign::Length)
}

/// 解析 `visibility`。
pub(crate) fn p_visibility(v: &[Value], _ctx: &Ctx) -> Option<Visibility> {
    Some(if ident(v, "hidden") {
        Visibility::Hidden
    } else if ident(v, "collapse") {
        Visibility::Collapse
    } else if ident(v, "visible") {
        Visibility::Visible
    } else {
        return None;
    })
}

/// 解析 `float`。
pub(crate) fn p_float(v: &[Value], _ctx: &Ctx) -> Option<Float> {
    Some(if ident(v, "left") {
        Float::Left
    } else if ident(v, "right") {
        Float::Right
    } else if ident(v, "none") {
        Float::None
    } else {
        return None;
    })
}

/// 解析 `clear`。
pub(crate) fn p_clear(v: &[Value], _ctx: &Ctx) -> Option<Clear> {
    Some(if ident(v, "left") {
        Clear::Left
    } else if ident(v, "right") {
        Clear::Right
    } else if ident(v, "both") {
        Clear::Both
    } else if ident(v, "none") {
        Clear::None
    } else {
        return None;
    })
}

/// 解析 `overflow`。
pub(crate) fn p_overflow(v: &[Value], _ctx: &Ctx) -> Option<Overflow> {
    Some(if ident(v, "hidden") {
        Overflow::Hidden
    } else if ident(v, "scroll") {
        Overflow::Scroll
    } else if ident(v, "auto") {
        Overflow::Auto
    } else if ident(v, "visible") {
        Overflow::Visible
    } else {
        return None;
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{compute_styles, parse_stylesheet};
    use zl_html::parse;

    fn style_of(css: &str) -> crate::Style {
        let dom = parse(b"<p class='target'>x</p>");
        let sheet = parse_stylesheet(css);
        let tree = compute_styles(&dom, std::slice::from_ref(&sheet), 800.0, 600.0);
        let node = dom.descendants(dom.document()).find(|&n| dom.has_class(n, "target")).unwrap();
        *tree.get(node).unwrap()
    }

    #[test]
    fn position_properties_parse_and_inherit() {
        let s = style_of(".target { position: absolute; top: 10px; right: 20%; bottom: auto; left: -3px; z-index: 7; visibility: hidden; vertical-align: middle; float: right; clear: both; overflow: auto }");
        assert_eq!(s.position, Position::Absolute);
        assert_eq!(s.insets.top, Length::Px(10.0));
        assert_eq!(s.insets.right, Length::Percent(20.0));
        assert_eq!(s.insets.bottom, Length::Auto);
        assert_eq!(s.insets.left, Length::Px(-3.0));
        assert_eq!(s.z_index, 7);
        assert_eq!(s.visibility, Visibility::Hidden);
        assert_eq!(s.vertical_align, VerticalAlign::Middle);
        assert_eq!(s.float, Float::Right);
        assert_eq!(s.clear, Clear::Both);
        assert_eq!(s.overflow, Overflow::Auto);

        // visibility 可继承；position / z-index / float 不继承
        let dom = parse(b"<div style='visibility: hidden; position: fixed; z-index: 9; float: left'><p class='target'>x</p></div>");
        let sheet = parse_stylesheet("");
        let tree = compute_styles(&dom, std::slice::from_ref(&sheet), 800.0, 600.0);
        let node = dom.descendants(dom.document()).find(|&n| dom.has_class(n, "target")).unwrap();
        let s = tree.get(node).unwrap();
        assert_eq!(s.visibility, Visibility::Hidden);
        assert_eq!(s.position, Position::Static);
        assert_eq!(s.z_index, 0);
        assert_eq!(s.float, Float::None);
    }

    #[test]
    fn inset_shorthand_and_sides() {
        let s = style_of(".target { inset: 1px 2px; left: 9px }");
        assert_eq!(s.insets.top, Length::Px(1.0));
        assert_eq!(s.insets.right, Length::Px(2.0));
        assert_eq!(s.insets.bottom, Length::Px(1.0));
        assert_eq!(s.insets.left, Length::Px(9.0));
        assert_eq!(s.insets, Edges::new(Length::Px(1.0), Length::Px(2.0), Length::Px(1.0), Length::Px(9.0)));
        // 关键字大小写不敏感；非法值被忽略
        let s = style_of(".target { position: FIXED; z-index: nope; vertical-align: top }");
        assert_eq!(s.position, Position::Fixed);
        assert_eq!(s.z_index, 0);
        assert_eq!(s.vertical_align, VerticalAlign::Top);
    }
}
