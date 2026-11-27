#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! HTTP 头部的结构与解析。
//!
//! 口径：
//!
//! - **名字大小写不敏感**：`Content-Type` 与 `content-type` 是同一个头。
//! - **同名可重复**：允许出现多次（例如 `Set-Cookie`），查询用 [`Headers::get_all`]。
//! - **值折叠**：连续的空格与制表符折成一个空格，并去掉首尾空白。
//! - **obs-fold**（老式折行）：以空格或制表符开头的行是上一行的延续。

/// HTTP 头部集合。
///
/// 保持插入顺序；同名头可以有多条。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Headers {
    /// 头部条目，顺序与出现顺序一致。
    entries: Vec<(String, String)>,
}

impl Headers {
    /// 空的头部集合。
    pub fn new() -> Headers {
        Headers { entries: Vec::new() }
    }

    /// 取第一个同名头的值；名字大小写不敏感。
    pub fn get(&self, name: &str) -> Option<&str> {
        self.entries
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    /// 取全部同名头的值；名字大小写不敏感。
    pub fn get_all(&self, name: &str) -> Vec<&str> {
        self.entries
            .iter()
            .filter(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
            .collect()
    }

    /// 有没有这个头。
    pub fn contains(&self, name: &str) -> bool {
        self.entries.iter().any(|(key, _)| key.eq_ignore_ascii_case(name))
    }

    /// 设置一个头：把已有的同名头全部替换掉。
    pub fn set(&mut self, name: &str, value: &str) {
        self.remove(name);
        self.append(name, value);
    }

    /// 追加一个头；同名头可以有多个。
    pub fn append(&mut self, name: &str, value: &str) {
        self.entries.push((name.to_string(), value.to_string()));
    }

    /// 删掉所有同名头。
    pub fn remove(&mut self, name: &str) {
        self.entries.retain(|(key, _)| !key.eq_ignore_ascii_case(name));
    }

    /// 依次遍历所有头部。
    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> + '_ {
        self.entries.iter().map(|(key, value)| (key.as_str(), value.as_str()))
    }

    /// 头部条数。
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// 一个头部都没有。
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// 解析一段头部文本。
///
/// 每行是 `名字: 值`；以空白开头的行按 obs-fold 接到上一行后面。
/// 解析不出来的行（没有冒号）直接忽略。
pub fn parse_headers(input: &str) -> Headers {
    let mut headers = Headers::new();
    for line in input.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        if line.is_empty() {
            continue;
        }
        if line.starts_with(' ') || line.starts_with('\t') {
            // obs-fold：接在上一个头的后面。
            if let Some((_, value)) = headers.entries.last_mut() {
                let continuation = fold_value(line);
                if !continuation.is_empty() {
                    if !value.is_empty() {
                        value.push(' ');
                    }
                    value.push_str(&continuation);
                }
            }
            continue;
        }
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let name = name.trim();
        if name.is_empty() {
            continue;
        }
        headers.append(name, &fold_value(value));
    }
    headers
}

/// 折叠头部值：连续空白折成一个空格，去掉首尾空白。
fn fold_value(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut pending_space = false;
    for ch in value.chars() {
        if ch == ' ' || ch == '\t' {
            pending_space = !out.is_empty();
            continue;
        }
        if pending_space {
            out.push(' ');
            pending_space = false;
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_simple_headers() {
        let headers = parse_headers("Host: example.com\r\nAccept: text/html\r\n");
        assert_eq!(headers.get("Host"), Some("example.com"));
        assert_eq!(headers.get("Accept"), Some("text/html"));
        assert_eq!(headers.len(), 2);
    }

    #[test]
    fn lookup_is_case_insensitive() {
        let headers = parse_headers("Content-Type: text/html");
        assert_eq!(headers.get("content-type"), Some("text/html"));
        assert_eq!(headers.get("CONTENT-TYPE"), Some("text/html"));
        assert!(headers.contains("Content-type"));
    }

    #[test]
    fn merges_same_name_headers() {
        let headers = parse_headers("Set-Cookie: a=1\r\nSet-Cookie: b=2\r\n");
        assert_eq!(headers.get_all("set-cookie"), vec!["a=1", "b=2"]);
        assert_eq!(headers.get("Set-Cookie"), Some("a=1"));
    }

    #[test]
    fn folds_whitespace_in_values() {
        let headers = parse_headers("X-Test:   a    b   c  ");
        assert_eq!(headers.get("X-Test"), Some("a b c"));
    }

    #[test]
    fn handles_obs_fold() {
        let headers = parse_headers("X-Long: first\r\n  second\r\nX-Other: v\r\n");
        assert_eq!(headers.get("X-Long"), Some("first second"));
        assert_eq!(headers.get("X-Other"), Some("v"));
    }

    #[test]
    fn ignores_malformed_lines() {
        let headers = parse_headers("not a header\r\nX-Ok: v\r\n");
        assert_eq!(headers.len(), 1);
        assert_eq!(headers.get("X-Ok"), Some("v"));
    }

    #[test]
    fn set_replaces_all() {
        let mut headers = Headers::new();
        headers.append("A", "1");
        headers.append("A", "2");
        headers.set("a", "3");
        assert_eq!(headers.get_all("A"), vec!["3"]);
    }

    #[test]
    fn remove_drops_all() {
        let mut headers = Headers::new();
        headers.append("A", "1");
        headers.append("a", "2");
        headers.remove("A");
        assert!(headers.is_empty());
    }

    #[test]
    fn empty_header_value_becomes_empty_string() {
        let headers = parse_headers("X-Empty:\r\n");
        assert_eq!(headers.get("X-Empty"), Some(""));
    }

    #[test]
    fn iterates_in_order() {
        let headers = parse_headers("A: 1\r\nB: 2\r\n");
        let pairs: Vec<(&str, &str)> = headers.iter().collect();
        assert_eq!(pairs, vec![("A", "1"), ("B", "2")]);
    }
}
