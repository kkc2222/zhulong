//! 知识库记录与 JSONL 行互转。
//!
//! `Source` 直接复用 `zl_semantic::Source`，保证 `ExtraRecord` 与 `Record`
//! 的回链字段是同一份口径（U-02 / K-A2）。写出用 `zl_json::Value` 的固定
//! 插入序，因此同一条记录的 JSONL 行逐字节可复现。

use zl_json::Value;
use zl_semantic::{NodeLocator, PathStep, Source};
use zl_task::{DocId, TaskId};

use crate::error::KbError;

/// 记录编号：命名空间内单调递增，删除后不复用。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RecordId(pub u64);

impl std::fmt::Display for RecordId {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "R-{}", self.0)
    }
}

/// 记录状态；删除与更新都只追加，不改写已有行。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordState {
    /// 有效。
    Active,
    /// 已删除（墓碑）。
    Deleted,
}

impl RecordState {
    /// JSONL 里的稳定字符串。
    pub fn as_str(self) -> &'static str {
        match self {
            RecordState::Active => "active",
            RecordState::Deleted => "deleted",
        }
    }

    fn from_str(text: &str) -> Result<Self, KbError> {
        match text {
            "active" => Ok(RecordState::Active),
            "deleted" => Ok(RecordState::Deleted),
            other => Err(KbError::Corrupt(format!("未知的记录状态「{other}」"))),
        }
    }
}

/// 一条知识库记录。
#[derive(Debug, Clone, PartialEq)]
pub struct Record {
    /// 记录编号。
    pub id: RecordId,
    /// 所属 schema 名。
    pub schema: String,
    /// schema 版本。
    pub schema_version: u16,
    /// 记录字段，保持插入序。
    pub fields: Value,
    /// 提取来源。
    pub source: Source,
    /// 提取耗时；测试中为 `None`。
    pub time_ms: Option<u64>,
    /// 置信度。
    pub confidence: Option<f32>,
    /// 当前状态。
    pub state: RecordState,
}

/// 插入输入；编号与状态由存储层分配。
#[derive(Debug, Clone, PartialEq)]
pub struct RecordInput {
    /// 所属 schema 名。
    pub schema: String,
    /// schema 版本。
    pub schema_version: u16,
    /// 记录字段，保持插入序。
    pub fields: Value,
    /// 提取来源。
    pub source: Source,
    /// 提取耗时。
    pub time_ms: Option<u64>,
    /// 置信度。
    pub confidence: Option<f32>,
}

impl Record {
    /// 固定键序写出一行 JSONL 的值。
    pub fn to_json(&self) -> Value {
        let mut root = Value::object();
        root.insert("id", Value::Int(self.id.0 as i64));
        root.insert("schema", Value::String(self.schema.clone()));
        root.insert("schema_version", Value::Int(i64::from(self.schema_version)));
        root.insert("state", Value::String(self.state.as_str().to_string()));
        root.insert("fields", self.fields.clone());
        root.insert("source", self.source.to_json());
        root.insert("time_ms", self.time_ms.map_or(Value::Null, |value| Value::Int(value as i64)));
        root.insert(
            "confidence",
            self.confidence.map_or(Value::Null, |value| Value::Float(f64::from(value))),
        );
        root
    }

    /// 从一行 JSONL 解析记录；字段缺失或类型不符时返回 [`KbError::Corrupt`]。
    pub fn from_json(value: &Value) -> Result<Record, KbError> {
        let id = RecordId(read_i64(value, "id")? as u64);
        let schema = read_string(value, "schema")?;
        let schema_version = u16::try_from(read_i64(value, "schema_version")?)
            .map_err(|_| KbError::Corrupt("schema_version 超出 u16 范围".to_string()))?;
        let state = RecordState::from_str(&read_string(value, "state")?)?;
        let fields = require(value, "fields")?.clone();
        if fields.as_object().is_none() {
            return Err(KbError::Corrupt("fields 必须是对象".to_string()));
        }
        let source = source_from_json(require(value, "source")?)?;
        let time_ms = read_opt_u64(value, "time_ms")?;
        let confidence = read_opt_f32(value, "confidence")?;
        Ok(Record { id, schema, schema_version, fields, source, time_ms, confidence, state })
    }
}

