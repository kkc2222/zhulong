//! 语言模型注入点（G10 / D-24）：默认 `NoModel`，本轮不接远端模型。

pub mod fake;
pub mod gate;

use std::fmt;

pub use fake::FakeModel;
pub use gate::{ModelGate, ModelOutcome};

/// 模型调用目的；三个调用点固定，不新增。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelPurpose {
    /// 正文候选分类。
    ClassifyBlocks,
    /// 模板自由字段提取。
    ExtractFreeFields,
    /// 目标完成判断。
    AssessGoal,
}

impl ModelPurpose {
    /// 稳定字符串名，写进时间线的 `purpose`。
    pub fn as_str(self) -> &'static str {
        match self {
            ModelPurpose::ClassifyBlocks => "classify_blocks",
            ModelPurpose::ExtractFreeFields => "extract_free_fields",
            ModelPurpose::AssessGoal => "assess_goal",
        }
    }
}

/// 一次模型请求。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelRequest {
    /// 调用目的。
    pub purpose: ModelPurpose,
    /// 系统提示；网页文本不得进入这里。
    pub system: String,
    /// 已包进不可信分隔符的网页文本。
    pub input: String,
    /// 输出 token 上限；`0` 表示调用方不限制。
    pub max_output_tokens: u32,
}

/// 一次模型响应。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelResponse {
    /// 模型输出文本。
    pub text: String,
}

/// 模型错误；面向人的文案由调用方转成中文。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelError {
    /// 没有可用模型。
    Unavailable,
    /// 超出每步调用预算。
    BudgetExceeded,
    /// 输出不是预期格式。
    InvalidResponse,
}

impl fmt::Display for ModelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ModelError::Unavailable => f.write_str("模型不可用"),
            ModelError::BudgetExceeded => f.write_str("模型调用次数超出本步预算"),
            ModelError::InvalidResponse => f.write_str("模型输出格式不符合要求"),
        }
    }
}

impl std::error::Error for ModelError {}

/// 语言模型：与 `TextEngine` 同形的 trait 注入点。
pub trait LanguageModel: Send + Sync {
    /// 模型名称；写进快照的 `provenance.model`。
    fn name(&self) -> &str;
    /// 完成一次请求。
    fn complete(&self, req: &ModelRequest) -> Result<ModelResponse, ModelError>;
}

/// 默认模型：恒不可用，且**不产生请求**。
#[derive(Debug, Clone, Copy, Default)]
pub struct NoModel;

impl LanguageModel for NoModel {
    fn name(&self) -> &str {
        "无模型"
    }

    fn complete(&self, _req: &ModelRequest) -> Result<ModelResponse, ModelError> {
        Err(ModelError::Unavailable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 无模型不产生请求() {
        let model = NoModel;
        let req = ModelRequest {
            purpose: ModelPurpose::ClassifyBlocks,
            system: "系统".to_string(),
            input: "网页".to_string(),
            max_output_tokens: 16,
        };
        assert_eq!(model.name(), "无模型");
        assert_eq!(model.complete(&req), Err(ModelError::Unavailable));
        assert_eq!(ModelPurpose::AssessGoal.as_str(), "assess_goal");
    }
}
