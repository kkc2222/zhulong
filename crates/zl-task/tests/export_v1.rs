//! 导出格式 v1 的往返与字节一致性测试（设计 §4 文件清单 `export_v1.rs`）。
//!
//! 覆盖 A-10：目录结构、逐文件字节确定性、usage 逐字段相等、产物「若产生」规则、
//! D-04 三条时间源断言（注入后事件）。

use std::sync::Arc;

use zl_json::Value;
use zl_task::{
    export_task, Artifact, DocId, DocumentEntry, ExportError, Goal, Task, TaskId, TaskSpec, Trigger,
};

fn sample_task() -> Task {
    let mut task = Task::from_spec(TaskId(1), TaskSpec::default());
    // 基准：1_700_000_000_000 毫秒 → 1_700_000_000_000_000_000 纳秒。
    task.set_clock_ns(1_700_000_000_000_000_000);
    let _ = task.apply(&Trigger::Submit);
    // 推进 7 毫秒 → 基准 + 7_000_000 纳秒（7 毫秒 = 7×10^6 纳秒，不是 7×10^3）。
    task.set_clock_ns(1_700_000_000_000_000_000u64 + 7_000_000);
    let _ = task.apply(&Trigger::Schedule);
    task.attach_document(DocumentEntry { doc_id: DocId(1), url: "https://example.com/".to_string() })
        .expect("挂文档成功");
    task
}

#[test]
fn 导出含manifest自身且结构字段齐备() {
    let task = sample_task();
    let export = export_task(&task, 1, 1_700_000_000_000_000_000, &[]);
    let manifest_path = export.files.iter().find(|file| file.path == "manifest.json");
    assert!(manifest_path.is_some(), "files 必须含 manifest.json 自身");
    let parsed: Value = zl_json::parse(
        std::str::from_utf8(&manifest_path.expect("存在").bytes).expect("UTF-8"),
    )
    .expect("manifest 可被 zl-json 读回");
    for key in [
        "export_version",
        "kernel_start_id",
        "task_id",
        "state",
        "created_at_mono_ns",
        "events",
        "usage",
        "artifacts",
        "counts",
    ] {
        assert!(parsed.get(key).is_some(), "manifest 缺字段 {key}");
    }
    assert_eq!(parsed.get("export_version"), Some(&Value::Int(1)));
}

#[test]
fn 冻结时钟下两次导出逐文件字节相同() {
    let task = sample_task();
    let a = export_task(&task, 1, 1_700_000_000_000_000_000, &[]);
    let b = export_task(&task, 1, 1_700_000_000_000_000_000, &[]);
    assert_eq!(a.files.len(), b.files.len());
    for (left, right) in a.files.iter().zip(b.files.iter()) {
        assert_eq!(left.path, right.path);
        assert_eq!(left.bytes, right.bytes, "冻结输入下 {path} 字节必须相同", path = left.path);
    }
}

#[test]
fn manifest_usage与task_usage逐字段相等() {
    let task = sample_task();
    let export = export_task(&task, 1, 0, &[]);
    let usage = export.manifest.get("usage").expect("usage");
    assert_eq!(usage.get("memory_bytes"), Some(&Value::Int(task.usage.memory_bytes as i64)));
    assert_eq!(usage.get("cpu_time_ns"), Some(&Value::Int(task.usage.cpu_time.as_nanos() as i64)));
    assert_eq!(usage.get("wall_time_ns"), Some(&Value::Int(task.usage.wall_time.as_nanos() as i64)));
    assert_eq!(usage.get("network_bytes"), Some(&Value::Int(task.usage.network_bytes as i64)));
    assert_eq!(usage.get("documents"), Some(&Value::Int(i64::from(task.usage.documents))));
}

