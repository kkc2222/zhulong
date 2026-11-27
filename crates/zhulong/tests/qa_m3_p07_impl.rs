//! P07（无窗口平台 headless 降级）实现侧独立验收：只走 `zhulong` 公开 API。
//!
//! # 独立性口径
//!
//! 不复用工程师的 `tests/headless_fallback.rs` 向量。自己的用例从几个更严的
//! 角度切入：
//! - opener 用 `Arc<Mutex<Vec<(String,u32,u32)>>>` **计数**，而不是 panic——
//!   能精确断言「显式 headless 时调用次数为 0」「非 headless 时恰好 1 次且参数正确」；
//! - 提示文案用**全串精确等值**（工程侧只断言了 starts_with）；
//! - 注入入口无全局状态：连续两次注入不同 opener，各自调用次数与结果互不干扰。
//!
//! 全程不访问外网、不读平台环境变量；窗口 `Ok` 分支会进入阻塞事件循环，
//! 在无窗口的测试环境里无法构造真窗口，故只验证「尝试过窗口」（opener 被调用）+ 降级，
//! 真窗口路径由 `#[ignore]` 的 `window_smoke` 与生产 CLI 覆盖。

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};

use zl_text::BitmapFont;
use zhulong::{
    HeadlessReason, Location, OpenOutcome, headless_notice, resolve_target,
    run_headless_at, run_window_or_headless_with,
};

const ROOT: &str = env!("CARGO_MANIFEST_DIR");

/// QA 自己的临时目录：每次独立路径，析构清理。
struct QaTemp(PathBuf);

