#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! URL 解析：WHATWG URL 标准的一个**子集**。
//!
//! # 支持的子集边界
//!
//! 支持：协议（scheme）、用户信息（userinfo）、主机（host）、端口（port）、
//! 路径（path）、查询（query）、片段（fragment）；绝对 URL 与相对 URL 解析；
//! 百分号编码与解码；默认端口；`file:` URL 的跨平台路径往返。
//!
//! **不支持**（v1 明确拒绝或按简化规则处理）：
//!
//! - 国际化域名（IDNA / Punycode）：主机名里有非 ASCII 字符时直接返回
//!   [`UrlError::NonAsciiHost`]，不做转写。
//! - 路径里的 `\` 转义：`file:` 之外的协议不做反斜杠归一。
//! - 端口以外的「特殊端口」限制、空白字符的百分号编码归一（WHATWG 会把
//!   路径里的制表符与换行删掉，这里只做首尾空白裁剪）。
//! - 公共后缀列表（PSL）：域名的合法性不查 PSL。
//!
//! # 与 WHATWG 的差异
//!
//! 相对解析遵循 WHATWG 的「相对状态」规则：`..`、`.`、`//host/path`、空路径、
//! 空查询、纯片段等情形都按标准处理；点段消解使用 RFC 3986 的
//! `remove_dot_segments` 算法。

use std::borrow::Cow;
use std::fmt;
use std::path::{Path, PathBuf};

/// URL 解析失败的原因。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UrlError {
    /// 不是一个绝对 URL：缺少协议。
    MissingScheme,
    /// 协议名非法。
    InvalidScheme(String),
    /// 主机名非法。
    InvalidHost(String),
    /// 端口号非法（不是数字，或超出 0..=65535）。
    InvalidPort(String),
    /// 主机名里有非 ASCII 字符：v1 不支持国际化域名。
    NonAsciiHost(String),
    /// URL 里出现了不允许出现的字符。
    InvalidCharacter(char),
    /// 相对 URL 没有可用的基准。
    NoBase,
    /// `file:` URL 里没有可用的路径。
    MissingFilePath,
    /// 路径不是绝对路径，不能转换成 `file:` URL。
    RelativeFilePath,
}

impl fmt::Display for UrlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingScheme => write!(f, "不是绝对 URL：缺少协议"),
            Self::InvalidScheme(scheme) => write!(f, "协议名非法：{scheme}"),
            Self::InvalidHost(host) => write!(f, "主机名非法：{host}"),
            Self::InvalidPort(port) => write!(f, "端口号非法：{port}"),
            Self::NonAsciiHost(host) => {
                write!(f, "暂不支持国际化域名：主机名 {host} 里含有非 ASCII 字符")
            }
            Self::InvalidCharacter(ch) => write!(f, "URL 里出现了不允许的字符：{ch}"),
            Self::NoBase => write!(f, "相对 URL 没有基准地址"),
            Self::MissingFilePath => write!(f, "file URL 里没有路径"),
            Self::RelativeFilePath => write!(f, "只有绝对路径才能转换成 file URL"),
        }
    }
}

impl std::error::Error for UrlError {}

/// 百分号编码要处理的字符集合。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EncodeSet {
    /// 路径：查询集合再加上 `?`、`` ` ``、`{`、`}`。
    Path,
    /// 查询：C0 控制符、空格、`"`、`#`、`<`、`>`。
    Query,
    /// 片段：C0 控制符、空格、`"`、`<`、`>`、`` ` ``。
    Fragment,
    /// 用户信息：路径集合再加上 `/`、`:`、`;`、`=`、`@`、`[`、`\`、`]`、`^`、`|`。
    Userinfo,
}

/// 一个解析好的 URL。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Url {
    /// 协议名（小写，不含冒号）。
    pub scheme: String,
    /// 用户名（已百分号解码）。
    pub username: String,
    /// 密码（已百分号解码）；没有密码时为 `None`。
    pub password: Option<String>,
    /// 主机名（小写，不含方括号；IPv6 的方括号已去掉）。
    pub host: String,
    /// 显式写出的端口号；没有写、或写的是协议默认端口时为 `None`。
    pub port: Option<u16>,
    /// 路径（保持百分号编码的原样）。
    pub path: String,
    /// 查询串（不含 `?`，保持百分号编码的原样）。
    pub query: Option<String>,
    /// 片段（不含 `#`，保持百分号编码的原样）。
    pub fragment: Option<String>,
    /// 原始串里有没有 `//` 这一段 authority。
    pub has_authority: bool,
}

