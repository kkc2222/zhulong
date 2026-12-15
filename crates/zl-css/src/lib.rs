#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! CSS 解析、选择器匹配与层叠（cascade）。

mod color;
mod flex;
mod parser;
mod position;
mod selector;
mod style;
mod ua;

pub use color::{color_from_value, named_color, parse_hex};
pub use flex::{AlignItems, AlignSelf, FlexDirection, FlexWrap, JustifyContent};
pub use parser::{parse_inline_declarations, parse_stylesheet, parse_stylesheet_for_viewport, parse_value, Declaration, Rule, Stylesheet, Unit, Value};
pub use position::{Clear, Float, Overflow, Position, VerticalAlign, Visibility};
pub use selector::{parse_selector, AttrOp, Combinator, Selector, Simple, Specificity};
pub use style::{
    compute_styles, compute_styles_dirty, BorderCollapse, BorderStyle, BoxSizing, Display, GridPlacement, Length, LineHeight, Style, StyleTree, TableLayout, TextAlign,
    TrackList, TrackSize, WhiteSpace,
};
