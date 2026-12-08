//! M6B 合流回归：页面脚本写回的 DOM 必须进入真正的渲染产物。
//!
//! 此前脚本跑在一棵用完即弃的内核 DOM 上，`open` / `render` 又把原文件重新
//! 加载一遍，脚本等于白跑。这里的用例专门锁住「脚本 → DOM → 布局 → 像素」
//! 这条链路：改了 DOM 的脚本必须改变产物，没改的必须逐字节不变。

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::process::Command;

fn zhulong() -> Command {
    Command::new(env!("CARGO_BIN_EXE_zhulong"))
}

/// 同目录找不到 `zhulong-script` 时（单包测试）跳过依赖脚本进程的用例。
/// 判据与 `script_runner::script_command` 一致：看 `zhulong` 可执行文件旁边。
fn has_script_binary() -> bool {
    let cli = Path::new(env!("CARGO_BIN_EXE_zhulong"));
    let suffix = std::env::consts::EXE_SUFFIX.trim_start_matches('.');
    cli.parent().is_some_and(|dir| {
        dir.join("zhulong-script")
            .with_extension(suffix)
            .is_file()
    })
}

fn write_page(name: &str, html: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("qa-m6b-merge-{name}.html"));
    std::fs::write(&path, html).expect("临时页面应当写入成功");
    path
}

fn output_path(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("qa-m6b-merge-{name}.png"))
}

/// 跑一条 `render`，返回产物路径。
fn render(page: &Path, out: &Path, extra: &[&str]) -> PathBuf {
    let mut command = zhulong();
    command
        .arg("render")
        .arg(page)
        .arg("--width")
        .arg("320")
        .arg("--height")
        .arg("200")
        .arg("--out")
        .arg(out);
    for flag in extra {
        command.arg(flag);
    }
    let output = command.output().expect("应当能启动 zhulong");
    assert!(
        output.status.success(),
        "render 应当成功：{}",
        String::from_utf8_lossy(&output.stderr)
    );
    out.to_path_buf()
}

/// 跑一条 `open --headless`，返回产物路径。
fn open_headless(page: &Path, out: &Path, extra: &[&str]) -> PathBuf {
    let mut command = zhulong();
    command
        .arg("open")
        .arg(page)
        .arg("--headless")
        .arg("--width")
        .arg("320")
        .arg("--height")
        .arg("200")
        .arg("--out")
        .arg(out);
    for flag in extra {
        command.arg(flag);
    }
    let output = command.output().expect("应当能启动 zhulong");
    assert!(
        output.status.success(),
        "open --headless 应当成功：{}",
        String::from_utf8_lossy(&output.stderr)
    );
    out.to_path_buf()
}

#[test]
fn 脚本插入节点会改变渲染产物() {
    if !has_script_binary() {
        eprintln!("跳过：未找到 zhulong-script");
        return;
    }
    let page = write_page(
        "insert",
        "<html><body><p>合流基线</p>\
         <script>document.appendChild('span', '脚本写回')</script></body></html>",
    );
    let scripted = output_path("insert-scripted");
    let quiet = output_path("insert-nojs");
    let _ = std::fs::remove_file(&scripted);
    let _ = std::fs::remove_file(&quiet);
    render(&page, &scripted, &["--engine", "boa"]);
    render(&page, &quiet, &["--no-js"]);
    let scripted_bytes = std::fs::read(&scripted).expect("脚本产物应当存在");
    let quiet_bytes = std::fs::read(&quiet).expect("对照产物应当存在");
    assert!(scripted_bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
    assert_ne!(
        scripted_bytes, quiet_bytes,
        "脚本插入的节点必须进入渲染产物；两者相同说明脚本 DOM 又被丢掉了"
    );
}

#[test]
fn 不改_dom_的脚本与关闭脚本逐字节一致() {
    if !has_script_binary() {
        eprintln!("跳过：未找到 zhulong-script");
        return;
    }
    let page = write_page("silent", "<html><body><p>静默脚本</p><script>2 + 3</script></body></html>");
    let scripted = output_path("silent-scripted");
    let quiet = output_path("silent-nojs");
    let _ = std::fs::remove_file(&scripted);
    let _ = std::fs::remove_file(&quiet);
    render(&page, &scripted, &["--engine", "boa"]);
    render(&page, &quiet, &["--no-js"]);
    assert_eq!(
        std::fs::read(&scripted).expect("脚本产物应当存在"),
        std::fs::read(&quiet).expect("对照产物应当存在"),
        "没改动 DOM 的脚本不得改变任何像素"
    );
}

#[test]
fn 离屏打开同样使用脚本写回的_dom() {
    if !has_script_binary() {
        eprintln!("跳过：未找到 zhulong-script");
        return;
    }
    let page = write_page(
        "open",
        "<html><body><p>离屏合流</p>\
         <script>document.appendChild('span', '离屏写回')</script></body></html>",
    );
    let scripted = output_path("open-scripted");
    let quiet = output_path("open-nojs");
    let _ = std::fs::remove_file(&scripted);
    let _ = std::fs::remove_file(&quiet);
    open_headless(&page, &scripted, &["--engine", "boa"]);
    open_headless(&page, &quiet, &["--no-js"]);
    let scripted_bytes = std::fs::read(&scripted).expect("脚本产物应当存在");
    let quiet_bytes = std::fs::read(&quiet).expect("对照产物应当存在");
    assert_ne!(scripted_bytes, quiet_bytes, "离屏打开也必须用脚本写回后的 DOM");
}

