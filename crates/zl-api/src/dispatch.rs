//! 唯一分发入口（H01）：查表 → 鉴权（作用域 + `decide()`）→ 调内核 →
//! 错误映射。
//!
//! 纪律（§9.1）：子系统错误 → 错误码的映射表**只在本文件一处**；鉴权复用
//! M5 的 [`zl_principal::decide`] 三态，不自建第二套矩阵。审批形态按
//! §5.5 定稿为**异步**：副作用动作返回 `E_APPROVAL_REQUIRED` +
//! `approval_id`，调用方轮询 `approval.list`，人经任务中心
//! （[`Kernel::decide`]）裁决。

use zl_json::Value;
use zl_kernel::SharedPageExt;
use zl_kernel::{
    Action, Kernel, KernelError, PageError, PageId, PageRecord, PathStep, Step, TaskFilter,
    TaskId, TaskSpec,
};
use zl_principal::{
    decide, ActionRequest, ApprovalId, ApprovalOutcome, Decision, DenyReason, PrincipalId,
    TaskPolicy,
};

use crate::envelope::ApiResponse;
use crate::errors::{ApiError, ApiErrorCode};
use crate::methods::{lookup_method, MethodSpec};
use crate::tokens::whoami_value;

/// `page.open` 的 GUI 宿主：把已准备好的共享页面同步呈现为新窗口。
///
/// 只有 GUI 侧（事件循环内）实现它；CLI / MCP 离线兼容路径传 `None`，
/// 因此不会产生只有 API 能读到的隐藏页（D-207）。
pub trait PageOpenHost {
    /// 呈现一份已加载但尚未登记的页面；成功返回新窗口号。
    fn present_page(&mut self, prepared: zl_kernel::PreparedPage) -> Result<zl_platform::WindowKey, String>;
}

/// 唯一分发入口（架构 §7.8 H01 的既定签名，D-213 保持）。
///
/// 调用方先用 `TokenRegistry::authenticate` 把令牌换成本参数里的
/// `principal`；本函数只认主体，不再接触令牌明文。等价于
/// [`dispatch_with_host`] 传 `None`。
pub fn dispatch(
    kernel: &mut Kernel,
    principal: PrincipalId,
    method: &str,
    params: Value,
) -> Result<Value, ApiError> {
    dispatch_with_host(kernel, principal, method, params, None)
}

/// 可注入页面宿主的分发入口（D-213）。
///
/// `host=None` 时既有 23 个工具的结果与 [`dispatch`] 逐字节一致；
/// 只有 `page.open` 在宿主缺失时报告 `E_IO`。
pub fn dispatch_with_host(
    kernel: &mut Kernel,
    principal: PrincipalId,
    method: &str,
    params: Value,
    host: Option<&mut dyn PageOpenHost>,
) -> Result<Value, ApiError> {
    // ① 查表：方法不在方法表 → E_UNKNOWN_METHOD。
    let spec = lookup_method(method)
        .ok_or_else(|| ApiError::new(ApiErrorCode::UnknownMethod, format!("未知方法「{method}」")))?;
    // ② 作用域核对（H02 / D-32）：令牌缺少方法所需作用域一律 E_NO_SCOPE。
    if !kernel.scopes_of(principal).iter().any(|held| held == spec.scope) {
        return Err(ApiError::no_scope(format!(
            "令牌缺少作用域「{}」，无法调用 {}",
            spec.scope, method
        )));
    }
    // ③ 能力判定：复用 M5 矩阵的 decide() 三态（caps 为空的方法跳过）。
    for &capability in spec.caps {
        let decision = judge(kernel, principal, capability, method);
        match decision {
            Decision::Allow => {}
            Decision::NeedApproval(kind) => {
                // 程序主体在既有矩阵下不会走到这里（SideEffect 授权即放行）；
                // 保险起见仍按异步审批口径报错，不阻塞。
                return Err(ApiError::new(
                    ApiErrorCode::ApprovalRequired,
                    format!("动作「{method}」需要「{}」审批", kind.label()),
                ));
            }
            Decision::Deny(reason) => {
                return Err(ApiError::no_scope(format!(
                    "主体无权执行「{method}」：{reason:?}"
                )));
            }
        }
    }
    // ④ 调内核并做错误映射（映射表见 map_kernel_error）。
    let _ = &host;
    call_kernel(kernel, principal, &spec, params, host)
}

/// 对一次能力请求做判定（不写任何状态）。
fn judge(kernel: &Kernel, principal: PrincipalId, capability: zl_principal::Capability, method: &str) -> Decision {
    let Some(principal_info) = kernel.principal(principal) else {
        return Decision::Deny(DenyReason::NotFound);
    };
    let request = ActionRequest {
        principal,
        capability,
        task: None,
        action: Some(method.to_string()),
    };
    let grants = kernel.grants(principal).to_vec();
    decide(principal_info, &request, &grants, &TaskPolicy::default())
}

