//! QA 独立验收 M2 布局（B01–B11，B09 延后）。
//!
//! 与本仓既有的单元测试不同，这里全部通过公共 API `layout_viewport` 直接断言几何，
//! 并按 CSS 2.1 / flexbox 的**期望行为**写断言（不是把当前实现的结果抄一遍）。
//! 点阵字体每个 ASCII 字形步进 12px、行高 16px，便于写死宽度。

#![forbid(unsafe_code)]

use zl_css::{compute_styles, Display, Float, Length, Overflow, Position, Style, Visibility};
use zl_dom::{Dom, NodeId};
use zl_geom::Rect;
use zl_layout::{layout_viewport, Fragment, FragmentKind, LayoutTree};
use zl_text::BitmapFont;

const W: f32 = 800.0;
const H: f32 = 600.0;

struct Fixture {
    dom: Dom,
    tree: LayoutTree,
}

fn lay(html: &str) -> Fixture {
    let dom = zl_html::parse(html.as_bytes());
    let styles = compute_styles(&dom, &[], W, H);
    let tree = layout_viewport(&dom, &styles, W, H, &BitmapFont);
    Fixture { dom, tree }
}

impl Fixture {
    fn node(&self, id: &str) -> NodeId {
        self.dom
            .descendants(self.dom.document())
            .find(|&n| self.dom.id(n) == Some(id))
            .unwrap_or_else(|| panic!("找不到 id={id} 的节点\n{}", self.tree))
    }

    fn frag(&self, id: &str) -> &Fragment {
        let node = self.node(id);
        self.tree
            .fragments()
            .into_iter()
            .find(|f| f.node == Some(node))
            .unwrap_or_else(|| panic!("节点 {id:?} 没有生成片段\n{}", self.tree))
    }
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.05
}

fn finite(rect: Rect) -> bool {
    [rect.x, rect.y, rect.width, rect.height].iter().all(|v| v.is_finite())
}

fn texts(frag: &Fragment) -> Vec<&str> {
    fn walk<'a>(f: &'a Fragment, out: &mut Vec<&'a str>) {
        if f.kind == FragmentKind::Text {
            out.push(&f.text);
        }
        for c in &f.children {
            walk(c, out);
        }
    }
    let mut out = Vec::new();
    walk(frag, &mut out);
    out
}

// ---------------------------------------------------------------- B01 外边距合并

#[test]
fn qa_sibling_margins_collapse_to_the_larger_one() {
    let f = lay("<div id='p'><div id='a' style='height:10px;margin-bottom:16px'></div><div id='b' style='height:10px;margin-top:16px'></div></div>");
    // 16 + 16 合并为 16：b 顶部 = a 底部(10) + 16 = 26
    assert!(close(f.frag("b").rect.y, 26.0), "{:?}\n{}", f.frag("b").rect, f.tree);
    assert!(close(f.frag("p").rect.height, 36.0), "父容器高 = 10 + 16 + 10：{}", f.tree);
}

#[test]
fn qa_negative_and_mixed_sibling_margins() {
    let f = lay("<div id='p'><div id='a' style='height:10px;margin-bottom:-5px'></div><div id='b' style='height:10px;margin-top:16px'></div></div>");
    // max(16,0) + min(0,-5) = 11
    assert!(close(f.frag("b").rect.y, 21.0), "{}", f.tree);
    let f = lay("<div id='p'><div id='a' style='height:10px;margin-bottom:-8px'></div><div id='b' style='height:10px;margin-top:-5px'></div></div>");
    // 两个负数取更小者 -8
    assert!(close(f.frag("b").rect.y, 2.0), "{}", f.tree);
}

#[test]
fn qa_parent_child_collapse_keeps_parent_bottom_at_child_bottom() {
    // CSS 2.1 §8.3.1：父 height:auto 且无 padding/border 时，首子的上外边距与父的上外边距合并。
    // 合并后该外边距在父盒之外，父的内容盒应从子盒顶边开始，底边与子盒底边重合。
    let f = lay("<div id='p'><div id='c' style='height:10px;margin:16px 0'></div></div>");
    let (p, c) = (f.frag("p"), f.frag("c"));
    assert!(close(p.rect.y, 16.0), "父的可用上外边距应为 16：{}", f.tree);
    assert!(close(c.rect.y, p.rect.y), "首子顶部应与父内容顶部重合：{}", f.tree);
    assert!(close(p.rect.bottom(), c.rect.bottom()), "父底边应与末子底边重合：{}", f.tree);
    assert!(close(p.rect.height, 10.0), "父高度只含子盒高度：{}", f.tree);
}

