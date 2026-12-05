//! 脚本进程会话：握手 → 装引擎 → 桩指令 → `pump` 主循环。
//!
//! **stdout 是 IPC 二进制管道**，所有面向人的文本只写 stderr。
//! 本进程不依赖 `zl-kernel`，与内核只用 `MessageKind` 约定的消息通信。

use std::collections::BTreeMap;
use std::time::Duration;

use zl_ipc::transport::{accept_handshake, PipeTransport};
use zl_ipc::{Endpoint, Handler, Hello, IpcError, MessageKind, Notification, Request};
use zl_js::engine::EngineFactory;
use zl_js::{
    fake_factory, stub_factory, HostContext, JsError, ObjectHandle, ScriptEngine, StubAction,
    StubScriptEngine, Value,
};
use zl_json::Value as Json;

/// 桩调用记录：API 名 →（参数名，参数值）的映射。
type HostCalls = BTreeMap<String, (String, Vec<Value>)>;

/// 桩引擎名。
pub const ENGINE_STUB: &str = "stub";
/// 测试替身引擎名；本轮 `--engine` 只允许这两个值。
pub const ENGINE_FAKE: &str = "fake";

/// 预注册桩指令：求值时触发的非几何读 API。
const STUB_TITLE: &str = "STUB:title";
/// 预注册桩指令：求值时触发的几何 API。
const STUB_RECT: &str = "STUB:rect";
/// 预注册桩指令：直接返回整数。
const STUB_ONE: &str = "STUB:one";

/// 按名字选工厂；未知引擎返回中文错误（不提供 `boa` 等选项）。
pub fn engine_factory(name: &str) -> Result<EngineFactory, String> {
    match name {
        ENGINE_STUB => Ok(stub_factory),
        ENGINE_FAKE => Ok(fake_factory),
        other => Err(format!(
            "未知引擎「{other}」：本轮仅支持 --engine stub|fake；具体引擎本体延后，需用户另行批准"
        )),
    }
}

/// 把引擎错误转成 IPC 错误码可识别的中文文本。
fn js_to_ipc(error: JsError) -> IpcError {
    IpcError::Protocol(error.to_string())
}

/// 脚本进程的请求处理器。
pub struct ScriptHostHandler {
    engine: Box<dyn ScriptEngine>,
    endpoint: Endpoint,
    conn: u32,
    /// `source → (绑定名, 参数)`，与桩注册一一对应。
    host_calls: BTreeMap<String, (String, Vec<Value>)>,
    closed: bool,
}

impl ScriptHostHandler {
    /// 构造处理器。
    pub fn new(
        engine: Box<dyn ScriptEngine>,
        endpoint: Endpoint,
        conn: u32,
        host_calls: BTreeMap<String, (String, Vec<Value>)>,
    ) -> ScriptHostHandler {
        ScriptHostHandler { engine, endpoint, conn, host_calls, closed: false }
    }

    /// 读线程是否报告过连接关闭。
    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// 直接处理一条求值时附带的宿主调用（供测试与手动 pump 使用）。
    pub fn handle_eval(
        &mut self,
        source: &str,
        name: &str,
    ) -> Result<Json, IpcError> {
        let value = self.engine.eval(source, name).map_err(js_to_ipc)?;
        let call = self.host_calls.get(source).cloned();
        if let Some((binding, args)) = call {
            let mut context = ScriptHostContext::new(&self.endpoint, self.conn, &mut *self.engine);
            let dispatched = zl_webapi::dispatch(&mut context, &binding, ObjectHandle(1), &args)
                .map_err(js_to_ipc)?;
            return Ok(dispatched.to_json());
        }
        Ok(value.to_json())
    }
}

impl Handler for ScriptHostHandler {
    fn on_request(&mut self, _conn: u32, request: &Request) -> Result<Json, IpcError> {
        match request.kind {
            MessageKind::ScriptEval => {
                let source = request.params.get("source").and_then(Json::as_str).unwrap_or("");
                let name = request.params.get("name").and_then(Json::as_str).unwrap_or("<stub>");
                self.handle_eval(source, name)
            }
            MessageKind::ScriptCall => Err(IpcError::Protocol(
                "桩实现，不执行真实 JavaScript：脚本函数调用本轮未开放".to_string(),
            )),
            other => Err(IpcError::Protocol(format!(
                "脚本进程暂不处理消息类型编号 {}",
                other.as_u16()
            ))),
        }
    }

    fn on_notify(&mut self, _conn: u32, _notification: &Notification) {
        // 本轮没有需要异步处理的通知；不静默丢帧，主循环仍会统计泵次数。
    }

    fn on_closed(&mut self, _conn: u32) {
        self.closed = true;
    }
}