#[test]
fn D04_三条时间源断言() {
    // ① 绝对值 > 10^15；② advance(7ms) 差 = 7_000_000 ns（7 毫秒 = 7×10^6 纳秒）；
    // ③ 同冻结输入两次导出事件逐条相等。
    //
    // **刻度口径**：`FixedClock::advance(millis)` 让 `monotonic_ns` 增加
    // `millis * 1_000_000`（见 zl-netctx/src/context.rs），因此 `advance(7)`
    // 的增量是 **7_000_000 ns**，不是 7_000 ns。这里注入的值按同一口径取：
    // 基准 1_700_000_000_000 毫秒 → 1_700_000_000_000_000_000 纳秒；
    // 再推进 7 毫秒 → 1_700_000_000_007_000_000 纳秒（基准 + 7_000_000）。
    //
    // 由**真实 `FixedClock`** 驱动的端到端向量放在
    // `crates/zl-kernel/tests/qa_m5_a10_clock_to_task.rs`（D-06 要求
    // `zl-task` 不得依赖 `zl-netctx`，端到端向量只能放在更上层）。
    let task = sample_task();
    let export = export_task(&task, 1, 0, &[]);
    let events = export.manifest.get("events").and_then(Value::as_array).expect("事件数组");
    assert_eq!(events.len(), 2);
    let first = events[0].get("t_mono_ns").and_then(Value::as_i64).expect("ns");
    let second = events[1].get("t_mono_ns").and_then(Value::as_i64).expect("ns");
    assert!(first > 1_000_000_000_000_000, "绝对值必须 > 10^15，实际 {first}");
    assert_eq!(second - first, 7_000_000, "advance(7ms) 差必须是 7_000_000 ns（D-04 ②）");
    assert_ne!(second - first, 1, "不可以是事件序号差 1");
    assert_ne!(second - first, 7_000, "也不可以是 7_000 ns（那是微秒量级，说明刻度用错）");

    let again = export_task(&task, 1, 0, &[]);
    let events2 = again.manifest.get("events").and_then(Value::as_array).expect("事件数组");
    for (a, b) in events.iter().zip(events2.iter()) {
        assert_eq!(a.get("t_mono_ns"), b.get("t_mono_ns"), "事件时间逐条相等（D-04 ③）");
    }
}

#[test]
fn D07_构造期事件时间为零合法() {
    let spec = TaskSpec { goal: Goal::Natural, ..TaskSpec::default() };
    let task = Task::from_spec(TaskId(9), spec);
    let export = export_task(&task, 1, 0, &[]);
    let events = export.manifest.get("events").and_then(Value::as_array).expect("事件数组");
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].get("t_mono_ns"), Some(&Value::Int(0)), "构造期 0 合法（D-07）");
}

#[test]
fn 未产生的产物不落空壳文件() {
    let task = sample_task();
    let no_artifacts = export_task(&task, 1, 0, &[]);
    assert_eq!(no_artifacts.files.len(), 1, "无产物时只有 manifest.json");
    let list = no_artifacts.manifest.get("artifacts").and_then(Value::as_array).expect("artifacts");
    assert!(list.is_empty());

    let mut dom = Value::object();
    dom.insert("tag", Value::String("html".to_string()));
    let with_dom = export_task(
        &task,
        1,
        0,
        &[
            Artifact::Dom { doc: DocId(1), json: dom },
            Artifact::Frame { doc: DocId(1), png: Arc::new(vec![0x89, b'P', b'N', b'G']) },
        ],
    );
    let list = with_dom.manifest.get("artifacts").and_then(Value::as_array).expect("artifacts");
    assert_eq!(list.len(), 2, "DOM 与帧都产生 → 两个条目");
    assert!(with_dom.files.iter().any(|file| file.path == "artifacts/dom-1.json"));
    assert!(with_dom.files.iter().any(|file| file.path == "artifacts/frame-1.png"));
}

#[test]
fn 非空目录不覆盖() {
    use std::path::PathBuf;
    let dir = PathBuf::from(std::env::temp_dir()).join(format!("zl-task-export-v1-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("建目录");
    std::fs::write(dir.join("keep.txt"), b"original").expect("写哨兵");
    let task = sample_task();
    let export = export_task(&task, 1, 0, &[]);
    assert!(matches!(export.write_to(&dir), Err(ExportError::DirNotEmpty(_))));
    assert_eq!(std::fs::read(dir.join("keep.txt")).expect("读回"), b"original", "不得覆盖已有文件");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn 写出目录可再读回manifest() {
    use std::path::PathBuf;
    let dir = PathBuf::from(std::env::temp_dir()).join(format!("zl-task-export-readback-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let task = sample_task();
    let export = export_task(&task, 7, 1_700_000_000_000_000_000, &[]);
    export.write_to(&dir).expect("写出成功");
    let bytes = std::fs::read(dir.join("manifest.json")).expect("读 manifest");
    let value = zl_json::parse(std::str::from_utf8(&bytes).expect("UTF-8")).expect("解析成功");
    assert_eq!(value.get("kernel_start_id"), Some(&Value::Int(7)));
    assert_eq!(value.get("task_id"), Some(&Value::Int(1)));
    let _ = std::fs::remove_dir_all(&dir);
}
