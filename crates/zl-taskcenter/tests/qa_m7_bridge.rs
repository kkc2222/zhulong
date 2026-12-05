//! QA 独立对抗向量：快照→模板记录→知识库的完整链（G15 / K-A2 / D-23）。
//!
//! 专验几何模板在「语义步升级—步末降级」之后再次入账时，`NeedsLayout` 仍只是信号而非运行错误。

#![forbid(unsafe_code)]

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use zl_json::Value;
use zl_kernel::{FixedClock, Kernel, KernelConfig, Mode, TaskId, TaskSpec};
use zl_principal::PrincipalId;
use zl_semantic::from_task_template;
use zl_task::{Action, DocId, Step};

const QA_PAGE: &str = concat!(
    "<html><head><title>QA模板入账</title></head><body><main>",
    "<h1>票价规则</h1><p>这段正文用于验证模板记录随快照入账后仍能回链真实来源。</p>",
    "<span id='qa-price'>1280</span>",
    "</main></body></html>"
);

fn root() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("zhulong-qa-m7-bridge-{}-{}", std::process::id(), 1));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    std::env::set_var("ZHULONG_DATA_DIR", &dir);
    dir
}

fn geometric_template() -> zl_task::ExtractTemplate {
    zl_task::ExtractTemplate {
        schema: "QA票价几何规则".to_string(),
        requires_geometry: false,
        fields: vec![zl_task::TemplateField {
            name: "元素宽度".to_string(),
            selector: Some("#qa-price".to_string()),
            requires_geometry: true,
        }],
    }
}

#[test]
fn 几何模板在步末降级后仍可随快照入账且来源真实() {
    let dir = root();
    let cfg = KernelConfig { data_root: Some(dir.clone()), ..KernelConfig::default() };
    let mut kernel = Kernel::with_config_and_clock(cfg, Arc::new(FixedClock::new(2_090_000)));
    let id: TaskId = kernel.create_task(
        PrincipalId::HUMAN,
        TaskSpec { name: "QA模板入账".to_string(), mode: Mode::Semantic, ..TaskSpec::default() },
    ).unwrap();
    let doc: DocId = kernel.attach_document(PrincipalId::HUMAN, id, "https://qa.example.test/bridge-template", QA_PAGE.as_bytes()).unwrap();
    kernel.submit_task(PrincipalId::HUMAN, id).unwrap();
    let task_template = geometric_template();
    kernel.run_step(
        PrincipalId::HUMAN, id,
        Step { seq: 4, actions: vec![Action::Wait { ms: 0 }], template: Some(task_template.clone()) },
    ).unwrap();

    let snapshot = kernel.semantic_snapshot(id, doc).unwrap().clone();
    let template_record = snapshot.extras.iter().find(|extra| extra.schema == "QA票价几何规则")
        .expect("升级期间几何模板应产出记录");
    assert_ne!(template_record.source.task_id.0, 0);
    assert_eq!(template_record.source.url, "https://qa.example.test/bridge-template");

    let semantic_template = from_task_template(&task_template);
    let count = kernel.bridge_to_kb(PrincipalId::HUMAN, id, doc, "qa模板账", Some(&semantic_template))
        .expect("步末降级后 NeedsLayout 只应是信号，不应让入账失败");
    assert!(count > 0);

    let exported = kernel.export_kb(PrincipalId::HUMAN, "qa模板账", id).unwrap();
    let text = fs::read_to_string(exported).unwrap();
    let lines: Vec<&str> = text.lines().filter(|line| !line.trim().is_empty()).collect();
    assert_eq!(lines.len(), 1, "几何模板记录应可导出：{text}");
    let record = zl_json::parse(lines[0]).expect("导出行应是合法 JSON");
    assert_eq!(record.get("schema").and_then(Value::as_str), Some("QA票价几何规则"));
    let source = record.get("source").expect("来源字段应存在");
    assert_eq!(source.get("task_id").and_then(Value::as_i64), Some(id.0 as i64));
    assert_eq!(source.get("url").and_then(Value::as_str), Some("https://qa.example.test/bridge-template"));
    assert_eq!(record.get("fields").and_then(|fields| fields.get("元素宽度")).and_then(Value::as_str), Some("1280"));
}
