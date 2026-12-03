#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! 烛龙独立脚本进程的会话实现（二进制入口见 `src/main.rs`）。
//!
//! 本 crate 只依赖 `zl-ipc` / `zl-js` / `zl-webapi` / `zl-json`，
//! **不依赖 `zl-kernel`**：与内核之间只有一条 IPC 管道（依赖禁令 D-14）。

pub mod session;

pub use session::{
    engine_factory, run, stub_handler, ScriptHostContext, ScriptHostHandler, ENGINE_FAKE, ENGINE_STUB,
};
