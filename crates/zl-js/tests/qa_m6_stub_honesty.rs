//! QA 独立对抗向量：诚实桩 / 替身记录 / 换实现注入（M6-05⑤ / M6-06）。
//!
//! 全部为自造向量：未知源码批量取自真实 JS 语法形态（含大小写、空白、空串等
//! 边界），换实现注入用 QA 自己写的最小引擎，不依赖工程师的 trait_contract.rs。

#![forbid(unsafe_code)]

use std::cell::RefCell;

use zl_js::{
    fake_factory, stub_factory, ClassId, EngineFactory, FakeEngine, HostFn, JsError, JsErrorKind,
    ObjectHandle, ScriptEngine, StubAction, StubScriptEngine, Value,
};

// ── 1. 诚实性：未知 JS 源码必须得 UnsupportedByStub，绝不假成功 ────────

#[test]
fn 各形态未知源码一律返回桩不支持且不静默成功() {
    let mut engine = StubScriptEngine::new();
    // 覆盖：表达式、语句、属性访问、空串、模板字符串、注释、仅多一个空格/大小写
    // 与已注册标记的「近邻」源码——全部必须被拒绝。
    let unknown_sources = [
        "1 + 1",
        "document.title",
        "var x = 1;",
        "",
        "   ",
        "`模板字符串`",
        "// 只有注释",
        "STUB:one ",
        "stub:one",
        "STUB:ONE",
        "function f(){ return 1 } f()",
    ];
    for source in unknown_sources {
        let error = engine
            .eval(source, "<qa对抗>")
            .expect_err(&format!("未知源码「{source}」必须被拒绝"));
        assert_eq!(
            error.kind,
            JsErrorKind::UnsupportedByStub,
            "源码「{source}」的错误种类必须是 UnsupportedByStub"
        );
        assert!(
            error.message.contains("桩实现，不执行真实 JavaScript"),
            "源码「{source}」的文案必须声明不执行真实 JavaScript：{}",
            error.message
        );
    }
}

#[test]
fn 桩不支持错误实现显示且不含裸枚举名() {
    let mut engine = StubScriptEngine::new();
    let error = engine.eval("window.alert(1)", "<qa>").unwrap_err();
    let rendered = error.to_string();
    assert!(!rendered.is_empty());
    assert!(
        !rendered.contains("JsErrorKind"),
        "用户可见文案不得裸写枚举名：{rendered}"
    );
    assert!(rendered.contains("桩实现"), "文案必须含「桩实现」：{rendered}");
}

// ── 2. 预注册桩指令往返 ────────────────────────────────────────────────

#[test]
fn 预注册指令返回值与宿主调用按先进先出排队() {
    let mut engine = StubScriptEngine::new();
    engine.register("QA:数值", StubAction::Return(Value::Int(42)));
    engine.register("QA:文本", StubAction::Return(Value::String("烛龙".to_string())));
    engine.register(
        "QA:宿主一",
        StubAction::CallHost {
            name: "getBoundingClientRect".to_string(),
            args: vec![Value::Int(7)],
        },
    );
    engine.register(
        "QA:宿主二",
        StubAction::CallHost {
            name: "document.title".to_string(),
            args: Vec::new(),
        },
    );

    assert_eq!(engine.eval("QA:数值", "<qa>").unwrap(), Value::Int(42));
    assert_eq!(engine.eval("QA:文本", "<qa>").unwrap(), Value::String("烛龙".to_string()));

    assert!(!engine.has_pending_call());
    assert_eq!(engine.eval("QA:宿主一", "<qa>").unwrap(), Value::Undefined);
    assert_eq!(engine.eval("QA:宿主二", "<qa>").unwrap(), Value::Undefined);
    assert!(engine.has_pending_call());
    assert_eq!(
        engine.take_pending_call(),
        Some(("getBoundingClientRect".to_string(), vec![Value::Int(7)])),
        "宿主调用必须按 FIFO 先进先出"
    );
    assert_eq!(
        engine.take_pending_call(),
        Some(("document.title".to_string(), Vec::new()))
    );
    assert!(!engine.has_pending_call(), "取完之后队列必须为空");
    assert_eq!(engine.take_pending_call(), None);
}

#[test]
fn 后注册同名标记覆盖先注册且再次eval用新动作() {
    let mut engine = StubScriptEngine::new();
    engine.register("QA:覆盖", StubAction::Return(Value::Int(1)));
    engine.register("QA:覆盖", StubAction::Return(Value::Int(2)));
    assert_eq!(engine.eval("QA:覆盖", "<qa>").unwrap(), Value::Int(2));
}

// ── 3. 桩实现全部 ScriptEngine 方法（编译期可注入性的一部分） ──────────

#[test]
fn 桩的其余方法行为符合诚实原则() {
    let mut engine = StubScriptEngine::new();
    // define_global 记住值，get_property 取回。
    engine
        .define_global("全局数", Value::Int(9))
        .expect("define_global 应当成功");
    let class = engine
        .define_class("QA类", None, &[])
        .expect("define_class 应当成功");
    let object = engine.wrap(class, 5).expect("wrap 应当成功");
    assert_eq!(engine.unwrap(object), Some(5), "wrap/unwrap 必须配对");
    assert_eq!(
        engine.get_property(object, "全局数").unwrap(),
        Value::Int(9)
    );
    assert_eq!(
        engine.get_property(object, "不存在的键").unwrap(),
        Value::Undefined
    );
    engine.run_microtasks(); // 桩的微任务是明确空操作，不得 panic
    // call 对任何函数对象都拒绝（没有函数体就不假装能调）。
    let error = engine
        .call(object, Value::Undefined, &[])
        .expect_err("桩的 call 必须拒绝");
    assert_eq!(error.kind, JsErrorKind::UnsupportedByStub);
    engine.set_interrupt(Box::new(|| false)); // 默认空实现必须可调用
}

