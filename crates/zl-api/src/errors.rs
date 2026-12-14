//! API 错误码（设计 §5.1 十枚，全中文 message）。
//!
//! 纪律（§9.1）：**禁止**新造 `E_*` 码；`dispatch` 是错误映射的唯一汇聚点，
//! 子系统错误 → 错误码的映射表写在 [`crate::dispatch`] 一处。

use std::fmt;

use zl_json::Value;

use crate::envelope::ApiErrorBody;

/// API 错误码（§5.1 全表）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ApiErrorCode {
    /// 无有效令牌或令牌缺少该方法所需作用域（D-32：无令牌一律此码）。
    NoScope,
    /// 方法不在方法表。
    UnknownMethod,
    /// 参数缺失、类型不符或超出限制。
    InvalidParams,
    /// 需人审批；`extra` 附 `approval_id`（E-A6）。
    ApprovalRequired,
    /// 任务 / 上下文 / 记录不存在。
    NotFound,
    /// schema 版本冲突；`extra` 附差异摘要与迁移指引（D-36，T05 落地）。
    Conflict,
    /// 配额 / 计量超限（D-34 Task 级）。
    Quota,
    /// 内核业务错误（Task/Registry/KB 等，`message` 为中文原文）。
    Kernel,
    /// 落盘读写失败。
    Io,
    /// 未预期内部错误（含模块线索，属 bug 线索）。
    Internal,
}

/// 全部错误码，供文档生成与方法表交叉核对。
pub const ALL_ERROR_CODES: [ApiErrorCode; 10] = [
    ApiErrorCode::NoScope,
    ApiErrorCode::UnknownMethod,
    ApiErrorCode::InvalidParams,
    ApiErrorCode::ApprovalRequired,
    ApiErrorCode::NotFound,
    ApiErrorCode::Conflict,
    ApiErrorCode::Quota,
    ApiErrorCode::Kernel,
    ApiErrorCode::Io,
    ApiErrorCode::Internal,
];

impl ApiErrorCode {
    /// 错误码的字符串形式（大写下划线，如 `E_NO_SCOPE`）。
    pub fn code(self) -> &'static str {
        match self {
            ApiErrorCode::NoScope => "E_NO_SCOPE",
            ApiErrorCode::UnknownMethod => "E_UNKNOWN_METHOD",
            ApiErrorCode::InvalidParams => "E_INVALID_PARAMS",
            ApiErrorCode::ApprovalRequired => "E_APPROVAL_REQUIRED",
            ApiErrorCode::NotFound => "E_NOT_FOUND",
            ApiErrorCode::Conflict => "E_CONFLICT",
            ApiErrorCode::Quota => "E_QUOTA",
            ApiErrorCode::Kernel => "E_KERNEL",
            ApiErrorCode::Io => "E_IO",
            ApiErrorCode::Internal => "E_INTERNAL",
        }
    }

    /// 从错误码字符串反查枚举；未知码返回 `None`（薄桥还原远端应答用）。
    pub fn from_code(code: &str) -> Option<ApiErrorCode> {
        ALL_ERROR_CODES.into_iter().find(|item| item.code() == code)
    }

    /// 一句话中文语义（E-A4「错误码文档」的来源行）。
    pub fn summary(self) -> &'static str {
        match self {
            ApiErrorCode::NoScope => "无有效令牌或令牌缺少该方法所需作用域",
            ApiErrorCode::UnknownMethod => "方法不在方法表",
            ApiErrorCode::InvalidParams => "参数缺失、类型不符或超出限制",
            ApiErrorCode::ApprovalRequired => "动作需要人审批；extra 附 approval_id，请轮询 approval.list",
            ApiErrorCode::NotFound => "任务、上下文或记录不存在",
            ApiErrorCode::Conflict => "知识库同名 schema 版本冲突；extra 附差异摘要与迁移指引",
            ApiErrorCode::Quota => "配额或计量超限",
            ApiErrorCode::Kernel => "内核业务错误（任务、上下文、审批等）",
            ApiErrorCode::Io => "落盘读写失败",
            ApiErrorCode::Internal => "未预期的内部错误（bug 线索）",
        }
    }
}

impl fmt::Display for ApiErrorCode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.code())
    }
}

/// API 错误：错误码 + 中文文案 + 补充字段。
#[derive(Debug, Clone, PartialEq)]
pub struct ApiError {
    /// 错误码。
    pub code: ApiErrorCode,
    /// 中文错误文案（用户可见）。
    pub message: String,
    /// 补充字段（如 `approval_id`），按插入序写出。
    pub extra: Vec<(String, Value)>,
}

