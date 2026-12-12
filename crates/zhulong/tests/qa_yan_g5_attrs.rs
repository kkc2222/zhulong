//! QA 独立对抗向量（爱德华）：两属性全链路、auto 列宽三分支、border-collapse 冲突三规则。
//!
//! 纪律：全部夹具自造，不复用工程师 `eng_g5_selfcheck.rs`；不改实现、不改既有 PNG、
//! 不写文件；期望值按 docs/25-render-gaps-design.md §10 冻结口径独立推导，不迁就实现。

#![forbid(unsafe_code)]

use std::path::Path;

use zl_css::{compute_styles, BorderCollapse, BorderStyle, Display, TableLayout};
use zl_engine::{Page, Viewport};
use zl_html::parse;
use zl_json::Value;
use zl_text::{SharedTextEngine, TextEngine};
use zhulong::load_font;

const ROOT: &str = env!("CARGO_MANIFEST_DIR");
const VW: f32 = 800.0;
const VH: f32 = 600.0;

fn text_engine() -> SharedTextEngine {
    let path = Path::new(ROOT).join("../zl-text/tests/fixtures/tiny.ttf");
    load_font(&path).unwrap_or_else(|e| panic!("QA 夹具字体应可加载：{e}"))
}

fn page(html: &str, text: &dyn TextEngine) -> Page {
    Page::load(html.as_bytes(), Viewport { width: VW, height: VH }, text)
}

macro_rules! node {
    ($p:expr, $id:expr) => {{
        let dom = $p.dom();
        dom.descendants(dom.document())
            .find(|&n| dom.id(n) == Some($id))
            .unwrap_or_else(|| panic!("QA 夹具缺少 id={}", $id))
    }};
}

macro_rules! frag {
    ($p:expr, $id:expr) => {{
        let n = node!($p, $id);
        $p.layout()
            .fragments()
            .into_iter()
            .find(|f| f.node == Some(n))
            .cloned()
            .unwrap_or_else(|| panic!("id={} 无布局片段", $id))
    }};
}

fn near(a: f32, b: f32, eps: f32) -> bool {
    (a - b).abs() <= eps
}

fn table_html(inner: &str, table_css: &str) -> String {
    format!("<body style='margin:0'><table style='width:400px;{table_css}'>{inner}</table></body>")
}

// ============================================================ U-G5-1 两属性全链路

#[test]
fn qa_yan_g5_两属性解析非法值与大小写行为() {
    let text = text_engine();
    // 大小写不敏感：AUTO / Auto / auto 均应得到 Auto；fixed / 非法 / 多值保持 Fixed。
    for value in ["auto", "AUTO", "Auto", "aUtO"] {
        let html = format!("<body><table id='t' style='table-layout:{value}'><tr><td>x</td></tr></table></body>");
        let p = page(&html, text.as_ref());
        assert_eq!(p.styles().get(node!(p, "t")).unwrap().table_layout, TableLayout::Auto, "值 {value} 应解析为 Auto");
    }
    for value in ["fixed", "FIXED", "weird", "auto fixed", ""] {
        let html = format!("<body><table id='t' style='table-layout:{value}'><tr><td>x</td></tr></table></body>");
        let p = page(&html, text.as_ref());
        assert_eq!(p.styles().get(node!(p, "t")).unwrap().table_layout, TableLayout::Fixed, "值 '{value}' 应保持 Fixed");
    }
    for value in ["collapse", "COLLAPSE", "CoLlApSe"] {
        let html = format!("<body><table id='t' style='border-collapse:{value}'><tr><td>x</td></tr></table></body>");
        let p = page(&html, text.as_ref());
        assert_eq!(p.styles().get(node!(p, "t")).unwrap().border_collapse, BorderCollapse::Collapse, "值 {value} 应解析为 Collapse");
    }
    for value in ["separate", "SEPARATE", "weird", "collapse separate", ""] {
        let html = format!("<body><table id='t' style='border-collapse:{value}'><tr><td>x</td></tr></table></body>");
        let p = page(&html, text.as_ref());
        assert_eq!(p.styles().get(node!(p, "t")).unwrap().border_collapse, BorderCollapse::Separate, "值 '{value}' 应保持 Separate");
    }
}

