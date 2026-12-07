//! 内核侧脚本会话与请求分派（M6-10 / M6-11 / D-18）。
//!
//! 内核**不见引擎**：这里只持有 `Endpoint`、`JobObject` 与任务/文档引用。
//! 布局依赖落两条痕：`StepEvent::LayoutDependency`（M7 消费，字段不变）与
//! `TimelineKind::NetEvent + data.category`（`task export` 可读回），不新增类型变体。

use std::collections::BTreeMap;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use zl_ipc::transport::{handshake, PipeTransport, Transport};
use zl_ipc::{ConnId, Endpoint, Handler, Hello, IpcError, MessageKind, Notification, Request};
use zl_json::Value as Json;
use zl_dom::{Element, NodeId, NodeKind};
use zl_platform::{JobLimits, JobObject};
use zl_principal::ElevationPolicy;
use zl_task::{
    DocId, Document, FailReason, StepEvent, Task, TaskId, TaskState, TimelineKind, Trigger,
};
use zl_text::TextEngine;

use crate::kernel::{Kernel, KernelError};

/// 脚本会话状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScriptStatus {
    /// 正在运行。
    Running,
    /// 脚本进程异常终止。
    Crashed,
    /// 超过墙钟截止。
    TimedOut,
    /// 正常退出。
    Exited,
}

/// 一个 Task 对应的脚本会话。
pub struct ScriptSession {
    /// 与脚本进程的 IPC 端点（内核侧不接触引擎）。
    pub endpoint: Endpoint,
    /// 连接编号。
    pub conn: ConnId,
    /// 可选的作业句柄（平台不支持时为 `None`）。
    pub job: Option<JobObject>,
    /// 子进程句柄，用于崩溃隔离测试主动终止。
    pub child: Option<Child>,
    /// 会话状态。
    pub state: ScriptStatus,
    /// 任务编号。
    pub task_id: TaskId,
    /// 墙钟截止时间。
    deadline: Option<Instant>,
}

impl std::fmt::Debug for ScriptSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScriptSession")
            .field("conn", &self.conn)
            .field("state", &self.state)
            .field("task_id", &self.task_id)
            .field("has_job", &self.job.is_some())
            .field("has_child", &self.child.is_some())
            .finish_non_exhaustive()
    }
}

impl ScriptSession {
    /// 是否已经过了墙钟截止。
    pub fn is_expired(&self) -> bool {
        self.deadline.is_some_and(|deadline| Instant::now() >= deadline)
    }

    /// 强制终止脚本进程（有作业就终止作业，否则直接杀子进程）。
    pub fn terminate(&mut self) {
        if let Some(job) = self.job.as_mut() {
            let _ = job.terminate();
        }
        if let Some(child) = self.child.as_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// 内核侧 `Handler`：处理脚本进程的宿主请求。
pub struct ScriptDispatcher<'a> {
    /// 当前任务编号。
    pub task_id: TaskId,
    task: &'a mut Task,
    documents: &'a mut BTreeMap<(u64, u32), Document>,
    text: &'a dyn TextEngine,
    step_event_buffer: &'a mut Vec<(TaskId, StepEvent)>,
    mono_ns: u64,
    /// 是否收到过连接关闭事件。
    pub closed: bool,
}

impl<'a> ScriptDispatcher<'a> {
    /// 构造分派器。
    pub fn new(
        task_id: TaskId,
        task: &'a mut Task,
        documents: &'a mut BTreeMap<(u64, u32), Document>,
        text: &'a dyn TextEngine,
        step_event_buffer: &'a mut Vec<(TaskId, StepEvent)>,
        mono_ns: u64,
    ) -> ScriptDispatcher<'a> {
        ScriptDispatcher {
            task_id,
            task,
            documents,
            text,
            step_event_buffer,
            mono_ns,
            closed: false,
        }
    }

