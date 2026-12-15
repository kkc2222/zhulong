//! Zhulong（烛龙）内核的可复用外壳：一个最小浏览器窗口，以及字体的选择与加载。

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod address_bar;
pub mod bookmarks;
pub mod find;
pub mod gui_page_host;
pub mod script_runner;
pub mod window_tasks;
mod scrollbar_overlay;
mod zoom;

use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::{Arc, MutexGuard};
use std::time::Duration;

use zl_css::BorderStyle;
use zl_engine::Page;
use zl_kernel::{PageId, SharedPage, SharedPageExt};
use zl_geom::{Color, Edges, Rect};
use zl_kernel::{resolve_url, Kernel, LoadError, LoadedDocument, NetworkContextId};
use zl_paint::{draw_border, Canvas};
use zl_platform::font::{FontLocator, SystemFontLocator, FONT_FAMILY_NAMES};
use zl_platform::{Cursor, Event, Key, Window, WindowKey, WindowSet};
use zl_text::{BitmapFont, PixelSink, SharedTextEngine, TextEngine};

use crate::gui_page_host::{pump_gui_service, touch_page};
use crate::bookmarks::{bookmark_path, load_bookmarks, save_bookmarks, toggle_bookmark, Bookmark};
use crate::find::{FindSnapshot, FindState};
use crate::window_tasks::{TaskStrip, MAX_TASKS};

// 字体的**发现**在平台层（`zl-platform::font`），字体的**加载与错误分类**在
// 文本层（`zl-text::font`）。这里原样再导出，旧调用点
// （`zhulong::FONT_CANDIDATES`、`zhulong::load_font_detailed` 等）一行都不用改。
pub use zl_platform::font::{system_font_dirs, FONT_CANDIDATES};
pub use zl_text::{FontLoadError, load_font_detailed};
pub use address_bar::AddressEditor;

/// 渲染背景色：白。
pub const BACKGROUND: Color = Color::WHITE;

/// 默认视口宽度（CSS 像素）。
pub const DEFAULT_WIDTH: u32 = 1024;
/// 默认视口高度（CSS 像素）。
pub const DEFAULT_HEIGHT: u32 = 720;

/// 绘制统计：只在增量入口 [`BrowserShell::render_incremental`] 的真实绘制调用点更新。
///
/// 纯 [`BrowserShell::render`] / [`shell_canvas`] 路径与命令行一次性渲染不计数。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PaintStats {
    /// 全量 `page.paint` 次数（首帧 / resize / 导航 / 降级），每次 +1。
    pub full_paints: u64,
    /// 局部区域重绘次数：`set_scroll` / `repaint_region` 真正落笔（脏区非 ZERO）时 +1。
    pub region_paints: u64,
    /// 本帧无任何内容变化、跳过重绘的次数（仅在真正零变化时 +1）。
    pub skipped: u64,
    /// 最近一次实际重绘的视口坐标脏区；无绘制时维持上次值。
    pub last_dirty: Rect,
    /// 最近路径标签：`full_paint` / `full_fallback` / `region_scroll` /
    /// `region_container` / `region_relayout` / `skipped` / `idle`。
    pub last_path: &'static str,
}

impl Default for PaintStats {
    fn default() -> Self {
        PaintStats {
            full_paints: 0,
            region_paints: 0,
            skipped: 0,
            last_dirty: Rect::ZERO,
            last_path: "idle",
        }
    }
}

/// [`BrowserShell::page`] 的只读守卫：仅暴露 `&Page`，不提供写句柄。
///
/// `SharedPage = Arc<Mutex<Page>>` 无法直接返回 `&Page`；这里用标准库
/// `MutexGuard` 实现 `Deref<Target = Page>`，既有 `shell.page().viewport()`
/// 一类调用保持源码形态，只有「把引用跨语句持有」的少数测试需要适配。
pub struct PageGuard<'a>(MutexGuard<'a, Page>);

impl Deref for PageGuard<'_> {
    type Target = Page;

    fn deref(&self) -> &Page {
        &self.0
    }
}

impl std::fmt::Debug for PageGuard<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("PageGuard").finish_non_exhaustive()
    }
}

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

/// 加载一个字体文件（TTF 或 TTC 的任意 face）。失败时返回带路径与原因的中文说明。
pub fn load_font(path: &Path) -> Result<SharedTextEngine, String> {
    load_font_detailed(path).map_err(|e| e.to_string())
}

/// 决定用哪个文本引擎。
///
/// - 指定了 `path`：必须能加载，否则返回错误（用户明确给了文件，不该悄悄换别的）。
/// - 没指定：先用**文件名候选**（目录表 + 候选表）找，找不到再按**家族名**
///   扫描目录；两者都失败则回退到 [`BitmapFont`]，并在 `note` 里说明**为什么**
///   没找到：是机器上压根没有候选字体，还是找到了但格式内核不支持（CFF 轮廓）。
pub fn resolve_text_engine(path: Option<&Path>) -> Result<TextEngineChoice, String> {
    if let Some(path) = path {
        let engine = load_font(path)?;
        return Ok(TextEngineChoice { engine, font_path: Some(path.to_path_buf()), note: None });
    }
    let locator = SystemFontLocator::new();
    // 一、文件名候选：按平台的目录表 + 候选表找第一个**能加载**的。
    let primary = match locator.locate(FONT_CANDIDATES) {
        Ok(found) => return choice_of(&found),
        Err(error) => error,
    };
    // 二、家族名回退：发行版的字体文件名不统一，家族名才稳定。
    match locator.locate_by_family(FONT_FAMILY_NAMES) {
        Ok(found) => choice_of(&found),
        Err(family_error) => {
            let note = if primary.is_unsupported() {
                // 找到了，但每一个都是内核不支持的格式（典型是 Linux 上的 CFF 轮廓）。
                format!(
                    "找到候选字体但格式暂不支持（{primary}），回退到内置点阵字体：中文将显示为方框。内核支持 TrueType（glyf）与 CFF/CID-keyed CFF 轮廓，但该候选的格式无法解析；也可以用 --font 指定一个 .ttf 或 .otf 文件"
                )
            } else {
                // 一个候选文件都没见到：机器上没装这些字体。
                format!(
                    "系统字体目录里没有找到可用的候选字体（文件名候选：{}；按家族名扫描：{family_error}），回退到内置点阵字体：中文将显示为方框，可用 --font 指定 .ttf 文件",
                    FONT_CANDIDATES.join("、")
                )
            };
            Ok(TextEngineChoice {
                engine: std::sync::Arc::new(BitmapFont) as SharedTextEngine,
                font_path: None,
                note: Some(note),
            })
        }
    }
}

/// 用找到的字体文件建一个选择结果。
fn choice_of(path: &Path) -> Result<TextEngineChoice, String> {
    let engine = load_font(path)?;
    Ok(TextEngineChoice { engine, font_path: Some(path.to_path_buf()), note: None })
}

/// 从文件加载页面。文件不存在或不是 UTF-8 兼容字节时返回错误说明。
///
/// 路径完全交给 `std::fs` 处理，不做任何盘符或分隔符假设，
/// 因此 Linux、国产 OS 与 macOS 上的相对路径同样能用。
///
/// `text` 是布局与绘制共用的文本引擎，见 [`resolve_text_engine`]。
pub fn load_file(path: &Path, width: u32, height: u32, text: &dyn TextEngine) -> Result<Page, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("无法读取 {}：{e}", path.display()))?;
    let location = Location::File(path.to_path_buf());
    let resolve = stylesheet_resolver(&location, None);
    Ok(Page::load_with_css(&bytes, viewport(width, height), text, &resolve))
}

/// 外链样式表的取数回调：按页面的基底把 `href` 解析成本地文件或绝对 URL。
///
/// - 页面是本地文件：相对路径按所在目录拼，`file://` 直接转路径；
/// - 页面是 URL：相对路径按 URL 规则解析，再经 [`Session`] 走网络上下文；
/// - `data:` 等内联协议暂不支持，返回 `None`（按空样式处理）。
///
/// 失败一律只丢这一份 CSS，不打断页面加载。
pub fn stylesheet_resolver<'a>(
    location: &'a Location,
    session: Option<&'a Session>,
) -> impl Fn(&str) -> Option<String> + 'a {
    move |href: &str| stylesheet_text(href, location, session)
}

fn stylesheet_text(href: &str, location: &Location, session: Option<&Session>) -> Option<String> {
    let href = href.trim();
    if href.is_empty() {
        return None;
    }
    let lower = href.to_ascii_lowercase();
    if lower.starts_with("data:") || lower.starts_with("javascript:") {
        return None;
    }
    if lower.starts_with("http://") || lower.starts_with("https://") {
        let session = session?;
        return session.load(href).ok().map(|document| decode_css_with_content_type(&document.content_type, &document.bytes));
    }
    if lower.starts_with("file://") {
        let path = zl_platform::path::file_url_to_path(href).ok()?;
        return std::fs::read(path).ok().map(|bytes| decode_css(&bytes));
    }
    // 剩下的都按「相对基底」处理。
    match location {
        Location::Url(base) => {
            let absolute = resolve_url(base, href)?;
            let session = session?;
            session.load(&absolute).ok().map(|document| decode_css_with_content_type(&document.content_type, &document.bytes))
        }
        Location::File(path) => {
            let parent = path.parent().unwrap_or_else(|| Path::new("."));
            let clean = href.split(['?', '#']).next().unwrap_or(href);
            let joined = parent.join(zl_platform::path::percent_decode(clean));
            std::fs::read(joined).ok().map(|bytes| decode_css(&bytes))
        }
    }
}

/// CSS 文本解码：UTF-8 路径与改前逐字节一致；非 UTF-8 走 zl-net 既有入口（D-221）。
fn decode_css(bytes: &[u8]) -> String {
    decode_css_with_content_type("text/css", bytes)
}

/// 按响应 `Content-Type` 与 CSS 开头 `@charset` 规则解码外链样式表。
///
/// 没有 `@charset` 且响应未声明 charset 时，`decode_content_type` 走 UTF-8
/// 容错解码，与改前的 `String::from_utf8_lossy` 逐字节一致。
fn decode_css_with_content_type(content_type: &str, bytes: &[u8]) -> String {
    if let Some(name) = css_charset_rule(bytes) {
        return zl_kernel::decode(bytes, &zl_kernel::parse_charset(&name));
    }
    zl_kernel::decode_content_type(content_type, bytes)
}

