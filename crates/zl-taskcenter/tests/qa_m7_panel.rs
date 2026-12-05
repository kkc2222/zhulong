//! QA 独立对抗向量：任务中心语义面板九分组、来源展开与时间线（G15 / G-01 / K-A2）。
//!
//! 页面与快照数据由 QA 自造；不复用工程师的面板样例。

#![forbid(unsafe_code)]

use std::sync::Arc;

use zl_json::to_string as json_string;
use zl_kernel::{FixedClock, Kernel, KernelConfig, TaskId, TaskSpec};
use zl_principal::PrincipalId;
use zl_semantic::{NodeLocator, PathStep, SemanticSnapshot, Source};
use zl_task::{Action, DocId, Mode, Step};
use zl_taskcenter::{render_html, render_html_with_snapshots, SemanticPanelSnapshot, SourceView, TaskCenterApp, TaskCenterView};

const QA_PAGE: &str = concat!(
    "<html><head><title>QA面板航线</title></head><body><main>",
    "<nav aria-label='快捷入口'><a href='/qa'>快捷</a></nav>",
    "<h1>航线总览</h1><p>本段正文用于验证任务中心语义面板的九分组显示与来源回看能力。</p>",
    "<form action='/qa-search' method='post'><input name='q'></form>",
    "<table><thead><tr><th>航司</th></tr></thead><tbody><tr><td>甲航</td></tr></tbody></table>",
    "<img alt='航线图' src='/qa-map.png'>",
    "</main></body></html>"
);

fn kernel() -> Kernel {
    Kernel::with_config_and_clock(KernelConfig::default(), Arc::new(FixedClock::new(2_080_000)))
}

fn setup(k: &mut Kernel, action: Action) -> (TaskId, DocId) {
    let id = k.create_task(
        PrincipalId::HUMAN,
        TaskSpec { name: "QA面板任务".to_string(), mode: Mode::Semantic, ..TaskSpec::default() },
    ).unwrap();
    let doc = k.attach_document(PrincipalId::HUMAN, id, "https://qa.example.test/panel", QA_PAGE.as_bytes()).unwrap();
    k.submit_task(PrincipalId::HUMAN, id).unwrap();
    k.run_step(PrincipalId::HUMAN, id, Step { seq: 1, actions: vec![action], template: None }).unwrap();
    (id, doc)
}

#[test]
fn 九分组恒显示且来源可展开到节点与快照编号() {
    let mut k = kernel();
    let (id, _) = setup(&mut k, Action::Wait { ms: 0 });
    let app = TaskCenterApp::new(&k);
    let html = app.html();
    for group in ["标题", "地标", "大纲", "正文", "链接", "表单", "表格", "图片", "附加记录"] {
        assert!(html.contains(&format!("分组：{group}")), "缺少分组「{group}」");
    }
    assert!(html.contains("本分组暂无数据"), "extras 为空也要显示行");
    assert!(html.contains("来源节点"), "来源必须可展开");
    assert!(html.contains("https://qa.example.test/panel"));
    assert!(html.contains("html[0]"), "节点路径应可展开回看");
    assert!(html.contains(&format!("snap-{}-r", id.0)), "快照编号应在面板可见");
    assert!(html.contains(&format!("T-{}", id.0)));
    assert_eq!(app.snapshots().len(), 1);

    // 旧入口逐字节保持 M5 行为：不带语义面板内容。
    let view = TaskCenterView::from_kernel(&k);
    assert!(!render_html(&view).contains("分组：标题"));
    let snapshots = app.snapshots().to_vec();
    assert!(render_html_with_snapshots(&view, &snapshots).contains("分组：标题"));
}

#[test]
fn 升级与降级行在时间线里可见() {
    let mut k = kernel();
    let (id, _) = setup(&mut k, Action::Screenshot);
    let mut view = TaskCenterView::from_kernel(&k);
    view.select(&k, id);
    let snapshots: Vec<SemanticPanelSnapshot> = TaskCenterApp::new(&k).snapshots().to_vec();
    let html = render_html_with_snapshots(&view, &snapshots);
    assert!(html.contains("class=\"level-event\""), "升级/降级行应可见：{html}");
    assert!(html.contains("绘制级") || html.contains("语义级"));
}

#[test]
fn 来源视图完整展示任务快照地址节点与提取器() {
    let node = NodeLocator {
        doc: DocId(9), node: 41, revision: 3,
        path: vec![PathStep { tag: "html".to_string(), index: 0 }, PathStep { tag: "title".to_string(), index: 0 }],
    };
    let source = Source {
        task_id: TaskId(23), snapshot_id: Some("snap-23-r3-s2".to_string()),
        url: "https://qa.example.test/source".to_string(), node: node.clone(),
        extractor: "rule".to_string(), extractor_version: "1.0.0".to_string(),
    };
    let view = SourceView::from_source(&source);
    assert_eq!(view.task, "任务 23");
    assert_eq!(view.snapshot, "snap-23-r3-s2");
    assert_eq!(view.url, source.url);
    assert_eq!(view.node, "html[0]>title[0]（节点 41，版本 3）");
    assert_eq!(view.extractor, "rule 1.0.0");

    // 来源缺失快照编号时面板给中文占位，而不是裸 null。
    let anonymous = Source { snapshot_id: None, ..source };
    assert_eq!(SourceView::from_source(&anonymous).snapshot, "未编号快照");
}

#[test]
fn 快照投影对空分组也保留九行且自由字段可展开() {
    let mut fields = zl_json::Value::object();
    fields.insert("qa", zl_json::Value::String("自造字段".to_string()));
    let snapshot = SemanticSnapshot {
        format_version: 1,
        doc: zl_semantic::DocRef { task_id: TaskId(5), doc_id: DocId(2), revision: 1 },
        url: "https://qa.example.test/empty".to_string(),
        title: None, title_locator: None, title_hidden: false, title_hidden_reason: None,
        landmarks: Vec::new(), headings: Vec::new(), blocks: Vec::new(), links: Vec::new(),
        forms: Vec::new(), tables: Vec::new(), images: Vec::new(),
        extras: vec![zl_semantic::ExtraRecord {
            schema: "qa.自造".to_string(), fields: fields.clone(),
            source: Source {
                task_id: TaskId(5), snapshot_id: None,
                url: "https://qa.example.test/empty".to_string(),
                node: NodeLocator { doc: DocId(2), node: 7, revision: 1, path: Vec::new() },
                extractor: "template".to_string(), extractor_version: "1.0.0".to_string(),
            },
            node: NodeLocator { doc: DocId(2), node: 7, revision: 1, path: Vec::new() },
            hidden: false, hidden_reason: None,
        }],
        provenance: zl_semantic::Provenance {
            extractor: "rule".to_string(), extractor_version: "1.0.0".to_string(),
            model: None, time_ms: None,
        },
    };
    let panel = SemanticPanelSnapshot::from_snapshot(&snapshot);
    assert_eq!(panel.groups.len(), 9);
    assert!(panel.groups.iter().all(|group| group.rows.len() <= 1 || group.name == "附加记录"));
    assert_eq!(panel.groups[0].rows.len(), 0, "无标题时标题行仍存在但无数据");
    let extra = &panel.groups[8].rows[0];
    assert!(extra.summary.contains("qa.自造") && extra.summary.contains("自造字段"));
    assert_eq!(extra.source.as_ref().unwrap().node, "节点 7（版本 1）");
    assert_eq!(json_string(&fields), "{\"qa\":\"自造字段\"}");
}
