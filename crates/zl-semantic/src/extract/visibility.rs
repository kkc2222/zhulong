//! 隐藏元素分类与正文候选口径（D-22）。

use zl_css::{Display, StyleTree, Visibility};
use zl_dom::{Dom, NodeId};

pub use crate::snapshot::HiddenReason;

use super::ExtractOptions;

/// 判定节点的隐藏原因；同时命中多类时按 `display:none` → `visibility:hidden` → `aria-hidden` 顺序。
///
/// 纯函数：不修改 DOM，畸形输入不 panic。
pub fn classify_hidden(dom: &Dom, styles: &StyleTree, node: NodeId) -> Option<HiddenReason> {
    if node.index() >= dom.len() {
        return None;
    }
    if styles.get(node).is_some_and(|style| style.display == Display::None) {
        return Some(HiddenReason::DisplayNone);
    }
    if styles.get(node).is_some_and(|style| {
        matches!(style.visibility, Visibility::Hidden | Visibility::Collapse)
    }) {
        return Some(HiddenReason::VisibilityHidden);
    }
    if dom
        .attr(node, "aria-hidden")
        .is_some_and(|value| value.eq_ignore_ascii_case("true"))
    {
        return Some(HiddenReason::AriaHidden);
    }
    None
}

/// 默认剔除 `display:none` 与 `aria-hidden=true`，保留 `visibility:hidden`（AI 可读）。
pub fn should_include(opts: &ExtractOptions, reason: HiddenReason) -> bool {
    match reason {
        HiddenReason::DisplayNone => opts.include_display_none,
        HiddenReason::VisibilityHidden => opts.include_visibility_hidden,
        HiddenReason::AriaHidden => opts.include_aria_hidden,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 默认口径保留可见性隐藏剔除另两类() {
        let opts = ExtractOptions::default();
        assert!(!should_include(&opts, HiddenReason::DisplayNone));
        assert!(!should_include(&opts, HiddenReason::AriaHidden));
        assert!(should_include(&opts, HiddenReason::VisibilityHidden));
    }
}
