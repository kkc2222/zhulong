//! Zhulong（烛龙）内核的可复用外壳：一个最小浏览器窗口，以及字体的选择与加载。

#![forbid(unsafe_code)]
#![warn(missing_docs)]

use std::path::{Path, PathBuf};

use zl_css::BorderStyle;
use zl_engine::Page;
use zl_geom::{Color, Edges, Rect};
use zl_paint::{draw_border, Canvas};
use zl_platform::{Cursor, Event, Key, Window};
use zl_text::{BitmapFont, PixelSink, SharedTextEngine, TextEngine, TrueTypeFont};

/// 渲染背景色：白。
pub const BACKGROUND: Color = Color::WHITE;

/// 默认视口宽度（CSS 像素）。
pub const DEFAULT_WIDTH: u32 = 1024;
/// 默认视口高度（CSS 像素）。
pub const DEFAULT_HEIGHT: u32 = 720;

/// 没有指定 `--font` 时，按这个顺序在系统字体目录里找第一个能加载的文件。
///
/// 前五个是 Windows 自带的（`simhei` 是黑体，中文页面在 Windows 上首选它）；
/// 后面是 Linux / 国产 OS 与 macOS 上常见的开源字体，Linux 上优先 Noto 与文泉驿。
/// 都是 TrueType 轮廓（CFF 轮廓的 `.otf` 加载不了，会被自动跳过），
/// 带 CJK 或至少覆盖 Latin，所以中文页面在多数机器上不再是方框。
///
/// 注意：字体文件只在运行时读取，仓库里没有任何系统字体的拷贝。
pub const FONT_CANDIDATES: &[&str] = &[
    // Windows 自带。
    "simhei.ttf",
    "Deng.ttf",
    "msyh.ttc",
    "simsun.ttc",
    "arial.ttf",
    "Arial Unicode.ttf",
    // Linux / 国产 OS 常见：Noto、思源黑体、文泉驿。
    "NotoSansCJK-Regular.ttc",
    "NotoSerifCJK-Regular.ttc",
    "SourceHanSansSC-Regular.otf",
    "wqy-microhei.ttc",
    "wqy-zenhei.ttc",
    // 其余的拉丁字体兜底。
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

/// 系统字体目录（按优先级）。
///
/// 按平台分支，全部用跨平台的 `std::path` 拼路径，不出现任何盘符字面量：
///
/// - **Windows**：`%WINDIR%\Fonts`、`%LOCALAPPDATA%\Microsoft\Windows\Fonts`；
/// - **Linux 与国产 OS**（统信 UOS、麒麟 Kylin、openEuler、Anolis、Deepin 等
///   都是 Linux 内核）：`/usr/share/fonts`、`/usr/local/share/fonts`、
///   `~/.fonts`、`~/.local/share/fonts`；
/// - **macOS**：`/System/Library/Fonts`、`/Library/Fonts`。
///
/// 环境变量缺失时对应的目录会被跳过，不会退回到硬编码的盘符路径。
pub fn system_font_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();

    #[cfg(target_os = "windows")]
    {
        if let Some(windir) = std::env::var_os("WINDIR").or_else(|| std::env::var_os("SystemRoot")) {
            dirs.push(Path::new(&windir).join("Fonts"));
        }
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            dirs.push(Path::new(&local).join("Microsoft").join("Windows").join("Fonts"));
        }
    }

    #[cfg(target_os = "macos")]
    {
        dirs.push(PathBuf::from("/System/Library/Fonts"));
        dirs.push(PathBuf::from("/Library/Fonts"));
    }

    // Linux 与其他 Unix（含统信、麒麟、openEuler 等国产发行版）。
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        dirs.push(PathBuf::from("/usr/share/fonts"));
        dirs.push(PathBuf::from("/usr/local/share/fonts"));
        if let Some(home) = std::env::var_os("HOME") {
            dirs.push(Path::new(&home).join(".fonts"));
            dirs.push(Path::new(&home).join(".local").join("share").join("fonts"));
        }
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
/// 路径完全交给 `std::fs` 处理，不做任何盘符或分隔符假设，
/// 因此 Linux、国产 OS 与 macOS 上的相对路径同样能用。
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

