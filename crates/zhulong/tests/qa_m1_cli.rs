//! M1 命令行与端到端的 QA 独立测试（严过关）。
//!
//! - CLI：`render --full` 的退出码与 PNG 尺寸、`--font` 出错时的中文提示、找不到字体时回退点阵字体；
//! - 端到端：同一页面分别用 TrueType 字体与点阵字体渲染，证明中文确实被画成了字形而不是方框。
//!
//! 环境变量只通过 `Command::env` 传给子进程，不在本进程里改（测试是并行跑的）。

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

use zl_text::{BitmapFont, TextEngine};

const EXE: &str = env!("CARGO_BIN_EXE_zhulong");
const ROOT: &str = env!("CARGO_MANIFEST_DIR");

fn example(name: &str) -> String {
    Path::new(ROOT).join("../../examples").join(name).to_string_lossy().into_owned()
}

/// 候选系统字体之一存在时返回其路径。
fn any_system_font() -> Option<PathBuf> {
    zhulong::system_font_dirs().iter().find_map(|dir| zhulong::FONT_CANDIDATES.iter().find_map(|name| {
        let path = dir.join(name);
        path.is_file().then_some(path)
    }))
}

static NEXT_DIR: AtomicU64 = AtomicU64::new(1);

/// 每条用例独立目录：并行执行时不能共享并互相 `remove_dir_all`。
fn temp_dir(tag: &str) -> PathBuf {
    let index = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "zhulong-qa-m1-{tag}-{}-{index}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn run(args: &[&str]) -> Output {
    Command::new(EXE).args(args).output().expect("启动 zhulong")
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

/// 必须包含中文字符（至少一个 CJK 统一表意文字）。
fn assert_chinese(message: &str, what: &str) {
    assert!(message.chars().any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c)), "{what} 应是中文提示：{message:?}");
}

// ---------- 只认「存储块」的 PNG 解码（内核自己只编码存储块） ----------

/// 解析 PNG：返回 `(宽, 高, RGBA 像素)`。
fn decode_png(bytes: &[u8]) -> (u32, u32, Vec<u8>) {
    assert_eq!(&bytes[..8], &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a], "PNG 签名");
    let mut pos = 8;
    let mut idat = Vec::new();
    let mut dims = None;
    while pos + 8 <= bytes.len() {
        let len = u32::from_be_bytes(bytes[pos..pos + 4].try_into().unwrap()) as usize;
        let kind = &bytes[pos + 4..pos + 8];
        let data = &bytes[pos + 8..pos + 8 + len];
        match kind {
            b"IHDR" => dims = Some((u32::from_be_bytes(data[0..4].try_into().unwrap()), u32::from_be_bytes(data[4..8].try_into().unwrap()), data[8], data[9])),
            b"IDAT" => idat.extend_from_slice(data),
            b"IEND" => break,
            _ => {}
        }
        pos += 8 + len + 4;
    }
    let (width, height, depth, color) = dims.expect("IHDR");
    assert_eq!((depth, color), (8, 6), "8 位 RGBA");
    // zlib 流：CMF/FLG 之后全是存储块，最后是 Adler-32
    assert_eq!((&idat[0], &idat[1]), (&0x78, &0x01));
    let mut raw = Vec::new();
    let mut rest = &idat[2..idat.len() - 4];
    loop {
        let (header, tail) = rest.split_at(5);
        let take = u16::from_le_bytes([header[1], header[2]]) as usize;
        let (block, tail) = tail.split_at(take);
        raw.extend_from_slice(block);
        rest = tail;
        if header[0] & 1 != 0 {
            break;
        }
    }
    let stride = width as usize * 4 + 1;
    assert_eq!(raw.len(), stride * height as usize, "像素数据长度");
    let mut rgba = Vec::with_capacity(width as usize * height as usize * 4);
    for row in raw.chunks_exact(stride) {
        assert_eq!(row[0], 0, "过滤字节为 0");
        rgba.extend_from_slice(&row[1..]);
    }
    (width, height, rgba)
}

// =====================================================================
// 命令行
// =====================================================================

