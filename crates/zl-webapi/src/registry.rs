//! 绑定表、`bindings!` 宏与唯一运行期入口 `dispatch`。
//!
//! 三道防线：
//!
//! 1. 编译期：[`bindings!`] 要求五字段齐全，并对元数据做 `const` 校验；
//! 2. 测试期：`tests/registry.rs` 做 R-L1-a 双向比对；
//! 3. 运行期：`dispatch` **只查表**，先做 `needs` 检查再调 `handler`，
//!    因此不存在绕过布局检查的表外入口。

use std::cell::RefCell;

use zl_js::{HostContext, IpcError, JsError, JsErrorKind, ObjectHandle, Value};

use crate::dom::append_child;
use crate::events::add_event_listener;
use crate::fetch::fetch;
use crate::geometry::{
    get_bounding_client_rect, read_document_title, unsupported_geometry, RL1A_APIS,
};
use crate::meta::{ApprovalKind, BindingSpec, Effect, Needs};
use crate::navigation::set_location_href;
use crate::timer::set_timeout;
use zl_json::Value as Json;

/// 声明绑定表。
///
/// 每个条目必须按 `name / needs / effect / caps / handler` 顺序写全；
/// 副作用或 DOM 写入却没列能力会在编译期失败。
#[macro_export]
macro_rules! bindings {
    ($( BindingSpec {
        name: $name:expr,
        needs: $needs:expr,
        effect: $effect:expr,
        caps: $caps:expr,
        handler: $handler:expr $(,)?
    } ),+ $(,)?) => {{
        $(
            const _: () = {
                assert!(
                    $crate::meta::is_valid_binding($needs, $effect, $caps),
                    "绑定元数据不完整：副作用与 DOM 写入必须列出能力，审批种类必须具体"
                );
            };
        )+
        &[
            $(
                $crate::meta::BindingSpec {
                    name: $name,
                    needs: $needs,
                    effect: $effect,
                    caps: $caps,
                    handler: $handler,
                }
            ),+
        ]
    }};
}

/// 全量绑定表：R-L1-a 全名单 + 一个非几何读 API + P1 骨架。
pub static BINDINGS: &[BindingSpec] = bindings![
    BindingSpec {
        name: "document.title",
        needs: Needs::None,
        effect: Effect::Read,
        caps: &["dom-read"],
        handler: read_document_title,
    },
    BindingSpec {
        name: "getBoundingClientRect",
        needs: Needs::Layout,
        effect: Effect::Read,
        caps: &["layout-read"],
        handler: get_bounding_client_rect,
    },
    BindingSpec {
        name: "getClientRects",
        needs: Needs::Layout,
        effect: Effect::Read,
        caps: &["layout-read"],
        handler: unsupported_geometry,
    },
    BindingSpec {
        name: "offsetWidth",
        needs: Needs::Layout,
        effect: Effect::Read,
        caps: &["layout-read"],
        handler: unsupported_geometry,
    },
    BindingSpec {
        name: "offsetHeight",
        needs: Needs::Layout,
        effect: Effect::Read,
        caps: &["layout-read"],
        handler: unsupported_geometry,
    },
    BindingSpec {
        name: "offsetTop",
        needs: Needs::Layout,
        effect: Effect::Read,
        caps: &["layout-read"],
        handler: unsupported_geometry,
    },
    BindingSpec {
        name: "offsetLeft",
        needs: Needs::Layout,
        effect: Effect::Read,
        caps: &["layout-read"],
        handler: unsupported_geometry,
    },
    BindingSpec {
        name: "scrollWidth",
        needs: Needs::Layout,
        effect: Effect::Read,
        caps: &["layout-read"],
        handler: unsupported_geometry,
    },
    BindingSpec {
        name: "scrollHeight",
        needs: Needs::Layout,
        effect: Effect::Read,
        caps: &["layout-read"],
        handler: unsupported_geometry,
    },
    BindingSpec {
        name: "scrollTop",
        needs: Needs::Layout,
        effect: Effect::Read,
        caps: &["layout-read"],
        handler: unsupported_geometry,
    },
    BindingSpec {
        name: "scrollLeft",
        needs: Needs::Layout,
        effect: Effect::Read,
        caps: &["layout-read"],
        handler: unsupported_geometry,
    },
    BindingSpec {
        name: "scrollX",
        needs: Needs::Layout,
        effect: Effect::Read,
        caps: &["layout-read"],
        handler: unsupported_geometry,
    },
    BindingSpec {
        name: "scrollY",
        needs: Needs::Layout,
        effect: Effect::Read,
        caps: &["layout-read"],
        handler: unsupported_geometry,
    },
    BindingSpec {
        name: "elementFromPoint",
        needs: Needs::Layout,
        effect: Effect::Read,
        caps: &["layout-read"],
        handler: unsupported_geometry,
    },
    BindingSpec {
        name: "scrollIntoView",
        needs: Needs::Layout,
        effect: Effect::Read,
        caps: &["layout-read"],
        handler: unsupported_geometry,
    },
    BindingSpec {
        name: "IntersectionObserver",
        needs: Needs::Layout,
        effect: Effect::Read,
        caps: &["layout-read"],
        handler: unsupported_geometry,
    },
    BindingSpec {
        name: "ResizeObserver",
        needs: Needs::Layout,
        effect: Effect::Read,
        caps: &["layout-read"],
        handler: unsupported_geometry,
    },
    BindingSpec {
        name: "checkVisibility",
        needs: Needs::Layout,
        effect: Effect::Read,
        caps: &["layout-read"],
        handler: unsupported_geometry,
    },
    BindingSpec {
        name: "Range.getBoundingClientRect",
        needs: Needs::Layout,
        effect: Effect::Read,
        caps: &["layout-read"],
        handler: unsupported_geometry,
    },
    BindingSpec {
        name: "Range.getClientRects",
        needs: Needs::Layout,
        effect: Effect::Read,
        caps: &["layout-read"],
        handler: unsupported_geometry,
    },
    BindingSpec {
        name: "Node.appendChild",
        needs: Needs::None,
        effect: Effect::SideEffect(ApprovalKind::DomWrite),
        caps: &["dom-write"],
        handler: append_child,
    },
    BindingSpec {
        name: "EventTarget.addEventListener",
        needs: Needs::None,
        effect: Effect::Read,
        caps: &["event-listen"],
        handler: add_event_listener,
    },
    BindingSpec {
        name: "setTimeout",
        needs: Needs::None,
        effect: Effect::Read,
        caps: &["timer"],
        handler: set_timeout,
    },
    BindingSpec {
        name: "fetch",
        needs: Needs::None,
        effect: Effect::SideEffect(ApprovalKind::Network),
        caps: &["network"],
        handler: fetch,
    },
    BindingSpec {
        name: "location.href",
        needs: Needs::None,
        effect: Effect::SideEffect(ApprovalKind::Navigate),
        caps: &["navigate"],
        handler: set_location_href,
    },
];

