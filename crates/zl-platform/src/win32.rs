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
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};

use super::traits::{EventSource, PlatformError, WindowBackend};
use super::{Cursor, Event, Key};
use zl_paint::Canvas;

/// Win32 句柄（`HWND` / `HDC` / `HINSTANCE` / `HCURSOR`）。
type Handle = *mut c_void;
type WindowProc = extern "system" fn(Handle, u32, usize, isize) -> isize;

// 消息
const WM_DESTROY: u32 = 0x0002;
const WM_SIZE: u32 = 0x0005;
const WM_PAINT: u32 = 0x000F;
const WM_KEYDOWN: u32 = 0x0100;
const WM_SYSKEYDOWN: u32 = 0x0104;
const WM_ERASEBKGND: u32 = 0x0014;
const WM_SETCURSOR: u32 = 0x0020;
const WM_MOUSEMOVE: u32 = 0x0200;
const WM_LBUTTONDOWN: u32 = 0x0201;
const WM_MOUSEWHEEL: u32 = 0x020A;
const WM_NCDESTROY: u32 = 0x0082;
const WM_QUIT: u32 = 0x0012;

// PeekMessage 的移除标志
const PM_REMOVE: u32 = 0x0001;
const PM_NOYIELD: u32 = 0x0002;

// 虚拟键码
const VK_ESCAPE: usize = 0x1B;
const VK_MENU: i32 = 0x12;
const VK_LEFT: usize = 0x25;
const VK_RIGHT: usize = 0x27;
const VK_F5: usize = 0x74;
const VK_PRIOR: usize = 0x21;
const VK_NEXT: usize = 0x22;
const VK_END: usize = 0x23;
const VK_HOME: usize = 0x24;
const VK_UP: usize = 0x26;
const VK_DOWN: usize = 0x28;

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
            WM_MOUSEWHEEL => {
                (*state).pending.push_back(Event::MouseWheel { delta: hi_unsigned(w) });
                0
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                // Alt 状态从系统队列里读，比消息参数可靠（WM_KEYDOWN 不带 Alt 位）
                let alt = (GetKeyState(VK_MENU) as u16 & 0x8000) != 0;
                let key = match (alt, w) {
                    (true, VK_LEFT) => Some(Key::Back),
                    (true, VK_RIGHT) => Some(Key::Forward),
                    (true, VK_HOME) => Some(Key::HomePage),
                    (false, VK_F5) => Some(Key::Reload),
                    (false, VK_UP) => Some(Key::Up),
                    (false, VK_DOWN) => Some(Key::Down),
                    (false, VK_PRIOR) => Some(Key::PageUp),
                    (false, VK_NEXT) => Some(Key::PageDown),
                    (false, VK_HOME) => Some(Key::Home),
                    (false, VK_END) => Some(Key::End),
                    (false, VK_ESCAPE) => Some(Key::Escape),
                    _ => None,
                };
                match key {
                    Some(key) => {
                        (*state).pending.push_back(Event::Key(key));
                        0
                    }
                    None => DefWindowProcW(window, code, w, l),
                }
            }
            WM_SETCURSOR => {
                if lo(l) == HTCLIENT as i32 {
                    SetCursor((*state).cursor);
                    1
                } else {
                    DefWindowProcW(window, code, w, l)
                }
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(window, code, w, l),
        }
    }
}
