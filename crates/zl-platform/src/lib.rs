#![deny(unsafe_code)]
#![warn(missing_docs)]

//! 平台层：把画布放上屏幕，并把系统输入翻译成内核事件。
//!
//! 这一层分成两半（架构 §3.4）：
//!
//! - **抽象层**（[`traits`]、[`font`]、将来的 `path` / `tls`）：只写安全代码，
//!   用 trait 描述「平台能做什么」。内核的其余部分只认 trait，不认任何
//!   具体系统 API。
//! - **实现层**（`win32.rs`，将来的 `schannel.rs` / `x11.rs`）：直接声明
//!   系统 API，是整个内核里**唯一**允许出现 `unsafe` 与系统调用绑定的
//!   地方；每个实现文件自己写 `#![allow(unsafe_code)]`，覆盖 crate 根的
//!   `deny(unsafe_code)`。
//!
//! [`Window`] 是**门面**：对外的公开方法与 M2 完全一致（七个方法加上
//! `Window::open` 的 `Result<Window, String>`），内部持有一个
//! `Box<dyn WindowBackend>`。后端的选择集中在**一个** `#[cfg]` 函数
//! （[`open_platform_window`]）里，平台分支不会散落到别处。

use std::time::Duration;

use zl_paint::Canvas;

pub mod font;
pub mod path;
pub mod quota;
pub mod schannel;
pub mod text_input;
pub mod traits;
pub mod window_set;

pub use font::{FontLocator, SystemFontLocator};
pub use path::{data_dir, file_url_to_path, path_to_file_url, FileUrlParts, PathError};
pub use quota::{Job, JobLimits, JobObject, ProcessMemory, QuotaBackend, UnsupportedQuota, entropy};
pub use text_input::CharDecoder;
pub use traits::{EventQueue, EventSink, EventSource, PlatformError, WindowBackend};
pub use window_set::{WindowKey, WindowSet};

/// 鼠标指针形状。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cursor {
    /// 普通箭头。
    Arrow,
    /// 手形（悬停在链接上）。
    Hand,
}

/// 按键。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// 上方向键。
    Up,
    /// 下方向键。
    Down,
    /// Page Up。
    PageUp,
    /// Page Down。
    PageDown,
    /// Home。
    Home,
    /// End。
    End,
    /// Esc。
    Escape,
    /// Alt+←：后退。
    Back,
    /// Alt+→：前进。
    Forward,
    /// ←（不带 Alt）：编辑地址栏时把插入符左移；页面态无动作。
    Left,
    /// →（不带 Alt）：编辑地址栏时把插入符右移；页面态无动作。
    Right,
    /// Enter：编辑地址栏时确认导航；页面态无动作。
    Enter,
    /// Backspace：编辑地址栏时删除插入符前一个字符；页面态无动作。
    Backspace,
    /// Delete：编辑地址栏时删除插入符后一个字符；页面态无动作。
    Delete,
    /// 键入的可打印字符（`WM_CHAR` 翻译而来，含中文与符号）。
    Char(char),
    /// Ctrl+L：聚焦地址栏（清空文本、插入符到行首）。
    FocusAddress,
    /// F5：刷新。
    Reload,
    /// Alt+Home：回到首页。
    HomePage,
    /// Ctrl+F：页面内查找。
    Find,
    /// Ctrl+D：收藏当前页。
    Bookmark,
    /// Ctrl+H：历史记录下拉。
    History,
    /// Ctrl+=（或 Ctrl++）：放大页面。
    ZoomIn,
    /// Ctrl+-：缩小页面。
    ZoomOut,
    /// Ctrl+0：把缩放复位到 100%。
    ZoomReset,
    /// Ctrl+T：新开一个独立窗口（由多窗口循环前置拦截）。
    NewWindow,
    /// Ctrl+W / 系统关闭按钮：关闭来源窗口；单窗口下等价于退出。
    CloseWindow,
    /// Ctrl+Tab：按创建顺序循环到下一个窗口。
    NextWindow,
    /// Alt+1..9：直达第 N 个窗口（1-based，N∈1..=9）。
    SwitchWindow(u8),
}

