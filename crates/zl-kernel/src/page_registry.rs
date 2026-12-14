//! 共享页面注册表（一期 D-199 / D-200 / D-206 / D-209）。
//!
//! 这里定义「一个页面只有一个真相源」的全部类型：`SharedPage` 是唯一持有
//! [`Page`] 的容器；`BrowserShell` 与 [`crate::Kernel`] 各持一个 `Arc` 句柄，
//! 不再复制 `Dom`/`StyleTree`。页面身份（`page_id` / 合成 `task_id` / 合成
//! `doc_id`）只在本进程内有效，合成号落在高半区，不进任务表与文档表。
//!
//! 锁顺序（§5.3）：**先 `Mutex<PageRegistry>`，取到 `PageRecord` 克隆后立即
//! 释放，再锁 `SharedPage`**；禁止 `Page → PageRegistry` 反向锁。

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};

use zl_engine::Page;
use zl_netctx::NetworkContextId;
use zl_platform::WindowKey;
use zl_task::{DocId, TaskId};

/// 页面唯一句柄：整棵树只活在这一个 `Mutex<Page>` 里（D-200）。
pub type SharedPage = Arc<Mutex<Page>>;

/// 进程内页面号：从 1 起单调递增，关窗不复用（§3.3）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PageId(pub u64);

impl PageId {
    /// 页面号的整数值。
    pub fn get(self) -> u64 {
        self.0
    }
}

impl std::fmt::Display for PageId {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "P-{}", self.0)
    }
}

/// 一个页面的三重身份：真实页面号 + 仅用于语义溯源的合成任务号/文档号。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageIdentity {
    /// 进程内页面号。
    pub page_id: PageId,
    /// 合成任务号，仅作语义快照溯源，不进任务表。
    pub task_id: TaskId,
    /// 合成文档号，仅作页面 DOM 身份，不进任务文档表。
    pub doc_id: DocId,
}

/// 一条页面登记记录（全部字段可克隆，便于「先出锁再锁页面」）。
#[derive(Debug, Clone)]
pub struct PageRecord {
    /// 页面身份。
    pub identity: PageIdentity,
    /// 调用方请求的原始地址。
    pub requested_url: String,
    /// 跟随 3xx / 0 秒 meta 刷新后的落地地址。
    pub final_url: String,
    /// 页面标题。
    pub title: String,
    /// 承载该页面的窗口号。
    pub window_id: WindowKey,
    /// 共享页面句柄；只转发，不复制 DOM。
    pub page: SharedPage,
    /// 当前滚动位置。
    pub scroll: (f32, f32),
    /// 当前缩放倍率。
    pub zoom: f32,
    /// 对应窗口是否仍存在。
    pub has_active_window: bool,
    /// 最近一次被触摸的单调计数（选当前页用）。
    pub active_tick: u64,
    /// 是否已关窗；关窗后不再对外枚举与读取。
    pub closed: bool,
}

/// 页面类 API 的错误；dispatch 侧映射为既有十枚错误码（D-212）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PageError {
    /// 页面不存在或已关闭。
    NotFound(String),
    /// 数据版本过期。
    Stale(String),
    /// 当前没有 GUI 网络上下文或页面宿主。
    NoGui(String),
    /// 入参非法。
    InvalidParams(String),
    /// 内核内部错误（含 URL 解析失败）。
    Internal(String),
}

impl std::fmt::Display for PageError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PageError::NotFound(message) => write!(formatter, "页面不存在：{message}"),
            PageError::Stale(message) => write!(formatter, "页面数据已过期：{message}"),
            PageError::NoGui(message) => write!(formatter, "当前没有 GUI：{message}"),
            PageError::InvalidParams(message) => write!(formatter, "参数不合法：{message}"),
            PageError::Internal(message) => write!(formatter, "页面内核错误：{message}"),
        }
    }
}

impl std::error::Error for PageError {}

/// `SharedPage` 的转发扩展：Rust 不允许给类型别名写 inherent impl，
/// 因此用本地 trait 承载 `read/write` 三个转发入口；导入本 trait 后
/// `shared.read(...)` / `shared.write(...)` 的调用语法与 §3.1 完全一致。
pub trait SharedPageExt: Sized {
    /// 用一份已经解析好的页面建立唯一句柄。
    fn new(page: Page) -> Self;