impl Url {
    /// 协议的默认端口。
    ///
    /// 没有默认端口的协议返回 `None`。
    pub fn default_port(scheme: &str) -> Option<u16> {
        match scheme {
            "http" | "ws" => Some(80),
            "https" | "wss" => Some(443),
            "ftp" => Some(21),
            _ => None,
        }
    }

    /// 实际使用的端口：显式端口优先，否则用协议默认端口。
    pub fn effective_port(&self) -> Option<u16> {
        self.port.or_else(|| Url::default_port(&self.scheme))
    }

    /// 主机与端口，供 `Host:` 头使用。
    ///
    /// IPv6 主机名会带上方括号；没有端口时只有主机名。
    pub fn host_port(&self) -> String {
        let mut out = if self.host.contains(':') {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        };
        if let Some(port) = self.port {
            out.push(':');
            out.push_str(&port.to_string());
        }
        out
    }

    /// 请求行里用的路径加查询。
    pub fn path_and_query(&self) -> String {
        let mut out = if self.path.is_empty() { "/".to_string() } else { self.path.clone() };
        if let Some(query) = &self.query {
            out.push('?');
            out.push_str(query);
        }
        out
    }

    /// 是不是安全上下文（`https` 或 `wss`）。
    pub fn is_secure(&self) -> bool {
        self.scheme == "https" || self.scheme == "wss"
    }

    /// 路径的百分号解码结果。
    pub fn decoded_path(&self) -> String {
        percent_decode(&self.path)
    }

    /// 把 `file:` URL 变成本地路径。
    ///
    /// 跨平台口径：
    ///
    /// - `file:///C:/dir/a.html`（Windows 盘符）→ `C:/dir/a.html`；
    /// - `file:///home/x.html`（POSIX 绝对路径）→ `/home/x.html`；
    /// - `file://localhost/home/x.html` 里的 `localhost` 按 WHATWG 当成空主机，
    ///   结果与上一行相同；
    /// - 带远程主机的 `file://server/share` v1 不支持（返回 `None`）。
    ///
    /// 路径里保留百分号编码的字符会被解码。
    pub fn file_path(&self) -> Option<PathBuf> {
        if self.scheme != "file" {
            return None;
        }
        if !self.host.is_empty() {
            return None;
        }
        let path = percent_decode(&self.path);
        if is_windows_drive_path(&path) {
            // 去掉盘符前面那个多出来的斜杠：C:/dir/a.html。
            return Some(PathBuf::from(&path[1..]));
        }
        Some(PathBuf::from(path))
    }

    /// 把本地路径变成 `file:` URL。
    ///
    /// 跨平台口径：
    ///
    /// - 形如 `C:/dir/a.html` 的 Windows 盘符路径 → `file:///C:/dir/a.html`；
    /// - POSIX 绝对路径 `/home/x.html` → `file:///home/x.html`；
    /// - 反斜杠只在「看起来是 Windows 盘符路径」时才换成斜杠，
    ///   因为在 POSIX 上反斜杠是合法的文件名字符，不能乱动。
    ///
    /// 相对路径会被拒绝（`file:` URL 只能表示绝对路径）。
    pub fn from_file_path(path: &Path) -> Result<Url, UrlError> {
        let raw = path.to_string_lossy().into_owned();
        let is_drive = looks_like_windows_drive(&raw);
        let normalized = if is_drive { raw.replace('\\', "/") } else { raw };
        if !is_drive && !normalized.starts_with('/') {
            return Err(UrlError::RelativeFilePath);
        }
        let trimmed = normalized.trim_start_matches('/');
        Ok(Url {
            scheme: "file".to_string(),
            username: String::new(),
            password: None,
            host: String::new(),
            port: None,
            path: format!("/{}", percent_encode(trimmed, EncodeSet::Path)),
            query: None,
            fragment: None,
            has_authority: true,
        })
    }
}

impl fmt::Display for Url {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:", self.scheme)?;
        if self.has_authority {
            f.write_str("//")?;
            if !self.username.is_empty() || self.password.is_some() {
                write!(f, "{}", percent_encode(&self.username, EncodeSet::Userinfo))?;
                if let Some(password) = &self.password {
                    write!(f, ":{}", percent_encode(password, EncodeSet::Userinfo))?;
                }
                f.write_str("@")?;
            }
            if self.host.contains(':') {
                write!(f, "[{}]", self.host)?;
            } else {
                f.write_str(&self.host)?;
            }
            if let Some(port) = self.port {
                write!(f, ":{port}")?;
            }
        }
        f.write_str(&self.path)?;
        if let Some(query) = &self.query {
            write!(f, "?{query}")?;
        }
        if let Some(fragment) = &self.fragment {
            write!(f, "#{fragment}")?;
        }
        Ok(())
    }
}

