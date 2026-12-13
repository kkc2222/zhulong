#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! HTML 解析：词法分析 + DOM 树构建。
//!
//! 树构建遵循 HTML5 解析算法的一个实用子集：
//! 空元素、隐式结束标签（`<li>`、`<p>`、`<td>` 等）、
//! 容错的结束标签匹配、raw text 元素。
//! 默认入口 [`parse`] **不会**自动补全 `<html>` `<head>` `<body>`；
//! Semantic 文档入口 [`parse_document`] 在片段树之上补最小结构，两者并列互不干扰。

pub mod document;
pub mod entities;
pub mod refresh;
pub mod scripts;
mod tokenizer;

pub use document::parse_document;
pub use refresh::{meta_refresh, MetaRefresh};
pub use scripts::{script_sources, ScriptKind, ScriptSource};
pub use tokenizer::{Token, Tokenizer, RAW_TEXT_ELEMENTS};

use std::borrow::Cow;
use zl_dom::{Dom, Element, NodeId, NodeKind};

/// 没有结束标签的空元素。
pub const VOID_ELEMENTS: &[&str] =
    &["area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source", "track", "wbr"];

/// 起始标签会隐式结束未闭合 `<p>` 的元素。
const P_CLOSERS: &[&str] = &[
    "address", "article", "aside", "blockquote", "details", "dd", "div", "dl", "dt", "fieldset", "figcaption", "figure",
    "footer", "form", "h1", "h2", "h3", "h4", "h5", "h6", "header", "hgroup", "hr", "li", "main", "menu", "nav", "ol",
    "p", "pre", "section", "table", "ul",
];

/// 隐式结束标签查找不会越过的容器边界。
const SCOPE_BOUNDARY: &[&str] = &["applet", "caption", "html", "table", "td", "th", "marquee", "object", "template", "button"];

/// 把 HTML 源码解析为 DOM 树。
pub fn parse(input: &[u8]) -> Dom {
    let mut tokenizer = Tokenizer::new(input);
    let mut builder = TreeBuilder::new();
    while let Some(token) = tokenizer.next_token() {
        if let Token::StartTag { ref name, .. } = token {
            if RAW_TEXT_ELEMENTS.contains(&name.as_str()) {
                tokenizer.enter_raw_text(name);
            }
        }
        builder.process(token);
    }
    builder.finish()
}

#[derive(Debug)]
struct TreeBuilder {
    dom: Dom,
    /// 打开元素的栈；栈底永远是文档根，所以至少有一个元素。
    stack: Vec<NodeId>,
    pending_text: String,
    skip_leading_newline: bool,
}

impl TreeBuilder {
    fn new() -> Self {
        let dom = Dom::new();
        let document = dom.document();
        TreeBuilder { dom, stack: vec![document], pending_text: String::new(), skip_leading_newline: false }
    }
    fn current(&self) -> NodeId {
        *self.stack.last().unwrap()
    }

    fn flush_text(&mut self) {
        if self.pending_text.is_empty() {
            return;
        }
        let text = std::mem::take(&mut self.pending_text);
        let node = self.dom.alloc(NodeKind::Text(text));
        self.dom.append(self.current(), node);
    }

    /// 在作用域内查找未闭合的目标元素；找到则弹出直到它（含）为止。
    fn close_in_scope(&mut self, targets: &[&str], boundaries: &[&str]) {
        for i in (1..self.stack.len()).rev() {
            let tag = self.dom.tag(self.stack[i]).unwrap_or("");
            if targets.contains(&tag) {
                self.stack.truncate(i);
                return;
            }
            if SCOPE_BOUNDARY.contains(&tag) || boundaries.contains(&tag) {
                return;
            }
        }
    }

    fn close_open_p(&mut self) {
        self.close_in_scope(&["p"], &[]);
    }

