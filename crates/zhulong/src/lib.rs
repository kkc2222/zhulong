//! Zhulong（烛龙）内核的可复用外壳：一个最小浏览器窗口，以及字体的选择与加载。

#![forbid(unsafe_code)]
#![warn(missing_docs)]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use zl_css::BorderStyle;
use zl_engine::Page;
use zl_geom::{Color, Edges, Rect};
use zl_kernel::{resolve_url, Kernel, LoadError, LoadedDocument, NetworkContextId};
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
/// 顺序是按「能不能真的渲染中文」排的，不是按名气排的：
///
/// - **Windows 自带字体排在最前**：`simhei.ttf`（黑体）是首选，中文页面在
///   Windows 上一直用它，渲染基线不能变；后面是 `Deng.ttf`、`msyh.ttc`、
///   `simsun.ttc` 与两个拉丁字体。
/// - **Linux / 国产 OS 优先文泉驿**：`wqy-microhei.ttc` 与 `wqy-zenhei.ttc`
///   都是 TrueType（glyf）轮廓，内核能直接用；`DroidSansFallbackFull.ttf`
///   同理。顺序与架构 §5.6.2 的 `FONT_CANDIDATES_LINUX` 一致。
/// - **Noto CJK 与思源黑体排在文泉驿之后**：它们多数是 CFF 轮廓（`OTTO`），
///   当前内核只支持 glyf 轮廓，会被跳过并记进提示里；等 CFF 支持（M3 的 P03）
///   落地之后，这一组才应该排到前面。
/// - 最后是两个拉丁字体兜底（没有中文字形）。
///
/// 注意：字体文件只在运行时读取，仓库里没有任何系统字体的拷贝。
pub const FONT_CANDIDATES: &[&str] = &[
    // Windows 自带：simhei 是黑体，中文页面的首选，渲染基线依赖它。
    "simhei.ttf",
    "Deng.ttf",
    "msyh.ttc",
    "simsun.ttc",
    "arial.ttf",
    "Arial Unicode.ttf",
    // Linux / 国产 OS：文泉驿与 Droid Sans Fallback 都是 TrueType 轮廓，
    // 能直接用，排在 Noto 与思源之前（顺序与架构 §5.6.2 的
    // `FONT_CANDIDATES_LINUX` 一致）。
    "wqy-microhei.ttc",
    "wqy-zenhei.ttc",
    "DroidSansFallbackFull.ttf",
    // Noto 与思源黑体：多为 CFF 轮廓，当前内核加载不了（等 M3 的 P03）。
    "NotoSansCJK-Regular.ttc",
    "NotoSerifCJK-Regular.ttc",
    "SourceHanSansSC-Regular.otf",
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

/// 字体加载失败的原因。
///
/// 分成三类是因为处置方式完全不同：
///
/// - [`FontLoadError::NotFound`]：文件都读不到——路径写错了、权限不对；
/// - [`FontLoadError::Unsupported`]：文件读到了，但内核不认识这种格式
///   （最典型的是 CFF 轮廓的 `OTTO` 字体）；
/// - [`FontLoadError::Invalid`]：文件是字体，但数据损坏或被截断。
///
/// 「没找到」与「格式不支持」必须能分开：前者是部署问题，后者是内核能力
/// 边界——在 Linux 上，前者说明机器上没装中文字体，后者说明装的是
/// Noto CJK、思源黑体这类 CFF 轮廓字体，而内核当前只支持 TrueType 轮廓。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FontLoadError {
    /// 读不到字体文件。
    NotFound {
        /// 字体路径。
        path: PathBuf,
        /// 底层原因。
        message: String,
    },
    /// 认识这种格式，但内核还不支持。
    Unsupported {
        /// 字体路径。
        path: PathBuf,
        /// 底层原因。
        message: String,
    },
    /// 文件是字体，但数据损坏或被截断。
    Invalid {
        /// 字体路径。
        path: PathBuf,
        /// 底层原因。
        message: String,
    },
}

impl std::fmt::Display for FontLoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound { path, message } => write!(f, "无法读取字体文件 {}：{message}", path.display()),
            Self::Unsupported { path, message } => write!(f, "无法加载字体 {}：{message}", path.display()),
            Self::Invalid { path, message } => write!(f, "无法加载字体 {}：{message}", path.display()),
        }
    }
}

impl std::error::Error for FontLoadError {}

