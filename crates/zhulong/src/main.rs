//! `zhulong` 命令行工具。

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use zhulong::{DEFAULT_HEIGHT, DEFAULT_WIDTH, TextEngineChoice, load_file, resolve_text_engine};

const USAGE: &str = "\
zhulong 0.1 — 烛龙浏览器内核

用法：
  zhulong open   [文件.html] [--width W] [--height H] [--font 字体.ttf]
                                                       打开浏览器窗口；省略文件时打开 examples/index.html
  zhulong render <文件.html> [--width W] [--height H] [--out 输出.png] [--full] [--font 字体.ttf]
                                                       渲染成 PNG（--full 输出整篇文档）
  zhulong dom    <文件.html>                           打印解析出的 DOM 树
  zhulong layout <文件.html> [--width W]               打印布局树（每个盒子的坐标）

字体：不指定 --font 时在系统字体目录里按候选顺序找第一个能加载的——
      Windows 上是 simhei.ttf、Deng.ttf、msyh.ttc、simsun.ttc；
      Linux 与国产 OS 上优先文泉驿（wqy-zenhei.ttc、wqy-microhei.ttc）。
      都找不到则回退到内置点阵字体（中文显示为方框）。
      只支持 TrueType 轮廓的 .ttf 与 .ttc（取第一个能用的 face）；
      CFF 轮廓的 .otf（例如 Noto CJK、思源黑体）当前不支持。

窗口操作：←→ 按钮后退/前进、R 刷新、H 首页；地址栏显示标题与当前路径。
快捷键：Alt+←/→ 前进后退、F5 刷新、Alt+Home 首页；
        ↑↓ 滚动、PgUp/PgDn 翻页、Home/End 到顶/底、Esc 退出。
";

/// 解析后的命令行选项。
struct Options {
    command: String,
    file: Option<PathBuf>,
    width: u32,
    height: u32,
    out: Option<PathBuf>,
    full: bool,
    font: Option<PathBuf>,
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("zhulong：{e}\n");
            eprint!("{USAGE}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some((command, rest)) = args.split_first() else {
        print!("{USAGE}");
        return Ok(());
    };
    if ["--help", "-h", "help"].contains(&command.as_str()) {
        print!("{USAGE}");
        return Ok(());
    }
    if !["open", "render", "dom", "layout"].contains(&command.as_str()) {
        return Err(format!("未知命令 {command}"));
    }
    let options = parse_args(command, rest)?;
    let file = options.file.clone().unwrap_or_else(|| if options.command == "open" { zhulong::default_home() } else { PathBuf::new() });
    if file.as_os_str().is_empty() {
        return Err("请指定要打开的 HTML 文件".to_string());
    }
    if !file.is_file() {
        return Err(format!("文件不存在：{}", file.display()));
    }
    let width = options.width;
    let height = options.height;
    // 字体只解析一次，布局与绘制共用同一个引擎
    let choice: TextEngineChoice = resolve_text_engine(options.font.as_deref())?;
    if let Some(note) = &choice.note {
        eprintln!("zhulong：{note}");
    }
    match options.command.as_str() {
        "open" => zhulong::run_window(&file, width, height, choice.engine.as_ref()),
        "render" => render(&file, &options, &choice),
        "dom" => {
            let page = load_file(&file, width, height, choice.engine.as_ref())?;
            println!("{:?}", page.dom());
            Ok(())
        }
        "layout" => {
            let page = load_file(&file, width, height, choice.engine.as_ref())?;
            println!("{}", page.layout());
            Ok(())
        }
        _ => unreachable!("命令已在上面校验过"),
    }
}

fn parse_args(command: &str, rest: &[String]) -> Result<Options, String> {
    let mut options = Options { command: command.to_string(), file: None, width: DEFAULT_WIDTH, height: DEFAULT_HEIGHT, out: None, full: false, font: None };
    let number = |flag: &str, value: &str| -> Result<u32, String> {
        value.parse::<u32>().ok().filter(|v| *v > 0).ok_or_else(|| format!("{flag} 需要一个正整数，收到「{value}」"))
    };
    let mut i = 0;
    while i < rest.len() {
        let arg = rest[i].as_str();
        // `--key value` 与 `--key=value` 两种写法都支持
        let (key, inline) = match arg.split_once('=') {
            Some((k, v)) => (k.to_string(), Some(v.to_string())),
            None => (arg.to_string(), None),
        };
        let mut value = || -> Result<String, String> {
            if let Some(v) = inline.clone() {
                return Ok(v);
            }
            i += 1;
            rest.get(i).cloned().ok_or_else(|| format!("{key} 需要一个值"))
        };
        match key.as_str() {
            "--width" => options.width = number(&key, &value()?)?,
            "--height" => options.height = number(&key, &value()?)?,
            "--out" => options.out = Some(PathBuf::from(value()?)),
            "--full" => options.full = true,
            "--font" => options.font = Some(PathBuf::from(value()?)),
            _ if arg.starts_with('-') => return Err(format!("未知选项 {arg}")),
            _ if options.file.is_none() => options.file = Some(PathBuf::from(arg)),
            _ => return Err(format!("多余的参数 {arg}")),
        }
        i += 1;
    }
    Ok(options)
}

fn render(file: &Path, options: &Options, choice: &TextEngineChoice) -> Result<(), String> {
    let started = Instant::now();
    let text = choice.engine.as_ref();
    let page = load_file(file, options.width, options.height, text)?;
    let canvas = if options.full {
        page.snapshot(text)
    } else {
        let mut canvas = zl_paint::Canvas::new(options.width as usize, options.height as usize);
        page.paint(&mut canvas, (0.0, 0.0), text, zhulong::BACKGROUND);
        canvas
    };
    let elapsed = started.elapsed();
    let out = options.out.clone().unwrap_or_else(|| file.with_extension("png"));
    canvas.save_png(&out).map_err(|e| format!("无法写入 {}：{e}", out.display()))?;
    let (w, h) = page.content_size();
    println!(
        "已渲染 {}（{}x{} 像素，文档尺寸 {w:.0}x{h:.0}，解析+样式+布局+绘制 {:.1} ms，{}）",
        out.display(),
        canvas.width(),
        canvas.height(),
        elapsed.as_secs_f64() * 1000.0,
        choice.describe()
    );
    Ok(())
}
