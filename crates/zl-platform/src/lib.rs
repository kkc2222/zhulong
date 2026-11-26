#![deny(unsafe_code)]
#![warn(missing_docs)]

//! 平台层：把画布放上屏幕，并把系统输入翻译成内核事件。
//!
//! 这是整个内核里**唯一**含有 `unsafe` 的 crate，且 `unsafe` 全部封闭在私有的 `win32`
//! 模块里：那里直接声明了二十几条 Win32 API（不依赖任何第三方绑定库），除此之外的代码
//! 和其余 crate 一样受 `deny(unsafe_code)` 约束。内核的其他部分对窗口、消息循环一无所知。
//!
//! 目前只实现了 Windows；其他平台上 [`Window::open`] 返回错误。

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
    /// F5：刷新。
    Reload,
    /// Alt+Home：回到首页。
    HomePage,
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
}

#[cfg(windows)]
mod win32;

#[cfg(windows)]
pub use win32::Window;

#[cfg(not(windows))]
mod stub;

#[cfg(not(windows))]
pub use stub::Window;
