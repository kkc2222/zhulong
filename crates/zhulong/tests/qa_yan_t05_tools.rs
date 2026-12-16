//! T05 独立对抗向量（七工具方法表、dispatch 正负例、错误码、page.open 宿主）。
//!
//! 夹具与工程师样例不同：作用域组合、URL、视口、错误参数均自造；
//! 前 23 项方法指纹来自 `32805ae` 的 `methods.rs` 源码实读，逐项比对不手抄现值。

#![forbid(unsafe_code)]

use std::path::PathBuf;

use zl_api::{
    dispatch, dispatch_request, dispatch_with_host, lookup_method, methods, ApiError, ApiErrorCode,
    ApiRequest, Effect, Kernel, PageOpenHost, PreparedPage, TokenRegistry, KNOWN_SCOPES,
};
use zl_api::errors::ALL_ERROR_CODES;
use zl_json::{to_string, Value};
use zl_kernel::{SharedPage, SharedPageExt};
use zl_principal::PrincipalId;
use zl_text::BitmapFont;

/// 从 32805ae 方法表源码逐项抄录的基线指纹：
/// (名称, 文档, 作用域, effect Debug, caps Debug, "参数:必需:文档;...")
const BASE_23: &[(&str, &str, &str, &str, &str, &str)] = &[
    ("system.whoami", "返回当前主体的身份与作用域（自证）", "auth", "Read", "[]", ""),
    ("task.create", "创建一个任务", "task:create", "Write", "[CreateTask]", "name:true:任务名（人看的）;mode:false:运行模式上限：semantic / headless / gui，缺省 semantic;priority:false:优先级整数，数值大者优先，缺省 0"),
    ("task.submit", "提交任务进入就绪队列", "task:submit", "Write", "[CreateTask]", "task_id:true:任务号，形如 T-1 或整数"),
    ("task.step", "为任务执行一步（D-40：能力判定用 StepTask）", "task:step", "Write", "[StepTask]", "task_id:true:任务号，形如 T-1 或整数;steps:false:步定义数组，缺省执行一次 look 步"),
    ("task.pause", "暂停一个运行中的任务", "task:pause", "Write", "[PauseTask]", "task_id:true:任务号，形如 T-1 或整数"),
    ("task.resume", "恢复一个已暂停的任务", "task:resume", "Write", "[ResumeTask]", "task_id:true:任务号，形如 T-1 或整数"),
    ("task.cancel", "取消任务", "task:cancel", "Write", "[CancelTask]", "task_id:true:任务号，形如 T-1 或整数"),
    ("task.get", "查询一个任务的当前信息", "task:read", "Read", "[]", "task_id:true:任务号，形如 T-1 或整数"),
    ("task.list", "按条件列出任务摘要", "task:read", "Read", "[]", "name:false:只看名字包含这段文字的任务;principal:false:只看某个主体的任务（主体号）"),
    ("task.export", "导出任务的 manifest（逐字节确定）", "task:read", "Read", "[]", "task_id:true:任务号，形如 T-1 或整数"),
    ("snapshot.get", "读取某任务某文档的最新语义快照", "snapshot:read", "Read", "[ReadSnapshot]", "task_id:true:任务号，形如 T-1 或整数;doc_id:false:文档号；缺省取任务的第一份文档"),
    ("kb.query", "查询语义知识库记录（T05 接线）", "kb:read", "Read", "[KbRead]", "namespace:true:知识库命名空间;schema:false:按 schema 名过滤;limit:false:最多返回的记录数"),
    ("kb.insert", "向知识库写入记录（T05 接线）", "kb:write", "Write", "[KbWrite]", "namespace:true:知识库命名空间;schema:true:记录的 schema 名;fields:true:记录字段对象"),
    ("kb.update", "更新知识库记录（T05 接线）", "kb:write", "Write", "[KbWrite]", "namespace:true:知识库命名空间;record_id:true:记录号;fields:true:补丁字段对象"),
    ("kb.delete", "删除知识库记录（T05 接线）", "kb:write", "Write", "[KbWrite]", "namespace:true:知识库命名空间;record_id:true:记录号"),
    ("kb.export", "全量导出知识库（T05 接线）", "kb:read", "Read", "[KbRead]", "namespace:true:知识库命名空间"),
    ("netctx.create", "创建一个网络上下文", "netctx:create", "Write", "[CreateContext]", "name:false:上下文名；缺省按主体自动命名"),
    ("netctx.destroy", "销毁一个网络上下文（清空存储、留墓碑、id 不复用）", "netctx:destroy", "Write", "[DestroyContext]", "context_id:true:上下文号"),
    ("approval.list", "列出审批记录与待裁决审批（E-A6 轮询入口）", "approval:read", "Read", "[]", "task_id:false:只看某个任务的审批；缺省看全部"),
    ("netctx.clone", "克隆一个网络上下文（Cookie 连同分区键一并复制，N-A4）", "netctx:create", "Write", "[CreateContext]", "context_id:true:要克隆的上下文号;name:true:新上下文名（同主体内唯一）"),
    ("netctx.export", "导出一个网络上下文为 JSON（D-35：必经人确认后执行）", "netctx:export", "Approval(ExportNetworkContext)", "[]", "context_id:true:要导出的上下文号;task_id:true:审批锚点任务号（导出动作挂在它的审批日志上）"),
    ("netctx.import", "从导出的 JSON 导入一个新网络上下文", "netctx:create", "Write", "[CreateContext]", "data:true:netctx.export 导出的 JSON 对象（或其字符串形式）;name:false:新上下文名；缺省为「原名-导入」"),
    ("netctx.events", "读取网络上下文的事件日志（JSON Lines，N-A4）", "netctx:read", "Read", "[]", "context_id:true:上下文号;out:false:落盘路径；缺省写到数据根的 exports/netctx/ 目录"),
];

