//! 第一组表格几何自测（L1-T01～L1-T05）：用 `lay()/frag()/near()` 范式，
//! 按 CSS / PRD 写期望值，不从实现反抄。容差 0.05px。

#![forbid(unsafe_code)]

use zl_css::{compute_styles, TextAlign};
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

    fn text_fragments(&self) -> Vec<&Fragment> {
        self.tree.fragments().into_iter().filter(|f| f.kind == FragmentKind::Text).collect()
    }
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.05
}

fn finite(r: Rect) -> bool {
    [r.x, r.y, r.width, r.height].iter().all(|v| v.is_finite())
}

const THREE_COLS: &str = "<body style='margin:0'><table style='width:300px'>{ROWS}</table></body>";

#[test]
fn l1_t01_列宽均分与行位置() {
    let html = THREE_COLS.replace("{ROWS}", "<tr><td id='a'>A</td><td id='b'>B</td><td id='c'>C</td></tr><tr><td id='d'>D</td><td id='e'>E</td><td id='f'>F</td></tr>");
    let f = lay(&html);
    let xs: Vec<f32> = ["a", "b", "c"].iter().map(|id| f.frag(id).rect.x).collect();
    assert_eq!(xs, [0.0, 100.0, 200.0], "三列等宽 300/3：\n{}", f.tree);
    for id in ["a", "b", "c", "d", "e", "f"] {
        assert!(near(f.frag(id).rect.width, 100.0), "{id} 宽度：{}", f.tree);
    }
    let first_y = f.frag("a").rect.y;
    assert!(near(first_y, 0.0));
    for id in ["b", "c"] {
        assert!(near(f.frag(id).rect.y, first_y), "同行 y 相等：\n{}", f.tree);
    }
    let row1_h = f.frag("a").rect.height;
    assert!(near(f.frag("d").rect.y, row1_h), "第 n 行 y = 前序行高之和：\n{}", f.tree);
    let table_bottom = f.frag("d").rect.bottom();
    assert!(f.tree.content_height + 0.05 >= table_bottom, "文档高覆盖表底：{}", f.tree.content_height);

    let dump = f.tree.dump();
    assert!(dump.contains("table") && dump.contains("row") && dump.contains("cell"), "dump 可区分表格角色：\n{dump}");
    assert_eq!(f.tree.fragments().iter().filter(|x| x.kind == FragmentKind::Table).count(), 1);
    assert_eq!(f.tree.fragments().iter().filter(|x| x.kind == FragmentKind::Row).count(), 2);
    assert_eq!(f.tree.fragments().iter().filter(|x| x.kind == FragmentKind::Cell).count(), 6);
}

#[test]
fn l1_t02_th默认加粗居中且作者样式可覆盖() {
    let html = "<body style='margin:0'><table style='width:300px'><tr><th id='h'>A</th><td id='d'>A</td><th id='o' style='font-weight:400;text-align:left'>A</th></tr></table></body>";
    let f = lay(html);
    let dom = zl_html::parse(html.as_bytes());
    let styles = compute_styles(&dom, &[], 800.0, 600.0);
    let style = |id: &str| {
        let n = dom.descendants(dom.document()).find(|&n| dom.id(n) == Some(id)).unwrap();
        *styles.get(n).unwrap()
    };
    assert_eq!(style("h").font_weight, 700);
    assert_eq!(style("h").text_align, TextAlign::Center);
    assert_eq!(style("d").font_weight, 400);
    assert_eq!(style("d").text_align, TextAlign::Start);
    assert_eq!(style("o").font_weight, 400);
    assert_eq!(style("o").text_align, TextAlign::Start);

    let centered = |id: &str| {
        let cell = f.frag(id);
        let text = cell.children.iter().find(|c| c.kind == FragmentKind::Text).unwrap_or_else(|| panic!("{id} 无文本：\n{}", f.tree));
        let content = cell.content_rect();
        let left = text.rect.x - content.x;
        let right = content.right() - text.rect.right();
        (left, right)
    };
    let (l, r) = centered("h");
    assert!((l - r).abs() < 0.5, "th 文本相对内容盒居中：左 {l} 右 {r}\n{}", f.tree);
    let (l, _) = centered("d");
    assert!(near(l, 0.0), "td 不居中：\n{}", f.tree);
    let (l, _) = centered("o");
    assert!(near(l, 0.0), "作者样式覆盖 UA：\n{}", f.tree);
}

