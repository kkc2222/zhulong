//! 工程师自测（G5）：两属性全链路、auto 列宽、collapse 共享边、小数滚动逐字节。
//!
//! 本文件是工程师实现侧自检，不替代 QA 独立文件 `qa_g5_render_gaps.rs`；
//! 夹具、期望值与断言均按 docs/25-render-gaps-design.md 冻结口径编写，
//! 不更新任何快照、不写文件、只做纯断言。

#![forbid(unsafe_code)]

use std::path::Path;

use zl_css::{compute_styles, BorderCollapse, TableLayout};
use zl_engine::{Page, Viewport};
use zl_geom::Color;
use zl_json::Value;
use zl_paint::Canvas;
use zl_text::{SharedTextEngine, TextEngine};
use zhulong::load_font;

const ROOT: &str = env!("CARGO_MANIFEST_DIR");
const VW: usize = 240;
const VH: usize = 120;

fn text_engine() -> SharedTextEngine {
    let path = Path::new(ROOT).join("../zl-text/tests/fixtures/tiny.ttf");
    load_font(&path).unwrap_or_else(|e| panic!("自测夹具字体应能加载：{e}"))
}

fn page_of(html: &str, text: &dyn TextEngine) -> Page {
    Page::load(html.as_bytes(), Viewport { width: VW as f32, height: VH as f32 }, text)
}

fn page_sized(html: &str, width: f32, height: f32, text: &dyn TextEngine) -> Page {
    Page::load(html.as_bytes(), Viewport { width, height }, text)
}

macro_rules! node_by_id {
    ($page:expr, $id:expr) => {{
        let dom = $page.dom();
        dom.descendants(dom.document())
            .find(|&n| dom.id(n) == Some($id))
            .unwrap_or_else(|| panic!("自测夹具缺少 id={}", $id))
    }};
}

macro_rules! frag_by_id {
    ($page:expr, $id:expr) => {{
        let node = node_by_id!($page, $id);
        $page
            .layout()
            .fragments()
            .into_iter()
            .find(|f| f.node == Some(node))
            .cloned()
            .unwrap_or_else(|| panic!("id={} 没有片段", $id))
    }};
}

fn near(a: f32, b: f32, eps: f32) -> bool {
    (a - b).abs() <= eps
}

/// 首个差异像素坐标，便于定位 1px 接缝；无差异时返回空串。
fn first_diff(a: &[u8], b: &[u8]) -> String {
    assert_eq!(a.len(), b.len(), "两侧画布字节数应相同");
    for i in (0..a.len()).step_by(4) {
        if a[i..i + 4] != b[i..i + 4] {
            return format!("首个差异像素 ({}, {})：{:?} vs {:?}", (i / 4) % VW, (i / 4) / VW, &a[i..i + 4], &b[i..i + 4]);
        }
    }
    String::new()
}

// ------------------------------------------------------------------ U-G5-1

