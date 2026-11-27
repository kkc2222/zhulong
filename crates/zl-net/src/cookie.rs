#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! Cookie 的解析、生成与匹配（RFC 6265 的常见实现口径）。
//!
//! # 口径说明
//!
//! - `Set-Cookie` 的**全部**属性都解析：`Expires`、`Max-Age`、`Domain`、`Path`、
//!   `Secure`、`HttpOnly`、`SameSite`（`Strict` / `Lax` / `None`）。
//! - `Max-Age` 优先于 `Expires`（RFC 6265 §5.3）。
//! - **不合法的 Cookie 直接丢弃**（返回 `None`），不报错：名字为空、名字或值里
//!   含有分隔符与控制字符、`Domain` 与请求主机不匹配，都算不合法。
//! - `Domain` 缺省时是 host-only Cookie，只匹配完全相同的主机名。
//! - `Path` 缺省时取「默认路径」：请求路径最后一个 `/` 之前的部分，没有则取 `/`。
//!
//! # 匹配规则
//!
//! - **域名**：完全相同，或者主机名以 `.` + 域名 结尾。
//!   后缀必须是完整的标签，所以 `evilnotexample.com` **不**匹配 `example.com`。
//! - **路径**：Cookie 路径是请求路径的前缀，且要么 Cookie 路径以 `/` 结尾，
//!   要么请求路径在 Cookie 路径之后紧跟一个 `/`。
//!   所以 `/abc` 匹配 `/abc/d`，但**不**匹配 `/abcd`。
//! - **Secure**：只在安全连接（`https` / `wss`）上发送。

use crate::url::Url;

/// `SameSite` 属性。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SameSite {
    /// 没有这个属性。
    Unspecified,
    /// `Strict`。
    Strict,
    /// `Lax`。
    Lax,
    /// `None`。
    None,
}

/// 一个规范化后的 Cookie。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cookie {
    /// 名字。
    pub name: String,
    /// 值。
    pub value: String,
    /// 域名（小写，不含前导点）。
    pub domain: String,
    /// 路径（以 `/` 开头）。
    pub path: String,
    /// 绝对过期时间（epoch 毫秒）；`None` 表示会话 Cookie。
    pub expires_ms: Option<u64>,
    /// `Max-Age` 属性的原值（秒）；`Max-Age` 优先于 `Expires`。
    pub max_age: Option<i64>,
    /// 只在安全连接上发送。
    pub secure: bool,
    /// 不暴露给脚本。
    pub http_only: bool,
    /// `SameSite` 属性。
    pub same_site: SameSite,
    /// 是否是 host-only Cookie（没有显式的 `Domain` 属性）。
    pub host_only: bool,
}

impl Cookie {
    /// 这个 Cookie 在给定时刻是否已经过期。
    ///
    /// 只有换算成绝对时间的过期时间（`expires_ms`）才参与判断；
    /// 相对的 `Max-Age` 由 [`Cookie::expiry_ms_at`] 按接收时刻换算。
    pub fn is_expired_at(&self, now_ms: u64) -> bool {
        match self.expires_ms {
            Some(expires) => expires <= now_ms,
            None => false,
        }
    }

    /// 按「收到这个 Cookie 的时刻」换算绝对过期时间。
    ///
    /// `Max-Age` 优先于 `Expires`；两者都没有时返回 `None`（会话 Cookie）。
    pub fn expiry_ms_at(&self, received_ms: u64) -> Option<u64> {
        if let Some(max_age) = self.max_age {
            if max_age <= 0 {
                return Some(received_ms);
            }
            return Some(received_ms.saturating_add((max_age as u64).saturating_mul(1000)));
        }
        self.expires_ms
    }
}

/// 解析出来的 `Set-Cookie` 属性集合。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetCookie {
    /// 名字。
    pub name: String,
    /// 值。
    pub value: String,
    /// `Domain` 属性。
    pub domain: Option<String>,
    /// `Path` 属性。
    pub path: Option<String>,
    /// `Expires` 属性的原始文本。
    pub expires: Option<String>,
    /// `Max-Age` 属性（秒）。
    pub max_age: Option<i64>,
    /// 有 `Secure` 属性。
    pub secure: bool,
    /// 有 `HttpOnly` 属性。
    pub http_only: bool,
    /// `SameSite` 属性。
    pub same_site: SameSite,
}

