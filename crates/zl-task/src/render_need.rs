//! `render_need` 的真实落点（D-28 核查结论）：8 条升级规则的纯函数。

use zl_principal::{ElevationPolicy, PrincipalId};

use crate::action::{classify, ActionClass};
use crate::level::{ElevationReason, RenderLevel};
use crate::{Action, Step, StepEvent, Task};

pub use crate::level::ElevationReason as Reason;

/// 几何 API 名单；与 `zl_webapi::RL1A_APIS` 由 `tests/render_need.rs` 双向比对。
const GEOMETRY_APIS: &[&str] = &[
    "getBoundingClientRect",
    "getClientRects",
    "offsetWidth",
    "offsetHeight",
    "offsetTop",
    "offsetLeft",
    "scrollWidth",
    "scrollHeight",
    "scrollTop",
    "scrollLeft",
    "scrollX",
    "scrollY",
    "elementFromPoint",
    "scrollIntoView",
    "IntersectionObserver",
    "ResizeObserver",
    "checkVisibility",
    "Range.getBoundingClientRect",
    "Range.getClientRects",
];

/// 本步需要的渲染级别与原因码；`Deny` 策略下级别为 `L0` 但原因保留。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderNeed {
    /// 需要的渲染级别。
    pub level: RenderLevel,
    /// 触发原因（可能有多个，按规则顺序）。
    pub reasons: Vec<ElevationReason>,
}

/// 步边界的纯判定：只读任务、步与事件，不修改任何状态。
pub fn render_need(task: &Task, step: &Step, events: &[StepEvent]) -> RenderNeed {
    let mut reasons = Vec::new();

    for event in events {
        if let StepEvent::LayoutDependency { api, .. } = event {
            push_unique(&mut reasons, ElevationReason::RL1a { api: api.clone() });
        }
    }

    for action in &step.actions {
        match action {
            Action::CallApi { name, .. } => {
                if GEOMETRY_APIS.contains(&name.as_str()) {
                    push_unique(&mut reasons, ElevationReason::RL1a { api: name.clone() });
                }
                if name == "layout.get" {
                    push_unique(&mut reasons, ElevationReason::RL1d);
                }
                if matches!(name.as_str(), "screenshot" | "assert.visual" | "export.image") {
                    push_unique(&mut reasons, ElevationReason::RL2a { api: name.clone() });
                }
            }
            Action::Click { .. } | Action::Hover { .. } | Action::Drag { .. } | Action::Wheel { .. } => {
                if classify(action).0 == ActionClass::NeedsLayout {
                    let name = match action {
                        Action::Click { .. } => "click",
                        Action::Hover { .. } => "hover",
                        Action::Drag { .. } => "drag",
                        Action::Wheel { .. } => "wheel",
                        _ => "unknown",
                    };
                    push_unique(&mut reasons, ElevationReason::RL1b { action: name.to_string() });
                }
            }
            Action::Scroll { .. } => push_unique(&mut reasons, ElevationReason::RL1e),
            Action::Screenshot => {
                push_unique(&mut reasons, ElevationReason::RL2a { api: "screenshot".to_string() });
            }
            Action::Look => {
                if task.principal != PrincipalId::HUMAN {
                    push_unique(&mut reasons, ElevationReason::RL2c);
                } else {
                    push_unique(&mut reasons, ElevationReason::RL2a { api: "look".to_string() });
                }
            }
            Action::Navigate { .. } | Action::Type { .. } | Action::Extract { .. } | Action::Wait { .. } => {}
        }
    }

    if let Some(template) = &step.template {
        if template.requires_geometry {
            push_unique(&mut reasons, ElevationReason::RL1c { field: template.schema.clone() });
        }
        for field in &template.fields {
            if field.requires_geometry {
                push_unique(&mut reasons, ElevationReason::RL1c { field: field.name.clone() });
            }
            if (medium_selector(&field.name).is_some()
                || field.selector.as_deref().is_some_and(medium_selector_is))
                && requires_medium_understanding(task, &template.schema)
            {
                let selector = field.selector.clone().unwrap_or_else(|| field.name.clone());
                push_unique(&mut reasons, ElevationReason::RL2b {
                    selector,
                    medium: "screen".to_string(),
                });
            }
        }
    }

    let level = highest_level(&reasons);
    let level = if task.policy.elevation == ElevationPolicy::Deny {
        RenderLevel::L0
    } else {
        level
    };
    RenderNeed { level, reasons }
}

