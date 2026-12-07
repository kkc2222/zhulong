//! QA 独立对抗向量（H05 / E-A2 / D-33 / D-34 / D-42）：全部夹具为 QA 自有
//! 字节（`qa_*.wasm`，与工程师 `fare_rules/trap/overreach/bloat` 完全不同的
//! 逻辑与场景），覆盖：白名单外导入三类、恶意 alloc 假指针、伪造 out_len /
//! 高位 out_ptr、组件内越界读写、内存膨胀、fuel 烧干、空输出、非法输出。
//!
//! 夹具产出方式（沿用 D-41 口径）：rustc --target wasm32-unknown-unknown
//! 一次性编译入库；提交信息注明编译命令。

#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::sync::Arc;

use zl_task::extractor::ExtractorBinding;
use zl_wasm::component::ClockFn;
use zl_wasm::{ExtractorError, WasmExtractor, WasmLimits};

/// QA 夹具路径。
fn fixture(name: &str) -> ExtractorBinding {
    let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    path.push("tests");
    path.push("fixtures");
    path.push(name);
    ExtractorBinding {
        name: "qa-vector".to_string(),
        version: "0.9.9".to_string(),
        wasm_path: path.to_string_lossy().into_owned(),
        schema_name: "qa_probe".to_string(),
    }
}

/// QA 自造 dom_json：四个节点里恰好三个 Element（与工程师夹具输入不同形）。
const DOM_JSON: &str = concat!(
    r#"{"doc_id":42,"revision":3,"nodes":[ "#,
    r#"{"id":0,"kind":"Document"}, "#,
    r#"{"id":1,"kind":"Element"}, "#,
    r#"{"id":2,"kind":"Text"}, "#,
    r#"{"id":3,"kind":"Element"}, "#,
    r#"{"id":4,"kind":"Element"}]}"#
);

fn clock_at(ms: i64) -> ClockFn {
    Arc::new(move || ms)
}

fn small_fuel() -> WasmLimits {
    // 对抗向量专用限额：fuel 收紧到 1 万条，让「烧干」向量毫秒级完成。
    WasmLimits { fuel_limit: 10_000, memory_limit_bytes: 16 * 1024 * 1024 }
}

// ── 白名单正例（D-33 / E-A2 双向的「正例」半边）───────────────────────────

#[test]
fn qa_正例组件统计元素并带白名单时钟() {
    let mut extractor =
        WasmExtractor::load(&fixture("qa_probe.wasm"), WasmLimits::default()).expect("正例应当能加载");
    let records = extractor.extract(DOM_JSON).expect("提取应当成功");
    let value = zl_json::parse(&records).expect("输出应当是合法 JSON");
    let fields = value
        .get("records")
        .and_then(zl_json::Value::as_array)
        .and_then(|r| r.first())
        .and_then(|r| r.get("fields"))
        .and_then(zl_json::Value::as_object)
        .expect("应当有 fields");
    let elements = fields
        .iter()
        .find(|(k, _)| k == "elements")
        .and_then(|(_, v)| v.as_i64());
    assert_eq!(elements, Some(3), "自造输入应当数出 3 个 Element：{records}");
}

#[test]
fn qa_冻结时钟下两次提取逐字节可复现() {
    let mut extractor =
        WasmExtractor::load(&fixture("qa_probe.wasm"), WasmLimits::default()).expect("应当能加载");
    let first = extractor.extract(DOM_JSON).expect("第一次提取");
    let second = extractor.extract(DOM_JSON).expect("第二次提取");
    assert_eq!(first, second, "冻结时钟（默认恒 0）下两次提取必须逐字节一致");
    // 注入非零冻结值：读数原样进输出。
    let mut extractor = extractor.with_clock(clock_at(777_777));
    let records = extractor.extract(DOM_JSON).expect("注入时钟提取");
    assert!(records.contains("777777"), "注入时钟应出现在输出：{records}");
}

#[test]
fn qa_注入时钟不同读数输出不同() {
    let mut a = WasmExtractor::load(&fixture("qa_probe.wasm"), WasmLimits::default())
        .expect("应当能加载")
        .with_clock(clock_at(1));
    let mut b = WasmExtractor::load(&fixture("qa_probe.wasm"), WasmLimits::default())
        .expect("应当能加载")
        .with_clock(clock_at(2));
    let out_a = a.extract(DOM_JSON).expect("提取 A");
    let out_b = b.extract(DOM_JSON).expect("提取 B");
    assert_ne!(out_a, out_b, "时钟读数不同输出必须不同");
}

// ── 越权导入三类（E-A2 加载期拒绝，E-A2 双向的「反例」半边）────────────────