#[test]
fn render_full_page_produces_a_png_matching_its_header() {
    let dir = temp_dir("render");
    let out = dir.join("cjk.png");
    let out_arg = out.to_string_lossy().into_owned();
    let html = example("cjk.html");
    let mut args = vec!["render", html.as_str(), "--width", "800", "--full", "--out", out_arg.as_str()];
    let font = any_system_font();
    let font_arg = font.as_ref().map(|f| f.to_string_lossy().into_owned());
    if let Some(font) = &font_arg {
        args.extend(["--font", font]);
    }
    let output = run(&args);
    assert!(output.status.success(), "{}\n{}", stdout(&output), stderr(&output));
    let report = stdout(&output);
    assert!(report.contains("已渲染"), "{report}");
    assert!(report.contains("字体"), "{report}");
    let bytes = std::fs::read(&out).unwrap();
    let (width, height, rgba) = decode_png(&bytes);
    assert_eq!(width, 800);
    assert!(height > 200, "整页高度 {height}");
    // stdout 里的「WxH 像素」必须与 IHDR 一致
    let head = &report[..report.find("像素").expect("stdout 应报告像素尺寸")];
    let reported: Vec<u32> = head.rsplit(['（', '(']).next().unwrap_or_default().trim().split('x').filter_map(|v| v.trim().parse().ok()).collect();
    assert_eq!(reported, [width, height], "stdout 报告的尺寸 {reported:?} 与 IHDR {width}x{height} 不一致：{report}");
    // 页面不是一片空白：白底上有深色像素
    let dark = rgba.as_chunks::<4>().0.iter().filter(|p| p[3] > 128 && p[0] < 128 && p[1] < 128 && p[2] < 128).count();
    assert!(dark > 2000, "深色像素 {dark}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn bad_font_paths_fail_in_chinese() {
    let html = example("hello.html");
    // 不存在的路径
    let output = run(&["render", &html, "--font", "不存在的字体.ttf"]);
    assert!(!output.status.success());
    let err = stderr(&output);
    assert_chinese(&err, "stderr");
    assert!(err.contains("无法读取字体文件") && err.contains("不存在的字体.ttf"), "{err}");
    // 不是字体的文件
    let output = run(&["render", &html, "--font", &html]);
    assert!(!output.status.success());
    let err = stderr(&output);
    assert_chinese(&err, "stderr");
    assert!(err.contains("字体格式暂不支持") && err.contains("hello.html"), "{err}");
    assert!(err.contains("用法"), "出错时附带用法说明：{err}");
    // 目录
    let output = run(&["render", &html, "--font", ROOT]);
    assert!(!output.status.success());
    assert_chinese(&stderr(&output), "stderr");
    // 截断的字体（夹具的前一半）
    let dir = temp_dir("badfont");
    let truncated = dir.join("truncated.ttf");
    let fixture = std::fs::read(Path::new(ROOT).join("../zl-text/tests/fixtures/tiny.ttf")).unwrap();
    std::fs::write(&truncated, &fixture[..fixture.len() / 2]).unwrap();
    let output = run(&["render", &html, "--font", truncated.to_str().unwrap()]);
    assert!(!output.status.success());
    let err = stderr(&output);
    assert_chinese(&err, "stderr");
    assert!(err.contains("无法加载字体") && err.contains("truncated.ttf"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn missing_system_fonts_fall_back_to_bitmap_font_with_a_note() {
    let dir = temp_dir("nofont");
    let out = dir.join("hello.png");
    // 把 WINDIR / SystemRoot / HOME 都指向空目录：找不到任何候选字体
    let output = Command::new(EXE)
        .args(["render", &example("hello.html"), "--width", "400", "--out", out.to_str().unwrap()])
        .env("WINDIR", &dir)
        .env("SystemRoot", &dir)
        .env("HOME", &dir)
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    let err = stderr(&output);
    let report = stdout(&output);
    assert_chinese(&err, "stderr 的回退提示");
    assert!(err.contains("点阵字体") && err.contains("--font"), "stderr 应说明回退到了点阵字体并提示 --font：{err}");
    assert!(report.contains("点阵字体"), "stdout 应报告用的是点阵字体：{report}");
    let bytes = std::fs::read(&out).unwrap();
    assert_eq!(decode_png(&bytes).0, 400);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn fixture_font_renders_but_chinese_becomes_notdef_boxes() {
    let dir = temp_dir("fixture");
    let out = dir.join("hello.png");
    let font = Path::new(ROOT).join("../zl-text/tests/fixtures/tiny.ttf");
    let output = run(&["render", &example("hello.html"), "--width", "400", "--font", font.to_str().unwrap(), "--out", out.to_str().unwrap()]);
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(stdout(&output).contains("tiny.ttf"), "stdout 应报告字体路径");
    // `--font=路径` 与 `--width=400` 写法也支持
    let out2 = dir.join("hello2.png");
    let (font_arg, out_arg) = (format!("--font={}", font.display()), format!("--out={}", out2.display()));
    let output = run(&["render", &example("hello.html"), "--width=400", &font_arg, &out_arg]);
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(decode_png(&std::fs::read(&out2).unwrap()).0, 400);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn option_errors_are_reported_in_chinese() {
    let html = example("hello.html");
    for (args, expect) in [
        (vec!["render", &html, "--width", "abc"], "正整数"),
        (vec!["render", &html, "--width", "0"], "正整数"),
        (vec!["render", &html, "--height", "-5"], "正整数"),
        (vec!["render", &html, "--font"], "需要一个值"),
        (vec!["render", &html, "--bogus"], "未知选项"),
        (vec!["frobnicate", &html], "未知命令"),
        (vec!["render", "不存在的页面.html"], "文件不存在"),
        (vec!["render"], "请指定"),
    ] {
        let output = run(&args);
        assert!(!output.status.success(), "{args:?} 应失败");
        let err = stderr(&output);
        assert_chinese(&err, &format!("{args:?} 的 stderr"));
        assert!(err.contains(expect), "{args:?}：{err}");
    }
    // 帮助与无参数退出码为 0
    assert!(run(&["--help"]).status.success());
    assert!(run(&[]).status.success());
}

// =====================================================================
// 端到端：TrueType 下中文有墨、点阵字体下中文是空心的方框
// =====================================================================

const STYLE: &str = "<style>body{margin:0;background:#fff;color:#000}p{margin:0;font-size:24px;line-height:32px}</style>";

fn render(html: &str, width: f32, height: f32, engine: &dyn TextEngine) -> zl_paint::Canvas {
    zl_engine::Page::load(html.as_bytes(), zl_engine::Viewport { width, height }, engine).snapshot(engine)
}

/// 深色像素的包围盒 `(x0, y0, x1, y1)`（含端点）。
fn ink_bbox(canvas: &zl_paint::Canvas) -> Option<(usize, usize, usize, usize)> {
    let mut bbox: Option<(usize, usize, usize, usize)> = None;
    for y in 0..canvas.height() {
        for x in 0..canvas.width() {
            let c = canvas.get(x, y);
            if c.a > 0.35 && c.r < 0.6 && c.g < 0.6 && c.b < 0.6 {
                bbox = Some(match bbox {
                    None => (x, y, x, y),
                    Some(b) => (b.0.min(x), b.1.min(y), b.2.max(x), b.3.max(y)),
                });
            }
        }
    }
    bbox
}

fn dark_around(canvas: &zl_paint::Canvas, cx: usize, cy: usize) -> usize {
    (-1i32..=1).map(|dy| (-1i32..=1).filter(|&dx| {
        let (x, y) = (cx as i32 + dx, cy as i32 + dy);
        x >= 0 && y >= 0 && (x as usize) < canvas.width() && (y as usize) < canvas.height() && {
            let c = canvas.get(x as usize, y as usize);
            c.a > 0.35 && c.r < 0.6
        }
    }).count()).sum()
}

/// 一列像素列区间 `[x0, x1)` 里的深色像素签名。
fn column_signature(canvas: &zl_paint::Canvas, x0: usize, x1: usize) -> Vec<bool> {
    (0..canvas.height()).flat_map(|y| (x0..x1).map(move |x| (x, y))).map(|(x, y)| {
        let c = canvas.get(x, y);
        c.a > 0.35 && c.r < 0.6
    }).collect()
}

#[test]
fn chinese_is_a_real_glyph_with_truetype_and_a_hollow_box_with_bitmap() {
    // 点阵字体：中文是一个空心的方框——边框有墨、中心透明
    let bitmap = render(&format!("{STYLE}<p>中</p>"), 48.0, 40.0, &BitmapFont);
    let b = ink_bbox(&bitmap).expect("点阵字体的方框应有墨");
    // 5×7 个 3px 单元；基线落在半像素上时上下各可能多出一行抗锯齿边缘
    assert!((15..=16).contains(&(b.2 - b.0 + 1)) && (21..=22).contains(&(b.3 - b.1 + 1)), "5×7 个 3px 单元的方框：{b:?}");
    let (cx, cy) = ((b.0 + b.2) / 2, (b.1 + b.3) / 2);
    assert_eq!(dark_around(&bitmap, cx, cy), 0, "方框中心是空的");
    assert_eq!(dark_around(&bitmap, b.0 + 1, b.1 + 1), 9, "方框边框是实心的");

    // TrueType 字体：同一位置的「中」中心有竖笔穿过
    let choice = zhulong::resolve_text_engine(None).expect("不指定字体不会失败");
    let Some(font_path) = choice.font_path.clone() else {
        eprintln!("跳过 TrueType 部分：本机没有候选系统字体");
        return;
    };
    assert!(choice.note.is_none());
    let truetype = render(&format!("{STYLE}<p>中</p>"), 48.0, 40.0, choice.engine.as_ref());
    let t = ink_bbox(&truetype).unwrap_or_else(|| panic!("TrueType 字体 {} 下「中」应有墨", font_path.display()));
    assert!(t.2 - t.0 + 1 >= 18 && t.3 - t.1 + 1 >= 18, "24px 的「中」至少 18px 见方：{t:?}");
    let (cx, cy) = ((t.0 + t.2) / 2, (t.1 + t.3) / 2);
    assert!(dark_around(&truetype, cx, cy) >= 5, "「中」的中心是穿过方框的竖笔，3×3 邻域里应有至少 5 个深色像素（字体 {}）", font_path.display());
    assert!(choice.engine.advance("中", 24.0) > 10.0);
}

#[test]
fn mixed_page_has_ink_with_truetype_and_repeating_boxes_with_bitmap() {
    let html = format!("{STYLE}<p>中文 English 123, 标点！</p>");
    let bitmap = render(&html, 420.0, 40.0, &BitmapFont);
    // 点阵字体下「中」「文」是两个一模一样的方框：每 18px（6 单元 × 3px）重复一次
    assert_eq!(column_signature(&bitmap, 0, 18), column_signature(&bitmap, 18, 36), "两个方框应完全相同");
    assert!(ink_bbox(&bitmap).unwrap().2 > 300, "整行文字应延伸到 300px 以外");

    let choice = zhulong::resolve_text_engine(None).expect("不指定字体不会失败");
    let Some(font_path) = choice.font_path.clone() else {
        eprintln!("跳过 TrueType 部分：本机没有候选系统字体");
        return;
    };
    let truetype = render(&html, 420.0, 40.0, choice.engine.as_ref());
    let bbox = ink_bbox(&truetype).expect("页面应有墨");
    let (x0, y0, x1, y1) = bbox;
    let area = (x1 - x0 + 1) * (y1 - y0 + 1);
    let dark = column_signature(&truetype, x0, x1 + 1).iter().filter(|&&d| d).count();
    let ratio = dark as f32 / area as f32;
    assert!((0.08..=0.60).contains(&ratio), "文字区域里深色像素占比应适中：{ratio:.2}（{dark}/{area}）");
    assert_ne!(column_signature(&truetype, 0, 24), column_signature(&truetype, 24, 48), "「中」「文」是不同的字形");
    assert!(x1 > 250, "整行文字应延伸到 250px 以外：{bbox:?}（字体 {}）", font_path.display());
}
