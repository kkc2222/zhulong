//! E12 验收：五项配额逐项触发；降级路径仍能判墙钟与文档数。

use std::time::Duration;

use zl_sched::{QuotaGuard, ResourceMeter, Stage};
use zl_task::{Budget, QuotaKind, Usage};

/// 测试计量器：每个字段独立设置，便于逐项触发。
#[derive(Debug, Clone, Copy)]
struct Meter {
    cpu: Duration,
    memory: u64,
    wall: Duration,
    documents: u32,
    network: u64,
}

impl Default for Meter {
    fn default() -> Meter {
        Meter {
            cpu: Duration::ZERO,
            memory: 0,
            wall: Duration::ZERO,
            documents: 0,
            network: 0,
        }
    }
}

impl ResourceMeter for Meter {
    fn cpu_time(&self) -> Duration {
        self.cpu
    }

    fn memory_bytes(&self) -> u64 {
        self.memory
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

/// 降级计量器：只提供墙钟与文档数，其余走 trait 默认值。
struct DegradedMeter {
    wall: Duration,
    documents: u32,
}

impl ResourceMeter for DegradedMeter {
    fn wall_time(&self) -> Duration {
        self.wall
    }

    fn documents(&self) -> u32 {
        self.documents
    }
}

fn budget() -> Budget {
    Budget {
        max_documents: 2,
        max_memory_bytes: Some(100),
        cpu_time: Duration::from_secs(1),
        wall_time: Duration::from_secs(2),
        network_bytes: Some(50),
    }
}

#[test]
fn 五项配额分别触发且配额项互不相同() {
    let cases = [
        (Meter { documents: 3, ..Meter::default() }, QuotaKind::Documents),
        (Meter { memory: 101, ..Meter::default() }, QuotaKind::Memory),
        (Meter { cpu: Duration::from_millis(1001), ..Meter::default() }, QuotaKind::CpuTime),
        (Meter { wall: Duration::from_millis(2001), ..Meter::default() }, QuotaKind::WallTime),
        (Meter { network: 51, ..Meter::default() }, QuotaKind::NetworkBytes),
    ];
    let mut triggered = Vec::new();
    for (meter, expected) in cases {
        let mut guard = QuotaGuard::new(budget());
        let error = guard.checkpoint(&meter, Stage::Load).expect_err("这一项应当超限");
        assert_eq!(error.kind, expected);
        assert!(!error.limit.is_empty());
        assert!(!error.used.is_empty());
        triggered.push(error.kind);
    }
    triggered.sort_by_key(|kind| format!("{kind:?}"));
    let mut unique = triggered.clone();
    unique.dedup();
    assert_eq!(unique.len(), 5, "五个配额项必须互不相同");
}

#[test]
fn 恰好等于上限不算超限() {
    let meter = Meter {
        documents: 2,
        memory: 100,
        cpu: Duration::from_secs(1),
        wall: Duration::from_secs(2),
        network: 50,
    };
    let mut guard = QuotaGuard::new(budget());
    assert!(guard.checkpoint(&meter, Stage::Step).is_ok());
}

#[test]
fn 无上限的项永不触发() {
    let unrestricted = Budget { max_memory_bytes: None, network_bytes: None, ..budget() };
    let meter = Meter { memory: u64::MAX, network: u64::MAX, ..Meter::default() };
    let mut guard = QuotaGuard::new(unrestricted);
    assert!(guard.checkpoint(&meter, Stage::Layout).is_ok());
}

#[test]
fn 降级路径仍能判墙钟超限() {
    let meter = DegradedMeter { wall: Duration::from_millis(2001), documents: 0 };
    let mut guard = QuotaGuard::new(budget());
    let error = guard.checkpoint(&meter, Stage::Load).expect_err("墙钟应当超限");
    assert_eq!(error.kind, QuotaKind::WallTime);
    assert!(error.to_string().contains("墙钟时间"));
}

#[test]
fn 降级路径仍能判文档数超限() {
    let meter = DegradedMeter { wall: Duration::ZERO, documents: 3 };
    let mut guard = QuotaGuard::new(budget());
    let error = guard.checkpoint(&meter, Stage::Extract).expect_err("文档数应当超限");
    assert_eq!(error.kind, QuotaKind::Documents);
    assert!(error.to_string().contains("并发文档数"));
}

#[test]
fn 降级路径下不超限的用例正常通过() {
    let meter = DegradedMeter { wall: Duration::from_secs(1), documents: 1 };
    let mut guard = QuotaGuard::new(budget());
    assert!(guard.checkpoint(&meter, Stage::Style).is_ok());
}

#[test]
fn 检查点会把计量器读数存入_usage() {
    let meter = Meter { cpu: Duration::from_millis(5), memory: 7, network: 9, documents: 1, wall: Duration::from_millis(11) };
    let mut guard = QuotaGuard::new(budget());
    assert!(guard.checkpoint(&meter, Stage::Paint).is_ok());
    let usage: Usage = guard.usage();
    assert_eq!(usage.cpu_time, Duration::from_millis(5));
    assert_eq!(usage.memory_bytes, 7);
    assert_eq!(usage.network_bytes, 9);
    assert_eq!(usage.documents, 1);
    assert_eq!(usage.wall_time, Duration::from_millis(11));
}

#[test]
fn with_usage_从已有用量继续判定() {
    let usage = Usage { documents: 2, ..Usage::default() };
    let mut guard = QuotaGuard::with_usage(budget(), usage);
    let meter = Meter { documents: 3, ..Meter::default() };
    let error = guard.checkpoint(&meter, Stage::Step).expect_err("文档数应当超限");
    assert_eq!(error.kind, QuotaKind::Documents);
}

#[test]
fn 六个阶段均可作为检查点() {
    for stage in [
        Stage::Load,
        Stage::Style,
        Stage::Layout,
        Stage::Paint,
        Stage::Extract,
        Stage::Step,
    ] {
        let mut guard = QuotaGuard::new(budget());
        assert!(guard.checkpoint(&Meter::default(), stage).is_ok(), "{:?} 检查点", stage);
    }
}
