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
}

impl fmt::Display for KbError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            KbError::Io(reason) => write!(formatter, "知识库读写失败：{reason}"),
            KbError::Schema(reason) => write!(formatter, "知识库记录不合规格：{reason}"),
            KbError::Permission(reason) => write!(formatter, "知识库访问被拒：{reason}"),
            KbError::InvalidNamespace(reason) => write!(formatter, "命名空间不合法：{reason}"),
            KbError::Corrupt(reason) => write!(formatter, "知识库数据损坏：{reason}"),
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
        for (error, prefix) in cases {
            let text = error.to_string();
            assert!(text.contains(prefix), "实际文案：{text}");
            assert!(!text.contains("KbError"), "不能把枚举名给用户：{text}");
        }
    }
}