impl ApiError {
    /// 从错误码与中文文案构造。
    pub fn new(code: ApiErrorCode, message: impl Into<String>) -> ApiError {
        ApiError { code, message: message.into(), extra: Vec::new() }
    }

    /// 追加一个补充字段（如 `approval_id`）。
    pub fn with_extra(mut self, key: impl Into<String>, value: Value) -> ApiError {
        self.extra.push((key.into(), value));
        self
    }

    /// `E_NO_SCOPE`：无有效令牌或缺少作用域。
    pub fn no_scope(message: impl Into<String>) -> ApiError {
        ApiError::new(ApiErrorCode::NoScope, message)
    }

    /// `E_INVALID_PARAMS`：参数缺失或类型不符。
    pub fn invalid_params(message: impl Into<String>) -> ApiError {
        ApiError::new(ApiErrorCode::InvalidParams, message)
    }

    /// `E_APPROVAL_REQUIRED`：动作等待人审批（E-A6 异步定稿形态），
    /// 附 `approval_id`（形如 `A-9`），调用方轮询 `approval.list`。
    pub fn approval_required(approval_id: &str) -> ApiError {
        ApiError::new(
            ApiErrorCode::ApprovalRequired,
            format!("动作等待人审批（审批编号 {approval_id}），请轮询 approval.list 查询进度"),
        )
        .with_extra("approval_id", Value::String(approval_id.to_string()))
    }

    /// `E_NOT_FOUND`：目标不存在。
    pub fn not_found(message: impl Into<String>) -> ApiError {
        ApiError::new(ApiErrorCode::NotFound, message)
    }

    /// `E_KERNEL`：内核业务错误。
    pub fn kernel(message: impl Into<String>) -> ApiError {
        ApiError::new(ApiErrorCode::Kernel, message)
    }

    /// `E_IO`：落盘读写失败。
    pub fn io(message: impl Into<String>) -> ApiError {
        ApiError::new(ApiErrorCode::Io, message)
    }

    /// `E_INTERNAL`：未预期内部错误（带模块线索）。
    pub fn internal(message: impl Into<String>) -> ApiError {
        ApiError::new(ApiErrorCode::Internal, message)
    }

    /// 转成信封错误体。
    pub fn body(&self) -> ApiErrorBody {
        self.clone().into()
    }
}

impl From<ApiError> for ApiErrorBody {
    fn from(error: ApiError) -> ApiErrorBody {
        ApiErrorBody { code: error.code, message: error.message, extra: error.extra }
    }
}

impl fmt::Display for ApiError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}：{}", self.code, self.message)
    }
}

impl std::error::Error for ApiError {}

/// 错误码文档（E-A4：随方法表生成的导出函数）。
///
/// 逐行列出十枚错误码与中文语义；文档随错误码表自动生成，新增或修改
/// 错误码不需要另改文档。
pub fn error_code_doc() -> String {
    let mut doc = String::from("烛龙 API 错误码一览（共 10 枚）：\n");
    for code in ALL_ERROR_CODES {
        doc.push_str(&format!("  {} —— {}\n", code.code(), code.summary()));
    }
    doc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 十枚错误码的码名与中文语义齐全() {
        assert_eq!(ALL_ERROR_CODES.len(), 10);
        for code in ALL_ERROR_CODES {
            assert!(code.code().starts_with("E_"), "码名形如 E_XXX：{code}");
            assert!(!code.summary().is_empty(), "语义不能为空：{code}");
        }
    }

    #[test]
    fn 审批错误带_approval_id_补充字段() {
        let error = ApiError::approval_required("A-9");
        assert_eq!(error.code, ApiErrorCode::ApprovalRequired);
        assert!(
            error
                .extra
                .iter()
                .any(|(key, value)| key == "approval_id" && value.as_str() == Some("A-9")),
            "实际 extra：{:?}",
            error.extra
        );
        assert!(error.message.contains("A-9"));
    }

    #[test]
    fn 错误码文档非空且含全部码名() {
        let doc = error_code_doc();
        assert!(!doc.is_empty());
        for code in ALL_ERROR_CODES {
            assert!(doc.contains(code.code()), "文档应包含 {code}");
        }
    }

    #[test]
    fn 错误体按插入序携带补充字段() {
        let body = ApiError::approval_required("A-1").body().to_value();
        let entries = body.as_object().expect("应当是对象");
        let keys: Vec<&str> = entries.iter().map(|(key, _)| key.as_str()).collect();
        assert_eq!(keys, vec!["code", "message", "approval_id"]);
    }
}
