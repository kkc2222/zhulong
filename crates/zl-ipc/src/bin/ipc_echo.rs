//! IPC 端点测试用的 echo 子进程（零第三方依赖，仅标准库 + 自有 crate）。
//!
//! stdin/stdout 走二进制帧；所有诊断文字写 stderr。行为：
//!
//! 1. 被动握手（收 `Hello`，回 `HelloAck`，次版本取较小值）；
//! 2. 之后每收到一个请求帧，回一个 `ScriptResult` 成功信封，
//!    `value.echo` 是请求负载的可读 JSON；
//! 3. 设置环境变量 `ZL_IPC_ECHO_REVERSE=N` 时，先收满 N 帧再**逆序**回复，
//!    用于验收 10 条并发请求的 `req_id` 不串线。

#![forbid(unsafe_code)]

use std::io::Write;

use zl_ipc::frame::Frame;
use zl_ipc::msg::{ok_json, Hello, MessageKind};
use zl_ipc::transport::{accept_handshake, PipeTransport, Transport};
use zl_json::{parse as parse_json, to_vec as json_to_vec, Value as Json};

fn echo_value(frame: &Frame) -> Json {
    let text = String::from_utf8_lossy(&frame.payload);
    let parsed = parse_json(&text).unwrap_or(Json::String(text.into_owned()));
    let mut value = Json::object();
    value.insert("echo", parsed);
    value.insert("kind", Json::Int(i64::from(frame.kind)));
    ok_json(value)
}

fn response(frame: &Frame) -> Frame {
    Frame {
        kind: MessageKind::ScriptResult.as_u16(),
        flags: 0,
        req_id: frame.req_id,
        payload: json_to_vec(&echo_value(frame)),
    }
}

fn main() {
    let mut transport = match PipeTransport::from_stdio() {
        Ok(value) => value,
        Err(error) => {
            eprintln!("echo 子进程无法建立 stdio 管道：{error}");
            std::process::exit(2);
        }
    };
    let local = Hello::script();
    if let Err(error) = accept_handshake(&mut transport, &local) {
        eprintln!("echo 子进程握手失败：{error}");
        std::process::exit(3);
    }
    // 告诉测试父进程握手已经完成（只写 stderr，绝不污染 stdout 帧流）。
    let _ = writeln!(std::io::stderr(), "echo 子进程握手完成：{}", local.kernel_version);

    let reverse: usize = std::env::var("ZL_IPC_ECHO_REVERSE")
        .ok()
        .and_then(|text| text.parse().ok())
        .unwrap_or(0);
    if reverse > 0 {
        let mut frames = Vec::with_capacity(reverse);
        while frames.len() < reverse {
            match transport.recv() {
                Ok(frame) => frames.push(frame),
                Err(error) => {
                    eprintln!("echo 子进程收帧失败：{error}");
                    std::process::exit(4);
                }
            }
        }
        for frame in frames.into_iter().rev() {
            if let Err(error) = transport.send(&response(&frame)) {
                eprintln!("echo 子进程回帧失败：{error}");
                std::process::exit(5);
            }
        }
        return;
    }

    loop {
        match transport.recv() {
            Ok(frame) => {
                if frame.req_id == 0 {
                    continue;
                }
                if let Err(error) = transport.send(&response(&frame)) {
                    eprintln!("echo 子进程回帧失败：{error}");
                    std::process::exit(5);
                }
            }
            Err(zl_ipc::IpcError::Closed) => return,
            Err(error) => {
                eprintln!("echo 子进程收帧失败：{error}");
                std::process::exit(4);
            }
        }
    }
}