/// 只认样式表最前面的 `@charset "名字";`，避免把正文里的同名字符串当编码声明。
fn css_charset_rule(bytes: &[u8]) -> Option<String> {
    let mut index = 0usize;
    while bytes.get(index).is_some_and(u8::is_ascii_whitespace) {
        index += 1;
    }
    if !bytes[index..].starts_with(b"@charset") {
        return None;
    }
    index += 8;
    while bytes.get(index).is_some_and(u8::is_ascii_whitespace) {
        index += 1;
    }
    let quote = *bytes.get(index)?;
    if quote != b'"' && quote != b'\'' {
        return None;
    }
    index += 1;
    let start = index;
    while index < bytes.len() && bytes[index] != quote {
        index += 1;
    }
    if index >= bytes.len() {
        return None;
    }
    let name = std::str::from_utf8(&bytes[start..index]).ok()?.trim();
    if name.is_empty() {
        return None;
    }
    Some(name.to_string())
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
/// 地址栏文字与插入符的字号。
const EDIT_FONT_SIZE: f32 = 13.0;
/// 地址栏文字距输入框左边缘的内边距。
const EDIT_INSET: f32 = 6.0;
/// 历史浮层最多列出的条数。
const HISTORY_OVERLAY_LIMIT: usize = 20;
/// 历史浮层每行高度与内边距。
const HISTORY_ROW_HEIGHT: f32 = 22.0;
const OVERLAY_INSET: f32 = 8.0;
/// 查找框高度与历史浮层最大宽度。
const FIND_BOX_HEIGHT: f32 = 30.0;
const OVERLAY_MAX_WIDTH: f32 = 360.0;

/// 缩放百分比下限、上限与步进（0.5～2.0，每档 10%）。
const ZOOM_MIN_PERCENT: u16 = 50;
const ZOOM_MAX_PERCENT: u16 = 200;
const ZOOM_STEP_PERCENT: u16 = 10;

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

/// 历史浮层的内部状态（外壳内部类型，不导出）。
struct HistoryOverlay {
    /// 最近若干条历史，按访问顺序排列。
    entries: Vec<Location>,
    /// 当前选中的下标（在 `entries` 中的位置）。
    selected: usize,
}

impl HistoryOverlay {
    /// 取历史栈尾部至多 [`HISTORY_OVERLAY_LIMIT`] 条；当前项落在窗口内时选中它。
    fn new(history: &[Location], index: usize) -> Self {
        let start = history.len().saturating_sub(HISTORY_OVERLAY_LIMIT);
        let entries = history[start..].to_vec();
        let selected = if index >= start && index < history.len() {
            index - start
        } else {
            entries.len().saturating_sub(1)
        };
        HistoryOverlay { entries, selected }
    }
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

/// 地址栏里的输入该当网址还是路径。
///
/// 地址栏是「浏览器」的地方：`www.baidu.com`、`example.com/a` 这种没写协议的
/// 输入按网址理解（补 `https://`），其它情况仍然按本地文件处理。
/// 命令行 `open` 不走这里，[`resolve_target`] 的「没协议就是文件」保持原样。
pub fn resolve_address_input(arg: &str) -> Location {
    let trimmed = arg.trim();
    if is_absolute_url(trimmed) {
        return Location::Url(trimmed.to_string());
    }
    let as_path = PathBuf::from(trimmed);
    // 真实存在的文件优先：地址栏里粘一个本地路径也要能打开。
    if as_path.is_file() {
        return Location::File(as_path);
    }
    if looks_like_host(trimmed) {
        return Location::Url(format!("https://{trimmed}"));
    }
    Location::File(as_path)
}

/// `www.baidu.com` / `example.com/path?q=1` 这类「主机 + 可选路径」的输入。
///
/// 判定刻意保守：不含空白、主机段必须有点、不能有冒号（避免把 `C:\…` 当网址）、
/// 也不能是常见本地文件后缀（`demo.html` 这种没写目录的仍然当文件）。
fn looks_like_host(text: &str) -> bool {
    if text.is_empty() || text.starts_with('-') || text.chars().any(char::is_whitespace) {
        return false;
    }
    let authority = text.split(['/', '?', '#']).next().unwrap_or("");
    if !authority.contains('.') || authority.contains(':') || authority.contains('\\') {
        return false;
    }
    if !authority
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
    {
        return false;
    }
    const FILE_SUFFIXES: [&str; 8] = [".html", ".htm", ".txt", ".css", ".js", ".json", ".png", ".svg"];
    let lower = text.to_ascii_lowercase();
    if FILE_SUFFIXES.iter().any(|suffix| lower.ends_with(suffix)) {
        return false;
    }
    true
}


/// 一次浏览会话：一个网络上下文 + 一个文档加载器。
///
/// 会话里的请求**一定**经过网络上下文，因此 Cookie、缓存与重定向
/// 都按上下文编排，页面之间不会互相串味。
#[derive(Debug)]
pub struct Session {
    /// 内核雏形（持有主体表与上下文表）。
    ///
    /// 会话只在当前线程使用，内核里的时钟 trait 对象不要求 `Send + Sync`；
    /// 这里的 `Arc` 只为共享所有权，不存在跨线程发送的场景。
    #[allow(clippy::arc_with_non_send_sync)]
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
    #[allow(clippy::arc_with_non_send_sync)]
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

/// 按位置加载一份页面，并给出「被桩页改道后的落地地址」。
///
/// 加载过程会认两种「页面自己要求换地址」的写法：
///
/// - HTTP 3xx：网络上下文按 `Location` 跟随（`zl-netctx`，最多 5 跳）；
/// - `<meta http-equiv="refresh" content="0;url=…">`：0 秒的**桩页**直接跟着走。
///   百度对非浏览器 UA 就回这种桩页，不认它用户只会看到空白。
///
/// 第二个返回值**只在 meta 刷新真的改道时**是 `Some(落地地址)`：普通加载仍按调用方
/// 给的位置口径记账（`file://` 地址就还是 URL 形态），这样地址栏与历史的既有语义不变。
fn load_location(
    location: &Location,
    width: u32,
    height: u32,
    text: &dyn TextEngine,
    session: Option<&Session>,
) -> Result<(Page, Option<Location>), LoadFailure> {
    let mut current = location.clone();
    let mut hops = 0usize;
    let mut moved = false;
    loop {
        let (bytes, base, css_session) = match &current {
            Location::File(path) => (
                std::fs::read(path).map_err(|_| LoadFailure::File(path.clone()))?,
                Location::File(path.clone()),
                None,
            ),
            Location::Url(url) => {
                // `file:` 是本地文件，不需要网络会话。
                if url.to_ascii_lowercase().starts_with("file://") {
                    let document = zl_kernel::DocumentLoader::new()
                        .load_file_url(url)
                        .map_err(|error| LoadFailure::Url(url.clone(), error.to_string()))?;
                    // 外链 CSS 按 `file:` 所在目录解析（file URL 里的百分号编码要先还原）。
                    let base_path = zl_platform::path::file_url_to_path(url).ok();
                    let base = base_path
                        .as_ref()
                        .map(|path| Location::File(path.clone()))
                        .unwrap_or_else(|| Location::Url(url.clone()));
                    (document.bytes, base, None)
                } else {
                    let Some(session) = session else {
                        return Err(LoadFailure::Url(url.clone(), "当前没有网络会话".to_string()));
                    };
                    let document = session
                        .load(url)
                        .map_err(|error| LoadFailure::Url(url.clone(), error.to_string()))?;
                    // 相对外链按**最终地址**解析（跟随过重定向后，基底是重定向之后的 URL）。
                    let base = Location::Url(document.final_url.clone());
                    (document.bytes, base, Some(session))
                }
            }
        };
        // 0 秒 meta 刷新：桩页换地址，继续加载真正的内容页（有上限，防环形跳转）。
        if hops < MAX_META_REFRESH_HOPS {
            if let Some(next) = meta_refresh_target(&bytes, &base) {
                if next != current {
                    hops += 1;
                    moved = true;
                    current = next;
                    continue;
                }
            }
        }
        // 解析器只借用 base 到建页为止，建完就释放，好把 base 当「落地地址」交出去。
        let page = {
            let resolve = stylesheet_resolver(&base, css_session);
            Page::load_with_css(&bytes, viewport(width, height), text, &resolve)
        };
        return Ok((page, moved.then_some(base)));
    }
}

/// 一次加载最多跟随的 `<meta http-equiv="refresh">` 次数。
const MAX_META_REFRESH_HOPS: usize = 4;

/// 页面里 0 秒 meta 刷新的目标位置；没有就返回 `None`。
///
/// 只认 **0 秒**：`content="5;url=…"` 那种「等 5 秒再走」是正文的一部分，
/// 立刻跳走等于吞掉页面内容。
fn meta_refresh_target(bytes: &[u8], base: &Location) -> Option<Location> {
    let dom = zl_html::parse(bytes);
    let refresh = zl_html::meta_refresh(&dom)?;
    if refresh.delay_secs != 0 {
        return None;
    }
    let url = refresh.url?;
    let target = resolve_link_location(base, &url);
    Some(target)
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
    /// 页面唯一句柄（与 Kernel 的 PageRegistry 共享同一份 Dom/StyleTree）。
    page: SharedPage,
    /// 本窗口页面在共享注册表里的编号；未登记时为 `None`。
    page_id: Option<PageId>,
    /// 承载本窗口的窗口号；未挂到窗口集合时为 `None`。
    window_key: Option<WindowKey>,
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
    /// 地址栏编辑态；`None` 表示地址栏未聚焦。
    editor: Option<AddressEditor>,
    /// 指针位置（窗口坐标，含工具栏）；滚轮分派据此判断「滚容器还是滚整页」。
    pointer: (f32, f32),
    /// 持久内容画布（只承载网页内容，工具栏另画）；`None` 表示下次必须全量重建。
    content: Option<Canvas>,
    /// 上一次实际用于绘制内容的滚动值；`set_scroll` 的基准只取这里。
    painted_scroll: (f32, f32),
    /// 上一次绘制的 `(width, content_height)`；尺寸变化即全量重置。
    painted_size: (u32, u32),
    /// 结构性变化计数：导航 / resize / 样式表重载等换页或换尺寸时 +1。
    paint_generation: u64,
    /// 上一次绘制时的结构性计数快照；不等即全量。
    painted_generation: u64,
    /// 容器滚动偏移基线快照，用于检测「仅容器偏移变化」。
    painted_container_scroll: Vec<(zl_engine::NodeId, (f32, f32))>,
    /// 绘制统计（只在增量入口计数）。
    stats: PaintStats,
    /// 查找态；`None` 表示非查找态。
    find: Option<FindState>,
    /// 历史浮层；`None` 表示关闭。
    history_overlay: Option<HistoryOverlay>,
    /// 收藏列表（内存真相源，保持加入顺序）。
    bookmarks: Vec<Bookmark>,
    /// 上次查询串：关闭查找后保留，供下次 Ctrl+F 预填。
    last_query: String,
    /// 上次重算查找命中时对应的结构性计数；导航后据此刷新命中矩形。
    find_generation: u64,
    /// 缩放百分比（默认 100 = 1.0）；跨导航保持，仅 Ctrl+0 复位。
    zoom_percent: u16,
    /// 指针当前悬停的滚动条所属容器；只在叠加层使用，不影响内核命中。
    scroll_hover: Option<zl_engine::NodeId>,
    /// 滑块拖动状态；`None` 表示未拖动。
    scroll_drag: Option<scrollbar_overlay::ScrollDrag>,
}

impl BrowserShell {
    /// 打开一个页面并建立只有一条记录的历史栈。
    pub fn open(path: &Path, width: u32, height: u32, text: &dyn TextEngine) -> Result<BrowserShell, String> {
        let page = load_file(path, width, content_height(height), text)?;
        let mut shell = BrowserShell {
            page: <SharedPage as SharedPageExt>::new(page),
            page_id: None,
            window_key: None,
            path: path.to_path_buf(),
            location: Location::File(path.to_path_buf()),
            history: vec![Location::File(path.to_path_buf())],
            index: 0,
            scroll: (0.0, 0.0),
            width,
            height,
            status: None,
            session: None,
            editor: None,
            pointer: (0.0, 0.0),
            content: None,
            painted_scroll: (0.0, 0.0),
            painted_size: (0, 0),
            paint_generation: 0,
            painted_generation: 0,
            painted_container_scroll: Vec::new(),
            stats: PaintStats::default(),
            find: None,
            history_overlay: None,
            bookmarks: Vec::new(),
            last_query: String::new(),
            find_generation: 0,
            zoom_percent: 100,
            scroll_hover: None,
            scroll_drag: None,
        };
        shell.load_startup_bookmarks();
        Ok(shell)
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
        let (page, landed) = load_location(location, width, content_height(height), text, session.as_ref())
            .map_err(|failure| failure.message())?;
        let landed = landed.unwrap_or_else(|| location.clone());
        let mut shell = BrowserShell {
            page: <SharedPage as SharedPageExt>::new(page),
            page_id: None,
            window_key: None,
            path: location_display_path(&landed),
            location: landed.clone(),
            history: vec![landed],
            index: 0,
            scroll: (0.0, 0.0),
            width,
            height,
            status: None,
            session,
            editor: None,
            pointer: (0.0, 0.0),
            content: None,
            painted_scroll: (0.0, 0.0),
            painted_size: (0, 0),
            paint_generation: 0,
            painted_generation: 0,
            painted_container_scroll: Vec::new(),
            stats: PaintStats::default(),
            find: None,
            history_overlay: None,
            bookmarks: Vec::new(),
            last_query: String::new(),
            find_generation: 0,
            zoom_percent: 100,
            scroll_hover: None,
            scroll_drag: None,
        };
        shell.load_startup_bookmarks();
        Ok(shell)
    }

    /// 用已经建好的页面建立外壳（页面脚本改写 DOM 后的入口）。
    ///
    /// 与 [`BrowserShell::open_location`] 的唯一区别是**不再读文件**：
    /// 页面由调用方按脚本写回后的 DOM 构造，其余状态（历史栈、会话、滚动）
    /// 与正常打开时完全一致。
    pub fn from_page(
        page: Page,
        location: &Location,
        width: u32,
        height: u32,
        session: Option<Session>,
    ) -> BrowserShell {
        let mut shell = BrowserShell {
            page: <SharedPage as SharedPageExt>::new(page),
            page_id: None,
            window_key: None,
            path: location_display_path(location),
            location: location.clone(),
            history: vec![location.clone()],
            index: 0,
            scroll: (0.0, 0.0),
            width,
            height,
            status: None,
            session,
            editor: None,
            pointer: (0.0, 0.0),
            content: None,
            painted_scroll: (0.0, 0.0),
            painted_size: (0, 0),
            paint_generation: 0,
            painted_generation: 0,
            painted_container_scroll: Vec::new(),
            stats: PaintStats::default(),
            find: None,
            history_overlay: None,
            bookmarks: Vec::new(),
            last_query: String::new(),
            find_generation: 0,
            zoom_percent: 100,
            scroll_hover: None,
            scroll_drag: None,
        };
        shell.load_startup_bookmarks();
        shell
    }

    /// 用共享页面句柄建立外壳（`page.open` 的新窗口入口）。
    ///
    /// 与 [`BrowserShell::open_location`] 的唯一区别是页面已经由内核加载好，
    /// 这里只接住同一个 `SharedPage`，不重新下载、不重新解析。
    pub fn from_shared_page(
        page: SharedPage,
        page_id: PageId,
        _final_url: String,
        location: &Location,
        width: u32,
        height: u32,
        session: Option<Session>,
    ) -> BrowserShell {
        let mut shell = BrowserShell {
            page,
            page_id: Some(page_id),
            window_key: None,
            path: location_display_path(location),
            location: location.clone(),
            history: vec![location.clone()],
            index: 0,
            scroll: (0.0, 0.0),
            width,
            height,
            status: None,
            session,
            editor: None,
            pointer: (0.0, 0.0),
            content: None,
            painted_scroll: (0.0, 0.0),
            painted_size: (0, 0),
            paint_generation: 0,
            painted_generation: 0,
            painted_container_scroll: Vec::new(),
            stats: PaintStats::default(),
            find: None,
            history_overlay: None,
            bookmarks: Vec::new(),
            last_query: String::new(),
            find_generation: 0,
            zoom_percent: 100,
            scroll_hover: None,
            scroll_drag: None,
        };
        shell.load_startup_bookmarks();
        shell
    }

    /// 只读缩放因子：100% 对应 1.0；缩放跨导航保持。
    pub fn zoom(&self) -> f32 {
        self.zoom_percent as f32 / 100.0
    }

    /// 是否处于默认 1.0；默认时所有新增分支必须走原有路径。
    fn zoom_is_default(&self) -> bool {
        self.zoom_percent == 100
    }

    /// 夹取到 50..=200、写中文状态栏、重排逻辑视口并强制下次全量重建。
    fn apply_zoom(&mut self, percent: u16, text: &dyn TextEngine) -> ShellCommand {
        let percent = percent.clamp(ZOOM_MIN_PERCENT, ZOOM_MAX_PERCENT);
        self.status = Some(format!("缩放 {}%", percent));
        // 缩放改变后旧的悬停矩形与拖动锚点全部失效。
        self.scroll_hover = None;
        self.scroll_drag = None;
        if percent != self.zoom_percent {
            let returning_to_default = percent == 100 && !self.zoom_is_default();
            self.zoom_percent = percent;
            // 回到默认口径时重新记账，保证与从未缩放的同状态 shell 统计逐字段相同。
            if returning_to_default {
                self.stats = PaintStats::default();
            }
            let (width, height) = self.logical_viewport();
            self.page.write(|page| page.set_viewport(viewport(width, height), text));
            self.scroll = self.page.read(|page| page.clamp_scroll(self.scroll));
            self.content = None;
            self.bump_paint_generation();
        }
        ShellCommand::Repaint
    }

    /// 当前逻辑视口尺寸：默认态直接取物理内容尺寸，缩放态按百分比折算。
    fn logical_viewport(&self) -> (u32, u32) {
        let height = content_height(self.height);
        if self.zoom_is_default() {
            (self.width, height)
        } else {
            zoom::logical_viewport_size(self.zoom_percent, self.width, height)
        }
    }

    /// 实际重采样比例 `(src_w/dst_w, src_h/dst_h)`；默认态恒为 `(1.0, 1.0)`。
    fn content_scale(&self) -> (f32, f32) {
        if self.zoom_is_default() {
            return (1.0, 1.0);
        }
        let (logical_w, logical_h) = self.logical_viewport();
        let width = self.width.max(1);
        let height = content_height(self.height).max(1);
        (logical_w as f32 / width as f32, logical_h as f32 / height as f32)
    }

    /// 屏幕坐标 → 视口逻辑坐标；默认态逐字走旧式 `(x, y - 工具栏高度)`。
    fn screen_to_logical(&self, x: f32, y: f32) -> (f32, f32) {
        if self.zoom_is_default() {
            return (x, y - TOOLBAR_HEIGHT as f32);
        }
        let (logical_w, logical_h) = self.logical_viewport();
        zoom::screen_to_logical(
            x,
            y,
            logical_w as usize,
            self.width as usize,
            logical_h as usize,
            content_height(self.height) as usize,
        )
    }

    /// 视口逻辑矩形 → 屏幕矩形；默认态只加工具栏高度。
    fn logical_rect_to_screen(&self, rect: Rect) -> Rect {
        if self.zoom_is_default() {
            return rect.translate(0.0, TOOLBAR_HEIGHT as f32);
        }
        let (logical_w, logical_h) = self.logical_viewport();
        zoom::logical_rect_to_screen(
            rect,
            logical_w as usize,
            self.width as usize,
            logical_h as usize,
            content_height(self.height) as usize,
        )
    }

    /// 当前页面的只读守卫（与 `PageRegistry` 共享同一份页面）。
    pub fn page(&self) -> PageGuard<'_> {
        PageGuard(self.page.lock().unwrap_or_else(|poisoned| poisoned.into_inner()))
    }

    /// 页面的共享句柄（供注册表登记与 MCP 侧读取，不复制 DOM）。
    pub fn shared_page(&self) -> SharedPage {
        self.page.clone()
    }

    /// 本窗口在共享注册表里的页面号。
    pub fn page_id(&self) -> Option<PageId> {
        self.page_id
    }

    /// 把当前页面同步到共享注册表；无 GUI 运行时保持离线语义。
    fn register_shared_page(&mut self, landed: &Location) {
        let Some(window_id) = self.window_key else { return; };
        let requested_url = location_requested_url(landed);
        let final_url = requested_url.clone();
        let title = title_of(&self.page(), &self.path);
        self.page_id = crate::gui_page_host::register_shell_page(
            self.page.clone(),
            self.page_id,
            requested_url,
            final_url,
            title,
            window_id,
        );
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
        format!("烛龙浏览器 — {}", title_of(&self.page(), &self.path))
    }

    /// 当前滚动位置。
    pub fn scroll(&self) -> (f32, f32) {
        self.scroll
    }

    /// 工具栏上的提示语。
    pub fn status(&self) -> Option<&str> {
        self.status.as_deref()
    }

    /// 地址栏是否处于编辑态（窗口循环据此在回车取页前先画一帧「正在打开」）。
    pub fn is_editing_address(&self) -> bool {
        self.editor.is_some()
    }

    /// 地址栏是否处于编辑态（已聚焦、出现插入符）。
    pub fn is_editing(&self) -> bool {
        self.editor.is_some()
    }

    /// 编辑中的文本；非编辑态返回 `None`。
    pub fn editing_text(&self) -> Option<&str> {
        self.editor.as_ref().map(|editor| editor.text())
    }

    /// 编辑中的插入符位置（字符下标）；非编辑态返回 `None`。
    pub fn editing_caret(&self) -> Option<usize> {
        self.editor.as_ref().map(|editor| editor.caret())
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
        let (logical_w, logical_h) = self.logical_viewport();
        self.page.write(|page| page.set_viewport(viewport(logical_w, logical_h), text));
        self.scroll = self.page.read(|page| page.clamp_scroll(self.scroll));
        self.bump_paint_generation();
    }

    /// 更新指针位置（窗口坐标）；同时刷新滚动条悬停态。
    /// 滚轮仍用这个位置判断指针下面是不是可滚容器。
    pub fn set_pointer(&mut self, x: f32, y: f32) {
        self.pointer = (x, y);
        self.update_scroll_hover();
    }

    /// 灰条/滑块命中：先取内核只读几何，再按实际比例反算，最后判滑块与前后轨道。
    fn hit_scrollbar(&self, x: f32, y: f32) -> Option<scrollbar_overlay::ScrollbarHit> {
        let (logical_x, logical_y) = self.screen_to_logical(x, y);
        let mut hit = None;
        for (node, bar) in self.page.read(|page| page.scrollbar_rects(self.scroll)) {
            let max_scroll = self.page.read(|page| page.scroll_range(node)).1.1;
            let (_, current) = self.page.read(|page| page.container_scroll(node));
            let thumb = scrollbar_overlay::thumb_rect(bar, max_scroll, current);
            if let Some(part) = scrollbar_overlay::classify_hit(bar, thumb, logical_x, logical_y) {
                hit = Some(scrollbar_overlay::ScrollbarHit { node, part, bar, thumb });
            }
        }
        hit
    }

    /// 由指针位置刷新悬停容器；不改变 `Cursor`，也不影响内核命中。
    fn update_scroll_hover(&mut self) {
        self.scroll_hover = self.hit_scrollbar(self.pointer.0, self.pointer.1).map(|hit| hit.node);
    }

    /// 鼠标释放：清拖动状态、重算悬停；返回是否需要重绘叠加层。
    pub fn mouse_up(&mut self, x: f32, y: f32) -> bool {
        let previous_hover = self.scroll_hover;
        let was_dragging = self.scroll_drag.is_some();
        self.pointer = (x, y);
        self.scroll_drag = None;
        self.update_scroll_hover();
        was_dragging || previous_hover != self.scroll_hover
    }

    /// 拖动中按指针位移换算容器滚动量；物理位移按实际比例折回逻辑像素。
    fn drag_scroll(&mut self, x: f32, y: f32) -> bool {
        let Some(drag) = self.scroll_drag else {
            return false;
        };
        self.pointer = (x, y);
        let Some(bar) = self.page.read(|page| page.scrollbar_rects(self.scroll)).into_iter()
            .find(|(node, _)| *node == drag.node)
            .map(|(_, rect)| rect)
        else {
            return false;
        };
        let max_scroll = self.page.read(|page| page.scroll_range(drag.node)).1.1;
        let thumb = scrollbar_overlay::thumb_rect(bar, max_scroll, drag.start_scroll_y);
        let travel = bar.height - thumb.height;
        let (_, ratio_y) = self.content_scale();
        if max_scroll <= 0.0 || travel <= 0.0 || ratio_y <= 0.0 || !ratio_y.is_finite() {
            return false;
        }
        // 屏幕位移乘「源/目标」比例即逻辑位移，保证滑块始终跟着指针走。
        let delta_logical = (y - drag.start_pointer_y) * ratio_y;
        let next = scrollbar_overlay::clamp_scroll_y(
            drag.start_scroll_y + delta_logical * max_scroll / travel,
            max_scroll,
        );
        let (current_x, _) = self.page.read(|page| page.container_scroll(drag.node));
        self.page.write(|page| page.set_container_scroll(drag.node, (current_x, next)))
    }

    /// 只在交互态叠加滑块；无悬停且无拖动时一行不落笔。
    fn draw_scrollbar_overlay(&self, frame: &mut Canvas) {
        let node = match self.scroll_drag {
            Some(drag) => drag.node,
            None => match self.scroll_hover {
                Some(node) => node,
                None => return,
            },
        };
        let viewport = Rect::new(
            0.0,
            TOOLBAR_HEIGHT as f32,
            self.width as f32,
            content_height(self.height) as f32,
        );
        for (owner, bar) in self.page.read(|page| page.scrollbar_rects(self.scroll)) {
            if owner != node {
                continue;
            }
            let max_scroll = self.page.read(|page| page.scroll_range(owner)).1.1;
            let (_, current) = self.page.read(|page| page.container_scroll(owner));
            let thumb = scrollbar_overlay::thumb_rect(bar, max_scroll, current);
            let screen_bar = self.logical_rect_to_screen(bar);
            let screen_thumb = self.logical_rect_to_screen(thumb);
            let visible = clip_to(clip_to(screen_thumb, screen_bar), viewport);
            if visible.width > 0.0 && visible.height > 0.0 {
                frame.fill_rect(
                    visible.x,
                    visible.y,
                    visible.width,
                    visible.height,
                    Color::rgb8(105, 105, 105),
                );
            }
        }
    }

    /// 滚轮：指针停在可竖向滚动的容器上就滚那个容器，否则滚整页。
    ///
    /// 容器滚到头再继续滚时把余量交给页面（浏览器的链式滚动），不会「卡死」。
    pub fn wheel(&mut self, delta: i32) -> bool {
        let (page_x, page_y) = self.screen_to_logical(self.pointer.0, self.pointer.1);
        // 缩放态按 PRD C4 默认口径把物理滚轮量换算成逻辑像素；默认态逐字为原值。
        let step = if self.zoom_is_default() { delta as f32 } else { delta as f32 / self.zoom() };
        if page_y >= 0.0 {
            if let Some(node) = self.page.read(|page| page.scrollable_container_at(page_x, page_y, self.scroll)) {
                // 滚轮约定「向上为正」，容器偏移「向下为正」，两套符号在这里对一次（D-67）。
                let (x, y) = self.page.read(|page| page.container_scroll(node));
                if self.page.write(|page| page.set_container_scroll(node, (x, y - step))) {
                    return true;
                }
            }
        }
        let previous = self.scroll;
        self.scroll.1 -= step;
        self.scroll = self.page.read(|page| page.clamp_scroll(self.scroll));
        // 判定「是否真的动了」必须跟滚动前的值比：拿夹取后的值跟自己比永远是 false，
        // 窗口就不会重绘（旧实现的滚轮等于失效）。
        self.scroll != previous
    }

    /// 键盘滚动与快捷键。
    ///
    /// 地址栏处于编辑态时按键先交给编辑器：字符增删、插入符移动、
    /// Enter 确认导航、Esc 失焦；↑↓/PgUp/PgDn 等页面滚动键被吞掉，
    /// 后退 / 前进 / 刷新 / 首页仍然可用。非编辑态行为与 M2 完全一致。
    pub fn key(&mut self, key: Key, text: &dyn TextEngine) -> ShellCommand {
        // ① 全局六键最高优先：任何上下文编辑之前处理（Ctrl+D 绝不进 editor.insert）。
        if matches!(
            key,
            Key::Find | Key::Bookmark | Key::History | Key::ZoomIn | Key::ZoomOut | Key::ZoomReset
        ) {
            return self.global_key(key, text);
        }
        if let Some(editor) = self.editor.as_mut() {
            match key {
                Key::Escape => {
                    self.editor = None;
                    return ShellCommand::Repaint;
                }
                Key::Char(ch) => {
                    editor.insert(ch);
                    return ShellCommand::Repaint;
                }
                Key::Backspace => {
                    editor.backspace();
                    return ShellCommand::Repaint;
                }
                Key::Delete => {
                    editor.delete();
                    return ShellCommand::Repaint;
                }
                Key::Left => {
                    editor.left();
                    return ShellCommand::Repaint;
                }
                Key::Right => {
                    editor.right();
                    return ShellCommand::Repaint;
                }
                Key::Home => {
                    editor.move_home();
                    return ShellCommand::Repaint;
                }
                Key::End => {
                    editor.move_end();
                    return ShellCommand::Repaint;
                }
                Key::Enter => return self.commit_address(text),
                // 编辑态再按 Ctrl+L：重新清空，方便整行推翻重输
                Key::FocusAddress => {
                    self.editor = Some(AddressEditor::new(String::new()));
                    return ShellCommand::Repaint;
                }
                // 编辑态不触发页面滚动键
                Key::Up | Key::Down | Key::PageUp | Key::PageDown => return ShellCommand::None,
                // 后退 / 前进 / 刷新 / 首页仍可用，落到下面的原有分支
                Key::Back | Key::Forward | Key::Reload | Key::HomePage => {}
                // ① 已拦截六键；此处仅满足穷尽匹配，不可达但绝不 panic。
                Key::Find | Key::Bookmark | Key::History | Key::ZoomIn | Key::ZoomOut | Key::ZoomReset => return ShellCommand::None,
                // 窗口命令键：关窗在旧单窗口路径等价于退出；其余由多窗口循环前置处理。
                Key::CloseWindow => return ShellCommand::Quit,
                Key::NewWindow | Key::NextWindow | Key::SwitchWindow(_) => return ShellCommand::None,
            }
        }
        // ② 查找态与历史浮层态：互斥，查找优先。
        if self.find.is_some() {
            return self.find_key(key, text);
        }
        if self.history_overlay.is_some() {
            return self.overlay_key(key, text);
        }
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
            Key::PageDown => self.scroll_by(self.page.read(|page| page.viewport()).height * 0.8),
            Key::PageUp => self.scroll_by(-self.page.read(|page| page.viewport()).height * 0.8),
            Key::Home => {
                self.scroll.1 = 0.0;
                self.scroll = self.page.read(|page| page.clamp_scroll(self.scroll));
                ShellCommand::Repaint
            }
            Key::End => {
                self.scroll.1 = f32::INFINITY;
                self.scroll = self.page.read(|page| page.clamp_scroll(self.scroll));
                ShellCommand::Repaint
            }
            // Ctrl+L：聚焦地址栏（交互约定：清空现有文本、插入符到行首）
            Key::FocusAddress => {
                self.editor = Some(AddressEditor::new(String::new()));
                ShellCommand::Repaint
            }
            // 页面态下这些键没有动作（←/→/Enter/Backspace/Delete/字符键）
            Key::Left | Key::Right | Key::Enter | Key::Backspace | Key::Delete | Key::Char(_) => {
                ShellCommand::None
            }
            // ① 已拦截六键；此处仅满足穷尽匹配，不可达但绝不 panic。
            Key::Find | Key::Bookmark | Key::History | Key::ZoomIn | Key::ZoomOut | Key::ZoomReset => ShellCommand::None,
            // 窗口命令键：关窗在旧单窗口路径等价于退出；其余由多窗口循环前置处理。
            Key::CloseWindow => ShellCommand::Quit,
            Key::NewWindow | Key::NextWindow | Key::SwitchWindow(_) => ShellCommand::None,
        }
    }

    /// 全局快捷键：查找、收藏、历史与三档缩放在一切上下文编辑之前统一处理。
    fn global_key(&mut self, key: Key, text: &dyn TextEngine) -> ShellCommand {
        match key {
            Key::Find => {
                // R1：开查找先关历史浮层；编辑态焦点让给查找框。
                self.history_overlay = None;
                self.editor = None;
                if self.find.is_some() {
                    return self.advance_find();
                }
                let state = FindState::new(&self.last_query);
                self.find = Some(state);
                self.refresh_find_status();
                self.find_generation = self.paint_generation;
                ShellCommand::Repaint
            }
            Key::Bookmark => self.toggle_current_bookmark(),
            Key::History => {
                // R2：开浮层先清查找态与高亮；再按 Ctrl+H 关闭浮层。
                self.close_find();
                self.editor = None;
                if self.history_overlay.is_some() {
                    self.history_overlay = None;
                    return ShellCommand::Repaint;
                }
                let overlay = HistoryOverlay::new(&self.history, self.index);
                if overlay.entries.len() < 2 {
                    self.status = Some("没有更早的访问记录".to_string());
                }
                self.history_overlay = Some(overlay);
                ShellCommand::Repaint
            }
            Key::ZoomIn => self.apply_zoom(self.zoom_percent.saturating_add(ZOOM_STEP_PERCENT), text),
            Key::ZoomOut => self.apply_zoom(self.zoom_percent.saturating_sub(ZOOM_STEP_PERCENT), text),
            Key::ZoomReset => self.apply_zoom(100, text),
            _ => ShellCommand::None,
        }
    }

    /// 查找态键位：查询编辑优先于页面滚动；Escape 只关查找不退出。
    fn find_key(&mut self, key: Key, text: &dyn TextEngine) -> ShellCommand {
        match key {
            Key::Escape => {
                self.close_find();
                ShellCommand::Repaint
            }
            Key::Char(ch) => {
                if let Some(state) = self.find.as_mut() {
                    state.editor_mut().insert(ch);
                }
                self.refresh_find_status();
                self.find_generation = self.paint_generation;
                ShellCommand::Repaint
            }
            Key::Backspace => {
                if let Some(state) = self.find.as_mut() {
                    state.editor_mut().backspace();
                }
                self.refresh_find_status();
                self.find_generation = self.paint_generation;
                ShellCommand::Repaint
            }
            Key::Delete => {
                if let Some(state) = self.find.as_mut() {
                    state.editor_mut().delete();
                }
                self.refresh_find_status();
                self.find_generation = self.paint_generation;
                ShellCommand::Repaint
            }
            Key::Left => {
                if let Some(state) = self.find.as_mut() {
                    state.editor_mut().left();
                }
                ShellCommand::Repaint
            }
            Key::Right => {
                if let Some(state) = self.find.as_mut() {
                    state.editor_mut().right();
                }
                ShellCommand::Repaint
            }
            Key::Home => {
                if let Some(state) = self.find.as_mut() {
                    state.editor_mut().move_home();
                }
                ShellCommand::Repaint
            }
            Key::End => {
                if let Some(state) = self.find.as_mut() {
                    state.editor_mut().move_end();
                }
                ShellCommand::Repaint
            }
            Key::Enter => self.advance_find(),
            // 查找态吞掉页面滚动键，避免在查询串里输入时页面跟着动。
            Key::Up | Key::Down | Key::PageUp | Key::PageDown => ShellCommand::None,
            // R3：Ctrl+L 切换到地址栏编辑态，关查找与浮层。
            Key::FocusAddress => {
                self.close_find();
                self.editor = Some(AddressEditor::new(String::new()));
                ShellCommand::Repaint
            }
            // 导航类键在查找态可用：先关查找，再按既有页面态语义执行。
            Key::Back | Key::Forward | Key::Reload | Key::HomePage => {
                self.close_find();
                self.key(key, text)
            }
            // ① 已拦截六键；此处仅满足穷尽匹配。
            Key::Find | Key::Bookmark | Key::History | Key::ZoomIn | Key::ZoomOut | Key::ZoomReset => ShellCommand::None,
            // 窗口命令键：关窗在旧单窗口路径等价于退出；其余由多窗口循环前置处理。
            Key::CloseWindow => ShellCommand::Quit,
            Key::NewWindow | Key::NextWindow | Key::SwitchWindow(_) => ShellCommand::None,
        }
    }

    /// 历史浮层键位：↑↓/PgUp/PgDn 移动选中项，Enter 跳转，Escape 只关浮层。
    fn overlay_key(&mut self, key: Key, text: &dyn TextEngine) -> ShellCommand {
        match key {
            Key::Escape => {
                self.history_overlay = None;
                ShellCommand::Repaint
            }
            Key::Up | Key::Down | Key::PageUp | Key::PageDown => {
                if let Some(overlay) = self.history_overlay.as_mut() {
                    let last = overlay.entries.len().saturating_sub(1);
                    let step = match key {
                        Key::PageUp => 5,
                        Key::PageDown => 5,
                        _ => 1,
                    };
                    overlay.selected = if matches!(key, Key::Up | Key::PageUp) {
                        overlay.selected.saturating_sub(step)
                    } else {
                        overlay.selected.saturating_add(step).min(last)
                    };
                }
                ShellCommand::Repaint
            }
            Key::Enter => {
                let target = self.history_overlay.as_ref().and_then(|overlay| {
                    if overlay.entries.len() < 2 {
                        None
                    } else {
                        overlay.entries.get(overlay.selected).cloned()
                    }
                });
                self.history_overlay = None;
                match target {
                    Some(target) => {
                        // D-132：直达不改历史栈，沿用既有加载与中文提示。
                        self.navigate_to(&target, text, false);
                    }
                    None => self.status = Some("没有更早的访问记录".to_string()),
                }
                ShellCommand::Repaint
            }
            // 浮层吞掉文本编辑键。
            Key::Char(_) | Key::Backspace | Key::Delete | Key::Left | Key::Right | Key::Home | Key::End => {
                ShellCommand::None
            }
            // R3：Ctrl+L 切换到地址栏编辑态，关浮层。
            Key::FocusAddress => {
                self.history_overlay = None;
                self.editor = Some(AddressEditor::new(String::new()));
                ShellCommand::Repaint
            }
            Key::Back | Key::Forward | Key::Reload | Key::HomePage => {
                self.history_overlay = None;
                self.key(key, text)
            }
            // ① 已拦截六键；此处仅满足穷尽匹配。
            Key::Find | Key::Bookmark | Key::History | Key::ZoomIn | Key::ZoomOut | Key::ZoomReset => ShellCommand::None,
            // 窗口命令键：关窗在旧单窗口路径等价于退出；其余由多窗口循环前置处理。
            Key::CloseWindow => ShellCommand::Quit,
            Key::NewWindow | Key::NextWindow | Key::SwitchWindow(_) => ShellCommand::None,
        }
    }

    /// 查找态再按 Ctrl+F 或 Enter：跳到下一命中并保留查询串。
    ///
    /// `AddressEditor` 没有选区字段，这里按其既有约定移动插入符到行尾，
    /// 查询串保持不变；QA 可检查命中下标循环与中文内容未被改动。
    fn advance_find(&mut self) -> ShellCommand {
        let status = self.find.as_mut().and_then(|state| {
            let message = state.next();
            state.editor_mut().move_home();
            state.editor_mut().move_end();
            message
        });
        if let Some(message) = status {
            self.status = Some(message);
        }
        ShellCommand::Repaint
    }

    /// 关闭查找态并保留查询串，供下次 Ctrl+F 预填。
    fn close_find(&mut self) {
        if let Some(state) = self.find.take() {
            self.last_query = state.query().to_string();
        }
    }

    /// 以当前页的片段重算命中集，并把中文提示写进状态栏。
    fn refresh_find_status(&mut self) {
        // 片段切片借用页面守卫，必须在同一次只读借用里完成重算。
        let find = &mut self.find;
        let message = self.page.read(|page| {
            let fragments = page.layout().fragments();
            find.as_mut().map(|state| state.recompute(&fragments))
        });
        if let Some(message) = message {
            self.status = Some(message);
        }
    }

    /// Ctrl+D：切换当前位置的收藏；先改内存再落盘，失败整体回滚。
    fn toggle_current_bookmark(&mut self) -> ShellCommand {
        let path = match bookmark_path() {
            Ok(path) => path,
            Err(error) => {
                self.status = Some(error);
                return ShellCommand::Repaint;
            }
        };
        let display = self.location.display();
        let previous = self.bookmarks.iter().position(|item| item.display == display);
        let added = toggle_bookmark(&mut self.bookmarks, &display);
        if let Err(error) = save_bookmarks(&path, &self.bookmarks) {
            // 提示即状态：回滚到按 Ctrl+D 之前的列表（含原有顺序）。
            if added {
                if self.bookmarks.last().is_some_and(|item| item.display == display) {
                    self.bookmarks.pop();
                }
            } else if let Some(index) = previous {
                self.bookmarks.insert(index, Bookmark { display: display.clone() });
            }
            self.status = Some(error);
            return ShellCommand::Repaint;
        }
        self.status = Some(if added { format!("已收藏：{display}") } else { "已取消收藏".to_string() });
        ShellCommand::Repaint
    }

    /// 启动时读回收藏；坏 JSON 按空列表处理并把中文原因写进状态栏。
    fn load_startup_bookmarks(&mut self) {
        let path = match bookmark_path() {
            Ok(path) => path,
            Err(error) => {
                self.status = Some(error);
                return;
            }
        };
        let (items, error) = load_bookmarks(&path);
        self.bookmarks = items;
        if let Some(error) = error {
            self.status = Some(format!("收藏文件已损坏，已按空列表处理：{error}"));
        }
    }

    /// 编辑态按 Enter：用当前文本导航。
    ///
    /// 交互约定：
    ///
    /// - 空文本（或纯空白）：只退出编辑态，不导航；
    /// - 打开成功：退出编辑态，地址栏显示新位置（`navigate_to` 清掉提示语）；
    /// - 打开失败（文件读不到、URL 拉不下来）：**保持编辑态**，输入原样保留，
    ///   中文错误照旧写进工具栏提示语，用户可直接改了再按 Enter。
    fn commit_address(&mut self, text: &dyn TextEngine) -> ShellCommand {
        let Some(editor) = self.editor.take() else {
            return ShellCommand::None;
        };
        let input = editor.text().trim().to_string();
        if input.is_empty() {
            return ShellCommand::Repaint;
        }
        let target = resolve_address_input(&input);
        self.navigate_to(&target, text, true);
        if self.status.is_some() {
            // 打开失败：navigate_to 已写提示语且未改动当前位置，留在编辑态
            self.editor = Some(editor);
        }
        ShellCommand::Repaint
    }

    fn scroll_by(&mut self, dy: f32) -> ShellCommand {
        self.scroll.1 += dy;
        self.scroll = self.page.read(|page| page.clamp_scroll(self.scroll));
        ShellCommand::Repaint
    }

    /// 鼠标按下：先判地址栏，再判工具栏按钮，最后判网页链接。返回是否需要重绘。
    ///
    /// 地址栏交互约定：
    ///
    /// - 未聚焦时点地址栏：进入编辑态，文本预填**当前位置的显示文本**
    ///   （本地路径或 URL 原文），插入符在行尾；
    /// - 编辑态点地址栏内部：把插入符移到点击处（取最近字符边界）；
    /// - 编辑态点地址栏以外：先退出编辑态，再按普通点击处理——
    ///   点到按钮 / 链接照常导航，点到空白处只是失焦。
    pub fn mouse_down(&mut self, x: f32, y: f32, text: &dyn TextEngine) -> bool {
        self.pointer = (x, y);
        let bar = address_bar_rect(self.width);
        let in_bar = x >= bar.x && x < bar.right() && y >= bar.y && y < bar.bottom();
        // 编辑态点到地址栏以外会失焦，失焦本身就需要一次重绘（去掉插入符）
        let mut blurred = false;
        if let Some(editor) = self.editor.as_mut() {
            if in_bar {
                // 点地址栏内部：插入符移到点击处
                editor.move_to(editor.caret_at_x(x - (bar.x + EDIT_INSET), text, EDIT_FONT_SIZE));
                return true;
            }
            // 点地址栏以外：退出编辑态，下面继续按普通点击处理
            self.editor = None;
            blurred = true;
        } else if in_bar {
            // R3：点地址栏也算进入编辑态，查找与浮层必须先让出焦点。
            self.close_find();
            self.history_overlay = None;
            // 聚焦：预填当前位置显示文本，插入符在行尾
            self.editor = Some(AddressEditor::new(self.location.display()));
            return true;
        }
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
            return blurred;
        }
        // 历史浮层打开时，点击条目直达该项并关浮层；点击别处只关浮层。
        if self.history_overlay.is_some() {
            let (_, rows) = self.history_overlay_geometry();
            let hit = rows.iter().position(|r| {
                x >= r.x && x < r.right() && y >= r.y && y < r.bottom()
            });
            let target = hit.and_then(|index| {
                self.history_overlay.as_ref().and_then(|overlay| overlay.entries.get(index).cloned())
            });
            self.history_overlay = None;
            if let Some(target) = target {
                self.navigate_to(&target, text, false);
            }
            return true;
        }
        let (logical_x, logical_y) = self.screen_to_logical(x, y);
        // 滑块/轨道优先于内容链接：命中灰条后绝不误触下面的链接。
        if let Some(hit) = self.hit_scrollbar(x, y) {
            self.scroll_hover = Some(hit.node);
            let max_scroll = self.page.read(|page| page.scroll_range(hit.node)).1.1;
            let (_, current) = self.page.read(|page| page.container_scroll(hit.node));
            let (current_x, _) = self.page.read(|page| page.container_scroll(hit.node));
            match hit.part {
                scrollbar_overlay::ScrollbarPart::Thumb => {
                    self.scroll_drag = Some(scrollbar_overlay::ScrollDrag {
                        node: hit.node,
                        grab_dy: logical_y - hit.thumb.y,
                        start_scroll_y: current,
                        start_pointer_y: y,
                    });
                    return true;
                }
                scrollbar_overlay::ScrollbarPart::TrackBefore | scrollbar_overlay::ScrollbarPart::TrackAfter => {
                    let step = scrollbar_overlay::track_page_step(hit.bar);
                    let target = if hit.part == scrollbar_overlay::ScrollbarPart::TrackBefore {
                        current - step
                    } else {
                        current + step
                    };
                    let next = scrollbar_overlay::clamp_scroll_y(target, max_scroll);
                    self.page.write(|page| page.set_container_scroll(hit.node, (current_x, next)));
                    return true;
                }
            }
        }
        self.scroll_hover = None;
        let href = self.page.read(|page| page.link_at(logical_x, logical_y, self.scroll));
        let Some(href) = href else {
            return blurred;
        };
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
        let (logical_x, logical_y) = self.screen_to_logical(x, y);
        self.page.read(|page| page.link_at(logical_x, logical_y, self.scroll)).is_some()
    }

    /// 打开新页面并压入历史栈（最多 100 条）。
    pub fn navigate(&mut self, target: &Path, text: &dyn TextEngine, push: bool) {
        self.navigate_to(&Location::File(target.to_path_buf()), text, push);
    }

    /// 打开一个新位置（本地文件或 URL）并压入历史栈（最多 100 条）。
    ///
    /// 只有「0 秒 meta 刷新把页面改道」时才把位置改成落地地址；普通加载仍记调用方
    /// 给的那个位置，保持地址栏与历史的既有口径。
    pub fn navigate_to(&mut self, target: &Location, text: &dyn TextEngine, push: bool) {
        let (logical_w, logical_h) = self.logical_viewport();
        let loaded = load_location(target, logical_w, logical_h, text, self.session.as_ref());
        let (page, landed) = match loaded {
            Ok(loaded) => loaded,
            Err(failure) => {
                self.status = Some(failure.message());
                return;
            }
        };
        let landed = landed.unwrap_or_else(|| target.clone());
        if push {
            self.history.truncate(self.index + 1);
            self.history.push(landed.clone());
            if self.history.len() > HISTORY_LIMIT {
                self.history.remove(0);
            }
            self.index = self.history.len() - 1;
        }
        self.path = location_display_path(&landed);
        self.location = landed.clone();
        self.page = <SharedPage as SharedPageExt>::new(page);
        self.scroll = (0.0, 0.0);
        self.status = None;
        self.bump_paint_generation();
        self.register_shared_page(&landed);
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

    /// 基础帧：默认态走冻结增量入口；缩放态走全量离屏重采样，不碰持久内容画布。
    fn base_frame(&mut self, text: &dyn TextEngine) -> Canvas {
        if self.zoom_is_default() {
            self.render_incremental(text)
        } else {
            self.render_scaled_full(text)
        }
    }

    /// 缩放态专用：逻辑视口全量绘制 → 最近邻重采样 → 原生工具栏合成。
    ///
    /// 缩放态不写 `self.content`、不跑增量、不换算脏区；回到 1.0 时由
    /// [`BrowserShell::apply_zoom`] 丢弃旧画布并强制重建，保证逐字节回到原路径。
    fn render_scaled_full(&mut self, text: &dyn TextEngine) -> Canvas {
        let (logical_w, logical_h) = self.logical_viewport();
        let mut offscreen = Canvas::new(logical_w as usize, logical_h as usize);
        self.page.read(|page| page.paint(&mut offscreen, self.scroll, text, BACKGROUND));
        let content_h = content_height(self.height);
        let content = zoom::resample_nearest(&offscreen, self.width as usize, content_h as usize);
        self.stats.full_paints += 1;
        self.stats.last_dirty = Rect::new(0.0, 0.0, self.width as f32, content_h as f32);
        self.stats.last_path = "full_zoom";
        Self::compose_frame(
            &content,
            &self.page(),
            &self.path,
            self.width,
            self.height,
            text,
            self.status.as_deref(),
            self.history_flags(),
            self.editor.as_ref(),
        )
    }

    /// 把工具栏与网页内容合成一张完整画布，方便窗口上屏与截图复用。
    pub fn render(&self, text: &dyn TextEngine) -> Canvas {
        shell_canvas(
            &self.page(),
            &self.path,
            self.scroll,
            self.width,
            self.height,
            text,
            self.status.as_deref(),
            self.history_flags(),
            self.editor.as_ref(),
        )
    }

    /// 增量绘制：只更新内容画布的脏区，再按 [`shell_canvas`] 同序合成工具栏。
    ///
    /// 首帧、尺寸变化、导航与降级走全量 `page.paint` 并重置基准；`render()` 冻结不受影响。
    pub fn render_incremental(&mut self, text: &dyn TextEngine) -> Canvas {
        let content_h = content_height(self.height);
        if content_h == 0 {
            let mut frame = Canvas::new(self.width as usize, self.height as usize);
            frame.fill(Color::WHITE);
            Self::compose_toolbar(
                &mut frame,
                &self.page(),
                &self.path,
                self.width,
                text,
                self.status.as_deref(),
                self.history_flags(),
                self.editor.as_ref(),
            );
            return frame;
        }
        let viewport = Rect::new(0.0, 0.0, self.width as f32, content_h as f32);
        let structural = self.content.is_none()
            || self.painted_size != (self.width, content_h)
            || self.painted_generation != self.paint_generation;
        let mut content = if structural {
            Canvas::new(self.width as usize, content_h as usize)
        } else {
            self.content.take().expect("非首帧必须已有持久内容画布")
        };
        let mut full_painted = false;
        let mut painted_now = false;
        if structural {
            // 首帧 / resize / 导航：页面、尺寸、容器偏移全部重建基准。
            self.page.read(|page| page.paint(&mut content, self.scroll, text, BACKGROUND));
            self.stats.full_paints += 1;
            self.stats.last_dirty = viewport;
            self.stats.last_path = "full_paint";
            self.painted_scroll = self.scroll;
            self.painted_size = (self.width, content_h);
            self.painted_generation = self.paint_generation;
            self.painted_container_scroll = self.page.read(|page| page.container_scroll_entries());
        } else {
            // ① 页面级滚动：判脏键是滚动前的值（D-85），基准恒取上次实际绘制值。
            if self.scroll != self.painted_scroll {
                let bg = self.page.read(|page| page.canvas_background(BACKGROUND));
                let next = self.page.read(|page| page.clamp_scroll(self.scroll));
                let prev = self.page.read(|page| page.clamp_scroll(self.painted_scroll));
                let (dx, dy) = (prev.0 - next.0, prev.1 - next.1);
                // 降级判据：非有限坐标 / 半透明底色 / 非整数位移 / 片段无法对齐。
                let unsafe_scroll = !self.scroll.0.is_finite()
                    || !self.scroll.1.is_finite()
                    || bg.a < 1.0
                    || (dx - dx.round()).abs() > 0.001
                    || (dy - dy.round()).abs() > 0.001;
                let mut scroll_fallback = unsafe_scroll;
                let mut dirty = Rect::ZERO;
                if !scroll_fallback {
                    dirty = self.page.write(|page| page.set_scroll(&mut content, self.scroll, self.painted_scroll, text, BACKGROUND));
                    if Self::dirty_too_large(dirty, viewport) {
                        // set_scroll 内部因半透明 / 非整数走了全量，按降级记账。
                        scroll_fallback = true;
                    }
                }
                if scroll_fallback {
                    self.full_repaint(&mut content, text, viewport, content_h);
                    full_painted = true;
                    painted_now = true;
                } else if dirty == Rect::ZERO {
                    if !painted_now {
                        self.stats.skipped += 1;
                        self.stats.last_path = "skipped";
                    }
                } else {
                    self.stats.region_paints += 1;
                    self.stats.last_dirty = dirty;
                    self.stats.last_path = "region_scroll";
                    painted_now = true;
                }
                self.painted_scroll = self.scroll;
            }
            // ② 容器偏移变化：relayout_dirty()==ZERO 也不得跳过（D-81）。
            if !full_painted {
                let current = self.page.read(|page| page.container_scroll_entries());
                let changed = Self::changed_container_nodes(&self.painted_container_scroll, &current);
                if !changed.is_empty() {
                    let clip = Self::container_dirty(&self.page(), &changed);
                    let region = clip.map(|r| r.translate(-self.scroll.0, -self.scroll.1));
                    let can_incremental = !unsafe_scroll_now(self.scroll)
                        && self.page.read(|page| page.canvas_background(BACKGROUND)).a >= 1.0
                        && region.is_some_and(|r| !Self::dirty_too_large(r, viewport));
                    if !can_incremental {
                        // 容器 clip 缺失 / 面积达标 / 坐标异常：宁可全量，不可算错。
                        self.full_repaint(&mut content, text, viewport, content_h);
                        full_painted = true;
                        painted_now = true;
                    } else {
                        let region = region.unwrap_or(Rect::ZERO);
                        let region = Self::clamp_viewport(region, viewport);
                        let dirty = self.page.write(|page| page.repaint_region(&mut content, self.scroll, text, BACKGROUND, region));
                        if dirty == Rect::ZERO {
                            if !painted_now {
                                self.stats.skipped += 1;
                                self.stats.last_path = "skipped";
                            }
                        } else {
                            self.stats.region_paints += 1;
                            self.stats.last_dirty = dirty;
                            self.stats.last_path = "region_container";
                            painted_now = true;
                        }
                        self.painted_container_scroll = current;
                    }
                }
            }
            // ③ 内容变化结算点：脏区相对 scroll 0，先 -scroll 回当前视口。
            if !full_painted {
                let dirty_0 = self.page.write(|page| page.relayout_dirty(text));
                if dirty_0 == Rect::ZERO {
                    if !painted_now {
                        self.stats.skipped += 1;
                        self.stats.last_path = "skipped";
                    }
                } else {
                    let region = Self::clamp_viewport(
                        dirty_0.translate(-self.scroll.0, -self.scroll.1),
                        viewport,
                    );
                    if !unsafe_scroll_now(self.scroll)
                        && self.page.read(|page| page.canvas_background(BACKGROUND)).a >= 1.0
                        && !Self::dirty_too_large(region, viewport)
                    {
                        let dirty = self.page.write(|page| page.repaint_region(&mut content, self.scroll, text, BACKGROUND, region));
                        if dirty == Rect::ZERO {
                            if !painted_now {
                                self.stats.skipped += 1;
                                self.stats.last_path = "skipped";
                            }
                        } else {
                            self.stats.region_paints += 1;
                            self.stats.last_dirty = dirty;
                            self.stats.last_path = "region_relayout";
                        }
                    } else {
                        self.full_repaint(&mut content, text, viewport, content_h);
                    }
                }
            }
        }
        let frame = Self::compose_frame(
            &content,
            &self.page(),
            &self.path,
            self.width,
            self.height,
            text,
            self.status.as_deref(),
            self.history_flags(),
            self.editor.as_ref(),
        );
        self.content = Some(content);
        frame
    }

    /// 只读绘制统计快照；integration tests 可在不可变绑定上调用。
    pub fn paint_stats(&self) -> PaintStats {
        self.stats
    }

    /// 查找态只读快照；非查找态返回 `None`。
    pub fn find_state(&self) -> Option<FindSnapshot> {
        self.find.as_ref().map(|state| FindSnapshot {
            query: state.query().to_string(),
            total: state.matches().len(),
            current: state.current(),
            current_rect: state.current_rect(),
        })
    }

    /// 收藏只读快照（加入顺序）。
    pub fn bookmarks(&self) -> &[Bookmark] {
        &self.bookmarks
    }

    /// 历史只读快照（全栈顺序，与 [`BrowserShell::location`] 一致）。
    pub fn history_entries(&self) -> Vec<Location> {
        self.history.clone()
    }

    /// 当前历史下标。
    pub fn history_index(&self) -> usize {
        self.index
    }

    /// 【新绘制入口】在冻结的增量帧上叠加命中高亮、查找框与历史浮层。
    ///
    /// 无查找且无浮层时直接返回 [`BrowserShell::render_incremental`] 的帧，
    /// 与冻结入口逐字节相等；叠加层只在返回的新帧上落笔，不写持久内容画布，
    /// 也不触碰 `PaintStats`。层序固定为「高亮 → 查找框 → 历史浮层」。
    pub fn render_with_overlays(&mut self, text: &dyn TextEngine) -> Canvas {
        // U7：导航 / relayout 改了 paint_generation 时先重算，防止高亮落在旧页矩形上。
        if self.find.is_some() && self.find_generation != self.paint_generation {
            self.refresh_find_status();
            self.find_generation = self.paint_generation;
        }
        let mut frame = self.base_frame(text);
        if self.find.is_none()
            && self.history_overlay.is_none()
            && self.scroll_hover.is_none()
            && self.scroll_drag.is_none()
        {
            return frame;
        }
        let viewport = Rect::new(
            0.0,
            TOOLBAR_HEIGHT as f32,
            self.width as f32,
            content_height(self.height) as f32,
        );
        // ① 命中高亮：文档坐标减 scroll 再加工具条高度，裁剪到内容区。
        if let Some(state) = self.find.as_ref() {
            let current = state.current();
            for (index, hit) in state.matches().iter().enumerate() {
                // 默认态保留原表达式的加法次序；缩放态走同一套实际比例换算。
                let window_rect = if self.zoom_is_default() {
                    hit.rect.translate(-self.scroll.0, TOOLBAR_HEIGHT as f32 - self.scroll.1)
                } else {
                    let logical = hit.rect.translate(-self.scroll.0, -self.scroll.1);
                    self.logical_rect_to_screen(logical)
                };
                let visible = clip_to(window_rect, viewport);
                if visible.width <= 0.0 || visible.height <= 0.0 {
                    continue;
                }
                let is_current = index == current;
                let fill = if is_current {
                    Color::rgba8(255, 170, 40, 110)
                } else {
                    Color::rgba8(255, 235, 130, 80)
                };
                let border = if is_current { Color::rgb8(220, 110, 20) } else { Color::rgb8(220, 190, 70) };
                let width = if is_current { 2.0 } else { 1.0 };
                frame.fill_rect(visible.x, visible.y, visible.width, visible.height, fill);
                draw_border(
                    &mut frame,
                    visible,
                    Edges::all(width),
                    Edges::all(BorderStyle::Solid),
                    Edges::all(border),
                );
            }
        }
        // ② 查找框：内容区顶部，绝不覆盖 48px 工具条。
        if let Some(state) = self.find.as_ref() {
            let box_width = (self.width as f32 - 2.0 * OVERLAY_INSET)
                .min(OVERLAY_MAX_WIDTH)
                .max(1.0);
            let box_rect = Rect::new(
                OVERLAY_INSET,
                TOOLBAR_HEIGHT as f32 + OVERLAY_INSET,
                box_width,
                FIND_BOX_HEIGHT,
            );
            frame.fill_rect(box_rect.x, box_rect.y, box_rect.width, box_rect.height, Color::rgb8(255, 252, 230));
            draw_border(
                &mut frame,
                box_rect,
                Edges::all(1.0),
                Edges::all(BorderStyle::Solid),
                Edges::all(Color::rgb8(180, 140, 40)),
            );
            let label = format!("查找：{}", state.query());
            let shown = fit_text(&label, text, EDIT_FONT_SIZE, box_rect.width - 12.0);
            text.draw(&mut frame, &shown, box_rect.x + 6.0, box_rect.y + 20.0, EDIT_FONT_SIZE, Color::rgb8(40, 40, 40));
        }
        // ③ 历史浮层：与查找框互斥，不会同屏出现。
        if let Some(overlay) = self.history_overlay.as_ref() {
            let (panel, rows) = self.history_overlay_geometry();
            frame.fill_rect(panel.x, panel.y, panel.width, panel.height, Color::rgb8(252, 252, 248));
            draw_border(
                &mut frame,
                panel,
                Edges::all(1.0),
                Edges::all(BorderStyle::Solid),
                Edges::all(Color::rgb8(120, 120, 120)),
            );
            for (index, row) in rows.iter().enumerate() {
                let selected = index == overlay.selected;
                let background = if selected { Color::rgb8(255, 224, 160) } else { Color::rgb8(246, 246, 240) };
                frame.fill_rect(row.x, row.y, row.width, row.height, background);
                let label = format!("{}. {}", index + 1, overlay.entries[index].display());
                let shown = fit_text(&label, text, 12.0, row.width - 10.0);
                let ink = if selected { Color::rgb8(90, 45, 10) } else { Color::rgb8(40, 40, 40) };
                text.draw(&mut frame, &shown, row.x + 5.0, row.y + 16.0, 12.0, ink);
            }
        }
        // ④ 滚动条滑块：只在悬停或拖动时叠加，不写持久内容画布。
        self.draw_scrollbar_overlay(&mut frame);
        frame
    }

    /// 历史浮层面板与可见行的窗口坐标矩形（绘制与鼠标命中共用）。
    fn history_overlay_geometry(&self) -> (Rect, Vec<Rect>) {
        let count = self.history_overlay.as_ref().map_or(0, |overlay| overlay.entries.len());
        let content_h = content_height(self.height) as f32;
        let width = (self.width as f32 - 2.0 * OVERLAY_INSET)
            .min(OVERLAY_MAX_WIDTH)
            .max(1.0);
        let x = OVERLAY_INSET;
        let y = TOOLBAR_HEIGHT as f32 + OVERLAY_INSET;
        let max_height = (content_h - 2.0 * OVERLAY_INSET).max(0.0);
        let wanted = 2.0 * OVERLAY_INSET + count as f32 * HISTORY_ROW_HEIGHT;
        let height = wanted.min(max_height).max(HISTORY_ROW_HEIGHT + 2.0 * OVERLAY_INSET);
        let panel = Rect::new(x, y, width, height);
        let visible = ((height - 2.0 * OVERLAY_INSET) / HISTORY_ROW_HEIGHT).floor().max(0.0) as usize;
        let mut rows = Vec::with_capacity(visible.min(count));
        for index in 0..visible.min(count) {
            rows.push(Rect::new(
                x + OVERLAY_INSET,
                y + OVERLAY_INSET + index as f32 * HISTORY_ROW_HEIGHT,
                width - 2.0 * OVERLAY_INSET,
                HISTORY_ROW_HEIGHT - 2.0,
            ));
        }
        (panel, rows)
    }

    /// 结构性变化计数 +1；下次增量绘制据此走全量并重置基准。
    fn bump_paint_generation(&mut self) {
        self.paint_generation = self.paint_generation.wrapping_add(1);
    }

    /// 把持久内容画布与工具栏按 [`shell_canvas`] 的固定顺序合成整帧画布。
    #[allow(clippy::too_many_arguments)]
    fn compose_frame(
        content: &Canvas,
        page: &Page,
        path: &Path,
        width: u32,
        height: u32,
        text: &dyn TextEngine,
        status: Option<&str>,
        history_flags: (bool, bool),
        editor: Option<&AddressEditor>,
    ) -> Canvas {
        let mut canvas = Canvas::new(width as usize, height as usize);
        canvas.fill(Color::WHITE);
        canvas.blit_canvas(content, 0, TOOLBAR_HEIGHT as i32);
        Self::compose_toolbar(&mut canvas, page, path, width, text, status, history_flags, editor);
        canvas
    }

    /// 工具栏段逐字复制自 `shell_canvas`（冻结函数零 diff），供增量入口复用。
    #[allow(clippy::too_many_arguments)]
    fn compose_toolbar(
        canvas: &mut Canvas,
        page: &Page,
        path: &Path,
        width: u32,
        text: &dyn TextEngine,
        status: Option<&str>,
        history_flags: (bool, bool),
        editor: Option<&AddressEditor>,
    ) {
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
            draw_border(canvas, r, Edges::all(1.0), Edges::all(BorderStyle::Solid), Edges::all(Color::rgb8(140, 140, 140)));
            let ink = if enabled { Color::rgb8(30, 30, 30) } else { Color::rgb8(140, 140, 140) };
            text.draw(canvas, label, r.x + 6.0, r.y + 21.0, 12.0, ink);
        }
        // 地址栏：编辑态画「编辑文本 + 插入符」；非编辑态优先显示提示语，
        // 否则显示「标题 — 路径」
        let bar = address_bar_rect(width);
        canvas.fill_rect(bar.x, bar.y, bar.width, bar.height, Color::WHITE);
        draw_border(canvas, bar, Edges::all(1.0), Edges::all(BorderStyle::Solid), Edges::all(Color::rgb8(160, 160, 160)));
        let ink = Color::rgb8(40, 40, 40);
        if let Some(editor) = editor {
            // 编辑态：文字左对齐；插入符超出内框时把整行左移、插入符顶在最右
            let inner_w = (bar.width - 2.0 * EDIT_INSET).max(1.0);
            let caret_rel = editor.caret_x(text, EDIT_FONT_SIZE);
            let text_x = if caret_rel <= inner_w {
                bar.x + EDIT_INSET
            } else {
                (bar.right() - EDIT_INSET - caret_rel).max(bar.x + 1.0)
            };
            text.draw(canvas, editor.text(), text_x, bar.y + 21.0, EDIT_FONT_SIZE, ink);
            // 插入符：一条 2px 的静态竖线（不做闪烁，宁可简单正确）
            let caret_x = (text_x + caret_rel).min(bar.right() - EDIT_INSET - 2.0).max(bar.x + 1.0);
            canvas.fill_rect(caret_x, bar.y + 8.0, 2.0, bar.height - 16.0, ink);
            // 失败提示语：编辑文本之后还有空间就挤进去，没有就放弃
            if let Some(s) = status {
                let text_w = text.advance(editor.text(), EDIT_FONT_SIZE);
                let remaining = bar.right() - EDIT_INSET - (text_x + text_w) - 8.0;
                if remaining > 60.0 {
                    let msg = fit_text(&format!("提示：{s}"), text, EDIT_FONT_SIZE, remaining);
                    text.draw(canvas, &msg, text_x + text_w + 8.0, bar.y + 21.0, EDIT_FONT_SIZE, Color::rgb8(180, 60, 40));
                }
            }
        } else {
            let label = match status {
                Some(s) => format!("提示：{s}"),
                None => format!("{} — {}", title_of(page, path), path.display()),
            };
            let ink = if status.is_some() { Color::rgb8(180, 60, 40) } else { Color::rgb8(40, 40, 40) };
            let shown = fit_text(&label, text, EDIT_FONT_SIZE, bar.width - 12.0);
            text.draw(canvas, &shown, bar.x + 6.0, bar.y + 21.0, EDIT_FONT_SIZE, ink);
        }
    }

    /// 降级全量重绘：以当前页面状态重新画整幅内容画布，并重置全部增量基准。
    fn full_repaint(&mut self, content: &mut Canvas, text: &dyn TextEngine, viewport: Rect, content_h: u32) {
        // 必须丢弃旧像素：半透明底色下 `page.paint` 用 `color.over(旧像素)` 填底，
        // 复用持久画布会二次合成变暗；冻结的 `render()` 每帧新建画布正是这个口径。
        *content = Canvas::new(self.width as usize, content_h as usize);
        self.page.read(|page| page.paint(content, self.scroll, text, BACKGROUND));
        self.stats.full_paints += 1;
        self.stats.last_dirty = viewport;
        self.stats.last_path = "full_fallback";
        self.painted_scroll = self.scroll;
        self.painted_size = (self.width, content_h);
        self.painted_generation = self.paint_generation;
        self.painted_container_scroll = self.page.read(|page| page.container_scroll_entries());
    }

    /// 脏区面积是否达到视口的 50%（含整视口）。
    fn dirty_too_large(dirty: Rect, viewport: Rect) -> bool {
        if dirty.width <= 0.0 || dirty.height <= 0.0 {
            return false;
        }
        dirty.width * dirty.height >= viewport.width * viewport.height * 0.5
    }

    /// 把脏区按视口 clamp，不 wrap（D-82）。
    fn clamp_viewport(rect: Rect, viewport: Rect) -> Rect {
        let x = rect.x.max(viewport.x);
        let y = rect.y.max(viewport.y);
        let right = rect.right().min(viewport.right());
        let bottom = rect.bottom().min(viewport.bottom());
        Rect::new(x, y, (right - x).max(0.0), (bottom - y).max(0.0))
    }

    /// 比对容器偏移基线，列出新增、变化与被移除的节点。
    fn changed_container_nodes(
        baseline: &[(zl_engine::NodeId, (f32, f32))],
        current: &[(zl_engine::NodeId, (f32, f32))],
    ) -> Vec<zl_engine::NodeId> {
        let mut changed = Vec::new();
        for (node, offset) in current {
            let same = baseline.iter().find(|(n, _)| n == node).is_some_and(|(_, old)| *old == *offset);
            if !same {
                changed.push(*node);
            }
        }
        for (node, _) in baseline {
            if !current.iter().any(|(n, _)| n == node) {
                changed.push(*node);
            }
        }
        changed.sort_by_key(|node| node.index());
        changed.dedup();
        changed
    }

    /// 变化容器的文档坐标裁剪盒并集；含右缘 10px 滚动条占位。
    /// 节点已被重排删除、clip 缺失或坐标非有限时返回 `None`（调用方降级全量）。
    fn container_dirty(page: &Page, nodes: &[zl_engine::NodeId]) -> Option<Rect> {
        let mut doc = Rect::ZERO;
        for node in nodes {
            let fragment = page
                .layout()
                .fragments()
                .into_iter()
                .find(|f| f.node == Some(*node) && f.clip.is_some())?;
            let clip = fragment.clip?;
            if !clip.x.is_finite() || !clip.y.is_finite() || !clip.width.is_finite() || !clip.height.is_finite() {
                return None;
            }
            doc = doc.union(clip);
        }
        if doc.width <= 0.0 || doc.height <= 0.0 {
            None
        } else {
            Some(doc)
        }
    }
}

