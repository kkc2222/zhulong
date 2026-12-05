//! 测试替身模型：记录调用序列，返回确定性输出。

use std::sync::Mutex;

use super::{LanguageModel, ModelError, ModelRequest, ModelResponse};

/// 只在测试中注入的假模型；不接网络、不读时钟。
#[derive(Debug, Default)]
pub struct FakeModel {
    calls: Mutex<Vec<ModelRequest>>,
}

impl FakeModel {
    /// 新建空调用记录。
    pub fn new() -> Self {
        FakeModel { calls: Mutex::new(Vec::new()) }
    }

    /// 已收到的请求（按调用顺序）。
    pub fn calls(&self) -> Vec<ModelRequest> {
        self.calls.lock().map(|calls| calls.clone()).unwrap_or_default()
    }

    /// 调用次数。
    pub fn call_count(&self) -> usize {
        self.calls.lock().map(|calls| calls.len()).unwrap_or_default()
    }
}

impl LanguageModel for FakeModel {
    fn name(&self) -> &str {
        "假模型"
    }

    fn complete(&self, req: &ModelRequest) -> Result<ModelResponse, ModelError> {
        let mut calls = self.calls.lock().map_err(|_| ModelError::Unavailable)?;
        calls.push(req.clone());
        let text = match req.purpose {
            super::ModelPurpose::ClassifyBlocks => "content".to_string(),
            super::ModelPurpose::ExtractFreeFields => "{\"价格\":1280}".to_string(),
            super::ModelPurpose::AssessGoal => "已达成".to_string(),
        };
        drop(calls);
        Ok(ModelResponse { text })
    }
}
