//! GUI 侧回环本地服务（Q1 / D-201 / D-202 / D-203 / D-217）。
//!
//! 薄桥每发一个 `tools/call` 就新建一条到 `127.0.0.1` 的短连：本模块一次
//! 只读一行、经 [`crate::dispatch::dispatch_request_with_host`] 处理后回一行、
//! 随即关闭。服务泵在 **GUI 事件循环内**轮询，不另起线程持有 `Kernel`
//! （`Kernel: Send` 但 `!Sync`，见 U-05）。
//!
//! 令牌注册表仍纯内存；握手文件只做本进程间的一次性交接：临时名 → 原子改名
//! → 薄桥读后删除 → GUI 正常退出清理（U-01）。这不是凭据库。

use std::fs;
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::time::Duration;

use zl_json::{parse, to_string, Value};
use zl_kernel::Kernel;

use crate::dispatch::dispatch_request_with_host;
use crate::errors::ApiError;
use crate::line::{bind_local, LineTransport, ServerError, TcpLineTransport};
use crate::tokens::TokenRegistry;
use crate::PageOpenHost;

/// 握手协议版本；本期恒为 1。
const HANDSHAKE_VERSION: u32 = 1;
/// 握手文件名（在 `data_dir()/zhulong/` 下）。
const HANDSHAKE_FILE: &str = "gui-service.json";
/// 握手文件写入用的临时名（原子改名前）。
const HANDSHAKE_TEMP: &str = "gui-service.json.tmp";
/// 环境变量：QA 可指定 `127.0.0.1:<port>` 覆盖握手文件里的端口。
const ENV_ENDPOINT: &str = "ZHULONG_GUI_ENDPOINT";
/// 环境变量：QA 可指定令牌 hex 覆盖握手文件里的令牌。
const ENV_TOKEN: &str = "ZHULONG_GUI_TOKEN";
/// 单条短连的读/写超时（§3.5）。
const IO_TIMEOUT: Duration = Duration::from_millis(500);

/// GUI 服务握手信息：薄桥据此建立短连并携带令牌。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuiServiceHandshake {
    /// 协议版本，恒 1。
    pub version: u32,
    /// GUI 本地服务监听的回环端口。
    pub port: u16,
    /// GUI 进程号（诊断用）。
    pub pid: u32,
    /// 一次性交接的令牌 hex。
    pub token_hex: String,
}

impl GuiServiceHandshake {
    /// 以固定键序写出 JSON。
    pub fn to_value(&self) -> Value {
        let mut out = Value::object();
        out.insert("version", Value::Int(i64::from(self.version)));
        out.insert("port", Value::Int(i64::from(self.port)));
        out.insert("pid", Value::Int(i64::from(self.pid)));
        out.insert("token_hex", Value::String(self.token_hex.clone()));
        out
    }

    /// 从 JSON 读回握手；字段缺失或类型不符返回中文错误。
    pub fn from_value(value: &Value) -> Result<GuiServiceHandshake, ServerError> {
        let get_i64 = |key: &str| -> Result<i64, ServerError> {
            value
                .get(key)
                .and_then(Value::as_i64)
                .ok_or_else(|| ServerError::Io(format!("握手文件缺少数字字段 {key}")))
        };
        let version = i64::try_from(get_i64("version")?).unwrap_or(0) as u32;
        if version != HANDSHAKE_VERSION {
            return Err(ServerError::Io(format!("不支持的握手版本 {version}")));
        }
        let port = get_i64("port")?;
        let pid = get_i64("pid")?;
        let token_hex = value
            .get("token_hex")
            .and_then(Value::as_str)
            .ok_or_else(|| ServerError::Io("握手文件缺少 token_hex".to_string()))?
            .to_string();
        Ok(GuiServiceHandshake {
            version,
            port: u16::try_from(port).map_err(|_| ServerError::Io("握手端口越界".to_string()))?,
            pid: u32::try_from(pid).unwrap_or(0),
            token_hex,
        })
    }
}

/// GUI 侧回环服务（只在 GUI 线程内使用）。
#[derive(Debug)]
pub struct GuiLocalService {
    /// 已绑定回环的非阻塞 listener。
    listener: TcpListener,
    /// 令牌注册表（纯内存）。
    tokens: TokenRegistry,
    /// 一次性交接的令牌 hex。
    token_hex: String,
}