/// 滚动是否含非整数 / 非有限坐标；命中即不允许区域重绘（D-84）。
fn unsafe_scroll_now(scroll: (f32, f32)) -> bool {
    if !scroll.0.is_finite() || !scroll.1.is_finite() {
        return true;
    }
    (scroll.0 - scroll.0.round()).abs() > 0.001 || (scroll.1 - scroll.1.round()).abs() > 0.001
}

fn content_height(height: u32) -> u32 {
    height.saturating_sub(TOOLBAR_HEIGHT)
}

/// 矩形求交：叠加层只在新帧的内容区落笔，交集为空时返回零宽高矩形。
fn clip_to(rect: Rect, bounds: Rect) -> Rect {
    let x = rect.x.max(bounds.x);
    let y = rect.y.max(bounds.y);
    let right = rect.right().min(bounds.right());
    let bottom = rect.bottom().min(bounds.bottom());
    Rect::new(x, y, (right - x).max(0.0), (bottom - y).max(0.0))
}

/// 地址栏矩形（窗口坐标）：四个工具栏按钮右侧的长条输入区。
///
/// 绘制（`shell_canvas`）与命中测试（`mouse_down`）共用这一个矩形，
/// 保证「画在哪里」与「点哪里聚焦」永远一致。
pub fn address_bar_rect(window_width: u32) -> Rect {
    let bar_x = BUTTON_X0 + 4.0 * (BUTTON_W + BUTTON_GAP) + 4.0;
    Rect::new(bar_x, BUTTON_Y, (window_width as f32 - bar_x - 8.0).max(1.0), BUTTON_H)
}