impl FontLoadError {
    /// 这个错误是不是「内核还不支持这种格式」。
    pub fn is_unsupported(&self) -> bool {
        matches!(self, FontLoadError::Unsupported { .. })
    }
}

/// 把 `zl-text` 的字体错误翻译成 [`FontLoadError`]。
fn classify_font_error(path: &Path, error: zl_text::FontError) -> FontLoadError {
    let message = error.to_string();
    match error {
        zl_text::FontError::Unsupported(_) => FontLoadError::Unsupported { path: path.to_path_buf(), message },
        zl_text::FontError::Invalid(_) => FontLoadError::Invalid { path: path.to_path_buf(), message },
    }
}

/// 加载一个字体文件（TTF 或 TTC 的任意 face），返回带原因的错误。
///
/// 错误分三类（见 [`FontLoadError`]），调用方可以据此区分
/// 「没找到字体」与「找到了但内核不支持这种轮廓」。
pub fn load_font_detailed(path: &Path) -> Result<SharedTextEngine, FontLoadError> {
    let bytes = std::fs::read(path).map_err(|e| FontLoadError::NotFound {
        path: path.to_path_buf(),
        message: e.to_string(),
    })?;
    let faces = TrueTypeFont::face_count(&bytes).map_err(|e| classify_font_error(path, e))?;
    let mut first_error: Option<zl_text::FontError> = None;
    for index in 0..faces {
        match TrueTypeFont::from_face(bytes.clone().into(), index) {
            Ok(font) => return Ok(std::sync::Arc::new(font) as SharedTextEngine),
            Err(e) => {
                first_error.get_or_insert(e);
            }
        }
    }
    // TTC 里每个 face 都加载失败（例如全是 CFF 轮廓）：给出第一个原因
    Err(match first_error {
        Some(e) => classify_font_error(path, e),
        None => FontLoadError::Invalid {
            path: path.to_path_buf(),
            message: "文件里没有任何 face".to_string(),
        },
    })
}

/// 加载一个字体文件（TTF 或 TTC 的任意 face）。失败时返回带路径与原因的中文说明。
pub fn load_font(path: &Path) -> Result<SharedTextEngine, String> {
    load_font_detailed(path).map_err(|e| e.to_string())
}

