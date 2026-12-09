//! Flexbox 的属性解析与计算样式。单轴 flex 的布局在 `zl-layout` 中完成。

use crate::parser::Value;
use crate::style::{px_length, Ctx, Length};

/// `flex-direction`。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FlexDirection {
    /// 主轴从左到右。
    #[default]
    Row,
    /// 主轴从右到左。
    RowReverse,
    /// 主轴从上到下。
    Column,
    /// 主轴从下到上。
    ColumnReverse,
}

impl FlexDirection {
    /// 主轴是否水平。
    pub fn is_row(self) -> bool {
        matches!(self, FlexDirection::Row | FlexDirection::RowReverse)
    }

    /// 主轴是否反向。
    pub fn is_reverse(self) -> bool {
        matches!(self, FlexDirection::RowReverse | FlexDirection::ColumnReverse)
    }
}

/// `flex-wrap`。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FlexWrap {
    /// 单行。
    #[default]
    Nowrap,
    /// 多行，从上往下。
    Wrap,
    /// 多行，从下往上。
    WrapReverse,
}

/// `justify-content`：主轴对齐。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum JustifyContent {
    /// 起点。
    #[default]
    Start,
    /// 居中。
    Center,
    /// 终点。
    End,
    /// 两端对齐：剩余空间均分到项目之间。
    SpaceBetween,
    /// 每个项目两侧各分一半剩余空间。
    SpaceAround,
    /// 所有空隙等分（含首尾）。
    SpaceEvenly,
}

/// `align-items`：交叉轴对齐。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AlignItems {
    /// 拉伸填满交叉轴。
    #[default]
    Stretch,
    /// 起点。
    Start,
    /// 居中。
    Center,
    /// 终点。
    End,
    /// 按项目基线对齐；本内核按起点处理。
    Baseline,
}

/// `align-self`：单个 flex item 覆盖容器的 `align-items`。初始值 `Auto`，不继承。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AlignSelf {
    /// 沿用容器的 `align-items`。
    #[default]
    Auto,
    /// 交叉轴起点。
    Start,
    /// 交叉轴居中。
    Center,
    /// 交叉轴终点。
    End,
    /// 拉伸填满交叉轴。
    Stretch,
    /// 按基线对齐；本内核按起点处理。
    Baseline,
}

fn ident(v: &[Value], word: &str) -> bool {
    matches!(v, [Value::Ident(k)] if k.eq_ignore_ascii_case(word))
}

/// 解析 `flex-direction`。
pub(crate) fn p_flex_direction(v: &[Value], _ctx: &Ctx) -> Option<FlexDirection> {
    Some(if ident(v, "row") {
        FlexDirection::Row
    } else if ident(v, "row-reverse") {
        FlexDirection::RowReverse
    } else if ident(v, "column") {
        FlexDirection::Column
    } else if ident(v, "column-reverse") {
        FlexDirection::ColumnReverse
    } else {
        return None;
    })
}

/// 解析 `flex-wrap`。
pub(crate) fn p_flex_wrap(v: &[Value], _ctx: &Ctx) -> Option<FlexWrap> {
    Some(if ident(v, "nowrap") {
        FlexWrap::Nowrap
    } else if ident(v, "wrap") {
        FlexWrap::Wrap
    } else if ident(v, "wrap-reverse") {
        FlexWrap::WrapReverse
    } else {
        return None;
    })
}

/// 解析 `flex-grow` / `flex-shrink`：非负数字。
pub(crate) fn p_flex_factor(v: &[Value], _ctx: &Ctx) -> Option<f32> {
    match v {
        [Value::Number(n)] if *n >= 0.0 => Some(*n),
        _ => None,
    }
}

/// 解析 `flex-basis`。
pub(crate) fn p_flex_basis(v: &[Value], ctx: &Ctx) -> Option<Length> {
    if ident(v, "auto") || ident(v, "content") {
        return Some(Length::Auto);
    }
    match v.first()? {
        Value::Dimension(n, crate::parser::Unit::Percent) => Some(Length::Percent(*n)),
        x => px_length(x, ctx.font_size, 0.0, ctx).map(Length::Px),
    }
}

/// 解析 `justify-content`。
pub(crate) fn p_justify_content(v: &[Value], _ctx: &Ctx) -> Option<JustifyContent> {
    Some(if ident(v, "flex-start") || ident(v, "start") || ident(v, "left") {
        JustifyContent::Start
    } else if ident(v, "center") {
        JustifyContent::Center
    } else if ident(v, "flex-end") || ident(v, "end") || ident(v, "right") {
        JustifyContent::End
    } else if ident(v, "space-between") {
        JustifyContent::SpaceBetween
    } else if ident(v, "space-around") {
        JustifyContent::SpaceAround
    } else if ident(v, "space-evenly") {
        JustifyContent::SpaceEvenly
    } else {
        return None;
    })
}

/// 解析 `align-items`。
pub(crate) fn p_align_items(v: &[Value], _ctx: &Ctx) -> Option<AlignItems> {
    Some(if ident(v, "stretch") {
        AlignItems::Stretch
    } else if ident(v, "flex-start") || ident(v, "start") {
        AlignItems::Start
    } else if ident(v, "center") {
        AlignItems::Center
    } else if ident(v, "flex-end") || ident(v, "end") {
        AlignItems::End
    } else if ident(v, "baseline") {
        AlignItems::Baseline
    } else {
        return None;
    })
}

