//! GUI 侧共享页面宿主与本地服务泵（D-199 / D-201 / D-207 / Q3）。
//!
//! `Kernel: Send` 但 `!Sync`，因此内核与本地服务只放在 **GUI 线程**的
//! thread-local 里，由事件循环逐帧轮询一请求一短连；不另起线程持有内核，
//! 也不给 `run_window_set_loop` 增加参数（冻结的源码指纹要求调用点原样）。
//!
//! `page.open` 的 `present_page` 只在 GUI 线程内执行：新开一个窗口并成为
//! 活动窗口，原窗口不被打断；开窗失败时内核不会收到 `commit_page`。

use std::cell::RefCell;

use zl_api::{write_handshake, GuiLocalService, Kernel, PageOpenHost, ServerError};
use zl_platform::{Cursor, Window, WindowKey, WindowSet};
use zl_text::TextEngine;

use crate::{refresh_slot, BrowserShell, Location, TaskStrip, WindowSlot};

thread_local! {
    /// GUI 线程独占的内核：页面注册表的唯一持有者。
    static GUI_KERNEL: RefCell<Option<Kernel>> = const { RefCell::new(None) };
    /// GUI 线程独占的回环服务（非阻塞 listener + 内存令牌表）。
    static GUI_SERVICE: RefCell<Option<GuiLocalService>> = const { RefCell::new(None) };
    /// 新窗口的默认尺寸（与启动参数一致）。
    static GUI_SIZE: RefCell<(u32, u32)> = const { RefCell::new((1024, 720)) };
}

/// 在 GUI 线程上以只读方式访问内核；无 GUI 运行时返回 `None`。
pub fn with_gui_kernel<R>(work: impl FnOnce(&Kernel) -> R) -> Option<R> {
    GUI_KERNEL.with(|slot| slot.borrow().as_ref().map(work))
}

/// 把外壳当前页面登记进共享注册表；同窗口导航保留身份并抬升版本（§5.1）。
///
/// 返回登记后的页面号；无 GUI 运行时返回 `None`，离线外壳行为零改。
pub fn register_shell_page(
    page: zl_api::SharedPage,
    page_id: Option<zl_api::PageId>,
    requested_url: String,
    final_url: String,
    title: String,
    window_id: WindowKey,
) -> Option<zl_api::PageId> {
    with_gui_kernel(|kernel| match page_id {
        Some(id) => kernel
            .replace_page(id, page.clone(), final_url.clone(), title.clone())
            .map(|record| record.identity.page_id)
            .unwrap_or_else(|_| {
                kernel
                    .register_page(page, requested_url, final_url, title, window_id)
                    .identity
                    .page_id
            }),
        None => kernel
            .register_page(page, requested_url, final_url, title, window_id)
            .identity
            .page_id,
    })
}

/// 关窗时同步注销注册记录；不再对外枚举与读取（§5.1）。
pub fn retire_shell_page(page_id: Option<zl_api::PageId>) {
    if let Some(id) = page_id {
        let _ = with_gui_kernel(|kernel| kernel.retire_page(id));
    }
}

/// 启动 GUI 运行时：绑定回环服务、原子写握手文件。
///
/// 窗口循环结束后必须调用 [`teardown_gui_runtime`] 清理握手与监听。
pub fn setup_gui_runtime(width: u32, height: u32) -> Result<(), String> {
    if with_gui_kernel(|_| ()).is_some() {
        return Ok(());
    }
    let mut kernel = Kernel::new();
    // 页面加载与 API 分发共用这一个内核；不另建第二个页面数据源（§12）。
    let human = kernel.human();
    let context = kernel
        .create_context(&human, "GUI 页面服务")
        .map_err(|error| format!("建立 GUI 网络上下文失败：{error}"))?;
    kernel.set_gui_context(context);
    let scopes: Vec<String> = zl_api::KNOWN_SCOPES
        .iter()
        .map(|scope| scope.to_string())
        .collect();
    let (service, handshake) = GuiLocalService::bind(&mut kernel, "GUI 本地只读服务", &scopes)
        .map_err(|error| error.to_string())?;
    write_handshake(&handshake).map_err(|error| error.to_string())?;
    GUI_KERNEL.with(|slot| *slot.borrow_mut() = Some(kernel));
    GUI_SERVICE.with(|slot| *slot.borrow_mut() = Some(service));
    GUI_SIZE.with(|slot| *slot.borrow_mut() = (width, height));
    Ok(())
}

/// 停止 GUI 运行时：删除握手文件并关闭监听（正常退出与降级都走这里）。
pub fn teardown_gui_runtime() {
    GUI_SERVICE.with(|slot| {
        if let Some(service) = slot.borrow_mut().take() {
            service.shutdown();
        }
    });
    GUI_KERNEL.with(|slot| {
        let _ = slot.borrow_mut().take();
    });
}

