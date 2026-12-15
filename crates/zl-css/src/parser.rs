//! CSS 词法与语法解析：样式表、规则、声明、值。

use std::fmt;

use crate::selector::{parse_selector_list, Selector};

/// 带单位的数值。
#[derive(Debug, Clone, PartialEq)]
pub enum Unit {
    /// 像素。
    Px,
    /// 当前元素的 font-size。
    Em,
    /// 根元素的 font-size。
    Rem,
    /// 百分比。
    Percent,
    /// 视口宽度的 1%。
    Vw,
    /// 视口高度的 1%。
    Vh,
    /// 印刷点，1/72 英寸。
    Pt,
    /// 派卡，12pt。
    Pc,
    /// 当前字体的 "0" 宽度（这里按 0.5em 估算）。
    Ch,
    /// 当前字体的 x-height（这里按 0.5em 估算）。
    Ex,
    /// 角度，已统一换算为度。
    Deg,
    /// 尚未支持的单位。
    Other(String),
}

impl Unit {
    fn from_name(name: &str, value: f32) -> Option<(f32, Unit)> {
        Some(match name {
            "px" => (value, Unit::Px),
            "em" => (value, Unit::Em),
            "rem" => (value, Unit::Rem),
            "%" => (value, Unit::Percent),
            "vw" => (value, Unit::Vw),
            "vh" => (value, Unit::Vh),
            "pt" => (value, Unit::Pt),
            "pc" => (value, Unit::Pc),
            "ch" => (value, Unit::Ch),
            "ex" => (value, Unit::Ex),
            "deg" => (value, Unit::Deg),
            "grad" => (value * 0.9, Unit::Deg),
            "rad" => (value * 180.0 / std::f32::consts::PI, Unit::Deg),
            "turn" => (value * 360.0, Unit::Deg),
            other => (value, Unit::Other(other.to_string())),
        })
    }

    fn suffix(&self) -> &'static str {
        match self {
            Unit::Px => "px",
            Unit::Em => "em",
            Unit::Rem => "rem",
            Unit::Percent => "%",
            Unit::Vw => "vw",
            Unit::Vh => "vh",
            Unit::Pt => "pt",
            Unit::Pc => "pc",
            Unit::Ch => "ch",
            Unit::Ex => "ex",
            Unit::Deg => "deg",
            Unit::Other(_) => "",
        }
    }
}

/// 值 token。一条声明的值就是 `Vec<Value>`，由各属性自行解释。
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// 关键字或标识符。
    Ident(String),
    /// 函数调用，如 `rgb(...)`。名字已转小写。
    Function(String, Vec<Value>),
    /// 不带单位的数字。
    Number(f32),
    /// 带单位的数字。
    Dimension(f32, Unit),
    /// `#` 开头的记号（颜色或 id）。
    Hash(String),
    /// 引号字符串。
    String(String),
    /// 单个分隔符：`,` `/` 等。
    Delim(char),
}

/// 一条声明：`property: value !important`。
#[derive(Debug, Clone, PartialEq)]
pub struct Declaration {
    /// 小写属性名。
    pub property: String,
    /// 值 token。
    pub value: Vec<Value>,
    /// 是否带 `!important`。
    pub important: bool,
}

/// 一条限定规则：选择器组 + 声明块。
#[derive(Debug, Clone, PartialEq)]
pub struct Rule {
    /// 选择器（任一匹配即命中）。
    pub selectors: Vec<Selector>,
    /// 声明。
    pub declarations: Vec<Declaration>,
}

/// 一张样式表。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Stylesheet {
    /// 规则列表。
    pub rules: Vec<Rule>,
}

fn fmt_number(f: &mut fmt::Formatter<'_>, n: f32) -> fmt::Result {
    // f32 的 Display 本身就是最短往返表示：100.0 -> "100"，0.5 -> "0.5"
    write!(f, "{n}")
}

/// 以 CSS 语法把一串值写回字符串：值之间有空格，逗号前没有、逗号后有。
fn write_values(f: &mut fmt::Formatter<'_>, values: &[Value]) -> fmt::Result {
    for (i, v) in values.iter().enumerate() {
        if i > 0 && !matches!(v, Value::Delim(',')) {
            f.write_str(" ")?;
        }
        write!(f, "{v}")?;
    }
    Ok(())
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Ident(s) => f.write_str(s),
            Value::Function(name, args) => {
                write!(f, "{name}(")?;
                write_values(f, args)?;
                f.write_str(")")
            }
            Value::Number(n) => fmt_number(f, *n),
            Value::Dimension(n, unit) => {
                fmt_number(f, *n)?;
                f.write_str(unit.suffix())
            }
            Value::Hash(s) => write!(f, "#{s}"),
            Value::String(s) => write!(f, "\"{s}\""),
            Value::Delim(c) => write!(f, "{c}"),
        }
    }
}

