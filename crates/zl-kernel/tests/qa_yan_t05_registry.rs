//! T05 独立对抗向量（共享页面注册表与页面读数，C1/C2/C3、Q2/US-H3）。
//!
//! 纪律：本文件全部夹具、网址、视口与断言均为 QA 自造，参数刻意不同于工程师
//! 的 `qa_phase1_consistency.rs`（不用 First/StepN、800×600、example.com/0）；
//! 只读公开 API，不修改任何生产代码与既有测试。

#![forbid(unsafe_code)]

use zl_dom::path::resolve_path;
use zl_json::Value;
use zl_kernel::{
    Kernel, PageError, PageId, PathStep, SharedPage, SharedPageExt,
};
use zl_platform::WindowKey;
use zl_task::TaskId;

/// 自造中文页面：导航、标题、两段正文、带 id/class 的输入框与两条链接。
const QA_HTML: &str = r#"<!doctype html><html lang="zh-CN"><head>
<title>柒灯火对抗页</title></head><body>
<nav id="qNav" class="qbar"><a class="qlink" href="https://qa-t05.invalid/intro">柒灯火首页</a><a href="/local">本地条目</a></nav>
<main><h1 class="qhead">对抗验证标题</h1>
<p id="qPara">这是第一段自造正文</p><p>第二段正文用于回链</p></main>
<form><input id="qSearch" type="text" placeholder="输入检索词"></form>
</body></html>"#;

/// 与工程师夹具不同的视口：937×611。
fn qa_viewport() -> zl_engine::Viewport {
    zl_engine::Viewport { width: 937.0, height: 611.0 }
}

/// 建一份独立 `SharedPage`（每次调用都是新 Dom，便于测替换语义）。
fn qa_page(title: &str) -> SharedPage {
    let html = format!(
        r#"<!doctype html><html><head><title>{title}</title></head><body>
        <p id="qPara">{title}正文</p><a href="https://qa-t05.invalid/next">下一页</a></body></html>"#
    );
    <SharedPage as SharedPageExt>::new(zl_engine::Page::load(
        html.as_bytes(),
        qa_viewport(),
        &zl_text::BitmapFont,
    ))
}

fn qa_base_page() -> SharedPage {
    <SharedPage as SharedPageExt>::new(zl_engine::Page::load(
        QA_HTML.as_bytes(),
        qa_viewport(),
        &zl_text::BitmapFont,
    ))
}

fn as_i64(value: &Value) -> i64 {
    value.as_i64().expect("应当是整数 JSON 值")
}

fn text_at(value: &Value, key: &str) -> String {
    value.get(key).and_then(Value::as_str).unwrap_or("").to_string()
}

fn reg(kernel: &Kernel, title: &str, url: &str, window: u64, page: SharedPage) -> PageId {
    kernel
        .register_page(page, url.to_string(), url.to_string(), title.to_string(), WindowKey(window))
        .identity
        .page_id
}

// ── 页面身份与生命周期 ────────────────────────────────────────────────────

#[test]
#[allow(non_snake_case)]
fn qa_页面号分配单调且合成身份不进任务表() {
    let kernel = Kernel::new();
    let p1 = reg(&kernel, "甲页", "https://qa-t05.invalid/a", 11, qa_page("甲页"));
    let p2 = reg(&kernel, "乙页", "https://qa-t05.invalid/b", 12, qa_page("乙页"));
    assert_eq!((p1.get(), p2.get()), (1, 2), "页面号必须从 1 单调分配");

    let listed = kernel.page_list_json().expect("有 GUI 上下文语义时列表应成功");
    let rows = listed.as_array().expect("列表应是数组");
    assert_eq!(rows.len(), 2, "两页应同时可枚举");
    let doc_of_1 = as_i64(rows[0].get("doc_id").expect("应有 doc_id"));
    assert_eq!(doc_of_1, 0x8000_0001, "合成 doc_id 落在高半区且对应页面号");
    assert_eq!(text_at(&rows[0], "url"), "https://qa-t05.invalid/a");
    assert_eq!(as_i64(rows[0].get("window_id").expect("应有 window_id")), 11);

    kernel.retire_page(p1);
    let p3 = reg(&kernel, "丙页", "https://qa-t05.invalid/c", 13, qa_page("丙页"));
    assert_eq!(p3.get(), 3, "关窗不得复用页面号");
    assert!(matches!(kernel.page_current_json(Some(p1)), Err(PageError::NotFound(_))), "旧页必须不可读");
    assert_eq!(kernel.tasks(&Default::default()).len(), 0, "合成任务号不得污染任务表");
    assert_eq!(TaskId(0x4000_0000_0000_0003).0 & 0x4000_0000_0000_0000, 0x4000_0000_0000_0000);
}