/// 工具栏高度（CSS 像素）。网页视口从这行以下开始。
pub const TOOLBAR_HEIGHT: u32 = 48;
const BUTTON_X0: f32 = 8.0;
const BUTTON_Y: f32 = 8.0;
const BUTTON_W: f32 = 46.0;
const BUTTON_H: f32 = 32.0;
const BUTTON_GAP: f32 = 4.0;
const BUTTON_LABELS: [&str; 4] = ["< 后退", "> 前进", "R 刷新", "H 首页"];
const HISTORY_LIMIT: usize = 100;

/// 工具栏按钮。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolbarButton {
    /// 后退。
    Back,
    /// 前进。
    Forward,
    /// 刷新。
    Reload,
    /// 首页。
    Home,
}

impl ToolbarButton {
    /// 按钮在工具栏里的下标。
    pub fn index(self) -> usize {
        match self {
            ToolbarButton::Back => 0,
            ToolbarButton::Forward => 1,
            ToolbarButton::Reload => 2,
            ToolbarButton::Home => 3,
        }
    }

    /// 按钮矩形（窗口坐标）。
    pub fn rect(self) -> zl_geom::Rect {
        zl_geom::Rect::new(BUTTON_X0 + self.index() as f32 * (BUTTON_W + BUTTON_GAP), BUTTON_Y, BUTTON_W, BUTTON_H)
    }
}

/// 键盘事件的处理结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellCommand {
    /// 不需要重新绘制。
    None,
    /// 需要重新绘制。
    Repaint,
    /// 退出程序。
    Quit,
}

/// `zhulong open` 不带文件名时打开的页面。
///
/// 先看当前目录下有没有 `examples/index.html`，没有就退回仓库里的那一份；
/// 两处都用 `Path::join` 拼，不假设任何分隔符。
pub fn default_home() -> PathBuf {
    let local = PathBuf::from("examples").join("index.html");
    if local.is_file() {
        return local;
    }
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/index.html")
}

/// 点击链接后要去哪里。
pub enum Resolved {
    /// 本地文件。
    Local(PathBuf),
    /// 需要网络的地址。
    Remote,
}

/// 把 `href` 相对当前页面解析成本地路径；`http(s)` 等协议保持为远程。
///
/// 全程用 `std::path` 拼路径，不假设任何盘符或分隔符：
/// `href` 里的片段（`#...`）与查询（`?...`）会被去掉，
/// 剩下的部分按相对于当前文件所在目录来解析。
pub fn resolve_link(current: &Path, href: &str) -> Resolved {
    let lower = href.to_ascii_lowercase();
    if lower.starts_with("http:") || lower.starts_with("https:") || lower.starts_with("//") || lower.starts_with("javascript:") || href.starts_with('#') {
        return Resolved::Remote;
    }
    let base = current.parent().unwrap_or_else(|| Path::new("."));
    let target = href.split(['#', '?']).next().unwrap_or("");
    if target.is_empty() {
        return Resolved::Local(base.to_path_buf());
    }
    Resolved::Local(base.join(target))
}

/// 一个带工具栏、历史栈与滚动位置的浏览器外壳。
///
/// 所有状态都在 Rust 侧；窗口层只负责投递事件与把 [`BrowserShell::render`] 的画布贴到屏幕。
pub struct BrowserShell {
    page: Page,
    path: PathBuf,
    history: Vec<PathBuf>,
    index: usize,
    scroll: (f32, f32),
    width: u32,
    height: u32,
    status: Option<String>,
}

impl BrowserShell {
    /// 打开一个页面并建立只有一条记录的历史栈。
    pub fn open(path: &Path, width: u32, height: u32, text: &dyn TextEngine) -> Result<BrowserShell, String> {
        let page = load_file(path, width, content_height(height), text)?;
        Ok(BrowserShell {
            page,
            path: path.to_path_buf(),
            history: vec![path.to_path_buf()],
            index: 0,
            scroll: (0.0, 0.0),
            width,
            height,
            status: None,
        })
    }

