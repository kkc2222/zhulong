//! 只读查询条件。

use zl_json::Value;

use crate::record::Record;

/// 字段比较操作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueryOp {
    /// 相等。
    Eq,
    /// 大于。
    Gt,
    /// 大于等于。
    Ge,
    /// 小于。
    Lt,
    /// 小于等于。
    Le,
}

/// 一个字段条件。
#[derive(Debug, Clone, PartialEq)]
pub struct QueryPredicate {
    /// 字段名。
    pub field: String,
    /// 比较操作。
    pub op: QueryOp,
    /// 比较值。
    pub value: Value,
}

/// 查询条件：schema 过滤 + 字段条件（等值 / 范围）+ 条数上限。
#[derive(Debug, Clone, PartialEq)]
pub struct Query {
    /// 只看这个 schema；`None` 表示不过滤。
    pub schema: Option<String>,
    /// 字段条件，全部为「与」关系。
    pub predicates: Vec<QueryPredicate>,
    /// 最多返回多少条。
    pub limit: usize,
}

impl Default for Query {
    fn default() -> Query {
        Query { schema: None, predicates: Vec::new(), limit: usize::MAX }
    }
}

impl Query {
    /// 只看某个 schema。
    pub fn with_schema(mut self, schema: &str) -> Query {
        self.schema = Some(schema.to_string());
        self
    }

    /// 追加一个字段条件。
    pub fn with_predicate(mut self, field: &str, op: QueryOp, value: Value) -> Query {
        self.predicates.push(QueryPredicate { field: field.to_string(), op, value });
        self
    }

    /// 追加一个等值条件。
    pub fn with_eq(self, field: &str, value: Value) -> Query {
        self.with_predicate(field, QueryOp::Eq, value)
    }

    /// 设置条数上限。
    pub fn with_limit(mut self, limit: usize) -> Query {
        self.limit = limit;
        self
    }

    /// 判断一条记录是否满足条件。
    pub fn matches(&self, record: &Record) -> bool {
        if let Some(schema) = &self.schema {
            if &record.schema != schema {
                return false;
            }
        }
        self.predicates.iter().all(|predicate| {
            let Some(actual) = record.fields.get(&predicate.field) else {
                return false;
            };
            compare(actual, predicate.op, &predicate.value)
        })
    }
}

fn compare(actual: &Value, op: QueryOp, expected: &Value) -> bool {
    if op == QueryOp::Eq {
        return actual == expected;
    }
    let order = match (actual, expected) {
        (Value::Int(left), Value::Int(right)) => Some(left.cmp(right)),
        (Value::Float(left), Value::Float(right)) => left.partial_cmp(right),
        (Value::Int(left), Value::Float(right)) => (*left as f64).partial_cmp(right),
        (Value::Float(left), Value::Int(right)) => left.partial_cmp(&(*right as f64)),
        (Value::String(left), Value::String(right)) => Some(left.cmp(right)),
        _ => None,
    };
    let Some(order) = order else { return false };
    match op {
        QueryOp::Eq => actual == expected,
        QueryOp::Gt => order.is_gt(),
        QueryOp::Ge => order.is_ge(),
        QueryOp::Lt => order.is_lt(),
        QueryOp::Le => order.is_le(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zl_semantic::{NodeLocator, Source};
    use zl_task::{DocId, TaskId};

    fn record(price: Value) -> Record {
        let mut fields = Value::object();
        fields.insert("价格", price);
        Record {
            id: crate::record::RecordId(1),
            schema: "订单".to_string(),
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
            state: crate::record::RecordState::Active,
        }
    }

    #[test]
    fn 等值范围与上限可组合() {
        let record = record(Value::Int(12));
        let query = Query::default().with_schema("订单").with_eq("价格", Value::Int(12));
        assert!(query.matches(&record));
        let query = Query::default().with_predicate("价格", QueryOp::Gt, Value::Int(10));
        assert!(query.matches(&record));
        let query = Query::default().with_predicate("价格", QueryOp::Lt, Value::Int(10));
        assert!(!query.matches(&record));
        assert_eq!(Query::default().with_limit(3).limit, 3);
    }
}
