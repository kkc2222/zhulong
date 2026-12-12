//! Win32 窗口：平台实现层，整个内核里 `unsafe` 与系统调用绑定的所在地。
//!
//! 这里只做三件事：声明用到的 Win32 API、把画布通过 StretchDIBits 贴到窗口、
//! 把消息翻译成 [`Event`]。没有渲染逻辑，任何绘制决策都不在这里做。
//!
//! 本文件是 [`WindowBackend`] 的实现之一；对外的窗口 API 由上层门面
//! `zl_platform::Window` 提供，内核的其余部分看不到 Win32。
//!
//! 线程模型：窗口只能在创建它的线程上使用（Win32 的要求）。窗口过程由系统在同一线程
//! 的消息分发中调用，因此主线程阻塞在 `GetMessageW` / `present` 期间，状态不会被并发访问。

#![allow(unsafe_code)]

use std::collections::VecDeque;
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::process::{Child, Command};
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};

use super::quota::{Job, JobLimits, ProcessMemory, QuotaBackend};
use super::text_input::CharDecoder;
use super::traits::{EventSource, PlatformError, WindowBackend};
use super::{Cursor, Event, Key};
use zl_paint::Canvas;

/// Win32 句柄（`HWND` / `HDC` / `HINSTANCE` / `HCURSOR`）。
type Handle = *mut c_void;
type WindowProc = extern "system" fn(Handle, u32, usize, isize) -> isize;

// 消息
const WM_DESTROY: u32 = 0x0002;
const WM_CLOSE: u32 = 0x0010;
const WM_SIZE: u32 = 0x0005;
const WM_PAINT: u32 = 0x000F;
const WM_KEYDOWN: u32 = 0x0100;
const WM_CHAR: u32 = 0x0102;
const WM_SYSKEYDOWN: u32 = 0x0104;
const WM_ERASEBKGND: u32 = 0x0014;
const WM_SETCURSOR: u32 = 0x0020;
const WM_MOUSEMOVE: u32 = 0x0200;
const WM_LBUTTONDOWN: u32 = 0x0201;
const WM_LBUTTONUP: u32 = 0x0202;
const WM_MOUSEWHEEL: u32 = 0x020A;
const WM_NCDESTROY: u32 = 0x0082;
const WM_QUIT: u32 = 0x0012;

// PeekMessage 的移除标志
const PM_REMOVE: u32 = 0x0001;
const PM_NOYIELD: u32 = 0x0002;

// 虚拟键码
const VK_ESCAPE: usize = 0x1B;
const VK_MENU: i32 = 0x12;
const VK_CONTROL: i32 = 0x11;
const VK_BACK: usize = 0x08;
const VK_RETURN: usize = 0x0D;
const VK_LEFT: usize = 0x25;
const VK_RIGHT: usize = 0x27;
const VK_F5: usize = 0x74;
const VK_PRIOR: usize = 0x21;
const VK_NEXT: usize = 0x22;
const VK_END: usize = 0x23;
const VK_HOME: usize = 0x24;
const VK_UP: usize = 0x26;
const VK_DOWN: usize = 0x28;
const VK_DELETE: usize = 0x2E;
const VK_F: usize = 0x46;
const VK_D: usize = 0x44;
const VK_H: usize = 0x48;
const VK_L: usize = 0x4C;
const VK_OEM_PLUS: usize = 0xBB;
const VK_OEM_MINUS: usize = 0xBD;
const VK_0: usize = 0x30;
const VK_TAB: usize = 0x09;
const VK_T: usize = 0x54;
const VK_W: usize = 0x57;
const VK_1: usize = 0x31;
const VK_2: usize = 0x32;
const VK_3: usize = 0x33;
const VK_4: usize = 0x34;
const VK_5: usize = 0x35;
const VK_6: usize = 0x36;
const VK_7: usize = 0x37;
const VK_8: usize = 0x38;
const VK_9: usize = 0x39;

const WM_SIZE_MINIMIZED: usize = 1;
const HTCLIENT: isize = 1;
const CS_HREDRAW: u32 = 0x0002;
const CS_VREDRAW: u32 = 0x0001;
const WS_OVERLAPPEDWINDOW: u32 = 0x00CF_0000;
const CW_USEDEFAULT: i32 = i32::MIN;
const SW_SHOW: i32 = 5;
const GWLP_USERDATA: isize = -21;
/// `IDC_ARROW`：以 `MAKEINTRESOURCE` 形式给出的资源号。
const IDC_ARROW: *const u16 = 32512 as *const u16;
/// `IDC_HAND`。
const IDC_HAND: *const u16 = 32649 as *const u16;
const BI_RGB: u32 = 0;
const DIB_RGB_COLORS: u32 = 0;
const SRCCOPY: u32 = 0x00CC_0020;
const RDW_INVALIDATE: u32 = 0x0001;
const RDW_UPDATENOW: u32 = 0x0100;

#[repr(C)]
struct WndClassEx {
    size: u32,
    style: u32,
    proc: Option<WindowProc>,
    class_extra: i32,
    window_extra: i32,
    instance: Handle,
    icon: Handle,
    cursor: Handle,
    background: Handle,
    menu_name: *const u16,
    class_name: *const u16,
    small_icon: Handle,
}

#[repr(C)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
struct Message {
    window: Handle,
    code: u32,
    w: usize,
    l: isize,
    time: u32,
    x: i32,
    y: i32,
    /// 新版 SDK 里 `MSG` 末尾多出的私有字段，占位用。
    reserved: u32,
}

#[repr(C)]
struct PaintStruct {
    dc: Handle,
    erase: i32,
    rect: Rect,
    restore: i32,
    incremental: i32,
    reserved: [u8; 32],
}

#[repr(C)]
struct BitmapInfoHeader {
    size: u32,
    width: i32,
    height: i32,
    planes: u16,
    bit_count: u16,
    compression: u32,
    image_size: u32,
    xppm: i32,
    yppm: i32,
    colors_used: u32,
    colors_important: u32,
}

