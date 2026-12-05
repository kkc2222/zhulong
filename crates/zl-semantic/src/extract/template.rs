//! 语义侧富模板（G06 / D-23）：`NeedsLayout` 只作升级信号，坏输入一律跳过。

use zl_css::{parse_selector, StyleTree};
use zl_dom::Dom;
use zl_json::Value;
use zl_layout::LayoutTree;
use zl_task::{DocId, TaskId};

use super::{locator, node_text};
use crate::{DocRef, ExtraRecord, Source};

/// 字段取值方式。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldAttr {
    /// 元素文本。
    Text,
    /// 元素内部文本的 HTML 近似表示；本轮取纯文本，避免伪造标签结构。
    Html,
    /// 属性值。
    Attr(String),
}

/// 字段值类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldKind {
    /// 字符串。
    Str,
    /// 整数。
    Int,
    /// 浮点数。
    Float,
    /// 布尔。
    Bool,
}

/// 模板字段。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateField {
    /// 字段名。
    pub name: String,
    /// 选择器；`None` 表示自然语言描述字段，留给模型调用点。
    pub selector: Option<String>,
    /// 取值方式。
    pub attr: FieldAttr,
    /// 值类型。
    pub kind: FieldKind,
    /// 是否需要几何信息。
    pub requires_geometry: bool,
}

/// 语义侧模板。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractTemplate {
    /// schema 名。
    pub schema: String,
    /// 是否整体需要几何（由字段传播）。
    pub requires_geometry: bool,
    /// 字段列表。
    pub fields: Vec<TemplateField>,
}

/// 几何升级信号，不是运行错误（D-23）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExtractError {
    /// 字段需要布局但当前没有布局树。
    NeedsLayout {
        /// 触发字段。
        field: String,
    },
}

impl std::fmt::Display for ExtractError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ExtractError::NeedsLayout { field } => write!(f, "字段「{field}」需要先升级到布局级"),
        }
    }
}

/// 从 M5 最小模板转换；缺项按 `Text` / `Str` 兜底。
pub fn from_task_template(src: &zl_task::ExtractTemplate) -> ExtractTemplate {
    let fields: Vec<TemplateField> = src
        .fields
        .iter()
        .map(|field| TemplateField {
            name: field.name.clone(),
            selector: field.selector.clone(),
            attr: FieldAttr::Text,
            kind: FieldKind::Str,
            requires_geometry: field.requires_geometry,
        })
        .collect();
    let requires_geometry = src.requires_geometry || fields.iter().any(|field| field.requires_geometry);
    ExtractTemplate { schema: src.schema.clone(), requires_geometry, fields }
}

/// 应用模板；坏选择器、坏属性、取不到节点都跳过并计数，返回 `Ok`。
pub fn apply_template(
    dom: &Dom,
    styles: &StyleTree,
    layout: Option<&LayoutTree>,
    tpl: &ExtractTemplate,
) -> Result<Vec<ExtraRecord>, ExtractError> {
    Ok(apply_template_report(dom, styles, layout, tpl)?.0)
}

/// 带上下文的包装入口（T05 必修）：保持 [`apply_template`] 的纯函数签名不变，
/// 但把每条记录的 `Source` 与 `NodeLocator` 填成真实的任务、文档、地址与节点。
///
/// 快照组装与知识库桥接必须走这里，避免 `TaskId(0)/DocId(0)/空 url` 的兜底
/// 值让提取结果无法回溯（K-A2）。
pub fn apply_template_with(
    dom: &Dom,
    styles: &StyleTree,
    layout: Option<&LayoutTree>,
    tpl: &ExtractTemplate,
    doc_ref: &DocRef,
    url: &str,
) -> Result<Vec<ExtraRecord>, ExtractError> {
    let mut records = apply_template_report(dom, styles, layout, tpl)?.0;
    for record in &mut records {
        record.source.task_id = doc_ref.task_id;
        record.source.url = url.to_string();
        record.node.doc = doc_ref.doc_id;
        record.node.revision = doc_ref.revision;
        record.source.node = record.node.clone();
    }
    Ok(records)
}