/// 窗口事件。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Event {
    /// 客户区尺寸变化（物理像素）。
    Resize {
        /// 新宽度。
        width: u32,
        /// 新高度。
        height: u32,
    },
    /// 鼠标移动（客户区坐标）。
    MouseMove {
        /// x。
        x: f32,
        /// y。
        y: f32,
    },
    /// 鼠标左键按下。
    MouseDown {
        /// x。
        x: f32,
        /// y。
        y: f32,
    },
    /// 滚轮，一格 120。
    MouseWheel {
        /// 向上滚动为正。
        delta: i32,
    },
    /// 按键按下。
    Key(Key),
    /// 鼠标左键释放（拖动滚动条滑块用）。
    MouseUp {
        /// x。
        x: f32,
        /// y。
        y: f32,
    },
}

/// 窗口：平台无关的门面。
///
/// 七个公开方法（`client_size` / `present` / `set_title` / `set_cursor` /
/// `repaint` / `read_pixel` / `poll_event`）与 M2 一字未改，
/// [`Window::open`] 的返回类型也仍然是 `Result<Window, String>`——
/// 差别只在于内部多了一层 `Box<dyn WindowBackend>`。
pub struct Window {
    /// 具体后端。
    inner: Box<dyn WindowBackend>,
}

impl Window {
    /// 创建并显示窗口。`width` / `height` 是客户区尺寸（物理像素）。
    ///
    /// 错误文案是简体中文；无窗口能力时说明**为什么**（缺桌面会话 / 该平台未实现）。
    pub fn open(title: &str, width: u32, height: u32) -> Result<Window, String> {
        let inner = open_platform_window(title, width, height).map_err(|error| error.to_string())?;
        Ok(Window { inner })
    }

    /// 客户区尺寸（物理像素）。
    pub fn client_size(&self) -> (u32, u32) {
        self.inner.client_size()
    }

    /// 取下一个事件；没有就返回 `None`（窗口已关闭时永远 `None`）。
    ///
    /// 这是 M2 就有的**固有方法**，转发到 [`EventSource`]，所以
    /// `zhulong::run_window` 的调用点一行都不用改。
    pub fn poll_event(&mut self) -> Option<Event> {
        self.inner.poll_event()
    }

    /// 把一帧贴到窗口上。
    pub fn present(&mut self, canvas: &Canvas) {
        self.inner.present(canvas);
    }

    /// 设置窗口标题。
    pub fn set_title(&mut self, title: &str) {
        self.inner.set_title(title);
    }

    /// 切换鼠标指针形状。
    pub fn set_cursor(&mut self, cursor: Cursor) {
        self.inner.set_cursor(cursor);
    }

    /// 请求系统立即重绘（走系统的重绘路径，用保留的最近一帧上屏）。
    pub fn repaint(&mut self) {
        self.inner.repaint();
    }

    /// 读回客户区一个像素的 RGB（物理像素坐标）；越界或被遮挡时返回 `None`。
    pub fn read_pixel(&self, x: u32, y: u32) -> Option<[u8; 3]> {
        self.inner.read_pixel(x, y)
    }
}

impl EventSource for Window {
    fn poll_event(&mut self) -> Option<Event> {
        self.inner.poll_event()
    }

    fn wait_event(&mut self, timeout: Duration) -> Option<Event> {
        self.inner.wait_event(timeout)
    }
}

/// 按平台挑一个窗口后端。
///
/// **后端选择集中在这一个 `#[cfg]` 函数里**：平台分支不会散落到别处，
/// 内核的其余部分只看见 `Box<dyn WindowBackend>`。
fn open_platform_window(
    title: &str,
    width: u32,
    height: u32,
) -> Result<Box<dyn WindowBackend>, PlatformError> {
    #[cfg(windows)]
    {
        win32::Window::open(title, width, height).map(|window| Box::new(window) as Box<dyn WindowBackend>)
    }
    #[cfg(not(windows))]
    {
        stub::Window::open(title, width, height).map(|window| Box::new(window) as Box<dyn WindowBackend>)
    }
}

/// 按平台挑一个配额后端。
///
/// **这是配额能力的唯一平台分支点**，与 [`open_platform_window`] 同构：
/// 安全抽象层 [`quota`] 只认 trait，不认具体系统 API。
pub(crate) fn quota_backend() -> &'static dyn QuotaBackend {
    #[cfg(windows)]
    {
        &win32::QUOTA_BACKEND
    }
    #[cfg(not(windows))]
    {
        &quota::UNSUPPORTED_QUOTA
    }
}

#[cfg(windows)]
mod win32;

#[cfg(not(windows))]
mod stub;
