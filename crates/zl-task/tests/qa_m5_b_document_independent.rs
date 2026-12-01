//! M5 批次 B / E10 文档独立验收向量（QA 严过关）。
//!
//! 与工程师自测用的是**不同的 HTML、不同的视口、不同的对比实现**：
//! 逐节点递归比较 ensure_layout 与全量 relayout 的产物，覆盖 B-5①~⑤。

use zl_engine::{Fragment, Page, Viewport};
use zl_task::{DocId, Document, DocumentError, RenderLevel};
use zl_text::BitmapFont;

/// 独立夹具：嵌套容器 + 多文本节点 + 内联样式，与工程师的单 div 样例不同。
const QA_HTML: &str = r#"
<!doctype html>
<html><head><title>QA 独立文档</title>
<style>
  html,body{margin:0;padding:0}
  .outer{width:260px;background:#eef}
  .a{width:100px;height:30px;background:#123456;color:#fff}
  .b{height:16px}
  .c{width:60px;height:12px}
</style></head>
<body>
  <div class="outer">
    <div class="a">烛龙</div>
    <div class="b">第二段文字</div>
    <span class="c">尾</span>
  </div>
  <p>结尾段落</p>
</body></html>
"#;

fn qa_viewport() -> Viewport {
    Viewport { width: 400.0, height: 300.0 }
}

fn qa_semantic() -> Document {
    Document::new(DocId(91), "https://qa.example/independent".to_string(), QA_HTML.as_bytes(), qa_viewport())
}

/// QA 独立写的逐节点对比：比较 kind / node / rect 四值 / text / baseline / children 递归。
fn qa_assert_fragment_tree_equal(actual: &[&Fragment], expected: &[&Fragment], path: &str) {
    assert_eq!(actual.len(), expected.len(), "{path}：节点数不同");
    for (i, (a, b)) in actual.iter().zip(expected.iter()).enumerate() {
        let here = format!("{path}/[{i}]");
        assert_eq!(a.kind, b.kind, "{here}：kind 不同");
        assert_eq!(a.node, b.node, "{here}：node 不同");
        assert_eq!(a.text, b.text, "{here}：text 不同");
        assert_eq!(a.rect.x, b.rect.x, "{here}：rect.x 不同");
        assert_eq!(a.rect.y, b.rect.y, "{here}：rect.y 不同");
        assert_eq!(a.rect.width, b.rect.width, "{here}：rect.width 不同");
        assert_eq!(a.rect.height, b.rect.height, "{here}：rect.height 不同");
        assert_eq!(a.baseline, b.baseline, "{here}：baseline 不同");
        assert_eq!(a.children.len(), b.children.len(), "{here}：children 数不同");
        let a_children: Vec<&Fragment> = a.children.iter().collect();
        let b_children: Vec<&Fragment> = b.children.iter().collect();
        qa_assert_fragment_tree_equal(&a_children, &b_children, &here);
    }
}

#[test]
fn qa_b5_semantic_document_has_no_layout_and_no_frame() {
    // B-5①：新建 Semantic 文档无布局无帧。
    let document = qa_semantic();
    assert!(document.layout().is_none());
    assert!(document.frame().is_none());
    assert_eq!(document.level(), RenderLevel::L0);
}

#[test]
fn qa_b5_ensure_layout_equals_full_relayout_node_by_node() {
    // B-5②：独立对比实现，逐节点递归比较。
    let mut document = qa_semantic();
    let incremental = document.ensure_layout(&BitmapFont);
    assert!(document.layout().is_some());

    let mut page = Page::load(QA_HTML.as_bytes(), qa_viewport(), &BitmapFont);
    page.relayout(&BitmapFont);
    let full = page.layout();

    let actual_fragments = incremental.fragments();
    let expected_fragments = full.fragments();
    qa_assert_fragment_tree_equal(&actual_fragments, &expected_fragments, "root");
    assert_eq!(incremental.dump(), full.dump(), "dump 也须逐字节相同");
}

#[test]
fn qa_b5_ensure_layout_is_idempotent() {
    let mut document = qa_semantic();
    let first = document.ensure_layout(&BitmapFont);
    let second = document.ensure_layout(&BitmapFont);
    assert!(std::sync::Arc::ptr_eq(&first, &second), "重复调用返回同一份产物");
}

#[test]
fn qa_b5_demote_returns_artifacts_before_discarding() {
    // B-5③：先返回非空产物，再丢弃。
    let mut document = qa_semantic();
    let change = document.elevate(RenderLevel::L2, &BitmapFont);
    assert_eq!(change.to, RenderLevel::L2);
    assert!(document.layout().is_some() && document.frame().is_some());

    let artifacts = document.demote(RenderLevel::L0);
    assert_eq!(artifacts.len(), 2, "布局与帧都要先包成产物");
    let mut saw_layout = false;
    let mut saw_frame = false;
    for artifact in &artifacts {
        match artifact {
            zl_task::Artifact::Layout { doc, json } => {
                assert_eq!(*doc, DocId(91));
                assert!(!zl_json::to_string(json).is_empty(), "布局 JSON 产物须非空");
                saw_layout = true;
            }
            zl_task::Artifact::Frame { doc, png } => {
                assert_eq!(*doc, DocId(91));
                assert!(png.len() > 100, "PNG 帧产物须非空");
                assert_eq!(&png[..8], &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
                saw_frame = true;
            }
            other => panic!("不该出现其它产物：{other:?}"),
        }
    }
    assert!(saw_layout && saw_frame);
    assert!(document.layout().is_none());
    assert!(document.frame().is_none());
    assert_eq!(document.level(), RenderLevel::L0);
}

#[test]
fn qa_b5_demote_to_layout_level_only_drops_frame() {
    let mut document = qa_semantic();
    let _ = document.elevate(RenderLevel::L2, &BitmapFont);
    let artifacts = document.demote(RenderLevel::L1);
    assert_eq!(artifacts.len(), 1);
    assert!(matches!(artifacts[0], zl_task::Artifact::Frame { .. }));
    assert!(document.layout().is_some());
    assert!(document.frame().is_none());
    assert_eq!(document.level(), RenderLevel::L1);
}

#[test]
fn qa_b5_elevate_only_goes_up_never_down() {
    // B-5④：L0→L1 后再 elevate(L0) 不降；L2→elevate(L1) 也不降。
    let mut document = qa_semantic();
    let first = document.elevate(RenderLevel::L1, &BitmapFont);
    assert_eq!((first.from, first.to), (RenderLevel::L0, RenderLevel::L1));
    assert!(first.did_layout && !first.did_paint);

    let lower = document.elevate(RenderLevel::L0, &BitmapFont);
    assert_eq!((lower.from, lower.to), (RenderLevel::L1, RenderLevel::L1));
    assert!(!lower.did_layout && !lower.did_paint);
    assert!(document.layout().is_some());

    let to_l2 = document.elevate(RenderLevel::L2, &BitmapFont);
    assert_eq!((to_l2.from, to_l2.to), (RenderLevel::L1, RenderLevel::L2));
    assert!(to_l2.did_paint);
    let lower_again = document.elevate(RenderLevel::L1, &BitmapFont);
    assert_eq!((lower_again.from, lower_again.to), (RenderLevel::L2, RenderLevel::L2));
    assert!(document.frame().is_some(), "降级请求不得丢帧");
}

#[test]
fn qa_b5_geometry_without_layout_returns_clear_error_not_panic() {
    // B-5⑤：无布局查询返回明确错误，不 panic。
    let document = qa_semantic();
    let result = document.geometry();
    assert!(result.is_err());
    assert_eq!(result.unwrap_err(), DocumentError::NoLayout);
    let text = qa_semantic().geometry().unwrap_err().to_string();
    assert!(text.contains("布局"), "错误文案须说清没有布局：{text}");
}

#[test]
fn qa_b5_geometry_with_layout_can_hit_and_query_rect() {
    let mut document = qa_semantic();
    let _ = document.ensure_layout(&BitmapFont);
    let geometry = document.geometry().expect("布局已存在");
    assert!(geometry.hit(20.0, 20.0).is_some());
    assert!(geometry.rect_of(0).is_some());
}

#[test]
fn qa_b5_forwarded_paint_matches_page_paint_byte_for_byte() {
    // 转发绘制路径：与 Page 直接绘制的 PNG 逐字节一致。
    let mut document = qa_semantic();
    let _ = document.elevate(RenderLevel::L2, &BitmapFont);
    let frame = document.frame().expect("帧存在");
    let page = Page::load(QA_HTML.as_bytes(), qa_viewport(), &BitmapFont);
    let mut canvas = zl_engine::Canvas::new(400, 300);
    page.paint(&mut canvas, (0.0, 0.0), &BitmapFont, zl_engine::Color::WHITE);
    assert_eq!(frame.to_png(), canvas.to_png());
}
