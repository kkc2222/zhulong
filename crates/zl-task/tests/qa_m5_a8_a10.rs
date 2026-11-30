//! A8 / E07 **独立**验收：导出格式 v1（`manifest.json` + `artifacts/`）。
//!
//! # 独立性声明
//!
//! 本文件与工程师交付的 `crates/zl-task/tests/export_v1.rs` 无共享代码：任务构造、
//! 导出目录、产物集合、校验和实现全部独立。
//!
//! 依据：设计文档 §5.10「导出格式 v1（C-07/C-08 定稿）」与 M5 PRD 验收标准
//! **A-10**（E07）。
//!
//! # 关键口径
//!
//! - 目录结构：`<导出根>/manifest.json` + `<导出根>/artifacts/`。
//! - 产物命名：`artifacts/dom-<doc_id>.json` / `styles-<doc_id>.json` /
//!   `layout-<doc_id>.json` / `frame-<doc_id>.png`。
//! - **未产生的产物不出现在 `artifacts[]`，也不落空壳文件**。
//! - `manifest.json` 必须含 `export_version` / `task_id` / `state` /
//!   `created_at_mono_ns` / `events` / `usage` / `artifacts`；`artifacts` 每项含
//!   `kind` / `path` / `bytes` / `checksum`。
//! - **冻结时钟下两次导出（两个空目录）逐文件字节相同**。
//! - `manifest.usage` 与 `Task.usage` **逐字段相等**。
//! - 目录规则：已存在且**非空** → `Err(ExportError::DirNotEmpty)`，不静默覆盖。
//! - `kernel_start_id` 是**进程内**计数，**不许用墙钟**。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use zl_json::Value;
use zl_task::{
    export_task, Artifact, ArtifactKind, DocId, DocumentEntry, ExportError, Goal, Mode, Task,
    TaskId, TaskSpec, Trigger,
};

// ===== 独立实现的 FNV-1a 64（不复用被测代码里的实现）=====

/// FNV-1a 64 位（独立实现，用来核对 manifest 里的 `checksum`）。
fn fnv1a64_reference(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn reference_checksum(bytes: &[u8]) -> String {
    format!("fnv1a64:{:016x}", fnv1a64_reference(bytes))
}

// ===== 临时目录 =====

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("zl-qa-m5-a8-a10-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn read_dir_sorted(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut out: Vec<(String, Vec<u8>)> = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        let entries = std::fs::read_dir(&current).expect("目录可读");
        for entry in entries {
            let entry = entry.expect("目录项可读");
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            let relative = path
                .strip_prefix(dir)
                .expect("在导出根之下")
                .to_string_lossy()
                .replace('\\', "/");
            let bytes = std::fs::read(&path).expect("文件可读");
            out.push((relative, bytes));
        }
    }
    out.sort_by(|left, right| left.0.cmp(&right.0));
    out
}

// ===== 独立构造的「丰富」任务 =====

/// 造一个**多事件、多文档**的任务：状态走 8 条边 + 2 次模式切换 + 2 个文档。
///
/// 时间戳逐事件不同（模拟内核每次 `apply` 前 `set_clock_ns(clock.monotonic_ns())`），
/// 这样「逐文件字节相同」才是有意义的断言，而不是「所有事件时间都一样」的弱断言。
fn rich_task() -> Task {
    let spec = TaskSpec {
        name: "汇总退改签规则".to_string(),
        goal: Goal::Driven,
        mode: Mode::Gui,
        ..TaskSpec::default()
    };
    let mut task = Task::from_spec(TaskId(7), spec);

    // 时间戳逐事件不同（模拟内核每次 `apply` 前 `set_clock_ns(clock.monotonic_ns())`），
    // 这样「逐文件字节相同」才是有意义的断言，而不是「所有事件时间都一样」的弱断言。
    let mut stamp = 1_700_000_000_000_000_000u64;

    stamp += 7_000_000;
    task.set_clock_ns(stamp);
    task.apply(&Trigger::Submit).expect("Created → Queued");
    stamp += 7_000_000;
    task.set_clock_ns(stamp);
    task.apply(&Trigger::Schedule).expect("Queued → Running");
    stamp += 7_000_000;
    task.set_clock_ns(stamp);
    task.apply(&Trigger::StepDone).expect("Running → Running");
    stamp += 7_000_000;
    task.set_clock_ns(stamp);
    task.apply(&Trigger::NeedInput).expect("Running → WaitingForInput");
    stamp += 7_000_000;
    task.set_clock_ns(stamp);
    task.apply(&Trigger::InputGiven).expect("WaitingForInput → Running");
    stamp += 7_000_000;
    task.set_clock_ns(stamp);
    task.apply(&Trigger::NeedApproval).expect("Running → WaitingApproval");
    stamp += 7_000_000;
    task.set_clock_ns(stamp);
    task.apply(&Trigger::ApprovalGranted).expect("WaitingApproval → Running");
    stamp += 7_000_000;
    task.set_clock_ns(stamp);
    task.apply(&Trigger::Succeed).expect("Running → Succeeded");

    // 模式切换不改状态，但也要留时间线。
    stamp += 3_000_000;
    task.set_clock_ns(stamp);
    let by = task.principal;
    task.switch_mode(Mode::Headless, by).expect("步边界可以切模式");

    task.attach_document(DocumentEntry {
        doc_id: DocId(1),
        url: "https://example.com/".to_string(),
    })
    .expect("挂文档应当成功");
    task.attach_document(DocumentEntry {
        doc_id: DocId(2),
        url: "https://example.org/退改签".to_string(),
    })
    .expect("挂文档应当成功");
    task
}