#[test]
fn qa_padding_stops_parent_child_collapse() {
    let f = lay("<div id='p' style='padding:1px'><div id='c' style='height:10px;margin:16px 0'></div></div>");
    let (p, c) = (f.frag("p"), f.frag("c"));
    assert!(close(p.rect.y, 0.0), "有 padding 时子上外边距不能顶出父盒：{}", f.tree);
    assert!(close(c.rect.y, 17.0), "子顶部 = padding-top + margin-top：{}", f.tree);
    assert!(close(p.rect.height, 44.0), "父高度 = 1+16+10+16+1：{}", f.tree);
}

#[test]
fn qa_border_stops_parent_child_collapse() {
    let f = lay("<div id='p' style='border:1px solid black'><div id='c' style='height:10px;margin:16px 0'></div></div>");
    assert!(close(f.frag("c").rect.y, 17.0), "{}", f.tree);
    assert!(close(f.frag("p").rect.height, 44.0), "{}", f.tree);
}

#[test]
fn qa_inline_block_children_do_not_collapse() {
    let f = lay("<div id='p'><span id='a' style='display:inline-block;height:10px;margin:16px 0'></span><span id='b' style='display:inline-block;height:10px;margin:16px 0'></span></div>");
    assert!(close(f.frag("a").rect.y, f.frag("b").rect.y), "同一行的行内块不合并外边距：{}", f.tree);
    assert!(close(f.frag("a").margin.top, 16.0));
}

#[test]
fn qa_height_auto_container_grows_with_in_flow_children() {
    let f = lay("<div id='p'><div id='a' style='height:10px'></div><div id='b' style='height:20px;margin-top:5px'></div></div>");
    assert!(close(f.frag("p").rect.height, 35.0), "{}", f.tree);
    assert!(close(f.frag("b").rect.y, 15.0), "{}", f.tree);
}

#[test]
fn qa_collapse_function_pure_rules() {
    use zl_layout::margin::collapse;
    assert_eq!(collapse(16.0, 16.0), 16.0);
    assert_eq!(collapse(-5.0, -8.0), -8.0);
    assert_eq!(collapse(16.0, -5.0), 11.0);
    assert_eq!(collapse(0.0, 7.0), 7.0);
}

// ---------------------------------------------------------------- B02/B03 定位

#[test]
fn qa_relative_offset_does_not_move_following_siblings() {
    // CSS：相对定位只视觉偏移自身，正常流位置（含后续兄弟）保持不变。
    let f = lay("<div id='p'><div id='rel' style='height:10px;position:relative;top:30px'></div><div id='sib' style='height:10px'></div></div>");
    assert!(close(f.frag("rel").rect.y, 30.0), "自身被推到 30：{}", f.tree);
    assert!(close(f.frag("sib").rect.y, 10.0), "兄弟仍应在正常流 y=10：{}", f.tree);
}

#[test]
fn qa_relative_offset_math_left_minus_right_top_minus_bottom() {
    let style = Style {
        position: Position::Relative,
        insets: zl_geom::Edges::new(Length::Px(4.0), Length::Px(9.0), Length::Px(2.0), Length::Px(7.0)),
        ..Style::INITIAL
    };
    assert_eq!(zl_layout::positioned::relative_offset(&style, 100.0, 50.0), (-2.0, 2.0));
    let style = Style { insets: zl_geom::Edges::new(Length::Percent(10.0), Length::Auto, Length::Auto, Length::Auto), ..Style::INITIAL };
    assert_eq!(zl_layout::positioned::relative_offset(&style, 100.0, 50.0), (0.0, 5.0));
}

#[test]
fn qa_absolute_is_out_of_flow() {
    let f = lay("<div id='p' style='width:100px;height:40px'><div id='abs' style='position:absolute;left:5px;top:3px;width:10px;height:10px'></div><div id='flow' style='height:20px'></div></div>");
    assert!(close(f.frag("p").rect.height, 40.0), "绝对定位不撑高父容器：{}", f.tree);
    assert!(close(f.frag("flow").rect.y, 0.0), "在流兄弟不受影响：{}", f.tree);
    assert!(close(f.frag("abs").rect.x, 5.0) && close(f.frag("abs").rect.y, 3.0), "{}", f.tree);
}

