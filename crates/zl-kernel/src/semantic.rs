//! Semantic 步执行器（G07–G09）：步前判定、按需升级、提取、步末降级。

use zl_json::Value;
use zl_principal::ElevationPolicy;
use zl_sched::{execute_step, StepReport};
use zl_semantic::{extract, ExtractOptions, SemanticSnapshot};
use zl_task::{render_need, Artifact, DocId, LevelChange, RenderLevel, RenderNeed, Step, TaskId, TimelineKind};

use crate::kernel::{Kernel, KernelError};

/// 只服务 `Mode::Semantic` 的步执行器；其它模式不经过这里。
pub struct SemanticExecutor<'a> {
    kernel: &'a mut Kernel,
    started_ns: u64,
    step_seq: u32,
}

impl<'a> SemanticExecutor<'a> {
    /// 构造执行器；`started_ns` 是步开始时的绝对单调纳秒。
    pub fn new(kernel: &'a mut Kernel, started_ns: u64) -> Self {
        SemanticExecutor { kernel, started_ns, step_seq: 0 }
    }

    /// 步前：取本步事件 → `render_need` → 记决策（D-28 按任务归属取事件）。
    pub fn prepare(&mut self, id: TaskId, step: &Step) -> Result<RenderNeed, KernelError> {
        self.step_seq = step.seq;
        let events = self.kernel.take_step_events(id);
        let task = self
            .kernel
            .state
            .tasks
            .get(&id.0)
            .ok_or(KernelError::NotFound(id))?;
        let need = render_need(task, step, &events);
        let now = self.kernel.monotonic_ns();
        let mut data = Value::object();
        data.insert("category", Value::String("RenderNeed".to_string()));
        data.insert("level", Value::String(need.level.label().to_string()));
        data.insert("reasons", reason_values(&need));
        data.insert("by", Value::String("render_need".to_string()));
        data.insert("elapsed_ms", Value::Int(((now.saturating_sub(self.started_ns)) / 1_000_000) as i64));
        self.push_event(id, data, now);
        Ok(need)
    }

    /// 必要时升级：策略 `Deny` 只记原因，不伪造几何（D-26）。
    pub fn elevate(&mut self, id: TaskId, need: &RenderNeed) -> Result<LevelChange, KernelError> {
        let unchanged = LevelChange { from: RenderLevel::L0, to: RenderLevel::L0, did_layout: false, did_paint: false };
        if need.level == RenderLevel::L0 {
            return Ok(unchanged);
        }
        let denied = self
            .kernel
            .state
            .tasks
            .get(&id.0)
            .ok_or(KernelError::NotFound(id))?
            .policy
            .elevation
            == ElevationPolicy::Deny;
        let now = self.kernel.monotonic_ns();
        let elapsed_ms = ((now.saturating_sub(self.started_ns)) / 1_000_000) as i64;
        if denied {
            let mut data = Value::object();
            data.insert("category", Value::String("LayoutDependency".to_string()));
            data.insert("policy", Value::String("deny".to_string()));
            data.insert("reasons", reason_values(need));
            data.insert("by", Value::String("render_need".to_string()));
            data.insert("elapsed_ms", Value::Int(elapsed_ms));
            self.push_event(id, data, now);
            return Ok(unchanged);
        }

        let docs: Vec<DocId> = self
            .kernel
            .state
            .tasks
            .get(&id.0)
            .ok_or(KernelError::NotFound(id))?
            .documents
            .iter()
            .map(|entry| entry.doc_id)
            .collect();
        let mut change = unchanged;
        for doc in docs {
            let document = self
                .kernel
                .state
                .documents
                .get_mut(&(id.0, doc.0))
                .ok_or(KernelError::NotFound(id))?;
            let one = document.elevate(need.level, self.kernel.headless.text());
            change.from = change.from.min(one.from);
            change.to = change.to.max(one.to);
            change.did_layout |= one.did_layout;
            change.did_paint |= one.did_paint;
        }
        let mut data = Value::object();
        data.insert("category", Value::String("Elevation".to_string()));
        data.insert("level", Value::String(need.level.label().to_string()));
        data.insert("reasons", reason_values(need));
        data.insert("by", Value::String("render_need".to_string()));
        data.insert("elapsed_ms", Value::Int(elapsed_ms));
        self.push_event(id, data, now);

        let consecutive = {
            let task = self.kernel.state.tasks.get_mut(&id.0).ok_or(KernelError::NotFound(id))?;
            task.consecutive_elevations = task.consecutive_elevations.saturating_add(1);
            task.consecutive_elevations
        };
        if zl_task::should_suggest_headless(
            self.kernel.state.tasks.get(&id.0).ok_or(KernelError::NotFound(id))?,
            need,
        ) {
            let mut advice = Value::object();
            advice.insert("category", Value::String("ElevationSuggestion".to_string()));
            advice.insert("advice", Value::String("建议改为 Headless 模式".to_string()));
            advice.insert("consecutive", Value::Int(i64::from(consecutive)));
            self.push_event(id, advice, now);
        }
        Ok(change)
    }

