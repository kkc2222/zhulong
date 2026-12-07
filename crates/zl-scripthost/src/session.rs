//! 脚本进程会话：握手 → 装引擎 → 求值 → `pump` 主循环。
//!
//! **stdout 是 IPC 二进制管道**，所有面向人的文本只写 stderr。
//! 本进程不依赖 `zl-kernel`，与内核只用 `MessageKind` 约定的消息通信。
//! Boa 适配器只在创建线程使用；宿主上下文经线程局部作用域传给原生绑定（D-46）。

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;

use zl_ipc::transport::{accept_handshake, PipeTransport};
use zl_ipc::{Endpoint, Handler, Hello, IpcError, MessageKind, Notification, Request};
use zl_js::engine::{EngineFactory, HostContext, HostFn};
use zl_js::{fake_factory, stub_factory, ClassId, JsError, JsErrorKind, ObjectHandle, ScriptEngine, StubAction, StubScriptEngine, Value};
use zl_js_boa::{boa_factory, host_scope, BoaEngine, EngineFacade};
use zl_json::Value as Json;

/// 桩引擎名。
pub const ENGINE_STUB: &str = "stub";
/// 测试替身引擎名。
pub const ENGINE_FAKE: &str = "fake";
/// Boa 真实 JS 引擎名（U-M6B-1）。
pub const ENGINE_BOA: &str = "boa";

/// 预注册桩指令：求值时触发的非几何读 API。
const STUB_TITLE: &str = "STUB:title";
/// 预注册桩指令：求值时触发的几何 API。
const STUB_RECT: &str = "STUB:rect";
/// 预注册桩指令：直接返回整数。
const STUB_ONE: &str = "STUB:one";

/// 按名字选工厂；未知引擎返回中文错误。
pub fn engine_factory(name: &str) -> Result<EngineFactory, String> {
    match name {
        ENGINE_STUB => Ok(stub_factory),
        ENGINE_FAKE => Ok(fake_factory),
        ENGINE_BOA => Ok(boa_factory),
        other => Err(format!(
            "未知引擎「{other}」：本轮仅支持 --engine stub|fake|boa"
        )),
    }
}

/// 把引擎错误转成 IPC 错误码可识别的中文文本。
fn js_to_ipc(error: JsError) -> IpcError {
    IpcError::Protocol(error.to_string())
}

/// 把宿主请求名映射为 IPC 消息类型；两张上下文共用同一张表。
fn map_host_kind(kind: &str) -> Result<MessageKind, IpcError> {
    match kind {
        "Host.LayoutQuery" => Ok(MessageKind::HostLayoutQuery),
        "Dom.Get" => Ok(MessageKind::DomGet),
        "Dom.Set" => Ok(MessageKind::DomSet),
        "Net.Fetch" => Ok(MessageKind::NetFetch),
        "Timer.Now" => Ok(MessageKind::TimerNow),
        other => Err(IpcError::Protocol(format!("不支持的宿主请求：{other}"))),
    }
}

/// 自建宿主上下文：不借用引擎，避免 `eval` 期间出现 `&mut` 别名冲突。
pub struct OwnedHostContext {
    /// 共享的端点句柄。
    endpoint: Endpoint,
    /// 连接编号。
    conn: u32,
    /// 只读引擎门面（只提供 `unwrap`）。
    facade: EngineFacade,
}

impl HostContext for OwnedHostContext {
    fn engine(&mut self) -> &mut dyn ScriptEngine {
        &mut self.facade
    }

    fn host_request(&mut self, kind: &str, params: Json) -> Result<Json, IpcError> {
        let message_kind = map_host_kind(kind)?;
        self.endpoint.request(self.conn, message_kind, params, Duration::from_secs(2))
    }
}

/// 脚本进程的请求处理器。
pub struct ScriptHostHandler {
    engine: Box<dyn ScriptEngine>,
    endpoint: Endpoint,
    conn: u32,
    /// `source → (绑定名, 参数)`，与桩注册一一对应。
    host_calls: BTreeMap<String, (String, Vec<Value>)>,
    closed: bool,
    /// Boa 引擎的只读门面；`None` 表示当前是桩/替身引擎。
    facade: Option<EngineFacade>,
    /// 已安装的类编号。
    document_class: Option<ClassId>,
    /// 当前绑定的文档编号。
    document: Option<u32>,
    /// 当前绑定的文档节点编号。
    document_node: Option<u32>,
}

impl ScriptHostHandler {
    /// 构造处理器（桩/替身路径）。
    pub fn new(
        engine: Box<dyn ScriptEngine>,
        endpoint: Endpoint,
        conn: u32,
        host_calls: BTreeMap<String, (String, Vec<Value>)>,
    ) -> ScriptHostHandler {
        ScriptHostHandler {
            engine,
            endpoint,
            conn,
            host_calls,
            closed: false,
            facade: None,
            document_class: None,
            document: None,
            document_node: None,
        }
    }

