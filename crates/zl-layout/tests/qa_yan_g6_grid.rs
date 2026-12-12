//! QA 独立对抗向量（批次 1 grid 布局，爱德华）：自造夹具、独立 oracle，证伪导向。
//!
//! 纪律：不复用工程师 `eng_g6_grid_selfcheck.rs` 的任何数值/夹具；不改实现；
//! 期望值按 docs/27-grid-prd.md C1–C9 与 docs/28-grid-design.md D-149～D-167
//! 冻结口径独立推导，不迁就实现。

#![forbid(unsafe_code)]

use zl_css::{compute_styles, Display, GridPlacement, TrackList, TrackSize};
use zl_dom::{DirtySet, Dom, NodeId};
use zl_layout::{layout_incremental, layout_viewport, Fragment, FragmentKind, LayoutTree};
use zl_text::BitmapFont;

/// 自造视口：与工程师样例（800×600）错开，避免任何偶然同夹具。
const VW: f32 = 720.0;
const VH: f32 = 480.0;

struct Fixture {
    dom: Dom,
    tree: LayoutTree,
}

fn lay(html: &str) -> Fixture {
    let dom = zl_html::parse(html.as_bytes());
    let styles = compute_styles(&dom, &[], VW, VH);
    let tree = layout_viewport(&dom, &styles, VW, VH, &BitmapFont);
    Fixture { dom, tree }
}

impl Fixture {
    fn node(&self, id: &str) -> NodeId {
        self.dom
            .descendants(self.dom.document())
            .find(|&n| self.dom.id(n) == Some(id))
            .unwrap_or_else(|| panic!("QA 夹具缺少 id={id}：\n{}", self.tree))
    }

    fn frag(&self, id: &str) -> Fragment {
        let n = self.node(id);
        self.tree
            .fragments()
            .into_iter()
            .find(|f| f.node == Some(n))
            .cloned()
            .unwrap_or_else(|| panic!("id={id} 无布局片段：\n{}", self.tree))
    }
}

fn near(a: f32, b: f32, eps: f32) -> bool {
    (a - b).abs() <= eps
}

fn finite(frag: &Fragment) -> bool {
    let r = frag.rect;
    let f = frag.flow_rect;
    [r.x, r.y, r.width, r.height, f.x, f.y, f.width, f.height, frag.baseline]
        .iter()
        .all(|v| v.is_finite())
}

// ============================================================ U-G6-1 Display 加法式扩展

#[test]
fn qa_yan_g6_display八关键字映射与既有六变体冻结() {
    // 自造：八个 display 关键字逐个解析，既有六变体逐项对齐 HEAD 的语义。
    for (decl, expected) in [
        ("grid", Display::Grid),
        ("inline-grid", Display::InlineGrid),
        ("inline", Display::Inline),
        ("block", Display::Block),
        ("inline-block", Display::InlineBlock),
        ("flex", Display::Flex),
        ("inline-flex", Display::InlineFlex),
        ("none", Display::None),
    ] {
        let html = format!("<body><div id='q' style='display:{decl}'></div></body>");
        let dom = zl_html::parse(html.as_bytes());
        let styles = compute_styles(&dom, &[], VW, VH);
        let q = dom.descendants(dom.document()).find(|&n| dom.id(n) == Some("q")).unwrap();
        assert_eq!(styles.get(q).unwrap().display, expected, "display:{decl} 映射错误");
    }
    // flow-root / list-item / table / table-cell 维持既有映射。
    for (decl, expected) in [
        ("flow-root", Display::Block),
        ("list-item", Display::Block),
        ("table", Display::Block),
        ("table-cell", Display::InlineBlock),
    ] {
        let html = format!("<body><div id='q' style='display:{decl}'></div></body>");
        let dom = zl_html::parse(html.as_bytes());
        let styles = compute_styles(&dom, &[], VW, VH);
        let q = dom.descendants(dom.document()).find(|&n| dom.id(n) == Some("q")).unwrap();
        assert_eq!(styles.get(q).unwrap().display, expected, "既有关键字 {decl} 映射被改");
    }
}

// ============================================================ U-G6-2 属性全链路

