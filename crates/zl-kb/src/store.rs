//! 追加式 JSONL 存储与五操作（G13 / G14），以及 schema 版本冲突检测（H07-a / D-36）。

use std::collections::BTreeMap;
use std::fs::{create_dir_all, File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use zl_json::{to_string, Value};
use zl_principal::PrincipalId;

use crate::error::KbError;
use crate::index::Index;
use crate::namespace::{authorize, jsonl_path, KbCap, Namespace};
use crate::query::Query;
use crate::record::{Record, RecordId, RecordInput, RecordState};
use crate::schema::{validate, Migration, MigrationReport, Schema};

/// 一个主体下一个命名空间的知识库。
///
/// `dir` 是**数据根**（由调用方经 `zl_platform::data_dir()` 解析），本类型
/// 自己也接受显式 `&Path`，方便测试把 `ZHULONG_DATA_DIR` 指到隔离目录。
pub struct KnowledgeBase {
    data_root: PathBuf,
    namespace: Namespace,
    index: Index,
    /// schema 名 → 库内最新版本（打开时从既有记录重建，写入时随写随更，D-36）。
    schema_versions: BTreeMap<String, u16>,
    /// schema 名 → 该名最新一条有效记录的字段（用于冲突时计算差异摘要）。
    latest_fields: BTreeMap<String, Value>,
    /// 已注册的迁移路径（H07-a 只落注册位；执行框架 H07-b 落地）。
    migrations: Vec<Migration>,
    /// 常开的追加句柄：一万条插入不必每条都开一次文件（G13 的性能口径）。
    writer: BufWriter<File>,
}

impl std::fmt::Debug for KnowledgeBase {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("KnowledgeBase")
            .field("namespace", &self.namespace)
            .field("records", &self.index.active_count())
            .field("corrupt_lines", &self.index.corrupt_lines())
            .finish_non_exhaustive()
    }
}

impl KnowledgeBase {
    /// 打开（或新建）一个命名空间：校验名字、校验归属，再顺序重放 JSONL。
    ///
    /// 损坏行与末尾半行只计数并跳过，不返回错误（G13）。
    pub fn open(dir: &Path, principal: PrincipalId, ns: &str) -> Result<KnowledgeBase, KbError> {
        let namespace = Namespace { owner: principal, name: ns.to_string() };
        authorize(principal, &namespace, KbCap::Read)?;
        let path = jsonl_path(dir, &namespace)?;
        if let Some(parent) = path.parent() {
            create_dir_all(parent)
                .map_err(|error| KbError::Io(format!("无法创建目录 {}：{error}", parent.display())))?;
        }
        let text = if path.is_file() {
            std::fs::read_to_string(&path)
                .map_err(|error| KbError::Io(format!("无法读取 {}：{error}", path.display())))?
        } else {
            String::new()
        };
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .map_err(|error| KbError::Io(format!("无法打开 {}：{error}", path.display())))?;
        let index = Index::rebuild(&text);
        // 版本表不需要新存储：JSONL 记录自带 schema_version，重建索引顺手收集。
        let mut schema_versions = BTreeMap::new();
        let mut latest_fields = BTreeMap::new();
        for record in index.active() {
            let entry = schema_versions.entry(record.schema.clone()).or_insert(record.schema_version);
            *entry = (*entry).max(record.schema_version);
            latest_fields.insert(record.schema.clone(), record.fields.clone());
        }
        Ok(KnowledgeBase {
            data_root: dir.to_path_buf(),
            namespace,
            index,
            schema_versions,
            latest_fields,
            migrations: Vec::new(),
            writer: BufWriter::new(file),
        })
    }

    /// 当前命名空间。
    pub fn namespace(&self) -> &Namespace {
        &self.namespace
    }

    /// 插入一条记录；schema 校验失败或同名 schema 版本冲突时不写文件、不改索引。
    ///
    /// 版本冲突（D-36 / H07-a）：同一 schema 名库内已有**不同版本**的有效记录时
    /// 直接拒绝，错误信息附两版字段差异摘要与「由人执行 migrate」的迁移指引。
    pub fn insert(&mut self, schema: &Schema, input: RecordInput) -> Result<RecordId, KbError> {
        authorize(self.namespace.owner, &self.namespace, KbCap::Write)?;
        if let Some(&stored) = self.schema_versions.get(&input.schema) {
            if stored != input.schema_version {
                let stored_fields = self.latest_fields.get(&input.schema).cloned().unwrap_or_else(Value::object);
                let diff = diff_summary(&stored_fields, &input.fields);
                return Err(KbError::SchemaConflict {
                    schema: input.schema.clone(),
                    stored,
                    incoming: input.schema_version,
                    diff,
                });
            }
        }
        validate(schema, &input)?;
        let record = self.index.build_record(
            input.schema,
            input.schema_version,
            input.fields,
            input.source,
            input.time_ms,
            input.confidence,
        );
        self.append(&record)?;
        self.note_version(&record);
        let id = record.id;
        self.index.apply(record);
        Ok(id)
    }