/// 位置的显示文本：本地路径原样，URL 当作路径文本用。
/// 页面登记用的请求地址：本地文件转成 `file:` URL，URL 原样保留。
fn location_requested_url(location: &Location) -> String {
    match location {
        Location::Url(url) => url.clone(),
        Location::File(path) => zl_platform::path::path_to_file_url(path)
            .unwrap_or_else(|_| path.display().to_string()),
    }
}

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
///
/// 这是纯绘制函数：页面、路径、滚动、窗口尺寸、工具条状态与地址栏
/// 编辑态都是平铺的输入。
///
/// 地址栏绘制约定：编辑态显示**编辑文本 + 插入符**（静态竖线，不做闪烁），
/// 文本过长时把插入符顶在内框右缘；此时若有失败提示语且右侧还有
/// 至少 60px 空间，就把提示语以红色挤在剩余空间里，放不下则不画
/// （编辑中的文本优先于提示语）。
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
    editor: Option<&AddressEditor>,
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
    // 地址栏：编辑态画「编辑文本 + 插入符」；非编辑态优先显示提示语，
    // 否则显示「标题 — 路径」
    let bar = address_bar_rect(width);
    canvas.fill_rect(bar.x, bar.y, bar.width, bar.height, Color::WHITE);
    draw_border(&mut canvas, bar, Edges::all(1.0), Edges::all(BorderStyle::Solid), Edges::all(Color::rgb8(160, 160, 160)));
    let ink = Color::rgb8(40, 40, 40);
    if let Some(editor) = editor {
        // 编辑态：文字左对齐；插入符超出内框时把整行左移、插入符顶在最右
        let inner_w = (bar.width - 2.0 * EDIT_INSET).max(1.0);
        let caret_rel = editor.caret_x(text, EDIT_FONT_SIZE);
        let text_x = if caret_rel <= inner_w {
            bar.x + EDIT_INSET
        } else {
            (bar.right() - EDIT_INSET - caret_rel).max(bar.x + 1.0)
        };
        text.draw(&mut canvas, editor.text(), text_x, bar.y + 21.0, EDIT_FONT_SIZE, ink);
        // 插入符：一条 2px 的静态竖线（不做闪烁，宁可简单正确）
        let caret_x = (text_x + caret_rel).min(bar.right() - EDIT_INSET - 2.0).max(bar.x + 1.0);
        canvas.fill_rect(caret_x, bar.y + 8.0, 2.0, bar.height - 16.0, ink);
        // 失败提示语：编辑文本之后还有空间就挤进去，没有就放弃
        if let Some(s) = status {
            let text_w = text.advance(editor.text(), EDIT_FONT_SIZE);
            let remaining = bar.right() - EDIT_INSET - (text_x + text_w) - 8.0;
            if remaining > 60.0 {
                let msg = fit_text(&format!("提示：{s}"), text, EDIT_FONT_SIZE, remaining);
                text.draw(&mut canvas, &msg, text_x + text_w + 8.0, bar.y + 21.0, EDIT_FONT_SIZE, Color::rgb8(180, 60, 40));
            }
        }
    } else {
        let label = match status {
            Some(s) => format!("提示：{s}"),
            None => format!("{} — {}", title_of(page, path), path.display()),
        };
        let ink = if status.is_some() { Color::rgb8(180, 60, 40) } else { Color::rgb8(40, 40, 40) };
        let shown = fit_text(&label, text, EDIT_FONT_SIZE, bar.width - 12.0);
        text.draw(&mut canvas, &shown, bar.x + 6.0, bar.y + 21.0, EDIT_FONT_SIZE, ink);
    }
    canvas
}