#[test]
fn qa_yan_g6_四属性解析非继承与非法整条忽略() {
    // 合法：列 3 轨、行 2 轨；列放置 2/span 2；行放置 span 2（放在父 g 上单独验证解析）。
    let html = "<body><div id='g' style='display:grid;grid-template-columns:30px 1fr auto;grid-template-rows:10px 20px'>\
        <div id='kid'>x</div></div>\
        <div id='pl' style='grid-column:2 / span 2;grid-row:span 2'>y</div></body>";
    let dom = zl_html::parse(html.as_bytes());
    let styles = compute_styles(&dom, &[], VW, VH);
    let g = dom.descendants(dom.document()).find(|&n| dom.id(n) == Some("g")).unwrap();
    let kid = dom.descendants(dom.document()).find(|&n| dom.id(n) == Some("kid")).unwrap();
    let pl = dom.descendants(dom.document()).find(|&n| dom.id(n) == Some("pl")).unwrap();
    let gs = styles.get(g).unwrap();
    assert_eq!(gs.grid_template_columns.len, 3);
    assert_eq!(gs.grid_template_columns.slots[0], TrackSize::Px(30.0));
    assert_eq!(gs.grid_template_columns.slots[1], TrackSize::Fr(1.0));
    assert_eq!(gs.grid_template_columns.slots[2], TrackSize::Auto);
    assert_eq!(gs.grid_template_rows.len, 2);
    assert_eq!(gs.grid_template_rows.slots[0], TrackSize::Px(10.0));
    // 放置属性解析落地（在独立元素 pl 上）。
    let ps = styles.get(pl).unwrap();
    assert_eq!(ps.grid_column, GridPlacement { start: Some(2), span: Some(2) });
    assert_eq!(ps.grid_row, GridPlacement { start: None, span: Some(2) });
    // 非继承：未声明的子项 kid 四个字段均为默认。
    let ks = styles.get(kid).unwrap();
    assert_eq!(ks.grid_template_columns.len, 0);
    assert_eq!(ks.grid_template_rows.len, 0);
    assert_eq!(ks.grid_column, GridPlacement { start: None, span: None });
    assert_eq!(ks.grid_row, GridPlacement { start: None, span: None });

    // 非法：不足 1 轨、fr<=0、0 起始线、终止线写法 1/4（P1 不解析）⇒ 整条忽略。
    // 用「先合法再非法」验证保留旧值而非清零。
    let cases = [
        ("grid-template-columns", "0fr 1fr", "30px 40px"),
        ("grid-template-columns", "1fr 0fr", "30px 40px"),
        ("grid-column", "0", "2"),
        ("grid-column", "-1", "2"),
        ("grid-column", "1 / 4", "2"),
        ("grid-row", "span 0", "2"),
    ];
    for (prop, bad, good) in cases {
        let html = format!(
            "<body><div id='g' style='display:grid;{prop}:{good};{prop}:{bad}'></div></body>"
        );
        let dom = zl_html::parse(html.as_bytes());
        let styles = compute_styles(&dom, &[], VW, VH);
        let g = dom.descendants(dom.document()).find(|&n| dom.id(n) == Some("g")).unwrap();
        let s = styles.get(g).unwrap();
        match prop {
            "grid-template-columns" => {
                assert_eq!(s.grid_template_columns.len, 2, "{prop}:{bad} 应整条忽略保留旧值");
                assert_eq!(s.grid_template_columns.slots[0], TrackSize::Px(30.0));
            }
            "grid-column" => assert_eq!(s.grid_column, GridPlacement { start: Some(2), span: None }, "{prop}:{bad} 应忽略"),
            "grid-row" => assert_eq!(s.grid_row, GridPlacement { start: Some(2), span: None }, "{prop}:{bad} 应忽略"),
            _ => unreachable!(),
        }
    }
    // 负 px 按设计 §6.3 钳到 0（不是整条忽略）：-8px 1fr ⇒ Px(0), Fr(1)。
    let neg = "<body><div id='g' style='grid-template-columns:-8px 1fr'></div></body>";
    let dneg = zl_html::parse(neg.as_bytes());
    let sneg = compute_styles(&dneg, &[], VW, VH);
    let gneg = dneg.descendants(dneg.document()).find(|&n| dneg.id(n) == Some("g")).unwrap();
    let ng = sneg.get(gneg).unwrap();
    assert_eq!(ng.grid_template_columns.len, 2, "负 px 应钳到 0 并保留该轨");
    assert_eq!(ng.grid_template_columns.slots[0], TrackSize::Px(0.0), "负 px 钳到 0");
}

#[test]
fn qa_yan_g6_八轨正常九轨整条忽略() {
    let mk = |n: usize| {
        let tracks = (0..n).map(|i| format!("{}px", 10 + i)).collect::<Vec<_>>().join(" ");
        format!("<body><div id='g' style='display:grid;grid-template-columns:{tracks}'></div></body>")
    };
    let d8 = zl_html::parse(mk(8).as_bytes());
    let s8 = compute_styles(&d8, &[], VW, VH);
    let g8 = d8.descendants(d8.document()).find(|&n| d8.id(n) == Some("g")).unwrap();
    assert_eq!(s8.get(g8).unwrap().grid_template_columns.len, 8, "8 轨应正常解析");

    let d9 = zl_html::parse(mk(9).as_bytes());
    let s9 = compute_styles(&d9, &[], VW, VH);
    let g9 = d9.descendants(d9.document()).find(|&n| d9.id(n) == Some("g")).unwrap();
    assert_eq!(s9.get(g9).unwrap().grid_template_columns.len, 0, "9 轨应整条忽略为空");
}

