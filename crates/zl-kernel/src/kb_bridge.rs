//! 语义快照 → 带来源的记录 → 知识库（G15 / K-A1 / K-A2 / D-20）。
//!
//! 数据根只经 `zl_platform::data_dir()` 解析，内核配置里的 `data_root` 仅作
//! 显式覆盖（测试隔离用）。知识库本体不读环境变量。

use std::fs::{create_dir_all, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use zl_json::Value;
use zl_kb::{export_dir, valid_name, FieldKind, FieldSpec, KnowledgeBase, Query, Record, RecordId, RecordInput, Schema};
use zl_principal::PrincipalId;
use zl_semantic::{
    apply_template_with, DocRef, ExtraRecord, ExtractTemplate, NodeLocator, SemanticSnapshot, Source,
};
use zl_task::{DocId, TaskId};

use crate::kernel::{Kernel, KernelError};

/// 知识库桥接器的访问形态（P0-1：读写授权按操作拆分，互不越权）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KbAccess {
    /// 只读：`Capability::KbRead`（kb.query / kb.export）。
    Read,
    /// 只写：`Capability::KbWrite`（kb.insert / kb.update / kb.delete）。
    Write,
}

impl KbAccess {
    /// 映射为 `Kernel::kb_authorize` 的 `write` 参数。
    fn is_write(self) -> bool {
        matches!(self, KbAccess::Write)
    }

    /// 中文标签，供越权拒绝文案使用。
    fn label(self) -> &'static str {
        match self {
            KbAccess::Read => "读取知识库",
            KbAccess::Write => "写入知识库",
        }
    }
}

/// 快照到知识库的桥接器。
pub struct KbBridge<'a> {
    kernel: &'a mut Kernel,
    who: PrincipalId,
    namespace: String,
    data_root: PathBuf,
    /// 本桥接器构造时校验过的访问形态（不隐式放宽）。
    access: KbAccess,
}

