//! 跨平台适配的护栏测试：扫描 `crates/` 下的所有 Rust 源码，
//! 断言它们没有偷偷用上 Windows 专属的东西。
//!
//! 用户明确要求内核要考虑 Linux 与国产操作系统（统信 UOS、麒麟 Kylin、
//! openEuler、Anolis、Deepin 等都是 Linux 内核）的适配，所以这里立一条
//! 自动检查：**除了平台层那一处 Win32 实现，其余代码一律不许出现
//! Windows 专属 API 或盘符路径**。
//!
//! # 检查口径
//!
//! 1. `std::os::windows`、`winapi`、`windows-sys`：一律禁止——
//!    这些是 Windows 专属 API 绑定。
//! 2. `"C:\\`：禁止硬编码的盘符根路径（源码里出现的字面量 `"C:\\`）。
//! 3. **路径分隔符拼接**：某一行里如果出现了路径拼接的调用
//!    （`join(`、`Path::new(`、`PathBuf::from(`、`PathBuf::new(`），
//!    并且这一行的**字符串字面量**里有反斜杠，就是「用反斜杠拼路径」。
//!    注意只看双引号字符串：CSS 转义（`b'\\'`）之类不是路径，不算违规。
//! 4. `.exe`：可以出现在普通字符串里（例如错误提示里提到 `chrome.exe`），
//!    但**不许出现在路径拼接的那一行**——那是「拼一个 Windows 可执行文件路径」。
//!
//! # 豁免
//!
//! - `crates/zl-platform/src/win32.rs`：整个内核里唯一允许出现 `unsafe`
//!   与 Win32 API 的地方（架构 §9.6）。
//! - 本文件自己：它必须写出被禁的字符串才能检查它们。

use std::path::{Path, PathBuf};

/// 允许出现 Windows 专属内容的文件（相对仓库根）。
const EXEMPT: &[&str] = &[
    "crates/zl-platform/src/win32.rs",
    // P06：SChannel / SSPI 的 FFI 实现，与窗口职责分开，独占该文件的 unsafe。
    "crates/zl-platform/src/schannel.rs",
    "crates/zl-platform/tests/cross_platform.rs",
];

/// 路径拼接的调用：出现在这些调用所在的行里，才算「路径拼接上下文」。
const PATH_MARKERS: &[&str] = &["join(", "Path::new(", "PathBuf::from(", "PathBuf::new("];

/// 仓库根目录。
fn repo_root() -> PathBuf {
    // 本文件在 <根>/crates/zl-platform/tests/ 下，往上三层就是仓库根。
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("应当能定位到仓库根")
        .to_path_buf()
}

/// 收集 `crates/` 下所有 `.rs` 文件。
fn collect_sources(root: &Path) -> Vec<PathBuf> {
    let crates_dir = root.join("crates");
    assert!(crates_dir.is_dir(), "仓库里应当有 crates 目录：{}", crates_dir.display());
    let mut out = Vec::new();
    let mut stack = vec![crates_dir];
    while let Some(dir) = stack.pop() {
        let entries = std::fs::read_dir(&dir).unwrap_or_else(|e| panic!("读不了 {}：{e}", dir.display()));
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().map(|ext| ext == "rs").unwrap_or(false) {
                out.push(path);
            }
        }
    }
    out.sort();
    out
}

/// 相对仓库根的路径（用于比对豁免名单）。
fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root).unwrap_or(path).to_string_lossy().replace('\\', "/")
}

/// 取出这一行里所有双引号字符串字面量的内容。
///
/// 只是给护栏测试用的粗糙实现：遇到转义就原样保留反斜杠，
/// 因此字面量里的 `\\` 仍然是两个字符，能被规则 3 抓到。
fn string_literals(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut in_string = false;
    let mut escaped = false;
    for ch in line.chars() {
        if in_string {
            if escaped {
                current.push(ch);
                escaped = false;
            } else if ch == '\\' {
                current.push(ch);
                current.push(ch);
                escaped = true;
            } else if ch == '"' {
                in_string = false;
                out.push(std::mem::take(&mut current));
            } else {
                current.push(ch);
            }
        } else if ch == '"' {
            in_string = true;
            current.clear();
        }
    }
    out
}

/// 是不是路径拼接上下文。
fn is_path_context(line: &str) -> bool {
    PATH_MARKERS.iter().any(|marker| line.contains(marker))
}

/// 检查一个文件，返回问题列表（空列表表示没问题）。
fn check_file(path: &Path, root: &Path) -> Vec<String> {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("读不了 {}：{e}", path.display()));
    let name = relative(root, path);
    let mut problems = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let line_number = index + 1;
        if line.contains("std::os::windows") {
            problems.push(format!("{name}:{line_number} 用了 std::os::windows"));
        }
        if line.contains("winapi") {
            problems.push(format!("{name}:{line_number} 提到了 winapi"));
        }
        if line.contains("windows-sys") {
            problems.push(format!("{name}:{line_number} 提到了 windows-sys"));
        }
        if line.contains("\"C:\\\\") {
            problems.push(format!("{name}:{line_number} 硬编码了盘符路径"));
        }
        if is_path_context(line) {
            for literal in string_literals(line) {
                if literal.contains('\\') {
                    problems.push(format!("{name}:{line_number} 用反斜杠拼了路径：{literal}"));
                }
                if literal.contains(".exe") {
                    problems.push(format!("{name}:{line_number} 在路径里拼了 .exe：{literal}"));
                }
            }
        }
    }
    problems
}

#[test]
fn 源码里没有_windows_专属的东西() {
    let root = repo_root();
    let mut problems = Vec::new();
    for path in collect_sources(&root) {
        let name = relative(&root, &path);
        if EXEMPT.contains(&name.as_str()) {
            continue;
        }
        problems.extend(check_file(&path, &root));
    }
    assert!(
        problems.is_empty(),
        "跨平台护栏：以下代码用了 Windows 专属的东西：\n{}",
        problems.join("\n")
    );
}

#[test]
fn 豁免名单里的文件确实存在() {
    // 免得豁免名单写错了路径，护栏就形同虚设。
    let root = repo_root();
    for name in EXEMPT {
        assert!(root.join(name).is_file(), "豁免文件不存在：{name}");
    }
}
