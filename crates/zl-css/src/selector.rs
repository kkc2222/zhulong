//! 选择器：语法、特指度与匹配。
//!
//! 支持：类型、`*`、`.class`、`#id`、`[attr]`、`[attr=v]`、`[attr~=v]`、`[attr|=v]`、
//! `[attr^=v]`、`[attr$=v]`、`[attr*=v]`，以及后代（空格）与子代（`>`）组合器。
//!
//! 含伪类/伪元素（`:hover`、`::before`）或兄弟组合器（`+` `~`）的选择器会被解析，
//! 但**永不匹配**——这样 `a:hover { color: red }` 不会错误地一直生效。

use std::fmt;

use crate::parser::Parser;
use zl_dom::{Dom, NodeId};

/// 复合选择器之间的组合关系。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Combinator {
    /// 后代（空格）。
    Descendant,
    /// 子代（`>`）。
    Child,
}

/// 属性选择器的运算符。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttrOp {
    /// `[a=v]`
    Eq,
    /// `[a~=v]`：按空白分词后包含 v
    Includes,
    /// `[a|=v]`：等于 v 或以 `v-` 开头
    DashMatch,
    /// `[a^=v]`：以 v 开头
    Prefix,
    /// `[a$=v]`：以 v 结尾
    Suffix,
    /// `[a*=v]`：包含 v
    Substring,
}

/// 简单选择器。
#[derive(Debug, Clone, PartialEq)]
pub enum Simple {
    /// `*`
    Universal,
    /// `div`
    Type(String),
    /// `.cls`
    Class(String),
    /// `#id`
    Id(String),
    /// `[attr]` / `[attr op value]`
    Attr {
        /// 属性名。
        name: String,
        /// 运算符与值；`None` 表示只要求属性存在。
        op: Option<(AttrOp, String)>,
    },
    /// 尚未支持的伪类/伪元素：永不匹配。
    Pseudo,
}

/// 复合选择器：一组作用于同一元素的简单选择器。
#[derive(Debug, Clone, PartialEq)]
pub struct Compound {
    /// 它与左侧复合选择器之间的关系；对第一个复合选择器无意义。
    pub combinator: Combinator,
    /// 简单选择器。
    pub simple: Vec<Simple>,
}

/// 特指度 (a, b, c)：a = id 数，b = class/属性/伪类数，c = 类型数。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Specificity {
    /// id 选择器个数。
    pub ids: u32,
    /// class / 属性 / 伪类个数。
    pub classes: u32,
    /// 类型选择器个数。
    pub types: u32,
}

impl Specificity {
    /// 高于任何选择器的特指度（用于行内样式）。
    pub const INLINE: Specificity = Specificity { ids: u32::MAX, classes: u32::MAX, types: u32::MAX };
}

/// 完整选择器，如 `div > .a span`。
#[derive(Debug, Clone, PartialEq)]
pub struct Selector {
    /// 复合选择器，按从左到右排列。`compounds[i].combinator` 描述 `compounds[i-1]` 与 `compounds[i]` 的关系。
    pub compounds: Vec<Compound>,
}

impl Selector {
    /// 特指度。
    pub fn specificity(&self) -> Specificity {
        let mut s = Specificity::default();
        for c in &self.compounds {
            for simple in &c.simple {
                match simple {
                    Simple::Id(_) => s.ids += 1,
                    Simple::Class(_) | Simple::Attr { .. } | Simple::Pseudo => s.classes += 1,
                    Simple::Type(_) => s.types += 1,
                    Simple::Universal => {}
                }
            }
        }
        s
    }

    /// 是否含有永不匹配的部分（伪类、兄弟组合器）。
    pub fn never_matches(&self) -> bool {
        self.compounds.iter().any(|c| c.simple.iter().any(|s| matches!(s, Simple::Pseudo)))
    }

    /// 是否匹配给定节点。
    pub fn matches(&self, dom: &Dom, node: NodeId) -> bool {
        let Some(last) = self.compounds.last() else { return false };
        if !compound_matches(dom, node, last) {
            return false;
        }
        self.match_rest(dom, dom.parent(node), self.compounds.len() - 1)
    }

    /// 从右向左匹配前面的复合选择器；`ancestor` 是已匹配节点的父节点。
    fn match_rest(&self, dom: &Dom, mut ancestor: Option<NodeId>, matched: usize) -> bool {
        if matched == 0 {
            return true;
        }
        let compound = &self.compounds[matched - 1];
        match self.compounds[matched].combinator {
            Combinator::Child => match ancestor {
                Some(a) if compound_matches(dom, a, compound) => self.match_rest(dom, dom.parent(a), matched - 1),
                _ => false,
            },
            Combinator::Descendant => {
                while let Some(a) = ancestor {
                    if compound_matches(dom, a, compound) && self.match_rest(dom, dom.parent(a), matched - 1) {
                        return true;
                    }
                    ancestor = dom.parent(a);
                }
                false
            }
        }
    }
}

