//! 绑定元数据：`BindingSpec` 五字段强制，`Needs` / `Effect` 无 `Default`。
//!
//! 这是三道防线的第一道：`bindings!` 宏要求每个绑定显式写出全部字段，
//! 并调用 [`is_valid_binding`] 做编译期校验，漏写即编译失败。

use zl_js::{HostFn, ObjectHandle};

/// 绑定对布局的依赖。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Needs {
    /// 不需要布局。
    None,
    /// 需要同步布局；`dispatch` 必须先发 `Host.LayoutQuery`。
    Layout,
}

/// 副作用所需的审批类型（全部为非空的具体种类）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ApprovalKind {
    /// 导航。
    Navigate,
    /// 网络请求。
    Network,
    /// DOM 写入。
    DomWrite,
}

/// 绑定的副作用等级。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Effect {
    /// 只读，无副作用。
    Read,
    /// 修改 DOM。
    WriteDom,
    /// 需要宿主审批的副作用。
    SideEffect(ApprovalKind),
}

/// 一条 Web API 绑定。
///
/// **没有 `Default`**：构造时必须逐字段写全，避免未来新增 API 漏标 `needs`。
pub struct BindingSpec {
    /// API 名（与脚本侧调用名一致）。
    pub name: &'static str,
    /// 是否需要布局。
    pub needs: Needs,
    /// 副作用等级。
    pub effect: Effect,
    /// 能力列表（空列表只用于 `Read`）。
    pub caps: &'static [&'static str],
    /// 唯一入口函数指针。
    pub handler: HostFn,
}

impl std::fmt::Debug for BindingSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BindingSpec")
            .field("name", &self.name)
            .field("needs", &self.needs)
            .field("effect", &self.effect)
            .field("caps", &self.caps)
            .finish_non_exhaustive()
    }
}

/// 编译期元数据校验：副作用/DOM 写入必须列出能力，审批类型本身不能为空。
pub const fn is_valid_binding(needs: Needs, effect: Effect, caps: &[&str]) -> bool {
    let _ = needs;
    match effect {
        Effect::Read => true,
        Effect::WriteDom => !caps.is_empty(),
        Effect::SideEffect(kind) => {
            let known = matches!(
                kind,
                ApprovalKind::Navigate | ApprovalKind::Network | ApprovalKind::DomWrite
            );
            known && !caps.is_empty()
        }
    }
}

/// `Needs` 的中文标签。
pub fn needs_label(needs: Needs) -> &'static str {
    match needs {
        Needs::None => "无需布局",
        Needs::Layout => "需要布局",
    }
}

/// `ApprovalKind` 的中文标签。
pub fn approval_label(kind: ApprovalKind) -> &'static str {
    match kind {
        ApprovalKind::Navigate => "导航审批",
        ApprovalKind::Network => "网络审批",
        ApprovalKind::DomWrite => "DOM 写入审批",
    }
}

/// `Effect` 的中文标签。
pub fn effect_label(effect: Effect) -> String {
    match effect {
        Effect::Read => "只读".to_string(),
        Effect::WriteDom => "写 DOM".to_string(),
        Effect::SideEffect(kind) => format!("副作用（{}）", approval_label(kind)),
    }
}

/// 空的 `this` 句柄，供无对象绑定的 handler 使用（编号 0 不是有效对象）。
pub const NO_THIS: ObjectHandle = ObjectHandle(0);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 副作用必须有能力列表而只读可以没有() {
        assert!(is_valid_binding(Needs::Layout, Effect::Read, &[]));
        assert!(!is_valid_binding(
            Needs::None,
            Effect::SideEffect(ApprovalKind::Network),
            &[]
        ));
        assert!(is_valid_binding(
            Needs::None,
            Effect::SideEffect(ApprovalKind::Navigate),
            &["navigate"]
        ));
    }
}
