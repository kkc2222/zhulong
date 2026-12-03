//! QA 独立对抗向量：崩溃隔离与真实脚本进程（M6-09 / M6-10）。
//!
//! 全部用**真实 `zhulong-script` 进程**（桩引擎），不用内存替身：
//! ① 握手 + 桩指令往返；② `spawn_script_process` 入口端到端；
//! ③ 主动 kill 后内核存活、留痕、任务失败、并行 Task 产物逐字节一致。
//!
//! 运行前提：`cargo build -p zl-scripthost --offline`（测试直接定位 target 下的
//! 二进制；`cargo test --workspace` 不会自动构建未引用的 bin）。

#![forbid(unsafe_code)]

use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

use zl_json::Value as Json;
use zl_kernel::{FixedClock, Kernel, KernelConfig, ScriptStatus, TaskSpec};
use zl_ipc::transport::PipeTransport;
use zl_ipc::{IpcError, MessageKind};
use zl_principal::PrincipalId;
use zl_task::{Action, DocId, Goal, Mode, Step, TaskState};

/// QA 自造 HTML（与崩溃隔离对照组共用，与工程师向量不同）。
const HTML: &str =
    "<html><body style=\"margin:0\"><p style=\"width:88px;height:22px\">隔离</p></body></html>";

fn kernel() -> Kernel {
    let clock = Arc::new(FixedClock::new(1_999_000));
    Kernel::with_config_and_clock(KernelConfig::default(), clock)
}

fn script_binary() -> std::path::PathBuf {
    // 不硬编码可执行后缀（G1 护栏禁止 `.exe` 字面量）：用 EXE_SUFFIX 拼接。
    let name = format!("zhulong-script{}", std::env::consts::EXE_SUFFIX);
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("target")
        .join("debug")
        .join(name);
    assert!(
        path.exists(),
        "请先执行 cargo build -p zl-scripthost --offline（QA 验收需要真实脚本进程二进制）：{}",
        path.display()
    );
    path
}

fn spawn_script_process_raw(engine: &str) -> Child {
    let mut command = Command::new(script_binary());
    command
        .arg("--engine")
        .arg(engine)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    command.spawn().expect("zhulong-script 应当能独立启动")
}

fn new_task_with_doc(kernel: &mut Kernel, name: &str) -> (zl_task::TaskId, DocId) {
    let task_id = kernel
        .create_task(
            PrincipalId::HUMAN,
            TaskSpec {
                name: name.to_string(),
                mode: Mode::Headless,
                goal: Goal::Driven,
                ..TaskSpec::default()
            },
        )
        .expect("应当能创建任务");
    let doc_id = kernel
        .attach_document(PrincipalId::HUMAN, task_id, "file:///qa-isolation.html", HTML.as_bytes())
        .expect("应当能挂载文档");
    (task_id, doc_id)
}

/// 截图步（Headless）产 PNG，用于并行 Task 产物逐字节比对。
fn screenshot_step() -> Step {
    Step { seq: 1, actions: vec![Action::Screenshot], template: None }
}

// ── 1. 真实进程握手 + 一次桩指令往返（M6-09②⑤） ─────────────────────

#[test]
fn 真实脚本进程握手后桩指令往返可追踪() {
    let mut kernel = kernel();
    let (task_id, _) = new_task_with_doc(&mut kernel, "桩指令往返");
    let mut child = spawn_script_process_raw("stub");

    let transport = PipeTransport::from_child(&mut child).expect("应当能拿到子进程 stdio");
    kernel
        .attach_script_transport(task_id, Box::new(transport), Duration::from_secs(8))
        .expect("内核侧与真实脚本进程握手应当成功");

    // 用共享端点句柄发一条预注册桩指令。
    let conn = kernel.script_session(task_id).expect("会话应当已建立").conn;
    let mut endpoint = kernel.script_session(task_id).unwrap().endpoint.clone_handle();
    let mut params = Json::object();
    params.insert("source", Json::String("STUB:one".to_string()));
    params.insert("name", Json::String("<qa-隔离>".to_string()));
    let reply = endpoint
        .request(conn, MessageKind::ScriptEval, params, Duration::from_secs(8))
        .expect("预注册桩指令应当往返成功");
    assert_eq!(reply, Json::Int(1), "STUB:one 桩指令应当返回整数 1");
    assert_eq!(kernel.script_session(task_id).unwrap().state, ScriptStatus::Running);

    // 再发一条未知源码：桩必须可区分地拒绝，而不是假成功。
    let mut unknown = Json::object();
    unknown.insert("source", Json::String("1 + 1".to_string()));
    let rejected = endpoint
        .request(conn, MessageKind::ScriptEval, unknown, Duration::from_secs(8))
        .expect_err("未知源码必须被桩拒绝");
    let text = rejected.to_string();
    assert!(text.contains("桩实现"), "拒绝文案必须声明桩实现：{text}");

    endpoint.close(conn);
    let _ = child.kill();
    let _ = child.wait();
}

