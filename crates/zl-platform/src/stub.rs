//! 非 Windows 平台的占位实现：**无窗口降级后端**。
//!
//! 这一层是平台实现层，但**不含任何 `unsafe` 与系统调用绑定**：它只是
//! 一个「什么都不做」的窗口后端，用来在没有桌面会话的机器（服务器版国产
//! OS、容器、CI）上让 `Window::open` 失败得**有原因**。

use std::time::Duration;

use zl_paint::Canvas;

use super::traits::{EventSource, PlatformError, WindowBackend};
use super::{Cursor, Event};

/// 顶层窗口（当前平台不可用）。
#[derive(Debug, Default)]
pub struct Window;

impl Window {
    /// 当前平台暂不支持窗口。
    fn unsupported() -> PlatformError {
        PlatformError::Unsupported(
            "当前平台没有可用的窗口后端：Linux 与国产 OS 的窗口实现还没有立项\
             （架构 §3.5 的 X11 后端是 P11，尚未开始）；\
             可用 `zhulong open --headless --out 输出.png` 离屏渲染，\
             也可用 render / dom / layout 这些不需要窗口的命令"
                .to_string(),
        )
    }
}

impl WindowBackend for Window {
    /// 当前平台暂不支持窗口。
    fn open(_title: &str, _width: u32, _height: u32) -> Result<Self, PlatformError>
    where
        Self: Sized,
    {
        Err(Window::unsupported())
    }

    /// 客户区尺寸。
    fn client_size(&self) -> (u32, u32) {
        (0, 0)
    }

    /// 无事可做。
    fn present(&mut self, _canvas: &Canvas) {}

    /// 无事可做。
    fn set_title(&mut self, _title: &str) {}

    /// 无事可做。
    fn set_cursor(&mut self, _cursor: Cursor) {}

    /// 无事可做。
    fn repaint(&mut self) {}

    /// 没有窗口可读。
    fn read_pixel(&self, _x: u32, _y: u32) -> Option<[u8; 3]> {
        None
    }
}

impl EventSource for Window {
    /// 永远没有事件。
    fn poll_event(&mut self) -> Option<Event> {
        None
    }

    /// 永远没有事件；也不会真的等满上限（没有事件源可等）。
    fn wait_event(&mut self, _timeout: Duration) -> Option<Event> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 无窗口后端时错误要说明原因() {
        let error = Window::open("测试", 320, 240).unwrap_err();
        let text = error.to_string();
        assert!(text.contains("暂不支持"), "错误要说清是「暂不支持」：{text}");
        assert!(text.contains("窗口"), "错误里要点明缺的是窗口：{text}");
        // 也要说清「为什么」与「还能做什么」。
        assert!(text.contains("render"), "错误里应给出替代做法：{text}");
    }
}
