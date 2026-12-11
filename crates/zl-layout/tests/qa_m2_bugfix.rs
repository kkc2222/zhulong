//! 定向验证提交 449602c：列向 flex 主轴与多层外边距合并的近邻回归。

#![forbid(unsafe_code)]

use std::path::Path;

use zl_css::{compute_styles, Length};
use zl_dom::{Dom, NodeId};
use zl_geom::Rect;
use zl_layout::{layout_viewport, Fragment, LayoutTree};
use zl_text::BitmapFont;

struct F {
    dom: Dom,
    tree: LayoutTree,
}

fn lay(html: &str) -> F {
    lay_at(html, 800.0, 600.0)
}

fn lay_at(html: &str, w: f32, h: f32) -> F {
    let dom = zl_html::parse(html.as_bytes());
    let styles = compute_styles(&dom, &[], w, h);
    let tree = layout_viewport(&dom, &styles, w, h, &BitmapFont);
    F { dom, tree }
}

impl F {
    fn node(&self, id: &str) -> NodeId {
        self.dom.descendants(self.dom.document()).find(|&n| self.dom.id(n) == Some(id)).unwrap_or_else(|| panic!("无 id={id}：\n{}", self.tree))
    }
    fn frag(&self, id: &str) -> &Fragment {
        let n = self.node(id);
        self.tree.fragments().into_iter().find(|f| f.node == Some(n)).unwrap_or_else(|| panic!("id={id} 无片段：\n{}", self.tree))
    }
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.05
}

fn finite(r: Rect) -> bool {
    [r.x, r.y, r.width, r.height].iter().all(|v| v.is_finite())
}

fn child_rects(f: &F, id: &str) -> Vec<Rect> {
    f.frag(id).children.iter().map(|c| c.rect).collect()
}

// ------------------------------------------------ 列向 flex

#[test]
fn fix_column_auto_height_is_indefinite_no_grow() {
    let f = lay("<div id='c' style='display:flex;flex-direction:column;width:100px'><div id='a' style='height:10px;flex-grow:1;width:10px'></div><div id='b' style='height:20px;flex-grow:1;width:10px'></div></div>");
    let a = f.frag("a").rect;
    let b = f.frag("b").rect;
    assert!(near(a.height, 10.0) && near(b.height, 20.0), "auto 容器主轴 indefinite，grow 不应分配：{a:?} {b:?}\n{}", f.tree);
    assert!(near(b.y, 10.0), "{}", f.tree);
    assert!(near(f.frag("c").rect.height, 30.0), "容器高应等于内容高：\n{}", f.tree);
}

#[test]
fn fix_column_percent_height_and_grow() {
    let f = lay_at("<div id='c' style='display:flex;flex-direction:column;width:100px;height:50%'><div id='a' style='flex-grow:1;width:10px'></div><div id='b' style='flex-grow:1;width:10px'></div></div>", 400.0, 200.0);
    let c = f.frag("c").rect;
    assert!(near(c.height, 100.0), "50% 解析为 100：\n{}", f.tree);
    assert!(near(f.frag("a").rect.height, 50.0) && near(f.frag("b").rect.height, 50.0), "主轴 grow 等分：\n{}", f.tree);
    assert!(near(f.frag("b").rect.y, 50.0), "{}", f.tree);
}

#[test]
fn fix_column_percent_basis_definite_axis() {
    let f = lay_at("<div id='c' style='display:flex;flex-direction:column;width:100px;height:200px'><div id='a' style='flex-basis:25%;width:10px'></div><div id='b' style='flex-basis:50%;width:10px'></div></div>", 400.0, 600.0);
    assert!(near(f.frag("a").rect.height, 50.0) && near(f.frag("b").rect.height, 100.0), "百分比 basis 按容器高解析：\n{}", f.tree);
    assert!(near(f.frag("b").rect.y, 50.0), "{}", f.tree);
}

#[test]
fn fix_column_percent_basis_indefinite_axis() {
    let f = lay("<div id='c' style='display:flex;flex-direction:column;width:100px'><div id='a' style='flex-basis:50%;height:12px;width:10px'></div></div>");
    assert!(near(f.frag("a").rect.height, 12.0), "indefinite 轴上百分比 basis 退回测量值：\n{}", f.tree);
}

#[test]
fn fix_column_wrap_definite() {
    // align-items:flex-start 隔离交叉轴行为：M2 的 stretch 会覆盖显式交叉尺寸
    // （row 方向同样如此，449602c 未改这一行为），不在本次定向验证范围内。
    let f = lay("<div id='c' style='display:flex;flex-direction:column;width:100px;height:60px;flex-wrap:wrap;align-items:flex-start'><div style='width:10px;height:40px'></div><div style='width:10px;height:40px'></div></div>");
    let rs = child_rects(&f, "c");
    assert_eq!(rs.len(), 2);
    assert!(near(rs[0].x, 0.0) && near(rs[1].x, 10.0), "列向换行应形成第二列：{rs:?}\n{}", f.tree);
    assert!(near(rs[1].y, 0.0), "列向换行后纵向起点一致：{rs:?}\n{}", f.tree);
    assert!(f.tree.fragments().iter().all(|r| finite(r.rect)), "NaN/Inf：\n{}", f.tree);
}

