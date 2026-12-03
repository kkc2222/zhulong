//! `zhulong-script` 独立脚本进程入口。
//!
//! **重要**：本进程的标准输出是 IPC 二进制管道，所有面向人的文本一律写标准错误，
//! 否则会破坏帧同步。启动流程：解析参数 → 建立 stdio 传输 → 接受握手 →
//! 装引擎（桩/替身）→ 在调用方线程 `pump` 直到连接关闭。

#![forbid(unsafe_code)]
#![warn(missing_docs)]

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match zl_scripthost::run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("zhulong-script：{message}");
            ExitCode::FAILURE
        }
    }
}
