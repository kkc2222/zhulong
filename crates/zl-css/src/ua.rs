//! UA（用户代理）样式表：元素的默认样式。

use std::sync::OnceLock;

use crate::parser::{parse_stylesheet, Stylesheet};

const UA_STYLESHEET: &str = r#"
html, address, article, aside, blockquote, body, details, dd, dialog, div, dl, dt, fieldset,
figcaption, figure, footer, form, h1, h2, h3, h4, h5, h6, header, hgroup, hr, li, main, menu,
nav, ol, p, pre, section, summary, table, caption, thead, tbody, tfoot, tr, th, td, ul {
    display: block;
}
head, meta, title, link, style, script, base, template, param, source, track, option, optgroup, col, colgroup {
    display: none;
}
body { margin: 8px; }
p { margin: 1em 0; }
h1 { font-size: 2em; margin: 0.67em 0; }
h2 { font-size: 1.5em; margin: 0.83em 0; }
h3 { font-size: 1.17em; margin: 1em 0; }
h4 { font-size: 1em; margin: 1.33em 0; }
h5 { font-size: 0.83em; margin: 1.67em 0; }
h6 { font-size: 0.67em; margin: 2.33em 0; }
b, strong, h1, h2, h3, h4, h5, h6 { font-weight: bold; }
ul, ol { margin: 1em 0; padding-left: 40px; }
dl, blockquote, figure { margin: 1em 40px; }
hr { border: 1px inset; margin: 0.5em auto; height: 0; }
pre { margin: 1em 0; white-space: pre; }
center { text-align: center; }
/* 表头默认强调：加粗并居中；加粗沿用绘制侧的合成加粗，不加载额外字重字体。 */
th { font-weight: 700; text-align: center; }
button, input[type=button], input[type=submit] {
    display: inline-block; vertical-align: middle; padding: 2px 8px;
    border: 2px solid #b0b0b0; background: #e8e8e8;
}
"#;

/// UA 样式表（只解析一次）。
pub fn ua_stylesheet() -> &'static Stylesheet {
    static UA: OnceLock<Stylesheet> = OnceLock::new();
    UA.get_or_init(|| parse_stylesheet(UA_STYLESHEET))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cleanly() {
        let ua = ua_stylesheet();
        // 新增 th 强调规则后为 18 条（裁定 D-58）。
        assert_eq!(ua.rules.len(), 18, "UA 样式表应解析出 18 条规则");
        // 第一条含 th 的规则是 display:block 的批量规则，这里取最后一条（th 强调规则）。
        let th = ua.rules.iter().rev().find(|r| r.selectors.iter().any(|s| s.to_string() == "th")).expect("th 默认规则");
        assert!(th.declarations.iter().any(|d| d.to_string().contains("font-weight: 700")), "th 默认加粗");
        assert!(th.declarations.iter().any(|d| d.to_string().contains("text-align: center")), "th 默认居中");
        assert!(ua.rules.iter().any(|r| r.selectors.iter().any(|s| s.to_string() == "b") && r.declarations[0].to_string().contains("font-weight: bold")), "b/strong/h1-h6 默认加粗");
        assert!(ua.rules[0].selectors.iter().any(|s| s.to_string() == "html"));
        assert!(ua.rules[1].declarations[0].to_string().contains("display: none"));
    }
}
