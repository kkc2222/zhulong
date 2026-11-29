//! 运行模式、渲染级别与升级原因码。
//!
//! 模式是**任务的属性**，不是状态：切换模式不改状态（M-03）。
//! 模式只给出渲染级别的**上限**，实际级别由运行期按需决定。

use std::fmt;

/// 运行模式（Task 的属性）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Mode {
    /// 语义级：默认不做布局与绘制。
    Semantic,
    /// 无头级：始终布局，按需绘制。
    Headless,
    /// 图形界面级：窗口上屏与输入事件。
    Gui,
}

impl Mode {
    /// 本模式允许的渲染级别上限：Semantic → L0、Headless → L2、Gui → L3。
    pub fn level_upper_bound(self) -> RenderLevel {
        match self {
            Mode::Semantic => RenderLevel::L0,
            Mode::Headless => RenderLevel::L2,
            Mode::Gui => RenderLevel::L3,
        }
    }

    /// 中文名称，用于任务中心徽标。
    pub fn label(self) -> &'static str {
        match self {
            Mode::Semantic => "Semantic",
            Mode::Headless => "Headless",
            Mode::Gui => "GUI",
        }
    }
}

impl fmt::Display for Mode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// 渲染级别（流水线刻度）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Ord, PartialOrd, Hash)]
pub enum RenderLevel {
    /// 解析 + DOM + 样式。
    L0,
    /// 追加布局。
    L1,
    /// 追加光栅化。
    L2,
    /// 追加窗口上屏与输入。
    L3,
}

impl RenderLevel {
    /// 中文名称。
    pub fn label(self) -> &'static str {
        match self {
            RenderLevel::L0 => "语义级",
            RenderLevel::L1 => "布局级",
            RenderLevel::L2 => "绘制级",
            RenderLevel::L3 => "显示级",
        }
    }
}

impl fmt::Display for RenderLevel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// 级别提升的原因码。
///
/// M5 只定义类型，不产生这些值；M7 的 `render_need` 会直接消费它们。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ElevationReason {
    /// 代码显式请求几何。
    RL1a {
        /// 请求几何的 API 名。
        api: String,
    },
    /// 点击 / 悬停 / 拖拽 / 滚轮等需要布局的动作。
    RL1b {
        /// 动作名。
        action: String,
    },
    /// 提取模板字段需要布局。
    RL1c {
        /// 字段名。
        field: String,
    },
    /// 布局相关的其他原因。
    RL1d,
    /// 滚动单列。
    RL1e,
    /// 截图 / 视觉断言需要绘制。
    RL2a {
        /// 请求绘制的 API 名。
        api: String,
    },
    /// 选择器命中需要具体媒介。
    RL2b {
        /// 选择器文本。
        selector: String,
        /// 媒介类型。
        medium: String,
    },
    /// 绘制相关的其他原因。
    RL2c,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 模式级别上限() {
        assert_eq!(Mode::Semantic.level_upper_bound(), RenderLevel::L0);
        assert_eq!(Mode::Headless.level_upper_bound(), RenderLevel::L2);
        assert_eq!(Mode::Gui.level_upper_bound(), RenderLevel::L3);
    }

    #[test]
    fn 级别可比较且中文名齐备() {
        assert!(RenderLevel::L0 < RenderLevel::L3);
        for level in [RenderLevel::L0, RenderLevel::L1, RenderLevel::L2, RenderLevel::L3] {
            assert!(!level.label().is_empty());
        }
    }

    #[test]
    fn 模式中文徽标() {
        assert_eq!(Mode::Gui.label(), "GUI");
        assert_eq!(Mode::Headless.label(), "Headless");
        assert_eq!(Mode::Semantic.label(), "Semantic");
    }
}
