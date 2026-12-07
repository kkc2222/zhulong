//! H05 / E-A1 / E-A2 / E-A3 / D-34 桥接验收：任务挂提取器后语义步末执行
//! 提取，输出并入 extras 并标注来源；越权/超限降级为时间线事件；Task 级
//! 用量折算（工程师自造向量，不占 `qa_m8_` 前缀）。

#![forbid(unsafe_code)]

use std::sync::Arc;

use zl_json::Value;
use zl_kernel::{FixedClock, Kernel, KernelConfig, TaskId, TaskSpec, wasm_bridge};
use zl_principal::PrincipalId;
use zl_task::extractor::ExtractorBinding;
use zl_task::{Action, Mode, Step, TimelineKind};

const PLAIN: &str = "<html><head><title>提取用例</title></head><body><main><h1>今日要闻</h1><p>这是一段足够长的正文内容，用来验证语义提取不会白做布局与绘制。</p></main></body></html>";

/// 夹具位于 zl-wasm 的测试目录（D-41 字节只入库一份）。
fn fixture(name: &str) -> String {
    let mut path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    path.push("..");
    path.push("zl-wasm");
    path.push("tests");
    path.push("fixtures");
    path.push(name);
    path.to_string_lossy().into_owned()
}

fn binding(name: &str, version: &str, wasm: &str, schema: &str) -> ExtractorBinding {
    ExtractorBinding {
        name: name.to_string(),
        version: version.to_string(),
        wasm_path: fixture(wasm),
        schema_name: schema.to_string(),
    }
}

fn kernel() -> Kernel {
    Kernel::with_config_and_clock(
        KernelConfig::default(),
        Arc::new(FixedClock::new(2_030_000_000)),
    )
}

fn semantic_task(kernel: &mut Kernel, name: &str) -> TaskId {
    kernel
        .create_task(
            PrincipalId::HUMAN,
            TaskSpec { name: name.to_string(), mode: Mode::Semantic, ..TaskSpec::default() },
        )
        .expect("人主体应当能创建语义任务")
}

fn run_one_step(kernel: &mut Kernel, id: TaskId) {
    kernel.submit_task(PrincipalId::HUMAN, id).expect("提交应当成功");
    kernel
        .run_step(
            PrincipalId::HUMAN,
            id,
            Step { seq: 1, actions: vec![Action::Wait { ms: 0 }], template: None },
        )
        .expect("语义步应当成功");
}

fn events_of(kernel: &Kernel, id: TaskId, category: &str) -> Vec<Value> {
    kernel
        .task(id)
        .unwrap()
        .task
        .timeline
        .events()
        .iter()
        .filter(|event| event.kind == TimelineKind::NetEvent)
        .filter(|event| {
            event.data.get("category").and_then(Value::as_str) == Some(category)
        })
        .map(|event| event.data.clone())
        .collect()
}

#[test]
fn 提取输出并入快照并标注_wasm_来源() {
    let mut kernel = kernel();
    let id = semantic_task(&mut kernel, "挂提取器");
    let doc = kernel
        .attach_document(PrincipalId::HUMAN, id, "https://example.test/wasm", PLAIN.as_bytes())
        .expect("应当能挂载文档");
    let binding = binding("fare-rules", "1.0.0", "fare_rules.wasm", "fare_rules");
    wasm_bridge::mount_extractor(&mut kernel, id, binding).expect("合法挂载应当成功");
    run_one_step(&mut kernel, id);

    // E-A1：extras 里出现 wasm 来源的记录，extractor = "wasm:<组件名>"。
    let snapshot = kernel.semantic_snapshot(id, doc).expect("应当有语义快照");
    let wasm_records: Vec<&zl_semantic::ExtraRecord> = snapshot
        .extras
        .iter()
        .filter(|record| record.schema == "fare_rules")
        .collect();
    assert!(!wasm_records.is_empty(), "应当有 fare_rules 提取记录");
    for record in &wasm_records {
        assert_eq!(record.source.extractor, "wasm:fare-rules", "E-A1 来源标注");
        assert_eq!(record.source.extractor_version, "1.0.0", "组件版本");
        assert_eq!(record.source.task_id, id);
        // 未标注节点时用文档根定位（E-A1）。
        assert_eq!(record.node.doc, doc);
    }
    // 成功提取写 wasm_extract 事件（携带组件级计量读数，E-A3）。
    let events = events_of(&kernel, id, "wasm_extract");
    assert_eq!(events.len(), 1, "实际：{events:?}");
    assert_eq!(events[0].get("ok").and_then(Value::as_bool), Some(true));
    assert!(events[0].get("fuel_consumed").and_then(Value::as_i64).unwrap_or(0) > 0);
}

#[test]
fn 越权导入组件提取失败并写_wasm_denied_事件() {
    let mut kernel = kernel();
    let id = semantic_task(&mut kernel, "越权组件");
    kernel
        .attach_document(PrincipalId::HUMAN, id, "https://example.test/overreach", PLAIN.as_bytes())
        .expect("应当能挂载文档");
    // overreach 夹具导入 kb/kb_read：加载期拒绝（E-A2）。
    let binding = binding("overreach", "1.0.0", "overreach.wasm", "fare_rules");
    wasm_bridge::mount_extractor(&mut kernel, id, binding).expect("挂载本身合法（校验在提取期）");
    run_one_step(&mut kernel, id);

    let events = events_of(&kernel, id, "wasm_denied");
    assert_eq!(events.len(), 1, "应当有一条 wasm_denied：{events:?}");
    assert_eq!(events[0].get("ok").and_then(Value::as_bool), Some(false));
    let reason = events[0].get("reason").and_then(Value::as_str).unwrap_or("");
    assert!(reason.contains("kb_read"), "拒绝原因应定位到导入项：{reason}");
    // D-34：提取失败不影响任务本身——任务仍在正常状态推进。
    assert!(kernel.task(id).is_some());
}

