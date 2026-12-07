//! Wasm 提取器桥接层（H05 / E-A1 / E-A2 / E-A3 / D-34 / D-42）。
//!
//! 职责：
//! 1. **挂载与加载**：任务携带 [`ExtractorBinding`] 时在语义步末加载并校验
//!    组件（导入面白名单 + 导出契约，zl-wasm）；越权导入拒绝 → 时间线
//!    `category="wasm_denied"`（E-A2），契约/输出校验失败 → `wasm_extract`。
//! 2. **执行提取**：`dom_json` 进、`records_json` 出（D-42：单 i64 打包
//!    返回）；fuel / 内存超限 → `category="wasm_meter"`，**本次提取失败但
//!    任务不必然失败**（提取器是可选增强，D-34 组件级）；记录不合规
//!    整批拒绝 → `category="wasm_extract"` 失败事件（K-A5）。
//! 3. **输出并入 extras**：逐条转 [`ExtraRecord`]，`Source.extractor =
//!    "wasm:<组件名>"`、`extractor_version = 组件版本`、节点取文档根定位
//!    （E-A1）。
//! 4. **Task 级用量折算**（E-A3/D-34）：CPU 主口径 = 线程 CPU 时间精确读数
//!    （组件与宿主同线程），内存 = 线性内存峰值（峰值口径取 max，不重复
//!    计费）；fuel 折算值只随时间线事件诚实标注，不冒充 CPU/内存。

use std::sync::Arc;
use std::time::Instant;

use zl_json::{parse, Value};
use zl_semantic::{ExtraRecord, NodeLocator, Source};
use zl_task::extractor::ExtractorBinding;
use zl_wasm::{ExtractorError, WasmExtractor, WasmLimits, WasmMeter};
use zl_wasm::component::ClockFn;

use zl_task::id::{DocId, TaskId};

use crate::kernel::Kernel;
use crate::KernelError;

/// 提取器限额：P0 用 D-34 默认常量（fuel 一亿条 / 线性内存 16 MiB）。
fn default_limits() -> WasmLimits {
    WasmLimits::default()
}

/// 挂载提取器（P0 校验：名称/版本/schema 名非空、schema 名合法、组件字节
/// 存在；KB 同名版本冲突的 H07 检测在 zl-kb 存储层 insert 前把关）。
pub fn mount_extractor(
    kernel: &mut Kernel,
    id: TaskId,
    binding: ExtractorBinding,
) -> Result<(), KernelError> {
    if kernel.task(id).is_none() {
        return Err(KernelError::NotFound(id));
    }
    for (label, value) in [
        ("组件名", binding.name.as_str()),
        ("版本", binding.version.as_str()),
        ("schema 名", binding.schema_name.as_str()),
    ] {
        if value.trim().is_empty() {
            return Err(KernelError::Export(format!("{label}不能为空")));
        }
    }
    if !zl_kb::valid_name(&binding.schema_name) {
        return Err(KernelError::Export(format!("schema 名不合法：{}", binding.schema_name)));
    }
    if std::fs::metadata(&binding.wasm_path).is_err() {
        return Err(KernelError::Export(format!("组件字节不存在：{}", binding.wasm_path)));
    }
    if let Some(task) = kernel.task_mut(id) {
        task.extractor = Some(binding);
    }
    Ok(())
}