impl SetCookie {
    /// 解析 `Set-Cookie` 的值。
    ///
    /// 名字为空或含有非法字符时返回 `None`（丢弃这个 Cookie）。
    pub fn parse(header: &str) -> Option<SetCookie> {
        let mut segments = header.split(';');
        let first = segments.next()?.trim();
        let (name, value) = first.split_once('=')?;
        let name = name.trim();
        if name.is_empty() || !is_valid_cookie_name(name) {
            return None;
        }
        let value = value.trim();
        if !is_valid_cookie_value(value) {
            return None;
        }
        let mut cookie = SetCookie {
            name: name.to_string(),
            value: value.to_string(),
            domain: None,
            path: None,
            expires: None,
            max_age: None,
            secure: false,
            http_only: false,
            same_site: SameSite::Unspecified,
        };
        for segment in segments {
            let segment = segment.trim();
            if segment.is_empty() {
                continue;
            }
            let (attribute, value) = match segment.split_once('=') {
                Some((attribute, value)) => (attribute.trim(), Some(value.trim())),
                None => (segment, None),
            };
            match attribute.to_ascii_lowercase().as_str() {
                "expires" => cookie.expires = value.map(|text| text.to_string()),
                "max-age" => {
                    cookie.max_age = value.and_then(|text| text.trim().parse::<i64>().ok());
                }
                "domain" => cookie.domain = value.map(|text| text.to_ascii_lowercase()),
                "path" => cookie.path = value.map(|text| text.to_string()),
                "secure" => cookie.secure = true,
                "httponly" => cookie.http_only = true,
                "samesite" => {
                    cookie.same_site = match value.map(|text| text.to_ascii_lowercase()) {
                        Some(text) if text == "strict" => SameSite::Strict,
                        Some(text) if text == "lax" => SameSite::Lax,
                        Some(text) if text == "none" => SameSite::None,
                        _ => SameSite::Unspecified,
                    };
                }
                _ => {}
            }
        }
        Some(cookie)
    }

    /// 转成规范化 Cookie。
    ///
    /// `request_url` 用来补齐缺省的域名与路径，并检查 `Domain` 是否与请求主机匹配。
    /// `now_ms` 是收到响应的时刻（epoch 毫秒）：给了就把 `Max-Age` 换算成绝对过期时间，
    /// 不给就只保留 `Max-Age` 原值。
    ///
    /// 不合法时返回 `None`（丢弃这个 Cookie）。
    pub fn to_cookie(&self, request_url: &Url, now_ms: Option<u64>) -> Option<Cookie> {
        let host = request_url.host.to_ascii_lowercase();
        let (domain, host_only) = match &self.domain {
            Some(raw) => {
                let domain = raw.trim_start_matches('.').to_ascii_lowercase();
                if domain.is_empty() || !domain_match(&host, &domain) {
                    // `Domain` 与请求主机不匹配：整个 Cookie 作废（RFC 6265 §5.3）。
                    return None;
                }
                (domain, false)
            }
            None => (host, true),
        };
        let path = match &self.path {
            Some(raw) if raw.starts_with('/') => raw.clone(),
            _ => default_path(&request_url.path),
        };
        let expires_ms = if let Some(max_age) = self.max_age {
            match now_ms {
                Some(now) => {
                    if max_age <= 0 {
                        Some(now)
                    } else {
                        Some(now.saturating_add((max_age as u64).saturating_mul(1000)))
                    }
                }
                None => None,
            }
        } else {
            self.expires.as_deref().and_then(parse_http_date_ms)
        };
        Some(Cookie {
            name: self.name.clone(),
            value: self.value.clone(),
            domain,
            path,
            expires_ms,
            max_age: self.max_age,
            secure: self.secure,
            http_only: self.http_only,
            same_site: self.same_site,
            host_only,
        })
    }
}

/// 解析 `Set-Cookie` 并转成规范化 Cookie。
///
/// 相对 `Max-Age` 不会被换算成绝对时间（只保留原值）；需要绝对过期时间时用
/// [`parse_set_cookie_at`]。
pub fn parse_set_cookie(header: &str, request_url: &Url) -> Option<Cookie> {
    SetCookie::parse(header)?.to_cookie(request_url, None)
}

