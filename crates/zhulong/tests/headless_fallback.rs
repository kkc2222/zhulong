//! P07 验收：无窗口平台的 headless 降级。
//!
//! 覆盖：CLI 显式 `--headless` 产出 PNG 且退出码 0、窗口打不开时自动降级、
//! 显式开关不尝试开窗口、提示文案、缺省输出路径沿用 `render` 约定，
//! 以及 M2 原有窗口入口签名未变。全程不访问外网、不读平台环境变量。

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::process::Command;

use zl_text::BitmapFont;
use zhulong::{HeadlessReason, Location, OpenOutcome};

const ROOT: &str = env!("CARGO_MANIFEST_DIR");

/// 每次测试用独立临时目录，跑完清理。
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> TempDir {
        let path = std::env::temp_dir().join(format!("zhulong-p07-{name}"));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("应当能创建临时目录");
        TempDir(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn fixture() -> PathBuf {
    Path::new(ROOT).join("../../examples/index.html")
}

fn assert_png(path: &Path) {
    let bytes = std::fs::read(path).unwrap_or_else(|error| panic!("PNG 不存在：{}：{error}", path.display()));
    assert_eq!(&bytes[..8], &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a], "不是 PNG 文件");
    assert!(bytes.len() > 100, "PNG 内容太短：{} 字节", bytes.len());
}

#[test]
fn cli_显式_headless_产出_png_且退出码为零() {
    let temp = TempDir::new("cli-headless");
    let out = temp.path().join("out.png");
    let output = Command::new(env!("CARGO_BIN_EXE_zhulong"))
        .arg("open")
        .arg(fixture())
        .args(["--headless", "--width", "320", "--height", "240", "--out"])
        .arg(&out)
        .output()
        .expect("应当能启动 zhulong CLI");
    assert!(
        output.status.success(),
        "退出码应为 0；stderr：{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_png(&out);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("离屏渲染"), "应打印离屏说明：{stdout}");
    assert!(stdout.contains("out.png"), "应打印 PNG 路径：{stdout}");
}

#[test]
fn 窗口打不开时自动降级产出_png() {
    let temp = TempDir::new("auto-fallback");
    let out = temp.path().join("auto.png");
    let location = zhulong::resolve_target(fixture().to_string_lossy().as_ref());
    let outcome = zhulong::run_window_or_headless_with(
        &location,
        320,
        240,
        &BitmapFont,
        None,
        false,
        Some(&out),
        |_title, _width, _height| Err("当前平台没有可用的窗口后端".to_string()),
    )
    .expect("窗口打不开时应自动降级，而不是返回错误");
    assert_eq!(
        outcome,
        OpenOutcome::Headless { path: out.clone(), reason: HeadlessReason::NoDisplay }
    );
    assert_png(&out);
}

#[test]
fn 显式_headless_不尝试打开窗口() {
    let temp = TempDir::new("explicit-no-window");
    let out = temp.path().join("explicit.png");
    let location = zhulong::resolve_target(fixture().to_string_lossy().as_ref());
    let outcome = zhulong::run_window_or_headless_with(
        &location,
        320,
        240,
        &BitmapFont,
        None,
        true,
        Some(&out),
        |_title, _width, _height| panic!("显式 --headless 不应调用窗口后端"),
    )
    .expect("显式离屏渲染应成功");
    assert_eq!(
        outcome,
        OpenOutcome::Headless { path: out.clone(), reason: HeadlessReason::Explicit }
    );
    assert_png(&out);
}

#[test]
fn 自动降级的提示文案说清没有图形会话() {
    let text = zhulong::headless_notice(HeadlessReason::NoDisplay, Path::new("页面.png"));
    assert!(
        text.starts_with("当前环境没有图形会话，已改为离屏渲染："),
        "提示文案不对：{text}"
    );
    assert!(text.contains("页面.png"), "{text}");
}

#[test]
fn 未指定_out_时沿用_render_的同名_png_约定() {
    let temp = TempDir::new("default-out");
    let html = temp.path().join("page.html");
    std::fs::copy(fixture(), &html).expect("应当能复制夹具页面");
    let location = zhulong::resolve_target(html.to_string_lossy().as_ref());
    let path = zhulong::run_headless_at(&location, 320, 240, &BitmapFont, None, None)
        .expect("离屏渲染应成功");
    assert_eq!(path, temp.path().join("page.png"), "缺省输出路径应沿用 render 约定");
    assert_png(&path);
}

#[test]
fn 窗口注入变体把_opener_的错误原样透传且无全局状态() {
    let location = zhulong::resolve_target(fixture().to_string_lossy().as_ref());
    let error = zhulong::run_window_at_with_opener(
        &location,
        320,
        240,
        &BitmapFont,
        None,
        |_title, _width, _height| Err("测试后端拒绝打开窗口".to_string()),
    )
    .unwrap_err();
    assert_eq!(error, "测试后端拒绝打开窗口");

    // 再调一次默认 opener 之外的另一个错误，确认上一次注入没有被进程全局状态记住。
    let second = zhulong::run_window_at_with_opener(
        &location,
        320,
        240,
        &BitmapFont,
        None,
        |_title, _width, _height| Err("第二次注入".to_string()),
    )
    .unwrap_err();
    assert_eq!(second, "第二次注入");
}

#[test]
fn m2_的窗口入口签名一字未改() {
    /// M2 原有的位置版窗口入口类型。
    type WindowAtEntry =
        fn(&Location, u32, u32, &dyn zl_text::TextEngine, Option<zhulong::Session>) -> Result<(), String>;
    let _: fn(&Path, u32, u32, &dyn zl_text::TextEngine) -> Result<(), String> = zhulong::run_window;
    let _: WindowAtEntry = zhulong::run_window_at;
}
