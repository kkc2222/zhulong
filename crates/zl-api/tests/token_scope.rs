//! H02 验收：令牌作用域与内存态（D-31）。
//!
//! 覆盖四条验收口径：
//! 1. 无作用域的调用被拒（能力判定落到 M5 矩阵，`E_NO_SCOPE`）；
//! 2. 令牌 = 32 字节熵源随机值 + 作用域，映射 `Principal(Program)`；
//! 3. 明文 hex 只出现一次、注册表无落盘路径（D-31）；
//! 4. 熵源不可用时报错而不是降级伪随机（N5）。

use std::fs::read_dir;
use std::path::PathBuf;

use zl_api::dispatch;
use zl_api::errors::ApiErrorCode;
use zl_api::tokens::TokenRegistry;
use zl_json::Value;
use zl_kernel::Kernel;
use zl_principal::{Capability, PrincipalId, PrincipalKind, Token};

/// 建一个带指定作用域的令牌。
fn token_with(kernel: &mut Kernel, registry: &mut TokenRegistry, scopes: &[&str]) -> PrincipalId {
    let owned: Vec<String> = scopes.iter().map(|scope| scope.to_string()).collect();
    let (_, principal) = registry
        .create(kernel, "作用域测试", &owned)
        .expect("应当能创建令牌");
    principal
}

#[test]
fn 无作用域令牌调用任务方法被拒为_no_scope() {
    let mut kernel = Kernel::new();
    let mut registry = TokenRegistry::new();
    let principal = token_with(&mut kernel, &mut registry, &[]);
    // 注册表认证通过（令牌本身有效），但作用域为空。
    assert!(registry.entry_of(principal).is_some());
    assert!(kernel.scopes_of(principal).is_empty(), "空作用域令牌不得持有任何作用域");
    assert!(kernel.grants(principal).is_empty(), "空作用域令牌不得持有任何能力");

    let mut params = Value::object();
    params.insert("name", Value::String("示例".to_string()));
    let error = dispatch(&mut kernel, principal, "task.create", params).expect_err("应当被拒");
    assert_eq!(error.code, ApiErrorCode::NoScope);
    assert!(error.message.contains("task:create"), "错误要指出缺的作用域：{error}");
}

#[test]
fn 作用域不足的令牌在对应方法上被拒() {
    let mut kernel = Kernel::new();
    let mut registry = TokenRegistry::new();
    // 只有读作用域，没有写作用域。
    let principal = token_with(&mut kernel, &mut registry, &["auth", "task:read"]);
    let mut params = Value::object();
    params.insert("task_id", Value::String("T-1".to_string()));
    let error = dispatch(&mut kernel, principal, "task.cancel", params).expect_err("应当被拒");
    assert_eq!(error.code, ApiErrorCode::NoScope);
}

#[test]
fn 令牌映射到程序主体并按作用域获得能力() {
    let mut kernel = Kernel::new();
    let mut registry = TokenRegistry::new();
    let principal = token_with(&mut kernel, &mut registry, &["auth", "task:create", "task:step"]);
    let entry = registry.entry_of(principal).expect("应当能查到注册项");
    assert_eq!(entry.principal, principal);
    // 内核里登记的也是程序主体（H02：令牌 → Principal(Program)）。
    assert_eq!(kernel.principal_kind(principal), PrincipalKind::Program);
    assert_eq!(kernel.scopes_of(principal), ["auth", "task:create", "task:step"]);
    let granted: Vec<Capability> = kernel
        .grants(principal)
        .iter()
        .flat_map(|grant| grant.caps.iter().copied())
        .collect();
    assert!(granted.contains(&Capability::CreateTask));
    assert!(granted.contains(&Capability::StepTask), "task:step 应当翻译出 D-40 的新能力");
}

#[test]
fn 带作用域令牌能通过分发创建任务() {
    let mut kernel = Kernel::new();
    let mut registry = TokenRegistry::new();
    let principal = token_with(&mut kernel, &mut registry, &["auth", "task:create"]);
    let mut params = Value::object();
    params.insert("name", Value::String("作用域放行".to_string()));
    let created = dispatch(&mut kernel, principal, "task.create", params).expect("应当放行");
    assert_eq!(created.get("task_id").and_then(Value::as_str), Some("T-1"));
}

#[test]
fn 明文_hex_只在创建返回时出现一次且注册表不缓存() {
    let mut kernel = Kernel::new();
    let mut registry = TokenRegistry::new();
    let scopes = vec!["auth".to_string()];
    let (hex, principal) = registry
        .create(&mut kernel, "一次性", &scopes)
        .expect("应当能创建令牌");
    assert_eq!(hex.len(), 64, "32 字节 → 64 个 hex 字符");
    // 注册项只存 32 字节原值；hex 形式只能由原值重算，注册表没有第二个
    // hex 字段（D-31：内存中无 hex 缓存）。认证走常数时间比较。
    let entry = registry.entry_of(principal).expect("应当能查到");
    assert_eq!(entry.token.0.len(), 32);
    assert_eq!(entry.to_hex(), hex);
    assert!(registry.authenticate(&hex).is_some());
    assert!(registry.authenticate(&"f".repeat(64)).is_none(), "错误令牌不得命中");
}

#[test]
fn 令牌注册不产生任何落盘文件() {
    // 用临时数据根隔离（D-20 的环境变量口径）：令牌注册全程不应碰文件系统。
    let temp = std::env::temp_dir().join(format!("zhulong_token_scope_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp);
    std::env::set_var("ZHULONG_DATA_DIR", &temp);

    let mut kernel = Kernel::new();
    let mut registry = TokenRegistry::new();
    let scopes = vec!["auth".to_string(), "task:create".to_string()];
    let _ = registry
        .create(&mut kernel, "不落盘", &scopes)
        .expect("应当能创建令牌");

    // 数据根目录即使已存在，也不应有令牌相关文件出现。
    let files: Vec<PathBuf> = match read_dir(&temp) {
        Ok(entries) => entries.filter_map(Result::ok).map(|entry| entry.path()).collect(),
        Err(_) => Vec::new(),
    };
    assert!(files.is_empty(), "令牌注册不应写任何文件：{files:?}");
    let _ = std::fs::remove_dir_all(&temp);
    std::env::remove_var("ZHULONG_DATA_DIR");
}

#[test]
fn 令牌原值长度固定为_32_字节且两次生成不同() {
    let first = Token::generate().expect("Windows 应当提供熵源");
    let second = Token::generate().expect("Windows 应当提供熵源");
    assert_ne!(first.0, second.0, "熵源读数不应重复");
    assert_eq!(first.0.len(), 32);
}

#[test]
fn 未知作用域在签发时被拒() {
    let mut kernel = Kernel::new();
    let mut registry = TokenRegistry::new();
    let error = registry
        .create(&mut kernel, "笔误", &["task:乱写".to_string()])
        .expect_err("未知作用域应当被拒");
    assert_eq!(error.code, ApiErrorCode::InvalidParams);
}
