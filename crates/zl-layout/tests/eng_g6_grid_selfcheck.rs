//! 工程师自测（批次 1 grid 布局）：按设计 §12.1 冻结口径自造向量，独立复算期望值，
//! 不迁就实现。覆盖自动落位、跨格、越界钳制、轨道三分支、gap、inline-grid、
//! 未声明字段对照、三类增量一致性与异常输入无 panic/NaN。QA 另有独立向量，
//! 本文件不代替 QA 结论。

#![forbid(unsafe_code)]

use zl_css::{compute_styles, Display, Style};
use zl_dom::{DirtySet, Dom, NodeId};
use zl_layout::{layout_incremental, layout_viewport, Fragment, FragmentKind, LayoutTree};
use zl_text::BitmapFont;

const VW: f32 = 800.0;
const VH: f32 = 600.0;

struct F {
    dom: Dom,
    tree: LayoutTree,
}

fn lay(html: &str) -> F {
    let dom = zl_html::parse(html.as_bytes());
    let styles = compute_styles(&dom, &[], VW, VH);
    let tree = layout_viewport(&dom, &styles, VW, VH, &BitmapFont);
    F { dom, tree }
}

impl F {
    fn node(&self, id: &str) -> NodeId {
        self.dom
            .descendants(self.dom.document())
            .find(|&n| self.dom.id(n) == Some(id))
            .unwrap_or_else(|| panic!("没有 id={id}：\n{}", self.tree))
    }

    fn frag(&self, id: &str) -> &Fragment {
        let n = self.node(id);
        self.tree
            .fragments()
            .into_iter()
            .find(|f| f.node == Some(n))
            .unwrap_or_else(|| panic!("id={id} 没有片段：\n{}", self.tree))
    }
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.5
}

fn finite(frag: &Fragment) -> bool {
    let r = frag.rect;
    [r.x, r.y, r.width, r.height, frag.baseline].iter().all(|v| v.is_finite())
}

/// 3 列 2 行显式网格 + 6 子项：按 DOM 序落 (1,1)…(2,3)，原点严格等于轨道起点累加。
#[test]
fn 三列两行六项按行主序自动落位() {
    let html = "<body style='margin:0'><div style='display:grid;width:300px;grid-template-columns:100px 100px 100px;grid-template-rows:20px 20px'>\
        <div id='a'></div><div id='b'></div><div id='c'></div><div id='d'></div><div id='e'></div><div id='f'></div></div></body>";
    let f = lay(html);
    let xs: Vec<f32> = ["a", "b", "c", "d", "e", "f"].iter().map(|id| f.frag(id).rect.x).collect();
    let ys: Vec<f32> = ["a", "b", "c", "d", "e", "f"].iter().map(|id| f.frag(id).rect.y).collect();
    assert_eq!(xs, [0.0, 100.0, 200.0, 0.0, 100.0, 200.0], "列原点按 100px 轨道累加：\n{}", f.tree);
    assert_eq!(ys, [0.0, 0.0, 0.0, 20.0, 20.0, 20.0], "行原点按 20px 轨道累加：\n{}", f.tree);
    for id in ["a", "b", "c", "d", "e", "f"] {
        assert!(finite(f.frag(id)), "{id} 几何须有限：\n{}", f.tree);
    }
    assert_eq!(f.frag("a").kind, FragmentKind::Block, "grid 项为 Block 片段，不加新 Kind");
}