/// 与 [`apply_template`] 相同，但额外返回被跳过的字段数。
pub fn apply_template_report(
    dom: &Dom,
    styles: &StyleTree,
    layout: Option<&LayoutTree>,
    tpl: &ExtractTemplate,
) -> Result<(Vec<ExtraRecord>, usize), ExtractError> {
    let _ = styles;
    let mut records = Vec::new();
    let mut skipped = 0usize;
    if tpl.requires_geometry && layout.is_none() {
        return Err(ExtractError::NeedsLayout { field: tpl.schema.clone() });
    }
    for field in &tpl.fields {
        if field.requires_geometry && layout.is_none() {
            return Err(ExtractError::NeedsLayout { field: field.name.clone() });
        }
        let Some(selector_src) = field.selector.as_deref() else {
            skipped += 1;
            continue;
        };
        let Some(selector) = parse_selector(selector_src) else {
            skipped += 1;
            continue;
        };
        let Some(node) = dom
            .descendants(dom.document())
            .find(|&candidate| selector.matches(dom, candidate))
        else {
            skipped += 1;
            continue;
        };
        let raw = match &field.attr {
            FieldAttr::Text | FieldAttr::Html => node_text(dom, node),
            FieldAttr::Attr(name) => dom.attr(node, name).unwrap_or("").to_string(),
        };
        let Some(value) = convert(&raw, field.kind) else {
            skipped += 1;
            continue;
        };
        let mut data = Value::object();
        data.insert(&field.name, value);
        records.push(ExtraRecord {
            schema: tpl.schema.clone(),
            fields: data,
            source: Source {
                task_id: TaskId(0),
                snapshot_id: None,
                url: String::new(),
                node: locator(dom, DocId(0), node),
                extractor: "template".to_string(),
                extractor_version: "1.0.0".to_string(),
            },
            node: locator(dom, DocId(0), node),
            hidden: false,
            hidden_reason: None,
        });
    }
    Ok((records, skipped))
}

fn convert(raw: &str, kind: FieldKind) -> Option<Value> {
    match kind {
        FieldKind::Str => Some(Value::String(raw.to_string())),
        FieldKind::Int => raw.trim().parse::<i64>().ok().map(Value::Int),
        FieldKind::Float => raw.trim().parse::<f64>().ok().map(Value::Float),
        FieldKind::Bool => match raw.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "是" => Some(Value::Bool(true)),
            "false" | "0" | "否" => Some(Value::Bool(false)),
            _ => None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zl_css::compute_styles;
    use zl_dom::{Element, NodeKind};

    fn sample_dom() -> Dom {
        let mut dom = Dom::new();
        let p = dom.alloc(NodeKind::Element(Element {
            tag: "p".to_string(),
            attrs: vec![("data-price".to_string(), "1280".to_string())],
        }));
        let text = dom.alloc(NodeKind::Text("特价".to_string()));
        dom.append(dom.document(), p);
        dom.append(p, text);
        dom
    }

    #[test]
    fn 坏选择器被跳过且几何字段报信号() {
        let dom = sample_dom();
        let styles = compute_styles(&dom, &[], 800.0, 600.0);
        let tpl = ExtractTemplate {
            schema: "s".to_string(),
            requires_geometry: false,
            fields: vec![TemplateField {
                name: "坏字段".to_string(),
                selector: Some("[".to_string()),
                attr: FieldAttr::Text,
                kind: FieldKind::Str,
                requires_geometry: false,
            }],
        };
        let (records, skipped) = apply_template_report(&dom, &styles, None, &tpl).unwrap();
        assert!(records.is_empty());
        assert_eq!(skipped, 1);

        let geometric = ExtractTemplate {
            schema: "s".to_string(),
            requires_geometry: false,
            fields: vec![TemplateField {
                name: "位置".to_string(),
                selector: Some("p".to_string()),
                attr: FieldAttr::Text,
                kind: FieldKind::Str,
                requires_geometry: true,
            }],
        };
        assert_eq!(
            apply_template(&dom, &styles, None, &geometric),
            Err(ExtractError::NeedsLayout { field: "位置".to_string() })
        );
    }
}
