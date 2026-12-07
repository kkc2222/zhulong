//! M6-09：`zhulong-script` 真实进程冒烟（握手 → 桩指令 → 未知引擎拒绝）。
//!
//! 本文件引用 `CARGO_BIN_EXE_zhulong-script`，因此 `cargo test --workspace`
//! 一定会构建该 bin，内核侧 spawn 路径始终有 CI 覆盖。

#![forbid(unsafe_code)]

use std::process::{Child, Command, Stdio};
use std::time::Duration;

use zl_ipc::transport::{handshake, PipeTransport};
use zl_ipc::{Endpoint, Hello, IpcError, MessageKind};
use zl_json::Value as Json;

/// 启动脚本进程；stderr 用管道接住，便于断言中文错误。
fn spawn_script(args: &[&str]) -> Child {
    let mut command = Command::new(env!("CARGO_BIN_EXE_zhulong-script"));
    command
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command.spawn().expect("zhulong-script 应当能由 std::process::Command 启动")
}

#[test]
fn 脚本进程握手并完成一次桩指令往返() {
    let mut child = spawn_script(&["--engine", "stub"]);
    let mut transport = Box::new(
        PipeTransport::from_child(&mut child).expect("应当能从脚本进程拿到 stdio 管道"),
    );
    let peer = handshake(transport.as_mut(), &Hello::kernel()).expect("脚本进程应当响应握手");
    assert_eq!(peer.proto_major, 1);
    assert_eq!(peer.proto_minor, 0);

    let mut endpoint = Endpoint::new();
    let conn = endpoint.attach(transport);
    let mut params = Json::object();
    params.insert("source", Json::String("STUB:one".to_string()));
    params.insert("name", Json::String("<冒烟>".to_string()));
    let reply = endpoint
        .request(conn, MessageKind::ScriptEval, params, Duration::from_secs(3))
        .expect("桩指令应当得到响应");
    assert_eq!(reply, Json::Int(1), "预注册桩指令 STUB:one 返回整数 1");

    // 诚实桩：未知源码必须可区分地拒绝，绝不静默假成功。
    let mut unknown = Json::object();
    unknown.insert("source", Json::String("let x = 1;".to_string()));
    unknown.insert("name", Json::String("<页面脚本>".to_string()));
    let error = endpoint
        .request(conn, MessageKind::ScriptEval, unknown, Duration::from_secs(3))
        .expect_err("未知源码应当被桩拒绝");
    match error {
        IpcError::Protocol(reason) => {
            assert!(reason.contains("桩实现"), "错误应说明是桩实现：{reason}");
            assert!(reason.contains("不执行真实 JavaScript"), "错误应含诚实声明：{reason}");
        }
        other => panic!("应当返回协议错误，实际为 {other:?}"),
    }

    endpoint.close(conn);
    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn 未知引擎名被中文错误拒绝且不启动会话() {
    // 旧负例用 boa；U-M6B-1 后 boa 已是合法引擎，改用未知值保持负例强度。
    let child = spawn_script(&["--engine", "nope"]);
    let output = child.wait_with_output().expect("应当能等待进程退出");
    assert!(!output.status.success(), "未知引擎必须以失败退出");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("未知引擎"),
        "应输出中文错误并点名未知值：{stderr}"
    );
    assert!(
        stderr.contains("--engine stub|fake"),
        "错误应说明本轮仅支持 stub|fake：{stderr}"
    );
}
