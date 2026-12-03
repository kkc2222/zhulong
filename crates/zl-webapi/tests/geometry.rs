//! M6-08 / Q5：布局查询失败时返回明确错误，绝不伪造零尺寸。

#![forbid(unsafe_code)]

use zl_js::{HostContext, IpcError, JsErrorKind, ObjectHandle, ScriptEngine, StubScriptEngine, Value};
use zl_json::Value as Json;
use zl_webapi::dispatch;

struct FailingContext {
    engine: StubScriptEngine,
    calls: usize,
    failure: String,
}

impl HostContext for FailingContext {
    fn engine(&mut self) -> &mut dyn ScriptEngine {
        &mut self.engine
    }
    fn host_request(&mut self, _kind: &str, _params: Json) -> Result<Json, IpcError> {
        self.calls += 1;
        Err(IpcError::Protocol(self.failure.clone()))
    }
}

#[test]
fn 布局升级失败返回中文错误且不调用handler() {
    let mut ctx = FailingContext {
        engine: StubScriptEngine::new(),
        calls: 0,
        failure: "文档 D-7 布局升级失败：缺少可用字体".to_string(),
    };
    let error = dispatch(&mut ctx, "getBoundingClientRect", ObjectHandle(7), &[]).unwrap_err();
    assert_eq!(error.kind, JsErrorKind::HostCall);
    assert!(error.message.contains("布局查询失败"));
    assert!(!error.message.contains("UnsupportedByStub"), "错误文案不裸写枚举名");
    assert_eq!(ctx.calls, 1);
}

#[test]
fn 应答缺少几何字段时也不返回伪造零尺寸() {
    struct BadAck {
        engine: StubScriptEngine,
    }
    impl HostContext for BadAck {
        fn engine(&mut self) -> &mut dyn ScriptEngine {
            &mut self.engine
        }
        fn host_request(&mut self, _kind: &str, _params: Json) -> Result<Json, IpcError> {
            Ok(Json::object())
        }
    }
    let mut ctx = BadAck { engine: StubScriptEngine::new() };
    let error = dispatch(&mut ctx, "getBoundingClientRect", ObjectHandle(9), &[]).unwrap_err();
    assert_eq!(error.kind, JsErrorKind::HostCall);
    assert!(error.message.contains("不返回伪造零尺寸"));
}

#[test]
fn 几何API本轮只提供标注不执行真实读取() {
    let mut ctx = FailingContext {
        engine: StubScriptEngine::new(),
        calls: 0,
        failure: "不应走到这里".to_string(),
    };
    let error = dispatch(&mut ctx, "offsetWidth", ObjectHandle(1), &[]).unwrap_err();
    // needs 检查先执行，所以这里先看到布局查询失败，而不是 handler 的桩错误。
    assert_eq!(error.kind, JsErrorKind::HostCall);
    assert_eq!(ctx.calls, 1);
    let _ = Value::Null;
}
