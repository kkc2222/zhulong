//! RFC 8259 子集的自研递归下降解析器。
//!
//! 只接受标准 JSON：拒绝单引号、注释、尾随逗号、前导零、`NaN` / `Infinity`
//! 与未转义的控制字符。字符串支持完整的 `\uXXXX` 转义与 UTF-16 代理对。
//! 嵌套的容器（数组 / 对象）最多 [`MAX_DEPTH`] 层，超过返回
//! [`ParseError::DepthExceeded`]，避免恶意输入把栈打穿。

use std::fmt;

use crate::Value;

/// 容器嵌套的最大深度。
pub const MAX_DEPTH: usize = 128;

/// 解析错误（中文文案）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseError {
    /// JSON 语法错误，带字节偏移（从 0 开始）。
    Syntax {
        /// 中文错误说明。
        message: String,
        /// 出错位置的字节偏移。
        offset: usize,
    },
    /// 嵌套深度超过上限。
    DepthExceeded {
        /// 允许的最大深度。
        limit: usize,
    },
    /// 值解析完之后还有多余内容，带第一个多余字节的偏移。
    TrailingContent {
        /// 多余内容的起始字节偏移。
        offset: usize,
    },
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ParseError::Syntax { message, offset } => write!(f, "JSON 语法错误（偏移 {offset}）：{message}"),
            ParseError::DepthExceeded { limit } => write!(f, "JSON 嵌套超过 {limit} 层"),
            ParseError::TrailingContent { offset } => write!(f, "JSON 结尾有多余内容（偏移 {offset}）"),
        }
    }
}

impl std::error::Error for ParseError {}

/// 解析一段 JSON。
///
/// 容器嵌套深度上限为 [`MAX_DEPTH`]；解析成功后不允许有尾随内容。
pub fn parse(text: &str) -> Result<Value, ParseError> {
    let mut parser = Parser::new(text);
    parser.skip_whitespace();
    let value = parser.parse_value()?;
    parser.skip_whitespace();
    if parser.pos < parser.text.len() {
        return Err(ParseError::TrailingContent { offset: parser.pos });
    }
    Ok(value)
}

/// 递归下降解析器的内部状态。
struct Parser<'a> {
    /// 输入的 UTF-8 文本。
    text: &'a str,
    /// 当前字节偏移，始终落在 UTF-8 字符边界上。
    pos: usize,
    /// 当前已进入的容器层数。
    depth: usize,
}