#[test]
fn qa_yan_g5_两属性不继承且未声明等于基线值() {
    let text = text_engine();
    let html = "<body><table id='t' style='table-layout:auto;border-collapse:collapse'>\
        <tr><td id='c'>甲</td></tr></table><table id='u'><tr><td id='d'>乙</td></tr></table></body>";
    let p = page(html, text.as_ref());
    // 子 td 不继承父表开关。
    assert_eq!(p.styles().get(node!(p, "c")).unwrap().table_layout, TableLayout::Fixed);
    assert_eq!(p.styles().get(node!(p, "c")).unwrap().border_collapse, BorderCollapse::Separate);
    assert_eq!(p.styles().get(node!(p, "t")).unwrap().table_layout, TableLayout::Auto);
    assert_eq!(p.styles().get(node!(p, "t")).unwrap().border_collapse, BorderCollapse::Collapse);
    // 未声明的表格与 td 均为初始值。
    assert_eq!(p.styles().get(node!(p, "u")).unwrap().table_layout, TableLayout::Fixed);
    assert_eq!(p.styles().get(node!(p, "u")).unwrap().border_collapse, BorderCollapse::Separate);
    assert_eq!(p.styles().get(node!(p, "d")).unwrap().table_layout, TableLayout::Fixed);

    // 未声明时与改动前 HEAD 的计算结果一致：直接 compute_styles 对照，两字段为默认。
    let dom = parse("<body><table id='plain'><tr><td>x</td></tr></table></body>".as_bytes());
    let styles = compute_styles(&dom, &[], VW, VH);
    let tnode = dom.descendants(dom.document()).find(|&n| dom.tag(n) == Some("table")).unwrap();
    assert_eq!(styles.get(tnode).unwrap().table_layout, TableLayout::Fixed);
    assert_eq!(styles.get(tnode).unwrap().border_collapse, BorderCollapse::Separate);

    // 依 O-1/D-149 更正历史断言（非迁就实现）：grid/inline-grid 重映射到新变体。
    // O-1 已覆盖旧 C6「grid 不做」，Display 末尾追加 Grid/InlineGrid 两个变体；
    // 本断言的旧期望（Block/InlineBlock）前提已失效，按用户裁定更正，测试强度不下降。
    for (decl, expected) in [("grid", Display::Grid), ("inline-grid", Display::InlineGrid)] {
        let d = parse(format!("<body><div id='g' style='display:{decl}'></div></body>").as_bytes());
        let s = compute_styles(&d, &[], VW, VH);
        let g = d.descendants(d.document()).find(|&n| d.id(n) == Some("g")).unwrap();
        assert_eq!(s.get(g).unwrap().display, expected, "display:{decl} 映射须为 O-1 新变体");
    }

    // 既有 6 变体解析结果与 HEAD 逐项一致：加变体不得改变六关键字的既有映射。
    // 逐项冻结：inline/block/inline-block/flex/inline-flex/none，值域与顺序均未改。
    for (decl, expected) in [
        ("inline", Display::Inline),
        ("block", Display::Block),
        ("inline-block", Display::InlineBlock),
        ("flex", Display::Flex),
        ("inline-flex", Display::InlineFlex),
        ("none", Display::None),
    ] {
        let d = parse(format!("<body><div id='g' style='display:{decl}'></div></body>").as_bytes());
        let s = compute_styles(&d, &[], VW, VH);
        let g = d.descendants(d.document()).find(|&n| d.id(n) == Some("g")).unwrap();
        assert_eq!(s.get(g).unwrap().display, expected, "display:{decl} 既有六变体映射须与 HEAD 逐项一致");
    }
}

#[test]
fn qa_yan_g5_to_json新键存在且既有键零变() {
    let text = text_engine();
    let html = "<body><table id='t' style='table-layout:auto;border-collapse:collapse'><tr><td>x</td></tr></table></body>";
    let p = page(html, text.as_ref());
    let style = p.styles().get(node!(p, "t")).unwrap();
    let json = style.to_json();
    assert_eq!(json.get("table_layout").and_then(Value::as_str), Some("Auto"));
    assert_eq!(json.get("border_collapse").and_then(Value::as_str), Some("Collapse"));
    assert_eq!(json, style.to_json(), "同一输入两次导出必须逐字节相同");

    let keys: Vec<&str> = json.as_object().unwrap().iter().map(|(k, _)| k.as_str()).collect();
    // 既有 36 键 + 新增 2 键 = 38；两新键紧跟 overflow，之后是 flex_direction。
    assert_eq!(keys.len(), 38, "既有 36 键不得删改，只允许追加两键：{keys:?}");
    let ov = keys.iter().position(|&k| k == "overflow").unwrap();
    assert_eq!(keys[ov + 1], "table_layout");
    assert_eq!(keys[ov + 2], "border_collapse");
    assert_eq!(keys[ov + 3], "flex_direction");
    // 抽查既有键仍在且类型正确。
    assert!(json.get("display").and_then(Value::as_str).is_some());
    assert!(json.get("font_weight").and_then(Value::as_i64).is_some());
    assert!(json.get("font_size").and_then(Value::as_f64).is_some());

    // 非法值导出仍为冻结字符串 Fixed/Separate。
    let bad = page("<body><table id='b' style='table-layout:bad;border-collapse:bad'><tr><td>x</td></tr></table></body>", text.as_ref());
    let js = bad.styles().get(node!(bad, "b")).unwrap().to_json();
    assert_eq!(js.get("table_layout").and_then(Value::as_str), Some("Fixed"));
    assert_eq!(js.get("border_collapse").and_then(Value::as_str), Some("Separate"));
}

