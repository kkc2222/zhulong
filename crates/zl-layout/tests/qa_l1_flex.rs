//! 第一组 flex 几何自测：reverse 单次镜像、align-self 逐项覆盖、R21 精确判据。
//! 期望值按 L1-F01～L1-F04 写，不从实现反抄；容差 0.05px。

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

fn finite(r: Rect) -> bool {
    [r.x, r.y, r.width, r.height].iter().all(|v| v.is_finite())
}

#[test]
fn l1_f01_row_reverse_单次镜像() {
    let f = lay("<body style='margin:0'><div id='box' style='display:flex;width:300px;flex-direction:row;justify-content:flex-start'><span id='a' style='width:20px;height:10px'></span><span id='b' style='width:20px;height:10px'></span><span id='c' style='width:20px;height:10px'></span></div></body>");
    assert_eq!(["a", "b", "c"].map(|id| f.frag(id).rect.x), [0.0, 20.0, 40.0], "正向：\n{}", f.tree);
    let html = "<body style='margin:0'><div id='box' style='display:flex;width:300px;flex-direction:row-reverse;justify-content:flex-start'><span id='a' style='width:20px;height:10px'></span><span id='b' style='width:20px;height:10px'></span><span id='c' style='width:20px;height:10px'></span></div></body>";
    let f = lay(html);
    assert_eq!(["a", "b", "c"].map(|id| f.frag(id).rect.x), [280.0, 260.0, 240.0], "反向：\n{}", f.tree);
    let ids: Vec<Option<NodeId>> = f.frag("box").children.iter().map(|x| x.node).collect();
    assert_eq!(ids.len(), 3, "不丢项");
    assert!(ids.contains(&Some(f.node("a"))) && ids.contains(&Some(f.node("c"))), "树序保持 DOM 序");
}

#[test]
fn l1_f01_column_reverse_单次镜像() {
    let html = "<body style='margin:0'><div id='box' style='display:flex;height:60px;width:20px;flex-direction:column;justify-content:flex-start'><span id='a' style='width:10px;height:10px'></span><span id='b' style='width:10px;height:10px'></span><span id='c' style='width:10px;height:10px'></span></div></body>";
    let f = lay(html);
    assert_eq!(["a", "b", "c"].map(|id| f.frag(id).rect.y), [0.0, 10.0, 20.0], "列向正向：\n{}", f.tree);
    let html = html.replace("flex-direction:column", "flex-direction:column-reverse");
    let f = lay(&html);
    assert_eq!(["a", "b", "c"].map(|id| f.frag(id).rect.y), [50.0, 40.0, 30.0], "列向反向：\n{}", f.tree);
}

#[test]
fn l1_f01_reverse_与space_between不重复反转() {
    let html = "<body style='margin:0'><div id='box' style='display:flex;width:300px;flex-direction:row-reverse;justify-content:space-between'><span id='a' style='width:20px;height:10px'></span><span id='b' style='width:20px;height:10px'></span><span id='c' style='width:20px;height:10px'></span></div></body>";
    let f = lay(html);
    assert_eq!(["a", "b", "c"].map(|id| f.frag(id).rect.x), [280.0, 140.0, 0.0], "justify 正向语义 + 单次镜像：\n{}", f.tree);
}

#[test]
fn l1_f02_wrap_reverse_从底往上() {
    let html = "<body style='margin:0'><div id='box' style='display:flex;width:50px;flex-wrap:wrap'><span id='a' style='width:30px;height:10px'></span><span id='b' style='width:30px;height:10px'></span><span id='c' style='width:30px;height:10px'></span></div></body>";
    let f = lay(html);
    assert_eq!(["a", "b", "c"].map(|id| f.frag(id).rect.y), [0.0, 10.0, 20.0], "正向：\n{}", f.tree);
    let f = lay(&html.replace("flex-wrap:wrap", "flex-wrap:wrap-reverse"));
    assert_eq!(["a", "b", "c"].map(|id| f.frag(id).rect.y), [20.0, 10.0, 0.0], "反向：\n{}", f.tree);
    assert!(near(f.frag("box").rect.height, 30.0), "容器高度不变：\n{}", f.tree);
    let combo = "<body style='margin:0'><div id='box' style='display:flex;width:50px;flex-direction:row-reverse;flex-wrap:wrap-reverse'><span id='a' style='width:30px;height:10px'></span><span id='b' style='width:30px;height:10px'></span><span id='c' style='width:30px;height:10px'></span></div></body>";
    let f = lay(combo);
    assert_eq!(f.frag("box").children.len(), 3, "组合不丢项");
    let rects: Vec<Rect> = f.frag("box").children.iter().map(|x| x.rect).collect();
    for (i, a) in rects.iter().enumerate() {
        for b in rects.iter().skip(i + 1) {
            let ox = (a.right().min(b.right()) - a.x.max(b.x)).max(0.0);
            let oy = (a.bottom().min(b.bottom()) - a.y.max(b.y)).max(0.0);
            assert!(ox < 0.05 || oy < 0.05, "组合后不重叠：{a:?} {b:?}\n{}", f.tree);
        }
    }
    assert!(f.tree.fragments().iter().all(|x| finite(x.rect)));
}