    /// 只读借用页面；锁中毒时恢复内部值并继续，不 panic（§5.3）。
    fn read<R>(&self, work: impl FnOnce(&Page) -> R) -> R;

    /// 可变借用页面；锁中毒时恢复内部值并继续，不 panic（§5.3）。
    fn write<R>(&self, work: impl FnOnce(&mut Page) -> R) -> R;
}

impl SharedPageExt for SharedPage {
    fn new(page: Page) -> SharedPage {
        Arc::new(Mutex::new(page))
    }

    fn read<R>(&self, work: impl FnOnce(&Page) -> R) -> R {
        let guard = self.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        work(&guard)
    }

    fn write<R>(&self, work: impl FnOnce(&mut Page) -> R) -> R {
        let mut guard: MutexGuard<'_, Page> =
            self.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        work(&mut guard)
    }
}

/// 页面身份分配器与登记簿。
///
/// 所有页面工具都通过 [`crate::Kernel`] 的 `&self` 方法访问这里，因此
/// `Arc<Kernel>` 的现有用法、CLI 与测试线程模型都不需要改造。
#[derive(Debug)]
pub struct PageRegistry {
    /// 下一个页面号（从 1 起）。
    next_page_id: u64,
    /// 全部记录（含已关闭的，键有序保证 `list` 顺序稳定）。
    records: BTreeMap<PageId, PageRecord>,
    /// 最近被触摸的页面号。
    active: Option<PageId>,
    /// 单调递增的活动计数。
    active_tick: u64,
    /// GUI 侧的网络上下文；没有时应答 `NoGui`。
    gui_context: Option<NetworkContextId>,
}

impl Default for PageRegistry {
    fn default() -> PageRegistry {
        PageRegistry::new()
    }
}

impl PageRegistry {
    /// 建一个没有页面、没有 GUI 上下文的空注册表。
    pub fn new() -> PageRegistry {
        PageRegistry {
            next_page_id: 1,
            records: BTreeMap::new(),
            active: None,
            active_tick: 0,
            gui_context: None,
        }
    }

    /// GUI 侧网络上下文（没有 GUI 时为 `None`）。
    pub fn gui_context(&self) -> Option<NetworkContextId> {
        self.gui_context
    }

    /// 设置 GUI 侧网络上下文（由 `Kernel::set_gui_context` 调用）。
    pub fn set_gui_context(&mut self, context: NetworkContextId) {
        self.gui_context = Some(context);
    }

    /// 分配一个页面身份：页面号从 1 起，合成任务号与文档号在高半区。
    pub fn allocate(&mut self) -> PageIdentity {
        let raw = self.next_page_id;
        self.next_page_id = self.next_page_id.saturating_add(1);
        PageIdentity {
            page_id: PageId(raw),
            task_id: TaskId(0x4000_0000_0000_0000 + raw),
            doc_id: DocId(0x8000_0000 + raw as u32),
        }
    }

    /// 登记一份已加载的页面并置为活动页。
    pub fn register(
        &mut self,
        identity: PageIdentity,
        page: SharedPage,
        requested_url: String,
        final_url: String,
        title: String,
        window_id: WindowKey,
    ) -> PageRecord {
        self.active_tick = self.active_tick.saturating_add(1);
        let record = PageRecord {
            identity,
            requested_url,
            final_url,
            title,
            window_id,
            page,
            scroll: (0.0, 0.0),
            zoom: 1.0,
            has_active_window: true,
            active_tick: self.active_tick,
            closed: false,
        };
        self.active = Some(identity.page_id);
        self.records.insert(identity.page_id, record.clone());
        record
    }

    /// 同窗口导航/刷新：保留身份，替换页面句柄并把版本抬到 `revision_floor`。
    pub fn replace_page(
        &mut self,
        page_id: PageId,
        page: SharedPage,
        final_url: String,
        title: String,
        revision_floor: u64,
    ) -> Result<PageRecord, PageError> {
        let old = self.get(page_id)?;
        page.write(|loaded| loaded.dom_mut().advance_revision_to(revision_floor));
        self.active_tick = self.active_tick.saturating_add(1);
        let mut record = old;
        record.page = page;
        record.final_url = final_url;
        record.title = title;
        record.active_tick = self.active_tick;
        self.records.insert(page_id, record.clone());
        self.active = Some(page_id);
        Ok(record)
    }

