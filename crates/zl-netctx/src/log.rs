#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! 网络事件日志：上下文里发生了什么，可导出。
//!
//! 日志是**环形**的：超过上限后丢最旧的一条，因此一个上下文不会因为
//! 长时间运行而把内存吃光。导出格式是 JSON 文本（M8 的 `zl-json` 落地前
//! 这里手写一份最小实现，字段很少，够用即可）。

use std::collections::VecDeque;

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
