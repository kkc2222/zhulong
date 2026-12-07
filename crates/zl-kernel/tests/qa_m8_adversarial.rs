//! QA 独立对抗向量（H05 桥接层 / E-A1 / E-A2 / E-A3 / D-34）：全部夹具为
//! QA 自有 `qa_*.wasm` 字节，验证桥接层的降级语义——提取失败不影响任务、
//! 不影响快照其余分组；事件 category 走数据体（C5/D-18）；Task 级用量折算。

#![forbid(unsafe_code)]

use std::sync::Arc;

use zl_json::Value;
use zl_kernel::{wasm_bridge, FixedClock, Kernel, KernelConfig, TaskId, TaskSpec};
use zl_principal::PrincipalId;
use zl_task::extractor::ExtractorBinding;
use zl_task::{Action, Mode, Step, TaskState, TimelineKind};

const PLAIN: &str = "<html><head><title>QA 对抗页</title></head><body><article><h2>对抗标题</h2><p>足够长的正文内容，保证语义提取有料可提，覆盖布局与绘制的真实路径。</p></article></body></html>";

/// QA 夹具位于 zl-wasm 的测试目录（字节只入库一份）。
fn fixture(name: &str) -> String {
    let mut path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    path.push("..");
    path.push("zl-wasm");
    path.push("tests");
    path.push("fixtures");
    path.push(name);
    path.to_string_lossy().into_owned()
}

fn binding(wasm: &str, schema: &str) -> ExtractorBinding {
    ExtractorBinding {
        name: "qa-vector".to_string(),
        version: "0.9.9".to_string(),
        wasm_path: fixture(wasm),
        schema_name: schema.to_string(),
    }
}

fn kernel() -> Kernel {
    Kernel::with_config_and_clock(KernelConfig::default(), Arc::new(FixedClock::new(4_711_000_000)))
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
        .run_step(PrincipalId::HUMAN, id, Step { seq: 1, actions: vec![Action::Wait { ms: 0 }], template: None })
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
        .filter(|event| event.data.get("category").and_then(Value::as_str) == Some(category))
        .map(|event| event.data.clone())
        .collect()
}

fn event_int(event: &Value, key: &str) -> i64 {
    event.get(key).and_then(Value::as_i64).unwrap_or(0)
}

#[test]
fn qa_正例组件经桥接并入_extras_且来源标注完整() {
    let mut kernel = kernel();
    let id = semantic_task(&mut kernel, "QA 正例");
    let doc = kernel
        .attach_document(PrincipalId::HUMAN, id, "https://qa.example.test/probe", PLAIN.as_bytes())
        .expect("应当能挂载文档");
    wasm_bridge::mount_extractor(&mut kernel, id, binding("qa_probe.wasm", "qa_probe"))
        .expect("正例挂载应当成功");
    run_one_step(&mut kernel, id);

    let snapshot = kernel.semantic_snapshot(id, doc).expect("应当有语义快照");
    let mine: Vec<&zl_semantic::ExtraRecord> =
        snapshot.extras.iter().filter(|r| r.schema == "qa_probe").collect();
    assert!(!mine.is_empty(), "extras 应有 qa_probe 记录");
    for record in &mine {
        // E-A1：来源标注可回溯到组件名与版本。
        assert_eq!(record.source.extractor, "wasm:qa-vector");
        assert_eq!(record.source.extractor_version, "0.9.9");
        assert_eq!(record.source.task_id, id);
        assert_eq!(record.node.doc, doc);
    }
    // 成功事件携带组件级计量读数（E-A3 的诚实标注）。
    let events = events_of(&kernel, id, "wasm_extract");
    assert_eq!(events.len(), 1, "实际：{events:?}");
    assert_eq!(events[0].get("ok").and_then(Value::as_bool), Some(true));
    assert!(event_int(&events[0], "fuel_consumed") > 0, "fuel 读数应记录");
    assert!(event_int(&events[0], "memory_bytes") > 0, "内存读数应记录");
}