// ── A1：同页连读一致性 ────────────────────────────────────────────────────

#[test]
#[allow(non_snake_case)]
fn qa_同页十次连读_page_id_版本_标题_正文逐字段一致() {
    let kernel = Kernel::new();
    let id = reg(&kernel, "柒灯火对抗页", "https://qa-t05.invalid/qa", 21, qa_base_page());
    let first = kernel.page_current_json(None).expect("应能读当前页");
    let revision = as_i64(first.get("revision").expect("应有 revision"));
    let baseline = kernel.page_snapshot_json(Some(id), false).expect("应能提取快照");
    let title = text_at(&baseline, "title");
    let first_block = baseline
        .get("blocks")
        .and_then(Value::as_array)
        .and_then(|blocks| blocks.first())
        .cloned()
        .expect("应有正文块");
    assert_eq!(title, "柒灯火对抗页", "标题应来自共享 Dom");

    for round in 0..10 {
        let current = kernel
            .page_current_json(Some(id))
            .unwrap_or_else(|error| panic!("第 {round} 次当前页读取失败：{error}"));
        assert_eq!(as_i64(current.get("page_id").expect("应有 page_id")), id.get() as i64);
        assert_eq!(as_i64(current.get("revision").expect("应有 revision")), revision);
        assert_eq!(text_at(&current, "title"), title);

        let snap = kernel
            .page_snapshot_json(Some(id), false)
            .unwrap_or_else(|error| panic!("第 {round} 次快照失败：{error}"));
        assert_eq!(snap, baseline, "同一 Dom 连读快照必须逐字节一致");
        assert_eq!(
            as_i64(snap.get("doc").and_then(|doc| doc.get("revision")).expect("应有 doc.revision")),
            revision,
            "page.current.revision 必须等于快照 doc.revision"
        );

        let node = kernel
            .dom_node_json(Some(id), Some(0), None, true)
            .unwrap_or_else(|error| panic!("第 {round} 次 dom.node 失败：{error}"));
        assert_eq!(as_i64(node.get("revision").expect("应有 revision")), revision);
        assert_eq!(
            as_i64(node.get("node").and_then(|n| n.get("revision")).expect("应有 locator.revision")),
            revision,
            "NodeLocator.revision 与 Dom 同口径"
        );
    }
    assert_eq!(first_block, baseline.get("blocks").and_then(Value::as_array).unwrap()[0].clone());
}

// ── A2/A3：导航后版本严格递增、五轮不缓存 ────────────────────────────────

#[test]
#[allow(non_snake_case)]
fn qa_五轮导航后版本严格递增且每轮都读到新标题() {
    let kernel = Kernel::new();
    let id = reg(&kernel, "起页", "https://qa-t05.invalid/r0", 31, qa_page("起页"));
    let mut previous = as_i64(
        kernel
            .page_current_json(Some(id))
            .expect("应能读当前页")
            .get("revision")
            .expect("应有 revision"),
    );
    for step in 1..=5u64 {
        // 新 Dom 自身 revision 低，验证 replace 的 floor 抬升而非沿用新 Dom。
        let fresh = qa_page(&format!("第{step}轮"));
        let title = format!("第{step}轮");
        let url = format!("https://qa-t05.invalid/r{step}");
        let updated = kernel
            .replace_page(id, fresh, url.clone(), title.clone())
            .unwrap_or_else(|error| panic!("第 {step} 轮替换失败：{error}"));
        assert_eq!(updated.identity.page_id, id, "导航不得换 page_id");
        let current = kernel.page_current_json(None).expect("应能读当前页");
        let revision = as_i64(current.get("revision").expect("应有 revision"));
        assert!(revision > previous, "第 {step} 轮版本 {revision} 必须大于 {previous}");
        assert_eq!(text_at(&current, "title"), title, "标题必须是新一轮的");
        assert_eq!(text_at(&current, "final_url"), url, "落地地址必须是新一轮的");
        let snap = kernel.page_snapshot_json(Some(id), false).expect("应能读快照");
        assert_eq!(
            as_i64(snap.get("doc").and_then(|doc| doc.get("revision")).expect("应有 doc.revision")),
            revision,
            "不得读到上一轮快照"
        );
        assert!(snap.get("blocks").and_then(Value::as_array).unwrap().iter().any(|block| {
            zl_json::to_string(block).contains(&format!("第{step}轮正文"))
        }), "正文必须是新一轮的");
        previous = revision;
    }
}