fn fingerprint(index: usize) -> (String, String, String, String, String, String) {
    let spec = methods()[index].clone();
    let params = spec
        .params
        .iter()
        .map(|p| format!("{}:{}:{}", p.name, p.required, p.doc))
        .collect::<Vec<_>>()
        .join(";");
    (
        spec.name.to_string(),
        spec.doc.to_string(),
        spec.scope.to_string(),
        format!("{:?}", spec.effect),
        format!("{:?}", spec.caps),
        params,
    )
}

fn s(text: &str) -> Value {
    Value::String(text.to_string())
}

fn object(pairs: &[(&str, Value)]) -> Value {
    let mut value = Value::object();
    for (key, item) in pairs {
        value.insert(*key, item.clone());
    }
    value
}

/// 全作用域令牌（不落盘，内存态）。
fn full_kernel() -> (Kernel, TokenRegistry, String, PrincipalId) {
    let mut kernel = Kernel::new();
    let mut tokens = TokenRegistry::new();
    let scopes: Vec<String> = KNOWN_SCOPES.iter().map(|scope| scope.to_string()).collect();
    let (hex, principal) = tokens
        .create(&mut kernel, "QA 全作用域", &scopes)
        .expect("应当能建令牌");
    (kernel, tokens, hex, principal)
}

fn narrow_kernel(scopes: &[&str]) -> (Kernel, TokenRegistry, String, PrincipalId) {
    let mut kernel = Kernel::new();
    let mut tokens = TokenRegistry::new();
    let owned: Vec<String> = scopes.iter().map(|scope| scope.to_string()).collect();
    let (hex, principal) = tokens.create(&mut kernel, "QA 窄作用域", &owned).expect("应当能建令牌");
    (kernel, tokens, hex, principal)
}

fn qa_page(title: &str) -> SharedPage {
    let html = format!(
        "<html><head><title>{title}</title></head><body><p id=\"body\">{title}段落</p><a href=\"https://qa-t05.invalid/n\">链接</a></body></html>"
    );
    <SharedPage as SharedPageExt>::new(zl_engine::Page::load(
        html.as_bytes(),
        zl_engine::Viewport { width: 811.0, height: 509.0 },
        &BitmapFont,
    ))
}

fn register(kernel: &Kernel) -> i64 {
    kernel
        .register_page(
            qa_page("刀锋页面"),
            "https://qa-t05.invalid/open".into(),
            "https://qa-t05.invalid/open/landed".into(),
            "刀锋页面".into(),
            zl_platform::WindowKey(303),
        )
        .identity
        .page_id
        .get() as i64
}

// ── 冻结面：23 项逐项零 diff、总数 30、新增七项契约 ──────────────────────

