# 烛龙 批次 3 架构设计：多窗口与任务切换

## 0. 文档效力与输入基线

| 项 | 内容 |
| --- | --- |
| 本文角色 | `docs/31-windows-prd.md` 的实现方案、契约定义与任务分解；**只定义设计，不含实现代码、不提交 git** |
| 上游规格 | PRD 的范围裁决、U-G8-1～U-G8-16、C1～C8 为验收规格；主理人对 **C1～C8 全部**的裁定为最终裁定，本文照此执行、**不再重开** |
| 追加裁定 | 主理人已对本文初稿的 **Y-1 / Y-2** 做出裁定（批准 D-194 两段式、批准新派发入口解读），并追加 **三条单窗零回归硬约束**（行为向量证明、原函数逐字与源码断言保持、默认入口明确切新派发）；全部落进 §0.1、§7、§9、§13，本文照此执行、**不再重开** |
| 承接裁定 | `docs/30-scale-scroll-design.md` 的 D-168～D-184 继续有效，只做加法；本文决策编号从 **D-185** 起 |
| 基线 | HEAD `52969cf`，全量 **2558 通过 / 0 失败 / 6 忽略**（只增不减、忽略项不增）；11 张 PNG（10 页 + `layout_l1/m2-table.png`）逐字节零变化；`Cargo.lock` `source =` 仍 **157** 行 |
| 硬红线 | 零新依赖；核心 crate `#![forbid(unsafe_code)]` 不变；真 unsafe 仅 win32 **25** / zl-platform schannel **14** 不增；既有公开签名零删改（`Key` 只末尾追加）；11 PNG 逐字节零变化；全中文；其它批次（X11 / 脚本 DOM / M7 / M8 / R31 / N21 / M9 / 代理 / 标签条 / 任务中心）零夹带 |
| 落点纪律 | 主理人指定唯一落点 `docs/32-windows-design.md`；**不新增** `docs/system_design.md`、不新增独立 `.mermaid` 文件；两张 Mermaid 图内嵌于 §3.8、§4；不新增/更新 PNG 基线 |
| 语言纪律 | 本文、新增源码注释、新增测试名、新增用户可见文案一律**简体中文**；Rust 标识符沿用既有英文命名惯例 |
| 源码位置纪律 | `zhulong/src/lib.rs` 中**一切新增代码必须位于 `fn run_window_loop` 的 `fn` 关键字之前**，且新增注释**禁止出现字面串** `fn run_window_loop`（详见 D-197） |

### 0.1 主理人裁定落地对照（不再讨论）

| 编号 | 主理人裁定 | 本文落地位置 |
| --- | --- | --- |
| C1 | 默认 `zhulong open` 启用多窗口派发；单窗口行为与原循环**逐字段等价（由 QA 行为向量证明，非源码推理）**，≥2 窗走新循环 | D-185、D-194、§3.6、§7.1、§9.0、§13（Y-2 已裁定） |
| C2 | `WM_CLOSE → Event::Key(Key::CloseWindow)` 且不交 `DefWindowProc`；`WM_DESTROY` 去 `PostQuitMessage(0)`；每窗口 `Drop` 仍走原 `DestroyWindow`；unsafe 25/14 不增 | D-188、§3.3、§6、§7.4、§8 |
| C3 | 接受逻辑切换、OS 前台焦点不同步；不解禁 `SetForegroundWindow` | D-195、§3.8 时序图、§12（Y-3） |
| C4 | 新窗口当前 `Location` 起点 + 全新 `Session`（无 Clone、不共享） | D-191、§3.5、§5 |
| C5 | 上限 9、`Alt+1..9` 直达、`Ctrl+Tab` 循环 | D-187、D-189、§3.1、§3.2 |
| C6 | 加法式新轮询 `poll_any_nonblocking`，既有 `poll_any` 一行不改；新方法内零 `poll_event()` | D-186、§3.2、§8 |
| C7 | QA 主判据 = 纯函数状态机 + 键位真值表 + 源码断言；GUI 多窗冒烟 `#[ignore]` | D-193、D-196、§9、§10 |
| C8 | 窗口标题不加序号前缀，保持 `shell.title()` 原样 | D-195、§7.5、冻结清单 §8 |
| **Y-1（已裁定）** | **批准 D-194 两段式**：`TaskStrip::open` 只登记不夺 active，新窗成为当前由循环显式 `focus(new_key)`；QA 向量按 `open A,B,C→active=A` 写。理由：纯函数状态机职责单一，焦点切换属循环编排，分开更清晰、更可测 | D-194、§3.5、§9.1、§13 |
| **Y-2（已裁定）** | **批准新派发入口解读**：默认 `open` 切到新派发入口，单窗走 `run_window_set_loop`（行为逐字段等价），旧三个公开入口保持委派原 `run_window_loop`；原函数体逐字不动，单窗经新循环承载，行为等价由测试证明而非源码推理 | D-185、D-194、§3.6、§7.1、§9.0、§13 |

### 0.2 主理人追加的三条硬约束（照此执行，不再讨论）

| 编号 | 硬约束 | 落点 | QA 判据 |
| --- | --- | --- | --- |
| **H1** | **单窗零回归必须由 QA 用行为向量逐字段证明**——`PaintStats`、标题、光标、11 PNG、全部旧 24 键位、鼠标/滚轮/`Resize` 事件响应与 HEAD 等价；**不得只靠「源码等价推理」放行** | §7.1、§10 T04 | §9.0 单窗零回归行为向量（新增独立 QA 文件），逐字段比对 HEAD 参考实现 |
| **H2** | 原 `fn run_window_loop` 函数体**逐字不改**；其源码切片断言 `2/0/含 MouseUp`、六键字面串、4 处「已拦截六键」、零 `unreachable!` 全部保持；新循环定义在它之前、名不以它开头、新增代码与注释**不出现该字面串** | §7.3、D-185、D-197、§12 | §9.3 源码断言全绿 + `git diff` 原函数体零行变化 |
| **H3** | **默认 CLI/app 入口明确切到新派发入口**；旧三个公开入口签名零改，内部实现可委派；文档写清哪条是默认路径 | §2.1、§3.6、§8 第 11 项、§12 第 3 项 | §9.3 入口路径断言 + `main.rs` diff 仅换调用名 |

---

## 1. 实现方案

### 1.1 核心难点与取舍（逐项源码实读）

| 难点 | 事实依据（源码实读） | 设计取舍 |
| --- | --- | --- |
| **GUI 从未消费 `WindowSet`，单窗循环是唯一事件入口** | `run_window_loop(mut shell, mut window, text)` 一次 `present`，`while let Some(event)=window.poll_event()` 按 Resize/MouseMove/MouseWheel/MouseDown/Key/MouseUp 分派，仅 `repaint` 时 `set_title` + `present`（`lib.rs:2561-2603`）；三个公开入口 `run_window_or_headless_with:2441`、`run_page_or_headless:2515`、`run_window_at_with_opener:2544` 全部落到它 | **不动原函数一字**；新增 `run_window_set_loop`（定义在其之前、名不以 `run_window_loop` 开头）承载多窗口；旧公开入口保持委派原函数（D-185、D-194） |
| **`poll_any` 对非首窗口是阻塞式** | `window_set.rs:75-92` 首窗 `wait_event(timeout)`，其余 `window.poll_event()`；Win32 `poll_event` 是阻塞 `GetMessageW`（`win32.rs:531-558`）；三窗以上空队列第三窗会永久卡死 | 新增 `poll_any_nonblocking`：首窗 `wait_event(timeout)`，其余 `wait_event(Duration::ZERO)`；**新方法内零 `poll_event()`**；原 `poll_any` 零改（D-186） |
| **`wait_event` 已具备真·非阻塞基座** | `wait_event` 用 `PeekMessageW(..., null_mut(), ...)` 抽干**整个线程**队列并 `DispatchMessageW` 到各 HWND 的 `State.pending`；`Duration::ZERO` 时一次抽干即返回、不 sleep（`win32.rs:564-584`、`pump_messages:505-522`） | 新方法全部基于 `wait_event`，既避免阻塞又保证背景窗口事件不丢；不需要任何新 unsafe（D-186） |
| **点 X 会广播线程级退出** | `WM_DESTROY` 里 `PostQuitMessage(0)`（`win32.rs:762-765`）；`poll_event/wait_event/pump_messages` 见 `WM_QUIT` 即把调用它的窗口标 `closed`（`514-517,542-546,573-575`）→ 关任一窗会误判全部关闭 | C2：`WM_CLOSE` 前置压 `CloseWindow` 键且不交 `DefWindowProc`；`WM_DESTROY` 去广播；退出改由循环「最后窗口关闭」自然结束（D-188、§6） |
| **`WindowSet` 无任务语义、无 attach** | 模块注释明说「窗口语义属于内核层」；只有聚合方法；`open` 失败不占 key（`window_set.rs:1-5,58-69`） | 任务条状态机 `TaskStrip` 建在 `zhulong` 层（平台层零改语义）；加法式新增 `attach(window)->WindowKey` 与 `poll_any_nonblocking`（D-186、D-187） |
| **`Key` 24 变体被 4 处穷尽臂 + 源码断言锁死** | `Key` 末尾为 `ZoomReset`（`lib.rs:99`）；六键字面串出现 5 次（`matches!` + 4 臂）；`已拦截六键` 恰 4 次；`unreachable!` 0 次（`qa_yan_g7_bar.rs:280-286`） | 末尾追加 `NewWindow/CloseWindow/NextWindow/SwitchWindow(u8)`；5 处穷尽匹配各**另起新臂**，不碰六键字面串、不新增第 5 处「已拦截六键」、零 `unreachable!`（D-189） |
| **源码切片断言把新代码位置钉死** | `source.find("fn run_window_loop")` 到 EOF 内 `render_with_overlays==2`、`render_incremental==0`、含 `Event::MouseUp`（`qa_yan_g4_overlays.rs:31-40`、`qa_yan_g7_bar.rs:262-268`）；实测当前切片 `2/0/1` | 新循环/新入口/新臂全部放到该 `fn` 之前，名不以 `run_window_loop` 开头；新增注释禁写 `fn run_window_loop`；QA 切片仍命中原函数（D-197、§7.3） |
| **可测性必须平台无关** | `Window::open` 在非 Windows 恒失败、`EventSource` 恒 `None`（`stub.rs:31-73`）；M5 多窗口用例全 `#[ignore]` | `TaskStrip` 纯函数 + `translate_key(alt,ctrl,vk)` 真值表 + 源码断言三件套，CI 可跑；GUI 冒烟 `#[ignore]` 仅辅助（D-193、D-196） |
| **`PaintStats` 与 11 PNG 是字节级基线** | `PaintStats` 只在 `render_incremental` 真实绘制点更新；PNG 走 `Page::snapshot → Page::paint` 与 CLI，不经窗口循环 | 新循环复用同一 `render_with_overlays`（默认 zoom=100 走原路径）；PNG 入口零改；`BrowserShell` 零新增字段（D-185、§7.1、§7.2） |

