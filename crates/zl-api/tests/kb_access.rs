//! kb.* 读写授权拆分验收（P0-1 修复，工程师自造向量，不占 `qa_m8_` 前缀）。
//!
//! `KbBridge::new` 旧语义无条件要求 KbRead，导致 `kb:write` 令牌写 KB 被拒。
//! 这里验证：只写令牌可 insert/update/delete 而 query/export 仍被拒；
//! 只读令牌反之；M7 桥接路径的旧签名另由既有 KB 测试覆盖。

#![forbid(unsafe_code)]

use std::fs;

use zl_api::dispatch;
use zl_api::errors::ApiErrorCode;
use zl_api::tokens::TokenRegistry;
use zl_json::Value;
use zl_kernel::{Kernel, KernelConfig};
use zl_principal::PrincipalId;

/// 带指定作用域的令牌 + 隔离数据根（与 QA 矩阵同构，互不共用目录）。
fn setup(scopes: &[&str], tag: &str) -> (Kernel, PrincipalId) {
    let root = std::env::temp_dir().join(format!("zhulong-api-kb-access-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let mut kernel = Kernel::with_config(KernelConfig { data_root: Some(root), ..KernelConfig::default() });
    let mut registry = TokenRegistry::new();
    let owned: Vec<String> = scopes.iter().map(|scope| scope.to_string()).collect();
    let (_, principal) = registry.create(&mut kernel, "KB 授权验收", &owned).expect("应当能创建令牌");
    (kernel, principal)
}

fn object(pairs: &[(&str, Value)]) -> Value {
    let mut value = Value::object();
    for (key, item) in pairs {
        value.insert(*key, item.clone());
    }
    value
}

fn fields() -> Value {
    object(&[("标题", Value::String("授权矩阵".to_string()))])
}

#[test]
fn kb_只写令牌可写不可读() {
    let (mut kernel, who) = setup(&["auth", "kb:write"], "write-only");

    let inserted = dispatch(
        &mut kernel,
        who,
        "kb.insert",
        object(&[
            ("namespace", Value::String("只写".to_string())),
            ("schema", Value::String("授权记录".to_string())),
            ("fields", fields()),
        ]),
    )
    .expect("只写令牌应当能 insert");
    let record = inserted.get("record_id").and_then(Value::as_str).expect("应返回记录号");

    dispatch(
        &mut kernel,
        who,
        "kb.update",
        object(&[
            ("namespace", Value::String("只写".to_string())),
            ("record_id", Value::String(record.to_string())),
            ("fields", fields()),
        ]),
    )
    .expect("只写令牌应当能 update");

    dispatch(
        &mut kernel,
        who,
        "kb.delete",
        object(&[
            ("namespace", Value::String("只写".to_string())),
            ("record_id", Value::String(record.to_string())),
        ]),
    )
    .expect("只写令牌应当能 delete");

    let query = dispatch(
        &mut kernel,
        who,
        "kb.query",
        object(&[("namespace", Value::String("只写".to_string()))]),
    )
    .expect_err("只写令牌不得读");
    assert_eq!(query.code, ApiErrorCode::NoScope, "实际：{query:?}");

    let export = dispatch(
        &mut kernel,
        who,
        "kb.export",
        object(&[("namespace", Value::String("只写".to_string()))]),
    )
    .expect_err("只写令牌不得导出");
    assert_eq!(export.code, ApiErrorCode::NoScope, "实际：{export:?}");
}

#[test]
fn kb_只读令牌可读不可写() {
    let (mut kernel, who) = setup(&["auth", "kb:read"], "read-only");

    let query = dispatch(
        &mut kernel,
        who,
        "kb.query",
        object(&[("namespace", Value::String("只读".to_string()))]),
    )
    .expect("只读令牌应当能 query");
    assert!(
        query.as_array().map_or(false, |values: &[Value]| values.is_empty()),
        "空命名空间应返回空数组：{query:?}"
    );

    let export = dispatch(
        &mut kernel,
        who,
        "kb.export",
        object(&[("namespace", Value::String("只读".to_string()))]),
    )
    .expect("只读令牌应当能 export");
    assert!(export.get("count").and_then(Value::as_i64).is_some(), "应返回导出条数");

    let insert = dispatch(
        &mut kernel,
        who,
        "kb.insert",
        object(&[
            ("namespace", Value::String("只读".to_string())),
            ("schema", Value::String("授权记录".to_string())),
            ("fields", fields()),
        ]),
    )
    .expect_err("只读令牌不得写");
    assert_eq!(insert.code, ApiErrorCode::NoScope, "实际：{insert:?}");

    let update = dispatch(
        &mut kernel,
        who,
        "kb.update",
        object(&[
            ("namespace", Value::String("只读".to_string())),
            ("record_id", Value::String("R-0".to_string())),
            ("fields", fields()),
        ]),
    )
    .expect_err("只读令牌不得更新");
    assert_eq!(update.code, ApiErrorCode::NoScope, "实际：{update:?}");

    let delete = dispatch(
        &mut kernel,
        who,
        "kb.delete",
        object(&[
            ("namespace", Value::String("只读".to_string())),
            ("record_id", Value::String("R-0".to_string())),
        ]),
    )
    .expect_err("只读令牌不得删除");
    assert_eq!(delete.code, ApiErrorCode::NoScope, "实际：{delete:?}");
}
