//! `zhulong-mcp`：MCP AI 客户端的 stdio 服务入口（H04）。
//!
//! 用法：`zhulong-mcp --token <令牌>`。令牌缺省时生成并**仅打印一次**
//! （打到 stderr——stdout 是 JSON-RPC 协议通道）；程序主体经
//! [`zl_api::TokenRegistry::register_hex`] 登记并授予全部已知作用域。

use std::process::ExitCode;


fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("zhulong-mcp：{error}");
            ExitCode::FAILURE
        }
    }
}

/// 启动参数的帮助文本。
const USAGE: &str = "\
zhulong-mcp 0.1 — 烛龙 MCP 服务（JSON-RPC 2.0 over stdio）

用法：
  zhulong-mcp --token <令牌>        用既有令牌启动（64 个十六进制字符）
  zhulong-mcp                       生成新令牌并仅打印一次（stderr）

说明：stdio 上按「一行一个 JSON-RPC 请求」收发；工具清单来自烛龙 API 方法表；
     令牌的作用域决定可调用的方法（无令牌一律 E_NO_SCOPE）。
";

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        print!("{USAGE}");
        return Ok(());
    }
    let mut token_hex: Option<String> = None;
    let mut index = 0usize;
    while index < args.len() {
        match args[index].as_str() {
            "--token" => {
                index += 1;
                token_hex = Some(
                    args.get(index)
                        .cloned()
                        .ok_or_else(|| "--token 需要一个 64 位十六进制令牌".to_string())?,
                );
            }
            other => return Err(format!("未知参数 {other}；用法见 --help")),
        }
        index += 1;
    }

    // Q1：`{"command":"zhulong-mcp"}` 形态不变，但进程只做薄桥 + 离线兼容。
    let mut context = zl_mcp::bridge::discover()?;
    if let Some(hex) = token_hex {
        let scopes: Vec<String> = zl_api::KNOWN_SCOPES.iter().map(|scope| scope.to_string()).collect();
        let kernel = context
            .offline_kernel
            .as_mut()
            .ok_or_else(|| "离线兼容内核不可用".to_string())?;
        let principal = context
            .offline_tokens
            .register_hex(kernel, "MCP 客户端", &scopes, &hex)
            .map_err(|error| error.to_string())?;
        context.offline_token_hex = hex;
        eprintln!("zhulong-mcp：已用启动参数令牌登记 {principal}");
    }

    let mut transport = zl_api::StdioLineTransport::new();
    zl_mcp::bridge::run_bridge(&mut context, &mut transport).map_err(|error| error.to_string())
}