### 1.2 框架与库选择（零新依赖）

- **不引入任何第三方库**：不改任何 `Cargo.toml`；`Cargo.lock` diff 为 0、`source =` 仍 **157** 行；`qa_l1_redline` 的锁文件断言不修改。
- **复用既有 crate 与类型**：`zl_platform::{WindowKey, WindowSet, Window, Key, Event, Cursor, Session?}`（`Session` 在 `zhulong`）、`zhulong::{BrowserShell, Location, ShellCommand, PaintStats, OpenOutcome}`。
- **新增模块均为自有 crate 内**：`zhulong/src/window_tasks.rs`（纯函数状态机，随 crate 根 `#![forbid(unsafe_code)]`）；`WindowSlot` 定义在 `zhulong/src/lib.rs`。
- **架构模式**：平台层「聚合 + 非阻塞轮询」；外壳层「一窗一外壳自含对象」；编排层「命令键前置拦截 + 按来源路由的纯状态机」；契约层「`Key` 末尾追加 + 穷尽臂逐条补丁」。
- **不涉及** Vite / React / 云服务 / 数据库；默认技术栈条款在本 Rust workspace 不适用（沿用 D-168 先例）。

---

## 2. 文件清单（相对仓库根 `zhulong/`）

### 2.1 本轮修改文件（5 个）

| 路径 | 修改内容 | 关联需求 |
| --- | --- | --- |
| `crates/zl-platform/src/lib.rs` | `Key` 末尾追加 `NewWindow`/`CloseWindow`/`NextWindow`/`SwitchWindow(u8)`；补中文文档注释。`Event` 6 变体、`Cursor` 2 变体零改 | U-G8-3 |
| `crates/zl-platform/src/win32.rs` | 新增 `WM_CLOSE`/`VK_TAB`/`VK_T`/`VK_W`/`VK_1..VK_9` 常量；新增模块级**纯函数** `translate_key(alt,ctrl,vk)`（旧 23 条映射逐字搬入 + 新 4 条）；`WM_KEYDOWN` 内联 match 改为调用它；`WM_CLOSE` 新 arm 压 `CloseWindow` 且不交 `DefWindowProc`；`WM_DESTROY` 去 `PostQuitMessage(0)`。**不新增 unsafe 块 / `// SAFETY:` 注释，新注释不含 `unsafe`/`SAFETY` 字样** | U-G8-3、U-G8-7，C2 |
| `crates/zl-platform/src/window_set.rs` | 加法式新增 `attach(window)->WindowKey` 与 `poll_any_nonblocking(timeout)->Option<(WindowKey,Event)>`；原有 `poll_any/open/close/len/is_empty/window/window_mut/keys/next_key/new/default` **零改**；补中文单测 | U-G8-2 |
| `crates/zhulong/src/lib.rs` | `pub mod window_tasks;` 加法声明；`use std::time::Duration`；`BrowserShell::key/find_key/overlay_key` 的 4 处穷尽匹配各加**一个新臂**；新增 `WindowSlot`、`const MULTI_POLL_TIMEOUT`、`run_window_set_loop`（定义于原循环之前）、四个派发入口 `run_windows_or_headless_with` / `run_windows_or_headless_at` / `run_windows_page_or_headless` / `run_windows_at_with_opener`。**原 `fn run_window_loop` 函数体逐字零 diff（H2），新增代码与注释不出现该字面串** | U-G8-4～U-G8-8、U-G8-10、H2 |
| `crates/zhulong/src/main.rs` | **默认路径明确切到新派发入口（H3）**：`open` 分支两处调用切到 `run_windows_or_headless_at` / `run_windows_page_or_headless`，**仅换调用名**，headless/降级/脚本 DOM 构造逻辑零改 | C1、U-G8-10、H3 |

### 2.2 本轮新增文件（1 个生产 + 4 个 QA + 1 个忽略型）

| 路径 | 内容 | 关联需求 |
| --- | --- | --- |
| `crates/zhulong/src/window_tasks.rs` | 纯函数 `TaskStrip` 状态机：`MAX_TASKS=9`、`new/open/close/focus/next/nth/active/keys/len/is_empty`；`#[cfg(test)]` 中文单测；无平台依赖、无窗口、无 unsafe | U-G8-1 |
| `crates/zhulong/tests/qa_yan_g8_singlerun.rs` | QA 自造单窗零回归**行为向量**（硬约束 H1）：旧 24 键 × 三上下文、鼠标/滚轮/`Resize`、`PaintStats`/标题/光标逐字段对齐 HEAD、11 PNG、原函数体零行 diff 与入口路径断言（H2/H3）。**不以源码推理放行** | U-G8-4、H1、H2、H3 |
| `crates/zhulong/tests/qa_yan_g8_tasks.rs` | QA 自造向量：任务条全转换 + 阴性对照（QA 独立实现，工程师不代写；`open A,B,C→active=A` 按 Y-1 裁定） | U-G8-1 |
| `crates/zhulong/tests/qa_yan_g8_keys.rs` | QA 自造 28 行键位真值表 + 旧 24 条逐行一致 + 源码断言；非 Windows 用源码断言降级 | U-G8-3、U-G8-12 |
| `crates/zhulong/tests/qa_yan_g8_routing.rs` | QA 自造：两外壳状态隔离、按来源路由证伪、源码切片断言（2/0/六键串/4 注释/0 `unreachable!`/新函数零 `poll_event()`） | U-G8-4、U-G8-8 |
| `crates/zhulong/tests/window_multi_smoke.rs` | `#[ignore]` 双窗 GUI 冒烟（present/切换/读回像素），不计入 2558 基线 | U-G8-11 |

### 2.3 本轮「读/跑但零改」文件（守门面）

`crates/zhulong/tests/qa_yan_g4_overlays.rs`（2/0 + 逐字节断言）、`qa_yan_g7_bar.rs`（六键串/4 注释/无 panic/拖动换算串）、`qa_l1_redline.rs`（157/25/14/基线）、`render_regression.rs`、`qa_l1_table_snapshot.rs`、`headless_fallback.rs`、`crates/zl-platform/src/stub.rs`、`crates/zl-platform/src/schannel.rs`、`crates/zl-net/src/tls/schannel.rs`、`crates/zl-kernel/tests/window_sampling.rs`、`crates/zhulong/tests/qa5_c_independent.rs`（仅 209 行，M5 聚合骨架）、`examples/*.html`、`examples/m2-table.html`、`crates/zhulong/tests/snapshots/**.png`、`Cargo.lock`。

> M5 的「多窗口」仅是 E15 的 `WindowSet` 聚合骨架 + `window_sampling.rs:45-80` 的 `#[ignore]` 桌面软验收，与本批 GUI 多窗口不是一回事；`zhulong task` 六子命令属 M5 任务内核，本批**不接、不改、不重做**。

---

## 3. 数据结构与接口（精确签名）

### 3.1 `Key` 新变体（末尾追加，旧 24 变体零 diff）

```rust
/// 按键。既有 24 变体的名称、顺序、判别值零改；四个窗口命令键追加在末尾（D-189）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    // ……旧 24 变体 Up..ZoomReset 逐一保持原顺序、原判别值……
    ZoomReset,
    /// Ctrl+T：新开一个独立窗口（由多窗口循环前置拦截）。
    NewWindow,
    /// Ctrl+W / 系统关闭按钮：关闭来源窗口；单窗口下等价于退出（D-192）。
    CloseWindow,
    /// Ctrl+Tab：按创建顺序循环到下一个窗口。
    NextWindow,
    /// Alt+1..9：直达第 N 个窗口（1-based，N∈1..=9）。
    SwitchWindow(u8),
}
```

- `Event` 仍 6 变体、`Cursor` 仍 2 变体、`ShellCommand` 仍 3 变体——**零追加**。
- `CloseWindow` 是唯一「既是命令键、又要在旧单窗口路径表现为退出」的变体（§3.4）。

### 3.2 `WindowSet` 两个加法式新方法（`zl-platform`，既有方法零改）

```rust
impl WindowSet {
    /// 把一个已经打开的窗口纳入集合并返回新分配的标识。
    /// 与 `open` 共用同一套 key 分配（失败不占 key 的语义由调用方保证：先建窗口再 attach）。
    pub fn attach(&mut self, window: Window) -> WindowKey;

    /// 非阻塞轮询全部窗口，返回首个拿到的事件及其来源窗口。
    ///
    /// 第一个窗口用传入的 `timeout` 等待负责节流，其余窗口一律 `Duration::ZERO`
    /// （真·非阻塞）；空集合直接返回 `None`。
    /// **本方法不调用阻塞式取事件接口**（QA 源码断言），只调用 `wait_event`。
    pub fn poll_any_nonblocking(&mut self, timeout: Duration) -> Option<(WindowKey, Event)>;
}
```

`poll_any_nonblocking` 的结构必须与 `poll_any` **同构**，仅把非首窗的调用换掉：

```text
if self.windows.is_empty() { return None; }
let mut first = true;
for (&key, window) in self.windows.iter_mut() {
    let event = if first {
        first = false;
        window.wait_event(timeout)          // 首窗：有界等待（抽干全线程队列）
    } else {
        window.wait_event(Duration::ZERO)   // 其余：真非阻塞，零 sleep
    };
    if let Some(event) = event { return Some((key, event)); }
}
None
```

- **禁止**在新方法注释或函数体出现 `poll_event` 字样（QA 对 `window_set.rs` 切片断言「新方法内零 `poll_event()`」）；注释写「阻塞式取事件接口」代替。
- `wait_event(Duration::ZERO)` 在 Win32 上先 `pump_messages()`（`PeekMessageW` + `DispatchMessageW` 抽干全线程），因此首窗的一次等待已把背景窗事件分派到各自 `pending`，后续零超时取用不丢事件、不阻塞。

### 3.3 Win32 关窗语义与纯翻译函数（`zl-platform/src/win32.rs`）

新增常量（消息与虚拟键，沿用既有 `const` 风格）：

