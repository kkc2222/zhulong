//! Round 2 攻击性验收：针对 `5f55ebf` 的每处修复追加新场景，
//! 不重复 Round 1 的断言。期望值按 CSS / PRD 写，不从实现反抄。

#![forbid(unsafe_code)]

use zl_css::{compute_styles, Display, Length, Position, Style};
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

// ---------------------------------------------------------- 外边距合并（S1）

#[test]
fn r2_margin_negative_positive_three_siblings() {
    let f = lay("<div><div id='a' style='height:10px;margin-bottom:-5px'></div><div id='b' style='height:10px;margin:16px 0'></div><div id='c' style='height:10px;margin-top:-8px'></div></div>");
    // a.bottom=10, collapse(-5,16)=11 -> b.y=21; b.bottom=31, collapse(16,-8)=8 -> c.y=39
    assert!(near(f.frag("a").rect.y, 0.0) && near(f.frag("b").rect.y, 21.0) && near(f.frag("c").rect.y, 39.0), "{}", f.tree);
}

#[test]
fn r2_margin_three_level_document_height_covers_content() {
    // 三层外边距合并后，文档高度必须覆盖最后一个盒子的底部。
    let f = lay("<div id='g' style='margin-top:10px'><div id='p' style='margin-top:30px'><div id='c' style='height:10px'></div></div></div>");
    let bottom = f.frag("c").rect.bottom();
    assert!(f.tree.content_height + 0.05 >= bottom, "文档高 {} < 内容底 {}，底部内容会被滚动裁掉：\n{}", f.tree.content_height, bottom, f.tree);
    assert!(near(f.tree.content_height, 40.0), "期望 30 合并上边距 + 10 内容：\n{}", f.tree);
}

#[test]
fn r2_margin_empty_block_between_siblings() {
    let f = lay("<div><div id='a' style='height:10px;margin-bottom:12px'></div><div id='e' style='margin:20px 0'></div><div id='b' style='height:10px;margin-top:6px'></div></div>");
    // collapse(12,20)=20 -> e.y=10+20=30；collapse(20,6)=20 -> b.y=30+20=50
    assert!(near(f.frag("e").rect.y, 30.0), "空块起点：\n{}", f.tree);
    assert!(near(f.frag("b").rect.y, 50.0), "{}", f.tree);
}

#[test]
fn r2_margin_percent_height_container_is_finite() {
    let f = lay_at("<div id='p' style='height:50%'><div id='a' style='height:10px;margin-top:16px'></div><div id='b' style='height:10px;margin:16px 0'></div></div>", 400.0, 300.0);
    assert!(near(f.frag("p").rect.height, 150.0), "50% 解析为 150：\n{}", f.tree);
    assert!(near(f.frag("a").rect.y, 16.0) && near(f.frag("b").rect.y, 42.0), "{}", f.tree);
    assert!(f.tree.fragments().iter().all(|r| finite(r.rect)));
}

#[test]
fn r2_margin_padding_border_are_hard_barriers() {
    for css in ["padding:1px", "border:1px solid black"] {
        let f = lay(&format!("<div id='p' style='{css}'><div id='c' style='height:10px;margin:16px 0'></div></div>"));
        assert!(near(f.frag("p").rect.y, 0.0), "{css} 阻断合并：\n{}", f.tree);
        assert!(near(f.frag("c").rect.y, 17.0), "{css}：\n{}", f.tree);
    }
}

// ---------------------------------------------------------- relative（S2）

#[test]
fn r2_relative_nested_does_not_change_any_flow_position() {
    let f = lay("<div><div id='a' style='position:relative;top:10px;left:5px;height:10px'><div id='b' style='position:relative;top:20px;height:10px'></div></div><div id='s' style='height:10px'></div></div>");
    assert!(near(f.frag("a").rect.y, 10.0) && near(f.frag("b").rect.y, 30.0), "视觉位置：\n{}", f.tree);
    assert!(near(f.frag("s").rect.y, 10.0), "兄弟只按流位置排：\n{}", f.tree);
    assert!(
        near(f.frag("a").flow_rect.y, 0.0) && near(f.frag("b").flow_rect.y, 0.0),
        "flow_rect 未记录视觉偏移：a={:?} b={:?} s={:?}\n{}",
        f.frag("a").flow_rect,
        f.frag("b").flow_rect,
        f.frag("s").flow_rect,
        f.tree
    );
}