#[test]
fn qa_absolute_uses_nearest_positioned_ancestor_not_parent_padding_box() {
    // abs 的最近定位祖先是 gp（相对定位），其内边距盒原点在 (0,0)；
    // p 因前面的占位块而下移到 y=30，但那不是 abs 的包含块。
    let f = lay(
        "<div id='gp' style='position:relative;width:200px;height:200px'>\
           <div id='spacer' style='height:30px'></div>\
           <div id='p' style='width:100px;height:50px'>\
             <div id='abs' style='position:absolute;left:5px;top:7px;width:10px;height:10px'></div>\
           </div>\
         </div>",
    );
    assert!(close(f.frag("p").rect.y, 30.0), "前置块把 p 推到 30：{}", f.tree);
    assert!(close(f.frag("abs").rect.x, 5.0), "{}", f.tree);
    assert!(close(f.frag("abs").rect.y, 7.0), "绝对定位应相对 gp 而非 p：{}", f.tree);
}

#[test]
fn qa_fixed_uses_viewport_as_containing_block() {
    let dom = zl_html::parse(b"<div id='f' style='position:fixed;right:10px;bottom:20px;width:30px;height:30px'></div>");
    let styles = compute_styles(&dom, &[], 400.0, 300.0);
    let tree = layout_viewport(&dom, &styles, 400.0, 300.0, &BitmapFont);
    let frag = tree.fragments().into_iter().find(|f| f.style.position == Position::Fixed).unwrap();
    assert!(close(frag.rect.x, 360.0) && close(frag.rect.y, 250.0), "{:?}", frag.rect);
}

#[test]
fn qa_absolute_origin_resolves_auto_and_percent_correctly() {
    let style = Style { position: Position::Absolute, insets: zl_geom::Edges::new(Length::Px(10.0), Length::Auto, Length::Auto, Length::Px(20.0)), ..Style::INITIAL };
    assert_eq!(zl_layout::positioned::absolute_origin(&style, (50.0, 60.0, 200.0, 100.0), (30.0, 15.0), (0.0, 0.0)), (70.0, 70.0));
    let style = Style { position: Position::Absolute, insets: zl_geom::Edges::new(Length::Auto, Length::Px(8.0), Length::Px(4.0), Length::Auto), ..Style::INITIAL };
    assert_eq!(zl_layout::positioned::absolute_origin(&style, (50.0, 60.0, 200.0, 100.0), (30.0, 15.0), (0.0, 0.0)), (212.0, 141.0));
    let style = Style { position: Position::Absolute, ..Style::INITIAL };
    assert_eq!(zl_layout::positioned::absolute_origin(&style, (50.0, 60.0, 200.0, 100.0), (30.0, 15.0), (7.0, 9.0)), (7.0, 9.0));
}

#[test]
fn qa_visibility_hidden_keeps_its_box() {
    let f = lay("<div id='p'><div id='h' style='height:10px;visibility:hidden'></div><div id='v' style='height:10px'></div></div>");
    assert_eq!(f.frag("h").style.visibility, Visibility::Hidden);
    assert!(close(f.frag("v").rect.y, 10.0), "hidden 仍占位：{}", f.tree);
}

// ---------------------------------------------------------------- B04 浮动

#[test]
fn qa_float_left_narrows_the_line() {
    let f = lay("<div id='p'><span id='fl' style='display:inline-block;float:left;width:40px;height:20px'></span><span id='t'>abcdefghij</span></div>");
    let first = f.frag("t").children.iter().find(|c| c.kind == FragmentKind::Text).unwrap();
    assert!(close(first.rect.x, 40.0), "文字从浮动右侧开始：{}", f.tree);
}

#[test]
fn qa_float_right_keeps_text_on_the_left() {
    let f = lay("<div id='p' style='width:120px'><span id='fr' style='display:inline-block;float:right;width:40px;height:20px'></span><span id='t'>abcdefghij</span></div>");
    assert!(close(f.frag("fr").rect.x, 80.0), "右浮动贴右边：{}", f.tree);
    let first = f.frag("t").children.iter().find(|c| c.kind == FragmentKind::Text).unwrap();
    assert!(close(first.rect.x, 0.0), "左侧文字不受影响：{}", f.tree);
    assert!(first.rect.width <= 80.01, "第一行宽度被右浮动收窄：{}", f.tree);
}

