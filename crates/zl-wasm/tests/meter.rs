//! D-34 组件级计量验收：死循环夹具 fuel 耗尽 → trap → 本次提取失败（任务
//! 不必然失败）；内存膨胀夹具 → growth trap；计量读数走 WasmMeter 折算。

use std::path::PathBuf;

use zl_task::extractor::ExtractorBinding;
use zl_wasm::{ExtractorError, WasmExtractor, WasmLimits, WasmMeter};

/// 夹具路径。
fn fixture(name: &str) -> ExtractorBinding {
    let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    path.push("tests");
    path.push("fixtures");
    path.push(name);
    ExtractorBinding {
        name: "probe".to_string(),
        version: "1.0.0".to_string(),
        wasm_path: path.to_string_lossy().into_owned(),
        schema_name: "probe".to_string(),
    }
}

/// 缩小的限额：测试不必真烧一亿条 fuel。
fn tight_fuel() -> WasmLimits {
    WasmLimits { fuel_limit: 100_000, memory_limit_bytes: 16 * 1024 * 1024 }
}

#[test]
fn 死循环夹具_fuel_耗尽_提取失败() {
    let mut extractor =
        WasmExtractor::load(&fixture("trap.wasm"), tight_fuel()).expect("夹具应当能加载");
    let error = extractor
        .extract(r#"{"nodes":[]}"#)
        .err()
        .expect("死循环组件应当被 fuel 截停");
    match error {
        ExtractorError::Limit(reason) => {
            assert!(reason.contains("fuel"), "应当指出 fuel 耗尽：{reason}");
        }
        other => panic!("应当是 Limit，实际：{other}"),
    }
    // D-34：提取失败是组件级事件；WasmExtractor 本身可继续复用（每次提取
    // 独立 Store，fuel 预算重置）。
    let error = extractor.extract(r#"{"nodes":[]}"#).err().expect("第二次同样超限");
    assert!(matches!(error, ExtractorError::Limit(_)));
}

#[test]
fn 内存膨胀夹具_线性内存超限_提取失败() {
    // bloat 夹具一次性 grow 64 MiB > 1 MiB 上限 → growth trap。
    let limits = WasmLimits { fuel_limit: 100_000_000, memory_limit_bytes: 1024 * 1024 };
    let mut extractor =
        WasmExtractor::load(&fixture("bloat.wasm"), limits).expect("夹具应当能加载");
    let error = extractor
        .extract(r#"{"nodes":[]}"#)
        .err()
        .expect("内存膨胀组件应当被截停");
    match error {
        ExtractorError::Limit(reason) => {
            assert!(reason.contains("线性内存"), "应当指出内存超限：{reason}");
        }
        other => panic!("应当是 Limit，实际：{other}"),
    }
}

#[test]
fn 计量读数折算进_task_级用量() {
    // 合法组件成功提取后：WasmMeter 折算结果进 Usage（E-A3）。
    let mut binding = fixture("fare_rules.wasm");
    binding.schema_name = "fare_rules".to_string();
    let mut extractor =
        WasmExtractor::load(&binding, WasmLimits::default()).expect("夹具应当能加载");
    extractor.extract(r#"{"nodes":[{"kind":"Element"}]}"#).expect("提取应当成功");
    let mut meter = WasmMeter::new();
    meter.record(extractor.usage());
    meter.set_cpu_time(std::time::Duration::from_millis(3));
    let usage = meter.to_usage();
    assert!(usage.memory_bytes > 0, "内存峰值应当折算进用量；实际：{usage:?}");
    assert_eq!(usage.cpu_time, std::time::Duration::from_millis(3));
    // fuel 不冒充 CPU/内存计量，只随时间线事件如实记录（诚实标注口径）。
    assert_eq!(usage.network_bytes, 0);
    assert_eq!(usage.documents, 0);
}
