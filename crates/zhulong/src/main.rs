//! `zhulong` 命令行工具。

mod api_cmd;
mod ipc_cmd;
mod kb_cmd;
mod task_cmd;
mod taskcenter_app;
mod webapi_cmd;

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Instant;

use zhulong::script_runner::{ScriptRunOptions, run_page_scripts_with_dom};
use zhulong::{DEFAULT_HEIGHT, DEFAULT_WIDTH, Location, TextEngineChoice, load_file, resolve_text_engine};

const USAGE: &str = "\
zhulong 0.1 — 烛龙浏览器内核

用法：
  zhulong open   [文件.html | http://… | file://…] [--width W] [--height H] [--font 字体.ttf]
                 [--headless] [--out 输出.png] [--engine boa] [--no-js]
                                                       打开浏览器窗口；省略文件时打开 examples/index.html
                                                       --engine boa 用 Boa 执行页面内联脚本；--no-js 不创建脚本进程
                                                       --headless 直接离屏渲染出 PNG（不尝试开窗口）；
                                                       没有图形会话时也会自动降级为离屏渲染
  zhulong render <文件.html> [--width W] [--height H] [--out 输出.png] [--full] [--font 字体.ttf]
                                                       渲染成 PNG（--full 输出整篇文档）
  zhulong dom    <文件.html>                           打印解析出的 DOM 树
  zhulong layout <文件.html> [--width W]               打印布局树（每个盒子的坐标）
  zhulong kb query|export --namespace <名字>           中文查询或导出语义知识库
  zhulong api    [--stdio | --port <端口>] [--token <令牌>] [--scope <作用域>]
                                                       启动本地 API 服务（stdio JSON Lines
                                                       或只绑 127.0.0.1 的 TCP，令牌鉴权）

网络：open 命令接受 http:// 与 file:// 地址；请求经过网络上下文，
      Cookie 与缓存按上下文隔离（跨域跳转不带 Cookie）。

字体：不指定 --font 时在系统字体目录里按候选顺序找第一个能加载的——
      Windows 上是 simhei.ttf、Deng.ttf、msyh.ttc、simsun.ttc；
      Linux 与国产 OS 上优先文泉驿（wqy-zenhei.ttc、wqy-microhei.ttc）。
      都找不到则回退到内置点阵字体（中文显示为方框）。
      支持 TrueType 轮廓的 .ttf 与 .ttc（取第一个能用的 face），以及 CFF/CID-keyed CFF
      轮廓的 .otf；中文 CFF 字体（Noto CJK、思源黑体）的真机显示仍待国产 OS 验证。

离屏渲染：open 的 --out 沿用 render 的约定；不指定时用目标文件的 .png 同名文件。
窗口操作：←→ 按钮后退/前进、R 刷新、H 首页；
        点击地址栏聚焦并输入路径或网址，回车打开；
        Esc 或点击页面内容区退出编辑；Ctrl+L 清空地址栏并聚焦。
快捷键：Alt+←/→ 前进后退、F5 刷新、Alt+Home 首页；
        ↑↓ 滚动、PgUp/PgDn 翻页、Home/End 到顶/底、Esc 退出。
";

/// 解析后的命令行选项。
struct Options {
    command: String,
    /// 位置参数（文件路径或 URL）的原文。
    target: Option<String>,
    width: u32,
    height: u32,
    out: Option<PathBuf>,
    full: bool,
    font: Option<PathBuf>,
    /// `open` 的显式离屏开关。
    headless: bool,
    /// 页面脚本引擎；只有 `boa` 会启动脚本进程。
    engine: String,
    /// 是否禁用页面脚本。
    no_js: bool,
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

/// 命令行子命令全集。四条老命令在前，后面是各自带参数体系的新命令。
const COMMANDS: [&str; 10] = [
    "open", "render", "dom", "layout", "task", "taskcenter", "ipc", "webapi", "kb", "api",
];

/// 是不是「浏览器入口」——可执行文件叫 `zhulong-browser` 或 `烛龙浏览器.exe`。
///
/// 双击 exe 时没有子命令，用户期望直接看到页面而不是用法说明；
/// 这类入口把首参当成地址，自动补一个 `open`。`zhulong.exe` 的行为不变。
fn is_browser_entry() -> bool {
    let Some(stem) = std::env::current_exe()
        .ok()
        .and_then(|path| path.file_stem().map(|s| s.to_string_lossy().into_owned()))
    else {
        return false;
    };
    stem.to_ascii_lowercase().contains("browser") || stem.contains("烛龙浏览器")
}

fn run() -> Result<(), String> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let browser_entry = is_browser_entry();
    if browser_entry
        && (args.is_empty() || !COMMANDS.contains(&args[0].as_str()))
        && !args.first().is_some_and(|arg| arg.starts_with('-'))
    {
        args.insert(0, "open".to_string());
    }
    let Some((command, rest)) = args.split_first() else {
        print!("{USAGE}");
        return Ok(());
    };
    if ["--help", "-h", "help"].contains(&command.as_str()) {
        print!("{USAGE}");
        return Ok(());
    }
    if !COMMANDS.contains(&command.as_str()) {
        return Err(format!("未知命令 {command}"));
    }
    // 新命令使用自己的参数体系；四条老命令的解析路径一字未改（T-02）。
    if command == "task" {
        return task_cmd::run(rest);
    }
    if command == "taskcenter" {
        return taskcenter_app::run(rest);
    }
    // M7 批次 C：知识库只读命令。
    if command == "kb" {
        return kb_cmd::run(rest);
    }
    // M8 批次 B：本地 API 服务（stdio JSON Lines / 本机回环 TCP）。
    if command == "api" {
        return api_cmd::run(rest);
    }
    // M6 P1：两个只读文本命令，既有命令输出完全不变。
    if command == "ipc" {
        return ipc_cmd::run(rest);
    }
    if command == "webapi" {
        return webapi_cmd::run(rest);
    }
    let options = parse_args(command, rest)?;
    let location = match options.target.clone() {
        // 浏览器入口按地址栏口径解析：`烛龙浏览器.exe www.baidu.com` 也能开。
        Some(text) if browser_entry => zhulong::resolve_address_input(&text),
        Some(text) => zhulong::resolve_target(&text),
        None if options.command == "open" => Location::File(zhulong::default_home()),
        None => return Err("请指定要打开的 HTML 文件".to_string()),
    };
    // 本地文件要检查存在；URL 不检查。
    if let Location::File(path) = &location {
        if path.as_os_str().is_empty() {
            return Err("请指定要打开的 HTML 文件".to_string());
        }
        if !path.is_file() {
            return Err(format!("文件不存在：{}", path.display()));
        }
    }
    let width = options.width;
    let height = options.height;
    // 字体只解析一次，布局与绘制共用同一个引擎
    let choice: TextEngineChoice = resolve_text_engine(options.font.as_deref())?;
    if let Some(note) = &choice.note {
        eprintln!("zhulong：{note}");
    }
    match options.command.as_str() {
        "open" => {
            // 页面脚本写回后的 DOM：有它就按它渲染，没有就退回原来的读文件路径。
            let mut scripted_dom = None;
            if options.engine == "boa" && !options.no_js {
                if let Location::File(path) = &location {
                    let html = std::fs::read(path)
                        .map_err(|error| format!("无法读取页面以收集脚本：{error}"))?;
                    let script_options = ScriptRunOptions {
                        engine: options.engine.clone(),
                        no_js: options.no_js,
                        timeout: std::time::Duration::from_secs(10),
                    };
                    let run = run_page_scripts_with_dom(&html, &script_options)?;
                    eprintln!(
                        "zhulong：已处理 {} 段页面脚本（失败 {} 段，跳过 {} 段）",
                        run.report.segments, run.report.failed, run.report.skipped
                    );
                    scripted_dom = run.dom;
                } else {
                    eprintln!("zhulong：当前地址暂不执行页面脚本，仅本地文件支持该选项");
                }
            }
            // 窗口里的地址栏和链接都可能去网络，所以本地页也带一个会话；
            // 只有明确离屏渲染、且目标就是本地文件时才省掉这次初始化。
            let session = (!options.headless || location.is_url()).then(zhulong::Session::new);
            let outcome = match scripted_dom {
                Some(dom) => {
                    // 解析器只借用 session 一小会儿：建完页面就释放，好把 session 交给窗口循环。
                    let page = {
                        let resolve = zhulong::stylesheet_resolver(&location, session.as_ref());
                        zhulong::page_from_dom_with_css_for_window(
                            dom,
                            width,
                            height,
                            choice.engine.as_ref(),
                            &resolve,
                        )
                    };
                    zhulong::run_windows_page_or_headless(
                        page,
                        &location,
                        width,
                        height,
                        choice.engine.as_ref(),
                        session,
                        options.headless,
                        options.out.as_deref(),
                    )?
                }
                None => zhulong::run_windows_or_headless_at(
                    &location,
                    width,
                    height,
                    choice.engine.as_ref(),
                    session,
                    options.headless,
                    options.out.as_deref(),
                )?,
            };
            if let zhulong::OpenOutcome::Headless { path, reason } = outcome {
                println!("{}", zhulong::headless_notice(reason, &path));
            }
            Ok(())
        }
        "render" => render(&location, &options, &choice),
        "dom" => {
            // E05：DOM 只依赖解析与样式，走 L0 路径即可；布局不触碰 DOM，
            // 因此输出与原先经 Page 的路径逐字节一致，但不付布局与绘制的代价。
            let Location::File(path) = &location else {
                return Err(format!("这个命令暂不支持 URL（只支持本地文件）：{}", location.display()));
            };
            let bytes = std::fs::read(path).map_err(|e| format!("无法读取 {}：{e}", path.display()))?;
            let styled = zl_engine::StyledDocument::load(&bytes, zhulong::viewport(width, height));
            println!("{:?}", styled.dom());
            Ok(())
        }
        "layout" => {
            let page = load_local(&location, width, height, choice.engine.as_ref())?;
            println!("{}", page.layout());
            Ok(())
        }
        _ => unreachable!("命令已在上面校验过"),
    }
}

/// 只支持本地文件的命令（`render` / `dom` / `layout`）用的加载入口。
fn load_local(
    location: &Location,
    width: u32,
    height: u32,
    text: &dyn zl_text::TextEngine,
) -> Result<zl_engine::Page, String> {
    match location {
        Location::File(path) => load_file(path, width, height, text),
        Location::Url(url) => Err(format!("这个命令暂不支持 URL（只支持本地文件）：{url}")),
    }
}

/// `render` 的加载入口：`--engine boa` 时先执行页面脚本，再按写回后的 DOM 建页面。
///
/// 没有脚本进程、脚本没有改动 DOM 或用的是 `stub` 引擎时，与 [`load_local`] 完全同路。
fn load_for_render(
    location: &Location,
    options: &Options,
    text: &dyn zl_text::TextEngine,
) -> Result<zl_engine::Page, String> {
    let Location::File(path) = location else {
        return load_local(location, options.width, options.height, text);
    };
    if options.engine != "boa" || options.no_js {
        return load_local(location, options.width, options.height, text);
    }
    let html = std::fs::read(path).map_err(|error| format!("无法读取页面以收集脚本：{error}"))?;
    let script_options = ScriptRunOptions {
        engine: options.engine.clone(),
        no_js: options.no_js,
        timeout: std::time::Duration::from_secs(10),
    };
    let run = run_page_scripts_with_dom(&html, &script_options)?;
    eprintln!(
        "zhulong：已处理 {} 段页面脚本（失败 {} 段，跳过 {} 段）",
        run.report.segments, run.report.failed, run.report.skipped
    );
    match run.dom {
        Some(dom) => Ok(zl_engine::Page::from_dom(
            dom,
            zhulong::viewport(options.width, options.height),
            text,
        )),
        None => load_local(location, options.width, options.height, text),
    }
}

fn parse_args(command: &str, rest: &[String]) -> Result<Options, String> {
    let mut options = Options { command: command.to_string(), target: None, width: DEFAULT_WIDTH, height: DEFAULT_HEIGHT, out: None, full: false, font: None, headless: false, engine: "stub".to_string(), no_js: false };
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
            "--headless" => options.headless = true,
            "--font" => options.font = Some(PathBuf::from(value()?)),
            "--engine" => {
                let engine = value()?;
                if !["stub", "fake", "boa"].contains(&engine.as_str()) {
                    return Err(format!("未知引擎「{engine}」：仅支持 stub|fake|boa"));
                }
                options.engine = engine;
            }
            "--no-js" => options.no_js = true,
            _ if arg.starts_with('-') => return Err(format!("未知选项 {arg}")),
            _ if options.target.is_none() => options.target = Some(arg.to_string()),
            _ => return Err(format!("多余的参数 {arg}")),
        }
        i += 1;
    }
    Ok(options)
}

fn render(location: &Location, options: &Options, choice: &TextEngineChoice) -> Result<(), String> {
    let started = Instant::now();
    let text = choice.engine.as_ref();
    let page = load_for_render(location, options, text)?;
    let canvas = if options.full {
        page.snapshot(text)
    } else {
        let mut canvas = zl_paint::Canvas::new(options.width as usize, options.height as usize);
        page.paint(&mut canvas, (0.0, 0.0), text, zhulong::BACKGROUND);
        canvas
    };
    let elapsed = started.elapsed();
    let out = options.out.clone().unwrap_or_else(|| match location {
        Location::File(file) => file.with_extension("png"),
        Location::Url(url) => PathBuf::from(url).with_extension("png"),
    });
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