/// 连续升级达到阈值时给出「改为 Headless」建议；只建议，不改模式。
pub fn should_suggest_headless(task: &Task, need: &RenderNeed) -> bool {
    need.level > RenderLevel::L0 && task.consecutive_elevations >= 5
}

/// 升级原因的稳定原因码（G08 四要素之一），如 `R-L1-b`。
///
/// 与 [`reason_label`] 的中文描述并列写入时间线：原因码保证机器可读、
/// 跨版本稳定，中文描述保证用户可读。八条规则各有唯一编码。
pub fn reason_code(reason: &ElevationReason) -> &'static str {
    match reason {
        ElevationReason::RL1a { .. } => "R-L1-a",
        ElevationReason::RL1b { .. } => "R-L1-b",
        ElevationReason::RL1c { .. } => "R-L1-c",
        ElevationReason::RL1d => "R-L1-d",
        ElevationReason::RL1e => "R-L1-e",
        ElevationReason::RL2a { .. } => "R-L2-a",
        ElevationReason::RL2b { .. } => "R-L2-b",
        ElevationReason::RL2c => "R-L2-c",
    }
}

/// 原因码与中文描述并列的时间线文案，形如 `R-L1-b 指针动作 click 需要布局`。
///
/// 同时含稳定编码与可读描述，触发者信息（动作名、API 名等）保留在中文描述中。
pub fn reason_text(reason: &ElevationReason) -> String {
    format!("{} {}", reason_code(reason), reason_label(reason))
}

/// 原因码的中文短名，供时间线记录（不向用户裸抛枚举名）。
pub fn reason_label(reason: &ElevationReason) -> String {
    match reason {
        ElevationReason::RL1a { api } => format!("几何 API {api} 需要布局"),
        ElevationReason::RL1b { action } => format!("指针动作 {action} 需要布局"),
        ElevationReason::RL1c { field } => format!("模板字段 {field} 需要几何"),
        ElevationReason::RL1d => "显式请求布局快照".to_string(),
        ElevationReason::RL1e => "滚动改变视口".to_string(),
        ElevationReason::RL2a { api } => format!("视觉请求 {api} 需要绘制"),
        ElevationReason::RL2b { selector, .. } => format!("媒介选择器 {selector} 需要绘制"),
        ElevationReason::RL2c => "AI 主体请求看页面".to_string(),
    }
}

fn highest_level(reasons: &[ElevationReason]) -> RenderLevel {
    let needs_paint = reasons.iter().any(|reason| {
        matches!(reason, ElevationReason::RL2a { .. } | ElevationReason::RL2b { .. } | ElevationReason::RL2c)
    });
    if needs_paint {
        RenderLevel::L2
    } else if reasons.is_empty() {
        RenderLevel::L0
    } else {
        RenderLevel::L1
    }
}

fn push_unique(reasons: &mut Vec<ElevationReason>, reason: ElevationReason) {
    if !reasons.contains(&reason) {
        reasons.push(reason);
    }
}

fn medium_selector(selector: &str) -> Option<&'static str> {
    ["canvas", "img", "svg", "video"]
        .into_iter()
        .find(|tag| selector.contains(tag))
}

fn medium_selector_is(selector: &str) -> bool {
    medium_selector(selector).is_some()
}

fn requires_medium_understanding(task: &Task, schema: &str) -> bool {
    let keywords = ["看", "视觉", "理解", "识别", "截图"];
    keywords.iter().any(|word| task.name.contains(word) || schema.contains(word))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 几何名单覆盖全部十九项() {
        assert_eq!(GEOMETRY_APIS.len(), 19);
    }
}