#[test]
fn r2_relative_with_margin_collapse_keeps_sibling_gap() {
    let f = lay("<div id='p' style='margin-top:10px'><div id='r' style='position:relative;top:50px;height:10px;margin-top:20px'></div><div id='s' style='height:10px'></div></div>");
    // 20 与 10 合并为 20；兄弟在流里紧跟 r，不能因 top:50 被推下去
    assert!(near(f.frag("r").rect.y, 70.0), "r 视觉位置：\n{}", f.tree);
    assert!(near(f.frag("s").rect.y, 30.0), "兄弟应在 20+10：\n{}", f.tree);
}

#[test]
fn r2_relative_ancestor_is_absolute_containing_block() {
    let f = lay("<div id='r' style='position:relative;left:20px;top:10px;width:100px;height:60px'><div id='abs' style='position:absolute;left:5px;top:7px;width:10px;height:10px'></div></div>");
    assert!(near(f.frag("abs").rect.x, 25.0) && near(f.frag("abs").rect.y, 17.0), "绝对子盒随 relative 祖先一起偏移：\n{}", f.tree);
}

#[test]
fn r2_relative_clip_moves_with_visual_box() {
    let f = lay("<div id='r' style='position:relative;left:50px;top:5px;width:40px;height:20px;overflow:hidden'><div id='c' style='width:40px;height:20px'></div></div>");
    assert_eq!(f.frag("r").clip, Some(Rect::new(50.0, 5.0, 40.0, 20.0)), "裁剪盒随视觉盒平移：\n{}", f.tree);
}

// ---------------------------------------------------------- flex（S3/S4）

#[test]
fn r2_flex_weighted_shrink_and_positions() {
    let f = lay("<div id='c' style='display:flex;width:240px'><div id='a' style='flex:1 1 100px;height:10px'></div><div id='b' style='flex:0 2 100px;height:10px'></div><div id='d' style='flex:0 3 100px;height:10px'></div></div>");
    let rs: Vec<_> = ["a", "b", "d"].iter().map(|id| f.frag(id).rect).collect();
    assert_eq!(rs.iter().map(|r| r.width).collect::<Vec<_>>(), [90.0, 80.0, 70.0], "按 shrink 权重 1:2:3 分担 -60：\n{}", f.tree);
    assert_eq!(rs.iter().map(|r| r.x).collect::<Vec<_>>(), [0.0, 90.0, 170.0], "无重叠无溢出：\n{}", f.tree);
}

#[test]
fn r2_flex_basis_percent_and_mixed_grow() {
    let f = lay("<div id='c' style='display:flex;width:200px'><div id='a' style='flex-basis:25%;height:10px'></div><div id='b' style='flex-basis:50%;flex-grow:1;height:10px'></div></div>");
    assert!(near(f.frag("a").rect.width, 50.0) && near(f.frag("b").rect.width, 150.0), "百分比 basis + 剩余全给 grow：\n{}", f.tree);
}

#[test]
fn r2_flex_stretch_with_margins() {
    let f = lay("<div id='c' style='display:flex;width:100px;height:80px;align-items:stretch'><div id='a' style='width:20px;margin:10px 0'></div></div>");
    let a = f.frag("a").rect;
    assert!(near(a.y, 10.0) && near(a.height, 60.0), "交叉轴拉伸要扣掉 margin：\n{}", f.tree);
}

#[test]
fn r2_flex_column_grow_and_cross_start() {
    let f = lay("<div id='c' style='display:flex;flex-direction:column;width:100px;height:200px;align-items:flex-start'><div id='a' style='flex-grow:1;width:10px'></div><div id='b' style='flex-grow:1;width:10px'></div></div>");
    assert!(near(f.frag("a").rect.x, 0.0) && near(f.frag("b").rect.x, 0.0), "交叉轴不拉伸：\n{}", f.tree);
    assert!(near(f.frag("a").rect.height, 100.0) && near(f.frag("b").rect.y, 100.0), "主轴 grow 等分：\n{}", f.tree);
}

#[test]
fn r2_flex_wrap_multiline_alignment_stays_in_container() {
    let f = lay("<div id='c' style='display:flex;width:50px;height:60px;flex-wrap:wrap;align-items:center'><span style='width:30px;height:10px'></span><span style='width:30px;height:10px'></span><span style='width:30px;height:10px'></span></div>");
    assert_eq!(f.frag("c").children.len(), 3);
    assert!(f.tree.fragments().iter().all(|r| finite(r.rect)), "NaN/Inf：\n{}", f.tree);
    assert!(f.frag("c").children.iter().all(|r| r.rect.y >= 0.0 && r.rect.bottom() <= 60.01), "行不得越出容器：\n{}", f.tree);
}

