//! F07 / M6-07、M6-08：完整性、R-L1-a 双向比对、needs 先于 handler。

#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use zl_js::{HostContext, IpcError, ObjectHandle, ScriptEngine, StubScriptEngine, Value};
use zl_json::Value as Json;
use zl_webapi::meta::{BindingSpec, Effect, Needs};
use zl_webapi::registry::{bindings, layout_bound_names, lookup};
use zl_webapi::{dispatch, LAYOUT_EXEMPTIONS, RL1A_APIS};

/// 测试上下文：记录宿主请求，按预设应答返回。
struct TestContext {
    engine: StubScriptEngine,
    requests: Vec<(String, Json)>,
    ack: Result<Json, String>,
}

impl TestContext {
    fn success() -> TestContext {
        let mut geometry = Json::object();
        geometry.insert("x", Json::Float(10.0));
        geometry.insert("y", Json::Float(20.0));
        geometry.insert("width", Json::Float(120.0));
        geometry.insert("height", Json::Float(36.0));
        let mut ack = Json::object();
        ack.insert("geometry", geometry);
        TestContext { engine: StubScriptEngine::new(), requests: Vec::new(), ack: Ok(ack) }
    }
}

impl HostContext for TestContext {
    fn engine(&mut self) -> &mut dyn ScriptEngine {
        &mut self.engine
    }
    fn host_request(&mut self, kind: &str, params: Json) -> Result<Json, IpcError> {
        self.requests.push((kind.to_string(), params));
        match &self.ack {
            Ok(value) => Ok(value.clone()),
            Err(reason) => Err(IpcError::Protocol(reason.clone())),
        }
    }
}

#[test]
fn 绑定表完整且没有重复入口() {
    let all = bindings();
    assert!(all.len() > 20, "全名单加上 P1 骨架应当有足够条目");
    let names: BTreeSet<&str> = all.iter().map(|spec| spec.name).collect();
    assert_eq!(names.len(), all.len(), "不得有重名绑定");
    for spec in all {
        assert!(!spec.name.is_empty());
        match spec.effect {
            Effect::SideEffect(_) | Effect::WriteDom => {
                assert!(!spec.caps.is_empty(), "{} 必须列出能力", spec.name)
            }
            Effect::Read => {}
        }
    }
}

#[test]
fn r_l1_a全名单与需要布局集合双向比对() {
    let expected: BTreeSet<&str> = RL1A_APIS
        .iter()
        .copied()
        .filter(|name| !LAYOUT_EXEMPTIONS.iter().any(|(exempt, _)| *exempt == *name))
        .collect();
    let actual: BTreeSet<&str> = layout_bound_names().into_iter().collect();
    for name in &expected {
        assert!(actual.contains(name), "R-L1-a 条目 {name} 漏标 needs=Layout");
    }
    for name in &actual {
        assert!(expected.contains(name), "多标 needs=Layout 的条目 {name} 不在 R-L1-a 或豁免表中");
    }
    for (name, reason) in LAYOUT_EXEMPTIONS {
        assert!(!reason.trim().is_empty(), "豁免 {name} 必须写中文理由");
    }
}

#[test]
fn 不存在表外入口() {
    assert!(lookup("__hidden_internal_helper").is_none());
    assert!(lookup("getBoundingClientRect").is_some());
}

#[test]
fn needs检查发生在handler之前且参数带原因码() {
    let mut ctx = TestContext::success();
    let native = (7u64 << 32) | 3u64;
    let result = dispatch(&mut ctx, "getBoundingClientRect", ObjectHandle(native), &[])
        .expect("布局查询成功时应当返回几何");
    assert_eq!(ctx.requests.len(), 1, "每次几何调用恰好一次布局查询");
    let (kind, params) = &ctx.requests[0];
    assert_eq!(kind, "Host.LayoutQuery");
    assert_eq!(params.get("api").and_then(Json::as_str), Some("getBoundingClientRect"));
    assert_eq!(params.get("doc").and_then(Json::as_i64), Some(7));
    assert_eq!(params.get("node").and_then(Json::as_i64), Some(3));
    assert_eq!(params.get("reason").and_then(Json::as_str), Some("R-L1-a"));
    let text = match result {
        Value::String(text) => text,
        other => panic!("应当返回几何文本，实际为 {other:?}"),
    };
    assert!(text.contains("120"), "几何文本应当包含真实宽度");
}

#[test]
fn 非几何读API不触发布局查询() {
    let mut ctx = TestContext::success();
    let value = dispatch(&mut ctx, "document.title", ObjectHandle(1), &[]).unwrap();
    assert!(ctx.requests.is_empty(), "needs=None 的绑定不得发布局查询");
    assert_eq!(value, Value::String("烛龙文档标题（桩实现）".to_string()));
}

#[test]
fn 表外API返回明确错误() {
    let mut ctx = TestContext::success();
    let error = dispatch(&mut ctx, "__hidden_internal_helper", ObjectHandle(1), &[]).unwrap_err();
    assert!(error.message.contains("未注册的 Web API"));
}

/// 保留一次类型引用，确保宏产出的 `BindingSpec` 可被外部按字段构造比较。
#[allow(dead_code)]
fn 绑定元数据形状(spec: &BindingSpec) -> (Needs, Effect) {
    (spec.needs, spec.effect)
}