/// 解析一个绝对 URL。
pub fn parse(input: &str) -> Result<Url, UrlError> {
    let parts = parse_parts(input, None)?;
    let scheme = parts.scheme.clone().ok_or(UrlError::MissingScheme)?;
    build(scheme, parts)
}

/// 以 `base` 为基准解析一个相对 URL。
///
/// 遵循 WHATWG 的相对解析规则：能识别绝对 URL、协议相对 URL（`//host/path`）、
/// 根相对路径（`/path`）、纯查询（`?a=b`）、纯片段（`#frag`）与普通相对路径。
pub fn resolve_relative(base: &Url, reference: &str) -> Result<Url, UrlError> {
    let text = trim_control_and_space(reference);
    if text.is_empty() {
        let mut out = base.clone();
        out.fragment = None;
        return Ok(out);
    }
    // 带协议的引用是绝对 URL。
    if split_scheme(text).is_some() {
        return parse(text);
    }
    let parts = parse_parts(text, Some(is_special(&base.scheme)))?;
    let special = is_special(&base.scheme);
    let mut out = base.clone();

    // 协议相对 URL：//host/path，协议沿用基准。
    if parts.has_authority {
        out.username = parts.username;
        out.password = parts.password;
        out.host = parts.host;
        out.port = parts.port;
        out.has_authority = true;
        out.path = normalize_path(&parts.path, special);
        out.query = parts.query;
        out.fragment = parts.fragment;
        return Ok(out);
    }

    // 纯片段：路径与查询都沿用基准。
    if text.starts_with('#') {
        out.fragment = parts.fragment;
        return Ok(out);
    }
    // 纯查询：路径沿用基准。
    if text.starts_with('?') {
        out.query = parts.query;
        out.fragment = parts.fragment;
        return Ok(out);
    }
    // 普通相对路径。
    if parts.path.is_empty() {
        out.path = base.path.clone();
        out.query = base.query.clone();
    } else if parts.path.starts_with('/') {
        // 根相对路径：基准的路径整段丢掉。
        out.path = normalize_path(&parts.path, special);
        // 引用里带了 '?' 就用它自己的查询，否则沿用基准的。
        out.query = if text.contains('?') { parts.query } else { base.query.clone() };
    } else {
        out.path = normalize_path(&merge_paths(&base.path, &parts.path), special);
        // 引用里带了 '?' 就用它自己的查询，否则沿用基准的。
        out.query = if text.contains('?') { parts.query } else { base.query.clone() };
    }
    out.fragment = parts.fragment;
    Ok(out)
}

/// 百分号编码。
///
/// 非 ASCII 字符一律按 UTF-8 编码后逐字节转成 `%XX`。
pub fn percent_encode(input: &str, set: EncodeSet) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        if should_encode(ch, set) {
            let mut buffer = [0u8; 4];
            for byte in ch.encode_utf8(&mut buffer).as_bytes() {
                out.push('%');
                out.push(hex_digit(byte >> 4));
                out.push(hex_digit(byte & 0x0f));
            }
        } else {
            out.push(ch);
        }
    }
    out
}

/// 百分号解码成字节序列。
///
/// 不是合法 `%XX` 的地方按原样保留（不报错），这与浏览器实际行为一致。
pub fn percent_decode_bytes(input: &str) -> Vec<u8> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0usize;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            if let (Some(high), Some(low)) = (hex_value(bytes[index + 1]), hex_value(bytes[index + 2])) {
                out.push(high * 16 + low);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    out
}

/// 百分号解码成字符串。
///
/// 结果不是合法 UTF-8 时用替换字符（U+FFFD）兜底。
pub fn percent_decode(input: &str) -> String {
    String::from_utf8_lossy(&percent_decode_bytes(input)).into_owned()
}

/// URL 的各个组成部分（解析中间结果）。
struct Parts {
    scheme: Option<String>,
    has_authority: bool,
    username: String,
    password: Option<String>,
    host: String,
    port: Option<u16>,
    path: String,
    query: Option<String>,
    fragment: Option<String>,
}

