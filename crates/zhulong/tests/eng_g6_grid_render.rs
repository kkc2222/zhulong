//! 工程师自测（批次 1 grid 布局渲染）：grid 页面三类变更的增量/全量 rgba8 逐字节对照。
//! 只用内存画布（snapshot().rgba8()），不落盘、不新增/更新 PNG 基线；QA 另有独立向量。

#![forbid(unsafe_code)]

use zl_engine::{NodeKind, Page, Viewport};
use zl_text::BitmapFont;

const GRID_HTML: &str = "<body style='margin:0'><div style='display:grid;width:300px;gap:8px;grid-template-columns:100px 100px 100px;grid-template-rows:20px 20px'>\
    <div id='a'><span id='t'>甲</span></div><div id='b'>乙</div><div id='c'>丙</div>\
    <div id='d'>丁</div><div id='e'>戊</div><div id='f'>己</div></div></body>";

fn page() -> Page {
    Page::load(GRID_HTML.as_bytes(), Viewport { width: 400.0, height: 300.0 }, &BitmapFont)
}

fn node_id(page: &Page, id: &str) -> zl_engine::NodeId {
    let dom = page.dom();
    dom.descendants(dom.document())
        .find(|&n| dom.id(n) == Some(id))
        .unwrap_or_else(|| panic!("没有 #{id}"))
}

/// 同一份 grid 页面、同一变更：走增量的页面与走全量的页面 rgba8 必须逐字节相同。
fn assert_rgba_equal(mutate: impl Fn(&mut Page)) {
    let mut incremental = page();
    let mut full = page();

    mutate(&mut incremental);
    mutate(&mut full);

    // 增量侧：只做脏重排；含 grid 节点 ⇒ 安全门整树降级到全量布局。
    incremental.relayout_dirty(&BitmapFont);
    // 全量侧：强制完整重排，作为 oracle。
    full.relayout(&BitmapFont);

    assert_eq!(incremental.layout().dump(), full.layout().dump(), "dump 须逐字节相同");
    assert_eq!(incremental.content_size(), full.content_size(), "内容尺寸须相同");

    let want = full.snapshot(&BitmapFont).rgba8();
    let got = incremental.snapshot(&BitmapFont).rgba8();
    assert_eq!(got, want, "grid 页面增量与全量 rgba8 须逐字节相同");
    // 打印首个差异位置便于定位（相同则不会走到这里）。
    if let Some(idx) = got.iter().zip(want.iter()).position(|(a, b)| a != b) {
        panic!("首个像素差异在字节 {idx}：增量 {} vs 全量 {}", got[idx], want[idx]);
    }
}

/// 改文本：增量与全量 rgba8 逐字节相同。
#[test]
fn grid页面改文本的增量与全量像素相同() {
    assert_rgba_equal(|p| {
        let node = node_id(p, "t");
        p.dom_mut().set_text(node, "甲乙丙丁".into());
    });
}

/// 改 style：增量与全量 rgba8 逐字节相同。
#[test]
fn grid页面改样式的增量与全量像素相同() {
    assert_rgba_equal(|p| {
        let grid = node_id(p, "a");
        p.dom_mut().set_attr(grid, "style", "grid-column:2 / span 2;height:30px".into());
    });
}

/// 插删节点：增量与全量 rgba8 逐字节相同。
#[test]
fn grid页面插删节点的增量与全量像素相同() {
    assert_rgba_equal(|p| {
        let host = node_id(p, "a");
        let extra = p.dom_mut().alloc(NodeKind::Text("插入".into()));
        p.dom_mut().append(host, extra);
        let f = node_id(p, "f");
        p.dom_mut().detach(f);
    });
}

/// grid 页面本身能稳定渲染：同一页面两次快照字节相同（纯函数不变量）。
#[test]
fn grid页面快照两次字节相同() {
    let p = page();
    let a = p.snapshot(&BitmapFont).rgba8();
    let b = p.snapshot(&BitmapFont).rgba8();
    assert_eq!(a, b, "同一内容两次快照须逐字节相同");
    assert!(!a.is_empty(), "grid 页面应产出非空像素");
}
