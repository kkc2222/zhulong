//! M4 增量渲染 · QA 独立对抗验收（严过关 / Yan）
//!
//! 纪律：本文件的页面、扰动与断言全部由 QA 自造，**不复用**工程师侧
//! `crates/zl-engine/tests/m4_incremental.rs` 的任何页面或向量。
//!
//! 唯一裁判（oracle）是 `Page::load(等价改动后的完整 HTML)`：它走完整的
//! parse → compute_styles → layout_viewport → paint 路径，不经过任何增量 API。
//! 增量侧先 `Page::load(原始 HTML)`，再用 `dom_mut()` 做等价改动，随后
//! `relayout_dirty()`。两侧逐节点比 `Style::eq`、逐字节比 `LayoutTree::dump()`、
//! 逐像素比 `Canvas::rgba8()`；并把「脏矩形填底色 + paint_tree_region 重绘」
//! 的结果与全量像素对照，机械判定脏矩形是变化像素的超集。
//!
//! 本文件不更新任何快照，不设置 `UPDATE_SNAPSHOTS`，不改生产代码。

#![forbid(unsafe_code)]

use std::path::Path;

use zl_engine::{Page, Viewport};
use zl_geom::{Color, Rect};
use zl_paint::{Canvas, paint_tree_region};
use zl_text::{PixelSink, SharedTextEngine};
use zhulong::load_font;

const ROOT: &str = env!("CARGO_MANIFEST_DIR");
const VW: usize = 420;
const VH: usize = 520;

fn viewport() -> Viewport {
    Viewport { width: VW as f32, height: VH as f32 }
}

fn text_engine() -> SharedTextEngine {
    let path = Path::new(ROOT).join("../zl-text/tests/fixtures/tiny.ttf");
    load_font(&path).unwrap_or_else(|e| panic!("QA 夹具字体应能加载：{e}"))
}

/// 在自造 HTML 中做一次且仅一次替换；防止夹具写错后「碰巧通过」。
fn replace_once(html: &str, from: &str, to: &str) -> String {
    let count = html.matches(from).count();
    assert_eq!(count, 1, "夹具替换串应唯一（出现 {count} 次）：{from:?}");
    html.replace(from, to)
}

macro_rules! node_by_id {
    ($page:expr, $id:expr) => {{
        let d = $page.dom();
        d.descendants(d.document())
            .find(|&n| d.id(n) == Some($id))
            .unwrap_or_else(|| panic!("QA 夹具：未找到 id={}", $id))
    }};
}

macro_rules! node_by_text {
    ($page:expr, $text:expr) => {{
        let d = $page.dom();
        d.descendants(d.document())
            .find(|&n| d.text(n) == Some($text))
            .unwrap_or_else(|| panic!("QA 夹具：未找到文本 {}", $text))
    }};
}

macro_rules! tail_node {
    ($page:expr) => {{
        let d = $page.dom();
        d.descendants(d.document())
            .find(|&n| d.has_class(n, "qa-tail"))
            .unwrap_or_else(|| panic!("QA 夹具：未找到 qa-tail 元素"))
    }};
}

/// 在 `<body>` 末尾追加一个与现有 qa-tail 同 attrs 的空 div。
/// 槽位分配顺序刻意与「解析追加了同样标签的 HTML」一致，便于逐字节比 dump（dump 含 NodeId）。
fn insert_tail(page: &mut Page) {
    let (kind, body);
    {
        let dom = page.dom();
        let template = tail_node!(page);
        kind = dom.get(template).kind.clone();
        body = dom
            .descendants(dom.document())
            .find(|&n| dom.tag(n) == Some("body"))
            .expect("QA 夹具：应有 body");
    }
    let dom = page.dom_mut();
    let added = dom.alloc(kind);
    dom.append(body, added);
}

fn detach_tail(page: &mut Page) {
    let id = tail_node!(page);
    page.dom_mut().detach(id);
}

fn paint_viewport(page: &Page, text: &dyn zl_text::TextEngine) -> Canvas {
    let mut canvas = Canvas::new(VW, VH);
    page.paint(&mut canvas, (0.0, 0.0), text, Color::WHITE);
    canvas
}

fn changed_pixels(a: &[u8], b: &[u8]) -> Vec<(usize, usize)> {
    assert_eq!(a.len(), b.len(), "QA：两侧画布尺寸应一致");
    let mut out = Vec::new();
    for i in (0..a.len()).step_by(4) {
        if a[i..i + 4] != b[i..i + 4] {
            out.push(((i / 4) % VW, (i / 4) / VW));
        }
    }
    out
}

/// 调用方遵守契约：`fill_rect` 覆盖 `floor(x)..ceil(right)` 列。
fn rect_covers_pixel(rect: Rect, x: usize, y: usize) -> bool {
    let (fx, fy) = (x as f32, y as f32);
    fx >= rect.x.floor() && fx < rect.right().ceil() && fy >= rect.y.floor() && fy < rect.bottom().ceil()
}

