#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! Zhulong MCP 服务（H04 / Q9）：JSON-RPC 2.0 over stdio 的**最小实现面**。
//!
//! `zhulong-mcp` 是给 MCP AI 客户端的进程内服务外壳：`initialize` /
//! `tools/list` / `tools/call` / `ping` 四个方法；工具清单从 [`zl_api`]
//! 方法表机械生成（E-A5 前半）；`tools/call` 经 [`zl_api::dispatch_request`]
//! 走与本地 API / TCP **完全相同**的 dispatch 与鉴权（E-A5 的逐字节一致
//! 依赖这一点）。审批形态异步（§5.5 定稿），不阻塞 stdio 循环。
//!
//! 范围边界：不实现 batch、subscription、HTTP/SSE（设计 §7）。

pub mod bridge;
pub mod jsonrpc;
pub mod server;
pub mod tools;

pub use jsonrpc::{
    JsonRpcRequest, JsonRpcResponse, INVALID_PARAMS, INVALID_REQUEST, METHOD_NOT_FOUND,
    PARSE_ERROR, PROTOCOL_VERSION,
};
pub use bridge::{discover, handle_line_bridge, run_bridge, BridgeContext};
pub use server::{handle_line, run};
pub use tools::tools_json;
