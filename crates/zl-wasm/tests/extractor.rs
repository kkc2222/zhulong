//! E-A1 验收：加载合法提取夹具，`extract(dom_json) -> records_json` 往返；
//! 白名单时钟注入生效；缺必需导出 / 缺导出签名的组件加载期即拒。

use std::path::PathBuf;
use std::sync::Arc;

use zl_json::{parse, Value};
use zl_task::extractor::ExtractorBinding;
use zl_wasm::component::ClockFn;
use zl_wasm::{ExtractorError, WasmExtractor, WasmLimits};

/// 夹具路径（D-41：预编译字节入库，测试只读加载）。
fn fixture(name: &str) -> ExtractorBinding {
    let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    path.push("tests");
    path.push("fixtures");
    path.push(name);
    ExtractorBinding {
        name: "fare-rules".to_string(),
        version: "1.0.0".to_string(),
        wasm_path: path.to_string_lossy().into_owned(),
        schema_name: "fare_rules".to_string(),
    }
}

/// 两个 Element 节点的 dom_json（D-33 冻结时钟下输入确定）。
const DOM_JSON: &str = r#"{"nodes":[{"id":0,"kind":"Document"},{"id":1,"kind":"Element"},{"id":2,"kind":"Element"}]}"#;

fn clock_at(ms: i64) -> ClockFn {
    Arc::new(move || ms)
}

#[test]
fn 夹具往返输出_records_json_并统计元素数() {
    let mut extractor =
        WasmExtractor::load(&fixture("fare_rules.wasm"), WasmLimits::default())
            .expect("合法夹具应当能加载");
    let records_json = extractor
        .extract(DOM_JSON)
        .expect("提取应当成功");
    let value = parse(&records_json).expect("输出应当是合法 JSON");
    let records = value
        .get("records")
        .and_then(Value::as_array)
        .expect("应当有 records 数组");
    assert_eq!(records.len(), 1, "实际：{records_json}");
    let record = &records[0];
    assert_eq!(record.get("schema").and_then(Value::as_str), Some("fare_rules"));
    let fields = record.get("fields").and_then(Value::as_object).expect("应当有 fields");
    let elements = fields
        .iter()
        .find(|(key, _)| key == "elements")
        .and_then(|(_, value)| value.as_i64());
    assert_eq!(elements, Some(2), "两个 Element 节点；实际：{records_json}");
    // E-A1：fields 保持 JSON 对象形态，来源标注由桥接层写入（见 zl-kernel 桥接测试）。
}

#[test]
fn 内核注入时钟经白名单进入输出() {
    // D-33：白名单只读时钟读内核注入值；冻结时钟下读数恒定、可复现。
    let mut extractor = WasmExtractor::load(&fixture("fare_rules.wasm"), WasmLimits::default())
        .expect("合法夹具应当能加载")
        .with_clock(clock_at(12_345));
    let records_json = extractor.extract(DOM_JSON).expect("提取应当成功");
    let value = parse(&records_json).expect("输出应当是合法 JSON");
    let fields = value
        .get("records")
        .and_then(Value::as_array)
        .and_then(|records| records.first())
        .and_then(|record| record.get("fields"))
        .and_then(Value::as_object)
        .expect("应当有 fields");
    let clock_ms = fields
        .iter()
        .find(|(key, _)| key == "clock_ms")
        .and_then(|(_, value)| value.as_i64());
    assert_eq!(clock_ms, Some(12_345), "注入时钟应原样出现在输出；实际：{records_json}");
}

#[test]
fn 提取后计量读数非零() {
    let mut extractor =
        WasmExtractor::load(&fixture("fare_rules.wasm"), WasmLimits::default())
            .expect("合法夹具应当能加载");
    extractor.extract(DOM_JSON).expect("提取应当成功");
    let usage = extractor.usage();
    assert!(usage.fuel_consumed > 0, "fuel 消耗应当大于 0；实际：{usage:?}");
    assert!(usage.memory_bytes > 0, "线性内存峰值应当大于 0；实际：{usage:?}");
}

#[test]
fn 缺必需导出的组件加载期被拒() {
    // 最小合法 wasm（魔数 + 版本号，无任何导出）→ 缺 memory。
    let empty_wasm: &[u8] = &[0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00];
    let mut path = std::env::temp_dir();
    path.push(format!("zl_wasm_probe_{}.wasm", std::process::id()));
    std::fs::write(&path, empty_wasm).expect("应当能写探针文件");
    let binding = ExtractorBinding {
        name: "probe".to_string(),
        version: "1.0.0".to_string(),
        wasm_path: path.to_string_lossy().into_owned(),
        schema_name: "probe".to_string(),
    };
    let error = WasmExtractor::load(&binding, WasmLimits::default())
        .err()
        .expect("缺导出的组件应当被拒");
    let _ = std::fs::remove_file(&path);
    assert_eq!(error, ExtractorError::MissingExport("memory"), "实际：{error}");
}

#[test]
fn 缺_alloc_导出的组件加载期被拒() {
    // 只导出 memory 的最小模块：缺 alloc/extract，逐一报缺哪一个。
    let bytes: Vec<u8> = [
        0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00, // 头
        0x05, 0x03, 0x01, 0x00, 0x01, // 内存段：1 个下限 1 页
        0x07, 0x0A, 0x01, 0x06, b'm', b'e', b'm', b'o', b'r', b'y', 0x02, 0x00, // 导出 memory
    ]
    .to_vec();
    let mut path = std::env::temp_dir();
    path.push(format!("zl_wasm_probe_{}_abi.wasm", std::process::id()));
    std::fs::write(&path, &bytes).expect("应当能写探针文件");
    let binding = ExtractorBinding {
        name: "probe".to_string(),
        version: "1.0.0".to_string(),
        wasm_path: path.to_string_lossy().into_owned(),
        schema_name: "probe".to_string(),
    };
    let error = WasmExtractor::load(&binding, WasmLimits::default())
        .err()
        .expect("缺 alloc/extract 的组件应当被拒");
    let _ = std::fs::remove_file(&path);
    assert_eq!(error, ExtractorError::MissingExport("alloc"), "实际：{error}");
}
