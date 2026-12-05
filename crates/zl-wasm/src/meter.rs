//! 提取器计量：限额、读数与 Task 级折算（D-34 / E-A3）。
//!
//! 组件级限额（[`WasmLimits`]，D-34 默认常量）：fuel 防死循环、线性内存
//! 字节数防膨胀，超限 → wasmi trap → 本次提取失败，**任务不必然失败**。
//! Task 级折算（[`WasmMeter::to_usage`]）：CPU 主口径 = 桥接层注入的
//! `PlatformMeter::thread_cpu_time` 线程读数（组件与宿主同线程，诚实标注）；
//! 内存 = 线性内存峰值字节数。折算结果并入 `Task.usage`，由步边界
//! `QuotaGuard::checkpoint` 判定（沿用 S-A2 既有 runner 行为）。

use std::time::Duration;

use zl_task::budget::Usage;

/// 组件级计量限额（D-34）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WasmLimits {
    /// 单次提取的 fuel 预算（wasmi 每条指令近似消耗 1 fuel）。
    pub fuel_limit: u64,
    /// 单次提取的线性内存上限（字节，对每块线性内存单独生效）。
    pub memory_limit_bytes: u64,
}

impl Default for WasmLimits {
    /// D-34 默认常量：fuel 一亿条（≈百毫秒级）、线性内存 16 MiB。
    fn default() -> WasmLimits {
        WasmLimits { fuel_limit: 100_000_000, memory_limit_bytes: 16 * 1024 * 1024 }
    }
}

/// 一次提取的计量读数（E-A3）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WasmUsage {
    /// 本次提取消耗的 fuel（近似指令条数，组件级守门的诚实标注）。
    pub fuel_consumed: u64,
    /// 线性内存峰值字节数（估算口径）。
    pub memory_bytes: u64,
}

/// 提取器计量器：累计组件级读数并折算为 Task 级用量（E-A3 / D-34）。
#[derive(Debug, Clone, Default)]
pub struct WasmMeter {
    /// 最近一次（或累计）组件读数。
    usage: WasmUsage,
    /// CPU 时间（主口径：线程 CPU 时间，由桥接层注入）。
    cpu_time: Duration,
    /// 墙钟时间（由桥接层注入）。
    wall_time: Duration,
}

impl WasmMeter {
    /// 新建计量器（零读数起步）。
    pub fn new() -> WasmMeter {
        WasmMeter::default()
    }

    /// 记录一次提取的组件级读数。
    pub fn record(&mut self, usage: WasmUsage) {
        self.usage = usage;
    }

    /// 注入 CPU 主口径读数（线程 CPU 时间，E12 既有精确口径）。
    pub fn set_cpu_time(&mut self, cpu_time: Duration) {
        self.cpu_time = cpu_time;
    }

    /// 注入墙钟时间。
    pub fn set_wall_time(&mut self, wall_time: Duration) {
        self.wall_time = wall_time;
    }

    /// 组件级读数。
    pub fn usage(&self) -> WasmUsage {
        self.usage
    }

    /// 折算为 `zl_task::budget::Usage`（并入 `Task.usage`，走步边界判定）。
    ///
    /// 口径诚实标注：CPU = 线程读数；内存 = 线性内存峰值；fuel 不折算成
    /// CPU/内存（避免冒充精确计量），只随时间线事件如实记录。
    pub fn to_usage(&self) -> Usage {
        Usage {
            memory_bytes: self.usage.memory_bytes,
            cpu_time: self.cpu_time,
            wall_time: self.wall_time,
            network_bytes: 0,
            documents: 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{WasmLimits, WasmMeter, WasmUsage};

    #[test]
    fn 默认限额为_d34_常量() {
        let limits = WasmLimits::default();
        assert_eq!(limits.fuel_limit, 100_000_000);
        assert_eq!(limits.memory_limit_bytes, 16 * 1024 * 1024);
    }

    #[test]
    fn 读数折算进_task_级用量且网络与文档恒为零() {
        let mut meter = WasmMeter::new();
        meter.record(WasmUsage { fuel_consumed: 42, memory_bytes: 7 * 1024 });
        meter.set_cpu_time(Duration::from_millis(5));
        meter.set_wall_time(Duration::from_millis(9));
        let usage = meter.to_usage();
        assert_eq!(usage.memory_bytes, 7 * 1024);
        assert_eq!(usage.cpu_time, Duration::from_millis(5));
        assert_eq!(usage.wall_time, Duration::from_millis(9));
        assert_eq!(usage.network_bytes, 0);
        assert_eq!(usage.documents, 0);
    }
}
