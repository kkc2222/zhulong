//! 资源配额与用量。
//!
//! 配额按项**独立**判定：每一项各自触发一次，返回第一个超限的项。
//! M5 的内存是估算值，没有进程级硬顶（风险 R-M5-2）。

use std::fmt;
use std::time::Duration;

/// 配额项。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum QuotaKind {
    /// 并发文档数。
    Documents,
    /// 内存（估算值）。
    Memory,
    /// CPU 时间。
    CpuTime,
    /// 墙钟时间。
    WallTime,
    /// 网络流量。
    NetworkBytes,
}

impl QuotaKind {
    /// 中文标签，必须出现在错误文案与命令行输出里。
    pub fn label(self) -> &'static str {
        match self {
            QuotaKind::Documents => "并发文档数",
            QuotaKind::Memory => "内存",
            QuotaKind::CpuTime => "CPU 时间",
            QuotaKind::WallTime => "墙钟时间",
            QuotaKind::NetworkBytes => "网络流量",
        }
    }
}

impl fmt::Display for QuotaKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// 资源配额。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Budget {
    /// 并发文档数上限。
    pub max_documents: u32,
    /// 内存上限（字节；`None` 表示不限）。
    pub max_memory_bytes: Option<u64>,
    /// CPU 时间上限。
    pub cpu_time: Duration,
    /// 墙钟时间上限。
    pub wall_time: Duration,
    /// 网络流量上限（字节；`None` 表示不限）。
    pub network_bytes: Option<u64>,
}

impl Default for Budget {
    fn default() -> Budget {
        Budget {
            max_documents: 8,
            max_memory_bytes: Some(256 * 1024 * 1024),
            cpu_time: Duration::from_secs(60),
            wall_time: Duration::from_secs(300),
            network_bytes: Some(64 * 1024 * 1024),
        }
    }
}

/// 资源用量。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Usage {
    /// 估算内存字节数。
    pub memory_bytes: u64,
    /// CPU 时间。
    pub cpu_time: Duration,
    /// 墙钟时间。
    pub wall_time: Duration,
    /// 网络字节数。
    pub network_bytes: u64,
    /// 当前文档数。
    pub documents: u32,
}

impl Usage {
    /// 逐项判定配额，返回**第一个**超限的项；都没超返回 `None`。
    ///
    /// 判定顺序固定为：并发文档数 → 内存 → CPU 时间 → 墙钟时间 → 网络流量。
    /// 每一项都各自比较，不会出现「只看第一项」的漏判。
    pub fn exceeded(&self, budget: &Budget) -> Option<QuotaKind> {
        if self.documents > budget.max_documents {
            return Some(QuotaKind::Documents);
        }
        if budget.max_memory_bytes.is_some_and(|limit| self.memory_bytes > limit) {
            return Some(QuotaKind::Memory);
        }
        if self.cpu_time > budget.cpu_time {
            return Some(QuotaKind::CpuTime);
        }
        if self.wall_time > budget.wall_time {
            return Some(QuotaKind::WallTime);
        }
        if budget.network_bytes.is_some_and(|limit| self.network_bytes > limit) {
            return Some(QuotaKind::NetworkBytes);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 缺省配额按主理人拍板值() {
        let budget = Budget::default();
        assert_eq!(budget.max_documents, 8);
        assert_eq!(budget.max_memory_bytes, Some(256 * 1024 * 1024));
        assert_eq!(budget.cpu_time, Duration::from_secs(60));
        assert_eq!(budget.wall_time, Duration::from_secs(300));
        assert_eq!(budget.network_bytes, Some(64 * 1024 * 1024));
    }

    #[test]
    fn 五项配额各自单独触发一次() {
        let budget = Budget {
            max_documents: 2,
            max_memory_bytes: Some(100),
            cpu_time: Duration::from_secs(1),
            wall_time: Duration::from_secs(2),
            network_bytes: Some(50),
        };
        let mut kinds = Vec::new();
        let mut usage = Usage::default();
        usage.documents = 3;
        kinds.push(usage.exceeded(&budget));
        let mut usage = Usage::default();
        usage.memory_bytes = 101;
        kinds.push(usage.exceeded(&budget));
        let mut usage = Usage::default();
        usage.cpu_time = Duration::from_millis(1001);
        kinds.push(usage.exceeded(&budget));
        let mut usage = Usage::default();
        usage.wall_time = Duration::from_millis(2001);
        kinds.push(usage.exceeded(&budget));
        let mut usage = Usage::default();
        usage.network_bytes = 51;
        kinds.push(usage.exceeded(&budget));
        assert_eq!(
            kinds,
            vec![
                Some(QuotaKind::Documents),
                Some(QuotaKind::Memory),
                Some(QuotaKind::CpuTime),
                Some(QuotaKind::WallTime),
                Some(QuotaKind::NetworkBytes),
            ]
        );
    }

    #[test]
    fn 恰好等于上限不算超限() {
        let budget = Budget {
            max_documents: 2,
            max_memory_bytes: Some(100),
            cpu_time: Duration::from_secs(1),
            wall_time: Duration::from_secs(2),
            network_bytes: Some(50),
        };
        let usage = Usage {
            documents: 2,
            memory_bytes: 100,
            cpu_time: Duration::from_secs(1),
            wall_time: Duration::from_secs(2),
            network_bytes: 50,
        };
        assert_eq!(usage.exceeded(&budget), None);
    }

    #[test]
    fn 无上限的项永不触发() {
        let budget = Budget { max_memory_bytes: None, network_bytes: None, ..Budget::default() };
        let usage = Usage { memory_bytes: u64::MAX, network_bytes: u64::MAX, ..Usage::default() };
        assert_eq!(usage.exceeded(&budget), None);
    }

    #[test]
    fn 配额项都有中文标签() {
        for kind in [
            QuotaKind::Documents,
            QuotaKind::Memory,
            QuotaKind::CpuTime,
            QuotaKind::WallTime,
            QuotaKind::NetworkBytes,
        ] {
            assert!(!kind.label().is_empty());
            assert_eq!(kind.to_string(), kind.label());
        }
    }
}