/// 解析 URL 的各个部分（不要求有协议）。
///
/// `special_hint` 是「这个 URL 是不是特殊协议」的提示：
/// `None` 表示按协议名判断，`Some(true)` 用于相对解析（此时协议来自基准 URL）。
fn parse_parts(input: &str, special_hint: Option<bool>) -> Result<Parts, UrlError> {
    let text = trim_control_and_space(input);
    let (scheme, rest) = match split_scheme(text) {
        Some((scheme, rest)) => (Some(scheme), rest),
        None => (None, text),
    };
    let special = special_hint.unwrap_or_else(|| scheme.as_deref().map(is_special).unwrap_or(false));
    // 特殊协议里反斜杠等价于斜杠（WHATWG 的特殊协议规则）。
    let rest: Cow<str> = if special {
        Cow::Owned(rest.replace('\\', "/"))
    } else {
        Cow::Borrowed(rest)
    };
    let rest = rest.as_ref();

    let (authority, rest) = if let Some(after) = rest.strip_prefix("//") {
        match after.find(['/', '?', '#']) {
            Some(index) => (Some(&after[..index]), &after[index..]),
            None => (Some(after), ""),
        }
    } else {
        (None, rest)
    };

    let (before_fragment, fragment) = match rest.find('#') {
        Some(index) => (&rest[..index], Some(rest[index + 1..].to_string())),
        None => (rest, None),
    };
    let (path, query) = match before_fragment.find('?') {
        Some(index) => (&before_fragment[..index], Some(before_fragment[index + 1..].to_string())),
        None => (before_fragment, None),
    };

    let (username, password, host, port) = match authority {
        Some(text) => parse_authority(text)?,
        None => (String::new(), None, String::new(), None),
    };

    Ok(Parts {
        scheme,
        has_authority: authority.is_some(),
        username,
        password,
        host,
        port,
        path: path.to_string(),
        query,
        fragment,
    })
}

/// 由解析结果拼出一个完整的 URL，并按协议做归一。
fn build(scheme: String, mut parts: Parts) -> Result<Url, UrlError> {
    let special = is_special(&scheme);
    if special && scheme != "file" && !parts.has_authority {
        return Err(UrlError::InvalidHost(String::new()));
    }
    if scheme == "file" && parts.host.eq_ignore_ascii_case("localhost") {
        parts.host.clear();
    }
    let mut path = parts.path;
    if special {
        path = path.replace('\\', "/");
        if parts.has_authority && !path.starts_with('/') {
            path.insert(0, '/');
        }
        if path.is_empty() {
            path.push('/');
        }
        path = remove_dot_segments(&path);
    }
    // 显式写出的默认端口按 WHATWG 的做法丢掉。
    if parts.port.is_some() && parts.port == Url::default_port(&scheme) {
        parts.port = None;
    }
    Ok(Url {
        scheme,
        username: parts.username,
        password: parts.password,
        host: parts.host,
        port: parts.port,
        path,
        query: parts.query,
        fragment: parts.fragment,
        has_authority: parts.has_authority,
    })
}

/// 解析 authority：`[userinfo@]host[:port]`。
fn parse_authority(
    authority: &str,
) -> Result<(String, Option<String>, String, Option<u16>), UrlError> {
    // 用户信息以最后一个 '@' 为界。
    let (userinfo, host_port) = match authority.rfind('@') {
        Some(index) => (Some(&authority[..index]), &authority[index + 1..]),
        None => (None, authority),
    };
    let (username, password) = match userinfo {
        Some(text) => match text.find(':') {
            Some(index) => (
                percent_decode(&text[..index]),
                Some(percent_decode(&text[index + 1..])),
            ),
            None => (percent_decode(text), None),
        },
        None => (String::new(), None),
    };

    let (host, port_text, is_ipv6) = if let Some(stripped) = host_port.strip_prefix('[') {
        // IPv6 字面量：[::1]:8080
        let end = stripped.find(']').ok_or_else(|| UrlError::InvalidHost(host_port.to_string()))?;
        let host = &stripped[..end];
        let rest = &stripped[end + 1..];
        let port_text = match rest.strip_prefix(':') {
            Some(text) => Some(text),
            None if rest.is_empty() => None,
            None => return Err(UrlError::InvalidHost(host_port.to_string())),
        };
        (host.to_string(), port_text, true)
    } else {
        match host_port.rfind(':') {
            Some(index) => (host_port[..index].to_string(), Some(&host_port[index + 1..]), false),
            None => (host_port.to_string(), None, false),
        }
    };

    let host = normalize_host(&host, is_ipv6)?;
    let port = match port_text {
        Some("") => None,
        Some(text) => {
            let value: u32 = text.parse().map_err(|_| UrlError::InvalidPort(text.to_string()))?;
            if value > u32::from(u16::MAX) {
                return Err(UrlError::InvalidPort(text.to_string()));
            }
            Some(value as u16)
        }
        None => None,
    };
    Ok((username, password, host, port))
}

