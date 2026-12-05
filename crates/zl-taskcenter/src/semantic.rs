//! 任务中心语义面板视图模型（G15 / U-06）。
//!
//! `SemanticPanelState` 与 `TaskCenterView` 的形状一字不改：面板数据由
//! `TaskCenterApp` 私有持有，经 `render_html_with_snapshots()` 单独渲染。

use zl_semantic::{SemanticSnapshot, Source};
use zl_task::{DocId, TaskId};

/// 可展开的来源视图。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceView {
    /// 产生记录的任务。
    pub task: String,
    /// 快照编号。
    pub snapshot: String,
    /// 来源地址。
    pub url: String,
    /// 来源 DOM 节点路径。
    pub node: String,
    /// 提取器名称。
    pub extractor: String,
}

impl SourceView {
    /// 由快照来源构造。
    pub fn from_source(source: &Source) -> SourceView {
        SourceView {
            task: format!("任务 {}", source.task_id.0),
            snapshot: source.snapshot_id.clone().unwrap_or_else(|| "未编号快照".to_string()),
            url: source.url.clone(),
            node: locator_text(&source.node),
            extractor: format!("{} {}", source.extractor, source.extractor_version),
        }
    }
}

/// 面板中一行数据。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PanelRow {
    /// 一行摘要。
    pub summary: String,
    /// 可展开的来源；规则分组都有。
    pub source: Option<SourceView>,
}

/// 面板分组；即使没有数据也保留一行（九分组恒显示）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PanelGroup {
    /// 中文分组名。
    pub name: String,
    /// 分组内的行。
    pub rows: Vec<PanelRow>,
}

/// 一份快照在面板上的投影。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemanticPanelSnapshot {
    /// 任务编号。
    pub task: TaskId,
    /// 文档编号。
    pub doc: DocId,
    /// 页面地址。
    pub url: String,
    /// 九个分组。
    pub groups: Vec<PanelGroup>,
}

impl SemanticPanelSnapshot {
    /// 从语义快照投影出九个分组，顺序固定。
    pub fn from_snapshot(snapshot: &SemanticSnapshot) -> SemanticPanelSnapshot {
        let mut groups = Vec::with_capacity(9);
        groups.push(PanelGroup {
            name: "标题".to_string(),
            rows: snapshot.title.as_ref().map_or_else(Vec::new, |title| {
                vec![PanelRow {
                    summary: title.clone(),
                    source: snapshot.title_locator.as_ref().map(|node| SourceView {
                        task: format!("任务 {}", snapshot.doc.task_id.0),
                        snapshot: format!("snap-{}-r{}", snapshot.doc.task_id.0, snapshot.doc.revision),
                        url: snapshot.url.clone(),
                        node: locator_text(node),
                        extractor: format!("{} {}", snapshot.provenance.extractor, snapshot.provenance.extractor_version),
                    }),
                }]
            }),
        });
        groups.push(group("地标", snapshot.landmarks.iter().map(|item| {
            row(
                format!("{}：{}", item.kind, item.label.clone().unwrap_or_else(|| "无标签".to_string())),
                &item.node,
                snapshot,
            )
        })));
        groups.push(group("大纲", snapshot.headings.iter().map(|item| {
            row(format!("H{} {}", item.level, item.text), &item.node, snapshot)
        })));
        groups.push(group("正文", snapshot.blocks.iter().map(|item| {
            row(format!("{}：{}", item.kind.as_str(), item.text), &item.node, snapshot)
        })));
        groups.push(group("链接", snapshot.links.iter().map(|item| {
            row(format!("{} → {}", item.text, item.href), &item.node, snapshot)
        })));
        groups.push(group("表单", snapshot.forms.iter().map(|item| {
            row(format!("{} {}（{} 个字段）", item.method, item.action, item.fields.len()), &item.node, snapshot)
        })));
        groups.push(group("表格", snapshot.tables.iter().map(|item| {
            row(format!("{} 列 × {} 行", item.headers.len(), item.rows.len()), &item.node, snapshot)
        })));
        groups.push(group("图片", snapshot.images.iter().map(|item| {
            row(format!("{}：{}", item.alt, item.src), &item.node, snapshot)
        })));
        groups.push(PanelGroup {
            name: "附加记录".to_string(),
            rows: snapshot
                .extras
                .iter()
                .map(|extra| PanelRow {
                    summary: format!("{}：{}", extra.schema, zl_json::to_string(&extra.fields)),
                    source: Some(SourceView::from_source(&extra.source)),
                })
                .collect(),
        });

        SemanticPanelSnapshot {
            task: snapshot.doc.task_id,
            doc: snapshot.doc.doc_id,
            url: snapshot.url.clone(),
            groups,
        }
    }
}

