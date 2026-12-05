//! 语义快照 v1 的数据模型与确定性 JSON 写出。
//!
//! 字段真相来源是本 crate 的 `SCHEMA.md`：`tests/snapshot_schema.rs` 会读取
//! 其中的表格，逐项比对本文件的 `to_json()` 键序，防止文档与实现漂移。
//! 本模块只构造数据，不读时钟、不访问文件；`provenance.time_ms` 由调用方注入。

use zl_json::Value;
use zl_task::{DocId, TaskId};

use crate::locator::NodeLocator;

/// 条目被隐藏的原因（D-22）。
///
/// 三种隐藏元素一律先进入快照并标注，是否从正文候选中剔除由后续批次的
/// `ExtractOptions` 决定。本批只提供类型与 JSON 口径，不做分类规则。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HiddenReason {
    /// `display: none`。
    DisplayNone,
    /// `visibility: hidden`。
    VisibilityHidden,
    /// `aria-hidden="true"`。
    AriaHidden,
}

impl HiddenReason {
    /// 写进快照的稳定字符串；与 `SCHEMA.md` 的取值一致。
    pub fn as_str(self) -> &'static str {
        match self {
            HiddenReason::DisplayNone => "display_none",
            HiddenReason::VisibilityHidden => "visibility_hidden",
            HiddenReason::AriaHidden => "aria_hidden",
        }
    }
}

/// 条目可见性的便捷视图；快照本身仍用 `hidden` / `hidden_reason` 两个字段表达。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Visibility {
    /// 可见。
    Visible,
    /// 隐藏，并带最早命中的原因。
    Hidden(HiddenReason),
}

impl Visibility {
    /// 由快照的两个字段还原；`hidden=true` 但原因缺失时按 `DisplayNone` 兜底。
    pub fn from_flags(hidden: bool, reason: Option<HiddenReason>) -> Self {
        if hidden {
            Self::Hidden(reason.unwrap_or(HiddenReason::DisplayNone))
        } else {
            Self::Visible
        }
    }

    /// 隐藏原因；可见条目返回 `None`。
    pub fn reason(self) -> Option<HiddenReason> {
        match self {
            Visibility::Visible => None,
            Visibility::Hidden(reason) => Some(reason),
        }
    }
}

/// 快照文档引用。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocRef {
    /// 任务标识。
    pub task_id: TaskId,
    /// 文档标识。
    pub doc_id: DocId,
    /// 与 `Dom::revision()` 同口径。
    pub revision: u32,
}

impl DocRef {
    fn to_json(&self) -> Value {
        let mut root = Value::object();
        root.insert("task_id", Value::Int(self.task_id.0 as i64));
        root.insert("doc_id", Value::Int(i64::from(self.doc_id.0)));
        root.insert("revision", Value::Int(i64::from(self.revision)));
        root
    }
}

/// 提取来源记录，供知识库与语义面板回溯。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    /// 产生该记录的任务。
    pub task_id: TaskId,
    /// 快照标识，规则形如 `snap-<任务号>-r<版本>-s<步号>`。
    pub snapshot_id: Option<String>,
    /// 来源地址。
    pub url: String,
    /// 来源 DOM 节点定位。
    pub node: NodeLocator,
    /// 提取器名称；规则提取恒为 `rule`。
    pub extractor: String,
    /// 提取器版本。
    pub extractor_version: String,
}

impl Source {
    /// 固定键序：`task_id, snapshot_id, url, node, extractor, extractor_version`。
    pub fn to_json(&self) -> Value {
        let mut root = Value::object();
        root.insert("task_id", Value::Int(self.task_id.0 as i64));
        root.insert("snapshot_id", opt_string(&self.snapshot_id));
        root.insert("url", Value::String(self.url.clone()));
        root.insert("node", self.node.to_json());
        root.insert("extractor", Value::String(self.extractor.clone()));
        root.insert("extractor_version", Value::String(self.extractor_version.clone()));
        root
    }
}

/// 快照的产出溯源。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Provenance {
    /// 提取器名称；规则提取恒为 `rule`。
    pub extractor: String,
    /// 提取器版本。
    pub extractor_version: String,
    /// 模型名称；本轮不接大模型，恒为 `None`。
    pub model: Option<String>,
    /// 提取耗时；测试中恒为 `None`，保证逐字节可复现。
    pub time_ms: Option<u64>,
}

impl Provenance {
    fn to_json(&self) -> Value {
        let mut root = Value::object();
        root.insert("extractor", Value::String(self.extractor.clone()));
        root.insert("extractor_version", Value::String(self.extractor_version.clone()));
        root.insert("model", opt_string(&self.model));
        root.insert("time_ms", opt_u64(&self.time_ms));
        root
    }
}