/// 主机名归一：小写、百分号解码、拒绝非法字符。
///
/// IPv6 字面量（`[::1]`）里允许出现冒号，所以单独放宽。
fn normalize_host(host: &str, is_ipv6: bool) -> Result<String, UrlError> {
    let decoded = percent_decode(host);
    if !decoded.is_ascii() {
        return Err(UrlError::NonAsciiHost(decoded));
    }
    for ch in decoded.chars() {
        let forbidden = if is_ipv6 {
            matches!(ch, '\0' | '\t' | '\n' | '\r' | ' ' | '#' | '/' | '<' | '>' | '?' | '@' | '[' | '\\' | ']' | '^' | '|')
        } else {
            matches!(
                ch,
                '\0' | '\t' | '\n' | '\r' | ' ' | '#' | '/' | ':' | '<' | '>' | '?' | '@' | '[' | '\\' | ']' | '^' | '|'
            )
        };
        if forbidden {
            return Err(UrlError::InvalidHost(decoded));
        }
    }
    Ok(decoded.to_ascii_lowercase())
}

/// 拆出协议名（如果有）。
fn split_scheme(input: &str) -> Option<(String, &str)> {
    let bytes = input.as_bytes();
    for (index, &byte) in bytes.iter().enumerate() {
        match byte {
            b':' => {
                if index == 0 {
                    return None;
                }
                let scheme = &input[..index];
                if !is_valid_scheme(scheme) {
                    return None;
                }
                return Some((scheme.to_ascii_lowercase(), &input[index + 1..]));
            }
            b'/' | b'?' | b'#' => return None,
            _ => {}
        }
    }
    None
}

/// 协议名是否合法：字母开头，后面是字母数字或 `+` `-` `.`。
fn is_valid_scheme(scheme: &str) -> bool {
    let mut chars = scheme.chars();
    match chars.next() {
        Some(first) if first.is_ascii_alphabetic() => {}
        _ => return false,
    }
    chars.all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '+' | '-' | '.'))
}

/// 是不是「特殊协议」：这些协议的主机与路径有额外的归一规则。
fn is_special(scheme: &str) -> bool {
    matches!(scheme, "http" | "https" | "ws" | "wss" | "ftp" | "file")
}

/// 归一路径：特殊协议下去点段、补前导斜杠。
fn normalize_path(path: &str, special: bool) -> String {
    if !special {
        return path.to_string();
    }
    let mut path = path.replace('\\', "/");
    if !path.starts_with('/') {
        path.insert(0, '/');
    }
    if path.is_empty() {
        path.push('/');
    }
    remove_dot_segments(&path)
}

/// 合并基准路径与相对路径（WHATWG 的 path state）。
fn merge_paths(base: &str, relative: &str) -> String {
    if base.is_empty() {
        return relative.to_string();
    }
    match base.rfind('/') {
        Some(index) => format!("{}{}", &base[..=index], relative),
        None => relative.to_string(),
    }
}

/// RFC 3986 的 `remove_dot_segments`。
fn remove_dot_segments(path: &str) -> String {
    let mut input = path;
    let mut output = String::new();
    while !input.is_empty() {
        if input.starts_with("../") || input.starts_with("./") {
            // 去掉 "../" 或 "./" 前缀。
            input = &input[3..];
        } else if input.starts_with("/./") {
            // 把 "/./" 换成 "/"。
            input = &input[2..];
        } else if input.starts_with("/../") {
            // 把 "/../" 换成 "/"，并去掉输出里的最后一段。
            input = &input[3..];
            pop_last_segment(&mut output);
        } else if input == "/." {
            input = "/";
        } else if input == "/.." {
            input = "/";
            pop_last_segment(&mut output);
        } else if input == "." || input == ".." {
            input = "";
        } else {
            // 把第一个路径段（含开头的斜杠）挪到输出里。
            let start = usize::from(input.starts_with('/'));
            let end = match input[start..].find('/') {
                Some(index) => start + index,
                None => input.len(),
            };
            output.push_str(&input[..end]);
            input = &input[end..];
        }
    }
    output
}

