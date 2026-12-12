//! QA Round 2 扩散向量（批次 1 grid，爱德华）：针对工程师 P0 重写的轨道分支②③。
//!
//! 纪律：夹具自造，数值与工程师自测、我 Round 1 向量均错开；期望按 PRD C4
//! 「先定 px 与 %、auto 取 max-content、正剩余给 fr、负剩余先压 auto/fr 再比例压 %/px、
//! 末轨吸收残差」独立推导；不迁就实现。

#![forbid(unsafe_code)]

use zl_css::compute_styles;
use zl_layout::{layout_viewport, Fragment, LayoutTree};
use zl_text::BitmapFont;

const VW: f32 = 800.0;
const VH: f32 = 600.0;

struct F {
    dom: zl_dom::Dom,
    tree: LayoutTree,
}

fn lay(html: &str) -> F {
    let dom = zl_html::parse(html.as_bytes());
    let styles = compute_styles(&dom, &[], VW, VH);
    let tree = layout_viewport(&dom, &styles, VW, VH, &BitmapFont);
    F { dom, tree }
}

impl F {
    fn frag(&self, id: &str) -> Fragment {
        let n = self.dom.descendants(self.dom.document())
            .find(|&n| self.dom.id(n) == Some(id))
            .unwrap_or_else(|| panic!("QA R2 夹具缺 id={id}"));
        self.tree.fragments().into_iter().find(|f| f.node == Some(n)).cloned()
            .unwrap_or_else(|| panic!("id={id} 无片段"))
    }
    fn widths(&self, ids: &[&str]) -> Vec<f32> {
        ids.iter().map(|id| self.frag(id).rect.width).collect()
    }
    fn xs(&self, ids: &[&str]) -> Vec<f32> {
        ids.iter().map(|id| self.frag(id).rect.x).collect()
    }
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() <= 0.5
}

fn assert_grid<F1: Fn(&[f32], &[f32])>(f: &F, ids: &[&str], oracle_w: &[f32], oracle_x: &[f32], extra: F1, tag: &str) {
    let w = f.widths(ids);
    let x = f.xs(ids);
    for (i, (&got, &want)) in w.iter().zip(oracle_w.iter()).enumerate() {
        assert!(near(got, want), "{tag} 第{i}轨宽应 {want}，实测 {got}：{w:?}\n{}", f.tree);
    }
    for (i, (&got, &want)) in x.iter().zip(oracle_x.iter()).enumerate() {
        assert!(near(got, want), "{tag} 第{i}轨原点应 {want}，实测 {got}：{x:?}\n{}", f.tree);
    }
    let sum: f32 = w.iter().sum::<f32>();
    assert!(sum.is_finite(), "{tag} Σ宽须有限：{sum}");
    extra(&w, &x);
}

// (a1) 多条 auto + 富余正剩余：每条 auto 各取自身 max-content，固定 px 不被收缩，fr 得剩余。
#[test]
fn qa_yan_g6_r2_多auto富余各自取maxcontent() {
    // 50px auto auto 1fr @600：px=50；auto1 内容80、auto2 内容120；free=600-50=550，
    // 预留 auto 200 ⇒ fr=350。宽 [50,80,120,350]，原点 [0,50,130,250]。
    let html = "<body style='margin:0'><div style='display:grid;width:600px;\
        grid-template-columns:50px auto auto 1fr;grid-template-rows:9px'>\
        <div id='w0'></div><div id='w1'><div style='width:80px;height:2px'></div></div>\
        <div id='w2'><div style='width:120px;height:2px'></div></div><div id='w3'></div></div></body>";
    let f = lay(html);
    assert_grid(&f, &["w0", "w1", "w2", "w3"], &[50.0, 80.0, 120.0, 350.0], &[0.0, 50.0, 130.0, 250.0],
        |w, _| assert!(near(w.iter().sum::<f32>(), 600.0), "Σ须==600"), "多auto富余");
}

// (a2) 多条 auto 超配：auto_sum>free 时按比例压 auto，固定 px 仍冻结、fr 得 0、Σ==avail 不溢出。
#[test]
fn qa_yan_g6_r2_多auto超配按比例压不越界() {
    // 50px auto auto 1fr @300：px=50；auto 内容 200/200，auto_sum=400 > free=250
    // ⇒ 等比 scale=250/400=0.625 ⇒ auto 各 125；fr=0。宽 [50,125,125,0]。
    let html = "<body style='margin:0'><div style='display:grid;width:300px;\
        grid-template-columns:50px auto auto 1fr;grid-template-rows:9px'>\
        <div id='c0'></div><div id='c1'><div style='width:200px;height:2px'></div></div>\
        <div id='c2'><div style='width:200px;height:2px'></div></div><div id='c3'></div></div></body>";
    let f = lay(html);
    assert_grid(&f, &["c0", "c1", "c2", "c3"], &[50.0, 125.0, 125.0, 0.0], &[0.0, 50.0, 175.0, 300.0],
        |w, _| {
            assert!(near(w.iter().sum::<f32>(), 300.0), "Σ须==300 不溢出");
            assert!(w.iter().all(|v| v.is_finite() && *v >= 0.0), "非负有限");
        }, "多auto超配");
}