/// 调内核入口（每个方法一个分支；新增方法只改这里与 methods.rs）。
fn call_kernel(
    kernel: &mut Kernel,
    principal: PrincipalId,
    spec: &MethodSpec,
    params: Value,
    host: Option<&mut dyn PageOpenHost>,
) -> Result<Value, ApiError> {
    let _ = &host;
    match spec.name {
        "system.whoami" => {
            let kind = kernel.principal_kind(principal);
            let name = kernel
                .principal(principal)
                .map(|info| info.name.clone())
                .unwrap_or_else(|| principal.to_string());
            Ok(whoami_value(principal, kind.label(), &name, kernel.scopes_of(principal)))
        }
        "task.create" => {
            let name = required_str(&params, "name")?;
            let mode = optional_mode(&params)?;
            let priority = optional_i64(&params, "priority")?.unwrap_or(0);
            let task_spec = TaskSpec {
                name,
                principal,
                mode,
                priority: i32::try_from(priority).unwrap_or(0),
                ..TaskSpec::default()
            };
            let id = kernel.create_task(principal, task_spec).map_err(map_kernel_error)?;
            let state = kernel
                .task(id)
                .map(|view| view.state.label().to_string())
                .unwrap_or_default();
            Ok(task_ref_value(&id, &state))
        }
        "task.submit" => {
            let id = required_task(&params)?;
            kernel.submit_task(principal, id).map_err(map_kernel_error)?;
            let state = kernel.task(id).map(|view| view.state.label().to_string()).unwrap_or_default();
            Ok(task_ref_value(&id, &state))
        }
        "task.step" => {
            let id = required_task(&params)?;
            // 「已创建」的任务先提交入队（与 CLI `task run` 同口径）；
            // 其余状态直接交给内核的状态机校验。
            if kernel.task(id).map(|view| view.state) == Some(zl_kernel::TaskState::Created) {
                kernel.submit_task(principal, id).map_err(map_kernel_error)?;
            }
            let step = parse_steps(&params, 1)?;
            // E-A6（异步审批定稿）：程序主体的副作用动作不阻塞执行——
            // 立即登记审批并返回编号，人裁决（Kernel::decide）后动作才执行，
            // 且同一动作摘要在审批日志口径下只执行一次。
            if is_side_effect_action_step(&step) && principal != PrincipalId::HUMAN {
                if let Some(approval) = kernel.pending_approval(id) {
                    return Err(ApiError::approval_required(&format!("A-{}", approval.0)));
                }
                let approval = kernel
                    .request_approval(principal, id, zl_principal::ApprovalKind::Submit, "副作用动作")
                    .map_err(map_kernel_error)?;
                kernel
                    .hold_step_for_approval(id, step)
                    .map_err(map_kernel_error)?;
                return Err(ApiError::approval_required(&format!("A-{}", approval.0)));
            }
            let report = kernel.run_step(principal, id, step).map_err(map_kernel_error)?;
            if let Some(approval) = report.waiting_approval {
                return Err(ApiError::approval_required(&format!("A-{}", approval.0)));
            }
            let state = kernel.task(id).map(|view| view.state.label().to_string()).unwrap_or_default();
            Ok(task_ref_value(&id, &state))
        }
        "task.pause" => {
            let id = required_task(&params)?;
            kernel.pause_task(principal, id).map_err(map_kernel_error)?;
            let state = kernel.task(id).map(|view| view.state.label().to_string()).unwrap_or_default();
            Ok(task_ref_value(&id, &state))
        }
        "task.resume" => {
            let id = required_task(&params)?;
            kernel.resume_task(principal, id).map_err(map_kernel_error)?;
            let state = kernel.task(id).map(|view| view.state.label().to_string()).unwrap_or_default();
            Ok(task_ref_value(&id, &state))
        }
        "task.cancel" => {
            let id = required_task(&params)?;
            kernel.cancel_task(principal, id).map_err(map_kernel_error)?;
            let state = kernel.task(id).map(|view| view.state.label().to_string()).unwrap_or_default();
            Ok(task_ref_value(&id, &state))
        }
        "task.get" => {
            let id = required_task(&params)?;
            let view = kernel.task(id).ok_or_else(|| not_found_task(&id))?;
            let mut out = task_ref_value(&id, view.state.label());
            out.insert("name", Value::String(view.name.clone()));
            out.insert("principal", Value::Int(i64::from(view.principal.get())));
            out.insert("mode", Value::String(mode_label(view.mode).to_string()));
            out.insert("priority", Value::Int(i64::from(view.priority)));
            Ok(out)
        }
        "task.list" => {
            let mut filter = TaskFilter::default();
            if let Some(name) = optional_str(&params, "name")? {
                filter.name = name;
            }
            if let Some(value) = optional_i64(&params, "principal")? {
                filter.principal = Some(PrincipalId(u32::try_from(value).unwrap_or(0)));
            }
            let mut items = Vec::new();
            for summary in kernel.tasks(&filter) {
                let mut item = Value::object();
                item.insert("task_id", Value::String(format!("T-{}", summary.id.0)));
                item.insert("name", Value::String(summary.name.clone()));
                item.insert("principal", Value::Int(i64::from(summary.principal.get())));
                item.insert("mode", Value::String(mode_label(summary.mode).to_string()));
                item.insert("state", Value::String(summary.state.label().to_string()));
                items.push(item);
            }
            Ok(Value::Array(items))
        }
        "task.export" => {
            let id = required_task(&params)?;
            let export = kernel.export_task(id).map_err(map_kernel_error)?;
            Ok(export.manifest)
        }
        "snapshot.get" => {
            let id = required_task(&params)?;
            let doc = match optional_i64(&params, "doc_id")? {
                Some(value) => zl_kernel::DocId(u32::try_from(value).unwrap_or(0)),
                None => {
                    let view = kernel.task(id).ok_or_else(|| not_found_task(&id))?;
                    view.task
                        .documents
                        .first()
                        .map(|entry| entry.doc_id)
                        .ok_or_else(|| {
                            ApiError::not_found(format!("任务 {id} 还没有挂载文档"))
                        })?
                }
            };
            let snapshot = kernel
                .semantic_snapshot(id, doc)
                .ok_or_else(|| {
                    ApiError::not_found(format!("任务 {id} 文档 {} 还没有语义快照", doc.0))
                })?
                .to_json();
            Ok(snapshot)
        }
        // ── 知识库五方法（T05-3 转正：经 Kernel 的 KbBridge 门面接线，K-A3/K-A4）──
        "kb.query" => {
            let namespace = required_str(&params, "namespace")?;
            let schema = optional_str(&params, "schema")?;
            let limit = optional_i64(&params, "limit")?.and_then(|value| usize::try_from(value).ok());
            let records =
                kernel.kb_query(principal, &namespace, schema.as_deref(), limit).map_err(map_kernel_error)?;
            Ok(Value::Array(records.iter().map(|record| record.to_json()).collect()))
        }
        "kb.insert" => {
            let namespace = required_str(&params, "namespace")?;
            let schema = required_str(&params, "schema")?;
            let fields = required_object(&params, "fields")?;
            let version = optional_i64(&params, "schema_version")?
                .and_then(|value| u16::try_from(value).ok())
                .unwrap_or(1);
            let record = kernel
                .kb_insert(principal, &namespace, &schema, version, fields)
                .map_err(map_kernel_error)?;
            let mut out = Value::object();
            out.insert("record_id", Value::String(format!("R-{record}")));
            out.insert("namespace", Value::String(namespace));
            Ok(out)
        }
        "kb.update" => {
            let namespace = required_str(&params, "namespace")?;
            let record = required_record_id(&params)?;
            let fields = required_object(&params, "fields")?;
            kernel.kb_update(principal, &namespace, record, fields).map_err(map_kernel_error)?;
            let mut out = Value::object();
            out.insert("record_id", Value::String(format!("R-{record}")));
            out.insert("updated", Value::Bool(true));
            Ok(out)
        }
        "kb.delete" => {
            let namespace = required_str(&params, "namespace")?;
            let record = required_record_id(&params)?;
            kernel.kb_delete(principal, &namespace, record).map_err(map_kernel_error)?;
            let mut out = Value::object();
            out.insert("record_id", Value::String(format!("R-{record}")));
            out.insert("deleted", Value::Bool(true));
            Ok(out)
        }
        "kb.export" => {
            let namespace = required_str(&params, "namespace")?;
            let (path, count) = kernel.kb_export_jsonl(principal, &namespace).map_err(map_kernel_error)?;
            let mut out = Value::object();
            out.insert("namespace", Value::String(namespace));
            out.insert("count", Value::Int(count as i64));
            out.insert("path", Value::String(path.display().to_string()));
            Ok(out)
        }
        "netctx.clone" => {
            let context_id = required_context_id(&params)?;
            let name = required_str(&params, "name")?;
            // Cookie 连同分区键一并克隆（N-A4）；克隆体是全新存储实例，隔离不削弱。
            let new_id = kernel.clone_context(context_id, &name).map_err(|error| ApiError::kernel(error.to_string()))?;
            let mut out = Value::object();
            out.insert("context_id", Value::Int(new_id.0 as i64));
            out.insert("name", Value::String(name));
            Ok(out)
        }
        "netctx.export" => {
            let context_id = required_context_id(&params)?;
            let task_id = required_task(&params)?;
            export_context_with_approval(kernel, principal, context_id, task_id)
        }
        "netctx.import" => {
            let data = import_data_value(&params)?;
            let name = optional_str(&params, "name")?;
            // 新名字：显式指定优先，否则「原名-导入」；写回导出值避免同名冲突。
            let original = data
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("导入上下文")
                .to_string();
            let new_name = name.unwrap_or_else(|| format!("{original}-导入"));
            let mut data = data;
            set_object_key(&mut data, "name", Value::String(new_name.clone()));
            let owner = kernel
                .principal(principal)
                .cloned()
                .ok_or_else(|| ApiError::no_scope("主体未登记或令牌已失效"))?;
            let id = kernel
                .import_context(&owner, &data)
                .map_err(|error| ApiError::kernel(error.to_string()))?;
            let mut out = Value::object();
            out.insert("context_id", Value::Int(id.0 as i64));
            out.insert("name", Value::String(new_name));
            Ok(out)
        }
        "netctx.events" => {
            let context_id = required_context_id(&params)?;
            let lines =
                kernel.context_event_lines(context_id).map_err(|error| ApiError::kernel(error.to_string()))?;
            let root = kernel.data_root().map_err(|error| ApiError::io(error.to_string()))?;
            let path = match optional_str(&params, "out")? {
                Some(out) => std::path::PathBuf::from(out),
                None => root
                    .join("exports")
                    .join("netctx")
                    .join(format!("{}-events.jsonl", context_id.0)),
            };
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(|error| {
                    ApiError::io(format!("无法创建导出目录 {}：{error}", parent.display()))
                })?;
            }
            std::fs::write(&path, &lines)
                .map_err(|error| ApiError::io(format!("无法写入 {}：{error}", path.display())))?;
            let count = lines.lines().count();
            let mut out = Value::object();
            out.insert("context_id", Value::Int(context_id.0 as i64));
            out.insert("count", Value::Int(count as i64));
            out.insert("path", Value::String(path.display().to_string()));
            Ok(out)
        }
        // ── 一期页面 / DOM 工具（D-210 ～ D-217）────────────────────────
        "page.list" => kernel.page_list_json().map_err(map_page_error),
        "page.current" => {
            let id = optional_page_id(&params)?;
            kernel.page_current_json(id).map_err(map_page_error)
        }
        "page.snapshot" => {
            let id = optional_page_id(&params)?;
            let include_hidden = optional_bool(&params, "include_hidden")?.unwrap_or(false);
            kernel.page_snapshot_json(id, include_hidden).map_err(map_page_error)
        }
        "page.links" => {
            let id = optional_page_id(&params)?;
            let same_origin_only = optional_bool(&params, "same_origin_only")?.unwrap_or(false);
            kernel.page_links_json(id, same_origin_only).map_err(map_page_error)
        }
        "dom.node" => {
            let id = optional_page_id(&params)?;
            let node_id = optional_u32(&params, "node_id")?;
            let path = optional_path(&params, "path")?;
            let include_children = optional_bool(&params, "include_children")?.unwrap_or(true);
            kernel.dom_node_json(id, node_id, path, include_children).map_err(map_page_error)
        }
        "dom.query" => {
            let id = optional_page_id(&params)?;
            let tag = optional_str(&params, "tag")?;
            let element_id = optional_str(&params, "id")?;
            let class = optional_str(&params, "class")?;
            let text_contains = optional_str(&params, "text_contains")?;
            let limit = optional_u32(&params, "limit")?.unwrap_or(200);
            kernel
                .dom_query_json(id, tag, element_id, class, text_contains, limit)
                .map_err(map_page_error)
        }
        "page.open" => {
            // Q3 / §9.5：本工具没有 mode，多给即拒绝。
            if params.get("mode").is_some() {
                return Err(ApiError::invalid_params("page.open 不支持 mode 参数；一律新开窗口"));
            }
            let url = required_str(&params, "url")?;
            if !is_openable_url(&url) {
                return Err(ApiError::invalid_params(format!("网址「{url}」不是可打开的绝对地址")));
            }
            let Some(host) = host else {
                return Err(ApiError::io("当前连接没有 GUI 页面宿主，无法打开窗口"));
            };
            let viewport = kernel.config().nominal_viewport;
            let text = kernel.headless().text();
            let prepared = kernel
                .prepare_page(&url, viewport, text)
                .map_err(map_page_error)?;
            let window = host
                .present_page(prepared.clone())
                .map_err(|reason| ApiError::io(format!("打开新窗口失败：{reason}")))?;
            let record = kernel.commit_page(prepared, window).map_err(map_page_error)?;
            Ok(page_open_value(&record))
        }
        "approval.list" => list_approvals(kernel, &params),
        "netctx.create" => {
            let owner = kernel
                .principal(principal)
                .cloned()
                .ok_or_else(|| ApiError::no_scope("主体未登记或令牌已失效"))?;
            let name = optional_str(&params, "name")?
                .unwrap_or_else(|| format!("{}-上下文", owner.name));
            let id = kernel
                .create_context(&owner, &name)
                .map_err(|error| ApiError::kernel(error.to_string()))?;
            let mut out = Value::object();
            out.insert("context_id", Value::Int(id.0 as i64));
            out.insert("name", Value::String(name));
            Ok(out)
        }
        "netctx.destroy" => {
            let value = required_i64(&params, "context_id")?;
            let id = zl_kernel::NetworkContextId(u64::try_from(value).unwrap_or(0));
            kernel
                .destroy_context(id)
                .map_err(|error| ApiError::kernel(error.to_string()))?;
            Ok(Value::object())
        }
        other => Err(ApiError::internal(format!(
            "方法 {other} 在方法表里但没有分发分支（bug 线索）"
        ))),
    }
}