/// 去掉输出里最后一段路径。
fn pop_last_segment(output: &mut String) {
    match output.rfind('/') {
        Some(index) => output.truncate(index),
        None => output.clear(),
    }
}

/// 去掉首尾的 C0 控制符与空格。
fn trim_control_and_space(input: &str) -> &str {
    input.trim_matches(|ch: char| ch <= ' ')
}

/// 这个字符在给定集合里是否要百分号编码。
fn should_encode(ch: char, set: EncodeSet) -> bool {
    let code = ch as u32;
    if code <= 0x1f || code > 0x7e {
        return true;
    }
    match set {
        EncodeSet::Query => matches!(ch, ' ' | '"' | '#' | '<' | '>'),
        EncodeSet::Fragment => matches!(ch, ' ' | '"' | '<' | '>' | '`'),
        EncodeSet::Path => matches!(ch, ' ' | '"' | '#' | '<' | '>' | '?' | '`' | '{' | '}'),
        EncodeSet::Userinfo => matches!(
            ch,
            ' ' | '"' | '#' | '<' | '>' | '?' | '`' | '{' | '}' | '/' | ':' | ';' | '=' | '@' | '[' | '\\' | ']' | '^' | '|'
        ),
    }
}

/// 十六进制数字的大写形式。
fn hex_digit(value: u8) -> char {
    let digit = char::from_digit(u32::from(value), 16).expect("0..=15 一定是合法的十六进制数字");
    if value < 10 { digit } else { digit.to_ascii_uppercase() }
}

/// 十六进制字符的值。
fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// 路径是不是 Windows 盘符形式（`/C:/...`）。
fn is_windows_drive_path(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() >= 2
        && bytes[0] == b'/'
        && bytes[1].is_ascii_alphabetic()
        && bytes.get(2) == Some(&b':')
}

