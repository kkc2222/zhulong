//! 第三组端到端：显式装配回退链后交给冻结的 `Page::load` 布局与绘制。
//!
//! 默认 `resolve_text_engine` 全程不装配链：这里用 `resolve_text_engine(Some(路径))`
//! 断言单字体行为逐值冻结，用 `Page::load(html, viewport, &chain)` 验证调用方
//! 显式装配的唯一入口（主理人裁定 Q-G3-8 / 设计 D-98）。

#![forbid(unsafe_code)]

#[path = "../../zl-text/tests/support/g3_fixture.rs"]
#[allow(dead_code)]
mod g3_fixture;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use zl_engine::{Page, Viewport};
use zl_text::{FontFallbackChain, SharedTextEngine, TrueTypeFont};
use zhulong::{load_font, resolve_text_engine};

const ROOT: &str = env!("CARGO_MANIFEST_DIR");

fn tiny_path() -> PathBuf {
    Path::new(ROOT).join("../zl-text/tests/fixtures/tiny.ttf")
}

fn tiny_engine() -> SharedTextEngine {
    load_font(&tiny_path()).expect("加载冻结夹具")
}

fn cjk_engine() -> SharedTextEngine {
    Arc::new(TrueTypeFont::from_bytes(g3_fixture::build_cjk()).expect("加载 Tiny-CJK 夹具")) as SharedTextEngine
}

fn viewport() -> Viewport {
    Viewport { width: 800.0, height: 600.0 }
}

#[test]
fn page_load_accepts_explicit_chain_and_changes_cjk_rendering() {
    let tiny = tiny_engine();
    let chain = FontFallbackChain::new(vec![Arc::clone(&tiny), cjk_engine()]);
    let html = std::fs::read(Path::new(ROOT).join("../../examples/cjk.html")).expect("读取中文示例页");

    let single = Page::load(&html, viewport(), tiny.as_ref());
    let fallback = Page::load(&html, viewport(), &chain);
    let single_pixels = single.snapshot(tiny.as_ref()).rgba8();
    let fallback_pixels = fallback.snapshot(&chain).rgba8();
    assert_eq!(single_pixels.len(), fallback_pixels.len());
    assert_ne!(single_pixels, fallback_pixels, "中文由次字体补上后整页像素必须变化");
    assert!(fallback_pixels.iter().any(|&byte| byte != 255), "示例页应包含可见内容");
}

#[test]
fn single_element_chain_is_identical_through_the_whole_page_pipeline() {
    let tiny = tiny_engine();
    let chain = FontFallbackChain::new(vec![Arc::clone(&tiny)]);
    for name in ["hello.html", "cjk.html"] {
        let html = std::fs::read(Path::new(ROOT).join("../../examples").join(name)).expect("读取示例页");
        let direct = Page::load(&html, viewport(), tiny.as_ref());
        let wrapped = Page::load(&html, viewport(), &chain);
        assert_eq!(wrapped.snapshot(&chain).rgba8(), direct.snapshot(tiny.as_ref()).rgba8(), "{name} 单元素链端到端零变化");
    }
}

#[test]
fn default_resolve_text_engine_keeps_single_font_behaviour() {
    // 显式给出路径：冻结的解析入口只返回单字体，不自动装配回退链。
    let path = tiny_path();
    let choice = resolve_text_engine(Some(&path)).expect("解析冻结夹具");
    assert_eq!(choice.font_path.as_deref(), Some(path.as_path()));
    assert!(choice.note.is_none());
    assert_eq!(choice.engine.advance("AV", 1000.0), 1850.0);
    assert_eq!(choice.engine.advance("中", 1000.0), 600.0);
    assert_eq!(choice.engine.advance("A中", 1000.0), 1600.0, "未装配链时 A中 不做跨字体回退");

    // 无参数解析仍可调用（机器上装没装字体都不影响这里的签名与类型）。
    let _ = resolve_text_engine(None).expect("默认解析不应失败");
}
