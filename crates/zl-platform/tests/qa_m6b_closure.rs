//! C3 / M6-19-a QA 独立核对：用 QA 自写的锁文件解析器验证「每一行 `source =`
//! 都落在 wasmi ∪ boa 双闭包内」，并验证**向真实锁文件文本插入白名单外包**
//! 会被白名单精确拦截。闭包清单从工程师的 `deps_allowlist.rs` 源文件现场提取
//! （而非重新抄写），QA 的独立性体现在自写解析器、自写插入向量与精确拦截断言。

#![forbid(unsafe_code)]

use std::path::Path;

/// 仓库根。
fn repo_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("应当能定位到仓库根")
}

/// QA 自写解析器：按 `[[package]]` / `name` / `source` 的相邻关系提取包名。
fn qa_sourced_packages(lock: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut current: Option<String> = None;
    for line in lock.lines() {
        let line = line.trim();
        if line == "[[package]]" {
            current = None;
        } else if let Some(rest) = line.strip_prefix("name = \"") {
            let rest = rest.strip_suffix('"').unwrap_or(rest);
            current = Some(rest.to_string());
        } else if line.starts_with("source = \"registry+") {
            if let Some(name) = current.take() {
                names.push(name);
            }
        }
    }
    names
}

/// 从护栏测试源码中提取两个闭包的显式包名清单（逐字引号内容）。
fn qa_extract_closure(source: &str, marker: &str) -> Vec<String> {
    let start = source
        .find(marker)
        .unwrap_or_else(|| panic!("护栏源码中应当能找到 {marker}"));
    let body = &source[start..];
    let end = body.find("];").unwrap_or_else(|| panic!("{marker} 应当以 ]; 结束"));
    let body = &body[..end];
    // 逐对扫描 ASCII 引号，取其中的字面内容；注释行不含引号，自然跳过。
    let mut names = Vec::new();
    let mut rest = body;
    while let Some(open) = rest.find('"') {
        let after = &rest[open + 1..];
        match after.find('"') {
            Some(close) => {
                names.push(after[..close].to_string());
                rest = &after[close + 1..];
            }
            None => break,
        }
    }
    names
}

#[test]
fn qa_独立解析真实锁文件全部落在双闭包内() {
    let guard_source =
        std::fs::read_to_string(repo_root().join("crates/zl-platform/tests/deps_allowlist.rs"))
            .expect("应当能读到护栏测试源码");
    let wasmi = qa_extract_closure(&guard_source, "const WASMI_CLOSURE");
    let boa = qa_extract_closure(&guard_source, "const BOA_CLOSURE");
    assert_eq!(wasmi.len(), 40, "wasmi 闭包包名数必须与登记一致");
    assert_eq!(boa.len(), 133, "boa 闭包包名数必须与设计 §3.2 一致");
    assert!(
        !wasmi.iter().any(|name| name.contains('*')) && !boa.iter().any(|name| name.contains('*')),
        "闭包清单不得包含通配符"
    );

    let lock = std::fs::read_to_string(repo_root().join("Cargo.lock")).expect("应当能读到锁文件");
    let names = qa_sourced_packages(&lock);
    assert!(names.len() >= 155, "锁文件 source= 条目不得少于本轮实测下限：{}", names.len());
    let outside: Vec<&String> = names
        .iter()
        .filter(|name| !wasmi.iter().any(|w| w == *name) && !boa.iter().any(|b| b == *name))
        .collect();
    assert!(outside.is_empty(), "QA 独立解析发现白名单外包：{outside:?}");
}

#[test]
fn qa_向真实锁文本插入白名单外包被精确拦截() {
    let guard_source =
        std::fs::read_to_string(repo_root().join("crates/zl-platform/tests/deps_allowlist.rs"))
            .expect("应当能读到护栏测试源码");
    let wasmi = qa_extract_closure(&guard_source, "const WASMI_CLOSURE");
    let boa = qa_extract_closure(&guard_source, "const BOA_CLOSURE");
    let lock = std::fs::read_to_string(repo_root().join("Cargo.lock")).expect("应当能读到锁文件");

    // 向量一：在真实锁文件文本后追加一个白名单外的假包，必须被点名。
    let poisoned = format!(
        "{lock}\n[[package]]\nname = \"qa-fake-crate-m6b\"\nversion = \"9.9.9\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\nchecksum = \"deadbeef\"\n"
    );
    let names = qa_sourced_packages(&poisoned);
    let outside: Vec<String> = names
        .iter()
        .filter(|name| !wasmi.iter().any(|w| w == *name) && !boa.iter().any(|b| b == *name))
        .cloned()
        .collect();
    assert_eq!(outside, vec!["qa-fake-crate-m6b".to_string()], "假包必须被精确报出");

    // 向量二：假包夹在两个真包中间也不能漏检。
    let sandwich = format!(
        "{lock}\n[[package]]\nname = \"wasmi\"\nversion = \"0.32.3\"\nsource = \"registry+x\"\n\n[[package]]\nname = \"qa-fake-crate-m6b\"\nversion = \"9.9.9\"\nsource = \"registry+x\"\n\n[[package]]\nname = \"boa_engine\"\nversion = \"0.22.0\"\nsource = \"registry+x\"\n"
    );
    let names = qa_sourced_packages(&sandwich);
    let outside: Vec<String> = names
        .iter()
        .filter(|name| !wasmi.iter().any(|w| w == *name) && !boa.iter().any(|b| b == *name))
        .cloned()
        .collect();
    assert_eq!(outside, vec!["qa-fake-crate-m6b".to_string()], "三明治夹层假包必须被精确报出");
}
