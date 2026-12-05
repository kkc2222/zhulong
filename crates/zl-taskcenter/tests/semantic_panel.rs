//! G15 / K-A1 / U-06：语义面板九分组、来源展开、升级/降级行，旧入口字节不变。

#![forbid(unsafe_code)]

use std::sync::Arc;

use zl_kernel::{FixedClock, Kernel, TaskId, TaskSpec};
use zl_principal::PrincipalId;
use zl_task::{Action, Mode, Step};
use zl_taskcenter::{render_html, TaskCenterApp, TaskCenterView};

const HTML: &str = "<html><head><title>面板用例</title></head><body><main><h1>今日要闻</h1><p>这是一段足够长的正文内容，用来验证语义面板不会白做布局与绘制。</p></main></body></html>";

fn kernel() -> Kernel {
    Kernel::with_config_and_clock(
        zl_kernel::KernelConfig::default(),
        Arc::new(FixedClock::new(3_000_000)),
    )
}

fn setup(kernel: &mut Kernel, action: Action) -> (TaskId, zl_task::DocId) {
    let id = kernel
        .create_task(
            PrincipalId::HUMAN,
            TaskSpec { name: "面板任务".to_string(), mode: Mode::Semantic, ..TaskSpec::default() },
        )
        .expect("人主体应当能创建语义任务");
    let doc = kernel
        .attach_document(PrincipalId::HUMAN, id, "https://example.test/panel", HTML.as_bytes())
        .expect("挂载文档");
    kernel.submit_task(PrincipalId::HUMAN, id).expect("提交");
    kernel
        .run_step(PrincipalId::HUMAN, id, Step { seq: 1, actions: vec![action], template: None })
        .expect("步执行");
    (id, doc)
}

#[test]
fn 九分组与来源可展开且空附加记录仍显示() {
    let mut kernel = kernel();
    let id = setup(&mut kernel, Action::Wait { ms: 0 }).0;
    let view = TaskCenterView::from_kernel(&kernel);
    let before = render_html(&view);
    assert!(!before.contains("来源节点"), "旧入口不能带语义面板内容");

    let app = TaskCenterApp::new(&kernel);
    assert_eq!(app.snapshots().len(), 1);
    let html = app.html();
    for group in ["标题", "地标", "大纲", "正文", "链接", "表单", "表格", "图片", "附加记录"] {
        assert!(html.contains(&format!("分组：{group}")), "缺少分组「{group}」");
    }
    assert!(html.contains("来源节点"), "来源应可展开回看");
    assert!(html.contains("https://example.test/panel"));
    assert!(html.contains("本分组暂无数据"), "空分组也要显示行");
    assert!(html.contains("面板用例"), "标题应出现在面板里");
    assert!(html.contains(&format!("T-{}", id.0)));

    // 步末降级后再刷新，面板仍可读。
    let mut app = app;
    app.refresh(&kernel);
    assert!(app.html().contains("语义结果") || app.html().contains("分组：标题"));
}

#[test]
fn 有升级降级时面板显示时间线行() {
    let mut kernel = kernel();
    let _ = setup(&mut kernel, Action::Click { x: 2.0, y: 2.0 });
    let mut view = TaskCenterView::from_kernel(&kernel);
    let id = kernel.tasks(&zl_kernel::TaskFilter::default()).first().map(|row| row.id).unwrap();
    view.select(&kernel, id);
    assert!(!view.timeline.is_empty(), "选中任务后应当有时间线");
    let snapshots = app_snapshots(&kernel);
    let html = zl_taskcenter::render_html_with_snapshots(&view, &snapshots);
    assert!(html.contains("class=\"level-event\""), "升级/降级行应当出现");
}

fn app_snapshots(kernel: &Kernel) -> Vec<zl_taskcenter::SemanticPanelSnapshot> {
    let app = TaskCenterApp::new(kernel);
    app.snapshots().to_vec()
}