// ============================================================ U-G5-2 auto 列宽

#[test]
fn qa_yan_g5_auto列宽显著不等且未声明严格均分() {
    let text = text_engine();
    // 自造不等宽内容：短 / 超长 / 中等，三列宽应显著不等且与内容正相关。
    let html = table_html(
        "<tr><td id='a'>短</td><td id='b'>这是一段明显更长的中文内容用于撑开中间列这是一段明显更长的中文内容</td><td id='c'>中等长度</td></tr>",
        "table-layout:auto",
    );
    let p = page(&html, text.as_ref());
    let (a, b, c) = (frag!(p, "a").rect.width, frag!(p, "b").rect.width, frag!(p, "c").rect.width);
    assert!(b > a + 30.0, "长内容列应显著宽于短列：{a} / {b}");
    assert!(c > a, "中等列应宽于短列：{a} / {c}");
    assert!(near(a + b + c, 400.0, 0.5), "auto 三列宽之和应等于表格内容宽：{a}+{b}+{c}");
    for w in [a, b, c] { assert!(w.is_finite() && w >= 0.0); }

    // 未声明时严格均分，与改动前逐字节口径一致。
    let html2 = table_html("<tr><td id='x'>短</td><td id='y'>很长很长很长很长很长很长很长</td><td id='z'>中</td></tr>", "");
    let fixed = page(&html2, text.as_ref());
    for id in ["x", "y", "z"] {
        let w = frag!(fixed, id).rect.width;
        assert!(near(w, 400.0 / 3.0, 0.001), "未声明列宽必须严格=内容宽/列数：{id}={w}");
    }
}

#[test]
fn qa_yan_g5_auto分支A按max取宽并平分余量() {
    let text = text_engine();
    // 三个不同长度的不可断词，Σmax 远小于 400：分支 A。
    // 自造内容用拉丁串（tiny.ttf 的 advance 可独立预估），与工程师中文夹具不同。
    let html = table_html(
        "<tr><td id='a' style='white-space:nowrap'>AAAAAAAA</td><td id='b' style='white-space:nowrap'>BB</td><td id='c' style='white-space:nowrap'>CCCCCC</td></tr>",
        "table-layout:auto",
    );
    let p = page(&html, text.as_ref());
    let wa = frag!(p, "a").rect.width;
    let wb = frag!(p, "b").rect.width;
    let wc = frag!(p, "c").rect.width;
    // 独立 oracle：max_c 用文本引擎 advance 度量（无 padding/border 时 intrinsic==advance）。
    let advance = |s: &str| text.advance(s, 16.0);
    let (ma, mb, mc) = (advance("AAAAAAAA"), advance("BB"), advance("CCCCCC"));
    let sum_max = ma + mb + mc;
    assert!(sum_max < 400.0, "夹具应满足 Σmax<400，实测 {sum_max}");
    let spare = (400.0 - sum_max) / 3.0;
    assert!(near(wa, ma + spare, 1.5), "分支 A 列 a = max+平分余量：{wa} vs {}", ma + spare);
    assert!(near(wb, mb + spare, 1.5), "分支 A 列 b = max+平分余量：{wb} vs {}", mb + spare);
    assert!(near(wc, mc + spare, 1.5), "分支 A 列 c = max+平分余量：{wc} vs {}", mc + spare);
    assert!(near(wa + wb + wc, 400.0, 0.5), "分支 A 列宽和守恒");
    // 差量关系与余量分配一致：列间差只来自 max 差。
    assert!(near((wa - wb) - (ma - mb), 0.0, 1.5), "列差应等于 max 差");
}

