//! T05 独立对抗向量（GUI 回环服务 + 双薄桥并发 + 错位路由，Q1/Q2/US-H3）。
//!
//! 两个薄桥各带同一握手令牌，对同一 GUI 服务并发发出「显式 page_id」读取；
//! 服务逐连接串行回包，任何串页都会被标题/revision 断言抓到。页面由内核
//! `prepare_page/commit_page` 从本地静态夹具准备，不开真实窗口、不落盘。

#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use zl_api::{
    GuiLocalService, Kernel, WindowKey, KNOWN_SCOPES, LOCAL_BIND,
};
use zl_json::{parse, to_string, Value};
use zl_mcp::{bridge::handle_line_bridge, BridgeContext};

fn fixture_url(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|parent| parent.parent())
        .expect("应能定位仓库根")
        .join("examples")
        .join(name);
    assert!(path.is_file(), "本地夹具应存在：{}", path.display());
    format!("file:///{}", path.to_string_lossy().replace('\\', "/"))
}

fn as_text(value: &Value, key: &str) -> String {
    value.get(key).and_then(Value::as_str).unwrap_or("").to_string()
}

fn as_int(value: &Value, key: &str) -> i64 {
    value.get(key).and_then(Value::as_i64).unwrap_or(-1)
}

fn bridge_answer(ctx: &mut BridgeContext, id: u64, method: &str, args: &str) -> String {
    let line = format!(
        r#"{{"jsonrpc":"2.0","id":{},"method":"tools/call","params":{{"name":"{}","arguments":{}}}}}"#,
        id, method, args
    );
    handle_line_bridge(ctx, &line).expect("薄桥必须回包")
}

fn answer_value(line: &str) -> Value {
    let parsed = parse(line).expect("回包必须是 JSON-RPC");
    let text = parsed
        .get("result")
        .and_then(|result| result.get("content"))
        .and_then(Value::as_array)
        .and_then(|entries| entries.first())
        .and_then(|entry| entry.get("text"))
        .and_then(Value::as_str)
        .expect("必须有 content[0].text");
    parse(text).expect("content[0].text 必须是 JSON")
}

fn offline_ctx(port: u16, token: String) -> BridgeContext {
    let mut kernel = Kernel::new();
    let mut tokens = zl_api::TokenRegistry::new();
    let scopes: Vec<String> = KNOWN_SCOPES.iter().map(|scope| scope.to_string()).collect();
    let (hex, _) = tokens.create(&mut kernel, "QA 桥", &scopes).expect("应能建令牌");
    BridgeContext {
        endpoint: Some((LOCAL_BIND.to_string(), port)),
        token_hex: Some(token),
        offline_kernel: Some(kernel),
        offline_tokens: tokens,
        offline_token_hex: hex,
    }
}

fn register_local_page(kernel: &Kernel, fixture: &str, window: u64) -> i64 {
    let viewport = kernel.config().nominal_viewport;
    let text = kernel.headless().text();
    let prepared = kernel
        .prepare_page(&fixture_url(fixture), viewport, text)
        .unwrap_or_else(|error| panic!("本地页面准备失败：{error}"));
    kernel
        .commit_page(prepared, WindowKey(window))
        .expect("登记应成功")
        .identity
        .page_id
        .get() as i64
}