    /// 处理 `Host.LayoutQuery`：记两条痕 → `ensure_layout` → 回几何。
    fn layout_query(&mut self, params: &Json) -> Result<Json, IpcError> {
        let api = params
            .get("api")
            .and_then(Json::as_str)
            .unwrap_or("未知几何 API")
            .to_string();
        let doc = required_number(params, "doc")?;
        let node = required_number(params, "node")?;
        let reason = params
            .get("reason")
            .and_then(Json::as_str)
            .unwrap_or("R-L1-a")
            .to_string();

        let mut data = Json::object();
        data.insert("category", Json::String("LayoutDependency".to_string()));
        data.insert("api", Json::String(api.clone()));
        data.insert("doc", Json::Int(i64::from(doc)));
        data.insert("node", Json::Int(i64::from(node)));
        data.insert("reason", Json::String(reason));

        // 两条痕互不替代：M7 消费三字段 StepEvent，task export 读回 data。
        self.step_event_buffer.push((
            self.task_id,
            StepEvent::LayoutDependency {
                api: api.clone(),
                doc: DocId(doc),
                node,
            },
        ));
        if self.task.policy.elevation == ElevationPolicy::Deny {
            data.insert("policy", Json::String("deny".to_string()));
            push_script_timeline(self.task, "LayoutDependency", data, self.mono_ns);
            return Err(IpcError::Protocol(format!(
                "任务 T-{} 的升级策略禁止布局依赖，不返回伪造零尺寸",
                self.task_id.0
            )));
        }
        push_script_timeline(self.task, "LayoutDependency", data, self.mono_ns);

        // 无布局就现做；升级失败/节点缺失都返回明确中文错误，不伪造零尺寸。
        let geometry = {
            let document = self.documents.get_mut(&(self.task_id.0, doc)).ok_or_else(|| {
                IpcError::Protocol(format!("任务 T-{} 中找不到文档 D-{doc}", self.task_id.0))
            })?;
            document.ensure_layout(self.text);
            let view = document.geometry().map_err(|error| {
                IpcError::Protocol(format!("文档 D-{doc} 布局升级失败：{error}"))
            })?;
            match view.rect_of(node) {
                Some(rect) => {
                    let mut value = Json::object();
                    value.insert("x", Json::Float(f64::from(rect.x)));
                    value.insert("y", Json::Float(f64::from(rect.y)));
                    value.insert("width", Json::Float(f64::from(rect.width)));
                    value.insert("height", Json::Float(f64::from(rect.height)));
                    value.insert("found", Json::Bool(true));
                    value
                }
                None => {
                    return Err(IpcError::Protocol(format!(
                        "文档 D-{doc} 中找不到节点 {node} 的布局矩形，本轮不返回伪造零尺寸"
                    )));
                }
            }
        };
        let mut ack = Json::object();
        ack.insert("geometry", geometry);
        Ok(ack)
    }

    /// 处理 `Dom.Set` 的最小 DOM 写入闭环（M6-20-b④）。
    ///
    /// 只接受 `op=insert`：在指定文档的父节点下分配元素与可选文本节点，
    /// 同步 `Document::revision`，写一条中文类别时间线后回确认。任何参数缺失、
    /// 文档/父节点不存在都返回明确中文错误，不伪造成功。
    fn dom_set(&mut self, params: &Json) -> Result<Json, IpcError> {
        let op = params.get("op").and_then(Json::as_str).unwrap_or("");
        if op != "insert" {
            return Err(IpcError::Protocol(format!(
                "暂不支持的 DOM 写入操作「{op}」，本轮只接受插入节点"
            )));
        }
        let doc = required_number(params, "doc")?;
        let parent = required_number(params, "parent")?;
        let tag = params
            .get("tag")
            .and_then(Json::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| IpcError::Protocol("缺少或非法参数 tag".to_string()))?;
        let text = params.get("text").and_then(Json::as_str).unwrap_or("").to_string();

        let mut data = Json::object();
        data.insert("category".to_string(), Json::String("ScriptDomSet".to_string()));
        data.insert("op".to_string(), Json::String(op.to_string()));
        data.insert("doc".to_string(), Json::Int(i64::from(doc)));
        data.insert("parent".to_string(), Json::Int(i64::from(parent)));
        data.insert("tag".to_string(), Json::String(tag.to_string()));

        let node = {
            let document = self.documents.get_mut(&(self.task_id.0, doc)).ok_or_else(|| {
                IpcError::Protocol(format!("任务 T-{} 中找不到文档 D-{doc}", self.task_id.0))
            })?;
            let parent_exists = {
                let dom = document.styled().dom();
                (parent as usize) < dom.len() && dom.element(NodeId(parent)).is_some()
            };
            if !parent_exists {
                return Err(IpcError::Protocol(format!(
                    "文档 D-{doc} 中找不到可作为父节点的元素 {parent}，未执行插入"
                )));
            }
            let created = {
                let dom = document.dom_mut();
                let node = dom.alloc(NodeKind::Element(Element {
                    tag: tag.to_string(),
                    attrs: Vec::new(),
                }));
                if !text.is_empty() {
                    let text_node = dom.alloc(NodeKind::Text(text));
                    dom.append(node, text_node);
                }
                dom.append(NodeId(parent), node);
                node
            };
            document.restyle_after_dom_edit();
            created.0
        };
        data.insert("node".to_string(), Json::Int(i64::from(node)));
        self.record("ScriptDomSet", &data);

        let mut ack = Json::object();
        ack.insert("ok".to_string(), Json::Bool(true));
        ack.insert("node".to_string(), Json::Int(i64::from(node)));
        Ok(ack)
    }