/// `page.open` 成功回包的固定字段顺序（§3.4）。
fn page_open_value(record: &PageRecord) -> Value {
    let mut out = Value::object();
    out.insert("page_id", Value::Int(record.identity.page_id.get() as i64));
    out.insert("url", Value::String(record.requested_url.clone()));
    out.insert("final_url", Value::String(record.final_url.clone()));
    out.insert("title", Value::String(record.title.clone()));
    out.insert(
        "revision",
        Value::Int(record.page.read(|page| page.dom().revision()) as i64),
    );
    out.insert("window_id", Value::Int(record.window_id.0 as i64));
    out
}

/// 页面错误 → 既有十枚 API 错误码（D-212：不新增 `E_*`）。
fn map_page_error(error: PageError) -> ApiError {
    match error {
        PageError::NotFound(message) => ApiError::not_found(message),
        PageError::Stale(message) => ApiError::not_found(message),
        PageError::NoGui(message) => ApiError::io(message),
        PageError::InvalidParams(message) => ApiError::invalid_params(message),
        PageError::Internal(message) => ApiError::kernel(message),
    }
}

/// 可选页面号参数（正整数）。
fn optional_page_id(params: &Value) -> Result<Option<PageId>, ApiError> {
    match optional_i64(params, "page_id")? {
        None => Ok(None),
        Some(raw) if raw > 0 => Ok(Some(PageId(raw as u64))),
        Some(_) => Err(ApiError::invalid_params("page_id 需要正整数")),
    }
}

