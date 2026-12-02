//! E16 验收：T-02 四条老命令逐字节兼容 + 六个 task 子命令（C-4 / C-5）。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_SANDBOX: AtomicU64 = AtomicU64::new(1);

/// 每条测试独立的数据目录，避免并行跑时互相污染。
struct Sandbox {
    root: PathBuf,
}

impl Sandbox {
    fn new(name: &str) -> Sandbox {
        let index = NEXT_SANDBOX.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("zhulong-m5-{name}-{}-{index}", std::process::id()));
        fs::create_dir_all(&root).expect("测试目录应当能创建");
        Sandbox { root }
    }

    fn data(&self) -> PathBuf {
        let path = self.root.join("data");
        fs::create_dir_all(&path).expect("数据目录应当能创建");
        path
    }

    fn path(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }
}

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples").join(name)
}

fn font() -> String {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../zl-text/tests/fixtures/tiny.ttf")
        .to_string_lossy()
        .to_string()
}

fn run(args: &[String], sandbox: &Sandbox) -> Output {
    Command::new(env!("CARGO_BIN_EXE_zhulong"))
        .args(args)
        .env("ZHULONG_DATA_DIR", sandbox.data())
        .output()
        .expect("命令行应当能启动")
}

fn strings(args: &[&str]) -> Vec<String> {
    args.iter().map(|item| (*item).to_string()).collect()
}

fn ok(output: &Output) -> String {
    assert!(
        output.status.success(),
        "命令失败：退出码 {:?}，stderr={}",
        output.status.code(),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout.clone()).expect("输出应当是 UTF-8")
}

// ── C-4：四条老命令 ────────────────────────────────────────────────────

#[test]
fn render命令两次输出PNG逐字节一致() {
    let sandbox = Sandbox::new("render-png");
    let first = sandbox.path("first.png");
    let second = sandbox.path("second.png");
    for out in [&first, &second] {
        let args = strings(&[
            "render",
            fixture("hello.html").to_str().unwrap(),
            "--width",
            "1280",
            "--height",
            "800",
            "--font",
            &font(),
            "--out",
            out.to_str().unwrap(),
        ]);
        ok(&run(&args, &sandbox));
    }
    assert_eq!(fs::read(&first).unwrap(), fs::read(&second).unwrap());
}

#[test]
fn dom命令两次输出文本逐字节一致() {
    let sandbox = Sandbox::new("dom");
    let args = strings(&["dom", fixture("hello.html").to_str().unwrap()]);
    let first = ok(&run(&args, &sandbox));
    let second = ok(&run(&args, &sandbox));
    assert_eq!(first, second);
    assert!(first.contains("html"), "{first}");
}

#[test]
fn layout命令两次输出文本逐字节一致() {
    let sandbox = Sandbox::new("layout");
    let args = strings(&[
        "layout",
        fixture("hello.html").to_str().unwrap(),
        "--width",
        "1280",
        "--font",
        &font(),
    ]);
    let first = ok(&run(&args, &sandbox));
    let second = ok(&run(&args, &sandbox));
    assert_eq!(first, second);
}

#[test]
fn open无头模式两次PNG逐字节一致() {
    let sandbox = Sandbox::new("open-headless");
    let first = sandbox.path("open-first.png");
    let second = sandbox.path("open-second.png");
    for out in [&first, &second] {
        let args = strings(&[
            "open",
            fixture("hello.html").to_str().unwrap(),
            "--headless",
            "--width",
            "1280",
            "--height",
            "800",
            "--font",
            &font(),
            "--out",
            out.to_str().unwrap(),
        ]);
        ok(&run(&args, &sandbox));
    }
    assert_eq!(fs::read(&first).unwrap(), fs::read(&second).unwrap());
}

#[test]
fn 四条老命令退出码为零且stderr为空() {
    let sandbox = Sandbox::new("old-exit");
    let page = fixture("hello.html").to_str().unwrap().to_string();
    let png = sandbox.path("old.png").to_string_lossy().to_string();
    let cases = [
        strings(&["render", &page, "--font", &font(), "--out", &png]),
        strings(&["dom", &page]),
        strings(&["layout", &page, "--font", &font()]),
        strings(&["open", &page, "--headless", "--font", &font(), "--out", &png]),
    ];
    for args in cases {
        let output = run(&args, &sandbox);
        assert!(output.status.success(), "命令失败：{args:?}");
        assert!(output.stderr.is_empty(), "stderr 不为空：{}", String::from_utf8_lossy(&output.stderr));
    }
}