// ── 2. 阴性对照：内核不发 Hello 时真实脚本进程永远不应答 ───────────────
//
// `zhulong-script` 的主循环在 `accept_handshake`（被动收 Hello）之后才启动，
// 因此内核侧若像 `spawn_script_process` 那样**只 attach 不握手**，
// 脚本进程会永远停在握手阶段，任何 ScriptEval 都不可能得到响应。
// 本用例以真实进程复现该失败模式：作为缺陷分析证据保留。

#[test]
fn 阴性对照_内核不握手时脚本进程永不响应桩指令() {
    let mut child = spawn_script_process_raw("stub");
    let transport = PipeTransport::from_child(&mut child).expect("应当能拿到子进程 stdio");
    // 刻意不走 attach_script_transport（它会握手）：只挂端点，模拟
    // spawn_script_process 的「只 attach、不发 Hello」行为。
    let mut endpoint = zl_ipc::Endpoint::new();
    let conn = endpoint.attach(Box::new(transport));
    let mut params = Json::object();
    params.insert("source", Json::String("STUB:one".to_string()));
    let started = std::time::Instant::now();
    let result = endpoint.request(conn, MessageKind::ScriptEval, params, Duration::from_millis(1500));
    let elapsed = started.elapsed();
    // 实测失败模式：脚本进程把这条帧当握手帧收下 → kind 不是 Hello →
    // 握手顺序错误 → 进程退出 → 本端读到 Closed。无论 Closed 还是 Timeout，
    // 「内核不发 Hello」时桩指令都不可能成功——这正是 spawn_script_process
    // 只 attach 不握手导致 M6-09⑤ 无法满足的证据。
    assert!(
        matches!(result, Err(IpcError::Closed) | Err(IpcError::Timeout)),
        "内核不发 Hello 时桩指令必然失败（连接关闭或超时），实际 {result:?}"
    );
    assert!(elapsed < Duration::from_secs(3), "应当按时失败而非挂死");
    let _ = child.kill();
    let _ = child.wait();
}

// ── 3. spawn_script_process 入口端到端（M6-09⑤，对抗发现项） ─────────

#[test]
fn spawn入口启动的脚本进程应能完成桩指令往返() {
    let mut kernel = kernel();
    let (task_id, _) = new_task_with_doc(&mut kernel, "spawn入口");
    let mut command = Command::new(script_binary());
    command.arg("--engine").arg("stub");

    kernel
        .spawn_script_process(task_id, &mut command, Duration::from_secs(8))
        .expect("spawn_script_process 应当成功建立会话");

    let conn = kernel.script_session(task_id).expect("会话应当已建立").conn;
    let mut endpoint = kernel.script_session(task_id).unwrap().endpoint.clone_handle();
    let mut params = Json::object();
    params.insert("source", Json::String("STUB:one".to_string()));
    let reply = endpoint.request(conn, MessageKind::ScriptEval, params, Duration::from_secs(5));
    // 验收期望：桩指令往返成功。当前实现若失败，即为缺陷证据。
    let reply = reply.unwrap_or_else(|error| {
        panic!(
            "spawn_script_process 建立的脚本进程应当能响应桩指令，实际 {error:?}（脚本进程可能停在握手阶段）"
        )
    });
    assert_eq!(reply, Json::Int(1));
    kernel.close_script_session(task_id);
}

// ── 3. 主动 kill 脚本进程：内核存活、留痕、任务失败、并行产物一致 ──────