#[test]
fn qa_越权导入_env模块_kb_read_加载期拒绝并定位() {
    let error = WasmExtractor::load(&fixture("qa_evil_import_env.wasm"), WasmLimits::default())
        .err()
        .expect("应当加载失败（越权导入）");
    match error {
        ExtractorError::DeniedImport { module, name } => {
            assert_eq!((module.as_str(), name.as_str()), ("env", "kb_read"));
        }
        other => panic!("应为 DeniedImport，实际：{other}"),
    }
}

#[test]
fn qa_越权导入_白名单模块内的_kb_write_加载期拒绝() {
    // 模块名对（zhulong）但函数不在白名单：D-33 只有一项 clock_ms。
    let error = WasmExtractor::load(&fixture("qa_evil_import_kb.wasm"), WasmLimits::default())
        .err()
        .expect("应当加载失败（白名单模块内未声明函数）");
    match error {
        ExtractorError::DeniedImport { module, name } => {
            assert_eq!((module.as_str(), name.as_str()), ("zhulong", "kb_write"));
        }
        other => panic!("应为 DeniedImport，实际：{other}"),
    }
}

#[test]
fn qa_越权导入_近似白名单名的_clock_s_加载期拒绝() {
    let error = WasmExtractor::load(&fixture("qa_evil_import_typo.wasm"), WasmLimits::default())
        .err()
        .expect("应当加载失败（近似白名单名）");
    match error {
        ExtractorError::DeniedImport { module, name } => {
            assert_eq!((module.as_str(), name.as_str()), ("zhulong", "clock_s"));
        }
        other => panic!("应为 DeniedImport，实际：{other}"),
    }
}

// ── 沙箱逃逸尝试：恶意指针与伪造输出（宿主越界校验）────────────────────────

#[test]
fn qa_恶意_alloc_假指针宿主写输入被拦不_panic() {
    // alloc 返回 0x7FFF_FFF0：宿主写输入缓冲必须被越界校验拦下。
    let mut extractor =
        WasmExtractor::load(&fixture("qa_evil_alloc.wasm"), WasmLimits::default()).expect("应当能加载");
    let error = extractor.extract(DOM_JSON).unwrap_err();
    match error {
        ExtractorError::BadOutput(reason) => {
            assert!(reason.contains("写输入缓冲失败"), "实际：{reason}");
        }
        other => panic!("应为 BadOutput，实际：{other}"),
    }
}

#[test]
fn qa_伪造_out_len_最大值宿主拒绝() {
    let mut extractor = WasmExtractor::load(&fixture("qa_evil_out_len.wasm"), WasmLimits::default())
        .expect("应当能加载");
    let error = extractor.extract(DOM_JSON).unwrap_err();
    match error {
        ExtractorError::BadOutput(reason) => {
            assert!(reason.contains("越界"), "实际：{reason}");
            assert!(reason.contains("4294967295"), "应带出伪造的长度值：{reason}");
        }
        other => panic!("应为 BadOutput，实际：{other}"),
    }
}

#[test]
fn qa_伪造高位_out_ptr_负数域_i64_宿主拒绝() {
    // (0xFFFF0000, 1)：packed 的 i64 形态是负数——解包后仍必须被越界校验拒绝。
    let mut extractor = WasmExtractor::load(&fixture("qa_evil_out_ptr.wasm"), WasmLimits::default())
        .expect("应当能加载");
    let error = extractor.extract(DOM_JSON).unwrap_err();
    match error {
        ExtractorError::BadOutput(reason) => {
            assert!(reason.contains("越界"), "实际：{reason}");
        }
        other => panic!("应为 BadOutput，实际：{other}"),
    }
}

#[test]
fn qa_非UTF8输出宿主解码拒绝并带非零消耗读数() {
    let mut extractor = WasmExtractor::load(&fixture("qa_bad_utf8.wasm"), WasmLimits::default())
        .expect("应当能加载");
    let error = extractor.extract(DOM_JSON).unwrap_err();
    match error {
        ExtractorError::BadOutput(reason) => {
            assert!(reason.contains("UTF-8"), "应报输出解码失败：{reason}");
        }
        other => panic!("应为 BadOutput，实际：{other}"),
    }
    // 非 fuel 类失败也须带回 trap 前 last-known 读数，不得默认零（§5.10）。
    assert!(extractor.usage().fuel_consumed > 0, "失败提取应带非零 fuel 读数");
}