/// 页面地标条目。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Landmark {
    /// 地标类别，如 `navigation`、`main`。
    pub kind: String,
    /// 可读标签。
    pub label: Option<String>,
    /// 来源节点。
    pub node: NodeLocator,
    /// 是否隐藏。
    pub hidden: bool,
    /// 隐藏原因。
    pub hidden_reason: Option<HiddenReason>,
}

impl Landmark {
    fn to_json(&self) -> Value {
        let mut root = Value::object();
        root.insert("kind", Value::String(self.kind.clone()));
        root.insert("label", opt_string(&self.label));
        root.insert("node", self.node.to_json());
        insert_hidden(&mut root, self.hidden, self.hidden_reason);
        root
    }
}

/// 标题大纲条目。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heading {
    /// 标题层级，取值 1..=6。
    pub level: u8,
    /// 标题文本。
    pub text: String,
    /// 来源节点。
    pub node: NodeLocator,
    /// 是否隐藏。
    pub hidden: bool,
    /// 隐藏原因。
    pub hidden_reason: Option<HiddenReason>,
}

impl Heading {
    fn to_json(&self) -> Value {
        let mut root = Value::object();
        root.insert("level", Value::Int(i64::from(self.level)));
        root.insert("text", Value::String(self.text.clone()));
        root.insert("node", self.node.to_json());
        insert_hidden(&mut root, self.hidden, self.hidden_reason);
        root
    }
}

/// 正文块类别。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockKind {
    /// 段落。
    Paragraph,
    /// 列表项。
    ListItem,
    /// 引用。
    Quote,
    /// 预格式化文本。
    Pre,
    /// 表格单元格。
    Cell,
    /// 定义列表项。
    Definition,
    /// 内容分区。
    Section,
}

impl BlockKind {
    /// 写进快照的稳定字符串。
    pub fn as_str(self) -> &'static str {
        match self {
            BlockKind::Paragraph => "paragraph",
            BlockKind::ListItem => "list_item",
            BlockKind::Quote => "quote",
            BlockKind::Pre => "pre",
            BlockKind::Cell => "cell",
            BlockKind::Definition => "definition",
            BlockKind::Section => "section",
        }
    }
}

/// 正文块条目。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    /// 块类别。
    pub kind: BlockKind,
    /// 块文本。
    pub text: String,
    /// 可选层级，如列表或分区深度。
    pub level: Option<u8>,
    /// 来源节点。
    pub node: NodeLocator,
    /// 是否隐藏。
    pub hidden: bool,
    /// 隐藏原因。
    pub hidden_reason: Option<HiddenReason>,
}

impl Block {
    fn to_json(&self) -> Value {
        let mut root = Value::object();
        root.insert("kind", Value::String(self.kind.as_str().to_string()));
        root.insert("text", Value::String(self.text.clone()));
        root.insert("level", self.level.map_or(Value::Null, |v| Value::Int(i64::from(v))));
        root.insert("node", self.node.to_json());
        insert_hidden(&mut root, self.hidden, self.hidden_reason);
        root
    }
}

/// 链接条目。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    /// 链接文本。
    pub text: String,
    /// 绝对化后的地址。
    pub href: String,
    /// 是否与基准地址同源。
    pub same_origin: bool,
    /// `rel` 属性原文。
    pub rel: String,
    /// 是否带 `download`。
    pub download: bool,
    /// 来源节点。
    pub node: NodeLocator,
    /// 是否隐藏。
    pub hidden: bool,
    /// 隐藏原因。
    pub hidden_reason: Option<HiddenReason>,
}

impl Link {
    fn to_json(&self) -> Value {
        let mut root = Value::object();
        root.insert("text", Value::String(self.text.clone()));
        root.insert("href", Value::String(self.href.clone()));
        root.insert("same_origin", Value::Bool(self.same_origin));
        root.insert("rel", Value::String(self.rel.clone()));
        root.insert("download", Value::Bool(self.download));
        root.insert("node", self.node.to_json());
        insert_hidden(&mut root, self.hidden, self.hidden_reason);
        root
    }
}

/// 表单字段条目。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    /// 字段名。
    pub name: String,
    /// 控件类型。
    pub field_type: String,
    /// 是否必填。
    pub required: bool,
    /// 占位提示。
    pub placeholder: Option<String>,
    /// 自动填充提示。
    pub autocomplete: Option<String>,
    /// 关联标签文本。
    pub label: Option<String>,
    /// 选项的值与文本。
    pub options: Vec<(String, String)>,
    /// 来源节点。
    pub node: NodeLocator,
    /// 是否隐藏。
    pub hidden: bool,
    /// 隐藏原因。
    pub hidden_reason: Option<HiddenReason>,
}