```rust
const WM_CLOSE: u32 = 0x0010;
const VK_TAB: usize = 0x09;
const VK_T: usize = 0x54;
const VK_W: usize = 0x57;
const VK_1: usize = 0x31; // … VK_9 = 0x39（QA 真值表用字面值复算）
```

模块级**纯函数**（定义在 `window_proc` 之外，无 unsafe，可被 QA 在 Windows 上直接调用）：

```rust
/// 把 WM_KEYDOWN / WM_SYSKEYDOWN 的修饰键状态与虚拟键码翻译为逻辑按键。
/// 旧 23 条 WM_KEYDOWN 映射逐字保留；另加 4 条窗口命令键（D-189）。
/// `vk` 为原始虚拟键码数值；`Char` 仍由 WM_CHAR 解码器产生，本函数不产出。
fn translate_key(alt: bool, ctrl: bool, vk: usize) -> Option<Key>;
```

`window_proc` 内 `WM_KEYDOWN | WM_SYSKEYDOWN` 臂改为：`let key = translate_key(alt, ctrl, w);` 后沿用原 `match key { Some→push_back, None→DefWindowProcW }`（**该 match 与 `// SAFETY:` 注释不动**）。

关窗两个 arm（均位于既有 `unsafe` 块内，注释**不含** `unsafe`/`SAFETY` 字样）：

```rust
WM_CLOSE => {
    // 关窗请求改为逻辑按键，交回事件循环显式关闭来源窗口；不交给系统默认处理。
    (*state).pending.push_back(Event::Key(Key::CloseWindow));
    0
}
WM_DESTROY => {
    // 窗口销毁不再广播线程级退出消息；由事件循环按剩余窗口数决定是否结束。
    0
}
```

- `Drop for Window` 里的 `DestroyWindow`（`win32.rs:587-594`）**逐字不改**：每个窗口结束时仍走原销毁路径。
- `PostQuitMessage` 的 extern 声明（`:252`）保留不删；`pump_messages`/`poll_event`/`wait_event` 对 `WM_QUIT` 的防御性处理保留；只是本批代码不再主动投递 `WM_QUIT`。
- unsafe 白名单：`// SAFETY:` win32 **25** / schannel **14** 不变；新增注释无 `SAFETY`/`unsafe` 字样。

### 3.4 `BrowserShell` 穷尽匹配补丁（4 处，另起新臂）

`key()`（`:1047`）、`find_key()`（`:1196`）、`overlay_key()`（`:1271`）、`key()` 页面态（`:1110`）四处穷尽 `match key` 各**追加一个新臂**（不改既有六键字面串行、不加第 5 处「已拦截六键」、不用 `unreachable!`）：

```rust
// 窗口命令键：关窗在旧单窗口路径等价于退出；其余由多窗口循环前置处理。
Key::CloseWindow => ShellCommand::Quit,
Key::NewWindow | Key::NextWindow | Key::SwitchWindow(_) => ShellCommand::None,
```

- `global_key()`（`:1158`）已有 `_ => ShellCommand::None`，新键若意外到达自然落空，**不改**。
- `key()` 开头的六键 `matches!`（`:1049-1052`）**不含新键**：`Ctrl+T/W/Tab/Alt+N` 不会被误当全局六键处理，直接按状态分发；在编辑/查找/浮层态也返回正确值（查找态下 `CloseWindow→Quit` 保证点 X 总能退出）。
- 新臂注释只用「窗口命令键」措辞，**不出现** `已拦截六键`、`render_with_overlays`、`render_incremental`、`fn run_window_loop`。

### 3.5 `zhulong::window_tasks` 纯状态机（新模块，签名冻结为本轮契约）

```rust
// crates/zhulong/src/window_tasks.rs
use zl_platform::WindowKey;

/// 任务条上限：Alt+1..9 对应 9 个任务槽（C5）。
pub const MAX_TASKS: usize = 9;

/// 逻辑任务条：只认 `WindowKey`，维护「创建顺序 + 当前任务」。
/// 纯函数、无平台依赖、无窗口、无 unsafe；可独立 QA 测试（D-187）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskStrip {
    /// 存活任务标识，按创建顺序排列（与 `WindowSet::keys()` 同序）。
    order: Vec<WindowKey>,
    /// 当前任务标识；空任务条为 `None`。
    active: Option<WindowKey>,
}

impl TaskStrip {
    /// 构造空任务条。
    pub fn new() -> TaskStrip;

    /// 登记新任务。已达上限或 key 已存在时返回 `false` 且状态全不变；
    /// 否则追加到 `order` 末尾；仅当原为空时把 `active` 设为该 key，
    /// 非空时**保持当前任务不变**（D-194；主理人已裁定批准 Y-1：新窗口成为当前
    /// 由调用方在循环里显式 `focus`，状态机只负责登记、职责单一更可测）。
    pub fn open(&mut self, key: WindowKey) -> bool;

    /// 关闭任务。不存在返回 `false` 且不变。
    /// 若关非当前：当前不变；若关当前且仍有余项：取「后一个优先、末尾回绕首个」；
    /// 若关最后一项：`active` 变 `None`。
    pub fn close(&mut self, key: WindowKey) -> bool;

    /// 聚焦已有任务：存在则设为当前并返回 `true`；否则 `false` 且不变。
    pub fn focus(&mut self, key: WindowKey) -> bool;

    /// Ctrl+Tab：空集返回 `None` 且不变；否则当前按 `order` 前移一位（末尾回绕首个），
    /// 返回新的当前 key。
    pub fn next(&mut self) -> Option<WindowKey>;

    /// Alt+N（1-based，N∈1..=9）：命中则设为当前并返回该 key；
    /// `n==0` 或 `n>len` 返回 `None` 且 `active`/`order` 全不变。
    pub fn nth(&mut self, n: usize) -> Option<WindowKey>;

    /// 只读当前任务。
    pub fn active(&self) -> Option<WindowKey>;
    /// 只读创建顺序快照（clone）。
    pub fn keys(&self) -> Vec<WindowKey>;
    /// 任务数。
    pub fn len(&self) -> usize;
    /// 是否为空。
    pub fn is_empty(&self) -> bool;
}
```

**精确状态转移口径**（QA 据此自造向量，§10.1）：

| 操作 | 前置 | 结果 |
| --- | --- | --- |
| `open(A)` 空集 | `order=[] active=None` | `order=[A] active=A` |
| `open(B)` 非空 | `order=[A] active=A` | `order=[A,B] active=A`（**不夺 active**） |
| `open` 重复 key | 任意 | `false`，全状态不变 |
| `open` 第 10 项 | `len=9` | `false`，全状态不变 |
| `close(A)` 非当前 | `order=[A,B,C] active=B` | `order=[B,C] active=B` |
| `close(B)` 当前中间 | `order=[A,B,C] active=B` | `order=[A,C] active=C`（后一个） |
| `close(C)` 当前末尾 | `order=[A,B,C] active=C` | `order=[A,B] active=A`（回绕） |
| `close(A)` 最后一项 | `order=[A] active=A` | `order=[] active=None` |
| `close(不存在)` / 二次 close | 任意 | `false`，计数不变 |
| `next()` | `order=[A,B,C] active=A` | `active=B`；连续三次 `B→C→A` |
| `next()` 空集 | `order=[]` | `None`，不变 |
| `nth(2)` | `order=[A,B,C]` | `active=B`，返回 `Some(B)` |
| `nth(9)` / `nth(0)` | `order=[A,B]` | `None`，`active`/`order` 全不变 |
| `focus(C)` | 存在 | `active=C`；`focus(Z)` 不存在 → `false` 不变 |

### 3.6 新循环与派发入口（`zhulong/src/lib.rs`，全部位于原循环之前）

```rust
/// 单个窗口在循环里的专属状态：标识 + 完全自含的外壳 + 独立光标状态。
struct WindowSlot {
    /// 同时是 `WindowSet` 键与 `TaskStrip` 任务标识。
    key: WindowKey,
    /// 该窗口专属外壳（页面、历史、滚动、缩放、查找、拖动、指针全独立，零新增字段）。
    shell: BrowserShell,
    /// 该窗口专属光标状态（原单变量 `cursor_state` 不再跨窗共享）。
    cursor: Cursor,
}

/// 多窗口轮询节流：8ms；只在有新事件或超时后返回，避免忙等。
const MULTI_POLL_TIMEOUT: Duration = Duration::from_millis(8);

/// 多窗口事件循环：按事件来源 key 路由到对应 `WindowSlot`。
/// 1 个窗口时走与原单窗口循环等价的事件-响应序列；≥2 个窗口时启用任务条切换。
/// 定义于原单窗口循环之前，函数名不以 `run_window_loop` 开头（源码断言纪律 D-197）。
fn run_window_set_loop<F>(
    mut set: WindowSet,
    mut slots: Vec<WindowSlot>,
    mut tasks: TaskStrip,
    text: &dyn TextEngine,
    open_window: F,
) -> Result<(), String>
where
    F: Fn(&str, u32, u32) -> Result<Window, String>;

/// 统一派发入口的可注入版本（C1）：构造首个 shell+window 后交给多窗口循环；
/// 无窗口能力时保持原 headless 降级语义；注入点仅供测试/自定义后端。
#[allow(clippy::too_many_arguments)]
pub fn run_windows_or_headless_with<F>(
    location: &Location,
    width: u32,
    height: u32,
    text: &dyn TextEngine,
    session: Option<Session>,
    headless: bool,
    out: Option<&Path>,
    open_window: F,
) -> Result<OpenOutcome, String>
where
    F: Fn(&str, u32, u32) -> Result<Window, String>;

/// 生产入口：`open_window` 固定为 `Window::open`。
pub fn run_windows_or_headless_at(
    location: &Location,
    width: u32,
    height: u32,
    text: &dyn TextEngine,
    session: Option<Session>,
    headless: bool,
    out: Option<&Path>,
) -> Result<OpenOutcome, String>;

/// 脚本改写 DOM 后的多窗口派发入口；仅换循环，DOM/CSS 构造沿用既有函数。
pub fn run_windows_page_or_headless(
    page: Page,
    location: &Location,
    width: u32,
    height: u32,
    text: &dyn TextEngine,
    session: Option<Session>,
    headless: bool,
    out: Option<&Path>,
) -> Result<OpenOutcome, String>;

/// 显式多窗口入口（U-G8-10）：与旧 `run_window_at_with_opener` 同构，但走多窗口循环；
/// 无 headless 降级、开窗失败原样透传错误；供调用方直接以多窗口模式启动。
pub fn run_windows_at_with_opener<F>(
    location: &Location,
    width: u32,
    height: u32,
    text: &dyn TextEngine,
    session: Option<Session>,
    open_window: F,
) -> Result<(), String>
where
    F: Fn(&str, u32, u32) -> Result<Window, String>;
```

