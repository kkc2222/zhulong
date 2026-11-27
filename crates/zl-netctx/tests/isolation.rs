#![forbid(unsafe_code)]

//! 网络上下文的**隔离**与**绑定**集成测试。
//!
//! 覆盖架构 §2.7 的三条隔离要求：
//!
//! - **N-A1**：两个网络上下文的存储互不可见；
//! - **N-A2**：同一个上下文被多个任务绑定时**共享**罐子，行为一致；
//! - **N-A5**：`clear()` 之后上下文换了一个身份，不再带旧 Cookie。
//!
//! 另外覆盖 C08 的请求编排（jar → cache → http → 回写）、重定向上限、
//! 跨域重定向剥 Cookie，以及 C09 的销毁墓碑与跨主体绑定策略。
//!
//! 所有 HTTP 交互都打在本机临时起的 `TcpListener` 上，**不访问外网**。

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::thread;

use zl_net::cookie::Cookie;
use zl_net::http::{NetError, Request};
use zl_netctx::{
    check_bind, ApprovalKind, BindError, ContextPolicy, DenyReason, NetEvent, NetworkContext,
    NetworkContextId, NetworkContextRegistry, NullObserver, TaskPolicy,
};
use zl_principal::{Principal, PrincipalId, PrincipalKind};

// ---------------------------------------------------------------------------
// 一个极简的本地 HTTP 服务器
// ---------------------------------------------------------------------------

/// 服务器记下的一条请求。
#[derive(Debug, Clone)]
struct RecordedRequest {
    /// 请求路径（含查询串）。
    path: String,
    /// 请求头。
    headers: Vec<(String, String)>,
}

impl RecordedRequest {
    /// 取某个请求头的值（大小写不敏感）。
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

/// 一个正在运行的本地服务器。
struct TestServer {
    /// 端口。
    port: u16,
    /// 收到的请求。
    requests: Arc<Mutex<Vec<RecordedRequest>>>,
}

impl TestServer {
    /// 起一个服务器；`handler` 收到「端口 + 路径 + 请求头」，返回**完整的响应报文**。
    fn start<F>(handler: F) -> TestServer
    where
        F: Fn(u16, &str, &[(String, String)]) -> String + Send + Sync + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0").expect("应当能监听本机端口");
        let port = listener.local_addr().expect("应当能读到本机地址").port();
        let requests: Arc<Mutex<Vec<RecordedRequest>>> = Arc::new(Mutex::new(Vec::new()));
        let recorder = Arc::clone(&requests);
        let handler = Arc::new(handler);
        thread::spawn(move || {
            for incoming in listener.incoming() {
                let Ok(mut stream) = incoming else { continue };
                let Some(request) = read_request(&stream) else { continue };
                let response = handler(port, &request.path, &request.headers);
                recorder.lock().expect("记录器锁不该中毒").push(request);
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
            }
        });
        TestServer { port, requests }
    }

    /// 服务器的地址（`http://127.0.0.1:端口`）。
    fn base_url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    /// 收到的全部请求。
    fn recorded(&self) -> Vec<RecordedRequest> {
        self.requests.lock().expect("记录器锁不该中毒").clone()
    }

    /// 收到的请求条数。
    fn request_count(&self) -> usize {
        self.requests.lock().expect("记录器锁不该中毒").len()
    }
}

/// 读一条请求（只解析请求行与头部）。
fn read_request(stream: &std::net::TcpStream) -> Option<RecordedRequest> {
    let mut reader = BufReader::new(stream.try_clone().expect("应当能复制连接"));
    let mut request_line = String::new();
    if reader.read_line(&mut request_line).ok()? == 0 {
        return None;
    }
    let path = request_line.split_whitespace().nth(1).unwrap_or("/").to_string();
    let mut headers = Vec::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).ok()? == 0 {
            break;
        }
        let line = line.trim_end_matches(['\r', '\n']);
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            headers.push((name.trim().to_string(), value.trim().to_string()));
        }
    }
    Some(RecordedRequest { path, headers })
}

/// 造一个 200 响应；带 `Cache-Control: no-store` 时**不进缓存**。
fn ok_response(body: &str) -> String {
    format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nCache-Control: no-store\r\n\r\n{}",
        body.len(),
        body
    )
}

