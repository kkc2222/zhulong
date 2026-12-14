#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! 外部 API 层（M8 H01/H02）：方法表、唯一分发入口、令牌注册表与轻量信封。
//!
//! `zl-api` 是内核的**进程内服务外壳**：不拥有第二个权限矩阵——作用域核对
//! 用内核记下的令牌作用域（[`zl_kernel::Kernel::scopes_of`]），能力判定
//! 复用 M5 的 [`zl_principal::decide`] 三态，副作用审批复用既有审批流
//! （`E_APPROVAL_REQUIRED` + `approval_id` 异步定稿）。
//!
//! # 模块分工
//!
//! - [`envelope`]：`{id, method, params, token}` → `{id, ok, result|error}`
//!   的轻量信封与 JSON Lines 序列化；
//! - [`errors`]：十枚错误码（全中文文案）与「错误码文档随方法表生成」；
//! - [`tokens`]：`TokenRegistry` 进程内令牌注册表（D-31 内存态）；
//! - [`methods`]：`api_methods!` 方法表宏（五要素编译期强制齐全）；
//! - [`dispatch`]：唯一分发入口 [`dispatch`]。
//!
//! T03 才落 [`line`]/[`local_server`]（传输与服务循环），本批次只有
//! 权限地基与分发。

pub mod dispatch;
pub mod envelope;
pub mod gui_service;
pub mod errors;
pub mod line;
pub mod local_server;
pub mod methods;
pub mod tokens;

pub use dispatch::{dispatch, dispatch_request, dispatch_request_with_host, dispatch_with_host, PageOpenHost};
pub use gui_service::{
    discard_stale_handshake, read_handshake, remove_handshake, serve_one_request,
    serve_one_request_with_host, write_handshake, GuiLocalService, GuiServiceHandshake,
};
pub use envelope::{ApiErrorBody, ApiRequest, ApiResponse, MAX_LINE_BYTES};
pub use errors::{error_code_doc, ApiError, ApiErrorCode};
pub use line::{bind_local, LineTransport, ServerError, StdioLineTransport, TcpLineTransport, LOCAL_BIND};
pub use local_server::{serve_connection, serve_stdio, serve_tcp, serve_tcp_with_listener};
pub use methods::{lookup_method, methods, Effect, MethodSpec, ParamSpec};
pub use tokens::{TokenEntry, TokenRegistry};

// 下游 crate（zl-mcp / zhulong）按设计只依赖 zl-api + 自有 crate，
// 这里把要用到的内核与主体类型原样转出，避免它们各自多依赖一层。
pub use zl_kernel::{
    Kernel, PageError, PageId, PageIdentity, PageRecord, PageRegistry, PreparedPage, SharedPage,
    SharedPageExt,
};
pub use zl_platform::WindowKey;
pub use zl_principal::KNOWN_SCOPES;
pub use zl_principal::PrincipalId;
