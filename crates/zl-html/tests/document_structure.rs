//! 完整文档结构补全（D-21）验收：计入 G01。

#![forbid(unsafe_code)]

use zl_dom::{path_string, Dom, NodeId};
use zl_html::{element_text, parse, parse_document};

fn structure(dom: &Dom, node: NodeId) -> String {
    let label = match (dom.tag(node), dom.text(node)) {
        (Some(tag), _) => tag.to_string(),
        (None, Some(_)) => "text".to_string(),
        (None, None) => "#doc".to_string(),
    };
    let children: Vec<String> = dom.children(node).iter().map(|&child| structure(dom, child)).collect();
    if children.is_empty() {
        label
    } else {
        format!("{}({})", label, children.join(","))
    }
}

fn find_all(dom: &Dom, tag: &str) -> Vec<NodeId> {
    dom.descendants(dom.document()).filter(|&node| dom.tag(node) == Some(tag)).collect()
}

#[test]
fn 单独标题稳定落在文档头() {
    let dom = parse_document("<title>航班列表</title>".as_bytes());
    assert_eq!(structure(&dom, dom.document()), "#doc(html(head(title(text)),body))");
    let title = find_all(&dom, "title").into_iter().next().expect("应当有标题");
    assert_eq!(path_string(&dom, title), "html>head>title[0]");
    assert_eq!(element_text(&dom, title).as_deref(), Some("航班列表"));
}

#[test]
fn 连续两次解析得到同构文档() {
    let first = parse_document("<title>航班列表</title>".as_bytes());
    let second = parse_document("<title>航班列表</title>".as_bytes());
    assert_eq!(format!("{first:?}"), format!("{second:?}"));
}

#[test]
fn 完整文档不产生重复结构节点() {
    let html = b"<html><head><title>x</title></head><body><p>y</p></body></html>";
    let dom = parse_document(html);
    assert_eq!(structure(&dom, dom.document()), "#doc(html(head(title(text)),body(p(text))))");
    for tag in ["html", "head", "body"] {
        assert_eq!(find_all(&dom, tag).len(), 1, "{tag} 应当只有一个");
    }
}

#[test]
fn 文档头专属元素按原顺序迁入头部() {
    let html = b"<html><body><meta charset=\"utf-8\"><link rel=\"stylesheet\" href=\"a.css\"><style>p{color:red}</style><base href=\"/\"><p>x</p></body></html>";
    let dom = parse_document(html);
    assert_eq!(structure(&dom, dom.document()), "#doc(html(head(meta,link,style(text),base),body(p(text))))");
    assert_eq!(find_all(&dom, "head").len(), 1);
    assert_eq!(find_all(&dom, "body").len(), 1);
}

#[test]
fn 没有标题时不制造空标题() {
    let dom = parse_document("<p>你好</p>".as_bytes());
    assert!(find_all(&dom, "title").is_empty());
    assert_eq!(structure(&dom, dom.document()), "#doc(html(head,body(p(text))))");
}

#[test]
fn 既有片段解析行为保持不变() {
    let fragment = parse("<title>x</title>".as_bytes());
    assert_eq!(structure(&fragment, fragment.document()), "#doc(title(text))");
    assert!(find_all(&fragment, "html").is_empty());
}