/// 造一个 200 响应（允许进缓存）。
fn cacheable_response(body: &str) -> String {
    format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{}", body.len(), body)
}

/// 造一个 302 响应。
fn redirect_response(location: &str) -> String {
    format!("HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\n\r\n")
}

/// 造一个带 `Set-Cookie` 的 200 响应。
fn cookie_response(body: &str, cookie: &str) -> String {
    format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nSet-Cookie: {cookie}\r\nCache-Control: no-store\r\n\r\n{}",
        body.len(),
        body
    )
}

/// 从请求头里取 `Cookie` 的值。
fn cookie_of(headers: &[(String, String)]) -> String {
    headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("cookie"))
        .map(|(_, value)| value.clone())
        .unwrap_or_default()
}

/// 造一个测试用的 Cookie。
fn test_cookie(domain: &str, name: &str, value: &str) -> Cookie {
    Cookie {
        name: name.to_string(),
        value: value.to_string(),
        domain: domain.to_string(),
        path: "/".to_string(),
        expires_ms: None,
        max_age: None,
        secure: false,
        http_only: false,
        same_site: zl_net::cookie::SameSite::Lax,
        host_only: true,
    }
}

/// 造一个主体。
fn principal(id: u32, kind: PrincipalKind, name: &str) -> Principal {
    Principal::new(PrincipalId(id), kind, name)
}

/// 造一个上下文。
fn 上下文() -> NetworkContext {
    NetworkContext::new(NetworkContextId(1), "测试", PrincipalId(1), ContextPolicy::default())
}

// ---------------------------------------------------------------------------
// N-A1：隔离
// ---------------------------------------------------------------------------

#[test]
fn n_a1_两个上下文的存储互不可见() {
    let mut registry = NetworkContextRegistry::new();
    let human = principal(1, PrincipalKind::Human, "人");
    let first = registry.create(&human, "第一个", ContextPolicy::default()).expect("应当能创建");
    let second = registry.create(&human, "第二个", ContextPolicy::default()).expect("应当能创建");
    assert_ne!(first, second);

    {
        let context = registry.get(first).expect("应当能取到");
        let mut guard = context.lock().expect("锁不该中毒");
        guard.restore_cookie(test_cookie("example.com", "a", "1"));
    }

    let first_context = registry.get(first).expect("应当能取到");
    let second_context = registry.get(second).expect("应当能取到");
    let first_guard = first_context.lock().expect("锁不该中毒");
    let second_guard = second_context.lock().expect("锁不该中毒");
    assert_eq!(first_guard.snapshot_cookies().len(), 1, "自己的罐子里应当有一个 Cookie");
    assert!(second_guard.snapshot_cookies().is_empty(), "另一个上下文的罐子必须看不到（N-A1）");
}

#[test]
fn n_a1_一个上下文被清空不影响另一个() {
    let mut registry = NetworkContextRegistry::new();
    let human = principal(1, PrincipalKind::Human, "人");
    let first = registry.create(&human, "第一个", ContextPolicy::default()).expect("应当能创建");
    let second = registry.create(&human, "第二个", ContextPolicy::default()).expect("应当能创建");
    for id in [first, second] {
        let context = registry.get(id).expect("应当能取到");
        let mut guard = context.lock().expect("锁不该中毒");
        guard.restore_cookie(test_cookie("example.com", "a", "1"));
    }
    {
        let context = registry.get(first).expect("应当能取到");
        let mut guard = context.lock().expect("锁不该中毒");
        guard.clear();
    }
    let second_context = registry.get(second).expect("应当能取到");
    let second_guard = second_context.lock().expect("锁不该中毒");
    assert_eq!(second_guard.snapshot_cookies().len(), 1, "清空一个上下文不影响另一个");
}

// ---------------------------------------------------------------------------
// N-A2：共享
// ---------------------------------------------------------------------------