impl Field {
    fn to_json(&self) -> Value {
        let mut root = Value::object();
        root.insert("name", Value::String(self.name.clone()));
        root.insert("field_type", Value::String(self.field_type.clone()));
        root.insert("required", Value::Bool(self.required));
        root.insert("placeholder", opt_string(&self.placeholder));
        root.insert("autocomplete", opt_string(&self.autocomplete));
        root.insert("label", opt_string(&self.label));
        root.insert(
            "options",
            Value::Array(
                self.options
                    .iter()
                    .map(|(value, text)| {
                        let mut option = Value::object();
                        option.insert("value", Value::String(value.clone()));
                        option.insert("text", Value::String(text.clone()));
                        option
                    })
                    .collect(),
            ),
        );
        root.insert("node", self.node.to_json());
        insert_hidden(&mut root, self.hidden, self.hidden_reason);
        root
    }
}

/// 表单条目。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Form {
    /// 提交地址。
    pub action: String,
    /// 提交方法。
    pub method: String,
    /// 字段列表。
    pub fields: Vec<Field>,
    /// 来源节点。
    pub node: NodeLocator,
    /// 是否隐藏。
    pub hidden: bool,
    /// 隐藏原因。
    pub hidden_reason: Option<HiddenReason>,
}

impl Form {
    fn to_json(&self) -> Value {
        let mut root = Value::object();
        root.insert("action", Value::String(self.action.clone()));
        root.insert("method", Value::String(self.method.clone()));
        root.insert("fields", Value::Array(self.fields.iter().map(Field::to_json).collect()));
        root.insert("node", self.node.to_json());
        insert_hidden(&mut root, self.hidden, self.hidden_reason);
        root
    }
}

/// 表格条目；合并单元格只记录原文，不展开。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    /// 表头文本。
    pub headers: Vec<String>,
    /// 数据行，每行按单元格文本排列。
    pub rows: Vec<Vec<String>>,
    /// 来源节点。
    pub node: NodeLocator,
    /// 是否隐藏。
    pub hidden: bool,
    /// 隐藏原因。
    pub hidden_reason: Option<HiddenReason>,
}

impl Table {
    fn to_json(&self) -> Value {
        let mut root = Value::object();
        root.insert(
            "headers",
            Value::Array(self.headers.iter().map(|v| Value::String(v.clone())).collect()),
        );
        root.insert(
            "rows",
            Value::Array(
                self.rows
                    .iter()
                    .map(|row| Value::Array(row.iter().map(|v| Value::String(v.clone())).collect()))
                    .collect(),
            ),
        );
        root.insert("node", self.node.to_json());
        insert_hidden(&mut root, self.hidden, self.hidden_reason);
        root
    }
}

/// 图片条目。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    /// 替代文本。
    pub alt: String,
    /// 图片地址。
    pub src: String,
    /// 宽度属性原文。
    pub width: Option<String>,
    /// 高度属性原文。
    pub height: Option<String>,
    /// 加载策略原文。
    pub loading: Option<String>,
    /// 是否需要绘制后才能判断内容。
    pub needs_paint: bool,
    /// 来源节点。
    pub node: NodeLocator,
    /// 是否隐藏。
    pub hidden: bool,
    /// 隐藏原因。
    pub hidden_reason: Option<HiddenReason>,
}

impl Image {
    fn to_json(&self) -> Value {
        let mut root = Value::object();
        root.insert("alt", Value::String(self.alt.clone()));
        root.insert("src", Value::String(self.src.clone()));
        root.insert("width", opt_string(&self.width));
        root.insert("height", opt_string(&self.height));
        root.insert("loading", opt_string(&self.loading));
        root.insert("needs_paint", Value::Bool(self.needs_paint));
        root.insert("node", self.node.to_json());
        insert_hidden(&mut root, self.hidden, self.hidden_reason);
        root
    }
}

/// 自定义模板或模型产出的附加记录。
#[derive(Debug, Clone, PartialEq)]
pub struct ExtraRecord {
    /// 记录所属 schema。
    pub schema: String,
    /// 记录字段，保持插入序。
    pub fields: Value,
    /// 记录来源。
    pub source: Source,
    /// 来源节点。
    pub node: NodeLocator,
    /// 是否隐藏。
    pub hidden: bool,
    /// 隐藏原因。
    pub hidden_reason: Option<HiddenReason>,
}