/// 决定用哪个文本引擎。
///
/// - 指定了 `path`：必须能加载，否则返回错误（用户明确给了文件，不该悄悄换别的）。
/// - 没指定：按 [`FONT_CANDIDATES`] 在系统字体目录里找第一个能加载的；
///   都找不到则回退到 [`BitmapFont`]，并在 `note` 里说明**为什么**没找到：
///   是机器上压根没有候选字体，还是找到了但格式内核不支持（CFF 轮廓）。
pub fn resolve_text_engine(path: Option<&Path>) -> Result<TextEngineChoice, String> {
    if let Some(path) = path {
        let engine = load_font(path)?;
        return Ok(TextEngineChoice { engine, font_path: Some(path.to_path_buf()), note: None });
    }
    let mut tried: Vec<FontLoadError> = Vec::new();
    for dir in system_font_dirs() {
        for name in FONT_CANDIDATES {
            let candidate = dir.join(name);
            if !candidate.is_file() {
                continue;
            }
            match load_font_detailed(&candidate) {
                Ok(engine) => {
                    return Ok(TextEngineChoice { engine, font_path: Some(candidate), note: None })
                }
                Err(e) => tried.push(e),
            }
        }
    }
    let note = if tried.is_empty() {
        // 一个候选文件都没见到：机器上没装这些字体。
        format!(
            "系统字体目录里没有找到候选字体（{}），回退到内置点阵字体：中文将显示为方框，可用 --font 指定 .ttf 文件",
            FONT_CANDIDATES.join("、")
        )
    } else if tried.iter().all(|e| e.is_unsupported()) {
        // 找到了，但每一个都是内核不支持的格式（典型是 Linux 上的 CFF 轮廓）。
        format!(
            "找到候选字体但格式暂不支持（{}），回退到内置点阵字体：中文将显示为方框。内核当前只支持 TrueType（glyf）轮廓，Noto CJK、思源黑体这类 CFF 轮廓需要 M3 的 P03 支持；也可以用 --font 指定一个 .ttf 文件",
            tried.iter().map(|e| e.to_string()).collect::<Vec<_>>().join("；")
        )
    } else {
        format!(
            "候选字体都无法加载（{}），回退到内置点阵字体：中文将显示为方框，可用 --font 指定 .ttf 文件",
            tried.iter().map(|e| e.to_string()).collect::<Vec<_>>().join("；")
        )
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

/// 一个位置：本地文件或 URL。
///
/// 命令行既接受文件路径，也接受 `http://` 与 `file://` 地址。
/// 这一层只负责**分清两种形态**，真正的加载在 [`Session`] 里。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Location {
    /// 本地文件。
    File(PathBuf),
    /// URL（`http:` / `https:` / `file:`）。
    Url(String),
}

impl Location {
    /// 显示用的文本（本地路径或 URL 原文）。
    pub fn display(&self) -> String {
        match self {
            Location::File(path) => path.display().to_string(),
            Location::Url(url) => url.clone(),
        }
    }

    /// 是不是 URL。
    pub fn is_url(&self) -> bool {
        matches!(self, Location::Url(_))
    }
}

/// 判断命令行给的参数是 URL 还是本地路径。
///
/// 只有 `http://`、`https://`、`file://` 三种前缀算 URL；
/// `C:\…` 这种盘符路径**不是** URL（`resolve_target` 不做任何盘符假设，
/// 只看前缀）。
pub fn resolve_target(arg: &str) -> Location {
    let trimmed = arg.trim();
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("file://") {
        return Location::Url(trimmed.to_string());
    }
    Location::File(PathBuf::from(trimmed))
}

/// 是不是一个绝对 URL（`http:` / `https:` / `file:`）。
fn is_absolute_url(text: &str) -> bool {
    let lower = text.trim().to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("file://")
}

/// 一次浏览会话：一个网络上下文 + 一个文档加载器。
///
/// 会话里的请求**一定**经过网络上下文，因此 Cookie、缓存与重定向
/// 都按上下文编排，页面之间不会互相串味。
#[derive(Debug)]
pub struct Session {
    /// 内核雏形（持有主体表与上下文表）。
    kernel: Arc<Kernel>,
    /// 这个会话用的网络上下文。
    context: NetworkContextId,
}

impl Default for Session {
    fn default() -> Session {
        Session::new()
    }
}

impl Session {
    /// 新建一个会话（用固定的人主体建一个网络上下文）。
    pub fn new() -> Session {
        Session::with_name("默认")
    }

    /// 用指定的名字新建会话。
    pub fn with_name(name: &str) -> Session {
        let mut kernel = Kernel::new();
        let human = kernel.human();
        let context = kernel.create_context(&human, name).expect("新建网络上下文不会失败");
        Session { kernel: Arc::new(kernel), context }
    }

    /// 这个会话用的网络上下文 id。
    pub fn context_id(&self) -> NetworkContextId {
        self.context
    }

    /// 加载一个 URL。
    pub fn load(&self, url: &str) -> Result<LoadedDocument, LoadError> {
        self.kernel.load(self.context, url)
    }
}

/// 加载失败（带上位置，才能给出准确的中文提示）。
enum LoadFailure {
    /// 本地文件读不到。
    File(PathBuf),
    /// URL 加载失败。
    Url(String, String),
}

impl LoadFailure {
    /// 面向用户的中文提示。
    fn message(&self) -> String {
        match self {
            LoadFailure::File(path) => format!("无法打开 {}", path.display()),
            LoadFailure::Url(url, reason) => format!("无法打开 {url}：{reason}"),
        }
    }
}

/// 按位置加载一份页面。
fn load_location(
    location: &Location,
    width: u32,
    height: u32,
    text: &dyn TextEngine,
    session: Option<&Session>,
) -> Result<Page, LoadFailure> {
    match location {
        Location::File(path) => {
            load_file(path, width, height, text).map_err(|_| LoadFailure::File(path.clone()))
        }
        Location::Url(url) => {
            // `file:` 是本地文件，不需要网络会话。
            if url.to_ascii_lowercase().starts_with("file://") {
                let document = zl_kernel::DocumentLoader::new()
                    .load_file_url(url)
                    .map_err(|error| LoadFailure::Url(url.clone(), error.to_string()))?;
                return Ok(Page::load(&document.bytes, viewport(width, height), text));
            }
            let Some(session) = session else {
                return Err(LoadFailure::Url(url.clone(), "当前没有网络会话".to_string()));
            };
            let document = session.load(url).map_err(|error| LoadFailure::Url(url.clone(), error.to_string()))?;
            Ok(Page::load(&document.bytes, viewport(width, height), text))
        }
    }
}

/// 把页面里的链接解析成一个位置。
///
/// - 绝对 URL（`http:` / `https:` / `file:`）→ [`Location::Url`]；
/// - 当前页是 URL 时，相对链接按 **URL 规则**解析；
/// - 当前页是本地文件时，相对链接按**文件路径**解析。
pub fn resolve_link_location(current: &Location, href: &str) -> Location {
    if is_absolute_url(href) {
        return Location::Url(href.trim().to_string());
    }
    match current {
        Location::Url(base) => match resolve_url(base, href) {
            Some(url) => Location::Url(url),
            None => current.clone(),
        },
        Location::File(path) => match resolve_link(path, href) {
            Resolved::Local(target) => Location::File(target),
            // `javascript:`、`#片段` 这类不是可导航的位置。
            Resolved::Remote => current.clone(),
        },
    }
}

/// 一个带工具栏、历史栈与滚动位置的浏览器外壳。
///
/// 所有状态都在 Rust 侧；窗口层只负责投递事件与把 [`BrowserShell::render`] 的画布贴到屏幕。
///
/// 当前位置既可以是**本地文件**，也可以是 **URL**：两种形态都存在历史栈里，
/// 切换时只是换一种加载方式。
pub struct BrowserShell {
    page: Page,
    /// 当前置的显示文本（本地路径或 URL 原文）。
    path: PathBuf,
    /// 当前位置。
    location: Location,
    /// 历史栈。
    history: Vec<Location>,
    index: usize,
    scroll: (f32, f32),
    width: u32,
    height: u32,
    status: Option<String>,
    /// 加载 URL 用的会话；`None` 表示只支持本地文件。
    session: Option<Session>,
}

impl BrowserShell {
    /// 打开一个页面并建立只有一条记录的历史栈。
    pub fn open(path: &Path, width: u32, height: u32, text: &dyn TextEngine) -> Result<BrowserShell, String> {
        let page = load_file(path, width, content_height(height), text)?;
        Ok(BrowserShell {
            page,
            path: path.to_path_buf(),
            location: Location::File(path.to_path_buf()),
            history: vec![Location::File(path.to_path_buf())],
            index: 0,
            scroll: (0.0, 0.0),
            width,
            height,
            status: None,
            session: None,
        })
    }

    /// 打开一个位置（本地文件或 URL）。
    ///
    /// 打开 URL 时必须给一个 [`Session`]：请求要经过网络上下文，
    /// 否则 Cookie 与缓存的隔离就不成立。
    pub fn open_location(
        location: &Location,
        width: u32,
        height: u32,
        text: &dyn TextEngine,
        session: Option<Session>,
    ) -> Result<BrowserShell, String> {
        let page = load_location(location, width, content_height(height), text, session.as_ref())
            .map_err(|failure| failure.message())?;
        Ok(BrowserShell {
            page,
            path: location_display_path(location),
            location: location.clone(),
            history: vec![location.clone()],
            index: 0,
            scroll: (0.0, 0.0),
            width,
            height,
            status: None,
            session,
        })
    }

    /// 当前页面。
    pub fn page(&self) -> &Page {
        &self.page
    }

    /// 当前页面路径。
    ///
    /// 打开的是 URL 时，这里给的是 URL 文本（地址栏直接显示它）。
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// 当前位置（本地文件或 URL）。
    pub fn location(&self) -> &Location {
        &self.location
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
        match resolve_link_location(&self.location, &href) {
            Location::File(target) => {
                self.navigate(&target, text, true);
                true
            }
            Location::Url(url) => {
                // 有会话就真去打开；没会话就如实说「暂不支持网络」。
                if self.session.is_some() {
                    self.navigate_to(&Location::Url(url), text, true);
                } else {
                    self.status = Some(format!("暂不支持网络，无法打开 {href}"));
                }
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
        self.navigate_to(&Location::File(target.to_path_buf()), text, push);
    }

    /// 打开一个新位置（本地文件或 URL）并压入历史栈（最多 100 条）。
    pub fn navigate_to(&mut self, target: &Location, text: &dyn TextEngine, push: bool) {
        let loaded = load_location(target, self.width, content_height(self.height), text, self.session.as_ref());
        let page = match loaded {
            Ok(page) => page,
            Err(failure) => {
                self.status = Some(failure.message());
                return;
            }
        };
        if push {
            self.history.truncate(self.index + 1);
            self.history.push(target.clone());
            if self.history.len() > HISTORY_LIMIT {
                self.history.remove(0);
            }
            self.index = self.history.len() - 1;
        }
        self.path = location_display_path(target);
        self.location = target.clone();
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
        self.navigate_to(&target, text, false);
    }

    /// 前进。
    pub fn go_forward(&mut self, text: &dyn TextEngine) {
        if self.index + 1 >= self.history.len() {
            return;
        }
        self.index += 1;
        let target = self.history[self.index].clone();
        self.navigate_to(&target, text, false);
    }

    /// 刷新当前页。
    pub fn reload(&mut self, text: &dyn TextEngine) {
        let target = self.location.clone();
        self.navigate_to(&target, text, false);
    }

    /// 回到中文首页。
    pub fn home(&mut self, text: &dyn TextEngine) {
        let home = Location::File(default_home());
        self.navigate_to(&home, text, true);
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

/// 位置的显示文本：本地路径原样，URL 当作路径文本用。
fn location_display_path(location: &Location) -> PathBuf {
    match location {
        Location::File(path) => path.clone(),
        Location::Url(url) => PathBuf::from(url),
    }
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
    run_window_at(&Location::File(path.to_path_buf()), width, height, text, None)
}

/// 打开一个位置（本地文件或 URL）的浏览器窗口，直到用户关闭窗口。
pub fn run_window_at(
    location: &Location,
    width: u32,
    height: u32,
    text: &dyn TextEngine,
    session: Option<Session>,
) -> Result<(), String> {
    let mut shell = BrowserShell::open_location(location, width, height, text, session)?;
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
    fn 字体加载失败能区分没找到_格式不支持_数据无效() {
        // 文本引擎不是 Debug，所以不能用 unwrap_err，手动取错误。
        fn expect_error(result: Result<SharedTextEngine, FontLoadError>) -> FontLoadError {
            match result {
                Ok(_) => panic!("这个文件应当加载失败"),
                Err(e) => e,
            }
        }

        // 一、没找到：文件读不到。
        let missing = expect_error(load_font_detailed(Path::new("不存在的字体.ttf")));
        assert!(matches!(missing, FontLoadError::NotFound { .. }), "实际是：{missing}");
        assert!(missing.to_string().contains("无法读取字体文件"), "{missing}");

        // 二、格式不支持：文件读到了，但不是内核认识的字体格式。
        let not_font = std::env::temp_dir().join("zhulong-not-a-font-detailed.ttf");
        std::fs::write(&not_font, b"this is not a font at all").unwrap();
        let unsupported = expect_error(load_font_detailed(&not_font));
        let _ = std::fs::remove_file(&not_font);
        assert!(unsupported.is_unsupported(), "应当是格式不支持：{unsupported}");
        assert!(unsupported.to_string().contains("字体格式暂不支持"), "{unsupported}");

        // 三、数据无效：是字体，但被截断了。
        let fixture_path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../zl-text/tests/fixtures/tiny.ttf");
        let fixture = std::fs::read(fixture_path).unwrap();
        let truncated = std::env::temp_dir().join("zhulong-truncated.ttf");
        std::fs::write(&truncated, &fixture[..fixture.len() / 2]).unwrap();
        let invalid = expect_error(load_font_detailed(&truncated));
        let _ = std::fs::remove_file(&truncated);
        assert!(matches!(invalid, FontLoadError::Invalid { .. }), "实际是：{invalid}");
        assert!(!invalid.is_unsupported(), "截断的文件不是格式不支持：{invalid}");
    }

    #[test]
    fn 候选字体把文泉驿排在_noto_与_思源之前() {
        // Linux 上 Noto CJK 与思源黑体多是 CFF 轮廓，内核加载不了；
        // 文泉驿是 TrueType 轮廓，必须排在它们前面。
        let position = |name: &str| {
            FONT_CANDIDATES.iter().position(|candidate| *candidate == name).unwrap_or_else(|| {
                panic!("候选表里应当有 {name}")
            })
        };
        assert!(position("wqy-zenhei.ttc") < position("NotoSansCJK-Regular.ttc"));
        assert!(position("wqy-microhei.ttc") < position("NotoSansCJK-Regular.ttc"));
        assert!(position("wqy-microhei.ttc") < position("SourceHanSansSC-Regular.otf"));
        // Windows 侧仍然是黑体优先，渲染基线依赖它。
        assert_eq!(position("simhei.ttf"), 0);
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
