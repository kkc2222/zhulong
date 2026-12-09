//! QA 独立对抗向量：flex reverse / align-self / R21（L1-F01～F04）。
//! 夹具自造、坐标与工程师样例不同；期望值按 CSS 规范与 PRD 写，不从实现反抄。
//! 重点：D-64 语义用「显式尺寸 + align-self:stretch 仍不拉伸」独立证明，
//!       不复用工程师改过的 qa_m2.rs 夹具。

#![forbid(unsafe_code)]

use zl_css::{compute_styles, AlignSelf};
use zl_dom::{Dom, NodeId};
use zl_geom::Rect;
use zl_layout::{layout_viewport, Fragment, LayoutTree};
use zl_text::BitmapFont;

struct F {
    dom: Dom,
    tree: LayoutTree,
}

fn lay(html: &str) -> F {
    let dom = zl_html::parse(html.as_bytes());
    let styles = compute_styles(&dom, &[], 800.0, 600.0);
    let tree = layout_viewport(&dom, &styles, 800.0, 600.0, &BitmapFont);
    F { dom, tree }
}

impl F {
    fn node(&self, id: &str) -> NodeId {
        self.dom.descendants(self.dom.document()).find(|&n| self.dom.id(n) == Some(id))
            .unwrap_or_else(|| panic!("没有 id={id}：\n{}", self.tree))
    }
    fn frag(&self, id: &str) -> &Fragment {
        let n = self.node(id);
        self.tree.fragments().into_iter().find(|f| f.node == Some(n))
            .unwrap_or_else(|| panic!("id={id} 没有片段：\n{}", self.tree))
    }
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.05
}

fn overlap(a: Rect, b: Rect) -> bool {
    a.right() > b.x + 0.05 && b.right() > a.x + 0.05 && a.bottom() > b.y + 0.05 && b.bottom() > a.y + 0.05
}

const ITEMS3: &str = "<span id='a' style='width:20px;height:10px'></span>\
    <span id='b' style='width:20px;height:10px'></span>\
    <span id='c' style='width:20px;height:10px'></span>";

// ------------------------------------------------------------------ L1-F01 主轴反转

#[test]
fn indep_f01_row_reverse镜像() {
    let html = format!("<body style='margin:0'><div id='box' style='display:flex;width:300px;justify-content:flex-start;flex-direction:row-reverse'>{ITEMS3}</div></body>");
    let f = lay(&html);
    let xs: Vec<f32> = ["a", "b", "c"].iter().map(|id| f.frag(id).rect.x).collect();
    assert_eq!(xs, [280.0, 260.0, 240.0], "row-reverse x=[280,260,240]：\n{}", f.tree);
    for id in ["a", "b", "c"] {
        assert!(near(f.frag(id).rect.width, 20.0) && near(f.frag(id).rect.height, 10.0), "{id} 尺寸不变");
    }
    // 树序仍为 DOM 序（Line.items 不 reverse）。
    let order: Vec<_> = f.tree.fragments().into_iter().filter(|fr| matches!(fr.node, Some(n) if n == f.node("a") || n == f.node("b") || n == f.node("c"))).collect();
    assert_eq!(order.len(), 3, "三个 item 都在树中");
}

#[test]
fn indep_f02_column_reverse镜像() {
    let html = "<body style='margin:0'><div id='box' style='display:flex;flex-direction:column-reverse;height:60px'>\
        <span id='a' style='width:20px;height:10px'></span>\
        <span id='b' style='width:20px;height:10px'></span>\
        <span id='c' style='width:20px;height:10px'></span></div></body>";
    let f = lay(html);
    let ys: Vec<f32> = ["a", "b", "c"].iter().map(|id| f.frag(id).rect.y).collect();
    assert_eq!(ys, [50.0, 40.0, 30.0], "column-reverse y=[50,40,30]：\n{}", f.tree);
    for id in ["a", "b", "c"] {
        assert!(near(f.frag(id).rect.width, 20.0) && near(f.frag(id).rect.height, 10.0));
    }
}

#[test]
fn indep_f03_row_reverse_space_between不重复反转() {
    let html = format!("<body style='margin:0'><div id='box' style='display:flex;width:300px;flex-direction:row-reverse;justify-content:space-between'>{ITEMS3}</div></body>");
    let f = lay(&html);
    let xs: Vec<f32> = ["a", "b", "c"].iter().map(|id| f.frag(id).rect.x).collect();
    assert_eq!(xs, [280.0, 140.0, 0.0], "row-reverse+space-between x=[280,140,0]：\n{}", f.tree);
}

