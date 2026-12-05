//! QA 独立对抗向量：R-L1-a~e / R-L2-a~c 每条规则的正例与反例（G07 / M-02 / M-05 / D-26）。
//!
//! 动作、API 名、模板与任务名全部由 QA 自造，与工程师的 `tests/render_need.rs` 不共用夹具。

#![forbid(unsafe_code)]

use zl_principal::{ElevationPolicy, PrincipalId, TaskPolicy};
use zl_task::{
    render_need, should_suggest_headless, Action, DocId, ElevationReason, ExtractTemplate, Mode,
    RenderLevel, RenderNeed, Step, StepEvent, Task, TaskSpec, TemplateField,
};

fn task(name: &str, principal: PrincipalId, policy: ElevationPolicy) -> Task {
    Task::from_spec(
        zl_task::TaskId(31),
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
    Step { seq: 7, actions, template }
}

fn call(name: &str) -> Action {
    Action::CallApi { name: name.to_string(), args: "{}".to_string() }
}

fn text_template(schema: &str) -> ExtractTemplate {
    ExtractTemplate {
        schema: schema.to_string(),
        requires_geometry: false,
        fields: vec![TemplateField {
            name: "正文".to_string(),
            selector: Some("p".to_string()),
            requires_geometry: false,
        }],
    }
}

fn has(need: &RenderNeed, reason: &ElevationReason) -> bool {
    need.reasons.contains(reason)
}

#[test]
fn 几何接口名单与规则引擎双向一致且非几何接口不误触发() {
    let subject = task("名单核对", PrincipalId::HUMAN, ElevationPolicy::Auto);
    for api in zl_webapi::RL1A_APIS {
        let need = render_need(&subject, &step(vec![call(api)], None), &[]);
        assert_eq!(need.level, RenderLevel::L1, "几何 API {api} 必须触发 R-L1-a");
        assert!(has(&need, &ElevationReason::RL1a { api: (*api).to_string() }), "原因码应保留 API 名：{api}");
    }
    // 反例：只读/样式/视口/网络/计时/选择器/DOM 读写一律 L0。
    for api in [
        "matchMedia", "getComputedStyle", "innerWidth", "innerHeight", "querySelector",
        "fetch", "setTimeout", "document.title", "element.innerHTML",
    ] {
        let need = render_need(&subject, &step(vec![call(api)], None), &[]);
        assert_eq!(need, RenderNeed { level: RenderLevel::L0, reasons: Vec::new() }, "{api} 不应升级");
    }
    // 步内事件同样能驱动规则，且事件里的 doc/node 不参与升级级别判断。
    let from_event = render_need(
        &subject,
        &step(Vec::new(), None),
        &[StepEvent::LayoutDependency {
            api: "IntersectionObserver".to_string(),
            doc: DocId(88),
            node: 999,
        }],
    );
    assert_eq!(from_event.level, RenderLevel::L1);
    assert!(has(&from_event, &ElevationReason::RL1a { api: "IntersectionObserver".to_string() }));
}

#[test]
fn 悬停拖拽滚轮触发一级而输入导航不触发() {
    let subject = task("指针检查", PrincipalId::HUMAN, ElevationPolicy::Auto);
    for (action, label) in [
        (Action::Hover { x: 3.0, y: 4.0 }, "hover"),
        (Action::Drag { dx: 5.0, dy: 6.0 }, "drag"),
        (Action::Wheel { dx: 0.0, dy: 9.0 }, "wheel"),
    ] {
        let need = render_need(&subject, &step(vec![action], None), &[]);
        assert_eq!(need.level, RenderLevel::L1, "{label} 应需要布局");
        assert!(has(&need, &ElevationReason::RL1b { action: label.to_string() }));
    }
    for action in [
        Action::Navigate { url: "https://qa.example.test/x".to_string() },
        Action::Type { text: "输入不升级".to_string() },
        Action::Extract { template: "文字".to_string() },
    ] {
        assert_eq!(render_need(&subject, &step(vec![action], None), &[]).level, RenderLevel::L0);
    }
}

#[test]
fn 字段级几何需求传播为一级而普通模板不升级() {
    let subject = task("模板字段", PrincipalId::HUMAN, ElevationPolicy::Auto);
    let template = ExtractTemplate {
        schema: "QA尺寸规则".to_string(),
        requires_geometry: false,
        fields: vec![TemplateField {
            name: "按钮宽度".to_string(),
            selector: Some("button".to_string()),
            requires_geometry: true,
        }],
    };
    let need = render_need(&subject, &step(Vec::new(), Some(template)), &[]);
    assert_eq!(need.level, RenderLevel::L1);
    assert!(has(&need, &ElevationReason::RL1c { field: "按钮宽度".to_string() }));
    assert_eq!(
        render_need(&subject, &step(Vec::new(), Some(text_template("QA普通规则"))), &[]),
        RenderNeed { level: RenderLevel::L0, reasons: Vec::new() }
    );
}

#[test]
fn 显式布局请求升级而样式读取不升级() {
    let subject = task("布局请求", PrincipalId::HUMAN, ElevationPolicy::Auto);
    let need = render_need(&subject, &step(vec![call("layout.get")], None), &[]);
    assert_eq!(need.level, RenderLevel::L1);
    assert!(has(&need, &ElevationReason::RL1d));
    let negative = render_need(&subject, &step(vec![call("getComputedStyle")], None), &[]);
    assert_eq!(negative.level, RenderLevel::L0);
}

#[test]
fn 滚动单列升级而等待不升级() {
    let subject = task("滚动检查", PrincipalId::HUMAN, ElevationPolicy::Auto);
    let need = render_need(
        &subject,
        &step(vec![Action::Scroll { dx: 0.0, dy: -120.0 }], None),
        &[],
    );
    assert_eq!(need.level, RenderLevel::L1);
    assert!(has(&need, &ElevationReason::RL1e));
    assert_eq!(
        render_need(&subject, &step(vec![Action::Wait { ms: 0 }], None), &[]).level,
        RenderLevel::L0
    );
}

#[test]
fn 截图与视觉断言升到绘制级而普通接口不升级() {
    let subject = task("截图检查", PrincipalId::HUMAN, ElevationPolicy::Auto);
    for (action, api) in [
        (Action::Screenshot, "screenshot"),
        (call("assert.visual"), "assert.visual"),
        (call("export.image"), "export.image"),
    ] {
        let need = render_need(&subject, &step(vec![action], None), &[]);
        assert_eq!(need.level, RenderLevel::L2, "{api} 应升到绘制级");
        assert!(has(&need, &ElevationReason::RL2a { api: api.to_string() }));
    }
    assert_eq!(render_need(&subject, &step(vec![call("fetch")], None), &[]).level, RenderLevel::L0);
}

#[test]
fn 媒介选择器在需要视觉理解时升级否则不升级() {
    let seer = task("视觉识别航班图", PrincipalId::HUMAN, ElevationPolicy::Auto);
    let template = ExtractTemplate {
        schema: "QA图表".to_string(),
        requires_geometry: false,
        fields: vec![TemplateField {
            name: "画布摘要".to_string(),
            selector: Some("canvas#qa-chart".to_string()),
            requires_geometry: false,
        }],
    };
    let positive = render_need(&seer, &step(Vec::new(), Some(template.clone())), &[]);
    assert_eq!(positive.level, RenderLevel::L2);
    assert!(positive.reasons.iter().any(|reason| matches!(
        reason,
        ElevationReason::RL2b { selector, medium } if selector == "canvas#qa-chart" && medium == "screen"
    )));

    let reader = task("普通文字提取", PrincipalId::HUMAN, ElevationPolicy::Auto);
    assert_eq!(render_need(&reader, &step(Vec::new(), Some(template)), &[]).level, RenderLevel::L0);
    let plain = text_template("QA普通规则");
    assert_eq!(render_need(&seer, &step(Vec::new(), Some(plain)), &[]).level, RenderLevel::L0);
}

#[test]
fn 人工智能主体看页面按绘制级而人看页面按截图原因() {
    let ai = PrincipalId::new(404);
    let agent = task("代理巡检", ai, ElevationPolicy::Auto);
    let need = render_need(&agent, &step(vec![Action::Look], None), &[]);
    assert_eq!(need.level, RenderLevel::L2);
    assert!(has(&need, &ElevationReason::RL2c));

    let human = task("人工巡检", PrincipalId::HUMAN, ElevationPolicy::Auto);
    let human_need = render_need(&human, &step(vec![Action::Look], None), &[]);
    assert_eq!(human_need.level, RenderLevel::L2);
    assert!(has(&human_need, &ElevationReason::RL2a { api: "look".to_string() }));
    assert!(!has(&human_need, &ElevationReason::RL2c));
}

#[test]
fn 拒绝策略保留原因但级别归零且原因文案为中文() {
    let subject = task("禁止升级", PrincipalId::HUMAN, ElevationPolicy::Deny);
    let need = render_need(&subject, &step(vec![call("scrollHeight"), Action::Screenshot], None), &[]);
    assert_eq!(need.level, RenderLevel::L0, "Deny 下不得返回升级级别");
    assert!(!need.reasons.is_empty(), "被拒原因必须保留供时间线记录");
    assert!(need.reasons.iter().any(|reason| matches!(reason, ElevationReason::RL2a { .. })));
    for reason in &need.reasons {
        let label = zl_task::render_need::reason_label(reason);
        assert!(label.chars().any(|ch| ch.is_ascii() == false), "原因必须是可读中文：{label}");
        assert!(!label.contains("ElevationReason"), "不得裸抛枚举名：{label}");
    }
}

#[test]
fn 连续升级达到阈值只建议不自动改模式() {
    let mut subject = task("连续升级", PrincipalId::HUMAN, ElevationPolicy::Auto);
    let need = render_need(&subject, &step(vec![call("offsetTop")], None), &[]);
    subject.consecutive_elevations = 4;
    assert!(!should_suggest_headless(&subject, &need));
    subject.consecutive_elevations = 5;
    assert!(should_suggest_headless(&subject, &need), "第五次连续升级应给建议");
    assert_eq!(subject.mode, Mode::Semantic, "建议事件不得自动改模式");
    let denied = RenderNeed { level: RenderLevel::L0, reasons: need.reasons.clone() };
    assert!(!should_suggest_headless(&subject, &denied));
}