/// 解析 `Set-Cookie` 并转成规范化 Cookie，`now_ms` 用来把 `Max-Age` 换算成绝对时间。
pub fn parse_set_cookie_at(header: &str, request_url: &Url, now_ms: u64) -> Option<Cookie> {
    SetCookie::parse(header)?.to_cookie(request_url, Some(now_ms))
}

/// 生成 `Cookie:` 请求头的值。
pub fn build_cookie_header<'a>(cookies: impl Iterator<Item = &'a Cookie>) -> String {
    let mut parts = Vec::new();
    for cookie in cookies {
        parts.push(format!("{}={}", cookie.name, cookie.value));
    }
    parts.join("; ")
}

/// 域名匹配。
///
/// 主机名与域名完全相同，或者主机名以 `.` + 域名 结尾时才算匹配。
pub fn domain_match(host: &str, domain: &str) -> bool {
    let host = host.to_ascii_lowercase();
    let domain = domain.to_ascii_lowercase();
    if host == domain {
        return true;
    }
    if host.len() > domain.len() && host.ends_with(&domain) {
        // 后缀必须是完整的一个标签：`evilnotexample.com` 不匹配 `example.com`。
        let boundary = host.len() - domain.len() - 1;
        return host.as_bytes()[boundary] == b'.';
    }
    false
}

/// 路径匹配。
///
/// Cookie 路径必须是请求路径的前缀，并且要么 Cookie 路径以 `/` 结尾，
/// 要么请求路径在它后面紧跟一个 `/`。
pub fn path_match(request_path: &str, cookie_path: &str) -> bool {
    if request_path == cookie_path {
        return true;
    }
    if !request_path.starts_with(cookie_path) {
        return false;
    }
    if cookie_path.ends_with('/') {
        return true;
    }
    request_path.as_bytes().get(cookie_path.len()) == Some(&b'/')
}

/// 这个 Cookie 是否应当随这个 URL 发送。
///
/// 口径：域名匹配 + 路径匹配 + （`Secure` 时必须是安全连接）。
pub fn matching(cookie: &Cookie, url: &Url) -> bool {
    let host_ok = if cookie.host_only {
        url.host.eq_ignore_ascii_case(&cookie.domain)
    } else {
        domain_match(&url.host, &cookie.domain)
    };
    if !host_ok {
        return false;
    }
    if !path_match(&url.path, &cookie.path) {
        return false;
    }
    if cookie.secure && !url.is_secure() {
        return false;
    }
    true
}

/// 请求路径的「默认路径」（RFC 6265 §5.1.4）。
fn default_path(request_path: &str) -> String {
    if !request_path.starts_with('/') {
        return "/".to_string();
    }
    match request_path.rfind('/') {
        Some(0) | None => "/".to_string(),
        Some(index) => request_path[..index].to_string(),
    }
}

/// Cookie 名字是否合法（不能含分隔符与控制字符）。
fn is_valid_cookie_name(name: &str) -> bool {
    !name.is_empty()
        && !name.chars().any(|ch| {
            ch.is_control() || matches!(ch, ' ' | '\t' | ';' | ',' | '"' | '\\')
        })
}

/// Cookie 值是否合法（不能含分号、空白与控制字符）。
fn is_valid_cookie_value(value: &str) -> bool {
    !value.chars().any(|ch| ch.is_control() || matches!(ch, ';' | ' ' | '\t'))
}

/// 解析 HTTP 日期，返回 epoch 毫秒。
///
/// 支持 RFC 1123（`Wed, 09 Jun 2021 10:18:14 GMT`）与 RFC 850
/// （`Wednesday, 09-Jun-21 10:18:14 GMT`）两种格式；解析不出来返回 `None`。
pub fn parse_http_date_ms(text: &str) -> Option<u64> {
    let text = text.trim();
    let (day, month, year, time) = parse_imf_fixdate(text)
        .or_else(|| parse_rfc850_date(text))?;
    let days = days_from_civil(year, month, day);
    let seconds = days.checked_mul(86400)?.checked_add(time)?;
    u64::try_from(seconds).ok().map(|value| value * 1000)
}