#[test]
fn qa_yan_g5_auto分支B按比例分配增量池() {
    let text = text_engine();
    // 自造分支 B：第 1 列是可断行的超长中文（min≈单字、max≈整串，Σmin≤400<Σmax），
    // 另外两列短词。工程师自测未覆盖 B，此例为针对性补齐。
    let long = "测量列宽比例分配增量池的可断行长文本用于撑开第一列".repeat(2);
    let html = table_html(
        &format!("<tr><td id='a'>{long}</td><td id='b'>乙</td><td id='c'>丙</td></tr>"),
        "table-layout:auto",
    );
    let p = page(&html, text.as_ref());
    let wa = frag!(p, "a").rect.width;
    let wb = frag!(p, "b").rect.width;
    let wc = frag!(p, "c").rect.width;
    let advance = |s: &str| text.advance(s, 16.0);
    let min_short = advance("乙").max(1.0);
    // 分支 B 可判定事实：短列取到 min（不再被压缩），长列被压到 max 以下，总和守恒。
    assert!(wa > wb * 3.0, "长列应分得绝大部分空间：{wa} vs {wb}");
    assert!(wa < advance(&long), "分支 B 长列应被压到 max 以下：{wa} vs {}", advance(&long));
    assert!(wb >= min_short - 1.5 && wc >= min_short - 1.5, "分支 B 每列应不低于 min：{wb} {wc}");
    assert!(near(wa + wb + wc, 400.0, 0.5), "分支 B 列宽和守恒：{wa}+{wb}+{wc}");
    for w in [wa, wb, wc] { assert!(w.is_finite() && w >= 0.0); }
}

#[test]
fn qa_yan_g5_auto分支C整体缩放无非有限值() {
    let text = text_engine();
    // Σmin>400：nowrap 的超长不可断词；按 D-137 比例收缩，不按 ≥min 判定。
    let long = "ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnpqrstuvwxyz0123456789".repeat(2);
    let html = table_html(
        &format!("<tr><td id='a' style='white-space:nowrap'>{long}</td><td id='b' style='white-space:nowrap'>{long}</td></tr>"),
        "table-layout:auto",
    );
    let p = page(&html, text.as_ref());
    let wa = frag!(p, "a").rect.width;
    let wb = frag!(p, "b").rect.width;
    assert!(wa.is_finite() && wb.is_finite() && wa >= 0.0 && wb >= 0.0, "分支 C 不得出现非有限/负宽：{wa} {wb}");
    assert!(near(wa + wb, 400.0, 0.5), "分支 C 列宽和仍守恒：{wa}+{wb}");
    let one_min = text.advance(&long, 16.0);
    assert!(wa < one_min && wb < one_min, "Σmin>可用宽时应整体缩放到 min 以下：{wa} {wb} vs {one_min}");
}

#[test]
fn qa_yan_g5_colspan2与3均摊且末列吸收残差() {
    let text = text_engine();
    let html = table_html(
        "<tr><td id='c0'>甲</td><td id='c1'>乙</td><td id='c2'>丙</td><td id='c3'>丁</td></tr>\
         <tr><td id='s2' colspan='2'>跨两列</td><td id='s3' colspan='2'>跨两列</td></tr>\
         <tr><td id='t3' colspan='3'>跨三列</td><td id='t1'>尾</td></tr>",
        "table-layout:auto",
    );
    let p = page(&html, text.as_ref());
    let c0 = frag!(p, "c0").rect.width;
    let c1 = frag!(p, "c1").rect.width;
    let c2 = frag!(p, "c2").rect.width;
    let c3 = frag!(p, "c3").rect.width;
    assert!(near(c0 + c1 + c2 + c3, 400.0, 0.5), "四列宽之和=表格内容宽");

    let s2 = frag!(p, "s2");
    assert!(near(s2.rect.width, c0 + c1, 0.5), "colspan=2 宽=两列宽之和：{} vs {}", s2.rect.width, c0 + c1);
    assert!(near(s2.rect.x, frag!(p, "c0").rect.x, 0.5), "colspan=2 起点=列前缀和");
    let s3 = frag!(p, "s3");
    assert!(near(s3.rect.width, c2 + c3, 0.5), "第二个 colspan=2 宽=另两列之和");
    assert!(near(s3.rect.x, frag!(p, "c2").rect.x, 0.5), "第二个 colspan=2 起点=第三列前缀和");

    let t3 = frag!(p, "t3");
    assert!(near(t3.rect.width, c0 + c1 + c2, 0.5), "colspan=3 宽=三列宽之和：{} vs {}", t3.rect.width, c0 + c1 + c2);
    assert!(near(t3.rect.x, frag!(p, "c0").rect.x, 0.5), "colspan=3 起点=首列");

    // 末列吸收残差：末列宽 = 400 - 前三列前缀和（容差内）。
    assert!(near(c3, 400.0 - (c0 + c1 + c2), 0.5), "末列应吸收残差：{c3}");
}