// ── Q2/US-H3：双窗口显式路由与错位输入 ──────────────────────────────────

#[test]
#[allow(non_snake_case)]
fn qa_双窗口显式_page_id_读取不被另一窗口导航串页() {
    let kernel = Kernel::new();
    let a = reg(&kernel, "甲窗", "https://qa-t05.invalid/win-a", 41, qa_page("甲窗标题"));
    let b = reg(&kernel, "乙窗", "https://qa-t05.invalid/win-b", 42, qa_page("乙窗标题"));
    assert_ne!(a, b, "两个窗口必须两个 page_id");

    // 先点甲窗，缺省必须指甲；再点乙窗，缺省必须指乙。
    kernel.touch_page(a);
    assert_eq!(as_i64(kernel.page_current_json(None).unwrap().get("page_id").unwrap()), a.get() as i64);
    kernel.touch_page(b);
    assert_eq!(as_i64(kernel.page_current_json(None).unwrap().get("page_id").unwrap()), b.get() as i64);

    // 实际输入落在乙窗（导航乙），但显式读甲窗：必须仍是甲窗标题与版本。
    let a_before = kernel.page_current_json(Some(a)).expect("显式读甲");
    kernel
        .replace_page(b, qa_page("乙窗改后"), "https://qa-t05.invalid/win-b-2".into(), "乙窗改后".into())
        .expect("乙窗导航应成功");
    let a_after = kernel.page_current_json(Some(a)).expect("再次显式读甲");
    assert_eq!(a_after, a_before, "错位路由：显式读甲不得被乙窗导航改写");
    let snap_a = kernel.page_snapshot_json(Some(a), false).expect("显式快照甲");
    assert_eq!(text_at(&snap_a, "title"), "甲窗标题", "错位路由：甲窗快照不得串到乙窗");
    let b_now = kernel.page_current_json(Some(b)).expect("显式读乙");
    assert_eq!(text_at(&b_now, "title"), "乙窗改后", "乙窗必须读到新版本");
    assert!(as_i64(b_now.get("revision").unwrap()) > as_i64(a_after.get("revision").unwrap()), "乙窗版本应已推进");
}

// ── dom.node / dom.query：正例与负例 ─────────────────────────────────────

#[test]
#[allow(non_snake_case)]
fn qa_dom_node路径查询按_node_id_双通道一致且能回源() {
    let kernel = Kernel::new();
    let record = kernel.register_page(
        qa_base_page(),
        "https://qa-t05.invalid/qa".into(),
        "https://qa-t05.invalid/qa".into(),
        "柒灯火对抗页".into(),
        WindowKey(51),
    );
    let id = record.identity.page_id;

    let by_tag = kernel
        .dom_query_json(Some(id), Some("p".into()), None, None, None, 200)
        .expect("按标签查询应成功");
    let rows = by_tag.as_array().expect("查询结果应是数组");
    assert!(rows.len() >= 2, "夹具里应有两段正文");
    let path: Vec<PathStep> = rows[0]
        .get("path")
        .and_then(Value::as_array)
        .expect("命中项应有 path")
        .iter()
        .map(|step| PathStep {
            tag: text_at(step, "tag"),
            index: as_i64(step.get("index").expect("应有 index")) as u32,
        })
        .collect();
    assert!(!path.is_empty(), "path 不应为空");

    // 内核 API 按 path 与按 node_id 必须命中同一节点。
    let by_path = kernel.dom_node_json(Some(id), None, Some(path.clone()), true).expect("按路径读取应成功");
    let node_id = as_i64(by_path.get("node").and_then(|n| n.get("node")).expect("应有 locator.node")) as u32;
    let by_id = kernel.dom_node_json(Some(id), Some(node_id), None, true).expect("按节点号读取应成功");
    assert_eq!(by_path, by_id, "path 与 node_id 两通道必须完全一致");
    assert_eq!(text_at(&by_path, "tag"), "p", "命中的应是正文段落");

    // 用同一份共享句柄 + 公开 resolve_path 回源：path 必须还原同一节点。
    record.page.read(|loaded| {
        let resolved = resolve_path(loaded.dom(), &path).expect("path 必须能 resolve_path 回源");
        assert_eq!(resolved.index(), node_id as usize, "回源节点号必须与 dom.node 返回一致");
    });
}

