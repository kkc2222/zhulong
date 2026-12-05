//! 启动时重建的内存索引（G13）。

use std::collections::BTreeMap;

use zl_json::parse;

use crate::error::KbError;
use crate::record::{Record, RecordId, RecordState};

/// 追加式文件的内存索引。
///
/// 重建时**顺序读全文件**，同一编号后出现的一行覆盖先出现的行：这样
/// `update` 追加的「旧版墓碑 + 新版活动」在重开后自然收敛到新版。
#[derive(Debug, Default)]
pub struct Index {
    records: BTreeMap<RecordId, Record>,
    next_id: u64,
    corrupt_lines: usize,
}

impl Index {
    /// 从 JSONL 全文重建索引；坏行与末尾半行都只计数并跳过，不返回错误。
    pub fn rebuild(text: &str) -> Index {
        let mut index = Index::default();
        for line in text.lines() {
            if line.trim().is_empty() {
                continue;
            }
            let record = parse(line)
                .ok()
                .and_then(|value| Record::from_json(&value).ok());
            match record {
                Some(record) => index.apply(record),
                None => index.corrupt_lines += 1,
            }
        }
        index
    }

    /// 写入或覆盖一条记录，并推进下一个可用编号。
    pub fn apply(&mut self, record: Record) {
        self.next_id = self.next_id.max(record.id.0.saturating_add(1));
        self.records.insert(record.id, record);
    }

    /// 按编号查记录（含墓碑）。
    pub fn get(&self, id: RecordId) -> Option<&Record> {
        self.records.get(&id)
    }

    /// 按编号查有效记录。
    pub fn get_active(&self, id: RecordId) -> Option<&Record> {
        self.records.get(&id).filter(|record| record.state == RecordState::Active)
    }

    /// 遍历全部记录（按编号升序，含墓碑）。
    pub fn all(&self) -> impl Iterator<Item = &Record> {
        self.records.values()
    }

    /// 遍历有效记录（按编号升序）。
    pub fn active(&self) -> impl Iterator<Item = &Record> {
        self.records.values().filter(|record| record.state == RecordState::Active)
    }

    /// 分配下一个编号；只在真正追加成功后由调用方提交。
    pub fn next_id(&self) -> RecordId {
        RecordId(self.next_id)
    }

    /// 跳过或损坏的行数。
    pub fn corrupt_lines(&self) -> usize {
        self.corrupt_lines
    }

    /// 有效记录数。
    pub fn active_count(&self) -> usize {
        self.active().count()
    }

    /// 取一个新记录的模样：编号已分配、状态为有效。
    pub fn build_record(
        &self,
        schema: String,
        schema_version: u16,
        fields: zl_json::Value,
        source: zl_semantic::Source,
        time_ms: Option<u64>,
        confidence: Option<f32>,
    ) -> Record {
        Record {
            id: self.next_id(),
            schema,
            schema_version,
            fields,
            source,
            time_ms,
            confidence,
            state: RecordState::Active,
        }
    }

    /// 记录编号不存在时返回中文错误。
    pub fn missing(&self, id: RecordId) -> KbError {
        KbError::Schema(format!("没有找到编号为 {id} 的有效记录"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(id: u64, state: &str) -> String {
        format!(
            "{{\"id\":{id},\"schema\":\"s\",\"schema_version\":1,\"state\":\"{state}\",\"fields\":{{}},\"source\":{{\"task_id\":1,\"snapshot_id\":null,\"url\":\"\",\"node\":{{\"doc\":1,\"node\":1,\"revision\":1,\"path\":[]}},\"extractor\":\"rule\",\"extractor_version\":\"1.0.0\"}},\"time_ms\":null,\"confidence\":null}}"
        )
    }

    #[test]
    fn 重建时后行覆盖前行且坏行只计数() {
        let text = format!("{}\n坏行\n{}\n", line(1, "active"), line(1, "deleted"));
        let index = Index::rebuild(&text);
        assert_eq!(index.corrupt_lines(), 1);
        assert_eq!(index.active_count(), 0);
        assert!(index.get(RecordId(1)).is_some());
        assert_eq!(index.next_id(), RecordId(2));
    }

    #[test]
    fn 末尾半行被跳过但其余记录可用() {
        let text = format!("{}\n{{\"id\":2", line(1, "active"));
        let index = Index::rebuild(&text);
        assert_eq!(index.corrupt_lines(), 1);
        assert_eq!(index.active_count(), 1);
    }
}