impl fmt::Display for Declaration {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: ", self.property)?;
        write_values(f, &self.value)?;
        if self.important {
            f.write_str(" !important")?;
        }
        f.write_str(";")
    }
}

/// 解析一张样式表。无法解析的规则被丢弃，其余照常生效（CSS 的错误恢复）。
///
/// 既有行为零改：`@media` 等 at-rule 一律跳过，视口感知入口见
/// [`parse_stylesheet_for_viewport`]（D-219）。
pub fn parse_stylesheet(src: &str) -> Stylesheet {
    let mut parser = Parser::new(src.as_bytes());
    let mut rules = Vec::new();
    parser.parse_rules(&mut rules, None);
    Stylesheet { rules }
}

/// 视口感知解析：只纳入条件匹配的简单 `min-width` / `max-width` 媒体块。
///
/// 复杂条件（`orientation`、`screen`、非宽度特性等）仍按既有口径跳过，列 P1；
/// 不传视口时与 [`parse_stylesheet`] 完全同形。外链样式表才走本入口（D-219）。
pub fn parse_stylesheet_for_viewport(src: &str, viewport_w: f32) -> Stylesheet {
    let mut parser = Parser::new(src.as_bytes());
    let mut rules = Vec::new();
    parser.parse_rules(&mut rules, Some(viewport_w));
    Stylesheet { rules }
}

/// 判断媒体条件是否是「仅由简单宽度比较组成」且匹配当前视口。
///
/// 返回 `None` 表示条件含有本内核不支持的特性，按复杂 `@media` 跳过。
fn media_width_matches(condition: &str, viewport_w: f32) -> Option<bool> {
    let lower = condition.to_ascii_lowercase();
    let mut matched = true;
    for part in lower.split("and") {
        let part = part.trim().trim_matches(['(', ')', ' ']).trim();
        if part.is_empty() {
            return None;
        }
        let (feature, value) = part.split_once(':')?;
        let raw = value.trim();
        let number = if let Some(digits) = raw.strip_suffix("px") {
            digits.trim().parse::<f32>().ok()?
        } else {
            raw.parse::<f32>().ok()?
        };
        matched &= match feature.trim() {
            "min-width" => viewport_w >= number,
            "max-width" => viewport_w <= number,
            _ => return None,
        };
    }
    Some(matched)
}

/// 解析 `style` 属性里的声明列表。
pub fn parse_inline_declarations(src: &str) -> Vec<Declaration> {
    Parser::new(src.as_bytes()).parse_declarations()
}

/// 解析一个独立的值，如 `red` 或 `10px 20px`。
pub fn parse_value(src: &str) -> Vec<Value> {
    let mut parser = Parser::new(src.as_bytes());
    let mut out = Vec::new();
    loop {
        parser.skip_trivia();
        match parser.next_value() {
            Some(v) => out.push(v),
            None => break,
        }
    }
    out
}

/// 基于字节游标的解析器。
#[derive(Debug, Clone, Copy)]
pub(crate) struct Parser<'a> {
    pub s: &'a [u8],
    pub pos: usize,
}

fn is_ident_start(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b >= 0x80
}

fn is_ident_char(b: u8) -> bool {
    is_ident_start(b)
}

/// 读取 `s[i..]` 的第一个字符，返回 (字符, 字节数)。非法序列按 U+FFFD 处理。
fn next_char(s: &[u8], i: usize) -> Option<(char, usize)> {
    let first = *s.get(i)?;
    let len = match first {
        0x00..=0x7f => 1,
        0xc0..=0xdf => 2,
        0xe0..=0xef => 3,
        0xf0..=0xf7 => 4,
        _ => 1,
    }
    .min(s.len() - i);
    match std::str::from_utf8(&s[i..i + len]) {
        Ok(text) => text.chars().next().map(|c| (c, len)),
        Err(_) => Some(('\u{fffd}', 1)),
    }
}

