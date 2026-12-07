//! Boa 引擎实现与全安全 Rust 的宿主回调桥接（D-46）。
//!
//! `Context` 非 `Send`，只在创建它的线程使用；宿主上下文与句柄表都通过
//! 线程局部作用域传递，不把 Boa 类型漏出本 crate，也不改 `ScriptEngine` trait。

use std::cell::{Ref, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

use boa_engine::builtins::object::OrdinaryObject;
use boa_engine::native_function::NativeFunction;
use boa_engine::object::{FunctionObjectBuilder, JsObject};
use boa_engine::property::Attribute;
use boa_engine::{Context, JsNativeError, JsResult, JsString, JsValue, Source, js_string};
use zl_js::engine::{EngineFactory, HostContext, HostFn, ScriptEngine};
use zl_js::value::{ClassId, JsError, JsErrorKind, ObjectHandle, Value};

use crate::convert::{js_to_value, value_to_js};
use crate::handles::HandleTable;

thread_local! {
    /// 当前 `eval` 的宿主上下文；由 `host_scope` 在作用域结束时清空。
    static HOST_CTX: RefCell<Option<Rc<RefCell<dyn HostContext>>>> = const { RefCell::new(None) };
    /// 当前 `eval` 的句柄表；脚本回调期间用它做值转换。
    static ACTIVE_HANDLES: RefCell<Option<Rc<RefCell<HandleTable>>>> = const { RefCell::new(None) };
}

/// 构造带中文消息的 Boa 原生错误。
fn native_error(message: impl Into<String>) -> boa_engine::JsError {
    JsNativeError::error().with_message(message.into()).into()
}

/// 在作用域内安装宿主上下文；退出时（含 panic 展开）清空槽位，避免跨回合悬挂。
pub fn host_scope<T>(ctx: Rc<RefCell<dyn HostContext>>, f: impl FnOnce() -> T) -> T {
    struct ScopeGuard;
    impl Drop for ScopeGuard {
        fn drop(&mut self) {
            HOST_CTX.with(|slot| {
                *slot.borrow_mut() = None;
            });
        }
    }
    let _guard = ScopeGuard;
    HOST_CTX.with(|slot| {
        *slot.borrow_mut() = Some(ctx);
    });
    f()
}

/// 在当前线程安装句柄表，供原生函数回调期间转换 `this` 与参数。
fn with_handles<T>(handles: Rc<RefCell<HandleTable>>, f: impl FnOnce() -> T) -> T {
    struct HandlesGuard;
    impl Drop for HandlesGuard {
        fn drop(&mut self) {
            ACTIVE_HANDLES.with(|slot| {
                *slot.borrow_mut() = None;
            });
        }
    }
    let _guard = HandlesGuard;
    ACTIVE_HANDLES.with(|slot| {
        *slot.borrow_mut() = Some(handles);
    });
    f()
}

/// 当前作用域的句柄表快照；未安装时返回 `None`。
fn active_handles() -> Option<Rc<RefCell<HandleTable>>> {
    ACTIVE_HANDLES.with(|slot| slot.borrow().clone())
}

/// 当前作用域的宿主上下文快照；未安装时返回 `None`。
fn active_host() -> Option<Rc<RefCell<dyn HostContext>>> {
    HOST_CTX.with(|slot| slot.borrow().clone())
}

/// 原生函数调用 `HostFn` 的唯一入口。
fn invoke(
    host_fn: HostFn,
    this: &JsValue,
    args: &[JsValue],
    context: &mut Context,
) -> JsResult<JsValue> {
    let holder = active_host().ok_or_else(|| {
        native_error("宿主回调上下文尚未安装，无法执行该脚本绑定")
    })?;
    let handles = active_handles().ok_or_else(|| {
        native_error("脚本句柄表尚未就绪，无法执行该脚本绑定")
    })?;

    // 先完成全部值转换并释放表借用，避免与 HostFn 内的 unwrap 读表冲突。
    let (this_handle, converted_args) = {
        let table: Ref<'_, HandleTable> = handles.borrow();
        let this_handle = table.handle_of(this).unwrap_or(ObjectHandle(0));
        let mut converted = Vec::with_capacity(args.len());
        for value in args {
            converted.push(js_to_value(value, context, &table).map_err(|error| {
                native_error(error.to_string())
            })?);
        }
        (this_handle, converted)
    };

    let mut host = holder.try_borrow_mut().map_err(|_| {
        native_error("宿主回调重入暂不支持，请避免绑定函数再次触发脚本回调")
    })?;
    let result = host_fn(&mut *host, this_handle, &converted_args).map_err(|error| {
        native_error(error.to_string())
    })?;

    let table = handles.borrow();
    value_to_js(&result, context, &table).map_err(|error| native_error(error.to_string()))
}

/// Boa 0.22 真实引擎。
pub struct BoaEngine {
    /// Boa 执行上下文；只在本线程使用。
    context: Context,
    /// 与 `EngineFacade` 共享的句柄索引。
    handles: Rc<RefCell<HandleTable>>,
    /// 类编号 → 原型对象。
    classes: BTreeMap<u64, JsObject>,
    /// 下一个类编号。
    next_class: u64,
}

impl std::fmt::Debug for BoaEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BoaEngine")
            .field("classes", &self.classes.len())
            .field("handles", &self.handles.borrow().len())
            .finish_non_exhaustive()
    }
}