#[test]
#[allow(non_snake_case)]
fn qa_双薄桥并发显式读不同_page_id_逐连接串行无串页() {
    let mut kernel = Kernel::new();
    let human = kernel.human();
    let context = kernel.create_context(&human, "QA 并发服务").expect("应能建上下文");
    kernel.set_gui_context(context);
    let a = register_local_page(&kernel, "index.html", 611);
    let b = register_local_page(&kernel, "m2-table.html", 612);

    // 实际输入落在乙窗：先导航乙到另一份页面，再造「显式读甲 + 并发读乙」。
    let viewport = kernel.config().nominal_viewport;
    let text = kernel.headless().text();
    let prepared = kernel
        .prepare_page(&fixture_url("index.html"), viewport, text)
        .expect("乙窗导航页应准备好");
    kernel
        .replace_page(
            zl_api::PageId(b as u64),
            prepared.page,
            prepared.final_url,
            "乙窗改后".into(),
        )
        .expect("乙窗导航应成功");

    let scopes: Vec<String> = KNOWN_SCOPES.iter().map(|scope| scope.to_string()).collect();
    let (mut service, handshake) = GuiLocalService::bind(&mut kernel, "QA 并发服务", &scopes)
        .expect("回环绑定应成功");
    let (done_tx, done_rx) = mpsc::channel();
    let pump = thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut served = 0;
        while Instant::now() < deadline && served < 3 {
            match service.poll_one(&mut kernel) {
                Ok(count) => served += count,
                Err(_) => break,
            }
            thread::sleep(Duration::from_millis(4));
        }
        let _ = done_tx.send(served);
    });

    let mut ctx_a = offline_ctx(handshake.port, handshake.token_hex.clone());
    let mut ctx_b = offline_ctx(handshake.port, handshake.token_hex.clone());
    let left = thread::spawn(move || bridge_answer(&mut ctx_a, 7701, "page.current", &format!(r#"{{"page_id":{a}}}"#)));
    let right = thread::spawn(move || bridge_answer(&mut ctx_b, 7702, "page.current", &format!(r#"{{"page_id":{b}}}"#)));
    let list_answer = bridge_answer(
        &mut offline_ctx(handshake.port, handshake.token_hex.clone()),
        7703, "page.list", "{}",
    );
    let left_value = answer_value(&left.join().expect("甲桥线程应完成"));
    let right_value = answer_value(&right.join().expect("乙桥线程应完成"));
    let list_value = answer_value(&list_answer);
    done_rx.recv_timeout(Duration::from_secs(5)).expect("服务应处理完三条请求");
    pump.join().expect("服务线程应正常结束");

    assert_eq!(as_int(&left_value, "page_id"), a, "显式读甲必须返回甲的 page_id");
    assert_eq!(as_int(&right_value, "page_id"), b, "显式读乙必须返回乙的 page_id");
    assert_eq!(as_text(&right_value, "title"), "乙窗改后", "显式读乙必须读到导航后版本");
    assert!(as_int(&right_value, "revision") > as_int(&left_value, "revision"), "乙窗版本应推进");
    assert_eq!(as_text(&left_value, "title"), "烛龙浏览器首页", "错位路由：显式读甲不得被乙窗导航串页");

    let rows = list_value.as_array().expect("page.list 应回数组");
    assert_eq!(rows.len(), 2, "两窗口应同时可见");
    let ids: Vec<i64> = rows.iter().map(|row| as_int(row, "page_id")).collect();
    assert_eq!(ids, [a, b], "页面号升序对应两个不同窗口");
}

#[test]
#[allow(non_snake_case)]
fn qa_薄桥_page_snapshot_与本地内核读数逐字节一致() {
    let mut kernel = Kernel::new();
    let human = kernel.human();
    let context = kernel.create_context(&human, "QA 快照服务").expect("应能建上下文");
    kernel.set_gui_context(context);
    let id = register_local_page(&kernel, "m2-table.html", 621);
    let expected = to_string(
        &kernel
            .page_snapshot_json(Some(zl_api::PageId(id as u64)), false)
            .expect("本地应能读"),
    );

    let scopes: Vec<String> = KNOWN_SCOPES.iter().map(|scope| scope.to_string()).collect();
    let (mut service, handshake) = GuiLocalService::bind(&mut kernel, "QA 快照服务", &scopes)
        .expect("回环绑定应成功");
    let (done_tx, done_rx) = mpsc::channel();
    let pump = thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(4);
        while Instant::now() < deadline {
            if service.poll_one(&mut kernel).unwrap_or(0) > 0 {
                let _ = done_tx.send(());
                return;
            }
            thread::sleep(Duration::from_millis(5));
        }
    });
    let answer = bridge_answer(
        &mut offline_ctx(handshake.port, handshake.token_hex.clone()),
        7800, "page.snapshot", &format!(r#"{{"page_id":{id}}}"#),
    );
    let parsed = parse(&answer).expect("应为 JSON-RPC");
    assert_eq!(parsed.get("result").and_then(|r| r.get("isError")).and_then(Value::as_bool), Some(false));
    assert_eq!(to_string(&answer_value(&answer)), expected, "薄桥读到的快照必须与本地内核同一份 Dom 一致");
    done_rx.recv_timeout(Duration::from_secs(4)).expect("服务应处理到请求");
    pump.join().expect("服务线程应正常结束");
}
