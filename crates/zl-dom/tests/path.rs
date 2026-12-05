//! DOM 路径往返与跨 revision 兜底定位（T01）。

#![forbid(unsafe_code)]

use zl_dom::{node_path, path_string, resolve_path, Dom, Element, NodeId, NodeKind};

fn element(dom: &mut Dom, tag: &str) -> NodeId {
    dom.alloc(NodeKind::Element(Element { tag: tag.to_string(), attrs: Vec::new() }))
}

#[test]
fn 标题路径往返一致且可读写() {
    let mut dom = Dom::new();
    let html = element(&mut dom, "html");
    let head = element(&mut dom, "head");
    let body = element(&mut dom, "body");
    let title = element(&mut dom, "title");
    let paragraph = element(&mut dom, "p");
    dom.append(dom.document(), html);
    dom.append(html, head);
    dom.append(html, body);
    dom.append(head, title);
    dom.append(body, paragraph);

    let path = node_path(&dom, title);
    assert_eq!(path.iter().map(|step| step.tag.as_str()).collect::<Vec<_>>(), vec!["html", "head", "title"]);
    assert!(path.iter().all(|step| step.index == 0));
    assert_eq!(resolve_path(&dom, &path), Some(title));
    assert_eq!(path_string(&dom, title), "html>head>title[0]");
    assert_eq!(path_string(&dom, paragraph), "html>body>p[0]");
}

#[test]
fn 同名兄弟按出现顺序编号() {
    let mut dom = Dom::new();
    let html = element(&mut dom, "html");
    let body = element(&mut dom, "body");
    let first = element(&mut dom, "p");
    let span = element(&mut dom, "span");
    let second = element(&mut dom, "p");
    dom.append(dom.document(), html);
    dom.append(html, body);
    dom.append(body, first);
    dom.append(body, span);
    dom.append(body, second);

    let second_path = node_path(&dom, second);
    let second_index = second_path.last().expect("应当有路径步骤").index;
    assert_eq!(second_index, 1, "span 不参与 p 的同名计数");
    assert_eq!(resolve_path(&dom, &second_path), Some(second));
    assert_eq!(path_string(&dom, second), "html>body>p[1]");
}

#[test]
fn 文本节点定位到最近元素祖先() {
    let mut dom = Dom::new();
    let html = element(&mut dom, "html");
    let head = element(&mut dom, "head");
    let title = element(&mut dom, "title");
    let text = dom.alloc(NodeKind::Text("航班列表".to_string()));
    dom.append(dom.document(), html);
    dom.append(html, head);
    dom.append(head, title);
    dom.append(title, text);

    assert_eq!(path_string(&dom, text), "html>head>title[0]");
    let resolved = resolve_path(&dom, &node_path(&dom, text)).expect("路径应当命中标题元素");
    assert_eq!(resolved, title);
}

#[test]
fn 摘链后重新挂载路径仍可定位() {
    let mut dom = Dom::new();
    let html = element(&mut dom, "html");
    let head = element(&mut dom, "head");
    let title = element(&mut dom, "title");
    dom.append(dom.document(), html);
    dom.append(html, head);
    dom.append(head, title);

    let path = node_path(&dom, title);
    dom.detach(html);
    assert_eq!(resolve_path(&dom, &path), None, "脱离文档时不应命中");
    dom.append(dom.document(), html);
    assert_eq!(resolve_path(&dom, &path), Some(title), "重新挂载后路径应当兜底命中");
}

#[test]
fn 空路径与越界节点安全返回() {
    let mut dom = Dom::new();
    let html = element(&mut dom, "html");
    dom.append(dom.document(), html);
    let out_of_range = NodeId(dom.len() as u32 + 100);
    assert!(node_path(&dom, out_of_range).is_empty());
    assert!(path_string(&dom, out_of_range).is_empty());
    assert_eq!(resolve_path(&dom, &[]), None);
}
