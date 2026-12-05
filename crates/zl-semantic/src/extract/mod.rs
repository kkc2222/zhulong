//! 规则提取入口（G01–G06）：纯函数、零 I/O、对坏输入容错。

pub mod blocks;
pub mod links_forms;
pub mod model_adapters;
pub mod tables;
pub mod template;
pub mod title_landmarks;
pub mod visibility;

use zl_css::StyleTree;
use zl_dom::{Dom, NodeId};
use zl_json::Value;
use zl_net::Url;
use zl_task::{DocId, TaskId, Timeline};

use crate::model::ModelGate;
use crate::{
    ExtraRecord, HiddenReason, NodeLocator, SemanticSnapshot, Source,
};

pub use template::{
    apply_template, apply_template_report, apply_template_with, from_task_template, ExtractError,
    ExtractTemplate, FieldAttr, FieldKind, TemplateField,
};
pub use visibility::{classify_hidden, should_include, HiddenReason as ExtractHiddenReason};

/// 提取选项；默认值落实 D-22 的正文候选口径。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExtractOptions {
    /// 是否把 `display:none` 块计入正文候选。
    pub include_display_none: bool,
    /// 是否把 `aria-hidden=true` 块计入正文候选。
    pub include_aria_hidden: bool,
    /// 是否把 `visibility:hidden` 块计入正文候选（AI 可读）。
    pub include_visibility_hidden: bool,
    /// 是否按链接文本密度剔除样板文字。
    pub drop_boilerplate: bool,
    /// 提取耗时；测试中恒为 `None`，保证字节可复现。
    pub time_ms: Option<u64>,
}

impl Default for ExtractOptions {
    fn default() -> Self {
        ExtractOptions {
            include_display_none: false,
            include_aria_hidden: false,
            include_visibility_hidden: true,
            drop_boilerplate: true,
            time_ms: None,
        }
    }
}

impl ExtractOptions {
    /// 该隐藏原因是否进入正文候选；快照本身始终保留并标注。
    pub fn should_include(self, reason: HiddenReason) -> bool {
        should_include(&self, reason)
    }
}

/// 把 HTML 的规则提取结果组装成快照。
///
/// 三类隐藏元素一律在快照里留下痕迹：进入正文候选的放在 `blocks`，
/// 被默认口径剔除的放在 `extras`（`schema = "semantic.hidden"`），
/// 两处都带 `hidden: true` 与 `hidden_reason`（D-22）。
pub fn extract(
    dom: &Dom,
    styles: &StyleTree,
    base_url: &Url,
    task_id: TaskId,
    doc_id: DocId,
    opts: &ExtractOptions,
) -> SemanticSnapshot {
    build_snapshot(dom, styles, base_url, task_id, doc_id, opts, None, &mut Timeline::default(), 0, None, None)
}

/// 注入模型时的编排入口；`NoModel` 下委托 [`extract`] 且零请求、零时间线。
#[allow(clippy::too_many_arguments)]
pub fn extract_with_model(
    dom: &Dom,
    styles: &StyleTree,
    base_url: &Url,
    task_id: TaskId,
    doc_id: DocId,
    opts: &ExtractOptions,
    gate: &ModelGate,
    timeline: &mut Timeline,
    now_ns: u64,
) -> SemanticSnapshot {
    if !gate.is_enabled() {
        return extract(dom, styles, base_url, task_id, doc_id, opts);
    }
    let before = timeline.len();
    let snapshot = build_snapshot(
        dom, styles, base_url, task_id, doc_id, opts, Some(gate), timeline, now_ns, None, None,
    );
    if timeline.len() > before {
        // 调用方拿到的是快照；模型名由 model 字段在完整链路上注入（T05）。
        let _ = gate.model_name();
    }
    snapshot
}

/// 完整编排入口（T05 必修）：在 [`extract_with_model`] 的正文分类之外，
/// 再接上模板自由字段与目标完成判断两个调用点。
///
/// `NoModel` 下三个适配器都自行短路，所以这里仍是零请求、零时间线；
/// 有模型时每条请求都经 [`ModelGate::complete`] 写 `ModelCall` 时间线。
#[allow(clippy::too_many_arguments)]
pub fn extract_with_context(
    dom: &Dom,
    styles: &StyleTree,
    base_url: &Url,
    task_id: TaskId,
    doc_id: DocId,
    opts: &ExtractOptions,
    gate: &ModelGate,
    timeline: &mut Timeline,
    now_ns: u64,
    template: Option<&ExtractTemplate>,
    goal: Option<&str>,
) -> SemanticSnapshot {
    if !gate.is_enabled() {
        return extract(dom, styles, base_url, task_id, doc_id, opts);
    }
    build_snapshot(
        dom, styles, base_url, task_id, doc_id, opts, Some(gate), timeline, now_ns, template, goal,
    )
}

