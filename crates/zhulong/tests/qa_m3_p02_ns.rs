//! P02 的第二条腿：**`zhulong` 命名空间里的四个字体接口还在不在**。
//!
//! 规格（架构 §7.10 P02 行第 ①⑦ 条 + 验收条）：
//!
//! - `FontLoadError` 与 `load_font_detailed` 从 `zhulong` 移进 `zl-text/src/font.rs`，
//!   `zhulong` 用 `pub use` 再导出 → **旧调用点零改动**；
//! - `zhulong::system_font_dirs()` 与 `FONT_CANDIDATES` 迁到 `zl-platform::font`，
//!   `zhulong` 再导出（调用点与签名不变）；
//! - 验收要求「四个接口仍可从 `zhulong` 命名空间访问（**编译期断言**）」。
//!
//! 这四条只能从 `zhulong` 自己的命名空间访问（`zl-platform` 不能反向依赖
//! `zhulong`），所以单独一个文件。断言分两层：
//!
//! 1. **编译期**：把四个接口按期望的类型签���绑定一次——签名变了就编译不过；
//! 2. **运行期**：再验一次行为，确保「能编译」不等于「还是同一个东西」。
//!
//! 本文件不含平台分支（护栏规则 ②）。

use std::path::{Path, PathBuf};

use zl_text::SharedTextEngine;

/// `zhulong::system_font_dirs()` 的签名：`() -> Vec<PathBuf>`。
#[test]
fn system_font_dirs_仍在_zhulong_命名空间() {
    let dirs: Vec<PathBuf> = zhulong::system_font_dirs();
    // 与平台层是同一份实现：结果应当完全一致。
    assert_eq!(
        dirs,
        zl_platform::font::system_font_dirs(),
        "zhulong 再导出的应当就是平台层那一份"
    );
}

/// `zhulong::FONT_CANDIDATES` 的签名与内容。
#[test]
fn font_candidates_仍在_zhulong_命名空间() {
    let candidates: &[&str] = zhulong::FONT_CANDIDATES;
    assert_eq!(
        candidates,
        zl_platform::font::FONT_CANDIDATES,
        "zhulong 再导出的应当就是平台层那一份"
    );
    assert!(!candidates.is_empty(), "候选表不该是空的");
    assert!(
        candidates.iter().all(|name| !name.is_empty()),
        "候选表里不该有空文件名：{candidates:?}"
    );
}

/// `zhulong::FontLoadError` 的签名：与 `zl_text::FontLoadError` 是**同一个类型**。
#[test]
fn font_load_error_仍在_zhulong_命名空间() {
    // 编译期：两个类型可以互相赋值 ⇒ 是同一个类型。
    let error = zhulong::FontLoadError::NotFound {
        path: PathBuf::from("/tmp/不存在的字体.ttf"),
        message: "测试".to_string(),
    };
    let as_text: zl_text::FontLoadError = error.clone();
    let back: zhulong::FontLoadError = as_text;
    assert!(matches!(back, zhulong::FontLoadError::NotFound { .. }));
    assert_eq!(back.to_string(), error.to_string());
}

/// `zhulong::load_font_detailed` 的签名：`(&Path) -> Result<SharedTextEngine, FontLoadError>`。
#[test]
fn load_font_detailed_仍在_zhulong_命名空间() {
    // 编译期：函数指针的期望类型写死，签名变了就编译不过。
    let loader: fn(&Path) -> Result<SharedTextEngine, zhulong::FontLoadError> = zhulong::load_font_detailed;
    // 运行期：三类错误仍能区分。
    let error = loader(Path::new("根本没有这个文件.ttf")).err().expect("读不到应当失败");
    assert!(
        matches!(error, zhulong::FontLoadError::NotFound { .. }),
        "读不到应当是 NotFound，实际是：{error}"
    );
    assert!(error.is_not_found(), "is_not_found 应当为真：{error}");
}

/// P02 的验收条：**`zhulong/src/lib.rs` 全文无平台分支**。
///
/// 这里按护栏规则 ② 的口径反查——`cfg(target_os…)` / `cfg(windows)` /
/// `cfg(unix)` / `cfg(target_family…)` 都不该出现在上层 crate 里。
#[test]
fn zhulong_源文件里不再有平台分支() {
    let source = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join("lib.rs"),
    )
    .expect("应当能读 zhulong/src/lib.rs");
    for marker in [
        "cfg(target_os",
        "cfg(windows)",
        "cfg(unix)",
        "cfg(target_family",
    ] {
        assert!(
            !source.contains(marker),
            "zhulong/src/lib.rs 里不该出现平台分支 {marker}"
        );
    }
}