    /// 记一条脚本事件到时间线（类别由调用方给定）。
    fn record(&mut self, category: &str, params: &Json) {
        let mut data = params.clone();
        if data.get("category").is_none() {
            data.insert("category", Json::String(category.to_string()));
        }
        push_script_timeline(self.task, category, data, self.mono_ns);
    }
}

impl Handler for ScriptDispatcher<'_> {
    fn on_request(&mut self, _conn: ConnId, request: &Request) -> Result<Json, IpcError> {
        match request.kind {
            MessageKind::HostLayoutQuery => self.layout_query(&request.params),
            MessageKind::DomSet => self.dom_set(&request.params),
            MessageKind::DomGet | MessageKind::NetFetch | MessageKind::TimerNow => Err(IpcError::Protocol(format!(
                "消息类型编号 {} 本轮只提供骨架，暂不处理",
                request.kind.as_u16()
            ))),
            other => Err(IpcError::Protocol(format!(
                "内核不接受脚本进程发来的消息类型编号 {}",
                other.as_u16()
            ))),
        }
    }

    fn on_notify(&mut self, _conn: ConnId, notification: &Notification) {
        self.record("ScriptEval", &notification.params);
    }

    fn on_closed(&mut self, _conn: ConnId) {
        self.closed = true;
        let mut data = Json::object();
        data.insert("category", Json::String("ScriptCrashed".to_string()));
        data.insert(
            "reason",
            Json::String(format!("任务 T-{} 的脚本进程已断开", self.task_id.0)),
        );
        push_script_timeline(self.task, "ScriptCrashed", data, self.mono_ns);
        fail_task(self.task, "脚本进程异常退出");
    }
}

/// 从 JSON 参数里取一个必需的无符号整数。
fn required_number(params: &Json, key: &str) -> Result<u32, IpcError> {
    params
        .get(key)
        .and_then(Json::as_i64)
        .and_then(|value| u32::try_from(value).ok())
        .ok_or_else(|| IpcError::Protocol(format!("缺少或非法参数 {key}")))
}

/// 写一条脚本事件到时间线，保证 `data.category` 存在（裁定 D-18）。
pub fn push_script_timeline(task: &mut Task, category: &str, mut data: Json, mono_ns: u64) -> u64 {
    if data.get("category").is_none() {
        data.insert("category", Json::String(category.to_string()));
    }
    task.timeline.push(TimelineKind::NetEvent, data, mono_ns, None)
}

impl Kernel {
    /// 挂接一个已有传输（不创建进程），每 Task 一条会话。
    pub fn attach_script_transport(
        &mut self,
        task_id: TaskId,
        transport: Box<dyn Transport + Send>,
        timeout: Duration,
    ) -> Result<ConnId, KernelError> {
        let mut transport = transport;
        handshake(transport.as_mut(), &Hello::kernel())
            .map_err(|error| KernelError::Io(format!("脚本会话握手失败：{error}")))?;
        self.attach_connected(task_id, transport, None, None, timeout)
    }