**`run_window_set_loop` 调用关系**：

1. 初始化：对每个 `slot` 执行一次 `window.present(&slot.shell.render_with_overlays(text))`（与原循环首帧一致）。
2. 主循环条件：`while !tasks.is_empty()`（等价 `!set.is_empty()`；三者同步维护，§5）。
3. 取事件：`let Some((key, event)) = set.poll_any_nonblocking(MULTI_POLL_TIMEOUT) else { continue; };`（**零 `poll_event()`**）。
4. 找来源槽：`slots.iter_mut().find(|s| s.key == key)`；找不到（不同步的陈旧事件）则忽略，`continue`。
5. 事件分派（详见 §5）：命令键前置拦截，其余只投递来源槽。
6. `repaint` 为真时：仅对**来源窗口** `set_title(shell.title())` + `present(render_with_overlays)`；标题不加序号（C8）。
7. 循环自然结束（最后窗口关闭）→ `Ok(())`；不返回错误即进程正常退出。

**入口路径对照（主理人硬约束 H3：哪条是默认路径，必须写清）**：

| 入口 | 角色 | 内部实现 | 签名 |
| --- | --- | --- | --- |
| `main.rs` `open` 分支（CLI / app 默认路径） | **默认路径，明确切到新派发** | 普通位置走 `run_windows_or_headless_at`，脚本 DOM 走 `run_windows_page_or_headless`；两者都进入 `run_window_set_loop`（1 窗等价、≥2 窗多窗） | `main.rs` 属二进制内部，仅换调用名，headless/降级/脚本构造逻辑零改 |
| `run_windows_or_headless_at` / `run_windows_or_headless_with` / `run_windows_page_or_headless` / `run_windows_at_with_opener` | 新增公开派发入口（供调用方显式多窗启动、供测试注入） | 构造首窗后委派 `run_window_set_loop` | 全部加法式，零删改既有签名 |
| `run_window_or_headless_with` / `run_page_or_headless` / `run_window_at_with_opener` | **旧公开入口（保留，不改默认语义）** | **逐字委派原 `fn run_window_loop`**（逐字不改） | 零改；其内部实现允许委派但不能删改签名 |
| `run_window_at` / `run_window` | 旧公开入口的薄包装 | 经 `run_window_at_with_opener` 落到原循环 | 零改 |

> 结论：**默认 CLI/app 路径 = 新派发入口 + 新循环**；**旧三个公开入口 = 原循环逐字委派**。二者并存、互不改写；单窗零回归由 H1 的行为向量证明，不靠「源码等价推理」放行。

### 3.7 新窗口外壳创建（C4）

```text
来源槽 source = 事件来源窗口对应的 WindowSlot
loc   = source.shell.location().clone()
(w,h) = set.window(source.key).client_size()   // 取来源窗口客户区尺寸
shell = match loc {
    Location::File(path) => BrowserShell::open(&path, w, h, text),
    Location::Url(_)     => BrowserShell::open_location(
                                &loc, w, h, text, Some(Session::new())),   // 全新会话，无 Clone
};
```

- 任一失败（shell 加载失败 / 达上限 / `open_window` 开窗失败）→ 在**来源外壳**写中文状态栏原因、不 push slot、不改 `tasks`；`shell` 尚未 attach 时失败自然 drop，**无窗口泄漏**。
- 成功顺序必须「先建 shell → 再 `open_window` → 再 `set.attach` → 再 `tasks.open` + `tasks.focus` → 再 present」：`open`/`attach` 失败都不留半登记状态。

### 3.8 类图（Mermaid，内嵌）

```mermaid
classDiagram
    class TaskStrip {
        <<module: zhulong/src/window_tasks.rs>>
        -order: Vec~WindowKey~
        -active: Option~WindowKey~
        +MAX_TASKS: usize = 9
        +new() TaskStrip
        +open(WindowKey) bool
        +close(WindowKey) bool
        +focus(WindowKey) bool
        +next() Option~WindowKey~
        +nth(usize) Option~WindowKey~
        +active() Option~WindowKey~
        +keys() Vec~WindowKey~
        +len() usize
        +is_empty() bool
    }
    class WindowSlot {
        <<struct: zhulong/src/lib.rs>>
        -key: WindowKey
        -shell: BrowserShell
        -cursor: Cursor
    }
    class WindowSet {
        <<zl-platform, 既有方法零改>>
        -next_key: u64
        -windows: BTreeMap~WindowKey, Window~
        +poll_any(Duration) Option~(WindowKey,Event)~
        +attach(Window) WindowKey
        +poll_any_nonblocking(Duration) Option~(WindowKey,Event)~
        +open(str,u32,u32) Result~WindowKey,String~
        +close(WindowKey) bool
        +window_mut(WindowKey) Option~Window~
        +keys() Vec~WindowKey~
    }
    class WindowKey {
        <<newtype>>
        +0: u64
    }
    class Window {
        <<门面, 七方法零改>>
        +poll_event() Option~Event~
        +wait_event(Duration) Option~Event~
        +present(Canvas)
        +set_title(str)
        +set_cursor(Cursor)
        +client_size() (u32,u32)
    }
    class BrowserShell {
        <<一窗一外壳, 零新增字段>>
        -location: Location
        -session: Option~Session~
        +location() Location
        +key(Key,TextEngine) ShellCommand
        +resize(u32,u32,TextEngine)
        +wheel(i32) bool
        +mouse_down(f32,f32,TextEngine) bool
        +mouse_up(f32,f32) bool
        +mouse_move(f32,f32)
        +set_pointer(f32,f32)
        +render_with_overlays(TextEngine) Canvas
        +title() String
    }
    class Key {
        <<enumeration, 末尾追加 4>>
        ZoomReset
        NewWindow
        CloseWindow
        NextWindow
        SwitchWindow(u8)
    }
    class Event {
        <<enumeration, 6 变体零改>>
        Resize
        MouseMove
        MouseDown
        MouseWheel
        Key
        MouseUp
    }
    class RunWindowSetLoop {
        <<fn: zhulong/src/lib.rs>>
        +run_window_set_loop(WindowSet,Vec~WindowSlot~,TaskStrip,TextEngine,opener) Result
    }
    class TranslateKey {
        <<pure fn: zl-platform/src/win32.rs>>
        +translate_key(alt:bool,ctrl:bool,vk:usize) Option~Key~
    }
    TaskStrip o-- WindowKey : 任务标识
    WindowSlot o-- WindowKey : 同键对齐
    WindowSlot o-- BrowserShell : 一窗一外壳
    WindowSlot o-- Cursor : 独立光标态
    WindowSet o-- WindowKey : 集合键
    WindowSet o-- Window : 持有 HWND/pending
    RunWindowSetLoop --> WindowSet : poll_any_nonblocking
    RunWindowSetLoop --> TaskStrip : open/close/focus/next/nth
    RunWindowSetLoop --> WindowSlot : 按来源 key 路由
    RunWindowSetLoop --> BrowserShell : render/title/key
    Window ..> Event : 事件来源 = WindowKey
    Event o-- Key
    TranslateKey ..> Key : 纯逻辑翻译
```

---

## 4. 程序调用流程（Mermaid，内嵌）

### 4.1 默认 open → 派发 → 首帧 → 事件循环

```mermaid
sequenceDiagram
    participant M as main.rs open
    participant D as run_windows_or_headless_at
    participant S as shell_and_window
    participant L as run_window_set_loop
    participant W as WindowSet
    participant T as TaskStrip
    participant B as BrowserShell

    M->>D: location, session, headless
    D->>S: 构造首个 shell + window（注入 opener）
    alt headless 或开窗失败
        D-->>M: Headless（原降级语义）
    else 有窗口
        D->>W: attach(window) → key=A
        D->>T: new() + open(A) → active=A
        D->>L: (set, [slotA], tasks, text, opener)
        L->>B: render_with_overlays → window.present（首帧）
        loop while !tasks.is_empty()
            L->>W: poll_any_nonblocking(8ms)
            W-->>L: (source_key, Event)
            L->>L: find slot by source_key
            L->>B: 按来源路由（命令键先拦截）
            opt repaint
                L->>B: title()
                L->>W: window_mut(key).set_title + present(render_with_overlays)
            end
        end
        L-->>D: Ok(())（最后窗口关闭）
        D-->>M: Window
    end
```

### 4.2 Ctrl+T 新开窗口（C4）

```mermaid
sequenceDiagram
    participant W as win32 window_proc
    participant L as run_window_set_loop
    participant T as TaskStrip
    participant B as 来源 BrowserShell
    participant N as 新 BrowserShell
    participant S as WindowSet

    W->>L: (A, Event::Key(NewWindow))
    L->>L: source=A，拦截命令键（不投递 shell.key）
    alt tasks.len() >= 9
        L->>B: status = 中文「最多 9 个窗口」
    else 未达上限
        L->>B: location().clone() → loc
        L->>S: window(A).client_size() → (w,h)
        alt loc = File(path)
            L->>N: BrowserShell::open(path,w,h,text)
        else loc = Url
            L->>N: open_location(loc,w,h,text,Some(Session::new()))
        end
        alt shell 加载失败 / 开窗失败
            L->>B: status = 中文失败原因（无窗口泄漏）
        else 成功
            L->>S: open_window(title,w,h) → attach → key=B
            L->>T: open(B) + focus(B) → active=B
            L->>L: slots.push(slotB{cursor=Arrow})
            L->>S: present(B) 新窗口首帧
        end
    end
```

### 4.3 关窗与进程退出（C2）

```mermaid
sequenceDiagram
    participant U as 用户（Ctrl+W / 点 X）
    participant W32 as win32 window_proc
    participant P as 事件队列 pending
    participant L as run_window_set_loop
    participant S as WindowSet
    participant T as TaskStrip
    participant OLD as 旧 run_window_loop（单窗路径）

    U->>W32: WM_CLOSE
    W32->>P: push Event::Key(CloseWindow)（不交 DefWindowProc）
    alt 多窗口循环
        P-->>L: (source_key, CloseWindow)
        L->>S: close(source_key) → Window Drop → DestroyWindow → WM_DESTROY(无广播)
        L->>T: close(source_key)
        alt tasks 空
            L-->>L: while 条件失败 → return Ok(()) 进程退出
        else 仍有窗口
            L->>T: active（关当前则已重选）
            L->>S: present(新 active 窗口)
        end
    else 旧单窗口入口（逐字不改）
        P-->>OLD: Event::Key(CloseWindow)
        OLD->>OLD: shell.key → ShellCommand::Quit → break
        OLD-->>OLD: Ok(()) → window drop → DestroyWindow(无广播) → 进程退出
    end
    Note over S: 没有任何代码投递 WM_QUIT；其他窗口不误判关闭
```

