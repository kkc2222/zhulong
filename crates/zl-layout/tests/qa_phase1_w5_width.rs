//! W5 两栏宽度夹具（T04-B3 / D-220）。
//!
//! `box-sizing:border-box; width:100%` 必须把内边距与边框算进显式宽度，
//! 否则两栏各多出 padding/border，右栏被裁切；默认 `content-box` 行为不变。

use zl_css::{compute_styles, parse_stylesheet};
use zl_dom::{Dom, NodeId};
use zl_layout::{layout_viewport, Fragment, FragmentKind, LayoutTree};
use zl_text::BitmapFont;

struct Fixture {
    dom: Dom,
    tree: LayoutTree,
}

fn lay(html: &str) -> Fixture {
    let dom = zl_html::parse(html.as_bytes());
    let sheet = parse_stylesheet(
        "*{box-sizing:border-box} #wrap{width:800px} .col{display:inline-block;width:50%;padding:20px;border:5px solid #888} \
         #title{box-sizing:border-box;width:100%;padding:10px;border:2px solid #888}",
    );
    let styles = compute_styles(&dom, std::slice::from_ref(&sheet), 800.0, 600.0);
    let tree = layout_viewport(&dom, &styles, 800.0, 600.0, &BitmapFont);
    Fixture { dom, tree }
}

impl Fixture {
    fn node(&self, id: &str) -> NodeId {
        self.dom.descendants(self.dom.document()).find(|&n| self.dom.id(n) == Some(id))
            .unwrap_or_else(|| panic!("没有 id={id}：\n{}", self.tree))
    }

    fn frag(&self, id: &str) -> &Fragment {
        let node = self.node(id);
        self.tree.fragments().into_iter().find(|fragment| fragment.node == Some(node))
            .unwrap_or_else(|| panic!("id={id} 没有片段：\n{}", self.tree))
    }
}

#[test]
fn 两栏各半且右栏不与左栏重叠() {
    let fixture = lay(
        "<html><body><div id=wrap>\
           <div id=left class=col><p>左栏正文</p></div>\
           <div id=right class=col><p>右栏正文</p></div>\
         </div></body></html>",
    );
    let left = fixture.frag("left");
    let right = fixture.frag("right");
    assert!(
        (left.rect.width - 400.0).abs() < 0.05,
        "border-box 下每栏总宽应为 400：{}",
        fixture.tree
    );
    assert!(
        right.rect.x >= left.rect.x + left.rect.width - 0.05,
        "右栏不得压到左栏：左 {:?} / 右 {:?}",
        left.rect,
        right.rect
    );
    let wrap = fixture.frag("wrap");
    assert!(
        right.rect.right() <= wrap.rect.right() + 0.05,
        "右栏不得越过包含块：右 {:?} / 容器 {:?}",
        right.rect,
        wrap.rect
    );
}

#[test]
fn 标题保持单节点连续文本() {
    let fixture = lay(
        "<html><body><div id=wrap><h1 id=title>HTML 教程与入门示例</h1></div></body></html>",
    );
    let title = fixture.frag("title");
    assert!(title.rect.width <= 800.05, "标题盒不得溢出：{:?}", title.rect);
    let text_fragments: Vec<&Fragment> = fixture
        .tree
        .fragments()
        .into_iter()
        .filter(|fragment| fragment.kind == FragmentKind::Text && fragment.text.contains("HTML 教程"))
        .collect();
    assert_eq!(text_fragments.len(), 1, "标题文本应保持单节点连续，实际：{}", fixture.tree);
}