impl<'a> KbBridge<'a> {
    /// 构造桥接器：校验命名空间、按访问形态校验能力、解析数据根。
    ///
    /// 读方法（query/export）用 [`KbAccess::Read`]，写方法（insert/update/
    /// delete）用 [`KbAccess::Write`]；只写令牌不再被强加读取能力（P0-1）。
    pub fn new_with_access(
        kernel: &'a mut Kernel,
        who: PrincipalId,
        namespace: &str,
        access: KbAccess,
    ) -> Result<KbBridge<'a>, KernelError> {
        if !valid_name(namespace) {
            return Err(KernelError::Io(format!(
                "命名空间「{namespace}」含有不允许的字符；只接受字母、数字、下划线、连字符与汉字"
            )));
        }
        kernel.kb_authorize(who, access.is_write())?;
        let data_root = resolve_data_root(kernel)?;
        Ok(KbBridge { kernel, who, namespace: namespace.to_string(), data_root, access })
    }

    /// 旧签名保留：等价于 `KbAccess::Read`，M7 桥接路径语义不变。
    pub fn new(
        kernel: &'a mut Kernel,
        who: PrincipalId,
        namespace: &str,
    ) -> Result<KbBridge<'a>, KernelError> {
        Self::new_with_access(kernel, who, namespace, KbAccess::Read)
    }

    /// 要求当前桥接器具备 `required` 形态；不满足则拒绝，绝不隐式放宽。
    fn require_access(&self, required: KbAccess) -> Result<(), KernelError> {
        if self.access == required {
            Ok(())
        } else {
            Err(KernelError::Permission(format!(
                "当前知识库桥接仅具备「{}」授权，不能执行「{}」操作",
                self.access.label(),
                required.label()
            )))
        }
    }

    /// 当前命名空间名。
    pub fn namespace(&self) -> &str {
        &self.namespace
    }

    /// 把某任务某文档的最新快照写进知识库，返回写入条数。
    pub fn bridge(
        &mut self,
        id: TaskId,
        doc: DocId,
        template: Option<&ExtractTemplate>,
    ) -> Result<usize, KernelError> {
        self.kernel.kb_authorize(self.who, true)?;
        let snapshot = self
            .kernel
            .semantic_snapshot(id, doc)
            .ok_or(KernelError::NotFound(id))?
            .clone();
        // 快照编号是快照级元数据：由执行器步内生成并登记，所有消费者都能取到（K-A2）。
        let snapshot_id = self.kernel.semantic_snapshot_id(id, doc).map(str::to_string);
        let mut inputs: Vec<RecordInput> = Vec::new();

        if let Some(tpl) = template {
            // 给出模板时按该 schema 定向入账（US7：按 schema 追加同一实体表），
            // 不走九分组全量摊平。模板字段仍走带上下文的包装入口，Source 不落兜底空值（T05 必修）。
            let (dom, styles, url, layout) = {
                let document = self.kernel.document(id, doc).ok_or(KernelError::NotFound(id))?;
                (
                    document.styled().dom().clone(),
                    document.styled().styles().clone(),
                    document.url.clone(),
                    document.layout().map(|tree| (**tree).clone()),
                )
            };
            let doc_ref = DocRef {
                task_id: snapshot.doc.task_id,
                doc_id: snapshot.doc.doc_id,
                revision: snapshot.doc.revision,
            };
            // `ExtractError` 当前只有 `NeedsLayout` 一个变体：它是升级信号（D-23）。
            // 步末降级后布局已丢弃，此时改用步内已写入快照 extras 的同 schema 记录，
            // 既保留真实来源，又不把升级信号误判为 I/O 错误。
            let records = match apply_template_with(&dom, &styles, layout.as_ref(), tpl, &doc_ref, &url) {
                Ok(records) => records,
                Err(zl_semantic::ExtractError::NeedsLayout { .. }) => snapshot
                    .extras
                    .iter()
                    .filter(|extra| extra.schema == tpl.schema)
                    .cloned()
                    .collect(),
            };
            inputs.extend(records.iter().map(|record| record_input_of(record, snapshot_id.as_deref())));
        } else {
            inputs = snapshot_records(&snapshot, snapshot_id.as_deref());
        }

        // 统一兜底：无论记录来自九分组、模板 extras 还是模型输出 extras，
        // 入 KB 前都必须带真实快照编号（K-A2）。无映射（脱离执行器直接入 KB）时
        // 保持 None，绝不伪造编号（D-29）。就近回填 + 此兜底双保险，零漏 None。
        for input in &mut inputs {
            if input.source.snapshot_id.is_none() {
                input.source.snapshot_id = snapshot_id.as_deref().map(str::to_string);
            }
        }

        let mut kb = KnowledgeBase::open(&self.data_root, self.who, &self.namespace)
            .map_err(|error| KernelError::Io(error.to_string()))?;
        let mut count = 0usize;
        for input in inputs {
            let schema = schema_for(&input.schema);
            kb.insert(&schema, input).map_err(map_kb_error)?;
            count += 1;
        }
        Ok(count)
    }

    /// 把当前命名空间导出到 `<数据根>/exports/T-<任务号>/`，返回文件路径。
    pub fn export(&self, id: TaskId) -> Result<PathBuf, KernelError> {
        export_namespace(&self.data_root, self.who, &self.namespace, id)
    }

    // ── T05-3：kb.* 五方法的真实接线（K-A3 / K-A4）──────────────────────

    /// 条件查询当前命名空间（kb.query）。只读；写权限不再校验。
    pub fn query_records(&self, query: &Query) -> Result<Vec<Record>, KernelError> {
        self.require_access(KbAccess::Read)?;
        let kb = KnowledgeBase::open(&self.data_root, self.who, &self.namespace)
            .map_err(map_kb_error)?;
        Ok(kb.query(query))
    }

    /// 向当前命名空间写入一条记录（kb.insert）。
    ///
    /// `schema` 是 API 侧组装好的 schema 定义（字段规格由字段值推断）；
    /// 同名 schema 版本冲突时按 H07-a 返回 [`KbError::SchemaConflict`]，
    /// 由 dispatch 映射为 `E_CONFLICT`（D-36）。
    pub fn insert_raw(&mut self, schema: &Schema, input: RecordInput) -> Result<RecordId, KernelError> {
        self.require_access(KbAccess::Write)?;
        self.kernel.kb_authorize(self.who, true)?;
        let mut kb = KnowledgeBase::open(&self.data_root, self.who, &self.namespace)
            .map_err(map_kb_error)?;
        kb.insert(schema, input).map_err(map_kb_error)
    }

    /// 按编号更新当前命名空间的一条记录（kb.update）；补丁不换版本。
    pub fn update_record(&mut self, id: RecordId, patch: Value) -> Result<(), KernelError> {
        self.require_access(KbAccess::Write)?;
        self.kernel.kb_authorize(self.who, true)?;
        let mut kb = KnowledgeBase::open(&self.data_root, self.who, &self.namespace)
            .map_err(map_kb_error)?;
        kb.update(id, patch).map_err(map_kb_error)
    }

    /// 按编号删除当前命名空间的一条记录（kb.delete）：只追加墓碑。
    pub fn delete_record(&mut self, id: RecordId) -> Result<(), KernelError> {
        self.require_access(KbAccess::Write)?;
        self.kernel.kb_authorize(self.who, true)?;
        let mut kb = KnowledgeBase::open(&self.data_root, self.who, &self.namespace)
            .map_err(map_kb_error)?;
        kb.delete(id).map_err(map_kb_error)
    }

    /// 全量导出当前命名空间到 `<数据根>/exports/kb/<命名空间>.jsonl`，
    /// 返回（文件路径，导出条数）（kb.export）。
    pub fn export_jsonl(&self) -> Result<(PathBuf, usize), KernelError> {
        self.require_access(KbAccess::Read)?;
        let directory = self.data_root.join("exports").join("kb");
        create_dir_all(&directory).map_err(|error| {
            KernelError::Io(format!("无法创建导出目录 {}：{error}", directory.display()))
        })?;
        let path = directory.join(format!("{}.jsonl", self.namespace));
        let kb = KnowledgeBase::open(&self.data_root, self.who, &self.namespace)
            .map_err(map_kb_error)?;
        let mut file = BufWriter::new(
            File::create(&path)
                .map_err(|error| KernelError::Io(format!("无法写入 {}：{error}", path.display())))?,
        );
        let count = kb.export(&mut file).map_err(map_kb_error)?;
        file.flush()
            .map_err(|error| KernelError::Io(format!("无法刷新 {}：{error}", path.display())))?;
        Ok((path, count))
    }
}