/// 字符串是不是 Windows 盘符形式（`C:/...` 或 `C:\...`）。
fn looks_like_windows_drive(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(text: &str) -> Url {
        parse(text).unwrap_or_else(|e| panic!("{text} 应当能解析：{e}"))
    }

    #[test]
    fn parses_absolute_http_url() {
        let parsed = url("http://example.com/path?query#frag");
        assert_eq!(parsed.scheme, "http");
        assert_eq!(parsed.host, "example.com");
        assert_eq!(parsed.port, None);
        assert_eq!(parsed.path, "/path");
        assert_eq!(parsed.query.as_deref(), Some("query"));
        assert_eq!(parsed.fragment.as_deref(), Some("frag"));
        assert!(parsed.has_authority);
    }

    #[test]
    fn scheme_is_lowercased() {
        assert_eq!(url("HTTP://Example.COM/").scheme, "http");
        assert_eq!(url("HTTP://Example.COM/").host, "example.com");
    }

    #[test]
    fn parses_port() {
        assert_eq!(url("http://example.com:8080/").port, Some(8080));
    }

    #[test]
    fn default_port_is_dropped() {
        assert_eq!(url("http://example.com:80/").port, None);
        assert_eq!(url("https://example.com:443/").port, None);
        assert_eq!(url("http://example.com:80/").effective_port(), Some(80));
        assert_eq!(url("https://example.com/").effective_port(), Some(443));
    }

    #[test]
    fn parses_userinfo() {
        let parsed = url("http://user:pass@example.com/");
        assert_eq!(parsed.username, "user");
        assert_eq!(parsed.password.as_deref(), Some("pass"));
        assert_eq!(parsed.host, "example.com");
    }

    #[test]
    fn parses_ipv6_host() {
        let parsed = url("http://[::1]:8080/x");
        assert_eq!(parsed.host, "::1");
        assert_eq!(parsed.port, Some(8080));
        assert_eq!(parsed.to_string(), "http://[::1]:8080/x");
    }

    #[test]
    fn rejects_non_ascii_host() {
        let error = parse("http://例え.テスト/").unwrap_err();
        assert!(matches!(error, UrlError::NonAsciiHost(_)));
        assert!(error.to_string().contains("暂不支持国际化域名"));
    }

    #[test]
    fn rejects_missing_scheme() {
        assert_eq!(parse("example.com/x"), Err(UrlError::MissingScheme));
        assert_eq!(parse("//example.com/x"), Err(UrlError::MissingScheme));
    }

    #[test]
    fn rejects_invalid_port() {
        assert!(matches!(parse("http://example.com:abc/"), Err(UrlError::InvalidPort(_))));
        assert!(matches!(parse("http://example.com:99999/"), Err(UrlError::InvalidPort(_))));
    }

    #[test]
    fn empty_path_becomes_slash() {
        assert_eq!(url("http://example.com").path, "/");
        assert_eq!(url("http://example.com?q=1").path, "/");
    }

    #[test]
    fn removes_dot_segments() {
        assert_eq!(url("http://example.com/a/b/../c").path, "/a/c");
        assert_eq!(url("http://example.com/a/./b").path, "/a/b");
        assert_eq!(url("http://example.com/a/b/..").path, "/a/");
        assert_eq!(url("http://example.com/../../x").path, "/x");
    }

    #[test]
    fn keeps_path_for_non_special_scheme() {
        let parsed = url("mailto:someone@example.com");
        assert_eq!(parsed.scheme, "mailto");
        assert_eq!(parsed.path, "someone@example.com");
        assert!(!parsed.has_authority);
    }

    #[test]
    fn percent_decoding_works() {
        assert_eq!(percent_decode("a%20b"), "a b");
        assert_eq!(percent_decode("%E7%83%9B%E9%BE%99"), "烛龙");
        assert_eq!(percent_decode("100%"), "100%");
        assert_eq!(percent_decode("%zz"), "%zz");
    }

    #[test]
    fn percent_encoding_uses_the_right_set() {
        assert_eq!(percent_encode("a b", EncodeSet::Path), "a%20b");
        assert_eq!(percent_encode("a b", EncodeSet::Query), "a%20b");
        assert_eq!(percent_encode("a#b", EncodeSet::Query), "a%23b");
        // 片段里的 '#' 是分隔符，不需要编码。
        assert_eq!(percent_encode("a#b", EncodeSet::Fragment), "a#b");
        assert_eq!(percent_encode("a/b", EncodeSet::Path), "a/b");
        assert_eq!(percent_encode("a/b", EncodeSet::Userinfo), "a%2Fb");
        assert_eq!(percent_encode("中", EncodeSet::Path), "%E4%B8%AD");
    }

    #[test]
    fn resolves_relative_path() {
        let base = url("http://example.com/a/b/c");
        let resolved = resolve_relative(&base, "d").unwrap();
        assert_eq!(resolved.to_string(), "http://example.com/a/b/d");
    }

    #[test]
    fn resolves_root_relative_path() {
        let base = url("http://example.com/a/b/c");
        let resolved = resolve_relative(&base, "/x").unwrap();
        assert_eq!(resolved.to_string(), "http://example.com/x");
    }

    #[test]
    fn resolves_protocol_relative_url() {
        let base = url("http://example.com/a/b");
        let resolved = resolve_relative(&base, "//other.com/x").unwrap();
        assert_eq!(resolved.to_string(), "http://other.com/x");
    }

    #[test]
    fn resolves_query_only_reference() {
        let base = url("http://example.com/a?old=1");
        let resolved = resolve_relative(&base, "?new=2").unwrap();
        assert_eq!(resolved.to_string(), "http://example.com/a?new=2");
    }

    #[test]
    fn resolves_fragment_only_reference() {
        let base = url("http://example.com/a?x=1");
        let resolved = resolve_relative(&base, "#top").unwrap();
        assert_eq!(resolved.to_string(), "http://example.com/a?x=1#top");
    }

    #[test]
    fn resolves_empty_reference() {
        let base = url("http://example.com/a#top");
        let resolved = resolve_relative(&base, "").unwrap();
        assert_eq!(resolved.to_string(), "http://example.com/a");
    }

    #[test]
    fn relative_resolution_handles_dot_segments() {
        let base = url("http://example.com/a/b/c");
        let resolved = resolve_relative(&base, "../d").unwrap();
        assert_eq!(resolved.to_string(), "http://example.com/a/d");
        let resolved = resolve_relative(&base, "./d").unwrap();
        assert_eq!(resolved.to_string(), "http://example.com/a/b/d");
    }

    #[test]
    fn relative_resolution_keeps_base_query_when_reference_has_none() {
        let base = url("http://example.com/a?x=1");
        // "/a" 是一个「文件」，所以基准目录是根目录，合并结果是 "/b"。
        let resolved = resolve_relative(&base, "b").unwrap();
        assert_eq!(resolved.to_string(), "http://example.com/b?x=1");
    }

    #[test]
    fn relative_resolution_uses_reference_query_when_present() {
        let base = url("http://example.com/a/b?x=1");
        // "/a/b" 是一个「文件」，基准目录是 "/a/"。
        let resolved = resolve_relative(&base, "c?y=2").unwrap();
        assert_eq!(resolved.to_string(), "http://example.com/a/c?y=2");
    }

    #[test]
    fn file_url_round_trips_on_windows_style_path() {
        let parsed = url("file:///C:/path/to.html");
        assert_eq!(parsed.scheme, "file");
        assert_eq!(parsed.host, "");
        assert_eq!(parsed.path, "/C:/path/to.html");
        let path = parsed.file_path().expect("应当能换成本地路径");
        assert_eq!(path, PathBuf::from("C:/path/to.html"));
        let again = Url::from_file_path(&path).unwrap();
        assert_eq!(again.to_string(), "file:///C:/path/to.html");
    }

    #[test]
    fn file_url_round_trips_on_posix_style_path() {
        let parsed = url("file:///home/x.html");
        assert_eq!(parsed.path, "/home/x.html");
        let path = parsed.file_path().expect("应当能换成本地路径");
        assert_eq!(path, PathBuf::from("/home/x.html"));
        let again = Url::from_file_path(&path).unwrap();
        assert_eq!(again.to_string(), "file:///home/x.html");
    }

    #[test]
    fn file_url_treats_localhost_as_empty_host() {
        let parsed = url("file://localhost/home/x.html");
        assert_eq!(parsed.host, "");
        assert_eq!(parsed.file_path(), Some(PathBuf::from("/home/x.html")));
    }

    #[test]
    fn file_url_rejects_relative_path() {
        assert_eq!(Url::from_file_path(Path::new("a/b.html")), Err(UrlError::RelativeFilePath));
    }

    #[test]
    fn file_url_with_remote_host_is_not_converted() {
        let parsed = url("file://server/share/a.html");
        assert_eq!(parsed.file_path(), None);
    }

    #[test]
    fn path_and_query_joins_correctly() {
        assert_eq!(url("http://example.com/a?b=1").path_and_query(), "/a?b=1");
        assert_eq!(url("http://example.com").path_and_query(), "/");
        assert_eq!(url("http://example.com?b=1").path_and_query(), "/?b=1");
    }

    #[test]
    fn host_port_joins_correctly() {
        assert_eq!(url("http://example.com/").host_port(), "example.com");
        assert_eq!(url("http://example.com:8080/").host_port(), "example.com:8080");
        assert_eq!(url("http://[::1]:8080/").host_port(), "[::1]:8080");
    }

    #[test]
    fn secure_scheme_is_detected() {
        assert!(url("https://example.com/").is_secure());
        assert!(!url("http://example.com/").is_secure());
    }

    #[test]
    fn display_round_trips() {
        for text in [
            "http://example.com/",
            "http://example.com/a/b?c=d#e",
            "https://user@example.com:8443/x",
            "file:///home/x.html",
            "mailto:someone@example.com",
        ] {
            assert_eq!(url(text).to_string(), text);
        }
    }

    #[test]
    fn trims_surrounding_whitespace() {
        assert_eq!(url("  http://example.com/  ").to_string(), "http://example.com/");
    }

    #[test]
    fn keeps_query_and_fragment_separate() {
        let parsed = url("http://example.com/p?a=1&b=2#frag");
        assert_eq!(parsed.query.as_deref(), Some("a=1&b=2"));
        assert_eq!(parsed.fragment.as_deref(), Some("frag"));
    }

    #[test]
    fn empty_query_is_preserved() {
        let parsed = url("http://example.com/p?");
        assert_eq!(parsed.query.as_deref(), Some(""));
    }

    #[test]
    fn http_without_host_is_rejected() {
        assert!(matches!(parse("http:/x"), Err(UrlError::InvalidHost(_))));
    }

    #[test]
    fn special_scheme_accepts_backslash_as_slash() {
        assert_eq!(url("http://example.com\\a\\b").path, "/a/b");
    }

    #[test]
    fn fragment_is_kept_in_absolute_url() {
        assert_eq!(url("http://example.com/#top").fragment.as_deref(), Some("top"));
    }

    #[test]
    fn decoded_path_is_available() {
        assert_eq!(url("http://example.com/a%20b").decoded_path(), "/a b");
    }
}
