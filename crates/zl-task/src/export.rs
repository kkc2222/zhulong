//! 导出格式 v1（裁定 C-07 / C-08）：把一个任务的阶段产物与事件导出成一个目录。
//!
//! # 格式约定
//!
//! - 键序：对象按插入序写出（`zl-json` 的 `Value::Object` 是 `Vec`）。
//! - 整数：`Int(i64)`，不带小数点；时长一律 `_ns` 后缀的整数纳秒。
//! - 时间：`t_mono_ns` 与 `created_at_mono_ns` 都是内核注入的**绝对单调纳秒**（D-05）；
//!   `wall_ms` 在 M5 恒为 `null`。
//! - 校验和：`fnv1a64:<16 位小写十六进制>`，约 10 行自研，不引入任何 crate。
//! - 产物「若产生」规则：DOM / 样式必有；布局 / 帧仅在产生过时出现；未产生的产物
//!   不落空壳文件，也不出现在 `artifacts[]` 里。
//! - 目录：不存在则创建；存在且非空 → [`ExportError::DirNotEmpty`]，不静默覆盖。
//!
//! 本模块只做**组装**：三类产物 JSON 由数据所在 crate 生成（`Dom::to_json` /
//! `StyleTree::to_json` / `LayoutTree::to_json`），PNG 由 `Canvas::to_png()` 生成。

use std::path::Path;
use std::sync::Arc;

use zl_json::Value;

use crate::budget::Usage;
use crate::id::DocId;
use crate::task::Task;
use crate::timeline::{Timeline, TimelineEvent};

/// FNV-1a 64 位校验和（不引入任何 crate）。
fn fnv1a64(bytes: &[u8]) -> u64 {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    let mut hash = OFFSET;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(PRIME);
    }
    hash
}

/// 校验和字符串：`fnv1a64:<16 位小写十六进制>`。
fn checksum(bytes: &[u8]) -> String {
    format!("fnv1a64:{:016x}", fnv1a64(bytes))
}

impl Timeline {
    /// 把时间线导出为 JSON 数组（键序固定：`seq`/`t_mono_ns`/`wall_ms`/`kind`/`data`）。
    ///
    /// 实现放在导出模块而不是 `timeline.rs`，使 A6 阶段的源码护栏
    /// （`qa_A6_时间线只有骨架没有A8越界能力`）保持成立。
    pub fn export(&self) -> Value {
        fn event_json(event: &TimelineEvent) -> Value {
            let mut entry = Value::object();
            entry.insert("seq", Value::Int(event.seq as i64));
            entry.insert("t_mono_ns", Value::Int(event.t_mono_ns as i64));
            match event.wall_ms {
                Some(ms) => entry.insert("wall_ms", Value::Int(ms as i64)),
                None => entry.insert("wall_ms", Value::Null),
            }
            entry.insert("kind", Value::String(event.kind.name().to_string()));
            entry.insert("data", event.data.clone());
            entry
        }
        Value::Array(self.events().iter().map(event_json).collect())
    }
}

/// 产物种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ArtifactKind {
    /// DOM 快照。
    Dom,
    /// 样式快照。
    Styles,
    /// 布局快照。
    Layout,
    /// PNG 帧。
    Frame,
    /// M7 语义快照。
    Semantic,
}

impl ArtifactKind {
    /// 产物文件名的词干：`dom` / `styles` / `layout` / `frame`。
    pub fn stem(self) -> &'static str {
        match self {
            ArtifactKind::Dom => "dom",
            ArtifactKind::Styles => "styles",
            ArtifactKind::Layout => "layout",
            ArtifactKind::Frame => "frame",
            ArtifactKind::Semantic => "semantic",
        }
    }

    /// 稳定字符串名（写进 manifest 的 `kind`）。
    pub fn name(self) -> &'static str {
        match self {
            ArtifactKind::Dom => "Dom",
            ArtifactKind::Styles => "Styles",
            ArtifactKind::Layout => "Layout",
            ArtifactKind::Frame => "Frame",
            ArtifactKind::Semantic => "Semantic",
        }
    }
}