#[test]
fn n_a2_同一上下文被多个任务绑定时共享罐子() {
    let mut registry = NetworkContextRegistry::new();
    let human = principal(1, PrincipalKind::Human, "人");
    let id = registry.create(&human, "共享", ContextPolicy::default()).expect("应当能创建");
    let shared = registry.get(id).expect("应当能取到");

    // 三个「任务」拿到的是**同一个**上下文。
    let task_a = Arc::clone(&shared);
    let task_b = Arc::clone(&shared);
    let task_c = Arc::clone(&shared);

    // 任务 A 存了一个 Cookie。
    {
        let mut guard = task_a.lock().expect("锁不该中毒");
        guard.restore_cookie(test_cookie("example.com", "sid", "42"));
    }

    // 任务 B、C 都能看到它：同一个上下文 = 同一个身份。
    for task in [&task_b, &task_c] {
        let guard = task.lock().expect("锁不该中毒");
        assert_eq!(guard.snapshot_cookies().len(), 1, "共享上下文里必须看得到（N-A2）");
        assert_eq!(guard.snapshot_cookies()[0].name, "sid");
    }
}

#[test]
fn n_a2_多个任务并发发请求行为一致() {
    let server = TestServer::start(|_port, path, headers| {
        if path == "/set" {
            cookie_response(&format!("cookie={}", cookie_of(headers)), "sid=42; Path=/")
        } else {
            ok_response(&format!("cookie={}", cookie_of(headers)))
        }
    });

    let mut registry = NetworkContextRegistry::new();
    let human = principal(1, PrincipalKind::Human, "人");
    let id = registry.create(&human, "共享", ContextPolicy::default()).expect("应当能创建");
    let shared = registry.get(id).expect("应当能取到");

    // 任务 A 先去把 Cookie 种下。
    {
        let mut guard = shared.lock().expect("锁不该中毒");
        let request = Request::get(&format!("{}/set", server.base_url())).expect("URL 应当能解析");
        guard.request(&request, &mut NullObserver).expect("第一次请求应当成功");
    }

    // 任务 B、C 并发地读同一个上下文：都应当带上 Cookie。
    let mut handles = Vec::new();
    for _ in 0..2 {
        let shared = Arc::clone(&shared);
        let url = format!("{}/read", server.base_url());
        handles.push(thread::spawn(move || {
            let mut guard = shared.lock().expect("锁不该中毒");
            let request = Request::get(&url).expect("URL 应当能解析");
            let response = guard.request(&request, &mut NullObserver).expect("请求应当成功");
            String::from_utf8_lossy(&response.body).to_string()
        }));
    }
    for handle in handles {
        let body = handle.join().expect("线程不该panic");
        assert!(body.contains("cookie=sid=42"), "共享上下文里的 Cookie 应当可见：{body}");
    }
}

// ---------------------------------------------------------------------------
// N-A5：清空
// ---------------------------------------------------------------------------

#[test]
fn n_a5_两次请求第二次带_cookie_清空后不带() {
    let server = TestServer::start(|_port, path, _headers| {
        if path == "/set" {
            cookie_response("ok", "sid=42; Path=/")
        } else {
            ok_response("ok")
        }
    });
    let base = server.base_url();
    let mut context = 上下文();

    // 第一次：种下 Cookie。
    let set_request = Request::get(&format!("{base}/set")).expect("URL 应当能解析");
    context.request(&set_request, &mut NullObserver).expect("第一次请求应当成功");

    // 第二次：带上 Cookie。
    let read_request = Request::get(&format!("{base}/read")).expect("URL 应当能解析");
    context.request(&read_request, &mut NullObserver).expect("第二次请求应当成功");
    let recorded = server.recorded();
    assert_eq!(recorded.len(), 2, "两次请求都应当真的发出去");
    assert!(recorded[1].header("Cookie").is_some(), "第二次请求必须带上 Cookie，实际头是：{:?}", recorded[1].headers);
    assert_eq!(recorded[1].header("Cookie"), Some("sid=42"));

    // 清空之后：不再带 Cookie。
    context.clear();
    let after_clear = Request::get(&format!("{base}/read")).expect("URL 应当能解析");
    context.request(&after_clear, &mut NullObserver).expect("清空后的请求应当成功");
    let recorded = server.recorded();
    assert_eq!(recorded.len(), 3);
    assert!(recorded[2].header("Cookie").is_none(), "清空之后不能再带 Cookie，实际头是：{:?}", recorded[2].headers);
}