    fn process(&mut self, token: Token) {
        let skip_newline = std::mem::take(&mut self.skip_leading_newline);
        match token {
            Token::Text(mut text) => {
                if skip_newline {
                    if let Some(rest) = text.strip_prefix('\n') {
                        text = rest.to_string();
                    }
                }
                self.pending_text.push_str(&text);
            }
            Token::Comment(_) => {}
            Token::StartTag { name, attrs, .. } => {
                self.flush_text();
                match name.as_str() {
                    "li" => {
                        self.close_open_p();
                        self.close_in_scope(&["li"], &["ul", "ol"]);
                    }
                    "dd" | "dt" => {
                        self.close_open_p();
                        self.close_in_scope(&["dd", "dt"], &["dl"]);
                    }
                    "td" | "th" => self.close_in_scope(&["td", "th"], &["tr", "table", "tbody", "thead", "tfoot"]),
                    "tr" => self.close_in_scope(&["tr"], &["table"]),
                    "tbody" | "thead" | "tfoot" => {
                        self.close_in_scope(&["td", "th", "tr"], &["table"]);
                        self.close_in_scope(&["tbody", "thead", "tfoot"], &["table"]);
                    }
                    "option" => self.close_in_scope(&["option"], &["select", "datalist"]),
                    "optgroup" => self.close_in_scope(&["option", "optgroup"], &["select"]),
                    other if P_CLOSERS.contains(&other) => self.close_open_p(),
                    _ => {}
                }
                let attrs = attrs.into_iter().filter(|(k, _)| !k.is_empty()).collect();
                let node = self.dom.alloc(NodeKind::Element(Element { tag: name, attrs }));
                self.dom.append(self.current(), node);
                // HTML 元素上自闭合标记被忽略；只有空元素不入栈
                if !VOID_ELEMENTS.contains(&self.dom.tag(node).unwrap_or("")) {
                    self.stack.push(node);
                }
                if matches!(self.dom.tag(node), Some("pre" | "textarea" | "listing")) {
                    self.skip_leading_newline = true;
                }
            }
            Token::EndTag { name } => {
                self.flush_text();
                if VOID_ELEMENTS.contains(&name.as_str()) {
                    return;
                }
                if let Some(i) = self.stack.iter().rposition(|&n| self.dom.tag(n) == Some(name.as_str())) {
                    self.stack.truncate(i);
                }
            }
        }
    }

    fn finish(mut self) -> Dom {
        self.flush_text();
        // 去掉纯空白文本节点不是解析器的职责（是否可见取决于 CSS），原样保留
        self.dom
    }
}

/// 便捷函数：返回元素的第一个子文本节点内容。
pub fn element_text<'a>(dom: &'a Dom, node: NodeId) -> Option<Cow<'a, str>> {
    let mut out: Option<Cow<'a, str>> = None;
    for &child in dom.children(node) {
        if let Some(t) = dom.text(child) {
            match &mut out {
                Some(Cow::Owned(s)) => s.push_str(t),
                Some(Cow::Borrowed(s)) => {
                    let mut s = s.to_string();
                    s.push_str(t);
                    out = Some(Cow::Owned(s));
                }
                None => out = Some(Cow::Borrowed(t)),
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn structure(dom: &Dom, node: NodeId) -> String {
        // 形如 div(ul(li,li)) 的紧凑结构描述，用于断言
        let s = match (dom.tag(node), dom.text(node)) {
            (Some(t), _) => t.to_string(),
            (None, Some(_)) => "text".to_string(),
            (None, None) => "#doc".to_string(),
        };
        let kids: Vec<String> = dom.children(node).iter().map(|&c| structure(dom, c)).collect();
        if kids.is_empty() {
            s
        } else {
            format!("{}({})", s, kids.join(","))
        }
    }

    fn first_element(dom: &Dom) -> NodeId {
        dom.children(dom.document())[0]
    }

    #[test]
    fn nested_elements_and_text() {
        let dom = parse(b"<div id=\"a\" class=\"x y\"><p>Hello <b>world</b>!</p><p>Two</p></div>");
        assert_eq!(structure(&dom, first_element(&dom)), "div(p(text,b(text),text),p(text))");
        let div = first_element(&dom);
        let el = dom.element(div).unwrap();
        assert_eq!(el.id(), Some("a"));
        assert!(el.has_class("y") && !el.has_class("z"));
    }

    #[test]
    fn unclosed_tags_close_by_parent() {
        let dom = parse(b"<div><b>bold<i>both</div>after");
        // </div> 同时闭合了 b 与 i，之后的文本回到文档
        assert_eq!(structure(&dom, dom.document()), "#doc(div(b(text,i(text))),text)");
    }

    #[test]
    fn implied_end_tags() {
        let dom = parse(b"<ul><li>one<li>two</ul><p>a<p>b<div>c</div>");
        assert_eq!(structure(&dom, dom.document()), "#doc(ul(li(text),li(text)),p(text),p(text),div(text))");
    }

    #[test]
    fn void_and_self_closing() {
        let dom = parse(b"<p>a<br>b<img src=\"x.png\"/><hr><span>c</span>");
        // <hr> 是块级元素，会隐式结束未闭合的 <p>
        assert_eq!(structure(&dom, dom.document()), "#doc(p(text,br,text,img),hr,span(text))");
    }

    #[test]
    fn style_content_is_text() {
        let dom = parse(b"<html><head><style>p { color: red }</style></head><body><p>x</p></body></html>");
        let html = first_element(&dom);
        let head = dom.children(html)[0];
        let style = dom.children(head)[0];
        assert_eq!(element_text(&dom, style).as_deref(), Some("p { color: red }"));
        assert_eq!(structure(&dom, html), "html(head(style(text)),body(p(text)))");
    }

    #[test]
    fn comments_doctype_and_stray_close() {
        let dom = parse(b"<!DOCTYPE html><!-- hi --><div></span></div>");
        assert_eq!(structure(&dom, dom.document()), "#doc(div)");
    }
}