#[test]
fn qa_越权导入组件写_wasm_denied_事件且携带组件定位() {
    let mut kernel = kernel();
    let id = semantic_task(&mut kernel, "QA 越权导入");
    kernel
        .attach_document(PrincipalId::HUMAN, id, "https://qa.example.test/overreach", PLAIN.as_bytes())
        .expect("应当能挂载文档");
    wasm_bridge::mount_extractor(&mut kernel, id, binding("qa_evil_import_env.wasm", "qa_probe"))
        .expect("挂载本身合法（导入校验在提取期）");
    run_one_step(&mut kernel, id);

    let events = events_of(&kernel, id, "wasm_denied");
    assert_eq!(events.len(), 1, "E-A2：应有一条 wasm_denied：{events:?}");
    assert_eq!(events[0].get("ok").and_then(Value::as_bool), Some(false));
    assert_eq!(events[0].get("component").and_then(Value::as_str), Some("qa-vector"));
    assert_eq!(events[0].get("version").and_then(Value::as_str), Some("0.9.9"));
    let reason = events[0].get("reason").and_then(Value::as_str).unwrap_or("");
    assert!(reason.contains("kb_read"), "拒绝原因应定位到导入项：{reason}");
    // 越权导入属授权拒绝：不得混入提取阶段事件。
    assert!(
        events_of(&kernel, id, "wasm_extract").is_empty(),
        "越权导入应只写 wasm_denied：{events:?}"
    );
    // D-34：加载期拒绝不影响任务——任务仍在正常状态。
    assert_eq!(kernel.task(id).unwrap().state, TaskState::Running);
}

#[test]
fn qa_死循环组件_fuel_烧干写_wasm_meter_任务不失败快照照常() {
    let mut kernel = kernel();
    let id = semantic_task(&mut kernel, "QA 死循环");
    let doc = kernel
        .attach_document(PrincipalId::HUMAN, id, "https://qa.example.test/loop", PLAIN.as_bytes())
        .expect("应当能挂载文档");
    wasm_bridge::mount_extractor(&mut kernel, id, binding("qa_loop2.wasm", "qa_probe"))
        .expect("挂载应当成功");
    run_one_step(&mut kernel, id);

    // D-34 组件级：fuel 超限 → wasm_meter 事件 + 本次提取失败。
    let events = events_of(&kernel, id, "wasm_meter");
    assert_eq!(events.len(), 1, "实际：{events:?}");
    let reason = events[0].get("reason").and_then(Value::as_str).unwrap_or("");
    assert!(reason.contains("fuel"), "应指出 fuel 耗尽：{reason}");
    // 必修 2 独立回归：失败事件的读数必须是 trap 前 last-known，不得为 0。
    assert!(
        event_int(&events[0], "fuel_consumed") > 0,
        "wasm_meter 事件须带非零 fuel 消耗（§5.10）：{:?}",
        events[0]
    );
    // Task 不必然失败：快照其余分组照常产出。
    assert!(kernel.semantic_snapshot(id, doc).is_some(), "语义快照应照常");
    assert_eq!(kernel.task(id).unwrap().state, TaskState::Running, "任务不得失败");
    assert!(
        !events_of(&kernel, id, "SemanticExtract").is_empty(),
        "语义提取事件应照常"
    );
}

#[test]
fn qa_内存膨胀组件写_wasm_meter_且内存峰值折算进_usage() {
    let mut kernel = kernel();
    let id = semantic_task(&mut kernel, "QA 内存膨胀");
    kernel
        .attach_document(PrincipalId::HUMAN, id, "https://qa.example.test/hog", PLAIN.as_bytes())
        .expect("应当能挂载文档");
    wasm_bridge::mount_extractor(&mut kernel, id, binding("qa_memhog.wasm", "qa_probe"))
        .expect("挂载应当成功");
    let before = kernel.task(id).unwrap().task.usage;
    run_one_step(&mut kernel, id);

    let events = events_of(&kernel, id, "wasm_meter");
    assert_eq!(events.len(), 1, "64 MiB 触顶应写 wasm_meter：{events:?}");
    let after = kernel.task(id).unwrap().task.usage;
    // E-A3：失败的提取同样折算 Task 级用量（CPU/墙钟累加）。
    assert!(after.wall_time >= before.wall_time, "墙钟应累加");
    assert_eq!(kernel.task(id).unwrap().state, TaskState::Running, "任务不得失败");
}

