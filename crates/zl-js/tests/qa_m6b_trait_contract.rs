//! C2 验收：QA 自造最小 `ScriptEngine` 实现注入 `EngineFactory` 编译通过。
//!
//! 证明 trait 方法集未漂移、`EngineFactory` 仍是 `fn() -> Box<dyn ScriptEngine>`；
//! 最小实现是诚实桩，对未知源码拒绝，不伪造「JS 能跑」。

#![forbid(unsafe_code)]

use zl_js::engine::{EngineFactory, HostFn, ScriptEngine};
use zl_js::value::{ClassId, JsError, JsErrorKind, ObjectHandle, Value};

/// QA 自造最小实现：只回答两个固定源码，其余一律诚实拒绝。
struct MinimalQaEngine;

impl ScriptEngine for MinimalQaEngine {
    fn eval(&mut self, source: &str, _name: &str) -> Result<Value, JsError> {
        match source {
            "1+1" => Ok(Value::Int(2)),
            "'烛'+'龙'" => Ok(Value::String("烛龙".to_string())),
            _ => Err(JsError::new(
                JsErrorKind::UnsupportedByStub,
                "最小实现只回答两个固定源码，不执行真实 JavaScript",
            )),
        }
    }

    fn call(
        &mut self,
        _function: ObjectHandle,
        _this: Value,
        _args: &[Value],
    ) -> Result<Value, JsError> {
        Err(JsError::new(JsErrorKind::UnsupportedByStub, "最小实现不支持函数调用"))
    }

    fn define_global(&mut self, _name: &str, _value: Value) -> Result<(), JsError> {
        Err(JsError::new(JsErrorKind::UnsupportedByStub, "最小实现不支持定义全局变量"))
    }

    fn define_class(
        &mut self,
        _name: &str,
        _proto: Option<ClassId>,
        _methods: &[(&str, HostFn)],
    ) -> Result<ClassId, JsError> {
        Err(JsError::new(JsErrorKind::UnsupportedByStub, "最小实现不支持定义类"))
    }

    fn wrap(&mut self, _class: ClassId, _native: u64) -> Result<ObjectHandle, JsError> {
        Err(JsError::new(JsErrorKind::UnsupportedByStub, "最小实现不支持包装宿主对象"))
    }

    fn unwrap(&self, _object: ObjectHandle) -> Option<u64> {
        None
    }

    fn get_property(&mut self, _object: ObjectHandle, _key: &str) -> Result<Value, JsError> {
        Err(JsError::new(JsErrorKind::UnsupportedByStub, "最小实现不支持读取属性"))
    }

    fn run_microtasks(&mut self) {
        // 最小实现没有微任务队列。
    }

    // `set_interrupt` 保持 trait 默认空实现：证明默认方法仍可用（未被迫实现）。
}

/// QA 工厂：与 `EngineFactory` 同形状的普通函数。
fn minimal_qa_factory() -> Box<dyn ScriptEngine> {
    Box::new(MinimalQaEngine)
}

/// 编译期确认：QA 最小实现可注入既有工厂类型，trait 未漂移。
const _: EngineFactory = minimal_qa_factory;

#[test]
fn 自造最小实现可经工厂类型注入并求值() {
    let factory: EngineFactory = minimal_qa_factory;
    let mut engine = factory();
    assert_eq!(engine.eval("1+1", "<QA最小>").unwrap(), Value::Int(2));
    assert_eq!(
        engine.eval("'烛'+'龙'", "<QA最小>").unwrap(),
        Value::String("烛龙".to_string())
    );
}

#[test]
fn 最小实现未知源码诚实拒绝且文案为中文() {
    let factory: EngineFactory = minimal_qa_factory;
    let mut engine = factory();
    let error = engine.eval("Math.random()", "<QA最小>").unwrap_err();
    assert_eq!(error.kind, JsErrorKind::UnsupportedByStub);
    assert!(error.message.contains("不执行真实 JavaScript"), "实际错误：{error}");
}

#[test]
fn 默认中断实现仍然可用() {
    // 不实现 set_interrupt 的实现依然构成 ScriptEngine（默认方法未被移除）。
    let mut engine: Box<dyn ScriptEngine> = Box::new(MinimalQaEngine);
    engine.set_interrupt(Box::new(|| false));
    assert_eq!(engine.eval("1+1", "<QA最小>").unwrap(), Value::Int(2));
}

#[test]
fn 桩与替身工厂仍是合法引擎工厂() {
    // 既有两个工厂的形状未变，仍可直接赋给 EngineFactory。
    let stub: EngineFactory = zl_js::stub_factory;
    let fake: EngineFactory = zl_js::fake_factory;
    assert_eq!(stub().eval("1+1", "<桩>").unwrap_err().kind, JsErrorKind::UnsupportedByStub);
    let _ = fake;
}