### 4.4 任务切换与「按来源路由」（C3）

```mermaid
sequenceDiagram
    participant U as 用户
    participant W32 as win32（OS 前台 HWND=B）
    participant L as run_window_set_loop
    participant T as TaskStrip
    participant SA as shell A
    participant SB as shell B

    U->>L: Alt+1（逻辑切到 A）
    L->>T: nth(1) → active=A
    L->>L: present(A 的窗口像素)
    Note over L,W32: 不调用 SetForegroundWindow；OS 前台仍是 B
    U->>W32: 键入字符（键盘落在 B）
    W32->>L: (B, Event::Key(Char))
    L->>SB: 按来源 key=B 路由（不是按 active=A）
    SB-->>L: Repaint
    L->>L: 只 present(B 的窗口)
    Note over SA,SB: A 未被重绘、未收到输入；逻辑 active 与输入目标可不同（C3 已知行为）
```

---

## 5. 窗口生命周期与完整状态转换

### 5.1 事件路由规则（U-G8-8）

| 事件 | 处理对象 | 是否跨窗 | 说明 |
| --- | --- | --- | --- |
| `Resize{w,h}` | 来源槽 shell 就地 `resize` | 否（但来源可以是背景窗） | **唯一例外**：背景窗口尺寸变化也要正确更新，present 来源窗口 |
| `MouseWheel` | 来源槽 shell `wheel` | 否 | 滚动只进来源 |
| `MouseMove` | 来源槽 shell `set_pointer` + `is_hand_cursor` + 拖动 `drag_scroll` | 否 | 光标状态存来源槽，变化时 `set_cursor` 来源窗口 |
| `MouseDown` / `MouseUp` | 来源槽 shell `mouse_down`/`mouse_up` | 否 | 命中/拖动只在来源 |
| `Key(普通键)` | 来源槽 shell `key` | 否 | 旧 24 键行为逐字等价 |
| `Key(NewWindow)` | **循环前置拦截** | 新建槽 | §3.7、§4.2 |
| `Key(CloseWindow)` | **循环前置拦截** | 关来源槽 | §4.3 |
| `Key(NextWindow)` | **循环前置拦截** | 切 active | `tasks.next()` → present 新 active |
| `Key(SwitchWindow(n))` | **循环前置拦截** | 切 active | `tasks.nth(n)` → present 新 active |

- **路由严格按「事件来源 `WindowKey`」，不按 `tasks.active()`**（C3）：错位投递向量「键来自 B 却进 A」必须被源码断言 + 状态机测试证伪（§10.2）。
- **背景窗不被动重绘**：只有「来源窗口 repaint」与「切窗/关窗后 present 目标窗口」两类主动 present；其余窗口保留上一帧（Win32 `State.pixels` 已保留）。
- 三者（`WindowSet`、`slots`、`tasks`）在每次 open/close 后必须同序同步：key 来自 `set.attach`/`set.open` 的返回值，一次操作同时更新三处；QA 以状态序列校验。

### 5.2 六个关键操作的状态转换表

| 操作 | 前置 | `TaskStrip` | `WindowSet` / `slots` | present / 前台 |
| --- | --- | --- | --- | --- |
| **Ctrl+T** | len<9 | `open(B)` + `focus(B)` → active=B | attach 新窗 + push slotB | present 新窗；OS 前台可为新窗（新建窗口通常自带前台，非强制） |
| **Ctrl+T** | len=9 | 不变 | 不变 | 中文状态栏，无新窗 |
| **Ctrl+W / 点 X** | 多窗且非唯一 | `close(key)`，关当前则重选 active | `close(key)` 移除窗 + slot | present 新 active；Windows 前台不强制切换 |
| **Ctrl+W / 点 X** | 唯一窗口 | `close(A)` → active=None | `close(A)` → 空 | 循环结束 → 进程退出 |
| **点 X** | 旧单窗口入口 | — | `WM_CLOSE→CloseWindow→Quit→break` | 窗口 drop 销毁 → 进程退出 |
| **Alt+N** | n≤len | `nth(n)` → active=第 n 个 | 不变 | present 第 n 个窗；OS 前台不变（C3） |
| **Alt+N** | n>len 或 n=0 | 不变（越界无副作用） | 不变 | 无 present |
| **Ctrl+Tab** | len≥2 | `next()` → active 前移 | 不变 | present 新 active；OS 前台不变（C3） |
| **Ctrl+Tab** | len≤1 | 单窗 `next()` 返回自身/空 | 不变 | 无副作用 |
| **Esc** | 任意 | 视为关来源窗（与 CloseWindow 同） | 关来源窗 | 单窗下表现为退出（D-192）；多窗下关当前窗 |

### 5.3 「关最后一个窗口才退出」如何保证（C2 核心论证）

1. **不再有线程级退出广播**：`WM_DESTROY` 去掉 `PostQuitMessage(0)`，全仓无任何代码主动投递 `WM_QUIT`；因此关任一窗口不会让其它窗口的 `wait_event`/`poll_event` 收到退出信号。
2. **关窗是显式单窗操作**：`WM_CLOSE` 只把 `CloseWindow` 压入**来源窗口**的 `pending`，不交 `DefWindowProc`（不触发系统销毁）；循环收到后只 `set.close(source_key)` + `tasks.close(source_key)`，仅销毁来源 HWND。
3. **退出条件唯一化**：新循环 `while !tasks.is_empty()`；最后一项关闭后 `active=None`、`set.is_empty()`，循环自然返回 `Ok(())`，`main` 随进程正常结束——**不依赖 `WM_QUIT`**。
4. **旧单窗口路径等价**：Esc / 点 X → `ShellCommand::Quit` → `break` → 窗口 drop → `DestroyWindow` → `WM_DESTROY`（无广播）→ `main` 返回。用户可观察结果与 HEAD 一致。
5. **残留防御**：`poll_event`/`wait_event`/`pump_messages` 中对 `WM_QUIT` 的处理保留，若外部（非本批代码）投递 `WM_QUIT` 仍按原语义收尾；本批不改变这些分支。

---

## 6. 三个代码阻塞点的解法（团队交办）

| 阻塞点 | 根因（源码） | 解法（D 编号） | QA 判据 |
| --- | --- | --- | --- |
| **① `poll_any` 非首窗阻塞** | `window_set.rs:85` 用 `window.poll_event()`；Win32 是阻塞 `GetMessageW`（`win32.rs:531-558`），三窗以上会卡死 | D-186：新增 `poll_any_nonblocking`，非首窗 `wait_event(Duration::ZERO)`；原 `poll_any` 一行不改 | 源码断言新方法内零 `poll_event()`；三窗调度顺序用假事件源/纯逻辑层验证；桌面用例 `#[ignore]` |
| **② `WM_DESTROY` 广播 `WM_QUIT`** | `win32.rs:762-765` 线程级广播 → 关一窗误判全关 | D-188（C2）：`WM_CLOSE` 压 `CloseWindow` 不交默认过程；`WM_DESTROY` 去广播；退出改为循环条件；unsafe 25/14 不增 | 关中间窗其余两窗帧/状态逐字节不变；关最后窗正常退出；`// SAFETY:` 计数 25/14；新注释无 `unsafe`/`SAFETY` 字样 |
| **③ GUI 无多窗口事件入口 + 源码断言布局** | GUI 只走 `run_window_loop`（`lib.rs:2561`）；`find("fn run_window_loop")` 切片锁死 2/0/MouseUp | D-185/D-197：新循环 `run_window_set_loop` 定义在其之前、名不以其开头；新代码全在前；旧入口逐字委派 | QA 切片仍命中原函数且 2/0/含 MouseUp；六键串/4 注释/0 `unreachable!` 全绿 |

---

## 7. 基线保护逐环节论证

### 7.1 为什么单窗口 11 PNG 与 `PaintStats` 零变化

| 环节 | 事实 | 保护机制 |
| --- | --- | --- |
| PNG 入口 | `render_regression.rs:47-57` 对 10 页 `Page::snapshot()→to_png()`；`qa_l1_table_snapshot.rs:31` 对 `m2-table` 同路径 | 全程不经过 `BrowserShell` 关键路径与新循环；新 Key 变体不影响布局/绘制；新模块不被 PNG 测试引用 |
| 旧公开入口 | `run_window_or_headless_with`/`run_page_or_headless`/`run_window_at_with_opener` 仍逐字委派原 `run_window_loop` | 原函数体零 diff；其两处 `render_with_overlays`（首帧 + 重绘）与零处 `render_incremental` 保持 |
| 默认 open（C1） | 切到 `run_windows_or_headless_at` → 新循环；1 窗时事件-响应序列与原循环同构 | 新循环复用 `render_with_overlays`（默认 zoom=100 走原路径），不新增 `render_incremental`；`BrowserShell` 零新增字段 → `PaintStats` 逐字段一致 |
| 命令键静默 | 新 4 键只在被显式按下时拦截；不产生 `Key::Char`、不改编辑态/查找态语义 | 编辑/查找/浮层态新臂返回 `None`/`Quit`；六键字面串原样 |
| 状态栏 | 中文提示只在错误/上限/切换场景写入 `status`；默认路径不写 | PNG 不经外壳 `status`；标题不加序号（C8），`shell.title()` 原样 |

**结论（按主理人硬约束 H1 修正）**：上表给出的是**构造性保护理由**，但**不得以此作为放行依据**。单窗零回归**必须**由 QA 用 §9.0 的行为向量**逐字段实测**证明：`PaintStats`、标题、光标、11 PNG、全部旧 24 键位、鼠标/滚轮/`Resize` 事件响应都与 HEAD 等价。**没有行为向量证据，仅凭「源码等价推理」不得放行**——这是本批单窗零回归的硬门槛，不是可选项。

### 7.2 为什么公开签名与冻结枚举零漂移

- `Key` 旧 24 变体零 diff，仅末尾追加 4；`Event` 6、`Cursor` 2、`ShellCommand` 3、`Display` 8、`to_json` 38、`TimelineKind` 11、`LayoutDependency` 3 全零漂移。
- `WindowSet` 既有 10 个方法零改，只新增 `attach`、`poll_any_nonblocking`。
- `BrowserShell` 既有全部方法签名零改、零新增字段；`Page` 既有方法零改。
- 新增均为**公开加法式函数/私有结构**，不构成既有签名删改。