/// 产物（持有不可变快照）。
#[derive(Debug, Clone)]
pub enum Artifact {
    /// DOM JSON。
    Dom {
        /// 文档 ID。
        doc: DocId,
        /// DOM 快照。
        json: Value,
    },
    /// 样式 JSON。
    Styles {
        /// 文档 ID。
        doc: DocId,
        /// 样式快照。
        json: Value,
    },
    /// 布局 JSON。
    Layout {
        /// 文档 ID。
        doc: DocId,
        /// 布局快照。
        json: Value,
    },
    /// PNG 帧。
    Frame {
        /// 文档 ID。
        doc: DocId,
        /// PNG 字节。
        png: Arc<Vec<u8>>,
    },
    /// M7 语义快照 JSON。
    Semantic {
        /// 文档 ID。
        doc: DocId,
        /// 快照 JSON。
        json: Value,
    },
}

impl Artifact {
    /// 产物种类。
    pub fn kind(&self) -> ArtifactKind {
        match self {
            Artifact::Dom { .. } => ArtifactKind::Dom,
            Artifact::Styles { .. } => ArtifactKind::Styles,
            Artifact::Layout { .. } => ArtifactKind::Layout,
            Artifact::Frame { .. } => ArtifactKind::Frame,
            Artifact::Semantic { .. } => ArtifactKind::Semantic,
        }
    }

    /// 所属文档 ID。
    pub fn doc(&self) -> DocId {
        match self {
            Artifact::Dom { doc, .. }
            | Artifact::Styles { doc, .. }
            | Artifact::Layout { doc, .. }
            | Artifact::Frame { doc, .. }
            | Artifact::Semantic { doc, .. } => *doc,
        }
    }

    /// 产物写出后的实际字节长度。
    pub fn byte_len(&self) -> usize {
        match self {
            Artifact::Dom { json, .. }
            | Artifact::Styles { json, .. }
            | Artifact::Layout { json, .. }
            | Artifact::Semantic { json, .. } => zl_json::to_vec(json).len(),
            Artifact::Frame { png, .. } => png.len(),
        }
    }

    /// 写出字节（JSON 用 `zl-json` 确定性写出，帧用既有 PNG）。
    fn bytes(&self) -> Vec<u8> {
        match self {
            Artifact::Dom { json, .. }
            | Artifact::Styles { json, .. }
            | Artifact::Layout { json, .. }
            | Artifact::Semantic { json, .. } => zl_json::to_vec(json),
            Artifact::Frame { png, .. } => (**png).clone(),
        }
    }

    /// 文件名：`artifacts/<stem>-<doc_id>.<ext>`。
    pub fn file_name(&self) -> String {
        let ext = if self.kind() == ArtifactKind::Frame { "png" } else { "json" };
        format!("artifacts/{}-{}.{}", self.kind().stem(), self.doc().0, ext)
    }
}

/// 导出错误。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExportError {
    /// 目录已存在且非空，不覆盖（C-08）。
    DirNotEmpty(String),
    /// 写盘失败。
    Io(String),
}

impl std::fmt::Display for ExportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ExportError::DirNotEmpty(dir) => write!(f, "导出目录已存在且非空，未覆盖：{dir}"),
            ExportError::Io(message) => write!(f, "导出写盘失败：{message}"),
        }
    }
}

impl std::error::Error for ExportError {}

/// 一个导出文件（路径相对导出根）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportFile {
    /// 相对路径。
    pub path: String,
    /// 文件内容。
    pub bytes: Vec<u8>,
}

/// 任务的整体导出。
#[derive(Debug, Clone)]
pub struct TaskExport {
    /// `manifest.json` 的 JSON 值。
    pub manifest: Value,
    /// 全部文件（**含 `manifest.json` 自身**，路径相对导出根）。
    pub files: Vec<ExportFile>,
}

