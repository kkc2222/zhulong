//! QA 独立对抗向量：R-L1-a 双向比对与三道防线（M6-07 / M6-08 / Q5）。
//!
//! PRD 名单由 QA 从 `docs/08-m6-prd.md` §3.1 M6-08① **独立转录**，不引用
//! `RL1A_APIS` 常量本身；两份名单任何一边多一个 / 少一个名字都是缺陷。

#![forbid(unsafe_code)]

use std::cell::RefCell;

use zl_js::{HostContext, IpcError, JsErrorKind, ObjectHandle, ScriptEngine, Value};
use zl_json::Value as Json;
use zl_webapi::meta::{Effect, Needs};
use zl_webapi::registry::{bindings, dispatch, lookup};
use zl_webapi::{r_l1_a_apis, LAYOUT_EXEMPTIONS};

/// PRD §3.1 M6-08① 的 R-L1-a 全名单（QA 独立转录；`Range 几何方法` 展开为
/// `Range.getBoundingClientRect` / `Range.getClientRects` 两个具体方法名）。
const PRD_RL1A: &[&str] = &[
    "getBoundingClientRect",
    "getClientRects",
    "offsetWidth",
    "offsetHeight",
    "offsetTop",
    "offsetLeft",
    "scrollWidth",
    "scrollHeight",
    "scrollTop",
    "scrollLeft",
    "scrollX",
    "scrollY",
    "elementFromPoint",
    "scrollIntoView",
    "IntersectionObserver",
    "ResizeObserver",
    "checkVisibility",
    "Range.getBoundingClientRect",
    "Range.getClientRects",
];

/// QA 自写的宿主上下文：记录 host_request 的调用轨迹，应答可配置。
struct QaHostContext {
    engine: Box<dyn ScriptEngine>,
    /// 每次 host_request 的 (kind, params) 轨迹。
    requests: RefCell<Vec<(String, Json)>>,
    /// 下一次 host_request 的应答（Ok 或 Err）。
    reply: RefCell<Result<Json, IpcError>>,
}

impl QaHostContext {
    fn new(reply: Result<Json, IpcError>) -> QaHostContext {
        QaHostContext {
            engine: zl_js::stub_factory(),
            requests: RefCell::new(Vec::new()),
            reply: RefCell::new(reply),
        }
    }
}

impl HostContext for QaHostContext {
    fn engine(&mut self) -> &mut dyn ScriptEngine {
        &mut *self.engine
    }
    fn host_request(&mut self, kind: &str, params: Json) -> Result<Json, IpcError> {
        self.requests.borrow_mut().push((kind.to_string(), params.clone()));
        self.reply.borrow().clone()
    }
}

/// 几何应答（带宽高）。
fn geometry_ack() -> Json {
    let mut geometry = Json::object();
    geometry.insert("x", Json::Float(1.0));
    geometry.insert("y", Json::Float(2.0));
    geometry.insert("width", Json::Float(30.0));
    geometry.insert("height", Json::Float(40.0));
    geometry.insert("found", Json::Bool(true));
    let mut ack = Json::object();
    ack.insert("geometry", geometry);
    ack
}

// ── 1. R-L1-a 双向比对（M6-08①，QA 独立名单） ─────────────────────────

#[test]
fn 产品名单每个接口都已标注需要布局() {
    for name in PRD_RL1A {
        let spec = lookup(name).unwrap_or_else(|| panic!("PRD R-L1-a 名单中的「{name}」未注册绑定"));
        assert_eq!(
            spec.needs,
            Needs::Layout,
            "「{name}」在 PRD 名单内，必须标注 needs == Layout"
        );
    }
}

#[test]
fn 标注为需要布局的绑定都在产品名单内() {
    let bound = r_l1_a_apis();
    for name in bound {
        assert!(
            PRD_RL1A.contains(name),
            "绑定层把「{name}」标为 needs=Layout，但它不在 PRD R-L1-a 名单里（乱标）"
        );
    }
}

#[test]
fn 实现名单与产品名单集合完全一致() {
    let mut implemented: Vec<&str> = r_l1_a_apis().to_vec();
    let mut prd: Vec<&str> = PRD_RL1A.to_vec();
    implemented.sort_unstable();
    prd.sort_unstable();
    assert_eq!(implemented, prd, "实现名单与 PRD 名单必须逐名一致（多一个少一个都算缺陷）");
    assert_eq!(implemented.len(), 19, "R-L1-a 名单应当有 19 个名字");
}

#[test]
fn 豁免列表必须显式且每条带中文理由() {
    for (name, reason) in LAYOUT_EXEMPTIONS {
        assert!(
            lookup(name).is_some(),
            "豁免条目「{name}」必须是已注册的绑定"
        );
        assert!(
            !reason.trim().is_empty(),
            "豁免条目「{name}」必须写中文理由"
        );
    }
}

// ── 2. needs 检查发生在 handler 之前（M6-07④） ────────────────────────