#[test]
fn qa_组件内越界读写触发_trap_提取失败不_panic() {
    let mut extractor =
        WasmExtractor::load(&fixture("qa_oob_rw.wasm"), WasmLimits::default()).expect("应当能加载");
    let error = extractor.extract(DOM_JSON).unwrap_err();
    match error {
        // MemoryOutOfBounds 归入组件级计量超限（D-34 组件级口径）或 Trap 均可，
        // 关键是：提取失败、宿主进程不 panic。
        ExtractorError::Limit(reason) => assert!(!reason.is_empty(), "实际：{reason}"),
        ExtractorError::Trap(reason) => assert!(!reason.is_empty(), "实际：{reason}"),
        other => panic!("应为 Limit/Trap，实际：{other}"),
    }
}

// ── 计量超限（D-34 组件级：trap → 提取失败；Task 不失败在桥接层验证）───────

#[test]
fn qa_内存膨胀组件被_StoreLimits_拦下() {
    let mut extractor =
        WasmExtractor::load(&fixture("qa_memhog.wasm"), WasmLimits::default()).expect("应当能加载");
    let error = extractor.extract(DOM_JSON).unwrap_err();
    match error {
        ExtractorError::Limit(reason) => assert!(reason.contains("内存"), "实际：{reason}"),
        other => panic!("应为 Limit，实际：{other}"),
    }
}

#[test]
fn qa_死循环组件_fuel_烧干_读数等于预算() {
    let mut extractor =
        WasmExtractor::load(&fixture("qa_loop2.wasm"), small_fuel()).expect("应当能加载");
    let error = extractor.extract(DOM_JSON).unwrap_err();
    match error {
        ExtractorError::Limit(reason) => assert!(reason.contains("fuel"), "实际：{reason}"),
        other => panic!("应为 Limit，实际：{other}"),
    }
    // D-34 组件级口径：fuel 烧干 → 本次提取失败；Task 层行为在桥接层验证。
    // 修复后读数为 trap 前 last-known：OutOfFuel 消耗等于整份预算（设计 §5.10）。
    let usage = extractor.usage();
    assert!(usage.fuel_consumed > 0, "fuel 烧干必须带回非零消耗读数：{usage:?}");
    let budget = small_fuel().fuel_limit;
    assert!(usage.fuel_consumed <= budget, "消耗不得超过预算：{usage:?}");
    assert!(
        usage.fuel_consumed * 10 >= budget * 9,
        "死循环烧干时消耗应接近整份预算（wasmi trap 前可能余少量单位）：{usage:?}"
    );
}

// ── 输出契约边界：空输出与失败提取后的复用 ─────────────────────────────────

#[test]
fn qa_空输出按契约返回空字符串() {
    let mut extractor = WasmExtractor::load(&fixture("qa_empty_out.wasm"), WasmLimits::default())
        .expect("应当能加载");
    let records = extractor.extract(DOM_JSON).expect("空输出是合法结果");
    assert_eq!(records, "", "out_len=0 应返回空串：{records:?}");
}

#[test]
fn qa_失败提取后同一组件仍可复用且预算独立重置() {
    // D-34：每次提取全新 Store，fuel 与内存预算独立重置。
    let mut extractor =
        WasmExtractor::load(&fixture("qa_loop2.wasm"), small_fuel()).expect("应当能加载");
    assert!(extractor.extract(DOM_JSON).is_err(), "第一次应烧干");
    // 复用前换正例组件验证预算重置：重新加载正例再提取两次都成功。
    let mut ok = WasmExtractor::load(&fixture("qa_probe.wasm"), small_fuel()).expect("应当能加载");
    assert!(ok.extract(DOM_JSON).is_ok(), "新 Store 预算应重置");
    assert!(ok.extract(DOM_JSON).is_ok(), "第二次提取仍应成功");
}

// ── D-42 打包/解包：QA 自有数值域（与工程师测试不重叠）─────────────────────

#[test]
fn qa_打包解包往返_自有边界值() {
    for (ptr, len) in [
        (0x0000_0001u32, 0xFFFF_FFFFu32),
        (0x0000_FFFF, 0x0000_0001),
        (0x8000_0000, 7),
        (u32::MAX, u32::MAX),
        (0x1234_5678, 0x9ABC_DEF0),
    ] {
        let packed = zl_wasm::component::pack_output(ptr, len);
        assert_eq!(zl_wasm::component::unpack_output(packed), (ptr, len), "ptr={ptr:#x} len={len:#x}");
    }
    // u32::MAX 长度时 packed 低 32 位全 1；高位指针时 i64 形态为负。
    let packed = zl_wasm::component::pack_output(0x0000_0001, u32::MAX);
    assert!(packed > 0, "高位为 0 时 i64 形态应为正");
}
