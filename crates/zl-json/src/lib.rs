#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! 烛龙自研 JSON 编解码（零第三方依赖）。
//!
//! 任务导出、时间线与 manifest 全部走这里的 [`Value`] 构造与 [`to_string`] 写出，
//! 不手写 JSON 字符串拼接。对象用 `Vec<(String, Value)>` 保插入序，
//! 因此**同一输入连续两次写出的字节完全相同**，键序也可复现。
//!
//! # 约定
//!
//! - 整数 [`Value::Int`] 与浮点 [`Value::Float`] 是两个变体，`1` 与 `1.0` 字节不同；
//! - 浮点用 `f64` 的最短往返表示，非有限值写出 `null`（JSON 无 `NaN` / `Infinity`）；
//! - 容器嵌套上限 [`parse::MAX_DEPTH`]（128 层），超限返回 [`ParseError::DepthExceeded`]。

pub mod parse;
pub mod value;
pub mod write;

pub use parse::{parse, ParseError, MAX_DEPTH};
pub use value::Value;
pub use write::{to_string, to_vec};