#[test]
fn qa_输出_fields_不是对象整批拒绝并写失败事件() {
    let mut kernel = kernel();
    let id = semantic_task(&mut kernel, "QA 坏 fields");
    kernel
        .attach_document(PrincipalId::HUMAN, id, "https://qa.example.test/badfields", PLAIN.as_bytes())
        .expect("应当能挂载文档");
    wasm_bridge::mount_extractor(&mut kernel, id, binding("qa_bad_fields.wasm", "qa_probe"))
        .expect("挂载应当成功");
    run_one_step(&mut kernel, id);

    let events = events_of(&kernel, id, "wasm_extract");
    assert_eq!(events.len(), 1, "实际：{events:?}");
    assert_eq!(events[0].get("ok").and_then(Value::as_bool), Some(false));
    let reason = events[0].get("reason").and_then(Value::as_str).unwrap_or("");
    assert!(reason.contains("fields"), "拒绝原因应指向 fields：{reason}");
    // 整批拒绝：extras 里不应混进任何 qa_probe 记录。
    let snapshot_doc = kernel
        .task(id)
        .unwrap()
        .task
        .documents
        .first()
        .map(|entry| entry.doc_id);
    if let Some(doc) = snapshot_doc {
        let snapshot = kernel.semantic_snapshot(id, doc).expect("应当有快照");
        assert!(
            snapshot.extras.iter().all(|r| r.schema != "qa_probe"),
            "整批拒绝后 extras 不得混入坏记录"
        );
    }
}

#[test]
fn qa_输出不是合法_json_整批拒绝() {
    let mut kernel = kernel();
    let id = semantic_task(&mut kernel, "QA 非法输出");
    kernel
        .attach_document(PrincipalId::HUMAN, id, "https://qa.example.test/garbage", PLAIN.as_bytes())
        .expect("应当能挂载文档");
    wasm_bridge::mount_extractor(&mut kernel, id, binding("qa_not_json.wasm", "qa_probe"))
        .expect("挂载应当成功");
    run_one_step(&mut kernel, id);

    let events = events_of(&kernel, id, "wasm_extract");
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].get("ok").and_then(Value::as_bool), Some(false));
    let reason = events[0].get("reason").and_then(Value::as_str).unwrap_or("");
    assert!(reason.contains("JSON"), "应报输出不是合法 JSON：{reason}");
}

#[test]
fn qa_非UTF8输出归_wasm_extract_且_wasm_denied为零() {
    let mut kernel = kernel();
    let id = semantic_task(&mut kernel, "QA 非法 UTF-8");
    kernel
        .attach_document(PrincipalId::HUMAN, id, "https://qa.example.test/badutf8", PLAIN.as_bytes())
        .expect("应当能挂载文档");
    wasm_bridge::mount_extractor(&mut kernel, id, binding("qa_bad_utf8.wasm", "qa_probe"))
        .expect("挂载应当成功");
    run_one_step(&mut kernel, id);

    let extract = events_of(&kernel, id, "wasm_extract");
    assert_eq!(extract.len(), 1, "输出解码失败应归 wasm_extract：{extract:?}");
    assert_eq!(extract[0].get("ok").and_then(Value::as_bool), Some(false));
    let reason = extract[0].get("reason").and_then(Value::as_str).unwrap_or("");
    assert!(reason.contains("UTF-8"), "拒绝原因应指向输出解码：{reason}");
    // 裁定：wasm_denied 只承载越权授权拒绝，输出校验失败不得占用该类别。
    assert!(
        events_of(&kernel, id, "wasm_denied").is_empty(),
        "非 UTF-8 属提取阶段失败，不是授权拒绝"
    );
    assert_eq!(kernel.task(id).unwrap().state, TaskState::Running);
}