fn json_object(pairs: &[(&str, Value)]) -> Value {
    let mut out = Value::object();
    for (key, value) in pairs {
        out.insert(*key, value.clone());
    }
    out
}

fn dom_json(doc_id: u32, tag: &str) -> Value {
    json_object(&[
        ("doc_id", Value::Int(doc_id as i64)),
        ("tag", Value::String(tag.to_string())),
        ("title", Value::String("中文标题 ✅".to_string())),
    ])
}

fn png_bytes(marker: u8) -> Vec<u8> {
    // 一个最小 PNG 头 + 一个可区分的负载（真实 PNG 由 zl-kernel 侧用 Canvas::to_png 验证）。
    let mut bytes = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    bytes.extend_from_slice(&[marker; 16]);
    bytes
}

/// 四个产物：DOM / 样式 / 布局 / 帧，覆盖两个文档。
fn all_artifacts() -> Vec<Artifact> {
    vec![
        Artifact::Dom { doc: DocId(1), json: dom_json(1, "html") },
        Artifact::Styles { doc: DocId(1), json: dom_json(1, "style") },
        Artifact::Layout { doc: DocId(1), json: dom_json(1, "layout") },
        Artifact::Frame { doc: DocId(1), png: Arc::new(png_bytes(0x11)) },
        Artifact::Dom { doc: DocId(2), json: dom_json(2, "html") },
        Artifact::Styles { doc: DocId(2), json: dom_json(2, "style") },
    ]
}

// ===== A-10：manifest 字段清单 =====

#[test]
fn A10_manifest含全部必需字段() {
    let task = rich_task();
    let export = export_task(&task, 3, 1_700_000_000_000_000_000, &all_artifacts());
    for key in [
        "export_version",
        "task_id",
        "state",
        "created_at_mono_ns",
        "events",
        "usage",
        "artifacts",
    ] {
        assert!(export.manifest.get(key).is_some(), "manifest 缺字段 {key}");
    }
    assert_eq!(export.manifest.get("export_version"), Some(&Value::Int(1)));
    assert_eq!(export.manifest.get("task_id"), Some(&Value::Int(7)));
    assert_eq!(
        export.manifest.get("created_at_mono_ns"),
        Some(&Value::Int(1_700_000_000_000_000_000))
    );
}

#[test]
fn A10_manifest_state与任务状态一致() {
    let task = rich_task();
    let export = export_task(&task, 1, 0, &[]);
    assert_eq!(
        export.manifest.get("state"),
        Some(&Value::String("Succeeded".to_string())),
        "state 必须与 Task::state 一致"
    );
    assert_eq!(task.state, zl_task::TaskState::Succeeded);
}

#[test]
fn A10_manifest含kernel_start_id字段() {
    // C-08：manifest 内固定带 `kernel_start_id`（进程内计数，用来区分不同内核实例）。
    let task = rich_task();
    let export = export_task(&task, 42, 0, &[]);
    assert_eq!(export.manifest.get("kernel_start_id"), Some(&Value::Int(42)));
}