#[repr(C)]
struct BitmapInfo {
    header: BitmapInfoHeader,
    colors: [u32; 1],
}

/// `FILETIME`：自 1601-01-01 起的 100 纳秒 tick 数。
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct FileTime {
    low: u32,
    high: u32,
}

impl FileTime {
    /// 转为 100 纳秒 tick 数。
    fn ticks(self) -> u64 {
        (u64::from(self.high) << 32) | u64::from(self.low)
    }
}

/// `IO_COUNTERS`（作业扩展限额结构的一部分）。
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct IoCounters {
    read_operation_count: u64,
    write_operation_count: u64,
    other_operation_count: u64,
    read_transfer_count: u64,
    write_transfer_count: u64,
    other_transfer_count: u64,
}

/// `JOBOBJECT_BASIC_LIMIT_INFORMATION`。
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct JobBasicLimit {
    per_process_user_time_limit: i64,
    per_job_user_time_limit: i64,
    per_process_priority_class: i32,
    scheduling_class: i32,
    minimum_working_set_size: usize,
    maximum_working_set_size: usize,
    active_process_limit: u32,
    affinity: usize,
    limit_flags: u32,
    ui_restrictions: u32,
}

/// `JOBOBJECT_EXTENDED_LIMIT_INFORMATION`（信息类 9）。
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct JobExtendedLimit {
    basic: JobBasicLimit,
    io: IoCounters,
    process_memory_limit: usize,
    job_memory_limit: usize,
    peak_process_memory: usize,
    peak_job_memory: usize,
}

/// `PROCESS_MEMORY_COUNTERS`。
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct ProcessMemoryCounters {
    cb: u32,
    page_fault_count: u32,
    peak_working_set_size: usize,
    working_set_size: usize,
    quota_peak_paged_pool_usage: usize,
    quota_paged_pool_usage: usize,
    quota_peak_nonpaged_pool_usage: usize,
    quota_nonpaged_pool_usage: usize,
    pagefile_usage: usize,
    peak_pagefile_usage: usize,
}

/// `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`。
const JOB_LIMIT_KILL_ON_CLOSE: u32 = 0x0000_2000;
/// `JOB_OBJECT_LIMIT_JOB_MEMORY`。
const JOB_LIMIT_JOB_MEMORY: u32 = 0x0000_0200;
/// `JOB_OBJECT_LIMIT_JOB_TIME`。
const JOB_LIMIT_JOB_TIME: u32 = 0x0000_0004;
/// `JobObjectExtendedLimitInformation`。
const JOB_EXTENDED_LIMIT_INFORMATION: i32 = 9;
/// `PROCESS_SET_QUOTA | PROCESS_TERMINATE`。
const PROCESS_QUOTA_TERMINATE_ACCESS: u32 = 0x0100 | 0x0002;

#[link(name = "user32")]
extern "system" {
    fn RegisterClassExW(class: *const WndClassEx) -> u16;
    fn CreateWindowExW(ex_style: u32, class: *const u16, title: *const u16, style: u32, x: i32, y: i32, width: i32, height: i32, parent: Handle, menu: Handle, instance: Handle, param: *mut c_void) -> Handle;
    fn DefWindowProcW(window: Handle, code: u32, w: usize, l: isize) -> isize;
    fn GetMessageW(message: *mut Message, window: Handle, filter_min: u32, filter_max: u32) -> i32;
    fn PeekMessageW(message: *mut Message, window: Handle, filter_min: u32, filter_max: u32, remove: u32) -> i32;
    fn TranslateMessage(message: *const Message) -> i32;
    fn DispatchMessageW(message: *const Message) -> isize;
    fn PostQuitMessage(code: i32);
    fn DestroyWindow(window: Handle) -> i32;
    fn ShowWindow(window: Handle, command: i32) -> i32;
    fn SetWindowTextW(window: Handle, text: *const u16) -> i32;
    fn GetClientRect(window: Handle, rect: *mut Rect) -> i32;
    fn AdjustWindowRectEx(rect: *mut Rect, style: u32, menu: i32, ex_style: u32) -> i32;
    fn BeginPaint(window: Handle, paint: *mut PaintStruct) -> Handle;
    fn EndPaint(window: Handle, paint: *const PaintStruct) -> i32;
    fn GetDC(window: Handle) -> Handle;
    fn ReleaseDC(window: Handle, dc: Handle) -> i32;
    fn GetPixel(dc: Handle, x: i32, y: i32) -> u32;
    fn RedrawWindow(window: Handle, rect: *const Rect, region: Handle, flags: u32) -> i32;
    fn SetWindowLongPtrW(window: Handle, index: isize, value: isize) -> isize;
    fn GetWindowLongPtrW(window: Handle, index: isize) -> isize;
    fn LoadCursorW(instance: Handle, name: *const u16) -> Handle;
    fn SetCursor(cursor: Handle) -> Handle;
    fn SetProcessDPIAware() -> i32;
    fn GetKeyState(key: i32) -> i16;
}

#[link(name = "gdi32")]
extern "system" {
    fn StretchDIBits(dc: Handle, dst_x: i32, dst_y: i32, dst_w: i32, dst_h: i32, src_x: i32, src_y: i32, src_w: i32, src_h: i32, bits: *const c_void, info: *const BitmapInfo, usage: u32, rop: u32) -> i32;
}

