//! QA 独立对抗向量：表格布局（L1-T01～L1-T05）。
//! 全部夹具自造，坐标/列数与工程师样例（300px/3 列）不同：本文件用 240px/4 列。
//! 期望值按 PRD/设计写，不从实现反抄；容差 0.05px。

#![forbid(unsafe_code)]

use zl_css::{compute_styles, parse_stylesheet, TextAlign};
use zl_dom::{Dom, NodeId};
use zl_geom::Rect;
use zl_layout::{layout_viewport, Fragment, FragmentKind, LayoutTree};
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

fn lay_with_sheet(html: &str, css: &str) -> F {
    let dom = zl_html::parse(html.as_bytes());
    let sheet = parse_stylesheet(css);
    let styles = compute_styles(&dom, &[sheet], 800.0, 600.0);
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
    fn cell_kind(&self, id: &str) -> FragmentKind {
        self.frag(id).kind
    }
}

/// 两矩形是否有面积相交（0.05px 容差内视为贴边、不算相交）。
fn overlap(a: Rect, b: Rect) -> bool {
    a.right() > b.x + 0.05 && b.right() > a.x + 0.05 && a.bottom() > b.y + 0.05 && b.bottom() > a.y + 0.05
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.05
}

fn finite(r: Rect) -> bool {
    [r.x, r.y, r.width, r.height].iter().all(|v| v.is_finite())
}

// ------------------------------------------------------------------ L1-T01 四列均分

#[test]
fn indep_t01_四列均分与行位置() {
    let html = "<body style='margin:0'><table style='width:240px'>\
        <tr><td id='a'>A</td><td id='b'>B</td><td id='c'>C</td><td id='d'>D</td></tr>\
        <tr><td id='e'>E</td><td id='f'>F</td><td id='g'>G</td><td id='h'>H</td></tr>\
        </table></body>";
    let f = lay(html);
    // 240 / 4 = 60，列起点 0/60/120/180。
    let xs: Vec<f32> = ["a", "b", "c", "d"].iter().map(|id| f.frag(id).rect.x).collect();
    assert_eq!(xs, [0.0, 60.0, 120.0, 180.0], "四列起点：\n{}", f.tree);
    for id in ["a", "b", "c", "d", "e", "f", "g", "h"] {
        assert!(near(f.frag(id).rect.width, 60.0), "{id} 列宽：\n{}", f.tree);
        assert!(finite(f.frag(id).rect), "{id} 有限几何");
    }
    let row0 = f.frag("a").rect.y;
    for id in ["b", "c", "d"] {
        assert!(near(f.frag(id).rect.y, row0), "同行 y 相等：\n{}", f.tree);
    }
    let h0 = f.frag("a").rect.height;
    assert!(near(f.frag("e").rect.y, row0 + h0), "第二行 y = 首行行高：\n{}", f.tree);
    assert!(f.tree.content_height + 0.05 >= f.frag("h").rect.bottom(), "文档高覆盖表底");
    let dump = f.tree.dump();
    assert!(dump.contains("table") && dump.contains("row") && dump.contains("cell"), "dump 可区分表格/行/单元格：\n{dump}");
    assert_eq!(f.cell_kind("a"), FragmentKind::Cell);
}

// ------------------------------------------------------------------ L1-T04 盒模型

#[test]
fn indep_t02_内边距边框单元格内容盒() {
    let html = "<body style='margin:0'><table style='width:240px'><tr>\
        <td id='a' style='padding:5px;border:2px solid #000'>A</td>\
        <td id='b'>B</td></tr></table></body>";
    let f = lay(html);
    let a = f.frag("a");
    assert!(near(a.rect.width, 120.0), "两列均分 240/2=120，padding 不改列宽：\n{}", f.tree);
    let cr = a.content_rect();
    assert!(near(cr.x, 7.0) && near(cr.width, 106.0), "内容盒扣 2*padding+2*border：\n{}", f.tree);
    assert!(near(f.frag("b").rect.x, 120.0), "第二列起点不受首格 padding 影响：\n{}", f.tree);
    assert!(finite(a.rect) && finite(cr));
}

// ------------------------------------------------------------------ L1-T02 th 样式