#[test]
fn l1_f03_align_self_逐项覆盖容器() {
    let html = "<body style='margin:0'><div id='box' style='display:flex;width:100px;height:60px;align-items:center'>\
                <span id='a' style='width:20px;height:10px'></span>\
                <span id='b' style='width:20px;height:10px;align-self:flex-end'></span>\
                <span id='c' style='width:20px;align-self:stretch'></span></div></body>";
    let f = lay(html);
    assert!(near(f.frag("a").rect.y, 25.0), "默认沿用 center：\n{}", f.tree);
    assert!(near(f.frag("b").rect.y, 50.0), "flex-end 覆盖：\n{}", f.tree);
    assert!(near(f.frag("c").rect.y, 0.0) && near(f.frag("c").rect.height, 60.0), "auto 交叉尺寸被拉伸：\n{}", f.tree);

    let dom = zl_html::parse(html.as_bytes());
    let styles = compute_styles(&dom, &[], 800.0, 600.0);
    let node = dom.descendants(dom.document()).find(|&n| dom.id(n) == Some("b")).unwrap();
    assert_eq!(styles.get(node).unwrap().align_self, AlignSelf::End);
    let node = dom.descendants(dom.document()).find(|&n| dom.id(n) == Some("a")).unwrap();
    assert_eq!(styles.get(node).unwrap().align_self, AlignSelf::Auto);
}

#[test]
fn l1_f03_列向align_self_逐项覆盖容器() {
    let html = "<body style='margin:0'><div id='box' style='display:flex;flex-direction:column;width:100px;align-items:center'>\
                <span id='a' style='width:20px;height:10px'></span>\
                <span id='b' style='width:20px;height:10px;align-self:flex-end'></span>\
                <span id='c' style='height:10px;align-self:stretch'></span></div></body>";
    let f = lay(html);
    assert!(near(f.frag("a").rect.x, 40.0), "默认 center：\n{}", f.tree);
    assert!(near(f.frag("b").rect.x, 80.0), "flex-end：\n{}", f.tree);
    assert!(near(f.frag("c").rect.x, 0.0) && near(f.frag("c").rect.width, 100.0), "auto 宽被拉伸：\n{}", f.tree);
}

#[test]
fn l1_f04_显式交叉尺寸永不拉伸() {
    let html = "<body style='margin:0'><div id='box' style='display:flex;flex-direction:column;width:100px'>\
                <span id='a' style='width:10px;height:40px'></span>\
                <span id='b' style='width:10px;height:40px'></span>\
                <span id='c' style='height:40px'></span></div></body>";
    let f = lay(html);
    assert!(near(f.frag("a").rect.width, 10.0) && near(f.frag("b").rect.width, 10.0), "显式宽不拉满：\n{}", f.tree);
    assert!(near(f.frag("c").rect.width, 100.0), "auto 宽拉满：\n{}", f.tree);
    // 显式尺寸 + align-self:stretch 也不拉伸。
    let f = lay(&html.replace("id='a' style='width:10px", "id='a' style='align-self:stretch;width:10px"));
    assert!(near(f.frag("a").rect.width, 10.0), "align-self:stretch 不改显式宽：\n{}", f.tree);

    let wrapped = "<body style='margin:0'><div id='box' style='display:flex;flex-direction:column;width:100px;height:50px;flex-wrap:wrap'><span id='a' style='width:10px;height:40px'></span><span id='b' style='width:10px;height:40px'></span></div></body>";
    let f = lay(wrapped);
    assert!(near(f.frag("a").rect.x, 0.0) && near(f.frag("b").rect.x, 10.0), "换行形成两列：\n{}", f.tree);
    assert!(near(f.frag("a").rect.height, 40.0) && near(f.frag("b").rect.height, 40.0));
}

#[test]
fn l1_f03_非法align_self_保持容器行为() {
    let html = "<body style='margin:0'><div id='box' style='display:flex;width:100px;height:60px;align-items:center'><span id='a' style='width:20px;height:10px;align-self:bogus'></span></div></body>";
    let f = lay(html);
    assert!(near(f.frag("a").rect.y, 25.0), "非法值回退 Auto：\n{}", f.tree);
}