impl GuiLocalService {
    /// 绑定回环端口并签发令牌；调用方随后调用 [`Self::write_handshake`] 交接。
    pub fn bind(
        kernel: &mut Kernel,
        label: &str,
        scopes: &[String],
    ) -> Result<(GuiLocalService, GuiServiceHandshake), ServerError> {
        let mut tokens = TokenRegistry::new();
        let (hex, _) = tokens
            .create(kernel, label, scopes)
            .map_err(|error| ServerError::Io(format!("签发 GUI 服务令牌失败：{error}")))?;
        let listener = bind_local(0)?;
        listener
            .set_nonblocking(true)
            .map_err(|error| ServerError::Io(format!("设置非阻塞监听失败：{error}")))?;
        let port = listener.local_addr()?.port();
        let handshake = GuiServiceHandshake {
            version: HANDSHAKE_VERSION,
            port,
            pid: std::process::id(),
            token_hex: hex.clone(),
        };
        Ok((GuiLocalService { listener, tokens, token_hex: hex }, handshake))
    }

    /// 令牌 hex（GUI 侧写握手或诊断用）。
    pub fn token_hex(&self) -> &str {
        &self.token_hex
    }

    /// 监听端口。
    pub fn port(&self) -> u16 {
        self.listener.local_addr().map(|addr| addr.port()).unwrap_or(0)
    }

    /// 令牌注册表（测试断言用）。
    pub fn tokens(&self) -> &TokenRegistry {
        &self.tokens
    }

    /// 事件循环内轮询一条短连并处理；返回本次服务的请求数（0 或 1）。
    pub fn poll_one(&mut self, kernel: &mut Kernel) -> Result<usize, ServerError> {
        self.poll_one_with_host(kernel, None)
    }

    /// 与 [`Self::poll_one`] 同形，但可注入页面宿主以支持 `page.open`。
    ///
    /// 既有 `poll_one` 签名保持不变；GUI 事件循环需要开窗时调用本方法。
    pub fn poll_one_with_host(
        &mut self,
        kernel: &mut Kernel,
        host: Option<&mut dyn PageOpenHost>,
    ) -> Result<usize, ServerError> {
        let (stream, _peer) = match self.listener.accept() {
            Ok(accepted) => accepted,
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => return Ok(0),
            Err(error) => return Err(ServerError::from(error)),
        };
        serve_one_request_with_host(kernel, &self.tokens, stream, host)?;
        Ok(1)
    }

    /// 删除握手文件并关闭监听；GUI 正常退出时调用。
    pub fn shutdown(self) {
        let _ = remove_handshake();
        // listener 与 tokens 随 drop 释放。
    }
}

/// 握手文件路径：`data_dir()/zhulong/gui-service.json`。
pub fn handshake_path() -> Result<PathBuf, ServerError> {
    let root = zl_platform::path::data_dir()
        .map_err(|error| ServerError::Io(format!("无法解析数据目录：{error}")))?;
    Ok(root.join("zhulong").join(HANDSHAKE_FILE))
}

/// 原子写握手文件：先写临时名，再 `rename` 到正式名。
pub fn write_handshake(handshake: &GuiServiceHandshake) -> Result<(), ServerError> {
    let path = handshake_path()?;
    let directory = path
        .parent()
        .ok_or_else(|| ServerError::Io("握手路径没有父目录".to_string()))?;
    fs::create_dir_all(directory)
        .map_err(|error| ServerError::Io(format!("无法创建握手目录：{error}")))?;
    let temporary = directory.join(HANDSHAKE_TEMP);
    fs::write(&temporary, to_string(&handshake.to_value()))
        .map_err(|error| ServerError::Io(format!("无法写临时握手文件：{error}")))?;
    fs::rename(&temporary, &path)
        .map_err(|error| ServerError::Io(format!("无法原子改名握手文件：{error}")))?;
    Ok(())
}

