//! P02 的验收：`zhulong` 命名空间里的字体接口没有因为分层而消失。
//!
//! 字体的**发现**搬到了平台层（`zl-platform::font`）、字体的**加载与错误
//! 分类**搬到了文本层（`zl-text::font`），但旧调用点必须**一行不改**就能
//! 继续用——这里用编译期断言把这件事钉住。

use std::path::{Path, PathBuf};

use zhulong::{load_font_detailed, system_font_dirs, FontLoadError, FONT_CANDIDATES};

#[test]
fn zhulong_命名空间仍然有字体接口() {
    // 目录表：签名不变（`Vec<PathBuf>`）。
    let dirs: Vec<PathBuf> = system_font_dirs();
    for dir in &dirs {
        assert!(!dir.as_os_str().is_empty(), "目录不该是空串");
    }
    // 候选表：签名不变（`&[&str]`）。
    let candidates: &[&str] = FONT_CANDIDATES;
    assert!(!candidates.is_empty(), "候选表不该是空的");
    // 错误类型与加载函数：签名不变。
    let error = match load_font_detailed(Path::new("不存在的字体.ttf")) {
        Ok(_) => panic!("这个文件应当加载失败"),
        Err(error) => error,
    };
    assert!(matches!(error, FontLoadError::NotFound { .. }), "实际是：{error}");
    assert!(error.is_not_found(), "实际是：{error}");
}

#[test]
fn zhulong_里不再有平台分支() {
    // P02 的验收第 ⑧ 条：平台分支只允许出现在平台层
    // （架构 §3.4.6 第 2 条）。
    let source = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("src/lib.rs"),
    )
    .expect("应当能读到自己");
    for (index, line) in source.lines().enumerate() {
        assert!(
            !line.contains("cfg(target_os"),
            "zhulong/src/lib.rs:{} 还有平台分支：{line}",
            index + 1
        );
    }
}
