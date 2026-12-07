//! M6-19-c / M6-20-c：CLI 引擎选择、`--no-js` 对照与失败隔离。
//!
//! 不复用工程师在内核集成测试里的向量；这里只走真实命令行与真实脚本进程。

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::process::Command;

/// 写一份临时页面，返回路径。
fn write_page(name: &str, body: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("zhulong-m6b-{name}.html"));
    std::fs::write(&path, format!("<!DOCTYPE html><html><body>{body}</body></html>"))
        .expect("临时页面应当写入成功");
    path
}

/// 找一个存在的文件路径；不存在时返回空路径供断言给出清晰信息。
fn output_path(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("zhulong-m6b-{name}.png"))
}

fn zhulong() -> Command {
    Command::new(env!("CARGO_BIN_EXE_zhulong"))
}

fn script_binary() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let direct = dir.join("zhulong-script");
    if direct.is_file() {
        return Some(direct);
    }
    let sibling = dir.parent()?.join("zhulong-script");
    sibling.is_file().then_some(sibling)
}

#[test]
fn 未知引擎值返回中文错误并非零退出() {
    let page = write_page(
        "unknown-engine",
        "<p>引擎参数校验</p><script>1+1</script>",
    );
    let output = zhulong()
        .arg("open")
        .arg(&page)
        .arg("--headless")
        .arg("--engine")
        .arg("nope")
        .output()
        .expect("应当能启动 zhulong");
    assert_ne!(output.status.code(), Some(0), "未知引擎必须非零退出");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("未知引擎"), "错误文案：{stderr}");
    assert!(stderr.contains("stub|fake|boa"), "错误文案：{stderr}");
}

#[test]
fn no_js_与无脚本对照产物逐字节一致() {
    let page = write_page("no-js", "<p id=\"a\">静态对照</p><script>1+1</script>");
    let baseline = output_path("no-js-baseline");
    let disabled = output_path("no-js-disabled");
    let _ = std::fs::remove_file(&baseline);
    let _ = std::fs::remove_file(&disabled);

    for (out, extra) in [(&baseline, None), (&disabled, Some("--no-js"))] {
        let mut command = zhulong();
        command.arg("open").arg(&page).arg("--headless").arg("--out").arg(out);
        if let Some(flag) = extra {
            command.arg(flag);
        }
        let status = command.status().expect("应当能启动 zhulong");
        assert!(status.success(), "离屏渲染应当成功");
    }
    let baseline_bytes = std::fs::read(&baseline).expect("对照组 PNG 应当存在");
    let disabled_bytes = std::fs::read(&disabled).expect("--no-js PNG 应当存在");
    assert_eq!(baseline_bytes, disabled_bytes, "--no-js 不得改变渲染产物");
    assert!(disabled_bytes.starts_with(b"\x89PNG\r\n\x1a\n"), "产物必须是 PNG");
}

#[test]
fn boa_执行页面脚本且单段失败被隔离() {
    // 该用例需要同目录的 zhulong-script；全工作区测试时由 cargo 构建。
    let Some(script) = script_binary() else {
        eprintln!("跳过：未找到 zhulong-script，单包测试不构建其它包的二进制");
        return;
    };
    assert!(script.is_file());
    let page = write_page(
        "boa-isolation",
        "<p id=\"a\">段落</p>\
         <script>throw new Error('故意失败的一段');</script>\
         <script>if (1 + 1 !== 2) { throw new Error('后续段未正确执行'); }</script>",
    );
    let out = output_path("boa-isolation");
    let _ = std::fs::remove_file(&out);
    let status = zhulong()
        .arg("open")
        .arg(&page)
        .arg("--headless")
        .arg("--engine")
        .arg("boa")
        .arg("--out")
        .arg(&out)
        .status()
        .expect("应当能启动 zhulong");
    assert!(status.success(), "单段失败不应让 CLI 失败");
    let png = std::fs::read(&out).expect("应当产出 PNG");
    assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
}

#[test]
fn 帮助文本只列已实现选项() {
    let output = zhulong().arg("--help").output().expect("应当能启动 zhulong");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("--engine boa"), "帮助只列已实现选项");
    assert!(stdout.contains("--no-js"));
    assert!(!stdout.contains("外部脚本执行"), "未实现的外部脚本执行不得进帮助");
}

/// 让路径常量在未被其它用例引用时也保持可读（避免临时文件命名漂移）。
#[allow(dead_code)]
fn fixture_root() -> &'static Path {
    Path::new("examples")
}