/// 读取握手；文件不存在返回 `Ok(None)`，薄桥据此走离线兼容。
///
/// `ZHULONG_GUI_ENDPOINT` / `ZHULONG_GUI_TOKEN` 可覆盖文件里的端口与令牌，
/// 便于 QA 确定性注入（D-203）。
pub fn read_handshake() -> Result<Option<GuiServiceHandshake>, ServerError> {
    let path = handshake_path()?;
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(ServerError::Io(format!("无法读握手文件：{error}"))),
    };
    let value = parse(&text)
        .map_err(|error| ServerError::Io(format!("握手文件不是合法 JSON：{error}")))?;
    let mut handshake = GuiServiceHandshake::from_value(&value)?;
    if let Ok(endpoint) = std::env::var(ENV_ENDPOINT) {
        let (host, port) = endpoint
            .rsplit_once(':')
            .ok_or_else(|| ServerError::Io("ZHULONG_GUI_ENDPOINT 需要 127.0.0.1:<端口>".to_string()))?;
        if host != crate::line::LOCAL_BIND {
            return Err(ServerError::Io("GUI 端点只允许本机回环 127.0.0.1".to_string()));
        }
        handshake.port = port
            .parse::<u16>()
            .map_err(|_| ServerError::Io("ZHULONG_GUI_ENDPOINT 的端口非法".to_string()))?;
    }
    if let Ok(token) = std::env::var(ENV_TOKEN) {
        handshake.token_hex = token;
    }
    Ok(Some(handshake))
}

/// 读成功后删除握手（U-01：一次性交接，不常驻）。
pub fn remove_handshake() -> Result<(), ServerError> {
    let path = handshake_path()?;
    match fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(ServerError::Io(format!("无法删除握手文件：{error}"))),
    }
}

/// 删除陈旧握手文件（连接失败时调用，避免反复重试）。
pub fn discard_stale_handshake() {
    let _ = remove_handshake();
}

/// 一请求一短连：读一行、处理、回一行、关闭。
pub fn serve_one_request(
    kernel: &mut Kernel,
    tokens: &TokenRegistry,
    stream: TcpStream,
) -> Result<(), ServerError> {
    serve_one_request_with_host(kernel, tokens, stream, None)
}

/// 与 [`serve_one_request`] 同形，注入 `page.open` 所需的窗口宿主。
pub fn serve_one_request_with_host(
    kernel: &mut Kernel,
    tokens: &TokenRegistry,
    stream: TcpStream,
    host: Option<&mut dyn PageOpenHost>,
) -> Result<(), ServerError> {
    stream
        .set_read_timeout(Some(IO_TIMEOUT))
        .map_err(|error| ServerError::Io(format!("无法设置读超时：{error}")))?;
    stream
        .set_write_timeout(Some(IO_TIMEOUT))
        .map_err(|error| ServerError::Io(format!("无法设置写超时：{error}")))?;
    let mut transport = TcpLineTransport::new(stream);
    let outcome = (|| -> Result<(), ServerError> {
        let line = match transport.read_line() {
            Ok(line) => line,
            Err(ServerError::Closed) => return Ok(()),
            Err(error) => return Err(error),
        };
        match crate::envelope::ApiRequest::parse_line(&line) {
            Ok(request) => {
                let response = dispatch_request_with_host(kernel, tokens, None, &request, host);
                transport.write_line(&response.to_line())?;
            }
            Err(error) => {
                // 超长行与结构错误都回一行中文错误，然后关闭本短连。
                let response = crate::envelope::ApiResponse::err(
                    Value::Null,
                    ApiError::new(error.code, error.message),
                );
                transport.write_line(&response.to_line())?;
            }
        }
        Ok(())
    })();
    transport.shutdown();
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 握手值往返保持字段与版本() {
        let handshake = GuiServiceHandshake {
            version: 1,
            port: 12345,
            pid: 99,
            token_hex: "ab".repeat(32),
        };
        let value = handshake.to_value();
        assert_eq!(GuiServiceHandshake::from_value(&value).expect("应当能读回"), handshake);
    }

    #[test]
    fn 绑定只发生在回环且端口由系统分配() {
        let mut kernel = Kernel::new();
        let scopes: Vec<String> = crate::KNOWN_SCOPES.iter().map(|scope| scope.to_string()).collect();
        let (service, handshake) =
            GuiLocalService::bind(&mut kernel, "回环测试", &scopes).expect("应当能绑定");
        assert!(service.port() > 0);
        assert_eq!(handshake.port, service.port());
        assert_eq!(handshake.version, 1);
        assert!(!handshake.token_hex.is_empty());
        // 不写握手文件，只关闭内存资源。
        let _ = std::fs::remove_file(handshake_path().expect("应当能解析路径"));
    }
}