#[test]
fn fix_column_justify_all_values() {
    for (value, expected_y) in [
        ("flex-start", 0.0),
        ("center", 40.0),
        ("flex-end", 80.0),
        ("space-between", 0.0),
        // 单 item 时 space-around 与 space-evenly 均把 80px 空隙平分到前后各 40px
        ("space-around", 40.0),
        ("space-evenly", 40.0),
    ] {
        let f = lay(&format!("<div id='c' style='display:flex;flex-direction:column;width:100px;height:100px;justify-content:{value}'><div id='a' style='height:20px;width:10px'></div></div>"));
        let a = f.frag("a").rect;
        assert!(near(a.y, expected_y), "justify={value}: y={} 期望 {expected_y}\n{}", a.y, f.tree);
        assert!(a.bottom() <= 100.01, "justify={value} 越界：\n{}", f.tree);
    }
    let f = lay("<div id='c' style='display:flex;flex-direction:column;width:100px;height:100px;justify-content:space-between'><div id='a' style='height:20px;width:10px'></div><div id='b' style='height:20px;width:10px'></div></div>");
    assert!(near(f.frag("b").rect.y, 80.0), "space-between 末项贴底：\n{}", f.tree);
    // 两项时：space-around 前后各 15、间隔 30；space-evenly 三处各 20
    for (value, first, second) in [("space-around", 15.0, 65.0), ("space-evenly", 20.0, 60.0)] {
        let f = lay(&format!("<div id='c' style='display:flex;flex-direction:column;width:100px;height:100px;justify-content:{value}'><div id='a' style='height:20px;width:10px'></div><div id='b' style='height:20px;width:10px'></div></div>"));
        assert!(near(f.frag("a").rect.y, first) && near(f.frag("b").rect.y, second), "justify={value}：{:?} {:?}\n{}", f.frag("a").rect, f.frag("b").rect, f.tree);
    }
}

#[test]
fn fix_column_stretch_and_margin() {
    let f = lay("<div id='c' style='display:flex;flex-direction:column;width:100px;height:100px'><div id='a' style='margin:10px 5px;height:20px'></div></div>");
    let a = f.frag("a").rect;
    assert!(near(a.x, 5.0) && near(a.width, 90.0), "交叉轴拉伸扣除 margin：{a:?}\n{}", f.tree);
}

#[test]
fn fix_column_nested_flex_item() {
    let f = lay("<div id='c' style='display:flex;flex-direction:column;width:100px;height:100px'><div id='a' style='height:40px;display:flex;width:80px'><span style='width:20px;height:10px'></span><span style='width:20px;height:10px'></span></div></div>");
    let a = f.frag("a").rect;
    assert!(near(a.height, 40.0) && near(a.y, 0.0), "内嵌 flex item 不污染外部主轴：\n{}", f.tree);
    assert_eq!(f.frag("a").children.len(), 2, "内嵌 flex 正常布局：\n{}", f.tree);
}

#[test]
fn fix_column_zero_and_tiny_height() {
    for h in [0.0, 1.0, 5.0] {
        let f = lay(&format!("<div id='c' style='display:flex;flex-direction:column;width:100px;height:{h}px'><div style='height:20px;width:10px'></div><div style='height:20px;width:10px'></div></div>"));
        assert!(f.tree.fragments().iter().all(|r| finite(r.rect) && r.rect.width >= 0.0 && r.rect.height >= 0.0), "h={h} 几何异常：\n{}", f.tree);
        assert!(near(f.frag("c").rect.height, h), "h={h} 容器高：\n{}", f.tree);
    }
}

#[test]
fn fix_row_behavior_unchanged() {
    let f = lay("<div id='c' style='display:flex;width:300px'><div id='a' style='flex:1 1 0;height:10px'></div><div id='b' style='flex:1 1 0;height:10px'></div><div id='d' style='flex:1 1 0;height:10px'></div></div>");
    assert_eq!(child_rects(&f, "c").iter().map(|r| r.x).collect::<Vec<_>>(), [0.0, 100.0, 200.0]);
    assert!(child_rects(&f, "c").iter().all(|r| near(r.width, 100.0)));
}

// ------------------------------------------------ 多层外边距合并

#[test]
fn fix_four_level_collapse_document_height() {
    let f = lay("<div id='a' style='margin-top:5px'><div id='b' style='margin-top:10px'><div id='c' style='margin-top:20px'><div id='d' style='height:10px;margin-top:30px'></div></div></div></div>");
    assert!(near(f.frag("d").rect.y, 30.0), "四层合并取最大 30：\n{}", f.tree);
    assert!(near(f.tree.content_height, 40.0), "文档高 = 30 + 10：\n{}", f.tree);
    assert!(f.tree.fragments().iter().all(|r| r.rect.bottom() <= f.tree.content_height + 0.05), "片段越界：\n{}", f.tree);
}