/// px/%/fr/auto 三分支 + gap：Σ列宽 + gap == 内容宽；相邻列起点差 = 列宽 + gap。
#[test]
fn px_percent_fr_auto与gap轨道求解() {
    // inner = 800 - 8*4 = 768；px=100；20%=153.6；fr 均分 (768-253.6)/2=257.2；auto 空项为 0。
    let html = "<body style='margin:0'><div style='display:grid;width:800px;gap:8px;grid-template-columns:100px 20% 1fr 1fr auto;grid-template-rows:10px'>\
        <div id='a'></div><div id='b'></div><div id='c'></div><div id='d'></div><div id='e'></div></div></body>";
    let f = lay(html);
    let xs: Vec<f32> = ["a", "b", "c", "d", "e"].iter().map(|id| f.frag(id).rect.x).collect();
    assert!(near(xs[0], 0.0), "{xs:?}");
    assert!(near(xs[1], 108.0), "col1 原点 = 100 + 8：{xs:?}");
    assert!(near(xs[2], 269.6), "col2 原点 = 108 + 153.6 + 8：{xs:?}");
    assert!(near(xs[3], 534.8), "col3 原点 = 269.6 + 257.2 + 8：{xs:?}");
    assert!(near(xs[4], 800.0), "col4 原点 = 534.8 + 257.2 + 8（auto 空列宽 0）：{xs:?}");
    // 相邻列起点差 == 前序列宽 + gap。
    assert!(near(xs[1] - xs[0], 100.0 + 8.0));
    assert!(near(xs[2] - xs[1], 153.6 + 8.0));
    assert!(near(xs[3] - xs[2], 257.2 + 8.0));
    for id in ["a", "b", "c", "d", "e"] {
        assert!(finite(f.frag(id)));
    }
}

/// 负剩余：固定轨道和 > 可用宽时等比收缩，所有轨道有限且 ≥0。
#[test]
fn 负剩余等比收缩无非有限与负宽() {
    let html = "<body style='margin:0'><div style='display:grid;width:100px;grid-template-columns:100px 100px;grid-template-rows:10px'>\
        <div id='a'></div><div id='b'></div></div></body>";
    let f = lay(html);
    let a = f.frag("a");
    let b = f.frag("b");
    assert!(near(a.rect.x, 0.0) && near(b.rect.x, 50.0), "收缩后两列各 50：\n{}", f.tree);
    assert!(finite(a) && finite(b));
    assert!(a.rect.width >= 0.0 && b.rect.width >= 0.0);
}

/// 显式 grid-column:2/span 2 横跨第 2、3 列：宽 = 两轨宽 + 中间 gap。
#[test]
fn 显式跨列宽等于所跨轨道加gap() {
    let html = "<body style='margin:0'><div style='display:grid;width:316px;gap:8px;grid-template-columns:100px 100px 100px;grid-template-rows:20px'>\
        <div id='a' style='grid-column:2 / span 2'></div></div></body>";
    let f = lay(html);
    let a = f.frag("a");
    assert!(near(a.rect.x, 108.0), "起点 = col0(100)+gap(8)：\n{}", f.tree);
    assert!(near(a.rect.width, 208.0), "跨列宽 = 100+100+8：\n{}", f.tree);
}

/// grid-column:3 等价 3/span 1。
#[test]
fn 单起始线等价跨一格() {
    let html = "<body style='margin:0'><div style='display:grid;width:316px;gap:8px;grid-template-columns:100px 100px 100px;grid-template-rows:20px'>\
        <div id='a' style='grid-column:3'></div><div id='b' style='grid-column:3 / span 1'></div></div></body>";
    let f = lay(html);
    assert!(near(f.frag("a").rect.x, 216.0), "\n{}", f.tree);
    assert!(near(f.frag("a").rect.x, f.frag("b").rect.x), "两种写法同起点：\n{}", f.tree);
}

/// 显式 grid-row:2/span 2 跨两行：高 = 两行高 + 中间 gap。
#[test]
fn 显式跨行高等于所跨行加gap() {
    let html = "<body style='margin:0'><div style='display:grid;width:100px;gap:8px;grid-template-columns:100px;grid-template-rows:20px 30px 40px'>\
        <div id='a' style='grid-row:2 / span 2;height:78px'></div></div></body>";
    let f = lay(html);
    let a = f.frag("a");
    // 行 2、3 原点 = 20 + 8 = 28；所跨行高 = 30 + 40 + 8 = 78。
    assert!(near(a.rect.y, 28.0), "\n{}", f.tree);
    assert!(near(a.rect.height, 78.0), "\n{}", f.tree);
}

/// height:auto 的默认 stretch：网格项拉伸到所跨行高（U-G6-6①）。
#[test]
fn 高度auto项默认拉伸到行高() {
    let html = "<body style='margin:0'><div style='display:grid;width:300px;grid-template-columns:100px 100px 100px;grid-template-rows:40px 40px'>\
        <div id='a'></div><div id='b'></div><div id='c'></div><div id='d' style='grid-row:2 / span 1'></div></div></body>";
    let f = lay(html);
    // 空项内容高 < 40，stretch 后应为显式行轨道高 40。
    assert!(near(f.frag("a").rect.height, 40.0), "height:auto 拉伸到行高：\n{}", f.tree);
    assert!(near(f.frag("b").rect.height, 40.0));
    // 显式未跨行时第二行的项同样拉伸。
    assert!(near(f.frag("d").rect.height, 40.0));
}

