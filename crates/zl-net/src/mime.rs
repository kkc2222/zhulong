#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! MIME 类型与参数解析（`Content-Type`）。
//!
//! v1 支持的形态是 `type/subtype; name=value; name="quoted value"`：
//! 参数名大小写不敏感，参数值可以用双引号包起来（引号里可以出现 `;`），
//! 引号内的 `\"` 与 `\\` 会被反转义。

use std::fmt;

/// 一个 MIME 类型及其参数。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MimeType {
    /// 类型与子类型，小写，形如 `text/html`。
    pub mime: String,
    /// 参数表，参数名小写，顺序与出现顺序一致。
    pub params: Vec<(String, String)>,
}

impl MimeType {
    /// 解析 `Content-Type` 的值。
    ///
    /// 解析不出来（没有 `/`、有空的类型或子类型）时返回 `None`。
    pub fn parse(input: &str) -> Option<MimeType> {
        let mut segments = split_parameters(input);
        let essence = segments.next()?.trim();
        let (kind, subtype) = essence.split_once('/')?;
        let kind = kind.trim().to_ascii_lowercase();
        let subtype = subtype.trim().to_ascii_lowercase();
        if kind.is_empty() || subtype.is_empty() {
            return None;
        }
        let mut params = Vec::new();
        for segment in segments {
            let segment = segment.trim();
            if segment.is_empty() {
                continue;
            }
            let Some((name, value)) = segment.split_once('=') else {
                // 没有 `=` 的参数直接忽略（不是一个合法的 name=value）。
                continue;
            };
            let name = name.trim().to_ascii_lowercase();
            if name.is_empty() {
                continue;
            }
            let value = unquote(value.trim());
            params.push((name, value));
        }
        Some(MimeType { mime: format!("{kind}/{subtype}"), params })
    }

    /// 取一个参数的值；参数名大小写不敏感。
    pub fn param(&self, name: &str) -> Option<&str> {
        let name = name.to_ascii_lowercase();
        self.params.iter().find(|(key, _)| *key == name).map(|(_, value)| value.as_str())
    }

    /// 类型与子类型（不含参数）。
    pub fn essence(&self) -> &str {
        &self.mime
    }

    /// 是不是 `text/html`。
    pub fn is_html(&self) -> bool {
        self.mime == "text/html"
    }
}

impl fmt::Display for MimeType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.mime)?;
        for (name, value) in &self.params {
            write!(f, "; {name}={value}")?;
        }
        Ok(())
    }
}

/// 按 `;` 切分，但引号里的 `;` 不算分隔符。
fn split_parameters(input: &str) -> impl Iterator<Item = &str> {
    let mut parts = Vec::new();
    let bytes = input.as_bytes();
    let mut start = 0usize;
    let mut index = 0usize;
    let mut in_quotes = false;
    while index < bytes.len() {
        match bytes[index] {
            b'"' => in_quotes = !in_quotes,
            b';' if !in_quotes => {
                parts.push(&input[start..index]);
                start = index + 1;
            }
            _ => {}
        }
        index += 1;
    }
    parts.push(&input[start..]);
    parts.into_iter()
}

/// 去掉参数值外面的引号，并反转义。
fn unquote(value: &str) -> String {
    let bytes = value.as_bytes();
    if bytes.len() >= 2 && bytes[0] == b'"' && bytes[bytes.len() - 1] == b'"' {
        let inner = &value[1..value.len() - 1];
        let mut out = String::with_capacity(inner.len());
        let mut escaped = false;
        for ch in inner.chars() {
            if escaped {
                out.push(ch);
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else {
                out.push(ch);
            }
        }
        out
    } else {
        value.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_simple_type() {
        let parsed = MimeType::parse("text/html").expect("应当能解析");
        assert_eq!(parsed.mime, "text/html");
        assert!(parsed.params.is_empty());
        assert!(parsed.is_html());
    }

    #[test]
    fn lowercases_type() {
        let parsed = MimeType::parse("TEXT/HTML; Charset=UTF-8").expect("应当能解析");
        assert_eq!(parsed.mime, "text/html");
        assert_eq!(parsed.param("charset"), Some("UTF-8"));
        assert_eq!(parsed.param("CHARSET"), Some("UTF-8"));
    }

    #[test]
    fn parses_quoted_parameter() {
        let parsed = MimeType::parse("text/plain; name=\"a; b\"").expect("应当能解析");
        assert_eq!(parsed.param("name"), Some("a; b"));
    }

    #[test]
    fn unescapes_quoted_parameter() {
        let parsed = MimeType::parse("text/plain; name=\"a\\\"b\"").expect("应当能解析");
        assert_eq!(parsed.param("name"), Some("a\"b"));
    }

    #[test]
    fn parses_multiple_parameters() {
        let parsed = MimeType::parse("multipart/form-data; boundary=xyz; charset=utf-8")
            .expect("应当能解析");
        assert_eq!(parsed.mime, "multipart/form-data");
        assert_eq!(parsed.param("boundary"), Some("xyz"));
        assert_eq!(parsed.param("charset"), Some("utf-8"));
    }

    #[test]
    fn rejects_invalid_type() {
        assert!(MimeType::parse("text").is_none());
        assert!(MimeType::parse("text/").is_none());
        assert!(MimeType::parse("/html").is_none());
        assert!(MimeType::parse("").is_none());
    }

    #[test]
    fn ignores_parameter_without_value() {
        let parsed = MimeType::parse("text/html; broken").expect("应当能解析");
        assert!(parsed.params.is_empty());
    }

    #[test]
    fn display_keeps_parameters() {
        let parsed = MimeType::parse("text/html; charset=utf-8").expect("应当能解析");
        assert_eq!(parsed.to_string(), "text/html; charset=utf-8");
    }
}