#[test]
fn qa_yan_g6_未声明时样式字段与既有display语义不漂() {
    // 未声明 grid 的元素：四字段默认；Display 仍按 UA/声明；Style::to_json 在渲染测试另验。
    for decl in ["", "display:block", "display:flex", "display:inline-block"] {
        let html = format!("<body><div id='q' style='{decl}'></div></body>");
        let dom = zl_html::parse(html.as_bytes());
        let styles = compute_styles(&dom, &[], VW, VH);
        let q = dom.descendants(dom.document()).find(|&n| dom.id(n) == Some("q")).unwrap();
        let s = styles.get(q).unwrap();
        assert_eq!(s.grid_template_columns, TrackList::EMPTY);
        assert_eq!(s.grid_template_rows, TrackList::EMPTY);
        assert_eq!(s.grid_column, GridPlacement::default());
        assert_eq!(s.grid_row, GridPlacement::default());
    }
}

// ============================================================ U-G6-3 轨道求解（独立 oracle）

#[test]
fn qa_yan_g6_百分数口径独立复算_avail乘p除100() {
    // 自造夹具：宽 400px、gap 8px、列 60px 25% 1fr 2fr，四空项。
    // 独立 oracle：avail = 400 - 8*3 = 376；px=60；25% = 376*25/100 = 94；
    //             free = 376-60-94 = 222；fr 按 1:2 → 74 / 148；末轨吸收残差。
    // 原点：0 / 68 / 68+94+8=170 / 170+74+8=252；末列宽吸收残差后 Σ=376。
    let html = "<body style='margin:0'><div style='display:grid;width:400px;gap:8px;\
        grid-template-columns:60px 25% 1fr 2fr;grid-template-rows:9px'>\
        <div id='q1'></div><div id='q2'></div><div id='q3'></div><div id='q4'></div></div></body>";
    let f = lay(html);
    let xs: Vec<f32> = ["q1", "q2", "q3", "q4"].iter().map(|id| f.frag(id).rect.x).collect();
    assert!(near(xs[0], 0.0, 0.5), "{xs:?}\n{}", f.tree);
    assert!(near(xs[1], 68.0, 0.5), "col0=60 + gap8 ⇒ 68：{xs:?}");
    assert!(near(xs[2], 170.0, 0.5), "68 + 25%*376=94 + gap8 ⇒ 170：{xs:?}");
    assert!(near(xs[3], 252.0, 0.5), "170 + fr1*74 + gap8 ⇒ 252：{xs:?}");
    // Σ列宽 + Σgap == 内容宽。
    let sum_w: f32 = ["q1", "q2", "q3", "q4"].iter().map(|id| f.frag(id).rect.width).sum();
    assert!(near(sum_w + 8.0 * 3.0, 400.0, 0.5), "Σ列宽+gap 应等于 400：{sum_w}");
}

#[test]
fn qa_yan_g6_gap列原点差等于列宽加gap() {
    // 自造：宽 316px、gap 12px、三列 100px auto 1fr。
    // oracle：相邻列起点差 = 前列实宽 + 12。
    let html = "<body style='margin:0'><div style='display:grid;width:316px;gap:12px;\
        grid-template-columns:100px 90px 1fr;grid-template-rows:9px'>\
        <div id='c1'></div><div id='c2'></div><div id='c3'></div></div></body>";
    let f = lay(html);
    let w1 = f.frag("c1").rect.width;
    let w2 = f.frag("c2").rect.width;
    let x1 = f.frag("c1").rect.x;
    let x2 = f.frag("c2").rect.x;
    let x3 = f.frag("c3").rect.x;
    assert!(near(x2 - x1, w1 + 12.0, 0.5), "列0→1 起点差应=宽0+12");
    assert!(near(x3 - x2, w2 + 12.0, 0.5), "列1→2 起点差应=宽1+12");
}

