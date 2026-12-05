//! M-02：R-L1-a~e / R-L2-a~c 每规则正例与反例（工程师自造向量）。

#![forbid(unsafe_code)]

use zl_principal::{ElevationPolicy, PrincipalId, TaskPolicy};
use zl_task::{
    render_need, Action, ElevationReason, ExtractTemplate, Mode, RenderLevel, RenderNeed, Step,
    StepEvent, Task, TaskSpec, TemplateField,
};

fn task(policy: ElevationPolicy, principal: PrincipalId, name: &str) -> Task {
    Task::from_spec(
        zl_task::TaskId(1),
        TaskSpec {
            name: name.to_string(),
            mode: Mode::Semantic,
            principal,
            policy: TaskPolicy { elevation: policy, ..TaskPolicy::default() },
            ..TaskSpec::default()
        },
    )
}

fn step(actions: Vec<Action>, template: Option<ExtractTemplate>) -> Step {
    Step { seq: 1, actions, template }
}

fn template(requires_geometry: bool, selector: &str) -> ExtractTemplate {
    ExtractTemplate {
        schema: "视觉内容".to_string(),
        requires_geometry,
        fields: vec![TemplateField {
            name: "字段".to_string(),
            selector: Some(selector.to_string()),
            requires_geometry: false,
        }],
    }
}

fn assert_has(need: &RenderNeed, reason: &ElevationReason) {
    assert!(need.reasons.contains(reason), "缺少原因 {reason:?}：{need:?}");
}

#[test]
fn rl1_a几何事件与名单命中且反例不误触发() {
    let t = task(ElevationPolicy::Auto, PrincipalId::HUMAN, "几何");
    let pos = render_need(
        &t,
        &step(vec![Action::CallApi { name: "offsetWidth".to_string(), args: "{}".to_string() }], None),
        &[],
    );
    assert_eq!(pos.level, RenderLevel::L1);
    assert_has(&pos, &ElevationReason::RL1a { api: "offsetWidth".to_string() });
    let neg = render_need(
        &t,
        &step(vec![Action::CallApi { name: "querySelector".to_string(), args: "{}".to_string() }], None),
        &[],
    );
    assert_eq!(neg, RenderNeed { level: RenderLevel::L0, reasons: Vec::new() });
    let from_event = render_need(
        &t,
        &step(Vec::new(), None),
        &[StepEvent::LayoutDependency { api: "scrollWidth".to_string(), doc: zl_task::DocId(1), node: 2 }],
    );
    assert_eq!(from_event.level, RenderLevel::L1);
}

#[test]
fn rl1_b指针动作升级且输入动作不升级() {
    let t = task(ElevationPolicy::Auto, PrincipalId::HUMAN, "点击");
    let pos = render_need(&t, &step(vec![Action::Click { x: 1.0, y: 2.0 }], None), &[]);
    assert_eq!(pos.level, RenderLevel::L1);
    assert_has(&pos, &ElevationReason::RL1b { action: "click".to_string() });
    let neg = render_need(&t, &step(vec![Action::Type { text: "甲".to_string() }], None), &[]);
    assert_eq!(neg.level, RenderLevel::L0);
}

#[test]
fn rl1_c模板几何字段传播且普通模板不升级() {
    let t = task(ElevationPolicy::Auto, PrincipalId::HUMAN, "提取");
    let pos = render_need(&t, &step(Vec::new(), Some(template(true, "h1"))), &[]);
    assert_eq!(pos.level, RenderLevel::L1);
    assert!(pos.reasons.iter().any(|reason| matches!(reason, ElevationReason::RL1c { .. })));
    let plain = ExtractTemplate {
        schema: "文字".to_string(),
        requires_geometry: false,
        fields: vec![TemplateField { name: "标题".to_string(), selector: Some("h1".to_string()), requires_geometry: false }],
    };
    let neg = render_need(&t, &step(Vec::new(), Some(plain)), &[]);
    assert_eq!(neg.level, RenderLevel::L0);
}

#[test]
fn rl1_d显式布局请求与反例() {
    let t = task(ElevationPolicy::Auto, PrincipalId::HUMAN, "布局");
    let pos = render_need(
        &t,
        &step(vec![Action::CallApi { name: "layout.get".to_string(), args: "{}".to_string() }], None),
        &[],
    );
    assert_eq!(pos.level, RenderLevel::L1);
    assert!(pos.reasons.contains(&ElevationReason::RL1d));
    let neg = render_need(
        &t,
        &step(vec![Action::CallApi { name: "getComputedStyle".to_string(), args: "{}".to_string() }], None),
        &[],
    );
    assert_eq!(neg.level, RenderLevel::L0);
}