#[test]
fn indep_t03_th默认加粗居中与作者覆盖() {
    let html = "<body style='margin:0'><table style='width:240px'><tr>\
        <th id='h'>H</th><td id='d'>D</td>\
        <th id='h2' style='font-weight:400;text-align:left'>H2</th></tr></table></body>";
    let f = lay(html);
    let th = f.frag("h").style;
    let td = f.frag("d").style;
    assert_eq!(th.font_weight, 700, "th 默认加粗");
    assert_eq!(th.text_align, TextAlign::Center, "th 默认居中");
    assert_eq!(td.font_weight, 400, "td 保持常规");
    assert_eq!(td.text_align, TextAlign::Start, "td 保持左对齐");
    let overridden = f.frag("h2").style;
    assert_eq!(overridden.font_weight, 400, "行内样式覆盖 UA 加粗");
    assert_eq!(overridden.text_align, TextAlign::Start, "行内样式覆盖 UA 居中");

    // 文档样式表同样可覆盖 UA。
    let f2 = lay_with_sheet(
        "<body style='margin:0'><table style='width:240px'><tr><th id='h'>H</th></tr></table></body>",
        "th { font-weight: 400; text-align: left }",
    );
    assert_eq!(f2.frag("h").style.font_weight, 400, "作者样式表覆盖 UA 加粗");
    assert_eq!(f2.frag("h").style.text_align, TextAlign::Start, "作者样式表覆盖 UA 居中");
}

// ------------------------------------------------------------------ L1-T03 colspan

#[test]
fn indep_t04_colspan占位不重叠() {
    let html = "<body style='margin:0'><table style='width:240px'><tr>\
        <td colspan='2' id='a'>AA</td><td id='b'>B</td><td id='c'>C</td></tr></table></body>";
    let f = lay(html);
    assert!(near(f.frag("a").rect.x, 0.0) && near(f.frag("a").rect.width, 120.0), "colspan=2 占两列：\n{}", f.tree);
    assert!(near(f.frag("b").rect.x, 120.0), "同行后续格右移：\n{}", f.tree);
    assert!(near(f.frag("c").rect.x, 180.0));
    let rects: Vec<Rect> = ["a", "b", "c"].iter().map(|id| f.frag(id).rect).collect();
    for i in 0..rects.len() {
        for j in (i + 1)..rects.len() {
            assert!(!overlap(rects[i], rects[j]), "单元格 rect 不得相交：\n{}", f.tree);
        }
    }
}

// ------------------------------------------------------------------ L1-T03 rowspan

#[test]
fn indep_t05_rowspan占位与无重复文本() {
    let html = "<body style='margin:0'><table style='width:240px'>\
        <tr><td rowspan='2' id='a'>跨两行</td><td id='b'>B</td><td id='c'>C</td><td id='d'>D</td></tr>\
        <tr><td id='e'>E</td><td id='f'>F</td><td id='g'>G</td></tr>\
        </table></body>";
    let f = lay(html);
    let h0 = f.frag("b").rect.height;
    let h1 = f.frag("e").rect.height;
    assert!(near(f.frag("a").rect.height, h0 + h1), "rowspan=2 高 = 两行高之和：\n{}", f.tree);
    assert!(near(f.frag("e").rect.x, 60.0), "下一行首格从第 2 列开始：\n{}", f.tree);
    assert!(near(f.frag("f").rect.x, 120.0) && near(f.frag("g").rect.x, 180.0));
    // 「跨两行」文本只出现一次。
    let hits: Vec<_> = f.tree.fragments().into_iter().filter(|fr| fr.kind == FragmentKind::Text && fr.text.contains("跨两行")).collect();
    assert_eq!(hits.len(), 1, "被占槽位不生成重复文本：\n{}", f.tree);
    let mut rects: Vec<Rect> = ["a", "b", "c", "d", "e", "f", "g"].iter().map(|id| f.frag(id).rect).collect();
    rects.retain(|r| r.width > 0.0 && r.height > 0.0);
    for i in 0..rects.len() {
        for j in (i + 1)..rects.len() {
            assert!(!overlap(rects[i], rects[j]), "任意两格不相交：\n{}", f.tree);
        }
    }
}

// ------------------------------------------------------------------ L1-T03 非法 span

