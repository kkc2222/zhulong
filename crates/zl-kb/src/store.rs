//! 追加式 JSONL 存储与五操作（G13 / G14）。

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
use crate::schema::{validate, Schema};

/// 一个主体下一个命名空间的知识库。
///
/// `dir` 是**数据根**（由调用方经 `zl_platform::data_dir()` 解析），本类型
/// 自己也接受显式 `&Path`，方便测试把 `ZHULONG_DATA_DIR` 指到隔离目录。
pub struct KnowledgeBase {
    data_root: PathBuf,
    namespace: Namespace,
    index: Index,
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
        Ok(KnowledgeBase {
            data_root: dir.to_path_buf(),
            namespace,
            index: Index::rebuild(&text),
            writer: BufWriter::new(file),
        })
    }

    /// 当前命名空间。
    pub fn namespace(&self) -> &Namespace {
        &self.namespace
    }

    /// 插入一条记录；schema 校验失败时不写文件、不改索引。
    pub fn insert(&mut self, schema: &Schema, input: RecordInput) -> Result<RecordId, KbError> {
        authorize(self.namespace.owner, &self.namespace, KbCap::Write)?;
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
        let id = record.id;
        self.index.apply(record);
        Ok(id)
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
    pub fn update(&mut self, id: RecordId, patch: Value) -> Result<(), KbError> {
        authorize(self.namespace.owner, &self.namespace, KbCap::Write)?;
        if patch.as_object().is_none() {
            return Err(KbError::Schema("更新内容必须是对象".to_string()));
        }
        let previous = self.index.get_active(id).ok_or_else(|| self.index.missing(id))?.clone();
        let mut tombstone = previous.clone();
        tombstone.state = RecordState::Deleted;
        let fields = merge_fields(&previous.fields, &patch);
        let mut updated = previous;
        updated.fields = fields;
        updated.state = RecordState::Active;
        // 两条都追加成功才改内存索引；中途失败时索引仍是旧值。
        self.append(&tombstone)?;
        self.append(&updated)?;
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