#[test]
fn 工程师_两属性解析不继承与键序() {
    let text = text_engine();
    let page = page_sized(
        "<body><table id='t' style='table-layout:auto;border-collapse:collapse'><tr><td id='c'>甲</td></tr></table>\
         <table id='u'><tr><td id='d'>乙</td></tr></table></body>",
        800.0,
        600.0,
        text.as_ref(),
    );
    let styles = page.styles();
    let table = node_by_id!(page, "t");
    let child = node_by_id!(page, "c");
    let plain_table = node_by_id!(page, "u");
    let plain_child = node_by_id!(page, "d");
    assert_eq!(styles.get(table).unwrap().table_layout, TableLayout::Auto);
    assert_eq!(styles.get(table).unwrap().border_collapse, BorderCollapse::Collapse);
    assert_eq!(styles.get(child).unwrap().table_layout, TableLayout::Fixed);
    assert_eq!(styles.get(child).unwrap().border_collapse, BorderCollapse::Separate);
    assert_eq!(styles.get(plain_table).unwrap().table_layout, TableLayout::Fixed);
    assert_eq!(styles.get(plain_child).unwrap().border_collapse, BorderCollapse::Separate);

    let invalid = page_sized(
        "<body><table id='bad' style='table-layout:weird;border-collapse:weird'><tr><td>x</td></tr></table></body>",
        800.0,
        600.0,
        text.as_ref(),
    );
    let bad = node_by_id!(invalid, "bad");
    assert_eq!(invalid.styles().get(bad).unwrap().table_layout, TableLayout::Fixed);
    assert_eq!(invalid.styles().get(bad).unwrap().border_collapse, BorderCollapse::Separate);

    let json = styles.get(table).unwrap().to_json();
    assert_eq!(json.get("table_layout").and_then(Value::as_str), Some("Auto"));
    assert_eq!(json.get("border_collapse").and_then(Value::as_str), Some("Collapse"));
    assert_eq!(json, styles.get(table).unwrap().to_json(), "同一输入两次导出应逐字节相同");
    let keys: Vec<&str> = json.as_object().unwrap().iter().map(|(k, _)| k.as_str()).collect();
    let overflow = keys.iter().position(|&k| k == "overflow").unwrap();
    assert_eq!(keys[overflow + 1], "table_layout");
    assert_eq!(keys[overflow + 2], "border_collapse");
    assert_eq!(keys[overflow + 3], "flex_direction");

    // 未声明时与 HEAD 的计算结果一致：两字段为初始值，且与新解析器结果一致。
    let document = zl_html::parse("<body><table><tr><td>x</td></tr></table></body>".as_bytes());
    let plain = compute_styles(&document, &[], 800.0, 600.0);
    let plain_table_node = document.descendants(document.document())
        .find(|&n| document.tag(n) == Some("table"))
        .unwrap();
    assert_eq!(plain.get(plain_table_node).unwrap().table_layout, TableLayout::Fixed);
    assert_eq!(plain.get(plain_table_node).unwrap().border_collapse, BorderCollapse::Separate);
}

// ------------------------------------------------------------------ U-G5-2

#[test]
fn 工程师_auto列宽明显不等且未声明仍均分() {
    let text = text_engine();
    let long = "这是一段明显更长的中文内容用于撑开第一列这是一段明显更长的中文内容";
    let html = format!(
        "<body style='margin:0'><table style='width:400px;table-layout:auto'><tr>\
         <td id='a'>短</td><td id='b'>{long}</td><td id='c'>中等长度内容</td></tr></table></body>"
    );
    let auto = page_sized(&html, 800.0, 600.0, text.as_ref());
    let a = frag_by_id!(auto, "a").rect.width;
    let b = frag_by_id!(auto, "b").rect.width;
    let c = frag_by_id!(auto, "c").rect.width;
    assert!(b > a + 20.0, "长内容列应明显宽于短内容列：{a} / {b}");
    assert!(c > a, "中等内容列应宽于短内容列：{a} / {c}");
    assert!(near(a + b + c, 400.0, 0.5), "auto 列宽和应等于表格内容宽：{a}+{b}+{c}");
    for w in [a, b, c] {
        assert!(w.is_finite() && w >= 0.0);
    }

    let fixed = page_sized(
        "<body style='margin:0'><table style='width:300px'><tr><td id='x'>短</td><td id='y'>很长很长很长很长很长很长</td><td id='z'>中</td></tr></table></body>",
        800.0,
        600.0,
        text.as_ref(),
    );
    for id in ["x", "y", "z"] {
        assert!(near(frag_by_id!(fixed, id).rect.width, 100.0, 0.001), "未声明仍严格均分：{id}");
    }
}