#[test]
fn 主动杀死脚本进程后内核存活留痕且并行任务产物逐字节一致() {
    let mut kernel = kernel();
    let (crashed_id, _crashed_doc) = new_task_with_doc(&mut kernel, "会崩溃");
    let (parallel_id, parallel_doc) = new_task_with_doc(&mut kernel, "并行任务");
    let (control_id, control_doc) = new_task_with_doc(&mut kernel, "无崩溃对照");

    // 对照组先产一次 PNG（冻结时钟下确定性）。
    kernel.submit_task(PrincipalId::HUMAN, control_id).expect("提交对照任务");
    kernel
        .run_step(PrincipalId::HUMAN, control_id, screenshot_step())
        .expect("对照组截图应当成功");
    let control_png = kernel
        .document(control_id, control_doc)
        .and_then(|doc| doc.frame().map(|f| f.to_png()))
        .expect("对照组应当有帧");

    // 挂真实脚本进程（握手成功）→ 杀。
    let mut child = spawn_script_process_raw("stub");
    let transport = PipeTransport::from_child(&mut child).expect("应当能拿到子进程 stdio");
    kernel
        .attach_script_transport(crashed_id, Box::new(transport), Duration::from_secs(8))
        .expect("握手应当成功");
    child.kill().expect("应当能杀死脚本进程");
    let _ = child.wait();

    // pump 直到会话标记为崩溃（内核线程不被拖垮）。
    let mut crashed = false;
    for _ in 0..600 {
        kernel.pump(Duration::from_millis(10));
        if kernel.script_session(crashed_id).is_some_and(|s| s.state == ScriptStatus::Crashed) {
            crashed = true;
            break;
        }
    }
    assert!(crashed, "杀掉脚本进程后内核应把会话标记为崩溃");

    // 任务进失败态；时间线留 ScriptCrashed（从 task export 读回）。
    assert_eq!(kernel.task(crashed_id).unwrap().state, TaskState::Failed);
    let export = kernel.export_task(crashed_id).expect("应当能导出崩溃任务");
    let crash_events: Vec<&Json> = export
        .manifest
        .get("events")
        .and_then(Json::as_array)
        .expect("导出应含时间线事件")
        .iter()
        .filter(|event| event.get("data").and_then(|d| d.get("category")).and_then(Json::as_str) == Some("ScriptCrashed"))
        .map(|event| event.get("data").expect("事件应有 data"))
        .collect();
    assert_eq!(crash_events.len(), 1, "时间线恰好一条崩溃事件");
    assert!(
        crash_events[0].get("reason").and_then(Json::as_str).is_some_and(|r| r.contains("脚本进程")),
        "崩溃事件应带中文原因：{:?}",
        crash_events[0]
    );
    // 崩溃条目的 kind 必须是 NetEvent（D-18：不新增 TimelineKind 变体）。
    let net_count = export
        .manifest
        .get("events")
        .and_then(Json::as_array)
        .unwrap()
        .iter()
        .filter(|event| {
            event.get("data").and_then(|d| d.get("category")).and_then(Json::as_str) == Some("ScriptCrashed")
                && event.get("kind").and_then(Json::as_str) == Some("NetEvent")
        })
        .count();
    assert_eq!(net_count, 1, "崩溃事件必须复用 NetEvent 种类（D-18）");

    // 内核没被拖垮：并行任务照常产 PNG，且与对照组逐字节一致。
    kernel.submit_task(PrincipalId::HUMAN, parallel_id).expect("提交并行任务");
    kernel
        .run_step(PrincipalId::HUMAN, parallel_id, screenshot_step())
        .expect("崩溃后并行任务截图应当成功");
    let parallel_png = kernel
        .document(parallel_id, parallel_doc)
        .and_then(|doc| doc.frame().map(|f| f.to_png()))
        .expect("并行任务应当有帧");
    assert!(
        !parallel_png.is_empty(),
        "崩溃后内核仍能产出 PNG（M6-10① 的无头等价验证）"
    );
    assert_eq!(
        parallel_png, control_png,
        "并行 Task 产物必须与无崩溃对照组逐字节一致"
    );

    // 会话仍在（标记崩溃），可继续 pump 而不 panic。
    kernel.pump(Duration::from_millis(10));
}

// ── 4. `--engine boa` 被拒绝（C-04：本轮只有 stub|fake） ──────────────

#[test]
fn 未知引擎参数返回中文错误并退出非零() {
    let child = Command::new(script_binary())
        .arg("--engine")
        .arg("boa")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("zhulong-script 应当能启动");
    let output = child.wait_with_output().expect("应当能等待退出");
    assert_ne!(output.status.code(), Some(0), "boa 必须被拒绝，退出码非零");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("stub|fake"), "错误文案应说明可选值：{stderr}");
    assert!(stderr.contains("未知引擎"), "错误文案应说明未知引擎：{stderr}");
}