### 7.3 为什么源码断言保持（2/0、六键串、4 注释、0 panic）

**主理人硬约束 H2（逐字 + 断言双锁）**：原 `fn run_window_loop` 函数体**逐字不改**——不仅断言计数保持，连函数体内每一行（含注释、空行、分支顺序）都零 diff，QA 以 `git diff` 对函数体范围做零行变化核验。

- 新循环、新入口、`WindowSlot`、`MULTI_POLL_TIMEOUT`、4 处新臂全部位于 `fn run_window_loop` **之前**；新循环名不以 `run_window_loop` 开头（否则 `source.find` 命中新函数，切片错位）。
- **新增代码与注释一律不得出现字面串** `fn run_window_loop`（含文档注释、行内注释、字符串）：任何前置同名串都会让 `find` 提前命中并使 2/0 断言变红；指代原循环统一写「原单窗口循环」。
- 切片命中原函数，仍为 `render_with_overlays==2`、`render_incremental==0`、含 `Event::MouseUp`；切片内不新增这三类计数（新臂注释用中性措辞，见 §3.4）。
- 六键字面串 5 处原样保留；`已拦截六键` 仍 4 处（新臂注释不写这五个字）；`unreachable!` 新代码 0 处（新臂返回 `None`/`Quit`）。
- 以上四条任一条变红即停机（D-198），不得改断言迁就实现。

### 7.4 为什么 unsafe / 依赖 / 范围零越界

- win32 新增逻辑全在 `window_proc` 既有 `unsafe` 块内；`translate_key` 是块外纯函数；`// SAFETY:` 计数 win32 25 / schannel 14 不增；新注释无 `unsafe`/`SAFETY` 字样。
- `window_tasks.rs`、`window_set.rs` 新代码在 `#![forbid(unsafe_code)]` / `#![deny(unsafe_code)]` crate 内，零 unsafe。
- 不改任何 `Cargo.toml`；`Cargo.lock` diff 0、`source =` 157。
- 其它批次零夹带：X11 / 脚本 DOM / M7 / M8 / R31 / N21 / M9 / 代理 / 标签条绘制 / 任务中心改动均 0 行 diff；脚本分支只换派发调用名，DOM/CSS 构造逻辑零改。

### 7.5 为什么窗口标题与可见文案不破坏基线

- `set_title` 参数仍为 `shell.title()` 原样，不加「①/②」序号前缀（C8）；不改任何标题断言、不改 GUI 截图口径。
- 新增用户可见文案均为**简体中文**，只写在状态栏 `status`（最多 9 窗 / 加载失败 / 开窗失败 / 焦点不同步提示 P1），理由可区分；不新增英文文案。

---

## 8. 冻结清单（逐项零 diff API 与锚点）

1. **原单窗口循环**：`fn run_window_loop` 函数体逐字零 diff（`render_with_overlays` 恰 2 处、`render_incremental` 0 处、`Event::MouseUp` 分派存在）。
2. **QA 断言面**：`qa_yan_g4_overlays.rs`、`qa_yan_g7_bar.rs`、`qa_l1_redline.rs`、`render_regression.rs`、`qa_l1_table_snapshot.rs` 全部零改（只读）。
3. **平台契约**：`Key` 旧 24 变体、`Event` 6、`Cursor` 2、`WindowKey` 定义零改；`Window` 七个公开方法 + `wait_event` 零改；`WindowSet` 既有 10 方法零改。
4. **外壳 API**：`BrowserShell::{open,open_location,from_page,page,path,location,title,scroll,status,zoom,key,wheel,mouse_down,mouse_up,mouse_move,set_pointer,resize,navigate,navigate_to,go_back,go_forward,reload,home,paint_stats,find_state,render,render_incremental,render_with_overlays,compose_frame,compose_toolbar,shell_canvas}` 签名零改；零新增字段。
5. **内核与绘制**：`Page` 既有全部方法签名零改；`draw_border`/`paint_tree`/`paint_tree_region(_scrolled)`/`Canvas` 全部零改。
6. **序列化与 UA/DOM**：`Style::to_json` 仍 38 键且键序不变；`Display` 8 变体；`zl-css/src/ua.rs`、`zl-dom/**`、`title_of`、`location_display_path` 零改。
7. **测试断言**：既有断言不删、不改弱、不放宽；2/0 与逐字节断言、六键串、4 处注释、红线四项全绿；无历史断言需更正。
8. **PNG 基线**：10 页 + `layout_l1/m2-table.png` 共 11 张逐字节零变化；不使用 `UPDATE_SNAPSHOTS=1`。
9. **红线**：`Cargo.lock` diff 0 且 `source =` 157；unsafe 白名单 win32 25 / schannel 14；核心 crate `#![forbid(unsafe_code)]`；`unreachable!` 新代码 0。
10. **范围**：多窗口以外的批次项零夹带；M5 `TaskStrip`/`TaskId` 与 `zhulong task` 六子命令零改（本批 `TaskStrip` 是 GUI 任务条状态机，与 M5 任务内核**同名不同物**，互不引用）。
11. **默认入口路径（H3）**：默认 CLI/app `open` → `run_windows_or_headless_at` / `run_windows_page_or_headless` → `run_window_set_loop`；旧三个公开入口（`run_window_or_headless_with` / `run_page_or_headless` / `run_window_at_with_opener`）签名零改、内部委派原 `run_window_loop`；`main.rs` diff 仅换调用名。
12. **单窗零回归证据（H1）**：`PaintStats`/标题/光标/11 PNG/旧 24 键/鼠标/滚轮/`Resize` 必须由 `qa_yan_g8_singlerun.rs` 逐字段实测对齐 HEAD；无行为向量即不得放行，源码等价推理无效。

---

## 9. QA 移交判据（自造向量清单）

> 工程师不得代写 QA 向量；以下由 QA 在 `qa_yan_g8_*` 独立实现，逐条可测，`ROUTE: NoOne` 才结项。所有新增测试名、注释、失败信息全中文；不落盘、不新增 PNG。

### 9.0 单窗零回归行为向量（主理人硬约束 H1 / H2 / H3，必测）

> 本节能「放行」单窗零回归的**唯一**证据形式：QA 自造、**逐字段实测**与 HEAD 参考行为等价。**源码等价推理不构成证据**。新增独立文件 `qa_yan_g8_singlerun.rs`（不复用工程师夹具）。

**9.0.1 旧 24 键位逐键行为向量（外壳状态序列 + 返回值对齐 HEAD）**

- 对每个旧键 `Key`（24 个）逐一驱动 `BrowserShell::key(key, text)`，在三种上下文（页面态 / 地址栏编辑态 / 查找态）各造一组向量，断言返回的 `ShellCommand` 与外壳可观测字段序列**与 HEAD 参考实现逐字段相等**：
  - 导航类 `Back/Forward/Reload/HomePage` → `location()`、`history` 序列、`index` 等价；
  - 滚动类 `Up/Down/PageUp/PageDown/Home/End` → `scroll()` 与路径无关字段等价；
  - `FocusAddress/Enter/Backspace/Delete/Char/Left/Right` → 地址栏编辑态插入符/文本结果等价；
  - 六键 `Find/Bookmark/History/ZoomIn/ZoomOut/ZoomReset` → `find_state()`、收藏、浮层、`zoom()` 等价（**含「已拦截六键」在编辑/查找/浮层态的优先拦截结果**）；
  - `Escape` → `ShellCommand::Quit` 等价。
- 阴性对照：`Ctrl+T` 等新键在**单窗未按下时**不参与任何旧键序列；旧键对外暴露的枚举值不变。

**9.0.2 鼠标 / 滚轮 / `Resize` 事件响应行为向量**

- 以同一自造 HTML 造外壳 A（走新派发单窗）与参考外壳 B（HEAD 语义参考），对同一事件序列 `MouseMove`/`MouseDown`/`MouseUp`/`MouseWheel`/`Resize{width,height}×N` 逐事件比对：
  - `PaintStats` 逐字段相等（`full_paints`/`last_path`/脏区统计等，按 `PaintStats` 公开字段全量）；
  - `scroll()`、`set_pointer` 后的命中判定、拖动状态（`scroll_drag` 可观测结果）相等；
  - `Resize{w=0}` / `Resize{h=0}` 的丢弃语义相等；
  - 标题：`title()` 与 HEAD 逐字节相等（无序号前缀，C8）。
- 光标：以事件序列驱动后，断言期望的 `Cursor::Arrow`/`Cursor::Hand` 转换序列与 HEAD 相等（光标状态按来源槽维护的单窗表现等价）。

**9.0.3 `PaintStats` / 11 PNG 行为向量（H1 显式点名）**

- `PaintStats`：每一段事件序列结束都断言与 HEAD 参考外壳逐字段相等（不是只查 `full_paints`）。
- 11 PNG：10 页 + `m2-table` 逐个 `git hash-object` 与 HEAD blob 比对全 SAME，SHA256 清单 diff 空；`render_regression` 1/1 全绿；不使用 `UPDATE_SNAPSHOTS=1`。

**9.0.4 源码级零行 diff 与路径向量（H2 / H3）**

- 原 `fn run_window_loop` 函数体范围（从 `fn` 到其闭合大括号）`git diff` 输出**空**（逐字不改，非仅计数不变）。
- 源码断言：`find("fn run_window_loop")` 切片 `2/0/含 Event::MouseUp`；六键字面串原样；`已拦截六键` 恰 4；`unreachable!` 全仓新代码 0；新循环名不以 `run_window_loop` 开头且定义在前；新增代码与注释中 `fn run_window_loop` 字面串出现次数为 0（在**原函数体之外**统计）。
- 入口路径向量（H3）：`main.rs` diff 仅含 `open` 分支调用名替换；默认路径落到 `run_windows_or_headless_at`/`run_windows_page_or_headless` → `run_window_set_loop`；旧三公开入口仍落到原 `run_window_loop`（源码断言其调用目标）。

**9.0.5 放行口径**：9.0.1～9.0.4 全绿且无 `ROUTE` 冲突，方可判定单窗零回归通过；任一子项红即 `ROUTE: NoOne` 不成立，禁止以「构造等价」豁免。

### 9.1 `TaskStrip` 全转换 + 阴性对照（`qa_yan_g8_tasks.rs`）