#[test]
fn rl1_e滚动升级且等待不升级() {
    let t = task(ElevationPolicy::Auto, PrincipalId::HUMAN, "滚动");
    let pos = render_need(&t, &step(vec![Action::Scroll { dx: 0.0, dy: 10.0 }], None), &[]);
    assert_eq!(pos.level, RenderLevel::L1);
    assert!(pos.reasons.contains(&ElevationReason::RL1e));
    let neg = render_need(&t, &step(vec![Action::Wait { ms: 1 }], None), &[]);
    assert_eq!(neg.level, RenderLevel::L0);
}

#[test]
fn rl2_a截图与反例导航() {
    let t = task(ElevationPolicy::Auto, PrincipalId::HUMAN, "截图");
    let pos = render_need(&t, &step(vec![Action::Screenshot], None), &[]);
    assert_eq!(pos.level, RenderLevel::L2);
    assert_has(&pos, &ElevationReason::RL2a { api: "screenshot".to_string() });
    let neg = render_need(
        &t,
        &step(vec![Action::Navigate { url: "https://example.test/".to_string() }], None),
        &[],
    );
    assert_eq!(neg.level, RenderLevel::L0);
}

#[test]
fn rl2_b媒介选择器配合理解目标才升级() {
    let t = task(ElevationPolicy::Auto, PrincipalId(1), "看懂画布内容");
    let pos = render_need(&t, &step(Vec::new(), Some(template(false, "canvas"))), &[]);
    assert_eq!(pos.level, RenderLevel::L2);
    assert!(pos.reasons.iter().any(|reason| matches!(
        reason,
        ElevationReason::RL2b { medium, .. } if medium == "screen"
    )));
    let neg = render_need(&t, &step(Vec::new(), Some(template(false, "p"))), &[]);
    assert_eq!(neg.level, RenderLevel::L0);
}

#[test]
fn rl2_c非人主体看页面按规则改写且正例反例分明() {
    let ai = task(ElevationPolicy::Auto, PrincipalId(1), "AI 看图");
    let pos = render_need(&ai, &step(vec![Action::Look], None), &[]);
    assert_eq!(pos.level, RenderLevel::L2);
    assert!(pos.reasons.contains(&ElevationReason::RL2c));
    let neg = render_need(&ai, &step(vec![Action::Wait { ms: 0 }], None), &[]);
    assert_eq!(neg.level, RenderLevel::L0);
    let human = task(ElevationPolicy::Auto, PrincipalId::HUMAN, "人看图");
    let human_need = render_need(&human, &step(vec![Action::Look], None), &[]);
    assert!(!human_need.reasons.contains(&ElevationReason::RL2c));
}

#[test]
fn deny策略保原因但级别为零() {
    let t = task(ElevationPolicy::Deny, PrincipalId(1), "禁止升级");
    let need = render_need(&t, &step(vec![Action::Click { x: 1.0, y: 1.0 }], None), &[]);
    assert_eq!(need.level, RenderLevel::L0);
    assert!(!need.reasons.is_empty(), "被拒原因要留给时间线");
    assert!(zl_task::render_need::reason_label(&need.reasons[0]).contains("需要布局"));
}

#[test]
fn 连续升级达到五次才建议改模式() {
    let mut t = task(ElevationPolicy::Auto, PrincipalId(1), "连续升级");
    let need = render_need(&t, &step(vec![Action::Scroll { dx: 0.0, dy: 1.0 }], None), &[]);
    t.consecutive_elevations = 4;
    assert!(!zl_task::should_suggest_headless(&t, &need));
    t.consecutive_elevations = 5;
    assert!(zl_task::should_suggest_headless(&t, &need));
}

#[test]
fn 几何名单与脚本绑定全名单双向一致() {
    for api in zl_webapi::RL1A_APIS {
        let t = task(ElevationPolicy::Auto, PrincipalId::HUMAN, "名单比对");
        let need = render_need(
            &t,
            &step(vec![Action::CallApi { name: (*api).to_string(), args: "{}".to_string() }], None),
            &[],
        );
        assert_eq!(need.level, RenderLevel::L1, "{api} 应当在几何全名单中");
    }
    for api in ["matchMedia", "innerWidth", "fetch", "setTimeout"] {
        let t = task(ElevationPolicy::Auto, PrincipalId::HUMAN, "名单比对");
        let need = render_need(
            &t,
            &step(vec![Action::CallApi { name: api.to_string(), args: "{}".to_string() }], None),
            &[],
        );
        assert_eq!(need.level, RenderLevel::L0, "{api} 不应触发升级");
    }
}
