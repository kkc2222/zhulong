//! 页面 `<script>` 执行编排（M6-20-b/c/d）。
//!
//! 只在用户显式给出 `--engine boa` 时启用；既有路径一行不改，未带新选项的产物
//! 逐字节保持基线。单段脚本失败只写时间线，不把任务升级为失败态（D-49）。

use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use zl_html::{ScriptKind, ScriptSource, script_sources};
use zl_ipc::{Endpoint, MessageKind};
use zl_json::Value as Json;
use zl_kernel::{Kernel, TaskSpec, push_script_timeline};
use zl_principal::PrincipalId;
use zl_task::TaskId;

/// 页面脚本执行选项。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptRunOptions {
    /// 引擎名；只有 `boa` 会启动脚本进程。
    pub engine: String,
    /// 是否禁用脚本（禁用时不创建脚本进程）。
    pub no_js: bool,
    /// 单段求值与会话的墙钟超时。
    pub timeout: Duration,
}

impl Default for ScriptRunOptions {
    fn default() -> ScriptRunOptions {
        ScriptRunOptions {
            engine: "stub".to_string(),
            no_js: false,
            timeout: Duration::from_secs(10),
        }
    }
}

/// 一次页面脚本执行的汇总。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ScriptReport {
    /// 实际发往脚本进程的内联脚本段数。
    pub segments: usize,
    /// 求值失败的段数（只记时间线，不升级任务失败）。
    pub failed: usize,
    /// 被识别但跳过的段数（外部脚本、空脚本、非 JS 类型）。
    pub skipped: usize,
}

/// 一次页面脚本执行的完整结果：段数统计 + 脚本改写后的 DOM。
///
/// `dom` 为 `None` 表示没有创建脚本进程（`--no-js` / 非 `boa`），
/// 调用方应退回原来的「按文件重新加载」路径，保证既有产物逐字节不变。
#[derive(Debug, Clone)]
pub struct ScriptRun {
    /// 段数统计。
    pub report: ScriptReport,
    /// 脚本执行后的内存 DOM；直接用于布局与绘制。
    pub dom: Option<zl_engine::Dom>,
}

/// 在内存 DOM 上执行页面脚本，只需段数统计时的兼容入口。
///
/// `no_js` 或引擎不是 `boa` 时完全不创建脚本进程，逐字节保持既有行为。
pub fn run_page_scripts(html: &[u8], options: &ScriptRunOptions) -> Result<ScriptReport, String> {
    run_page_scripts_with_dom(html, options).map(|run| run.report)
}