// ------------------------------------------------------------------ L1-F02 wrap-reverse

#[test]
fn indep_f04_wrap_reverse_逐行反转_保持dom序() {
    let html = "<body style='margin:0'><div id='box' style='display:flex;width:50px;flex-wrap:wrap-reverse'>\
        <span id='a' style='width:30px;height:10px'></span>\
        <span id='b' style='width:30px;height:10px'></span>\
        <span id='c' style='width:30px;height:10px'></span></div></body>";
    let f = lay(html);
    let ys: Vec<f32> = ["a", "b", "c"].iter().map(|id| f.frag(id).rect.y).collect();
    assert_eq!(ys, [20.0, 10.0, 0.0], "wrap-reverse y=[20,10,0]：\n{}", f.tree);
    let xs: Vec<f32> = ["a", "b", "c"].iter().map(|id| f.frag(id).rect.x).collect();
    assert_eq!(xs, [0.0, 0.0, 0.0], "每行仅一个 item，行内 DOM 序不变");
    let rects: Vec<Rect> = ["a", "b", "c"].iter().map(|id| f.frag(id).rect).collect();
    assert!(!overlap(rects[0], rects[1]) && !overlap(rects[1], rects[2]), "反向换行不重叠");
}

// ------------------------------------------------------------------ L1-F03 align-self

#[test]
fn indep_f05_align_self六值逐值() {
    let html = "<body style='margin:0'><div id='box' style='display:flex;width:200px;height:60px;align-items:flex-start'>\
        <span id='a' style='width:20px;height:10px'></span>\
        <span id='b' style='width:20px;height:10px;align-self:center'></span>\
        <span id='c' style='width:20px;height:10px;align-self:flex-end'></span>\
        <span id='d' style='width:20px;align-self:stretch'></span>\
        <span id='e' style='width:20px;height:10px;align-self:baseline'></span>\
        <span id='f' style='width:20px;height:10px;align-self:bogus'></span>\
        </div></body>";
    let f = lay(html);
    assert!(near(f.frag("a").rect.y, 0.0), "默认沿用容器 flex-start：\n{}", f.tree);
    assert!(near(f.frag("b").rect.y, 25.0), "center → y=25：\n{}", f.tree);
    assert!(near(f.frag("c").rect.y, 50.0), "flex-end → y=50：\n{}", f.tree);
    assert!(near(f.frag("d").rect.y, 0.0) && near(f.frag("d").rect.height, 60.0), "auto 交叉尺寸 stretch → 高 60：\n{}", f.tree);
    assert!(near(f.frag("e").rect.y, 0.0), "baseline 按起点：\n{}", f.tree);
    assert!(near(f.frag("f").rect.y, 0.0), "非法值保持 Auto → 容器 flex-start：\n{}", f.tree);
    // 容器 center 下，单个 flex-end 仍生效（与工程师样例不同的容器对齐）。
    let html2 = "<body style='margin:0'><div id='box' style='display:flex;width:200px;height:60px;align-items:center'>\
        <span id='a' style='width:20px;height:10px'></span>\
        <span id='b' style='width:20px;height:10px;align-self:flex-end'></span></div></body>";
    let f2 = lay(html2);
    assert!(near(f2.frag("a").rect.y, 25.0) && near(f2.frag("b").rect.y, 50.0), "容器 center 下 b 的 flex-end 生效：\n{}", f2.tree);
}

#[test]
fn indep_f06_align_self解析六种与不继承() {
    for (value, expected) in [
        ("auto", AlignSelf::Auto),
        ("flex-start", AlignSelf::Start),
        ("start", AlignSelf::Start),
        ("center", AlignSelf::Center),
        ("flex-end", AlignSelf::End),
        ("end", AlignSelf::End),
        ("stretch", AlignSelf::Stretch),
        ("baseline", AlignSelf::Baseline),
        ("bogus", AlignSelf::Auto),
    ] {
        let html = format!("<body style='margin:0'><div id='x' style='align-self:{value}'></div></body>");
        let f = lay(&html);
        assert_eq!(f.frag("x").style.align_self, expected, "取值 {value}");
    }
    let html = "<body style='margin:0'><div id='p' style='align-self:flex-end'><div id='c'></div></div></body>";
    let f = lay(html);
    assert_eq!(f.frag("c").style.align_self, AlignSelf::Auto, "align-self 不继承");
}