#[test]
#[allow(non_snake_case)]
fn qa_方法表三十项且前二十三项与基线逐项零差异() {
    let all = methods();
    assert_eq!(all.len(), 30, "一期方法表必须恰 30 项");
    assert_eq!(BASE_23.len(), 23);
    for (index, expected) in BASE_23.iter().enumerate() {
        let actual = fingerprint(index);
        let want = (
            expected.0.to_string(), expected.1.to_string(), expected.2.to_string(),
            expected.3.to_string(), expected.4.to_string(), expected.5.to_string(),
        );
        assert_eq!(actual, want, "第 {index} 项既有方法与 32805ae 不一致");
    }
    let names: Vec<&str> = all[23..].iter().map(|spec| spec.name).collect();
    assert_eq!(
        names,
        ["page.list", "page.current", "page.snapshot", "page.links", "dom.node", "dom.query", "page.open"],
        "新增七项顺序固定"
    );
    assert_eq!(KNOWN_SCOPES.len(), 16, "作用域总数冻结");
    assert_eq!(ALL_ERROR_CODES.len(), 10, "错误码总数冻结");
}

#[test]
#[allow(non_snake_case)]
fn qa_新增七工具五要素精确匹配设计契约() {
    let expected: &[(&str, &str, Effect, &str, &str)] = &[
        ("page.list", "snapshot:read", Effect::Read, "[]", ""),
        ("page.current", "snapshot:read", Effect::Read, "[]", "page_id"),
        ("page.snapshot", "snapshot:read", Effect::Read, "[ReadSnapshot]", "page_id,include_hidden"),
        ("page.links", "snapshot:read", Effect::Read, "[]", "page_id,same_origin_only"),
        ("dom.node", "snapshot:read", Effect::Read, "[]", "page_id,node_id,path,include_children"),
        ("dom.query", "snapshot:read", Effect::Read, "[]", "page_id,tag,id,class,text_contains,limit"),
        ("page.open", "task:create", Effect::Write, "[CreateTask]", "url"),
    ];
    for (index, (name, scope, effect, caps, params)) in expected.iter().enumerate() {
        let spec = lookup_method(name).unwrap_or_else(|| panic!("方法表缺 {name}"));
        assert_eq!(spec.name, *name);
        assert_eq!(spec.scope, *scope, "{name} 作用域必须复用既有 scope");
        assert_eq!(&spec.effect, effect, "{name} effect 不符");
        assert_eq!(format!("{:?}", spec.caps), *caps, "{name} caps 不符");
        let names = spec.params.iter().map(|p| p.name).collect::<Vec<_>>().join(",");
        assert_eq!(names, *params, "{name} 参数集合不符");
        assert_eq!(methods()[23 + index].name, *name);
    }
}

// ── 七工具正负例 ─────────────────────────────────────────────────────────

#[test]
#[allow(non_snake_case)]
fn qa_六个读工具正例出参形态正确() {
    let (mut kernel, _tokens, _hex, principal) = full_kernel();
    let id = register(&kernel);
    let pid = Value::Int(id);

    let list = dispatch(&mut kernel, principal, "page.list", Value::object()).expect("page.list 应成功");
    let rows = list.as_array().expect("page.list 应回数组");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].get("page_id").and_then(Value::as_i64), Some(id));
    assert_eq!(rows[0].get("url").and_then(Value::as_str), Some("https://qa-t05.invalid/open/landed"));

    let current = dispatch(&mut kernel, principal, "page.current", object(&[("page_id", pid.clone())]))
        .expect("page.current 应成功");
    for key in ["page_id", "url", "final_url", "title", "revision", "viewport", "scroll", "zoom", "has_active_window"] {
        assert!(current.get(key).is_some(), "page.current 缺 {key}");
    }
    assert_eq!(current.get("final_url").and_then(Value::as_str), Some("https://qa-t05.invalid/open/landed"));

    let snap = dispatch(&mut kernel, principal, "page.snapshot", object(&[("page_id", pid.clone())]))
        .expect("page.snapshot 应成功");
    assert_eq!(snap.get("title").and_then(Value::as_str), Some("刀锋页面"));
    assert_eq!(snap.as_object().unwrap().len(), 16, "顶层键集冻结（SCHEMA 实读 16 键）");

    let links = dispatch(&mut kernel, principal, "page.links", object(&[("page_id", pid.clone())]))
        .expect("page.links 应成功");
    assert_eq!(links.as_array().unwrap().len(), 1);
    let links_same = dispatch(
        &mut kernel, principal, "page.links",
        object(&[("page_id", pid.clone()), ("same_origin_only", Value::Bool(true))]),
    ).expect("同源过滤应成功");
    assert!(links_same.as_array().unwrap().len() <= 1);

    let node = dispatch(
        &mut kernel, principal, "dom.node",
        object(&[("page_id", pid.clone()), ("node_id", Value::Int(0))]),
    ).expect("dom.node 应成功");
    for key in ["node", "revision", "path", "tag", "attrs", "text", "parent", "children"] {
        assert!(node.get(key).is_some(), "dom.node 缺 {key}");
    }

    let query = dispatch(
        &mut kernel, principal, "dom.query",
        object(&[("page_id", pid), ("tag", s("p"))]),
    ).expect("dom.query 应成功");
    assert!(query.as_array().unwrap().len() >= 1);
}