#[test]
fn r2_flex_extreme_inputs_no_panic_no_negative_size() {
    for html in [
        "<div id='c' style='display:flex;width:0px;height:0px'><div style='flex:1 1 0;height:10px'></div></div>",
        "<div id='c' style='display:flex;width:1px;height:1px'><div style='flex:2 5 90%;height:10px'></div></div>",
        "<div id='c' style='display:flex;width:80px'><div style='flex-grow:-1;flex-shrink:-1;height:10px'></div></div>",
        "<div id='c' style='display:flex;width:60px;flex-wrap:wrap'><div style='flex:1 1 1000px;height:10px'>supercalifragilisticexpialidocious</div></div>",
    ] {
        let f = lay(html);
        assert!(f.tree.fragments().iter().all(|r| finite(r.rect) && r.rect.width >= 0.0 && r.rect.height >= 0.0), "异常几何：{html}\n{}", f.tree);
    }
}

// ---------------------------------------------------------- 定位（S6）

#[test]
fn r2_absolute_inside_absolute_ancestor() {
    let f = lay("<div id='o' style='position:absolute;left:10px;top:20px;width:200px;height:100px'><div id='a' style='position:absolute;left:5px;top:7px;width:10px;height:10px'></div></div>");
    assert!(near(f.frag("a").rect.x, 15.0) && near(f.frag("a").rect.y, 27.0), "{}", f.tree);
}

#[test]
fn r2_absolute_inside_fixed_ancestor() {
    let f = lay("<div id='o' style='position:fixed;left:30px;top:40px;width:200px;height:100px'><div id='a' style='position:absolute;left:5px;top:7px;width:10px;height:10px'></div></div>");
    assert!(near(f.frag("a").rect.x, 35.0) && near(f.frag("a").rect.y, 47.0), "{}", f.tree);
}

#[test]
fn r2_absolute_uses_nearest_of_two_positioned_ancestors() {
    let f = lay("<div id='o' style='position:relative;left:10px;top:10px;width:300px;height:200px'><div id='m' style='position:relative;left:20px;top:30px;width:200px;height:150px'><div id='a' style='position:absolute;left:5px;top:7px;width:10px;height:10px'></div></div></div>");
    assert!(near(f.frag("a").rect.x, 35.0) && near(f.frag("a").rect.y, 47.0), "取最近祖先 m：\n{}", f.tree);
}

#[test]
fn r2_absolute_no_positioned_ancestor_uses_viewport() {
    let f = lay_at("<div id='a' style='position:absolute;right:10px;bottom:20px;width:30px;height:30px'></div>", 400.0, 300.0);
    assert!(near(f.frag("a").rect.x, 360.0) && near(f.frag("a").rect.y, 250.0), "{}", f.tree);
}

#[test]
fn r2_absolute_ancestor_collapse_shift_is_accounted() {
    // 祖先自身被外层 margin 合并移动后，绝对子盒仍应贴着祖先的最终 padding box。
    let f = lay("<div style='margin-top:10px'><div id='p' style='position:relative;height:20px;margin-top:30px'><div id='a' style='position:absolute;left:5px;top:7px;width:10px;height:10px'></div></div></div>");
    let (p, a) = (f.frag("p"), f.frag("a"));
    assert!(near(a.rect.y, p.rect.y + 7.0), "绝对子盒应随祖先最终位置：{} vs {}\n{}", a.rect.y, p.rect.y, f.tree);
}

#[test]
fn r2_absolute_later_sibling_is_not_a_containing_block() {
    // 后面的兄弟即使 position:relative 也不是祖先，不能作为包含块。
    let f = lay_at("<div id='a' style='position:absolute;left:5px;top:7px;width:10px;height:10px'></div><div style='position:relative;left:100px;top:100px;width:50px;height:50px'></div>", 400.0, 300.0);
    assert!(near(f.frag("a").rect.x, 5.0) && near(f.frag("a").rect.y, 7.0), "{}", f.tree);
}

// ---------------------------------------------------------- 浮动（S7）

#[test]
fn r2_float_mixed_left_right_and_clear() {
    let f = lay("<div id='p' style='width:200px'><span style='float:left;width:30px;height:30px'></span><span style='float:right;width:40px;height:30px'></span><div id='c' style='clear:both;height:10px'></div></div>");
    assert!(f.frag("c").rect.y >= 30.0, "clear:both 应落到两侧浮动之下：\n{}", f.tree);
}

