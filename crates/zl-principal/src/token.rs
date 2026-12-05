//! 接入令牌与作用域（H02 / D-31）。
//!
//! 令牌 = **32 字节随机值 + 作用域清单**，映射到 `Principal(Program)`：
//! 外部程序持令牌调用 API 时，令牌在进程内注册表（`zl-api::TokenRegistry`）
//! 里对号入座，权限判定复用 M5 的 `decide()` 三态，不另建第二套矩阵。
//!
//! # D-31：令牌首版仅内存态
//!
//! - 注册表只在进程内存里（`zl-api`），**不落盘**、重启即失效；
//! - 明文十六进制只在创建返回时出现**一次**，本模块只存 32 字节原值，
//!   不缓存 hex 形式；
//! - `matches_hex` 用逐字节异或累加做**常数时间**比较，防时序旁路。

use crate::{Capability, Grant, Scope};
use zl_platform::PlatformError;

/// 32 字节随机令牌；明文 hex 仅在创建返回时出现一次（D-31）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token(pub [u8; 32]);

impl Token {
    /// 用 `zl_platform::entropy` 生成（N5；失败即错，不用降级伪随机）。
    pub fn generate() -> Result<Token, PlatformError> {
        let mut bytes = [0u8; 32];
        zl_platform::entropy(&mut bytes)?;
        Ok(Token(bytes))
    }

    /// 创建时一次性显示的 hex（64 个小写字符）。
    pub fn to_hex(&self) -> String {
        self.0.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    /// 从调用方提供的 hex 恢复令牌原值（H03：`--token <令牌>` 启动参数用）。
    ///
    /// 长度不是 64 或含非十六进制字符时返回 `None`；大小写均接受。
    pub fn from_hex(hex: &str) -> Option<Token> {
        let bytes = hex.as_bytes();
        if bytes.len() != 64 {
            return None;
        }
        let mut value = [0u8; 32];
        for index in 0..32 {
            let high = hex_nibble(bytes[index * 2]);
            let low = hex_nibble(bytes[index * 2 + 1]);
            if high == ILLEGAL_NIBBLE || low == ILLEGAL_NIBBLE {
                return None;
            }
            value[index] = (high << 4) | low;
        }
        Some(Token(value))
    }

    /// 常数时间比较（防时序旁路；逐字节异或累加，不提前返回）。
    pub fn matches_hex(&self, hex: &str) -> bool {
        let bytes = hex.as_bytes();
        // 长度差异并进累积差值；比较路径与输入内容无关。
        let mut diff = (bytes.len() ^ 64) as u32;
        let mut candidate = [0u8; 32];
        for (slot, pair) in candidate.iter_mut().enumerate() {
            let high = bytes.get(slot * 2).copied().map(hex_nibble).unwrap_or(ILLEGAL_NIBBLE);
            let low = bytes.get(slot * 2 + 1).copied().map(hex_nibble).unwrap_or(ILLEGAL_NIBBLE);
            // 任一半字节非法（哨值 >= 16）时，高位非零让差值必然非零。
            diff |= u32::from(high >> 4);
            diff |= u32::from(low >> 4);
            *pair = ((high & 0xF) << 4) | (low & 0xF);
        }
        for index in 0..32 {
            diff |= u32::from(self.0[index] ^ candidate[index]);
        }
        diff == 0
    }
}

/// 非法十六进制字符的哨值（>= 16，保证比较必然失败）。
const ILLEGAL_NIBBLE: u8 = 0xFF;

/// 十六进制半字节；非法字符映射到哨值而不是提前报错（常数时间口径）。
fn hex_nibble(byte: u8) -> u8 {
    match byte {
        b'0'..=b'9' => byte - b'0',
        b'a'..=b'f' => byte - b'a' + 10,
        b'A'..=b'F' => byte - b'A' + 10,
        _ => ILLEGAL_NIBBLE,
    }
}

/// 全部已知作用域（与 `zl-api` 方法表的 `scope` 同一名空间）。
pub const KNOWN_SCOPES: [&str; 16] = [
    "auth",
    "task:create",
    "task:submit",
    "task:step",
    "task:pause",
    "task:resume",
    "task:cancel",
    "task:read",
    "snapshot:read",
    "kb:read",
    "kb:write",
    "netctx:create",
    "netctx:destroy",
    "netctx:export",
    "netctx:read",
    "approval:read",
];

/// 作用域清单：令牌签发口径，翻译成 M5 矩阵的能力授权。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TokenScopes(pub Vec<String>);

impl TokenScopes {
    /// 从字符串切片构造。
    pub fn new(scopes: &[String]) -> TokenScopes {
        TokenScopes(scopes.to_vec())
    }

    /// 是否持有某个作用域。
    pub fn contains(&self, scope: &str) -> bool {
        self.0.iter().any(|held| held == scope)
    }

    /// 是否全部是已知作用域名。
    pub fn all_known(&self) -> bool {
        self.0.iter().all(|scope| KNOWN_SCOPES.contains(&scope.as_str()))
    }