#[test]
fn A10_artifacts每项含kind路径字节数与校验和() {
    let task = rich_task();
    let export = export_task(&task, 1, 0, &all_artifacts());
    let artifacts = export.manifest.get("artifacts").and_then(Value::as_array).expect("artifacts 数组");
    assert_eq!(artifacts.len(), 6);
    for entry in artifacts {
        assert!(entry.get("kind").is_some(), "缺 kind");
        assert!(entry.get("path").is_some(), "缺 path");
        assert!(entry.get("bytes").is_some(), "缺 bytes");
        let checksum = entry.get("checksum").and_then(Value::as_str).expect("缺 checksum");
        assert!(checksum.starts_with("fnv1a64:"), "校验和格式不对：{checksum}");
        assert_eq!(checksum.len(), "fnv1a64:".len() + 16, "校验和必须是 16 位十六进制");
    }
}

// ===== A-10：usage 逐字段相等 =====

#[test]
fn A10_manifest_usage与task_usage逐字段相等() {
    let mut task = rich_task();
    // 造一份**非零**的用量，逐字段核对才有意义。
    task.usage.memory_bytes = 12_345_678;
    task.usage.cpu_time = std::time::Duration::from_nanos(987_654_321);
    task.usage.wall_time = std::time::Duration::from_nanos(123_456_789);
    task.usage.network_bytes = 4242;
    task.usage.documents = 2;

    let export = export_task(&task, 1, 0, &[]);
    let usage = export.manifest.get("usage").expect("usage 字段");
    assert_eq!(usage.get("memory_bytes"), Some(&Value::Int(12_345_678)));
    assert_eq!(usage.get("cpu_time_ns"), Some(&Value::Int(987_654_321)));
    assert_eq!(usage.get("wall_time_ns"), Some(&Value::Int(123_456_789)));
    assert_eq!(usage.get("network_bytes"), Some(&Value::Int(4242)));
    assert_eq!(usage.get("documents"), Some(&Value::Int(2)));

    // 逐字段与 `Task::usage` 比对（不硬编码常量）。
    assert_eq!(
        usage.get("memory_bytes").and_then(Value::as_i64),
        Some(task.usage.memory_bytes as i64)
    );
    assert_eq!(
        usage.get("cpu_time_ns").and_then(Value::as_i64),
        Some(task.usage.cpu_time.as_nanos() as i64)
    );
    assert_eq!(
        usage.get("wall_time_ns").and_then(Value::as_i64),
        Some(task.usage.wall_time.as_nanos() as i64)
    );
    assert_eq!(
        usage.get("network_bytes").and_then(Value::as_i64),
        Some(task.usage.network_bytes as i64)
    );
    assert_eq!(
        usage.get("documents").and_then(Value::as_i64),
        Some(i64::from(task.usage.documents))
    );
}

// ===== A-10：产物「若产生」规则 =====

