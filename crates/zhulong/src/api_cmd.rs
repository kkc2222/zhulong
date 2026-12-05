//! `zhulong api` 子命令：启动本地 API 服务（H03）。
//!
//! `--stdio`：JSON Lines over stdio；`--port <端口>`：本机回环 TCP（D-32 只绑
//! 127.0.0.1，逐连接串行服务，D-39）。`--token <令牌>` 用既有令牌；缺省时
//! 生成新令牌并**仅打印一次**（打到 stderr——stdio 模式下 stdout 是协议
//! 通道）。

use zl_api::{Kernel, TokenRegistry};

/// 无参数时打印的用法。
pub const API_USAGE: &str = "\
zhulong api [--stdio | --port <端口>] [--token <令牌>] [--scope <作用域> [--scope ...]]
                                              启动本地 API 服务（stdio JSON Lines 或 127.0.0.1 TCP）
  --stdio        stdio 模式（与 zhulong-mcp 同一报文面，但走烛龙信封）
  --port <端口>  TCP 模式：只绑定 127.0.0.1（D-32），逐连接串行服务（D-39）
  --token <令牌> 用既有令牌（64 个十六进制字符）；缺省生成并仅打印一次（stderr）
  --scope <作用域> 指定授予的作用域，可重复；缺省授予全部已知作用域
";

/// 子命令分派（与 task_cmd / kb_cmd 同形状）。
pub fn run(args: &[String]) -> Result<(), String> {
    let mut mode = Mode::Stdio;
    let mut port: u16 = 0;
    let mut token_hex: Option<String> = None;
    let mut scopes: Vec<String> = Vec::new();
    let mut index = 0usize;
    while index < args.len() {
        match args[index].as_str() {
            "--stdio" => mode = Mode::Stdio,
            "--port" => {
                mode = Mode::Tcp;
                index += 1;
                let raw = args
                    .get(index)
                    .cloned()
                    .ok_or_else(|| "--port 需要一个 0–65535 的端口".to_string())?;
                port = raw
                    .parse::<u16>()
                    .map_err(|_| format!("--port 需要 0–65535 的端口，收到「{raw}」"))?;
            }
            "--token" => {
                index += 1;
                token_hex = Some(
                    args.get(index)
                        .cloned()
                        .ok_or_else(|| "--token 需要一个 64 位十六进制令牌".to_string())?,
                );
            }
            "--scope" => {
                index += 1;
                scopes.push(
                    args.get(index)
                        .cloned()
                        .ok_or_else(|| "--scope 需要一个作用域名".to_string())?,
                );
            }
            "--help" | "-h" => {
                print!("{API_USAGE}");
                return Ok(());
            }
            other => return Err(format!("未知的 api 选项「{other}」；用法见 zhulong api --help")),
        }
        index += 1;
    }

    let scopes = resolve_scopes(&scopes)?;
    let mut kernel = Kernel::new();
    let mut tokens = TokenRegistry::new();
    let hex = match token_hex {
        Some(hex) => {
            let principal = tokens
                .register_hex(&mut kernel, "本地 API", &scopes, &hex)
                .map_err(|error| error.to_string())?;
            eprintln!("zhulong api：已用启动参数令牌登记 {principal}");
            hex
        }
        None => {
            // 缺省生成：明文仅打印一次（stderr；stdio 模式下 stdout 是协议通道）。
            let (hex, principal) = tokens
                .create(&mut kernel, "本地 API", &scopes)
                .map_err(|error| error.to_string())?;
            eprintln!("zhulong api：接入令牌（仅显示一次）：{hex}");
            eprintln!("zhulong api：服务主体 {principal}，作用域：{}", scopes.join(" "));
            hex
        }
    };

    match mode {
        Mode::Stdio => {
            eprintln!("zhulong api：stdio JSON Lines 服务已就绪（一行一个请求）");
            zl_api::serve_stdio(&mut kernel, &tokens, &hex).map_err(|error| error.to_string())
        }
        Mode::Tcp => {
            eprintln!(
                "zhulong api：本机回环 TCP 服务已就绪（{}:{}，逐连接串行，必须令牌鉴权）",
                zl_api::LOCAL_BIND,
                port
            );
            zl_api::serve_tcp(&mut kernel, &tokens, port).map_err(|error| error.to_string())
        }
    }
}

/// 服务的运行模式。
enum Mode {
    /// stdio JSON Lines。
    Stdio,
    /// 本机回环 TCP。
    Tcp,
}

/// 解析作用域集合：缺省授予全部已知作用域；显式指定的必须都是已知作用域。
fn resolve_scopes(specified: &[String]) -> Result<Vec<String>, String> {
    if specified.is_empty() {
        return Ok(zl_api::KNOWN_SCOPES.iter().map(|scope| scope.to_string()).collect());
    }
    for scope in specified {
        if !zl_api::KNOWN_SCOPES.contains(&scope.as_str()) {
            return Err(format!(
                "未知作用域「{scope}」；可用作用域见 zl_principal::KNOWN_SCOPES"
            ));
        }
    }
    Ok(specified.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 缺省授予全部已知作用域() {
        let scopes = resolve_scopes(&[]).expect("缺省应当可用");
        assert_eq!(scopes.len(), zl_api::KNOWN_SCOPES.len());
    }

    #[test]
    fn 未知作用域被拒且显式作用域按序保留() {
        assert!(resolve_scopes(&["task:乱写".to_string()]).is_err());
        let scopes = resolve_scopes(&["auth".to_string(), "task:create".to_string()])
            .expect("已知作用域应当可用");
        assert_eq!(scopes, vec!["auth".to_string(), "task:create".to_string()]);
    }
}