#[test]
fn qa_yan_g6_负剩余等比收缩无非有限与负宽() {
    let html = "<body style='margin:0'><div style='display:grid;width:90px;\
        grid-template-columns:100px 80px 60px;grid-template-rows:9px'>\
        <div id='n1'></div><div id='n2'></div><div id='n3'></div></div></body>";
    let f = lay(html);
    let sum: f32 = ["n1", "n2", "n3"].iter().map(|id| f.frag(id).rect.width).sum();
    assert!(near(sum, 90.0, 0.5), "负剩余时 Σ轨道应收缩到净可用宽 90：{sum}");
    for id in ["n1", "n2", "n3"] {
        let fr = f.frag(id);
        assert!(finite(&fr) && fr.rect.width >= 0.0, "{id} 几何有限且非负：\n{}", f.tree);
    }
}

#[test]
fn qa_yan_g6_末轨吸收浮点残差守恒() {
    // 自造不可整除比例：宽 701px、gap 5px、四轨 100px 1fr 1fr 1fr。
    // oracle：avail = 701-15 = 686；fixed=100；free=586；三 fr 各 195.333…；
    //         末轨吸收残差 ⇒ Σ = 686。
    let html = "<body style='margin:0'><div style='display:grid;width:701px;gap:5px;\
        grid-template-columns:100px 1fr 1fr 1fr;grid-template-rows:9px'>\
        <div id='r1'></div><div id='r2'></div><div id='r3'></div><div id='r4'></div></div></body>";
    let f = lay(html);
    let sum: f32 = ["r1", "r2", "r3", "r4"].iter().map(|id| f.frag(id).rect.width).sum();
    assert!(near(sum + 5.0 * 3.0, 701.0, 0.5), "末轨吸收残差后 Σ+gap==701：{sum}");
    for id in ["r1", "r2", "r3", "r4"] {
        assert!(f.frag(id).rect.width.is_finite(), "{id} 宽有限");
    }
}

#[test]
fn qa_yan_g6_fr与auto混合_正剩余时固定轨与auto内容不得被收缩() {
    // 独立 oracle（依 PRD C4 冻结顺序：先定 px 与 %，auto 取 max-content，正剩余给 fr）：
    //   宽 800、gap 0、列 100px 20% 1fr auto；
    //   auto 列内嵌定宽 200px 块 ⇒ max-content 近似 = 200；
    //   px=100，20%=800*20/100=160，auto=200（均满足，avail=800 充足，无负剩余）；
    //   正剩余 = 800-100-160-200 = 340 全给唯一 fr ⇒ fr=340；
    //   Σ = 100+160+340+200 = 800，无需归一化收缩。
    //   期望列宽 [100,160,340,200]，原点 [0,100,260,600]。
    //
    // 反证目标：若实现把 free=avail-fixed_sum（未预留 auto 的 200）整段先给 fr，
    // 再加 auto 触发 Σ>avail 的比例归一化，则固定 100px 会被缩到 80、20% 缩到 128、
    // auto 被压到 160 — 这违反 C4「先定 px 与 %」与「auto 取 max-content」，
    // 且在正剩余充足时错误收缩了固定轨。
    let html = "<body style='margin:0'><div style='display:grid;width:800px;\
        grid-template-columns:100px 20% 1fr auto;grid-template-rows:20px'>\
        <div id='m1'></div><div id='m2'></div><div id='m3'></div>\
        <div id='m4'><div style='width:200px;height:5px'></div></div></div></body>";
    let f = lay(html);
    let widths: Vec<f32> = ["m1", "m2", "m3", "m4"].iter().map(|id| f.frag(id).rect.width).collect();
    let xs: Vec<f32> = ["m1", "m2", "m3", "m4"].iter().map(|id| f.frag(id).rect.x).collect();
    assert!(near(widths[0], 100.0, 0.5), "固定 100px 列在正剩余充足时须为 100：{widths:?}\n{}", f.tree);
    assert!(near(widths[1], 160.0, 0.5), "20% 列须为 avail*20/100=160：{widths:?}");
    assert!(near(widths[3], 200.0, 0.5), "auto 列须取 max-content 近似 200：{widths:?}");
    assert!(near(widths[2], 340.0, 0.5), "fr 须得正剩余 340：{widths:?}");
    assert!(near(xs[1], 100.0, 0.5) && near(xs[2], 260.0, 0.5) && near(xs[3], 600.0, 0.5), "原点：{xs:?}");
    let sum: f32 = widths.iter().sum();
    assert!(near(sum, 800.0, 0.5), "Σ列宽须==800：{sum}");
}

