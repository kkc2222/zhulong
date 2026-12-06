//! QA 独立对抗向量（H07-a CLI 面 / D-36 / C6）：`zhulong kb migrate` 的
//! P0 输出形态（只盘点 + 明示迁移执行将在后续版本提供，绝不静默迁移），
//! 以及既有子命令帮助面零回退（C6）。

#![forbid(unsafe_code)]

use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn data_root(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("zhulong-qa-m8-cli-{}-{}", std::process::id(), name));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).expect("应当能建隔离数据根");
    root
}

fn zhulong() -> &'static str {
    env!("CARGO_BIN_EXE_zhulong")
}

#[test]
fn qa_kb_migrate_空命名空间_只盘点不执行迁移() {
    let root = data_root("migrate空");
    let output = Command::new(zhulong())
        .args(["kb", "migrate", "qa盘点"])
        .env("ZHULONG_DATA_DIR", &root)
        .output()
        .expect("应当能运行 zhulong");
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(output.status.success(), "退出码应当成功：{:?}", output.status);
    assert!(stdout.contains("知识库迁移盘点"), "实际：{stdout}");
    assert!(stdout.contains("qa盘点"), "应回显命名空间：{stdout}");
    // D-36 / H07-b：明示迁移执行未提供，绝不静默自动迁移。
    assert!(stdout.contains("迁移执行将在后续版本提供"), "实际：{stdout}");
    assert!(stdout.contains("没有需要迁移的 schema") || stdout.contains("还没有任何记录"), "空库应说明：{stdout}");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn qa_kb_migrate_对不存在命名空间同样只盘点() {
    let root = data_root("migrate不存在");
    let output = Command::new(zhulong())
        .args(["kb", "migrate", "从未写入"])
        .env("ZHULONG_DATA_DIR", &root)
        .output()
        .expect("应当能运行 zhulong");
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(output.status.success());
    assert!(stdout.contains("迁移执行将在后续版本提供"), "实际：{stdout}");
    // 不得有任何「已迁移」的措辞（绝不静默迁移的输出面断言）。
    assert!(!stdout.contains("已迁移"), "不得声称已迁移：{stdout}");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn qa_kb_migrate_缺命名空间参数报中文错() {
    let root = data_root("migrate缺参");
    let output = Command::new(zhulong())
        .args(["kb", "migrate"])
        .env("ZHULONG_DATA_DIR", &root)
        .output()
        .expect("应当能运行 zhulong");
    assert!(!output.status.success(), "缺命名空间应当报错");
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let combined = format!("{stdout}{stderr}");
    assert!(combined.contains("命名空间"), "应给出中文指引：{combined}");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn qa_既有子命令帮助面零回退_C6() {
    // 旧子命令的用法输出必须还在（M0–M7 CLI 面），且不因 M8 改动而丢失。
    for args in [
        vec!["task", "--help"],
        vec!["kb", "--help"],
        vec!["api", "--help"],
    ] {
        let output = Command::new(zhulong())
            .args(&args)
            .env("ZHULONG_DATA_DIR", data_root("help面"))
            .output()
            .expect("应当能运行 zhulong");
        assert!(output.status.success(), "{args:?} 应当成功");
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        assert!(!stdout.trim().is_empty(), "{args:?} 用法输出不应为空");
    }
    // task 用法里既有动作名齐全（C6：M8 只新增 api，不改旧命令）。
    let output = Command::new(zhulong())
        .args(["task", "--help"])
        .env("ZHULONG_DATA_DIR", data_root("task用法"))
        .output()
        .expect("应当能运行 zhulong");
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    for action in ["create", "list", "show", "cancel", "export", "run"] {
        assert!(stdout.contains(action), "task 用法应保留既有动作 {action}：{stdout}");
    }
    // api 是 M8 新增子命令（不改旧命令的前提下存在）。
    let output = Command::new(zhulong())
        .args(["api", "--help"])
        .env("ZHULONG_DATA_DIR", data_root("api用法"))
        .output()
        .expect("应当能运行 zhulong");
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(stdout.contains("--stdio") && stdout.contains("--port"), "api 用法应含两种模式：{stdout}");
    assert!(stdout.contains("127.0.0.1"), "api 用法应声明只绑回环（D-32）：{stdout}");
}
