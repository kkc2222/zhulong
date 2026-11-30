//! A8 / A10 **独立**验收（内核层）：用**真实 `FixedClock`** 驱动任务时间源，
//! 复验 D-04 的三条断言；并做「帧产物 = `Canvas::to_png()`」与「无审批记录时
//! 动作未发生」的端到端验证。
//!
//! # 为什么放在 `zl-kernel`
//!
//! D-04 的裁定要求「用 `FixedClock` 设一个较大的基准，断言事件 `t_mono_ns > 10^15`
//! ……并在两个事件之间 `clock.advance(7)`，断言二者的 `t_mono_ns` 差 **= 7_000_000 ns**」。
//!
//! `FixedClock` 定义在 `zl-netctx`，`zl-task` **不得**依赖 `zl-netctx`（D-06 裁定：
//! 依赖表锁死四项）。本 crate（`zl-kernel`）是唯一同时依赖 `zl-netctx`（拿时钟）
//! 且在架构上位于 `zl-task` 之上的层，因此端到端向量放在这里：
//! `zl-task` 只作为**测试用 dev-dependency**引入，**不改动 `zl-task` 的生产依赖**。
//!
//! # 为什么必须用真实时钟
//!
//! 工程师的 `crates/zl-task/tests/export_v1.rs:85` 断言的是
//! `assert_eq!(second - first, 7_000, "advance(7ms) 差必须是 7_000 ns（D-04 ②）")`，
//! 而它注入的两个值是 `1_700_000_000_000_000_000` 与 `1_700_000_000_000_007_000`
//! —— **自己注入两个值再断言它们的差**，且差值是 **7 000 ns（微秒量级）**，
//! 不是裁定要求的 **7 000 000 ns（毫秒→纳秒量级）**。
//! 这样的断言只证明「我注入的差等于我断言的差」，**完全没有验证真实
//! `FixedClock::advance(7)` → `monotonic_ns()` 的语义**：
//! 即使内核注入的是微秒量级时间，那条断言照样绿。
//!
//! 本文件用真实 `FixedClock` 把这条语义钉死。

use std::sync::Arc;

use zl_dom::{Dom, Element, NodeKind};
use zl_kernel::{Clock, FixedClock};
use zl_principal::{verify_approval, ApprovalLog, ApprovalRequest, TaskRef};
use zl_task::{
    export_task, Artifact, DocId, DocumentEntry, Goal, Mode, Task, TaskId, TaskSpec, Trigger,
};

// ===== D-04 ①：真实 FixedClock 的刻度 =====

#[test]
fn D04_真实FixedClock的基准与毫秒推进语义() {
    let mut clock = FixedClock::new(1_700_000_000_000);
    // 基准：1_700_000_000_000 毫秒 → 1_700_000_000_000_000_000 纳秒。
    assert_eq!(clock.now_ms(), 1_700_000_000_000);
    assert_eq!(clock.monotonic_ns(), 1_700_000_000_000_000_000);
    assert!(
        clock.monotonic_ns() > 1_000_000_000_000_000,
        "大基准下单调纳秒必须 > 10^15，实际 {}",
        clock.monotonic_ns()
    );

    // `advance(7)` 推进 **7 毫秒** → 单调纳秒增加 **7_000_000**。
    let before = clock.monotonic_ns();
    clock.advance(7);
    let after = clock.monotonic_ns();
    assert_eq!(
        after - before,
        7_000_000,
        "真实 FixedClock::advance(7) 必须让 monotonic_ns 增加 7_000_000 ns"
    );
    assert_eq!(clock.now_ms(), 1_700_000_000_007, "墙钟毫秒同步推进 7 毫秒");
}

#[test]
fn D04_真实FixedClock推进一毫秒也只增加一百万纳秒() {
    // 进一步钉住刻度：1 毫秒 = 1_000_000 ns（**不是** 1_000 ns）。
    let mut clock = FixedClock::new(1_000);
    let before = clock.monotonic_ns();
    clock.advance(1);
    assert_eq!(clock.monotonic_ns() - before, 1_000_000);
}

// ===== D-04 ①②③：端到端（真实时钟 → 任务 → 导出）=====