#[test]
fn qa_空输出按失败事件处理且不影响快照() {
    let mut kernel = kernel();
    let id = semantic_task(&mut kernel, "QA 空输出");
    let doc = kernel
        .attach_document(PrincipalId::HUMAN, id, "https://qa.example.test/empty", PLAIN.as_bytes())
        .expect("应当能挂载文档");
    wasm_bridge::mount_extractor(&mut kernel, id, binding("qa_empty_out.wasm", "qa_probe"))
        .expect("挂载应当成功");
    run_one_step(&mut kernel, id);
    // 空串不是合法 records_json：整批拒绝，但快照照常。
    let events = events_of(&kernel, id, "wasm_extract");
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].get("ok").and_then(Value::as_bool), Some(false));
    assert!(kernel.semantic_snapshot(id, doc).is_some(), "快照应照常");
    assert_eq!(kernel.task(id).unwrap().state, TaskState::Running);
}

#[test]
fn qa_挂载校验拒绝非法_schema_名() {
    let mut kernel = kernel();
    let id = semantic_task(&mut kernel, "QA 挂载校验");
    let bad = binding("qa_probe.wasm", "../逃逸");
    let error = wasm_bridge::mount_extractor(&mut kernel, id, bad).unwrap_err();
    assert!(error.to_string().contains("不合法"), "实际：{error}");
}

#[test]
fn qa_正例组件_wall_时间与内存折算进_task_usage() {
    let mut kernel = kernel();
    let id = semantic_task(&mut kernel, "QA 用量折算正例");
    kernel
        .attach_document(PrincipalId::HUMAN, id, "https://qa.example.test/usage", PLAIN.as_bytes())
        .expect("应当能挂载文档");
    wasm_bridge::mount_extractor(&mut kernel, id, binding("qa_probe.wasm", "qa_probe"))
        .expect("挂载应当成功");
    let before = kernel.task(id).unwrap().task.usage;
    run_one_step(&mut kernel, id);
    let after = kernel.task(id).unwrap().task.usage;
    // E-A3：CPU 主口径（线程读数）与墙钟累加；内存峰值取 max。
    assert!(after.wall_time >= before.wall_time, "墙钟应累加：{before:?} → {after:?}");
    assert!(after.memory_bytes > 0, "线性内存峰值应计入：{after:?}");
}

#[test]
fn qa_事件日志经内核导出为_json_lines_逐行合法可还原() {
    // N-A4：注册表层的 export_log 是单 JSON 对象；内核门面 context_event_lines
    // 负责转成 JSON Lines。这里验证逐行合法与 kind 字段齐全。
    use zl_json::Value as J;
    let mut kernel = kernel();
    let human = kernel.human();
    let context = kernel
        .create_context(&human, "QA 事件流")
        .expect("应当能创建上下文");
    {
        let shared = kernel.context(context).expect("应当取得到");
        let mut guard = shared.lock().expect("锁不该中毒");
        guard.restore_cookie(zl_net::cookie::Cookie {
            name: "事件甲".to_string(),
            value: "E1".to_string(),
            domain: "qa.example.com".to_string(),
            path: "/".to_string(),
            expires_ms: None,
            max_age: None,
            secure: false,
            http_only: false,
            same_site: zl_net::cookie::SameSite::Lax,
            host_only: true,
        });
        guard.clear();
    }
    let lines = kernel.context_event_lines(context).expect("应当能导出事件");
    assert!(!lines.is_empty());
    let mut count = 0;
    for line in lines.lines() {
        let value = zl_json::parse(line)
            .unwrap_or_else(|error| panic!("事件行必须是合法 JSON：{line}（{error}）"));
        assert!(value.as_object().is_some(), "事件行应是 JSON 对象：{line}");
        assert!(value.get("kind").is_some(), "事件行应带 kind：{line}");
        count += 1;
    }
    assert!(count >= 1, "至少一条事件（写 Cookie 与 clear）");
    // 可还原：kind 集合含 cleared（clear 产生的事件）。
    let kinds: Vec<String> = lines
        .lines()
        .filter_map(|line| zl_json::parse(line).ok())
        .filter_map(|value| value.get("kind").and_then(J::as_str).map(str::to_string))
        .collect();
    assert!(kinds.iter().any(|k| k == "cleared"), "应能还原出 clear 事件：{kinds:?}");
}