fn compound_matches(dom: &Dom, node: NodeId, compound: &Compound) -> bool {
    let Some(el) = dom.element(node) else { return false };
    compound.simple.iter().all(|simple| match simple {
        Simple::Universal => true,
        Simple::Type(tag) => el.tag == *tag,
        Simple::Class(class) => el.has_class(class),
        Simple::Id(id) => el.id() == Some(id.as_str()),
        Simple::Pseudo => false,
        Simple::Attr { name, op } => el.attr(name).is_some_and(|v| match op {
            None => true,
            Some((AttrOp::Eq, x)) => v == x,
            Some((AttrOp::Includes, x)) => v.split_whitespace().any(|w| w == x),
            Some((AttrOp::DashMatch, x)) => v == x || v.strip_prefix(x.as_str()).is_some_and(|r| r.starts_with('-')),
            Some((AttrOp::Prefix, x)) => v.starts_with(x.as_str()),
            Some((AttrOp::Suffix, x)) => v.ends_with(x.as_str()),
            Some((AttrOp::Substring, x)) => v.contains(x.as_str()),
        }),
    })
}

/// 关系：`>` 为子代；`+` `~` 不支持，会使随后的复合选择器永不匹配。
enum Relation {
    /// 第一个复合选择器。
    First,
    /// 空格。
    Descendant,
    /// `>`
    Child,
    /// `+` 或 `~`
    Sibling,
}

impl<'a> Parser<'a> {
    fn parse_compound(&mut self) -> Option<Vec<Simple>> {
        let mut simple = Vec::new();
        match self.peek() {
            Some(b'*') => {
                self.pos += 1;
                simple.push(Simple::Universal);
            }
            // 无命名空间前缀 `|div`
            Some(b'|') => self.pos += 1,
            _ => {
                if let Some(tag) = self.consume_ident() {
                    simple.push(Simple::Type(tag.to_ascii_lowercase()));
                }
            }
        }
        loop {
            match self.peek() {
                Some(b'.') => {
                    self.pos += 1;
                    simple.push(Simple::Class(self.consume_ident()?));
                }
                Some(b'#') => {
                    self.pos += 1;
                    simple.push(Simple::Id(self.consume_name()));
                }
                Some(b'[') => {
                    simple.push(self.parse_attr()?);
                }
                Some(b':') => {
                    self.pos += 1;
                    if self.peek() == Some(b':') {
                        self.pos += 1;
                    }
                    self.consume_ident()?;
                    if self.peek() == Some(b'(') {
                        // 参数未闭合也无所谓：这个选择器本来就不会匹配
                        self.skip_nested();
                    }
                    simple.push(Simple::Pseudo);
                }
                _ => break,
            }
        }
        if simple.is_empty() {
            None
        } else {
            Some(simple)
        }
    }

    fn parse_attr(&mut self) -> Option<Simple> {
        // 游标位于 '['
        self.pos += 1;
        self.skip_trivia();
        let name = self.consume_ident()?.to_ascii_lowercase();
        self.skip_trivia();
        let op = match self.peek() {
            Some(b']') | None => None,
            Some(b'=') => {
                self.pos += 1;
                Some((AttrOp::Eq, self.parse_attr_value()?))
            }
            Some(op @ (b'~' | b'|' | b'^' | b'$' | b'*')) => {
                self.pos += 1;
                if self.peek() != Some(b'=') {
                    return None;
                }
                self.pos += 1;
                let op = match op {
                    b'~' => AttrOp::Includes,
                    b'|' => AttrOp::DashMatch,
                    b'^' => AttrOp::Prefix,
                    b'$' => AttrOp::Suffix,
                    _ => AttrOp::Substring,
                };
                Some((op, self.parse_attr_value()?))
            }
            Some(_) => return None,
        };
        self.skip_trivia();
        // 大小写修饰符 `i` / `s`
        if matches!(self.peek(), Some(b'i') | Some(b's')) && self.peek_at(1) == Some(b']') {
            self.pos += 1;
        }
        if self.peek() != Some(b']') {
            return None;
        }
        self.pos += 1;
        Some(Simple::Attr { name, op })
    }

    fn parse_attr_value(&mut self) -> Option<String> {
        self.skip_trivia();
        match self.peek() {
            Some(quote @ (b'"' | b'\'')) => {
                self.pos += 1;
                let start = self.pos;
                while self.peek().is_some() && self.peek() != Some(quote) {
                    self.pos += 1;
                }
                let value = String::from_utf8_lossy(&self.s[start..self.pos]).into_owned();
                if self.peek().is_some() {
                    self.pos += 1;
                }
                Some(value)
            }
            // 未加引号的属性值是一个标识符（`consume_name` 会在 `.` 处停下）
            Some(_) => self.consume_ident(),
            None => None,
        }
    }

