#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! 网络事件日志：上下文里发生了什么，可导出。
//!
//! 日志是**环形**的：超过上限后丢最旧的一条，因此一个上下文不会因为
//! 长时间运行而把内存吃光。导出格式有两种：
//!
//! - [`NetEventLog::export`]：单个 JSON 对象 `{"events":[…]}`（M8 之前的手写
//!   实现，**字节口径不变**，既有测试不动）；
//! - [`NetEventLog::export_lines`]：JSON Lines（每行一条事件，N-A4），
//!   供 `netctx.events` 方法与落盘导出使用，序列化统一走 `zl-json`。

use std::collections::VecDeque;

use zl_json::Value;
use zl_principal::PrincipalId;

/// 网络上下文里发生的一件事。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NetEvent {
    /// 上下文被绑定到一个主体。
    Bound {
        /// 主体。
        principal: PrincipalId,
    },
    /// 发起了一次请求。
    Requested {
        /// 方法名。
        method: String,
        /// 目标 URL。
        url: String,
    },
    /// 请求完成。
    Completed {
        /// 目标 URL。
        url: String,
        /// 状态码。
        status: u16,
        /// 响应体字节数。
        bytes: usize,
        /// 是不是命中了缓存。
        from_cache: bool,
    },
    /// 跟随了一次重定向。
    Redirected {
        /// 跳之前的地址。
        from: String,
        /// 跳之后的地址。
        to: String,
    },
    /// 上下文被清空（存储清空，但上下文还在）。
    Cleared,
    /// 上下文被销毁。
    Destroyed,
}

impl NetEvent {
    /// 事件种类（导出时用）。
    pub fn kind(&self) -> &'static str {
        match self {
            NetEvent::Bound { .. } => "bound",
            NetEvent::Requested { .. } => "requested",
            NetEvent::Completed { .. } => "completed",
            NetEvent::Redirected { .. } => "redirected",
            NetEvent::Cleared => "cleared",
            NetEvent::Destroyed => "destroyed",
        }
    }

    /// 事件的 `zl-json` 表示（键序固定，导出可复现）。
    pub fn to_value(&self) -> Value {
        let mut root = Value::object();
        root.insert("kind", Value::String(self.kind().to_string()));
        match self {
            NetEvent::Bound { principal } => {
                root.insert("principal", Value::Int(i64::from(principal.0)));
            }
            NetEvent::Requested { method, url } => {
                root.insert("method", Value::String(method.clone()));
                root.insert("url", Value::String(url.clone()));
            }
            NetEvent::Completed { url, status, bytes, from_cache } => {
                root.insert("url", Value::String(url.clone()));
                root.insert("status", Value::Int(i64::from(*status)));
                root.insert("bytes", Value::Int(*bytes as i64));
                root.insert("from_cache", Value::Bool(*from_cache));
            }
            NetEvent::Redirected { from, to } => {
                root.insert("from", Value::String(from.clone()));
                root.insert("to", Value::String(to.clone()));
            }
            NetEvent::Cleared | NetEvent::Destroyed => {}
        }
        root
    }

    /// 从 `zl-json` 值还原一条事件；形态不符返回 `None`。
    pub fn from_value(value: &Value) -> Option<NetEvent> {
        match value.get("kind")?.as_str()? {
            "bound" => Some(NetEvent::Bound {
                principal: PrincipalId(value.get("principal")?.as_i64()? as u32),
            }),
            "requested" => Some(NetEvent::Requested {
                method: value.get("method")?.as_str()?.to_string(),
                url: value.get("url")?.as_str()?.to_string(),
            }),
            "completed" => Some(NetEvent::Completed {
                url: value.get("url")?.as_str()?.to_string(),
                status: u16::try_from(value.get("status")?.as_i64()?).ok()?,
                bytes: usize::try_from(value.get("bytes")?.as_i64()?).ok()?,
                from_cache: value.get("from_cache")?.as_bool()?,
            }),
            "redirected" => Some(NetEvent::Redirected {
                from: value.get("from")?.as_str()?.to_string(),
                to: value.get("to")?.as_str()?.to_string(),
            }),
            "cleared" => Some(NetEvent::Cleared),
            "destroyed" => Some(NetEvent::Destroyed),
            _ => None,
        }
    }
}

/// 网络事件日志：环形上限 + 导出。
#[derive(Debug, Clone)]
pub struct NetEventLog {
    /// 事件，按发生顺序排列。
    events: VecDeque<NetEvent>,
    /// 环形上限。
    limit: usize,
}

/// 默认的事件条数上限。
pub const DEFAULT_LOG_LIMIT: usize = 256;

impl Default for NetEventLog {
    fn default() -> NetEventLog {
        NetEventLog::new(DEFAULT_LOG_LIMIT)
    }
}

impl NetEventLog {
    /// 新建一个日志，最多留 `limit` 条（`0` 表示一条都不留）。
    pub fn new(limit: usize) -> NetEventLog {
        NetEventLog { events: VecDeque::new(), limit }
    }

    /// 记一条事件；超过上限时丢最旧的一条。
    pub fn push(&mut self, event: NetEvent) {
        if self.limit == 0 {
            return;
        }
        self.events.push_back(event);
        while self.events.len() > self.limit {
            self.events.pop_front();
        }
    }

