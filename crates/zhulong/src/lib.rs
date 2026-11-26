//! Zhulong（烛龙）内核的可复用外壳：一个最小浏览器窗口，以及字体的选择与加载。

#![forbid(unsafe_code)]
#![warn(missing_docs)]

use std::path::{Path, PathBuf};

use zl_engine::Page;
use zl_geom::Color;
use zl_paint::Canvas;
use zl_platform::{Cursor, Event, Key, Window};
use zl_text::{BitmapFont, SharedTextEngine, TextEngine, TrueTypeFont};

/// 渲染背景色：白。
pub const BACKGROUND: Color = Color::WHITE;

/// 默认视口宽度（CSS 像素）。
pub const DEFAULT_WIDTH: u32 = 1024;
/// 默认视口高度（CSS 像素）。
pub const DEFAULT_HEIGHT: u32 = 720;

/// 没有指定 `--font` 时，按这个顺序在系统字体目录里找第一个能加载的文件。
///
/// 前五个是 Windows 自带的；后面几个是 Linux / macOS 常见的开源字体。
/// 都是 TrueType 轮廓（CFF 的 `.otf` 不支持），带 CJK 或至少覆盖 Latin，
/// 所以中文页面在多数机器上不再是方框。
pub const FONT_CANDIDATES: &[&str] = &[
    "simhei.ttf",
    "Deng.ttf",
    "msyh.ttc",
    "simsun.ttc",
    "arial.ttf",
    "Arial Unicode.ttf",
    "NotoSansCJK-Regular.ttc",
    "wqy-microhei.ttc",
    "wqy-zenhei.ttc",
    "DejaVuSans.ttf",
    "LiberationSans-Regular.ttf",
];

/// 选定的文本引擎，以及它是怎么来的。
#[derive(Clone)]
pub struct TextEngineChoice {
    /// 布局与绘制共用的引擎。
    pub engine: SharedTextEngine,
    /// 实际加载的字体文件；回退到点阵字体时为 `None`。
    pub font_path: Option<PathBuf>,
    /// 需要提示用户的事情（例如回退到了点阵字体）。
    pub note: Option<String>,
}

impl TextEngineChoice {
    /// 一行描述，用于命令行输出。
    pub fn describe(&self) -> String {
        match &self.font_path {
            Some(path) => format!("字体 {}", path.display()),
            None => "内置 5×7 点阵字体（仅 ASCII）".to_string(),
        }
    }
}

/// 系统字体目录（按优先级）：`%WINDIR%\Fonts`，然后是 Linux 与 macOS 的常见位置。
pub fn system_font_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let windir = std::env::var("WINDIR").or_else(|_| std::env::var("SystemRoot")).unwrap_or_else(|_| "C:\\Windows".to_string());
    dirs.push(Path::new(&windir).join("Fonts"));
    for dir in ["/usr/share/fonts", "/usr/local/share/fonts", "/Library/Fonts", "/System/Library/Fonts"] {
        dirs.push(PathBuf::from(dir));
    }
    if let Some(home) = std::env::var_os("HOME") {
        dirs.push(PathBuf::from(&home).join(".fonts"));
    }
    dirs
}

/// 加载一个字体文件（TTF 或 TTC 的任意 face）。失败时返回带路径与原因的中文说明。
pub fn load_font(path: &Path) -> Result<SharedTextEngine, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("无法读取字体文件 {}：{e}", path.display()))?;
    let context = || format!("无法加载字体 {}：", path.display());
    let faces = TrueTypeFont::face_count(&bytes).map_err(|e| format!("{}{e}", context()))?;
    let mut first_error: Option<zl_text::FontError> = None;
    for index in 0..faces {
        match TrueTypeFont::from_face(bytes.clone().into(), index) {
            Ok(font) => return Ok(std::sync::Arc::new(font) as SharedTextEngine),
            Err(e) => first_error.get_or_insert(e),
        };
    }
    // TTC 里每个 face 都加载失败（例如全是 CFF 轮廓）：给出第一个原因
    Err(match first_error {
        Some(e) => format!("{}{e}", context()),
        None => format!("{}文件里没有任何 face", context()),
    })
}

/// 决定用哪个文本引擎。
///
/// - 指定了 `path`：必须能加载，否则返回错误（用户明确给了文件，不该悄悄换别的）。
/// - 没指定：按 [`FONT_CANDIDATES`] 在系统字体目录里找第一个能加载的；
///   都找不到则回退到 [`BitmapFont`]，并在 `note` 里说明。
pub fn resolve_text_engine(path: Option<&Path>) -> Result<TextEngineChoice, String> {
    if let Some(path) = path {
        let engine = load_font(path)?;
        return Ok(TextEngineChoice { engine, font_path: Some(path.to_path_buf()), note: None });
    }
    let mut tried = Vec::new();
    for dir in system_font_dirs() {
        for name in FONT_CANDIDATES {
            let candidate = dir.join(name);
            if !candidate.is_file() {
                continue;
            }
            match load_font(&candidate) {
                Ok(engine) => return Ok(TextEngineChoice { engine, font_path: Some(candidate), note: None }),
                Err(e) => tried.push(e),
            }
        }
    }
    let note = if tried.is_empty() {
        format!("系统字体目录里没有找到候选字体（{}），回退到内置点阵字体：中文将显示为方框，可用 --font 指定 .ttf 文件", FONT_CANDIDATES.join("、"))
    } else {
        format!("候选字体都无法加载（{}），回退到内置点阵字体：中文将显示为方框，可用 --font 指定 .ttf 文件", tried.join("；"))
    };
    Ok(TextEngineChoice { engine: std::sync::Arc::new(BitmapFont) as SharedTextEngine, font_path: None, note: Some(note) })
}

