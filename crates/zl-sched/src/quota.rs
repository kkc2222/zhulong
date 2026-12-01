//! 调度器侧的配额判定（E12-c）。
//!
//! **分工**：`zl-platform` 负责「测得到什么」，本模块负责「是否超限」。
//! 降级后端只给墙钟与文档数时，本模块仍能完成这两项判定（验收 B-2）。

use std::fmt;
use std::time::Duration;

use zl_task::{Budget, QuotaKind, Usage};

/// 阶段检查点。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// 加载。
    Load,
    /// 样式。
    Style,
    /// 布局。
    Layout,
    /// 绘制。
    Paint,
    /// 提取。
    Extract,
    /// 步。
    Step,
}

impl Stage {
    /// 中文标签，写进时间线的检查点数据。
    pub fn label(self) -> &'static str {
        match self {
            Stage::Load => "加载",
            Stage::Style => "样式",
            Stage::Layout => "布局",
            Stage::Paint => "绘制",
            Stage::Extract => "提取",
            Stage::Step => "步",
        }
    }
}

/// 资源计量器。
///
/// 五个方法都有默认值：平台给不出读数时返回零值，由调度器按「未超限」处理。
/// 墙钟与文档数属于调度器自己掌握的量，降级路径也一定有值。
pub trait ResourceMeter: Send {
    /// 当前阶段累计 CPU 时间。
    fn cpu_time(&self) -> Duration {
        Duration::ZERO
    }

    /// 内存估算字节数。
    fn memory_bytes(&self) -> u64 {
        0
    }

    /// 墙钟时间。
    fn wall_time(&self) -> Duration {
        Duration::ZERO
    }

    /// 当前并发文档数。
    fn documents(&self) -> u32 {
        0
    }

    /// 网络流量字节数。
    fn network_bytes(&self) -> u64 {
        0
    }
}

/// 一个超限结果；三个字段分别给错误文案、时间线与 CLI 使用。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuotaExceeded {
    /// 超限项。
    pub kind: QuotaKind,
    /// 上限的可读表示。
    pub limit: String,
    /// 实际用量的可读表示。
    pub used: String,
}

impl fmt::Display for QuotaExceeded {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "配额超限（{}）：上限 {}，实际 {}",
            self.kind.label(),
            self.limit,
            self.used
        )
    }
}

impl std::error::Error for QuotaExceeded {}

/// 配额守卫：持有预算与当前用量，在每个阶段边界判定。
#[derive(Debug, Clone)]
pub struct QuotaGuard {
    /// 预算。
    budget: Budget,
    /// 最近一次检查点读到的用量。
    usage: Usage,
}

impl QuotaGuard {
    /// 从空用量开始。
    pub fn new(budget: Budget) -> QuotaGuard {
        QuotaGuard {
            budget,
            usage: Usage::default(),
        }
    }

    /// 从已有用量开始（内核把 `Task.usage` 交回来时用）。
    pub fn with_usage(budget: Budget, usage: Usage) -> QuotaGuard {
        QuotaGuard { budget, usage }
    }

    /// 当前预算。
    pub fn budget(&self) -> Budget {
        self.budget
    }

    /// 最近一次检查点读到的用量。
    pub fn usage(&self) -> Usage {
        self.usage
    }

    /// 阶段边界检查：先把计量器读数存入用量，再逐项判定。
    ///
    /// 判定顺序与 [`Usage::exceeded`] 一致，每一项各自比较，不会漏判。
    pub fn checkpoint(
        &mut self,
        meter: &dyn ResourceMeter,
        _stage: Stage,
    ) -> Result<(), QuotaExceeded> {
        self.usage = Usage {
            cpu_time: meter.cpu_time(),
            memory_bytes: meter.memory_bytes(),
            wall_time: meter.wall_time(),
            network_bytes: meter.network_bytes(),
            documents: meter.documents(),
        };
        match self.usage.exceeded(&self.budget) {
            Some(kind) => Err(QuotaExceeded {
                kind,
                limit: format_limit(&self.budget, kind),
                used: format_used(&self.usage, kind),
            }),
            None => Ok(()),
        }
    }
}

/// 上限的可读表示（含配额项名）。
fn format_limit(budget: &Budget, kind: QuotaKind) -> String {
    let value = match kind {
        QuotaKind::Documents => budget.max_documents.to_string(),
        QuotaKind::Memory => budget
            .max_memory_bytes
            .map(|bytes| format!("{bytes} 字节"))
            .unwrap_or_else(|| "不限".to_string()),
        QuotaKind::CpuTime => format!("{:?}", budget.cpu_time),
        QuotaKind::WallTime => format!("{:?}", budget.wall_time),
        QuotaKind::NetworkBytes => budget
            .network_bytes
            .map(|bytes| format!("{bytes} 字节"))
            .unwrap_or_else(|| "不限".to_string()),
    };
    format!("{}={value}", kind.label())
}

/// 用量的可读表示（含配额项名）。
fn format_used(usage: &Usage, kind: QuotaKind) -> String {
    let value = match kind {
        QuotaKind::Documents => usage.documents.to_string(),
        QuotaKind::Memory => format!("{} 字节", usage.memory_bytes),
        QuotaKind::CpuTime => format!("{:?}", usage.cpu_time),
        QuotaKind::WallTime => format!("{:?}", usage.wall_time),
        QuotaKind::NetworkBytes => format!("{} 字节", usage.network_bytes),
    };
    format!("{}={value}", kind.label())
}

/// 由平台计量与调度器已知量拼出的计量器。
///
/// `cpu_time` / `memory_bytes` 取自 `zl-platform` 的安全函数；平台不支持时
/// 走零值降级，墙钟与文档数由调用方直接给，所以降级路径仍可判定。
pub struct PlatformMeter {
    /// CPU 时间（平台不支持时为 `None`）。
    pub cpu: Option<Duration>,
    /// 进程内存（平台不支持时为 `None`）。
    pub memory: Option<u64>,
    /// 墙钟时间。
    pub wall: Duration,
    /// 并发文档数。
    pub documents: u32,
    /// 网络流量字节数。
    pub network: u64,
}

impl PlatformMeter {
    /// 从平台读数构造；墙钟与文档数由调度器提供。
    pub fn new(wall: Duration, documents: u32, network: u64) -> PlatformMeter {
        let cpu = zl_platform::quota::thread_cpu_time();
        let memory = zl_platform::quota::process_memory().map(|value| value.private_bytes);
        PlatformMeter {
            cpu,
            memory,
            wall,
            documents,
            network,
        }
    }
}

impl ResourceMeter for PlatformMeter {
    fn cpu_time(&self) -> Duration {
        self.cpu.unwrap_or(Duration::ZERO)
    }

    fn memory_bytes(&self) -> u64 {
        self.memory.unwrap_or(0)
    }

    fn wall_time(&self) -> Duration {
        self.wall
    }

    fn documents(&self) -> u32 {
        self.documents
    }

    fn network_bytes(&self) -> u64 {
        self.network
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 阶段标签为中文() {
        for stage in [
            Stage::Load,
            Stage::Style,
            Stage::Layout,
            Stage::Paint,
            Stage::Extract,
            Stage::Step,
        ] {
            assert!(!stage.label().is_empty());
        }
    }

    #[test]
    fn 超限文案含配额项名() {
        let error = QuotaExceeded {
            kind: QuotaKind::WallTime,
            limit: "墙钟时间=50ms".to_string(),
            used: "墙钟时间=60ms".to_string(),
        };
        let text = error.to_string();
        assert!(text.contains("墙钟时间"), "实际文案：{text}");
    }
}
