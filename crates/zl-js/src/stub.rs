//! 诚实桩引擎：只执行预注册桩指令，未知源码一律拒绝。
//!
//! 桩里**没有任何 JS 解析器**。未知源码返回 [`JsErrorKind::UnsupportedByStub`]，
//! 文案明确写「桩实现，不执行真实 JavaScript」，绝不静默假成功（M6-06②）。

use std::collections::{BTreeMap, VecDeque};

use crate::engine::{HostFn, ScriptEngine};
use crate::value::{ClassId, JsError, JsErrorKind, ObjectHandle, Value};

/// 预注册桩指令的动作。
#[derive(Debug, Clone, PartialEq)]
pub enum StubAction {
    /// 直接返回一个值。
    Return(Value),
    /// 记下一次宿主调用；由脚本进程取出后交给绑定层 `dispatch`。
    CallHost {
        /// 绑定名，例如 `getBoundingClientRect`。
        name: String,
        /// 调用参数。
        args: Vec<Value>,
    },
}

/// 诚实桩实现。
#[derive(Debug)]
pub struct StubScriptEngine {
    /// 已注册源码标记 → 动作。
    stubs: BTreeMap<String, StubAction>,
    /// `eval` 产生的待宿主调用（FIFO）。
    pending_calls: VecDeque<(String, Vec<Value>)>,
    /// 全局变量。
    globals: BTreeMap<String, Value>,
    /// 类编号 → 方法名（只记录，不执行）。
    classes: BTreeMap<u64, Vec<String>>,
    /// 对象句柄 → 宿主整数。
    objects: BTreeMap<u64, u64>,
    /// 下一个类编号。
    next_class: u64,
    /// 下一个对象句柄。
    next_object: u64,
}

impl StubScriptEngine {
    /// 新建空桩（没有任何预注册指令）。
    pub fn new() -> StubScriptEngine {
        StubScriptEngine {
            stubs: BTreeMap::new(),
            pending_calls: VecDeque::new(),
            globals: BTreeMap::new(),
            classes: BTreeMap::new(),
            objects: BTreeMap::new(),
            next_class: 1,
            next_object: 1,
        }
    }

    /// 预注册一条桩指令；同名标记后注册覆盖先注册。
    pub fn register(&mut self, token: &str, action: StubAction) {
        self.stubs.insert(token.to_string(), action);
    }

    /// 取出一条待宿主调用；没有时返回 `None`。
    pub fn take_pending_call(&mut self) -> Option<(String, Vec<Value>)> {
        self.pending_calls.pop_front()
    }

    /// 当前是否还有待宿主调用。
    pub fn has_pending_call(&self) -> bool {
        !self.pending_calls.is_empty()
    }
}

impl Default for StubScriptEngine {
    fn default() -> StubScriptEngine {
        StubScriptEngine::new()
    }
}

impl ScriptEngine for StubScriptEngine {
    fn eval(&mut self, source: &str, name: &str) -> Result<Value, JsError> {
        match self.stubs.get(source).cloned() {
            Some(StubAction::Return(value)) => Ok(value),
            Some(StubAction::CallHost { name: host_name, args }) => {
                self.pending_calls.push_back((host_name, args));
                Ok(Value::Undefined)
            }
            None => Err(JsError::new(
                JsErrorKind::UnsupportedByStub,
                format!(
                    "桩实现，不执行真实 JavaScript：无法求值「{source}」（来源 {name}）；请先以 register 预注册桩指令"
                ),
            )),
        }
    }

    fn call(&mut self, function: ObjectHandle, _this: Value, _args: &[Value]) -> Result<Value, JsError> {
        Err(JsError::new(
            JsErrorKind::UnsupportedByStub,
            format!(
                "桩实现，不执行真实 JavaScript：对象句柄 {} 没有可执行函数体",
                function.0
            ),
        ))
    }

    fn define_global(&mut self, name: &str, value: Value) -> Result<(), JsError> {
        self.globals.insert(name.to_string(), value);
        Ok(())
    }

    fn define_class(
        &mut self,
        name: &str,
        _proto: Option<ClassId>,
        methods: &[(&str, HostFn)],
    ) -> Result<ClassId, JsError> {
        let id = self.next_class;
        self.next_class = self.next_class.saturating_add(1);
        let names: Vec<String> = methods.iter().map(|(method, _)| (*method).to_string()).collect();
        self.classes.insert(id, names);
        let _ = name;
        Ok(ClassId(id))
    }

    fn wrap(&mut self, class: ClassId, native: u64) -> Result<ObjectHandle, JsError> {
        let id = self.next_object;
        self.next_object = self.next_object.saturating_add(1);
        self.objects.insert(id, native);
        let _ = class;
        Ok(ObjectHandle(id))
    }

    fn unwrap(&self, object: ObjectHandle) -> Option<u64> {
        self.objects.get(&object.0).copied()
    }

    fn get_property(&mut self, object: ObjectHandle, key: &str) -> Result<Value, JsError> {
        match self.globals.get(key) {
            Some(value) => Ok(value.clone()),
            None => {
                let _ = object;
                Ok(Value::Undefined)
            }
        }
    }

    fn run_microtasks(&mut self) {
        // 桩没有微任务队列：这是明确的空操作，不代表 JS 引擎行为。
    }
}

/// 桩引擎工厂。
pub fn stub_factory() -> Box<dyn ScriptEngine> {
    Box::new(StubScriptEngine::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 未知源码返回可区分的桩不支持错误() {
        let mut engine = StubScriptEngine::new();
        let error = engine.eval("document.write('x')", "<inline>").unwrap_err();
        assert_eq!(error.kind, JsErrorKind::UnsupportedByStub);
        assert!(error.message.contains("桩实现，不执行真实 JavaScript"));
    }

    #[test]
    fn 预注册指令可以返回值或记录宿主调用() {
        let mut engine = StubScriptEngine::new();
        engine.register("STUB:one", StubAction::Return(Value::Int(1)));
        engine.register(
            "STUB:rect",
            StubAction::CallHost {
                name: "getBoundingClientRect".to_string(),
                args: vec![Value::Int(3)],
            },
        );
        assert_eq!(engine.eval("STUB:one", "<test>").unwrap(), Value::Int(1));
        assert_eq!(engine.eval("STUB:rect", "<test>").unwrap(), Value::Undefined);
        assert_eq!(
            engine.take_pending_call(),
            Some(("getBoundingClientRect".to_string(), vec![Value::Int(3)]))
        );
    }
}