#[test]
fn 输出校验失败归_wasm_extract_不再误记_wasm_denied() {
    let mut kernel = kernel();
    let id = semantic_task(&mut kernel, "伪造输出长度");
    kernel
        .attach_document(PrincipalId::HUMAN, id, "https://example.test/bad-output", PLAIN.as_bytes())
        .expect("应当能挂载文档");
    // 夹具伪造 out_len = u32::MAX：宿主越界校验拒绝，属提取输出校验失败。
    let binding = binding("evil-out-len", "1.0.0", "qa_evil_out_len.wasm", "fare_rules");
    wasm_bridge::mount_extractor(&mut kernel, id, binding).expect("挂载应当成功");
    run_one_step(&mut kernel, id);

    assert!(
        events_of(&kernel, id, "wasm_denied").is_empty(),
        "wasm_denied 只承载越权授权拒绝，不得混入输出校验失败"
    );
    let events = events_of(&kernel, id, "wasm_extract");
    assert_eq!(events.len(), 1, "实际：{events:?}");
    assert_eq!(events[0].get("ok").and_then(Value::as_bool), Some(false));
    let reason = events[0].get("reason").and_then(Value::as_str).unwrap_or("");
    assert!(reason.contains("越界"), "拒绝原因应指向输出越界：{reason}");
}

#[test]
fn 死循环组件_fuel_耗尽写_wasm_meter_且任务不失败() {
    let mut kernel = kernel();
    let id = semantic_task(&mut kernel, "死循环组件");
    kernel
        .attach_document(PrincipalId::HUMAN, id, "https://example.test/trap", PLAIN.as_bytes())
        .expect("应当能挂载文档");
    let binding = binding("trap", "1.0.0", "trap.wasm", "fare_rules");
    wasm_bridge::mount_extractor(&mut kernel, id, binding).expect("挂载应当成功");
    run_one_step(&mut kernel, id);

    let events = events_of(&kernel, id, "wasm_meter");
    assert_eq!(events.len(), 1, "应当有一条 wasm_meter：{events:?}");
    let reason = events[0].get("reason").and_then(Value::as_str).unwrap_or("");
    assert!(reason.contains("fuel"), "应当指出 fuel 耗尽：{reason}");
    // §5.10：超限事件必须带「超限项 + 消耗值」，失败路径不能记 0。
    assert!(
        events[0].get("fuel_consumed").and_then(Value::as_i64).unwrap_or(0) > 0,
        "fuel 烧干事件应带非零消耗值：{events:?}"
    );
    // D-34：组件级超限不必然失败任务——快照照常产出（其余分组不受影响）。
    let events_extract = events_of(&kernel, id, "SemanticExtract");
    assert_eq!(events_extract.len(), 1, "语义快照事件照常");
}

#[test]
fn 记录_schema_不合规整批拒绝并写_wasm_extract_失败事件() {
    let mut kernel = kernel();
    let id = semantic_task(&mut kernel, "schema 不合");
    kernel
        .attach_document(PrincipalId::HUMAN, id, "https://example.test/schema", PLAIN.as_bytes())
        .expect("应当能挂载文档");
    // fare_rules 夹具输出 schema = "fare_rules"；挂载声明不一致 → 整批拒绝。
    let binding = binding("fare-rules", "1.0.0", "fare_rules.wasm", "fare_other");
    wasm_bridge::mount_extractor(&mut kernel, id, binding).expect("挂载应当成功");
    run_one_step(&mut kernel, id);

    let events = events_of(&kernel, id, "wasm_extract");
    assert_eq!(events.len(), 1, "实际：{events:?}");
    assert_eq!(events[0].get("ok").and_then(Value::as_bool), Some(false));
    let reason = events[0].get("reason").and_then(Value::as_str).unwrap_or("");
    assert!(reason.contains("整批拒绝"), "应当说明整批拒绝：{reason}");
}

#[test]
fn task_级用量折算进_usage() {
    let mut kernel = kernel();
    let id = semantic_task(&mut kernel, "用量折算");
    kernel
        .attach_document(PrincipalId::HUMAN, id, "https://example.test/usage", PLAIN.as_bytes())
        .expect("应当能挂载文档");
    let binding = binding("fare-rules", "1.0.0", "fare_rules.wasm", "fare_rules");
    wasm_bridge::mount_extractor(&mut kernel, id, binding).expect("挂载应当成功");
    let before = kernel.task(id).unwrap().task.usage.clone();
    run_one_step(&mut kernel, id);
    let after = kernel.task(id).unwrap().task.usage;

    // E-A3：CPU / 墙钟累加；内存峰值口径取 max。
    assert!(after.wall_time >= before.wall_time, "墙钟应当累加");
    assert!(
        after.memory_bytes > 0,
        "组件线性内存峰值应当计入用量；实际 {after:?}"
    );
}

#[test]
fn 挂载校验拒绝空名与缺失组件字节() {
    let mut kernel = kernel();
    let id = semantic_task(&mut kernel, "挂载校验");
    let bad = binding("", "1.0.0", "fare_rules.wasm", "fare_rules");
    assert!(wasm_bridge::mount_extractor(&mut kernel, id, bad).is_err(), "空组件名应当被拒");
    let bad = binding("fare-rules", "1.0.0", "不存在的组件.wasm", "fare_rules");
    let error = wasm_bridge::mount_extractor(&mut kernel, id, bad)
        .err()
        .expect("缺失字节应当被拒");
    assert!(error.to_string().contains("组件字节不存在"), "实际：{error}");
}