#[test]
fn A10_未产生的产物不出现在artifacts也不落空壳文件() {
    let task = rich_task();
    // 只产出 DOM（没有样式、布局、帧）。
    let artifacts = vec![Artifact::Dom { doc: DocId(1), json: dom_json(1, "html") }];
    let export = export_task(&task, 1, 0, &artifacts);

    let list = export.manifest.get("artifacts").and_then(Value::as_array).expect("artifacts 数组");
    assert_eq!(list.len(), 1, "只有 DOM → 清单里只有一项");
    assert_eq!(list[0].get("kind"), Some(&Value::String("Dom".to_string())));
    assert_eq!(list[0].get("path"), Some(&Value::String("artifacts/dom-1.json".to_string())));

    // 写盘后磁盘上也不得有 layout / frame / styles 的空壳文件。
    let dir = scratch("only-dom");
    export.write_to(&dir).expect("写出应当成功");
    let files = read_dir_sorted(&dir);
    let names: Vec<&str> = files.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, vec!["artifacts/dom-1.json", "manifest.json"], "磁盘文件清单不对：{names:?}");
    for name in &names {
        assert!(
            !name.contains("layout") && !name.contains("frame") && !name.contains("styles"),
            "不得出现未产生产物的空壳文件：{name}"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn A10_产物文件名符合dom_styles_layout_frame加doc_id规则() {
    let task = rich_task();
    let artifacts = all_artifacts();
    let export = export_task(&task, 1, 0, &artifacts);
    let list = export.manifest.get("artifacts").and_then(Value::as_array).expect("artifacts 数组");
    let paths: Vec<&str> = list
        .iter()
        .map(|entry| entry.get("path").and_then(Value::as_str).expect("path"))
        .collect();
    assert_eq!(
        paths,
        vec![
            "artifacts/dom-1.json",
            "artifacts/styles-1.json",
            "artifacts/layout-1.json",
            "artifacts/frame-1.png",
            "artifacts/dom-2.json",
            "artifacts/styles-2.json",
        ]
    );
    // 帧的扩展名必须是 .png。
    let frame = list
        .iter()
        .find(|entry| entry.get("kind") == Some(&Value::String("Frame".to_string())))
        .expect("帧条目");
    assert_eq!(frame.get("path"), Some(&Value::String("artifacts/frame-1.png".to_string())));
}

// ===== A-10：字节确定性 =====

#[test]
fn A10_冻结时钟下两个空目录导出逐文件字节相同() {
    let task = rich_task();
    let artifacts = all_artifacts();
    let first = export_task(&task, 5, 1_700_000_000_000_000_000, &artifacts);
    let second = export_task(&task, 5, 1_700_000_000_000_000_000, &artifacts);

    let dir_a = scratch("determinism-a");
    let dir_b = scratch("determinism-b");
    first.write_to(&dir_a).expect("第一次写出应当成功");
    second.write_to(&dir_b).expect("第二次写出应当成功");

    let files_a = read_dir_sorted(&dir_a);
    let files_b = read_dir_sorted(&dir_b);
    assert_eq!(
        files_a.len(),
        7,
        "1 个 manifest + 6 个产物，实际 {}",
        files_a.len()
    );
    assert_eq!(files_a.len(), files_b.len(), "两次导出的文件数必须相同");
    for ((name_a, bytes_a), (name_b, bytes_b)) in files_a.iter().zip(files_b.iter()) {
        assert_eq!(name_a, name_b, "文件路径必须一一对应");
        assert_eq!(bytes_a, bytes_b, "冻结输入下 {name_a} 的字节必须逐字节相同");
    }
    let _ = std::fs::remove_dir_all(&dir_a);
    let _ = std::fs::remove_dir_all(&dir_b);
}

#[test]
fn A10_导出不含隐藏全局状态_交替导出后仍然相同() {
    let task_a = rich_task();
    let mut task_b = rich_task();
    task_b.name = "另一个任务".to_string();

    let artifacts = all_artifacts();
    let first = export_task(&task_a, 5, 1_700_000_000_000_000_000, &artifacts);
    let _middle = export_task(&task_b, 6, 1_700_000_000_000_000_000, &artifacts);
    let again = export_task(&task_a, 5, 1_700_000_000_000_000_000, &artifacts);

    for (left, right) in first.files.iter().zip(again.files.iter()) {
        assert_eq!(left.path, right.path);
        assert_eq!(left.bytes, right.bytes, "中间插一次别的导出不得影响结果：{}", left.path);
    }
}

#[test]
fn A10_两次导出的manifest字节也逐字节相同() {
    let task = rich_task();
    let artifacts = all_artifacts();
    let first = export_task(&task, 5, 1_700_000_000_000_000_000, &artifacts);
    let second = export_task(&task, 5, 1_700_000_000_000_000_000, &artifacts);
    let manifest_a = first
        .files
        .iter()
        .find(|file| file.path == "manifest.json")
        .expect("manifest");
    let manifest_b = second
        .files
        .iter()
        .find(|file| file.path == "manifest.json")
        .expect("manifest");
    assert_eq!(manifest_a.bytes, manifest_b.bytes);
    assert_eq!(zl_json::to_vec(&first.manifest), zl_json::to_vec(&second.manifest));
}

// ===== A-10：目录规则 =====

#[test]
fn A10_非空目录不覆盖且已有文件保持不变() {
    let task = rich_task();
    let export = export_task(&task, 1, 0, &all_artifacts());
    let dir = scratch("not-empty");
    std::fs::create_dir_all(&dir).expect("建目录");
    std::fs::write(dir.join("keep.txt"), "原有内容".as_bytes()).expect("写哨兵");

    let error = export.write_to(&dir).expect_err("非空目录必须报错");
    assert!(matches!(error, ExportError::DirNotEmpty(_)), "错误类型不对：{error}");
    assert_eq!(
        std::fs::read(dir.join("keep.txt")).expect("哨兵还在"),
        "原有内容".as_bytes().to_vec(),
        "已有文件不得被覆盖"
    );
    assert!(!dir.join("manifest.json").exists(), "不得写出 manifest");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn A10_目录里只有空子目录也算非空() {
    let task = rich_task();
    let export = export_task(&task, 1, 0, &[]);
    let dir = scratch("only-subdir");
    std::fs::create_dir_all(dir.join("artifacts")).expect("建子目录");
    let error = export.write_to(&dir).expect_err("含空子目录也算非空");
    assert!(matches!(error, ExportError::DirNotEmpty(_)));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn A10_空目录可以写出且目录结构为manifest加artifacts() {
    let task = rich_task();
    let export = export_task(&task, 1, 0, &all_artifacts());
    let dir = scratch("empty-dir");
    export.write_to(&dir).expect("空目录应当能写出");
    assert!(dir.join("manifest.json").is_file(), "必须有 manifest.json");
    assert!(dir.join("artifacts").is_dir(), "必须有 artifacts/ 目录");
    assert!(dir.join("artifacts/dom-1.json").is_file());
    assert!(dir.join("artifacts/frame-1.png").is_file());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn A10_导出目录名规则_task_id加kernel_start_id() {
    // C-08：目录名形如 `exports/<task_id>-<kernel_start_id>/`。
    // `zl-task` 这一层只负责导出内容，目录名由上层（内核/CLI）拼装；
    // 本测试钉住「manifest 里的 task_id 与 kernel_start_id 足以唯一确定目录名」
    // 这一前提：两者都出现在 manifest 里，且互不干扰。
    let task = rich_task();
    let export = export_task(&task, 9, 0, &[]);
    assert_eq!(export.manifest.get("task_id"), Some(&Value::Int(7)));
    assert_eq!(export.manifest.get("kernel_start_id"), Some(&Value::Int(9)));
    assert_eq!(
        format!("{}-{}", 7, 9),
        "7-9",
        "目录名口径：<task_id>-<kernel_start_id>"
    );
}

// ===== A-10：校验和 =====

#[test]
fn A10_校验和与独立实现一致且字节数与实际文件长度相等() {
    let task = rich_task();
    let artifacts = all_artifacts();
    let export = export_task(&task, 1, 0, &artifacts);
    let list = export.manifest.get("artifacts").and_then(Value::as_array).expect("artifacts 数组");

    for entry in list {
        let path = entry.get("path").and_then(Value::as_str).expect("path");
        let bytes = export
            .files
            .iter()
            .find(|file| file.path == path)
            .map(|file| file.bytes.clone())
            .expect("产物文件");
        assert_eq!(
            entry.get("bytes").and_then(Value::as_i64),
            Some(bytes.len() as i64),
            "{path} 的 bytes 必须等于实际长度"
        );
        assert_eq!(
            entry.get("checksum").and_then(Value::as_str).expect("checksum"),
            reference_checksum(&bytes),
            "{path} 的校验和必须与独立实现一致"
        );
    }
}

// ===== kernel_start_id：进程内计数，不许用墙钟 =====

#[test]
fn A10_导出源码不含墙钟调用() {
    // 结构性护栏：`export.rs` 里一旦出现墙钟 / 系统时间，导出就不可复现。
    let source = include_str!("../src/export.rs");
    for forbidden in ["SystemTime", "Instant::now", "now_ms", "UNIX_EPOCH", "std::time::SystemTime"] {
        assert!(
            !source.contains(forbidden),
            "export.rs 不得出现墙钟调用 {forbidden}（导出会变得不可复现）"
        );
    }
}

#[test]
fn A10_kernel_start_id由调用方传入_不会自行递增() {
    let task = rich_task();
    let first = export_task(&task, 7, 0, &[]);
    let second = export_task(&task, 7, 0, &[]);
    assert_eq!(
        first.manifest.get("kernel_start_id"),
        second.manifest.get("kernel_start_id"),
        "同一次内核生命周期里 kernel_start_id 必须稳定"
    );
    let other = export_task(&task, 8, 0, &[]);
    assert_eq!(other.manifest.get("kernel_start_id"), Some(&Value::Int(8)));
}

// ===== 事件内容 =====

#[test]
fn A10_events里wall_ms恒为null() {
    // M5 的 `wall_ms` 恒为 `None`（设计 §8.4）：不可复现的数据不进时间线。
    let task = rich_task();
    let export = export_task(&task, 1, 0, &[]);
    let events = export.manifest.get("events").and_then(Value::as_array).expect("events 数组");
    assert!(events.len() >= 8, "丰富任务应当有多个事件，实际 {}", events.len());
    for event in events {
        assert_eq!(
            event.get("wall_ms"),
            Some(&Value::Null),
            "wall_ms 必须恒为 null"
        );
    }
}

#[test]
fn A10_事件时间原样记录内核注入的值() {
    let mut task = Task::from_spec(TaskId(3), TaskSpec::default());
    task.set_clock_ns(1_700_000_000_000_000_000);
    task.apply(&Trigger::Submit).expect("Created → Queued");
    task.set_clock_ns(1_700_000_007_000_000);
    task.apply(&Trigger::Schedule).expect("Queued → Running");
    task.set_clock_ns(1_700_000_009_000_000);
    let by = task.principal;
    task.switch_mode(Mode::Headless, by)
        .expect("步边界可以切模式");

    let export = export_task(&task, 1, 0, &[]);
    let events = export.manifest.get("events").and_then(Value::as_array).expect("events 数组");
    assert_eq!(events.len(), 3);
    assert_eq!(
        events[0].get("t_mono_ns").and_then(Value::as_i64),
        Some(1_700_000_000_000_000_000)
    );
    assert_eq!(
        events[1].get("t_mono_ns").and_then(Value::as_i64),
        Some(1_700_000_007_000_000)
    );
    assert_eq!(
        events[2].get("t_mono_ns").and_then(Value::as_i64),
        Some(1_700_000_009_000_000),
        "模式切换事件也要带内核注入的时间"
    );
    assert_eq!(events[2].get("kind"), Some(&Value::String("ModeChanged".to_string())));
    assert_eq!(events[0].get("seq"), Some(&Value::Int(0)));
}

#[test]
fn A10_事件键序固定为seq时间墙钟种类数据() {
    let task = rich_task();
    let export = export_task(&task, 1, 0, &[]);
    let events = export.manifest.get("events").and_then(Value::as_array).expect("events 数组");
    for event in events {
        let keys: Vec<&str> = event
            .as_object()
            .expect("事件是对象")
            .iter()
            .map(|(key, _)| key.as_str())
            .collect();
        assert_eq!(keys, vec!["seq", "t_mono_ns", "wall_ms", "kind", "data"], "事件键序不对：{keys:?}");
    }
}

// ===== D-07：构造期事件 =====

#[test]
fn D07_构造期Natural任务的时间为零且可复现() {
    let spec = TaskSpec { goal: Goal::Natural, ..TaskSpec::default() };
    let first = Task::from_spec(TaskId(9), spec.clone());
    let second = Task::from_spec(TaskId(9), spec);
    assert_eq!(first.timeline.events().len(), 1);
    assert_eq!(first.timeline.events()[0].t_mono_ns, 0, "构造期时间为 0 合法（D-07）");
    assert_eq!(
        first.timeline.events()[0].t_mono_ns,
        second.timeline.events()[0].t_mono_ns,
        "构造期时间必须恒定可复现"
    );
    assert_eq!(first.state, zl_task::TaskState::Rejected);
}

// ===== D-06：签名不变（编译期证明）=====

#[test]
fn D06_apply与switch_mode签名保持原样() {
    // 这一段能编译，就说明 `apply(&Trigger)` 仍是单参数、`switch_mode(to, by)`
    // 仍是双参数（D-06 裁定）；签名若被改动，这里直接编译失败。
    let mut task = Task::from_spec(TaskId(1), TaskSpec::default());
    let state: zl_task::TaskState = task.apply(&Trigger::Submit).expect("Created → Queued");
    assert_eq!(state, zl_task::TaskState::Queued);
    let by = task.principal;
    let mode: Mode = task.switch_mode(Mode::Headless, by).expect("步边界可以切模式");
    assert_eq!(mode, Mode::Headless);
    // `clock_ns` 是 `u64` 值字段，`set_clock_ns` 接受 `u64`。
    let ns: u64 = task.clock_ns;
    task.set_clock_ns(ns + 1);
    assert_eq!(task.clock_ns, ns + 1);
}

// ===== 导出与产物类型 =====

#[test]
fn A10_产物种类词干与名字() {
    assert_eq!(ArtifactKind::Dom.stem(), "dom");
    assert_eq!(ArtifactKind::Styles.stem(), "styles");
    assert_eq!(ArtifactKind::Layout.stem(), "layout");
    assert_eq!(ArtifactKind::Frame.stem(), "frame");
    assert_eq!(ArtifactKind::Dom.name(), "Dom");
    assert_eq!(ArtifactKind::Styles.name(), "Styles");
    assert_eq!(ArtifactKind::Layout.name(), "Layout");
    assert_eq!(ArtifactKind::Frame.name(), "Frame");
}