/// 可选布尔参数；非布尔值回 `E_INVALID_PARAMS`。
fn optional_bool(params: &Value, key: &str) -> Result<Option<bool>, ApiError> {
    match params.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(value)) => Ok(Some(*value)),
        Some(_) => Err(ApiError::invalid_params(format!("参数「{key}」需要布尔值"))),
    }
}

/// 可选非负整数参数。
fn optional_u32(params: &Value, key: &str) -> Result<Option<u32>, ApiError> {
    match optional_i64(params, key)? {
        None => Ok(None),
        Some(raw) => u32::try_from(raw)
            .map(Some)
            .map_err(|_| ApiError::invalid_params(format!("参数「{key}」需要 0 到 4294967295 的整数"))),
    }
}

/// 可选路径数组：每项 `{tag, index}`，与快照 `NodeLocator.path` 同形。
fn optional_path(params: &Value, key: &str) -> Result<Option<Vec<PathStep>>, ApiError> {
    let Some(value) = params.get(key) else { return Ok(None) };
    if matches!(value, Value::Null) {
        return Ok(None);
    }
    let items = value
        .as_array()
        .ok_or_else(|| ApiError::invalid_params(format!("参数「{key}」需要路径数组")))?;
    let mut steps = Vec::with_capacity(items.len());
    for item in items {
        let tag = item
            .get("tag")
            .and_then(Value::as_str)
            .ok_or_else(|| ApiError::invalid_params("路径项缺少 tag"))?
            .to_string();
        let index = item
            .get("index")
            .and_then(Value::as_i64)
            .and_then(|value| u32::try_from(value).ok())
            .ok_or_else(|| ApiError::invalid_params("路径项的 index 需要非负整数"))?;
        steps.push(PathStep { tag, index });
    }
    Ok(Some(steps))
}

