//! 测试替身：记录每一次引擎调用，供 QA 断言调用顺序与参数。

use std::collections::BTreeMap;

use crate::engine::{HostFn, ScriptEngine};
use crate::value::{ClassId, JsError, ObjectHandle, Value};

/// 一次引擎调用的记录。
#[derive(Debug, Clone, PartialEq)]
pub struct CallRecord {
    /// 方法名（如 `eval` / `call` / `define_global`）。
    pub name: String,
    /// 参数（字符串源码、数值、对象句柄编码等）。
    pub args: Vec<Value>,
    /// 调用所用 `this`（若参数是对象）。
    pub this: Option<ObjectHandle>,
}

/// 记录型替身引擎。
#[derive(Debug)]
pub struct FakeEngine {
    /// 全部调用记录（按发生顺序）。
    pub calls: Vec<CallRecord>,
    globals: BTreeMap<String, Value>,
    classes: BTreeMap<u64, Vec<String>>,
    objects: BTreeMap<u64, u64>,
    next_class: u64,
    next_object: u64,
}

impl FakeEngine {
    /// 新建空替身。
    pub fn new() -> FakeEngine {
        FakeEngine {
            calls: Vec::new(),
            globals: BTreeMap::new(),
            classes: BTreeMap::new(),
            objects: BTreeMap::new(),
            next_class: 1,
            next_object: 1,
        }
    }

    /// 只取某种方法的调用记录。
    pub fn records_of(&self, name: &str) -> Vec<&CallRecord> {
        self.calls.iter().filter(|record| record.name == name).collect()
    }
}

impl Default for FakeEngine {
    fn default() -> FakeEngine {
        FakeEngine::new()
    }
}

impl ScriptEngine for FakeEngine {
    fn eval(&mut self, source: &str, name: &str) -> Result<Value, JsError> {
        self.calls.push(CallRecord {
            name: "eval".to_string(),
            args: vec![Value::String(source.to_string()), Value::String(name.to_string())],
            this: None,
        });
        Ok(Value::Undefined)
    }

    fn call(&mut self, function: ObjectHandle, this: Value, args: &[Value]) -> Result<Value, JsError> {
        let mut recorded = vec![Value::Object(function)];
        recorded.extend_from_slice(args);
        self.calls.push(CallRecord {
            name: "call".to_string(),
            args: recorded,
            this: match this {
                Value::Object(handle) => Some(handle),
                _ => None,
            },
        });
        Ok(Value::Undefined)
    }

    fn define_global(&mut self, name: &str, value: Value) -> Result<(), JsError> {
        self.calls.push(CallRecord {
            name: "define_global".to_string(),
            args: vec![Value::String(name.to_string()), value.clone()],
            this: None,
        });
        self.globals.insert(name.to_string(), value);
        Ok(())
    }

    fn define_class(
        &mut self,
        name: &str,
        _proto: Option<ClassId>,
        methods: &[(&str, HostFn)],
    ) -> Result<ClassId, JsError> {
        let names: Vec<String> = methods.iter().map(|(method, _)| (*method).to_string()).collect();
        self.calls.push(CallRecord {
            name: "define_class".to_string(),
            args: vec![
                Value::String(name.to_string()),
                Value::String(names.join(",")),
            ],
            this: None,
        });
        let id = self.next_class;
        self.next_class = self.next_class.saturating_add(1);
        self.classes.insert(id, names);
        Ok(ClassId(id))
    }

    fn wrap(&mut self, class: ClassId, native: u64) -> Result<ObjectHandle, JsError> {
        self.calls.push(CallRecord {
            name: "wrap".to_string(),
            args: vec![Value::Int(native as i64)],
            this: None,
        });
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
        self.calls.push(CallRecord {
            name: "get_property".to_string(),
            args: vec![Value::String(key.to_string())],
            this: Some(object),
        });
        Ok(self.globals.get(key).cloned().unwrap_or(Value::Undefined))
    }

    fn run_microtasks(&mut self) {
        self.calls.push(CallRecord {
            name: "run_microtasks".to_string(),
            args: Vec::new(),
            this: None,
        });
    }
}

/// 替身引擎工厂。
pub fn fake_factory() -> Box<dyn ScriptEngine> {
    Box::new(FakeEngine::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 替身按序记录调用() {
        let mut engine = FakeEngine::new();
        let _ = engine.eval("源", "<测试>");
        let _ = engine.define_global("标题", Value::String("示例".to_string()));
        engine.run_microtasks();
        assert_eq!(engine.calls.len(), 3);
        assert_eq!(engine.calls[0].name, "eval");
        assert_eq!(engine.calls[1].name, "define_global");
        assert_eq!(engine.calls[2].name, "run_microtasks");
    }
}