impl<'a> Parser<'a> {
    /// 新建解析器。
    fn new(text: &'a str) -> Parser<'a> {
        Parser { text, pos: 0, depth: 0 }
    }

    /// 当前字节；越界返回 `None`。
    fn byte(&self) -> Option<u8> {
        self.text.as_bytes().get(self.pos).copied()
    }

    /// 跳过 RFC 8259 允许四种空白。
    fn skip_whitespace(&mut self) {
        while matches!(self.byte(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.pos += 1;
        }
    }

    /// 在当前位置构造一个语法错误。
    fn error(&self, message: impl Into<String>) -> ParseError {
        self.error_at(self.pos, message)
    }

    /// 在指定偏移构造一个语法错误。
    fn error_at(&self, offset: usize, message: impl Into<String>) -> ParseError {
        ParseError::Syntax { message: message.into(), offset }
    }

    /// 进入一层容器；超限时不修改状态。
    fn enter(&mut self) -> Result<(), ParseError> {
        if self.depth >= MAX_DEPTH {
            return Err(ParseError::DepthExceeded { limit: MAX_DEPTH });
        }
        self.depth += 1;
        Ok(())
    }

    /// 解析一个值。
    fn parse_value(&mut self) -> Result<Value, ParseError> {
        match self.byte() {
            Some(b'n') => self.parse_literal("null", Value::Null),
            Some(b't') => self.parse_literal("true", Value::Bool(true)),
            Some(b'f') => self.parse_literal("false", Value::Bool(false)),
            Some(b'"') => self.parse_string().map(Value::String),
            Some(b'[') => self.parse_array(),
            Some(b'{') => self.parse_object(),
            Some(b'-' | b'0'..=b'9') => self.parse_number(),
            Some(_) => Err(self.error("不是合法的 JSON 值")),
            None => Err(self.error("输入意外结束")),
        }
    }

    /// 解析 `null` / `true` / `false` 这类字面量。
    fn parse_literal(&mut self, word: &str, value: Value) -> Result<Value, ParseError> {
        let start = self.pos;
        if self.text[start..].starts_with(word) {
            self.pos += word.len();
            Ok(value)
        } else {
            Err(self.error_at(start, format!("应当以 {word} 开头")))
        }
    }

    /// 解析字符串，含转义与代理对。
    fn parse_string(&mut self) -> Result<String, ParseError> {
        let start = self.pos;
        self.pos += 1;
        let mut out = String::new();
        loop {
            let Some(byte) = self.byte() else {
                return Err(self.error_at(start, "字符串没有闭合的引号"));
            };
            match byte {
                b'"' => {
                    self.pos += 1;
                    return Ok(out);
                }
                b'\\' => {
                    self.pos += 1;
                    self.parse_escape(&mut out)?;
                }
                0x00..=0x1F => return Err(self.error("字符串中出现未转义的控制字符")),
                _ => {
                    let ch = self.text[self.pos..]
                        .chars()
                        .next()
                        .expect("输入是合法的 UTF-8 文本");
                    out.push(ch);
                    self.pos += ch.len_utf8();
                }
            }
        }
    }

    /// 解析反斜杠后面的一个转义序列。
    fn parse_escape(&mut self, out: &mut String) -> Result<(), ParseError> {
        let Some(byte) = self.byte() else {
            return Err(self.error("字符串以孤立的反斜杠结尾"));
        };
        self.pos += 1;
        match byte {
            b'"' => out.push('"'),
            b'\\' => out.push('\\'),
            b'/' => out.push('/'),
            b'b' => out.push('\u{0008}'),
            b'f' => out.push('\u{000C}'),
            b'n' => out.push('\n'),
            b'r' => out.push('\r'),
            b't' => out.push('\t'),
            b'u' => {
                let first = self.parse_hex4()?;
                if (0xD800..=0xDBFF).contains(&first) {
                    // 高代理必须紧跟一个低代理；两个 \u 序列之间不许有空白。
                    if self.byte() != Some(b'\\') || self.text.as_bytes().get(self.pos + 1) != Some(&b'u') {
                        return Err(self.error("高代理项后面必须紧跟低代理项"));
                    }
                    self.pos += 2;
                    let second = self.parse_hex4()?;
                    if !(0xDC00..=0xDFFF).contains(&second) {
                        return Err(self.error("低代理项不在合法范围内"));
                    }
                    let code = 0x1_0000
                        + (((first as u32) - 0xD800) << 10)
                        + ((second as u32) - 0xDC00);
                    out.push(char::from_u32(code).expect("代理对合成的一定是合法码点"));
                } else if (0xDC00..=0xDFFF).contains(&first) {
                    return Err(self.error("出现了孤立的低代理项"));
                } else {
                    out.push(char::from_u32(first as u32).expect("非代理区的 u16 一定是合法码点"));
                }
            }
            _ => return Err(self.error("非法的字符串转义")),
        }
        Ok(())
    }

    /// 读取恰好四位十六进制数字。
    fn parse_hex4(&mut self) -> Result<u16, ParseError> {
        let start = self.pos;
        let end = start.saturating_add(4);
        // 先按**字节**取区间并校验：`start + 4` 可能落在多字节 UTF-8 字符内部，
        // 直接切 &str 会 panic；`[u8]::get` 越界只返回 None。
        let Some(bytes) = self.text.as_bytes().get(start..end) else {
            return Err(self.error_at(start, "\\u 转义需要四位十六进制数字"));
        };
        if !bytes.iter().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(self.error_at(start, "\\u 转义含有非十六进制字符"));
        }
        // 四位 ASCII 十六进制各占一个字节，`start` 又是解析器维持的字符边界，
        // 因此到这里切 `&str` 一定不会 panic。
        let digits = &self.text[start..end];
        self.pos = end;
        u16::from_str_radix(digits, 16)
            .map_err(|_| self.error_at(start, "\\u 转义数值非法"))
    }

    /// 解析数组。
    fn parse_array(&mut self) -> Result<Value, ParseError> {
        self.enter()?;
        self.pos += 1;
        let mut values = Vec::new();
        self.skip_whitespace();
        if self.byte() == Some(b']') {
            self.pos += 1;
            self.depth -= 1;
            return Ok(Value::Array(values));
        }
        loop {
            values.push(self.parse_value()?);
            self.skip_whitespace();
            match self.byte() {
                Some(b',') => {
                    self.pos += 1;
                    self.skip_whitespace();
                    if self.byte() == Some(b']') {
                        return Err(self.error("数组不允许尾随逗号"));
                    }
                }
                Some(b']') => {
                    self.pos += 1;
                    break;
                }
                _ => return Err(self.error("数组缺少逗号或右方括号")),
            }
        }
        self.depth -= 1;
        Ok(Value::Array(values))
    }

    /// 解析对象，键按出现顺序保存。
    fn parse_object(&mut self) -> Result<Value, ParseError> {
        self.enter()?;
        self.pos += 1;
        let mut entries = Vec::new();
        self.skip_whitespace();
        if self.byte() == Some(b'}') {
            self.pos += 1;
            self.depth -= 1;
            return Ok(Value::Object(entries));
        }
        loop {
            if self.byte() != Some(b'"') {
                return Err(self.error("对象的键必须是双引号字符串"));
            }
            let key = self.parse_string()?;
            self.skip_whitespace();
            if self.byte() != Some(b':') {
                return Err(self.error("对象的键后面必须有冒号"));
            }
            self.pos += 1;
            self.skip_whitespace();
            let value = self.parse_value()?;
            entries.push((key, value));
            self.skip_whitespace();
            match self.byte() {
                Some(b',') => {
                    self.pos += 1;
                    self.skip_whitespace();
                    if self.byte() == Some(b'}') {
                        return Err(self.error("对象不允许尾随逗号"));
                    }
                }
                Some(b'}') => {
                    self.pos += 1;
                    break;
                }
                _ => return Err(self.error("对象缺少逗号或右花括号")),
            }
        }
        self.depth -= 1;
        Ok(Value::Object(entries))
    }

    /// 解析数字：整数与浮点分开，`-0` 归整数。
    fn parse_number(&mut self) -> Result<Value, ParseError> {
        let start = self.pos;
        let mut is_float = false;
        if self.byte() == Some(b'-') {
            self.pos += 1;
        }
        match self.byte() {
            Some(b'0') => {
                self.pos += 1;
                if self.byte().is_some_and(|byte| byte.is_ascii_digit()) {
                    return Err(self.error_at(start, "数字不允许前导零"));
                }
            }
            Some(b'1'..=b'9') => self.consume_digits(),
            _ => return Err(self.error_at(start, "数字字面量非法")),
        }
        if self.byte() == Some(b'.') {
            is_float = true;
            self.pos += 1;
            if !self.byte().is_some_and(|byte| byte.is_ascii_digit()) {
                return Err(self.error("小数点后必须至少有一位数字"));
            }
            self.consume_digits();
        }
        if matches!(self.byte(), Some(b'e' | b'E')) {
            is_float = true;
            self.pos += 1;
            if matches!(self.byte(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            if !self.byte().is_some_and(|byte| byte.is_ascii_digit()) {
                return Err(self.error("指数部分必须至少有一位数字"));
            }
            self.consume_digits();
        }
        let literal = &self.text[start..self.pos];
        if !is_float {
            if let Ok(value) = literal.parse::<i64>() {
                return Ok(Value::Int(value));
            }
        }
        // 超出 i64 的整数按浮点保留精度：JSON 允许任意精度，Value 只提供 i64 / f64 两档。
        literal
            .parse::<f64>()
            .map(Value::Float)
            .map_err(|_| self.error_at(start, "数字超出可表达范围"))
    }

    /// 消费连续的数字字符。
    fn consume_digits(&mut self) {
        while self.byte().is_some_and(|byte| byte.is_ascii_digit()) {
            self.pos += 1;
        }
    }
}
