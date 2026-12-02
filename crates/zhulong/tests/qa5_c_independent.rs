#![forbid(unsafe_code)]

//! QA5 独立验收：E16 `zhulong task` 六子命令（C-5）。
//!
//! 每条测试使用独立数据目录，避免并行执行时彼此污染；所有向量与断言均为
//! QA 自造，不复用 cli_compat.rs 的任务名、步骤文件或输出期望。

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

use zl_json::Value;

static NEXT_SANDBOX: AtomicU64 = AtomicU64::new(1);

struct Sandbox {
    root: PathBuf,
}

impl Sandbox {
    fn new(name: &str) -> Sandbox {
        let index = NEXT_SANDBOX.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("qa5-cli-{name}-{}-{index}", std::process::id()));
        let data = root.join("data");
        fs::create_dir_all(&data).expect("沙箱数据目录应当能创建");
        Sandbox { root }
    }

    fn data(&self) -> PathBuf {
        self.root.join("data")
    }

    fn path(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }
}

fn args(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_string()).collect()
}

fn run(sandbox: &Sandbox, items: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_zhulong"))
        .args(args(items))
        .env("ZHULONG_DATA_DIR", sandbox.data())
        .output()
        .expect("命令行应当能启动")
}

fn ok(sandbox: &Sandbox, items: &[&str]) -> String {
    let output = run(sandbox, items);
    assert!(
        output.status.success(),
        "命令应当成功：{items:?}，stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("输出应当是 UTF-8")
}

fn err(sandbox: &Sandbox, items: &[&str]) -> String {
    let output = run(sandbox, items);
    assert!(!output.status.success(), "命令应当失败：{items:?}");
    String::from_utf8(output.stderr).expect("错误输出应当是 UTF-8")
}

fn has_chinese(text: &str) -> bool {
    text.chars().any(|ch| ('\u{4e00}'..='\u{9fff}').contains(&ch))
}

fn no_bare_enum(text: &str) {
    for token in [
        "TaskState", "InvalidTransition", "DenyReason", "KernelError", "TaskError", "Mode::",
        "Goal::", "ApprovalOutcome", "Capability",
    ] {
        assert!(!text.contains(token), "用户可见文案出现裸枚举名 {token}：{text}");
    }
}

fn step_file(sandbox: &Sandbox) -> String {
    let path = sandbox.path("qa5-steps.json");
    fs::write(
        &path,
        r#"[{"seq":11,"actions":[{"kind":"look"}]},{"seq":12,"actions":[{"kind":"wait","ms":0}]}]"#,
    )
    .unwrap();
    path.to_string_lossy().to_string()
}

#[test]
fn c5_六子命令全流程且终态取消明确报错() {
    let sandbox = Sandbox::new("flow");
    let created = ok(&sandbox, &["task", "create", "QA5全流程", "--mode", "headless"]);
    assert!(created.contains("T-1"), "{created}");
    assert!(created.contains("QA5全流程"), "{created}");
    assert!(has_chinese(&created));

    let list = ok(&sandbox, &["task", "list"]);
    assert!(list.contains("T-1") && list.contains("QA5全流程") && list.contains("Headless"));
    assert!(list.contains("任务列表"), "{list}");

    for id in ["T-1", "1"] {
        let show = ok(&sandbox, &["task", "show", id]);
        assert!(show.contains("任务 T-1"), "{show}");
        assert!(show.contains("运行模式：Headless"), "{show}");
        assert!(show.contains("当前状态"), "{show}");
        no_bare_enum(&show);
    }

    let steps = step_file(&sandbox);
    let ran = ok(&sandbox, &["task", "run", "T-1", "--step-file", &steps]);
    assert!(ran.contains("执行了 2 步"), "{ran}");
    assert!(has_chinese(&ran));

    let out = sandbox.path("qa5-export");
    let exported = ok(
        &sandbox,
        &["task", "export", "T-1", "--out", &out.to_string_lossy()],
    );
    assert!(exported.contains("已导出"), "{exported}");
    let manifest: Value = zl_json::parse(&fs::read_to_string(out.join("manifest.json")).unwrap())
        .expect("manifest 应当是合法 JSON");
    for key in [
        "export_version",
        "kernel_start_id",
        "task_id",
        "state",
        "task",
        "created_at_mono_ns",
        "events",
        "usage",
    ] {
        assert!(manifest.get(key).is_some(), "manifest 缺少字段 {key}");
    }
    assert_eq!(manifest.get("export_version").and_then(Value::as_i64), Some(1));
    assert_eq!(manifest.get("task_id").and_then(Value::as_i64), Some(1));
    assert!(out.join("artifacts").is_dir(), "E07 产物目录应当存在");

    let cancelled = ok(&sandbox, &["task", "cancel", "T-1"]);
    assert!(cancelled.contains("已取消"), "{cancelled}");
    let again = err(&sandbox, &["task", "cancel", "T-1"]);
    assert!(again.contains("T-1"), "错误必须带任务编号：{again}");
    assert!(again.contains("终态"), "错误必须说明是终态：{again}");
    assert!(has_chinese(&again));
    no_bare_enum(&again);
}

#[test]
fn c5_三模式与程序主体创建均输出中文() {
    let sandbox = Sandbox::new("modes");
    for (index, (name, mode)) in [
        ("QA5图形任务", "gui"),
        ("QA5无头任务", "headless"),
        ("QA5语义任务", "semantic"),
    ]
    .into_iter()
    .enumerate()
    {
        let text = ok(
            &sandbox,
            &[
                "task",
                "create",
                name,
                "--mode",
                mode,
                "--goal",
                "script",
                "--principal",
                "2",
            ],
        );
        assert!(text.contains(&format!("T-{}", index + 1)), "{text}");
        assert!(has_chinese(&text));
        no_bare_enum(&text);
    }
    let list = ok(&sandbox, &["task", "list"]);
    for mode in ["GUI", "Headless", "Semantic"] {
        assert!(list.contains(mode), "{list}");
    }
    assert!(list.contains("主体 2"), "{list}");
}

#[test]
fn c5_错误路径带定位信息且无裸枚举名() {
    let sandbox = Sandbox::new("errors");
    let unknown = err(&sandbox, &["task", "未知子命令"]);
    assert!(unknown.contains("未知的任务子命令"), "{unknown}");
    assert!(has_chinese(&unknown));
    no_bare_enum(&unknown);

    let bad_mode = err(&sandbox, &["task", "create", "QA5坏模式", "--mode", "weird"]);
    assert!(bad_mode.contains("不支持的运行模式"), "{bad_mode}");
    no_bare_enum(&bad_mode);

    let missing = err(&sandbox, &["task", "show", "T-999"]);
    assert!(missing.contains("T-999"), "{missing}");
    assert!(missing.contains("没有找到"), "{missing}");
    no_bare_enum(&missing);

    let bad_id = err(&sandbox, &["task", "cancel", "abc"]);
    assert!(bad_id.contains("abc"), "{bad_id}");
    no_bare_enum(&bad_id);

    let help = ok(&sandbox, &["task", "--help"]);
    for subcommand in ["create", "list", "show", "cancel", "export", "run"] {
        assert!(help.contains(subcommand), "{help}");
    }
}
