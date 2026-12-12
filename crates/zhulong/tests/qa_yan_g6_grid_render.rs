//! QA 独立对抗向量（批次 1 grid 布局渲染，爱德华）：grid 页面三类变更的
//! 增量/全量 rgba8 逐字节对照 + 未声明 grid 页面的样式序列化冻结。
//!
//! 纪律：夹具自造，不复用工程师 `eng_g6_grid_render.rs`；只用内存画布 snapshot().rgba8()，
//! 不落盘、不新增/更新 PNG；期望按 docs/28-grid-design.md §8/§12.2 冻结口径。

#![forbid(unsafe_code)]

use zl_css::Display;
use zl_engine::{NodeKind, Page, Viewport};
use zl_json::Value;
use zl_text::BitmapFont;

const GRID_HTML: &str = "<body style='margin:0'><div style='display:grid;width:312px;gap:6px;\
    grid-template-columns:100px 100px 100px;grid-template-rows:18px 18px'>\
    <div id='k1'><span id='word'>甲</span></div><div id='k2'>乙</div><div id='k3'>丙</div>\
    <div id='k4'>丁</div><div id='k5'>戊</div><div id='k6'>己</div></div></body>";

fn grid_page() -> Page {
    Page::load(GRID_HTML.as_bytes(), Viewport { width: 420.0, height: 260.0 }, &BitmapFont)
}

fn node_id(page: &Page, id: &str) -> zl_engine::NodeId {
    let dom = page.dom();
    dom.descendants(dom.document())
        .find(|&n| dom.id(n) == Some(id))
        .unwrap_or_else(|| panic!("QA 夹具缺少 #{id}"))
}

/// 同一份 grid 页面、同一变更：增量与全量的 dump/content_size/rgba8 必须逐字节相同。
fn assert_incremental_equals_full(mutate: impl Fn(&mut Page)) {
    let mut inc = grid_page();
    let mut full = grid_page();
    mutate(&mut inc);
    mutate(&mut full);
    inc.relayout_dirty(&BitmapFont);
    full.relayout(&BitmapFont);
    assert_eq!(inc.layout().dump(), full.layout().dump(), "dump 须逐字节相同");
    assert_eq!(inc.content_size(), full.content_size(), "content_size 须相同");
    let want = full.snapshot(&BitmapFont).rgba8();
    let got = inc.snapshot(&BitmapFont).rgba8();
    if let Some(idx) = got.iter().zip(want.iter()).position(|(a, b)| a != b) {
        panic!("首个像素差异在字节 {idx}：增量 {} vs 全量 {}", got[idx], want[idx]);
    }
    assert_eq!(got, want, "grid 页面增量与全量 rgba8 须逐字节相同");
}

#[test]
fn qa_yan_g6_改文本增量与全量像素逐字节相同() {
    assert_incremental_equals_full(|p| {
        let n = node_id(p, "word");
        p.dom_mut().set_text(n, "甲乙丙丁戊".into());
    });
}

#[test]
fn qa_yan_g6_改样式增量与全量像素逐字节相同() {
    assert_incremental_equals_full(|p| {
        let n = node_id(p, "k3");
        p.dom_mut().set_attr(n, "style", "grid-column:1 / span 2;height:16px".into());
    });
}

#[test]
fn qa_yan_g6_插删节点增量与全量像素逐字节相同() {
    assert_incremental_equals_full(|p| {
        let host = node_id(p, "k1");
        let extra = p.dom_mut().alloc(NodeKind::Text("插入".into()));
        p.dom_mut().append(host, extra);
        let gone = node_id(p, "k6");
        p.dom_mut().detach(gone);
    });
}

#[test]
fn qa_yan_g6_grid页面快照幂等() {
    let p = grid_page();
    let a = p.snapshot(&BitmapFont).rgba8();
    let b = p.snapshot(&BitmapFont).rgba8();
    assert_eq!(a, b, "同一 grid 页面两次快照须逐字节相同");
    assert!(!a.is_empty(), "grid 页面应产出非空像素");
}

#[test]
fn qa_yan_g6_to_json既有键零变_display新值可接受() {
    // X-2 退路：Style::to_json 不加键（38 键不变）；display 键为 grid 时输出新值。
    let html = "<body><div id='g' style='display:grid'></div><div id='b' style='display:block'></div></body>";
    let p = Page::load(html.as_bytes(), Viewport { width: 800.0, height: 600.0 }, &BitmapFont);
    let dom = p.dom();
    let g = dom.descendants(dom.document()).find(|&n| dom.id(n) == Some("g")).unwrap();
    let b = dom.descendants(dom.document()).find(|&n| dom.id(n) == Some("b")).unwrap();
    let jg = p.styles().get(g).unwrap().to_json();
    let jb = p.styles().get(b).unwrap().to_json();
    let keys: Vec<&str> = jg.as_object().unwrap().iter().map(|(k, _)| k.as_str()).collect();
    assert_eq!(keys.len(), 38, "to_json 顶层键须仍为 38：{keys:?}");
    assert_eq!(keys, jb.as_object().unwrap().iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>(), "grid 与 block 键集相同（无新增）");
    assert_eq!(jg.get("display").and_then(Value::as_str), Some("Grid"), "display 新值为既有键新值");
    assert_eq!(jb.get("display").and_then(Value::as_str), Some("Block"), "既有 block 值不变");
    // grid 声明不应让 to_json 冒出 grid_template_* 新键（X-2 退路）。
    assert!(jg.get("grid_template_columns").is_none(), "不得新增 grid_template_columns 键");
    let _ = Display::InlineGrid;
}