    /// 构造 Boa 路径的处理器，保留只读门面供宿主回调使用。
    fn new_boa(
        engine: Box<dyn ScriptEngine>,
        endpoint: Endpoint,
        conn: u32,
        host_calls: BTreeMap<String, (String, Vec<Value>)>,
        facade: EngineFacade,
    ) -> ScriptHostHandler {
        let mut handler = ScriptHostHandler::new(engine, endpoint, conn, host_calls);
        handler.facade = Some(facade);
        handler
    }

    /// 读线程是否报告过连接关闭。
    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// 由求值的控制负载设置本回合的文档坐标；桩路径忽略。
    pub fn set_document(&mut self, doc: u32, node: u32) {
        self.document = Some(doc);
        self.document_node = Some(node);
    }

    /// 安装最小 DOM 绑定：类注册一次，`document` 全局按文档坐标刷新。
    fn install_bindings(&mut self) -> Result<(), JsError> {
        if self.document_class.is_none() {
            let document_class = self.engine.define_class(
                "Document",
                None,
                &[
                    ("createElement", create_element_host as HostFn),
                    ("appendChild", zl_webapi::dom::append_child as HostFn),
                ],
            )?;
            let _ = self.engine.define_class(
                "Element",
                None,
                &[("appendChild", zl_webapi::dom::append_child as HostFn)],
            )?;
            self.document_class = Some(document_class);
        }
        if let (Some(class), Some(doc), Some(node)) =
            (self.document_class, self.document, self.document_node)
        {
            let handle = self.engine.wrap(class, zl_webapi::encode_native(doc, node))?;
            self.engine.define_global("document", Value::Object(handle))?;
        }
        Ok(())
    }

    /// 直接处理一条求值时附带的宿主调用（供测试与手动 pump 使用）。
    pub fn handle_eval(&mut self, source: &str, name: &str) -> Result<Json, IpcError> {
        if self.facade.is_some() {
            self.install_bindings().map_err(js_to_ipc)?;
        }
        let value = if let Some(facade) = self.facade.clone() {
            let endpoint = self.endpoint.clone_handle();
            let conn = self.conn;
            let host: Rc<RefCell<dyn HostContext>> = Rc::new(RefCell::new(OwnedHostContext {
                endpoint,
                conn,
                facade,
            }));
            host_scope(host, || self.engine.eval(source, name)).map_err(js_to_ipc)?
        } else {
            self.engine.eval(source, name).map_err(js_to_ipc)?
        };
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
                if let Some(doc) = request.params.get("doc").and_then(Json::as_i64) {
                    let parent = request
                        .params
                        .get("parent")
                        .and_then(Json::as_i64)
                        .or_else(|| request.params.get("node").and_then(Json::as_i64))
                        .unwrap_or(0);
                    self.set_document(doc.max(0) as u32, parent.max(0) as u32);
                }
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
        let message_kind = map_host_kind(kind)?;
        self.endpoint.request(self.conn, message_kind, params, Duration::from_secs(2))
    }
}

/// `document.createElement` 的宿主实现：只构造节点描述，不直接写 DOM。
fn create_element_host(
    _ctx: &mut dyn HostContext,
    _this: ObjectHandle,
    args: &[Value],
) -> Result<Value, JsError> {
    let tag = match args.first() {
        Some(Value::String(tag)) => tag.as_str(),
        _ => {
            return Err(JsError::new(
                JsErrorKind::Type,
                "createElement 需要一个标签名字符串",
            ))
        }
    };
    if tag.is_empty() || !tag.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
        return Err(JsError::new(
            JsErrorKind::Type,
            "标签名只接受英文字母与数字，避免注入非法节点",
        ));
    }
    Ok(Value::String(format!("ZL-NODE:{tag}")))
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
                    return Err("--engine 缺少取值：本轮仅支持 stub|fake|boa".to_string());
                };
                engine_name = value.clone();
            }
            "--help" | "-h" => {
                return Err("用法：zhulong-script [--engine stub|fake|boa]".to_string());
            }
            other => {
                return Err(format!("未知参数「{other}」：本轮仅支持 --engine stub|fake|boa"));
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

    let mut endpoint = Endpoint::new();
    let conn = endpoint.attach(transport);
    let mut handler = match engine_name.as_str() {
        ENGINE_STUB => {
            let mut stub = StubScriptEngine::new();
            let calls = install_stub(&mut stub);
            ScriptHostHandler::new(Box::new(stub), endpoint.clone_handle(), conn, calls)
        }
        ENGINE_BOA => {
            let engine = BoaEngine::new();
            let facade = engine.facade();
            ScriptHostHandler::new_boa(
                Box::new(engine),
                endpoint.clone_handle(),
                conn,
                BTreeMap::new(),
                facade,
            )
        }
        _ => ScriptHostHandler::new(factory(), endpoint.clone_handle(), conn, BTreeMap::new()),
    };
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
