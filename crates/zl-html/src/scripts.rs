//! `<script>` 只读收集（M6-20-a / D-48）。
//!
//! 本模块只遍历已解析的 DOM，不修改 DOM、不执行脚本；`parse` / `parse_document`
//! 的签名与输出保持逐节点不变。执行顺序由调用方按这里返回的文档顺序决定。

use zl_dom::{Dom, NodeId};

use crate::element_text;

/// 脚本来源类别。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScriptKind {
    /// 没有 `src` 的内联脚本。
    Inline,
    /// 带 `src` 的外部脚本（本轮只识别，不执行）。
    External,
}

/// 一段 `<script>` 的只读快照。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptSource {
    /// 回链到 DOM 的节点编号。
    pub node: NodeId,
    /// 来源类别。
    pub kind: ScriptKind,
    /// 内联源码；外部脚本为空串。
    pub code: String,
    /// 外部地址原值；内联脚本为 `None`。
    pub src: Option<String>,
    /// `type` 属性原值；`None` 表示默认 JavaScript。
    pub script_type: Option<String>,
    /// 是否带 `defer`（本轮与内联同义）。
    pub defer: bool,
    /// 是否带 `async`（本轮明确忽略并留中文事件）。
    pub is_async: bool,
}

impl ScriptSource {
    /// 这段脚本是否属于本轮可执行的 JavaScript 类型。
    ///
    /// 空值视为默认 JS；显式白名单为 `application/javascript`、`text/javascript`
    /// 与 `module`，其余 MIME 一律按非 JS 跳过并留中文事件。
    pub fn is_javascript_type(&self) -> bool {
        match self.script_type.as_deref() {
            None => true,
            Some(value) => {
                let normalized = value.trim().to_ascii_lowercase();
                matches!(
                    normalized.as_str(),
                    "" | "application/javascript" | "text/javascript" | "module"
                )
            }
        }
    }
}

/// 按文档先序收集 `<script>`；不修改 DOM，也不执行任何脚本。
pub fn script_sources(dom: &Dom) -> Vec<ScriptSource> {
    let mut sources = Vec::new();
    for node in dom.descendants(dom.document()) {
        let Some(element) = dom.element(node) else { continue };
        if element.tag != "script" {
            continue;
        }
        let src = element.attr("src").map(str::to_string);
        let kind = if src.is_some() { ScriptKind::External } else { ScriptKind::Inline };
        let code = if kind == ScriptKind::Inline {
            element_text(dom, node).map_or_else(String::new, |text| text.into_owned())
        } else {
            String::new()
        };
        sources.push(ScriptSource {
            node,
            kind,
            code,
            src,
            script_type: element.attr("type").map(str::to_string),
            defer: element.attr("defer").is_some(),
            is_async: element.attr("async").is_some(),
        });
    }
    sources
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{parse, parse_document};

    #[test]
    fn 按文档顺序收集多段脚本与属性() {
        let dom = parse(
            b"<html><head><SCRIPT type=\"text/javascript\" defer>one();</SCRIPT></head>\
              <body><script async>two();</script><script>t hree();</script></body></html>",
        );
        let scripts = script_sources(&dom);
        assert_eq!(scripts.len(), 3, "大小写标签同样收集");
        assert_eq!(scripts[0].code, "one();");
        assert_eq!(scripts[0].script_type.as_deref(), Some("text/javascript"));
        assert!(scripts[0].defer && !scripts[0].is_async);
        assert_eq!(scripts[1].code, "two();");
        assert!(scripts[1].is_async && !scripts[1].defer);
        assert_eq!(scripts[2].code, "t hree();");
        assert_eq!(scripts[2].kind, ScriptKind::Inline);
        assert_eq!(dom.tag(scripts[0].node), Some("script"));
        assert!(scripts[0].node < scripts[1].node && scripts[1].node < scripts[2].node);
    }

    #[test]
    fn 注释中的脚本文字不被误收() {
        let dom = parse(b"<!-- <script>notReal();</script> --><div>x</div>");
        assert!(script_sources(&dom).is_empty(), "注释不产生脚本节点");
    }

    #[test]
    fn 空脚本与外部脚本保留条目但区分来源() {
        let dom = parse(b"<script></script><script src=\"a.js\"></script>");
        let scripts = script_sources(&dom);
        assert_eq!(scripts.len(), 2);
        assert_eq!(scripts[0].kind, ScriptKind::Inline);
        assert_eq!(scripts[0].code, "");
        assert_eq!(scripts[1].kind, ScriptKind::External);
        assert_eq!(scripts[1].src.as_deref(), Some("a.js"));
    }

    #[test]
    fn 非_js_类型按白名单判定() {
        let dom = parse(b"<script type=\"application/json\">{}</script><script type=\"module\">m()</script>");
        let scripts = script_sources(&dom);
        assert!(!scripts[0].is_javascript_type());
        assert!(scripts[1].is_javascript_type());
    }

    #[test]
    fn 收集前后解析结果逐节点相等() {
        let html = b"<html><head><style>p{color:red}</style></head><body><p id=\"a\">x</p><script>var a=1;</script></body></html>";
        let before = parse(html);
        let before_json = before.to_json();
        let scripts = script_sources(&before);
        assert_eq!(scripts.len(), 1);
        assert_eq!(scripts[0].code, "var a=1;");
        assert_eq!(before.to_json(), before_json, "只读收集不得改动 DOM");

        let fragment = parse_document(html);
        let fragment_json = fragment.to_json();
        assert_eq!(script_sources(&fragment).len(), 1);
        assert_eq!(fragment.to_json(), fragment_json);
    }
}
