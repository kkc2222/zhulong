//! `<meta http-equiv="refresh">` 只读收集。
//!
//! 存在的理由很实在：不少站点把「换域名 / 补 www / http 与 https 互转」写成
//! 一页只有 meta 刷新的**桩页**（百度对非浏览器 UA 就是这么回的：
//! `<noscript><meta http-equiv="refresh" content="0;url=http://www.baidu.com/"></noscript>`）。
//! 不认这种桩页，用户看到的就是一片空白，还以为「网页打不开」。
//!
//! 本模块只读 DOM、不执行、不跳转；要不要跳由调用方按自己的重定向上限决定。

use zl_dom::{Dom, NodeId};

/// 一条 `<meta http-equiv="refresh">` 的只读快照。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetaRefresh {
    /// 回链到 DOM 的节点编号。
    pub node: NodeId,
    /// 延迟秒数（`content` 里 `;` 之前的部分，缺省按 0 计）。
    pub delay_secs: u32,
    /// 目标地址原文；只有延迟没有地址时为 `None`。
    pub url: Option<String>,
}

/// 按文档先序取第一条 `<meta http-equiv="refresh">`。
///
/// `http-equiv` 与值都按大小写不敏感比较（真实站点里 `HTTP-EQUIV`、
/// `Refresh` 都出现过）。
pub fn meta_refresh(dom: &Dom) -> Option<MetaRefresh> {
    for node in dom.descendants(dom.document()) {
        let Some(element) = dom.element(node) else { continue };
        if element.tag != "meta" {
            continue;
        }
        let is_refresh = element
            .attr("http-equiv")
            .is_some_and(|value| value.trim().eq_ignore_ascii_case("refresh"));
        if !is_refresh {
            continue;
        }
        let content = element.attr("content").unwrap_or_default();
        let (delay_secs, url) = parse_refresh_content(content);
        return Some(MetaRefresh { node, delay_secs, url });
    }
    None
}

/// 解析 `content`：`"0;url=http://a/"`、`"5"`、`"3 ; URL = 'x.html'"` 都认。
///
/// 延迟只取整数秒（真实桩页几乎都是 0）；取不到数字时按 0 计。
fn parse_refresh_content(content: &str) -> (u32, Option<String>) {
    let text = content.trim();
    // ① 延迟：开头的数字（允许小数，向下取整）。
    let digits_end = text
        .find(|ch: char| !(ch.is_ascii_digit() || ch == '.'))
        .unwrap_or(text.len());
    let (number, rest) = text.split_at(digits_end);
    let delay_secs = number.split('.').next().unwrap_or("").parse::<u32>().unwrap_or(0);
    // ② 地址：`;` 之后的 `url=` 部分（没有 `;` 就当没有地址）。
    let rest = rest.trim_start();
    let Some(rest) = rest.strip_prefix(';') else {
        return (delay_secs, None);
    };
    let rest = rest.trim_start();
    let target = match rest.split_once('=') {
        // `url = x`、`URL=x` 都认：等号左边去空白后大小写不敏感地等于 `url`。
        Some((key, value)) if key.trim().eq_ignore_ascii_case("url") => value.trim(),
        _ => rest,
    };
    let target = target.trim();
    let target = target
        .strip_prefix('"')
        .and_then(|inner| inner.strip_suffix('"'))
        .or_else(|| target.strip_prefix('\'').and_then(|inner| inner.strip_suffix('\'')))
        .unwrap_or(target)
        .trim();
    match target.is_empty() {
        true => (delay_secs, None),
        false => (delay_secs, Some(target.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse;

    #[test]
    fn 百度桩页那种写法能认出来() {
        let dom = parse(
            b"<html><head><script>location.replace(location.href.replace(\"https://\",\"http://\"));</script>\
              </head><body><noscript><meta http-equiv=\"refresh\" content=\"0;url=http://www.baidu.com/\">\
              </noscript></body></html>",
        );
        let refresh = meta_refresh(&dom).expect("应当认出 meta 刷新");
        assert_eq!(refresh.delay_secs, 0);
        assert_eq!(refresh.url.as_deref(), Some("http://www.baidu.com/"));
    }

    #[test]
    fn 大小写与引号与空格都不影响() {
        let dom = parse(b"<meta HTTP-EQUIV=\" Refresh \" content=\" 3 ; URL = 'a.html' \">");
        let refresh = meta_refresh(&dom).expect("应当认出");
        assert_eq!(refresh.delay_secs, 3);
        assert_eq!(refresh.url.as_deref(), Some("a.html"));
    }

    #[test]
    fn 只有延迟没有地址时地址为空() {
        let dom = parse(b"<meta http-equiv=\"refresh\" content=\"5\">");
        let refresh = meta_refresh(&dom).expect("应当认出");
        assert_eq!(refresh.delay_secs, 5);
        assert!(refresh.url.is_none());
    }

    #[test]
    fn 非刷新的meta不误认() {
        let dom = parse(b"<meta http-equiv=\"content-type\" content=\"0;url=x\"><meta name=\"refresh\" content=\"0;url=y\">");
        assert!(meta_refresh(&dom).is_none(), "只认 http-equiv=refresh");
    }
}