/// 解析数字，返回 (值, 消耗的字节数)。没有数字时消耗 0 字节。
fn parse_number(s: &[u8]) -> (f32, usize) {
    let mut i = usize::from(matches!(s.first(), Some(b'+') | Some(b'-')));
    let int_start = i;
    while s.get(i).is_some_and(|b| b.is_ascii_digit()) {
        i += 1;
    }
    let int_digits = i - int_start;
    let mut frac_digits = 0;
    if s.get(i) == Some(&b'.') {
        let mut j = i + 1;
        while s.get(j).is_some_and(|b| b.is_ascii_digit()) {
            j += 1;
        }
        frac_digits = j - i - 1;
        if int_digits + frac_digits > 0 {
            i = j;
        }
    }
    if int_digits == 0 && frac_digits == 0 {
        return (0.0, 0);
    }
    if matches!(s.get(i), Some(b'e') | Some(b'E')) {
        let mut j = i + 1;
        if matches!(s.get(j), Some(b'+') | Some(b'-')) {
            j += 1;
        }
        let exp_start = j;
        while s.get(j).is_some_and(|b| b.is_ascii_digit()) {
            j += 1;
        }
        if j > exp_start {
            i = j;
        }
    }
    match std::str::from_utf8(&s[..i]).ok().and_then(|t| t.parse::<f32>().ok()) {
        Some(v) => (v, i),
        None => (0.0, 0),
    }
}

impl<'a> Parser<'a> {
    pub fn new(s: &'a [u8]) -> Self {
        Parser { s, pos: 0 }
    }

    pub fn peek(&self) -> Option<u8> {
        self.s.get(self.pos).copied()
    }

    pub fn peek_at(&self, n: usize) -> Option<u8> {
        self.s.get(self.pos + n).copied()
    }

    pub fn at_end(&self) -> bool {
        self.pos >= self.s.len()
    }

    fn at_comment(&self) -> bool {
        self.s[self.pos..].starts_with(b"/*")
    }

    fn skip_comment(&mut self) {
        self.pos += 2;
        match self.s[self.pos..].windows(2).position(|w| w == b"*/") {
            Some(i) => self.pos += i + 2,
            None => self.pos = self.s.len(),
        }
    }

    /// 跳过空白与注释；返回是否跳过了任何内容。
    pub fn skip_trivia(&mut self) -> bool {
        let start = self.pos;
        loop {
            while self.peek().is_some_and(|b| b.is_ascii_whitespace()) {
                self.pos += 1;
            }
            if self.at_comment() {
                self.skip_comment();
                continue;
            }
            break;
        }
        self.pos != start
    }

    fn at_quote(&self) -> bool {
        matches!(self.peek(), Some(b'"') | Some(b'\''))
    }