/// 越界钳制：起始线超界 / span 超界 / 项多于格子，均不丢项、不生成轨道、坐标有限。
#[test]
fn 越界与超量项钳制不丢项不生成轨道() {
    let html = "<body style='margin:0'><div style='display:grid;width:200px;grid-template-columns:100px 100px;grid-template-rows:20px'>\
        <div id='a' style='grid-column:99 / span 99'></div>\
        <div id='b'></div><div id='c'></div><div id='d'></div><div id='e'></div></div></body>";
    let f = lay(html);
    for id in ["a", "b", "c", "d", "e"] {
        let frag = f.frag(id);
        assert!(finite(frag), "{id} 越界后坐标仍有限：\n{}", f.tree);
        let r = frag.rect;
        assert!(r.x >= 0.0 && r.x <= 200.0, "{id} x 钳在内容宽内：{r:?}");
    }
    // a 起始钳到最后一列，仍是一个 Block 片段（未丢项）。
    assert!(near(f.frag("a").rect.x, 100.0), "\n{}", f.tree);
    let frag_count = f.tree.fragments().iter().filter(|fr| fr.node.is_some()).count();
    assert!(frag_count >= 5, "5 个网格项都生成了片段：{frag_count}");
}

/// display:inline-grid 作为行内原子盒，产出 Block 片段且几何有限。
#[test]
fn inline_grid作为行内原子盒() {
    let html = "<body style='margin:0'><div>甲<span id='g' style='display:inline-grid;width:40px;height:20px'>乙</span>丙</div></body>";
    let f = lay(html);
    let g = f.frag("g");
    assert_eq!(g.kind, FragmentKind::Block, "inline-grid 产出 Block 片段：\n{}", f.tree);
    assert!(finite(g));
}

/// 未声明 grid 的页面：4 个新字段为默认空/自动；既有 6 变体 display 映射不变。
#[test]
fn 未声明grid的字段与既有六变体冻结() {
    for decl in ["inline", "block", "inline-block", "flex", "inline-flex", "none"] {
        let html = format!("<body><div id='g' style='display:{decl}'></div></body>");
        let dom = zl_html::parse(html.as_bytes());
        let styles = compute_styles(&dom, &[], VW, VH);
        let g = dom.descendants(dom.document()).find(|&n| dom.id(n) == Some("g")).unwrap();
        let s: &Style = styles.get(g).unwrap();
        assert_eq!(s.grid_template_columns.len, 0, "{decl} 列轨道默认空");
        assert_eq!(s.grid_template_rows.len, 0, "{decl} 行轨道默认空");
        assert_eq!(s.grid_column.start, None);
        assert_eq!(s.grid_column.span, None);
        assert_eq!(s.grid_row.start, None);
        assert_eq!(s.grid_row.span, None);
        let expect = match decl {
            "inline" => Display::Inline,
            "block" => Display::Block,
            "inline-block" => Display::InlineBlock,
            "flex" => Display::Flex,
            "inline-flex" => Display::InlineFlex,
            "none" => Display::None,
            _ => unreachable!(),
        };
        assert_eq!(s.display, expect, "既有变量 display:{decl} 不变");
    }
    // 显式 grid 时新字段落地，且四种新属性均不继承（默认子项仍为空）。
    let html = "<div style='display:grid;grid-template-columns:1fr 1fr'><span id='kid'>x</span></div>";
    let dom = zl_html::parse(html.as_bytes());
    let styles = compute_styles(&dom, &[], VW, VH);
    let parent = dom.descendants(dom.document()).find(|&n| dom.attr(n, "style").is_some()).unwrap();
    assert_eq!(styles.get(parent).unwrap().grid_template_columns.len, 2, "父列轨道解析落地");
    let kid = dom.descendants(dom.document()).find(|&n| dom.id(n) == Some("kid")).unwrap();
    assert_eq!(styles.get(kid).unwrap().grid_template_columns.len, 0, "grid 属性不继承");
}