- 按 §3.5 状态转移表逐行造向量：创建顺序（`open` 不夺 active——主理人已裁定 Y-1 批准，`open A,B,C` 后 `active==A`）、新窗「成为当前」由循环显式 `focus` 达成、`next` 循环 `A→B→C→A`、`nth(2)` 命中 / `nth(9)`+`nth(0)` 越界无副作用、关非当前 / 关当前中间 / 关当前末尾回绕、重复关 / 不存在关、关最后一项、第 10 次 `open` 返回 `false`。
- **阴性对照**：越界 `nth` 后 `keys()`/`active()` 全等初值；`close` 不存在后 `next_key` 不受影响；空集 `next()==None`。
- 平台无关：不构造 `Window`、不读环境变量，CI 可跑。

### 9.2 键位真值表（`qa_yan_g8_keys.rs`）

- 28 行口径：**旧 24 条 = 23 条 `WM_KEYDOWN` 映射 + `Char` 由 `WM_CHAR` 解码器产生（本函数不产出，单列一行标注）**；**新 4 条** = `Ctrl+T/W/Tab`、`Alt+1..9`。
- 旧 23 条逐行与 HEAD 映射一致：`Alt+←/→/Home`、`Ctrl+F/D/H/L/=/-/0`、`F5`、`↑↓/PgUp/PgDn/Home/End/Esc/←/→/Enter/Backspace/Delete`。
- 新 4 条：(false,true,VK_T)→NewWindow；(false,true,VK_W)→CloseWindow；(false,true,VK_TAB)→NextWindow；(true,_,VK_1..VK_9)→SwitchWindow(1..9)。
- **阴性对照**：`Alt+F`、`Ctrl+Alt+T` 等未定义组合保持 `None`（按 match 优先级复核）。
- 非 Windows：`translate_key` 不可跑时降级为源码断言 + `Key` 变体存在性断言，QA 在报告标注强度下降。

### 9.3 状态隔离与按来源路由（`qa_yan_g8_routing.rs`）

- 用 `BrowserShell::from_page` 造两独立外壳 A/B（不经 `Window`）：A 执行 `ZoomIn`/`navigate_to`/开查找/滚动；逐字段断言 B 的 `zoom()/location()/find_state()/PaintStats` 等于参考外壳初值。
- **错位投递证伪**：源码断言路由按 `source_key` 而非 `active`；纯路由向量「事件 key=B、active=A」必须投递到 B 外壳。
- 源码断言：新循环名不以 `run_window_loop` 开头且定义在前；新循环与 `poll_any_nonblocking` 内零 `poll_event()`；原循环切片 `2/0/MouseUp`；六键字面串原样、`已拦截六键` 4 处、无 `unreachable!`。

### 9.4 GUI 冒烟（仅辅助、不计数）

- `window_multi_smoke.rs`（`#[ignore]`）演示双窗 present / 切换 / 读回像素；环境不具备桌面会话时**跳过而非失败**，结果写入 QA 报告「环境缺口」栏；不作为 `ROUTE: NoOne` 判据。

### 9.5 红线与守门命令

```bash
RUSTFLAGS='--cfg getrandom_backend="windows_legacy"' cargo test --workspace --offline -j 2  # ≥2558/0/6
cargo test -p zhulong --test render_regression --test qa_l1_table_snapshot --offline      # PNG 1/1
cargo test -p zhulong --test qa_l1_redline --test qa_yan_g4_overlays --test qa_yan_g7_bar --offline
cargo test -p zhulong --test qa_yan_g8_singlerun --test qa_yan_g8_tasks --test qa_yan_g8_keys --test qa_yan_g8_routing --offline
diff qa_yan_g6_r2_png_after.sha256 <(新清单)   # 期望空
git diff -- Cargo.lock                         # 期望 0；source = 计数 157
grep -c "// SAFETY:" crates/zl-platform/src/win32.rs      # 25
grep -c "// SAFETY:" crates/zl-platform/src/schannel.rs   # 14
python3 -c "s=open('crates/zhulong/src/lib.rs',encoding='utf-8').read();b=s[s.find('fn run_window_loop'):];print(b.count('render_with_overlays'),b.count('render_incremental'),'Event::MouseUp' in b)"  # 2 0 True
```

---

## 10. 任务分解（按依赖顺序，T01～T05）

> 本仓库为既有 workspace，无新 crate/配置/入口骨架；按 `docs/30` T01 先例，「基础设施任务」由**平台契约层 + 新模块地基**承担。每个任务均带 PNG / 断言检查点；任一阶段 11 PNG 字节变化或红线计数变化立即停机上报（D-198）。

### T01 — 平台契约与关窗语义（P0，无依赖）

- **源文件**：`crates/zl-platform/src/lib.rs`（`Key` +4）、`crates/zl-platform/src/win32.rs`（5 类常量 + `translate_key` + 内联 match 改调用 + `WM_CLOSE`/`WM_DESTROY` 两臂）、`crates/zl-platform/src/window_set.rs`（`attach` + `poll_any_nonblocking` + 中文单测）、`crates/zl-platform/src/stub.rs`（只读复核零改）。
- **自检点**：`Key` 28 变体且旧 24 零 diff；`translate_key` 28 行自测全绿；`poll_any` 逐字零改、新方法内零 `poll_event()`；`// SAFETY:` 仍 25；win32 新注释无 `unsafe`/`SAFETY`；`cargo test -p zl-platform --offline` 全绿；11 PNG 无变化（平台层不触渲染）。

### T02 — 纯任务条状态机（P0，依赖 T01）

- **源文件**：`crates/zhulong/src/window_tasks.rs`（新建）、`crates/zhulong/src/lib.rs`（仅 `pub mod window_tasks;` 加法声明，位于原循环之前）、`crates/zl-platform/src/window_set.rs`（只读复核 `keys()` 顺序与 `WindowKey` 同序）。
- **自检点**：§3.5 全部状态转移与阴性对照在模块内单测全绿；`TaskStrip` 无平台依赖、无 `Window`、无 unsafe；11 PNG 零变化；原循环切片仍 `2/0/MouseUp`。

### T03 — 多窗口循环与统一派发（P0，依赖 T01、T02）

- **源文件**：`crates/zhulong/src/lib.rs`（4 处穷尽臂补丁 + `WindowSlot` + `MULTI_POLL_TIMEOUT` + `run_window_set_loop` + 四个新派发入口，全部在原循环之前；原 `fn run_window_loop` 零改）、`crates/zhulong/src/main.rs`（open 分支两处换调用名）、`crates/zl-platform/src/window_set.rs`（只读复核新方法调用）。
- **自检点**：默认 CLI/app 入口已切到新派发入口（H3，`main.rs` diff 仅换调用名）；旧三公开入口签名零改且仍委派原循环；单窗新循环为 H1 行为向量预留可观测面（`PaintStats`/标题/光标/PNG/旧键/鼠标滚轮 Resize）；≥2 窗 Ctrl+T/Alt+N/Ctrl+Tab/Ctrl+W/点 X 全转换符合 §5.2；关最后窗正常退出、关中间窗其余帧不变；原循环函数体逐字零 diff、名不以它开头、新增代码与注释无其字面串（H2）；源码断言 `2/0`、六键串、`已拦截六键` 4 处、0 `unreachable!`。

### T04 — QA 自造向量与对抗（P0，依赖 T02、T03）

- **源文件**：`crates/zhulong/tests/qa_yan_g8_singlerun.rs`、`qa_yan_g8_tasks.rs`、`qa_yan_g8_keys.rs`、`qa_yan_g8_routing.rs`、`window_multi_smoke.rs`（均新建）、`qa_yan_g4_overlays.rs`/`qa_yan_g7_bar.rs`/`qa_l1_redline.rs`（只读）。
- **自检点**：§9.0～§9.4 逐条落地且参数异于工程师夹具；**H1 单窗零回归由 §9.0 行为向量逐字段实测证明，不以源码推理放行**；H2 原函数体零行 diff + 源码断言全绿；H3 默认入口切新派发且旧入口签名零改；含阴性对照；错位路由被证伪；GUI ignored 用例如实登记环境缺口；`ROUTE: NoOne` 由 QA/主理人判定。

### T05 — 全量守门与回写（P0，依赖 T04）

- **源文件**：`docs/03-progress.md`（回写批次 3 实测与终态）、`crates/zhulong/tests/qa_l1_redline.rs`/`render_regression.rs`/`qa_l1_table_snapshot.rs`（只读复核）、`Cargo.lock` 与 11 PNG（只读比对）。
- **自检点**：全量 ≥2558/0/6（只增不减）；PNG SHA256 清单 diff 空；`Cargo.lock` diff 0 / `source =` 157；unsafe 25/14；核心 crate `forbid`；`git diff --stat` 仅含 §2.1/§2.2 清单；全中文；其它批次 0 行 diff。

### 10.1 任务依赖图（Mermaid）

```mermaid
graph TD
    T01["T01 平台契约与关窗语义<br/>zl-platform lib.rs/win32.rs/window_set.rs"]
    T02["T02 纯任务条状态机<br/>window_tasks.rs(新) / zhulong lib.rs mod声明"]
    T03["T03 多窗口循环与统一派发<br/>zhulong lib.rs 新循环+入口 / main.rs"]
    T04["T04 QA 自造向量与对抗<br/>qa_yan_g8_tasks/keys/routing.rs(新)"]
    T05["T05 全量守门与回写<br/>03-progress.md / 红线 / PNG"]
    T01 --> T02
    T01 --> T03
    T02 --> T03
    T02 --> T04
    T03 --> T04
    T04 --> T05
```

---

## 11. 决策编号清单（D-185 ～ D-198）

