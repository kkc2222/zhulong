#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! 烛龙 Web API 绑定骨架（M6）。
//!
//! 三道防线保证「新增 API 不会漏标能力」：
//!
//! 1. 编译期：`bindings!` 宏要求 [`BindingSpec`] 五个字段齐全，`Needs` / `Effect` 无 `Default`；
//! 2. 测试期：R-L1-a 全名单与 `needs == Layout` 集合**双向比对**；
//! 3. 运行期：[`registry::dispatch`] 先查表、再做 `needs` 检查，最后才调 `handler`。
//!
//! 本轮可运行 handler 只做「一个非几何读 API + `getBoundingClientRect`」，
//! 其余几何 API 只提供**强制标注**与明确的桩错误，不伪造尺寸。

pub mod dom;
pub mod events;
pub mod fetch;
pub mod geometry;
pub mod meta;
pub mod navigation;
pub mod registry;
pub mod timer;

pub use dom::{decode_native, encode_native, ElementHandle, NodeList};
pub use events::{ListenerId, ListenerTable};
pub use fetch::{FetchRequest, FetchResult};
pub use geometry::{r_l1_a_apis, LAYOUT_EXEMPTIONS, RL1A_APIS};
pub use meta::{approval_label, is_valid_binding, needs_label, ApprovalKind, BindingSpec, Effect, Needs};
pub use navigation::NavigateRequest;
pub use registry::{bindings, dispatch, lookup, BINDINGS};
pub use timer::{TimerId, TimerTable};
