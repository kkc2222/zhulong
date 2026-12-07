//! 规则 ③ 第三方依赖白名单（CI 作业 `check-deps` 的唯一检查实现）。
//!
//! 设计 §8 / 裁定 D-37、D-45：`Cargo.lock` 中带 `source =` 的包只允许落在
//! `cargo tree -p wasmi --target all` 或 `cargo tree -p boa_engine --target all`
//! 两枚显式闭包内；闭包之外一律失败。本文件把该检查做成纯函数 + 本地可跑的
//! 集成测试，CI 直接调用本测试二进制，不再用「见到任何 source = 就失败」的
//! 内联 grep。包名逐条列出，禁止前缀或通配放行。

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

/// boa_engine 0.22.0（关闭默认特性）的 normal/build 依赖闭包包名（D-44）。
/// 依据 `cargo tree -p boa_engine --target all` 实测，逐包名抄录，禁用前缀/通配；
/// 其中 18 个包名与 wasmi 闭包相交，交集不影响并集判定。
const BOA_CLOSURE: &[&str] = &[
    "aligned-vec",
    "allocator-api2",
    "arrayvec",
    "async-channel",
    "autocfg",
    "bitflags",
    "boa_ast",
    "boa_engine",
    "boa_gc",
    "boa_interner",
    "boa_macros",
    "boa_parser",
    "boa_string",
    "bytemuck",
    "bytemuck_derive",
    "cfg-if",
    "chacha20",
    "concurrent-queue",
    "cow-utils",
    "cpufeatures",
    "crossbeam-utils",
    "dashmap",
    "deranged",
    "displaydoc",
    "dynify",
    "dynify-macros",
    "either",
    "equator",
    "equator-macro",
    "equivalent",
    "event-listener",
    "event-listener-strategy",
    "fast-float2",
    "fastrand",
    "fixedbitset",
    "foldhash",
    "futures-concurrency",
    "futures-core",
    "futures-io",
    "futures-lite",
    "getrandom",
    "hashbrown",
    "heck",
    "icu_collections",
    "icu_locale_core",
    "icu_normalizer",
    "icu_normalizer_data",
    "icu_properties",
    "icu_properties_data",
    "icu_provider",
    "indexmap",
    "intrusive-collections",
    "itertools",
    "itoa",
    "libc",
    "litemap",
    "lock_api",
    "memchr",
    "num-bigint",
    "num-conv",
    "num-integer",
    "num-traits",
    "num_enum",
    "num_enum_derive",
    "num_threads",
    "once_cell",
    "oneshot",
    "parking",
    "parking_lot_core",
    "pastey",
    "phf",
    "phf_generator",
    "phf_macros",
    "phf_shared",
    "pin-project",
    "pin-project-internal",
    "pin-project-lite",
    "portable-atomic",
    // 设计 §3.2 抄录为 potential-utf；真实 crates.io 包名为下划线形式，按实测修正。
    "potential_utf",
    "powerfmt",
    "proc-macro-crate",
    "proc-macro2",
    "quote",
    "r-efi",
    "rand",
    "rand_core",
    "redox_syscall",
    "regress",
    "rustc-hash",
    "rustversion",
    "ryu-js",
    "scopeguard",
    "serde",
    "serde_core",
    "serde_derive",
    "serde_json",
    "siphasher",
    "small_btree",
    "smallvec",
    "stable_deref_trait",
    "static_assertions",
    "strum",
    "strum_macros",
    "syn",
    "synstructure",
    "tag_ptr",
    "tap",
    "thin-vec",
    "thiserror",
    "thiserror-impl",
    "time",
    "time-core",
    "time-macros",
    "tinystr",
    "toml_datetime",
    "toml_edit",
    "toml_parser",
    "unicode-ident",
    "utf16_iter",
    "utf8_iter",
    "utf_types",
    "windows-link",
    "winnow",
    "write16",
    "writeable",
    "yoke",
    "yoke-derive",
    "zerofrom",
    "zerofrom-derive",
    "zerotrie",
    "zerovec",
    "zerovec-derive",
    "zmij",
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
        .filter(|name| {
            !WASMI_CLOSURE.contains(&name.as_str()) && !BOA_CLOSURE.contains(&name.as_str())
        })
        .collect()
}

fn repo_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("应当能定位到仓库根")
}

#[test]
fn 真实依赖锁只含双闭包白名单包() {
    let lock = std::fs::read_to_string(repo_root().join("Cargo.lock"))
        .expect("应当能读到仓库根的 Cargo.lock");
    let names = sourced_packages(&lock);
    let wasmi_hits = names.iter().filter(|name| WASMI_CLOSURE.contains(&name.as_str())).count();
    let boa_hits = names.iter().filter(|name| BOA_CLOSURE.contains(&name.as_str())).count();
    assert!(wasmi_hits >= 41, "wasmi 闭包命中不得少于基线 41 条目：{wasmi_hits}");
    assert!(boa_hits >= 1, "boa 闭包必须命中：{boa_hits}");
    // 两闭包有交集且同一包名可能有多个版本（锁文件允许重复），因此不能把两个
    // 命中数直接相加；用并集命中数验证「每一行 source= 都归入两闭包之一」。
    let union_hits = names
        .iter()
        .filter(|name| {
            WASMI_CLOSURE.contains(&name.as_str()) || BOA_CLOSURE.contains(&name.as_str())
        })
        .count();
    assert_eq!(
        names.len(),
        union_hits,
        "每一行 source= 必须归入两闭包之一，实测总数 {}，并集命中 {}；分闭包为 wasmi {wasmi_hits} + boa {boa_hits}",
        names.len(),
        union_hits
    );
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
