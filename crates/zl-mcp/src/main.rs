//! `zhulong-mcp`：MCP AI 客户端的 stdio 服务入口（H04）。
//!
//! 用法：`zhulong-mcp --token <令牌>`。令牌缺省时生成并**仅打印一次**
//! （打到 stderr——stdout 是 JSON-RPC 协议通道）；程序主体经
//! [`zl_api::TokenRegistry::register_hex`] 登记并授予全部已知作用域。

use std::process::ExitCode;

use zl_api::{Kernel, TokenRegistry};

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

    let mut kernel = Kernel::new();
    let mut tokens = TokenRegistry::new();
    let scopes: Vec<String> = zl_api::KNOWN_SCOPES.iter().map(|scope| scope.to_string()).collect();
    let hex = match token_hex {
        Some(hex) => {
            let principal = tokens
                .register_hex(&mut kernel, "MCP 客户端", &scopes, &hex)
                .map_err(|error| error.to_string())?;
            eprintln!("zhulong-mcp：已用启动参数令牌登记 {principal}");
            hex
        }
        None => {
            // 缺省生成：明文仅打印一次（stderr；stdout 是协议通道，D-31）。
            let (hex, principal) = tokens
                .create(&mut kernel, "MCP 客户端", &scopes)
                .map_err(|error| error.to_string())?;
            eprintln!("zhulong-mcp：接入令牌（仅显示一次）：{hex}");
            eprintln!("zhulong-mcp：服务主体 {principal}，作用域全量授予");
            hex
        }
    };

    let mut transport = zl_api::StdioLineTransport::new();
    zl_mcp::server::run(&mut kernel, &tokens, &hex, &mut transport)
        .map_err(|error| error.to_string())
}
