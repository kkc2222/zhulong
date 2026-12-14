//! 一期同源一致性基础自测（T03 基础向量；完整 QA 向量由独立 QA 补齐）。
//!
//! 这里只验证内核侧「同一 `page_id` 一份 `SharedPage`、导航后版本严格递增、
//! 快照版本与当前页口径一致」三条不依赖桌面会话的性质，因此可在 CI 常跑。

use zl_json::Value;
use zl_kernel::{
    Kernel, PageId, SharedPage, SharedPageExt,
};
use zl_platform::WindowKey;

/// 建一份带标题的最简页面（ASCII 字节，避免平台字节串限制）。
fn page(title: &str, body: &str) -> SharedPage {
    let html = format!("<html><head><title>{title}</title></head><body><p>{body}</p></body></html>");
    <SharedPage as SharedPageExt>::new(zl_engine::Page::load(
        html.as_bytes(),
        zl_engine::Viewport { width: 800.0, height: 600.0 },
        &zl_text::BitmapFont,
    ))
}

#[test]
fn 同一页面连读十次标题与版本完全一致() {
    let kernel = Kernel::new();
    let record = kernel.register_page(
        page("First", "hello"),
        "https://example.com/".into(),
        "https://example.com/".into(),
        "First".into(),
        WindowKey(1),
    );
    let id = record.identity.page_id;
    let first = kernel.page_current_json(None).expect("应当能读当前页");
    let first_revision = first.get("revision").and_then(Value::as_i64).expect("应有版本号");
    for _ in 0..10 {
        let current = kernel.page_current_json(Some(id)).expect("显式读取不应失败");
        assert_eq!(
            current.get("revision").and_then(Value::as_i64),
            Some(first_revision),
            "同一页面连读版本不得漂移"
        );
        let snapshot = kernel.page_snapshot_json(Some(id), false).expect("应当能提取快照");
        assert_eq!(
            snapshot.get("doc").and_then(|doc| doc.get("revision")).and_then(Value::as_i64),
            Some(first_revision),
            "快照版本必须与当前页同口径"
        );
    }
}

#[test]
fn 连续五次导航后版本严格递增() {
    let kernel = Kernel::new();
    let record = kernel.register_page(
        page("Zero", "body"),
        "https://example.com/0".into(),
        "https://example.com/0".into(),
        "Zero".into(),
        WindowKey(1),
    );
    let id = record.identity.page_id;
    let mut last = record.page.read(|loaded| loaded.dom().revision());
    for step in 1..=5u64 {
        let title = format!("Step{step}");
        let next = page(&title, "body");
        let updated = kernel
            .replace_page(id, next, format!("https://example.com/{step}"), title.clone())
            .expect("导航替换应当成功");
        assert_eq!(updated.identity.page_id, id, "同窗口导航不得换页面号");
        let revision = updated.page.read(|loaded| loaded.dom().revision());
        assert!(revision > last, "第 {step} 次导航版本 {revision} 应大于 {last}");
        let current = kernel.page_current_json(None).expect("应当能读当前页");
        assert_eq!(current.get("revision").and_then(Value::as_i64), Some(revision as i64));
        last = revision;
    }
}

#[test]
fn 合成身份不进任务表且关窗后不可读() {
    let mut kernel = Kernel::new();
    let human = kernel.human();
    let context = kernel.create_context(&human, "测试 GUI").expect("应当能建上下文");
    kernel.set_gui_context(context);
    let record = kernel.register_page(
        page("Only", "body"),
        "file:///tmp/only.html".into(),
        "file:///tmp/only.html".into(),
        "Only".into(),
        WindowKey(7),
    );
    assert_eq!(
        kernel.tasks(&Default::default()).len(),
        0,
        "页面合成任务号不得进入任务表"
    );
    let tasks = kernel.page_list_json().expect("应当能列出页面");
    assert_eq!(tasks.as_array().map(|items| items.len()), Some(1));
    kernel.retire_page(PageId(record.identity.page_id.0));
    assert!(kernel.page_current_json(Some(record.identity.page_id)).is_err());
    assert_eq!(
        kernel.page_list_json().expect("空列表不是错误").as_array().map(|items| items.len()),
        Some(0)
    );
}