#[test]
fn qa_yan_g6_fr与auto混合_auto在前的固定轨不被收缩() {
    // 另一布局顺序验证同一不变式：列 auto 1fr 100px，auto 内容 150px，宽 500。
    // oracle：auto=150，px=100，fr=500-150-100=250；Σ=500。
    let html = "<body style='margin:0'><div style='display:grid;width:500px;\
        grid-template-columns:auto 1fr 100px;grid-template-rows:20px'>\
        <div id='a1'><div style='width:150px;height:5px'></div></div>\
        <div id='a2'></div><div id='a3'></div></div></body>";
    let f = lay(html);
    let widths: Vec<f32> = ["a1", "a2", "a3"].iter().map(|id| f.frag(id).rect.width).collect();
    assert!(near(widths[0], 150.0, 0.5), "auto 列须取 max-content 150：{widths:?}\n{}", f.tree);
    assert!(near(widths[2], 100.0, 0.5), "固定 100px 列须为 100：{widths:?}");
    assert!(near(widths[1], 250.0, 0.5), "fr 须得 250：{widths:?}");
}

// ============================================================ U-G6-4/5 自动放置与显式跨格

#[test]
fn qa_yan_g6_三列两行六项按行主序自动落位() {
    // 自造夹具：宽 312px、gap 4px、列 100px×3、行 20px×2。
    // 列起点：0 / 104 / 208；行起点：0 / 24。
    let html = "<body style='margin:0'><div style='display:grid;width:312px;gap:4px;\
        grid-template-columns:100px 100px 100px;grid-template-rows:20px 20px'>\
        <div id='z1'></div><div id='z2'></div><div id='z3'></div>\
        <div id='z4'></div><div id='z5'></div><div id='z6'></div></div></body>";
    let f = lay(html);
    let xs: Vec<f32> = ["z1", "z2", "z3", "z4", "z5", "z6"].iter().map(|id| f.frag(id).rect.x).collect();
    let ys: Vec<f32> = ["z1", "z2", "z3", "z4", "z5", "z6"].iter().map(|id| f.frag(id).rect.y).collect();
    assert_eq!(xs, [0.0, 104.0, 208.0, 0.0, 104.0, 208.0], "列原点：\n{}", f.tree);
    assert_eq!(ys, [0.0, 0.0, 0.0, 24.0, 24.0, 24.0], "行原点：\n{}", f.tree);
}

#[test]
fn qa_yan_g6_sparse游标跳过占用格不回退() {
    // 自造稀疏夹具：4 列 2 行，显式项 e 占 (0,1)，其余自动项按 DOM 序填充。
    // oracle（C2 row-major sparse + §7.3「显式项也推进到其后，不回退」）：
    //   第一遍：e 显式 grid-column:2 ⇒ 占 (0,1)，游标推进到 (0,2)。
    //   第二遍：a1⇒(0,2)，a2⇒(0,3)，a3⇒换行(1,0)，a4⇒(1,1)。
    //   (0,0) 是被显式项越过的空洞，sparse 不回填 ⇒ 保持空。
    // 若实现是 dense 回填空洞，a1 会落到 (0,0) —— 本例锁定「不回退」语义。
    let html = "<body style='margin:0'><div style='display:grid;width:400px;gap:0;\
        grid-template-columns:100px 100px 100px 100px;grid-template-rows:20px 20px'>\
        <div id='a1'></div><div id='e' style='grid-column:2'></div>\
        <div id='a2'></div><div id='a3'></div><div id='a4'></div></div></body>";
    let f = lay(html);
    let x = |id: &str| f.frag(id).rect.x;
    let y = |id: &str| f.frag(id).rect.y;
    assert!(near(x("e"), 100.0, 0.5) && near(y("e"), 0.0, 0.5), "e 显式 (0,1)：\n{}", f.tree);
    assert!(near(x("a1"), 200.0, 0.5) && near(y("a1"), 0.0, 0.5), "a1 游标已过 e→(0,2)：\n{}", f.tree);
    assert!(near(x("a2"), 300.0, 0.5) && near(y("a2"), 0.0, 0.5), "a2→(0,3)：\n{}", f.tree);
    assert!(near(x("a3"), 0.0, 0.5) && near(y("a3"), 20.0, 0.5), "a3 换行→(1,0)：\n{}", f.tree);
    assert!(near(x("a4"), 100.0, 0.5) && near(y("a4"), 20.0, 0.5), "a4→(1,1)：\n{}", f.tree);
}

