//! `zhulong taskcenter` 的外壳（E17 / N-M5-3）。
//!
//! 有桌面会话时开一个窗口展示任务中心；没有会话时自动降级为离屏 PNG，
//! **退出码 0**，这样服务器版国产 OS 上也能拿到任务中心画面。

use std::path::PathBuf;

use zl_kernel::Kernel;
use zl_platform::Window;
use zl_taskcenter::TaskCenterApp;

use crate::resolve_text_engine;

/// 命令用法。
pub const TASKCENTER_USAGE: &str = "\
zhulong taskcenter [--out 输出.png] [--font 字体.ttf]
                                                       打开任务中心窗口；无桌面会话时离屏渲染出 PNG
";

/// 运行任务中心命令。
pub fn run(args: &[String]) -> Result<(), String> {
    if args.iter().any(|item| item == "--help" || item == "-h" || item == "help") {
        print!("{TASKCENTER_USAGE}");
        return Ok(());
    }
    let mut out = None;
    let mut font = None;
    let mut index = 0;
    while index < args.len() {
        let (key, inline) = match args[index].split_once('=') {
            Some((left, right)) => (left.to_string(), Some(right.to_string())),
            None => (args[index].clone(), None),
        };
        let mut value = || -> Result<String, String> {
            if let Some(text) = inline.clone() {
                return Ok(text);
            }
            index += 1;
            args.get(index).cloned().ok_or_else(|| format!("{key} 需要一个值"))
        };
        match key.as_str() {
            "--out" => out = Some(PathBuf::from(value()?)),
            "--font" => font = Some(PathBuf::from(value()?)),
            other => return Err(format!("任务中心不支持选项「{other}」")),
        }
        index += 1;
    }
    let choice = resolve_text_engine(font.as_deref())?;
    if let Some(note) = &choice.note {
        eprintln!("zhulong：{note}");
    }
    let kernel = Kernel::new();
    let app = TaskCenterApp::new(&kernel);
    let canvas = app.canvas(choice.engine.as_ref());
    match Window::open("任务中心", zl_taskcenter::app::VIEWPORT.width as u32, zl_taskcenter::app::VIEWPORT.height as u32) {
        Ok(mut window) => {
            window.present(&canvas);
            println!("任务中心已在窗口中打开；按 Esc 可退出。");
        }
        Err(reason) => {
            let path = out.unwrap_or_else(|| {
                zl_platform::data_dir()
                    .map(|dir| dir.join("taskcenter.png"))
                    .unwrap_or_else(|_| PathBuf::from("taskcenter.png"))
            });
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|error| format!("无法创建 {}：{error}", parent.display()))?;
            }
            canvas.save_png(&path).map_err(|error| format!("无法写入 {}：{error}", path.display()))?;
            println!("{reason}；已降级为离屏渲染：{}", path.display());
        }
    }
    Ok(())
}