    /// 当前页面。
    pub fn page(&self) -> &Page {
        &self.page
    }

    /// 当前页面路径。
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// 窗口标题。
    pub fn title(&self) -> String {
        format!("烛龙浏览器 — {}", title_of(&self.page, &self.path))
    }

    /// 当前滚动位置。
    pub fn scroll(&self) -> (f32, f32) {
        self.scroll
    }

    /// 工具栏上的提示语。
    pub fn status(&self) -> Option<&str> {
        self.status.as_deref()
    }

    /// 能否后退 / 前进（用于绘制灰掉的按钮）。
    pub fn history_flags(&self) -> (bool, bool) {
        (self.index > 0, self.index + 1 < self.history.len())
    }

    /// 工具栏按钮命中测试。
    pub fn button_at(&self, x: f32, y: f32) -> Option<ToolbarButton> {
        if y < 0.0 || y >= TOOLBAR_HEIGHT as f32 {
            return None;
        }
        [ToolbarButton::Back, ToolbarButton::Forward, ToolbarButton::Reload, ToolbarButton::Home]
            .into_iter()
            .find(|b| {
                let r = b.rect();
                x >= r.x && x < r.right() && y >= r.y && y < r.bottom()
            })
    }

    /// 窗口尺寸变化：网页视口高度扣掉工具栏。
    pub fn resize(&mut self, width: u32, height: u32, text: &dyn TextEngine) {
        if width == 0 || height == 0 {
            return;
        }
        self.width = width;
        self.height = height;
        self.page.set_viewport(viewport(width, content_height(height)), text);
        self.scroll = self.page.clamp_scroll(self.scroll);
    }

    /// 鼠标滚轮：只作用于内容区。
    pub fn wheel(&mut self, delta: i32) -> bool {
        self.scroll.1 -= delta as f32;
        let clamped = self.page.clamp_scroll(self.scroll);
        let changed = clamped != self.scroll;
        self.scroll = clamped;
        changed
    }

    /// 键盘滚动与快捷键。
    pub fn key(&mut self, key: Key, text: &dyn TextEngine) -> ShellCommand {
        match key {
            Key::Escape => ShellCommand::Quit,
            Key::Back => {
                self.go_back(text);
                ShellCommand::Repaint
            }
            Key::Forward => {
                self.go_forward(text);
                ShellCommand::Repaint
            }
            Key::Reload => {
                self.reload(text);
                ShellCommand::Repaint
            }
            Key::HomePage => {
                self.home(text);
                ShellCommand::Repaint
            }
            Key::Down => self.scroll_by(40.0),
            Key::Up => self.scroll_by(-40.0),
            Key::PageDown => self.scroll_by(self.page.viewport().height * 0.8),
            Key::PageUp => self.scroll_by(-self.page.viewport().height * 0.8),
            Key::Home => {
                self.scroll.1 = 0.0;
                self.scroll = self.page.clamp_scroll(self.scroll);
                ShellCommand::Repaint
            }
            Key::End => {
                self.scroll.1 = f32::INFINITY;
                self.scroll = self.page.clamp_scroll(self.scroll);
                ShellCommand::Repaint
            }
        }
    }

    fn scroll_by(&mut self, dy: f32) -> ShellCommand {
        self.scroll.1 += dy;
        self.scroll = self.page.clamp_scroll(self.scroll);
        ShellCommand::Repaint
    }

    /// 鼠标按下：先判工具栏，再判网页链接。返回是否需要重绘。
    pub fn mouse_down(&mut self, x: f32, y: f32, text: &dyn TextEngine) -> bool {
        if let Some(button) = self.button_at(x, y) {
            match button {
                ToolbarButton::Back => self.go_back(text),
                ToolbarButton::Forward => self.go_forward(text),
                ToolbarButton::Reload => self.reload(text),
                ToolbarButton::Home => self.home(text),
            }
            return true;
        }
        if y < TOOLBAR_HEIGHT as f32 {
            return false;
        }
        let href = self.page.link_at(x, y - TOOLBAR_HEIGHT as f32, self.scroll);
        let Some(href) = href else { return false };
        match resolve_link(&self.path, &href) {
            Resolved::Local(target) => {
                self.navigate(&target, text, true);
                true
            }
            Resolved::Remote => {
                self.status = Some(format!("暂不支持网络，无法打开 {href}"));
                true
            }
        }
    }