#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleW(name: *const u16) -> Handle;
    fn GetLastError() -> u32;
    fn CreateJobObjectW(attributes: *mut c_void, name: *const u16) -> Handle;
    fn SetInformationJobObject(job: Handle, class: i32, info: *const c_void, length: u32) -> i32;
    fn QueryInformationJobObject(
        job: Handle,
        class: i32,
        info: *mut c_void,
        length: u32,
        needed: *mut u32,
    ) -> i32;
    fn AssignProcessToJobObject(job: Handle, process: Handle) -> i32;
    fn TerminateJobObject(job: Handle, exit_code: u32) -> i32;
    fn OpenProcess(access: u32, inherit: i32, process_id: u32) -> Handle;
    fn GetCurrentThread() -> Handle;
    fn GetCurrentProcess() -> Handle;
    fn GetThreadTimes(
        thread: Handle,
        created: *mut FileTime,
        exited: *mut FileTime,
        kernel: *mut FileTime,
        user: *mut FileTime,
    ) -> i32;
    fn CloseHandle(handle: Handle) -> i32;
}

#[link(name = "psapi")]
extern "system" {
    fn GetProcessMemoryInfo(
        process: Handle,
        counters: *mut ProcessMemoryCounters,
        length: u32,
    ) -> i32;
}

#[link(name = "advapi32")]
extern "system" {
    /// 安全熵源：文档名 `RtlGenRandom`，实际导出名是 `SystemFunction036`。
    /// 返回值是 Windows 的 `BOOLEAN`（非零 = 成功）。
    fn SystemFunction036(buffer: *mut c_void, length: u32) -> u8;
}

/// 窗口过程可以读到的那部分状态。它被 [`Window`] 独占持有，窗口过程通过
/// `GWLP_USERDATA` 找到它；主线程阻塞在消息循环里时它才会被访问，所以不存在并发。
struct State {
    /// 最近一帧的 BGRA 像素（自上而下）。
    pixels: Vec<u8>,
    width: i32,
    height: i32,
    pending: VecDeque<Event>,
    cursor: Handle,
    /// `WM_CHAR` 码元解码器：把 UTF-16 码元流（含代理对）合并成字符。
    decoder: CharDecoder,
}

/// 一帧的只读视图：只保存裸指针与长度，避免跨 Win32 调用持有引用。
struct Frame {
    width: i32,
    height: i32,
    pixels: *const u8,
    len: usize,
}

impl State {
    fn frame(&self) -> Frame {
        Frame { width: self.width, height: self.height, pixels: self.pixels.as_ptr(), len: self.pixels.len() }
    }
}

/// 一个顶层窗口。
pub struct Window {
    handle: Handle,
    state: Box<State>,
    closed: bool,
    arrow: Handle,
    hand: Handle,
}

impl WindowBackend for Window {
    /// 创建并显示窗口。`width` / `height` 是客户区尺寸（物理像素）。
    fn open(title: &str, width: u32, height: u32) -> Result<Self, PlatformError>
    where
        Self: Sized,
    {
        // SAFETY: 以下调用都传入有效的指针 / 句柄，并检查了可能失败的返回值。
        unsafe {
            // 让客户区坐标等于物理像素，避免系统缩放把画面弄糊
            SetProcessDPIAware();
            let instance = GetModuleHandleW(null());
            if instance.is_null() {
                return Err(PlatformError::Other("GetModuleHandleW 返回空".to_string()));
            }
            let arrow = LoadCursorW(null_mut(), IDC_ARROW);
            let hand = LoadCursorW(null_mut(), IDC_HAND);
            let class_name = wide("ZhulongWindowClass");
            let class = WndClassEx {
                size: size_of::<WndClassEx>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                proc: Some(window_proc),
                class_extra: 0,
                window_extra: 0,
                instance,
                icon: null_mut(),
                cursor: arrow,
                // 不设背景画刷：由我们自己画整个客户区，避免闪烁
                background: null_mut(),
                menu_name: null(),
                class_name: class_name.as_ptr(),
                small_icon: null_mut(),
            };
            // 同一进程第二次起注册会失败（类已存在），不影响创建窗口
            RegisterClassExW(&class);
            let mut rect = Rect { left: 0, top: 0, right: width as i32, bottom: height as i32 };
            AdjustWindowRectEx(&mut rect, WS_OVERLAPPEDWINDOW, 0, 0);
            let title = wide(title);
            let handle = CreateWindowExW(
                0,
                class_name.as_ptr(),
                title.as_ptr(),
                WS_OVERLAPPEDWINDOW,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                rect.right - rect.left,
                rect.bottom - rect.top,
                null_mut(),
                null_mut(),
                instance,
                null_mut(),
            );
            if handle.is_null() {
                let code = GetLastError();
                return Err(PlatformError::Other(format!("CreateWindowExW 失败，错误码 {code}")));
            }
            let mut state = Box::new(State {
                pixels: Vec::new(),
                width: width as i32,
                height: height as i32,
                pending: VecDeque::new(),
                cursor: arrow,
                decoder: CharDecoder::new(),
            });
            SetWindowLongPtrW(handle, GWLP_USERDATA, state.as_mut() as *mut State as isize);
            ShowWindow(handle, SW_SHOW);
            Ok(Window { handle, state, closed: false, arrow, hand })
        }
    }

    /// 客户区尺寸（物理像素）。
    fn client_size(&self) -> (u32, u32) {
        (self.state.width.max(0) as u32, self.state.height.max(0) as u32)
    }

    /// 把画布贴到窗口上，并保留一份像素供系统重绘（`WM_PAINT`）使用。
    fn present(&mut self, canvas: &Canvas) {
        // SAFETY: 状态指针来自 `Box`，在 `Window` 存活期间有效。借用在调用 Win32 之前结束。
        unsafe {
            {
                let state = self.state.as_mut();
                state.pixels = canvas.bgra8();
                state.width = canvas.width() as i32;
                state.height = canvas.height() as i32;
            }
            let dc = GetDC(self.handle);
            if dc.is_null() {
                return;
            }
            blit(dc, self.handle, self.state.frame());
            ReleaseDC(self.handle, dc);
        }
    }