/// 把来源字段还原为 `zl_semantic::Source`。
pub fn source_from_json(value: &Value) -> Result<Source, KbError> {
    let task_id = TaskId(read_i64(value, "task_id")? as u64);
    let snapshot_id = read_opt_string(value, "snapshot_id")?;
    let url = read_string(value, "url")?;
    let node = locator_from_json(require(value, "node")?)?;
    let extractor = read_string(value, "extractor")?;
    let extractor_version = read_string(value, "extractor_version")?;
    Ok(Source { task_id, snapshot_id, url, node, extractor, extractor_version })
}

/// 把定位字段还原为 `NodeLocator`。
pub fn locator_from_json(value: &Value) -> Result<NodeLocator, KbError> {
    let doc = DocId(u32::try_from(read_i64(value, "doc")?)
        .map_err(|_| KbError::Corrupt("定位的 doc 超出范围".to_string()))?);
    let node = u32::try_from(read_i64(value, "node")?)
        .map_err(|_| KbError::Corrupt("定位的 node 超出范围".to_string()))?;
    let revision = u32::try_from(read_i64(value, "revision")?)
        .map_err(|_| KbError::Corrupt("定位的 revision 超出范围".to_string()))?;
    let raw_path = require(value, "path")?
        .as_array()
        .ok_or_else(|| KbError::Corrupt("path 必须是数组".to_string()))?;
    let mut path = Vec::with_capacity(raw_path.len());
    for step in raw_path {
        path.push(PathStep {
            tag: read_string(step, "tag")?,
            index: u32::try_from(read_i64(step, "index")?)
                .map_err(|_| KbError::Corrupt("path 的 index 超出范围".to_string()))?,
        });
    }
    Ok(NodeLocator { doc, node, revision, path })
}

fn require<'a>(value: &'a Value, key: &str) -> Result<&'a Value, KbError> {
    value.get(key).ok_or_else(|| KbError::Corrupt(format!("字段「{key}」缺失")))
}

fn read_i64(value: &Value, key: &str) -> Result<i64, KbError> {
    require(value, key)?
        .as_i64()
        .ok_or_else(|| KbError::Corrupt(format!("字段「{key}」应当是整数")))
}

fn read_string(value: &Value, key: &str) -> Result<String, KbError> {
    require(value, key)?
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| KbError::Corrupt(format!("字段「{key}」应当是字符串")))
}

fn read_opt_string(value: &Value, key: &str) -> Result<Option<String>, KbError> {
    match require(value, key)? {
        Value::Null => Ok(None),
        Value::String(text) => Ok(Some(text.clone())),
        _ => Err(KbError::Corrupt(format!("字段「{key}」应当是字符串或空值"))),
    }
}

fn read_opt_u64(value: &Value, key: &str) -> Result<Option<u64>, KbError> {
    match require(value, key)? {
        Value::Null => Ok(None),
        Value::Int(number) => Ok(Some(*number as u64)),
        _ => Err(KbError::Corrupt(format!("字段「{key}」应当是整数或空值"))),
    }
}

fn read_opt_f32(value: &Value, key: &str) -> Result<Option<f32>, KbError> {
    match require(value, key)? {
        Value::Null => Ok(None),
        other => other.as_f64().map(|number| Some(number as f32)).ok_or_else(|| {
            KbError::Corrupt(format!("字段「{key}」应当是数字或空值"))
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source() -> Source {
        Source {
            task_id: TaskId(3),
            snapshot_id: Some("snap-3-r1-s1".to_string()),
            url: "https://example.test/a".to_string(),
            node: NodeLocator {
                doc: DocId(2),
                node: 9,
                revision: 4,
                path: vec![PathStep { tag: "html".to_string(), index: 0 }],
            },
            extractor: "rule".to_string(),
            extractor_version: "1.0.0".to_string(),
        }
    }

    #[test]
    fn 记录写出读入往返一致() {
        let mut fields = Value::object();
        fields.insert("标题", Value::String("航班".to_string()));
        let record = Record {
            id: RecordId(12),
            schema: "semantic.block".to_string(),
            schema_version: 1,
            fields: fields.clone(),
            source: source(),
            time_ms: None,
            confidence: Some(0.75),
            state: RecordState::Active,
        };
        let json = record.to_json();
        let back = Record::from_json(&json).expect("应当能读回");
        assert_eq!(back, record);
        assert_eq!(zl_json::to_string(&json), zl_json::to_string(&record.to_json()));
    }

    #[test]
    fn 坏行返回损坏错误而不是panic() {
        let value = Value::object();
        assert!(Record::from_json(&value).is_err());
    }
}
