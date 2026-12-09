//! 第一组红线守门（C1–C7）：依赖、unsafe 白名单、中文纪律与冻结类型锚点。
//! 这里只做可静态判定的事实；`git diff` 层面的零 diff 由 QA 结项时复核。

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(rel: &str) -> String {
    std::fs::read_to_string(repo_root().join(rel))
        .unwrap_or_else(|e| panic!("读取 {rel} 失败：{e}"))
}

#[test]
fn c2_cargo_lock_source行数与依赖闭包冻结() {
    let lock = read("Cargo.lock");
    let count = lock.lines().filter(|line| line.starts_with("source = ")).count();
    assert_eq!(count, 157, "Cargo.lock 的 source 行数必须仍为 157");
    assert!(read("crates/zl-wasm/Cargo.toml").contains("wasmi = \"=0.32.3\""), "存量闭包版本不变");
    assert!(read("crates/zl-js-boa/Cargo.toml").contains("boa_engine = { version = \"=0.22.0\""), "存量闭包版本不变");
}

#[test]
fn c1_unsafe白名单外零命中() {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).expect("遍历 crates") {
            let path = entry.expect("目录项").path();
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().and_then(|s| s.to_str()) == Some("rs") {
                out.push(path);
            }
        }
    }
    let mut files = Vec::new();
    walk(&repo_root().join("crates"), &mut files);
    let root = repo_root();
    for path in files {
        let rel = path.strip_prefix(&root).expect("仓库内路径").to_string_lossy().replace('\\', "/");
        if rel == "crates/zl-platform/src/win32.rs" || rel == "crates/zl-platform/src/schannel.rs" {
            continue;
        }
        if !rel.contains("/src/") {
            // 测试夹具里的 unsafe 字符串是守门器自身的输入，不属于内核源码。
            continue;
        }
        let code = std::fs::read_to_string(&path).expect("读取源码");
        for line in code.lines() {
            let trimmed = line.trim_start();
            if trimmed.starts_with("//") {
                continue;
            }
            let bytes = line.as_bytes();
            let mut at = 0usize;
            while let Some(i) = line[at..].find("unsafe") {
                let pos = at + i;
                let after = bytes.get(pos + 6).copied();
                let is_word = !after.is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_');
                if is_word {
                    panic!("{rel} 出现白名单外 unsafe：{line}");
                }
                at = pos + 6;
            }
        }
    }

    let win32 = read("crates/zl-platform/src/win32.rs");
    let schannel = read("crates/zl-platform/src/schannel.rs");
    assert_eq!(win32.matches("// SAFETY:").count(), 25, "win32.rs 安全说明 25 处");
    assert_eq!(schannel.matches("// SAFETY:").count(), 14, "schannel.rs 安全说明 14 处");
}

#[test]
fn c1_核心crate根部禁用unsafe() {
    for rel in [
        "crates/zl-css/src/lib.rs",
        "crates/zl-layout/src/lib.rs",
        "crates/zl-paint/src/lib.rs",
        "crates/zl-engine/src/lib.rs",
    ] {
        let code = read(rel);
        assert!(code.starts_with("#![forbid(unsafe_code)]"), "{rel} 根部属性不得改动");
    }
}

#[test]
fn c3_冻结类型锚点未漂移() {
    let timeline = read("crates/zl-task/src/timeline.rs");
    let start = timeline.find("pub enum TimelineKind {").expect("TimelineKind");
    let end = timeline[start..].find("\n}").expect("枚举结束");
    let block = &timeline[start..start + end];
    let variants: Vec<&str> = block.lines()
        .map(str::trim)
        .filter(|line| line.chars().next().is_some_and(|c| c.is_ascii_uppercase()))
        .collect();
    assert_eq!(variants.len(), 11, "TimelineKind 必须仍为 11 个变体：{variants:?}");

    let step = read("crates/zl-task/src/step.rs");
    let start = step.find("LayoutDependency {").expect("LayoutDependency");
    let end = step[start..].find("    },").expect("字段块结束");
    let fields: Vec<&str> = step[start..start + end]
        .lines()
        .map(str::trim)
        .filter(|line| line.ends_with(',') && !line.starts_with("///") && line.contains(':'))
        .collect();
    assert_eq!(fields.len(), 3, "LayoutDependency 必须仍为三字段：{fields:?}");

    let schema = read("crates/zl-semantic/SCHEMA.md");
    assert!(schema.contains("语义快照"), "SCHEMA.md 真相源仍在");
}

#[test]
fn c5_本轮新增源码无占位标记() {
    for rel in [
        "crates/zl-layout/src/table.rs",
        "crates/zl-layout/tests/qa_l1_table_geometry.rs",
        "crates/zl-layout/tests/qa_l1_flex.rs",
        "crates/zhulong/tests/qa_l1_scroll.rs",
    ] {
        let code = read(rel);
        assert!(!code.contains("TODO") && !code.contains("todo!()"), "{rel} 不得残留占位");
    }
}