/// 在语义步末执行一次任务提取器；返回应并入 `extras` 的记录（可能为空）。
///
/// 失败一律降级为时间线事件 + 空记录集，**不**向上传播错误：提取器失败
/// 不影响快照其余分组，任务也不必然失败（D-34 组件级）。
pub fn run_for_task(
    kernel: &mut Kernel,
    id: TaskId,
    doc: DocId,
    dom_json: &str,
    revision: u32,
    snapshot_id: &str,
    url: &str,
) -> Vec<ExtraRecord> {
    let Some(binding) = kernel
        .state
        .tasks
        .get(&id.0)
        .and_then(|task| task.extractor.clone())
    else {
        return Vec::new();
    };
    let now = kernel.monotonic_ns();
    // D-33：白名单只读时钟读内核注入时钟；取步末时刻为常量，冻结输入下
    // 同一组件在同一时刻读数恒定，测试可复现。
    let clock_ms = (now / 1_000_000) as i64;
    let clock: ClockFn = Arc::new(move || clock_ms);
    let mut usage_meter = WasmMeter::new();
    // Task 级口径（E-A3/D-34）：CPU 主口径 = 线程 CPU 时间精确读数（组件与
    // 宿主同线程），墙钟 = 实测耗时；组件级 fuel/内存读数另行如实记录。
    let cpu_before = zl_platform::quota::thread_cpu_time();
    let wall_before = Instant::now();
    // 失败也带回 trap 前组件级读数：先入 meter，再由事件如实写出（§5.10）。
    let (extract_result, usage) = load_and_extract(&binding, dom_json, clock);
    usage_meter.record(usage);
    let records_json = match extract_result {
        Err(error) => {
            record_meter(&mut usage_meter, cpu_before, wall_before);
            let category = match &error {
                // 只有越权授权拒绝（D-33/E-A2）才写 wasm_denied。
                ExtractorError::DeniedImport { .. } => "wasm_denied",
                // fuel / 内存超限（D-34 组件级；Task 不必然失败）。
                ExtractorError::Limit(_) => "wasm_meter",
                // 契约不符、执行 trap、输出校验失败（含非 UTF-8）均属提取阶段。
                _ => "wasm_extract",
            };
            push_event(
                kernel,
                id,
                category,
                |data| {
                    data.insert("ok", Value::Bool(false));
                    data.insert("component", Value::String(binding.name.clone()));
                    data.insert("version", Value::String(binding.version.clone()));
                    data.insert("reason", Value::String(error.to_string()));
                    data.insert(
                        "fuel_consumed",
                        Value::Int(usage_meter.usage().fuel_consumed as i64),
                    );
                    data.insert(
                        "memory_bytes",
                        Value::Int(usage_meter.usage().memory_bytes as i64),
                    );
                },
                now,
            );
            fold_usage(kernel, id, &usage_meter);
            return Vec::new();
        }
        Ok(records_json) => {
            record_meter(&mut usage_meter, cpu_before, wall_before);
            records_json
        }
    };
    // 输出转 ExtraRecord：schema 不合规整批拒绝（K-A5），不影响其余分组。
    let outcome = convert_records(
        &binding,
        &records_json,
        id,
        doc,
        revision,
        snapshot_id,
        url,
    );
    match outcome {
        Ok(records) => {
            push_event(
                kernel,
                id,
                "wasm_extract",
                |data| {
                    data.insert("ok", Value::Bool(true));
                    data.insert("component", Value::String(binding.name.clone()));
                    data.insert("version", Value::String(binding.version.clone()));
                    data.insert("records", Value::Int(records.len() as i64));
                    data.insert(
                        "fuel_consumed",
                        Value::Int(usage_meter.usage().fuel_consumed as i64),
                    );
                    data.insert(
                        "memory_bytes",
                        Value::Int(usage_meter.usage().memory_bytes as i64),
                    );
                },
                kernel.monotonic_ns(),
            );
            fold_usage(kernel, id, &usage_meter);
            records
        }
        Err(reason) => {
            push_event(
                kernel,
                id,
                "wasm_extract",
                |data| {
                    data.insert("ok", Value::Bool(false));
                    data.insert("component", Value::String(binding.name.clone()));
                    data.insert("version", Value::String(binding.version.clone()));
                    data.insert("reason", Value::String(reason));
                },
                kernel.monotonic_ns(),
            );
            fold_usage(kernel, id, &usage_meter);
            Vec::new()
        }
    }
}

/// 加载组件并执行一次提取；失败也带回 trap 前计量读数（§5.10）。
fn load_and_extract(
    binding: &ExtractorBinding,
    dom_json: &str,
    clock: ClockFn,
) -> (Result<String, ExtractorError>, zl_wasm::WasmUsage) {
    let mut extractor = match WasmExtractor::load(binding, default_limits()) {
        Ok(extractor) => extractor.with_clock(clock),
        Err(error) => return (Err(error), zl_wasm::WasmUsage::default()),
    };
    let result = extractor.extract(dom_json);
    let usage = extractor.usage();
    (result, usage)
}