/// 打开一个位置后的结果：正常窗口，或换一种交付形态的离屏渲染。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenOutcome {
    /// 正常打开了浏览器窗口，行为与 M2 完全一致。
    Window,
    /// 走了离屏渲染，附带 PNG 路径与触发原因。
    Headless {
        /// 写出的 PNG 路径。
        path: PathBuf,
        /// 触发原因。
        reason: HeadlessReason,
    },
}

/// 离屏渲染的触发原因。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeadlessReason {
    /// 用户显式给了 `--headless`。
    Explicit,
    /// 窗口打不开，判定为没有图形会话而自动降级。
    NoDisplay,
}

/// 离屏渲染的提示文案；CLI 与测试共用同一口径。
pub fn headless_notice(reason: HeadlessReason, path: &Path) -> String {
    match reason {
        HeadlessReason::NoDisplay => {
            format!("当前环境没有图形会话，已改为离屏渲染：{}", path.display())
        }
        HeadlessReason::Explicit => format!("已按 --headless 离屏渲染：{}", path.display()),
    }
}

/// 把浏览器外壳画成 PNG；输出路径缺省沿用 `render` 的命名约定。
pub fn save_shell_png(
    shell: &BrowserShell,
    text: &dyn TextEngine,
    location: &Location,
    out: Option<&Path>,
) -> Result<PathBuf, String> {
    let canvas = shell.render(text);
    let path = out
        .map(Path::to_path_buf)
        .unwrap_or_else(|| location_display_path(location).with_extension("png"));
    canvas.save_png(&path).map_err(|error| format!("无法写入 {}：{error}", path.display()))?;
    Ok(path)
}