// ============================================================ U-G5-3 border-collapse

#[test]
fn qa_yan_g5_collapse共享边一条且外框不合并() {
    let text = text_engine();
    let mk = |extra: &str| table_html(
        "<tr><td id='l' style='border:2px solid black'>A</td><td id='r' style='border:2px solid black'>B</td></tr>",
        extra,
    );
    let separate = page(&mk(""), text.as_ref());
    assert!(near(frag!(separate, "l").border.right, 2.0, 0.001));
    assert!(near(frag!(separate, "r").border.left, 2.0, 0.001), "未声明仍两条边");

    let collapse = page(&mk("border-collapse:collapse"), text.as_ref());
    let l = frag!(collapse, "l");
    let r = frag!(collapse, "r");
    assert!(near(l.border.right, 0.0, 0.001), "败者右边框整条置 0：{}", l.border.right);
    assert_eq!(l.style.border_style.right, BorderStyle::None, "败者样式为 None");
    assert!(near(r.border.left, 2.0, 0.001), "胜者保留整条左边框");
    assert!(near(l.border.left, 2.0, 0.001) && near(l.border.top, 2.0, 0.001), "最左/上外框不参与合并");
    assert!(near(r.border.right, 2.0, 0.001) && near(r.border.bottom, 2.0, 0.001), "最右/下外框不参与合并");
}

#[test]
fn qa_yan_g5_collapse宽者胜与平局右下胜() {
    let text = text_engine();
    // 规则一：左 2px 红 vs 右 5px 蓝 → 共享边 5px 蓝，左边框归零，颜色随胜者不与败者混色。
    let html = table_html(
        "<tr><td id='l' style='border:2px solid red'>A</td><td id='r' style='border:5px solid blue'>B</td></tr>",
        "border-collapse:collapse",
    );
    let p = page(&html, text.as_ref());
    assert!(near(frag!(p, "l").border.right, 0.0, 0.001));
    let r = frag!(p, "r");
    assert!(near(r.border.left, 5.0, 0.001), "宽者胜：共享边取 5px");
    assert_eq!(r.style.border_color.left, r.style.border_color.top, "颜色/样式随胜者，不混色");

    // 规则二水平平局右胜：两侧同宽不同色 → 右侧颜色胜。
    let tie_h = table_html(
        "<tr><td id='l' style='border:3px solid red'>A</td><td id='r' style='border:3px solid blue'>B</td></tr>",
        "border-collapse:collapse",
    );
    let p = page(&tie_h, text.as_ref());
    assert!(near(frag!(p, "l").border.right, 0.0, 0.001), "平局左败者归零");
    let r = frag!(p, "r");
    assert!(near(r.border.left, 3.0, 0.001));
    assert_eq!(r.style.border_color.left, r.style.border_color.top, "平局右胜取右色");

    // 规则二垂直平局下胜。
    let tie_v = table_html(
        "<tr><td id='u' style='border:2px solid red'>A</td></tr>\
         <tr><td id='d' style='border:2px solid blue'>B</td></tr>",
        "border-collapse:collapse",
    );
    let p = page(&tie_v, text.as_ref());
    assert!(near(frag!(p, "u").border.bottom, 0.0, 0.001), "平局上败者归零");
    let d = frag!(p, "d");
    assert!(near(d.border.top, 2.0, 0.001));
    assert_eq!(d.style.border_color.top, d.style.border_color.bottom, "平局下胜取下色");
}