/// 核心对照：增量 vs 独立全量 Page::load。返回脏矩形供专项断言复用。
fn check_against_oracle(
    case: &str,
    before_html: &str,
    after_html: &str,
    text: &dyn zl_text::TextEngine,
    mutate: impl FnOnce(&mut Page),
) -> Rect {
    let vp = viewport();
    let mut inc = Page::load(before_html.as_bytes(), vp, text);
    let old = paint_viewport(&inc, text);
    mutate(&mut inc);
    let dirty = inc.relayout_dirty(text);

    let oracle = Page::load(after_html.as_bytes(), vp, text);
    assert_eq!(
        format!("{:?}", inc.dom()),
        format!("{:?}", oracle.dom()),
        "{case}：增量改后的 DOM 与等价 HTML 的全量 DOM 不等（QA 夹具或 diff 有误）"
    );
    let ids: Vec<_> = {
        let dom = inc.dom();
        dom.descendants(dom.document()).collect()
    };
    for id in ids {
        assert_eq!(
            inc.styles().get(id).copied(),
            oracle.styles().get(id).copied(),
            "{case}：节点 {id:?} 的 Style 与全量不等"
        );
    }
    assert_eq!(inc.layout().dump(), oracle.layout().dump(), "{case}：LayoutTree::dump() 与全量不等");
    assert_eq!(inc.layout().content_width, oracle.layout().content_width, "{case}：content_width 不等");
    assert_eq!(inc.layout().content_height, oracle.layout().content_height, "{case}：content_height 不等");

    assert!(dirty.x >= 0.0 && dirty.y >= 0.0, "{case}：脏矩形越出视口左上 {dirty:?}");
    assert!(dirty.right() <= VW as f32 + 0.01 && dirty.bottom() <= VH as f32 + 0.01, "{case}：脏矩形越出视口右下 {dirty:?}");

    let expected = paint_viewport(&oracle, text).rgba8();
    let old_bytes = old.rgba8();
    let changed = changed_pixels(&old_bytes, &expected);
    for &(x, y) in &changed {
        assert!(
            rect_covers_pixel(dirty, x, y),
            "{case}：变化像素 ({x},{y}) 未被脏矩形 {dirty:?} 覆盖"
        );
    }

    if dirty.width > 0.0 && dirty.height > 0.0 {
        let mut partial = old.clone();
        partial.fill_rect(dirty.x, dirty.y, dirty.width, dirty.height, inc.canvas_background(Color::WHITE));
        let painted = paint_tree_region(inc.layout(), text, &mut partial, (0.0, 0.0), dirty);
        assert!(painted.width > 0.0 && painted.height > 0.0, "{case}：重绘矩形为空");
        assert_eq!(
            partial.rgba8(),
            expected,
            "{case}：填底色 + 局部重绘 ≠ 全量 Page::load（脏矩形 {dirty:?}，变化像素 {} 个）",
            changed.len()
        );
    } else {
        assert!(changed.is_empty(), "{case}：无脏区却有 {} 个像素变化", changed.len());
        assert_eq!(old_bytes, expected, "{case}：无脏区时画布不应变化");
    }
    dirty
}

// ---------------------------------------------------------------------------
// QA 自造页面集：每页刻意组合 ≥4 类 M2 复杂特性，标签之间无空白文本节点，
// 使 dom_mut() 的槽位分配与重新 parse 后的 NodeId 严格对齐（dump 含 NodeId）。
// ---------------------------------------------------------------------------

/// 祖先选择器 + 继承 + float + 外边距合并 + 行内 span。
const PAGE_SELECTOR_FLOAT: &str = "<html><head><style>html{background:#f6f2e8}body{margin:0;font-size:16px;color:#222}.box .target{color:#c0392b;background:#fdebd0}.box>p{margin:18px 0;line-height:20px}.float{float:left;width:56px;height:32px;background:#2980b9;color:#fff}.col .t{font-size:20px;color:#8e44ad}[data-x] span{background:#aed6f1}</style></head><body><div class=\"box\" id=\"anchor\" data-x=\"1\"><p id=\"p1\">甲段文字</p><div class=\"float\">浮动</div><div class=\"target\" id=\"t1\"><span id=\"s1\">内层文字</span><span id=\"s2\" style=\"color:currentcolor\">尾字</span></div><div class=\"col\"><div class=\"t\">继承字号</div></div><div class=\"m1\" style=\"height:10px;margin-bottom:16px;background:#16a085\"></div><div class=\"m2\" style=\"height:10px;margin-top:16px;background:#d35400\"></div></div><div class=\"qa-tail\" style=\"height:14px;background:rgb(7,8,9)\">尾块</div></body></html>";

