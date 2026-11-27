#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! 路径、`file:` URL 与数据目录的跨平台处理（**平台抽象层，零 unsafe**）。
//!
//! # 为什么放在平台层
//!
//! 「本地路径 ↔ `file:` URL」的转换**必须**知道当前平台的路径形态：
//! Windows 是 `C:\dir\a.html` 与 `\\server\share\a.html`（UNC），
//! POSIX 是 `/home/u/a.html`。这层知识属于平台抽象层，不该漏进内核层
//! （架构 §3.4 的三层分层）。
//!
//! 网络层（`zl-net`）只负责**解析** URL，并把 `scheme` / `host` / `path`
//! 三段分开保存；转换由本模块负责（架构 §7.10 的 P04）。
//!
//! # 三种形态
//!
//! | URL | 本地路径（Windows） | 本地路径（POSIX） |
//! | --- | --- | --- |
//! | `file:///C:/path/to.html` | `C:\path\to.html` | `/C:/path/to.html`（字面路径） |
//! | `file:///home/x.html` | `\home\x.html` | `/home/x.html` |
//! | `file://server/share/a.html` | `\\server\share\a.html` | `//server/share/a.html` |
//!
//! 转换是**按形态识别**的，不看当前跑在哪个平台上，因此三种形态在
//! 任何平台上都能往返一致。
//!
//! # 编码策略
//!
//! 路径段按 RFC 3986 的 `pchar` 集合百分号编码：
//!
//! - **不编码**：unreserved（ASCII 字母数字与 `-`、`.`、`_`、`~`）、
//!   路径分隔符 `/`、`:`、`@`，以及子分隔符 `!` `$` `&` `'` `*` `+`
//!   `,` `;` `=`。
//! - **编码**：空格、中文等非 ASCII 字符，以及 `%`、`#`、`?` 这些
//!   在 URL 里有别的含义的字符。`%` 必须编码，否则「文件名里本来就有 `%`」
//!   会和转义混淆，往返之后就不是同一个路径了。
//!
//! `/` 与盘符分隔符（`C:` 里的冒号）不编码，所以路径的层级结构在 URL 里
//! 仍然看得见。编码之后 `file:` URL 本身才是合法的——空格与中文直接塞进
//! URL 是不合法的。

use std::path::{Path, PathBuf};

/// 路径处理失败的原因。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PathError {
    /// 路径不是绝对路径，不能变成 `file:` URL。
    NotAbsolute(String),
    /// URL 不是 `file:` URL。
    NotFileUrl(String),
    /// URL 里的主机不是本机，也不是 UNC 共享。
    RemoteHost(String),
    /// URL 里没有路径。
    MissingPath,
    /// 找不到数据目录（环境变量都没有）。
    DataDirMissing(String),
}

impl std::fmt::Display for PathError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotAbsolute(path) => write!(f, "只有绝对路径才能转换成 file URL：{path}"),
            Self::NotFileUrl(url) => write!(f, "不是 file URL：{url}"),
            Self::RemoteHost(host) => write!(f, "file URL 里的主机 {host} 是远程主机，本内核不支持"),
            Self::MissingPath => write!(f, "file URL 里没有路径"),
            Self::DataDirMissing(name) => write!(f, "找不到数据目录：环境变量 {name} 没有设置"),
        }
    }
}

impl std::error::Error for PathError {}

/// `file:` URL 的三段信息。
///
/// 与网络层 `zl_net::Url` 的 `scheme` / `host` / `path` 三段一一对应，
/// 转换时不会把它们拼成一个字符串。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileUrlParts {
    /// 协议名，恒为 `file`。
    pub scheme: String,
    /// 主机段：空（本地）或 UNC 服务器名。
    pub host: String,
    /// 路径段（以 `/` 开头，保持百分号编码的原样）。
    pub path: String,
}

