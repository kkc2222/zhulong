//! Semantic 步执行器（G07–G09）：步前判定、按需升级、提取、步末降级。

use zl_engine::Viewport;
use zl_json::Value;
use zl_principal::ElevationPolicy;
use zl_sched::{execute_step, StepReport};
use zl_semantic::{apply_template_with, extract_with_context, ExtractTemplate, SemanticSnapshot};
use zl_task::{
    render_need, Artifact, DocId, Goal, LevelChange, RenderLevel, RenderNeed, Step, Task, TaskId,
    TimelineKind,
};

use crate::kernel::{Kernel, KernelError};

/// 只服务 `Mode::Semantic` 的步执行器；其它模式不经过这里。
pub struct SemanticExecutor<'a> {
    kernel: &'a mut Kernel,
    started_ns: u64,
    step_seq: u32,
    /// 本步是否真的升级过；决定步末是否清零连续升级计数（M-05）。
    elevated_this_step: bool,
}

impl<'a> SemanticExecutor<'a> {
    /// 构造执行器；`started_ns` 是步开始时的绝对单调纳秒。
    pub fn new(kernel: &'a mut Kernel, started_ns: u64) -> Self {
        SemanticExecutor { kernel, started_ns, step_seq: 0, elevated_this_step: false }
    }