/// 脚本侧宿主上下文：`host_request` 经 `Endpoint` 回内核。
pub struct ScriptHostContext<'a> {
    endpoint: Endpoint,
    conn: u32,
    engine: &'a mut dyn ScriptEngine,
}

impl<'a> ScriptHostContext<'a> {
    /// 构造上下文；`endpoint` 是共享句柄，可在回调内部等待内核应答。
    pub fn new(endpoint: &Endpoint, conn: u32, engine: &'a mut dyn ScriptEngine) -> Self {
        ScriptHostContext { endpoint: endpoint.clone_handle(), conn, engine }
    }
}

impl HostContext for ScriptHostContext<'_> {
    fn engine(&mut self) -> &mut dyn ScriptEngine {
        &mut *self.engine
    }

    fn host_request(&mut self, kind: &str, params: Json) -> Result<Json, IpcError> {
        let message_kind = match kind {
            "Host.LayoutQuery" => MessageKind::HostLayoutQuery,
            "Dom.Get" => MessageKind::DomGet,
            "Dom.Set" => MessageKind::DomSet,
            "Net.Fetch" => MessageKind::NetFetch,
            "Timer.Now" => MessageKind::TimerNow,
            other => {
                return Err(IpcError::Protocol(format!("不支持的宿主请求：{other}")));
            }
        };
        self.endpoint.request(self.conn, message_kind, params, Duration::from_secs(2))
    }
}

/// 为桩引擎安装预注册指令，返回对应的宿主调用映射。
fn install_stub(engine: &mut StubScriptEngine) -> BTreeMap<String, (String, Vec<Value>)> {
    let mut calls = BTreeMap::new();
    engine.register(STUB_ONE, StubAction::Return(Value::Int(1)));
    engine.register(
        STUB_TITLE,
        StubAction::CallHost {
            name: "document.title".to_string(),
            args: Vec::new(),
        },
    );
    calls.insert(STUB_TITLE.to_string(), ("document.title".to_string(), Vec::new()));
    engine.register(
        STUB_RECT,
        StubAction::CallHost {
            name: "getBoundingClientRect".to_string(),
            args: Vec::new(),
        },
    );
    calls.insert(
        STUB_RECT.to_string(),
        ("getBoundingClientRect".to_string(), Vec::new()),
    );
    calls
}

/// 解析 `--engine` 参数；未知参数返回中文错误。
fn parse_args(args: &[String]) -> Result<String, String> {
    let mut engine_name = ENGINE_STUB.to_string();
    let mut index = 0usize;
    while index < args.len() {
        match args[index].as_str() {
            "--engine" => {
                index += 1;
                let Some(value) = args.get(index) else {
                    return Err("--engine 缺少取值：本轮仅支持 stub|fake".to_string());
                };
                engine_name = value.clone();
            }
            "--help" | "-h" => {
                return Err("用法：zhulong-script [--engine stub|fake]（引擎本体延后）".to_string());
            }
            other => {
                return Err(format!("未知参数「{other}」：本轮仅支持 --engine stub|fake"));
            }
        }
        index += 1;
    }
    Ok(engine_name)
}

/// 脚本进程主流程。
pub fn run(args: &[String]) -> Result<(), String> {
    let engine_name = parse_args(args)?;
    let factory = engine_factory(&engine_name)?;
    if engine_name == ENGINE_STUB {
        // stdout 是帧流；这一行必须写 stderr，且包含验收要求的字样。
        eprintln!("zhulong-script：当前为桩实现，不执行真实 JavaScript");
    }

    let mut transport = Box::new(
        PipeTransport::from_stdio().map_err(|error| format!("脚本进程无法建立 stdio 管道：{error}"))?,
    );
    let local = Hello::script();
    accept_handshake(transport.as_mut(), &local)
        .map_err(|error| format!("脚本进程握手失败：{error}"))?;

    let (engine, host_calls): (Box<dyn ScriptEngine>, HostCalls) =
        match engine_name.as_str() {
            ENGINE_STUB => {
                let mut stub = StubScriptEngine::new();
                let calls = install_stub(&mut stub);
                (Box::new(stub), calls)
            }
            _ => (factory(), BTreeMap::new()),
        };

    let mut endpoint = Endpoint::new();
    let conn = endpoint.attach(transport);
    let mut handler = ScriptHostHandler::new(engine, endpoint.clone_handle(), conn, host_calls);
    while !handler.is_closed() {
        endpoint.pump(&mut handler, Duration::from_millis(50));
    }
    Ok(())
}

/// 构造一个预装好桩指令的处理器（供不启动进程的单测使用）。
pub fn stub_handler(endpoint: Endpoint, conn: u32) -> ScriptHostHandler {
    let mut stub = StubScriptEngine::new();
    let calls = install_stub(&mut stub);
    ScriptHostHandler::new(Box::new(stub), endpoint, conn, calls)
}