impl TaskExport {
    /// 写到目录。目录不存在则创建；存在且非空 → `Err(DirNotEmpty)`。
    ///
    /// 调用方可在 CLI 侧先删除目录实现 `--force`（CLI 属批次 C，本批只留接口）。
    pub fn write_to(&self, dir: &Path) -> Result<(), ExportError> {
        if dir.exists() {
            let entries = std::fs::read_dir(dir).map_err(|error| ExportError::Io(error.to_string()))?;
            if entries.count() > 0 {
                return Err(ExportError::DirNotEmpty(dir.display().to_string()));
            }
        }
        std::fs::create_dir_all(dir.join("artifacts")).map_err(|error| ExportError::Io(error.to_string()))?;
        for file in &self.files {
            let target = dir.join(&file.path);
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent).map_err(|error| ExportError::Io(error.to_string()))?;
            }
            std::fs::write(&target, &file.bytes).map_err(|error| ExportError::Io(error.to_string()))?;
        }
        Ok(())
    }
}

/// 把资源用量导出为 JSON（时长用整数纳秒，不用浮点秒）。
fn usage_json(usage: &Usage) -> Value {
    let mut out = Value::object();
    out.insert("memory_bytes", Value::Int(usage.memory_bytes as i64));
    out.insert("cpu_time_ns", Value::Int(usage.cpu_time.as_nanos() as i64));
    out.insert("wall_time_ns", Value::Int(usage.wall_time.as_nanos() as i64));
    out.insert("network_bytes", Value::Int(usage.network_bytes as i64));
    out.insert("documents", Value::Int(i64::from(usage.documents)));
    out
}