    /// 用 `Command` 启动脚本进程，尽力挂到 JobObject 后完成握手。
    ///
    /// 挂作业失败（如平台拒绝）按 M6-10④ 降级为普通子进程；握手失败立即杀掉
    /// 子进程并返回错误，避免留下停在握手阶段的僵尸脚本进程。
    pub fn spawn_script_process(
        &mut self,
        task_id: TaskId,
        command: &mut Command,
        timeout: Duration,
    ) -> Result<ConnId, KernelError> {
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        let mut job = JobObject::create(JobLimits::default()).ok();
        // 尽力挂作业：`JobObject::spawn` 失败（例如 AssignProcessToJobObject 被拒）
        // 不作为致命错误，降级为普通子进程并放弃作业配额。
        let mut child = match job.as_mut() {
            Some(job) => match job.spawn(command) {
                Ok(child) => child,
                Err(error) => command.spawn().map_err(|spawn_error| {
                    KernelError::Io(format!(
                        "启动脚本进程失败：作业挂载失败（{error}），普通启动也失败（{spawn_error}）"
                    ))
                })?,
            },
            None => command.spawn().map_err(|error| {
                KernelError::Io(format!("启动脚本进程失败：{error}"))
            })?,
        };
        let mut transport = Box::new(PipeTransport::from_child(&mut child).map_err(|error| {
            KernelError::Io(format!("建立脚本管道失败：{error}"))
        })?);
        // 脚本进程 `run()` 的第一件事是 `accept_handshake`（被动等 Hello），
        // 因此内核侧必须在 attach 前完成主动握手，否则进程会停在握手阶段。
        if let Err(error) = handshake(transport.as_mut(), &Hello::kernel()) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(KernelError::Io(format!("脚本会话握手失败：{error}")));
        }
        self.attach_connected(task_id, transport, Some(child), job, timeout)
    }

    /// 挂接已握手/待握手的连接（内部统一入口）。
    fn attach_connected(
        &mut self,
        task_id: TaskId,
        transport: Box<dyn Transport + Send>,
        child: Option<Child>,
        job: Option<JobObject>,
        timeout: Duration,
    ) -> Result<ConnId, KernelError> {
        if !self.state.tasks.contains_key(&task_id.0) {
            return Err(KernelError::NotFound(task_id));
        }
        let mut endpoint = Endpoint::new();
        let conn = endpoint.attach(transport);
        let session = ScriptSession {
            endpoint,
            conn,
            job,
            child,
            state: ScriptStatus::Running,
            task_id,
            deadline: Some(Instant::now() + timeout),
        };
        self.script_sessions.insert(task_id.0, session);
        Ok(conn)
    }

    /// 查询某任务的脚本会话状态。
    pub fn script_session(&self, task_id: TaskId) -> Option<&ScriptSession> {
        self.script_sessions.get(&task_id.0)
    }

    /// 当前累积的布局依赖事件（兼容 M6 的只读入口）。
    pub fn script_step_events(&self) -> Vec<StepEvent> {
        self.step_event_buffer.iter().map(|(_, event)| event.clone()).collect()
    }

    /// 按任务归属取出事件（D-28）。
    pub fn script_step_events_for(&self, task_id: TaskId) -> Vec<StepEvent> {
        self.step_event_buffer
            .iter()
            .filter(|(owner, _)| *owner == task_id)
            .map(|(_, event)| event.clone())
            .collect()
    }

    /// 主动结束一个脚本会话；进程终止会另外记崩溃时间线。
    pub fn close_script_session(&mut self, task_id: TaskId) {
        if let Some(mut session) = self.script_sessions.remove(&task_id.0) {
            session.terminate();
            session.state = ScriptStatus::Exited;
        }
    }

    /// 超时处理：终止进程、记时间线、让任务进入失败态。
    pub(crate) fn expire_script_session(&mut self, task_id: TaskId, session: &mut ScriptSession) {
        session.terminate();
        session.state = ScriptStatus::TimedOut;
        let mut data = Json::object();
        data.insert("category", Json::String("ScriptTimeout".to_string()));
        data.insert(
            "reason",
            Json::String(format!("任务 T-{} 的脚本会话超过墙钟截止", task_id.0)),
        );
        let mono = self.monotonic_ns();
        if let Some(task) = self.state.tasks.get_mut(&task_id.0) {
            push_script_timeline(task, "ScriptTimeout", data, mono);
            fail_task(task, "脚本会话超时");
        }
    }
}

/// 让任务进入失败态：状态机只允许 `Running → Failed`，先把创建/排队态推进到运行态。
fn fail_task(task: &mut Task, reason: &str) {
    match task.state {
        TaskState::Created => {
            let _ = task.apply(&Trigger::Submit);
            let _ = task.apply(&Trigger::Schedule);
        }
        TaskState::Queued => {
            let _ = task.apply(&Trigger::Schedule);
        }
        _ => {}
    }
    let _ = task.apply(&Trigger::Fail(FailReason::StepFailed(reason.to_string())));
}