/// position/fixed + z-index + flex + overflow 裁剪 + relative 偏移。
const PAGE_POSITION_FLEX: &str = "<html><head><style>html{background:#eef3f7}body{margin:0;font-size:15px}.row{display:flex;height:46px;align-items:center;background:#f2f2f2}.row>div{width:40px;height:24px;background:#5dade2;margin-right:6px}.frame{width:70px;height:32px;overflow:hidden;background:white}.frame>div{height:80px;background:#f5b041}.fixed{position:fixed;left:8px;top:8px;width:44px;height:20px;background:#e74c3c;z-index:5;color:white}.rel{position:relative;left:6px;height:18px;background:#1abc9c}</style></head><body><div class=\"rel\" id=\"rel1\">相对定位</div><div class=\"row\" id=\"row1\"><div>甲</div><div id=\"flex2\">乙</div><div>丙</div></div><div class=\"frame\" id=\"frame1\"><div id=\"clip1\">裁剪内容</div></div><div class=\"fixed\" id=\"fix1\">固定块</div><div class=\"qa-tail\" style=\"height:14px;background:rgb(9,8,7)\">尾块</div></body></html>";

/// CJK 断行 + inline-block + float/clear + 继承行高。
const PAGE_CJK_INLINE: &str = "<html><head><style>html{background:#fffdf5}body{margin:0;font-size:18px;line-height:24px;width:110px}.ib{display:inline-block;width:34px;height:22px;background:#a9dfbf;vertical-align:middle}.cjk{color:#154360}.left{float:left;width:40px;height:30px;background:#f1948a}.clr{clear:both;height:6px;background:#85929e}</style></head><body><div class=\"cjk\" id=\"cjk1\">中文断行测试标点，禁则处理与对齐</div><div class=\"left\">左浮</div><span class=\"ib\" id=\"ib1\">内块</span><div class=\"clr\"></div><div class=\"cjk\" id=\"cjk2\">第二段落中文内容</div><div class=\"qa-tail\" style=\"height:14px;background:rgb(5,6,7)\">尾块</div></body></html>";

/// 干净子树页：所有安全门通过，专门用于覆盖「真实复用」而非降级路径。
const PAGE_SIMPLE: &str = "<html><head><style>html{background:white}body{margin:0;font-size:16px}.b{height:24px;background:#dddddd}.c{height:24px;background:#eeeeee}</style></head><body><div class=\"b\" id=\"b1\">第一块</div><div class=\"c\" id=\"c1\">第二块</div><div class=\"b\" id=\"b2\">第三块</div><div class=\"qa-tail\" style=\"height:14px;background:rgb(7,8,9)\">尾块</div></body></html>";

const TAIL_SELECTOR_FLOAT: &str = "<div class=\"qa-tail\" style=\"height:14px;background:rgb(7,8,9)\">尾块</div>";
const TAIL_POSITION_FLEX: &str = "<div class=\"qa-tail\" style=\"height:14px;background:rgb(9,8,7)\">尾块</div>";
const TAIL_CJK_INLINE: &str = "<div class=\"qa-tail\" style=\"height:14px;background:rgb(5,6,7)\">尾块</div>";

