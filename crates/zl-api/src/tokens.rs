//! 进程内令牌注册表（H02 / D-31）。
//!
//! 注册表**只在进程内存里**：不落盘、重启即失效；明文 hex 只在
//! [`TokenRegistry::create`] 的返回值里出现一次，注册表内部只存
//! 32 字节原值，不缓存 hex 形式。吊销位 `revoked` 是 H02-b（P1）的
//! 内部扩展位，P0 恒 `false` 且没有吊销入口。

use zl_json::Value;
use zl_kernel::Kernel;
use zl_principal::{PrincipalId, Token};

use crate::errors::ApiError;

/// 一条令牌注册项（进程内存态，D-31：不落盘、重启即失效）。
#[derive(Debug, Clone)]
pub struct TokenEntry {
    /// 32 字节随机令牌原值（不存 hex）。
    pub token: Token,
    /// 映射到的程序主体（`Principal(Program)`，H02）。
    pub principal: PrincipalId,
    /// 作用域串，与方法表 `scope` 同名空间。
    pub scopes: Vec<String>,
    /// 人可读的用途标注。
    pub label: String,
    /// P1（H02-b）吊销位；P0 恒 `false` 且无吊销入口。
    pub revoked: bool,
}

impl TokenEntry {
    /// 令牌 hex（仅供测试与展示；注册表自身不缓存这个形式）。
    pub fn to_hex(&self) -> String {
        self.token.to_hex()
    }
}

/// 进程内令牌注册表。
#[derive(Debug, Default)]
pub struct TokenRegistry {
    /// 注册项（按创建顺序）。
    entries: Vec<TokenEntry>,
}

impl TokenRegistry {
    /// 新建空注册表。
    pub fn new() -> TokenRegistry {
        TokenRegistry { entries: Vec::new() }
    }

    /// 生成并注册一个令牌，返回 `(token_hex, principal_id)`。
    ///
    /// hex 由调用方**立即打印一次**（D-31：注册表不缓存 hex 形式）；
    /// 程序主体经 [`Kernel::register_program_with_grants`] 登记，
    /// 作用域翻译与授权授予都在内核一处完成。
    pub fn create(
        &mut self,
        kernel: &mut Kernel,
        label: &str,
        scopes: &[String],
    ) -> Result<(String, PrincipalId), ApiError> {
        // 作用域名先校验：未知作用域是调用方笔误，创建即拒绝。
        let checked = zl_principal::TokenScopes::new(scopes);
        if !checked.all_known() {
            let unknown: Vec<&String> = scopes
                .iter()
                .filter(|scope| !zl_principal::KNOWN_SCOPES.contains(&scope.as_str()))
                .collect();
            return Err(ApiError::invalid_params(format!(
                "未知作用域：{unknown:?}；可用作用域见 zl_principal::KNOWN_SCOPES"
            )));
        }
        let token = Token::generate().map_err(|error| {
            ApiError::internal(format!("令牌生成失败（熵源不可用）：{error}"))
        })?;
        let principal = self.insert(kernel, label, scopes, token);
        Ok(principal)
    }

    /// 用调用方提供的 hex 登记令牌（H03：`--token <令牌>` 启动参数用）。
    ///
    /// hex 必须是 64 个十六进制字符；其余校验与 [`Self::create`] 相同。
    /// 返回 `(principal_id, 已登记的作用域)`。
    pub fn register_hex(
        &mut self,
        kernel: &mut Kernel,
        label: &str,
        scopes: &[String],
        hex: &str,
    ) -> Result<PrincipalId, ApiError> {
        let checked = zl_principal::TokenScopes::new(scopes);
        if !checked.all_known() {
            return Err(ApiError::invalid_params(
                "未知作用域：可用作用域见 zl_principal::KNOWN_SCOPES",
            ));
        }
        let token = Token::from_hex(hex)
            .ok_or_else(|| ApiError::invalid_params("令牌需要 64 个十六进制字符（32 字节）"))?;
        let entry_principal = self.entries.iter().find(|entry| entry.token == token).map(|entry| entry.principal);
        if let Some(existing) = entry_principal {
            return Ok(existing);
        }
        let registered = kernel.register_program_with_grants(label, scopes);
        let principal = registered.id;
        self.entries.push(TokenEntry {
            token,
            principal,
            scopes: scopes.to_vec(),
            label: label.to_string(),
            revoked: false,
        });
        Ok(principal)
    }