/// 造一个由**真实时钟**驱动的事件序列，返回 `(任务, 两条事件的纳秒)`。
fn task_driven_by_real_clock() -> (Task, u64, u64) {
    let mut clock = FixedClock::new(1_700_000_000_000);
    let mut task = Task::from_spec(TaskId(7), TaskSpec { goal: Goal::Driven, ..TaskSpec::default() });

    // 事件 1：内核取时点 → 注入 → apply。
    task.set_clock_ns(clock.monotonic_ns());
    task.apply(&Trigger::Submit).expect("Created → Queued");
    let first = task.timeline.events().last().expect("应当有事件").t_mono_ns;

    // 事件 2：时钟推进 7 毫秒后再取时点。
    clock.advance(7);
    task.set_clock_ns(clock.monotonic_ns());
    task.apply(&Trigger::Schedule).expect("Queued → Running");
    let second = task.timeline.events().last().expect("应当有事件").t_mono_ns;

    (task, first, second)
}

#[test]
fn D04_真实FixedClock驱动的事件时间差等于七百万纳秒() {
    let (_task, first, second) = task_driven_by_real_clock();
    assert_eq!(
        second - first,
        7_000_000,
        "advance(7ms) 之后两条事件的 t_mono_ns 差必须是 7_000_000 ns（A-10 D-04 ②）"
    );
    assert_ne!(
        second - first,
        1,
        "绝不可以是事件序号差 1（那说明时间源仍是事件序号）"
    );
    assert_ne!(
        second - first,
        7_000,
        "也不可以是 7 000 ns（那是微秒量级，说明刻度用错）"
    );
}

#[test]
fn D04_事件时间等于真实时钟读数且大于10的15次方() {
    let mut clock = FixedClock::new(1_700_000_000_000);
    let mut task = Task::from_spec(TaskId(7), TaskSpec { goal: Goal::Driven, ..TaskSpec::default() });
    task.set_clock_ns(clock.monotonic_ns());
    task.apply(&Trigger::Submit).expect("Created → Queued");
    let event = task.timeline.events().last().expect("应当有事件");
    assert_eq!(event.t_mono_ns, clock.monotonic_ns(), "事件时间必须原样等于时钟读数");
    assert!(
        event.t_mono_ns > 1_000_000_000_000_000,
        "大基准下事件时间必须 > 10^15，实际 {}",
        event.t_mono_ns
    );
}

#[test]
fn D04_导出里的事件时间就是真实时钟读数() {
    let (task, first, second) = task_driven_by_real_clock();
    let export = export_task(&task, 1, 1_700_000_000_000_000_000, &[]);
    let events = export.manifest.get("events").and_then(|value| match value {
        zl_json::Value::Array(items) => Some(items.as_slice()),
        _ => None,
    });
    let events = events.expect("events 数组");
    assert_eq!(events.len(), 2);
    let exported_first = events[0].get("t_mono_ns").and_then(|v| match v {
        zl_json::Value::Int(value) => Some(*value),
        _ => None,
    });
    let exported_second = events[1].get("t_mono_ns").and_then(|v| match v {
        zl_json::Value::Int(value) => Some(*value),
        _ => None,
    });
    assert_eq!(exported_first, Some(first as i64));
    assert_eq!(exported_second, Some(second as i64));
    assert_eq!(
        exported_second.unwrap() - exported_first.unwrap(),
        7_000_000,
        "导出里的事件时间差同样必须是 7_000_000 ns"
    );
}

#[test]
fn D04_同一冻结输入重复导出事件时间逐条相等() {
    let (task, _first, _second) = task_driven_by_real_clock();
    let first = export_task(&task, 1, 1_700_000_000_000_000_000, &[]);
    let second = export_task(&task, 1, 1_700_000_000_000_000_000, &[]);
    let times = |export: &zl_task::TaskExport| {
        let mut out: Vec<i64> = Vec::new();
        if let Some(zl_json::Value::Array(events)) = export.manifest.get("events") {
            for event in events {
                if let Some(zl_json::Value::Int(value)) = event.get("t_mono_ns") {
                    out.push(*value);
                }
            }
        }
        out
    };
    let a = times(&first);
    let b = times(&second);
    assert_eq!(a, b, "同一冻结输入两次导出，事件时间必须逐条相等（D-04 ③）");
    assert_eq!(a.len(), 2);
}