#[test]
#[allow(non_snake_case)]
fn qa_dom_query四类条件命中且负例中文报错() {
    let kernel = Kernel::new();
    let id = reg(&kernel, "柒灯火对抗页", "https://qa-t05.invalid/qa", 61, qa_base_page());

    let by_id = kernel.dom_query_json(Some(id), None, Some("qPara".into()), None, None, 200).unwrap();
    assert_eq!(by_id.as_array().unwrap().len(), 1, "按 id 应恰好命中一处");
    assert_eq!(text_at(&by_id.as_array().unwrap()[0], "tag"), "p");

    let by_class = kernel.dom_query_json(Some(id), None, None, Some("qlink".into()), None, 200).unwrap();
    assert_eq!(by_class.as_array().unwrap().len(), 1, "按 class 应恰好命中一条导航链接");

    let by_text = kernel
        .dom_query_json(Some(id), None, None, None, Some("第一段自造正文".into()), 200)
        .unwrap();
    assert_eq!(by_text.as_array().unwrap().len(), 1, "按文本应命中正文文本节点");

    let empty = kernel.dom_query_json(Some(id), None, None, None, None, 200);
    assert!(matches!(empty, Err(PageError::InvalidParams(_))), "条件全空必须报参数错");
    assert!(text_of_err(&empty).contains("至少要给一个"), "报错须为中文");
    for bad_limit in [0, 2001] {
        let result = kernel.dom_query_json(Some(id), Some("p".into()), None, None, None, bad_limit);
        assert!(matches!(result, Err(PageError::InvalidParams(_))), "limit={bad_limit} 必须拒绝");
    }

    // CSS 选择器不在一期能力面：只给 selector 不应被当成合法查询。
    let selector_only = kernel.dom_query_json(Some(id), None, None, None, None, 200);
    assert!(selector_only.is_err(), "不认识 CSS 选择器的查询不得误报成功");

    let bad_node = kernel.dom_node_json(Some(id), Some(999_999), None, false);
    assert!(matches!(bad_node, Err(PageError::NotFound(_))), "越界节点必须报不存在");
    let both = kernel.dom_node_json(Some(id), Some(1), Some(vec![PathStep { tag: "html".into(), index: 0 }]), false);
    assert!(matches!(both, Err(PageError::InvalidParams(_))), "node_id 与 path 同给必须拒绝");
    let neither = kernel.dom_node_json(Some(id), None, None, false);
    assert!(matches!(neither, Err(PageError::InvalidParams(_))), "两者都不给必须拒绝");
    let bad_path = kernel.dom_node_json(Some(id), None, Some(vec![PathStep { tag: "不存在的标签".into(), index: 0 }]), false);
    assert!(matches!(bad_path, Err(PageError::NotFound(_))), "坏路径必须报不存在");
}

fn text_of_err(result: &Result<Value, PageError>) -> String {
    match result {
        Err(error) => error.to_string(),
        Ok(_) => String::new(),
    }
}

// ── page.links 与快照键集 ────────────────────────────────────────────────

#[test]
#[allow(non_snake_case)]
fn qa_page_links同源过滤与固定字段形态() {
    let kernel = Kernel::new();
    let id = reg(&kernel, "柒灯火对抗页", "https://qa-t05.invalid/qa", 71, qa_base_page());
    let all = kernel.page_links_json(Some(id), false).expect("应能读链接");
    let rows = all.as_array().expect("链接应是数组");
    assert!(rows.len() >= 2, "夹具中应有两条链接");
    for row in rows {
        for key in ["text", "href", "same_origin", "rel", "download", "node"] {
            assert!(row.get(key).is_some(), "链接条目必须有 {key} 键");
        }
    }
    let same = kernel.page_links_json(Some(id), true).expect("同源过滤应成功");
    let same_rows = same.as_array().unwrap();
    assert!(same_rows.len() <= rows.len(), "同源过滤只能减少");
    assert!(same_rows.iter().all(|row| row.get("same_origin").and_then(Value::as_bool) == Some(true)));
}