    /// 查某 schema 名在库内的最新版本；没有该名记录时返回 `None`。
    pub fn latest_schema_version(&self, schema: &str) -> Option<u16> {
        self.schema_versions.get(schema).copied()
    }

    /// 条件查询：只读，自动跳过墓碑，按编号升序，遵守上限。
    pub fn query(&self, query: &Query) -> Vec<Record> {
        self.index.active().filter(|record| query.matches(record)).take(query.limit).cloned().collect()
    }

    /// 按编号查一条有效记录。
    pub fn get(&self, id: RecordId) -> Option<&Record> {
        self.index.get_active(id)
    }

    /// 更新：先追加旧版墓碑，再追加同编号的新版；重放后收敛到新版。
    ///
    /// 版本口径（D-36 / H07-a）：补丁**不换版本**；若目标记录仍停留在旧版本
    /// 而库内同名 schema 已推进到更新的版本，则拒绝更新——继续写旧版等于
    /// 让版本分叉固化，必须先由人完成迁移。
    pub fn update(&mut self, id: RecordId, patch: Value) -> Result<(), KbError> {
        authorize(self.namespace.owner, &self.namespace, KbCap::Write)?;
        if patch.as_object().is_none() {
            return Err(KbError::Schema("更新内容必须是对象".to_string()));
        }
        let previous = self.index.get_active(id).ok_or_else(|| self.index.missing(id))?.clone();
        if let Some(&latest) = self.schema_versions.get(&previous.schema) {
            if latest != previous.schema_version {
                let diff = format!(
                    "该记录停留在 v{}，而同名 schema 库内最新版本为 v{}。",
                    previous.schema_version, latest
                );
                return Err(KbError::SchemaConflict {
                    schema: previous.schema.clone(),
                    stored: latest,
                    incoming: previous.schema_version,
                    diff,
                });
            }
        }
        let mut tombstone = previous.clone();
        tombstone.state = RecordState::Deleted;
        let fields = merge_fields(&previous.fields, &patch);
        let mut updated = previous;
        updated.fields = fields;
        updated.state = RecordState::Active;
        // 两条都追加成功才改内存索引；中途失败时索引仍是旧值。
        self.append(&tombstone)?;
        self.append(&updated)?;
        self.note_version(&updated);
        self.index.apply(updated);
        Ok(())
    }

    /// 删除：只追加一条墓碑，不物理删除历史行。
    pub fn delete(&mut self, id: RecordId) -> Result<(), KbError> {
        authorize(self.namespace.owner, &self.namespace, KbCap::Write)?;
        let previous = self.index.get_active(id).ok_or_else(|| self.index.missing(id))?.clone();
        let mut tombstone = previous;
        tombstone.state = RecordState::Deleted;
        self.append(&tombstone)?;
        self.index.apply(tombstone);
        Ok(())
    }

    /// 把全部有效记录以 JSONL 写出，返回写出的条数。
    pub fn export(&self, writer: &mut dyn Write) -> Result<usize, KbError> {
        let mut count = 0usize;
        for record in self.index.active() {
            writeln!(writer, "{}", to_string(&record.to_json()))
                .map_err(|error| KbError::Io(format!("导出记录 {} 失败：{error}", record.id)))?;
            count += 1;
        }
        Ok(count)
    }

    /// 注册一条迁移路径；同 (schema, from, to) 重复注册报冲突（H07-a 只落注册位）。
    pub fn register_migration(&mut self, migration: Migration) -> Result<(), KbError> {
        if self.migrations.iter().any(|existing| {
            existing.schema == migration.schema
                && existing.from == migration.from
                && existing.to == migration.to
        }) {
            return Err(KbError::Schema(format!(
                "迁移路径 {} v{}→v{} 已注册过，不允许重复注册",
                migration.schema, migration.from, migration.to
            )));
        }
        self.migrations.push(migration);
        Ok(())
    }

    /// 按已注册路径迁移记录（H07-b 落执行）。
    ///
    /// P0 只落签名：迁移执行框架尚未提供，这里**明确报不支持**——绝不静默
    /// 自动迁移（D-36）。由人经 `zhulong kb migrate <命名空间>` 触发时，
    /// CLI 把本错误原文转述给人并附冲突指引。
    pub fn migrate(&mut self, schema: &str, from: u16, to: u16) -> Result<MigrationReport, KbError> {
        if !self
            .migrations
            .iter()
            .any(|existing| existing.schema == schema && existing.from == from && existing.to == to)
        {
            return Err(KbError::Schema(format!(
                "没有注册 {} v{}→v{} 的迁移路径；请先注册迁移钩子",
                schema, from, to
            )));
        }
        Err(KbError::Unsupported(format!(
            "迁移执行将在后续版本提供（H07-b）；当前请继续以 v{from} 写入，或由人手工整理数据后统一版本"
        )))
    }