#[test]
fn fix_two_level_with_negative_and_mixed_margins() {
    // 两层正负混合：collapse(20,-5)=15，CSS 2.1 与 M2 逐对合并结果一致。
    let f = lay("<div id='a' style='margin-top:20px'><div id='b' style='margin-top:-5px'><div id='d' style='height:10px'></div></div></div>");
    assert!(near(f.frag("d").rect.y, 15.0), "collapse(20,-5)=15：\n{}", f.tree);
    assert!(near(f.tree.content_height, 25.0), "文档高 15+10：\n{}", f.tree);
}

#[test]
fn fix_three_level_with_negative_and_mixed_margins() {
    // 已知偏差（449602c 之前即存在，本次未改 first_top 传播逻辑）：
    // M2 逐对合并 collapse(20, collapse(-5, 10)) = 20；CSS 2.1 整组合并应为 15。
    // 这里记录当前设计值并验证几何有限；不把它当作本次修复引入的回归。
    let f = lay("<div id='a' style='margin-top:20px'><div id='b' style='margin-top:-5px'><div id='c' style='margin-top:10px'><div id='d' style='height:10px;margin-bottom:-3px'></div></div></div></div>");
    assert!(near(f.frag("d").rect.y, 20.0), "M2 逐对合并结果：\n{}", f.tree);
    assert!(f.tree.fragments().iter().all(|r| finite(r.rect)), "NaN/Inf：\n{}", f.tree);
    // 负底外边距会把父盒底边上提，文档高可小于内容底边（CSS 溢出语义），此处不强约束。
}

#[test]
fn fix_many_siblings_with_nested_collapse() {
    let f = lay("<div id='p'><div id='a' style='height:10px;margin-bottom:12px'></div><div id='n'><div id='b' style='height:10px;margin:8px 0'></div></div><div id='c' style='height:10px;margin-top:6px'></div></div>");
    assert!(f.frag("b").rect.y >= 10.0 && f.frag("c").rect.y >= f.frag("b").rect.bottom(), "兄弟顺序不重叠：\n{}", f.tree);
    assert!(f.tree.content_height + 0.05 >= f.frag("c").rect.bottom(), "文档高覆盖末尾盒子：\n{}", f.tree);
}

#[test]
fn fix_collapse_at_root_first_and_last_child() {
    let f = lay("<div id='a' style='margin:10px 0;height:10px'></div><div id='b' style='margin:20px 0;height:10px'></div>");
    assert!(near(f.frag("a").rect.y, 10.0) && near(f.frag("b").rect.y, 40.0), "根首尾合并：\n{}", f.tree);
    assert!(f.tree.content_height + 0.05 >= f.frag("b").rect.bottom(), "文档高：\n{}", f.tree);
}

#[test]
fn fix_barriers_still_block_collapse() {
    for css in ["padding:1px", "border:1px solid black"] {
        let f = lay(&format!("<div id='g' style='margin-top:10px'><div id='p' style='{css}'><div id='c' style='height:10px;margin-top:20px'></div></div></div>"));
        assert!(near(f.frag("c").rect.y, 31.0), "{css} 阻断隔代合并：\n{}", f.tree);
        assert!(f.tree.content_height + 0.05 >= f.frag("c").rect.bottom(), "{css} 文档高：\n{}", f.tree);
    }
}

#[test]
fn fix_all_examples_content_height_covers_fragments() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let mut checked = 0;
    for entry in std::fs::read_dir(&dir).expect("读取 examples") {
        let path = entry.expect("目录项").path();
        if path.extension().and_then(|s| s.to_str()) != Some("html") {
            continue;
        }
        let html = std::fs::read(&path).expect("读取 HTML");
        let dom = zl_html::parse(&html);
        let styles = compute_styles(&dom, &[], 800.0, 600.0);
        let tree = layout_viewport(&dom, &styles, 800.0, 600.0, &BitmapFont);
        for frag in tree.fragments() {
            let r = frag.rect;
            if r.width <= 0.0 || r.height <= 0.0 {
                continue;
            }
            assert!(tree.content_height + 0.05 >= r.bottom(), "{}: 片段 {:?} 底边 {} 超出文档高 {}：\n{}", path.display(), frag.kind, r.bottom(), tree.content_height, tree);
        }
        checked += 1;
    }
    // D-59 / L1-T05：新增表格夹具 examples/m2-table.html，示例总数从 10 增至 11；
    // 可用性第一批又增 examples/m2-style.html（外链样式表夹具），总数增至 12。
    // 两个夹具都不加入 render_regression 的十页 PAGES。
    assert_eq!(checked, 12, "示例页面数：{checked}");
}

#[test]
fn fix_initial_style_length_helpers() {
    assert_eq!(Length::Px(3.0), Length::Px(3.0));
    assert_eq!(zl_layout::margin::collapse(20.0, -5.0), 15.0);
}