#[test]
fn 清空之后上下文本身还能用() {
    let mut context = 上下文();
    context.restore_cookie(test_cookie("example.com", "a", "1"));
    context.clear();
    assert!(!context.is_destroyed(), "清空不等于销毁");
    assert_eq!(context.epoch, 0, "清空不推进代数");
    assert!(context.snapshot_cookies().is_empty());
}

// ---------------------------------------------------------------------------
// C08：编排顺序、重定向、缓存
// ---------------------------------------------------------------------------

#[test]
fn 命中缓存时也会走观察者并记一次缓存命中() {
    let server = TestServer::start(|_port, _path, _headers| cacheable_response("hello"));
    let base = server.base_url();
    let mut context = 上下文();

    let request = Request::get(&format!("{base}/page")).expect("URL 应当能解析");
    let first = context.request(&request, &mut NullObserver).expect("第一次应当成功");
    assert_eq!(first.body, b"hello");
    let second = context.request(&request, &mut NullObserver).expect("第二次应当成功");
    assert_eq!(second.body, b"hello");
    assert_eq!(server.request_count(), 1, "第二次应当命中缓存，不再发请求");
    assert_eq!(context.traffic().cache_hits, 1, "缓存命中要被计数");
    // 缓存命中也要留下事件。
    let events = context.log();
    assert!(
        events.iter().any(|event| matches!(event, NetEvent::Completed { from_cache: true, .. })),
        "缓存命中也要写事件日志：{events:?}"
    );
}

#[test]
fn 重定向会被跟随且不超过上限() {
    let server = TestServer::start(|_port, path, _headers| {
        if path == "/start" {
            redirect_response("/end")
        } else {
            ok_response("到了终点")
        }
    });
    let base = server.base_url();
    let mut context = 上下文();
    let request = Request::get(&format!("{base}/start")).expect("URL 应当能解析");
    let response = context.request(&request, &mut NullObserver).expect("应当跟到终点");
    assert_eq!(response.body, "到了终点".as_bytes());
    assert_eq!(server.request_count(), 2, "应当发两次：起点 + 终点");
    assert!(
        context.log().iter().any(|event| matches!(event, NetEvent::Redirected { .. })),
        "重定向要写事件日志"
    );
}

#[test]
fn 重定向超过上限会报协议错误() {
    // 永远跳回自己。
    let server = TestServer::start(|_port, _path, _headers| redirect_response("/loop"));
    let base = server.base_url();
    let mut context = 上下文();
    let request = Request::get(&format!("{base}/loop")).expect("URL 应当能解析");
    let error = context.request(&request, &mut NullObserver).unwrap_err();
    assert!(matches!(error, NetError::Protocol { .. }), "超限要报协议错误，实际是：{error}");
    assert!(error.to_string().contains("重定向"), "{error}");
    // 上限是 5 跳：加上第一次，一共发 6 次。
    assert_eq!(server.request_count(), 6, "应当在 5 跳之后停下");
}

#[test]
fn 跨域重定向会剥掉_cookie() {
    let server = TestServer::start(|port, path, headers| {
        if path == "/set" {
            cookie_response("ok", "sid=42; Path=/")
        } else if path == "/cross" {
            // 跳到另一个「域名」：127.0.0.1 → localhost。
            redirect_response(&format!("http://localhost:{port}/end"))
        } else {
            ok_response(&format!("cookie={}", cookie_of(headers)))
        }
    });
    let base = server.base_url();
    let mut context = 上下文();

    // 先在 127.0.0.1 上把 Cookie 种下。
    let set_request = Request::get(&format!("{base}/set")).expect("URL 应当能解析");
    context.request(&set_request, &mut NullObserver).expect("第一次请求应当成功");

    // 再走一条跨域的重定向。
    let cross_request = Request::get(&format!("{base}/cross")).expect("URL 应当能解析");
    context.request(&cross_request, &mut NullObserver).expect("跨域重定向应当成功");

    let recorded = server.recorded();
    let last = recorded.last().expect("至少收到一条请求");
    assert!(last.header("Cookie").is_none(), "跨域重定向不能带 Cookie，实际头是：{:?}", last.headers);
}

