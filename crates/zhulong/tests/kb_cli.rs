//! G15 / D-20：CLI 的 kb query/export 全中文输出与错误文案（工程师自造向量）。

#![forbid(unsafe_code)]

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use zl_json::{to_string, Value};

fn data_root(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("zhulong-kb-cli-{}-{}", std::process::id(), name));
    let _ = fs::remove_dir_all(&root);
    root
}

fn line(id: u64, title: &str) -> String {
    line_with_version(id, title, 1)
}

/// 造一条指定 schema 版本的记录行（迁移盘点测试用：v2 多一个「来源」字段）。
fn line_with_version(id: u64, title: &str, version: u64) -> String {
    let mut node = Value::object();
    node.insert("doc", Value::Int(1));
    node.insert("node", Value::Int(3));
    node.insert("revision", Value::Int(1));
    node.insert("path", Value::Array(Vec::new()));

    let mut source = Value::object();
    source.insert("task_id", Value::Int(1));
    source.insert("snapshot_id", Value::String("snap-1".to_string()));
    source.insert("url", Value::String("https://example.test/cli".to_string()));
    source.insert("node", node);
    source.insert("extractor", Value::String("rule".to_string()));
    source.insert("extractor_version", Value::String("1.0.0".to_string()));

    let mut fields = Value::object();
    fields.insert("标题", Value::String(title.to_string()));
    if version >= 2 {
        fields.insert("来源", Value::String("人工补录".to_string()));
    }

    let mut record = Value::object();
    record.insert("id", Value::Int(id as i64));
    record.insert("schema", Value::String("用例".to_string()));
    record.insert("schema_version", Value::Int(version as i64));
    record.insert("state", Value::String("active".to_string()));
    record.insert("fields", fields);
    record.insert("source", source);
    record.insert("time_ms", Value::Null);
    record.insert("confidence", Value::Null);
    to_string(&record)
}

fn run(root: &std::path::Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_zhulong"))
        .args(args)
        .env("ZHULONG_DATA_DIR", root)
        .output()
        .expect("应当能启动 zhulong 命令行")
}

#[test]
fn 查询与导出都是中文且条件生效() {
    let root = data_root("查询导出");
    let directory = root.join("kb").join("0");
    fs::create_dir_all(&directory).expect("应当能建隔离目录");
    fs::write(
        directory.join("命令行.jsonl"),
        format!("{}\n{}\n", line(1, "甲记录"), line(2, "乙记录")),
    )
    .expect("应当能写入夹具");

    let output = run(&root, &["kb", "query", "--namespace", "命令行"]);
    assert!(output.status.success(), "查询应当成功");
    let stdout = String::from_utf8(output.stdout).expect("输出应是 UTF-8");
    assert!(stdout.contains("知识库查询结果"), "实际输出：{stdout}");
    assert!(stdout.contains("甲记录") && stdout.contains("乙记录"));
    assert!(stdout.contains("来源：任务 1"), "来源应可回看");
    assert!(stdout.contains("记录 R-1"), "记录编号应可见");

    let output = run(
        &root,
        &["kb", "query", "--namespace", "命令行", "--where", "标题=乙记录", "--limit", "1"],
    );
    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("输出应是 UTF-8");
    assert!(stdout.contains("共 1 条"));
    assert!(stdout.contains("乙记录"));
    assert!(!stdout.contains("甲记录"));

    let out_path = root.join("导出.jsonl");
    let output = run(
        &root,
        &[
            "kb", "export", "--namespace", "命令行", "--where", "标题=甲记录",
            "--task", "T-9", "--out", &out_path.to_string_lossy(),
        ],
    );
    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("输出应是 UTF-8");
    assert!(stdout.contains("已导出 1 条记录到"));
    let text = fs::read_to_string(&out_path).expect("导出文件应当存在");
    assert!(text.contains("甲记录"));
    assert!(!text.contains("乙记录"));

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn 坏命名空间与未知子命令都给中文错误() {
    let root = data_root("错误文案");
    let output = run(&root, &["kb", "query", "--namespace", "../逃逸"]);
    assert!(!output.status.success());
    let stderr = String::from_utf8(output.stderr).expect("错误应是 UTF-8");
    assert!(stderr.contains("命名空间不合法"), "实际错误：{stderr}");
    assert!(!stderr.contains("InvalidNamespace"));

    let output = run(&root, &["kb", "不存在"]);
    assert!(!output.status.success());
    let stderr = String::from_utf8(output.stderr).expect("错误应是 UTF-8");
    assert!(stderr.contains("kb 子命令"), "实际错误：{stderr}");
    assert!(stderr.contains("未知"));

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn migrate_盘点版本分布并明确告知后续版本提供() {
    // 混合版本存量数据：R-1 在 v1，R-2 在 v2（同一 schema 名）。
    let root = data_root("迁移盘点");
    let directory = root.join("kb").join("0");
    fs::create_dir_all(&directory).expect("应当能建隔离目录");
    fs::write(
        directory.join("迁移盘点.jsonl"),
        format!("{}\n{}\n", line(1, "甲记录"), line_with_version(2, "乙记录", 2)),
    )
    .expect("应当能写入夹具");

    // 位置参数写法。
    let output = run(&root, &["kb", "migrate", "迁移盘点"]);
    assert!(output.status.success(), "盘点应当成功：{:?}", output.stderr);
    let stdout = String::from_utf8(output.stdout).expect("输出应是 UTF-8");
    assert!(stdout.contains("迁移盘点"), "实际输出：{stdout}");
    assert!(stdout.contains("schema「用例」"), "应按 schema 名盘点：{stdout}");
    assert!(stdout.contains("v1") && stdout.contains("v2"), "应列出两个版本：{stdout}");
    assert!(stdout.contains("多版本共存"), "混合版本要给出提示：{stdout}");
    // D-36 的两条硬口径：不执行迁移 + 绝不静默自动迁移。
    assert!(stdout.contains("迁移执行将在后续版本提供"), "实际输出：{stdout}");
    assert!(stdout.contains("绝不静默自动迁移"), "实际输出：{stdout}");
    assert!(stdout.contains("zhulong kb migrate") || stdout.contains("统一版本"), "应给冲突指引");

    // --namespace 写法等价。
    let output = run(&root, &["kb", "migrate", "--namespace", "迁移盘点"]);
    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("输出应是 UTF-8");
    assert!(stdout.contains("schema「用例」"));

    // 空命名空间：明确说没有可迁移对象。
    let output = run(&root, &["kb", "migrate", "空命名空间"]);
    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("输出应是 UTF-8");
    assert!(stdout.contains("还没有任何记录"), "实际输出：{stdout}");
    assert!(stdout.contains("迁移执行将在后续版本提供"));

    // 缺命名空间 → 中文错误。
    let output = run(&root, &["kb", "migrate"]);
    assert!(!output.status.success());
    let stderr = String::from_utf8(output.stderr).expect("错误应是 UTF-8");
    assert!(stderr.contains("命名空间"), "实际错误：{stderr}");

    // 用法里登记了 migrate 行。
    let output = run(&root, &["kb"]);
    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("输出应是 UTF-8");
    assert!(stdout.contains("kb migrate"), "用法应包含 migrate 行：{stdout}");

    let _ = fs::remove_dir_all(&root);
}