#[test]
fn qa_oracle_matrix_complex_pages_four_edits() {
    let text = text_engine();

    // ---- 页 1：祖先选择器 + 继承 + float + 外边距合并 ----
    let before = PAGE_SELECTOR_FLOAT;
    let mut after_text = before.to_string();
    after_text = replace_once(&after_text, "甲段文字", "甲段文字改写");
    let after_attr = replace_once(before, "<div class=\"box\" id=\"anchor\" data-x=\"1\">", "<div class=\"plain\" id=\"anchor\" data-x=\"1\">");
    let after_insert = replace_once(before, &format!("{TAIL_SELECTOR_FLOAT}</body>"), &format!("{TAIL_SELECTOR_FLOAT}<div class=\"qa-tail\" style=\"height:14px;background:rgb(7,8,9)\"></div></body>"));
    let after_detach = replace_once(before, TAIL_SELECTOR_FLOAT, "");

    check_against_oracle("选择器/浮动/合并·改文本", before, &after_text, text.as_ref(), |p| {
        let id = node_by_text!(p, "甲段文字");
        assert!(p.dom_mut().set_text(id, "甲段文字改写".into()));
    });
    check_against_oracle("选择器/浮动/合并·改祖先属性", before, &after_attr, text.as_ref(), |p| {
        let id = node_by_id!(p, "anchor");
        assert!(p.dom_mut().set_attr(id, "class", "plain".into()));
    });
    check_against_oracle("选择器/浮动/合并·插入", before, &after_insert, text.as_ref(), insert_tail);
    check_against_oracle("选择器/浮动/合并·删除", before, &after_detach, text.as_ref(), detach_tail);

    // ---- 页 2：fixed + flex + overflow 裁剪 + relative ----
    let before = PAGE_POSITION_FLEX;
    let after_text = replace_once(before, "相对定位", "相对定位改");
    let after_attr = replace_once(
        before,
        "<div class=\"frame\" id=\"frame1\">",
        "<div class=\"frame\" id=\"frame1\" style=\"width:70px;height:38px;overflow:hidden;background:white\">",
    );
    let after_insert = replace_once(before, &format!("{TAIL_POSITION_FLEX}</body>"), &format!("{TAIL_POSITION_FLEX}<div class=\"qa-tail\" style=\"height:14px;background:rgb(9,8,7)\"></div></body>"));
    let after_detach = replace_once(before, TAIL_POSITION_FLEX, "");

    check_against_oracle("定位/flex/裁剪·改文本", before, &after_text, text.as_ref(), |p| {
        let id = node_by_text!(p, "相对定位");
        assert!(p.dom_mut().set_text(id, "相对定位改".into()));
    });
    check_against_oracle("定位/flex/裁剪·改属性", before, &after_attr, text.as_ref(), |p| {
        let id = node_by_id!(p, "frame1");
        assert!(p.dom_mut().set_attr(id, "style", "width:70px;height:38px;overflow:hidden;background:white".into()));
    });
    check_against_oracle("定位/flex/裁剪·插入", before, &after_insert, text.as_ref(), insert_tail);
    check_against_oracle("定位/flex/裁剪·删除", before, &after_detach, text.as_ref(), detach_tail);

    // ---- 页 3：CJK 断行 + inline-block + float/clear ----
    let before = PAGE_CJK_INLINE;
    let after_text = replace_once(before, "第二段落中文内容", "第二段落中文内容扩展");
    let after_attr = replace_once(before, "<div class=\"cjk\" id=\"cjk1\">", "<div class=\"plain\" id=\"cjk1\">");
    let after_insert = replace_once(before, &format!("{TAIL_CJK_INLINE}</body>"), &format!("{TAIL_CJK_INLINE}<div class=\"qa-tail\" style=\"height:14px;background:rgb(5,6,7)\"></div></body>"));
    let after_detach = replace_once(before, TAIL_CJK_INLINE, "");

    check_against_oracle("CJK/inline-block/clear·改文本", before, &after_text, text.as_ref(), |p| {
        let id = node_by_text!(p, "第二段落中文内容");
        assert!(p.dom_mut().set_text(id, "第二段落中文内容扩展".into()));
    });
    check_against_oracle("CJK/inline-block/clear·改属性", before, &after_attr, text.as_ref(), |p| {
        let id = node_by_id!(p, "cjk1");
        assert!(p.dom_mut().set_attr(id, "class", "plain".into()));
    });
    check_against_oracle("CJK/inline-block/clear·插入", before, &after_insert, text.as_ref(), insert_tail);
    check_against_oracle("CJK/inline-block/clear·删除", before, &after_detach, text.as_ref(), detach_tail);

    // ---- 页 4：安全门通过的真实复用路径 ----
    let before = PAGE_SIMPLE;
    let tail = TAIL_SELECTOR_FLOAT;
    let after_text = replace_once(before, "第一块", "第一块改写");
    // 夹具必须与 mutate 一致：mutate 是给 c1 新增行内 style，oracle HTML 也要加同样的属性。
    let after_attr = replace_once(before, "<div class=\"c\" id=\"c1\">", "<div class=\"c\" id=\"c1\" style=\"height:24px;background:#c8e6c9\">");
    let after_insert = replace_once(before, &format!("{tail}</body>"), &format!("{tail}<div class=\"qa-tail\" style=\"height:14px;background:rgb(7,8,9)\"></div></body>"));
    let after_detach = replace_once(before, tail, "");

    check_against_oracle("干净子树复用·改文本", before, &after_text, text.as_ref(), |p| {
        let id = node_by_text!(p, "第一块");
        assert!(p.dom_mut().set_text(id, "第一块改写".into()));
    });
    check_against_oracle("干净子树复用·改属性", before, &after_attr, text.as_ref(), |p| {
        let id = node_by_id!(p, "c1");
        assert!(p.dom_mut().set_attr(id, "style", "height:24px;background:#c8e6c9".into()));
    });
    check_against_oracle("干净子树复用·插入", before, &after_insert, text.as_ref(), insert_tail);
    check_against_oracle("干净子树复用·删除", before, &after_detach, text.as_ref(), detach_tail);
}