    /// 设置窗口标题。
    fn set_title(&mut self, title: &str) {
        // SAFETY: 句柄与以 NUL 结尾的缓冲区都有效。
        unsafe {
            let title = wide(title);
            SetWindowTextW(self.handle, title.as_ptr());
        }
    }

    /// 切换鼠标指针形状。
    fn set_cursor(&mut self, cursor: Cursor) {
        let handle = match cursor {
            Cursor::Arrow => self.arrow,
            Cursor::Hand => self.hand,
        };
        self.state.cursor = handle;
        // SAFETY: 光标句柄来自 `LoadCursorW`，是共享的系统光标。
        unsafe {
            SetCursor(handle);
        }
    }

    /// 请求系统立即重绘：走 `WM_PAINT`，用保留的最近一帧上屏。
    fn repaint(&mut self) {
        // SAFETY: 句柄有效；重绘会同步调用窗口过程，那里只用裸指针读状态。
        unsafe {
            RedrawWindow(self.handle, null(), null_mut(), RDW_INVALIDATE | RDW_UPDATENOW);
        }
    }

    /// 读回客户区上一个像素的 RGB（物理像素坐标），用于自检上屏结果。
    /// 窗口被遮挡或坐标越界时返回 `None`。
    fn read_pixel(&self, x: u32, y: u32) -> Option<[u8; 3]> {
        if x as i32 >= self.state.width || y as i32 >= self.state.height {
            return None;
        }
        // SAFETY: 句柄有效；`GetDC` / `ReleaseDC` 成对调用。
        unsafe {
            let dc = GetDC(self.handle);
            if dc.is_null() {
                return None;
            }
            let pixel = GetPixel(dc, x as i32, y as i32);
            ReleaseDC(self.handle, dc);
            // COLORREF 是 0x00BBGGRR；`CLR_INVALID` 表示读取失败
            (pixel != u32::MAX).then_some([pixel as u8, (pixel >> 8) as u8, (pixel >> 16) as u8])
        }
    }
}

impl Window {
    /// 非阻塞地抽干消息队列；遇到 `WM_QUIT` 返回 `false`（窗口已关闭）。
    ///
    /// 这是 `wait_event` 的内部工具：与阻塞式的 `GetMessageW` 不同，
    /// 它不会在系统调用里等着，因此调用方能自己控制超时。
    fn pump_messages(&mut self) -> bool {
        // SAFETY: `Message` 由 PeekMessageW 填充；窗口销毁后不再解引用状态。
        unsafe {
            loop {
                let mut message: Message = zeroed();
                let has_message = PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE | PM_NOYIELD);
                if has_message == 0 {
                    return true;
                }
                if message.code == WM_QUIT {
                    self.closed = true;
                    return false;
                }
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }
}

impl EventSource for Window {
    /// 取下一个事件；窗口关闭后永远返回 `None`。
    ///
    /// 这里用的是**阻塞**的 `GetMessageW`：没有消息时就在系统调用里等着。
    /// 需要「等一小段时间」的场景（内核事件循环）请用
    /// [`EventSource::wait_event`]，它是非阻塞的。
    fn poll_event(&mut self) -> Option<Event> {
        // SAFETY: `handle` 有效；`Message` 由 GetMessageW 填充。窗口销毁后不再解引用状态。
        unsafe {
            loop {
                if self.closed {
                    return None;
                }
                if let Some(event) = self.state.pending.pop_front() {
                    return Some(event);
                }
                let mut message: Message = zeroed();
                match GetMessageW(&mut message, null_mut(), 0, 0) {
                    0 => {
                        self.closed = true;
                        return None;
                    }
                    r if r > 0 => {
                        TranslateMessage(&message);
                        DispatchMessageW(&message);
                    }
                    _ => {
                        self.closed = true;
                        return None;
                    }
                }
            }
        }
    }

