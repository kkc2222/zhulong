//! QA 独立对抗向量：模型闸门预算是「每步」口径，跨步不得累积到永久静默（G10）。
//!
//! 用 QA 自造的两步连续执行验证：第二步仍应享有独立预算并留下自己的 ModelCall。

#![forbid(unsafe_code)]

use std::sync::Arc;

use zl_json::Value;
use zl_kernel::{FixedClock, Kernel, KernelConfig, Mode, TaskId, TaskSpec};
use zl_principal::PrincipalId;
use zl_semantic::{FakeModel, ModelGate};
use zl_task::{Action, Goal, Step, TimelineKind};

const QA_PAGE: &str = concat!(
    "<html><head><title>QA预算页</title></head><body><main><h1>价格核对</h1>",
    "<p>这是一段足够长的正文，用来触发正文分类调用点并在时间线留下模型调用痕迹。</p>",
    "</main></body></html>"
);

fn model_calls(kernel: &Kernel, id: TaskId) -> usize {
    kernel.task(id).unwrap().task.timeline.events().iter()
        .filter(|event| event.kind == TimelineKind::NetEvent)
        .filter(|event| event.data.get("category").and_then(Value::as_str) == Some("ModelCall"))
        .count()
}

#[test]
fn 模型预算按步重新计算而不是跨步累积() {
    let mut kernel = Kernel::with_config_and_clock(
        KernelConfig::default(), Arc::new(FixedClock::new(2_100_000)),
    );
    let fake = Arc::new(FakeModel::new());
    kernel.set_model_gate(ModelGate::new(Some(fake.clone()), true, 3));

    let id: TaskId = kernel.create_task(
        PrincipalId::HUMAN,
        TaskSpec { name: "QA预算任务".to_string(), mode: Mode::Semantic, ..TaskSpec::default() },
    ).unwrap();
    kernel.task_mut(id).unwrap().goal = Goal::Script;
    let doc = kernel.attach_document(PrincipalId::HUMAN, id, "https://qa.example.test/budget", QA_PAGE.as_bytes()).unwrap();
    kernel.submit_task(PrincipalId::HUMAN, id).unwrap();

    let template = zl_task::ExtractTemplate {
        schema: "QA自由字段".to_string(),
        requires_geometry: false,
        fields: vec![zl_task::TemplateField {
            name: "摘要".to_string(), selector: None, requires_geometry: false,
        }],
    };
    for seq in 1..=2u32 {
        kernel.run_step(
            PrincipalId::HUMAN, id,
            Step { seq, actions: vec![Action::Wait { ms: 0 }], template: Some(template.clone()) },
        ).unwrap();
        assert_eq!(model_calls(&kernel, id), 3 * seq as usize,
            "第 {seq} 步应当独立享有三次模型调用预算");
    }
    assert_eq!(fake.call_count(), 6, "假模型应收到两个步骤各自的三次请求");
    assert_eq!(kernel.semantic_snapshot(id, doc).unwrap().provenance.model.as_deref(), Some("假模型"));
}
