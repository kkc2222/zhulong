//! M6-21-a④ QA 自造对抗向量：与工程师 `smoke.rs` 完全不同形态的 JS 夹具。
//!
//! 覆盖工程师未覆盖的形态：对象字面量、`Array.reduce`、字符串模板、
//! 中文字符串方法链、`parseInt`/`Math` 组合、浮点转换路径、
//! 单次求值内的**多宿主回调**。每条都断言**具体返回值**；
//! 同一批夹具在诚实桩下必须全部 `UnsupportedByStub`。

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use zl_ipc::IpcError;
use zl_js::engine::{EngineFactory, HostContext, HostFn, ScriptEngine};
use zl_js::value::{JsError, JsErrorKind, ObjectHandle, Value};
use zl_js::Json;
use zl_js_boa::{BoaEngine, EngineFacade, host_scope};

/// 向量一：嵌套对象字面量与属性链（工程师样例无对象字面量）。
const OBJECT_LIT: &str = "const o = { w: 2, h: { d: 5 } }; o.w * o.h.d + 1";

/// 向量二：`Array.reduce`（工程师样例只用 `map`/`join`）。
const REDUCE: &str = "[1, 2, 3, 4].reduce(function (acc, v) { return acc + v; }, 10)";

/// 向量三：字符串模板字面量。
const TEMPLATE: &str = "const n = 5; `n=${n},d=${n * 2}`";

/// 向量四：中文字符串的方法链（验证 Boa UTF-16 内部化往返）。
const CN_CHAIN: &str = "'烛,龙,内,核'.split(',').reverse().join('|')";

/// 向量五：`Math` 与 `parseInt` 组合。
const MATH_PARSE: &str = "Math.max(3, 9, 4) + parseInt('12px', 10)";

/// 向量六：双精度浮点结果（验证 `js_to_value` 的 `Float` 分支）。
const FLOAT: &str = "0.1 + 0.2";

/// 向量七：双递归函数（工程师样例是单递归阶乘）。
const FIB: &str = "function fib(n) { return n < 2 ? n : fib(n - 1) + fib(n - 2); } fib(10)";

/// 全部纯 JS 向量，与桩对照复用同一清单。
const PURE_VECTORS: &[(&str, &str)] = &[
    (OBJECT_LIT, "对象字面量"),
    (REDUCE, "数组归并"),
    (TEMPLATE, "字符串模板"),
    (CN_CHAIN, "中文字符串链"),
    (MATH_PARSE, "数学与解析"),
    (FLOAT, "浮点"),
    (FIB, "双递归"),
];

/// 宿主回调：把 `this` 的宿主整数原样回传。
fn read_native(
    ctx: &mut dyn HostContext,
    this: ObjectHandle,
    _args: &[Value],
) -> Result<Value, JsError> {
    match ctx.engine().unwrap(this) {
        Some(native) => Ok(Value::Int(native as i64)),
        None => Err(JsError::new(
            JsErrorKind::HostCall,
            "QA 向量：宿主对象句柄无法还原",
        )),
    }
}

/// 测试宿主上下文：只读门面，不发生宿主请求。
struct TestHost {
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

fn eval(source: &str) -> Value {
    let mut engine = BoaEngine::new();
    engine.eval(source, "<QA向量>").expect("QA 向量应当求值成功")
}

#[test]
fn 对象字面量嵌套属性链返回具体数值() {
    assert_eq!(eval(OBJECT_LIT), Value::Int(11));
}

#[test]
fn 数组归并返回具体和值() {
    assert_eq!(eval(REDUCE), Value::Int(20));
}

#[test]
fn 字符串模板返回具体插值文本() {
    assert_eq!(eval(TEMPLATE), Value::String("n=5,d=10".to_string()));
}

#[test]
fn 中文字符串方法链保持字符顺序() {
    assert_eq!(eval(CN_CHAIN), Value::String("核|内|龙|烛".to_string()));
}

#[test]
fn 数学函数与进制解析返回具体数值() {
    assert_eq!(eval(MATH_PARSE), Value::Int(21));
}

#[test]
fn 浮点结果不被截断成整数() {
    assert_eq!(eval(FLOAT), Value::Float(0.30000000000000004));
}

#[test]
fn 双递归函数返回具体斐波那契值() {
    assert_eq!(eval(FIB), Value::Int(55));
}

#[test]
fn 单次求值内多个宿主回调各自回传宿主整数() {
    let mut engine = BoaEngine::new();
    let class = engine
        .define_class("Probe", None, &[("read", read_native as HostFn)])
        .unwrap();
    let first = engine.wrap(class, 0x1111).unwrap();
    let second = engine.wrap(class, 0x2222).unwrap();
    engine.define_global("a", Value::Object(first)).unwrap();
    engine.define_global("b", Value::Object(second)).unwrap();

    let host: Rc<RefCell<dyn HostContext>> =
        Rc::new(RefCell::new(TestHost { facade: engine.facade() }));
    let result = host_scope(host, || engine.eval("a.read() + b.read()", "<多宿主回调>"));
    assert_eq!(
        result.unwrap(),
        Value::Int(0x1111 + 0x2222),
        "两个宿主对象必须各自回传自己的宿主整数"
    );
}

#[test]
fn 未托管对象返回中文类型错误而非静默转换() {
    let mut engine = BoaEngine::new();
    // 数组对象未经过 wrap 托管，必须被显式拒绝。
    let error = engine.eval("[1, 2, 3]", "<未托管对象>").unwrap_err();
    assert_eq!(error.kind, JsErrorKind::Type);
    assert!(error.message.contains("暂不支持未托管的脚本对象"), "实际错误：{error}");
}

#[test]
fn 同一批自造向量在诚实桩下全部被拒绝() {
    for (source, name) in PURE_VECTORS {
        let mut engine = zl_js::stub_factory();
        let error = engine.eval(source, name).unwrap_err();
        assert_eq!(error.kind, JsErrorKind::UnsupportedByStub, "向量 {name} 必须被桩拒绝");
        assert!(error.message.contains("桩实现，不执行真实 JavaScript"), "实际错误：{error}");
    }
}

#[test]
fn 工厂注入的引擎同样执行自造向量() {
    let factory: EngineFactory = zl_js_boa::boa_factory;
    let mut engine = factory();
    assert_eq!(engine.eval(TEMPLATE, "<工厂>").unwrap(), Value::String("n=5,d=10".to_string()));
}
