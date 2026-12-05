//! QA 独立对抗向量：D-21 两个并列文档入口的负向对照与幂等性。
//!
//! 这里专门验证「补全入口生效」的同时「既有默认入口一字未变」——
//! 若默认解析被悄悄改成完整文档，本文件会第一时间失败。

#![forbid(unsafe_code)]

use zl_dom::path_string;
use zl_json::to_string as json_string;
use zl_task::DocId;

const QA_FRAGMENT: &str = "<title>QA 独立标题</title><p>片段正文</p>";
const QA_FULL: &str = "<html><head><title>QA 完整标题</title><meta charset='utf-8'></head><body><p>完整正文</p></body></html>";
const VIEWPORT: zl_engine::Viewport = zl_engine::Viewport { width: 1280.0, height: 800.0 };

fn title_path(dom: &zl_dom::Dom) -> Option<String> {
    dom.descendants(dom.document())
        .find(|&node| dom.tag(node) == Some("title"))
        .map(|node| path_string(dom, node))
}

#[test]
fn 默认样式文档入口仍按片段解析而补全入口稳定成树() {
    let plain = zl_engine::StyledDocument::load(QA_FRAGMENT.as_bytes(), VIEWPORT);
    let completed = zl_engine::StyledDocument::load_document(QA_FRAGMENT.as_bytes(), VIEWPORT);
    assert_eq!(title_path(plain.dom()).as_deref(), Some("title[0]"));
    assert_eq!(title_path(completed.dom()).as_deref(), Some("html>head>title[0]"));
    assert_ne!(
        json_string(&plain.dom().to_json()),
        json_string(&completed.dom().to_json()),
        "两个入口必须保持不同的既有行为"
    );
    assert_eq!(
        json_string(&completed.dom().to_json()),
        json_string(&zl_engine::StyledDocument::load_document(QA_FRAGMENT.as_bytes(), VIEWPORT).dom().to_json()),
        "同一输入连续两次补全必须逐字节一致"
    );
}

#[test]
fn 任务文档默认入口不变且既有完整文档不产生重复节点() {
    let plain = zl_task::Document::new(DocId(1), "https://qa.example.test/a".to_string(), QA_FRAGMENT.as_bytes(), VIEWPORT);
    let completed = zl_task::Document::from_html_document(
        DocId(2), "https://qa.example.test/a".to_string(), QA_FRAGMENT.as_bytes(), VIEWPORT,
    );
    assert_eq!(title_path(plain.styled().dom()).as_deref(), Some("title[0]"));
    assert_eq!(title_path(completed.styled().dom()).as_deref(), Some("html>head>title[0]"));

    let full = zl_task::Document::from_html_document(
        DocId(3), "https://qa.example.test/b".to_string(), QA_FULL.as_bytes(), VIEWPORT,
    );
    for tag in ["html", "head", "body", "title", "meta", "p"] {
        assert_eq!(
            full.styled().dom().descendants(full.styled().dom().document())
                .filter(|&node| full.styled().dom().tag(node) == Some(tag)).count(),
            1,
            "既有完整文档不得因为补全产生重复 {tag}"
        );
    }
    assert_eq!(title_path(full.styled().dom()).as_deref(), Some("html>head>title[0]"));
}

#[test]
fn 没有标题时不凭空造标题节点() {
    let styled = zl_engine::StyledDocument::load_document("<main><p>只有正文没有标题的页面</p></main>".as_bytes(), VIEWPORT);
    let dom = styled.dom();
    assert_eq!(title_path(dom), None);
    for tag in ["html", "head", "body"] {
        assert_eq!(
            dom.descendants(dom.document()).filter(|&node| dom.tag(node) == Some(tag)).count(),
            1,
            "无标题页面仍要恰好有一组 {tag}"
        );
    }
}