#[test]
fn qa_clear_both_moves_below_floats() {
    let f = lay("<div id='p'><span id='fl' style='display:inline-block;float:left;width:40px;height:20px'></span><div id='c' style='clear:both;height:10px'></div></div>");
    assert!(f.frag("c").rect.y >= 20.0, "{}", f.tree);
}

#[test]
fn qa_multiple_left_floats_accumulate() {
    let f = lay(
        "<div id='p' style='width:200px'>\
           <span id='a' style='display:inline-block;float:left;width:30px;height:20px'></span>\
           <span id='b' style='display:inline-block;float:left;width:30px;height:20px'></span>\
           <span id='t'>abcdefghij</span>\
         </div>",
    );
    let first = f.frag("t").children.iter().find(|c| c.kind == FragmentKind::Text).unwrap();
    assert!(close(first.rect.x, 60.0), "两个左浮动累加：{}", f.tree);
}

#[test]
fn qa_float_expands_parent_height_by_m2_clearfix_default() {
    // M2 采用 clearfix 式默认：浮动子盒会撑高普通块父容器，父高等于浮动高度。
    // 这不是 CSS 2.1 非 BFC 的 0 高度行为（齐活林裁定，记为已知取舍）。
    let f = lay("<div id='p' style='width:100px'><div id='fl' style='float:left;width:20px;height:50px'></div></div>");
    assert!(close(f.frag("p").rect.height, 50.0), "M2 clearfix 式默认：父高 = 浮动高度：{}", f.tree);
}

#[test]
fn qa_float_helper_insets_and_clear() {
    use zl_css::Clear;
    use zl_layout::float::{clear_y, insets, FloatBox};
    let left = FloatBox::new(Float::Left, Rect::new(0.0, 0.0, 40.0, 20.0), zl_geom::Edges::all(0.0));
    let right = FloatBox::new(Float::Right, Rect::new(80.0, 0.0, 20.0, 20.0), zl_geom::Edges::all(0.0));
    assert_eq!(insets(&[left, right], 0.0, 100.0, 0.0, 16.0), (40.0, 20.0));
    assert_eq!(insets(&[left, right], 0.0, 100.0, 24.0, 16.0), (0.0, 0.0));
    assert_eq!(clear_y(&[left], 4.0, Clear::Left), 20.0);
    assert_eq!(clear_y(&[left], 4.0, Clear::Right), 4.0);
}

// ---------------------------------------------------------------- B05/B06 flex

fn flex_items(f: &Fixture, id: &str) -> Vec<Rect> {
    f.frag(id).children.iter().map(|c| c.rect).collect()
}

#[test]
fn qa_flex_grow_three_items_share_free_space() {
    let f = lay("<div id='c' style='display:flex;width:300px'><span style='flex:1 1 0;height:10px'></span><span style='flex:1 1 0;height:10px'></span><span style='flex:1 1 0;height:10px'></span></div>");
    let items = flex_items(&f, "c");
    assert_eq!(items.iter().map(|r| r.x).collect::<Vec<_>>(), [0.0, 100.0, 200.0]);
    assert!(items.iter().all(|r| close(r.width, 100.0)), "{items:?}");
}

#[test]
fn qa_flex_shrink_actually_shrinks_item_widths() {
    let f = lay("<div id='c' style='display:flex;width:100px'><div id='a' style='width:80px;height:10px;flex-shrink:1'></div><div id='b' style='width:80px;height:10px;flex-shrink:1'></div></div>");
    let items = flex_items(&f, "c");
    assert!(close(items[0].width, 50.0) && close(items[1].width, 50.0), "收缩后两项各 50px：{items:?}\n{}", f.tree);
    assert!(close(items[1].x, 50.0), "两项恰好铺满容器：{items:?}");
}

#[test]
fn qa_flex_justify_space_between() {
    let f = lay("<div id='c' style='display:flex;width:300px;justify-content:space-between'><span style='width:20px;height:10px'></span><span style='width:20px;height:10px'></span><span style='width:20px;height:10px'></span></div>");
    assert_eq!(flex_items(&f, "c").iter().map(|r| r.x).collect::<Vec<_>>(), [0.0, 140.0, 280.0]);
}

