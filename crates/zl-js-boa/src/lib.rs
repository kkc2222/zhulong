#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! 烛龙 Boa 0.22 真实 JS 引擎适配器。
//!
//! 本 crate 是端口-适配器架构中的「适配器」：对外只暴露 `zl_js::ScriptEngine`
//! 的实现与宿主上下文作用域，Boa 的 `JsValue` / `JsObject` / `Context` 全部藏在
//! 本 crate 内部（架构 §2.9 / C2）。宿主回调桥接使用线程局部作用域与
//! `NativeFunction::from_copy_closure`，**全部使用安全 Rust API**（D-46）。

mod convert;
mod engine;
mod handles;

pub use engine::{boa_factory, host_scope, BoaEngine, EngineFacade};
