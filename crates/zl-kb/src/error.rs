//! 知识库错误类型。所有面向人的文案都是简体中文，且带可定位信息。

use std::fmt;

/// 知识库操作失败的原因。
///
/// 错误只描述「发生了什么」，不暴露内部枚举名给命令行用户；`Display` 已经是
/// 可以直接打印的中文句子，调用方不要再拼一层英文前缀。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KbError {
    /// 文件或目录读写失败。
    Io(String),
    /// 字段缺失或类型不符（K-A5）。
    Schema(String),
    /// 跨主体访问、或主体缺少对应能力。
    Permission(String),
    /// 命名空间含有不允许进入文件路径的字符。
    InvalidNamespace(String),
    /// JSONL 行损坏，重建索引时跳过。
    Corrupt(String),
    /// 同名 schema 版本冲突（D-36 / H07-a）：拒绝写入，附差异摘要与迁移指引。
    SchemaConflict {
        /// 冲突的 schema 名。
        schema: String,
        /// 库内已存在的最新版本。
        stored: u16,
        /// 本次写入带来的版本。
        incoming: u16,
        /// 两版字段差异摘要（简体中文）。
        diff: String,
    },
    /// 当前版本明确不支持的操作（如 P0 的迁移执行，H07-b 才落地）。
    Unsupported(String),
}

impl fmt::Display for KbError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            KbError::Io(reason) => write!(formatter, "知识库读写失败：{reason}"),
            KbError::Schema(reason) => write!(formatter, "知识库记录不合规格：{reason}"),
            KbError::Permission(reason) => write!(formatter, "知识库访问被拒：{reason}"),
            KbError::InvalidNamespace(reason) => write!(formatter, "命名空间不合法：{reason}"),
            KbError::Corrupt(reason) => write!(formatter, "知识库数据损坏：{reason}"),
            KbError::SchemaConflict { schema, stored, incoming, diff } => write!(
                formatter,
                "知识库写入被拒绝：同名 schema「{schema}」版本冲突，库内最新版本为 v{stored}，本次写入为 v{incoming}。{diff} \
                 禁止静默自动迁移：请由人执行 `zhulong kb migrate <命名空间>` 完成迁移后再写入新版本。",
            ),
            KbError::Unsupported(reason) => write!(formatter, "知识库暂不支持：{reason}"),
        }
    }
}

impl std::error::Error for KbError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 错误文案是中文且不带枚举名() {
        let cases = [
            (KbError::Io("目录不可写".to_string()), "知识库读写失败"),
            (KbError::Schema("缺少字段".to_string()), "知识库记录不合规格"),
            (KbError::Permission("跨主体".to_string()), "知识库访问被拒"),
            (KbError::InvalidNamespace("含斜杠".to_string()), "命名空间不合法"),
            (KbError::Corrupt("半行".to_string()), "知识库数据损坏"),
        ];
        let conflict = KbError::SchemaConflict {
            schema: "semantic.block".to_string(),
            stored: 1,
            incoming: 2,
            diff: "字段差异摘要：新增字段「来源」；移除字段「标题」。".to_string(),
        };
        assert!(
            conflict.to_string().contains("版本冲突")
                && conflict.to_string().contains("zhulong kb migrate")
                && conflict.to_string().contains("v1")
                && conflict.to_string().contains("v2"),
            "冲突文案应含版本与迁移指引：{}",
            conflict
        );
        assert!(
            KbError::Unsupported("迁移执行".to_string())
                .to_string()
                .contains("暂不支持"),
            "不支持文案应可读"
        );
        for (error, prefix) in cases {
            let text = error.to_string();
            assert!(text.contains(prefix), "实际文案：{text}");
            assert!(!text.contains("KbError"), "不能把枚举名给用户：{text}");
        }
    }
}