    /// 鼠标悬停处是否应该显示手形指针。
    pub fn is_hand_cursor(&self, x: f32, y: f32) -> bool {
        if self.button_at(x, y).is_some() {
            return true;
        }
        if y < TOOLBAR_HEIGHT as f32 {
            return false;
        }
        self.page.link_at(x, y - TOOLBAR_HEIGHT as f32, self.scroll).is_some()
    }

    /// 打开新页面并压入历史栈（最多 100 条）。
    pub fn navigate(&mut self, target: &Path, text: &dyn TextEngine, push: bool) {
        let Ok(page) = load_file(target, self.width, content_height(self.height), text) else {
            self.status = Some(format!("无法打开 {}", target.display()));
            return;
        };
        if push {
            self.history.truncate(self.index + 1);
            self.history.push(target.to_path_buf());
            if self.history.len() > HISTORY_LIMIT {
                self.history.remove(0);
            }
            self.index = self.history.len() - 1;
        }
        self.path = target.to_path_buf();
        self.page = page;
        self.scroll = (0.0, 0.0);
        self.status = None;
    }

    /// 后退。
    pub fn go_back(&mut self, text: &dyn TextEngine) {
        if self.index == 0 {
            return;
        }
        self.index -= 1;
        let target = self.history[self.index].clone();
        self.navigate(&target, text, false);
    }

    /// 前进。
    pub fn go_forward(&mut self, text: &dyn TextEngine) {
        if self.index + 1 >= self.history.len() {
            return;
        }
        self.index += 1;
        let target = self.history[self.index].clone();
        self.navigate(&target, text, false);
    }

    /// 刷新当前页。
    pub fn reload(&mut self, text: &dyn TextEngine) {
        let target = self.path.clone();
        self.navigate(&target, text, false);
    }

    /// 回到中文首页。
    pub fn home(&mut self, text: &dyn TextEngine) {
        let home = default_home();
        self.navigate(&home, text, true);
    }

    /// 把工具栏与网页内容合成一张完整画布，方便窗口上屏与截图复用。
    pub fn render(&self, text: &dyn TextEngine) -> Canvas {
        shell_canvas(
            &self.page,
            &self.path,
            self.scroll,
            self.width,
            self.height,
            text,
            self.status.as_deref(),
            self.history_flags(),
        )
    }
}

fn content_height(height: u32) -> u32 {
    height.saturating_sub(TOOLBAR_HEIGHT)
}

fn title_of(page: &Page, path: &Path) -> String {
    page.title().unwrap_or_else(|| path.file_name().map_or("Zhulong".to_string(), |n| n.to_string_lossy().into_owned()))
}

/// 把标题/地址栏文字裁到给定宽度以内。
fn fit_text(text: &str, text_engine: &dyn TextEngine, size: f32, max_width: f32) -> String {
    if text_engine.advance(text, size) <= max_width {
        return text.to_string();
    }
    let mut out = String::new();
    for ch in text.chars() {
        let candidate = format!("{out}{ch}…");
        if text_engine.advance(&candidate, size) > max_width {
            break;
        }
        out.push(ch);
    }
    format!("{out}…")
}

