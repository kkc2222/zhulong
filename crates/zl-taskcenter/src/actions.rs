//! 界面动作与命中映射（E17）。
//!
//! 命中规则：先看节点自身，再沿 `Dom::ancestors` 向上找最近的带
//! `data-action` 的祖先；带 `data-disabled="1"` 的元素**不产生动作**
//! （C-17），所以 M5 的任何路径都不会触发人机接管。

use zl_dom::{Dom, NodeId};
use zl_principal::ApprovalId;
use zl_task::TaskId;

/// 界面动作。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiAction {
    /// 批准审批。
    Approve {
        /// 审批标识。
        approval: ApprovalId,
    },
    /// 拒绝审批。
    Reject {
        /// 审批标识。
        approval: ApprovalId,
    },
    /// 暂停任务。
    Pause {
        /// 任务标识。
        task: TaskId,
    },
    /// 取消任务。
    Cancel {
        /// 任务标识。
        task: TaskId,
    },
    /// 导出一个任务。
    Export {
        /// 任务标识。
        task: TaskId,
    },
    /// 导出全部任务。
    ExportAll,
    /// 过滤列表。
    Filter {
        /// 过滤种类。
        kind: FilterKind,
        /// 过滤值。
        value: String,
    },
    /// 选中任务。
    Select {
        /// 任务标识。
        task: TaskId,
    },
    /// 人机接管（M5 恒不由命中产生）。
    Takeover {
        /// 任务标识。
        task: TaskId,
    },
}

/// 过滤种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterKind {
    /// 按状态。
    State,
    /// 按主体。
    Principal,
    /// 按模式。
    Mode,
}

/// 从 `T-7` 解析任务 ID。
pub fn parse_task(text: &str) -> Option<TaskId> {
    text.strip_prefix("T-")?.parse::<u64>().ok().map(TaskId)
}

/// 从 `A-7` 解析审批 ID。
pub fn parse_approval(text: &str) -> Option<ApprovalId> {
    text.strip_prefix("A-")?.parse::<u64>().ok().map(ApprovalId)
}

/// 命中映射：返回这个节点所属的最近动作。
pub fn hit_action(dom: &Dom, node: NodeId) -> Option<UiAction> {
    let mut current = Some(node);
    while let Some(id) = current {
        if let Some(name) = dom.attr(id, "data-action") {
            if dom.attr(id, "data-disabled") == Some("1") {
                return None;
            }
            return build_action(
                name,
                dom.attr(id, "data-task").unwrap_or_default(),
                dom.attr(id, "data-approval").unwrap_or_default(),
                dom.attr(id, "data-filter-kind").unwrap_or_default(),
                dom.attr(id, "data-filter-value").unwrap_or_default(),
            );
        }
        // `ancestors` 不含自身，所以这里人工接上自身后继续向上。
        current = if id == dom.document() { None } else { dom.parent(id) };
    }
    None
}

fn build_action(
    name: &str,
    task_text: &str,
    approval_text: &str,
    kind_text: &str,
    value: &str,
) -> Option<UiAction> {
    let task = parse_task(task_text);
    let approval = parse_approval(approval_text);
    match name {
        "approve" => Some(UiAction::Approve { approval: approval? }),
        "reject" => Some(UiAction::Reject { approval: approval? }),
        "pause" => Some(UiAction::Pause { task: task? }),
        "cancel" => Some(UiAction::Cancel { task: task? }),
        "export" => Some(UiAction::Export { task: task? }),
        "export-all" => Some(UiAction::ExportAll),
        "select" => Some(UiAction::Select { task: task? }),
        "takeover" => Some(UiAction::Takeover { task: task? }),
        "filter" => {
            let kind = match kind_text {
                "state" => FilterKind::State,
                "principal" => FilterKind::Principal,
                "mode" => FilterKind::Mode,
                _ => return None,
            };
            Some(UiAction::Filter { kind, value: value.to_string() })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zl_engine::StyledDocument;

    fn dom_of(html: &str) -> StyledDocument {
        StyledDocument::load(html.as_bytes(), zl_engine::Viewport { width: 400.0, height: 300.0 })
    }

    fn node_with_attr(dom: &Dom, name: &str, value: &str) -> NodeId {
        dom.descendants(dom.document())
            .find(|&id| dom.attr(id, name) == Some(value))
            .expect("测试夹具里应当有这个节点")
    }

    #[test]
    fn 命中最近的带动作祖先() {
        let styled = dom_of("<div data-action=\"approve\" data-approval=\"A-3\"><div id=\"inner\">批准</div></div>");
        let dom = styled.dom();
        let inner = node_with_attr(dom, "id", "inner");
        assert_eq!(hit_action(dom, inner), Some(UiAction::Approve { approval: ApprovalId(3) }));
    }

    #[test]
    fn 禁用元素不产生动作() {
        let styled = dom_of("<div data-action=\"takeover\" data-task=\"T-2\" data-disabled=\"1\">打开</div>");
        let dom = styled.dom();
        let node = node_with_attr(dom, "data-action", "takeover");
        assert_eq!(hit_action(dom, node), None);
    }

    #[test]
    fn 未知动作返回无动作() {
        let styled = dom_of("<div data-action=\"unknown\">未知</div>");
        let dom = styled.dom();
        let node = node_with_attr(dom, "data-action", "unknown");
        assert_eq!(hit_action(dom, node), None);
    }
}