#[test]
fn r2_float_negative_margin_does_not_panic() {
    let f = lay("<div id='p' style='width:200px'><span style='float:left;width:30px;height:20px;margin-right:-10px'></span><span id='t'>abcdefghij</span></div>");
    assert!(f.tree.fragments().iter().all(|r| finite(r.rect)), "{}", f.tree);
}

#[test]
fn r2_float_wider_than_container_is_clamped() {
    let f = lay("<div id='p' style='width:50px'><span id='fl' style='float:left;width:200px;height:20px'></span><span id='t'>abcdefghij</span></div>");
    assert!(f.tree.fragments().iter().all(|r| finite(r.rect) && r.rect.width >= 0.0), "{}", f.tree);
}

// ---------------------------------------------------------- 断行（S8）

#[test]
fn r2_kinsoku_all_forbidden_punctuation() {
    let f = lay("<div id='p' style='width:36px'>ab,cd.ef;gh:ij!kl?mn)op]qr}st</div>");
    let starts: Vec<char> = texts(f.frag("p")).into_iter().filter_map(|t| t.chars().next()).collect();
    assert!(!starts.iter().any(|c| matches!(c, ',' | '.' | ';' | ':' | '!' | '?' | ')' | ']' | '}')), "标点落行首：{starts:?}\n{}", f.tree);
    assert!(!texts(f.frag("p")).iter().any(|t| t.is_empty()), "不应产生空文本片段：\n{}", f.tree);
}

#[test]
fn r2_kinsoku_open_brackets_never_end_line() {
    let f = lay("<div id='p' style='width:36px'>ab(cd[ef{gh</div>");
    let ends: Vec<char> = texts(f.frag("p")).into_iter().filter_map(|t| t.chars().last()).collect();
    assert!(!ends.iter().any(|c| matches!(c, '(' | '[' | '{')), "左括号落行尾：{ends:?}\n{}", f.tree);
}

#[test]
fn r2_kinsoku_normalize_glue_does_not_change_style() {
    // 开启标点与后一个行内元素成组时，不能继承后一个元素的样式。
    let f = lay("<div id='p' style='width:100px'><span style='color:red'>ab(<b>cd</b></span></div>");
    let open = f.tree.fragments().into_iter().find(|fr| fr.kind == zl_layout::FragmentKind::Text && fr.text == "(");
    if let Some(fr) = open {
        assert_eq!(fr.style.font_weight, 400, "开启标点不应继承 <b> 的字重：{:?}\n{}", fr.style, f.tree);
        assert_eq!(fr.style.color, zl_geom::Color::rgb8(255, 0, 0), "颜色也不应被改写：\n{}", f.tree);
    }
}

#[test]
fn r2_kinsoku_rgb_comma_regression_narrow_width() {
    for width in [60.0, 72.0, 84.0] {
        let f = lay(&format!("<div id='p' style='width:{width}px'><span>rgb()</span>, <span>hsl()</span></div>"));
        let comma = f.tree.fragments().into_iter().find(|fr| fr.kind == zl_layout::FragmentKind::Text && fr.text == ",").unwrap_or_else(|| panic!("width={width} 找不到逗号：\n{}", f.tree));
        let rgb = f.tree.fragments().into_iter().find(|fr| fr.kind == zl_layout::FragmentKind::Text && fr.text == "rgb()").unwrap();
        // 无论逗号是挤进本行还是悬挂在行尾，都必须在 rgb() 这一行，不能另起一行。
        assert!(near(comma.rect.y, rgb.rect.y), "width={width} 逗号落到了下一行：\n{}", f.tree);
        assert!(comma.rect.x >= rgb.rect.right() - 0.05, "width={width} 逗号位置异常：\n{}", f.tree);
    }
}

fn texts(frag: &Fragment) -> Vec<&str> {
    fn walk<'a>(f: &'a Fragment, out: &mut Vec<&'a str>) {
        if f.kind == zl_layout::FragmentKind::Text {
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

#[test]
fn r2_cjk_punctuation_and_emergency_break() {
    let f = lay("<div id='p' style='width:36px'>你好，世界！测试。</div>");
    assert!(f.tree.fragments().iter().all(|r| finite(r.rect)), "{}", f.tree);
    let f = lay("<div id='p' style='width:12px'>abcdef</div>");
    assert!(texts(f.frag("p")).iter().all(|t| !t.is_empty()), "紧急断行产生空片段：\n{}", f.tree);
}

#[test]
fn r2_initial_style_has_flow_rect_and_display() {
    let s = Style::INITIAL;
    assert_eq!(s.display, Display::Inline);
    assert_eq!(s.position, Position::Static);
    assert_eq!(s.flex_basis, Length::Auto);
}
