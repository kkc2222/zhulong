//! 动作与纯函数分类。
//!
//! 分类结果同时给出渲染升级的原因码，M7 的 `render_need` 直接消费。
//!
//! # 关于 `Hover` / `Drag` / `Wheel`
//!
//! 设计 §5.4 的 `Action` 草稿只列 9 个变体，但同一节的 `ActionClass::NeedsLayout`
//! 注释与 §6.1 A-9 都要求把 `click/hover/drag/wheel` 归入需要布局的类。
//! 为了让这条验收在 M5 就能被表达和测试，这里补上三个指针动作变体：
//! 它们是**追加**变体，原 9 个变体的形状与语义完全不变。

use crate::level::ElevationReason;

/// 一步里的一个动作。
///
/// 含 `f32` 坐标，因此只派生 `PartialEq`（与 `Viewport` / `TaskSpec` 同理）。
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// 导航到地址。
    Navigate {
        /// 目标地址。
        url: String,
    },
    /// 点击坐标。
    Click {
        /// 横坐标。
        x: f32,
        /// 纵坐标。
        y: f32,
    },
    /// 输入文本。
    Type {
        /// 要输入的文本。
        text: String,
    },
    /// 滚动位移。
    Scroll {
        /// 横向位移。
        dx: f32,
        /// 纵向位移。
        dy: f32,
    },
    /// 按模板提取。
    Extract {
        /// 模板标识。
        template: String,
    },
    /// 等待若干毫秒。
    Wait {
        /// 等待毫秒数。
        ms: u64,
    },
    /// 看页面（语义视觉判断）。
    Look,
    /// 截图。
    Screenshot,
    /// 调用宿主 API。
    CallApi {
        /// API 名。
        name: String,
        /// 参数的 JSON 文本。
        args: String,
    },
    /// 悬停坐标（R-L1-b 的指针动作）。
    Hover {
        /// 横坐标。
        x: f32,
        /// 纵坐标。
        y: f32,
    },
    /// 拖拽位移（R-L1-b 的指针动作）。
    Drag {
        /// 横向位移。
        dx: f32,
        /// 纵向位移。
        dy: f32,
    },
    /// 滚轮位移（R-L1-b 的指针动作）。
    Wheel {
        /// 横向位移。
        dx: f32,
        /// 纵向位移。
        dy: f32,
    },
}

/// 动作分类（纯函数：同一 `Action` 两次分类结果相同）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionClass {
    /// 需要布局（R-L1-b）。
    NeedsLayout,
    /// 滚动单列（R-L1-e）。
    ScrollOnly,
    /// 需要绘制（R-L2-a）。
    NeedsPaint,
    /// 不触发升级。
    None,
}

/// 对动作分类，并给出对应的升级原因码。
pub fn classify(action: &Action) -> (ActionClass, Option<ElevationReason>) {
    match action {
        Action::Click { .. } => (
            ActionClass::NeedsLayout,
            Some(ElevationReason::RL1b { action: "click".to_string() }),
        ),
        Action::Hover { .. } => (
            ActionClass::NeedsLayout,
            Some(ElevationReason::RL1b { action: "hover".to_string() }),
        ),
        Action::Drag { .. } => (
            ActionClass::NeedsLayout,
            Some(ElevationReason::RL1b { action: "drag".to_string() }),
        ),
        Action::Wheel { .. } => (
            ActionClass::NeedsLayout,
            Some(ElevationReason::RL1b { action: "wheel".to_string() }),
        ),
        Action::Scroll { .. } => (ActionClass::ScrollOnly, Some(ElevationReason::RL1e)),
        Action::Look => (
            ActionClass::NeedsPaint,
            Some(ElevationReason::RL2a { api: "look".to_string() }),
        ),
        Action::Screenshot => (
            ActionClass::NeedsPaint,
            Some(ElevationReason::RL2a { api: "screenshot".to_string() }),
        ),
        Action::Navigate { .. }
        | Action::Type { .. }
        | Action::Extract { .. }
        | Action::Wait { .. }
        | Action::CallApi { .. } => (ActionClass::None, None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 指针动作归入需要布局() {
        let cases = [
            (Action::Click { x: 1.0, y: 2.0 }, "click"),
            (Action::Hover { x: 1.0, y: 2.0 }, "hover"),
            (Action::Drag { dx: 1.0, dy: 2.0 }, "drag"),
            (Action::Wheel { dx: 1.0, dy: 2.0 }, "wheel"),
        ];
        for (action, name) in cases {
            let (class, reason) = classify(&action);
            assert_eq!(class, ActionClass::NeedsLayout);
            assert_eq!(reason, Some(ElevationReason::RL1b { action: name.to_string() }));
        }
    }

    #[test]
    fn 滚动单列归入_scrollonly() {
        let (class, reason) = classify(&Action::Scroll { dx: 0.0, dy: 10.0 });
        assert_eq!(class, ActionClass::ScrollOnly);
        assert_eq!(reason, Some(ElevationReason::RL1e));
    }

    #[test]
    fn 看与截图归入需要绘制() {
        for (action, api) in [(Action::Look, "look"), (Action::Screenshot, "screenshot")] {
            let (class, reason) = classify(&action);
            assert_eq!(class, ActionClass::NeedsPaint);
            assert_eq!(reason, Some(ElevationReason::RL2a { api: api.to_string() }));
        }
    }

    #[test]
    fn 其余动作不触发升级() {
        let cases = [
            Action::Navigate { url: "https://example.com/".to_string() },
            Action::Type { text: "你好".to_string() },
            Action::Extract { template: "t".to_string() },
            Action::Wait { ms: 10 },
            Action::CallApi { name: "api".to_string(), args: "{}".to_string() },
        ];
        for action in cases {
            assert_eq!(classify(&action), (ActionClass::None, None));
        }
    }

    #[test]
    fn 同一动作两次分类结果相同() {
        let actions = [
            Action::Click { x: 3.0, y: 4.0 },
            Action::Scroll { dx: 1.0, dy: 2.0 },
            Action::Look,
            Action::Hover { x: 0.0, y: 0.0 },
            Action::Navigate { url: "u".to_string() },
        ];
        for action in actions {
            assert_eq!(classify(&action), classify(&action));
        }
    }
}