| 编号 | 决策 | 取舍理由 |
| --- | --- | --- |
| **D-185** | 原 `fn run_window_loop` 函数体逐字不改；新增 `run_window_set_loop` 承载多窗口，定义于其之前、名不以其开头；**默认 CLI/app 入口切到新派发，旧三个公开入口仍委派原函数** | C1 + 主理人裁定 Y-2 / 硬约束 H2、H3：单窗要支持 Ctrl+T 必须让循环认识该键，改原函数会破坏逐字与 QA 断言；零回归由 §9.0 行为向量证明而非源码推理 |
| **D-186** | 平台层只做聚合 + 加法式接口：新增 `attach`、`poll_any_nonblocking`（非首窗 `wait_event(Duration::ZERO)`），既有 `poll_any` 一行不改；新方法零 `poll_event()` | C6；`wait_event` 已能非阻塞抽干全线程队列（`PeekMessageW`），不丢背景窗事件、不需新 unsafe；原地修会改变 M5 ignored 用例语义 |
| **D-187** | `TaskStrip` 纯函数状态机建在 `zhulong` 层：`WindowKey` 作任务标识、上限 9、关当前「后一个优先/末尾回绕」、越界无副作用 | C5；平台层明说「窗口语义属内核层」，任务顺序/当前项不该塞进平台层；纯函数可脱离桌面会话 QA |
| **D-188** | Win32 关窗语义：`WM_CLOSE→Key::CloseWindow` 且不交 `DefWindowProc`；`WM_DESTROY` 去 `PostQuitMessage(0)`；每窗 `Drop` 仍走原 `DestroyWindow`；退出改为「最后窗口关闭」 | C2；这是「关一个留其余」的唯一零新增 unsafe 方案；线程级 `WM_QUIT` 是多窗口崩塌根因；unsafe 25/14 不动 |
| **D-189** | `Key` 末尾追加 4 变体；旧 23 条映射抽纯函数 `translate_key` 并逐字保留；4 处穷尽臂各加**一个新臂**，不碰六键字面串、不加第 5 处「已拦截六键」、零 `unreachable!` | 旧键零回归 + QA 真值表可复算；字面串与注释计数是冻结断言，另起臂是唯一合法加法；`CloseWindow→Quit` 保旧单窗点 X 退出 |
| **D-190** | 事件按**来源 `WindowKey`** 路由到对应 `BrowserShell`；`Resize` 为就地处理例外；每窗独立 `Cursor`；背景窗不被动重绘 | U-G8-8；`WindowSet` 已按来源返回 `(key,event)`，天然支持；每窗 `BrowserShell` 自含，零字段改动即可隔离 |
| **D-191** | 新窗口取来源 `location()` + 全新 `Session`（本地文件走 `open`、URL 走 `open_location(Some(Session::new()))`），尺寸取来源窗 `client_size()` | C4；`Session` 无 Clone，全新会话避免跨窗共享真相源；失败不占 key、不留窗口 |
| **D-192** | 退出条件唯一化为「最后窗口关闭」；`Escape` 视为关来源窗（单窗下仍表现为退出），`Ctrl+W`/X 在单窗下等价退出 | C2/D-192；同一退出语义覆盖新旧路径，避免 `WM_QUIT` 广播；单窗可观察行为不变 |
| **D-193** | QA 主判据 = 纯函数状态机 + 28 行键位真值表 + 源码断言；GUI 多窗冒烟 `#[ignore]` 仅辅助、登记环境缺口 | C7；与 M5 E15 软验收口径一致、不依赖桌面会话；阴性对照防串窗污染 |
| **D-194** | `TaskStrip::open` 只登记（非空不夺 active），新窗口「成为当前」由循环在 `open` 后显式 `focus` 完成 | **主理人已裁定批准 Y-1**：纯函数状态机职责单一，焦点切换属循环编排，分开更清晰、更可测；QA 向量按 `open A,B,C→active=A` 写 |
| **D-195** | 逻辑切换不调用 `SetForegroundWindow`；OS 前台焦点不同步列为已知行为，中文状态栏文案解释（C8 标题不加序号） | C3/C8；解禁 1 处 `SetForegroundWindow` 需改 unsafe 白名单 25→26，硬约束禁止；标题原样保护截图与断言 |
| **D-196** | 真值表精确口径 = 旧 23 条 `WM_KEYDOWN` + `Char`（WM_CHAR 产生）+ 新 4 条；非 Windows 降级源码断言并标注强度 | C7；`Char` 由解码器 `push` 过滤控制字符（`text_input.rs:47`），不在 `translate_key` 产出；口径明确便于 QA 自造向量复算 |
| **D-197** | `zhulong/src/lib.rs` 一切新增代码位于原循环 `fn` 之前；新增注释禁写该 `fn` 字面串；函数名不以 `run_window_loop` 开头 | 源码切片 `find` 命中首个子串，任何前置同名串或切片内新增渲染计数都会使 2/0 断言变红；位置纪律是构造性保证 |
| **D-198** | 任务分解 T01～T05 + 阶段门（PNG/断言任一变红立即停机上报）；脚本分支只换派发调用名，DOM/CSS 构造零改 | 分模块推进可把风险定位到单次提交；「宁可停、不改基线」是项目纪律；避免夹带脚本链路 |

---

## 12. 共享知识（工程师与 QA 共同遵守）

1. **窗口语义归 `zhulong`，平台层只聚合**：任务顺序、当前项、命令键路由全在 `zhulong`；`zl-platform` 只提供 key、窗口与非阻塞轮询。
2. **路由按来源、不按 active**：事件永远投递到来源 `WindowKey` 对应的外壳；`TaskStrip.active()` 只决定 `Ctrl+Tab` 基点与 `Alt+N` 序号，不决定输入目标（C3）。
3. **默认路径 = 新派发（H3），零回归靠实测（H1）**：默认 CLI/app 入口明确走 `run_windows_or_headless_at`/`run_windows_page_or_headless` → `run_window_set_loop`；**旧三个公开入口**才逐字委派原 `run_window_loop`。单窗、默认 zoom=100、无新键按下时分支走 HEAD 原表达式；但「等价」必须由 §9.0 的 QA 行为向量逐字段实测证明，**不得仅凭源码推理放行**。
4. **关窗不靠 `WM_QUIT`**：全批无代码投递 `WM_QUIT`；退出由「最后窗口关闭」循环条件保证；旧单窗靠 `ShellCommand::Quit`。
5. **公开契约只加不删**：`Key` 只能末尾追加；`WindowSet` 只加方法；既有测试断言一律不改弱；切片断言 2/0 是硬锚点。
6. **源码位置纪律**：新代码全在原循环 `fn` 之前，注释不写该 `fn` 字面串；新臂注释不写 `已拦截六键`、不写 `unreachable!`、不写渲染入口名。
7. **零新依赖与安全**：不改 `Cargo.toml`；win32 新逻辑放既有 unsafe 块内且不新增安全注释；核心 crate `#![forbid(unsafe_code)]` 保持。
8. **中文纪律**：新增注释、测试名、失败信息、状态栏文案全中文；标识符沿用既有英文风格；不写 `TODO` 占位。
9. **停线规则**：任一阶段 11 PNG 字节差异、红线计数变化、既有断言失败 → 立即停、定位、上报；禁止 `UPDATE_SNAPSHOTS=1` 或改断言消化。
10. **同名不同物**：本批 `TaskStrip` 是 GUI 任务条状态机，与 M5 任务内核、`zhulong task` 六子命令、`TaskId`/时间线**互不引用、零改**。

---

## 13. 主理人裁定与已登记事项

### 13.1 本轮裁定（主理人已拍板，不再讨论）

| 编号 | 事项 | 主理人裁定 | 本文落地 |
| --- | --- | --- | --- |
| **Y-1** | PRD 内部张力：`§7.1` 向量要求 `open A,B,C→active=A`，`U-G8-5` 要求新窗「成为当前」 | **批准 D-194 两段式**：`TaskStrip::open` 只登记不夺 active，新窗成为当前由循环显式 `focus(new_key)`。QA 向量按 `open A,B,C→active=A` 写。理由：纯函数状态机职责单一，焦点切换属循环编排，分开更清晰、更可测 | D-194、§3.5、§9.1 |
| **Y-2** | C1 落点：默认 `open` 启用派发后，单窗口走新循环还是字面委派原函数 | **主理人已裁定批准新派发入口口径（不再重开）**：默认 `open` 切到新派发入口，单窗经新循环 `run_window_set_loop` 承载、行为由 QA 向量证明；旧三个公开入口保持委派原 `run_window_loop`。原函数体逐字不动（原 C1 字面的「单窗仍委派原函数」技术上不可行：单窗要支持 Ctrl+T 就必须让循环认识该键，而改原函数体会破坏「逐字不改」与 QA 源码断言），**行为等价由 QA 向量证明而非源码推理** | D-185、D-194、§3.6 入口路径表、§7.1、§9.0 |

### 13.2 已登记的非阻塞说明（不影响 T01～T05 开工）

| 编号 | 事项 | 既定处置 |
| --- | --- | --- |
| **Y-3** | C3 焦点不同步的可见解释文案 | 保持 `SetForegroundWindow` 不解禁（unsafe 25 不变）；中文状态栏提示列 P1（如「已切换到第 N 个窗口，键盘仍落在当前窗口，点击目标窗口后输入」），不改标题（C8） |
| **Y-4** | 多窗口下 `Escape` 语义 | 视为关来源窗口；单窗下等价退出（D-192），与「关最后窗口才退出」一致 |
| **Y-5** | `translate_key` 在非 Windows 不可直接跑 | 按 C7 降级源码断言 + 变体存在性断言，QA 报告标注强度下降 |
| **Y-6** | 多窗口轮询节流常量 `MULTI_POLL_TIMEOUT=8ms` | 作为可复算常量冻结；体感调优列 P1，但须同步 QA 调度顺序期望 |

### 13.3 追加硬约束落实核对

- **H1**：单窗零回归由 §9.0 行为向量逐字段实测证明（`PaintStats`/标题/光标/11 PNG/旧 24 键/鼠标/滚轮/`Resize`）；源码等价推理不放行 → 落在 §7.1 结论、§9.0、§10 T04、§12 第 12 项。
- **H2**：原 `fn run_window_loop` 函数体逐字零 diff（QA 以 `git diff` 核函数体范围）；切片 `2/0/含 MouseUp`、六键串、4 处「已拦截六键」、零 `unreachable!` 全保持；新循环定义在前、名不以其开头、新增代码与注释不出现该字面串 → 落在 §7.3、§9.0.4、D-185、D-197、§12 第 6 项。
- **H3**：默认 CLI/app 入口明确切到新派发入口（`main.rs` diff 仅换调用名）；旧三个公开入口签名零改、内部可委派；默认路径已在 §3.6 入口路径表、§8 第 11 项、§12 第 11 项写清。

> 结论：C1～C8 全部裁定、Y-1/Y-2 已拍板、三个阻塞点均有零新增 unsafe 的加法式解法、三条硬约束 H1/H2/H3 已落进设计与 QA 判据；工程师可按 T01～T05 直接实施，无待拍板遗留。

**文档结束。** 本设计新增裁定编号为 **D-185 ～ D-198**；主理人追加裁定 Y-1/Y-2 与硬约束 H1/H2/H3 已并入。工程师按 §10 顺序实施，QA 按 §9 独立判定。本文不含实现代码、未提交 git。