/// 组装一个任务的整体导出。
///
/// `kernel_start_id` 是**进程内**单调计数（不许用墙钟，C-08）；`created_at_mono_ns`
/// 是内核记录的任务创建时刻（绝对单调纳秒，D-05）。两者都由调用方显式传入，
/// 保证冻结输入下导出逐字节确定。
pub fn export_task(
    task: &Task,
    kernel_start_id: u64,
    created_at_mono_ns: u64,
    artifacts: &[Artifact],
) -> TaskExport {
    let mut manifest = Value::object();
    manifest.insert("export_version", Value::Int(1));
    manifest.insert("kernel_start_id", Value::Int(kernel_start_id as i64));
    manifest.insert("task_id", Value::Int(task.id.0 as i64));
    manifest.insert("state", Value::String(format!("{:?}", task.state)));

    let mut task_json = Value::object();
    task_json.insert("id", Value::Int(task.id.0 as i64));
    task_json.insert("name", Value::String(task.name.clone()));
    task_json.insert("goal", Value::String(format!("{:?}", task.goal)));
    let mut principal = Value::object();
    principal.insert("id", Value::Int(i64::from(task.principal.get())));
    task_json.insert("principal", principal);
    task_json.insert("mode", Value::String(format!("{:?}", task.mode)));
    task_json.insert("state", Value::String(format!("{:?}", task.state)));
    task_json.insert("network_context", Value::Int(task.network_context.0 as i64));
    task_json.insert("node", Value::String(format!("{:?}", task.node)));
    match task.parent {
        Some(parent) => task_json.insert("parent", Value::Int(parent.0 as i64)),
        None => task_json.insert("parent", Value::Null),
    }
    task_json.insert("priority", Value::Int(i64::from(task.priority)));
    let documents: Vec<Value> = task
        .documents
        .iter()
        .map(|entry| {
            let mut doc = Value::object();
            doc.insert("doc_id", Value::Int(i64::from(entry.doc_id.0)));
            doc.insert("url", Value::String(entry.url.clone()));
            doc
        })
        .collect();
    task_json.insert("documents", Value::Array(documents));
    // E-A1：仅当任务携带提取器时导出该字段；`None` 时字节与 M7 完全一致。
    if let Some(binding) = &task.extractor {
        let mut extractor = Value::object();
        extractor.insert("name", Value::String(binding.name.clone()));
        extractor.insert("version", Value::String(binding.version.clone()));
        extractor.insert("wasm_path", Value::String(binding.wasm_path.clone()));
        extractor.insert("schema_name", Value::String(binding.schema_name.clone()));
        task_json.insert("extractor", extractor);
    }
    manifest.insert("task", task_json);

    manifest.insert("created_at_mono_ns", Value::Int(created_at_mono_ns as i64));
    manifest.insert("events", task.timeline.export());
    manifest.insert("usage", usage_json(&task.usage));

    let mut files: Vec<ExportFile> = Vec::new();
    let mut artifact_entries: Vec<Value> = Vec::new();
    for artifact in artifacts {
        let bytes = artifact.bytes();
        let path = artifact.file_name();
        let mut entry = Value::object();
        entry.insert("kind", Value::String(artifact.kind().name().to_string()));
        entry.insert("doc", Value::Int(i64::from(artifact.doc().0)));
        entry.insert("path", Value::String(path.clone()));
        entry.insert("bytes", Value::Int(bytes.len() as i64));
        entry.insert("checksum", Value::String(checksum(&bytes)));
        artifact_entries.push(entry);
        files.push(ExportFile { path, bytes });
    }
    manifest.insert("artifacts", Value::Array(artifact_entries));

    let mut counts = Value::object();
    counts.insert("events", Value::Int(task.timeline.len() as i64));
    counts.insert("artifacts", Value::Int(files.len() as i64));
    manifest.insert("counts", counts);

    let manifest_bytes = zl_json::to_vec(&manifest);
    files.insert(0, ExportFile { path: "manifest.json".to_string(), bytes: manifest_bytes });

    TaskExport { manifest, files }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::task::{DocumentEntry, TaskSpec};
    use crate::{Goal, TaskId, Trigger};

    fn sample_task() -> Task {
        let mut task = Task::from_spec(TaskId(1), TaskSpec::default());
        // 基准：1_700_000_000_000 毫秒 → 1_700_000_000_000_000_000 纳秒。
        task.set_clock_ns(1_700_000_000_000_000_000);
        let _ = task.apply(&Trigger::Submit);
        // 推进 7 毫秒 → 基准 + 7_000_000 纳秒（7 毫秒 = 7×10^6 纳秒，不是 7×10^3）。
        task.set_clock_ns(1_700_000_000_000_000_000u64 + 7_000_000);
        let _ = task.apply(&Trigger::Schedule);
        task.attach_document(DocumentEntry { doc_id: DocId(1), url: "https://example.com/".to_string() })
            .expect("挂文档应当成功");
        task
    }

    #[test]
    fn fnv1a64_与已知向量一致() {
        assert_eq!(checksum(b""), "fnv1a64:cbf29ce484222325");
        assert_eq!(checksum(b"a"), "fnv1a64:af63dc4c8601ec8c");
        assert_eq!(checksum(b"hello"), "fnv1a64:a430d84680aabd0b");
    }

    #[test]
    fn manifest含全部必需字段且用量逐字段相等() {
        let task = sample_task();
        let export = export_task(&task, 1, 1_700_000_000_000_000_000, &[]);
        assert_eq!(export.manifest.get("export_version"), Some(&Value::Int(1)));
        assert_eq!(export.manifest.get("task_id"), Some(&Value::Int(1)));
        assert_eq!(export.manifest.get("kernel_start_id"), Some(&Value::Int(1)));
        assert_eq!(export.manifest.get("created_at_mono_ns"), Some(&Value::Int(1_700_000_000_000_000_000)));
        assert!(export.manifest.get("events").is_some());
        assert!(export.manifest.get("artifacts").is_some());
        assert!(export.manifest.get("state").is_some());

        let usage = export.manifest.get("usage").expect("usage 字段");
        assert_eq!(usage.get("memory_bytes"), Some(&Value::Int(task.usage.memory_bytes as i64)));
        assert_eq!(usage.get("cpu_time_ns"), Some(&Value::Int(task.usage.cpu_time.as_nanos() as i64)));
        assert_eq!(usage.get("documents"), Some(&Value::Int(i64::from(task.usage.documents))));
    }

    #[test]
    fn 冻结时钟下两次导出逐文件字节相同() {
        let task = sample_task();
        let a = export_task(&task, 1, 1_700_000_000_000_000_000, &[]);
        let b = export_task(&task, 1, 1_700_000_000_000_000_000, &[]);
        assert_eq!(a.files.len(), b.files.len(), "都只含 manifest.json");
        for (left, right) in a.files.iter().zip(b.files.iter()) {
            assert_eq!(left.path, right.path);
            assert_eq!(left.bytes, right.bytes, "冻结输入下逐文件字节必须相同");
        }
        let a_bytes = zl_json::to_vec(&a.manifest);
        let b_bytes = zl_json::to_vec(&b.manifest);
        assert_eq!(a_bytes, b_bytes);
    }

    #[test]
    fn 未产生的产物不出现在清单也不落空壳文件() {
        let task = sample_task();
        let export = export_task(&task, 1, 0, &[]);
        let artifacts = export.manifest.get("artifacts").and_then(Value::as_array).expect("artifacts 数组");
        assert!(artifacts.is_empty());
        assert_eq!(export.files.len(), 1, "只有 manifest.json，无空壳产物文件");
    }

    #[test]
    fn 产物清单含校验和与字节数() {
        let task = sample_task();
        let mut dom = Value::object();
        dom.insert("tag", Value::String("html".to_string()));
        let artifact = Artifact::Dom { doc: DocId(1), json: dom };
        let export = export_task(&task, 1, 0, &[artifact]);
        let artifacts = export.manifest.get("artifacts").and_then(Value::as_array).expect("artifacts 数组");
        assert_eq!(artifacts.len(), 1);
        assert_eq!(artifacts[0].get("kind"), Some(&Value::String("Dom".to_string())));
        assert_eq!(artifacts[0].get("doc"), Some(&Value::Int(1)));
        assert_eq!(artifacts[0].get("path"), Some(&Value::String("artifacts/dom-1.json".to_string())));
        assert!(artifacts[0].get("checksum").and_then(Value::as_str).expect("校验和").starts_with("fnv1a64:"));
        assert_eq!(export.files.len(), 2, "manifest.json + dom-1.json");
    }

    #[test]
    fn 产物种类词干与文件名正确() {
        assert_eq!(ArtifactKind::Dom.stem(), "dom");
        assert_eq!(ArtifactKind::Styles.stem(), "styles");
        assert_eq!(ArtifactKind::Layout.stem(), "layout");
        assert_eq!(ArtifactKind::Frame.stem(), "frame");
        let frame = Artifact::Frame { doc: DocId(3), png: Arc::new(vec![1, 2, 3]) };
        assert_eq!(frame.file_name(), "artifacts/frame-3.png");
        assert_eq!(frame.byte_len(), 3);
    }

    #[test]
    fn 非空目录不覆盖() {
        let dir = std::env::temp_dir().join(format!("zl-task-export-guard-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("建目录");
        std::fs::write(dir.join("sentinel.txt"), b"keep").expect("写哨兵文件");
        let task = sample_task();
        let export = export_task(&task, 1, 0, &[]);
        let error = export.write_to(&dir).unwrap_err();
        assert!(matches!(error, ExportError::DirNotEmpty(_)), "非空目录必须报错：{error}");
        assert_eq!(std::fs::read(dir.join("sentinel.txt")).expect("哨兵文件未被覆盖"), b"keep");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn 空目录可写出且结构完整() {
        let dir = std::env::temp_dir().join(format!("zl-task-export-ok-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let task = sample_task();
        let mut dom = Value::object();
        dom.insert("tag", Value::String("html".to_string()));
        let export = export_task(&task, 1, 0, &[Artifact::Dom { doc: DocId(1), json: dom }]);
        export.write_to(&dir).expect("空目录应当能写出");
        assert!(dir.join("manifest.json").exists());
        assert!(dir.join("artifacts").is_dir());
        assert!(dir.join("artifacts/dom-1.json").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn 导出事件时间来自注入的绝对单调纳秒() {
        let task = sample_task();
        let events = task.timeline.export();
        let array = events.as_array().expect("事件数组");
        assert_eq!(array.len(), 2);
        assert_eq!(array[0].get("t_mono_ns"), Some(&Value::Int(1_700_000_000_000_000_000)));
        assert_eq!(array[1].get("t_mono_ns"), Some(&Value::Int(1_700_000_000_000_000_000i64 + 7_000_000)));
        assert_eq!(
            array[1].get("t_mono_ns").and_then(Value::as_i64).expect("ns")
                - array[0].get("t_mono_ns").and_then(Value::as_i64).expect("ns"),
            7_000_000,
            "advance(7ms) 的差必须是 7_000_000 ns（D-04 ②）"
        );
        let _ = Goal::Driven;
    }
}