#[test]
fn qa_flex_justify_space_around() {
    let f = lay("<div id='c' style='display:flex;width:300px;justify-content:space-around'><span style='width:20px;height:10px'></span><span style='width:20px;height:10px'></span><span style='width:20px;height:10px'></span></div>");
    assert_eq!(flex_items(&f, "c").iter().map(|r| r.x).collect::<Vec<_>>(), [40.0, 140.0, 240.0]);
}

#[test]
fn qa_flex_justify_space_evenly() {
    let f = lay("<div id='c' style='display:flex;width:300px;justify-content:space-evenly'><span style='width:20px;height:10px'></span><span style='width:20px;height:10px'></span><span style='width:20px;height:10px'></span></div>");
    assert_eq!(flex_items(&f, "c").iter().map(|r| r.x).collect::<Vec<_>>(), [60.0, 140.0, 220.0]);
}

#[test]
fn qa_flex_justify_center_and_flex_end() {
    let f = lay("<div id='c' style='display:flex;width:300px;justify-content:center'><span style='width:20px;height:10px'></span><span style='width:20px;height:10px'></span></div>");
    assert_eq!(flex_items(&f, "c").iter().map(|r| r.x).collect::<Vec<_>>(), [130.0, 150.0]);
    let f = lay("<div id='c' style='display:flex;width:300px;justify-content:flex-end'><span style='width:20px;height:10px'></span><span style='width:20px;height:10px'></span></div>");
    assert_eq!(flex_items(&f, "c").iter().map(|r| r.x).collect::<Vec<_>>(), [260.0, 280.0]);
}

#[test]
fn qa_flex_align_items_center_uses_container_height() {
    // 固定高度容器的交叉轴是容器高度（60），不是最高 item 的高度（20）。
    let f = lay("<div id='c' style='display:flex;width:100px;height:60px;align-items:center'><div id='a' style='width:20px;height:10px'></div><div id='b' style='width:20px;height:20px'></div></div>");
    assert!(close(f.frag("a").rect.y, 25.0), "10px item 在 60px 容器里居中：{}", f.tree);
    assert!(close(f.frag("b").rect.y, 20.0), "20px item 在 60px 容器里居中：{}", f.tree);
}

#[test]
fn qa_flex_align_items_start_end_stretch() {
    let f = lay("<div id='c' style='display:flex;width:100px;height:60px;align-items:flex-start'><span style='width:20px;height:10px'></span></div>");
    assert!(close(f.frag("c").children[0].rect.y, 0.0), "{}", f.tree);
    let f = lay("<div id='c' style='display:flex;width:100px;height:60px;align-items:flex-end'><span style='width:20px;height:10px'></span></div>");
    assert!(close(f.frag("c").children[0].rect.y, 50.0), "{}", f.tree);
    // D-64 / L1-F04：旧断言把「显式 height:10px 被拉到 60」写成期望，该期望编码了 R21 缺陷。
    // 按 CSS 规范更正夹具为交叉轴尺寸 auto 的 item，断言 60 不变；显式尺寸的独立断言见下。
    // start/end 两条断言逐字保留，测试函数名不变。
    let f = lay("<div id='c' style='display:flex;width:100px;height:60px;align-items:stretch'><span style='width:20px'></span></div>");
    assert!(close(f.frag("c").children[0].rect.height, 60.0), "stretch 填满容器交叉轴：{}", f.tree);
}

#[test]
fn qa_flex_stretch_does_not_override_explicit_cross_size() {
    // D-64 / L1-F04：显式 height:10px 的 item 在 stretch 下保持 10px。
    let f = lay("<div id='c' style='display:flex;width:100px;height:60px;align-items:stretch'><span id='a' style='width:20px;height:10px'></span></div>");
    assert!(close(f.frag("a").rect.height, 10.0), "显式交叉尺寸不被拉伸：{}", f.tree);
}

#[test]
fn qa_flex_gap_and_wrap() {
    let f = lay("<div id='c' style='display:flex;width:100px;gap:8px'><span style='width:20px;height:10px'></span><span style='width:20px;height:10px'></span></div>");
    assert_eq!(flex_items(&f, "c").iter().map(|r| r.x).collect::<Vec<_>>(), [0.0, 28.0]);
    let f = lay("<div id='c' style='display:flex;width:50px;flex-wrap:wrap'><span style='width:30px;height:10px'></span><span style='width:30px;height:10px'></span><span style='width:30px;height:10px'></span></div>");
    assert_eq!(flex_items(&f, "c").iter().map(|r| (r.x, r.y)).collect::<Vec<_>>(), [(0.0, 0.0), (0.0, 10.0), (0.0, 20.0)]);
    assert!(close(f.frag("c").rect.height, 30.0), "{}", f.tree);
}

