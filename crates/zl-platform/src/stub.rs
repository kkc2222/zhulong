//! 非 Windows 平台的占位实现。

use zl_paint::Canvas;

use super::{Cursor, Event};

/// 顶层窗口（当前平台不可用）。
pub struct Window;

impl Window {
    /// 当前平台暂不支持窗口。
    pub fn open(_title: &str, _width: u32, _height: u32) -> Result<Window, String> {
        Err("当前平台暂不支持窗口（M0 只实现了 Windows）".to_string())
    }

    /// 客户区尺寸。
    pub fn client_size(&self) -> (u32, u32) {
        (0, 0)
    }

    /// 永远没有事件。
    pub fn poll_event(&mut self) -> Option<Event> {
        None
    }

    /// 无事可做。
    pub fn present(&mut self, _canvas: &Canvas) {}

    /// 无事可做。
    pub fn set_title(&mut self, _title: &str) {}

    /// 无事可做。
    pub fn set_cursor(&mut self, _cursor: Cursor) {}

    /// 无事可做。
    pub fn repaint(&mut self) {}

    /// 没有窗口可读。
    pub fn read_pixel(&self, _x: u32, _y: u32) -> Option<[u8; 3]> {
        None
    }
}