impl QaTemp {
    fn new(name: &str) -> QaTemp {
        let path = std::env::temp_dir().join(format!("zhulong-qa-p07-{name}-{:?}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("应能建临时目录");
        QaTemp(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for QaTemp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn fixture() -> PathBuf {
    Path::new(ROOT).join("../../examples/index.html")
}

/// 校验 PNG 魔数与最小长度。
fn assert_png(path: &Path) {
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("PNG 不存在 {}：{e}", path.display()));
    assert_eq!(&bytes[..8], &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a], "不是 PNG");
    assert!(bytes.len() > 100, "PNG 太短：{} 字节", bytes.len());
}

/// opener 的调用记录槽：`(title, width, height)` 列表。
type Calls = Arc<Mutex<Vec<(String, u32, u32)>>>;

fn recorder() -> Calls {
    Arc::new(Mutex::new(Vec::new()))
}

// ------------------------------------------------------------ 显式 --headless

#[test]
fn 显式headless_不调用窗口后端且产出png() {
    let temp = QaTemp::new("explicit");
    let out = temp.path().join("explicit.png");
    let calls = recorder();
    let observed = Arc::clone(&calls);
    let location = resolve_target(fixture().to_string_lossy().as_ref());

    let outcome = run_window_or_headless_with(
        &location, 320, 240, &BitmapFont, None, true, Some(&out),
        move |title, w, h| {
            observed.lock().expect("测试锁").push((title.to_string(), w, h));
            Ok(zl_platform::Window::open(title, w, h).expect("不该走到真正开窗口"))
        },
    ).expect("显式离屏渲染应成功");

    assert_eq!(
        outcome,
        OpenOutcome::Headless { path: out.clone(), reason: HeadlessReason::Explicit },
        "显式 headless 应返回 Explicit"
    );
    assert!(calls.lock().expect("测试锁").is_empty(), "显式 headless 绝不能调用 opener");
    assert_png(&out);
}

#[test]
fn cli_显式headless_退出码零且产出png() {
    let temp = QaTemp::new("cli");
    let out = temp.path().join("cli.png");
    let output = Command::new(env!("CARGO_BIN_EXE_zhulong"))
        .arg("open")
        .arg(fixture())
        .args(["--headless", "--width", "320", "--height", "240", "--out"])
        .arg(&out)
        .output()
        .expect("应能启动 CLI");
    assert!(
        output.status.success(),
        "退出码应为 0；stderr：{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_png(&out);
    let stdout = String::from_utf8_lossy(&output.stdout);
    // CLI 打印的必须是 headless_notice(Explicit, out) 的精确全串。
    let expected_notice = headless_notice(HeadlessReason::Explicit, &out);
    assert!(stdout.lines().any(|line| line == expected_notice), "stdout 缺精确提示：{stdout}");
}

// -------------------------------------------------------------- 自动降级

#[test]
fn opener失败时_尝试过窗口并走_no_display_降级() {
    let temp = QaTemp::new("fallback");
    let out = temp.path().join("fallback.png");
    let calls = recorder();
    let observed = Arc::clone(&calls);
    let location = resolve_target(fixture().to_string_lossy().as_ref());

    let outcome = run_window_or_headless_with(
        &location, 360, 280, &BitmapFont, None, false, Some(&out),
        move |title, w, h| {
            observed.lock().expect("测试锁").push((title.to_string(), w, h));
            Err("注入的后端报告无图形会话".to_string())
        },
    ).expect("窗口打不开应降级而非报错");

    assert_eq!(
        outcome,
        OpenOutcome::Headless { path: out.clone(), reason: HeadlessReason::NoDisplay },
        "应自动降级为 NoDisplay"
    );
    // 关键：非 headless 时确实尝试了窗口（opener 被调用一次），且参数正确。
    let seen = calls.lock().expect("测试锁").clone();
    assert_eq!(seen.len(), 1, "非 headless 应恰好调用一次 opener");
    assert_eq!(seen[0].1, 360, "宽度应传给 opener");
    assert_eq!(seen[0].2, 280, "高度应传给 opener");
    assert!(!seen[0].0.is_empty(), "标题应非空");
    assert_png(&out);
}

#[test]
fn no_display_提示文案精确等于口径全串() {
    let path = Path::new("输出/页面.png");
    let expected = "当前环境没有图形会话，已改为离屏渲染：输出/页面.png";
    assert_eq!(headless_notice(HeadlessReason::NoDisplay, path), expected, "NoDisplay 文案应逐字相等");
    // 显式口径也逐字核一次，防止两条文案串味。
    assert_eq!(
        headless_notice(HeadlessReason::Explicit, path),
        "已按 --headless 离屏渲染：输出/页面.png"
    );
}

// ------------------------------------------------------------ 缺省路径命名

#[test]
fn 未传out时按目标同名png命名() {
    let temp = QaTemp::new("default-out");
    let html = temp.path().join("qa-page.html");
    std::fs::copy(fixture(), &html).expect("应能复制夹具页面");
    let location = resolve_target(html.to_string_lossy().as_ref());

    let path = run_headless_at(&location, 320, 240, &BitmapFont, None, None)
        .expect("离屏渲染应成功");
    assert_eq!(path, temp.path().join("qa-page.png"), "缺省应沿用 render 的同名 .png 约定");
    assert_png(&path);
}

// ---------------------------------------------------------- 注入入口无泄漏

#[test]
fn 连续两次注入不同opener_结果互不干扰() {
    let temp = QaTemp::new("no-leak");
    let first_out = temp.path().join("first.png");
    let second_out = temp.path().join("second.png");
    let location = resolve_target(fixture().to_string_lossy().as_ref());

    let calls1 = recorder();
    let seen1 = Arc::clone(&calls1);
    let first = run_window_or_headless_with(
        &location, 200, 150, &BitmapFont, None, false, Some(&first_out),
        move |_, _, _| {
            seen1.lock().expect("测试锁").push(("first".to_string(), 0, 0));
            Err("第一个 opener 失败".to_string())
        },
    ).expect("第一次应降级成功");

    // 第二次注入一个「若被调用就记数」的 opener，并且走显式 headless（根本不该调用）。
    let calls2 = recorder();
    let seen2 = Arc::clone(&calls2);
    let second = run_window_or_headless_with(
        &location, 200, 150, &BitmapFont, None, true, Some(&second_out),
        move |_, _, _| {
            seen2.lock().expect("测试锁").push(("second".to_string(), 0, 0));
            Err("第二个 opener 不该被调用".to_string())
        },
    ).expect("第二次应离屏成功");

    // 两次结果各自独立：第一次 NoDisplay、第二次 Explicit，路径也不同。
    assert_eq!(first, OpenOutcome::Headless { path: first_out.clone(), reason: HeadlessReason::NoDisplay });
    assert_eq!(second, OpenOutcome::Headless { path: second_out.clone(), reason: HeadlessReason::Explicit });
    assert_eq!(calls1.lock().expect("测试锁").len(), 1, "第一次应调用一次 opener");
    assert!(calls2.lock().expect("测试锁").is_empty(), "第二次显式 headless 不该调用 opener");
    assert_png(&first_out);
    assert_png(&second_out);
}

// -------------------------------------------------------------- M2 不变

#[test]
fn m2_公开签名与现有行为保持() {
    // 编译期签名断言（与 M2 一字未改的函数指针类型一致）。
    type WindowAt = fn(&Location, u32, u32, &dyn zl_text::TextEngine, Option<zhulong::Session>) -> Result<(), String>;
    let _: fn(&Path, u32, u32, &dyn zl_text::TextEngine) -> Result<(), String> = zhulong::run_window;
    let window_at: WindowAt = zhulong::run_window_at;
    // 确认它不是 headless 入口：headless 入口返回 OpenOutcome，签名不同。
    let _: zhulong::OpenOutcome = OpenOutcome::Window;

    // 无窗口平台上，M2 的 run_window_at 仍像以前一样返回错误（没有 P07 的降级行为）。
    // 有窗口的本机上它可能因真开窗而阻塞，所以这里只做签名绑定，不实际调用。
    let _ = window_at;
}

// ------------------------------------------------------------ 坏输出路径

#[test]
fn 坏输出路径返回可读错误而不panic() {
    let temp = QaTemp::new("bad-out");
    // 指向一个不存在的父目录，.save_png 应失败。
    let bad_out = temp.path().join("不存在的目录").join("out.png");
    let location = resolve_target(fixture().to_string_lossy().as_ref());
    let result = run_headless_at(&location, 200, 150, &BitmapFont, None, Some(&bad_out));
    let error = result.expect_err("不可写路径应返回 Err 而不是 panic");
    assert!(error.contains("无法写入"), "错误应可读并点明写入失败：{error}");
    assert!(error.contains("out.png"), "错误应含目标路径：{error}");
}