    /// 步前：取本步事件 → `render_need` → 记决策（D-28 按任务归属取事件）。
    pub fn prepare(&mut self, id: TaskId, step: &Step) -> Result<RenderNeed, KernelError> {
        self.step_seq = step.seq;
        self.elevated_this_step = false;
        // 模型预算是「每步」口径：步首重置，避免跨步累积到永久静默（G10 / D-24）。
        self.kernel.model_gate.reset_calls();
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
        // 本步确实升级：步末据此保留连续计数（M-05），不重复累加。
        self.elevated_this_step = true;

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
    /// 模板与模型编排走 [`Self::extract_and_store_with`]，两个参数都为空时行为不变。
    pub fn extract_and_store(&mut self, id: TaskId, doc: DocId) -> Result<SemanticSnapshot, KernelError> {
        self.extract_and_store_with(id, doc, None, None)
    }

    /// 带模板与目标判断的完整提取（T05 必修）。
    ///
    /// - 视口优先取 `TaskSpec.viewport`，无任务规格才回退 `KernelConfig.nominal_viewport`（D-19）；
    /// - 三个模型调用点由 `extract_with_context` 统一编排，`NoModel` 下零请求零时间线（D-24）；
    /// - 模板结果走 `apply_template_with`，`Source` 填真实任务 / 文档 / 地址 / 节点（K-A2）。
    pub fn extract_and_store_with(
        &mut self,
        id: TaskId,
        doc: DocId,
        template: Option<&ExtractTemplate>,
        goal: Option<&str>,
    ) -> Result<SemanticSnapshot, KernelError> {
        let (task_id, url) = {
            let task = self.kernel.state.tasks.get(&id.0).ok_or(KernelError::NotFound(id))?;
            let entry = task
                .documents
                .iter()
                .find(|entry| entry.doc_id == doc)
                .ok_or(KernelError::NotFound(id))?;
            (task.id, entry.url.clone())
        };
        let viewport = self.effective_viewport(id);
        let (dom, styles, revision, layout) = {
            let document = self
                .kernel
                .state
                .documents
                .get_mut(&(id.0, doc.0))
                .ok_or(KernelError::NotFound(id))?;
            document.set_viewport(viewport);
            let revision = u32::try_from(document.styled().dom().revision()).unwrap_or(u32::MAX);
            let layout = document.layout().map(|tree| (**tree).clone());
            (document.styled().dom().clone(), document.styled().styles().clone(), revision, layout)
        };
        let base = zl_net::parse(&url).unwrap_or_else(|_| {
            zl_net::parse("about:blank").expect("关于空白地址必须可解析")
        });
        // 借用同一 Kernel 的两个不相交字段：时间线与模型闸门。
        let now_ns = self.kernel.monotonic_ns();
        let snapshot = {
            let timeline = &mut self
                .kernel
                .state
                .tasks
                .get_mut(&id.0)
                .ok_or(KernelError::NotFound(id))?
                .timeline;
            extract_with_context(
                &dom,
                &styles,
                &base,
                task_id,
                doc,
                &zl_semantic::ExtractOptions::default(),
                &self.kernel.model_gate,
                timeline,
                now_ns,
                template,
                goal,
            )
        };
        // 模板的纯选择器字段走带上下文的包装入口，保证每条记录可回溯。
        let mut snapshot = snapshot;
        if let Some(tpl) = template {
            let doc_ref = zl_semantic::DocRef { task_id, doc_id: doc, revision };
            match apply_template_with(&dom, &styles, layout.as_ref(), tpl, &doc_ref, &url) {
                Ok(records) => snapshot.extras.extend(records),
                // `NeedsLayout` 是升级信号（D-23）：升级已在步前完成，这里不重复报错。
                Err(zl_semantic::ExtractError::NeedsLayout { .. }) => {}
            }
        }
        // H05/E-A1：任务挂了提取器就在语义步末执行一次 Wasm 提取；输出并入
        // extras 并标注来源（Source.extractor = "wasm:<名>"），失败降级为时间
        // 线事件，不影响快照其余分组（D-34 组件级，任务不必然失败）。
        let snapshot_id = format!("snap-{}-r{}-s{}", task_id.0, revision, self.step_seq);
        if self
            .kernel
            .state
            .tasks
            .get(&id.0)
            .and_then(|task| task.extractor.clone())
            .is_some()
        {
            let dom_json = zl_json::to_string(&dom.to_json());
            let records = crate::wasm_bridge::run_for_task(
                self.kernel,
                id,
                doc,
                &dom_json,
                revision,
                &snapshot_id,
                &url,
            );
            snapshot.extras.extend(records);
        }
        let now = self.kernel.monotonic_ns();
        let mut data = Value::object();
        data.insert("category", Value::String("SemanticExtract".to_string()));
        data.insert("snapshot_id", Value::String(snapshot_id.clone()));
        data.insert("doc", Value::Int(i64::from(doc.0)));
        data.insert("revision", Value::Int(i64::from(snapshot.doc.revision)));
        data.insert(
            "viewport",
            Value::String(format!("{}x{}", viewport.width as u32, viewport.height as u32)),
        );
        self.push_event(id, data, now);
        self.kernel.record_semantic_snapshot(id, doc, snapshot.clone(), snapshot_id);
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
        // 连续升级计数：本步未升级才清零，让连续升级能累计到阈值触发建议（M-05）。
        // 升级发生在 elevate()，那里已经加过一次，步末只负责在未升级时归零。
        if !self.elevated_this_step {
            if let Some(task) = self.kernel.state.tasks.get_mut(&id.0) {
                task.consecutive_elevations = 0;
            }
        }
        Ok(())
    }

    /// 完整一步：判定 → 升级 → 动作 → 提取 → 降级。
    pub fn run_step(&mut self, id: TaskId, step: Step) -> Result<StepReport, KernelError> {
        let need = self.prepare(id, &step)?;
        let _change = self.elevate(id, &need)?;
        let (docs, template, goal) = {
            let task = self.kernel.state.tasks.get(&id.0).ok_or(KernelError::NotFound(id))?;
            let template = step.template.as_ref().map(zl_semantic::from_task_template);
            (
                task.documents.iter().map(|entry| entry.doc_id).collect::<Vec<_>>(),
                template,
                goal_text(task),
            )
        };
        let monotonic = self.kernel.monotonic_ns();
        let report = execute_step(self.kernel, id, step, &|| monotonic).map_err(KernelError::Sched)?;
        for doc in docs {
            let _ = self.extract_and_store_with(id, doc, template.as_ref(), goal.as_deref())?;
        }
        self.finish(id)?;
        Ok(report)
    }

    /// D-19：优先任务规格的视口，没有任务规格时回退内核标称视口。
    fn effective_viewport(&self, id: TaskId) -> Viewport {
        self.kernel
            .state
            .tasks
            .get(&id.0)
            .map(|task| task.viewport)
            .unwrap_or_else(|| self.kernel.config().nominal_viewport)
    }

    fn push_event(&mut self, id: TaskId, data: Value, now: u64) {
        if let Some(task) = self.kernel.state.tasks.get_mut(&id.0) {
            task.timeline.push(TimelineKind::NetEvent, data, now, None);
        }
    }
}

/// 目标里带「完成判断」时才调用 `assess_goal`（D-24 触发条件）。
fn goal_text(task: &Task) -> Option<String> {
    match task.goal {
        Goal::Script => Some("脚本目标应当在步骤完成后判断是否达成".to_string()),
        Goal::Natural => Some("自然语言目标应当判断是否达成".to_string()),
        Goal::Driven => None,
    }
}

fn reason_values(need: &RenderNeed) -> Value {
    Value::Array(
        need.reasons
            .iter()
            // 并列稳定原因码与中文描述（G08 四要素，如 `R-L1-b 指针动作 click 需要布局`）。
            .map(|reason| Value::String(zl_task::render_need::reason_text(reason)))
            .collect(),
    )
}