/// 把本地路径变成 `file:` URL 的三段信息。
///
/// - 形如 `C:\dir\a.html` 的盘符路径 → `host=""`、`path="/C:/dir/a.html"`；
/// - 形如 `\\server\share\a.html` 的 UNC 路径 → `host="server"`、
///   `path="/share/a.html"`；
/// - 形如 `/home/u/a.html` 的根路径 → `host=""`、`path="/home/u/a.html"`。
///
/// 相对路径会被拒绝（`file:` URL 只能表示绝对路径）。
pub fn path_to_file_url_parts(path: &Path) -> Result<FileUrlParts, PathError> {
    let raw = path.to_string_lossy().into_owned();
    // Windows 上 `Path` 的显示会把 `/` 写成 `\`；统一成 `/` 再判断形态，
    // 这样同一段逻辑在两个平台上都成立。
    let normalized = raw.replace('\\', "/");

    if let Some(drive) = drive_prefix(&normalized) {
        // 盘符路径：C:/dir/a.html → path = "/C:/dir/a.html"
        let rest = &normalized[drive.len()..];
        return Ok(FileUrlParts {
            scheme: "file".to_string(),
            host: String::new(),
            path: percent_encode_path(&format!("/{drive}{rest}")),
        });
    }
    if let Some(rest) = normalized.strip_prefix("//") {
        // UNC：//server/share/a.html → host = "server"，path = "/share/a.html"
        let (host, tail) = match rest.split_once('/') {
            Some((host, tail)) => (host, tail),
            None => (rest, ""),
        };
        if host.is_empty() {
            return Err(PathError::NotAbsolute(raw));
        }
        return Ok(FileUrlParts {
            scheme: "file".to_string(),
            host: host.to_string(),
            path: percent_encode_path(&format!("/{tail}")),
        });
    }
    if normalized.starts_with('/') {
        return Ok(FileUrlParts {
            scheme: "file".to_string(),
            host: String::new(),
            path: percent_encode_path(&normalized),
        });
    }
    Err(PathError::NotAbsolute(raw))
}

/// 把本地路径变成 `file:` URL 字符串。
pub fn path_to_file_url(path: &Path) -> Result<String, PathError> {
    let parts = path_to_file_url_parts(path)?;
    Ok(parts_to_url_string(&parts))
}

/// 把 `file:` URL 的三段信息变成本地路径。
///
/// - `host` 为空或 `localhost` → 本机路径；
/// - `host` 非空 → UNC 路径（`//server/share/...`）；
/// - 路径里的 `.` 与 `..` 会被归一，百分号编码会被解码；
/// - 盘符形态（`/C:/x`）会去掉多出来的那一个斜杠。
pub fn file_url_parts_to_path(parts: &FileUrlParts) -> Result<PathBuf, PathError> {
    if !parts.scheme.eq_ignore_ascii_case("file") {
        return Err(PathError::NotFileUrl(parts.scheme.clone()));
    }
    if parts.path.is_empty() {
        return Err(PathError::MissingPath);
    }
    let decoded = percent_decode(&parts.path);
    let normalized = normalize_path_string(&decoded);

    if parts.host.is_empty() || parts.host.eq_ignore_ascii_case("localhost") {
        // 盘符形态：/C:/dir/a.html → C:/dir/a.html
        if let Some(rest) = normalized.strip_prefix('/') {
            if drive_prefix(rest).is_some() {
                return Ok(PathBuf::from(rest));
            }
        }
        return Ok(PathBuf::from(normalized));
    }
    // UNC：//server/share/a.html
    let tail = normalized.strip_prefix('/').unwrap_or(&normalized);
    Ok(PathBuf::from(format!("//{}/{}", parts.host, tail)))
}

/// 把 `file:` URL 字符串变成本地路径。
///
/// 只解析 `file:` 这一种协议；`http:` 之类的会被拒绝。
pub fn file_url_to_path(url: &str) -> Result<PathBuf, PathError> {
    let parts = parse_file_url(url)?;
    file_url_parts_to_path(&parts)
}