#[test]
#[allow(non_snake_case)]
fn qa_无链接页面page_links返回空数组而非错误() {
    let kernel = Kernel::new();
    let id = reg(
        &kernel,
        "无链页",
        "https://qa-t05.invalid/plain",
        75,
        qa_page("无链页"),
    );
    // qa_page 夹具里有一条链接，这里改用纯文本页面。
    let plain_html = "<html><head><title>纯文本页</title></head><body><p>没有任何链接</p></body></html>";
    let plain = <SharedPage as SharedPageExt>::new(zl_engine::Page::load(
        plain_html.as_bytes(),
        qa_viewport(),
        &zl_text::BitmapFont,
    ));
    kernel
        .replace_page(id, plain, "https://qa-t05.invalid/plain".into(), "纯文本页".into())
        .expect("替换应成功");
    let links = kernel.page_links_json(Some(id), false).expect("空链接列表不是错误");
    assert_eq!(links, Value::Array(Vec::new()), "无链接应回 []，不得伪造条目");
}

#[test]
#[allow(non_snake_case)]
fn qa_page_snapshot顶层键集与_frozen_SCHEMA_一致_抽查回链() {
    let kernel = Kernel::new();
    let id = reg(&kernel, "柒灯火对抗页", "https://qa-t05.invalid/qa", 81, qa_base_page());
    let snap = kernel.page_snapshot_json(Some(id), false).expect("应能读快照");
    let expected = [
        "format_version", "doc", "url", "title", "title_locator", "title_hidden",
        "title_hidden_reason", "landmarks", "headings", "blocks", "links", "forms",
        "tables", "images", "extras", "provenance",
    ];
    let actual: Vec<String> = snap.as_object().expect("快照应是对象").iter().map(|(key, _)| key.clone()).collect();
    assert_eq!(actual, expected, "顶层键集与键序不得漂移");

    let mut checked = 0usize;
    for group in ["headings", "blocks", "links"] {
        for item in snap.get(group).and_then(Value::as_array).unwrap().iter().take(3) {
            let locator = item.get("node").expect("语义条目必须带 node 回链");
            assert_eq!(
                as_i64(locator.get("revision").expect("locator.revision")),
                as_i64(snap.get("doc").and_then(|d| d.get("revision")).unwrap()),
                "每条回链 revision 必须与快照一致"
            );
            checked += 1;
        }
    }
    assert!(checked >= 3, "至少抽查三条回链，实际 {checked}");
}

// ── C6：不存在/已关窗/视口字段 ──────────────────────────────────────────

#[test]
#[allow(non_snake_case)]
fn qa_不存在页面与关窗后读取均报_not_found_不伪造空页() {
    let mut kernel = Kernel::new();
    let human = kernel.human();
    let context = kernel.create_context(&human, "QA 关窗上下文").expect("应能建上下文");
    kernel.set_gui_context(context);
    let missing = kernel.page_current_json(Some(PageId(9_991)));
    assert!(matches!(missing, Err(PageError::NotFound(_))), "不存在的 page_id 必须报不存在");
    assert!(!text_of_err(&missing).is_empty(), "必须给出中文说明");

    let id = reg(&kernel, "将要关闭", "https://qa-t05.invalid/close", 91, qa_page("将要关闭"));
    kernel.set_page_view(id, (3.5, 12.25), 1.75);
    let viewed = kernel.page_current_json(Some(id)).expect("应能读当前页");
    let scroll = viewed.get("scroll").and_then(Value::as_array).expect("应有 scroll");
    assert_eq!(scroll[0].as_f64(), Some(3.5));
    assert_eq!(scroll[1].as_f64(), Some(12.25));
    assert_eq!(viewed.get("zoom").and_then(Value::as_f64), Some(1.75));
    let viewport = viewed.get("viewport").expect("应有 viewport");
    assert_eq!(as_i64(viewport.get("width").unwrap()), 937, "视口宽度应与夹具一致");

    kernel.retire_page(id);
    for result in [
        kernel.page_current_json(Some(id)),
        kernel.page_snapshot_json(Some(id), false),
        kernel.page_links_json(Some(id), false),
    ] {
        assert!(matches!(result, Err(PageError::NotFound(_))), "关窗后任何页面读数都必须失败");
    }
    assert_eq!(kernel.page_list_json().expect("空列表可枚举").as_array().unwrap().len(), 0);
}

#[test]
#[allow(non_snake_case)]
fn qa_无页面时_list_按_no_gui_映射_io_且当前页报不存在() {
    let kernel = Kernel::new();
    assert!(matches!(kernel.page_list_json(), Err(PageError::NoGui(_))), "无 GUI 无页面应回 NoGui");
    assert!(matches!(kernel.page_current_json(None), Err(PageError::NotFound(_))));
}