#[test]
fn qa_yan_g6_显式跨列跨行等于轨道和加gap() {
    // 容器宽 380 = 120*3 + 10*2，恰为轨道和+gap，避免末轨吸收残差干扰跨列宽断言。
    let mk = |place: &str, extra: &str| format!(
        "<body style='margin:0'><div style='display:grid;width:380px;gap:10px;\
         grid-template-columns:120px 120px 120px;grid-template-rows:20px 30px 40px'>\
         <div id='x' style='{place};{extra}'></div></div></body>"
    );
    let f = lay(&mk("grid-column:2 / span 2", "height:5px"));
    let x = f.frag("x");
    assert!(near(x.rect.x, 130.0, 0.5), "跨列起点=120+10：{}\n{}", x.rect.x, f.tree);
    assert!(near(x.rect.width, 250.0, 0.5), "跨列宽=120+120+10：{}", x.rect.width);

    let f2 = lay(&mk("grid-row:2 / span 2", "height:80px"));
    let y = f2.frag("x");
    assert!(near(y.rect.y, 30.0, 0.5), "跨行起点=20+10：{}", y.rect.y);
    assert!(near(y.rect.height, 80.0, 0.5), "跨行高=30+40+10：{}", y.rect.height);

    let f3 = lay(&mk("grid-column:3", "height:5px"));
    let f4 = lay(&mk("grid-column:3 / span 1", "height:5px"));
    assert!(near(f3.frag("x").rect.x, f4.frag("x").rect.x, 0.5), "单起始线等价 span 1");
}

#[test]
fn qa_yan_g6_span相对起始线钳制不越界() {
    // 3 列；grid-column:2 / span 99 钳到 cols-1+1=2（占 col2、col3）。
    let html = "<body style='margin:0'><div style='display:grid;width:316px;gap:8px;\
        grid-template-columns:100px 100px 100px;grid-template-rows:20px 20px'>\
        <div id='s' style='grid-column:2 / span 99;height:5px'></div></div></body>";
    let f = lay(html);
    let s = f.frag("s");
    assert!(near(s.rect.x, 108.0, 0.5), "起点钳到 col2 原点 108：{}\n{}", s.rect.x, f.tree);
    assert!(near(s.rect.width, 208.0, 0.5), "span 钳到 2 列宽=100+100+8：{}", s.rect.width);
}

#[test]
fn qa_yan_g6_越界与超量项不丢项不生成轨道() {
    let html = "<body style='margin:0'><div style='display:grid;width:200px;\
        grid-template-columns:100px 100px;grid-template-rows:20px'>\
        <div id='o1' style='grid-column:99 / span 99'></div>\
        <div id='o2'></div><div id='o3'></div><div id='o4'></div><div id='o5'></div></div></body>";
    let f = lay(html);
    for id in ["o1", "o2", "o3", "o4", "o5"] {
        let fr = f.frag(id);
        assert!(finite(&fr), "{id} 有限：\n{}", f.tree);
        assert!(fr.rect.x >= 0.0 && fr.rect.x <= 200.0, "{id} x 在内容宽内：{}", fr.rect.x);
        assert_eq!(fr.kind, FragmentKind::Block, "{id} 为 Block 片段");
    }
    assert!(near(f.frag("o1").rect.x, 100.0, 0.5), "起始线钳到最后一列");
}

// ============================================================ U-G6-6 放置与 Flow（偏离⑤ stretch 后处理）

#[test]
fn qa_yan_g6_height_auto跨行stretch至所跨行高() {
    // 偏离⑤ 独立验证：grid 项 height:auto、跨两行 ⇒ stretch 到 30+40+10(gap)=80。
    // 自造：宽 300、列 300px、行 20/30/40、gap 10；跨行项为 row2..row3。
    let html = "<body style='margin:0'><div style='display:grid;width:300px;gap:10px;\
        grid-template-columns:300px;grid-template-rows:20px 30px 40px'>\
        <div id='s' style='grid-row:2 / span 2'></div></div></body>";
    let f = lay(html);
    let s = f.frag("s");
    assert!(near(s.rect.y, 30.0, 0.5), "跨行起点=20+10=30：\n{}", f.tree);
    assert!(near(s.rect.height, 80.0, 0.5), "height:auto 应 stretch 到两行高+gap=80：\n{}", f.tree);
    assert!(near(s.flow_rect.height, s.rect.height, 0.5), "flow_rect 高度须同步：\n{}", f.tree);
}

#[test]
fn qa_yan_g6_width_auto拉满轨道宽() {
    let html = "<body style='margin:0'><div style='display:grid;width:360px;\
        grid-template-columns:120px 240px;grid-template-rows:30px'>\
        <div id='w1'></div><div id='w2'></div></div></body>";
    let f = lay(html);
    assert!(near(f.frag("w1").rect.width, 120.0, 0.5), "width:auto 拉满 col0");
    assert!(near(f.frag("w2").rect.width, 240.0, 0.5), "width:auto 拉满 col1");
}