#[test]
fn indep_t06_非法span归一为壹() {
    let html = "<body style='margin:0'><table style='width:240px'><tr>\
        <td colspan='0' id='a'>A</td><td colspan='-5' id='b'>B</td>\
        <td colspan='2.7' id='c'>C</td><td colspan='abc' id='d'>D</td></tr></table></body>";
    let f = lay(html);
    let xs: Vec<f32> = ["a", "b", "c", "d"].iter().map(|id| f.frag(id).rect.x).collect();
    assert_eq!(xs, [0.0, 60.0, 120.0, 180.0], "非法 colspan 一律归 1：\n{}", f.tree);
    for id in ["a", "b", "c", "d"] {
        assert!(near(f.frag(id).rect.width, 60.0) && finite(f.frag(id).rect), "{id} 有限且等宽");
    }
}

#[test]
fn indep_t07_超限span夹取且几何有限() {
    let over_col = lay("<body style='margin:0'><table style='width:240px'><tr>\
        <td colspan='99' id='a'>A</td><td id='b'>B</td></tr></table></body>");
    assert!(near(over_col.frag("a").rect.width, 240.0 * 99.0 / 100.0), "colspan 夹到剩余列：\n{}", over_col.tree);
    assert!(near(over_col.frag("b").rect.x, 240.0 * 99.0 / 100.0));
    assert!(finite(over_col.frag("a").rect) && finite(over_col.frag("b").rect));

    let over_row = lay("<body style='margin:0'><table style='width:240px'>\
        <tr><td rowspan='99' id='a'>A</td><td id='b'>B</td></tr>\
        <tr><td id='c'>C</td></tr></table></body>");
    let h0 = over_row.frag("b").rect.height;
    let h1 = over_row.frag("c").rect.height;
    assert!(near(over_row.frag("a").rect.height, h0 + h1), "rowspan 夹到剩余行：\n{}", over_row.tree);
    assert!(near(over_row.frag("c").rect.x, 120.0), "被占槽位使后续格右移：\n{}", over_row.tree);
    assert!(finite(over_row.frag("a").rect) && finite(over_row.frag("c").rect));
    assert!(!overlap(over_row.frag("a").rect, over_row.frag("c").rect), "跨行格与后续格不相交");
}

// ------------------------------------------------------------------ L1-T04 嵌套与换行

#[test]
fn indep_t08_嵌套表格用单元格内容宽作包含块() {
    let html = "<body style='margin:0'><table style='width:240px'><tr>\
        <td id='cell' style='padding:0;border:0'><table style='width:100%'><tr>\
        <td id='n1'>1</td><td id='n2'>2</td><td id='n3'>3</td></tr></table></td></tr></table></body>";
    let f = lay(html);
    let cr = f.frag("cell").content_rect();
    assert!(near(cr.width, 240.0), "单元格内容宽 240：\n{}", f.tree);
    let expect = cr.width / 3.0;
    for (id, k) in [("n1", 0.0), ("n2", 1.0), ("n3", 2.0)] {
        assert!(near(f.frag(id).rect.width, expect), "内层次列宽 = 内容宽/3：\n{}", f.tree);
        assert!(near(f.frag(id).rect.x, cr.x + k * expect), "{id} 内层起点：\n{}", f.tree);
        assert!(f.frag(id).rect.right() <= cr.right() + 0.5, "内层不越出单元格内容宽");
        assert!(finite(f.frag(id).rect));
    }
    assert!(f.tree.content_height + 0.05 >= f.frag("n3").rect.bottom(), "文档高覆盖最深嵌套表底");
}

#[test]
fn indep_t09_长文本在内容宽内断行() {
    let long = "烛龙布局断行测试".repeat(20);
    let html = format!("<body style='margin:0'><table style='width:240px'><tr>\
        <td id='cell' style='padding:4px;border:1px solid #000'>{long}</td></tr></table></body>");
    let f = lay(&html);
    let cr = f.frag("cell").content_rect();
    let texts: Vec<&Fragment> = f.tree.fragments().into_iter().filter(|fr| fr.kind == FragmentKind::Text).collect();
    assert!(texts.len() >= 2, "长文本应断成多行：\n{}", f.tree);
    for t in texts {
        assert!(t.rect.right() <= cr.right() + 0.5, "文本片段越出单元格内容盒：{} > {}\n{}", t.rect.right(), cr.right(), f.tree);
    }
}