impl BoaEngine {
    /// 新建引擎并安装隐藏 GC 根数组。
    pub fn new() -> BoaEngine {
        let mut context = Context::default();
        let handles = HandleTable::new(&mut context).expect("新建隐藏根数组不会失败");
        BoaEngine {
            context,
            handles: Rc::new(RefCell::new(handles)),
            classes: BTreeMap::new(),
            next_class: 1,
        }
    }

    /// 取只读引擎门面，供脚本进程构造自有宿主上下文。
    pub fn facade(&self) -> EngineFacade {
        EngineFacade { handles: Rc::clone(&self.handles) }
    }

    /// 由类编号取原型对象。
    fn prototype(&self, class: ClassId) -> Option<JsObject> {
        self.classes.get(&class.0).cloned()
    }
}

impl Default for BoaEngine {
    fn default() -> BoaEngine {
        BoaEngine::new()
    }
}

impl ScriptEngine for BoaEngine {
    fn eval(&mut self, source: &str, name: &str) -> Result<Value, JsError> {
        let handles = Rc::clone(&self.handles);
        let source_view = Source::from_bytes(source);
        let result = with_handles(handles, || {
            self.context.eval(source_view).map_err(|error| {
                JsError::new(
                    JsErrorKind::Eval,
                    format!("脚本「{name}」求值失败：{error}"),
                )
            })
        })?;
        let table = self.handles.borrow();
        js_to_value(&result, &mut self.context, &table)
    }

    fn call(
        &mut self,
        function: ObjectHandle,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let object = {
            let table = self.handles.borrow();
            table.object(function).ok_or_else(|| {
                JsError::new(
                    JsErrorKind::Internal,
                    format!("对象句柄 {} 没有可执行的脚本函数", function.0),
                )
            })?
        };
        let handles = self.handles.borrow();
        let this_js = value_to_js(&this, &mut self.context, &handles)?;
        let mut args_js = Vec::with_capacity(args.len());
        for value in args {
            args_js.push(value_to_js(value, &mut self.context, &handles)?);
        }
        drop(handles);
        let result = object.call(&this_js, &args_js, &mut self.context).map_err(|error| {
            JsError::new(JsErrorKind::Eval, format!("脚本函数调用失败：{error}"))
        })?;
        let handles = self.handles.borrow();
        js_to_value(&result, &mut self.context, &handles)
    }

    fn define_global(&mut self, name: &str, value: Value) -> Result<(), JsError> {
        let handles = self.handles.borrow();
        let js_value = value_to_js(&value, &mut self.context, &handles)?;
        drop(handles);
        self.context
            .register_global_property(JsString::from(name), js_value, Attribute::all())
            .map_err(|error| {
                JsError::new(
                    JsErrorKind::Internal,
                    format!("无法定义全局变量「{name}」：{error}"),
                )
            })
    }