/// D02 必测：祖先选择器、子代选择器、属性选择器、id 选择器、继承、
/// rem/currentcolor、!important 与行内样式；改祖先属性必须带动后代样式。
#[test]
fn qa_ancestor_selectors_and_inheritance_match_full() {
    let text = text_engine();
    let before = "<html style=\"font-size:16px\"><head><style>html{background:#fff}.a .target{color:#c0392b}.a>p{font-size:22px}[data-x] span{background:#aed6f1}#root .t{color:#8e44ad!important}.inherit{font-size:1.25em;color:currentcolor}</style></head><body><div class=\"a\" id=\"root\" data-x=\"1\"><p class=\"target\">段落一</p><div class=\"target\"><span>后代一</span><span class=\"inherit\" style=\"border-color:currentcolor\">继承节点</span><div class=\"t\">优先级</div></div><div class=\"other\">无关节点</div></div><div class=\"qa-tail\" style=\"height:14px;background:rgb(1,2,3)\">尾块</div></body></html>";

    // 改祖先 class：.a 失配 → .target / .t / [data-x] span 的样式都要跟着变。
    let after = replace_once(before, "<div class=\"a\" id=\"root\" data-x=\"1\">", "<div class=\"z\" id=\"root\" data-x=\"1\">");
    check_against_oracle("祖先选择器·改祖先 class", before, &after, text.as_ref(), |p| {
        let id = node_by_id!(p, "root");
        assert!(p.dom_mut().set_attr(id, "class", "z".into()));
    });

    // 改后代文本：祖先样式不变，验证后代样式与像素仍逐字节相等。
    let after = replace_once(before, "后代一", "后代一改写");
    check_against_oracle("祖先选择器·改后代文本", before, &after, text.as_ref(), |p| {
        let id = node_by_text!(p, "后代一");
        assert!(p.dom_mut().set_text(id, "后代一改写".into()));
    });
}

const MULTI_PAGE: &str = "<html><head><style>html{background:white}body{margin:0;font-size:16px}.blk{height:72px;background:#e8e8e8}</style></head><body><div class=\"blk\" id=\"top\"><span id=\"toptext\">顶部文字</span></div><div class=\"blk\" id=\"mid\"><span id=\"midtext\">中间文字</span></div><div class=\"blk\" id=\"bottom\"><span id=\"bottomtext\">底部文字</span></div><div class=\"qa-tail\" style=\"height:14px;background:rgb(7,8,9)\">尾块</div></body></html>";

/// D04 必测：相隔很远的两处文本 + 一处属性，脏矩形必须同时覆盖三处。
#[test]
fn qa_multi_point_change_dirty_rect_covers_all() {
    let text = text_engine();
    let before = MULTI_PAGE;
    let mut after = before.to_string();
    after = replace_once(&after, "顶部文字", "顶部文字变");
    after = replace_once(&after, "底部文字", "底部文字变");
    after = replace_once(&after, "<div class=\"blk\" id=\"mid\">", "<div class=\"blk\" id=\"mid\" style=\"height:72px;background:#c8e6c9\">");

    let dirty = check_against_oracle("三处远距变更", before, &after, text.as_ref(), |p| {
        let top = node_by_text!(p, "顶部文字");
        let bottom = node_by_text!(p, "底部文字");
        let mid = node_by_id!(p, "mid");
        let dom = p.dom_mut();
        assert!(dom.set_text(top, "顶部文字变".into()));
        assert!(dom.set_text(bottom, "底部文字变".into()));
        assert!(dom.set_attr(mid, "style", "height:72px;background:#c8e6c9".into()));
    });

    // 三处分别落在 y≈0..72、72..144、144..216；脏矩形必须纵向贯穿三段。
    assert!(dirty.y <= 1.0, "脏矩形未覆盖顶部变更：{dirty:?}");
    assert!(dirty.bottom() >= 215.0, "脏矩形未覆盖底部变更：{dirty:?}");
}

/// 头号风险点：连续两次增量，第二次必须基于第一次的快照而非最初基线。
/// 手段：第二次变更把第一次的变更「还原」。若 last_dom 仍是最初基线，
/// 第二次 diff 会认为没有变化，样式/布局无法回到原值——用独立全量 Page::load 即可抓出。
#[test]
fn qa_two_consecutive_increments_use_fresh_snapshot() {
    let text = text_engine();
    let before = MULTI_PAGE;
    let step1 = replace_once(before, "<div class=\"blk\" id=\"top\">", "<div class=\"blk\" id=\"top\" style=\"height:72px;background:#c8e6c9\">");

    let mut page = Page::load(before.as_bytes(), viewport(), text.as_ref());
    assert_eq!(page.relayout_dirty(text.as_ref()), Rect::ZERO, "无变更时空转");

    let top = node_by_id!(page, "top");
    assert!(page.dom_mut().set_attr(top, "style", "height:72px;background:#c8e6c9".into()));
    let dirty1 = page.relayout_dirty(text.as_ref());
    assert!(dirty1.width > 0.0 && dirty1.height > 0.0, "第一次变更应有脏区");
    {
        let r1 = Page::load(step1.as_bytes(), viewport(), text.as_ref());
        assert_eq!(page.layout().dump(), r1.layout().dump(), "第一次增量布局不等于全量");
        assert_eq!(page.styles().get(top), r1.styles().get(top), "第一次增量样式不等于全量");
    }
    assert_eq!(page.relayout_dirty(text.as_ref()), Rect::ZERO, "第一次增量后 revision 应写回");

    // 还原：删掉刚加的 style 属性，DOM 文本回到初始状态。
    assert!(page.dom_mut().remove_attr(top, "style"));
    let dirty2 = page.relayout_dirty(text.as_ref());
    assert!(dirty2.width > 0.0 && dirty2.height > 0.0, "还原也是变更，不应空转");
    {
        let r2 = Page::load(before.as_bytes(), viewport(), text.as_ref());
        assert_eq!(page.layout().dump(), r2.layout().dump(), "第二次增量（还原）布局不等于全量");
        assert_eq!(page.styles().get(top), r2.styles().get(top), "第二次增量（还原）样式不等于全量，疑似 last_dom 未刷新");
    }
    assert_eq!(page.relayout_dirty(text.as_ref()), Rect::ZERO, "第二次增量后 revision 应写回");
}