    fn consume_escape(&mut self) -> Option<char> {
        // 游标位于反斜杠处
        self.pos += 1;
        let mut hex = String::new();
        while hex.len() < 6 && self.peek().is_some_and(|b| b.is_ascii_hexdigit()) {
            hex.push(self.s[self.pos] as char);
            self.pos += 1;
        }
        if !hex.is_empty() {
            if self.peek().is_some_and(|b| b.is_ascii_whitespace()) {
                self.pos += 1;
            }
            return Some(u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32).unwrap_or('\u{fffd}'));
        }
        let (ch, len) = next_char(self.s, self.pos)?;
        self.pos += len;
        Some(ch)
    }

    /// 读取标识符（支持 `\` 转义与非 ASCII）。
    pub fn consume_ident(&mut self) -> Option<String> {
        let first = self.peek()?;
        if !(is_ident_start(first) || first == b'\\') {
            return None;
        }
        let mut out = String::new();
        loop {
            match self.peek() {
                Some(b) if b >= 0x80 => {
                    let (c, len) = next_char(self.s, self.pos)?;
                    out.push(c);
                    self.pos += len;
                }
                Some(b) if is_ident_char(b) => {
                    out.push(b as char);
                    self.pos += 1;
                }
                Some(b'\\') => out.push(self.consume_escape()?),
                _ => break,
            }
        }
        Some(out)
    }

    fn consume_string(&mut self) -> Option<String> {
        let quote = self.peek()?;
        self.pos += 1;
        let mut out = String::new();
        loop {
            match self.peek() {
                None => break,
                Some(b) if b == quote => {
                    self.pos += 1;
                    break;
                }
                Some(b'\\') => {
                    if self.peek_at(1) == Some(b'\n') {
                        self.pos += 2;
                    } else {
                        out.push(self.consume_escape()?);
                    }
                }
                Some(b) if b >= 0x80 => {
                    let (c, len) = next_char(self.s, self.pos)?;
                    out.push(c);
                    self.pos += len;
                }
                Some(b) => {
                    out.push(b as char);
                    self.pos += 1;
                }
            }
        }
        Some(out)
    }

    /// 读取到空白或常见分隔符为止的名字（id、hash、属性值等）。
    /// `.` 与 `:` 必须终止名字，否则 `#a.b` 会把整个 `a.b` 当成 id。
    pub fn consume_name(&mut self) -> String {
        let start = self.pos;
        while self.peek().is_some_and(|b| {
            !(b.is_ascii_whitespace() || matches!(b, b'>' | b')' | b']' | b',' | b';' | b'{' | b'}' | b'=' | b'(' | b'.' | b':'))
        }) {
            self.pos += 1;
        }
        String::from_utf8_lossy(&self.s[start..self.pos]).into_owned()
    }

    /// 消费一个配对的括号组（游标位于开括号处）；返回是否完整闭合。
    pub(crate) fn skip_nested(&mut self) -> bool {
        let open = self.s[self.pos];
        let close = if open == b'(' { b')' } else { b']' };
        let mut depth = 1usize;
        self.pos += 1;
        while depth > 0 {
            match self.peek() {
                None => return false,
                Some(b) if b == open => {
                    depth += 1;
                    self.pos += 1;
                }
                Some(b) if b == close => {
                    depth -= 1;
                    self.pos += 1;
                }
                _ if self.at_comment() => self.skip_comment(),
                _ if self.at_quote() => {
                    self.consume_string();
                }
                Some(_) => self.pos += 1,
            }
        }
        true
    }

    /// 跳过一个 `{}` 包裹的块（已消费 `{`）。
    pub fn skip_block(&mut self) {
        let mut depth = 1usize;
        while depth > 0 {
            match self.peek() {
                None => break,
                Some(b'{') => {
                    depth += 1;
                    self.pos += 1;
                }
                Some(b'}') => {
                    depth -= 1;
                    self.pos += 1;
                }
                _ if self.at_comment() => self.skip_comment(),
                _ if self.at_quote() => {
                    self.consume_string();
                }
                Some(_) => self.pos += 1,
            }
        }
    }

    /// 统一样式表主循环；`viewport_w` 为 `None` 时保持原解析行为。
    pub fn parse_rules(&mut self, rules: &mut Vec<Rule>, viewport_w: Option<f32>) {
        loop {
            self.skip_trivia();
            match self.peek() {
                None => break,
                Some(b'}') | Some(b';') => self.pos += 1,
                Some(b'{') => {
                    self.pos += 1;
                    self.skip_block();
                }
                Some(b'@') => {
                    let is_media = self.at_media();
                    if is_media && viewport_w.is_some() {
                        self.parse_media_rule(rules, viewport_w.unwrap_or_default());
                    } else {
                        self.skip_at_rule();
                    }
                }
                Some(_) => self.parse_qualified_rule(rules),
            }
        }
    }

    /// 游标在 `@` 处：仅认 `@media` 加空白或 `(`，避免误吃 `@mediaquery`。
    fn at_media(&self) -> bool {
        let rest = &self.s[self.pos..];
        if rest.len() < 6 {
            return false;
        }
        let head = &rest[..6];
        if !head.eq_ignore_ascii_case(b"@media") {
            return false;
        }
        matches!(rest.get(6), Some(b' ' | b'\t' | b'\r' | b'\n' | b'('))
    }

    /// 解析 `@media`：简单宽度条件命中时把块内规则并入当前层叠顺序。
    fn parse_media_rule(&mut self, rules: &mut Vec<Rule>, viewport_w: f32) {
        self.pos += 6;
        let condition_start = self.pos;
        loop {
            match self.peek() {
                None | Some(b'{') => break,
                _ if self.at_comment() => self.skip_comment(),
                _ if self.at_quote() => {
                    self.consume_string();
                }
                Some(_) => self.pos += 1,
            }
        }
        if self.peek() != Some(b'{') {
            return;
        }
        let condition = String::from_utf8_lossy(&self.s[condition_start..self.pos]).into_owned();
        let Some(inner) = self.capture_block() else { return };
        if media_width_matches(&condition, viewport_w) == Some(true) {
            Parser::new(inner).parse_rules(rules, None);
        }
    }

    /// 消费一个 `{}` 块，返回不含两端大括号的原文；复杂嵌套整块跳过。
    fn capture_block(&mut self) -> Option<&'a [u8]> {
        if self.peek() != Some(b'{') {
            return None;
        }
        let start = self.pos + 1;
        let mut depth = 1usize;
        self.pos += 1;
        while let Some(byte) = self.peek() {
            match byte {
                b'{' => {
                    depth += 1;
                    self.pos += 1;
                }
                b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        let end = self.pos;
                        self.pos += 1;
                        return Some(&self.s[start..end]);
                    }
                    self.pos += 1;
                }
                _ if self.at_comment() => self.skip_comment(),
                _ if self.at_quote() => {
                    self.consume_string();
                }
                _ => self.pos += 1,
            }
        }
        None
    }

    fn skip_at_rule(&mut self) {
        // 游标位于 '@'
        loop {
            match self.peek() {
                None => return,
                Some(b';') => {
                    self.pos += 1;
                    return;
                }
                Some(b'{') => {
                    self.pos += 1;
                    self.skip_block();
                    return;
                }
                Some(b'(') | Some(b'[') => {
                    if !self.skip_nested() {
                        return;
                    }
                }
                _ if self.at_comment() => self.skip_comment(),
                _ if self.at_quote() => {
                    self.consume_string();
                }
                Some(_) => self.pos += 1,
            }
        }
    }

    /// 读取下一个值 token；遇到顶层 `;` `}` 或结尾时返回 `None`（不消费终止符）。
    pub fn next_value(&mut self) -> Option<Value> {
        let b = self.peek()?;
        let number_like = b.is_ascii_digit()
            || b == b'.'
            || ((b == b'-' || b == b'+') && self.peek_at(1).is_some_and(|c| c.is_ascii_digit() || c == b'.'));
        if number_like {
            let (n, len) = parse_number(&self.s[self.pos..]);
            if len > 0 {
                self.pos += len;
                return Some(self.attach_unit(n));
            }
        }
        match b {
            _ if self.at_quote() => Some(Value::String(self.consume_string()?)),
            b'#' => {
                self.pos += 1;
                Some(Value::Hash(self.consume_name()))
            }
            _ if is_ident_start(b) => {
                let ident = self.consume_ident()?;
                if self.peek() == Some(b'(') {
                    self.pos += 1;
                    Some(Value::Function(ident.to_ascii_lowercase(), self.consume_args()))
                } else {
                    Some(Value::Ident(ident))
                }
            }
            _ => {
                self.pos += 1;
                Some(Value::Delim(b as char))
            }
        }
    }

    fn attach_unit(&mut self, n: f32) -> Value {
        if self.peek() == Some(b'%') {
            self.pos += 1;
            return Value::Dimension(n, Unit::Percent);
        }
        if self.peek().is_some_and(is_ident_start) {
            if let Some(ident) = self.consume_ident() {
                if let Some((value, unit)) = Unit::from_name(&ident.to_ascii_lowercase(), n) {
                    return Value::Dimension(value, unit);
                }
            }
        }
        Value::Number(n)
    }

    fn consume_args(&mut self) -> Vec<Value> {
        let mut args = Vec::new();
        loop {
            self.skip_trivia();
            match self.peek() {
                None => break,
                Some(b')') => {
                    self.pos += 1;
                    break;
                }
                Some(b';') | Some(b'}') => break,
                _ => match self.next_value() {
                    Some(v) => args.push(v),
                    None => break,
                },
            }
        }
        args
    }

    /// 扫描规则前导部分直到 `{`。返回 `false` 表示这条规则无效（遇到 `;` `}` 或结尾）。
    fn scan_prelude(&mut self) -> bool {
        loop {
            match self.peek() {
                None | Some(b';') | Some(b'}') => return false,
                Some(b'{') => return true,
                Some(b'(') | Some(b'[') => {
                    if !self.skip_nested() {
                        return false;
                    }
                }
                _ if self.at_comment() => self.skip_comment(),
                _ if self.at_quote() => {
                    self.consume_string();
                }
                Some(_) => self.pos += 1,
            }
        }
    }

    fn parse_qualified_rule(&mut self, rules: &mut Vec<Rule>) {
        let start = self.pos;
        if !self.scan_prelude() {
            // 丢弃无效的选择器
            if matches!(self.peek(), Some(b';') | Some(b'}')) {
                self.pos += 1;
            }
            return;
        }
        let prelude = &self.s[start..self.pos];
        self.pos += 1;
        let declarations = self.parse_declarations();
        if let Some(selectors) = parse_selector_list(prelude) {
            rules.push(Rule { selectors, declarations });
        }
    }

    /// 解析声明块，直到配对的 `}`（被消费）或结尾。
    pub fn parse_declarations(&mut self) -> Vec<Declaration> {
        let mut out = Vec::new();
        loop {
            self.skip_trivia();
            match self.peek() {
                None => break,
                Some(b'}') => {
                    self.pos += 1;
                    break;
                }
                Some(b';') => {
                    self.pos += 1;
                    continue;
                }
                Some(b'{') => {
                    self.pos += 1;
                    self.skip_block();
                    continue;
                }
                _ => {}
            }
            // 一条声明的全部 token；花括号按嵌套深度计入，深度未归零说明声明格式错误
            let mut tokens = Vec::new();
            let mut depth = 0usize;
            loop {
                self.skip_trivia();
                match self.peek() {
                    None => break,
                    Some(b';') if depth == 0 => {
                        self.pos += 1;
                        break;
                    }
                    Some(b'}') if depth == 0 => break,
                    Some(b'{') => {
                        self.pos += 1;
                        depth += 1;
                        tokens.push(Value::Delim('{'));
                    }
                    Some(b'}') => {
                        self.pos += 1;
                        depth = depth.saturating_sub(1);
                        tokens.push(Value::Delim('}'));
                    }
                    _ => match self.next_value() {
                        Some(v) => tokens.push(v),
                        None => break,
                    },
                }
            }
            if depth == 0 {
                if let Some(decl) = interpret_declaration(&tokens) {
                    out.push(decl);
                }
            }
        }
        out
    }
}