/// `page.open` 只接受绝对 `http:` / `https:` / `file:` 地址。
fn is_openable_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("file://")
}

/// 列出审批：已裁决记录 + 待裁决审批（E-A6 的轮询入口）。
fn list_approvals(kernel: &Kernel, params: &Value) -> Result<Value, ApiError> {
    let mut items = Vec::new();
    for id in approval_ids(kernel, params)? {
        let mut item = Value::object();
        item.insert("approval_id", Value::String(format!("A-{}", id.0)));
        match kernel.approval_log().record(id) {
            Some(record) => {
                item.insert("task", Value::String(record.request.task.0.clone()));
                item.insert("kind", Value::String(record.request.kind.label().to_string()));
                item.insert("action", Value::String(record.request.action.clone()));
                item.insert(
                    "requested_by",
                    Value::Int(i64::from(record.request.requested_by.get())),
                );
                item.insert(
                    "outcome",
                    Value::String(match record.outcome {
                        ApprovalOutcome::Approved => "批准".to_string(),
                        ApprovalOutcome::Rejected => "拒绝".to_string(),
                    }),
                );
                item.insert("decided_by", Value::Int(i64::from(record.decided_by.get())));
                item.insert("decided_at_ms", Value::Int(record.decided_at_ms as i64));
            }
            None => {
                item.insert("outcome", Value::String("待裁决".to_string()));
            }
        }
        items.push(item);
    }
    Ok(Value::Array(items))
}

/// 汇总要列出的审批 ID：按任务过滤时含待裁决项；不带任务时列全部已裁决记录。
fn approval_ids(kernel: &Kernel, params: &Value) -> Result<Vec<ApprovalId>, ApiError> {
    let Some(raw) = params.get("task_id") else {
        return Ok(kernel
            .approval_log()
            .records()
            .iter()
            .map(|record| record.request.id)
            .collect());
    };
    let id = parse_task_id(raw)
        .ok_or_else(|| ApiError::invalid_params("task_id 需要形如 T-1 的任务号或正整数"))?;
    let mut ids = kernel.approvals_of(id);
    if let Some(pending) = kernel.pending_approval(id) {
        if !ids.contains(&pending) {
            ids.push(pending);
        }
    }
    Ok(ids)
}

/// 与内核同口径的副作用动作判定（CallApi / Type / Click 需要人批准）。
fn is_side_effect_action_step(step: &Step) -> bool {
    step.actions
        .iter()
        .any(|action| matches!(action, Action::CallApi { .. } | Action::Type { .. } | Action::Click { .. }))
}

/// 子系统错误 → API 错误码的**唯一**映射表（§9.1）。
fn map_kernel_error(error: KernelError) -> ApiError {
    match error {
        KernelError::NotFound(_) => ApiError::not_found(error.to_string()),
        KernelError::Permission(_) => ApiError::no_scope(error.to_string()),
        KernelError::Io(_) => ApiError::io(error.to_string()),
        // D-36：schema 版本冲突 → E_CONFLICT，extra 附两版差异摘要与迁移指引。
        KernelError::Kb(_) => match error.schema_conflict_parts() {
            Some((schema, stored, incoming, diff)) => ApiError::new(ApiErrorCode::Conflict, error.to_string())
                .with_extra("schema", Value::String(schema))
                .with_extra("stored_version", Value::Int(i64::from(stored)))
                .with_extra("incoming_version", Value::Int(i64::from(incoming)))
                .with_extra("diff", Value::String(diff)),
            None => ApiError::kernel(error.to_string()),
        },
        _ => ApiError::kernel(error.to_string()),
    }
}

fn not_found_task(id: &TaskId) -> ApiError {
    ApiError::not_found(format!("任务 {id} 不存在"))
}

fn task_ref_value(id: &TaskId, state: &str) -> Value {
    let mut out = Value::object();
    out.insert("task_id", Value::String(format!("T-{}", id.0)));
    out.insert("state", Value::String(state.to_string()));
    out
}

