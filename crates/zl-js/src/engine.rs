//! 引擎端口：`ScriptEngine` trait、宿主回调与工厂。
//!
//! `ScriptEngine` **故意不加 `Send`**：实例只在创建它的线程使用（架构 §2.9 / C-05）。
//! 唯一公开 trait 名为 `ScriptEngine`，旧 `JsEngine` 不再保留。

use zl_ipc::IpcError;

use crate::value::{ClassId, JsError, ObjectHandle, Value};

/// `zl_json::Value` 的公开别名（控制负载）。
pub use zl_json::Value as Json;

/// 宿主函数指针：绑定 handler 的统一形状。
pub type HostFn = fn(&mut dyn HostContext, this: ObjectHandle, args: &[Value]) -> Result<Value, JsError>;

/// 宿主上下文：绑定层操作引擎与回内核的唯一通道。
pub trait HostContext {
    /// 取当前引擎（不跨线程）。
    fn engine(&mut self) -> &mut dyn ScriptEngine;
    /// 同步回内核请求，例如 `Host.LayoutQuery`。
    fn host_request(&mut self, kind: &str, params: Json) -> Result<Json, IpcError>;
}

/// 脚本引擎端口。
///
/// 方法集固定为架构 §2.9 的八个方法；`set_interrupt` 是可选能力，默认空实现，
/// 不作为配额验收条件（配额由 Job Object 负责，见 M6-17）。
pub trait ScriptEngine {
    /// 求值一段源码；桩实现只接受预注册指令。
    fn eval(&mut self, source: &str, name: &str) -> Result<Value, JsError>;
    /// 调用函数对象。
    fn call(&mut self, function: ObjectHandle, this: Value, args: &[Value]) -> Result<Value, JsError>;
    /// 定义全局变量。
    fn define_global(&mut self, name: &str, value: Value) -> Result<(), JsError>;
    /// 定义类/原型；`proto` 为可选父类。
    fn define_class(
        &mut self,
        name: &str,
        proto: Option<ClassId>,
        methods: &[(&str, HostFn)],
    ) -> Result<ClassId, JsError>;
    /// 把宿主整数包装成脚本对象。
    fn wrap(&mut self, class: ClassId, native: u64) -> Result<ObjectHandle, JsError>;
    /// 从脚本对象取回宿主整数。
    fn unwrap(&self, object: ObjectHandle) -> Option<u64>;
    /// 读对象属性。
    fn get_property(&mut self, object: ObjectHandle, key: &str) -> Result<Value, JsError>;
    /// 跑完当前微任务队列。
    fn run_microtasks(&mut self);
    /// 可选中断检查；默认空实现，闭包同样不带 `Send`。
    fn set_interrupt(&mut self, _check: Box<dyn FnMut() -> bool>) {}
}

/// 引擎工厂：换实现只改工厂/启动参数，绑定层与内核零改动（MG2③）。
pub type EngineFactory = fn() -> Box<dyn ScriptEngine>;