#[test]
fn qa_flex_column_and_basis() {
    let f = lay("<div id='c' style='display:flex;flex-direction:column;width:100px;align-items:center'><span style='width:20px;height:10px'></span><span style='width:20px;height:10px'></span></div>");
    assert_eq!(flex_items(&f, "c").iter().map(|r| (r.x, r.y)).collect::<Vec<_>>(), [(40.0, 0.0), (40.0, 10.0)]);
    let f = lay("<div id='c' style='display:flex;width:200px'><span style='flex-basis:50px;height:10px'></span><span style='flex-basis:150px;height:10px'></span></div>");
    let items = flex_items(&f, "c");
    assert_eq!(items.iter().map(|r| r.x).collect::<Vec<_>>(), [0.0, 50.0]);
    assert!(close(items[0].width, 50.0) && close(items[1].width, 150.0), "{items:?}");
}

#[test]
fn qa_flex_extreme_inputs_are_finite_and_never_panic() {
    let cases = [
        "<div id='c' style='display:flex;width:0px'><span style='flex-grow:1;height:10px'></span><span style='flex-grow:1;height:10px'></span></div>",
        "<div id='c' style='display:flex;width:80px'><span style='flex-grow:-1;flex-basis:0;height:10px'></span><span style='flex-grow:1;flex-basis:40px;height:10px'></span></div>",
        "<div id='c' style='display:flex;width:40px'><span style='width:1000px;height:10px'>supercalifragilisticexpialidocious</span></div>",
        "<div id='c' style='display:flex;flex-direction:row-reverse;flex-wrap:wrap-reverse;width:60px'><span style='width:50px;height:10px'></span><span style='width:50px;height:10px'></span></div>",
    ];
    for html in cases {
        let f = lay(html);
        assert!(f.tree.fragments().iter().all(|r| finite(r.rect)), "出现 NaN/Inf 坐标：{html}\n{}", f.tree);
    }
}

// ---------------------------------------------------------------- B07 溢出

#[test]
fn qa_overflow_hidden_sets_clip_and_keeps_full_content() {
    let f = lay("<div id='p' style='width:50px;height:20px;overflow:hidden'><div id='c' style='height:100px'></div></div>");
    assert_eq!(f.frag("p").clip, Some(Rect::new(0.0, 0.0, 50.0, 20.0)));
    assert!(close(f.frag("c").rect.height, 100.0), "裁剪只影响绘制：{}", f.tree);
}

#[test]
fn qa_overflow_scroll_and_auto_also_clip() {
    for value in ["scroll", "auto"] {
        let f = lay(&format!("<div id='p' style='width:50px;height:20px;overflow:{value}'></div>"));
        assert!(f.frag("p").clip.is_some(), "overflow:{value} 应裁剪");
    }
}

#[test]
fn qa_overflow_clip_helpers() {
    use zl_layout::overflow::{intersect, scrollbar, SCROLLBAR_WIDTH};
    let clip = Rect::new(10.0, 10.0, 100.0, 50.0);
    assert_eq!(intersect(Rect::new(0.0, 0.0, 30.0, 30.0), Some(clip)), Some(Rect::new(10.0, 10.0, 20.0, 20.0)));
    assert_eq!(intersect(Rect::new(200.0, 0.0, 30.0, 30.0), Some(clip)), None);
    assert_eq!(scrollbar(clip, Rect::new(0.0, 0.0, 100.0, 80.0)), Some(Rect::new(clip.right() - SCROLLBAR_WIDTH, clip.y, SCROLLBAR_WIDTH, clip.height)));
}

#[test]
fn qa_relative_positioned_clip_moves_with_the_box() {
    // clip 是页面坐标：相对定位平移盒子的同时必须平移裁剪盒，否则内容会被错误裁掉。
    let f = lay("<div id='p' style='position:relative;left:50px;width:40px;height:20px;overflow:hidden'><div id='c' style='width:40px;height:20px'></div></div>");
    let p = f.frag("p");
    assert!(close(p.rect.x, 50.0), "{}", f.tree);
    assert_eq!(p.clip, Some(Rect::new(50.0, 0.0, 40.0, 20.0)), "裁剪盒应随盒子平移：{}", f.tree);
}