/// 必需字符串参数。
fn required_str(params: &Value, key: &str) -> Result<String, ApiError> {
    params
        .get(key)
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| ApiError::invalid_params(format!("缺少必需参数「{key}」（字符串）")))
}

/// 可选字符串参数。
fn optional_str(params: &Value, key: &str) -> Result<Option<String>, ApiError> {
    match params.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_str()
            .map(str::to_string)
            .map(Some)
            .ok_or_else(|| ApiError::invalid_params(format!("参数「{key}」需要字符串"))),
    }
}

/// 可选整数参数。
fn optional_i64(params: &Value, key: &str) -> Result<Option<i64>, ApiError> {
    match params.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_i64()
            .map(Some)
            .ok_or_else(|| ApiError::invalid_params(format!("参数「{key}」需要整数"))),
    }
}

/// 必需整数参数。
fn required_i64(params: &Value, key: &str) -> Result<i64, ApiError> {
    optional_i64(params, key)?
        .ok_or_else(|| ApiError::invalid_params(format!("缺少必需参数「{key}」（整数）")))
}

/// 解析任务号（接受 `T-7`、`T7` 或整数）。
fn parse_task_id(value: &Value) -> Option<TaskId> {
    match value {
        Value::Int(raw) if *raw > 0 => Some(TaskId(*raw as u64)),
        Value::String(text) => {
            let digits = text
                .strip_prefix("T-")
                .or_else(|| text.strip_prefix('T'))
                .unwrap_or(text);
            digits
                .parse::<u64>()
                .ok()
                .filter(|raw| *raw > 0)
                .map(TaskId)
        }
        _ => None,
    }
}

/// 必需任务号参数。
fn required_task(params: &Value) -> Result<TaskId, ApiError> {
    params
        .get("task_id")
        .and_then(parse_task_id)
        .ok_or_else(|| ApiError::invalid_params("缺少必需参数「task_id」（形如 T-1 或正整数）"))
}

/// 必需上下文号参数（正整数）。
fn required_context_id(params: &Value) -> Result<zl_kernel::NetworkContextId, ApiError> {
    let raw = required_i64(params, "context_id")?;
    u64::try_from(raw)
        .map(zl_kernel::NetworkContextId)
        .map_err(|_| ApiError::invalid_params("context_id 需要非负整数"))
}

/// 必需记录号参数（接受 `R-0`、`R3` 或非负整数；空命名空间首号从 0 起）。
fn required_record_id(params: &Value) -> Result<u64, ApiError> {
    let raw = params.get("record_id").ok_or_else(|| {
        ApiError::invalid_params("缺少必需参数「record_id」（形如 R-0 或非负整数）")
    })?;
    let parse_digits = |text: &str| -> Result<u64, ApiError> {
        u64::try_from(
            text.strip_prefix("R-")
                .or_else(|| text.strip_prefix('R'))
                .unwrap_or(text)
                .parse::<i64>()
                .map_err(|_| ApiError::invalid_params("record_id 需要形如 R-0 或非负整数"))?,
        )
        .map_err(|_| ApiError::invalid_params("record_id 需要形如 R-0 或非负整数"))
    };
    match raw {
        Value::Int(number) if *number >= 0 => Ok(*number as u64),
        Value::String(text) => parse_digits(text),
        _ => Err(ApiError::invalid_params("record_id 需要形如 R-0 或非负整数")),
    }
}

/// 必需对象参数（kb.insert / kb.update 的 fields）。
fn required_object(params: &Value, key: &str) -> Result<Value, ApiError> {
    let value = params
        .get(key)
        .ok_or_else(|| ApiError::invalid_params(format!("缺少必需参数「{key}」（对象）")))?;
    if value.as_object().is_some() {
        Ok(value.clone())
    } else {
        Err(ApiError::invalid_params(format!("参数「{key}」需要是对象")))
    }
}

/// 解析 netctx.import 的 `data` 参数：对象直接用，字符串按 JSON 解析。
fn import_data_value(params: &Value) -> Result<Value, ApiError> {
    let raw = params
        .get("data")
        .ok_or_else(|| ApiError::invalid_params("缺少必需参数「data」（导出的 JSON 对象或字符串）"))?;
    match raw {
        Value::Object(_) => Ok(raw.clone()),
        Value::String(text) => zl_json::parse(text).map_err(|error| {
            ApiError::invalid_params(format!("data 不是合法 JSON：{error}"))
        }),
        _ => Err(ApiError::invalid_params("data 需要是对象或 JSON 字符串")),
    }
}

/// 替换对象里第一个同名键的值（键不存在则追加）；非对象为空操作。
fn set_object_key(value: &mut Value, key: &str, replacement: Value) {
    if let Value::Object(entries) = value {
        if let Some(entry) = entries.iter_mut().find(|(name, _)| name == key) {
            entry.1 = replacement;
        } else {
            entries.push((key.to_string(), replacement));
        }
    }
}

