#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! 平台抽象层：平台能力的 trait 定义（**零 unsafe**）。
//!
//! 这一层是「内核的其余部分」与「操作系统」之间的唯一接缝：
//!
//! - 内核只认这里的 trait（[`WindowBackend`] / [`EventSink`] / [`EventSource`]），
//!   不认 Win32、X11 或任何具体系统 API；
//! - 实现放在平台实现层（`win32.rs`，将来的 `schannel.rs` / `x11.rs`），
//!   那里是**唯一**允许出现 `unsafe` 与系统调用绑定的地方。
//!
//! 错误文案一律是简体中文，并且要说明**为什么**失败——「当前平台暂不支持」
//! 与「系统拒绝了」是两回事，调用方要能分开处理。

use std::collections::VecDeque;
use std::time::Duration;

use zl_paint::Canvas;

use crate::{Cursor, Event};

/// 平台错误：所有面向用户的文案是简体中文。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlatformError {
    /// 当前平台/当前构建不支持该能力（例如没有桌面会话时的窗口）。
    Unsupported(String),
    /// 系统拒绝（无权限、无桌面会话、显示服务不可达）。
    PermissionDenied(String),
    /// 系统调用失败。
    Io(String),
    /// 其他。
    Other(String),
}

impl std::fmt::Display for PlatformError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported(message) => write!(f, "当前平台暂不支持这个能力：{message}"),
            Self::PermissionDenied(message) => write!(f, "系统拒绝了这次操作：{message}"),
            Self::Io(message) => write!(f, "系统调用失败：{message}"),
            Self::Other(message) => write!(f, "{message}"),
        }
    }
}

impl std::error::Error for PlatformError {}

/// 事件汇入点：后端把系统事件翻译后从这里压入。
pub trait EventSink {
    /// 压入一个内核事件。
    fn push(&mut self, event: Event);
}

/// 事件取出点：窗口后端或测试替身实现。
pub trait EventSource {
    /// 取下一个事件；没有就返回 `None`（窗口已关闭时永远 `None`）。
    fn poll_event(&mut self) -> Option<Event>;

    /// 等待下一个事件，最多等 `timeout`；超时返回 `None`。
    ///
    /// 实现要**真的**遵守这个上限：调用方（M6 的内核事件循环）拿它当
    /// 「这一段时间没有新事件」的信号用。
    fn wait_event(&mut self, timeout: Duration) -> Option<Event>;
}

/// 窗口后端：把画布放上屏幕，并把系统输入翻译成内核事件。
///
/// 线程模型：只能在创建它的线程上使用（Win32 与 X11 的要求均是）。
///
/// `open` 带 `Self: Sized` 约束，因此这个 trait 仍然是**可对象化**的
/// （`Box<dyn WindowBackend>` 是合法的），而 `open` 本身不进入虚表。
pub trait WindowBackend: EventSource {
    /// 创建并显示窗口；`width` / `height` 是客户区尺寸（物理像素）。
    fn open(title: &str, width: u32, height: u32) -> Result<Self, PlatformError>
    where
        Self: Sized;

    /// 客户区尺寸（物理像素）。
    fn client_size(&self) -> (u32, u32);

    /// 把一帧贴到窗口上。
    fn present(&mut self, canvas: &Canvas);

    /// 设置窗口标题。
    fn set_title(&mut self, title: &str);

    /// 切换鼠标指针形状。
    fn set_cursor(&mut self, cursor: Cursor);

    /// 请求系统立即重绘（走系统的重绘路径，用保留的最近一帧上屏）。
    fn repaint(&mut self);

    /// 读回客户区一个像素的 RGB（物理像素坐标）；越界或被遮挡时返回 `None`。
    fn read_pixel(&self, x: u32, y: u32) -> Option<[u8; 3]>;
}

/// 一个纯内存的事件队列：既是 [`EventSink`] 也是 [`EventSource`]。
///
/// 用途有两个：
///
/// - **测试替身**：不依赖桌面会话就能喂事件、收事件（M6 的内核事件循环）；
/// - **事件汇流点**：把多个来源（窗口后端、脚本宿主）的事件汇成一条流。
#[derive(Debug, Default)]
pub struct EventQueue {
    /// 待取的事件，按进入顺序排列。
    events: VecDeque<Event>,
}

impl EventQueue {
    /// 新建一个空队列。
    pub fn new() -> EventQueue {
        EventQueue { events: VecDeque::new() }
    }

    /// 队列里还有多少个事件。
    pub fn len(&self) -> usize {
        self.events.len()
    }

    /// 队列是不是空的。
    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    /// 清空队列。
    pub fn clear(&mut self) {
        self.events.clear();
    }
}

impl EventSink for EventQueue {
    fn push(&mut self, event: Event) {
        self.events.push_back(event);
    }
}

impl EventSource for EventQueue {
    fn poll_event(&mut self) -> Option<Event> {
        self.events.pop_front()
    }

    fn wait_event(&mut self, timeout: Duration) -> Option<Event> {
        if let Some(event) = self.events.pop_front() {
            return Some(event);
        }
        // 没有事件可取就按上限等一小会儿再问一次；到点就返回 None。
        let deadline = std::time::Instant::now() + timeout;
        while std::time::Instant::now() < deadline {
            if let Some(event) = self.events.pop_front() {
                return Some(event);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        self.events.pop_front()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Key;

    #[test]
    fn 事件队列能进出事件() {
        let mut queue = EventQueue::new();
        assert!(queue.is_empty());
        queue.push(Event::Key(Key::Escape));
        queue.push(Event::MouseMove { x: 1.0, y: 2.0 });
        assert_eq!(queue.len(), 2);
        assert_eq!(queue.poll_event(), Some(Event::Key(Key::Escape)));
        assert_eq!(queue.poll_event(), Some(Event::MouseMove { x: 1.0, y: 2.0 }));
        assert_eq!(queue.poll_event(), None);
    }

    #[test]
    fn 事件队列的等待遵守超时上限() {
        let mut queue = EventQueue::new();
        let started = std::time::Instant::now();
        assert_eq!(queue.wait_event(Duration::from_millis(50)), None);
        assert!(started.elapsed() >= Duration::from_millis(40), "应当等满了上限");
        assert!(started.elapsed() < Duration::from_secs(2), "不该等太久");
    }

    #[test]
    fn 平台错误的中文文案能区分不支持与被拒绝() {
        let unsupported = PlatformError::Unsupported("没有桌面会话".to_string());
        let denied = PlatformError::PermissionDenied("无权限".to_string());
        assert!(unsupported.to_string().contains("暂不支持"), "{unsupported}");
        assert!(denied.to_string().contains("拒绝"), "{denied}");
        assert_ne!(unsupported.to_string(), denied.to_string());
    }
}