    /// 跳过或损坏的行数。
    pub fn corrupt_lines(&self) -> usize {
        self.index.corrupt_lines()
    }

    /// 有效记录数。
    pub fn len(&self) -> usize {
        self.index.active_count()
    }

    /// 没有有效记录。
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// JSONL 文件的路径（测试与诊断用）。
    pub fn path(&self) -> Result<PathBuf, KbError> {
        jsonl_path(&self.data_root, &self.namespace)
    }

    fn append(&mut self, record: &Record) -> Result<(), KbError> {
        let path = self.path()?;
        writeln!(self.writer, "{}", to_string(&record.to_json()))
            .map_err(|error| KbError::Io(format!("无法写入 {}：{error}", path.display())))?;
        // 立即刷盘：调用方可能在同一个进程里重开同一命名空间读回（G13）。
        self.writer
            .flush()
            .map_err(|error| KbError::Io(format!("无法刷新 {}：{error}", path.display())))?;
        Ok(())
    }

    /// 写入成功后推进版本表：同名取更大版本，字段取最新一条的字段。
    fn note_version(&mut self, record: &Record) {
        let entry = self
            .schema_versions
            .entry(record.schema.clone())
            .or_insert(record.schema_version);
        *entry = (*entry).max(record.schema_version);
        self.latest_fields.insert(record.schema.clone(), record.fields.clone());
    }
}

/// 生成两版字段的差异摘要（简体中文，D-36）。
///
/// 以**存量最新记录的字段**为基线，比较本次写入的字段：新增、移除、
/// 同名不同类型三类都列出来；完全一致时给出「字段集合一致」的说法。
fn diff_summary(stored_fields: &Value, incoming_fields: &Value) -> String {
    let empty: Vec<(String, Value)> = Vec::new();
    let stored: &[(String, Value)] = stored_fields.as_object().unwrap_or(&empty);
    let incoming: &[(String, Value)] = incoming_fields.as_object().unwrap_or(&empty);
    let mut added = Vec::new();
    let mut removed = Vec::new();
    let mut changed = Vec::new();
    for (name, value) in incoming {
        match stored.iter().find(|(existing, _)| existing == name) {
            None => added.push(name.clone()),
            Some((_, old)) => {
                if kind_label_of(old) != kind_label_of(value) {
                    changed.push(format!("「{name}」由{}改为{}", kind_label_of(old), kind_label_of(value)));
                }
            }
        }
    }
    for (name, _) in stored {
        if !incoming.iter().any(|(existing, _)| existing == name) {
            removed.push(name.clone());
        }
    }
    let mut parts = Vec::new();
    if !added.is_empty() {
        parts.push(format!("新增字段{}", join_names(&added)));
    }
    if !removed.is_empty() {
        parts.push(format!("移除字段{}", join_names(&removed)));
    }
    if !changed.is_empty() {
        parts.push(format!("类型变化：{}", changed.join("；")));
    }
    if parts.is_empty() {
        "字段差异摘要：两版字段集合一致（仅版本号不同）。".to_string()
    } else {
        format!("字段差异摘要：{}。", parts.join("；"))
    }
}

/// 把字段名列表拼成中文顿号形式，如「“a”“b”」。
fn join_names(names: &[String]) -> String {
    names.iter().map(|name| format!("「{name}」")).collect::<Vec<_>>().join("")
}

/// 给差异摘要用的粗类型标签（与校验的类型口径一致）。
fn kind_label_of(value: &Value) -> &'static str {
    match value {
        Value::String(_) => "字符串",
        Value::Int(_) => "整数",
        Value::Float(_) => "浮点数",
        Value::Bool(_) => "布尔值",
        Value::Array(_) => "数组",
        Value::Object(_) => "对象",
        Value::Null => "空值",
    }
}

/// 把一条记录的字段对象取出（供 CLI 展示时复用，避免各处手写取值）。
pub fn fields_of(record: &Record) -> &Value {
    &record.fields
}

/// 合并补丁：同名字段**替换**而不是追加。
///
/// `zl_json::Value::insert` 按设计不去重，直接拿它合并会让 `get` 仍取到旧值，
/// 所以这里显式遍历并替换已有键。
fn merge_fields(fields: &Value, patch: &Value) -> Value {
    let mut merged = fields.clone();
    if let (Value::Object(entries), Value::Object(patches)) = (&mut merged, patch) {
        for (key, value) in patches {
            if let Some((_, existing)) = entries.iter_mut().find(|(name, _)| name == key) {
                *existing = value.clone();
            } else {
                entries.push((key.clone(), value.clone()));
            }
        }
    }
    merged
}