// `HostFn` 签名固定，无法直接传布局应答；本轮引擎单线程且 dispatch 同步完成，
// 用线程局部槽把最近一次成功的 `Host.LayoutQuery` 应答交给 handler。
// 引擎接入后可由适配器上下文替换该机制，绑定表与内核无需改动。
thread_local! {
    static LAST_LAYOUT_ACK: RefCell<Json> = const { RefCell::new(Json::Null) };
}

/// 取最近一次布局查询应答（仅供本轮 handler 使用）。
pub fn last_layout_ack() -> Json {
    LAST_LAYOUT_ACK.with(|slot| slot.borrow().clone())
}

/// 全量绑定表（与 [`BINDINGS`] 同一份数据）。
pub fn bindings() -> &'static [BindingSpec] {
    BINDINGS
}

/// 按名字查绑定；**这是唯一的运行期入口**，没有表外调用路径。
pub fn lookup(name: &str) -> Option<&'static BindingSpec> {
    BINDINGS.iter().find(|spec| spec.name == name)
}

/// 统一分派：查表 → `needs` 检查（布局查询成功）→ `handler`。
///
/// 布局查询失败时直接返回中文错误，**绝不调用 handler**，也不会伪造零尺寸。
pub fn dispatch(
    ctx: &mut dyn HostContext,
    name: &str,
    this: ObjectHandle,
    args: &[Value],
) -> Result<Value, JsError> {
    let spec = lookup(name).ok_or_else(|| {
        JsError::new(JsErrorKind::Type, format!("未注册的 Web API：{name}"))
    })?;
    if spec.needs == Needs::Layout {
        let native = ctx.engine().unwrap(this).unwrap_or(this.0);
        let (doc, node) = crate::dom::decode_native(native);
        let mut params = Json::object();
        params.insert("api", Json::String(name.to_string()));
        params.insert("doc", Json::Int(i64::from(doc)));
        params.insert("node", Json::Int(i64::from(node)));
        params.insert("reason", Json::String("R-L1-a".to_string()));
        let ack = ctx.host_request("Host.LayoutQuery", params).map_err(|error| {
            JsError::new(
                JsErrorKind::HostCall,
                format!("布局查询失败（{name}）：{error}"),
            )
        })?;
        LAST_LAYOUT_ACK.with(|slot| *slot.borrow_mut() = ack);
    }
    (spec.handler)(ctx, this, args)
}

/// 供完整性测试使用：全名单是否都已登记为 `needs == Layout`。
pub fn layout_bound_names() -> Vec<&'static str> {
    BINDINGS
        .iter()
        .filter(|spec| spec.needs == Needs::Layout)
        .map(|spec| spec.name)
        .collect()
}

/// 供 CLI 导出：把绑定表转成逐行中文说明。
pub fn describe_bindings() -> Vec<String> {
    BINDINGS
        .iter()
        .map(|spec| {
            let caps = spec.caps.join("、");
            format!(
                "{}｜{}｜{}｜能力：{}",
                spec.name,
                crate::meta::needs_label(spec.needs),
                crate::meta::effect_label(spec.effect),
                caps
            )
        })
        .collect()
}

/// `RL1A_APIS` 的只读引用（供测试双向比对，避免两处硬编码）。
pub fn r_l1_a() -> &'static [&'static str] {
    RL1A_APIS
}