impl Kernel {
    /// 一步到位：把任务文档的最新快照写入某主体命名空间。
    pub fn bridge_to_kb(
        &mut self,
        who: PrincipalId,
        id: TaskId,
        doc: DocId,
        namespace: &str,
        template: Option<&ExtractTemplate>,
    ) -> Result<usize, KernelError> {
        let mut bridge = KbBridge::new(self, who, namespace)?;
        bridge.bridge(id, doc, template)
    }

    /// 把某主体命名空间导出到数据根下的 `exports/T-<任务号>/`。
    pub fn export_kb(&self, who: PrincipalId, namespace: &str, id: TaskId) -> Result<PathBuf, KernelError> {
        if !valid_name(namespace) {
            return Err(KernelError::Io(format!("命名空间「{namespace}」不合法")));
        }
        self.kb_authorize(who, false)?;
        export_namespace(&resolve_data_root(self)?, who, namespace, id)
    }

    /// 数据根的解析结果（D-20）：内核配置显式覆盖优先，否则 `zl_platform::data_dir()`。
    ///
    /// dispatch 的导出落盘（netctx.export / netctx.events / kb.export）用它定位
    /// `<数据根>/exports/` 目录；测试可用 `KernelConfig.data_root` 指到隔离目录。
    pub fn data_root(&self) -> Result<PathBuf, KernelError> {
        resolve_data_root(self)
    }