/// 解析 `file:` URL 字符串的三段信息。
pub fn parse_file_url(url: &str) -> Result<FileUrlParts, PathError> {
    let trimmed = url.trim();
    let rest = trimmed
        .strip_prefix("file://")
        .or_else(|| trimmed.strip_prefix("FILE://"))
        .or_else(|| trimmed.strip_prefix("file:/"))
        .ok_or_else(|| PathError::NotFileUrl(trimmed.to_string()))?;
    // 去掉查询与片段。
    let rest = rest.split(['?', '#']).next().unwrap_or("");
    let (host, path) = match rest.split_once('/') {
        Some((host, path)) => (host, format!("/{path}")),
        None => (rest, String::new()),
    };
    let host = if host.eq_ignore_ascii_case("localhost") { String::new() } else { host.to_string() };
    Ok(FileUrlParts { scheme: "file".to_string(), host, path })
}

/// 归一路径里的 `.` 与 `..`（按 `/` 分段，**不依赖平台**）。
///
/// `/a/b/../c` → `/a/c`；`/a/./b` → `/a/b`；`/..` → `/`。
pub fn normalize_path_string(path: &str) -> String {
    let mut segments: Vec<&str> = Vec::new();
    for segment in path.split('/') {
        match segment {
            "" | "." => continue,
            ".." => {
                segments.pop();
            }
            other => segments.push(other),
        }
    }
    if segments.is_empty() {
        return "/".to_string();
    }
    format!("/{}", segments.join("/"))
}

/// 归一本地路径里的 `.` 与 `..`。
pub fn normalize_path(path: &Path) -> PathBuf {
    let raw = path.to_string_lossy().replace('\\', "/");
    PathBuf::from(normalize_path_string(&raw))
}

/// 百分号解码：把 `%XX` 还原成字节。
///
/// 非法转义（`%` 后面不是两位十六进制）按**字面量**保留，
/// 不报错——真实文件名里确实可能出现单独的 `%`。
pub fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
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
    String::from_utf8_lossy(&out).into_owned()
}

/// 十六进制数字的值。
fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// 把一段路径文本编码成 URL 里的路径段。
///
/// 保留 unreserved 字符（字母、数字、`-._~`）、路径分隔符 `/`，
/// 以及 RFC 3986 的 `pchar` 里的子分隔符与 `:` `@`；
/// 其余（空格、中文、`#`、`?`、`%` 等）一律百分号编码——
///
/// - 空格与中文不编码的话，拼出来的 `file:` URL 本身就不合法；
/// - `%` 必须编码，否则「文件名里本来就有 `%`」会和转义混淆，
///   往返之后就不是同一个路径了。
pub fn percent_encode_path(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        let keep = byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'-' | b'.'
                    | b'_'
                    | b'~'
                    | b'/'
                    | b':'
                    | b'@'
                    | b'!'
                    | b'$'
                    | b'&'
                    | b'\''
                    | b'*'
                    | b'+'
                    | b','
                    | b';'
                    | b'='
            );
        if keep {
            out.push(char::from(byte));
        } else {
            out.push('%');
            out.push(char::from(hex_digit(byte >> 4)));
            out.push(char::from(hex_digit(byte & 0x0F)));
        }
    }
    out
}

/// 一个半字节的十六进制字符。
fn hex_digit(value: u8) -> u8 {
    match value {
        0..=9 => b'0' + value,
        10..=15 => b'A' + (value - 10),
        _ => b'0',
    }
}

/// 是不是盘符形态（`C:` / `C:/...`）。
fn drive_prefix(path: &str) -> Option<&str> {
    let bytes = path.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Some(&path[..2]);
    }
    None
}

/// 三段信息拼回 URL 字符串。
fn parts_to_url_string(parts: &FileUrlParts) -> String {
    let mut out = String::from("file://");
    if !parts.host.is_empty() {
        out.push_str(&parts.host);
    }
    out.push_str(&parts.path);
    out
}