    fn define_class(
        &mut self,
        name: &str,
        _proto: Option<ClassId>,
        methods: &[(&str, HostFn)],
    ) -> Result<ClassId, JsError> {
        let prototype = JsObject::from_proto_and_data(None, OrdinaryObject);
        for (method_name, host_fn) in methods {
            // 函数指针是 Copy + 'static，闭包只捕获这个副本，满足 from_copy_closure 要求。
            let method_fn: HostFn = *host_fn;
            let native = NativeFunction::from_copy_closure(move |this, args, context| {
                invoke(method_fn, this, args, context)
            });
            let function = FunctionObjectBuilder::new(self.context.realm(), native)
                .name(JsString::from(*method_name))
                .build();
            prototype
                .set(JsString::from(*method_name), function, true, &mut self.context)
                .map_err(|error| {
                    JsError::new(
                        JsErrorKind::Internal,
                        format!("无法为类「{name}」注册方法「{}」：{error}", *method_name),
                    )
                })?;
        }
        let id = self.next_class;
        self.next_class = self.next_class.saturating_add(1);
        self.classes.insert(id, prototype.clone());
        self.context
            .register_global_property(JsString::from(name), prototype, Attribute::all())
            .map_err(|error| {
                JsError::new(
                    JsErrorKind::Internal,
                    format!("无法定义全局类「{name}」：{error}"),
                )
            })?;
        Ok(ClassId(id))
    }

    fn wrap(&mut self, class: ClassId, native: u64) -> Result<ObjectHandle, JsError> {
        let proto = self.prototype(class);
        let handles = Rc::clone(&self.handles);
        let mut table = handles.borrow_mut();
        table.wrap(class, native, proto, &mut self.context)
    }

    fn unwrap(&self, object: ObjectHandle) -> Option<u64> {
        self.handles.borrow().unwrap(object)
    }

    fn get_property(&mut self, object: ObjectHandle, key: &str) -> Result<Value, JsError> {
        let js_object = {
            let handles = self.handles.borrow();
            handles.object(object).ok_or_else(|| {
                JsError::new(
                    JsErrorKind::Internal,
                    format!("对象句柄 {} 不存在，无法读取属性", object.0),
                )
            })?
        };
        let value = js_object.get(JsString::from(key), &mut self.context).map_err(|error| {
            JsError::new(
                JsErrorKind::Eval,
                format!("读取脚本属性「{key}」失败：{error}"),
            )
        })?;
        let handles = self.handles.borrow();
        js_to_value(&value, &mut self.context, &handles)
    }

    fn run_microtasks(&mut self) {
        let _ = self.context.run_jobs();
    }
}

/// 只读引擎门面：宿主回调期间只提供 `unwrap`，避免与 `eval` 的 `&mut` 别名冲突。
#[derive(Clone)]
pub struct EngineFacade {
    /// 与 `BoaEngine` 共享的句柄索引。
    handles: Rc<RefCell<HandleTable>>,
}

impl std::fmt::Debug for EngineFacade {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EngineFacade").finish_non_exhaustive()
    }
}

impl ScriptEngine for EngineFacade {
    fn eval(&mut self, _source: &str, _name: &str) -> Result<Value, JsError> {
        Err(callback_unsupported("求值"))
    }

    fn call(
        &mut self,
        _function: ObjectHandle,
        _this: Value,
        _args: &[Value],
    ) -> Result<Value, JsError> {
        Err(callback_unsupported("函数调用"))
    }

    fn define_global(&mut self, _name: &str, _value: Value) -> Result<(), JsError> {
        Err(callback_unsupported("定义全局变量"))
    }

    fn define_class(
        &mut self,
        _name: &str,
        _proto: Option<ClassId>,
        _methods: &[(&str, HostFn)],
    ) -> Result<ClassId, JsError> {
        Err(callback_unsupported("定义类"))
    }

    fn wrap(&mut self, _class: ClassId, _native: u64) -> Result<ObjectHandle, JsError> {
        Err(callback_unsupported("包装宿主对象"))
    }

    fn unwrap(&self, object: ObjectHandle) -> Option<u64> {
        self.handles.borrow().unwrap(object)
    }

    fn get_property(&mut self, _object: ObjectHandle, _key: &str) -> Result<Value, JsError> {
        Err(callback_unsupported("读取对象属性"))
    }

    fn run_microtasks(&mut self) {
        // 回调期间没有独立的微任务队列可驱动，保持空操作。
    }
}

/// 回调期间不支持的引擎操作统一文案。
fn callback_unsupported(operation: &str) -> JsError {
    JsError::new(
        JsErrorKind::Internal,
        format!("脚本回调期间不支持{operation}，请避免在宿主绑定中递归求值"),
    )
}

/// Boa 引擎工厂；供 `EngineFactory` 注入。
pub fn boa_factory() -> Box<dyn ScriptEngine> {
    Box::new(BoaEngine::new())
}

/// 编译期确认工厂类型与端口一致。
const _: EngineFactory = boa_factory;

/// 让公共宏在本模块有唯一使用点，便于静态检查。
#[allow(dead_code)]
fn global_key() -> JsString {
    js_string!("document")
}