    // ── T05-3：kb.* 五方法的内核门面（K-A3 / K-A4；zl-api 不直接依赖 zl-kb）──

    /// 条件查询知识库命名空间（kb.query）。只读，自动跳过墓碑。
    pub fn kb_query(
        &mut self,
        who: PrincipalId,
        namespace: &str,
        schema: Option<&str>,
        limit: Option<usize>,
    ) -> Result<Vec<Record>, KernelError> {
        let mut query = Query::default();
        if let Some(name) = schema {
            query = query.with_schema(name);
        }
        if let Some(value) = limit {
            query = query.with_limit(value);
        }
        let bridge = KbBridge::new_with_access(self, who, namespace, KbAccess::Read)?;
        bridge.query_records(&query)
    }

    /// 向知识库命名空间写入一条记录（kb.insert）。
    ///
    /// 字段类型按传入值推断成 schema 规格（未声明的字段按容错口径忽略）；
    /// 同名 schema 版本冲突按 H07-a 返回 [`KernelError::Kb`]（SchemaConflict），
    /// 由 dispatch 映射为 `E_CONFLICT`（D-36）。来源标记为 `api` 手工写入。
    pub fn kb_insert(
        &mut self,
        who: PrincipalId,
        namespace: &str,
        schema_name: &str,
        schema_version: u16,
        fields: Value,
    ) -> Result<u64, KernelError> {
        let schema = infer_schema(schema_name, schema_version, &fields);
        let input = RecordInput {
            schema: schema_name.to_string(),
            schema_version,
            fields,
            source: Source {
                task_id: TaskId(0),
                snapshot_id: None,
                url: String::new(),
                node: NodeLocator { doc: DocId(0), node: 0, revision: 0, path: Vec::new() },
                extractor: "api".to_string(),
                extractor_version: "0.1.0".to_string(),
            },
            time_ms: None,
            confidence: None,
        };
        let mut bridge = KbBridge::new_with_access(self, who, namespace, KbAccess::Write)?;
        let id = bridge.insert_raw(&schema, input)?;
        Ok(id.0)
    }

    /// 按编号更新知识库记录（kb.update）；补丁不换版本。
    pub fn kb_update(
        &mut self,
        who: PrincipalId,
        namespace: &str,
        record: u64,
        patch: Value,
    ) -> Result<(), KernelError> {
        let mut bridge = KbBridge::new_with_access(self, who, namespace, KbAccess::Write)?;
        bridge.update_record(RecordId(record), patch)
    }

    /// 按编号删除知识库记录（kb.delete）：只追加墓碑，不物理删除。
    pub fn kb_delete(&mut self, who: PrincipalId, namespace: &str, record: u64) -> Result<(), KernelError> {
        let mut bridge = KbBridge::new_with_access(self, who, namespace, KbAccess::Write)?;
        bridge.delete_record(RecordId(record))
    }

    /// 全量导出知识库命名空间到 `<数据根>/exports/kb/<命名空间>.jsonl`（kb.export），
    /// 返回（文件路径，导出条数）。
    pub fn kb_export_jsonl(&mut self, who: PrincipalId, namespace: &str) -> Result<(PathBuf, usize), KernelError> {
        let bridge = KbBridge::new_with_access(self, who, namespace, KbAccess::Read)?;
        bridge.export_jsonl()
    }
}