/// `netctx.export` 的 D-35 审批流（N-A3）。
///
/// 1. 审批日志里已有本（任务, 动作）的**批准**记录且尚未执行过 → 真正导出：
///    数据写 `<数据根>/exports/netctx/<上下文号>.json`，并登记一次性口径；
/// 2. 已批准但已执行过 → 拒绝（重复导出须重新申请审批，approve-once）；
/// 3. 未批准：已有待裁决审批 → 返回同一编号；否则登记 `ExportNetworkContext`
///    审批并返回 `E_APPROVAL_REQUIRED`（异步口径，人经任务中心裁决）。
fn export_context_with_approval(
    kernel: &mut Kernel,
    principal: PrincipalId,
    context_id: zl_kernel::NetworkContextId,
    task_id: TaskId,
) -> Result<Value, ApiError> {
    let action = format!("netctx.export:{}", context_id.0);
    let task_ref = format!("T-{}", task_id.0);
    let approved = kernel.approval_log().records().iter().any(|record| {
        record.outcome == ApprovalOutcome::Approved
            && record.request.task.0 == task_ref
            && record.request.action == action
    });
    if approved {
        if kernel.context_export_done(context_id) {
            return Err(ApiError::kernel(
                "该上下文的导出在此审批下已经执行过；重复导出请重新申请审批（批准只生效一次）",
            ));
        }
        let data = kernel
            .export_context(context_id)
            .map_err(|error| ApiError::kernel(error.to_string()))?;
        let root = kernel.data_root().map_err(|error| ApiError::io(error.to_string()))?;
        let directory = root.join("exports").join("netctx");
        std::fs::create_dir_all(&directory).map_err(|error| {
            ApiError::io(format!("无法创建导出目录 {}：{error}", directory.display()))
        })?;
        let path = directory.join(format!("{}.json", context_id.0));
        std::fs::write(&path, zl_json::to_string(&data))
            .map_err(|error| ApiError::io(format!("无法写入 {}：{error}", path.display())))?;
        kernel.mark_context_export_done(context_id);
        let mut out = Value::object();
        out.insert("context_id", Value::Int(context_id.0 as i64));
        out.insert("path", Value::String(path.display().to_string()));
        out.insert("exported", Value::Bool(true));
        return Ok(out);
    }
    // 未批准：同一任务的待裁决审批直接复用编号，避免重复登记。
    if let Some(approval) = kernel.pending_approval(task_id) {
        return Err(ApiError::approval_required(&format!("A-{}", approval.0)));
    }
    let approval = kernel
        .request_approval(
            principal,
            task_id,
            zl_principal::ApprovalKind::ExportNetworkContext,
            &action,
        )
        .map_err(map_kernel_error)?;
    Err(ApiError::approval_required(&format!("A-{}", approval.0)))
}

/// 可选运行模式参数（缺省 Semantic）。
fn optional_mode(params: &Value) -> Result<zl_kernel::Mode, ApiError> {
    match optional_str(params, "mode")? {
        None => Ok(zl_kernel::Mode::Semantic),
        Some(text) => match text.as_str() {
            "semantic" => Ok(zl_kernel::Mode::Semantic),
            "headless" => Ok(zl_kernel::Mode::Headless),
            "gui" => Ok(zl_kernel::Mode::Gui),
            other => Err(ApiError::invalid_params(format!(
                "mode 只支持 semantic / headless / gui，收到「{other}」"
            ))),
        },
    }
}

/// 模式的中文标签。
fn mode_label(mode: zl_kernel::Mode) -> &'static str {
    match mode {
        zl_kernel::Mode::Semantic => "语义",
        zl_kernel::Mode::Headless => "无头",
        zl_kernel::Mode::Gui => "图形界面",
    }
}

/// 解析 `steps` 参数；缺省时与 CLI `task run` 同口径（一次 look 步）。
fn parse_steps(params: &Value, default_seq: u32) -> Result<Step, ApiError> {
    match params.get("steps") {
        None | Some(Value::Null) => Ok(Step {
            seq: default_seq,
            actions: vec![Action::Look],
            template: None,
        }),
        Some(Value::Array(items)) => {
            let first = items.first().ok_or_else(|| {
                ApiError::invalid_params("steps 不能是空数组；要执行的动作请放进数组")
            })?;
            let seq = first
                .get("seq")
                .and_then(Value::as_i64)
                .map(|value| u32::try_from(value).unwrap_or(default_seq))
                .unwrap_or(default_seq);
            let actions = first
                .get("actions")
                .and_then(Value::as_array)
                .ok_or_else(|| ApiError::invalid_params("步缺少 actions 数组"))?;
            let mut parsed = Vec::new();
            for item in actions {
                parsed.push(parse_action(item)?);
            }
            if parsed.is_empty() {
                return Err(ApiError::invalid_params("步的 actions 不能为空"));
            }
            Ok(Step { seq, actions: parsed, template: None })
        }
        Some(_) => Err(ApiError::invalid_params("steps 需要是数组")),
    }
}

/// 解析一个动作（与 CLI `--step-file` 的动作名同口径）。
fn parse_action(item: &Value) -> Result<Action, ApiError> {
    let kind = item
        .get("kind")
        .and_then(Value::as_str)
        .ok_or_else(|| ApiError::invalid_params("动作缺少 kind 字段"))?;
    let number = |key: &str| -> Result<f32, ApiError> {
        item.get(key)
            .and_then(Value::as_f64)
            .map(|value| value as f32)
            .ok_or_else(|| ApiError::invalid_params(format!("动作「{kind}」缺少数值参数「{key}」")))
    };
    match kind {
        "navigate" => {
            let url = item
                .get("url")
                .and_then(Value::as_str)
                .ok_or_else(|| ApiError::invalid_params("动作「navigate」缺少 url"))?;
            Ok(Action::Navigate { url: url.to_string() })
        }
        "click" => Ok(Action::Click { x: number("x")?, y: number("y")? }),
        "type" => {
            let text = item
                .get("text")
                .and_then(Value::as_str)
                .ok_or_else(|| ApiError::invalid_params("动作「type」缺少 text"))?;
            Ok(Action::Type { text: text.to_string() })
        }
        "scroll" => Ok(Action::Scroll {
            dx: item.get("dx").and_then(Value::as_f64).unwrap_or(0.0) as f32,
            dy: item.get("dy").and_then(Value::as_f64).unwrap_or(0.0) as f32,
        }),
        "wait" => Ok(Action::Wait {
            ms: item
                .get("ms")
                .and_then(Value::as_i64)
                .and_then(|value| u64::try_from(value).ok())
                .unwrap_or(0),
        }),
        "look" => Ok(Action::Look),
        "screenshot" => Ok(Action::Screenshot),
        other => Err(ApiError::invalid_params(format!("不支持的动作「{other}」"))),
    }
}