#[test]
fn 布局查询失败时绝不调用handler也不返回尺寸() {
    let mut ctx = QaHostContext::new(Err(IpcError::Protocol("布局升级失败：文档尚未就绪".to_string())));
    let error = dispatch(&mut ctx, "getBoundingClientRect", ObjectHandle(1), &[])
        .expect_err("布局查询失败必须报错");
    assert_eq!(error.kind, JsErrorKind::HostCall);
    assert!(
        error.message.contains("布局"),
        "错误文案必须说明是布局查询失败：{}",
        error.message
    );
    let requests = ctx.requests.borrow();
    assert_eq!(requests.len(), 1, "应当恰好发过一次 Host.LayoutQuery");
    let (kind, params) = &requests[0];
    assert_eq!(kind, "Host.LayoutQuery");
    assert_eq!(params.get("api").and_then(Json::as_str), Some("getBoundingClientRect"));
    assert_eq!(params.get("reason").and_then(Json::as_str), Some("R-L1-a"), "查询参数必须带原因码");
}

#[test]
fn 其他几何API的needs检查同样先于handler() {
    // offsetWidth 的 handler 本轮会拒绝执行，但 needs 检查必须**先**发生：
    // 布局查询失败时错误来自 needs 阶段（HostCall），而不是 handler 的桩拒绝。
    let mut ctx = QaHostContext::new(Err(IpcError::Timeout));
    let error = dispatch(&mut ctx, "offsetWidth", ObjectHandle(1), &[]).expect_err("必须失败");
    assert_eq!(error.kind, JsErrorKind::HostCall, "失败必须发生在 needs 检查阶段");
    let requests = ctx.requests.borrow();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].0, "Host.LayoutQuery");
    assert_eq!(requests[0].1.get("api").and_then(Json::as_str), Some("offsetWidth"));
}

#[test]
fn 布局查询成功后才执行handler且几何可读回() {
    let mut ctx = QaHostContext::new(Ok(geometry_ack()));
    let value = dispatch(&mut ctx, "getBoundingClientRect", ObjectHandle(1), &[])
        .expect("几何应答齐全时应当成功");
    let requests = ctx.requests.borrow();
    assert_eq!(requests.len(), 1, "只应发一次布局查询");
    let text = match &value {
        Value::String(text) => text.clone(),
        other => panic!("几何结果应当是可读文本，实际 {other:?}"),
    };
    let geometry = zl_json::parse(&text).expect("几何文本应当是合法 JSON");
    assert_eq!(geometry.get("width").and_then(Json::as_f64), Some(30.0));
    assert_eq!(geometry.get("height").and_then(Json::as_f64), Some(40.0));
}

#[test]
fn 无几何应答时明确报错绝不伪造零尺寸() {
    // 应答是 Null（缺 geometry / 缺宽高字段）：必须报错，不得给出 0×0。
    for bad_ack in [Json::Null, Json::object()] {
        let mut ctx = QaHostContext::new(Ok(bad_ack.clone()));
        let error = dispatch(&mut ctx, "getBoundingClientRect", ObjectHandle(1), &[])
            .expect_err("缺少几何字段必须报错");
        assert!(
            error.message.contains("伪造零尺寸") || error.message.contains("缺少几何"),
            "错误必须说明不返回伪造零尺寸：{}",
            error.message
        );
        let text = format!("{error}");
        assert!(!text.contains("width: 0"), "不得出现零尺寸结果");
    }
}

// ── 3. 非几何 / 表外入口 ──────────────────────────────────────────────

#[test]
fn 非几何API不发布局查询直接执行handler() {
    let mut ctx = QaHostContext::new(Ok(geometry_ack()));
    let value = dispatch(&mut ctx, "document.title", ObjectHandle(0), &[])
        .expect("非几何读 API 不应触发布局查询");
    assert!(ctx.requests.borrow().is_empty(), "needs=None 的绑定不得发 Host.LayoutQuery");
    match value {
        Value::String(title) => assert!(title.contains("标题"), "应当返回标题桩值：{title}"),
        other => panic!("应当返回字符串标题，实际 {other:?}"),
    }
}

#[test]
fn 表外API返回明确错误且不查询布局() {
    let mut ctx = QaHostContext::new(Ok(geometry_ack()));
    let error = dispatch(&mut ctx, "window.prompt", ObjectHandle(0), &[])
        .expect_err("未注册的 API 必须报错");
    assert!(
        error.message.contains("未注册"),
        "错误文案应说明未注册：{}",
        error.message
    );
    assert!(ctx.requests.borrow().is_empty());
}

// ── 4. 绑定表完整性（M6-07③ 的运行期复核） ────────────────────────────

#[test]
fn 全表元数据完整且无重名() {
    let table = bindings();
    assert!(table.len() >= PRD_RL1A.len(), "绑定表至少应覆盖 R-L1-a 全名单");
    let mut seen = Vec::new();
    for spec in table {
        assert!(!spec.name.is_empty());
        assert!(!seen.contains(&spec.name), "绑定名「{}」重复", spec.name);
        seen.push(spec.name);
        // 每个 SideEffect / WriteDom 的 caps 必须非空（ApprovalKind 由枚举保证非空）。
        if let Effect::SideEffect(_) | Effect::WriteDom = spec.effect {
            assert!(!spec.caps.is_empty(), "「{}」有副作用但没列能力", spec.name);
        }
    }
}
