#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! HTML 词法分析器。
//!
//! 采用 HTML5 词法规则的一个手写子集：标签、属性、注释、DOCTYPE、
//! raw text 元素（`<script>` `<style>` 等）与字符引用。
//! 输入一次性读入，因此不需要可暂停的状态机。

use crate::entities::decode_entities;

/// 词法单元。
#[derive(Debug, Clone, PartialEq)]
pub enum Token {
    /// 起始标签。标签名与属性名已转为小写。
    StartTag {
        /// 小写标签名。
        name: String,
        /// 属性。
        attrs: Vec<(String, String)>,
        /// 是否以 `/>` 结尾。
        self_closing: bool,
    },
    /// 结束标签。
    EndTag {
        /// 小写标签名。
        name: String,
    },
    /// 文本（已合并连续片段、已解码字符引用）。
    Text(String),
    /// 注释。
    Comment(String),
}

/// 词法分析器。
#[derive(Debug)]
pub struct Tokenizer<'a> {
    input: &'a [u8],
    pos: usize,
    raw: Option<String>,
}

/// 内容按原样读取、直到匹配的结束标签为止的元素。
pub const RAW_TEXT_ELEMENTS: &[&str] =
    &["script", "style", "textarea", "title", "xmp", "iframe", "noembed", "noframes", "plaintext"];

/// raw text 内容里仍需解码字符引用的元素。
const RAW_TEXT_DECODES: &[&str] = &["textarea", "title"];

fn is_name_end(b: u8) -> bool {
    b.is_ascii_whitespace() || b == b'/' || b == b'>'
}

fn lower(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).to_ascii_lowercase()
}

fn decode_text(bytes: &[u8]) -> String {
    decode_entities(&String::from_utf8_lossy(bytes))
}

/// 查找 raw text 元素结束标签 `</name` 的起始位置（大小写不敏感）。
fn find_raw_text_end(input: &[u8], from: usize, tag: &[u8]) -> Option<usize> {
    let mut i = from;
    while let Some(rel) = input[i..].iter().position(|&b| b == b'<') {
        let at = i + rel;
        let rest = &input[at..];
        if rest.len() >= 2 && rest[1] == b'/' && rest.len() >= 2 + tag.len() && rest[2..2 + tag.len()].eq_ignore_ascii_case(tag)
        {
            let next = rest.get(2 + tag.len());
            if next.is_none_or(|&b| b == b'>' || b == b'/' || b.is_ascii_whitespace()) {
                return Some(at);
            }
        }
        i = at + 1;
    }
    None
}

enum At {
    Comment,
    Bogus,
    End,
    Start,
    NotTag,
    Doctype,
}

fn classify(rest: &[u8]) -> At {
    match rest.get(1) {
        Some(b'!') => {
            if rest.len() >= 4 && rest[..4].eq_ignore_ascii_case(b"<!--") {
                At::Comment
            } else if rest.len() >= 9 && rest[..9].eq_ignore_ascii_case(b"<!doctype") {
                At::Doctype
            } else {
                At::Bogus
            }
        }
        Some(b'/') => match rest.get(2) {
            Some(b) if b.is_ascii_alphabetic() => At::End,
            Some(b'>') => At::Bogus,
            _ => At::Bogus,
        },
        Some(b) if b.is_ascii_alphabetic() => At::Start,
        Some(b'?') => At::Bogus,
        _ => At::NotTag,
    }
}

impl<'a> Tokenizer<'a> {
    /// 创建词法分析器。
    pub fn new(input: &'a [u8]) -> Self {
        let input = input.strip_prefix(&[0xEF, 0xBB, 0xBF][..]).unwrap_or(input);
        Tokenizer { input, pos: 0, raw: None }
    }

    /// 告知词法分析器：刚输出了一个 raw text 元素的起始标签。
    pub fn enter_raw_text(&mut self, name: &str) {
        self.raw = Some(name.to_ascii_lowercase());
    }