/// 把线程 CPU 读数与墙钟实测写入计量器（E-A3 主口径）。
fn record_meter(meter: &mut WasmMeter, cpu_before: Option<std::time::Duration>, wall_before: Instant) {
    let cpu = zl_platform::quota::thread_cpu_time().zip(cpu_before);
    if let Some((after, before)) = cpu {
        meter.set_cpu_time(after.saturating_sub(before));
    }
    meter.set_wall_time(wall_before.elapsed());
}

/// `records_json` → `ExtraRecord` 列表；schema 不合规整批拒绝（K-A5）。
#[allow(clippy::needless_pass_by_value)]
fn convert_records(
    binding: &ExtractorBinding,
    records_json: &str,
    id: TaskId,
    doc: DocId,
    revision: u32,
    snapshot_id: &str,
    url: &str,
) -> Result<Vec<ExtraRecord>, String> {
    let value = parse(records_json)
        .map_err(|error| format!("提取输出不是合法 JSON：{error}"))?;
    let Some(entries) = value.get("records").and_then(Value::as_array) else {
        return Err("提取输出缺少 records 数组".to_string());
    };
    let mut records = Vec::with_capacity(entries.len());
    for (index, entry) in entries.iter().enumerate() {
        // 整批拒绝：任何一条不合规就全退（K-A5）。
        let schema = entry
            .get("schema")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("第 {index} 条记录缺少 schema 字段"))?;
        if schema != binding.schema_name {
            return Err(format!(
                "第 {index} 条记录的 schema（{schema}）与挂载声明（{}）不一致，整批拒绝",
                binding.schema_name
            ));
        }
        let fields = entry
            .get("fields")
            .cloned()
            .filter(|fields| fields.as_object().is_some())
            .ok_or_else(|| format!("第 {index} 条记录的 fields 不是 JSON 对象"))?;
        records.push(ExtraRecord {
            schema: schema.to_string(),
            fields,
            source: Source {
                task_id: id,
                snapshot_id: Some(snapshot_id.to_string()),
                url: url.to_string(),
                node: doc_root_locator(doc, revision),
                // E-A1：来源标注 `wasm:<组件名>` + 组件版本。
                extractor: format!("wasm:{}", binding.name),
                extractor_version: binding.version.clone(),
            },
            node: doc_root_locator(doc, revision),
            hidden: false,
            hidden_reason: None,
        });
    }
    Ok(records)
}

/// 记录未标注节点时的后备定位：文档根（E-A1）。
fn doc_root_locator(doc: DocId, revision: u32) -> NodeLocator {
    NodeLocator { doc, node: 0, revision, path: Vec::new() }
}

/// 写一条时间线事件（`category` 走数据体，沿用语义提取事件口径）。
fn push_event(
    kernel: &mut Kernel,
    id: TaskId,
    category: &str,
    fill: impl FnOnce(&mut Value),
    now: u64,
) {
    let mut data = Value::object();
    data.insert("category", Value::String(category.to_string()));
    fill(&mut data);
    if let Some(task) = kernel.state.tasks.get_mut(&id.0) {
        task.timeline.push(zl_task::timeline::TimelineKind::NetEvent, data, now, None);
    }
}

/// Task 级用量折算（E-A3/D-34）：CPU / 墙钟累加，内存峰值口径取 max。
fn fold_usage(kernel: &mut Kernel, id: TaskId, meter: &WasmMeter) {
    let Some(task) = kernel.state.tasks.get_mut(&id.0) else {
        return;
    };
    let folded = meter.to_usage();
    task.usage.cpu_time += folded.cpu_time;
    task.usage.wall_time += folded.wall_time;
    task.usage.memory_bytes = task.usage.memory_bytes.max(folded.memory_bytes);
}