fn group<'a>(
    name: &str,
    rows: impl Iterator<Item = PanelRow> + 'a,
) -> PanelGroup {
    PanelGroup { name: name.to_string(), rows: rows.collect() }
}

fn row(summary: String, node: &zl_semantic::NodeLocator, snapshot: &SemanticSnapshot) -> PanelRow {
    PanelRow {
        summary,
        source: Some(SourceView {
            task: format!("任务 {}", snapshot.doc.task_id.0),
            snapshot: format!("snap-{}-r{}", snapshot.doc.task_id.0, snapshot.doc.revision),
            url: snapshot.url.clone(),
            node: locator_text(node),
            extractor: format!("{} {}", snapshot.provenance.extractor, snapshot.provenance.extractor_version),
        }),
    }
}

fn locator_text(node: &zl_semantic::NodeLocator) -> String {
    let path = node
        .path
        .iter()
        .map(|step| format!("{}[{}]", step.tag, step.index))
        .collect::<Vec<_>>()
        .join(">");
    if path.is_empty() {
        format!("节点 {}（版本 {}）", node.node, node.revision)
    } else {
        format!("{path}（节点 {}，版本 {}）", node.node, node.revision)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zl_json::Value;

    #[test]
    fn 九分组恒齐全即使数据为空() {
        let mut fields = Value::object();
        fields.insert("标题", Value::String("测试".to_string()));
        let mut extra = zl_semantic::ExtraRecord {
            schema: "semantic.table_spans".to_string(),
            fields,
            source: Source {
                task_id: TaskId(1),
                snapshot_id: None,
                url: "https://example.test".to_string(),
                node: zl_semantic::NodeLocator {
                    doc: DocId(1),
                    node: 3,
                    revision: 1,
                    path: Vec::new(),
                },
                extractor: "rule".to_string(),
                extractor_version: "1.0.0".to_string(),
            },
            node: zl_semantic::NodeLocator {
                doc: DocId(1),
                node: 3,
                revision: 1,
                path: Vec::new(),
            },
            hidden: false,
            hidden_reason: None,
        };
        let step = zl_semantic::PathStep { tag: "html".to_string(), index: 0 };
        extra.node.path.push(step.clone());
        extra.source.node.path.push(step);
        let snapshot = SemanticSnapshot {
            format_version: 1,
            doc: zl_semantic::DocRef { task_id: TaskId(1), doc_id: DocId(1), revision: 1 },
            url: "https://example.test".to_string(),
            title: Some("测试页".to_string()),
            title_locator: None,
            title_hidden: false,
            title_hidden_reason: None,
            landmarks: Vec::new(),
            headings: Vec::new(),
            blocks: Vec::new(),
            links: Vec::new(),
            forms: Vec::new(),
            tables: Vec::new(),
            images: Vec::new(),
            extras: vec![extra],
            provenance: zl_semantic::Provenance {
                extractor: "rule".to_string(),
                extractor_version: "1.0.0".to_string(),
                model: None,
                time_ms: None,
            },
        };
        let panel = SemanticPanelSnapshot::from_snapshot(&snapshot);
        assert_eq!(panel.groups.len(), 9);
        assert_eq!(panel.groups[0].rows.len(), 1);
        assert!(panel.groups[8].rows[0].summary.contains("semantic.table_spans"));
        assert!(panel.groups[8].rows[0].source.as_ref().is_some_and(|s| s.node.contains("html[0]")));
    }
}