#[test]
fn open无头提示为简体中文() {
    let sandbox = Sandbox::new("open-notice");
    let out = sandbox.path("notice.png");
    let args = strings(&[
        "open",
        fixture("hello.html").to_str().unwrap(),
        "--headless",
        "--font",
        &font(),
        "--out",
        out.to_str().unwrap(),
    ]);
    let text = ok(&run(&args, &sandbox));
    assert!(text.contains("离屏") || text.contains("渲染"), "{text}");
}

// ── C-5：六个 task 子命令 ──────────────────────────────────────────────

fn create(sandbox: &Sandbox, name: &str, mode: &str) {
    let args = strings(&["task", "create", name, "--mode", mode]);
    ok(&run(&args, sandbox));
}

#[test]
fn task创建与列表输出含编号和中文() {
    let sandbox = Sandbox::new("task-create");
    create(&sandbox, "示例任务", "headless");
    let list = ok(&run(&strings(&["task", "list"]), &sandbox));
    assert!(list.contains("T-1"), "{list}");
    assert!(list.contains("示例任务"), "{list}");
    assert!(list.contains("运行中") || list.contains("排队中"), "{list}");
    let show = ok(&run(&strings(&["task", "show", "T-1"]), &sandbox));
    assert!(show.contains("任务 T-1"), "{show}");
    assert!(show.contains("运行模式"), "{show}");
}

#[test]
fn task列表空态为简体中文() {
    let sandbox = Sandbox::new("task-empty");
    let text = ok(&run(&strings(&["task", "list"]), &sandbox));
    assert_eq!(text.trim(), "当前没有任务。");
}

#[test]
fn task取消活动任务成功() {
    let sandbox = Sandbox::new("task-cancel");
    create(&sandbox, "可取消", "gui");
    let text = ok(&run(&strings(&["task", "cancel", "T-1"]), &sandbox));
    assert!(text.contains("已取消"), "{text}");
    let show = ok(&run(&strings(&["task", "show", "T-1"]), &sandbox));
    assert!(show.contains("已取消"), "{show}");
}

#[test]
fn task取消终态任务返回明确错误() {
    let sandbox = Sandbox::new("task-terminal");
    create(&sandbox, "终态", "gui");
    ok(&run(&strings(&["task", "cancel", "T-1"]), &sandbox));
    let output = run(&strings(&["task", "cancel", "T-1"]), &sandbox);
    assert!(!output.status.success());
    let text = String::from_utf8_lossy(&output.stderr);
    assert!(text.contains("T-1"), "{text}");
    assert!(text.contains("终态"), "{text}");
    assert!(!text.contains("TaskState"), "{text}");
}

#[test]
fn task导出产物结构与E07一致() {
    let sandbox = Sandbox::new("task-export");
    create(&sandbox, "可导出", "headless");
    let out = sandbox.path("exported");
    let args = strings(&["task", "export", "T-1", "--out", out.to_str().unwrap()]);
    let text = ok(&run(&args, &sandbox));
    assert!(text.contains("T-1"), "{text}");
    let manifest = fs::read_to_string(out.join("manifest.json")).expect("应当有 manifest.json");
    assert!(manifest.contains("\"export_version\":1"), "{manifest}");
    assert!(manifest.contains("\"events\""), "{manifest}");
    assert!(manifest.contains("\"artifacts\""), "{manifest}");
}

