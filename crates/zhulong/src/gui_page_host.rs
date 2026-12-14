//! `page.open` 的 GUI 宿主骨架（D-207 / Q3）。
//!
//! 宿主只在 GUI 事件循环内构造：它借用当期的 [`WindowSet`] 与文本引擎，
//! 把 `Kernel::prepare_page` 已经加载好、但尚未登记的共享页面同步呈现为
//! **一个新窗口**。开窗失败时窗口集合不留下条目，内核也不会登记幽灵页。
//!
//! 具体的 `PageOpenHost::present_page` 实现与 `BrowserShell::from_shared_page`
//! 在 T03（GUI 共享页面集成）接线；本批先把宿主的数据形状固定下来。

use zl_platform::{WindowKey, WindowSet};
use zl_text::TextEngine;

/// GUI 侧窗口宿主：持有事件循环内的可变窗口集合借用。
pub struct GuiPageHost<'a> {
    /// 当期的窗口集合（与事件循环同一线程）。
    windows: &'a mut WindowSet,
    /// 布局与绘制共用的文本引擎。
    text: &'a dyn TextEngine,
    /// 新窗口的内容宽度。
    width: u32,
    /// 新窗口的内容高度（含工具栏）。
    height: u32,
}

impl std::fmt::Debug for GuiPageHost<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("GuiPageHost")
            .field("text", &"[dyn TextEngine]")
            .field("size", &(self.width, self.height))
            .finish_non_exhaustive()
    }
}

impl<'a> GuiPageHost<'a> {
    /// 用事件循环内的窗口集合与文本引擎构造宿主。
    pub fn new(windows: &'a mut WindowSet, text: &'a dyn TextEngine, width: u32, height: u32) -> GuiPageHost<'a> {
        GuiPageHost { windows, text, width, height }
    }

    /// 借用窗口集合（只读诊断用）。
    pub fn windows(&self) -> &WindowSet {
        self.windows
    }

    /// 借用文本引擎。
    pub fn text(&self) -> &dyn TextEngine {
        self.text
    }

    /// 新窗口尺寸。
    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// 取窗口集合的可变借用（T03 的 `present_page` 用它 `open` 新窗口）。
    pub fn windows_mut(&mut self) -> &mut WindowSet {
        self.windows
    }

    /// 当前窗口集合中下一个将分配的窗口号（诊断用）。
    pub fn next_window_key(&self) -> WindowKey {
        self.windows.next_key()
    }
}
