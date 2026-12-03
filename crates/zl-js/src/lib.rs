#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! 烛龙脚本引擎端口（M6 骨架）。
//!
//! **引擎本体本轮不接**：这里只定义引擎无关的契约——值模型 [`Value`]、
//! 唯一公开 trait [`ScriptEngine`]、宿主回调 [`HostFn`] / [`HostContext`]，
//! 以及两个不含真实 JS 解析的实现：[`StubScriptEngine`]（诚实桩）与 [`FakeEngine`]（测试替身）。
//!
//! `ScriptEngine` **故意不加 `Send`**：实例只在创建它的线程使用（架构 §2.9）。
//! 换实现只需向工厂函数 [`EngineFactory`] 注册另一个实现，绑定层与内核零改动。

pub mod engine;
pub mod fake;
pub mod stub;
pub mod value;

pub use engine::{EngineFactory, HostContext, HostFn, ScriptEngine};
pub use fake::{fake_factory, CallRecord, FakeEngine};
pub use stub::{stub_factory, StubAction, StubScriptEngine};
pub use value::{JsError, JsErrorKind, ObjectHandle, ClassId, Value};

/// `zl_json::Value` 在本 crate 里的公开别名（与脚本值 [`Value`] 名域不同）。
pub use zl_json::Value as Json;

/// `HostContext::host_request` 的错误类型来自更底层的 `zl-ipc`，原样转出供下游使用。
pub use zl_ipc::IpcError;