#[test]
fn 工程师_auto列宽三分支与colspan均摊() {
    let text = text_engine();
    // A：Σmax < 可用宽；三列平分余量，列宽和守恒。
    let spare = page_sized(
        "<body style='margin:0'><table style='width:400px;table-layout:auto'><tr>\
         <td id='a'>甲</td><td id='b'>乙</td><td id='c'>丙</td></tr></table></body>",
        800.0,
        600.0,
        text.as_ref(),
    );
    let widths: Vec<f32> = ["a", "b", "c"].iter().map(|id| frag_by_id!(spare, id).rect.width).collect();
    assert!(near(widths.iter().sum::<f32>(), 400.0, 0.5), "分支 A 列宽和守恒：{widths:?}");

    // C：Σmin > 可用宽；整体比例缩放后仍有限、非负、总和守恒（主理人裁定不保 min）。
    let long = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789".repeat(3);
    let tight_html = format!(
        "<body style='margin:0'><table style='width:400px;table-layout:auto'><tr>\
         <td id='a' style='white-space:nowrap'>{long}</td><td id='b'>乙</td><td id='c'>丙</td></tr></table></body>"
    );
    let tight = page_sized(&tight_html, 800.0, 600.0, text.as_ref());
    let widths: Vec<f32> = ["a", "b", "c"].iter().map(|id| frag_by_id!(tight, id).rect.width).collect();
    for w in &widths {
        assert!(w.is_finite() && *w >= 0.0, "分支 C 不得出现非有限或负宽：{widths:?}");
    }
    assert!(near(widths.iter().sum::<f32>(), 400.0, 0.5), "分支 C 列宽和守恒：{widths:?}");

    // colspan=2：跨格宽度等于两列宽之和；前缀和定位正确。
    let span = page_sized(
        "<body style='margin:0'><table style='width:400px;table-layout:auto'>\
         <tr><td id='a'>甲</td><td id='b'>乙</td><td id='c'>丙</td></tr>\
         <tr><td id='s' colspan='2'>跨两列</td><td id='t'>尾列</td></tr></table></body>",
        800.0,
        600.0,
        text.as_ref(),
    );
    let a = frag_by_id!(span, "a").rect.width;
    let b = frag_by_id!(span, "b").rect.width;
    let cell = frag_by_id!(span, "s");
    assert!(near(cell.rect.width, a + b, 0.5), "colspan=2 宽等于两列宽之和：{} vs {a}+{b}", cell.rect.width);
    assert!(near(cell.rect.x, frag_by_id!(span, "a").rect.x, 0.5), "colspan 起点为列前缀和");
}

// ------------------------------------------------------------------ U-G5-3 / U-G5-2 组合

#[test]
fn 工程师_collapse共享边与冲突三规则() {
    let text = text_engine();
    let table = |left: &str, right: &str, extra: &str| {
        format!(
            "<body style='margin:0'><table style='width:200px;{extra}'><tr>\
             <td id='l' style='border:{left}'>A</td><td id='r' style='border:{right}'>B</td></tr></table></body>"
        )
    };

    // 默认 separate：双方各画各的边。
    let separate = page_sized(&table("2px solid red", "2px solid blue", ""), 800.0, 600.0, text.as_ref());
    assert!(near(frag_by_id!(separate, "l").border.right, 2.0, 0.001));
    assert!(near(frag_by_id!(separate, "r").border.left, 2.0, 0.001));

    // 平局右胜：右侧颜色/样式取胜者，左侧整条置 0。
    let collapse = page_sized(&table("2px solid red", "2px solid blue", "border-collapse:collapse"), 800.0, 600.0, text.as_ref());
    let left = frag_by_id!(collapse, "l");
    let right = frag_by_id!(collapse, "r");
    assert!(near(left.border.right, 0.0, 0.001), "败者右边框归零");
    assert_eq!(left.style.border_style.right, zl_css::BorderStyle::None);
    assert!(near(right.border.left, 2.0, 0.001), "胜者保留整条左边框");
    assert_eq!(right.style.border_color.left, right.style.border_color.top, "颜色随胜者，不与败者混色");
    assert!(near(left.border.top, 2.0, 0.001) && near(right.border.right, 2.0, 0.001), "表外框不参与合并");

    // 宽者胜：左侧 2px 红 vs 右侧 4px 蓝 → 共享边 4px 蓝。
    let wider = page_sized(&table("2px solid red", "4px solid blue", "border-collapse:collapse"), 800.0, 600.0, text.as_ref());
    assert!(near(frag_by_id!(wider, "l").border.right, 0.0, 0.001));
    assert!(near(frag_by_id!(wider, "r").border.left, 4.0, 0.001));

    // 垂直平局下胜：上格下边归零，下格上边保留。
    let vertical = page_sized(
        "<body style='margin:0'><table style='width:200px;border-collapse:collapse'>\
         <tr><td id='u' style='border:2px solid red'>A</td></tr>\
         <tr><td id='d' style='border:2px solid blue'>B</td></tr></table></body>",
        800.0,
        600.0,
        text.as_ref(),
    );
    assert!(near(frag_by_id!(vertical, "u").border.bottom, 0.0, 0.001));
    assert!(near(frag_by_id!(vertical, "d").border.top, 2.0, 0.001));

    // 与 auto 正交：共享边一条，列宽仍按内容自适应且和守恒。
    let combined_html = format!(
        "<body style='margin:0'><table style='width:400px;table-layout:auto;border-collapse:collapse'><tr>\
         <td id='a' style='border:2px solid red'>短</td><td id='b' style='border:2px solid blue'>{long}</td></tr></table></body>",
        long = "这是一段明显更长的中文内容用于撑开第二列"
    );
    let combined = page_sized(&combined_html, 800.0, 600.0, text.as_ref());
    let a = frag_by_id!(combined, "a").rect.width;
    let b = frag_by_id!(combined, "b").rect.width;
    assert!(b > a + 20.0, "组合矩阵仍应自适应列宽：{a} / {b}");
    assert!(near(a + b, 400.0, 0.5));
    assert!(near(frag_by_id!(combined, "a").border.right, 0.0, 0.001));
    assert!(near(frag_by_id!(combined, "b").border.left, 2.0, 0.001));
}

