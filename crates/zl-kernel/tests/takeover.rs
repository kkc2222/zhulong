//! G-02：人接管只升模式，不改状态、不触碰 DOM（工程师自造向量）。

#![forbid(unsafe_code)]

use std::sync::Arc;

use zl_json::to_string as json_to_string;
use zl_kernel::{FixedClock, Kernel, KernelConfig, TaskId, TaskSpec};
use zl_principal::PrincipalId;
use zl_task::{Action, Mode, Step, TaskState, Trigger};

const HTML: &str = "<html><head><title>接管页面</title></head><body><main><h1>等待输入</h1><p>这段正文在接管前后必须逐字节一致。</p></main></body></html>";

fn kernel() -> Kernel {
    Kernel::with_config_and_clock(KernelConfig::default(), Arc::new(FixedClock::new(2_040_000)))
}

fn prepare(kernel: &mut Kernel) -> (TaskId, zl_task::DocId) {
    let id = kernel
        .create_task(
            PrincipalId::HUMAN,
            TaskSpec { name: "可接管任务".to_string(), mode: Mode::Semantic, ..TaskSpec::default() },
        )
        .unwrap();
    let doc = kernel
        .attach_document(PrincipalId::HUMAN, id, "https://example.test/takeover", HTML.as_bytes())
        .unwrap();
    kernel.submit_task(PrincipalId::HUMAN, id).unwrap();
    kernel
        .run_step(PrincipalId::HUMAN, id, Step { seq: 1, actions: vec![Action::Wait { ms: 0 }], template: None })
        .unwrap();
    (id, doc)
}

#[test]
fn 在窗口中打开后模式为图形且状态不变() {
    let mut kernel = kernel();
    let (id, doc) = prepare(&mut kernel);
    let before = json_to_string(&kernel.document(id, doc).unwrap().styled().dom().to_json());
    let before_state = kernel.task(id).unwrap().state;
    let (mode, after_state) = kernel.open_in_window(PrincipalId::HUMAN, id).unwrap();
    let after = json_to_string(&kernel.document(id, doc).unwrap().styled().dom().to_json());
    assert_eq!(mode, Mode::Gui);
    assert_eq!(after_state, before_state);
    assert_eq!(after, before, "DOM 快照必须逐字节一致");
    assert_eq!(kernel.task(id).unwrap().mode, Mode::Gui);
}

#[test]
fn 等待输入时不自动升级到图形界面() {
    let mut kernel = kernel();
    let (id, _) = prepare(&mut kernel);
    let task = kernel.task_mut(id).unwrap();
    task.apply(&Trigger::NeedInput).unwrap();
    assert_eq!(kernel.task(id).unwrap().state, TaskState::WaitingForInput);
    assert_eq!(kernel.task(id).unwrap().mode, Mode::Semantic);

    // 由人主动决定接管；内核不会因为等待输入而自行切模式。
    let (mode, state) = kernel.open_in_window(PrincipalId::HUMAN, id).unwrap();
    assert_eq!(mode, Mode::Gui);
    assert_eq!(state, TaskState::WaitingForInput);
}