/// 事件循环内轮询一条 GUI 本地短连；页面 `tools/call` 可同步开窗。
///
/// 返回本轮服务的请求数（0 或 1）；任何错误都不影响窗口帧循环（§5.3）。
pub(crate) fn pump_gui_service(
    set: &mut WindowSet,
    slots: &mut Vec<WindowSlot>,
    tasks: &mut TaskStrip,
    text: &dyn TextEngine,
) -> usize {
    GUI_SERVICE.with(|service_slot| {
        GUI_KERNEL.with(|kernel_slot| {
            let mut service = service_slot.borrow_mut();
            let mut kernel = kernel_slot.borrow_mut();
            let (Some(service), Some(kernel)) = (service.as_mut(), kernel.as_mut()) else {
                return 0;
            };
            let (width, height) = GUI_SIZE.with(|slot| *slot.borrow());
            let mut host = WindowOpenHost::new(set, slots, tasks, text, width, height);
            match service.poll_one_with_host(kernel, Some(&mut host)) {
                Ok(count) => count,
                Err(ServerError::Closed) => 0,
                Err(_) => 0,
            }
        })
    })
}

/// 事件循环内把某个窗口置为活动页（导航、刷新、键鼠事件共用）。
pub fn touch_page(page_id: Option<zl_api::PageId>) {
    if let Some(id) = page_id {
        let _ = with_gui_kernel(|kernel| kernel.touch_page(id));
    }
}

/// GUI 侧窗口宿主：持有事件循环内的可变窗口集合借用。
pub struct GuiPageHost<'a> {
    /// 当期的窗口集合（与事件循环同一线程）。
    windows: &'a mut WindowSet,
    /// 布局与绘制共用的文本引擎。
    text: &'a dyn TextEngine,
    /// 新窗口的内容宽度。
    width: u32,
    /// 新窗口的内容高度（含工具栏）。
    height: u32,
}

impl std::fmt::Debug for GuiPageHost<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("GuiPageHost")
            .field("text", &"[dyn TextEngine]")
            .field("size", &(self.width, self.height))
            .finish_non_exhaustive()
    }
}

impl<'a> GuiPageHost<'a> {
    /// 用事件循环内的窗口集合与文本引擎构造宿主。
    pub fn new(windows: &'a mut WindowSet, text: &'a dyn TextEngine, width: u32, height: u32) -> GuiPageHost<'a> {
        GuiPageHost { windows, text, width, height }
    }

    /// 借用窗口集合（只读诊断用）。
    pub fn windows(&self) -> &WindowSet {
        self.windows
    }

    /// 借用文本引擎。
    pub fn text(&self) -> &dyn TextEngine {
        self.text
    }

    /// 新窗口尺寸。
    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// 取窗口集合的可变借用。
    pub fn windows_mut(&mut self) -> &mut WindowSet {
        self.windows
    }

    /// 当前窗口集合中下一个将分配的窗口号（诊断用）。
    pub fn next_window_key(&self) -> WindowKey {
        self.windows.next_key()
    }
}

/// `PageOpenHost` 的事件循环内实现：开窗 + 建外壳 + 登记任务条。
///
/// 窗口失败时不 `tasks.open`、不 `slots.push`，也不调用 `Kernel::commit_page`，
/// 因此不会留下只有 AI 能读到的幽灵页（D-207）。
pub(crate) struct WindowOpenHost<'a, 'b, 'c, 'd> {
    set: &'a mut WindowSet,
    slots: &'b mut Vec<WindowSlot>,
    tasks: &'c mut TaskStrip,
    text: &'d dyn TextEngine,
    width: u32,
    height: u32,
}

impl std::fmt::Debug for WindowOpenHost<'_, '_, '_, '_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("WindowOpenHost")
            .field("size", &(self.width, self.height))
            .finish_non_exhaustive()
    }
}

impl<'a, 'b, 'c, 'd> WindowOpenHost<'a, 'b, 'c, 'd> {
    fn new(
        set: &'a mut WindowSet,
        slots: &'b mut Vec<WindowSlot>,
        tasks: &'c mut TaskStrip,
        text: &'d dyn TextEngine,
        width: u32,
        height: u32,
    ) -> Self {
        WindowOpenHost { set, slots, tasks, text, width, height }
    }
}

impl PageOpenHost for WindowOpenHost<'_, '_, '_, '_> {
    fn present_page(&mut self, prepared: zl_api::PreparedPage) -> Result<WindowKey, String> {
        let title = format!("烛龙浏览器 — {}", prepared.title);
        let window = Window::open(&title, self.width, self.height)
            .map_err(|error| format!("无法为新页面打开窗口：{error}"))?;
        let page_id = prepared.identity.page_id;
        let location = if prepared.requested_url.to_ascii_lowercase().starts_with("file://") {
            match zl_platform::path::file_url_to_path(&prepared.requested_url) {
                Ok(path) => Location::File(path),
                Err(_) => Location::Url(prepared.requested_url.clone()),
            }
        } else {
            Location::Url(prepared.requested_url.clone())
        };
        let mut shell = BrowserShell::from_shared_page(
            prepared.page,
            page_id,
            prepared.final_url.clone(),
            &location,
            self.width,
            self.height,
            None,
        );
        let key = self.set.attach(window);
        shell.window_key = Some(key);
        if !self.tasks.open(key) {
            self.set.close(key);
            return Err("新窗口登记失败".to_string());
        }
        self.tasks.focus(key);
        self.slots.push(WindowSlot { key, shell, cursor: Cursor::Arrow });
        if let Some(slot) = self.slots.last_mut() {
            refresh_slot(self.set, slot, self.text);
        }
        Ok(key)
    }
}
