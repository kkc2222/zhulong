//! G15 / D-19 / D-24：任务视口覆盖、快照入知识库、模型三调用点（工程师自造向量）。

#![forbid(unsafe_code)]

use std::fs;
use std::sync::Arc;

use zl_engine::Viewport;
use zl_json::Value;
use zl_kb::{KnowledgeBase, Query};
use zl_kernel::{FixedClock, Kernel, KernelConfig, TaskId, TaskSpec};
use zl_principal::PrincipalId;
use zl_semantic::{FakeModel, ModelGate};
use zl_task::{Action, ExtractTemplate as TaskTemplate, Goal, Mode, Step, TimelineKind};

const HTML: &str = "<html><head><title>桥接用例</title></head><body><main><h1>今日要闻</h1><p id=price>1280</p><p>这是一段足够长的正文内容，用来验证语义提取不会白做布局与绘制。</p></main></body></html>";

fn kernel(root: &std::path::Path) -> Kernel {
    let config = KernelConfig {
        data_root: Some(root.to_path_buf()),
        nominal_viewport: Viewport { width: 1280.0, height: 800.0 },
        ..KernelConfig::default()
    };
    Kernel::with_config_and_clock(config, Arc::new(FixedClock::new(1_000_000)))
}

fn semantic_task(kernel: &mut Kernel, name: &str, goal: Goal, viewport: Viewport) -> TaskId {
    kernel
        .create_task(
            PrincipalId::HUMAN,
            TaskSpec {
                name: name.to_string(),
                mode: Mode::Semantic,
                goal,
                viewport,
                ..TaskSpec::default()
            },
        )
        .expect("人主体应当能创建语义任务")
}

#[test]
fn 任务视口覆盖配置且快照可桥接知识库() {
    let root = std::env::temp_dir().join(format!("zhulong-kb-bridge-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    std::env::set_var("ZHULONG_DATA_DIR", &root);
    let mut kernel = kernel(&root);
    let viewport = Viewport { width: 640.0, height: 480.0 };
    let id = semantic_task(&mut kernel, "桥接任务", Goal::Driven, viewport);
    let doc = kernel
        .attach_document(PrincipalId::HUMAN, id, "https://example.test/bridge", HTML.as_bytes())
        .expect("应当能挂载文档");
    assert_eq!(kernel.document(id, doc).expect("文档存在").viewport(), viewport, "D-19：任务视口优先");
    kernel.submit_task(PrincipalId::HUMAN, id).expect("提交应当成功");
    kernel
        .run_step(
            PrincipalId::HUMAN,
            id,
            Step { seq: 1, actions: vec![Action::Wait { ms: 0 }], template: None },
        )
        .expect("步执行应当成功");

    let snapshot = kernel.semantic_snapshot(id, doc).expect("应当有语义快照");
    assert_eq!(snapshot.title.as_deref(), Some("桥接用例"));
    let categories: Vec<String> = kernel
        .task(id)
        .expect("任务存在")
        .task
        .timeline
        .events()
        .iter()
        .filter(|event| event.kind == TimelineKind::NetEvent)
        .filter_map(|event| event.data.get("category").and_then(Value::as_str).map(str::to_string))
        .collect();
    assert!(categories.contains(&"SemanticExtract".to_string()));
    let viewport_text = kernel
        .task(id)
        .expect("任务存在")
        .task
        .timeline
        .events()
        .iter()
        .filter_map(|event| event.data.get("viewport").and_then(Value::as_str))
        .last()
        .map(str::to_string)
        .unwrap_or_default();
    assert_eq!(viewport_text, "640x480", "时间线应记录实际使用的任务视口");

    let count = kernel
        .bridge_to_kb(PrincipalId::HUMAN, id, doc, "语义记录", None)
        .expect("桥接应当成功");
    assert!(count >= 3, "非空分组都要变成记录：实际 {count}");
    let kb = KnowledgeBase::open(&root, PrincipalId::HUMAN, "语义记录").expect("应当能重开");
    let records = kb.query(&Query::default());
    assert_eq!(records.len(), count);
    assert!(records.iter().any(|record| record.schema == "semantic.block"));
    assert!(records.iter().any(|record| record.schema == "semantic.title"));
    assert!(records.iter().all(|record| record.source.task_id == id));
    assert!(records.iter().all(|record| !record.source.url.is_empty()));
    let path = kernel.export_kb(PrincipalId::HUMAN, "语义记录", id).expect("导出应当成功");
    assert!(path.is_file());
    let text = fs::read_to_string(&path).expect("导出文件可读");
    assert!(text.contains("桥接用例"), "导出应含真实标题");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn 内核默认无模型零请求注入假模型后三调用点齐备() {
    let root = std::env::temp_dir().join(format!("zhulong-kernel-model-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let mut kernel = kernel(&root);
    let template = TaskTemplate {
        schema: "自由价格".to_string(),
        requires_geometry: false,
        fields: vec![zl_task::TemplateField {
            name: "价格".to_string(),
            selector: None,
            requires_geometry: false,
        }],
    };

    // 默认 NoModel：即使给了自由字段与脚本目标，也不产生模型调用。
    let first = semantic_task(&mut kernel, "无模型任务", Goal::Script, Viewport { width: 800.0, height: 600.0 });
    kernel.attach_document(PrincipalId::HUMAN, first, "https://example.test/a", HTML.as_bytes()).expect("挂载");
    kernel.submit_task(PrincipalId::HUMAN, first).expect("提交");
    kernel
        .run_step(
            PrincipalId::HUMAN,
            first,
            Step { seq: 1, actions: vec![Action::Wait { ms: 0 }], template: Some(template.clone()) },
        )
        .expect("步执行");
    let model_calls = kernel
        .task(first)
        .expect("任务存在")
        .task
        .timeline
        .events()
        .iter()
        .filter(|event| {
            event.data.get("category").and_then(Value::as_str) == Some("ModelCall")
        })
        .count();
    assert_eq!(model_calls, 0, "默认 NoModel 必须零请求零时间线");

    // 注入假模型：三个调用点全部触发。
    let fake = Arc::new(FakeModel::new());
    kernel.set_model_gate(ModelGate::new(Some(fake.clone()), true, 3));
    let second = semantic_task(&mut kernel, "假模型任务", Goal::Script, Viewport { width: 800.0, height: 600.0 });
    kernel.attach_document(PrincipalId::HUMAN, second, "https://example.test/b", HTML.as_bytes()).expect("挂载");
    kernel.submit_task(PrincipalId::HUMAN, second).expect("提交");
    kernel
        .run_step(
            PrincipalId::HUMAN,
            second,
            Step { seq: 1, actions: vec![Action::Wait { ms: 0 }], template: Some(template) },
        )
        .expect("步执行");
    assert_eq!(fake.call_count(), 3);
    let purposes: Vec<String> = kernel
        .task(second)
        .expect("任务存在")
        .task
        .timeline
        .events()
        .iter()
        .filter_map(|event| event.data.get("purpose").and_then(Value::as_str).map(str::to_string))
        .collect();
    assert_eq!(
        purposes,
        vec!["classify_blocks", "extract_free_fields", "assess_goal"]
    );
    let _ = fs::remove_dir_all(&root);
}