    fn parse_selector(&mut self) -> Option<Selector> {
        let mut compounds: Vec<Compound> = Vec::new();
        let mut relation = Relation::First;
        loop {
            let had_ws = self.skip_trivia();
            relation = match self.peek() {
                Some(b'>') => {
                    self.pos += 1;
                    self.skip_trivia();
                    Relation::Child
                }
                Some(b'+') | Some(b'~') => {
                    self.pos += 1;
                    self.skip_trivia();
                    Relation::Sibling
                }
                _ if had_ws && !compounds.is_empty() => Relation::Descendant,
                _ => relation,
            };
            let mut simple = self.parse_compound()?;
            let combinator = match relation {
                Relation::First => Combinator::Child,
                Relation::Descendant | Relation::Sibling => Combinator::Descendant,
                Relation::Child => Combinator::Child,
            };
            if matches!(relation, Relation::Sibling) {
                simple.push(Simple::Pseudo);
            }
            compounds.push(Compound { combinator, simple });
            relation = if self.skip_trivia() { Relation::Descendant } else { Relation::First };
            if matches!(self.peek(), None | Some(b',')) {
                break;
            }
            // 没有空白也没有组合符就把两个复合选择器连在一起：语法错误
            if matches!(relation, Relation::First) && !matches!(self.peek(), Some(b'>') | Some(b'+') | Some(b'~')) {
                return None;
            }
        }
        Some(Selector { compounds })
    }
}

/// 解析**单个**选择器；逗号列表、空串或尾部有多余内容时返回 `None`。
///
/// M7 的规则提取只接受单选择器（模板字段、landmark 匹配等），
/// 这条入口是既有私有 `Parser` 的薄封装，不改变 `parse_selector_list` 的行为。
pub fn parse_selector(src: &str) -> Option<Selector> {
    let mut parser = Parser::new(src.as_bytes());
    parser.skip_trivia();
    if parser.at_end() {
        return None;
    }
    let selector = parser.parse_selector()?;
    parser.skip_trivia();
    if !parser.at_end() {
        return None;
    }
    Some(selector)
}

/// 解析选择器列表。任一选择器无效时整体无效（与 CSS 一致）。
pub fn parse_selector_list(src: &[u8]) -> Option<Vec<Selector>> {
    let mut p = Parser::new(src);
    let mut out = Vec::new();
    loop {
        p.skip_trivia();
        if p.at_end() {
            break;
        }
        out.push(p.parse_selector()?);
        p.skip_trivia();
        match p.peek() {
            None => break,
            Some(b',') => p.pos += 1,
            _ => return None,
        }
    }
    (!out.is_empty()).then_some(out)
}

impl fmt::Display for Selector {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, c) in self.compounds.iter().enumerate() {
            if i > 0 {
                f.write_str(match c.combinator {
                    Combinator::Descendant => " ",
                    Combinator::Child => " > ",
                })?;
            }
            for s in &c.simple {
                match s {
                    Simple::Universal => f.write_str("*")?,
                    Simple::Type(t) => f.write_str(t)?,
                    Simple::Class(c) => write!(f, ".{c}")?,
                    Simple::Id(id) => write!(f, "#{id}")?,
                    Simple::Attr { name, op } => match op {
                        None => write!(f, "[{name}]")?,
                        Some((AttrOp::Eq, v)) => write!(f, "[{name}={v}]")?,
                        Some((AttrOp::Includes, v)) => write!(f, "[{name}~={v}]")?,
                        Some((AttrOp::DashMatch, v)) => write!(f, "[{name}|={v}]")?,
                        Some((AttrOp::Prefix, v)) => write!(f, "[{name}^={v}]")?,
                        Some((AttrOp::Suffix, v)) => write!(f, "[{name}$={v}]")?,
                        Some((AttrOp::Substring, v)) => write!(f, "[{name}*={v}]")?,
                    },
                    Simple::Pseudo => f.write_str(":pseudo")?,
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(src: &str) -> Specificity {
        parse_selector_list(src.as_bytes()).unwrap()[0].specificity()
    }

    #[test]
    fn specificity_and_display() {
        assert_eq!(spec("div"), Specificity { ids: 0, classes: 0, types: 1 });
        assert_eq!(spec("#a.b  c"), Specificity { ids: 1, classes: 1, types: 1 });
        assert_eq!(spec("*"), Specificity::default());
        let list = parse_selector_list(b"div.card > a[href^=\"http\"]:hover, #x:not(.y), input[type=checkbox]").unwrap();
        assert_eq!(list[0].to_string(), "div.card > a[href^=http]:pseudo");
        assert_eq!(list[1].to_string(), "#x:pseudo");
        assert_eq!(list[2].to_string(), "input[type=checkbox]");
        assert!(list[0].never_matches() && list[1].never_matches() && !list[2].never_matches());
        // `+` 之后的部分永不匹配
        assert!(parse_selector_list(b"h2 + p").unwrap()[0].never_matches());
        assert_eq!(parse_selector_list(b"h2 + p").unwrap()[0].to_string(), "h2 p:pseudo");
    }

    #[test]
    fn invalid_selectors() {
        assert!(parse_selector_list(b"div >").is_none());
        assert!(parse_selector_list(b"").is_none());
        assert!(parse_selector_list(b"a {").is_none());
        assert!(parse_selector_list(b"[foo").is_none());
        assert!(parse_selector_list(b"a, b c{").is_none());
    }
}