/// 在内存 DOM 上执行页面脚本，并把脚本写回后的 DOM 一并返回。
///
/// 脚本操作的 DOM 与随后布局绘制的 DOM 是**同一棵树**：
/// 容器节点与脚本来源都从内核文档的 DOM 里取，不再单独解析一遍，
/// 避免两次解析的节点编号错位导致插入落到别的节点上。
pub fn run_page_scripts_with_dom(
    html: &[u8],
    options: &ScriptRunOptions,
) -> Result<ScriptRun, String> {
    let mut report = ScriptReport::default();
    if options.no_js || options.engine != "boa" {
        return Ok(ScriptRun { report, dom: None });
    }

    let mut kernel = Kernel::new();
    let who = PrincipalId::HUMAN;
    let task_id = kernel
        .create_task(who, TaskSpec { name: "页面脚本".to_string(), ..TaskSpec::default() })
        .map_err(|error| format!("创建页面脚本任务失败：{error}"))?;
    let doc_id = kernel
        .attach_document(who, task_id, "file:///page.html", html)
        .map_err(|error| format!("挂载页面脚本文档失败：{error}"))?;
    // `document` 全局包装指向页面容器元素，脚本插入的节点挂在它下面；
    // 容器与脚本来源都取自内核文档自己的 DOM，节点编号与后续写回同源。
    let (container, sources) = {
        let document = kernel
            .document(task_id, doc_id)
            .ok_or_else(|| "刚挂载的页面脚本文档不存在".to_string())?;
        let dom = document.styled().dom();
        let container = dom
            .descendants(dom.document())
            .find(|node| dom.tag(*node) == Some("body"))
            .or_else(|| dom.descendants(dom.document()).find(|node| dom.element(*node).is_some()))
            .map_or(0, |node| node.0);
        (container, script_sources(dom))
    };
    let conn = kernel
        .spawn_script_process(task_id, &mut script_command(), options.timeout)
        .map_err(|error| format!("启动脚本进程失败：{error}"))?;
    let mut endpoint = kernel
        .script_session(task_id)
        .map(|session| session.endpoint.clone_handle())
        .expect("刚创建的会话必然存在");

    for (index, source) in sources.iter().enumerate() {
        let ordinal = index + 1;
        let mono = kernel.monotonic_ns();
        if source.kind == ScriptKind::External {
            let mut data = Json::object();
            data.insert("source".to_string(), Json::String(source_digest(source)));
            data.insert("reason".to_string(), Json::String("外部脚本本轮只识别不执行".to_string()));
            if let Some(src) = &source.src {
                data.insert("src".to_string(), Json::String(src.clone()));
            }
            push(&mut kernel, task_id, "ExternalSkipped", data, mono);
            report.skipped += 1;
            continue;
        }
        if !source.is_javascript_type() {
            let mut data = Json::object();
            data.insert("source".to_string(), Json::String(source_digest(source)));
            data.insert(
                "reason".to_string(),
                Json::String(format!("脚本类型暂不支持：{}", source.script_type.as_deref().unwrap_or("未知"))),
            );
            push(&mut kernel, task_id, "NonJsTypeSkipped", data, mono);
            report.skipped += 1;
            continue;
        }
        if source.code.is_empty() {
            let mut data = Json::object();
            data.insert("source".to_string(), Json::String(source_digest(source)));
            data.insert("reason".to_string(), Json::String("空脚本已跳过".to_string()));
            push(&mut kernel, task_id, "EmptyScriptSkipped", data, mono);
            report.skipped += 1;
            continue;
        }
        if source.is_async {
            let mut data = Json::object();
            data.insert("source".to_string(), Json::String(source_digest(source)));
            data.insert("reason".to_string(), Json::String("已忽略 async，按文档顺序同步执行".to_string()));
            push(&mut kernel, task_id, "AsyncIgnored", data, mono);
        }

        let mut params = Json::object();
        params.insert("source".to_string(), Json::String(source.code.clone()));
        params.insert("name".to_string(), Json::String(format!("<inline#{ordinal}>")));
        params.insert("node".to_string(), Json::Int(i64::from(source.node.0)));
        params.insert("parent".to_string(), Json::Int(i64::from(container)));
        params.insert("doc".to_string(), Json::Int(i64::from(doc_id.0)));
        let mut start = Json::object();
        start.insert("source".to_string(), Json::String(source_digest(source)));
        start.insert("name".to_string(), Json::String(format!("<inline#{ordinal}>")));
        start.insert("node".to_string(), Json::Int(i64::from(source.node.0)));
        push(&mut kernel, task_id, "ScriptSegmentStart", start, mono);

        let reply = request_with_pump(
            &mut kernel,
            &mut endpoint,
            conn,
            task_id,
            params,
            options.timeout,
        );
        match reply {
            Ok(value) => {
                let finished = kernel.monotonic_ns();
                let mut data = Json::object();
                data.insert("name".to_string(), Json::String(format!("<inline#{ordinal}>")));
                data.insert("value".to_string(), value);
                push(&mut kernel, task_id, "ScriptSegmentDone", data, finished);
                report.segments += 1;
            }
            Err(error) => {
                let finished = kernel.monotonic_ns();
                let mut data = Json::object();
                data.insert("name".to_string(), Json::String(format!("<inline#{ordinal}>")));
                data.insert("reason".to_string(), Json::String(error));
                // D-49：单段失败只写时间线，继续后续段，不调用 fail_task。
                push(&mut kernel, task_id, "ScriptSegmentFailed", data, finished);
                report.segments += 1;
                report.failed += 1;
            }
        }
    }

    let dom = kernel
        .document(task_id, doc_id)
        .map(|document| document.styled().dom().clone());
    kernel.close_script_session(task_id);
    Ok(ScriptRun { report, dom })
}

/// 构造脚本进程命令：优先用当前可执行文件同目录的 `zhulong-script`。
fn script_command() -> Command {
    let sibling = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
        .and_then(|dir| {
            let direct = dir.join("zhulong-script");
            if direct.is_file() {
                Some(direct)
            } else {
                dir.parent().map(|parent| parent.join("zhulong-script")).filter(|path| path.is_file())
            }
        });
    match sibling {
        Some(path) => {
            let mut command = Command::new(path);
            command.arg("--engine").arg("boa");
            command
        }
        None => {
            let mut command = Command::new("zhulong-script");
            command.arg("--engine").arg("boa");
            command
        }
    }
}

/// 在等待应答的同时泵内核，使脚本侧 `Dom.Set` 等同步请求能被处理。
fn request_with_pump(
    kernel: &mut Kernel,
    endpoint: &mut Endpoint,
    conn: u32,
    _task_id: TaskId,
    params: Json,
    timeout: Duration,
) -> Result<Json, String> {
    let request_id = endpoint
        .post_request(conn, MessageKind::ScriptEval, params, timeout)
        .map_err(|error| format!("脚本求值请求发送失败：{error}"))?;
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(reply) = endpoint.try_take_reply(conn, request_id) {
            return reply.map_err(|error| format!("脚本求值失败：{error}"));
        }
        kernel.pump(Duration::from_millis(2));
        if Instant::now() >= deadline {
            return Err(format!("脚本求值等待超过 {} 毫秒", timeout.as_millis()));
        }
    }
}

/// 写一条脚本时间线事件；沿用冻结的 `NetEvent + data.category` 通道。
fn push(kernel: &mut Kernel, task_id: TaskId, category: &str, data: Json, mono: u64) {
    if let Some(task) = kernel.task_mut(task_id) {
        push_script_timeline(task, category, data, mono);
    }
}

/// 源码摘要：字节数十进制 + 前 32 字节十六进制前缀，避免把整段源码写入时间线。
fn source_digest(source: &ScriptSource) -> String {
    let bytes = source.code.as_bytes();
    let prefix: String = bytes.iter().take(32).map(|byte| format!("{byte:02x}")).collect();
    format!("bytes={},prefix={prefix}", bytes.len())
}