/// 供 T03 的服务循环复用：把「认证 + dispatch + 信封」串成一行的处理器。
///
/// stdio/MCP 模式令牌来自启动参数（`token_hex`）；请求内的 `token` 字段
/// 若出现则忽略（§5.4 纪律 ①）。
pub fn dispatch_request(
    kernel: &mut Kernel,
    tokens: &crate::tokens::TokenRegistry,
    token_hex: Option<&str>,
    request: &crate::envelope::ApiRequest,
) -> ApiResponse {
    dispatch_request_with_host(kernel, tokens, token_hex, request, None)
}

/// 可注入页面宿主的信封处理器（D-213 / §3.5）。
///
/// 原 [`dispatch_request`] 签名与行为保持不变；GUI 本地服务通过本函数
/// 让 `page.open` 走同步开窗，其余方法与离线路径逐字节一致。
pub fn dispatch_request_with_host(
    kernel: &mut Kernel,
    tokens: &crate::tokens::TokenRegistry,
    token_hex: Option<&str>,
    request: &crate::envelope::ApiRequest,
    host: Option<&mut dyn PageOpenHost>,
) -> ApiResponse {
    let outcome = tokens
        .authenticate_or_error(token_hex.or(request.token.as_deref()))
        .and_then(|principal| {
            dispatch_with_host(kernel, principal, &request.method, request.params.clone(), host)
        });
    match outcome {
        Ok(result) => ApiResponse::ok(request.id.clone(), result),
        Err(error) => ApiResponse::err(request.id.clone(), error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::envelope::ApiRequest;
    use crate::tokens::TokenRegistry;

    /// 公共前置：内核 + 带全量任务作用域的令牌，返回 (kernel, registry, principal)。
    fn setup(scopes: &[&str]) -> (Kernel, TokenRegistry, PrincipalId) {
        let mut kernel = Kernel::new();
        let mut registry = TokenRegistry::new();
        let owned: Vec<String> = scopes.iter().map(|scope| scope.to_string()).collect();
        let (_, principal) = registry
            .create(&mut kernel, "分发测试", &owned)
            .expect("应当能创建令牌");
        (kernel, registry, principal)
    }

    #[test]
    fn 未知方法返回_unknown_method() {
        let (mut kernel, _, principal) = setup(&["auth"]);
        let error = dispatch(&mut kernel, principal, "kb.migrate", Value::object())
            .expect_err("D-36：migrate 不进方法表");
        assert_eq!(error.code, ApiErrorCode::UnknownMethod);
    }

    #[test]
    fn 无作用域令牌被拒为_no_scope() {
        let (mut kernel, _, principal) = setup(&["auth"]);
        let error = dispatch(&mut kernel, principal, "task.create", params_name("示例"))
            .expect_err("没有 task:create 作用域");
        assert_eq!(error.code, ApiErrorCode::NoScope);
        assert!(error.message.contains("task:create"));
    }

    #[test]
    fn 有作用域才能创建并查询任务() {
        let (mut kernel, _, principal) = setup(&["auth", "task:create", "task:read"]);
        let created = dispatch(&mut kernel, principal, "task.create", params_name("示例"))
            .expect("应当能创建");
        assert_eq!(created.get("task_id").and_then(Value::as_str), Some("T-1"));
        assert_eq!(created.get("state").and_then(Value::as_str), Some("已创建"));

        let mut query = Value::object();
        query.insert("task_id", Value::String("T-1".to_string()));
        let got = dispatch(&mut kernel, principal, "task.get", query).expect("应当能查询");
        assert_eq!(got.get("name").and_then(Value::as_str), Some("示例"));
    }

    #[test]
    fn 缺必需参数返回_invalid_params() {
        let (mut kernel, _, principal) = setup(&["auth", "task:create"]);
        let error = dispatch(&mut kernel, principal, "task.create", Value::object())
            .expect_err("缺 name");
        assert_eq!(error.code, ApiErrorCode::InvalidParams);
    }

    #[test]
    fn 分发请求串起认证与信封() {
        let (mut kernel, registry, _) =
            setup(&["auth", "task:create", "task:read"]);
        let entry = registry.entry_of(PrincipalId(1)).expect("应当有注册项");
        let hex = entry.to_hex();
        let request = ApiRequest::parse_line(
            r#"{"id":3,"method":"task.create","params":{"name":"信封"}}"#,
        )
        .expect("应当能解析");
        let response = dispatch_request(&mut kernel, &registry, Some(&hex), &request);
        let line = response.to_line();
        assert!(line.contains(r#""ok":true"#), "实际：{line}");
        assert!(line.contains(r#""task_id":"T-1""#), "实际：{line}");
    }

    fn params_name(name: &str) -> Value {
        let mut value = Value::object();
        value.insert("name", Value::String(name.to_string()));
        value
    }
}