/// 快路径与无绕过：没有可观察的公开写路径能改节点而不递增 revision。
#[test]
fn qa_fast_path_and_no_public_bypass() {
    let text = text_engine();
    let mut page = Page::load(PAGE_SIMPLE.as_bytes(), viewport(), text.as_ref());
    assert_eq!(page.relayout_dirty(text.as_ref()), Rect::ZERO);

    // 失败的属性删除不应触发变更。
    let b1 = node_by_id!(page, "b1");
    assert!(!page.dom_mut().remove_attr(b1, "不存在的属性"));
    assert_eq!(page.relayout_dirty(text.as_ref()), Rect::ZERO);

    // alloc 出孤儿节点：revision 递增，diff 无法映射到新树 → 整树降级。
    let (kind, before_len);
    {
        let dom = page.dom();
        let t = tail_node!(page);
        kind = dom.get(t).kind.clone();
        before_len = dom.len();
    }
    let _orphan = page.dom_mut().alloc(kind);
    assert_eq!(page.dom().len(), before_len + 1);
    let dirty = page.relayout_dirty(text.as_ref());
    assert_eq!(dirty, Rect::new(0.0, 0.0, VW as f32, VH as f32), "无法映射的孤儿应整屏降级：{dirty:?}");
    assert_eq!(page.relayout_dirty(text.as_ref()), Rect::ZERO);
}

/// 视口变化走全量 relayout 并刷新快照；其后紧接的 relayout_dirty 必须安全。
#[test]
fn qa_viewport_change_then_incremental() {
    let text = text_engine();
    let vp2 = Viewport { width: 320.0, height: 480.0 };
    let mut page = Page::load(PAGE_SELECTOR_FLOAT.as_bytes(), viewport(), text.as_ref());
    page.set_viewport(vp2, text.as_ref());
    assert_eq!(page.relayout_dirty(text.as_ref()), Rect::ZERO, "set_viewport 后不应有遗留脏区");

    let before = replace_once(PAGE_SELECTOR_FLOAT, "甲段文字", "改前文字");
    let after = replace_once(&before, "改前文字", "改后文字");
    let mut page2 = Page::load(before.as_bytes(), vp2, text.as_ref());
    page2.set_viewport(vp2, text.as_ref());
    let old = paint_viewport(&page2, text.as_ref());
    let id = node_by_text!(page2, "改前文字");
    assert!(page2.dom_mut().set_text(id, "改后文字".into()));
    let dirty = page2.relayout_dirty(text.as_ref());
    let oracle = Page::load(after.as_bytes(), vp2, text.as_ref());
    assert_eq!(page2.layout().dump(), oracle.layout().dump(), "变视口后增量布局不等于全量");
    let mut partial = old.clone();
    partial.fill_rect(dirty.x, dirty.y, dirty.width, dirty.height, page2.canvas_background(Color::WHITE));
    paint_tree_region(page2.layout(), text.as_ref(), &mut partial, (0.0, 0.0), dirty);
    assert_eq!(partial.rgba8(), paint_viewport(&oracle, text.as_ref()).rgba8(), "变视口后脏区重绘不等于全量");
}