/// 无条件离屏渲染：显式 `--headless` 路径，不尝试打开窗口。
pub fn run_headless_at(
    location: &Location,
    width: u32,
    height: u32,
    text: &dyn TextEngine,
    session: Option<Session>,
    out: Option<&Path>,
) -> Result<PathBuf, String> {
    let shell = BrowserShell::open_location(location, width, height, text, session)?;
    save_shell_png(&shell, text, location, out)
}

/// 构造浏览器外壳，并尝试用给定 opener 打开窗口。
///
/// 窗口失败不在此处转成错误，而是把结果交回调用方：
/// 纯窗口入口原样透传，带降级的入口则改用同一张画布离屏输出。
fn shell_and_window_with<F>(
    location: &Location,
    width: u32,
    height: u32,
    text: &dyn TextEngine,
    session: Option<Session>,
    open_window: F,
) -> Result<(BrowserShell, Result<Window, String>), String>
where
    F: FnOnce(&str, u32, u32) -> Result<Window, String>,
{
    let shell = BrowserShell::open_location(location, width, height, text, session)?;
    let window = open_window(&shell.title(), width, height);
    Ok((shell, window))
}

/// 用注入的窗口打开函数决定走窗口还是离屏渲染。
///
/// 这是 [`run_window_or_headless_at`] 的可注入版本：注入点仅供测试与自定义后端使用，
/// 生产路径请走 [`run_window_or_headless_at`]。测试注入返回 `Err` 的后端，
/// 即可在有桌面会话的机器上复现「没有图形会话」，不写平台分支、不读环境变量、
/// 也不依赖任何进程级全局状态。
#[allow(clippy::too_many_arguments)]
pub fn run_window_or_headless_with<F>(
    location: &Location,
    width: u32,
    height: u32,
    text: &dyn TextEngine,
    session: Option<Session>,
    headless: bool,
    out: Option<&Path>,
    open_window: F,
) -> Result<OpenOutcome, String>
where
    F: Fn(&str, u32, u32) -> Result<Window, String>,
{
    if headless {
        let path = run_headless_at(location, width, height, text, session, out)?;
        return Ok(OpenOutcome::Headless { path, reason: HeadlessReason::Explicit });
    }
    let (shell, window) =
        shell_and_window_with(location, width, height, text, session, open_window)?;
    let window = match window {
        Ok(window) => window,
        // 打不开窗口不等于任务失败：同一张画布换个交付形态。
        Err(_) => {
            let path = save_shell_png(&shell, text, location, out)?;
            return Ok(OpenOutcome::Headless { path, reason: HeadlessReason::NoDisplay });
        }
    };
    run_window_loop(shell, window, text)?;
    Ok(OpenOutcome::Window)
}

/// 生产入口：`Window::open` 失败时自动离屏渲染而不是报错退出。
pub fn run_window_or_headless_at(
    location: &Location,
    width: u32,
    height: u32,
    text: &dyn TextEngine,
    session: Option<Session>,
    headless: bool,
    out: Option<&Path>,
) -> Result<OpenOutcome, String> {
    run_window_or_headless_with(
        location,
        width,
        height,
        text,
        session,
        headless,
        out,
        |title, w, h| Window::open(title, w, h).map_err(|error| error.to_string()),
    )
}

/// 由脚本改写后的 DOM 构造页面：窗口路径要扣掉工具栏高度。
pub fn page_from_dom_for_window(
    dom: zl_engine::Dom,
    width: u32,
    height: u32,
    text: &dyn TextEngine,
) -> Page {
    Page::from_dom(dom, viewport(width, content_height(height)), text)
}

/// [`page_from_dom_for_window`] 的带外链样式版本：脚本写回 DOM 后，`<link>` 仍然生效。
pub fn page_from_dom_with_css_for_window(
    dom: zl_engine::Dom,
    width: u32,
    height: u32,
    text: &dyn TextEngine,
    resolve: zl_engine::StylesheetResolver<'_>,
) -> Page {
    Page::from_dom_with_css(dom, viewport(width, content_height(height)), text, resolve)
}

/// 用现成页面走「窗口 / 离屏渲染」分流。
///
/// 与 [`run_window_or_headless_at`] 只差页面来源：这里不读文件，直接用调用方
/// 给的页面（例如页面脚本写回 DOM 后构造的页面），历史栈、会话与降级规则一致。
pub fn run_page_or_headless(
    page: Page,
    location: &Location,
    width: u32,
    height: u32,
    text: &dyn TextEngine,
    session: Option<Session>,
    headless: bool,
    out: Option<&Path>,
) -> Result<OpenOutcome, String> {
    let shell = BrowserShell::from_page(page, location, width, height, session);
    if headless {
        let path = save_shell_png(&shell, text, location, out)?;
        return Ok(OpenOutcome::Headless { path, reason: HeadlessReason::Explicit });
    }
    let window = match Window::open(&shell.title(), width, height) {
        Ok(window) => window,
        // 打不开窗口不等于任务失败：同一张画布换个交付形态。
        Err(_) => {
            let path = save_shell_png(&shell, text, location, out)?;
            return Ok(OpenOutcome::Headless { path, reason: HeadlessReason::NoDisplay });
        }
    };
    run_window_loop(shell, window, text)?;
    Ok(OpenOutcome::Window)
}

/// 打开一个带工具栏的浏览器窗口，直到用户关闭窗口。
pub fn run_window(path: &Path, width: u32, height: u32, text: &dyn TextEngine) -> Result<(), String> {
    run_window_at(&Location::File(path.to_path_buf()), width, height, text, None)
}

