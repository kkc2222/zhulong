//! 规则 ③ 第三方依赖白名单（CI 作业 `check-deps` 的唯一检查实现）。
//!
//! 设计 §8 / 裁定 D-37：`Cargo.lock` 中带 `source =` 的包只允许落在
//! `cargo tree -p wasmi --target all` 的依赖闭包内；闭包之外一律失败。
//! 本文件把该检查做成纯函数 + 本地可跑的集成测试，CI 直接调用本测试二进制，
//! 不再用「见到任何 source = 就失败」的内联 grep（与 wasmi 闭包正面冲突）。

#![forbid(unsafe_code)]

use std::path::Path;

/// wasmi 0.32.3 的 normal/build 依赖闭包包名（依据
/// `cargo tree -p wasmi --target all` 实测，40 个包名 / 41 个锁文件条目）。
/// 显式列出而非按前缀模糊放行：闭包外新增包必须走主理人裁定后改本表。
const WASMI_CLOSURE: &[&str] = &[
    "ahash",
    "arrayvec",
    "autocfg",
    "bumpalo",
    "cfg-if",
    "downcast-rs",
    "getrandom",
    "hashbrown",
    "indexmap-nostd",
    "js-sys",
    "libc",
    "libm",
    "multi-stash",
    "num-derive",
    "num-traits",
    "once_cell",
    "paste",
    "proc-macro2",
    "quote",
    "r-efi",
    "rustversion",
    "serde",
    "serde_core",
    "serde_derive",
    "smallvec",
    "spin",
    "string-interner",
    "syn",
    "unicode-ident",
    "version_check",
    "wasm-bindgen",
    "wasm-bindgen-macro",
    "wasm-bindgen-macro-support",
    "wasm-bindgen-shared",
    "wasmi",
    "wasmi_collections",
    "wasmi_core",
    "wasmparser-nostd",
    "zerocopy",
    "zerocopy-derive",
];

/// 从 `Cargo.lock` 文本中提取所有带 `source =` 的包名（按出现顺序，允许重复）。
fn sourced_packages(lock: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut current: Option<String> = None;
    for line in lock.lines() {
        let trimmed = line.trim();
        if trimmed == "[[package]]" {
            current = None;
        } else if let Some(rest) = trimmed.strip_prefix("name = ") {
            current = Some(rest.trim().trim_matches('"').to_string());
        } else if trimmed.starts_with("source = ") {
            if let Some(name) = current.take() {
                names.push(name);
            }
        }
    }
    names
}

/// 规则 ③ 检查：返回所有落在白名单之外的第三方包名（空集合表示通过）。
fn outside_allowlist(lock: &str) -> Vec<String> {
    sourced_packages(lock)
        .into_iter()
        .filter(|name| !WASMI_CLOSURE.contains(&name.as_str()))
        .collect()
}

fn repo_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("应当能定位到仓库根")
}

#[test]
fn 真实依赖锁只含_wasmi_闭包白名单包() {
    let lock = std::fs::read_to_string(repo_root().join("Cargo.lock"))
        .expect("应当能读到仓库根的 Cargo.lock");
    let names = sourced_packages(&lock);
    assert_eq!(names.len(), 41, "wasmi 闭包当前应锁定 41 个来源条目：{names:?}");
    let outside = outside_allowlist(&lock);
    assert!(outside.is_empty(), "白名单外第三方依赖必须拦截：{outside:?}");
}

#[test]
fn 白名单外的假包名被拦截() {
    let fake = r#"
[[package]]
name = "some-unapproved-crate"
version = "1.0.0"
source = "registry+https://github.com/rust-lang/crates.io-index"
"#;
    let outside = outside_allowlist(fake);
    assert_eq!(
        outside,
        vec!["some-unapproved-crate".to_string()],
        "闭包外假包必须被拒并精确定位包名：{outside:?}"
    );
    // 白名单内包 + 闭包外假包混合时也不能被白名单包掩盖。
    let mixed = format!(
        "[[package]]\nname = \"wasmi\"\nversion = \"0.32.3\"\nsource = \"registry+x\"\n{fake}"
    );
    assert_eq!(outside_allowlist(&mixed), vec!["some-unapproved-crate".to_string()]);
}