#[test]
fn qa_yan_g6_stretch不破坏子片段基线与clip() {
    // 自造：跨两行且含子文本与 overflow:hidden，验证 stretch 后子片段/基线/clip 同步。
    let html = "<body style='margin:0'><div style='display:grid;width:280px;gap:8px;\
        grid-template-columns:280px;grid-template-rows:12px 60px'>\
        <div id='box' style='grid-row:1 / span 2;overflow:hidden'><span id='tx'>甲乙</span></div>\
        </div></body>";
    let f = lay(html);
    let bx = f.frag("box");
    let tx = f.frag("tx");
    assert!(near(bx.rect.height, 80.0, 0.5), "stretch 到 12+60+8=80：\n{}", f.tree);
    let clip = bx.clip.expect("overflow:hidden 应有 clip");
    assert!(near(clip.height, bx.rect.height, 0.5), "clip 高度须跟随 stretch：{} vs {}", clip.height, bx.rect.height);
    // 子文本片段须落在 box 内部（平移后坐标同步，不留在测量坐标）。
    assert!(tx.rect.x >= bx.rect.x - 0.5 && tx.rect.x <= bx.rect.right() + 0.5, "子片段 x 同步：\n{}", f.tree);
    assert!(tx.rect.y >= bx.rect.y - 0.5 && tx.rect.y <= bx.rect.bottom() + 0.5, "子片段 y 同步：\n{}", f.tree);
    assert!(bx.baseline.is_finite(), "基线有限");
}

#[test]
fn qa_yan_g6_inline_grid作为原子盒与inline_block同口径() {
    // 自造：行内文本夹 inline-grid，断言产出 Block 片段且几何有限。
    let html = "<body style='margin:0'><div>前<span id='ig' style='display:inline-grid;width:44px;height:22px'>内容</span>后</div></body>";
    let f = lay(html);
    let ig = f.frag("ig");
    assert_eq!(ig.kind, FragmentKind::Block, "inline-grid 产出 Block 片段：\n{}", f.tree);
    assert!(finite(&ig), "inline-grid 几何有限：\n{}", f.tree);
}

#[test]
fn qa_yan_g6_grid不误命中flex与table分派() {
    // 组合嵌套：grid 内嵌 flex、flex 内嵌 grid；各自守卫独立。
    let html = "<body style='margin:0'><div style='display:grid;width:400px;grid-template-columns:200px 200px;grid-template-rows:40px'>\
        <div id='cell' style='display:flex;width:200px'><span id='flexkid'>A</span></div>\
        <div id='other'></div></div></body>";
    let f = lay(html);
    // flex 容器作为 grid 项仍按 grid 槽位落位（x=0），其内部 flex 子项存在。
    assert!(near(f.frag("cell").rect.x, 0.0, 0.5), "flex 作为 grid 项落 col0：\n{}", f.tree);
    assert!(f.frag("flexkid").rect.x.is_finite(), "flex 子项正常布局");
    assert!(near(f.frag("other").rect.x, 200.0, 0.5), "other 落 col1");

    // flex 容器内的 grid 子项：grid 守卫独立生效。
    let html2 = "<body style='margin:0'><div style='display:flex;width:400px'>\
        <div id='gkid' style='display:grid;width:200px;grid-template-columns:100px 100px;grid-template-rows:20px'>\
        <div id='a'></div><div id='b'></div></div></div></body>";
    let f2 = lay(html2);
    assert!(near(f2.frag("a").rect.x, 0.0, 0.5) && near(f2.frag("b").rect.x, 100.0, 0.5), "flex 内 grid 子项按两列落位：\n{}", f2.tree);
}

#[test]
fn qa_yan_g6_同格叠加允许重叠按DOM序() {
    let html = "<body style='margin:0'><div style='display:grid;width:200px;grid-template-columns:100px 100px;grid-template-rows:20px'>\
        <div id='p' style='grid-column:1'></div><div id='q' style='grid-column:1'></div></div></body>";
    let f = lay(html);
    assert!(near(f.frag("p").rect.x, f.frag("q").rect.x, 0.5), "两项同格重叠不报错：\n{}", f.tree);
    let order: Vec<f32> = f.tree.fragments().into_iter()
        .filter(|fr| fr.node == Some(f.node("p")) || fr.node == Some(f.node("q")))
        .map(|fr| fr.rect.x).collect();
    assert_eq!(order.len(), 2, "两项均生成片段");
}

// ============================================================ U-G6-7 增量安全门

