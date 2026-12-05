//! QA 独立对抗向量：知识库命令行中文输出、跨主体隔离与错误文案（G15 / K-A1~A4 / D-20）。
//!
//! 记录内容、命名空间与路径均由 QA 自造；每个命令只在自己的隔离数据根下运行。

#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use zl_json::{to_string as json_string, Value};
use zl_kb::Record;

fn object(entries: Vec<(&str, Value)>) -> Value {
    let mut value = Value::object();
    for (key, child) in entries {
        value.insert(key, child);
    }
    value
}

fn root(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("zhulong-qa-m7-cli-{}-{}", std::process::id(), label));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn line(id: u64, route: &str, price: i64) -> String {
    let fields = object(vec![
        ("航线", Value::String(route.to_string())),
        ("票价", Value::Int(price)),
    ]);
    let node = object(vec![
        ("doc", Value::Int(4)),
        ("node", Value::Int(id as i64)),
        ("revision", Value::Int(3)),
        ("path", Value::Array(vec![object(vec![("tag", Value::String("html".to_string())), ("index", Value::Int(0))])])),
    ]);
    let source = object(vec![
        ("task_id", Value::Int(21)),
        ("snapshot_id", Value::String(format!("snap-21-r3-s{id}"))),
        ("url", Value::String("https://qa.example.test/cli".to_string())),
        ("node", node),
        ("extractor", Value::String("rule".to_string())),
        ("extractor_version", Value::String("1.0.0".to_string())),
    ]);
    let raw = object(vec![
        ("id", Value::Int(id as i64)),
        ("schema", Value::String("QA票价".to_string())),
        ("schema_version", Value::Int(1)),
        ("state", Value::String("active".to_string())),
        ("fields", fields),
        ("source", source),
        ("time_ms", Value::Null),
        ("confidence", Value::Null),
    ]);
    let record = Record::from_json(&raw).expect("QA 夹具必须是合法记录");
    json_string(&record.to_json())
}

fn write_records(root: &Path) {
    let dir = root.join("kb").join("0");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("qa命令行.jsonl"), format!("{}\n{}\n", line(1, "雾都—山城", 820), line(2, "雾都—江城", 960))).unwrap();
}

fn run(root: &Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_zhulong"))
        .args(args)
        .env("ZHULONG_DATA_DIR", root)
        .output()
        .expect("应当能启动 zhulong 命令行")
}

#[test]
fn 查询结果中文可回链快照与节点且按主体隔离() {
    let dir = root("查询");
    write_records(&dir);
    let output = run(&dir, &["kb", "query", "--namespace", "qa命令行"]);
    assert!(output.status.success(), "查询应当成功");
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains("知识库查询结果"), "实际输出：{stdout}");
    assert!(stdout.contains("雾都—山城") && stdout.contains("雾都—江城"));
    assert!(stdout.contains("snap-21-r3-s1"), "来源快照编号必须可读回");
    assert!(stdout.contains("来源：任务 21"), "来源任务必须可读回");
    assert!(stdout.contains("节点 1"), "来源节点必须可读回");
    assert!(!stdout.contains("null"), "不要把空值直接抛给用户");

    let filtered = run(&dir, &["kb", "query", "--namespace", "qa命令行", "--where", "票价=960", "--limit", "1"]);
    assert!(filtered.status.success());
    let text = String::from_utf8(filtered.stdout).unwrap();
    assert!(text.contains("共 1 条"));
    assert!(text.contains("雾都—江城"));
    assert!(!text.contains("雾都—山城"));

    let stranger = run(&dir, &["kb", "query", "--namespace", "qa命令行", "--principal", "8"]);
    assert!(stranger.status.success());
    let text = String::from_utf8(stranger.stdout).unwrap();
    assert!(text.contains("共 0 条"), "不同主体目录不得读到他人记录：{text}");
}

#[test]
fn 导出到指定任务目录且内容可回读() {
    let dir = root("导出");
    write_records(&dir);
    let out = dir.join("qa导出.jsonl");
    let output = run(
        &dir,
        &["kb", "export", "--namespace", "qa命令行", "--schema", "QA票价", "--task", "T-21",
          "--out", &out.to_string_lossy()],
    );
    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains("已导出 2 条记录到"));
    let text = fs::read_to_string(&out).unwrap();
    assert_eq!(text.lines().count(), 2);
    assert!(text.contains("snap-21-r3-s1"));
    assert!(text.contains("QA票价"));

    // 默认导出路径按 D-20 落到 <数据根>/exports/T-<任务号>/。
    let output = run(&dir, &["kb", "export", "--namespace", "qa命令行", "--task", "T-33"]);
    assert!(output.status.success());
    assert!(dir.join("exports").join("T-33").join("qa命令行.jsonl").is_file());
}

#[test]
fn 各种错误都是中文且不裸抛枚举名() {
    let dir = root("错误");
    let cases: Vec<Vec<&str>> = vec![
        vec!["kb", "query", "--namespace", "../逃逸"],
        vec!["kb", "query", "--namespace", "a\\b"],
        vec!["kb", "query", "--namespace", ""],
        vec!["kb", "query", "--namespace", "qa", "--where", "缺少等号"],
        vec!["kb", "query", "--namespace", "qa", "--principal", "不是数字"],
        vec!["kb", "query", "--namespace", "qa", "--limit", "-1"],
        vec!["kb", "不存在"],
    ];
    for args in cases {
        let output = run(&dir, &args);
        assert!(!output.status.success(), "错误用例应当失败：{args:?}");
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(stderr.chars().any(|ch| ('\u{4E00}'..='\u{9FFF}').contains(&ch)), "错误必须是中文：{args:?} → {stderr}");
        for forbidden in ["KbError::", "InvalidNamespace", "PermissionDenied", "Schema("] {
            assert!(!stderr.contains(forbidden), "错误不得裸抛枚举名：{stderr}");
        }
    }
}

#[test]
fn 本轮不提供模型测试子命令() {
    let dir = root("模型命令");
    let output = run(&dir, &["model", "test"]);
    assert!(!output.status.success(), "G11 是 P2，本轮不得提供 model test");
    let text = format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
    assert!(!text.contains("本地 mock"), "未提供命令时不得声称已验证远端模型：{text}");
}