/// 从字段值推断 schema 规格（kb.insert 用）：字符串/整数/浮点/布尔各成一类，
/// 其余值不进规格（校验按容错口径忽略未声明字段）。
fn infer_schema(name: &str, version: u16, fields: &Value) -> Schema {
    let specs = fields
        .as_object()
        .unwrap_or_default()
        .iter()
        .filter_map(|(key, value)| {
            let kind = match value {
                Value::String(_) => FieldKind::Str,
                Value::Int(_) => FieldKind::Int,
                Value::Float(_) => FieldKind::Float,
                Value::Bool(_) => FieldKind::Bool,
                _ => return None,
            };
            Some(FieldSpec { name: key.clone(), kind, required: false })
        })
        .collect();
    Schema { name: name.to_string(), version, fields: specs }
}

/// 知识库错误 → 内核错误（保留 `KbError` 原型：dispatch 依此映射 `E_CONFLICT`）。
fn map_kb_error(error: zl_kb::KbError) -> KernelError {
    KernelError::Kb(error)
}

/// 数据根：内核配置显式覆盖优先，否则走 D-20 的唯一入口。
fn resolve_data_root(kernel: &Kernel) -> Result<PathBuf, KernelError> {
    match kernel.config().data_root.as_ref() {
        Some(root) => Ok(root.clone()),
        None => zl_platform::data_dir().map_err(|error| KernelError::Io(error.to_string())),
    }
}

fn export_namespace(
    data_root: &Path,
    who: PrincipalId,
    namespace: &str,
    id: TaskId,
) -> Result<PathBuf, KernelError> {
    let directory = export_dir(data_root, id);
    create_dir_all(&directory)
        .map_err(|error| KernelError::Io(format!("无法创建导出目录 {}：{error}", directory.display())))?;
    let path = directory.join(format!("{namespace}.jsonl"));
    let kb = KnowledgeBase::open(data_root, who, namespace)
        .map_err(|error| KernelError::Io(error.to_string()))?;
    let mut file = File::create(&path)
        .map_err(|error| KernelError::Io(format!("无法写入 {}：{error}", path.display())))?;
    kb.export(&mut file)
        .map_err(|error| KernelError::Io(error.to_string()))?;
    Ok(path)
}

/// 把快照的九个分组摊平成带真实来源的记录。
///
/// `snapshot_id` 是快照级编号（`snap-<任务号>-r<版本>-s<步号>`），写进每条
/// 记录的 `Source`，让知识库记录能回链到产出它的快照（K-A2）。
///
/// 编号只从执行器登记的内存映射取得；若快照脱离执行器直接入 KB（如调用方
/// 自行构造快照），映射为空则 `snapshot_id` 传 `None`，此处保持 `None`，
/// **不伪造编号**（D-29）。模板 extras 与模型输出 extras 同样经本函数的
/// `record_input_of` 回填，零漏。
fn snapshot_records(snapshot: &SemanticSnapshot, snapshot_id: Option<&str>) -> Vec<RecordInput> {
    let mut out = Vec::new();
    let source = |node: &NodeLocator| Source {
        task_id: snapshot.doc.task_id,
        snapshot_id: snapshot_id.map(str::to_string),
        url: snapshot.url.clone(),
        node: node.clone(),
        extractor: snapshot.provenance.extractor.clone(),
        extractor_version: snapshot.provenance.extractor_version.clone(),
    };

    if let Some(text) = &snapshot.title {
        let mut fields = Value::object();
        fields.insert("text", Value::String(text.clone()));
        let node = snapshot.title_locator.clone().unwrap_or_else(|| root_locator(snapshot));
        push(&mut out, "semantic.title", fields, source(&node));
    }
    for item in &snapshot.landmarks {
        let mut fields = Value::object();
        fields.insert("kind", Value::String(item.kind.clone()));
        insert_opt(&mut fields, "label", item.label.as_deref());
        fields.insert("hidden", Value::Bool(item.hidden));
        push(&mut out, "semantic.landmark", fields, source(&item.node));
    }
    for item in &snapshot.headings {
        let mut fields = Value::object();
        fields.insert("level", Value::Int(i64::from(item.level)));
        fields.insert("text", Value::String(item.text.clone()));
        fields.insert("hidden", Value::Bool(item.hidden));
        push(&mut out, "semantic.heading", fields, source(&item.node));
    }
    for item in &snapshot.blocks {
        let mut fields = Value::object();
        fields.insert("kind", Value::String(item.kind.as_str().to_string()));
        fields.insert("text", Value::String(item.text.clone()));
        fields.insert("hidden", Value::Bool(item.hidden));
        push(&mut out, "semantic.block", fields, source(&item.node));
    }
    for item in &snapshot.links {
        let mut fields = Value::object();
        fields.insert("text", Value::String(item.text.clone()));
        fields.insert("href", Value::String(item.href.clone()));
        fields.insert("same_origin", Value::Bool(item.same_origin));
        push(&mut out, "semantic.link", fields, source(&item.node));
    }
    for item in &snapshot.forms {
        let mut fields = Value::object();
        fields.insert("action", Value::String(item.action.clone()));
        fields.insert("method", Value::String(item.method.clone()));
        fields.insert("字段数", Value::Int(item.fields.len() as i64));
        push(&mut out, "semantic.form", fields, source(&item.node));
    }
    for item in &snapshot.tables {
        let mut fields = Value::object();
        fields.insert("表头数", Value::Int(item.headers.len() as i64));
        fields.insert("行数", Value::Int(item.rows.len() as i64));
        push(&mut out, "semantic.table", fields, source(&item.node));
    }
    for item in &snapshot.images {
        let mut fields = Value::object();
        fields.insert("alt", Value::String(item.alt.clone()));
        fields.insert("src", Value::String(item.src.clone()));
        fields.insert("needs_paint", Value::Bool(item.needs_paint));
        push(&mut out, "semantic.image", fields, source(&item.node));
    }
    for extra in &snapshot.extras {
        out.push(record_input_of(extra, snapshot_id));
    }
    out
}

