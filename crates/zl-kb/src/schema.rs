//! 记录 schema 与字段校验（K-A5）。

use zl_json::Value;

use crate::error::KbError;
use crate::record::{Record, RecordInput};

/// 字段类型；与 `zl_json::Value` 的变体一一对应，不做跨变体隐式转换。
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

/// 字段规格。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldSpec {
    /// 字段名。
    pub name: String,
    /// 期望类型。
    pub kind: FieldKind,
    /// 是否必填。
    pub required: bool,
}

/// 记录 schema：名字、版本、字段集合。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Schema {
    /// schema 名；与 `RecordInput.schema` 必须一致。
    pub name: String,
    /// 版本号。
    pub version: u16,
    /// 字段规格。
    pub fields: Vec<FieldSpec>,
}

/// 校验输入是否符合 schema。
///
/// 缺字段、类型不符、schema 名不一致都返回 [`KbError::Schema`] 且带中文原因；
/// 未声明的字段按容错口径忽略（不报错、不写入）。
pub fn validate(schema: &Schema, input: &RecordInput) -> Result<(), KbError> {
    if input.schema != schema.name {
        return Err(KbError::Schema(format!(
            "schema 名「{}」与期望的「{}」不一致",
            input.schema, schema.name
        )));
    }
    if input.fields.as_object().is_none() {
        return Err(KbError::Schema("fields 必须是对象".to_string()));
    }
    for spec in &schema.fields {
        match input.fields.get(&spec.name) {
            None if spec.required => {
                return Err(KbError::Schema(format!("缺少必填字段「{}」", spec.name)));
            }
            None => continue,
            Some(value) if !matches_kind(value, spec.kind) => {
                return Err(KbError::Schema(format!(
                    "字段「{}」类型不符：期望 {}",
                    spec.name,
                    kind_label(spec.kind)
                )));
            }
            Some(_) => continue,
        }
    }
    Ok(())
}

fn matches_kind(value: &Value, kind: FieldKind) -> bool {
    match kind {
        FieldKind::Str => matches!(value, Value::String(_)),
        FieldKind::Int => matches!(value, Value::Int(_)),
        FieldKind::Float => matches!(value, Value::Float(_)),
        FieldKind::Bool => matches!(value, Value::Bool(_)),
    }
}

fn kind_label(kind: FieldKind) -> &'static str {
    match kind {
        FieldKind::Str => "字符串",
        FieldKind::Int => "整数",
        FieldKind::Float => "浮点数",
        FieldKind::Bool => "布尔值",
    }
}

/// 迁移函数：旧版本记录集合 → 新版本记录输入集合（D-36 / H07）。
///
/// P0 只落签名（H07-b 才实现执行框架）；签名钉死为纯函数指针，
/// 由人经 CLI 显式触发，AI/程序不可触发（方法表中无 migrate 方法）。
pub type MigrationFn = fn(&[Record]) -> Result<Vec<RecordInput>, KbError>;

/// 一条迁移路径：把 `schema` 从 `from` 版本迁到 `to` 版本。
#[derive(Debug, Clone)]
pub struct Migration {
    /// schema 名。
    pub schema: String,
    /// 起始版本。
    pub from: u16,
    /// 目标版本。
    pub to: u16,
    /// 迁移函数。
    pub run: MigrationFn,
}

/// 迁移执行结果（P0 只落类型，字段供 H07-b 的执行框架填充）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrationReport {
    /// schema 名。
    pub schema: String,
    /// 起始版本。
    pub from: u16,
    /// 目标版本。
    pub to: u16,
    /// 成功迁移的记录数。
    pub migrated: usize,
}

#[cfg(test)]
mod tests {
    use super::*;
    use zl_semantic::{NodeLocator, Source};
    use zl_task::{DocId, TaskId};

    fn input(schema: &str, title: Value) -> RecordInput {
        let mut fields = Value::object();
        fields.insert("标题", title);
        RecordInput {
            schema: schema.to_string(),
            schema_version: 1,
            fields,
            source: Source {
                task_id: TaskId(1),
                snapshot_id: None,
                url: String::new(),
                node: NodeLocator { doc: DocId(1), node: 1, revision: 1, path: Vec::new() },
                extractor: "rule".to_string(),
                extractor_version: "1.0.0".to_string(),
            },
            time_ms: None,
            confidence: None,
        }
    }

    fn schema() -> Schema {
        Schema {
            name: "用例".to_string(),
            version: 1,
            fields: vec![FieldSpec { name: "标题".to_string(), kind: FieldKind::Str, required: true }],
        }
    }

    #[test]
    fn 合法输入通过校验() {
        assert!(validate(&schema(), &input("用例", Value::String("航班".to_string()))).is_ok());
    }

    #[test]
    fn 缺字段与类型不符都报中文原因() {
        let mut missing = input("用例", Value::String("航班".to_string()));
        missing.fields = Value::object();
        let error = validate(&schema(), &missing).unwrap_err();
        assert!(error.to_string().contains("缺少必填字段"));

        let error = validate(&schema(), &input("用例", Value::Int(1))).unwrap_err();
        assert!(error.to_string().contains("类型不符"));

        let error = validate(&schema(), &input("别的", Value::String("航班".to_string()))).unwrap_err();
        assert!(error.to_string().contains("不一致"));
    }

    #[test]
    fn 未知字段被忽略() {
        let mut record = input("用例", Value::String("航班".to_string()));
        record.fields.insert("额外", Value::Bool(true));
        assert!(validate(&schema(), &record).is_ok());
    }
}