/// 解析 RFC 1123 格式的日期。
fn parse_imf_fixdate(text: &str) -> Option<(u32, u32, i64, i64)> {
    let comma = text.find(',')?;
    let rest = text[comma + 1..].trim();
    let mut parts = rest.split_whitespace();
    let day = parts.next()?.parse::<u32>().ok()?;
    let month = parse_month(parts.next()?)?;
    let year = parts.next()?.parse::<i64>().ok()?;
    let time = parse_time(parts.next()?)?;
    Some((day, month, year, time))
}

/// 解析 RFC 850 格式的日期。
fn parse_rfc850_date(text: &str) -> Option<(u32, u32, i64, i64)> {
    let comma = text.find(',')?;
    let rest = text[comma + 1..].trim();
    let mut parts = rest.split_whitespace();
    let date = parts.next()?;
    let time = parse_time(parts.next()?)?;
    let mut fields = date.split('-');
    let day = fields.next()?.parse::<u32>().ok()?;
    let month = parse_month(fields.next()?)?;
    let short_year = fields.next()?.parse::<i64>().ok()?;
    // RFC 6265 §5.1.1：两位年份 0..=69 视为 20xx，70..=99 视为 19xx。
    let year = if short_year < 70 { 2000 + short_year } else { 1900 + short_year };
    Some((day, month, year, time))
}

/// 解析 `HH:MM:SS`。
fn parse_time(text: &str) -> Option<i64> {
    let mut parts = text.split(':');
    let hour = parts.next()?.parse::<i64>().ok()?;
    let minute = parts.next()?.parse::<i64>().ok()?;
    let second = parts.next()?.parse::<i64>().ok()?;
    if hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    Some(hour * 3600 + minute * 60 + second)
}

/// 解析月份名。
fn parse_month(text: &str) -> Option<u32> {
    let month = match text.trim().to_ascii_lowercase().as_str() {
        "jan" => 1,
        "feb" => 2,
        "mar" => 3,
        "apr" => 4,
        "may" => 5,
        "jun" => 6,
        "jul" => 7,
        "aug" => 8,
        "sep" => 9,
        "oct" => 10,
        "nov" => 11,
        "dec" => 12,
        _ => return None,
    };
    Some(month)
}