/// reload_stylesheets 必须打 styles_dirty：改 <style> 内容后不许复用旧样式。
#[test]
fn qa_stylesheet_reload_matches_full() {
    let text = text_engine();
    let before = "<html><head><style>.z{color:#c0392b;background:#fdebd0}</style></head><body><div class=\"z\" id=\"d1\">样式文本</div><div class=\"qa-tail\" style=\"height:14px;background:rgb(1,2,3)\">尾块</div></body></html>";
    let after = replace_once(before, ".z{color:#c0392b;background:#fdebd0}", ".z{color:#2980b9;background:#f9e79f}");

    let mut page = Page::load(before.as_bytes(), viewport(), text.as_ref());
    let old = paint_viewport(&page, text.as_ref());
    // 找到 <style> 内的文本节点并改内容。
    let style_text;
    {
        let dom = page.dom();
        let style = dom.descendants(dom.document()).find(|&n| dom.tag(n) == Some("style")).expect("应有 style");
        style_text = *dom.children(style).first().expect("style 应有文本子节点");
    }
    assert!(page.dom_mut().set_text(style_text, ".z{color:#2980b9;background:#f9e79f}".into()));
    page.reload_stylesheets();
    let dirty = page.relayout_dirty(text.as_ref());
    assert!(dirty.width > 0.0 && dirty.height > 0.0, "样式表变化不能走空转快路径");

    let oracle = Page::load(after.as_bytes(), viewport(), text.as_ref());
    assert_eq!(page.layout().dump(), oracle.layout().dump(), "reload_stylesheets 后布局不等于全量");
    let d1 = node_by_id!(page, "d1");
    assert_eq!(page.styles().get(d1), oracle.styles().get(d1), "reload_stylesheets 后样式不等于全量");
    let mut partial = old.clone();
    partial.fill_rect(dirty.x, dirty.y, dirty.width, dirty.height, page.canvas_background(Color::WHITE));
    paint_tree_region(page.layout(), text.as_ref(), &mut partial, (0.0, 0.0), dirty);
    assert_eq!(partial.rgba8(), paint_viewport(&oracle, text.as_ref()).rgba8(), "reload_stylesheets 后脏区重绘不等于全量");

    // 仅 reload_stylesheets（内容未变）也不得被快路径吞掉。
    let mut page2 = Page::load(before.as_bytes(), viewport(), text.as_ref());
    page2.reload_stylesheets();
    assert!(page2.relayout_dirty(text.as_ref()).width > 0.0, "仅 reload_stylesheets 也应重排");
}

const SCROLL_PAGE: &str = "<html style=\"background:#eef3f7\"><head><style>body{margin:0;font-size:16px}.blk{height:60px;background:#f5b041}.fixed{position:fixed;left:6px;top:6px;width:40px;height:18px;background:#e74c3c}.frame{width:70px;height:30px;overflow:hidden;background:white}.frame>div{height:90px;background:#8e44ad}</style></head><body><div class=\"blk\">第一块</div><div class=\"blk\">第二块</div><div class=\"fixed\">固定</div><div class=\"frame\"><div>裁剪内容</div></div><div class=\"blk\">第三块</div><div class=\"blk\">第四块</div></body></html>";

/// 滚动：整数/亚像素/半透明底色/fixed/裁剪容器，逐像素比全量 paint；并查透明洞。
#[test]
fn qa_set_scroll_matches_full_paint() {
    let text = text_engine();
    let vp = Viewport { width: 120.0, height: 90.0 };
    let page = Page::load(SCROLL_PAGE.as_bytes(), vp, text.as_ref());

    for &(sx, sy) in &[(0.0_f32, 24.0_f32), (0.0, 41.0), (0.0, 60.0)] {
        let mut inc = Canvas::new(vp.width as usize, vp.height as usize);
        page.paint(&mut inc, (0.0, 0.0), text.as_ref(), Color::WHITE);
        let painted = page.set_scroll(&mut inc, (sx, sy), (0.0, 0.0), text.as_ref(), Color::WHITE);
        assert!(painted.width > 0.0 && painted.height > 0.0, "整数滚动应返回非空重绘区");
        let mut full = Canvas::new(vp.width as usize, vp.height as usize);
        page.paint(&mut full, (sx, sy), text.as_ref(), Color::WHITE);
        assert_eq!(inc.rgba8(), full.rgba8(), "整数滚动 {sx},{sy} 与全量 paint 不一致");
        assert!(
            inc.rgba8().chunks_exact(4).all(|p| p[3] == 255),
            "整数滚动 {sx},{sy} 留下透明洞（scroll_by 的边条未填底色）"
        );
    }

    // fixed 元素滚动后仍在同一视口位置。
    let mut inc = Canvas::new(vp.width as usize, vp.height as usize);
    page.paint(&mut inc, (0.0, 0.0), text.as_ref(), Color::WHITE);
    page.set_scroll(&mut inc, (0.0, 41.0), (0.0, 0.0), text.as_ref(), Color::WHITE);
    let mut full = Canvas::new(vp.width as usize, vp.height as usize);
    page.paint(&mut full, (0.0, 41.0), text.as_ref(), Color::WHITE);
    assert_eq!(inc.get(10, 10), Color::rgb8(231, 76, 60), "fixed 块应固定");
    assert_eq!(inc.get(10, 10), full.get(10, 10), "fixed 块与全量不一致");

    // 亚像素滚动：退化为全量 paint。
    let mut inc = Canvas::new(vp.width as usize, vp.height as usize);
    page.paint(&mut inc, (0.0, 0.0), text.as_ref(), Color::WHITE);
    let painted = page.set_scroll(&mut inc, (0.0, 24.5), (0.0, 0.0), text.as_ref(), Color::WHITE);
    let mut full = Canvas::new(vp.width as usize, vp.height as usize);
    page.paint(&mut full, (0.0, 24.5), text.as_ref(), Color::WHITE);
    assert_eq!(painted, Rect::new(0.0, 0.0, vp.width, vp.height), "亚像素应整屏重绘");
    assert_eq!(inc.rgba8(), full.rgba8(), "亚像素滚动与全量不一致");

    // 半透明底色：退化为全量 paint。
    let translucent = Color::WHITE.with_alpha(0.5);
    let mut inc = Canvas::new(vp.width as usize, vp.height as usize);
    page.paint(&mut inc, (0.0, 0.0), text.as_ref(), Color::WHITE);
    let painted = page.set_scroll(&mut inc, (0.0, 24.0), (0.0, 0.0), text.as_ref(), translucent);
    let mut full = Canvas::new(vp.width as usize, vp.height as usize);
    page.paint(&mut full, (0.0, 0.0), text.as_ref(), Color::WHITE);
    page.paint(&mut full, (0.0, 24.0), text.as_ref(), translucent);
    assert_eq!(painted, Rect::new(0.0, 0.0, vp.width, vp.height), "半透明底色应整屏重绘");
    assert_eq!(inc.rgba8(), full.rgba8(), "半透明底色与全量不一致");

    // 同位置滚动：返回 ZERO 且画布不变。
    let mut inc = Canvas::new(vp.width as usize, vp.height as usize);
    page.paint(&mut inc, (0.0, 0.0), text.as_ref(), Color::WHITE);
    let before_bytes = inc.rgba8();
    assert_eq!(page.set_scroll(&mut inc, (0.0, 0.0), (0.0, 0.0), text.as_ref(), Color::WHITE), Rect::ZERO);
    assert_eq!(inc.rgba8(), before_bytes);
}

