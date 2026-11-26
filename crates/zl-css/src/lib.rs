#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! CSS 解析、选择器匹配与层叠（cascade）。

mod color;
mod parser;
mod selector;
mod style;
mod ua;

pub use color::{color_from_value, named_color, parse_hex};
pub use parser::{parse_inline_declarations, parse_stylesheet, parse_value, Declaration, Rule, Stylesheet, Unit, Value};
pub use selector::{AttrOp, Combinator, Selector, Simple, Specificity};
pub use style::{
    compute_styles, BorderStyle, Display, Length, LineHeight, Style, StyleTree, TextAlign, WhiteSpace,
};