// ---------------------------------------------------------------- B11 断行

#[test]
fn qa_comma_stays_on_the_rgb_line() {
    let f = lay("<div id='p' style='width:72px'><span>rgb()</span>, <span>hsl()</span></div>");
    let comma = f.frag("p").fragments_or_self_text(",");
    assert_eq!(comma.map(|r| r.rect.y), Some(0.0), "逗号留在 rgb() 那一行：{}", f.tree);
}

trait TextAt {
    /// 在子树中按文本内容查找片段。
    fn fragments_or_self_text(&self, text: &str) -> Option<&Fragment>;
}

impl TextAt for Fragment {
    fn fragments_or_self_text(&self, text: &str) -> Option<&Fragment> {
        if self.kind == FragmentKind::Text && self.text == text {
            return Some(self);
        }
        self.children.iter().find_map(|c| c.fragments_or_self_text(text))
    }
}

#[test]
fn qa_ascii_comma_glues_to_previous_word() {
    // a, 正好占满 24px 一行；b 必须另起一行，且不能出现一个独立的「,」片段在行首。
    let f = lay("<div id='p' style='width:24px'>a,<b>b</b></div>");
    let all = texts(f.frag("p"));
    assert!(all.contains(&"a,"), "逗号应与 a 粘成一个词：{all:?}\n{}", f.tree);
    assert!(!all.iter().any(|t| t.starts_with(',')), "逗号不能出现在行首：{all:?}\n{}", f.tree);
}

#[test]
fn qa_ascii_punctuation_never_starts_a_line_after_emergency_break() {
    // 超长英文单词按字符紧急断行时，也不能把 `,.;:!?)]}` 甩到下一行行首。
    let f = lay("<div id='p' style='width:24px'>abcd,efgh</div>");
    let line_starts: Vec<char> = f
        .frag("p")
        .children
        .iter()
        .filter(|c| c.kind == FragmentKind::Text)
        .filter_map(|c| c.text.chars().next())
        .collect();
    assert!(!line_starts.iter().any(|c| matches!(c, ',' | '.' | ';' | ':' | '!' | '?' | ')' | ']' | '}')), "行首标点：{line_starts:?}\n{}", f.tree);
}

#[test]
fn qa_opening_bracket_never_ends_a_line() {
    let f = lay("<div id='p' style='width:48px'>ab(<b>cd</b>) ef</div>");
    let line_ends: Vec<char> = f
        .frag("p")
        .children
        .iter()
        .filter(|c| c.kind == FragmentKind::Text)
        .filter_map(|c| c.text.chars().last())
        .collect();
    assert!(!line_ends.iter().any(|c| matches!(c, '(' | '[' | '{')), "行尾左括号：{line_ends:?}\n{}", f.tree);
}

#[test]
fn qa_no_leading_space_and_cjk_break_and_emergency_break() {
    let f = lay("<div id='p' style='width:48px'>abcdef ghij</div>");
    assert!(texts(f.frag("p")).iter().all(|t| !t.starts_with(' ')), "行首不应有空格：{}", f.tree);
    let f = lay("<div id='p' style='width:36px'>中文测试</div>");
    assert_eq!(texts(f.frag("p")), ["中文测", "试"], "CJK 仍可逐字断行：{}", f.tree);
    let f = lay("<div id='p' style='width:48px'>abcdefghij</div>");
    assert_eq!(texts(f.frag("p")), ["abcd", "efgh", "ij"], "长英文紧急断行：{}", f.tree);
}

// ---------------------------------------------------------------- B08 垂直对齐与 UA

#[test]
fn qa_vertical_align_top_aligns_different_heights() {
    let f = lay("<div id='p'><span id='a' style='display:inline-block;height:10px;vertical-align:top'></span><span id='b' style='display:inline-block;height:30px;vertical-align:top'></span></div>");
    assert!(close(f.frag("a").rect.y, f.frag("b").rect.y), "{}", f.tree);
}