/// 从 1970-01-01 起的天数（Howard Hinnant 的 civil calendar 算法）。
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let month_position = (month + 9) % 12;
    let day_of_year = (153 * month_position + 2) / 5 + day - 1;
    let day_of_era =
        year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + i64::from(day_of_year);
    era * 146097 + day_of_era - 719468
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::url::parse;

    fn url(text: &str) -> Url {
        parse(text).expect("URL 应当能解析")
    }

    #[test]
    fn parses_all_attributes() {
        let header = "sid=abc; Expires=Wed, 09 Jun 2021 10:18:14 GMT; Max-Age=3600; Domain=example.com; Path=/app; Secure; HttpOnly; SameSite=Lax";
        let cookie = parse_set_cookie(header, &url("https://www.example.com/app/x")).expect("应当能解析");
        assert_eq!(cookie.name, "sid");
        assert_eq!(cookie.value, "abc");
        assert_eq!(cookie.domain, "example.com");
        assert_eq!(cookie.path, "/app");
        assert_eq!(cookie.max_age, Some(3600));
        assert!(cookie.secure);
        assert!(cookie.http_only);
        assert_eq!(cookie.same_site, SameSite::Lax);
        assert!(!cookie.host_only);
    }

    #[test]
    fn max_age_wins_over_expires() {
        let header = "sid=abc; Expires=Wed, 09 Jun 2021 10:18:14 GMT; Max-Age=60";
        let cookie =
            parse_set_cookie_at(header, &url("https://example.com/"), 1_000_000).expect("应当能解析");
        assert_eq!(cookie.expires_ms, Some(1_060_000));
    }

    #[test]
    fn expires_is_parsed_without_max_age() {
        let header = "sid=abc; Expires=Wed, 09 Jun 2021 10:18:14 GMT";
        let cookie = parse_set_cookie(header, &url("https://example.com/")).expect("应当能解析");
        // 2021-06-09T10:18:14Z 的 epoch 毫秒。
        assert_eq!(cookie.expires_ms, Some(1_623_233_894_000));
    }

    #[test]
    fn host_only_when_domain_is_missing() {
        let cookie = parse_set_cookie("sid=abc", &url("https://www.example.com/")).expect("应当能解析");
        assert_eq!(cookie.domain, "www.example.com");
        assert!(cookie.host_only);
    }

    #[test]
    fn domain_must_match_request_host() {
        assert!(parse_set_cookie("a=1; Domain=other.com", &url("https://example.com/")).is_none());
        assert!(parse_set_cookie("a=1; Domain=example.com", &url("https://www.example.com/")).is_some());
    }

    #[test]
    fn default_path_is_the_directory() {
        let cookie = parse_set_cookie("a=1", &url("https://example.com/dir/page.html")).expect("应当能解析");
        assert_eq!(cookie.path, "/dir");
        let cookie = parse_set_cookie("a=1", &url("https://example.com/page.html")).expect("应当能解析");
        assert_eq!(cookie.path, "/");
    }

    #[test]
    fn invalid_cookies_are_dropped() {
        assert!(parse_set_cookie("=abc", &url("https://example.com/")).is_none());
        assert!(parse_set_cookie("no-equals-sign", &url("https://example.com/")).is_none());
        assert!(parse_set_cookie("a b=1", &url("https://example.com/")).is_none());
        assert!(parse_set_cookie("a=1 2", &url("https://example.com/")).is_none());
    }

    #[test]
    fn attributes_without_value_are_ignored() {
        // RFC 6265：没有 "=" 的属性直接忽略，不影响 Cookie 本身。
        let cookie = parse_set_cookie("a=1;2", &url("https://example.com/")).expect("应当能解析");
        assert_eq!(cookie.name, "a");
        assert_eq!(cookie.value, "1");
    }

    #[test]
    fn same_site_values_are_recognized() {
        for (text, expected) in [
            ("a=1; SameSite=Strict", SameSite::Strict),
            ("a=1; SameSite=Lax", SameSite::Lax),
            ("a=1; SameSite=None", SameSite::None),
            ("a=1; SameSite=weird", SameSite::Unspecified),
            ("a=1", SameSite::Unspecified),
        ] {
            let cookie = parse_set_cookie(text, &url("https://example.com/")).expect("应当能解析");
            assert_eq!(cookie.same_site, expected);
        }
    }

    #[test]
    fn domain_match_requires_full_label() {
        assert!(domain_match("example.com", "example.com"));
        assert!(domain_match("www.example.com", "example.com"));
        assert!(!domain_match("evilnotexample.com", "example.com"));
        assert!(!domain_match("example.com.evil.com", "example.com"));
    }

    #[test]
    fn path_match_respects_label_boundary() {
        assert!(path_match("/abc", "/abc"));
        assert!(path_match("/abc/d", "/abc"));
        assert!(!path_match("/abcd", "/abc"));
        assert!(path_match("/abc/d", "/abc/"));
        assert!(!path_match("/", "/abc"));
    }

    #[test]
    fn secure_cookies_need_https() {
        let cookie =
            parse_set_cookie("a=1; Secure", &url("https://example.com/")).expect("应当能解析");
        assert!(matching(&cookie, &url("https://example.com/")));
        assert!(!matching(&cookie, &url("http://example.com/")));
    }

    #[test]
    fn matching_checks_domain_and_path() {
        let cookie = parse_set_cookie("a=1; Domain=example.com; Path=/app", &url("https://www.example.com/app"))
            .expect("应当能解析");
        assert!(matching(&cookie, &url("https://www.example.com/app/page")));
        assert!(!matching(&cookie, &url("https://www.example.com/other")));
        assert!(!matching(&cookie, &url("https://www.other.com/app")));
    }

    #[test]
    fn builds_cookie_header() {
        let a = parse_set_cookie("a=1", &url("https://example.com/")).expect("应当能解析");
        let b = parse_set_cookie("b=2", &url("https://example.com/")).expect("应当能解析");
        let header = build_cookie_header([&a, &b].into_iter());
        assert_eq!(header, "a=1; b=2");
    }

    #[test]
    fn parses_http_date_in_both_formats() {
        assert_eq!(parse_http_date_ms("Wed, 09 Jun 2021 10:18:14 GMT"), Some(1_623_233_894_000));
        assert_eq!(
            parse_http_date_ms("Wednesday, 09-Jun-21 10:18:14 GMT"),
            Some(1_623_233_894_000)
        );
        assert_eq!(parse_http_date_ms("不是日期"), None);
    }
}
