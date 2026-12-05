//! E-A2 双向验收（D-33）：白名单内正例调用成功；未注册导入在加载期即拒绝
//! 并携带拒绝定位（供时间线 `category="wasm_denied"` 事件）。

use std::path::PathBuf;

use zl_task::extractor::ExtractorBinding;
use zl_wasm::{WasmExtractor, WasmLimits};

/// 夹具路径。
fn fixture_path(name: &str) -> String {
    let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    path.push("tests");
    path.push("fixtures");
    path.push(name);
    path.to_string_lossy().into_owned()
}

#[test]
fn 白名单外导入加载期被拒并带定位() {
    // overreach 夹具导入了 kb/kb_read（模拟直读知识库）——宿主注册表没有这一项。
    let binding = ExtractorBinding {
        name: "overreach".to_string(),
        version: "1.0.0".to_string(),
        wasm_path: fixture_path("overreach.wasm"),
        schema_name: "fare_rules".to_string(),
    };
    let error = WasmExtractor::load(&binding, WasmLimits::default())
        .err()
        .expect("越权导入的组件应当被拒");
    match error {
        zl_wasm::ExtractorError::DeniedImport { module, name } => {
            assert_eq!(module, "kb");
            assert_eq!(name, "kb_read");
        }
        other => panic!("应当是 DeniedImport，实际：{other}"),
    }
}

#[test]
fn 白名单内导入的组件加载成功() {
    // 正例：fare_rules 导入 zhulong/zhulong_clock_ms（D-33 首版唯一白名单项）。
    let binding = ExtractorBinding {
        name: "fare-rules".to_string(),
        version: "1.0.0".to_string(),
        wasm_path: fixture_path("fare_rules.wasm"),
        schema_name: "fare_rules".to_string(),
    };
    let extractor =
        WasmExtractor::load(&binding, WasmLimits::default()).expect("白名单内导入应当放行");
    assert_eq!(extractor.binding().name, "fare-rules");
}

#[test]
fn 模块名对但函数名不在白名单同样被拒() {
    // 手工字节：导入 zhulong/kb_read（模块名合法、函数名不在白名单）。
    let bytes: Vec<u8> = [
        0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00, // 头
        0x01, 0x05, 0x01, 0x60, 0x00, 0x01, 0x7F, // 类型段：() -> i32
        0x02, 0x13, 0x01, // 导入段：1 项
        0x07, b'z', b'h', b'u', b'l', b'o', b'n', b'g', // 模块名 zhulong
        0x07, b'k', b'b', b'_', b'r', b'e', b'a', b'd', // 函数名 kb_read
        0x00, 0x00, // 函数导入，类型 0
    ]
    .to_vec();
    let mut path = std::env::temp_dir();
    path.push(format!("zl_wasm_probe_{}_import.wasm", std::process::id()));
    std::fs::write(&path, &bytes).expect("应当能写探针文件");
    let binding = ExtractorBinding {
        name: "probe".to_string(),
        version: "1.0.0".to_string(),
        wasm_path: path.to_string_lossy().into_owned(),
        schema_name: "probe".to_string(),
    };
    let error = WasmExtractor::load(&binding, WasmLimits::default())
        .err()
        .expect("函数名不在白名单应当被拒");
    let _ = std::fs::remove_file(&path);
    match error {
        zl_wasm::ExtractorError::DeniedImport { module, name } => {
            assert_eq!(module, "zhulong");
            assert_eq!(name, "kb_read");
        }
        other => panic!("应当是 DeniedImport，实际：{other}"),
    }
}