#[test]
fn qa_vertical_align_bottom_and_baseline() {
    let f = lay("<div id='p'><span id='a' style='display:inline-block;height:10px;vertical-align:bottom'></span><span id='b' style='display:inline-block;height:30px;vertical-align:bottom'></span></div>");
    assert!(close(f.frag("a").rect.bottom(), f.frag("b").rect.bottom()), "底对齐：{}", f.tree);
    let f = lay("<div id='p'><span id='a' style='display:inline-block;height:10px'></span><span id='b' style='display:inline-block;height:30px'></span></div>");
    assert!(close(f.frag("a").rect.bottom(), f.frag("b").rect.bottom()), "基线对齐：{}", f.tree);
}

#[test]
fn qa_demo_two_columns_top_aligned() {
    // demo.html 的 .column 模式：两个 328px 的 inline-block + vertical-align:top。
    let f = lay("<div id='p' style='width:720px'><div id='l' style='display:inline-block;width:328px;height:40px;vertical-align:top'></div><div id='r' style='display:inline-block;width:328px;height:120px;vertical-align:top'></div></div>");
    assert!(close(f.frag("l").rect.y, f.frag("r").rect.y), "两列顶对齐：{}", f.tree);
    assert!(close(f.frag("l").rect.x, 0.0) && close(f.frag("r").rect.x, 328.0), "{}", f.tree);
}

#[test]
fn qa_button_ua_style() {
    let dom = zl_html::parse(b"<button id='b'>ok</button>");
    let styles = compute_styles(&dom, &[], W, H);
    let node = dom.descendants(dom.document()).find(|&n| dom.id(n) == Some("b")).unwrap();
    let style = styles.get(node).unwrap();
    assert_eq!(style.display, Display::InlineBlock);
    assert_eq!(style.vertical_align, zl_css::VerticalAlign::Middle);
    assert_eq!(style.padding.top, Length::Px(2.0));
    assert_eq!(style.padding.left, Length::Px(8.0));
    assert_eq!(style.border_width.top, 2.0);
    assert_eq!(style.background, zl_geom::Color::rgb8(232, 232, 232));
}

// ---------------------------------------------------------------- CSS 属性解析

#[test]
fn qa_m2_longhands_are_parsed() {
    let dom = zl_html::parse(
        b"<div id='x' style='position:absolute;top:1px;right:2%;bottom:auto;left:3px;z-index:7;\
          vertical-align:middle;visibility:hidden;float:right;clear:both;overflow:auto;\
          flex-direction:column;flex-wrap:wrap;flex-grow:2;flex-shrink:0;flex-basis:40px;\
          justify-content:space-evenly;align-items:flex-end;gap:9px'></div>",
    );
    let styles = compute_styles(&dom, &[], 400.0, 300.0);
    let node = dom.descendants(dom.document()).find(|&n| dom.id(n) == Some("x")).unwrap();
    let s = styles.get(node).unwrap();
    assert_eq!(s.position, Position::Absolute);
    assert_eq!(s.insets.top, Length::Px(1.0));
    assert_eq!(s.insets.right, Length::Percent(2.0));
    assert_eq!(s.insets.bottom, Length::Auto);
    assert_eq!(s.z_index, 7);
    assert_eq!(s.vertical_align, zl_css::VerticalAlign::Middle);
    assert_eq!(s.visibility, Visibility::Hidden);
    assert_eq!(s.float, Float::Right);
    assert_eq!(s.clear, zl_css::Clear::Both);
    assert_eq!(s.overflow, Overflow::Auto);
    assert_eq!(s.flex_direction, zl_css::FlexDirection::Column);
    assert_eq!(s.flex_wrap, zl_css::FlexWrap::Wrap);
    assert_eq!(s.flex_grow, 2.0);
    assert_eq!(s.flex_shrink, 0.0);
    assert_eq!(s.flex_basis, Length::Px(40.0));
    assert_eq!(s.justify_content, zl_css::JustifyContent::SpaceEvenly);
    assert_eq!(s.align_items, zl_css::AlignItems::End);
    assert!(close(s.gap, 9.0));
}

#[test]
fn qa_flex_shorthand_expands_to_three_longhands() {
    let dom = zl_html::parse(b"<div id='x' style='flex:2 0 30px'></div>");
    let styles = compute_styles(&dom, &[], W, H);
    let node = dom.descendants(dom.document()).find(|&n| dom.id(n) == Some("x")).unwrap();
    let s = styles.get(node).unwrap();
    assert_eq!((s.flex_grow, s.flex_shrink, s.flex_basis), (2.0, 0.0, Length::Px(30.0)));
}
