//! QA（严过关）第三组端到端独立验证：默认不装配链（C8 / Q-G3-8 / D-98）。
//!
//! 自造中文页面（不同于工程师的 `qa_g3_incremental`），断言：
//! ① 造好多字体链但不传给 Page 时，`resolve_text_engine` 默认路径输出与单字体基线逐字节一致；
//! ② 只有 `Page::load(html, vp, &chain)` 显式装配才改变中文页像素；
//! ③ 单元素链端到端零变化。

#![forbid(unsafe_code)]

#[path = "../../zl-text/tests/support/qa_yan_g3_fixture.rs"]
#[allow(dead_code)]
mod yan;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use zl_engine::{Page, Viewport};
use zl_text::{FontFallbackChain, SharedTextEngine, TrueTypeFont};
use zhulong::{load_font, resolve_text_engine};

const ROOT: &str = env!("CARGO_MANIFEST_DIR");

/// QA 自造页面：中英混排、不同字号与样式，独立于 examples/cjk.html。
const MY_PAGE_HTML: &str = "<!DOCTYPE html><html lang=\"zh-CN\"><head><meta charset=\"utf-8\"><style>
html { background: #ffffff; }
body { margin: 0; font-size: 24px; color: #123456; }
div { padding: 10px 14px; }
.big { font-size: 40px; color: #101010; }
</style></head><body>
<div>天地玄黄，宇宙洪荒。</div>
<div>ABC 中文测试 def</div>
<div class=\"big\">龙烛照夜，字行天下。</div>
</body></html>";
const MY_PAGE: &[u8] = MY_PAGE_HTML.as_bytes();

fn tiny_path() -> PathBuf {
    Path::new(ROOT).join("../zl-text/tests/fixtures/tiny.ttf")
}

fn tiny_engine() -> SharedTextEngine {
    load_font(&tiny_path()).expect("加载冻结 tiny.ttf")
}

fn my_han() -> SharedTextEngine {
    Arc::new(TrueTypeFont::from_bytes(yan::build_han_y()).expect("加载自造 Yan-Han")) as SharedTextEngine
}

fn viewport() -> Viewport {
    Viewport { width: 480.0, height: 360.0 }
}

#[test]
fn default_resolve_engine_ignores_existing_chain_and_matches_single_font_byte_for_byte() {
    // 造好多字体链，但**不**传给 Page；默认解析入口仍只返回单字体。
    let _unused_chain = FontFallbackChain::new(vec![tiny_engine(), my_han()]);
    let path = tiny_path();
    let choice = resolve_text_engine(Some(&path)).expect("解析冻结夹具");
    assert_eq!(choice.font_path.as_deref(), Some(path.as_path()));
    assert!(choice.note.is_none());
    // 默认路径未装配链：A中 不做跨字体回退（A=1000 + 中=.notdef 600）。
    assert_eq!(choice.engine.advance("AV", 1000.0), 1850.0);
    assert_eq!(choice.engine.advance("中", 1000.0), 600.0);
    assert_eq!(choice.engine.advance("A中", 1000.0), 1600.0);

    // 同一页面分别用「默认解析结果」与「直接单字体」绘制：逐字节一致。
    let a = Page::load(MY_PAGE, viewport(), choice.engine.as_ref()).snapshot(choice.engine.as_ref()).rgba8();
    let tiny = tiny_engine();
    let b = Page::load(MY_PAGE, viewport(), tiny.as_ref()).snapshot(tiny.as_ref()).rgba8();
    assert_eq!(a, b, "默认路径输出必须与单字体基线逐字节一致");
    assert!(a.iter().any(|&v| v != 255), "示例页应有可见内容");
}

#[test]
fn explicit_chain_changes_my_cjk_page_pixels() {
    let tiny = tiny_engine();
    let chain = FontFallbackChain::new(vec![Arc::clone(&tiny), my_han()]);
    let single = Page::load(MY_PAGE, viewport(), tiny.as_ref()).snapshot(tiny.as_ref()).rgba8();
    let fallback = Page::load(MY_PAGE, viewport(), &chain).snapshot(&chain).rgba8();
    assert_eq!(single.len(), fallback.len());
    assert_ne!(single, fallback, "显式装配链后中文由次字体补上，整页像素必须变化");
}

#[test]
fn single_element_chain_is_identical_through_my_page_pipeline() {
    let tiny = tiny_engine();
    let chain = FontFallbackChain::new(vec![Arc::clone(&tiny)]);
    let simple = "<!DOCTYPE html><html><body><p>A V 中 a</p></body></html>";
    for page in [MY_PAGE, simple.as_bytes()] {
        let direct = Page::load(page, viewport(), tiny.as_ref()).snapshot(tiny.as_ref()).rgba8();
        let wrapped = Page::load(page, viewport(), &chain).snapshot(&chain).rgba8();
        assert_eq!(wrapped, direct, "单元素链端到端逐字节零变化");
    }
}
