//! 端到端：`--font` 与默认字体查找。系统字体不存在时跳过（输出一行说明），不算失败。

use std::path::Path;
use std::process::Command;

/// 候选字体之一在本机存在时返回其路径。
fn any_system_font() -> Option<std::path::PathBuf> {
    zhulong::system_font_dirs().iter().find_map(|dir| zhulong::FONT_CANDIDATES.iter().find_map(|name| {
        let path = dir.join(name);
        path.is_file().then_some(path)
    }))
}

#[test]
fn cjk_page_has_ink_with_the_resolved_font() {
    let choice = zhulong::resolve_text_engine(None).expect("不指定字体不会失败");
    let Some(font_path) = choice.font_path.clone() else {
        eprintln!("跳过：本机没有候选系统字体");
        return;
    };
    assert!(choice.note.is_none());
    assert!(choice.describe().contains(&font_path.display().to_string()));
    let engine = choice.engine.as_ref();
    let html = "<style>body{margin:0;background:#fff;color:#000}p{margin:0;font-size:24px;line-height:32px}</style><p>中文 Zhulong</p>".as_bytes();
    let page = zl_engine::Page::load(html, zl_engine::Viewport { width: 200.0, height: 40.0 }, engine);
    let canvas = page.snapshot(engine);
    assert_eq!((canvas.width(), canvas.height()), (200, 40));
    let ink: usize = (0..40)
        .flat_map(|y| (0..200).map(move |x| (x, y)))
        .filter(|&(x, y)| {
            let c = canvas.get(x, y);
            c.a > 0.5 && c.r < 0.5 && c.g < 0.5 && c.b < 0.5
        })
        .count();
    assert!(ink > 150, "24px 的五个字应有几百个实心像素，实际 {ink}（字体 {}）", font_path.display());
    // 布局用的是同一个引擎：'中' 的步进与 draw 的一致，而且不是 .notdef 的 0 宽
    assert!(engine.advance("中", 24.0) > 10.0);
}

#[test]
fn cli_rejects_bad_font_without_panicking() {
    let exe = env!("CARGO_BIN_EXE_zhulong");
    let demo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/hello.html");
    let out_dir = std::env::temp_dir().join("zhulong-cli-font-test");
    std::fs::create_dir_all(&out_dir).unwrap();

    // 文件不存在
    let output = Command::new(exe).args(["render", demo.to_str().unwrap(), "--font", "不存在的字体.ttf"]).output().unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("无法读取字体文件"), "{stderr}");

    // 不是字体
    let output = Command::new(exe).args(["render", demo.to_str().unwrap(), "--font", demo.to_str().unwrap()]).output().unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("字体格式暂不支持") && stderr.contains("hello.html"), "{stderr}");

    // 合法字体：渲染成功并报告用的是哪个字体
    if let Some(font) = any_system_font() {
        let out = out_dir.join("hello.png");
        let output = Command::new(exe)
            .args(["render", demo.to_str().unwrap(), "--width", "400", "--font", font.to_str().unwrap(), "--out", out.to_str().unwrap()])
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(stdout.contains(&font.display().to_string()), "{stdout}");
        assert!(out.is_file() && std::fs::metadata(&out).unwrap().len() > 100);
    } else {
        eprintln!("跳过：本机没有候选系统字体");
    }
}