// (a3) 无 fr + 多条 auto 空项：剩余均分给 auto（C4）。
#[test]
fn qa_yan_g6_r2_无fr多auto空项均分剩余() {
    // 100px auto auto @400：px=100；free=300 无 fr ⇒ 均分 150/150。
    let html = "<body style='margin:0'><div style='display:grid;width:400px;\
        grid-template-columns:100px auto auto;grid-template-rows:9px'>\
        <div id='e0'></div><div id='e1'></div><div id='e2'></div></div></body>";
    let f = lay(html);
    assert_grid(&f, &["e0", "e1", "e2"], &[100.0, 150.0, 150.0], &[0.0, 100.0, 250.0],
        |w, _| assert!(near(w.iter().sum::<f32>(), 400.0), "Σ==400"), "无fr均分");
}

// (a4) 无 fr + auto 内容超配：auto 按比例压到 free 内，固定 px 冻结。
#[test]
fn qa_yan_g6_r2_无fr_auto超配固定轨不缩() {
    // 100px auto auto @400：auto 内容 200/400 ⇒ auto_sum=600 > free=300
    // ⇒ scale=0.5 ⇒ auto 100/200，px=100 冻结不变。
    let html = "<body style='margin:0'><div style='display:grid;width:400px;\
        grid-template-columns:100px auto auto;grid-template-rows:9px'>\
        <div id='o0'></div><div id='o1'><div style='width:200px;height:2px'></div></div>\
        <div id='o2'><div style='width:400px;height:2px'></div></div></div></body>";
    let f = lay(html);
    assert_grid(&f, &["o0", "o1", "o2"], &[100.0, 100.0, 200.0], &[0.0, 100.0, 200.0],
        |w, _| {
            assert!(near(w.iter().sum::<f32>(), 400.0), "Σ==400");
            assert!(near(w[0], 100.0), "固定 px 不被 auto 超配拖累");
        }, "无fr超配");
}

// (b1) 负剩余 + fr + auto：先压 auto→0、fr→0，再按比例压 %/px（100:20=5:1 ⇒ 83.33/16.67）。
#[test]
fn qa_yan_g6_r2_负剩余先压auto与fr再比例压pxpercent() {
    let html = "<body style='margin:0'><div style='display:grid;width:100px;\
        grid-template-columns:100px 20% 1fr auto;grid-template-rows:9px'>\
        <div id='n0'></div><div id='n1'></div><div id='n2'></div>\
        <div id='n3'><div style='width:30px;height:2px'></div></div></div></body>";
    let f = lay(html);
    let w = f.widths(&["n0", "n1", "n2", "n3"]);
    assert!(near(w[0], 83.33), "px 按比例压到 83.33：{w:?}");
    assert!(near(w[1], 16.67), "% 按比例压到 16.67：{w:?}");
    assert!(near(w[2], 0.0) && near(w[3], 0.0), "fr 与 auto 先压到 0：{w:?}");
    assert!(near(w.iter().sum::<f32>(), 100.0), "Σ==100：{w:?}");
    assert!(w.iter().all(|v| v.is_finite() && *v >= 0.0), "无非有限/负宽");
}

// (b2) 负剩余无 fr：auto→0，px/% 按比例压。
#[test]
fn qa_yan_g6_r2_负剩余无fr等比压缩() {
    let html = "<body style='margin:0'><div style='display:grid;width:100px;\
        grid-template-columns:100px 20% auto;grid-template-rows:9px'>\
        <div id='v0'></div><div id='v1'></div>\
        <div id='v2'><div style='width:50px;height:2px'></div></div></div></body>";
    let f = lay(html);
    let w = f.widths(&["v0", "v1", "v2"]);
    assert!(near(w[0], 83.33) && near(w[1], 16.67), "px/% 按 5:1 压到 83.33/16.67：{w:?}");
    assert!(near(w[2], 0.0), "auto 压到 0：{w:?}");
    assert!(near(w.iter().sum::<f32>(), 100.0), "Σ==100");
}

