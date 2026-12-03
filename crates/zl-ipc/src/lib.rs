#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! 烛龙自研进程间通信（M6 骨架，零第三方依赖）。
//!
//! 四层职责：
//!
//! - [`frame`]：13 字节小端帧头（裁定 D-15），超限不分配、错误分类明确；
//! - [`msg`]：显式编号的消息类型与错误码，控制负载为 `zl_json::Value`，忽略未知键；
//! - [`transport`]：阻塞式 [`transport::Transport`] 端口，本机 stdio 管道与 TCP 骨架；
//! - [`endpoint`]：请求关联、超时、非阻塞 `pump`，读线程只把帧送 `mpsc`。
//!
//! 本 crate **不依赖任何业务 crate**（不认识 `DocId`、不认识引擎），是依赖图里的 L1。

pub mod endpoint;
pub mod frame;
pub mod msg;
pub mod transport;

pub use endpoint::{
    ConnId, Endpoint, Handler, Incoming, IpcError, Notification, ReqId, Request,
};
pub use frame::{decode, decode_header, encode, Frame, FrameError, Header, HEADER_LEN, MAX_PAYLOAD, PROTO_MAJOR, PROTO_MINOR};
pub use msg::{
    error_json, hello_from_json, hello_to_json, ok_json, parse_hello, parse_result, ErrorCode,
    Hello, HelloAck, MessageKind, MessageState,
};
pub use transport::{
    accept_handshake, handshake, handshake_ack_frame, hello_frame, PipeTransport, TcpTransport,
    Transport,
};