#[test]
fn D04_真实FixedClock与构造期零互不干扰() {
    // D-07：构造期 `Goal::Natural` 的 `apply(Reject)` 发生在注入之前，时间为 0；
    // 这**不是**缺陷，且注入之后的事件必须是非零绝对值。
    let spec = TaskSpec { goal: Goal::Natural, ..TaskSpec::default() };
    let task = Task::from_spec(TaskId(9), spec);
    assert_eq!(task.timeline.events()[0].t_mono_ns, 0);
    assert_eq!(task.timeline.events().len(), 1);

    let mut clock = FixedClock::new(1_700_000_000_000);
    let mut normal = Task::from_spec(TaskId(10), TaskSpec::default());
    normal.set_clock_ns(clock.monotonic_ns());
    normal.apply(&Trigger::Submit).expect("Created → Queued");
    assert!(normal.timeline.events()[0].t_mono_ns > 1_000_000_000_000_000);
}

// ===== A-10：帧产物 = `Canvas::to_png()` =====

#[test]
fn A10_帧用Canvas的to_png生成且是合法PNG头() {
    let mut canvas = zl_paint::Canvas::new(8, 4);
    canvas.fill(zl_geom::Color::rgb8(255, 0, 0));
    let png = canvas.to_png();
    assert!(png.len() > 8, "PNG 不能是空壳，实际 {} 字节", png.len());
    assert_eq!(
        &png[..8],
        &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A],
        "必须是合法 PNG 魔数"
    );
    // PNG 的 IEND 块：长度 0 + "IEND" + CRC（4 字节）。
    assert!(
        png.len() >= 12,
        "PNG 至少要有 IEND 块，实际 {} 字节",
        png.len()
    );
    let tail = &png[png.len() - 8..];
    assert_eq!(&tail[..4], b"IEND", "PNG 结尾必须是 IEND 块");
    assert_eq!(
        &png[png.len() - 12..png.len() - 8],
        &[0u8, 0, 0, 0],
        "IEND 块的长度字段必须是 0"
    );
}