#[allow(clippy::too_many_arguments)]
fn build_snapshot(
    dom: &Dom,
    styles: &StyleTree,
    base_url: &Url,
    task_id: TaskId,
    doc_id: DocId,
    opts: &ExtractOptions,
    gate: Option<&ModelGate>,
    timeline: &mut Timeline,
    now_ns: u64,
    template: Option<&ExtractTemplate>,
    goal: Option<&str>,
) -> SemanticSnapshot {
    let root = dom.document();
    let (title, title_locator, title_hidden, title_hidden_reason) =
        title_landmarks::extract_title(dom, styles, base_url, task_id, doc_id);
    let landmarks = title_landmarks::extract_landmarks(dom, styles, task_id, doc_id);
    let headings = title_landmarks::extract_headings(dom, styles, task_id, doc_id);
    let (mut blocks, excluded_hidden) =
        blocks::extract_blocks(dom, styles, task_id, doc_id, opts);
    let mut extras: Vec<ExtraRecord> = Vec::new();
    let model_name = if let Some(gate) = gate {
        // 调用点一：正文候选分类（D-24 三处之一）。
        model_adapters::classify_blocks(gate, timeline, now_ns, &mut blocks);
        let summary = blocks
            .iter()
            .take(8)
            .map(|block| block.text.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        // 调用点二：模板里只有自然语言描述、没有选择器的字段。
        if let Some(tpl) = template {
            if let Some(Value::Object(entries)) =
                model_adapters::extract_free_fields(gate, timeline, now_ns, &summary, &tpl.fields)
            {
                let node = crate::locate(dom, doc_id, root);
                for (name, value) in entries {
                    let mut fields = Value::object();
                    fields.insert(name.clone(), value.clone());
                    extras.push(ExtraRecord {
                        schema: tpl.schema.clone(),
                        fields,
                        source: Source {
                            task_id,
                            snapshot_id: None,
                            url: base_url.to_string(),
                            node: node.clone(),
                            extractor: gate.model_name().to_string(),
                            extractor_version: "1.0.0".to_string(),
                        },
                        node: node.clone(),
                        hidden: false,
                        hidden_reason: None,
                    });
                }
            }
        }
        // 调用点三：目标完成判断；规则无法判定时才送模型。
        if let Some(goal_text) = goal {
            if let Some(reached) =
                model_adapters::assess_goal(gate, timeline, now_ns, goal_text, &summary)
            {
                let mut fields = Value::object();
                fields.insert("已达成", Value::Bool(reached));
                let node = crate::locate(dom, doc_id, root);
                extras.push(ExtraRecord {
                    schema: "semantic.goal".to_string(),
                    fields,
                    source: Source {
                        task_id,
                        snapshot_id: None,
                        url: base_url.to_string(),
                        node: node.clone(),
                        extractor: gate.model_name().to_string(),
                        extractor_version: "1.0.0".to_string(),
                    },
                    node,
                    hidden: false,
                    hidden_reason: None,
                });
            }
        }
        if gate.calls() > 0 { Some(gate.model_name().to_string()) } else { None }
    } else {
        None
    };

    let links = links_forms::extract_links(dom, styles, base_url, task_id, doc_id);
    let forms = links_forms::extract_forms(dom, styles, base_url, task_id, doc_id);
    let (tables, table_spans) = tables::extract_tables(dom, styles, task_id, doc_id);
    let images = links_forms::extract_images(dom, styles, base_url, task_id, doc_id);

    for (block, reason) in excluded_hidden {
        let mut fields = Value::object();
        fields.insert("kind", Value::String(block.kind.as_str().to_string()));
        fields.insert("text", Value::String(block.text.clone()));
        fields.insert("hidden_reason", Value::String(reason.as_str().to_string()));
        extras.push(ExtraRecord {
            schema: "semantic.hidden".to_string(),
            fields,
            source: Source {
                task_id,
                snapshot_id: None,
                url: base_url.to_string(),
                node: block.node.clone(),
                extractor: "rule".to_string(),
                extractor_version: "1.0.0".to_string(),
            },
            node: block.node,
            hidden: true,
            hidden_reason: Some(reason),
        });
    }
    if !table_spans.is_empty() {
        let mut fields = Value::object();
        fields.insert("spans", Value::Array(table_spans));
        let node = crate::locate(dom, doc_id, root);
        extras.push(ExtraRecord {
            schema: "semantic.table_spans".to_string(),
            fields,
            source: Source {
                task_id,
                snapshot_id: None,
                url: base_url.to_string(),
                node: node.clone(),
                extractor: "rule".to_string(),
                extractor_version: "1.0.0".to_string(),
            },
            node,
            hidden: false,
            hidden_reason: None,
        });
    }

    SemanticSnapshot {
        format_version: 1,
        doc: crate::DocRef { task_id, doc_id, revision: u32::try_from(dom.revision()).unwrap_or(u32::MAX) },
        url: base_url.to_string(),
        title,
        title_locator,
        title_hidden,
        title_hidden_reason,
        landmarks,
        headings,
        blocks,
        links,
        forms,
        tables,
        images,
        extras,
        provenance: crate::Provenance {
            extractor: "rule".to_string(),
            extractor_version: "1.0.0".to_string(),
            model: model_name,
            time_ms: opts.time_ms,
        },
    }
}

/// 递归收集节点及其后代的文本（按文档顺序）。
pub(crate) fn node_text(dom: &Dom, node: NodeId) -> String {
    let mut out = String::new();
    for id in dom.descendants(node) {
        if let Some(text) = dom.text(id) {
            out.push_str(text);
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// 由节点生成定位（非元素节点定位到最近元素祖先）。
pub(crate) fn locator(dom: &Dom, doc_id: DocId, node: NodeId) -> NodeLocator {
    crate::locate(dom, doc_id, node)
}