    /// 登记一条已构造的令牌（create 与 register_hex 的公共尾部）。
    fn insert(
        &mut self,
        kernel: &mut Kernel,
        label: &str,
        scopes: &[String],
        token: Token,
    ) -> (String, PrincipalId) {
        let registered = kernel.register_program_with_grants(label, scopes);
        let principal = registered.id;
        let hex = token.to_hex();
        self.entries.push(TokenEntry {
            token,
            principal,
            scopes: scopes.to_vec(),
            label: label.to_string(),
            revoked: false,
        });
        (hex, principal)
    }

    /// 按 hex 认证；未命中 / 已吊销 → `None`（调用方回 `E_NO_SCOPE`）。
    ///
    /// 对每一条注册项都做常数时间比较（不因提前命中而缩短路径）。
    pub fn authenticate(&self, hex: &str) -> Option<&TokenEntry> {
        self.entries
            .iter()
            .find(|entry| !entry.revoked && entry.token.matches_hex(hex))
    }

    /// 按主体 ID 查注册项（测试与展示用）。
    pub fn entry_of(&self, principal: PrincipalId) -> Option<&TokenEntry> {
        self.entries.iter().find(|entry| entry.principal == principal)
    }

    /// 注册项数量。
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// 注册表是否为空。
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// 注册表的方法规模（无多余能力）：`E_NO_SCOPE` 的判定入口在
    /// [`crate::dispatch`]，注册表只负责认证。
    pub fn authenticate_or_error(&self, hex: Option<&str>) -> Result<PrincipalId, ApiError> {
        let Some(hex) = hex else {
            return Err(ApiError::no_scope("请求未携带令牌；本地 API 必须令牌鉴权"));
        };
        self.authenticate(hex)
            .map(|entry| entry.principal)
            .ok_or_else(|| ApiError::no_scope("令牌无效或已吊销"))
    }
}

/// 把主体信息拼成 `system.whoami` 的返回值（dispatch 复用）。
pub(crate) fn whoami_value(
    principal: PrincipalId,
    kind_label: &str,
    name: &str,
    scopes: &[String],
) -> Value {
    let mut out = Value::object();
    out.insert("principal", Value::Int(i64::from(principal.get())));
    out.insert("kind", Value::String(kind_label.to_string()));
    out.insert("name", Value::String(name.to_string()));
    out.insert(
        "scopes",
        Value::Array(scopes.iter().map(|scope| Value::String(scope.clone())).collect()),
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 创建令牌返回一次性的_hex_与主体() {
        let mut kernel = Kernel::new();
        let mut registry = TokenRegistry::new();
        let scopes = vec!["task:create".to_string()];
        let (hex, principal) = registry
            .create(&mut kernel, "抓取器", &scopes)
            .expect("应当能创建令牌");
        assert_eq!(hex.len(), 64);
        assert!(registry.authenticate(&hex).is_some(), "自己的 hex 应当能认证");
        assert_eq!(registry.entry_of(principal).expect("应当能查到").principal, principal);
        assert_eq!(registry.len(), 1);
    }

    #[test]
    fn 认证失败返回_无作用域_错误() {
        let mut kernel = Kernel::new();
        let mut registry = TokenRegistry::new();
        let (hex, _) = registry
            .create(&mut kernel, "甲", &["auth".to_string()])
            .expect("应当能创建令牌");
        assert_eq!(
            registry.authenticate_or_error(None).err().map(|e| e.code),
            Some(crate::errors::ApiErrorCode::NoScope)
        );
        assert_eq!(
            registry.authenticate_or_error(Some(&"0".repeat(64))).err().map(|e| e.code),
            Some(crate::errors::ApiErrorCode::NoScope)
        );
        assert!(registry.authenticate_or_error(Some(&hex)).is_ok());
    }

    #[test]
    fn 未知作用域创建即被拒() {
        let mut kernel = Kernel::new();
        let mut registry = TokenRegistry::new();
        let error = registry
            .create(&mut kernel, "乙", &["乱写的".to_string()])
            .expect_err("未知作用域应当被拒");
        assert_eq!(error.code, crate::errors::ApiErrorCode::InvalidParams);
        assert!(registry.is_empty(), "被拒的创建不得留下注册项");
    }
}
