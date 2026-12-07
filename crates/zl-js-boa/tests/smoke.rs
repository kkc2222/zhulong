//! M6-19-d 五类真实 JavaScript 夹具、Promise 顺序与句柄往返。
//!
//! 每条夹具都断言**具体返回值**；同夹具在诚实桩下必须返回桩不支持错误，
//! 不把「桩通过」写成「JS 能跑」。

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use zl_ipc::IpcError;
use zl_js::engine::{EngineFactory, HostContext, HostFn, ScriptEngine};
use zl_js::value::{JsError, JsErrorKind, ObjectHandle, Value};
use zl_js::Json;
use zl_js_boa::{BoaEngine, EngineFacade, host_scope};

/// 算术夹具。
const ARITHMETIC: &str = "1 + 2 * 3";
/// 字符串夹具。
const STRING: &str = "'ab'.concat('cd')";
/// 数组读写与 `map`/`join` 夹具。
const ARRAY: &str = "const a = [1, 2, 3]; a[1] = 9; a.map(function (x) { return x * 2; }).join('-')";
/// 递归函数夹具。
const FUNCTION: &str =
    "function fact(n) { return n <= 1 ? 1 : n * fact(n - 1); } fact(5)";

/// 测试用宿主上下文：只提供只读门面，宿主请求不在本夹具内发生。
struct TestHost {
    /// 与引擎共享的句柄索引。
    facade: EngineFacade,
}

impl HostContext for TestHost {
    fn engine(&mut self) -> &mut dyn ScriptEngine {
        &mut self.facade
    }

    fn host_request(&mut self, _kind: &str, _params: Json) -> Result<Json, IpcError> {
        Ok(Json::Null)
    }
}

/// 宿主回调：把对象的宿主整数原样回传，验证 `unwrap` 往返。
fn read_native(
    ctx: &mut dyn HostContext,
    this: ObjectHandle,
    _args: &[Value],
) -> Result<Value, JsError> {
    match ctx.engine().unwrap(this) {
        Some(native) => Ok(Value::Int(native as i64)),
        None => Err(JsError::new(
            JsErrorKind::HostCall,
            "宿主对象句柄无法还原，已拒绝返回伪造值",
        )),
    }
}

fn eval(source: &str) -> Value {
    let mut engine = BoaEngine::new();
    engine.eval(source, "<夹具>").expect("夹具应当求值成功")
}

#[test]
fn 算术夹具返回具体数值() {
    assert_eq!(eval(ARITHMETIC), Value::Int(7));
}

#[test]
fn 字符串夹具返回具体文本() {
    assert_eq!(eval(STRING), Value::String("abcd".to_string()));
}

#[test]
fn 数组夹具验证读写与映射拼接() {
    assert_eq!(eval(ARRAY), Value::String("2-18-6".to_string()));
}

#[test]
fn 递归夹具返回具体阶乘值() {
    assert_eq!(eval(FUNCTION), Value::Int(120));
}

#[test]
fn 宿主回调夹具回传宿主整数() {
    let mut engine = BoaEngine::new();
    let class = engine.define_class("Probe", None, &[("read", read_native as HostFn)]).unwrap();
    let handle = engine.wrap(class, 0x5A5A).unwrap();
    assert_eq!(engine.unwrap(handle), Some(0x5A5A), "wrap→unwrap 必须无损往返");
    assert_eq!(engine.wrap(class, 0x5A5A).unwrap(), handle, "同一宿主整数必须幂等");
    engine.define_global("probe", Value::Object(handle)).unwrap();

    let host: Rc<RefCell<dyn HostContext>> = Rc::new(RefCell::new(TestHost { facade: engine.facade() }));
    let result = host_scope(host, || engine.eval("probe.read()", "<宿主回调>"));
    assert_eq!(result.unwrap(), Value::Int(0x5A5A), "宿主回调必须回传具体数值");
}

#[test]
fn 宿主作用域退出后回调报错且文案为简体中文() {
    let mut engine = BoaEngine::new();
    let class = engine.define_class("Probe", None, &[("read", read_native as HostFn)]).unwrap();
    let handle = engine.wrap(class, 7).unwrap();
    engine.define_global("probe", Value::Object(handle)).unwrap();
    let error = engine.eval("probe.read()", "<无宿主作用域>").unwrap_err();
    assert_eq!(error.kind, JsErrorKind::Eval);
    assert!(error.message.contains("宿主回调上下文尚未安装"), "实际错误：{error}");
}

#[test]
fn promise_微任务按队列顺序执行() {
    let mut engine = BoaEngine::new();
    let first = engine
        .eval(
            "var order = []; Promise.resolve().then(function () { order.push(1); }); order.push(2); order.join(',')",
            "<微任务>",
        )
        .unwrap();
    assert_eq!(first, Value::String("2".to_string()));
    engine.run_microtasks();
    let after = engine.eval("order.join(',')", "<微任务>").unwrap();
    assert_eq!(after, Value::String("2,1".to_string()));
}

#[test]
fn 不支持类型与语法错误都返回中文错误() {
    let mut engine = BoaEngine::new();
    let bigint = engine.eval("1n", "<类型>").unwrap_err();
    assert_eq!(bigint.kind, JsErrorKind::Type);
    assert!(bigint.message.contains("暂不支持大整数"), "实际错误：{bigint}");
    let symbol = engine.eval("Symbol('x')", "<类型>").unwrap_err();
    assert_eq!(symbol.kind, JsErrorKind::Type);
    assert!(symbol.message.contains("暂不支持符号"), "实际错误：{symbol}");
    let syntax = engine.eval("let x = ;", "<语法>").unwrap_err();
    assert_eq!(syntax.kind, JsErrorKind::Eval);
    assert!(syntax.message.contains("脚本「<语法>」求值失败"), "实际错误：{syntax}");
}

#[test]
fn 同一批夹具在诚实桩下全部被拒绝() {
    let fixture = |source: &str, name: &str, factory: EngineFactory| -> JsError {
        factory().eval(source, name).unwrap_err()
    };
    for (source, name) in [
        (ARITHMETIC, "算术"),
        (STRING, "字符串"),
        (ARRAY, "数组"),
        (FUNCTION, "函数"),
    ] {
        let error = fixture(source, name, zl_js::stub_factory);
        assert_eq!(error.kind, JsErrorKind::UnsupportedByStub, "夹具 {name} 必须被桩拒绝");
        assert!(error.message.contains("桩实现，不执行真实 JavaScript"));
    }
}

#[test]
fn 引擎工厂可注入端口类型() {
    let factory: EngineFactory = zl_js_boa::boa_factory;
    let mut engine = factory();
    assert_eq!(engine.eval(ARITHMETIC, "<工厂>").unwrap(), Value::Int(7));
}
