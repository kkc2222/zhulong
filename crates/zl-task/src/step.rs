//! 步、步内事件与提取模板。
//!
//! `ExtractTemplate.requires_geometry` 在 M5 就必须存在：M7 的 G06 会依赖它
//! 判断「提取是否需要先升级到布局级」。模板本身只给最小定义。

use crate::id::DocId;
use crate::Action;

/// 一步：一个序号下的一组动作，可附带提取模板。
///
/// `Action` 含 `f32` 坐标，所以这里只派生 `PartialEq`。
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    /// 步序号（任务内单调）。
    pub seq: u32,
    /// 本步要执行的动作。
    pub actions: Vec<Action>,
    /// 可选的提取模板。
    pub template: Option<ExtractTemplate>,
}

/// 步内发生的事件。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepEvent {
    /// 某个 API 触发了布局依赖。
    LayoutDependency {
        /// API 名。
        api: String,
        /// 文档。
        doc: DocId,
        /// 节点。
        node: u32,
    },
    /// 发起了一次网络请求。
    NetRequest {
        /// 请求地址。
        url: String,
        /// 流量字节数。
        bytes: u64,
    },
    /// DOM 发生变化。
    DomMutation {
        /// 文档。
        doc: DocId,
        /// 版本号。
        revision: u32,
    },
    /// 定时器触发。
    Timer {
        /// 触发时刻（单调纳秒）。
        at_ms: u64,
    },
    /// 调用模型。
    ModelCall {
        /// 调用目的。
        purpose: String,
        /// 输入字符数。
        input_chars: usize,
        /// 输出字符数。
        output_chars: usize,
    },
}

/// 提取模板（M5 最小定义）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractTemplate {
    /// 模板标识。
    pub schema: String,
    /// 是否需要几何信息（M5 必须存在，M7 消费）。
    pub requires_geometry: bool,
    /// 字段列表。
    pub fields: Vec<TemplateField>,
}

/// 提取模板里的一个字段。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateField {
    /// 字段名。
    pub name: String,
    /// 选择器（可选）。
    pub selector: Option<String>,
    /// 该字段是否需要几何信息。
    pub requires_geometry: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 最小提取模板可构造() {
        let template = ExtractTemplate {
            schema: "退改签规则".to_string(),
            requires_geometry: false,
            fields: vec![TemplateField {
                name: "标题".to_string(),
                selector: Some("h1".to_string()),
                requires_geometry: false,
            }],
        };
        let step = Step { seq: 1, actions: vec![Action::Look], template: Some(template.clone()) };
        assert_eq!(step.seq, 1);
        assert_eq!(step.template, Some(template));
    }

    #[test]
    fn 几何依赖标记可独立设置() {
        let template = ExtractTemplate {
            schema: "s".to_string(),
            requires_geometry: false,
            fields: vec![TemplateField {
                name: "按钮".to_string(),
                selector: None,
                requires_geometry: true,
            }],
        };
        assert!(!template.requires_geometry);
        assert!(template.fields[0].requires_geometry);
    }
}