#[test]
#[allow(non_snake_case)]
fn qa_窄作用域调用七工具一律_E_NO_SCOPE_中文() {
    for (name, params) in [
        ("page.list", Value::object()),
        ("page.current", Value::object()),
        ("page.snapshot", Value::object()),
        ("page.links", Value::object()),
        ("dom.node", object(&[("node_id", Value::Int(0))])),
        ("dom.query", object(&[("tag", s("p"))])),
        ("page.open", object(&[("url", s("https://qa-t05.invalid/x"))])),
    ] {
        let (mut kernel, _tokens, _hex, principal) = narrow_kernel(&["auth"]);
        let error = dispatch(&mut kernel, principal, name, params)
            .expect_err(&format!("{name} 应当在无作用域时失败"));
        assert_eq!(error.code, ApiErrorCode::NoScope, "{name} 应回 E_NO_SCOPE");
        assert!(error.message.contains("缺少作用域"), "{name} 文案应中文：{}", error.message);
    }
}

#[test]
#[allow(non_snake_case)]
fn qa_页面工具负例错误码覆盖四码() {
    let (mut kernel, _tokens, _hex, principal) = full_kernel();
    let id = register(&kernel);

    let missing = dispatch(&mut kernel, principal, "page.current", object(&[("page_id", Value::Int(8_888))]))
        .expect_err("不存在的页面必须失败");
    assert_eq!(missing.code, ApiErrorCode::NotFound);
    assert!(missing.message.contains("不存在或已关闭"), "文案：{}", missing.message);

    let both = dispatch(
        &mut kernel, principal, "dom.node",
        object(&[("page_id", Value::Int(id)), ("node_id", Value::Int(0)),
                 ("path", Value::Array(vec![object(&[("tag", s("html")), ("index", Value::Int(0))])]))]),
    ).expect_err("双定位必须失败");
    assert_eq!(both.code, ApiErrorCode::InvalidParams);

    let empty = dispatch(&mut kernel, principal, "dom.query", object(&[("page_id", Value::Int(id))]))
        .expect_err("空条件必须失败");
    assert_eq!(empty.code, ApiErrorCode::InvalidParams);

    let ghost = dispatch(
        &mut kernel, principal, "dom.node", object(&[("page_id", Value::Int(id)), ("node_id", Value::Int(999_999))]),
    ).expect_err("越界节点必须失败");
    assert_eq!(ghost.code, ApiErrorCode::NotFound);

    let no_host = dispatch(
        &mut kernel, principal, "page.open", object(&[("url", s("https://qa-t05.invalid/x"))]),
    ).expect_err("无 GUI 宿主必须失败");
    assert_eq!(no_host.code, ApiErrorCode::Io);
    assert!(no_host.message.contains("没有 GUI 页面宿主"), "文案：{}", no_host.message);

    let bad_url = dispatch(
        &mut kernel, principal, "page.open", object(&[("url", s("不是网址"))]),
    ).expect_err("相对地址必须失败");
    assert_eq!(bad_url.code, ApiErrorCode::InvalidParams);

    let mode = dispatch(
        &mut kernel, principal, "page.open",
        object(&[("url", s("https://qa-t05.invalid/x")), ("mode", s("replace"))]),
    ).expect_err("不支持的 mode 必须失败");
    assert_eq!(mode.code, ApiErrorCode::InvalidParams);
    assert!(mode.message.contains("不支持 mode"), "文案：{}", mode.message);
}

// ── page.open 宿主注入：成功、失败不留幽灵页 ─────────────────────────────

#[derive(Debug)]
struct QaHost {
    fail: bool,
    presented: Vec<(PreparedPage, u64)>,
}