/// 跨世系整树降级：两次独立解析不共享 arena 身份。
#[test]
fn qa_cross_lineage_diff_full_rebuild() {
    let a = Page::load(PAGE_SIMPLE.as_bytes(), viewport(), &zl_text::BitmapFont);
    let b = Page::load(PAGE_SIMPLE.as_bytes(), viewport(), &zl_text::BitmapFont);
    let dom_a = a.dom();
    let dom_b = b.dom();
    assert_ne!(dom_a.lineage(), dom_b.lineage(), "两次独立解析必须不同世系");
    let edit = dom_b.diff(dom_a);
    assert!(edit.full_rebuild, "跨世系 diff 必须 full_rebuild");
    let mut cloned = dom_a.clone();
    let (kind, doc);
    {
        let t = tail_node!(&a);
        kind = dom_a.get(t).kind.clone();
        doc = dom_a.document();
    }
    let added = cloned.alloc(kind);
    cloned.append(doc, added);
    assert!(!cloned.diff(dom_a).full_rebuild, "Clone 保持世系，同世系差异不应 full_rebuild");
}

/// 18 个旧公开方法 + 2 个新增方法全部可调用，签名与行为零回归。
#[test]
fn qa_public_api_surface_unchanged() {
    let text = text_engine();
    let vp = viewport();

    // 1 load / 2 from_dom（类型推断，Dom 由已有页面克隆得到）
    let mut page = Page::load(PAGE_SIMPLE.as_bytes(), vp, text.as_ref());
    let mut from_dom = Page::from_dom(page.dom().clone(), vp, text.as_ref());
    // 3 relayout
    from_dom.relayout(text.as_ref());
    // 4 set_viewport
    from_dom.set_viewport(vp, text.as_ref());
    // 5 dom / 6 dom_mut
    let _ = from_dom.dom();
    let _ = from_dom.dom_mut();
    // 7 reload_stylesheets
    from_dom.reload_stylesheets();
    // 8 styles / 9 layout / 10 viewport
    assert!(from_dom.styles().get(from_dom.dom().document()).is_none());
    assert!(!from_dom.layout().dump().is_empty());
    assert_eq!(from_dom.viewport(), vp);
    // 11 title（夹具无 title）
    let _ = from_dom.title();
    // 12 content_size / 13 clamp_scroll
    let (w, h) = from_dom.content_size();
    assert!(w >= vp.width && h >= vp.height);
    assert_eq!(from_dom.clamp_scroll((-1.0, -1.0)), (0.0, 0.0));
    // 14 paint / 15 canvas_background / 16 snapshot
    let mut canvas = Canvas::new(VW, VH);
    from_dom.paint(&mut canvas, (0.0, 0.0), text.as_ref(), Color::WHITE);
    assert_eq!(from_dom.canvas_background(Color::WHITE), Color::WHITE);
    let snap = from_dom.snapshot(text.as_ref());
    assert!(snap.width() >= VW);
    // 17 hit_test / 18 link_at
    let _ = from_dom.hit_test(10.0, 10.0, (0.0, 0.0));
    let _ = from_dom.link_at(10.0, 10.0, (0.0, 0.0));

    // 新增两方法
    assert_eq!(page.relayout_dirty(text.as_ref()), Rect::ZERO);
    assert_eq!(page.set_scroll(&mut canvas, (0.0, 0.0), (0.0, 0.0), text.as_ref(), Color::WHITE), Rect::ZERO);
}