    fn skip_ws(&mut self) {
        while self.pos < self.input.len() && self.input[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    /// 读取下一个词法单元。
    pub fn next_token(&mut self) -> Option<Token> {
        let input = self.input;
        if self.pos >= input.len() {
            return None;
        }

        if let Some(tag) = self.raw.take() {
            let end = find_raw_text_end(input, self.pos, tag.as_bytes()).unwrap_or(input.len());
            let bytes = &input[self.pos..end];
            self.pos = end;
            if !bytes.is_empty() {
                let text = String::from_utf8_lossy(bytes).into_owned();
                let text = if RAW_TEXT_DECODES.contains(&tag.as_str()) { decode_entities(&text) } else { text };
                return Some(Token::Text(text));
            }
        }

        let start = self.pos;
        loop {
            if self.pos >= input.len() {
                break;
            }
            if input[self.pos] != b'<' {
                self.pos += input[self.pos..].iter().position(|&b| b == b'<').unwrap_or(input.len() - self.pos);
                continue;
            }
            let rest = &input[self.pos..];
            let at = classify(rest);
            if matches!(at, At::NotTag) {
                // 孤立的 '<' 按文本处理
                self.pos += 1;
                continue;
            }
            if self.pos > start {
                return Some(Token::Text(decode_text(&input[start..self.pos])));
            }
            return match at {
                At::Comment => {
                    let body = &rest[4..];
                    let (text, after) = match body.windows(3).position(|w| w == b"-->") {
                        Some(i) => (&body[..i], 4 + i + 3),
                        None => (body, rest.len()),
                    };
                    self.pos += after;
                    Some(Token::Comment(String::from_utf8_lossy(text).into_owned()))
                }
                At::Bogus | At::Doctype => {
                    self.pos += rest.iter().position(|&b| b == b'>').map_or(rest.len(), |i| i + 1);
                    if self.pos >= input.len() {
                        None
                    } else {
                        self.next_token()
                    }
                }
                At::End => Some(self.read_end_tag()),
                At::Start => Some(self.read_start_tag()),
                At::NotTag => unreachable!(),
            };
        }
        if start < input.len() {
            let text = decode_text(&input[start..]);
            self.pos = input.len();
            return Some(Token::Text(text));
        }
        None
    }

    fn read_start_tag(&mut self) -> Token {
        let input = self.input;
        self.pos += 1;
        let name_start = self.pos;
        while self.pos < input.len() && !is_name_end(input[self.pos]) {
            self.pos += 1;
        }
        let name = lower(&input[name_start..self.pos]);
        let mut attrs = Vec::new();
        let mut self_closing = false;
        loop {
            self.skip_ws();
            if self.pos >= input.len() {
                break;
            }
            match input[self.pos] {
                b'>' => {
                    self.pos += 1;
                    break;
                }
                b'/' => {
                    if input.get(self.pos + 1) == Some(&b'>') {
                        self_closing = true;
                        self.pos += 2;
                        break;
                    }
                    self.pos += 1;
                }
                b'=' => self.pos += 1,
                _ => {
                    let attr_start = self.pos;
                    while self.pos < input.len() && !is_name_end(input[self.pos]) && input[self.pos] != b'=' {
                        self.pos += 1;
                    }
                    let attr_name = lower(&input[attr_start..self.pos]);
                    self.skip_ws();
                    let mut value = String::new();
                    if self.pos < input.len() && input[self.pos] == b'=' {
                        self.pos += 1;
                        self.skip_ws();
                        match input.get(self.pos) {
                            Some(&q @ (b'"' | b'\'')) => {
                                self.pos += 1;
                                let value_start = self.pos;
                                while self.pos < input.len() && input[self.pos] != q {
                                    self.pos += 1;
                                }
                                value = decode_text(&input[value_start..self.pos]);
                                if self.pos < input.len() {
                                    self.pos += 1;
                                }
                            }
                            Some(&b'>') => {}
                            Some(_) => {
                                let value_start = self.pos;
                                while self.pos < input.len() && !input[self.pos].is_ascii_whitespace() && input[self.pos] != b'>' {
                                    self.pos += 1;
                                }
                                value = decode_text(&input[value_start..self.pos]);
                            }
                            None => {}
                        }
                    }
                    if !attr_name.is_empty() && !attrs.iter().any(|(k, _)| *k == attr_name) {
                        attrs.push((attr_name, value));
                    }
                }
            }
        }
        Token::StartTag { name, attrs, self_closing }
    }

    fn read_end_tag(&mut self) -> Token {
        let input = self.input;
        self.pos += 2;
        let name_start = self.pos;
        while self.pos < input.len() && !is_name_end(input[self.pos]) {
            self.pos += 1;
        }
        let name = lower(&input[name_start..self.pos]);
        while self.pos < input.len() && input[self.pos] != b'>' {
            self.pos += 1;
        }
        if self.pos < input.len() {
            self.pos += 1;
        }
        Token::EndTag { name }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(src: &str) -> Vec<Token> {
        let mut tz = Tokenizer::new(src.as_bytes());
        let mut out = Vec::new();
        while let Some(t) = tz.next_token() {
            if let Token::StartTag { ref name, .. } = t {
                if RAW_TEXT_ELEMENTS.contains(&name.as_str()) {
                    tz.enter_raw_text(name);
                }
            }
            out.push(t);
        }
        out
    }

    fn tag(name: &str, attrs: &[(&str, &str)]) -> Token {
        Token::StartTag { name: name.into(), attrs: attrs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(), self_closing: false }
    }

    #[test]
    fn basic_tags_and_text() {
        let tokens = all("<!DOCTYPE html><html>\n<body class=\"a b\" id='x'>Hi &amp; bye</body></html>");
        // <html> 与 <body> 之间的换行是一个独立的文本 token
        assert_eq!(tokens[0], tag("html", &[]));
        assert_eq!(tokens[1], Token::Text("\n".into()));
        assert_eq!(tokens[2], tag("body", &[("class", "a b"), ("id", "x")]));
        assert_eq!(tokens[3], Token::Text("Hi & bye".into()));
        assert_eq!(tokens[4], Token::EndTag { name: "body".into() });
        assert_eq!(tokens[5], Token::EndTag { name: "html".into() });
        assert_eq!(tokens.len(), 6);
    }

    #[test]
    fn comments_and_odd_input() {
        assert_eq!(all("a<!-- x -->b"), vec![Token::Text("a".into()), Token::Comment(" x ".into()), Token::Text("b".into())]);
        assert_eq!(all("1 < 2 and 3 > 2"), vec![Token::Text("1 < 2 and 3 > 2".into())]);
        assert_eq!(all("<br/><IMG SRC=a.png disabled>"), vec![Token::StartTag { name: "br".into(), attrs: vec![], self_closing: true }, tag("img", &[("src", "a.png"), ("disabled", "")])]);
    }

    #[test]
    fn raw_text() {
        let tokens = all("<style>a > b { color: red }</STYLE><script>if (a<b) {}</script>ok");
        assert_eq!(tokens[0], tag("style", &[]));
        assert_eq!(tokens[1], Token::Text("a > b { color: red }".into()));
        assert_eq!(tokens[2], Token::EndTag { name: "style".into() });
        assert_eq!(tokens[4], Token::Text("if (a<b) {}".into()));
        assert_eq!(tokens[6], Token::Text("ok".into()));
    }
}