/// 把工具栏与网页内容合成一张画布（可脱离窗口用于截图与回归测试）。
// 这是纯绘制函数：页面、路径、滚动、窗口尺寸与工具条状态都是平铺的输入。
#[allow(clippy::too_many_arguments)]
pub fn shell_canvas(
    page: &Page,
    path: &Path,
    scroll: (f32, f32),
    width: u32,
    height: u32,
    text: &dyn TextEngine,
    status: Option<&str>,
    history_flags: (bool, bool),
) -> Canvas {
    let mut canvas = Canvas::new(width as usize, height as usize);
    canvas.fill(Color::WHITE);
    let content_h = content_height(height);
    if content_h > 0 {
        let mut content = Canvas::new(width as usize, content_h as usize);
        page.paint(&mut content, scroll, text, BACKGROUND);
        canvas.blit_canvas(&content, 0, TOOLBAR_HEIGHT as i32);
    }
    // 工具栏底色与分隔线
    canvas.fill_rect(0.0, 0.0, width as f32, TOOLBAR_HEIGHT as f32, Color::rgb8(242, 242, 242));
    canvas.fill_rect(0.0, TOOLBAR_HEIGHT as f32 - 1.0, width as f32, 1.0, Color::rgb8(170, 170, 170));
    for (i, label) in BUTTON_LABELS.iter().enumerate() {
        let button = match i {
            0 => ToolbarButton::Back,
            1 => ToolbarButton::Forward,
            2 => ToolbarButton::Reload,
            _ => ToolbarButton::Home,
        };
        let r = button.rect();
        let enabled = match button {
            ToolbarButton::Back => history_flags.0,
            ToolbarButton::Forward => history_flags.1,
            _ => true,
        };
        let bg = if enabled { Color::rgb8(226, 226, 226) } else { Color::rgb8(206, 206, 206) };
        canvas.fill_rect(r.x, r.y, r.width, r.height, bg);
        draw_border(&mut canvas, r, Edges::all(1.0), Edges::all(BorderStyle::Solid), Edges::all(Color::rgb8(140, 140, 140)));
        let ink = if enabled { Color::rgb8(30, 30, 30) } else { Color::rgb8(140, 140, 140) };
        text.draw(&mut canvas, label, r.x + 6.0, r.y + 21.0, 12.0, ink);
    }
    // 地址栏：优先显示提示语，否则显示「标题 — 路径」
    let bar_x = BUTTON_X0 + 4.0 * (BUTTON_W + BUTTON_GAP) + 4.0;
    let bar = Rect::new(bar_x, BUTTON_Y, (width as f32 - bar_x - 8.0).max(1.0), BUTTON_H);
    canvas.fill_rect(bar.x, bar.y, bar.width, bar.height, Color::WHITE);
    draw_border(&mut canvas, bar, Edges::all(1.0), Edges::all(BorderStyle::Solid), Edges::all(Color::rgb8(160, 160, 160)));
    let label = match status {
        Some(s) => format!("提示：{s}"),
        None => format!("{} — {}", title_of(page, path), path.display()),
    };
    let ink = if status.is_some() { Color::rgb8(180, 60, 40) } else { Color::rgb8(40, 40, 40) };
    let shown = fit_text(&label, text, 13.0, bar.width - 12.0);
    text.draw(&mut canvas, &shown, bar.x + 6.0, bar.y + 21.0, 13.0, ink);
    canvas
}

/// 打开一个带工具栏的浏览器窗口，直到用户关闭窗口。
pub fn run_window(path: &Path, width: u32, height: u32, text: &dyn TextEngine) -> Result<(), String> {
    let mut shell = BrowserShell::open(path, width, height, text)?;
    let mut window = Window::open(&shell.title(), width, height)?;
    let mut cursor_state = Cursor::Arrow;
    window.present(&shell.render(text));
    while let Some(event) = window.poll_event() {
        let mut repaint = false;
        match event {
            Event::Resize { width, height } => {
                if width == 0 || height == 0 {
                    continue;
                }
                shell.resize(width, height, text);
                repaint = true;
            }
            Event::MouseWheel { delta } => repaint = shell.wheel(delta),
            Event::MouseMove { x, y } => {
                let cursor = if shell.is_hand_cursor(x, y) { Cursor::Hand } else { Cursor::Arrow };
                if cursor != cursor_state {
                    window.set_cursor(cursor);
                    cursor_state = cursor;
                }
                continue;
            }
            Event::MouseDown { x, y } => repaint = shell.mouse_down(x, y, text),
            Event::Key(key) => match shell.key(key, text) {
                ShellCommand::Quit => break,
                ShellCommand::Repaint => repaint = true,
                ShellCommand::None => {}
            },
        }
        if repaint {
            window.set_title(&shell.title());
            window.present(&shell.render(text));
        }
    }
    Ok(())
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