// ------------------------------------------------------------------ U-G5-4

#[test]
fn 工程师_小数滚动增量与全量逐字节相等() {
    let text = text_engine();
    let mut rows = String::new();
    for i in 0..12 {
        rows.push_str(&format!("<div style='border-bottom:1px solid black;height:20px'>第{i}段内容</div>"));
    }
    let html = format!("<body style='margin:0'>{rows}</body>");

    let paint_full = |scroll: (f32, f32)| {
        let oracle = page_of(&html, text.as_ref());
        let mut canvas = Canvas::new(VW, VH);
        oracle.paint(&mut canvas, scroll, text.as_ref(), Color::WHITE);
        canvas
    };

    let page = page_of(&html, text.as_ref());
    let mut canvas = Canvas::new(VW, VH);
    page.paint(&mut canvas, (0.0, 0.5), text.as_ref(), Color::WHITE);

    let mut prev = (0.0f32, 0.5f32);
    for next_y in [20.5f32, 40.5, 60.5] {
        let next = (0.0f32, next_y);
        let rect = page.set_scroll(&mut canvas, next, prev, text.as_ref(), Color::WHITE);
        assert!(
            near(rect.x, 0.0, 0.001) && near(rect.y, 0.0, 0.001)
                && near(rect.width, VW as f32, 0.001) && near(rect.height, VH as f32, 0.001),
            "小数绝对量应退全量并返回整屏视口：{rect:?}"
        );
        let expected = paint_full(next);
        let (got, want) = (canvas.rgba8(), expected.rgba8());
        assert_eq!(got, want, "滚动到 {next:?} 的增量与全量应逐字节相等；{}", first_diff(&got, &want));
        prev = next;
    }

    // 小数位置同值滚动：同位置 ZERO 优先，画布不变。
    let before = canvas.rgba8();
    let zero = page.set_scroll(&mut canvas, prev, prev, text.as_ref(), Color::WHITE);
    assert!(near(zero.width, 0.0, 0.001) && near(zero.height, 0.0, 0.001), "同值小数滚动应返回 ZERO");
    assert_eq!(before, canvas.rgba8());

    // 整数滚动仍走局部脏区快路径（M4 既有冻结用例覆盖其像素语义，
    // 本自测只守「不因新增守卫退化为全量」这一条 U-G5-4 ④ 判据）。
    let mut integer_canvas = Canvas::new(VW, VH);
    page.paint(&mut integer_canvas, (0.0, 0.0), text.as_ref(), Color::WHITE);
    let dirty = page.set_scroll(&mut integer_canvas, (0.0, 20.0), (0.0, 0.0), text.as_ref(), Color::WHITE);
    assert!(dirty.width < VW as f32 || dirty.height < VH as f32, "整数滚动应返回局部脏区而非整屏：{dirty:?}");
    assert!(dirty.width > 0.0 && dirty.height > 0.0, "整数滚动应有非空脏区：{dirty:?}");
}