#[test]
fn 同域请求会带上_cookie() {
    let server = TestServer::start(|_port, _path, headers| {
        ok_response(&format!("cookie={}", cookie_of(headers)))
    });
    let base = server.base_url();
    let mut context = 上下文();
    context.restore_cookie(test_cookie("127.0.0.1", "sid", "42"));
    let request = Request::get(&format!("{base}/x")).expect("URL 应当能解析");
    let response = context.request(&request, &mut NullObserver).expect("请求应当成功");
    assert!(
        String::from_utf8_lossy(&response.body).contains("cookie=sid=42"),
        "同域请求要带上 Cookie"
    );
}

#[test]
fn 客户端身份会被写进请求头() {
    let server = TestServer::start(|_port, _path, _headers| ok_response("ok"));
    let base = server.base_url();
    let mut context = 上下文();
    context.set_identity(zl_netctx::ClientIdentity {
        user_agent: "Zhulong-Test/9.9".to_string(),
        accept_language: "zh-CN".to_string(),
    });
    let request = Request::get(&format!("{base}/x")).expect("URL 应当能解析");
    context.request(&request, &mut NullObserver).expect("请求应当成功");
    let recorded = server.recorded();
    assert_eq!(recorded[0].header("User-Agent"), Some("Zhulong-Test/9.9"));
    assert_eq!(recorded[0].header("Accept-Language"), Some("zh-CN"));
}

// ---------------------------------------------------------------------------
// C09：销毁、墓碑、绑定策略
// ---------------------------------------------------------------------------

#[test]
fn 销毁后_get_返回_none_并且_id_不会重用() {
    let mut registry = NetworkContextRegistry::new();
    let human = principal(1, PrincipalKind::Human, "人");
    let first = registry.create(&human, "第一个", ContextPolicy::default()).expect("应当能创建");
    assert!(registry.get(first).is_some());
    registry.destroy(first).expect("应当能销毁");
    assert!(registry.get(first).is_none(), "销毁后 get 必须返回 None");
    assert_eq!(registry.tombstones(), vec![first]);

    // 销毁过的 id 不会再被分配。
    let second = registry.create(&human, "第二个", ContextPolicy::default()).expect("应当能创建");
    assert_ne!(second, first, "销毁过的 id 不能重用");
    assert_eq!(registry.ids(), vec![second]);
}

#[test]
fn 销毁会清掉存储() {
    let mut registry = NetworkContextRegistry::new();
    let human = principal(1, PrincipalKind::Human, "人");
    let id = registry.create(&human, "默认", ContextPolicy::default()).expect("应当能创建");
    let context = registry.get(id).expect("应当能取到");
    let held = Arc::clone(&context);
    {
        let mut guard = held.lock().expect("锁不该中毒");
        guard.restore_cookie(test_cookie("example.com", "a", "1"));
    }
    registry.destroy(id).expect("应当能销毁");
    // 销毁会把罐子清掉——即使别的地方还握着 Arc。
    let guard = held.lock().expect("锁不该中毒");
    assert!(guard.snapshot_cookies().is_empty(), "销毁要清空存储");
    assert!(guard.is_destroyed());
}

#[test]
fn 销毁后迟到的请求会失败() {
    let mut registry = NetworkContextRegistry::new();
    let human = principal(1, PrincipalKind::Human, "人");
    let id = registry.create(&human, "默认", ContextPolicy::default()).expect("应当能创建");
    let context = registry.get(id).expect("应当能取到");
    {
        let mut guard = context.lock().expect("锁不该中毒");
        guard.destroy();
    }
    let mut guard = context.lock().expect("锁不该中毒");
    let request = Request::get("http://example.com/").expect("URL 应当能解析");
    let error = guard.request(&request, &mut NullObserver).unwrap_err();
    assert!(error.is_gone(), "销毁后的请求要报「上下文已失效」：{error}");
}

#[test]
fn 同主体绑定被允许() {
    let mut registry = NetworkContextRegistry::new();
    let human = principal(1, PrincipalKind::Human, "人");
    let id = registry.create(&human, "默认", ContextPolicy::default()).expect("应当能创建");
    assert!(check_bind(&registry, &human, id, &TaskPolicy::default()).is_ok());
}