/// 从文件加载页面。文件不存在或不是 UTF-8 兼容字节时返回错误说明。
///
/// `text` 是布局与绘制共用的文本引擎，见 [`resolve_text_engine`]。
pub fn load_file(path: &Path, width: u32, height: u32, text: &dyn TextEngine) -> Result<Page, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("无法读取 {}：{e}", path.display()))?;
    Ok(Page::load(&bytes, viewport(width, height), text))
}

/// 当前目录下的视口。
pub fn viewport(width: u32, height: u32) -> zl_engine::Viewport {
    zl_engine::Viewport { width: width as f32, height: height as f32 }
}

/// 打开一个窗口显示本地 HTML 文件，直到用户关闭窗口。
///
/// 这是把内核各部分拼起来的参考实现：加载 → 事件循环 → 滚动 / 点击链接 → 重新绘制。
/// 不支持网络：点击 `http(s)` 链接只会给出提示。
pub fn run_window(path: &Path, width: u32, height: u32, text: &dyn TextEngine) -> Result<(), String> {
    let mut current = path.to_path_buf();
    let mut page = load_file(&current, width, height, text)?;
    let mut window = Window::open("Zhulong", width, height)?;
    window.set_title(&title_of(&page, &current));
    let mut canvas = Canvas::new(width as usize, height as usize);
    let mut scroll = (0.0, 0.0);
    let mut cursor_state = Cursor::Arrow;
    draw(&mut window, &mut canvas, &page, scroll, text);

    while let Some(event) = window.poll_event() {
        let mut needs_present = false;
        match event {
            Event::Resize { width, height } => {
                if width == 0 || height == 0 {
                    continue;
                }
                canvas = Canvas::new(width as usize, height as usize);
                page.set_viewport(viewport(width, height), text);
                scroll = page.clamp_scroll(scroll);
                needs_present = true;
            }
            Event::MouseWheel { delta } => {
                scroll.1 -= delta as f32;
                needs_present = true;
            }
            Event::Key(key) => match key {
                Key::Escape => break,
                Key::Down => scroll.1 += 40.0,
                Key::Up => scroll.1 -= 40.0,
                Key::PageDown => scroll.1 += page.viewport().height * 0.8,
                Key::PageUp => scroll.1 -= page.viewport().height * 0.8,
                Key::Home => scroll.1 = 0.0,
                Key::End => scroll.1 = f32::INFINITY,
            },
            Event::MouseMove { x, y } => {
                let cursor = if page.link_at(x, y, scroll).is_some() { Cursor::Hand } else { Cursor::Arrow };
                if cursor != cursor_state {
                    window.set_cursor(cursor);
                    cursor_state = cursor;
                }
                continue;
            }
            Event::MouseDown { x, y } => {
                if let Some(href) = page.link_at(x, y, scroll) {
                    match resolve_link(&current, &href) {
                        Resolved::Local(target) => match load_file(&target, canvas.width() as u32, canvas.height() as u32, text) {
                            Ok(new_page) => {
                                current = target;
                                page = new_page;
                                scroll = (0.0, 0.0);
                                window.set_title(&title_of(&page, &current));
                                needs_present = true;
                            }
                            Err(e) => eprintln!("zhulong：{e}"),
                        },
                        Resolved::Remote => eprintln!("zhulong：暂不支持网络，无法打开 {href}"),
                    }
                }
            }
        }
        if needs_present {
            scroll = page.clamp_scroll(scroll);
            draw(&mut window, &mut canvas, &page, scroll, text);
        }
    }
    Ok(())
}

fn draw(window: &mut Window, canvas: &mut Canvas, page: &Page, scroll: (f32, f32), text: &dyn TextEngine) {
    page.paint(canvas, scroll, text, BACKGROUND);
    window.present(canvas);
}

fn title_of(page: &Page, path: &Path) -> String {
    page.title().unwrap_or_else(|| path.file_name().map_or("Zhulong".to_string(), |n| n.to_string_lossy().into_owned()))
}

/// 点击链接后要去哪里。
enum Resolved {
    /// 本地文件。
    Local(PathBuf),
    /// 需要网络的地址。
    Remote,
}

fn resolve_link(current: &Path, href: &str) -> Resolved {
    let lower = href.to_ascii_lowercase();
    if lower.starts_with("http:") || lower.starts_with("https:") || lower.starts_with("//") || lower.starts_with("javascript:") || href.starts_with('#') {
        return Resolved::Remote;
    }
    let base = current.parent().unwrap_or(Path::new("."));
    Resolved::Local(base.join(href.split('#').next().unwrap_or(href)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_font_must_load() {
        assert!(load_font(Path::new("不存在的字体.ttf")).err().is_some_and(|e| e.contains("无法读取字体文件")));
        let not_font = std::env::temp_dir().join("zhulong-not-a-font.ttf");
        std::fs::write(&not_font, b"this is not a font at all").unwrap();
        let err = load_font(&not_font).err().unwrap_or_default();
        let _ = std::fs::remove_file(&not_font);
        assert!(err.contains("不是 TrueType/OpenType 字体"), "{err}");
        assert!(err.contains("zhulong-not-a-font.ttf"), "错误里带路径：{err}");
    }

    #[test]
    fn default_resolution_never_fails() {
        let choice = resolve_text_engine(None).expect("不指定字体时总能得到一个引擎");
        if choice.font_path.is_some() {
            assert!(choice.note.is_none());
            assert!(choice.describe().contains("字体 "));
        } else {
            assert!(choice.note.as_deref().is_some_and(|n| n.contains("点阵字体")));
        }
    }
}
