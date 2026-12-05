//! 唯一分发入口（H01）：查表 → 鉴权（作用域 + `decide()`）→ 调内核 →
//! 错误映射。
//!
//! 纪律（§9.1）：子系统错误 → 错误码的映射表**只在本文件一处**；鉴权复用
//! M5 的 [`zl_principal::decide`] 三态，不自建第二套矩阵。审批形态按
//! §5.5 定稿为**异步**：副作用动作返回 `E_APPROVAL_REQUIRED` +
//! `approval_id`，调用方轮询 `approval.list`，人经任务中心
//! （[`Kernel::decide`]）裁决。

use zl_json::Value;
use zl_kernel::{Action, Kernel, KernelError, Step, TaskFilter, TaskId, TaskSpec};
use zl_principal::{
    decide, ActionRequest, ApprovalId, ApprovalOutcome, Decision, DenyReason, PrincipalId,
    TaskPolicy,
};

use crate::envelope::ApiResponse;
use crate::errors::{ApiError, ApiErrorCode};
use crate::methods::{lookup_method, MethodSpec};
use crate::tokens::whoami_value;

/// 唯一分发入口（架构 §7.8 H01 的既定签名）。
///
/// 调用方先用 `TokenRegistry::authenticate` 把令牌换成本参数里的
/// `principal`；本函数只认主体，不再接触令牌明文。
pub fn dispatch(
    kernel: &mut Kernel,
    principal: PrincipalId,
    method: &str,
    params: Value,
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
    call_kernel(kernel, principal, &spec, params)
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
) -> Result<Value, ApiError> {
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
        // 知识库四个方法：方法规格本批次已登记（CLI 等价表核对用），
        // 实际接线在 T05（H07 / D-36）。这里给出明确的中文说明而不是静默失败。
        "kb.query" | "kb.insert" | "kb.update" | "kb.delete" | "kb.export" => Err(
            ApiError::kernel("知识库方法尚未接线：T05 批次落地 H07 后可用"),
        ),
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
        "approval.list" => list_approvals(kernel, &params),
        other => Err(ApiError::internal(format!(
            "方法 {other} 在方法表里但没有分发分支（bug 线索）"
        ))),
    }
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
    let outcome = tokens
        .authenticate_or_error(token_hex.or(request.token.as_deref()))
        .and_then(|principal| {
            dispatch(kernel, principal, &request.method, request.params.clone())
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
        let error = dispatch(&mut kernel, principal, "netctx.export", Value::object())
            .expect_err("T05 才有 export");
        // export 不在 T02 的表里 → 先撞未知方法。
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