    /// 翻译成 M5 矩阵的授权（每条作用域一条 `Grant`，全局作用域）。
    ///
    /// 程序主体的上下文建销在 `decide()` 里要求 `Global` 显式授权，
    /// 因此令牌翻译的授权一律用 `Scope::Global`，避免程序主体被既有
    /// 矩阵格挡住（33 条既有格不变形）。
    pub fn to_grants(&self) -> Vec<Grant> {
        self.0
            .iter()
            .filter_map(|scope| caps_for_scope(scope))
            .map(|caps| Grant { caps: caps.to_vec(), scope: Scope::Global })
            .collect()
    }
}

/// 作用域 → 能力的翻译表（H01/H02：作用域是签发口径，能力是判定口径）。
///
/// `None` 表示该作用域在 M5 矩阵里没有对应能力（纯只读或自证类），
/// 只做作用域串核对，不产生 `Grant`。
fn caps_for_scope(scope: &str) -> Option<&'static [Capability]> {
    match scope {
        "task:create" | "task:submit" => Some(&[Capability::CreateTask]),
        // `task:step` 的 API 层判定用 D-40 新增的 `StepTask`；内核 `run_step`
        // 的既有入口核对 `CreateTask`（C6：M8 不改内核行为，故翻译表补
        // `CreateTask`；内核入口收敛后可收窄为仅 `StepTask`）。
        "task:step" => Some(&[Capability::StepTask, Capability::CreateTask]),
        "task:pause" => Some(&[Capability::PauseTask]),
        "task:resume" => Some(&[Capability::ResumeTask]),
        "task:cancel" => Some(&[Capability::CancelTask]),
        "snapshot:read" => Some(&[Capability::ReadSnapshot]),
        "kb:read" => Some(&[Capability::KbRead]),
        "kb:write" => Some(&[Capability::KbWrite]),
        "netctx:create" => Some(&[Capability::CreateContext]),
        "netctx:destroy" => Some(&[Capability::DestroyContext]),
        // 纯只读 / 自证 / 审批留痕查询类：无 M5 能力对应。
        "auth" | "task:read" | "netctx:export" | "netctx:read" | "approval:read" => None,
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PrincipalKind;

    #[test]
    fn 令牌生成与十六进制往返一致() {
        let token = Token::generate().expect("Windows 应当提供熵源");
        let hex = token.to_hex();
        assert_eq!(hex.len(), 64, "32 字节的 hex 是 64 个字符");
        assert!(hex.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
        assert!(token.matches_hex(&hex), "自己的 hex 应当能对上");
    }

    #[test]
    fn hex_恢复与往返一致且非法输入被拒() {
        let token = Token::generate().expect("Windows 应当提供熵源");
        let hex = token.to_hex();
        assert_eq!(Token::from_hex(&hex), Some(token), "自己的 hex 应当能恢复");
        assert_eq!(Token::from_hex(""), None);
        assert_eq!(Token::from_hex(&hex[..32]), None);
        assert_eq!(Token::from_hex(&"g".repeat(64)), None);
        // 大写 hex 同样接受。
        let upper = hex.to_uppercase();
        assert_eq!(Token::from_hex(&upper).as_ref().map(|t| t.to_hex()), Some(hex));
    }

    #[test]
    fn 错误的_hex_一律对不上() {
        let token = Token::generate().expect("Windows 应当提供熵源");
        let mut hex = token.to_hex();
        assert!(!token.matches_hex(""));
        assert!(!token.matches_hex("00"));
        // 篡改一位。
        hex.replace_range(0..1, if hex.starts_with('0') { "1" } else { "0" });
        assert!(!token.matches_hex(&hex));
        // 非法字符与超长。
        assert!(!token.matches_hex(&"g".repeat(64)));
        assert!(!token.matches_hex(&hex[..32]));
    }

    #[test]
    fn 两个令牌的随机值不同() {
        let first = Token::generate().expect("Windows 应当提供熵源");
        let second = Token::generate().expect("Windows 应当提供熵源");
        assert_ne!(first, second, "两次熵源读数不应完全相同");
    }

    #[test]
    fn 作用域翻译覆盖签名口径() {
        let scopes = TokenScopes::new(&[
            "task:create".to_string(),
            "task:step".to_string(),
            "kb:read".to_string(),
            "task:read".to_string(),
        ]);
        let grants = scopes.to_grants();
        // task:read 没有 M5 能力对应；其余三条作用域各产生一条 Grant。
        assert_eq!(grants.len(), 3, "实际授权：{grants:?}");
        let granted: Vec<Capability> = grants.iter().flat_map(|grant| grant.caps.iter().copied()).collect();
        assert!(granted.contains(&Capability::CreateTask));
        assert!(granted.contains(&Capability::StepTask));
        assert!(granted.contains(&Capability::KbRead));
        for grant in &grants {
            assert_eq!(grant.scope, Scope::Global, "程序主体的授权一律全局作用域");
        }
    }

    #[test]
    fn 未知作用域被识别出来() {
        assert!(TokenScopes::new(&["task:create".to_string()]).all_known());
        assert!(!TokenScopes::new(&["乱写的".to_string()]).all_known());
        assert!(!TokenScopes::new(&["task:不存在的".to_string()]).all_known());
    }

    #[test]
    fn 已知作用域清单覆盖方法表签名() {
        assert_eq!(KNOWN_SCOPES.len(), 16);
        assert!(KNOWN_SCOPES.contains(&"auth"));
        assert!(KNOWN_SCOPES.contains(&"approval:read"));
    }

    #[test]
    fn 空作用域翻译成空授权() {
        let scopes = TokenScopes::default();
        assert!(scopes.to_grants().is_empty());
        assert!(scopes.to_grants().iter().all(|grant| grant.caps.is_empty()));
        let _ = PrincipalKind::Program;
    }
}