fn interpret_declaration(tokens: &[Value]) -> Option<Declaration> {
    let (Value::Ident(property), Value::Delim(':')) = (tokens.first()?, tokens.get(1)?) else {
        return None;
    };
    let property = property.to_ascii_lowercase();
    let mut rest = &tokens[2..];
    let mut important = false;
    if rest.len() >= 2 {
        let last = rest.last().unwrap();
        let penultimate = &rest[rest.len() - 2];
        if *penultimate == Value::Delim('!') && matches!(last, Value::Ident(i) if i.eq_ignore_ascii_case("important")) {
            important = true;
            rest = &rest[..rest.len() - 2];
        }
    }
    if rest.is_empty() {
        return None;
    }
    Some(Declaration { property, value: rest.to_vec(), important })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn show(src: &str) -> String {
        parse_value(src).iter().map(|v| v.to_string()).collect::<Vec<_>>().join(" | ")
    }

    #[test]
    fn values_tokenize() {
        assert_eq!(show("1px solid #ff0000"), "1px | solid | #ff0000");
        assert_eq!(show("rgba(0, 0, 0, 0.5)"), "rgba(0, 0, 0, 0.5)");
        assert_eq!(show(".5em -3px 100% 1e2px"), "0.5em | -3px | 100% | 100px");
        assert_eq!(show("\"Helvetica Neue\", sans-serif"), "\"Helvetica Neue\" | , | sans-serif");
        assert_eq!(show("10px/1.5"), "10px | / | 1.5");
        assert_eq!(show("10 /* x */ 20"), "10 | 20");
    }

    #[test]
    fn declarations_parse() {
        let d = parse_inline_declarations("color: red !IMPORTANT; margin: 0 auto; bad");
        assert_eq!(d.len(), 2);
        assert_eq!(d[0].to_string(), "color: red !important;");
        assert_eq!(d[1].to_string(), "margin: 0 auto;");
        assert!(parse_inline_declarations("color:").is_empty());
        assert!(parse_inline_declarations("12px: red").is_empty());
    }

    #[test]
    fn stylesheet_parses_and_recovers() {
        let sheet = parse_stylesheet(
            "/* c */ p, .a > b { color: red; } @media (min-width: 1px) { p { color: blue } } \
             div { } a:hover { color: green } #x { margin: 1px; bad: } .y { color: ; width: 2px; }",
        );
        let summary: Vec<String> = sheet.rules.iter().map(|r| format!("{:?}", r.selectors)).collect();
        assert_eq!(sheet.rules.len(), 5, "{summary:?}");
        assert_eq!(sheet.rules[0].declarations[0].to_string(), "color: red;");
        assert_eq!(sheet.rules[1].declarations.len(), 0);
        // `color: ;` 被丢弃，其后的声明照常生效
        assert_eq!(sheet.rules[4].declarations.len(), 1);
    }
}