#[test]
fn l1_t03_colspan与rowspan占位不叠字() {
    let html = THREE_COLS.replace("{ROWS}",
        "<tr><td id='d' colspan='2'>D</td><td id='e'>E</td></tr>\
         <tr><td id='f' rowspan='2'>F</td><td id='g'>G</td><td id='h'>H</td></tr>\
         <tr><td id='i'>I</td><td id='j'>J</td></tr>");
    let f = lay(&html);
    assert!(near(f.frag("d").rect.x, 0.0) && near(f.frag("d").rect.width, 200.0), "colspan=2 宽 200：\n{}", f.tree);
    assert!(near(f.frag("e").rect.x, 200.0), "同行下一格右移：\n{}", f.tree);

    let row2 = f.frag("g").rect.y;
    let row3 = f.frag("i").rect.y;
    let row2_h = f.frag("g").rect.height;
    let expected = (row3 + f.frag("i").rect.height) - row2;
    assert!(near(f.frag("f").rect.height, expected), "rowspan=2 高 = 两行高和：\n{}", f.tree);
    assert!(near(f.frag("i").rect.x, 100.0) && near(f.frag("j").rect.x, 200.0), "被占槽位右移：\n{}", f.tree);
    // row2_h 只是记录用，避免优化掉断言上下文
    assert!(row2_h > 0.0);
    assert_eq!(f.text_fragments().iter().filter(|t| t.text == "F").count(), 1, "跨行格文本只出现一次");

    let cells: Vec<Rect> = f.tree.fragments().into_iter().filter(|x| x.kind == FragmentKind::Cell).map(|x| x.rect).collect();
    for (i, a) in cells.iter().enumerate() {
        for b in cells.iter().skip(i + 1) {
            let overlap_x = (a.right().min(b.right()) - a.x.max(b.x)).max(0.0);
            let overlap_y = (a.bottom().min(b.bottom()) - a.y.max(b.y)).max(0.0);
            assert!(overlap_x < 0.05 || overlap_y < 0.05, "两个单元格相交：{a:?} {b:?}\n{}", f.tree);
        }
    }
}

#[test]
fn l1_t03_非法span夹取且几何有限() {
    let cases = [
        "<tr><td id='a' colspan='0'>A</td><td id='b'>B</td></tr>",
        "<tr><td id='a' colspan='-3'>A</td><td id='b'>B</td></tr>",
        "<tr><td id='a' colspan='abc'>A</td><td id='b'>B</td></tr>",
        "<tr><td id='a' colspan='99'>A</td></tr><tr><td id='b'>B</td><td id='c'>C</td></tr>",
        "<tr><td id='a' rowspan='-1'>A</td></tr><tr><td id='b'>B</td></tr>",
        "<tr><td id='a' rowspan='99'>A</td></tr><tr><td id='b'>B</td></tr>",
    ];
    for rows in cases {
        let f = lay(&THREE_COLS.replace("{ROWS}", rows));
        assert!(f.tree.fragments().iter().all(|frag| finite(frag.rect)), "非有限几何：\n{}", f.tree);
        assert!(f.frag("a").rect.width >= 0.0 && f.frag("a").rect.height >= 0.0);
    }
}

#[test]
fn l1_t04_长文本断行与嵌套表格不溢出() {
    let nested = "<td id='outer' style='padding:0'><table id='inner' style='width:100%'><tr><td id='n1'>内一</td><td id='n2'>内二</td></tr></table></td><td id='side'>S</td>";
    let html = "<body style='margin:0'><table style='width:300px'><tr>".to_string()
        + "<td id='long'>这是一段足够长的中文文本，用来验证单元格内按内容宽度断行且任何文本片段都不越过内容盒右边缘</td>"
        + "</tr></table>"
        + &format!("<table style='width:300px'><tr>{nested}</tr></table></body>");
    let f = lay(&html);
    let cell = f.frag("long");
    for t in f.text_fragments().iter().filter(|t| t.rect.y >= cell.rect.y && t.rect.y < cell.rect.bottom()) {
        assert!(t.rect.right() <= cell.content_rect().right() + 0.5, "文本溢出单元格：{:?}\n{}", t.rect, f.tree);
    }

    let outer = f.frag("outer");
    let inner = f.frag("inner");
    assert!(near(inner.rect.width, outer.content_rect().width), "内层表格用单元格内容宽：\n{}", f.tree);
    assert!(near(f.frag("n1").rect.x, inner.rect.x) && near(f.frag("n2").rect.x, inner.rect.x + inner.rect.width / 2.0), "内层列宽 = 内容宽/2：\n{}", f.tree);
    assert!(inner.rect.right() <= outer.content_rect().right() + 0.5, "内外层不重叠：\n{}", f.tree);
    assert!(f.tree.content_height + 0.05 >= inner.rect.bottom(), "文档高覆盖最深嵌套表格底");
}

#[test]
fn l1_t01_隐藏的col与colgroup不生成片段() {
    let html = "<body style='margin:0'><table style='width:300px'><colgroup><col id='c1'></colgroup><col id='c2'><tr><td id='a'>A</td><td id='b'>B</td></tr></table></body>";
    let f = lay(html);
    for id in ["c1", "c2"] {
        let n = f.node(id);
        assert!(f.tree.fragments().iter().all(|x| x.node != Some(n)), "{id} 不应有片段：\n{}", f.tree);
    }
    assert_eq!(f.tree.fragments().iter().filter(|x| x.kind == FragmentKind::Cell).count(), 2);
}