// ------------------------------------------------------------------ L1-F04 / D-64 R21

#[test]
fn indep_f07_r21_列向显式宽不被拉伸() {
    let html = "<body style='margin:0'><div id='box' style='display:flex;flex-direction:column;width:100px'>\
        <span id='a' style='width:10px;height:40px'></span>\
        <span id='b' style='width:10px;height:40px'></span>\
        <span id='c' style='height:40px'></span></div></body>";
    let f = lay(html);
    assert!(near(f.frag("a").rect.width, 10.0) && near(f.frag("b").rect.width, 10.0), "显式宽 10 不被拉满：\n{}", f.tree);
    assert!(near(f.frag("c").rect.width, 100.0), "auto 宽被拉伸到 100：\n{}", f.tree);
    let rects: Vec<Rect> = ["a", "b", "c"].iter().map(|id| f.frag(id).rect).collect();
    assert!(!overlap(rects[0], rects[1]) && !overlap(rects[1], rects[2]), "列向不重叠");
}

/// D-64 对抗证明：显式交叉尺寸 + align-self:stretch 仍不拉伸。
/// 若实现只是把旧断言改成「auto 夹具」迁就，本用例（显式尺寸 + 显式 stretch）必然失败。
#[test]
fn indep_f08_d64_显式尺寸配stretch仍不拉伸() {
    let html = "<body style='margin:0'><div id='box' style='display:flex;flex-direction:column;width:100px;align-items:stretch'>\
        <span id='fixed' style='width:10px;height:40px;align-self:stretch'></span>\
        <span id='auto' style='height:40px;align-self:stretch'></span>\
        <span id='inherit' style='width:10px;height:40px'></span></div></body>";
    let f = lay(html);
    assert!(near(f.frag("fixed").rect.width, 10.0), "显式 width:10 + align-self:stretch 仍为 10（新语义）：\n{}", f.tree);
    assert!(near(f.frag("auto").rect.width, 100.0), "auto 宽 + align-self:stretch 拉满 100：\n{}", f.tree);
    assert!(near(f.frag("inherit").rect.width, 10.0), "容器 stretch 下显式宽仍为 10：\n{}", f.tree);

    // 行向同理：显式 height + stretch 不被拉满，auto height 才拉伸。
    let html2 = "<body style='margin:0'><div id='box' style='display:flex;width:100px;height:60px;align-items:stretch'>\
        <span id='fixed' style='width:20px;height:10px;align-self:stretch'></span>\
        <span id='auto' style='width:20px;align-self:stretch'></span></div></body>";
    let f2 = lay(html2);
    assert!(near(f2.frag("fixed").rect.height, 10.0), "显式 height:10 + stretch 仍为 10：\n{}", f2.tree);
    assert!(near(f2.frag("auto").rect.height, 60.0), "auto 高 + stretch 拉满 60：\n{}", f2.tree);
}

#[test]
fn indep_f09_正向与align_items各值零回退() {
    let html = "<body style='margin:0'><div id='box' style='display:flex;width:300px;justify-content:flex-start'>\
        <span id='a' style='width:20px;height:10px'></span>\
        <span id='b' style='width:20px;height:10px'></span>\
        <span id='c' style='width:20px;height:10px'></span></div></body>";
    let f = lay(html);
    let xs: Vec<f32> = ["a", "b", "c"].iter().map(|id| f.frag(id).rect.x).collect();
    assert_eq!(xs, [0.0, 20.0, 40.0], "正向 flex-start 不回退：\n{}", f.tree);
    for align in ["flex-start", "center", "flex-end"] {
        let html2 = format!("<body style='margin:0'><div id='box' style='display:flex;width:100px;height:60px;align-items:{align}'>\
            <span id='a' style='width:20px;height:10px'></span></div></body>");
        let f2 = lay(&html2);
        let expect = match align { "flex-start" => 0.0, "center" => 25.0, _ => 50.0 };
        assert!(near(f2.frag("a").rect.y, expect), "align-items:{align} 零回退：\n{}", f2.tree);
    }
}