fn root_locator(snapshot: &SemanticSnapshot) -> NodeLocator {
    snapshot
        .blocks
        .first()
        .map(|block| block.node.clone())
        .or_else(|| snapshot.landmarks.first().map(|item| item.node.clone()))
        .unwrap_or(NodeLocator {
            doc: snapshot.doc.doc_id,
            node: 0,
            revision: snapshot.doc.revision,
            path: Vec::new(),
        })
}

fn record_input_of(extra: &ExtraRecord, snapshot_id: Option<&str>) -> RecordInput {
    let mut fields = extra.fields.clone();
    fields.insert("hidden", Value::Bool(extra.hidden));
    if let Some(reason) = extra.hidden_reason {
        fields.insert("hidden_reason", Value::String(reason.as_str().to_string()));
    }
    let mut source = extra.source.clone();
    if source.snapshot_id.is_none() {
        source.snapshot_id = snapshot_id.map(str::to_string);
    }
    RecordInput {
        schema: extra.schema.clone(),
        schema_version: 1,
        fields,
        source,
        time_ms: None,
        confidence: None,
    }
}

fn push(out: &mut Vec<RecordInput>, schema: &str, fields: Value, source: Source) {
    out.push(RecordInput {
        schema: schema.to_string(),
        schema_version: 1,
        fields,
        source,
        time_ms: None,
        confidence: None,
    });
}

fn insert_opt(fields: &mut Value, key: &str, value: Option<&str>) {
    if let Some(text) = value {
        fields.insert(key, Value::String(text.to_string()));
    }
}

/// 每个 schema 只校验关键字段：快照自己构造的字段一定齐备，未知字段仍按容错口径忽略。
fn schema_for(name: &str) -> Schema {
    let required: &[&str] = match name {
        "semantic.title" | "semantic.heading" | "semantic.block" => &["text"],
        "semantic.link" => &["href"],
        _ => &[],
    };
    Schema {
        name: name.to_string(),
        version: 1,
        fields: required
            .iter()
            .map(|field| FieldSpec { name: (*field).to_string(), kind: FieldKind::Str, required: true })
            .collect(),
    }
}