/// 可注入窗口打开函数的窗口入口；仅供测试与自定义后端使用。
///
/// 生产路径请走 [`run_window_at`]，它本就把 `Window::open` 作为默认 opener。
/// 注入的 opener 返回 `Err` 时本函数原样透传错误；若希望在无窗口时离屏渲染，
/// 请使用 [`run_window_or_headless_with`]（ Err 会转成 [`HeadlessReason::NoDisplay`]）。
/// 这里不写平台分支、不读环境变量、不设进程级全局状态。
pub fn run_window_at_with_opener<F>(
    location: &Location,
    width: u32,
    height: u32,
    text: &dyn TextEngine,
    session: Option<Session>,
    open_window: F,
) -> Result<(), String>
where
    F: Fn(&str, u32, u32) -> Result<Window, String>,
{
    let (shell, window) =
        shell_and_window_with(location, width, height, text, session, open_window)?;
    let window = window?;
    run_window_loop(shell, window, text)
}

/// 打开一个位置（本地文件或 URL）的浏览器窗口，直到用户关闭窗口。
pub fn run_window_at(
    location: &Location,
    width: u32,
    height: u32,
    text: &dyn TextEngine,
    session: Option<Session>,
) -> Result<(), String> {
    run_window_at_with_opener(location, width, height, text, session, |title, w, h| {
        Window::open(title, w, h).map_err(|error| error.to_string())
    })
}

/// 单个窗口在循环里的专属状态：标识 + 完全自含的外壳 + 独立光标状态。
struct WindowSlot {
    /// 同时是窗口集合的键与任务条里的任务标识。
    key: WindowKey,
    /// 该窗口专属外壳：页面、历史、滚动、缩放、查找与指针全独立。
    shell: BrowserShell,
    /// 该窗口专属光标状态，不跨窗共享。
    cursor: Cursor,
}

/// 多窗口轮询节流：8ms；只在有新事件或超时后返回，避免忙等。
const MULTI_POLL_TIMEOUT: Duration = Duration::from_millis(8);

/// 把指定槽的当前帧贴到它自己的窗口上（不改动标题）。
fn present_slot(set: &mut WindowSet, slot: &mut WindowSlot, text: &dyn TextEngine) {
    if let Some(window) = set.window_mut(slot.key) {
        window.present(&slot.shell.render_with_overlays(text));
    }
}

/// 重绘后更新标题并贴上最新一帧，口径与原单窗口循环一致。
fn refresh_slot(set: &mut WindowSet, slot: &mut WindowSlot, text: &dyn TextEngine) {
    if let Some(window) = set.window_mut(slot.key) {
        let title = slot.shell.title();
        window.set_title(&title);
        window.present(&slot.shell.render_with_overlays(text));
    }
}

/// 在来源外壳写中文状态栏，并把这一帧送到来源窗口。
fn report_source(set: &mut WindowSet, slot: &mut WindowSlot, text: &dyn TextEngine, message: String) {
    slot.shell.status = Some(message);
    refresh_slot(set, slot, text);
}

/// 关闭一个窗口并同步集合、槽位与任务条三处状态；返回关闭后的当前任务。
fn close_slot(
    set: &mut WindowSet,
    slots: &mut Vec<WindowSlot>,
    tasks: &mut TaskStrip,
    key: WindowKey,
) -> Option<WindowKey> {
    if let Some(slot) = slots.iter().find(|slot| slot.key == key) {
        crate::gui_page_host::retire_shell_page(slot.shell.page_id());
    }
    set.close(key);
    tasks.close(key);
    slots.retain(|slot| slot.key != key);
    tasks.active()
}

/// 把首个外壳与窗口装配成循环需要的集合、槽位与任务条。
fn first_window_state(window: Window, mut shell: BrowserShell) -> (WindowSet, Vec<WindowSlot>, TaskStrip) {
    let mut set = WindowSet::new();
    let key = set.attach(window);
    shell.window_key = Some(key);
    let mut tasks = TaskStrip::new();
    // 空任务条上的首个标识必然登记成功，并自动成为当前任务。
    let _ = tasks.open(key);
    shell.register_shared_page(&shell.location.clone());
    let slots = vec![WindowSlot { key, shell, cursor: Cursor::Arrow }];
    (set, slots, tasks)
}

/// 按来源位置与尺寸创建新窗口：先建外壳，再开窗与登记，最后贴首帧。
///
/// 任一环节失败都只写来源外壳的中文状态栏，不留下半个登记状态或窗口。
fn open_new_window<F>(
    set: &mut WindowSet,
    slots: &mut Vec<WindowSlot>,
    tasks: &mut TaskStrip,
    source_index: usize,
    text: &dyn TextEngine,
    open_window: &F,
) where
    F: Fn(&str, u32, u32) -> Result<Window, String>,
{
    if tasks.len() >= MAX_TASKS {
        report_source(set, &mut slots[source_index], text, format!("最多只能打开 {MAX_TASKS} 个窗口"));
        return;
    }
    let source_key = slots[source_index].key;
    let location = slots[source_index].shell.location().clone();
    let (width, height) = set
        .window(source_key)
        .map(|window| window.client_size())
        .unwrap_or((DEFAULT_WIDTH, content_height(DEFAULT_HEIGHT)));
    let loaded = match &location {
        Location::File(path) => BrowserShell::open(path, width, height, text),
        // 每个窗口一份全新会话，页面与网络上下文不跨窗共享。
        Location::Url(_) => BrowserShell::open_location(&location, width, height, text, Some(Session::new())),
    };
    let shell = match loaded {
        Ok(shell) => shell,
        Err(error) => {
            report_source(set, &mut slots[source_index], text, format!("新窗口加载失败：{error}"));
            return;
        }
    };
    let window = match open_window(&shell.title(), width, height) {
        Ok(window) => window,
        Err(error) => {
            report_source(set, &mut slots[source_index], text, format!("新窗口打开失败：{error}"));
            return;
        }
    };
    let key = set.attach(window);
    if !tasks.open(key) {
        set.close(key);
        report_source(set, &mut slots[source_index], text, "新窗口登记失败".to_string());
        return;
    }
    // 状态机只登记不夺焦点，成为当前窗口由这里显式完成。
    tasks.focus(key);
    slots.push(WindowSlot { key, shell, cursor: Cursor::Arrow });
    if let Some(slot) = slots.last_mut() {
        present_slot(set, slot, text);
    }
}

/// 多窗口事件循环：按事件来源标识路由到对应槽，不按当前任务决定输入目标。
///
/// 一个窗口时事件-响应序列与原单窗口循环同构；多个窗口时由任务条承担切换。
fn run_window_set_loop<F>(
    mut set: WindowSet,
    mut slots: Vec<WindowSlot>,
    mut tasks: TaskStrip,
    text: &dyn TextEngine,
    open_window: F,
) -> Result<(), String>
where
    F: Fn(&str, u32, u32) -> Result<Window, String>,
{
    // GUI 运行时只在真正有会话的窗口循环里启动；离屏与纯注入入口零副作用（D-201）。
    let has_session = slots.iter().any(|slot| slot.shell.session.is_some());
    if has_session {
        let (width, height) = slots
            .first()
            .map(|slot| (slot.shell.width, slot.shell.height))
            .unwrap_or((1024, 720));
        // 绑定失败不打断窗口：页面工具降级为 E_IO，旧窗口行为零改（§5.4）。
        let _ = crate::gui_page_host::setup_gui_runtime(width, height);
        for slot in slots.iter_mut() {
            let location = slot.shell.location.clone();
            slot.shell.register_shared_page(&location);
        }
    }
    for slot in slots.iter_mut() {
        if let Some(window) = set.window_mut(slot.key) {
            window.present(&slot.shell.render_with_overlays(text));
        }
    }
    while !tasks.is_empty() {
        // 事件循环内同步服务一条 GUI 本地短连；无请求时立即返回（D-201 / D-202）。
        if has_session {
            let _ = pump_gui_service(&mut set, &mut slots, &mut tasks, text);
        }
        let Some((key, event)) = set.poll_any_nonblocking(MULTI_POLL_TIMEOUT) else { continue; };
        let Some(source_index) = slots.iter().position(|slot| slot.key == key) else { continue; };
        // 任一窗口的键鼠/导航事件都把它置为当前页（Q2 / §5.2）。
        touch_page(slots[source_index].shell.page_id());

        // 四个命令键由循环前置拦截，不投递给外壳的普通键位处理。
        if let Event::Key(command) = event {
            match command {
                Key::NewWindow => {
                    open_new_window(&mut set, &mut slots, &mut tasks, source_index, text, &open_window);
                    continue;
                }
                Key::CloseWindow => {
                    let active = close_slot(&mut set, &mut slots, &mut tasks, key);
                    if let Some(active_key) = active {
                        if let Some(slot) = slots.iter_mut().find(|slot| slot.key == active_key) {
                            present_slot(&mut set, slot, text);
                        }
                    }
                    continue;
                }
                Key::NextWindow => {
                    if let Some(target) = tasks.next() {
                        if target != key {
                            if let Some(slot) = slots.iter_mut().find(|slot| slot.key == target) {
                                present_slot(&mut set, slot, text);
                            }
                        }
                    }
                    continue;
                }
                Key::SwitchWindow(number) => {
                    if let Some(target) = tasks.nth(number as usize) {
                        if target != key {
                            if let Some(slot) = slots.iter_mut().find(|slot| slot.key == target) {
                                present_slot(&mut set, slot, text);
                            }
                        }
                    }
                    continue;
                }
                _ => {}
            }
        }

        let mut repaint = false;
        let mut should_close = false;
        {
            let slot = &mut slots[source_index];
            match event {
                Event::Resize { width, height } => {
                    if width == 0 || height == 0 {
                        continue;
                    }
                    slot.shell.resize(width, height, text);
                    repaint = true;
                }
                Event::MouseWheel { delta } => repaint = slot.shell.wheel(delta),
                Event::MouseMove { x, y } => {
                    let dragging = slot.shell.scroll_drag.is_some();
                    slot.shell.set_pointer(x, y);
                    let cursor = if slot.shell.is_hand_cursor(x, y) { Cursor::Hand } else { Cursor::Arrow };
                    if cursor != slot.cursor {
                        if let Some(window) = set.window_mut(key) {
                            window.set_cursor(cursor);
                        }
                        slot.cursor = cursor;
                    }
                    if dragging {
                        repaint = slot.shell.drag_scroll(x, y);
                    } else {
                        continue;
                    }
                }
                Event::MouseDown { x, y } => repaint = slot.shell.mouse_down(x, y, text),
                Event::Key(normal) => {
                    // 编辑态回车等于一次**同步**取页：先把「正在打开」贴到窗口上，
                    // 否则取页期间窗口停在旧帧，用户会以为回车没反应（慢站点尤其明显）。
                    if normal == Key::Enter && slot.shell.is_editing_address() {
                        report_source(&mut set, slot, text, "正在打开，请稍候…".to_string());
                    }
                    match slot.shell.key(normal, text) {
                        ShellCommand::Quit => should_close = true,
                        ShellCommand::Repaint => repaint = true,
                        ShellCommand::None => {}
                    }
                }
                Event::MouseUp { x, y } => repaint = slot.shell.mouse_up(x, y),
            }
        }
        if repaint {
            if let Some(slot) = slots.get_mut(source_index) {
                refresh_slot(&mut set, slot, text);
            }
        }
        if should_close {
            let active = close_slot(&mut set, &mut slots, &mut tasks, key);
            if let Some(active_key) = active {
                if let Some(slot) = slots.iter_mut().find(|slot| slot.key == active_key) {
                    present_slot(&mut set, slot, text);
                }
            }
        }
    }
    if has_session {
        crate::gui_page_host::teardown_gui_runtime();
    }
    Ok(())
}

/// 统一派发入口的可注入版本：构造首个外壳与窗口后交给多窗口循环。
///
/// 没有窗口能力时保持原有离屏降级语义；注入点供测试与自定义后端使用。
#[allow(clippy::too_many_arguments)]
pub fn run_windows_or_headless_with<F>(
    location: &Location,
    width: u32,
    height: u32,
    text: &dyn TextEngine,
    session: Option<Session>,
    headless: bool,
    out: Option<&Path>,
    open_window: F,
) -> Result<OpenOutcome, String>
where
    F: Fn(&str, u32, u32) -> Result<Window, String>,
{
    if headless {
        let path = run_headless_at(location, width, height, text, session, out)?;
        return Ok(OpenOutcome::Headless { path, reason: HeadlessReason::Explicit });
    }
    let (shell, window) =
        shell_and_window_with(location, width, height, text, session, &open_window)?;
    let window = match window {
        Ok(window) => window,
        // 打不开窗口不等于任务失败：同一张画布换个交付形态。
        Err(_) => {
            let path = save_shell_png(&shell, text, location, out)?;
            return Ok(OpenOutcome::Headless { path, reason: HeadlessReason::NoDisplay });
        }
    };
    let (set, slots, tasks) = first_window_state(window, shell);
    run_window_set_loop(set, slots, tasks, text, open_window)?;
    Ok(OpenOutcome::Window)
}

/// 生产入口：`Window::open` 失败时自动离屏渲染，成功时进入多窗口循环。
pub fn run_windows_or_headless_at(
    location: &Location,
    width: u32,
    height: u32,
    text: &dyn TextEngine,
    session: Option<Session>,
    headless: bool,
    out: Option<&Path>,
) -> Result<OpenOutcome, String> {
    run_windows_or_headless_with(
        location,
        width,
        height,
        text,
        session,
        headless,
        out,
        |title, w, h| Window::open(title, w, h).map_err(|error| error.to_string()),
    )
}

/// 脚本改写 DOM 后的多窗口派发入口；只换循环，页面与样式构造沿用既有函数。
#[allow(clippy::too_many_arguments)]
pub fn run_windows_page_or_headless(
    page: Page,
    location: &Location,
    width: u32,
    height: u32,
    text: &dyn TextEngine,
    session: Option<Session>,
    headless: bool,
    out: Option<&Path>,
) -> Result<OpenOutcome, String> {
    let shell = BrowserShell::from_page(page, location, width, height, session);
    if headless {
        let path = save_shell_png(&shell, text, location, out)?;
        return Ok(OpenOutcome::Headless { path, reason: HeadlessReason::Explicit });
    }
    let window = match Window::open(&shell.title(), width, height) {
        Ok(window) => window,
        // 打不开窗口不等于任务失败：同一张画布换个交付形态。
        Err(_) => {
            let path = save_shell_png(&shell, text, location, out)?;
            return Ok(OpenOutcome::Headless { path, reason: HeadlessReason::NoDisplay });
        }
    };
    let (set, slots, tasks) = first_window_state(window, shell);
    run_window_set_loop(set, slots, tasks, text, |title, w, h| {
        Window::open(title, w, h).map_err(|error| error.to_string())
    })?;
    Ok(OpenOutcome::Window)
}

/// 显式多窗口入口：与旧的带 opener 窗口入口同构，但走多窗口循环。
///
/// 这里没有离屏降级：开窗失败原样透传错误。
pub fn run_windows_at_with_opener<F>(
    location: &Location,
    width: u32,
    height: u32,
    text: &dyn TextEngine,
    session: Option<Session>,
    open_window: F,
) -> Result<(), String>
where
    F: Fn(&str, u32, u32) -> Result<Window, String>,
{
    let (shell, window) =
        shell_and_window_with(location, width, height, text, session, &open_window)?;
    let window = window?;
    let (set, slots, tasks) = first_window_state(window, shell);
    run_window_set_loop(set, slots, tasks, text, open_window)
}