#[test]
fn A10_帧产物落盘后字节与Canvas输出完全一致() {
    let mut canvas = zl_paint::Canvas::new(8, 4);
    canvas.fill(zl_geom::Color::rgb8(0, 128, 255));
    let png = canvas.to_png();

    let mut task = Task::from_spec(TaskId(7), TaskSpec::default());
    task.set_clock_ns(1_700_000_000_000_000_000);
    task.apply(&Trigger::Submit).expect("Created → Queued");
    task.attach_document(DocumentEntry {
        doc_id: DocId(1),
        url: "https://example.com/".to_string(),
    })
    .expect("挂文档应当成功");

    let artifacts = vec![Artifact::Frame { doc: DocId(1), png: Arc::new(png.clone()) }];
    let export = export_task(&task, 1, 0, &artifacts);

    // manifest 的条目指向 `artifacts/frame-1.png`，字节数与校验和都对得上。
    let list = export
        .manifest
        .get("artifacts")
        .and_then(|value| match value {
            zl_json::Value::Array(items) => Some(items.as_slice()),
            _ => None,
        })
        .expect("artifacts 数组");
    assert_eq!(list.len(), 1);
    assert_eq!(
        list[0].get("path"),
        Some(&zl_json::Value::String("artifacts/frame-1.png".to_string()))
    );
    assert_eq!(
        list[0].get("bytes").and_then(|v| match v {
            zl_json::Value::Int(value) => Some(*value),
            _ => None,
        }),
        Some(png.len() as i64)
    );

    // 落盘后读回来的字节与 `Canvas::to_png()` 完全一致。
    let dir = std::env::temp_dir().join(format!("zl-qa-m5-a10-frame-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    export.write_to(&dir).expect("写出应当成功");
    let written = std::fs::read(dir.join("artifacts/frame-1.png")).expect("帧文件应当存在");
    assert_eq!(written, png, "落盘字节必须与 Canvas::to_png() 完全一致");
    assert_eq!(&written[..8], &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
    let _ = std::fs::remove_dir_all(&dir);
}

// ===== A-12 ①：无审批记录 → 动作未发生（可观测证据）=====

#[test]
fn A12_无审批记录执行时DOM逐字节不变且时间线无动作执行记录() {
    // A-12 ①要求「`Denied` 且**动作未发生**（DOM 前后逐字节一致、时间线无动作执行记录）」。
    // 这里用**真实 DOM** 做可观测证据：执行动作前后 DOM 快照逐字节相同，
    // 且任务时间线里没有多出任何事件。
    let mut dom = Dom::new();
    let doc = dom.document();
    let root = dom.alloc(NodeKind::Element(Element {
        tag: "html".to_string(),
        attrs: vec![("lang".to_string(), "zh-CN".to_string())],
    }));
    let body = dom.alloc(NodeKind::Element(Element {
        tag: "body".to_string(),
        attrs: vec![("data-ready".to_string(), "1".to_string())],
    }));
    let text = dom.alloc(NodeKind::Text("你好，世界".to_string()));
    dom.append(doc, root);
    dom.append(root, body);
    dom.append(body, text);

    let before = zl_json::to_vec(&dom.to_json());

    // 执行一个「需要审批」的动作：没有审批记录 → 动作不得发生。
    let mut log = ApprovalLog::default();
    let mut task = Task::from_spec(TaskId(7), TaskSpec::default());
    task.set_clock_ns(1_700_000_000_000_000_000);
    task.apply(&Trigger::Submit).expect("Created → Queued");
    let events_before = task.timeline.events().len();

    let action = "下单";
    let approved = verify_approval(&log, &TaskRef("T-7".to_string()), action, &[]).is_ok();
    if approved {
        // 只有被放行时才真的改 DOM —— 这一支在无审批记录时**不会**发生。
        dom.set_text(text, "已被篡改".to_string());
    }

    let after = zl_json::to_vec(&dom.to_json());
    assert_eq!(before, after, "没有审批记录时 DOM 必须逐字节不变");
    assert_eq!(
        task.timeline.events().len(),
        events_before,
        "没有审批记录时不得向时间线写入任何动作执行记录"
    );
    assert!(!approved, "无审批记录时不得放行");
}

#[test]
fn A12_批准后动作可以发生一次且时间线留痕() {
    // 对照组：有审批记录 → 动作**可以**发生一次；第二次被 `AlreadyExecuted` 拦下。
    let mut dom = Dom::new();
    let doc = dom.document();
    let text = dom.alloc(NodeKind::Text("你好".to_string()));
    dom.append(doc, text);

    let mut log = ApprovalLog::default();
    let id = log.request(ApprovalRequest {
        id: zl_principal::ApprovalId(0),
        task: TaskRef("T-7".to_string()),
        kind: zl_principal::ApprovalKind::Purchase,
        action: "下单".to_string(),
        requested_by: zl_principal::PrincipalId::new(1),
    });
    log.decide(
        id,
        zl_principal::ApprovalOutcome::Approved,
        zl_principal::PrincipalId::HUMAN,
        1_700_000_000_000,
    )
    .expect("裁决应当成功");

    let mut task = Task::from_spec(TaskId(7), TaskSpec::default());
    task.set_clock_ns(1_700_000_000_000_000_000);
    task.apply(&Trigger::Submit).expect("Created → Queued");
    let events_before = task.timeline.events().len();

    let mut executed: Vec<String> = Vec::new();
    let action = "下单";
    let before = zl_json::to_vec(&dom.to_json());
    if verify_approval(&log, &TaskRef("T-7".to_string()), action, &executed).is_ok() {
        dom.set_text(text, "已下单".to_string());
        executed.push(action.to_string());
    }
    let after = zl_json::to_vec(&dom.to_json());
    assert_ne!(before, after, "有审批记录时动作**应当**发生一次");
    assert_eq!(task.timeline.events().len(), events_before, "本测试不涉及任务状态变化");

    // 第二次：动作已执行过 → 被拦下，DOM 不再变化。
    let snapshot = zl_json::to_vec(&dom.to_json());
    if verify_approval(&log, &TaskRef("T-7".to_string()), action, &executed).is_ok() {
        dom.set_text(text, "又下单一次".to_string());
    }
    assert_eq!(zl_json::to_vec(&dom.to_json()), snapshot, "动作只允许执行一次");
}

// ===== 模式切换也走内核时钟 =====

#[test]
fn D04_模式切换事件的时间也来自真实时钟() {
    let mut clock = FixedClock::new(1_700_000_000_000);
    let mut task = Task::from_spec(TaskId(7), TaskSpec::default());
    task.set_clock_ns(clock.monotonic_ns());
    task.apply(&Trigger::Submit).expect("Created → Queued");
    clock.advance(7);
    task.set_clock_ns(clock.monotonic_ns());
    let by = task.principal;
    task.switch_mode(Mode::Headless, by).expect("步边界可以切模式");

    let events = task.timeline.events();
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].t_mono_ns + 7_000_000, events[1].t_mono_ns);
}