#[test]
fn qa_yan_g5_collapse只合并完全对齐邻接() {
    let text = text_engine();
    // 跨行不对齐：左上格 rowspan=2，与第二行右侧格不同 row，不得合并水平边。
    let html = table_html(
        "<tr><td id='a' rowspan='2' style='border:2px solid red'>A</td><td id='b' style='border:2px solid blue'>B</td></tr>\
         <tr><td id='c' style='border:2px solid green'>C</td></tr>",
        "border-collapse:collapse",
    );
    let p = page(&html, text.as_ref());
    // 真实槽位：a(rowspan=2) 独占第 0 列两行；c 因第 0 列被占被放到 (row=1,col=1)。
    // 因此对齐的垂直共享边发生在 b(row0,col1) 与 c(row1,col1)：b 下边归并、c 上边胜。
    assert!(near(frag!(p, "b").border.bottom, 0.0, 0.001), "对齐垂直共享边：上格败者下边归零");
    assert!(near(frag!(p, "c").border.top, 2.0, 0.001), "对齐垂直共享边：下格胜者上边保留");
    // a(rowspan=2,col0) 与 b(row0,col1) 不同 rowspan → 不构成水平邻接，各自保留边框。
    assert!(near(frag!(p, "a").border.right, 2.0, 0.001), "跨 rowspan 不对齐：a 右边保留");
    assert!(near(frag!(p, "b").border.left, 2.0, 0.001), "跨 rowspan 不对齐：b 左边保留");
    // a 下方同列无单元格（被自身 rowspan 占据）→ 下边为表外框，不合并。
    assert!(near(frag!(p, "a").border.bottom, 2.0, 0.001), "无下方邻居时 a 下边保留为外框");

    // 错位 colspan：上一行 colspan=2 的格与下一行单列的格不合并垂直边。
    let html2 = table_html(
        "<tr><td id='x' colspan='2' style='border:3px solid red'>X</td></tr>\
         <tr><td id='y' style='border:3px solid blue'>Y</td><td id='z' style='border:3px solid green'>Z</td></tr>",
        "border-collapse:collapse",
    );
    let p2 = page(&html2, text.as_ref());
    assert!(near(frag!(p2, "x").border.bottom, 3.0, 0.001), "错位 colspan 不合并：x 下边保留");
    assert!(near(frag!(p2, "y").border.top, 3.0, 0.001), "错位 colspan 不合并：y 上边保留");
}

#[test]
fn qa_yan_g5_两能力正交组合矩阵() {
    let text = text_engine();
    let mk = |layout: &str, collapse: &str| {
        let css = format!("{layout};{collapse}");
        table_html(
            "<tr><td id='a' style='border:2px solid red'>短</td>\
             <td id='b' style='border:2px solid blue'>这是一段明显更长的中文内容用于撑开第二列这是一段明显更长的中文内容</td></tr>",
            &css,
        )
    };
    // 均未声明：均分 + 两条边，与 HEAD 一致。
    let p00 = page(&mk("", ""), text.as_ref());
    assert!(near(frag!(p00, "a").rect.width, 200.0, 0.001), "均未声明仍严格均分");
    assert!(near(frag!(p00, "a").border.right, 2.0, 0.001));
    assert!(near(frag!(p00, "b").border.left, 2.0, 0.001));

    // 只 auto：自适应列宽 + 两条边。
    let p10 = page(&mk("table-layout:auto", ""), text.as_ref());
    let (a10, b10) = (frag!(p10, "a").rect.width, frag!(p10, "b").rect.width);
    assert!(b10 > a10 + 30.0, "只 auto 应自适应：{a10} / {b10}");
    assert!(near(frag!(p10, "a").border.right, 2.0, 0.001), "只 auto 边框不合并");

    // 只 collapse：均分 + 共享边一条。
    let p01 = page(&mk("", "border-collapse:collapse"), text.as_ref());
    assert!(near(frag!(p01, "a").rect.width, 200.0, 0.001), "只 collapse 列宽仍均分");
    assert!(near(frag!(p01, "a").border.right, 0.0, 0.001), "只 collapse 共享边合并");
    assert!(near(frag!(p01, "b").border.left, 2.0, 0.001));

    // 两者同时：自适应 + 共享边一条 + 和守恒（测量用合并后边框，无几何漂移）。
    let p11 = page(&mk("table-layout:auto", "border-collapse:collapse"), text.as_ref());
    let (a11, b11) = (frag!(p11, "a").rect.width, frag!(p11, "b").rect.width);
    assert!(b11 > a11 + 30.0, "组合仍自适应：{a11} / {b11}");
    assert!(near(a11 + b11, 400.0, 0.5), "组合列宽和守恒");
    assert!(near(frag!(p11, "a").border.right, 0.0, 0.001), "组合共享边合并");
    assert!(near(frag!(p11, "b").border.left, 2.0, 0.001));
}