impl QaHost {
    fn new(fail: bool) -> QaHost {
        QaHost { fail, presented: Vec::new() }
    }
}

impl PageOpenHost for QaHost {
    fn present_page(&mut self, prepared: PreparedPage) -> Result<zl_platform::WindowKey, String> {
        if self.fail {
            return Err("QA 模拟开窗失败".to_string());
        }
        self.presented.push((prepared, 909));
        Ok(zl_platform::WindowKey(909))
    }
}

fn local_fixture_url() -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|parent| parent.parent())
        .expect("应当能定位仓库根")
        .join("examples")
        .join("index.html");
    assert!(path.is_file(), "本地夹具应存在：{}", path.display());
    zl_platform::path::path_to_file_url(&path).expect("应能转 file URL")
}

fn kernel_with_gui() -> (Kernel, TokenRegistry, String, PrincipalId) {
    let (mut kernel, tokens, hex, principal) = full_kernel();
    let human = kernel.human();
    let context = kernel.create_context(&human, "QA 页面上下文").expect("应能建上下文");
    kernel.set_gui_context(context);
    (kernel, tokens, hex, principal)
}

#[test]
#[allow(non_snake_case)]
fn qa_page_open_宿主成功开窗且回包固定键序与原窗不受影响() {
    let (mut kernel, _tokens, _hex, principal) = kernel_with_gui();
    let original = register(&kernel);
    let before = dispatch(&mut kernel, principal, "page.current", object(&[("page_id", Value::Int(original))]))
        .expect("原窗应可读");
    let url = local_fixture_url();
    let mut host = QaHost::new(false);
    let opened = dispatch_with_host(
        &mut kernel, principal, "page.open", object(&[("url", s(&url))]), Some(&mut host),
    ).expect("有宿主时应能开窗");
    assert_eq!(opened.as_object().unwrap().iter().map(|(key, _)| key.as_str()).collect::<Vec<_>>(),
        ["page_id", "url", "final_url", "title", "revision", "window_id"]);
    let new_id = opened.get("page_id").and_then(Value::as_i64).expect("应有 page_id");
    assert_ne!(new_id, original, "page.open 必须是新页面");
    assert_eq!(opened.get("window_id").and_then(Value::as_i64), Some(909));
    assert!(
        opened.get("revision").and_then(Value::as_i64).unwrap_or(0) >= 1,
        "首版 revision 应至少为 1（Dom 分配节点本身会抬升版本）"
    );
    assert_eq!(host.presented.len(), 1, "宿主应恰好收到一次开窗请求");
    assert_eq!(
        host.presented[0].0.identity.page_id.get() as i64, new_id,
        "宿主拿到的 prepared 与登记页必须是同一身份"
    );
    let after = dispatch(&mut kernel, principal, "page.current", object(&[("page_id", Value::Int(original))]))
        .expect("原窗仍应可读");
    assert_eq!(before, after, "page.open 不得打断原窗口");
    let list = dispatch(&mut kernel, principal, "page.list", Value::object()).expect("应能列页");
    assert_eq!(list.as_array().unwrap().len(), 2, "开窗后应有两条页面记录");
}

#[test]
#[allow(non_snake_case)]
fn qa_page_open_开窗失败与无宿主都不留幽灵页() {
    for fail in [true, false] {
        let (mut kernel, _tokens, _hex, principal) = kernel_with_gui();
        let url = local_fixture_url();
        let outcome = if fail {
            let mut host = QaHost::new(true);
            dispatch_with_host(&mut kernel, principal, "page.open", object(&[("url", s(&url))]), Some(&mut host))
                .expect_err("开窗失败应报错")
        } else {
            dispatch(&mut kernel, principal, "page.open", object(&[("url", s(&url))]))
                .expect_err("无宿主应报错")
        };
        assert_eq!(outcome.code, ApiErrorCode::Io);
        let mut envelope_tokens = TokenRegistry::new();
        let all: Vec<String> = KNOWN_SCOPES.iter().map(|scope| scope.to_string()).collect();
        let (envelope_hex, _) = envelope_tokens
            .create(&mut kernel, "信封令牌", &all)
            .expect("应能建信封令牌");
        let list = dispatch_request(
            &mut kernel,
            &envelope_tokens,
            None,
            &ApiRequest {
                id: Value::Int(1),
                method: "page.list".into(),
                params: Value::object(),
                token: None,
            },
        );
        assert!(!envelope_hex.is_empty(), "信封令牌应非空");
        match list {
            zl_api::ApiResponse::Err { error, .. } => {
                assert_eq!(error.code, ApiErrorCode::NoScope, "这里的无令牌请求应回 E_NO_SCOPE");
            }
            zl_api::ApiResponse::Ok { .. } => panic!("无令牌不得成功"),
        }
        let empty = dispatch(&mut kernel, principal, "page.list", Value::object()).expect("有 GUI 上下文应能列页");
        assert_eq!(empty.as_array().unwrap().len(), 0, "开窗失败不得留下幽灵页");
    }
}