/// 窗口事件循环：事件分派沿用 M2，上屏画面统一走带叠加层的新绘制入口。
fn run_window_loop(mut shell: BrowserShell, mut window: Window, text: &dyn TextEngine) -> Result<(), String> {
    let mut cursor_state = Cursor::Arrow;
    window.present(&shell.render_with_overlays(text));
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
                let dragging = shell.scroll_drag.is_some();
                shell.set_pointer(x, y);
                let cursor = if shell.is_hand_cursor(x, y) { Cursor::Hand } else { Cursor::Arrow };
                if cursor != cursor_state {
                    window.set_cursor(cursor);
                    cursor_state = cursor;
                }
                if dragging {
                    repaint = shell.drag_scroll(x, y);
                } else {
                    continue;
                }
            }
            Event::MouseDown { x, y } => repaint = shell.mouse_down(x, y, text),
            Event::Key(key) => match shell.key(key, text) {
                ShellCommand::Quit => break,
                ShellCommand::Repaint => repaint = true,
                ShellCommand::None => {}
            },
            Event::MouseUp { x, y } => repaint = shell.mouse_up(x, y),
        }
        if repaint {
            window.set_title(&shell.title());
            window.present(&shell.render_with_overlays(text));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use zl_platform::font::{FONT_CANDIDATES_LINUX, FONT_CANDIDATES_WINDOWS};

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
        let position = |table: &[&str], name: &str| {
            table.iter().position(|candidate| *candidate == name).unwrap_or_else(|| {
                panic!("候选表里应当有 {name}")
            })
        };
        assert!(position(FONT_CANDIDATES_LINUX, "wqy-zenhei.ttc") < position(FONT_CANDIDATES_LINUX, "NotoSansCJK-Regular.ttc"));
        assert!(position(FONT_CANDIDATES_LINUX, "wqy-microhei.ttc") < position(FONT_CANDIDATES_LINUX, "NotoSansCJK-Regular.ttc"));
        assert!(position(FONT_CANDIDATES_LINUX, "wqy-microhei.ttc") < position(FONT_CANDIDATES_LINUX, "SourceHanSansSC-Regular.otf"));
        // Windows 侧仍然是黑体优先，渲染基线依赖它。
        assert_eq!(FONT_CANDIDATES_WINDOWS[0], "simhei.ttf");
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

    #[test]
    fn 滑块拖动随指针移动并被滚动范围夹取() {
        let html = "<style>body{margin:0}#box{width:80px;height:40px;overflow:auto}</style><div id='box'><div style='height:400px'></div></div>";
        let page = zl_engine::Page::load(html.as_bytes(), zl_engine::Viewport { width: 200.0, height: 300.0 }, &BitmapFont);
        let mut shell = BrowserShell::from_page(
            page,
            &Location::File(PathBuf::from("eng-g7-drag.html")),
            200,
            300,
            None,
        );
        let (node, bar) = shell.page().scrollbar_rects(shell.scroll()).into_iter().next().expect("应有灰条");
        let max_scroll = shell.page().scroll_range(node).1.1;
        assert!(max_scroll > 0.0, "容器应有可滚范围");
        let thumb = scrollbar_overlay::thumb_rect(bar, max_scroll, 0.0);
        let start_x = bar.x + 5.0;
        let start_y = TOOLBAR_HEIGHT as f32 + thumb.y + thumb.height * 0.5;
        assert!(shell.mouse_down(start_x, start_y, &BitmapFont));
        assert!(shell.scroll_drag.is_some(), "按下滑块应进入拖动状态");
        assert!(shell.drag_scroll(start_x, start_y + 100.0));
        let moved = shell.page().container_scroll(node).1;
        assert!(moved > 0.0, "向下拖应增加容器滚动量");
        assert!(shell.mouse_up(start_x, start_y + 100.0));
        assert!(shell.scroll_drag.is_none(), "释放应结束拖动");
        let released = shell.page().container_scroll(node).1;
        shell.drag_scroll(start_x, start_y + 1000.0);
        assert_eq!(shell.page().container_scroll(node).1, released, "释放后拖动不再生效");
    }
}

/// QA 自造运行时拖动回归（批次 2 / 裁定 2 的运行时证据）。
///
/// 架构事实：拖动步由 `run_window_loop` 的 `MouseMove` 分支显式调用 `drag_scroll`
/// （见本文件 2584 行），`set_pointer` 只更新指针与悬停、不推进拖动；真实 GUI 窗口
/// 循环是唯一事件入口，这不是可达性缺口。因此本模块在 crate 内直调私有方法，
/// 与窗口循环该步等价，不需新增任何公开接口或改变生产代码。
#[cfg(test)]
mod qa_yan_g7_drag_runtime {
    use super::*;

    /// 自造夹具：可滚容器 + 铺满内容且延伸到灰条下方的链接；窗口尺寸异于工程师样例。
    const W: u32 = 360;
    const H: u32 = 420;
    const DRAG_HTML: &str = r#"<html><body style="margin:0">
<style>
  #qaBox { width: 96px; height: 64px; overflow: auto; border: 1px solid #2b3c4d; }
</style>
<div id="qaBox"><div style="height:520px">
  <a href="qa-drag-target.html" style="display:block;width:200px;height:300px">烛龙拖动靶标覆盖测试烛龙拖动靶标覆盖测试烛龙拖动靶标覆盖测试烛龙拖动靶标覆盖测试烛龙拖动靶标覆盖测试烛龙拖动靶标覆盖测试烛龙拖动靶标覆盖测试烛龙拖动靶标覆盖测试</a>
</div></div>
<div style="height:800px">尾部</div>
</body></html>"#;

    fn content_h() -> u32 {
        H - TOOLBAR_HEIGHT
    }

    fn shell_at(percent: u16) -> BrowserShell {
        let page = zl_engine::Page::load(
            DRAG_HTML.as_bytes(),
            zl_engine::Viewport { width: W as f32, height: content_h() as f32 },
            &BitmapFont,
        );
        let mut shell = BrowserShell::from_page(
            page,
            &Location::File(PathBuf::from("qa-yan-g7-drag.html")),
            W,
            H,
            None,
        );
        while ((shell.zoom() * 100.0).round() as u16) < percent {
            assert_eq!(shell.key(Key::ZoomIn, &BitmapFont), ShellCommand::Repaint);
        }
        assert_eq!((shell.zoom() * 100.0).round() as u16, percent);
        shell
    }

    /// 实际物理/逻辑比例；缩放态含 floor 误差，100% 档恒为 1。
    fn ratios(shell: &BrowserShell) -> (f32, f32) {
        let s = shell.zoom();
        let lw = ((W as f32 / s).floor() as usize).max(1);
        let lh = ((content_h() as f32 / s).floor() as usize).max(1);
        (lw as f32 / W as f32, lh as f32 / content_h() as f32)
    }

    /// 三档运行时拖动：滑块屏幕位移必须严格等于指针物理位移（裁定 2 行为判据）。
    #[test]
    fn 三档运行时拖动滑块严格跟随指针() {
        for percent in [100u16, 150, 200] {
            let mut shell = shell_at(percent);
            let (rx, ry) = ratios(&shell);
            let (node, bar) = shell.page().scrollbar_rects(shell.scroll())
                .into_iter().next().expect("自造夹具应有灰条");
            let max_scroll = shell.page().scroll_range(node).1 .1;
            let thumb = scrollbar_overlay::thumb_rect(bar, max_scroll, 0.0);
            let travel = bar.height - thumb.height;
            assert!(max_scroll > 0.0 && travel > 0.0, "{percent}% 档应有可拖范围");

            let screen_x = (bar.x + 5.0) / rx - 0.5;
            let screen_y = TOOLBAR_HEIGHT as f32 + (thumb.y + thumb.height * 0.5) / ry - 0.5;
            let before_path = shell.path().to_path_buf();

            // ① 按下滑块只进入拖动状态，不滚动、不导航。
            assert!(shell.mouse_down(screen_x, screen_y, &BitmapFont), "{percent}% 档应命中滑块");
            assert!(shell.scroll_drag.is_some(), "{percent}% 档按下应进入拖动");
            assert_eq!(shell.page().container_scroll(node).1, 0.0, "{percent}% 档按下不得滚动");
            assert_eq!(shell.path(), before_path, "{percent}% 档按下不得导航");

            // ② 拖动物理 40px：容器滚动量按实现量纲 Δscroll = Δpx × ry × max/travel；
            // 真正的行为判据是滑块屏幕位移 == 指针物理位移（除法实现会跑得更快）。
            let physical = 40.0_f32;
            assert!(shell.drag_scroll(screen_x, screen_y + physical), "{percent}% 档拖动应生效");
            let moved = shell.page().container_scroll(node).1;
            let wanted_scroll = physical * ry * max_scroll / travel;
            assert!(
                (moved - wanted_scroll).abs() < 0.01,
                "{percent}% 档滚动量应为 {wanted_scroll}，实际 {moved}"
            );
            let moved_thumb = scrollbar_overlay::thumb_rect(bar, max_scroll, moved);
            let thumb_top_before = TOOLBAR_HEIGHT as f32 + thumb.y / ry - 0.5;
            let thumb_top_after = TOOLBAR_HEIGHT as f32 + moved_thumb.y / ry - 0.5;
            let follow = thumb_top_after - thumb_top_before;
            assert!(
                (follow - physical).abs() < 0.5,
                "{percent}% 档滑块屏幕位移应严格跟随指针 {physical}px，实际 {follow}px"
            );
            assert_eq!(shell.path(), before_path, "{percent}% 档拖动不得导航");

            // ③ 释放后再拖不再生效。
            assert!(shell.mouse_up(screen_x, screen_y + physical));
            assert!(shell.scroll_drag.is_none(), "{percent}% 档释放应清拖动状态");
            assert!(!shell.drag_scroll(screen_x, screen_y + physical + 200.0));
            assert_eq!(
                shell.page().container_scroll(node).1,
                moved,
                "{percent}% 档释放后拖动不得再改变滚动"
            );
        }
    }

    /// 100% 档恒等：ry=1，滑块屏幕位移与指针物理位移 1:1。
    #[test]
    fn 默认档拖动位移恒等且无floor误差() {
        let mut shell = shell_at(100);
        let (rx, ry) = ratios(&shell);
        assert_eq!((rx, ry), (1.0, 1.0));
        let (node, bar) = shell.page().scrollbar_rects(shell.scroll()).into_iter().next().unwrap();
        let max_scroll = shell.page().scroll_range(node).1 .1;
        let thumb = scrollbar_overlay::thumb_rect(bar, max_scroll, 0.0);
        let screen_y = TOOLBAR_HEIGHT as f32 + thumb.y + thumb.height * 0.5;
        let screen_x = bar.x + 5.0;
        assert!(shell.mouse_down(screen_x, screen_y, &BitmapFont));
        assert!(shell.drag_scroll(screen_x, screen_y + 37.0));
        let moved = shell.page().container_scroll(node).1;
        let moved_thumb = scrollbar_overlay::thumb_rect(bar, max_scroll, moved);
        assert!(
            ((moved_thumb.y - thumb.y) - 37.0).abs() < 0.001,
            "默认档逻辑位移应恒等于物理位移 37px"
        );
    }

    /// 架构事实回归：set_pointer 只更新悬停，拖动步只在私有 drag_scroll 中推进。
    #[test]
    fn 公开set_pointer序列不推进拖动是架构事实() {
        let mut shell = shell_at(150);
        let (rx, ry) = ratios(&shell);
        let (node, bar) = shell.page().scrollbar_rects(shell.scroll()).into_iter().next().unwrap();
        let max_scroll = shell.page().scroll_range(node).1 .1;
        let thumb = scrollbar_overlay::thumb_rect(bar, max_scroll, 0.0);
        let screen_x = (bar.x + 5.0) / rx - 0.5;
        let screen_y = TOOLBAR_HEIGHT as f32 + (thumb.y + thumb.height * 0.5) / ry - 0.5;
        assert!(shell.mouse_down(screen_x, screen_y, &BitmapFont));
        assert!(shell.scroll_drag.is_some());
        shell.set_pointer(screen_x, screen_y + 60.0);
        assert_eq!(
            shell.page().container_scroll(node).1,
            0.0,
            "set_pointer 不驱动拖动；真实窗口循环在 2584 行显式调用 drag_scroll"
        );
        shell.mouse_up(screen_x, screen_y + 60.0);
    }

    /// 灰条内链接冲突点：命中优先于内容链接，三档都不导航。
    #[test]
    fn 三档拖动序列全程不误触灰条下链接() {
        for percent in [100u16, 150, 200] {
            let mut shell = shell_at(percent);
            let (rx, _) = ratios(&shell);
            let (_, bar) = shell.page().scrollbar_rects(shell.scroll()).into_iter().next().unwrap();
            let mut conflict = None;
            let mut y = bar.y + 2.0;
            while y + 1.0 < bar.bottom() {
                if shell.page().link_at(bar.x + 2.0, y, shell.scroll()).is_some() {
                    conflict = Some(y);
                    break;
                }
                y += 1.0;
            }
            let conflict_y = conflict.expect("自造夹具：灰条下应有链接文本");
            let screen_x = (bar.x + 2.0) / rx - 0.5;
            let screen_y = TOOLBAR_HEIGHT as f32 + conflict_y / ratios(&shell).1 - 0.5;
            let before_path = shell.path().to_path_buf();
            assert!(shell.mouse_down(screen_x, screen_y, &BitmapFont));
            assert_eq!(shell.path(), before_path, "{percent}% 档灰条内点击不得导航");
            assert!(shell.scroll_hover.is_some(), "{percent}% 档灰条命中应优先于链接");
            shell.mouse_up(screen_x, screen_y);
        }
    }
}

/// 一期 W6 外链 CSS 解码夹具（T04-B4 / D-221）。
///
/// 覆盖 UTF-8 逐字节兼容、`Content-Type` charset 与 CSS `@charset` 三条路径；
/// 全部是内存字节夹具，不联网、不产生 PNG。
#[cfg(test)]
mod qa_phase1_charset_tests {
    use super::{decode_css, decode_css_with_content_type};

    #[test]
    fn UTF8路径与改前逐字节一致() {
        let cases: [&[u8]; 3] = [
            b"nav a { display: inline }",
            b"/* \xe4\xb8\xad\xe6\x96\x87 */ #a { color: red }",
            b"a::after { content: \"\xff\" }",
        ];
        for bytes in cases {
            assert_eq!(decode_css(bytes), String::from_utf8_lossy(bytes).into_owned());
            assert_eq!(
                decode_css_with_content_type("text/css; charset=UTF-8", bytes),
                String::from_utf8_lossy(bytes).into_owned()
            );
        }
    }

    #[test]
    fn 响应声明_gb18030_时按既有入口解码() {
        // GB18030/GBK 的「中文」四字节。
        let bytes: [u8; 8] = [0x2f, 0x2a, 0xd6, 0xd0, 0xce, 0xc4, 0x2a, 0x2f];
        let decoded = decode_css_with_content_type("text/css; charset=gb18030", &bytes);
        assert_eq!(decoded, "/*中文*/", "响应 charset 应走 zl-net 解码器");
    }

    #[test]
    fn CSS开头_charset_规则可解码本地文件() {
        let mut bytes = b"@charset \"gbk\"; /* ".to_vec();
        bytes.extend_from_slice(&[0xd6, 0xd0, 0xce, 0xc4]);
        bytes.extend_from_slice(b" */ a { color: red }");
        let decoded = decode_css(&bytes);
        assert!(decoded.starts_with("@charset \"gbk\";"), "声明本身保留");
        assert!(decoded.contains("/* 中文 */"), "本地 GBK CSS 应正确解码，实际：{decoded:?}");
    }

    #[test]
    fn 非开头的_charset_字符串不触发编码切换() {
        let bytes = b"a { content: '@charset \"gbk\"' } /* \xe4\xb8\xad\xe6\x96\x87 */";
        assert_eq!(decode_css(bytes), String::from_utf8_lossy(bytes).into_owned());
    }
}
