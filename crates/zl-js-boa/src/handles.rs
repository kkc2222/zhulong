//! 句柄表与 GC 根（D-47）。
//!
//! `JsObject` 是 GC 管理的指针，Rust 侧 `BTreeMap` 持有它**不构成 GC 根**。
//! 因此这里在全局对象上挂一个隐藏数组 `__ZL_ROOTS`，每个受管对象都被它强引用；
//! Rust 侧的三张表只做索引与 `native:u64` 往返。

use std::collections::BTreeMap;

use boa_engine::builtins::object::OrdinaryObject;
use boa_engine::object::builtins::JsArray;
use boa_engine::property::Attribute;
use boa_engine::{Context, JsObject, JsString, JsValue, js_string};
use zl_js::value::{ClassId, JsError, JsErrorKind, ObjectHandle};

/// 受管对象索引表；与 `Context` 同线程创建、使用、销毁。
pub(crate) struct HandleTable {
    /// 下一个句柄编号，从 1 起（0 保留为「无对象」）。
    next: u64,
    /// 句柄 → JS 对象（用于 `call` / `get_property`）。
    objects: BTreeMap<u64, JsObject>,
    /// 句柄 → 宿主整数（用于 `unwrap`）。
    natives: BTreeMap<u64, u64>,
    /// 宿主整数 → 句柄（用于 `wrap` 幂等）。
    by_native: BTreeMap<u64, u64>,
    /// 隐藏全局根数组。
    roots: JsArray,
}

impl HandleTable {
    /// 建表并在全局对象上安装隐藏根数组。
    pub(crate) fn new(context: &mut Context) -> Result<HandleTable, JsError> {
        let roots = JsArray::new(context).map_err(|error| {
            JsError::new(
                JsErrorKind::Internal,
                format!("无法创建脚本对象根数组：{error}"),
            )
        })?;
        context
            .register_global_property(js_string!("__ZL_ROOTS"), roots.clone(), Attribute::all())
            .map_err(|error| {
                JsError::new(
                    JsErrorKind::Internal,
                    format!("无法安装脚本对象根数组：{error}"),
                )
            })?;
        Ok(HandleTable {
            next: 1,
            objects: BTreeMap::new(),
            natives: BTreeMap::new(),
            by_native: BTreeMap::new(),
            roots,
        })
    }

    /// 把宿主整数包装成脚本对象；同一宿主整数重复包装返回同一句柄（幂等）。
    pub(crate) fn wrap(
        &mut self,
        class: ClassId,
        native: u64,
        proto: Option<JsObject>,
        context: &mut Context,
    ) -> Result<ObjectHandle, JsError> {
        if let Some(&handle) = self.by_native.get(&native) {
            return Ok(ObjectHandle(handle));
        }
        let object = JsObject::from_proto_and_data(proto, OrdinaryObject);
        self.roots.push(object.clone(), context).map_err(|error| {
            JsError::new(JsErrorKind::Internal, format!("脚本对象加入根数组失败：{error}"))
        })?;
        let handle = self.next;
        self.next = self.next.saturating_add(1);
        self.objects.insert(handle, object);
        self.natives.insert(handle, native);
        self.by_native.insert(native, handle);
        // `class` 目前只作为元数据保留：v1 的类分派靠原型对象，不需要额外表。
        let _ = class;
        Ok(ObjectHandle(handle))
    }

    /// 由句柄取回宿主整数；未命中返回 `None`。
    pub(crate) fn unwrap(&self, object: ObjectHandle) -> Option<u64> {
        self.natives.get(&object.0).copied()
    }

    /// 由句柄取回 JS 对象。
    pub(crate) fn object(&self, object: ObjectHandle) -> Option<JsObject> {
        self.objects.get(&object.0).cloned()
    }

    /// 由 JS 值反查受管句柄；未受管的值返回 `None`。
    pub(crate) fn handle_of(&self, value: &JsValue) -> Option<ObjectHandle> {
        let object = value.as_object()?;
        self.objects.iter().find_map(|(&handle, managed)| {
            if *managed == object {
                Some(ObjectHandle(handle))
            } else {
                None
            }
        })
    }

    /// 当前受管对象数量（供自测断言根数组覆盖）。
    pub(crate) fn len(&self) -> usize {
        self.objects.len()
    }
}

impl std::fmt::Debug for HandleTable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HandleTable")
            .field("next", &self.next)
            .field("objects", &self.objects.len())
            .field("natives", &self.natives.len())
            .field("by_native", &self.by_native.len())
            .finish_non_exhaustive()
    }
}

/// 让 `JsString::from` 的调用点在本模块也保持统一（避免散落的字面量宏）。
#[allow(dead_code)]
fn root_key() -> JsString {
    JsString::from("__ZL_ROOTS")
}