/// 数据目录：持久化数据（网络上下文、知识库、导出）放哪儿。
///
/// 口径（架构 §9.8）：
///
/// - `ZHULONG_DATA_DIR` 设了就用它（测试必须设，避免污染真实环境）；
/// - Windows：`%LOCALAPPDATA%\zhulong`；
/// - Linux 与国产 OS：`$XDG_DATA_HOME/zhulong`，没设 `XDG_DATA_HOME` 时
///   用 `~/.local/share/zhulong`。
///
/// 取值逻辑集中在这一个函数里，其他 crate 不直接读平台环境变量。
pub fn data_dir() -> Result<PathBuf, PathError> {
    if let Some(dir) = std::env::var_os("ZHULONG_DATA_DIR") {
        if !dir.is_empty() {
            return Ok(PathBuf::from(dir));
        }
    }
    #[cfg(windows)]
    {
        let base = std::env::var_os("LOCALAPPDATA")
            .ok_or_else(|| PathError::DataDirMissing("LOCALAPPDATA".to_string()))?;
        Ok(Path::new(&base).join("zhulong"))
    }
    #[cfg(not(windows))]
    {
        if let Some(base) = std::env::var_os("XDG_DATA_HOME") {
            if !base.is_empty() {
                return Ok(Path::new(&base).join("zhulong"));
            }
        }
        let home = std::env::var_os("HOME").ok_or_else(|| PathError::DataDirMissing("HOME".to_string()))?;
        Ok(Path::new(&home).join(".local").join("share").join("zhulong"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 往返：URL → 路径 → URL，三种形态都要一致。
    fn 往返一致(url: &str) {
        let path = file_url_to_path(url).unwrap_or_else(|e| panic!("{url} 应当能换成本地路径：{e}"));
        let back = path_to_file_url(&path).unwrap_or_else(|e| panic!("{path:?} 应当能变成 URL：{e}"));
        assert_eq!(back, url, "{url} 往返之后变了");
    }

    #[test]
    fn windows_盘符形态往返一致() {
        往返一致("file:///C:/path/to.html");
        let parts = parse_file_url("file:///C:/path/to.html").expect("应当能解析");
        assert_eq!(parts.scheme, "file");
        assert_eq!(parts.host, "");
        assert_eq!(parts.path, "/C:/path/to.html");
    }

    #[test]
    fn posix_形态往返一致() {
        往返一致("file:///home/u/x.html");
        let parts = parse_file_url("file:///home/u/x.html").expect("应当能解析");
        assert_eq!(parts.host, "");
        assert_eq!(parts.path, "/home/u/x.html");
    }

    #[test]
    fn unc_形态往返一致() {
        往返一致("file://server/share/a.html");
        let parts = parse_file_url("file://server/share/a.html").expect("应当能解析");
        assert_eq!(parts.host, "server");
        assert_eq!(parts.path, "/share/a.html");
    }

    #[test]
    fn localhost_按空主机处理() {
        let parts = parse_file_url("file://localhost/home/x.html").expect("应当能解析");
        assert_eq!(parts.host, "");
        assert_eq!(parts.path, "/home/x.html");
    }

    #[test]
    fn 路径与_url_双向转换() {
        let parts = path_to_file_url_parts(Path::new("/home/u/x.html")).expect("应当能转换");
        assert_eq!(parts.scheme, "file");
        assert_eq!(parts.host, "");
        assert_eq!(parts.path, "/home/u/x.html");
        let url = path_to_file_url(Path::new("/home/u/x.html")).expect("应当能转换");
        assert_eq!(url, "file:///home/u/x.html");
    }

    #[test]
    fn 盘符路径转_url() {
        let parts = path_to_file_url_parts(Path::new("C:/dir/a.html")).expect("应当能转换");
        assert_eq!(parts.host, "");
        assert_eq!(parts.path, "/C:/dir/a.html");
    }

    #[test]
    fn 相对路径被拒绝() {
        let error = path_to_file_url(Path::new("a/b.html")).unwrap_err();
        assert!(matches!(error, PathError::NotAbsolute(_)), "实际是：{error}");
        assert!(error.to_string().contains("绝对路径"), "{error}");
    }

    #[test]
    fn 非_file_协议被拒绝() {
        let error = file_url_to_path("http://example.com/a.html").unwrap_err();
        assert!(matches!(error, PathError::NotFileUrl(_)), "实际是：{error}");
    }

    #[test]
    fn 点段被归一() {
        assert_eq!(normalize_path_string("/a/b/../c"), "/a/c");
        assert_eq!(normalize_path_string("/a/./b"), "/a/b");
        assert_eq!(normalize_path_string("/a/b/.."), "/a");
        assert_eq!(normalize_path_string("/"), "/");
        assert_eq!(normalize_path_string("/.."), "/");
    }

    #[test]
    fn url_里的点段被归一() {
        let path = file_url_to_path("file:///home/u/../u/a.html").expect("应当能换成本地路径");
        assert_eq!(path, PathBuf::from("/home/u/a.html"));
    }

    #[test]
    fn 百分号被解码() {
        let path = file_url_to_path("file:///home/%E7%83%9B%E9%BE%99.html").expect("应当能换成本地路径");
        assert_eq!(path, PathBuf::from("/home/烛龙.html"));
        let path = file_url_to_path("file:///home/a%20b.html").expect("应当能换成本地路径");
        assert_eq!(path, PathBuf::from("/home/a b.html"));
    }

    #[test]
    fn 非法转义按字面量保留() {
        assert_eq!(percent_decode("100%"), "100%");
        assert_eq!(percent_decode("%zz"), "%zz");
        assert_eq!(percent_decode("%41"), "A");
    }

    #[test]
    fn 路径里的空格与中文会被编码() {
        assert_eq!(percent_encode_path("/home/a b.html"), "/home/a%20b.html");
        assert_eq!(percent_encode_path("/home/烛龙.html"), "/home/%E7%83%9B%E9%BE%99.html");
        // `%` 自己必须编码，否则会和转义混淆。
        assert_eq!(percent_encode_path("/home/100%.html"), "/home/100%25.html");
        // 盘符的冒号与路径分隔符要保留。
        assert_eq!(percent_encode_path("/C:/dir/a.html"), "/C:/dir/a.html");
    }

    #[test]
    fn 带空格与中文的路径能往返() {
        let path = PathBuf::from("/home/u/a b.html");
        let url = path_to_file_url(&path).expect("应当能转换");
        assert_eq!(url, "file:///home/u/a%20b.html");
        assert_eq!(file_url_to_path(&url).expect("应当能转换回来"), path);

        let path = PathBuf::from("/home/u/烛龙.html");
        let url = path_to_file_url(&path).expect("应当能转换");
        assert_eq!(url, "file:///home/u/%E7%83%9B%E9%BE%99.html");
        assert_eq!(file_url_to_path(&url).expect("应当能转换回来"), path);
    }

    #[test]
    fn 数据目录优先用覆盖变量_否则落在平台约定的位置() {
        // 环境变量是进程级的，所以这两件事放在同一个测试里做，
        // 免得和别的测试并发改同一个变量。
        let previous = std::env::var_os("ZHULONG_DATA_DIR");
        std::env::set_var("ZHULONG_DATA_DIR", "/tmp/zhulong-test-data");
        let overridden = data_dir().expect("应当能取到数据目录");
        assert_eq!(overridden, PathBuf::from("/tmp/zhulong-test-data"));

        std::env::remove_var("ZHULONG_DATA_DIR");
        let dir = data_dir().expect("应当能取到数据目录");
        assert!(dir.ends_with("zhulong"), "数据目录应以 zhulong 结尾：{}", dir.display());

        match previous {
            Some(value) => std::env::set_var("ZHULONG_DATA_DIR", value),
            None => std::env::remove_var("ZHULONG_DATA_DIR"),
        }
    }
}