#[test]
fn qa_yan_g6_三类变更增量与全量逐字节一致() {
    // 自造增量夹具（与工程师样例不同：列宽/内容/变更节点全改）。
    const HTML: &str = "<body style='margin:0'><div style='display:grid;width:312px;gap:6px;\
        grid-template-columns:100px 100px 100px;grid-template-rows:18px 18px'>\
        <div id='c1'><span id='word'>甲</span></div><div id='c2'>乙</div><div id='c3'>丙</div>\
        <div id='c4'>丁</div><div id='c5'>戊</div><div id='c6'>己</div></div></body>";

    fn check(mutate: impl FnOnce(&mut Dom)) {
        let mut next = zl_html::parse(HTML.as_bytes());
        let prev = next.clone();
        let prev_styles = compute_styles(&prev, &[], VW, VH);
        let prev_layout = layout_viewport(&prev, &prev_styles, VW, VH, &BitmapFont);
        mutate(&mut next);
        let styles = compute_styles(&next, &[], VW, VH);
        let edit = next.diff(&prev);
        let dirty = DirtySet::from_edit(&prev, &next, &edit);
        let full = layout_viewport(&next, &styles, VW, VH, &BitmapFont);
        let inc = layout_incremental(&prev_layout, &next, &styles, &dirty, VW, VH, &BitmapFont);
        assert_eq!(inc.dump(), full.dump(), "dump 逐字节一致：\n增量\n{}\n全量\n{}", inc.dump(), full.dump());
        assert_eq!(inc.content_width, full.content_width, "content_width 一致");
        assert_eq!(inc.content_height, full.content_height, "content_height 一致");
    }

    // 改文本
    check(|d| {
        let n = d.descendants(d.document()).find(|&n| d.id(n) == Some("word")).unwrap();
        d.set_text(n, "甲乙丙丁".into());
    });
    // 改 style
    check(|d| {
        let n = d.descendants(d.document()).find(|&n| d.id(n) == Some("c2")).unwrap();
        d.set_attr(n, "style", "height:14px;grid-column:3".into());
    });
    // 插删节点
    check(|d| {
        let host = d.descendants(d.document()).find(|&n| d.id(n) == Some("c1")).unwrap();
        let extra = d.alloc(zl_dom::NodeKind::Text("插入".into()));
        d.append(host, extra);
        let gone = d.descendants(d.document()).find(|&n| d.id(n) == Some("c6")).unwrap();
        d.detach(gone);
    });
}

// ============================================================ 边界：非法/异常输入无 panic/NaN

#[test]
fn qa_yan_g6_异常输入无非有限几何() {
    let cases = [
        // fr=0 非法整条忽略。
        "<body style='margin:0'><div style='display:grid;width:200px;grid-template-columns:0fr;grid-template-rows:10px'><div id='a'></div></div></body>",
        // 负 px。
        "<body style='margin:0'><div style='display:grid;width:200px;grid-template-columns:-8px 1fr;grid-template-rows:10px'><div id='a'></div><div id='b'></div></div></body>",
        // 零宽容器 + fr。
        "<body style='margin:0'><div style='display:grid;width:0px;grid-template-columns:100px 1fr;grid-template-rows:0px'><div id='a'></div><div id='b'></div></div></body>",
        // 起始线 0 + 越界 span。
        "<body style='margin:0'><div style='display:grid;width:200px;grid-template-columns:100px 100px;grid-template-rows:10px'><div id='a' style='grid-column:0'></div><div id='b' style='grid-row:span 999'></div></div></body>",
        // 极端 gap 超过内容宽。
        "<body style='margin:0'><div style='display:grid;width:60px;gap:50px;grid-template-columns:1fr 1fr 1fr;grid-template-rows:10px'><div id='a'></div><div id='b'></div><div id='c'></div></div></body>",
    ];
    for html in cases {
        let f = lay(html);
        assert!(f.tree.content_width.is_finite() && f.tree.content_height.is_finite(), "内容尺寸有限：{html}\n{}", f.tree);
        for fr in f.tree.fragments() {
            let r = fr.rect;
            assert!(finite(fr), "片段有限：{html}\n{}", f.tree);
            assert!(r.width >= 0.0 && r.height >= 0.0, "非负几何：{html}\n{}", f.tree);
        }
    }
}

#[test]
fn qa_yan_g6_未设gap的flex页面行为冻结() {
    // flex 页面的 gap 语义一字未改：两子项间距=gap，且 flex 分派未被 grid 守卫误命中。
    let html = "<body style='margin:0'><div style='display:flex;width:300px;gap:7px;flex-direction:row'>\
        <div id='f1' style='width:50px;height:10px'></div>\
        <div id='f2' style='width:50px;height:10px'></div></div></body>";
    let f = lay(html);
    let x1 = f.frag("f1").rect.x;
    let x2 = f.frag("f2").rect.x;
    assert!(near(x2 - (x1 + 50.0), 7.0, 0.5), "flex gap 仍为 7：{x1} {x2}\n{}", f.tree);
}