#[test]
fn task执行一步并输出中文() {
    let sandbox = Sandbox::new("task-run");
    create(&sandbox, "可执行", "headless");
    let steps = sandbox.path("steps.json");
    fs::write(&steps, r#"[{"seq":1,"actions":[{"kind":"look"}]}]"#).unwrap();
    let args = strings(&["task", "run", "T-1", "--step-file", steps.to_str().unwrap()]);
    let text = ok(&run(&args, &sandbox));
    assert!(text.contains("执行了 1 步"), "{text}");
    assert!(text.contains("运行中"), "{text}");
}

#[test]
fn task未知子命令输出中文() {
    let sandbox = Sandbox::new("task-unknown");
    let output = run(&strings(&["task", "不存在"]), &sandbox);
    assert!(!output.status.success());
    let text = String::from_utf8_lossy(&output.stderr);
    assert!(text.contains("未知的任务子命令"), "{text}");
}

#[test]
fn task不存在的任务编号给出可定位错误() {
    let sandbox = Sandbox::new("task-missing");
    let output = run(&strings(&["task", "show", "T-99"]), &sandbox);
    assert!(!output.status.success());
    let text = String::from_utf8_lossy(&output.stderr);
    assert!(text.contains("T-99"), "{text}");
    assert!(text.contains("没有找到"), "{text}");
}

#[test]
fn task帮助为简体中文() {
    let sandbox = Sandbox::new("task-help");
    let text = ok(&run(&strings(&["task", "--help"]), &sandbox));
    assert!(text.contains("create"), "{text}");
    assert!(text.contains("export"), "{text}");
    assert!(text.contains("run"), "{text}");
}

#[test]
fn 六条task子命令均可解析() {
    let sandbox = Sandbox::new("task-six");
    create(&sandbox, "六条", "semantic");
    for args in [
        strings(&["task", "list"]),
        strings(&["task", "show", "T-1"]),
        strings(&["task", "run", "T-1"]),
        strings(&["task", "export", "T-1", "--out", sandbox.path("six-export").to_str().unwrap()]),
        strings(&["task", "cancel", "T-1"]),
    ] {
        ok(&run(&args, &sandbox));
    }
    assert!(sandbox.path("six-export").join("manifest.json").is_file());
}

#[test]
fn taskcenter无桌面也能退出零() {
    let sandbox = Sandbox::new("taskcenter");
    let out = sandbox.path("taskcenter.png");
    let args = strings(&[
        "taskcenter",
        "--font",
        &font(),
        "--out",
        out.to_str().unwrap(),
    ]);
    let output = run(&args, &sandbox);
    let text = ok(&output);
    assert!(text.contains("离屏") || text.contains("窗口"), "{text}");
}

/// 自造向量：导出第二条任务时，清单身份必须是用户可见的 T-2，而不是临时内核的 T-1。
#[test]
fn 导出第二条任务时清单编号与CLI编号一致() {
    let sandbox = Sandbox::new("export-cli-id");
    create(&sandbox, "甲号导出向量", "gui");
    create(&sandbox, "乙号导出向量", "headless");
    let out = sandbox.path("exports/T-2-1");
    let args = strings(&["task", "export", "T-2", "--out", out.to_str().unwrap()]);
    let text = ok(&run(&args, &sandbox));
    assert!(text.contains("T-2"), "{text}");
    assert!(out.to_string_lossy().contains("T-2"));

    let raw = fs::read_to_string(out.join("manifest.json")).expect("应当写出 manifest.json");
    let manifest = zl_json::parse(&raw).expect("manifest 应当是合法 JSON");
    assert_eq!(manifest.get("task_id").and_then(zl_json::Value::as_i64), Some(2), "{raw}");
    let task = manifest.get("task").expect("清单应当含 task 对象");
    assert_eq!(task.get("id").and_then(zl_json::Value::as_i64), Some(2), "{raw}");
    // 覆写必须就地改值，不能靠 append 制造重复键。
    assert_eq!(
        manifest.as_object().unwrap().iter().filter(|(key, _)| key == "task_id").count(),
        1
    );
    assert_eq!(task.as_object().unwrap().iter().filter(|(key, _)| key == "id").count(), 1);
}

/// 自造向量：命令行主体的身份要穿过导出重建，不能落回人主体。
#[test]
fn 程序主体任务导出清单保留主体身份() {
    let sandbox = Sandbox::new("export-principal");
    let args = strings(&[
        "task", "create", "程序导出向量", "--principal", "2", "--mode", "headless",
    ]);
    ok(&run(&args, &sandbox));
    let out = sandbox.path("export-principal-out");
    let export = strings(&["task", "export", "T-1", "--out", out.to_str().unwrap()]);
    ok(&run(&export, &sandbox));
    let raw = fs::read_to_string(out.join("manifest.json")).unwrap();
    let manifest = zl_json::parse(&raw).unwrap();
    let task = manifest.get("task").unwrap();
    let principal_id = task
        .get("principal")
        .and_then(|principal| principal.get("id"))
        .and_then(zl_json::Value::as_i64)
        .expect("清单应当含主体编号");
    assert_ne!(principal_id, 0, "程序任务不能导出成人主体：{raw}");

    let store = fs::read_to_string(sandbox.data().join("m5-tasks.json")).unwrap();
    let records = zl_json::parse(&store).unwrap();
    let first = records.as_array().unwrap().first().unwrap();
    assert_eq!(first.get("principal").and_then(zl_json::Value::as_i64), Some(2));
}

/// 自造向量：执行程序任务后，持久化记录里的主体编号不得被改写。
#[test]
fn 程序主体任务执行后记录主体不变() {
    let sandbox = Sandbox::new("run-principal");
    let create_args = strings(&[
        "task", "create", "程序执行向量", "--principal", "2", "--mode", "headless",
    ]);
    let text = ok(&run(&create_args, &sandbox));
    assert!(text.contains("T-1"), "{text}");
    let steps = sandbox.path("steps.json");
    fs::write(&steps, r#"[{"seq":1,"actions":[{"kind":"look"}]}]"#).unwrap();
    let run_args = strings(&["task", "run", "T-1", "--step-file", steps.to_str().unwrap()]);
    let output = ok(&run(&run_args, &sandbox));
    assert!(output.contains("执行了 1 步"), "{output}");

    let store = fs::read_to_string(sandbox.data().join("m5-tasks.json")).unwrap();
    let records = zl_json::parse(&store).unwrap();
    let first = records.as_array().unwrap().first().unwrap();
    assert_eq!(first.get("principal").and_then(zl_json::Value::as_i64), Some(2), "{store}");
    assert!(first.get("state").and_then(zl_json::Value::as_str) == Some("运行中"), "{store}");
}

/// 自造向量：连续创建两条不同名任务，验证持久化编号单调且与内核 task_id 解耦。
#[test]
fn 连续创建任务时持久化编号单调递增() {
    let sandbox = Sandbox::new("task-id-monotonic");
    let first_args = strings(&[
        "task", "create", "甲号向量任务", "--mode", "gui", "--goal", "script", "--principal", "2",
    ]);
    let second_args = strings(&[
        "task", "create", "乙号向量任务", "--mode", "headless", "--goal", "script", "--principal", "2",
    ]);
    let first_text = ok(&run(&first_args, &sandbox));
    let second_text = ok(&run(&second_args, &sandbox));
    assert!(first_text.contains("任务 T-1"), "{first_text}");
    assert!(second_text.contains("任务 T-2"), "{second_text}");

    let store = sandbox.data().join("m5-tasks.json");
    let raw = fs::read_to_string(&store).expect("应当写出任务记录");
    let value = zl_json::parse(&raw).expect("任务记录应当是合法 JSON");
    let records = value.as_array().expect("任务记录顶层应当是数组");
    let ids: Vec<i64> = records
        .iter()
        .map(|record| record.get("id").and_then(zl_json::Value::as_i64).expect("每条记录都要有编号"))
        .collect();
    assert_eq!(ids, vec![1, 2], "连续创建的持久化编号必须单调且互不重复：{raw}");

    let list = ok(&run(&strings(&["task", "list"]), &sandbox));
    assert!(list.contains("T-1"), "{list}");
    assert!(list.contains("T-2"), "{list}");
    assert!(list.contains("甲号向量任务"), "{list}");
    assert!(list.contains("乙号向量任务"), "{list}");

    let show = ok(&run(&strings(&["task", "show", "T-2"]), &sandbox));
    assert!(show.contains("乙号向量任务"), "{show}");
    assert!(!show.contains("甲号向量任务"), "{show}");

    let cancelled = ok(&run(&strings(&["task", "cancel", "T-2"]), &sandbox));
    assert!(cancelled.contains("T-2"), "{cancelled}");
    let first_after = ok(&run(&strings(&["task", "show", "T-1"]), &sandbox));
    let second_after = ok(&run(&strings(&["task", "show", "T-2"]), &sandbox));
    assert!(!first_after.contains("已取消"), "取消 T-2 不得改动 T-1：{first_after}");
    assert!(second_after.contains("已取消"), "T-2 应当被取消：{second_after}");
}