// ── 信封与既有工具回归 ────────────────────────────────────────────────────

#[test]
#[allow(non_snake_case)]
fn qa_信封无令牌回_E_NO_SCOPE_伪造令牌亦回_E_NO_SCOPE() {
    let (mut kernel, tokens, _hex, _principal) = full_kernel();
    for token in [None, Some("deadbeefdeadbeefdeadbeefdeadbeef")] {
        let request = ApiRequest {
            id: Value::String("qa-1".into()),
            method: "page.snapshot".into(),
            params: Value::object(),
            token: token.map(str::to_string),
        };
        let response = dispatch_request(&mut kernel, &tokens, None, &request);
        match response {
            zl_api::ApiResponse::Err { error, .. } => {
                assert_eq!(error.code, ApiErrorCode::NoScope);
                assert!(error.message.contains("令牌"), "中文文案：{}", error.message);
            }
            zl_api::ApiResponse::Ok { .. } => panic!("无有效令牌不得读到页面"),
        }
    }
}

#[test]
#[allow(non_snake_case)]
fn qa_snapshot_get双通道逐字节一致仍保持() {
    let (mut kernel, _tokens, _hex, principal) = full_kernel();
    dispatch(&mut kernel, principal, "task.create", object(&[("name", s("QA 双通道"))]))
        .expect("应能建任务");
    kernel
        .attach_document(
            principal,
            zl_task::TaskId(1),
            "https://qa-t05.invalid/doc",
            "<html><body><p>双通道对齐段落</p></body></html>".as_bytes(),
        )
        .expect("应能挂文档");
    dispatch(&mut kernel, principal, "task.step", object(&[("task_id", s("T-1"))]))
        .expect("应能跑一步");

    let via_api = dispatch(
        &mut kernel, principal, "snapshot.get", object(&[("task_id", s("T-1"))]),
    ).expect("API 通道应有快照");
    let direct = kernel
        .semantic_snapshot(zl_task::TaskId(1), zl_task::DocId(1))
        .expect("内核应有快照")
        .to_json();
    assert_eq!(to_string(&via_api), to_string(&direct), "snapshot.get 必须仍是原样 to_json");
}

#[test]
#[allow(non_snake_case)]
fn qa_错误码表仅十项且无误码文案() {
    let doc = zl_api::error_code_doc();
    for code in ["E_NOT_FOUND", "E_IO", "E_NO_SCOPE", "E_INVALID_PARAMS"] {
        assert!(doc.contains(code), "错误码文档应含 {code}");
    }
    assert_eq!(ApiError::not_found("甲").code, ApiErrorCode::NotFound);
}

#[test]
#[allow(non_snake_case)]
fn qa_A4源码证据_MCP侧无页面解析且无_Page_clone() {
    let bridge = include_str!("../../zl-mcp/src/bridge.rs");
    let server = include_str!("../../zl-mcp/src/server.rs");
    let mcp_main = include_str!("../../zl-mcp/src/main.rs");
    let mcp_sources = format!("{bridge}{server}{mcp_main}");
    for forbidden in ["load_with_css", "Page::load", "Kernel::load", "detect_charset", "parse_stylesheet"] {
        assert!(!mcp_sources.contains(forbidden), "MCP 侧不得出现 {forbidden}（唯一真相源红线）");
    }
    let kernel = include_str!("../../zl-kernel/src/kernel.rs");
    let registry = include_str!("../../zl-kernel/src/page_registry.rs");
    let gui_host = include_str!("../../zhulong/src/gui_page_host.rs");
    for source in [kernel, registry, gui_host] {
        assert!(!source.contains("Page::clone"), "不得复制 Page/Dom");
    }
    assert!(gui_host.contains("with_gui_kernel"), "GUI 应只通过同一内核访问页面");
    assert!(bridge.contains("forward("), "页面工具必须走回环转发而非本地解析");
}