/// 解析 `align-self`；非法值返回 `None`，计算样式保持 `Auto`（裁定 D-62）。
pub(crate) fn p_align_self(v: &[Value], _ctx: &Ctx) -> Option<AlignSelf> {
    Some(if ident(v, "auto") {
        AlignSelf::Auto
    } else if ident(v, "stretch") {
        AlignSelf::Stretch
    } else if ident(v, "flex-start") || ident(v, "start") {
        AlignSelf::Start
    } else if ident(v, "center") {
        AlignSelf::Center
    } else if ident(v, "flex-end") || ident(v, "end") {
        AlignSelf::End
    } else if ident(v, "baseline") {
        AlignSelf::Baseline
    } else {
        return None;
    })
}

/// 解析 `gap`（也用于 `row-gap` / `column-gap`）。
pub(crate) fn p_gap(v: &[Value], ctx: &Ctx) -> Option<f32> {
    let x = v.first()?;
    if ident(std::slice::from_ref(x), "normal") {
        return Some(0.0);
    }
    px_length(x, ctx.font_size, 0.0, ctx).map(|px| px.max(0.0))
}

/// 解析 `flex` 简写：`grow [shrink]? [basis]?`，或 `none` / `auto`。
pub(crate) fn p_flex(v: &[Value], ctx: &Ctx) -> Option<(f32, f32, Length)> {
    if ident(v, "none") {
        return Some((0.0, 0.0, Length::Auto));
    }
    if ident(v, "auto") {
        return Some((1.0, 1.0, Length::Auto));
    }
    let mut grow = None;
    let mut shrink = None;
    let mut basis = None;
    for x in v {
        if let Some((value, slot)) = match p_flex_factor(std::slice::from_ref(x), ctx) {
            Some(n) if grow.is_none() => Some((n, 0)),
            Some(n) if shrink.is_none() => Some((n, 1)),
            _ => None,
        } {
            if slot == 0 {
                grow = Some(value);
            } else {
                shrink = Some(value);
            }
            continue;
        }
        if basis.is_none() {
            if let Some(b) = p_flex_basis(std::slice::from_ref(x), ctx) {
                basis = Some(b);
                continue;
            }
        }
        return None;
    }
    Some((grow.unwrap_or(1.0), shrink.unwrap_or(1.0), basis.unwrap_or(Length::Px(0.0))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{compute_styles, parse_stylesheet};
    use zl_html::parse;

    fn style_of(css: &str) -> crate::Style {
        let dom = parse(b"<div class='target'>x</div>");
        let sheet = parse_stylesheet(css);
        let tree = compute_styles(&dom, std::slice::from_ref(&sheet), 800.0, 600.0);
        let node = dom.descendants(dom.document()).find(|&n| dom.has_class(n, "target")).unwrap();
        *tree.get(node).unwrap()
    }

    #[test]
    fn flex_properties_parse() {
        let s = style_of(".target { display: flex; flex-direction: column; flex-wrap: wrap; justify-content: space-between; align-items: center; gap: 8px }");
        assert_eq!(s.display, crate::Display::Flex);
        assert_eq!(s.flex_direction, FlexDirection::Column);
        assert_eq!(s.flex_wrap, FlexWrap::Wrap);
        assert_eq!(s.justify_content, JustifyContent::SpaceBetween);
        assert_eq!(s.align_items, AlignItems::Center);
        assert_eq!(s.gap, 8.0);
        let s = style_of(".target { display: flex; flex: 2 0 30px }");
        assert_eq!(s.flex_grow, 2.0);
        assert_eq!(s.flex_shrink, 0.0);
        assert_eq!(s.flex_basis, Length::Px(30.0));
        // flex 属性不继承
        let dom = parse(b"<div style='display: flex; gap: 12px'><div class='target'>x</div></div>");
        let sheet = parse_stylesheet("");
        let tree = compute_styles(&dom, std::slice::from_ref(&sheet), 800.0, 600.0);
        let node = dom.descendants(dom.document()).find(|&n| dom.has_class(n, "target")).unwrap();
        assert_eq!(tree.get(node).unwrap().gap, 0.0);
        assert_eq!(tree.get(node).unwrap().display, crate::Display::Block);
    }

    #[test]
    fn align_self_全值解析且不继承() {
        use crate::AlignSelf;
        for (value, expected) in [
            ("auto", AlignSelf::Auto),
            ("flex-start", AlignSelf::Start),
            ("start", AlignSelf::Start),
            ("center", AlignSelf::Center),
            ("flex-end", AlignSelf::End),
            ("end", AlignSelf::End),
            ("stretch", AlignSelf::Stretch),
            ("baseline", AlignSelf::Baseline),
            ("bogus", AlignSelf::Auto),
        ] {
            assert_eq!(style_of(&format!(".target {{ align-self: {value} }}")).align_self, expected, "取值 {value}");
        }
        let dom = parse(b"<div style='align-self:stretch'><div class='target'>x</div></div>");
        let sheet = parse_stylesheet("");
        let tree = compute_styles(&dom, std::slice::from_ref(&sheet), 800.0, 600.0);
        let node = dom.descendants(dom.document()).find(|&n| dom.has_class(n, "target")).unwrap();
        assert_eq!(tree.get(node).unwrap().align_self, AlignSelf::Auto, "align-self 不继承");
        assert!(!crate::style::is_inherited("align-self"));
    }

    #[test]
    fn display_flex_is_not_block() {
        assert_eq!(style_of(".target { display: flex }").display, crate::Display::Flex);
        assert_eq!(style_of(".target { display: inline-flex }").display, crate::Display::InlineFlex);
        assert_eq!(style_of(".target { display: block }").display, crate::Display::Block);
    }
}