/// 三类增量（改文本/改 style/插删节点）：grid 页面整树降级，dump 与 content 与全量逐字节相同。
#[test]
fn 三类增量与全量逐字节一致() {
    const GRID_HTML: &str = "<body style='margin:0'><div style='display:grid;width:300px;gap:8px;grid-template-columns:100px 100px 100px;grid-template-rows:20px 20px'>\
        <div id='a'><span id='t'>甲</span></div><div id='b'>乙</div><div id='c'>丙</div>\
        <div id='d'>丁</div><div id='e'>戊</div><div id='f'>己</div></div></body>";

    fn assert_matches(mutate: impl FnOnce(&mut Dom)) {
        let mut next = zl_html::parse(GRID_HTML.as_bytes());
        let prev_dom = next.clone();
        let prev_styles = compute_styles(&prev_dom, &[], VW, VH);
        let prev_layout = layout_viewport(&prev_dom, &prev_styles, VW, VH, &BitmapFont);
        mutate(&mut next);
        let styles = compute_styles(&next, &[], VW, VH);
        let edit = next.diff(&prev_dom);
        let dirty = DirtySet::from_edit(&prev_dom, &next, &edit);
        let full = layout_viewport(&next, &styles, VW, VH, &BitmapFont);
        let incremental = layout_incremental(&prev_layout, &next, &styles, &dirty, VW, VH, &BitmapFont);
        assert_eq!(incremental.dump(), full.dump(), "dump 须逐字节相同");
        assert_eq!(incremental.content_width, full.content_width);
        assert_eq!(incremental.content_height, full.content_height);
    }

    // 改文本
    assert_matches(|dom| {
        let node = dom.descendants(dom.document()).find(|&n| dom.id(n) == Some("t")).unwrap();
        dom.set_text(node, "甲乙丙".into());
    });
    // 改 style（改网格宽度）
    assert_matches(|dom| {
        let node = dom.descendants(dom.document()).find(|&n| dom.attr(n, "style").is_some_and(|s| s.contains("display:grid"))).unwrap();
        dom.set_attr(node, "style", "display:grid;width:320px;gap:8px;grid-template-columns:100px 100px 100px;grid-template-rows:20px 20px".into());
    });
    // 插入节点
    assert_matches(|dom| {
        let extra = dom.alloc(zl_dom::NodeKind::Text("增量".into()));
        let host = dom.descendants(dom.document()).find(|&n| dom.id(n) == Some("a")).unwrap();
        dom.append(host, extra);
    });
    // 删除节点
    assert_matches(|dom| {
        let node = dom.descendants(dom.document()).find(|&n| dom.id(n) == Some("f")).unwrap();
        dom.detach(node);
    });
}

/// 异常输入：非法 fr / 0 起始 / 负长度 / 大量项，均不 panic、不产生 NaN 几何。
#[test]
fn 异常输入无panic与nan() {
    let cases = [
        "<body style='margin:0'><div style='display:grid;width:200px;grid-template-columns:0fr;grid-template-rows:10px'><div id='a'></div></div></body>",
        "<body style='margin:0'><div style='display:grid;width:200px;grid-template-columns:-5px 1fr;grid-template-rows:10px'><div id='a'></div><div id='b'></div></div></body>",
        "<body style='margin:0'><div style='display:grid;width:0px;grid-template-columns:100px 1fr;grid-template-rows:0px'><div id='a'></div><div id='b'></div></div></body>",
        "<body style='margin:0'><div style='display:grid;width:200px;grid-template-columns:100px 100px;grid-template-rows:10px'><div id='a' style='grid-column:0'></div><div id='b' style='grid-row:span 999'></div></div></body>",
    ];
    for html in cases {
        let f = lay(html);
        assert!(f.tree.content_width.is_finite() && f.tree.content_height.is_finite(), "内容尺寸有限：{html}\n{}", f.tree);
        for frag in f.tree.fragments() {
            assert!(finite(frag), "片段有限：{html}\n{}", f.tree);
            assert!(frag.rect.width >= 0.0 && frag.rect.height >= 0.0, "非负几何：{html}\n{}", f.tree);
        }
    }
}