impl ExtraRecord {
    fn to_json(&self) -> Value {
        let mut root = Value::object();
        root.insert("schema", Value::String(self.schema.clone()));
        root.insert("fields", self.fields.clone());
        root.insert("source", self.source.to_json());
        root.insert("node", self.node.to_json());
        insert_hidden(&mut root, self.hidden, self.hidden_reason);
        root
    }
}

/// 语义快照 v1：九个数据分组加文档头与溯源。
#[derive(Debug, Clone, PartialEq)]
pub struct SemanticSnapshot {
    /// 快照格式版本，v1 恒为 1。
    pub format_version: u16,
    /// 文档引用。
    pub doc: DocRef,
    /// 页面地址。
    pub url: String,
    /// 页面标题。
    pub title: Option<String>,
    /// 标题对应的 DOM 定位（D-27）。
    pub title_locator: Option<NodeLocator>,
    /// 标题是否隐藏（D-27 的隐藏标注）。
    pub title_hidden: bool,
    /// 标题隐藏原因。
    pub title_hidden_reason: Option<HiddenReason>,
    /// 地标分组。
    pub landmarks: Vec<Landmark>,
    /// 标题大纲分组。
    pub headings: Vec<Heading>,
    /// 正文块分组。
    pub blocks: Vec<Block>,
    /// 链接分组。
    pub links: Vec<Link>,
    /// 表单分组。
    pub forms: Vec<Form>,
    /// 表格分组。
    pub tables: Vec<Table>,
    /// 图片分组。
    pub images: Vec<Image>,
    /// 附加记录分组。
    pub extras: Vec<ExtraRecord>,
    /// 提取溯源。
    pub provenance: Provenance,
}

impl SemanticSnapshot {
    /// 以固定键序写出 JSON；同一快照两次调用字节完全相同。
    pub fn to_json(&self) -> Value {
        let mut root = Value::object();
        root.insert("format_version", Value::Int(i64::from(self.format_version)));
        root.insert("doc", self.doc.to_json());
        root.insert("url", Value::String(self.url.clone()));
        root.insert("title", opt_string(&self.title));
        root.insert("title_locator", self.title_locator.as_ref().map_or(Value::Null, NodeLocator::to_json));
        root.insert("title_hidden", Value::Bool(self.title_hidden));
        root.insert(
            "title_hidden_reason",
            self.title_hidden_reason.map_or(Value::Null, |reason| Value::String(reason.as_str().to_string())),
        );
        root.insert("landmarks", Value::Array(self.landmarks.iter().map(Landmark::to_json).collect()));
        root.insert("headings", Value::Array(self.headings.iter().map(Heading::to_json).collect()));
        root.insert("blocks", Value::Array(self.blocks.iter().map(Block::to_json).collect()));
        root.insert("links", Value::Array(self.links.iter().map(Link::to_json).collect()));
        root.insert("forms", Value::Array(self.forms.iter().map(Form::to_json).collect()));
        root.insert("tables", Value::Array(self.tables.iter().map(Table::to_json).collect()));
        root.insert("images", Value::Array(self.images.iter().map(Image::to_json).collect()));
        root.insert("extras", Value::Array(self.extras.iter().map(ExtraRecord::to_json).collect()));
        root.insert("provenance", self.provenance.to_json());
        root
    }
}

fn opt_string(value: &Option<String>) -> Value {
    value.as_ref().map_or(Value::Null, |text| Value::String(text.clone()))
}

fn opt_u64(value: &Option<u64>) -> Value {
    value.map_or(Value::Null, |number| Value::Int(number as i64))
}

fn insert_hidden(root: &mut Value, hidden: bool, reason: Option<HiddenReason>) {
    root.insert("hidden", Value::Bool(hidden));
    root.insert("hidden_reason", reason.map_or(Value::Null, |value| Value::String(value.as_str().to_string())));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 隐藏原因的字符串稳定且与文档同名() {
        assert_eq!(HiddenReason::DisplayNone.as_str(), "display_none");
        assert_eq!(HiddenReason::VisibilityHidden.as_str(), "visibility_hidden");
        assert_eq!(HiddenReason::AriaHidden.as_str(), "aria_hidden");
    }

    #[test]
    fn 可见性便捷视图按标志还原() {
        assert_eq!(Visibility::from_flags(false, None), Visibility::Visible);
        assert_eq!(
            Visibility::from_flags(true, Some(HiddenReason::AriaHidden)),
            Visibility::Hidden(HiddenReason::AriaHidden)
        );
        assert_eq!(Visibility::from_flags(true, None).reason(), Some(HiddenReason::DisplayNone));
    }
}