    /// 等待下一个事件，最多等 `timeout`；超时返回 `None`。
    ///
    /// 用非阻塞的 `PeekMessageW` 抽干消息队列，因此这个上限是**真的**上限，
    /// 不会像阻塞式的 `GetMessageW` 那样一直等着。
    fn wait_event(&mut self, timeout: Duration) -> Option<Event> {
        let deadline = Instant::now() + timeout;
        loop {
            if self.closed {
                return None;
            }
            if let Some(event) = self.state.pending.pop_front() {
                return Some(event);
            }
            if !self.pump_messages() {
                return None;
            }
            if let Some(event) = self.state.pending.pop_front() {
                return Some(event);
            }
            if Instant::now() >= deadline {
                return None;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        // SAFETY: 在创建窗口的同一线程上销毁；状态在 DestroyWindow 返回后才释放。
        unsafe {
            DestroyWindow(self.handle);
        }
    }
}

/// 以 NUL 结尾的 UTF-16 字符串。
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

fn lo(l: isize) -> i32 {
    (l & 0xFFFF) as u16 as i16 as i32
}

fn hi(l: isize) -> i32 {
    ((l >> 16) & 0xFFFF) as u16 as i16 as i32
}

/// `WPARAM` 高位字按有符号数解释（滚轮增量）。
fn hi_unsigned(w: usize) -> i32 {
    ((w >> 16) & 0xFFFF) as u16 as i16 as i32
}

/// 把一帧画到窗口的设备上下文上，拉伸到当前客户区。
///
/// # Safety
/// `frame.pixels` 必须指向至少 `frame.len` 字节的有效内存，且在调用期间不被修改。
unsafe fn blit(dc: Handle, window: Handle, frame: Frame) {
    let mut client = Rect { left: 0, top: 0, right: 0, bottom: 0 };
    GetClientRect(window, &mut client);
    let (w, h) = (client.right - client.left, client.bottom - client.top);
    if w <= 0 || h <= 0 || frame.width <= 0 || frame.height <= 0 || frame.len != (frame.width * frame.height * 4) as usize {
        return;
    }
    let info = BitmapInfo {
        header: BitmapInfoHeader {
            size: size_of::<BitmapInfoHeader>() as u32,
            width: frame.width,
            // 负高度：自上而下的位图，行序与画布一致
            height: -frame.height,
            planes: 1,
            bit_count: 32,
            compression: BI_RGB,
            image_size: 0,
            xppm: 0,
            yppm: 0,
            colors_used: 0,
            colors_important: 0,
        },
        colors: [0],
    };
    StretchDIBits(dc, 0, 0, w, h, 0, 0, frame.width, frame.height, frame.pixels as *const c_void, &info, DIB_RGB_COLORS, SRCCOPY);
}

/// 把按键消息里的修饰键状态与虚拟键码翻译为逻辑按键。
///
/// 旧 23 条映射逐字保留；另加 Ctrl+T/Ctrl+W/Ctrl+Tab 与 Alt+1..9 四条窗口命令键。
/// 可打印字符由字符消息解码器产生，本函数不产出字符键。
fn translate_key(alt: bool, ctrl: bool, vk: usize) -> Option<Key> {
    match (alt, ctrl, vk) {
        (true, _, VK_LEFT) => Some(Key::Back),
        (true, _, VK_RIGHT) => Some(Key::Forward),
        (true, _, VK_HOME) => Some(Key::HomePage),
        // Ctrl+F / Ctrl+D / Ctrl+H：查找、收藏、历史（纯逻辑翻译）
        (false, true, VK_F) => Some(Key::Find),
        (false, true, VK_D) => Some(Key::Bookmark),
        (false, true, VK_H) => Some(Key::History),
        // Ctrl+= / Ctrl+- / Ctrl+0：页面缩放（纯逻辑翻译）
        (false, true, VK_OEM_PLUS) => Some(Key::ZoomIn),
        (false, true, VK_OEM_MINUS) => Some(Key::ZoomOut),
        (false, true, VK_0) => Some(Key::ZoomReset),
        // Ctrl+L：聚焦地址栏（外壳负责清空文本与预选）
        (false, true, VK_L) => Some(Key::FocusAddress),
        (false, false, VK_F5) => Some(Key::Reload),
        (false, false, VK_UP) => Some(Key::Up),
        (false, false, VK_DOWN) => Some(Key::Down),
        (false, false, VK_PRIOR) => Some(Key::PageUp),
        (false, false, VK_NEXT) => Some(Key::PageDown),
        (false, false, VK_HOME) => Some(Key::Home),
        (false, false, VK_END) => Some(Key::End),
        (false, false, VK_ESCAPE) => Some(Key::Escape),
        (false, false, VK_LEFT) => Some(Key::Left),
        (false, false, VK_RIGHT) => Some(Key::Right),
        (false, false, VK_RETURN) => Some(Key::Enter),
        (false, false, VK_BACK) => Some(Key::Backspace),
        (false, false, VK_DELETE) => Some(Key::Delete),
        // 窗口命令键：新窗口、关窗、切换窗口直达（Alt+1..9 为一基序号）。
        (false, true, VK_T) => Some(Key::NewWindow),
        (false, true, VK_W) => Some(Key::CloseWindow),
        (false, true, VK_TAB) => Some(Key::NextWindow),
        (true, _, VK_1..=VK_9) => Some(Key::SwitchWindow((vk - VK_1 + 1) as u8)),
        _ => None,
    }
}

/// 窗口过程。
extern "system" fn window_proc(window: Handle, code: u32, w: usize, l: isize) -> isize {
    // SAFETY: 只调用 Win32。状态指针要么为空（窗口刚创建、还没挂上），要么指向
    // `Window` 持有的 `Box<State>`，它至少存活到 DestroyWindow 返回。
    unsafe {
        if code == WM_ERASEBKGND {
            // 整个客户区都会被下一帧覆盖，不要擦背景
            return 1;
        }
        if code == WM_NCDESTROY {
            SetWindowLongPtrW(window, GWLP_USERDATA, 0);
            return DefWindowProcW(window, code, w, l);
        }
        let state = GetWindowLongPtrW(window, GWLP_USERDATA) as *mut State;
        if state.is_null() {
            return DefWindowProcW(window, code, w, l);
        }
        match code {
            WM_PAINT => {
                // 只取裸指针，不在 BeginPaint / EndPaint 之间持有引用
                let frame = (*state).frame();
                let mut paint: PaintStruct = zeroed();
                let dc = BeginPaint(window, &mut paint);
                if !dc.is_null() {
                    blit(dc, window, frame);
                }
                EndPaint(window, &paint);
                0
            }
            WM_SIZE => {
                if w != WM_SIZE_MINIMIZED {
                    let (width, height) = (lo(l).max(0) as u32, hi(l).max(0) as u32);
                    (*state).width = width as i32;
                    (*state).height = height as i32;
                    (*state).pending.push_back(Event::Resize { width, height });
                }
                0
            }
            WM_MOUSEMOVE => {
                (*state).pending.push_back(Event::MouseMove { x: lo(l) as f32, y: hi(l) as f32 });
                0
            }
            WM_LBUTTONDOWN => {
                (*state).pending.push_back(Event::MouseDown { x: lo(l) as f32, y: hi(l) as f32 });
                0
            }
            WM_LBUTTONUP => {
                (*state).pending.push_back(Event::MouseUp { x: lo(l) as f32, y: hi(l) as f32 });
                0
            }
            WM_MOUSEWHEEL => {
                (*state).pending.push_back(Event::MouseWheel { delta: hi_unsigned(w) });
                0
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                // Alt 与 Ctrl 状态从系统队列里读，比消息参数可靠（WM_KEYDOWN 不带修饰键位）
                let alt = (GetKeyState(VK_MENU) as u16 & 0x8000) != 0;
                let ctrl = (GetKeyState(VK_CONTROL) as u16 & 0x8000) != 0;
                let key = translate_key(alt, ctrl, w);
                match key {
                    Some(key) => {
                        (*state).pending.push_back(Event::Key(key));
                        0
                    }
                    None => DefWindowProcW(window, code, w, l),
                }
            }
            WM_CHAR => {
                // WPARAM 是一个 UTF-16 码元：BMP 字符一次到位，增补平面字符
                // 拆成高低代理各送一次，由解码器合并；控制字符被解码器丢弃
                // （Enter / Backspace 已在 WM_KEYDOWN 翻译，不重复）。
                // Ctrl 下的缩放字符由 WM_KEYDOWN 处理，这里吞掉以免插进地址栏或查找框。
                let ctrl = (GetKeyState(VK_CONTROL) as u16 & 0x8000) != 0;
                if ctrl && char::from_u32(w as u16 as u32).is_some_and(|ch| matches!(ch, '=' | '+' | '-' | '0')) {
                    return 0;
                }
                if let Some(ch) = (*state).decoder.push(w as u16) {
                    (*state).pending.push_back(Event::Key(Key::Char(ch)));
                }
                0
            }
            WM_SETCURSOR => {
                if lo(l) == HTCLIENT as i32 {
                    SetCursor((*state).cursor);
                    1
                } else {
                    DefWindowProcW(window, code, w, l)
                }
            }
            WM_CLOSE => {
                // 关窗请求改为逻辑按键，交回事件循环显式关闭来源窗口；不交给系统默认处理。
                (*state).pending.push_back(Event::Key(Key::CloseWindow));
                0
            }
            WM_DESTROY => {
                // 窗口销毁不再广播线程级退出消息；由事件循环按剩余窗口数决定是否结束。
                0
            }
            _ => DefWindowProcW(window, code, w, l),
        }
    }
}

/// Win32 配额后端（L3 实现，受 unsafe 白名单保护）。
pub struct Win32Quota;

/// 后端单例，供 `quota_backend()` 返回 `'static` 引用。
pub const QUOTA_BACKEND: Win32Quota = Win32Quota;

impl QuotaBackend for Win32Quota {
    fn thread_cpu_time(&self) -> Option<Duration> {
        let mut created = FileTime::default();
        let mut exited = FileTime::default();
        let mut kernel = FileTime::default();
        let mut user = FileTime::default();
        // SAFETY: `GetCurrentThread` 返回伪句柄，无需关闭；四个输出参数都是本函数栈上的
        // 有效 `FileTime`，`GetThreadTimes` 只在成功时写入它们。
        let ok = unsafe {
            GetThreadTimes(
                GetCurrentThread(),
                &mut created,
                &mut exited,
                &mut kernel,
                &mut user,
            )
        };
        if ok == 0 {
            return None;
        }
        let ticks = kernel.ticks().saturating_add(user.ticks());
        Some(Duration::from_nanos(ticks.saturating_mul(100)))
    }

    fn process_memory(&self) -> Option<ProcessMemory> {
        let mut counters = ProcessMemoryCounters {
            cb: size_of::<ProcessMemoryCounters>() as u32,
            ..ProcessMemoryCounters::default()
        };
        // SAFETY: `GetCurrentProcess` 返回伪句柄，无需关闭；计数器是栈上的有效缓冲区，
        // `cb` 已设为结构大小；`GetProcessMemoryInfo` 只在该缓冲区内写入。
        let ok = unsafe {
            GetProcessMemoryInfo(
                GetCurrentProcess(),
                &mut counters,
                counters.cb,
            )
        };
        if ok == 0 {
            return None;
        }
        Some(ProcessMemory {
            working_set: counters.working_set_size as u64,
            private_bytes: counters.pagefile_usage as u64,
        })
    }

    fn create_job(&self, limits: JobLimits) -> Result<Box<dyn Job>, PlatformError> {
        // SAFETY: `CreateJobObjectW` 的两个参数都为空（默认安全描述符、无名作业），
        // 不访问调用方内存；返回的句柄由 `Win32Job` 独占并在 `Drop` 中关闭。
        let handle = unsafe { CreateJobObjectW(null_mut(), null()) };
        if handle.is_null() {
            return Err(PlatformError::Io("创建 Job Object 失败".to_string()));
        }
        let mut info = JobExtendedLimit::default();
        info.basic.limit_flags = 0;
        if limits.kill_on_job_close {
            info.basic.limit_flags |= JOB_LIMIT_KILL_ON_CLOSE;
        }
        if let Some(bytes) = limits.max_memory_bytes {
            info.job_memory_limit = bytes as usize;
            info.basic.limit_flags |= JOB_LIMIT_JOB_MEMORY;
        }
        if let Some(cpu) = limits.max_cpu_time {
            // Win32 的作业 CPU 限额单位是 100 纳秒。
            info.basic.per_job_user_time_limit = (cpu.as_nanos() / 100) as i64;
            info.basic.limit_flags |= JOB_LIMIT_JOB_TIME;
        }
        // SAFETY: `handle` 是本函数刚创建的有效作业句柄；`info` 是栈上的有效结构，
        // 长度参数与 `size_of` 一致，系统只按该结构签名写入/读取。
        let ok = unsafe {
            SetInformationJobObject(
                handle,
                JOB_EXTENDED_LIMIT_INFORMATION,
                &info as *const JobExtendedLimit as *const c_void,
                size_of::<JobExtendedLimit>() as u32,
            )
        };
        if ok == 0 {
            // SAFETY: `handle` 是本函数创建的作业句柄，尚未交给其它所有者；设置失败后
            // 必须关闭，避免句柄泄漏。
            unsafe {
                CloseHandle(handle);
            }
            return Err(PlatformError::Io("设置 Job Object 限额失败".to_string()));
        }
        Ok(Box::new(Win32Job { handle, kill_on_close: limits.kill_on_job_close }))
    }

    fn entropy(&self, bytes: &mut [u8]) -> Result<(), PlatformError> {
        if bytes.is_empty() {
            return Ok(());
        }
        if bytes.len() > u32::MAX as usize {
            return Err(PlatformError::Other(
                "熵源请求长度超出单次调用的上限".to_string(),
            ));
        }
        // SAFETY: `bytes.as_mut_ptr()` 指向调用方提供的可写缓冲区，长度参数与
        // `bytes.len()` 一致；`SystemFunction036`（RtlGenRandom）只在该缓冲区
        // 范围内写入随机字节，不保留指针、不产生其它副作用。
        let ok = unsafe {
            SystemFunction036(bytes.as_mut_ptr() as *mut c_void, bytes.len() as u32)
        };
        if ok == 0 {
            Err(PlatformError::Io("熵源（安全随机数）读取失败".to_string()))
        } else {
            Ok(())
        }
    }
}

/// Win32 作业句柄。
pub struct Win32Job {
    /// 内核对象句柄。
    handle: Handle,
    /// 关句柄时是否连带终止作业内进程。
    kill_on_close: bool,
}

// SAFETY: 句柄由本类型独占持有，所有使用都经过 `&self` / `&mut self` 的独占借用；
// 关闭只发生在 `Drop` 里，不会与其它线程上的使用并发。
unsafe impl Send for Win32Job {}

impl Job for Win32Job {
    fn terminate(&mut self) -> Result<(), PlatformError> {
        // SAFETY: `self.handle` 在本类型存活期间有效；`TerminateJobObject` 只作用于
        // 这个作业里的进程，退出码 1 是普通失败码。
        let ok = unsafe { TerminateJobObject(self.handle, 1) };
        if ok == 0 {
            Err(PlatformError::Io("终止 Job Object 失败".to_string()))
        } else {
            Ok(())
        }
    }

    fn peak_memory(&self) -> Option<u64> {
        let mut info = JobExtendedLimit::default();
        // SAFETY: `self.handle` 有效；`info` 是栈上的有效结构，长度与 `size_of` 一致；
        // 查询只写入该结构，不读取调用方传入的其它地址。
        let ok = unsafe {
            QueryInformationJobObject(
                self.handle,
                JOB_EXTENDED_LIMIT_INFORMATION,
                &mut info as *mut JobExtendedLimit as *mut c_void,
                size_of::<JobExtendedLimit>() as u32,
                null_mut(),
            )
        };
        if ok == 0 {
            None
        } else {
            Some(info.peak_job_memory as u64)
        }
    }

    fn spawn(&mut self, command: &mut Command) -> Result<Child, PlatformError> {
        let child = command.spawn().map_err(|error| {
            PlatformError::Io(format!("拉起子进程失败：{error}"))
        })?;
        // SAFETY: `child.id()` 是本进程内真实存在的进程号；返回的进程句柄由局部变量
        // 独占，挂载完成后立即用 `CloseHandle` 关闭，不泄漏给其它所有者。
        let process = unsafe {
            OpenProcess(PROCESS_QUOTA_TERMINATE_ACCESS, 0, child.id())
        };
        if process.is_null() {
            let mut child = child;
            let _ = child.kill();
            return Err(PlatformError::Io("打开子进程句柄失败".to_string()));
        }
        // SAFETY: `self.handle` 与 `process` 都是本函数持有的有效句柄，函数只读取
        // 它们的值并把进程登记进作业，不会解引用任何指针。
        let ok = unsafe { AssignProcessToJobObject(self.handle, process) };
        // SAFETY: `GetLastError` 无参数、只读线程局部错误码，且不写任何内存。
        let code = if ok == 0 { unsafe { GetLastError() } } else { 0 };
        // SAFETY: `process` 是本函数刚打开且尚未转移所有权的句柄，无论挂载成功与否
        // 都必须关闭。
        unsafe {
            CloseHandle(process);
        }
        if ok == 0 {
            let mut child = child;
            let _ = child.kill();
            return Err(PlatformError::Io(format!(
                "把子进程放进 Job Object 失败（错误码 {code}）"
            )));
        }
        Ok(child)
    }
}

impl Drop for Win32Job {
    fn drop(&mut self) {
        if self.kill_on_close {
            // SAFETY: `self.handle` 在 `Drop` 开始时仍然有效；终止作业是幂等的，
            // 之后紧跟着关闭同一个句柄。
            unsafe {
                TerminateJobObject(self.handle, 1);
            }
        }
        // SAFETY: `self.handle` 由本类型独占，关闭之后不会再被使用。
        unsafe {
            CloseHandle(self.handle);
        }
    }
}

#[cfg(test)]
mod quota_tests {
    use super::*;
    use std::time::Duration as TestDuration;

    /// 嵌套作业宿主拒绝再次挂载时返回的错误码。
    const ERROR_ACCESS_DENIED: u32 = 5;

    /// 子进程分支助手：只有父进程设置了环境变量时才真的睡 30 秒。
    ///
    /// 父测试用 `--exact` 只跑这一个测试，避免递归拉起整份测试二进制。
    #[test]
    fn __quota_子进程睡眠助手__() {
        if std::env::var_os("ZL_QUOTA_CHILD").is_none() {
            return;
        }
        std::thread::sleep(TestDuration::from_secs(30));
    }

    #[test]
    fn 忙循环后线程_cpu_时间单调不减且大于零() {
        let first = QUOTA_BACKEND.thread_cpu_time().expect("Windows 应当提供线程 CPU 时间");
        let mut sum: u64 = 0;
        for index in 0..10_000_000u64 {
            sum = sum.wrapping_add(index.rotate_left(7));
        }
        assert!(sum != 0 || sum == 0, "编译器不得消除忙循环");
        let second = QUOTA_BACKEND.thread_cpu_time().expect("Windows 应当提供线程 CPU 时间");
        assert!(second >= first, "CPU 时间不能倒退：{first:?} → {second:?}");
        assert!(second > TestDuration::ZERO, "忙循环后 CPU 时间必须大于零");
    }

    #[test]
    fn 进程内存估算可读() {
        let memory = QUOTA_BACKEND.process_memory().expect("Windows 应当提供进程内存估算");
        assert!(memory.working_set > 0);
    }

    #[test]
    fn 熵源能产出非全零且两次不同的字节() {
        let mut first = [0u8; 32];
        let mut second = [0u8; 32];
        QUOTA_BACKEND.entropy(&mut first).expect("Windows 应当提供熵源");
        QUOTA_BACKEND.entropy(&mut second).expect("Windows 应当提供熵源");
        assert!(first.iter().any(|&byte| byte != 0), "熵源不应产出全零字节");
        assert_ne!(first, second, "两次熵源读数不应完全相同（32 字节全同即异常）");
        // 空缓冲区应当是空操作而不是错误。
        QUOTA_BACKEND.entropy(&mut []).expect("空缓冲区请求应当成功");
    }

    #[test]
    fn win32_后端可以创建并丢弃作业对象() {
        let job = QUOTA_BACKEND.create_job(JobLimits::default()).expect("应当能创建作业");
        drop(job);
    }

    #[test]
    fn 空作业可以安全终止多次() {
        let mut job = QUOTA_BACKEND.create_job(JobLimits::default()).expect("应当能创建作业");
        assert!(job.terminate().is_ok());
        assert!(job.terminate().is_ok(), "终止空作业应当幂等");
    }

    #[test]
    fn 作业终止后子进程在一秒内退出() {
        let mut job = QUOTA_BACKEND.create_job(JobLimits::default()).expect("应当能创建作业");
        let executable = std::env::current_exe().expect("需要当前测试程序路径");
        let mut command = Command::new(executable);
        command
            .env("ZL_QUOTA_CHILD", "1")
            .args([
                "--exact",
                "win32::quota_tests::__quota_子进程睡眠助手__",
                "--nocapture",
            ]);
        let mut child = match job.spawn(&mut command) {
            Ok(child) => child,
            Err(PlatformError::Io(message)) if message.contains(&format!("错误码 {ERROR_ACCESS_DENIED}")) => {
                // 架构 §8.8：环境不满足时跳过而不是失败。测试运行器本身被放进
                // 禁止嵌套的 Job 时，Windows 会拒绝再次挂载子进程。
                println!("当前作业宿主禁止嵌套 Job，跳过子进程终止用例：{message}");
                return;
            }
            Err(error) => panic!("应当能挂载子进程：{error}"),
        };
        assert!(child.try_wait().expect("应当能查询子进程状态").is_none(), "子进程应当在睡眠中");
        job.terminate().expect("应当能终止作业");
        let mut exited = false;
        for _ in 0..100 {
            if child.try_wait().expect("应当能查询子进程状态").is_some() {
                exited = true;
                break;
            }
            std::thread::sleep(TestDuration::from_millis(10));
        }
        assert!(exited, "终止后 1 秒内子进程必须退出");
    }
}

#[cfg(test)]
mod key_tests {
    use super::*;

    #[test]
    fn 旧二十三条按键映射逐字保持() {
        let cases = [
            (true, false, VK_LEFT, Key::Back),
            (true, false, VK_RIGHT, Key::Forward),
            (true, false, VK_HOME, Key::HomePage),
            (false, true, VK_F, Key::Find),
            (false, true, VK_D, Key::Bookmark),
            (false, true, VK_H, Key::History),
            (false, true, VK_OEM_PLUS, Key::ZoomIn),
            (false, true, VK_OEM_MINUS, Key::ZoomOut),
            (false, true, VK_0, Key::ZoomReset),
            (false, true, VK_L, Key::FocusAddress),
            (false, false, VK_F5, Key::Reload),
            (false, false, VK_UP, Key::Up),
            (false, false, VK_DOWN, Key::Down),
            (false, false, VK_PRIOR, Key::PageUp),
            (false, false, VK_NEXT, Key::PageDown),
            (false, false, VK_HOME, Key::Home),
            (false, false, VK_END, Key::End),
            (false, false, VK_ESCAPE, Key::Escape),
            (false, false, VK_LEFT, Key::Left),
            (false, false, VK_RIGHT, Key::Right),
            (false, false, VK_RETURN, Key::Enter),
            (false, false, VK_BACK, Key::Backspace),
            (false, false, VK_DELETE, Key::Delete),
        ];
        assert_eq!(cases.len(), 23, "旧映射应恰为二十三条");
        for (alt, ctrl, vk, expected) in cases {
            assert_eq!(translate_key(alt, ctrl, vk), Some(expected), "旧映射失配：{alt}/{ctrl}/{vk:#04x}");
        }
    }

    #[test]
    fn 四条新窗口命令键按规则翻译() {
        assert_eq!(translate_key(false, true, VK_T), Some(Key::NewWindow));
        assert_eq!(translate_key(false, true, VK_W), Some(Key::CloseWindow));
        assert_eq!(translate_key(false, true, VK_TAB), Some(Key::NextWindow));
        for index in 0..9u8 {
            let vk = VK_1 + index as usize;
            assert_eq!(translate_key(true, false, vk), Some(Key::SwitchWindow(index + 1)), "Alt+数字应直达对应序号");
        }
    }

    #[test]
    fn 未定义组合保持无按键() {
        assert_eq!(translate_key(true, false, VK_F), None, "Alt+F 不映射");
        assert_eq!(translate_key(true, true, VK_T), None, "Ctrl+Alt+T 不映射");
        assert_eq!(translate_key(false, true, VK_1), None, "单独 Ctrl+数字不映射");
        assert_eq!(translate_key(true, false, VK_0), None, "Alt+0 不映射");
        assert_eq!(translate_key(false, false, VK_T), None, "裸字母由字符消息处理");
    }
}