    /// 关窗：标记记录关闭，并从当前页候选中移除（不复用页面号）。
    pub fn retire(&mut self, page_id: PageId) {
        if let Some(record) = self.records.get_mut(&page_id) {
            record.closed = true;
            record.has_active_window = false;
        }
        if self.active == Some(page_id) {
            self.active = None;
        }
    }

    /// 触摸页面：把活动计数推到最大，使其成为缺省「当前页」。
    pub fn touch(&mut self, page_id: PageId) {
        self.active_tick = self.active_tick.saturating_add(1);
        if let Some(record) = self.records.get_mut(&page_id) {
            record.active_tick = self.active_tick;
            record.has_active_window = true;
            self.active = Some(page_id);
        }
    }

    /// 更新外壳同步过来的视口状态（滚动与缩放）。
    pub fn set_view(&mut self, page_id: PageId, scroll: (f32, f32), zoom: f32) {
        if let Some(record) = self.records.get_mut(&page_id) {
            record.scroll = scroll;
            record.zoom = zoom;
        }
    }

    /// 按页面号读取；不存在或已关闭都报 `NotFound`。
    pub fn get(&self, page_id: PageId) -> Result<PageRecord, PageError> {
        match self.records.get(&page_id) {
            Some(record) if !record.closed => Ok(record.clone()),
            _ => Err(PageError::NotFound(format!("页面 {page_id} 不存在或已关闭"))),
        }
    }

    /// 缺省当前页：未关闭记录中 `active_tick` 最大者，并列取页面号最大者。
    pub fn current(&self) -> Result<PageRecord, PageError> {
        if let Some(id) = self.active {
            if let Ok(record) = self.get(id) {
                return Ok(record);
            }
        }
        self.records
            .values()
            .filter(|record| !record.closed)
            .max_by(|left, right| {
                left.active_tick
                    .cmp(&right.active_tick)
                    .then_with(|| left.identity.page_id.cmp(&right.identity.page_id))
            })
            .cloned()
            .ok_or_else(|| PageError::NotFound("当前没有已打开的页面".to_string()))
    }

    /// 全部未关闭页面，按页面号升序。
    pub fn list(&self) -> Vec<PageRecord> {
        self.records
            .values()
            .filter(|record| !record.closed)
            .cloned()
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 编译期断言：新增 `Mutex<PageRegistry>` 后 `Kernel` 仍可跨线程发送。
    fn assert_send<T: Send>() {}

    #[test]
    fn 内核与共享页面句柄保持_send() {
        assert_send::<crate::Kernel>();
        assert_send::<SharedPage>();
    }

    #[test]
    fn 身份分配从一起且合成号在高半区() {
        let mut registry = PageRegistry::new();
        let first = registry.allocate();
        let second = registry.allocate();
        assert_eq!(first.page_id, PageId(1));
        assert_eq!(second.page_id, PageId(2));
        assert_eq!(first.task_id.0, 0x4000_0000_0000_0001);
        assert_eq!(first.doc_id.0, 0x8000_0001);
    }

    #[test]
    fn 活动页按最近触摸切换且关窗后不再可枚举() {
        let mut registry = PageRegistry::new();
        let page = zl_engine::Page::load(b"<title>First</title>", zl_engine::Viewport { width: 100.0, height: 100.0 }, &zl_text::BitmapFont);
        let shared = <SharedPage as SharedPageExt>::new(page);
        let first_id = registry.allocate();
        let first = registry.register(first_id, shared.clone(), "a".into(), "a".into(), "甲".into(), WindowKey(1));
        let second_id = registry.allocate();
        let second = registry.register(second_id, shared.clone(), "b".into(), "b".into(), "乙".into(), WindowKey(2));
        assert_eq!(registry.current().expect("应当有当前页").identity.page_id, second.identity.page_id);
        registry.touch(first.identity.page_id);
        assert_eq!(registry.current().expect("应当有当前页").identity.page_id, first.identity.page_id);
        registry.retire(first.identity.page_id);
        assert_eq!(registry.list().len(), 1);
        assert!(registry.get(first.identity.page_id).is_err(), "关窗后不得再读到旧页");
    }
}
