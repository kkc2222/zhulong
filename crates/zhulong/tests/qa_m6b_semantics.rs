//! M6-20-c/d QA 自造页面：失败隔离三段、`defer`/`async`/外部 `src`/非 JS MIME
//! 语义、`--no-js` 与无脚本对照逐字节一致。不复用工程师的向量与临时页。

#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::process::Command;

/// 写一份自造临时页面，返回路径。
fn write_page(name: &str, html: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("qa-m6b-{name}.html"));
    std::fs::write(&path, html).expect("临时页面应当写入成功");
    path
}

/// 产物 PNG 路径。
fn output_path(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("qa-m6b-{name}.png"))
}

fn zhulong() -> Command {
    Command::new(env!("CARGO_BIN_EXE_zhulong"))
}

/// 同目录找不到 `zhulong-script` 时（单包测试）跳过依赖脚本进程的用例。
fn has_script_binary() -> bool {
    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(_) => return false,
    };
    let dir = match exe.parent() {
        Some(dir) => dir,
        None => return false,
    };
    let direct = dir.join("zhulong-script");
    if direct.is_file() {
        return true;
    }
    dir.parent().map(|parent| parent.join("zhulong-script")).is_some_and(|path| path.is_file())
}

#[test]
fn 自造页面三段脚本失败两段仍算命令行成功() {
    if !has_script_binary() {
        eprintln!("跳过：未找到 zhulong-script");
        return;
    }
    // 三段：语法错误、运行时抛错、正常求值；失败隔离要求后续段仍执行。
    let page = write_page(
        "isolation",
        "<p>失败隔离</p>\
         <script>let x = ;</script>\
         <script>throw new Error('QA 对抗向量：第二段故意抛错');</script>\
         <script>1 + 1</script>",
    );
    let out = output_path("isolation");
    let _ = std::fs::remove_file(&out);
    let output = zhulong()
        .arg("open")
        .arg(&page)
        .arg("--headless")
        .arg("--engine")
        .arg("boa")
        .arg("--out")
        .arg(&out)
        .output()
        .expect("应当能启动 zhulong");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "单段失败不得让 CLI 失败：{stderr}");
    assert!(
        stderr.contains("已处理 3 段页面脚本"),
        "三段都必须被发送：{stderr}"
    );
    assert!(
        stderr.contains("失败 2 段"),
        "语法错误与抛错两段必须计入失败：{stderr}"
    );
    assert!(stderr.contains("跳过 0 段"), "不该有跳过段：{stderr}");
    let png = std::fs::read(&out).expect("应当产出 PNG");
    assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"), "产物必须是 PNG");
}

#[test]
fn 自造页面属性语义按口径执行与跳过() {
    if !has_script_binary() {
        eprintln!("跳过：未找到 zhulong-script");
        return;
    }
    // 执行 3 段：defer（与内联同义）、async（忽略但执行）、无属性内联；
    // 跳过 3 段：外部 src、非 JS MIME、空脚本。
    let page = write_page(
        "semantics",
        "<p>属性语义</p>\
         <script defer>2 + 2</script>\
         <script async>3 + 3</script>\
         <script>4 + 4</script>\
         <script src=\"qa-missing.js\"></script>\
         <script type=\"application/json\">{\"qa\":true}</script>\
         <script></script>",
    );
    let out = output_path("semantics");
    let _ = std::fs::remove_file(&out);
    let output = zhulong()
        .arg("open")
        .arg(&page)
        .arg("--headless")
        .arg("--engine")
        .arg("boa")
        .arg("--out")
        .arg(&out)
        .output()
        .expect("应当能启动 zhulong");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "属性语义页应当成功：{stderr}");
    assert!(
        stderr.contains("已处理 3 段页面脚本"),
        "defer/async/无属性三段都应执行：{stderr}"
    );
    assert!(stderr.contains("失败 0 段"), "三段都应求值成功：{stderr}");
    assert!(stderr.contains("跳过 3 段"), "外部/非 JS/空脚本三段都应跳过：{stderr}");
}

#[test]
fn 自造页面无_js_与无脚本对照产物逐字节一致() {
    let page = write_page(
        "nojs",
        "<p id=\"qa\">QA 对照页</p><script>document.appendChild('div', '不应执行')</script>",
    );
    let baseline = output_path("nojs-baseline");
    let disabled = output_path("nojs-disabled");
    let _ = std::fs::remove_file(&baseline);
    let _ = std::fs::remove_file(&disabled);
    for (out, flag) in [(&baseline, None), (&disabled, Some("--no-js"))] {
        let mut command = zhulong();
        command.arg("open").arg(&page).arg("--headless").arg("--out").arg(out);
        if let Some(extra) = flag {
            command.arg(extra);
        }
        let status = command.status().expect("应当能启动 zhulong");
        assert!(status.success(), "离屏渲染应当成功");
    }
    let baseline_bytes = std::fs::read(&baseline).expect("对照组 PNG 应当存在");
    let disabled_bytes = std::fs::read(&disabled).expect("--no-js PNG 应当存在");
    assert_eq!(baseline_bytes, disabled_bytes, "--no-js 产物必须与无脚本对照逐字节一致");
}

#[test]
fn 脚本编排汇总返回失败段数统计() {
    if !has_script_binary() {
        eprintln!("跳过：未找到 zhulong-script");
        return;
    }
    // 直接调用编排器（不落盘 PNG），断言汇总结构本身。
    use zhulong::script_runner::{ScriptRunOptions, run_page_scripts};
    let html = "<html><body><p>编排</p>\
         <script>let = ;</script>\
         <script>5 + 5</script></body></html>"
        .as_bytes();
    let options = ScriptRunOptions {
        engine: "boa".to_string(),
        no_js: false,
        timeout: std::time::Duration::from_secs(10),
    };
    let report = run_page_scripts(html, &options).expect("编排应当完成");
    assert_eq!(report.segments, 2, "两段都应被发送");
    assert_eq!(report.failed, 1, "第一段是语法错误，必须记 1 段失败");
    assert_eq!(report.skipped, 0);

    // --no-js 时完全不动：零进程、零发送。
    let quiet = ScriptRunOptions { no_js: true, ..options.clone() };
    let empty = run_page_scripts(html, &quiet).expect("no_js 编排应当完成");
    assert_eq!((empty.segments, empty.failed, empty.skipped), (0, 0, 0));

    // 非 boa 引擎同样零发送（既有通路行为不变）。
    let stub = ScriptRunOptions { engine: "stub".to_string(), ..options };
    let untouched = run_page_scripts(html, &stub).expect("stub 编排应当完成");
    assert_eq!((untouched.segments, untouched.failed, untouched.skipped), (0, 0, 0));
}
