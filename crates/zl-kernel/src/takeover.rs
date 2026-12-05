//! 「在窗口中打开」人接管（G09 / G-02）：只升模式，不改状态、不触碰 DOM。

use zl_json::to_string as json_to_string;
use zl_task::{DocId, Mode, TaskId, TaskState};

use crate::kernel::{Kernel, KernelError};

impl Kernel {
    /// 把 Semantic / Headless 任务切到 GUI；`WaitingForInput` 由人主动决定，不自动升级。
    ///
    /// 返回切换后的模式与未改变的状态。DOM 快照在切换前后逐字节比较，
    /// 不一致时返回中文错误（不让静默破坏 G-02）。
    pub fn open_in_window(&mut self, who: zl_principal::PrincipalId, id: TaskId) -> Result<(Mode, TaskState), KernelError> {
        let before_state = self
            .state
            .tasks
            .get(&id.0)
            .ok_or(KernelError::NotFound(id))?
            .state;
        let before = self.document_snapshots(id);
        let mode = self.switch_mode(who, id, Mode::Gui)?;
        let after_state = self
            .state
            .tasks
            .get(&id.0)
            .ok_or(KernelError::NotFound(id))?
            .state;
        let after = self.document_snapshots(id);
        if before != after || before_state != after_state {
            return Err(KernelError::Io("接管过程中状态或文档发生变化，已拒绝继续".to_string()));
        }
        Ok((mode, after_state))
    }

    /// 只读导出当前任务全部文档的 DOM JSON 字符串，供接管前后逐字节比较。
    fn document_snapshots(&self, id: TaskId) -> Vec<(DocId, String)> {
        let docs: Vec<DocId> = self
            .state
            .tasks
            .get(&id.0)
            .map(|task| task.documents.iter().map(|entry| entry.doc_id).collect())
            .unwrap_or_default();
        docs.into_iter()
            .filter_map(|doc| {
                self.state
                    .documents
                    .get(&(id.0, doc.0))
                    .map(|document| (doc, json_to_string(&document.styled().dom().to_json())))
            })
            .collect()
    }
}
