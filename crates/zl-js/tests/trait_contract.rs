//! M6-05 / M6-06：`ScriptEngine` 可注入契约、零引擎依赖、诚实桩行为。

#![forbid(unsafe_code)]

use zl_js::engine::ScriptEngine;
use zl_js::{
    fake_factory, stub_factory, CallRecord, EngineFactory, FakeEngine, JsErrorKind, StubAction,
    StubScriptEngine, Value,
};

/// 编译期断言：任何实现 `ScriptEngine` 的类型都能传给宿主工厂。
fn accepts_factory(_factory: EngineFactory) {}

#[test]
fn 两种实现都能作为工厂传入且无需改绑定层() {
    accepts_factory(stub_factory);
    accepts_factory(fake_factory);
    let mut stub = stub_factory();
    let _ = stub.eval("未注册", "<测试>");
    let _fake = fake_factory();
    assert_eq!(FakeEngine::new().calls.len(), 0);
}

#[test]
fn 依赖表中不出现任何具体引擎名() {
    let manifest = include_str!("../Cargo.toml").to_ascii_lowercase();
    for engine in ["boa", "quickjs", "deno_core", "v8", "rquickjs", "serde", "tokio"] {
        assert!(!manifest.contains(engine), "不得出现未批准依赖 {engine}");
    }
}

#[test]
fn 桩对未知脚本明确拒绝而不是假成功() {
    let mut engine = StubScriptEngine::new();
    let error = engine.eval("let x = 1 + 1; x", "<页面脚本>").unwrap_err();
    assert_eq!(error.kind, JsErrorKind::UnsupportedByStub);
    assert!(error.message.contains("桩实现，不执行真实 JavaScript"));
    assert!(error.message.contains("let x = 1 + 1; x"), "错误要带定位信息");
}

#[test]
fn 桩全方法实现且未知对象不返回伪造结果() {
    let mut engine = StubScriptEngine::new();
    let class = engine.define_class("Rect", None, &[]).unwrap();
    let handle = engine.wrap(class, 7).unwrap();
    assert_eq!(engine.unwrap(handle), Some(7));
    assert_eq!(engine.get_property(handle, "不存在").unwrap(), Value::Undefined);
    assert!(engine.call(handle, Value::Null, &[]).is_err(), "桩不执行真实函数调用");
    engine.run_microtasks();
}

#[test]
fn 替身记录宿主调用序列与参数() {
    let mut engine = FakeEngine::new();
    let _ = engine.eval("STUB:rect", "<桩>");
    let _ = engine.define_global("window", Value::Int(1));
    assert_eq!(
        engine.calls[0],
        CallRecord {
            name: "eval".to_string(),
            args: vec![Value::String("STUB:rect".to_string()), Value::String("<桩>".to_string())],
            this: None,
        }
    );
    assert_eq!(engine.records_of("define_global").len(), 1);
}

#[test]
fn 预注册桩指令可驱动宿主调用而不会执行真实脚本() {
    let mut engine = StubScriptEngine::new();
    engine.register(
        "STUB:rect",
        StubAction::CallHost {
            name: "getBoundingClientRect".to_string(),
            args: vec![Value::Int(1)],
        },
    );
    assert_eq!(engine.eval("STUB:rect", "<桩>").unwrap(), Value::Undefined);
    assert_eq!(
        engine.take_pending_call(),
        Some(("getBoundingClientRect".to_string(), vec![Value::Int(1)]))
    );
    assert!(!engine.has_pending_call());
}