#[test]
fn ai_绑定人的上下文需要审批() {
    let mut registry = NetworkContextRegistry::new();
    let human = principal(1, PrincipalKind::Human, "人");
    let ai = principal(2, PrincipalKind::Ai, "助手");
    registry.register_principal(&human);
    let id = registry.create(&human, "默认", ContextPolicy::default()).expect("应当能创建");
    let error = check_bind(&registry, &ai, id, &TaskPolicy::default()).unwrap_err();
    assert_eq!(error, BindError::NeedsApproval(ApprovalKind::UseHumanContext));
    // 用户批准过就放行。
    let approved = TaskPolicy { allow_human_context: true, ..TaskPolicy::default() };
    assert!(check_bind(&registry, &ai, id, &approved).is_ok());
}

#[test]
fn 程序默认被拒绝() {
    let mut registry = NetworkContextRegistry::new();
    let human = principal(1, PrincipalKind::Human, "人");
    let program = principal(3, PrincipalKind::Program, "程序");
    registry.register_principal(&human);
    let id = registry.create(&human, "默认", ContextPolicy::default()).expect("应当能创建");
    let error = check_bind(&registry, &program, id, &TaskPolicy::default()).unwrap_err();
    assert_eq!(error, BindError::Deny(DenyReason::ProgramDefault));
}

#[test]
fn 跨主体绑定被拒() {
    let mut registry = NetworkContextRegistry::new();
    let ai_owner = principal(2, PrincipalKind::Ai, "助手");
    let other_ai = principal(4, PrincipalKind::Ai, "另一个助手");
    registry.register_principal(&ai_owner);
    // 上下文不允许被别人绑定。
    let policy = ContextPolicy { bindable_by_others: false, ..ContextPolicy::default() };
    let id = registry.create(&ai_owner, "助手的", policy).expect("应当能创建");
    let error = check_bind(&registry, &other_ai, id, &TaskPolicy::default()).unwrap_err();
    assert_eq!(error, BindError::Deny(DenyReason::CrossPrincipal));
}

#[test]
fn 允许被别人绑定时跨主体可以通过() {
    let mut registry = NetworkContextRegistry::new();
    let ai_owner = principal(2, PrincipalKind::Ai, "助手");
    let other_ai = principal(4, PrincipalKind::Ai, "另一个助手");
    registry.register_principal(&ai_owner);
    let policy = ContextPolicy { bindable_by_others: true, ..ContextPolicy::default() };
    let id = registry.create(&ai_owner, "助手的", policy).expect("应当能创建");
    assert!(check_bind(&registry, &other_ai, id, &TaskPolicy::default()).is_ok());
}

#[test]
fn 克隆会复制_cookie_与缓存快照() {
    let mut registry = NetworkContextRegistry::new();
    let human = principal(1, PrincipalKind::Human, "人");
    let id = registry.create(&human, "默认", ContextPolicy::default()).expect("应当能创建");
    {
        let context = registry.get(id).expect("应当能取到");
        let mut guard = context.lock().expect("锁不该中毒");
        guard.restore_cookie(test_cookie("example.com", "a", "1"));
    }
    let cloned = registry.clone_context(id, "副本").expect("应当能克隆");
    assert_ne!(cloned, id);
    let context = registry.get(cloned).expect("应当能取到");
    let guard = context.lock().expect("锁不该中毒");
    assert_eq!(guard.snapshot_cookies().len(), 1);
    assert_eq!(guard.snapshot_cookies()[0].name, "a");
}

// ---------------------------------------------------------------------------
// 事件日志
// ---------------------------------------------------------------------------

#[test]
fn 事件日志能导出() {
    let mut context = 上下文();
    let server = TestServer::start(|_port, _path, _headers| ok_response("ok"));
    let request = Request::get(&format!("{}/x", server.base_url())).expect("URL 应当能解析");
    context.request(&request, &mut NullObserver).expect("请求应当成功");
    let text = context.export_log();
    assert!(text.contains("\"kind\":\"requested\""), "{text}");
    assert!(text.contains("\"kind\":\"completed\""), "{text}");
}

#[test]
fn 导出的日志是合法的键值结构() {
    let mut context = 上下文();
    context.clear();
    let text = context.export_log();
    assert!(text.starts_with("{\"events\":["), "{text}");
    assert!(text.ends_with("]}"), "{text}");
    // 事件数与日志条数一致。
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for event in context.log() {
        *counts.entry(event.kind()).or_insert(0) += 1;
    }
    assert_eq!(counts.get("cleared").copied(), Some(1));
}