    /// 按发生顺序取出全部事件。
    pub fn events(&self) -> Vec<NetEvent> {
        self.events.iter().cloned().collect()
    }

    /// 当前有多少条事件。
    pub fn len(&self) -> usize {
        self.events.len()
    }

    /// 一条事件都没有。
    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    /// 环形上限。
    pub fn limit(&self) -> usize {
        self.limit
    }

    /// 清空日志。
    pub fn clear(&mut self) {
        self.events.clear();
    }

    /// 导出成 JSON 文本。
    ///
    /// 格式：`{"events":[{"kind":"requested","method":"GET","url":"…"}, …]}`。
    pub fn export(&self) -> String {
        let mut out = String::from("{\"events\":[");
        for (index, event) in self.events.iter().enumerate() {
            if index > 0 {
                out.push(',');
            }
            out.push_str(&event_to_json(event));
        }
        out.push_str("]}");
        out
    }

    /// 事件日志的 `zl-json` 表示：`{"events":[…]}`，键序固定。
    pub fn to_value(&self) -> Value {
        let mut root = Value::object();
        root.insert(
            "events",
            Value::Array(self.events.iter().map(NetEvent::to_value).collect()),
        );
        root
    }

    /// 导出成 JSON Lines（每行一条事件，N-A4）。
    ///
    /// 末尾带换行；空日志返回空字符串。序列化统一走 `zl-json`，
    /// 同一份日志连续导出两次字节完全相同。
    pub fn export_lines(&self) -> String {
        let mut out = String::new();
        for event in &self.events {
            out.push_str(&zl_json::to_string(&event.to_value()));
            out.push('\n');
        }
        out
    }

    /// 从一组事件还原日志（导入上下文用）；超出上限时按环形口径丢最旧的。
    pub fn restore(&mut self, events: Vec<NetEvent>) {
        self.events.clear();
        for event in events {
            self.push(event);
        }
    }
}

/// 一条事件的 JSON 表示。
fn event_to_json(event: &NetEvent) -> String {
    match event {
        NetEvent::Bound { principal } => {
            format!("{{\"kind\":\"bound\",\"principal\":{}}}", principal.0)
        }
        NetEvent::Requested { method, url } => format!(
            "{{\"kind\":\"requested\",\"method\":{},\"url\":{}}}",
            json_string(method),
            json_string(url)
        ),
        NetEvent::Completed { url, status, bytes, from_cache } => format!(
            "{{\"kind\":\"completed\",\"url\":{},\"status\":{status},\"bytes\":{bytes},\"from_cache\":{from_cache}}}",
            json_string(url)
        ),
        NetEvent::Redirected { from, to } => format!(
            "{{\"kind\":\"redirected\",\"from\":{},\"to\":{}}}",
            json_string(from),
            json_string(to)
        ),
        NetEvent::Cleared => "{\"kind\":\"cleared\"}".to_string(),
        NetEvent::Destroyed => "{\"kind\":\"destroyed\"}".to_string(),
    }
}

/// 把字符串写成 JSON 字符串字面量（含转义）。
fn json_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 方便测试：取出请求类事件里的 URL。
    fn url_of(event: &NetEvent) -> &str {
        match event {
            NetEvent::Requested { url, .. } | NetEvent::Completed { url, .. } => url,
            _ => "",
        }
    }

    #[test]
    fn 事件按顺序进出() {
        let mut log = NetEventLog::new(8);
        assert!(log.is_empty());
        log.push(NetEvent::Requested { method: "GET".to_string(), url: "http://a/".to_string() });
        log.push(NetEvent::Cleared);
        assert_eq!(log.len(), 2);
        assert_eq!(log.events()[0].kind(), "requested");
        assert_eq!(log.events()[1].kind(), "cleared");
    }

    #[test]
    fn 超过上限时丢最旧的() {
        let mut log = NetEventLog::new(2);
        for index in 0..3 {
            log.push(NetEvent::Requested { method: "GET".to_string(), url: format!("http://a/{index}") });
        }
        let events = log.events();
        assert_eq!(events.len(), 2);
        assert_eq!(url_of(&events[0]), "http://a/1");
        assert_eq!(url_of(&events[1]), "http://a/2");
    }

    #[test]
    fn 导出的_json_包含关键字段() {
        let mut log = NetEventLog::new(8);
        log.push(NetEvent::Requested { method: "GET".to_string(), url: "http://a/\"x\"".to_string() });
        log.push(NetEvent::Completed {
            url: "http://a/".to_string(),
            status: 200,
            bytes: 12,
            from_cache: false,
        });
        let text = log.export();
        assert!(text.starts_with("{\"events\":["), "{text}");
        assert!(text.contains("\"kind\":\"requested\""), "{text}");
        assert!(text.contains("\"status\":200"), "{text}");
        // 引号被转义了，导出结果仍然是合法 JSON 片段。
        assert!(text.contains("\\\""), "{text}");
    }

    #[test]
    fn 上限为零时什么都不留() {
        let mut log = NetEventLog::new(0);
        log.push(NetEvent::Cleared);
        assert!(log.is_empty());
    }
}