    /// 提取快照并落痕；不写布局树与帧时导出里不会出现对应产物（M-01）。
    pub fn extract_and_store(&mut self, id: TaskId, doc: DocId) -> Result<SemanticSnapshot, KernelError> {
        let (task_id, url) = {
            let task = self.kernel.state.tasks.get(&id.0).ok_or(KernelError::NotFound(id))?;
            let entry = task
                .documents
                .iter()
                .find(|entry| entry.doc_id == doc)
                .ok_or(KernelError::NotFound(id))?;
            (task.id, entry.url.clone())
        };
        let (dom, styles, revision) = {
            let document = self
                .kernel
                .state
                .documents
                .get(&(id.0, doc.0))
                .ok_or(KernelError::NotFound(id))?;
            let revision = u32::try_from(document.styled().dom().revision()).unwrap_or(u32::MAX);
            (document.styled().dom().clone(), document.styled().styles().clone(), revision)
        };
        let base = zl_net::parse(&url).unwrap_or_else(|_| {
            zl_net::parse("about:blank").expect("关于空白地址必须可解析")
        });
        let snapshot = extract(&dom, &styles, &base, task_id, doc, &ExtractOptions::default());
        let snapshot_id = format!("snap-{}-r{}-s{}", task_id.0, revision, self.step_seq);
        let now = self.kernel.monotonic_ns();
        let mut data = Value::object();
        data.insert("category", Value::String("SemanticExtract".to_string()));
        data.insert("snapshot_id", Value::String(snapshot_id));
        data.insert("doc", Value::Int(i64::from(doc.0)));
        data.insert("revision", Value::Int(i64::from(snapshot.doc.revision)));
        self.push_event(id, data, now);
        self.kernel.record_semantic_snapshot(id, doc, snapshot.clone());
        Ok(snapshot)
    }

    /// 步末：降到模式上限，先记录布局/帧产物再丢弃。
    pub fn finish(&mut self, id: TaskId) -> Result<(), KernelError> {
        let limit = self
            .kernel
            .state
            .tasks
            .get(&id.0)
            .ok_or(KernelError::NotFound(id))?
            .mode
            .level_upper_bound();
        let docs: Vec<DocId> = self
            .kernel
            .state
            .tasks
            .get(&id.0)
            .ok_or(KernelError::NotFound(id))?
            .documents
            .iter()
            .map(|entry| entry.doc_id)
            .collect();
        let mut artifacts: Vec<Artifact> = Vec::new();
        for doc in docs {
            if let Some(document) = self.kernel.state.documents.get_mut(&(id.0, doc.0)) {
                artifacts.extend(document.demote(limit));
            }
        }
        let now = self.kernel.monotonic_ns();
        let mut data = Value::object();
        data.insert("category", Value::String("Demotion".to_string()));
        data.insert("level", Value::String(limit.label().to_string()));
        data.insert("artifacts", Value::Int(artifacts.len() as i64));
        data.insert("elapsed_ms", Value::Int(((now.saturating_sub(self.started_ns)) / 1_000_000) as i64));
        self.push_event(id, data, now);
        if let Some(task) = self.kernel.state.tasks.get_mut(&id.0) {
            task.consecutive_elevations = 0;
        }
        Ok(())
    }

    /// 完整一步：判定 → 升级 → 动作 → 提取 → 降级。
    pub fn run_step(&mut self, id: TaskId, step: Step) -> Result<StepReport, KernelError> {
        let need = self.prepare(id, &step)?;
        let _change = self.elevate(id, &need)?;
        let docs: Vec<DocId> = self
            .kernel
            .state
            .tasks
            .get(&id.0)
            .ok_or(KernelError::NotFound(id))?
            .documents
            .iter()
            .map(|entry| entry.doc_id)
            .collect();
        let monotonic = self.kernel.monotonic_ns();
        let report = execute_step(self.kernel, id, step, &|| monotonic)
            .map_err(KernelError::Sched)?;
        for doc in docs {
            let _ = self.extract_and_store(id, doc)?;
        }
        self.finish(id)?;
        Ok(report)
    }

    fn push_event(&mut self, id: TaskId, data: Value, now: u64) {
        if let Some(task) = self.kernel.state.tasks.get_mut(&id.0) {
            task.timeline.push(TimelineKind::NetEvent, data, now, None);
        }
    }
}

fn reason_values(need: &RenderNeed) -> Value {
    Value::Array(
        need.reasons
            .iter()
            .map(|reason| Value::String(zl_task::render_need::reason_label(reason)))
            .collect(),
    )
}