// ── 4. FakeEngine 记录调用序列（名称 / 参数 / this） ──────────────────

#[test]
fn 替身完整记录调用序列且this与参数可断言() {
    let mut engine = FakeEngine::new();
    let _ = engine.eval("QA源码", "<qa来源>");
    let class = engine.define_class("QA类", None, &[]).unwrap();
    let object = engine.wrap(class, 11).unwrap();
    let _ = engine.call(
        object,
        Value::Object(object),
        &[Value::Int(1), Value::String("参数".to_string())],
    );
    let _ = engine.get_property(object, "宽度");
    engine.run_microtasks();

    assert_eq!(engine.calls.len(), 6, "六次调用必须按序记录");
    assert_eq!(engine.calls[0].name, "eval");
    assert_eq!(
        engine.calls[0].args,
        vec![Value::String("QA源码".to_string()), Value::String("<qa来源>".to_string())]
    );
    assert_eq!(engine.calls[1].name, "define_class");
    assert_eq!(engine.calls[2].name, "wrap");
    assert_eq!(engine.calls[3].name, "call");
    assert_eq!(engine.calls[3].this, Some(object), "call 的 this 必须被记录");
    assert_eq!(
        engine.calls[3].args,
        vec![Value::Object(object), Value::Int(1), Value::String("参数".to_string())]
    );
    assert_eq!(engine.calls[4].name, "get_property");
    assert_eq!(engine.calls[4].this, Some(object));
    assert_eq!(engine.calls[5].name, "run_microtasks");
    assert!(engine.records_of("call").len() == 1, "records_of 必须按方法名过滤");
}

// ── 5. 换一个自制 ScriptEngine 实现：经工厂注入，绑定层零改动 ─────────

/// QA 自写的最小引擎：只记录 eval 次数并返回标记值。
struct QaMinimalEngine {
    evals: RefCell<Vec<String>>,
}

impl QaMinimalEngine {
    fn new() -> QaMinimalEngine {
        QaMinimalEngine { evals: RefCell::new(Vec::new()) }
    }
}

fn qa_host_fn(_ctx: &mut dyn zl_js::HostContext, _this: ObjectHandle, _args: &[Value]) -> Result<Value, JsError> {
    Ok(Value::Undefined)
}

impl ScriptEngine for QaMinimalEngine {
    fn eval(&mut self, source: &str, _name: &str) -> Result<Value, JsError> {
        self.evals.borrow_mut().push(source.to_string());
        Ok(Value::String("QA自制引擎的返回".to_string()))
    }
    fn call(&mut self, _f: ObjectHandle, _this: Value, _args: &[Value]) -> Result<Value, JsError> {
        Ok(Value::Undefined)
    }
    fn define_global(&mut self, _name: &str, _value: Value) -> Result<(), JsError> {
        Ok(())
    }
    fn define_class(
        &mut self,
        _name: &str,
        _proto: Option<ClassId>,
        _methods: &[(&str, HostFn)],
    ) -> Result<ClassId, JsError> {
        Ok(ClassId(1))
    }
    fn wrap(&mut self, _class: ClassId, _native: u64) -> Result<ObjectHandle, JsError> {
        Ok(ObjectHandle(1))
    }
    fn unwrap(&self, _obj: ObjectHandle) -> Option<u64> {
        None
    }
    fn get_property(&mut self, _obj: ObjectHandle, _key: &str) -> Result<Value, JsError> {
        Ok(Value::Undefined)
    }
    fn run_microtasks(&mut self) {}
}

/// 工厂形态与 `EngineFactory` 完全一致：换实现只换这个 fn 指针。
fn qa_minimal_factory() -> Box<dyn ScriptEngine> {
    Box::new(QaMinimalEngine::new())
}

#[test]
fn 自制引擎经工厂注入且行为路由到新实现() {
    // 三种工厂都能塞进同一个工厂槽位：这正是「换实现不改绑定层」的编译期证明。
    let factories: Vec<EngineFactory> = [stub_factory, fake_factory, qa_minimal_factory].to_vec();
    assert_eq!(factories.len(), 3);

    for factory in factories {
        let mut engine = factory();
        let _ = engine.eval("任意源码", "<注入>");
        let _ = engine.define_global("名", Value::Int(1));
        let _ = engine.define_class("类", None, &[("方法", qa_host_fn as HostFn)]);
        let class = ClassId(1);
        let _ = engine.wrap(class, 1);
        engine.run_microtasks();
    }

    // 行为确实路由到了自制引擎（桩/替身不可能返回这个标记）。
    let mut engine = qa_minimal_factory();
    let value = engine.eval("任何东西", "<注入>").unwrap();
    assert_eq!(value, Value::String("QA自制引擎的返回".to_string()));
}

#[test]
fn 桩与替身工厂产物均可注入同一trait槽位() {
    // 同一段调用代码对两种实现都成立：trait 是唯一公开引擎接口（C-05）。
    let mut engines: Vec<Box<dyn ScriptEngine>> = Vec::new();
    engines.push(stub_factory());
    engines.push(fake_factory());
    for engine in engines.iter_mut() {
        let _ = engine.eval("共用调用路径", "<qa>");
        let _ = engine.define_global("共用", Value::Bool(true));
    }
}