// (c) percent/fr/auto/gap 四者组合（偏离② Percent 口径不得回退）。
#[test]
fn qa_yan_g6_r2_percent_fr_auto_gap四者组合() {
    // 宽500 gap8 ⇒ avail=500-8*3=476；50px；20%=476*20/100=95.2；
    // auto 内容120 预留 ⇒ fr=476-50-95.2-120=210.8。
    // 宽 [50,95.2,210.8,120]，原点 [0,58,161.2,380]，Σ+gap=476+24=500。
    let html = "<body style='margin:0'><div style='display:grid;width:500px;gap:8px;\
        grid-template-columns:50px 20% 1fr auto;grid-template-rows:9px'>\
        <div id='p0'></div><div id='p1'></div><div id='p2'></div>\
        <div id='p3'><div style='width:120px;height:2px'></div></div></div></body>";
    let f = lay(html);
    assert_grid(&f, &["p0", "p1", "p2", "p3"], &[50.0, 95.2, 210.8, 120.0], &[0.0, 58.0, 161.2, 380.0],
        |w, _| assert!(near(w.iter().sum::<f32>() + 8.0 * 3.0, 500.0), "Σ宽+gap==500"), "四者组合");
}

// (d) 末轨吸收残差：不可整除 fr，Σ+gap==净可用宽。
#[test]
fn qa_yan_g6_r2_末轨吸收残差守恒() {
    // 宽503 gap7 四轨 1fr×4：avail=503-21=482；前三 fr 各 160.666，末轨吸收残差。
    let html = "<body style='margin:0'><div style='display:grid;width:503px;gap:7px;\
        grid-template-columns:1fr 1fr 1fr 1fr;grid-template-rows:9px'>\
        <div id='d0'></div><div id='d1'></div><div id='d2'></div><div id='d3'></div></div></body>";
    let f = lay(html);
    let w = f.widths(&["d0", "d1", "d2", "d3"]);
    assert!(near(w.iter().sum::<f32>() + 7.0 * 3.0, 503.0), "Σ+gap==503：{w:?}");
    assert!(w.iter().all(|v| v.is_finite() && *v >= 0.0), "非负有限");
}

// (e) 与工程师空 auto 样例同结构但自造数值：空 auto 不回退（auto=0，fr 平分正剩余）。
#[test]
fn qa_yan_g6_r2_空auto结构与工程师样例不回退() {
    // 宽480 gap6：80px 25% 1fr 1fr auto；avail=480-6*4=456；80；25%=114；
    // fr 平分 (456-80-114)/2=131；auto 空项=0。宽 [80,114,131,131,0]，
    // 原点 [0,86,206,343,480]（末列空 auto 原点落在容器右缘）。
    let html = "<body style='margin:0'><div style='display:grid;width:480px;gap:6px;\
        grid-template-columns:80px 25% 1fr 1fr auto;grid-template-rows:9px'>\
        <div id='s0'></div><div id='s1'></div><div id='s2'></div>\
        <div id='s3'></div><div id='s4'></div></div></body>";
    let f = lay(html);
    assert_grid(&f, &["s0", "s1", "s2", "s3", "s4"], &[80.0, 114.0, 131.0, 131.0, 0.0], &[0.0, 86.0, 206.0, 343.0, 480.0],
        |w, _| {
            assert!(near(w.iter().sum::<f32>() + 6.0 * 4.0, 480.0), "Σ+gap==480");
            assert!(near(w[3], w[2]), "两个 1fr 平分");
        }, "空auto样例");
}

// (f) 异常/非有限输入经修复路径无 panic/NaN。
#[test]
fn qa_yan_g6_r2_修复路径异常输入无非有限几何() {
    let cases = [
        "<body style='margin:0'><div style='display:grid;width:0px;grid-template-columns:auto 1fr auto;grid-template-rows:0px'><div id='a'></div><div id='b'></div><div id='c'></div></div></body>",
        "<body style='margin:0'><div style='display:grid;width:120px;gap:80px;grid-template-columns:auto 1fr auto;grid-template-rows:9px'><div id='a'></div><div id='b'></div><div id='c'></div></div></body>",
        "<body style='margin:0'><div style='display:grid;width:200px;grid-template-columns:0fr 1fr auto;grid-template-rows:9px'><div id='a'></div><div id='b'></div><div id='c'></div></div></body>",
    ];
    for html in cases {
        let f = lay(html);
        assert!(f.tree.content_width.is_finite() && f.tree.content_height.is_finite(), "内容尺寸有限");
        for fr in f.tree.fragments() {
            let r = fr.rect;
            assert!([r.x, r.y, r.width, r.height].iter().all(|v| v.is_finite()), "片段几何有限：\n{}", f.tree);
            assert!(r.width >= 0.0 && r.height >= 0.0, "非负几何：\n{}", f.tree);
        }
    }
}
