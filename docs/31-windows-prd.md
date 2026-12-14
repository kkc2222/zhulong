# 批次 3 PRD：多窗口与任务切换

> 文档级别：产品需求文档（PM 产出，不含实现代码、不含 git 提交）
> 语言纪律：本文、新增代码注释、新增测试名、新增用户可见文案一律**简体中文**
> 承接：设计编号从 **D-185** 起（上一组最高 D-184）；需求编号 **U-G8-1…**（承接 U-G7）
> 基线：HEAD `52969cf`，全量 **2558 通过 / 0 失败 / 6 忽略**；11 张 PNG（10 页 + m2-table）逐字节基线
> 范围：**仅多窗口与 GUI 任务切换**；不夹带 X11 / 脚本链路 / M7 / M8 / R31 / 批次 4–7 的任何项

---

## 0. 一句话结论与范围裁决（最重要）

**裁决**：做「GUI 多窗口 + 键盘任务切换」的最小可用闭环——事件循环消费多窗口事件源、Ctrl+T 新开窗口、Ctrl+Tab / Alt+1..9 切换、Ctrl+W / 点 X 关窗、每窗口独立外壳状态、事件按来源窗口路由。**不做**真标签页、窗口拖拽调整、跨窗口共享会话、M5 任务中心联动、进程隔离、DOM 跨窗通信。

**最小可用但对得起名字的判据**：同时打开 ≥2 个真 Win32 窗口；每个窗口有独立页面/历史/滚动/缩放/查找；切换后键盘鼠标落在目标窗口；关掉一个窗口其余窗口继续存活；关掉最后一个才退出进程。

### 0.1 做／不做的范围裁决表

| 候选 | 裁决 | 依赖接口 | 改动层 | 对 11 PNG 的影响 | 风险 / 收益 |
| --- | --- | --- | --- | --- | --- |
| A. 事件循环消费多窗口事件源 | **做（P0）**：新增独立多窗口循环；单窗口仍委派原 `run_window_loop` | `WindowSet::poll_any` 的能力（但**不可直接用**，见 §2.2） | `zhulong`（新循环 + 新入口）＋`zl-platform`（加法式新轮询方法） | **零**：CLI/headless/PNG 不经过窗口循环 | 高收益（本批地基）；中风险（Win32 线程队列语义，见 §2.3） |
| B. Ctrl+T 新开窗口 | **做（P0）**：从当前 `Location` 起独立外壳；上限 9 | `BrowserShell::location()` / `open_location()` / `Session::new()`；`WindowSet::open` | `zhulong` + `zl-platform` + `win32` 纯逻辑键翻译 | **零**：新窗口是交互帧，不产 PNG | 高收益；低风险（Session 无 Clone，用全新会话，符合非目标） |
| C. 任务切换 Ctrl+Tab / Alt+1..9 | **做（P0）**：纯函数任务条状态机 + 逻辑切换；不做 tab 条绘制 | `WindowKey` 作任务标识；新 `Key` 变体 | `zhulong`（新纯模块）＋`zl-platform/win32` 纯逻辑 arm | **零**：不进入任何渲染入口 | 高收益；**中风险**：OS 前台焦点不同步，见 C3 / §6.3 |
| D. 关闭窗口 Ctrl+W / 点 X | **做（P0，依赖 C2）**：`WM_CLOSE` 翻译成关窗键，由循环显式关窗；最后窗口才退出 | `WindowSet::close`；`WM_CLOSE` / `WM_DESTROY` 语义 | `win32`（2 个 arm）＋`zhulong`（循环退出条件） | **零** | 高收益；**高风险**：`WM_QUIT` 是线程级，必须改关闭语义，见 §2.3 |
| E. 每窗口独立状态 | **做（P0）**：一窗口一 `BrowserShell`，滚动/缩放/历史/查找/拖动/指针全独立 | 既有 `BrowserShell` 已是完全自含对象，零新增字段 | 仅 `zhulong` 编排 | **零**：既有渲染路径一字未动 | 高收益；低风险 |
| F. 焦点窗口键鼠只路由到它 | **做（P0）**：按**事件来源**路由；背景窗口的 `Resize` 例外仍就地处理 | `WindowSet::poll_any_*` 返回 `(WindowKey, Event)` | `zhulong` | **零** | 高收益；低风险（Win32 已按 HWND 分发到各自 pending 队列） |
| G. 真·标签页（同窗多 tab 条） | **不做**：会改工具栏像素、触碰 5 处冻结断言与 11 PNG | — | — | **必然改** `m2-*` 类 PNG | 成本远超收益，单独立项 |
| H. 窗口拖拽 / 调整大小交互 | **不做**：直接复用系统窗口管理器（现有 `WS_OVERLAPPEDWINDOW` 已支持） | 已有 | 零改动 | 零 | 无收益增量，避免新 unsafe |
| I. 跨窗口共享会话 / 剪贴板 / DOM 通信 | **不做**：每窗口独立 `Session`，无共享真相源 | — | — | 零 | 避免状态纠缠 |
| J. 进程隔离 | **不做** | — | — | 零 | 与批次 5 脚本链路不同口径 |
| K. GUI 任务中心（M5 TaskId） | **不做**：M5 已有 CLI 六子命令，本批「任务切换」是窗口/任务条切换，**不接 `zl-task::TaskId`** | — | — | 零 | 防止与 M5 冻结语义混淆 |

### 0.2 给主理人的明确上报（不擅自改基线）

1. 推荐路线下**没有任何一项必然修改 PNG 基线**；所有新逻辑只在显式新键、`≥2` 窗口、多窗口循环里生效。
2. **唯一必须改动的既有用户路径是点 X 关窗**：`WM_DESTROY` 当前 `PostQuitMessage(0)` 是线程级广播，多窗口下会一次关掉全部窗口。要满足「关一个留其余」，必须把关窗请求前置到 `WM_CLOSE` 显式处理并移除该广播（C2）。这是行为语义修正，不是基线变更，但**必须主理人裁定后才能开工**。
3. `WindowSet::poll_any` 在 Win32 上对第 2 个及以后窗口调用的是**阻塞式** `poll_event`，与它自己的文档「非阻塞轮询」相矛盾；本 PRD 建议**新增**方法而不改既有方法（C6）。

---

## 1. 目标与非目标

### 1.1 目标

- **G-A 多窗口**：GUI 可同时存在 2–9 个真窗口，每个窗口有独立的 `BrowserShell`（页面、历史、滚动、缩放、查找、拖动、指针、地址栏编辑态均独立）。
- **G-B 任务切换**：`Ctrl+Tab` 按打开顺序循环、`Alt+1..9` 直达第 N 个窗口；切换不绘制标签条，以逻辑任务条 + 窗口自身呈现体现。
- **G-C 关窗与退出**：`Ctrl+W` / 系统 X 只关当前窗口；仅最后一个窗口关闭时退出；关窗后其余窗口的页面与状态不受影响。
- **G-D 零回归**：无新窗口时，`run_window_loop` 的可观测行为（PNG、`PaintStats`、旧 24 个 `Key` 与全部鼠标/尺寸事件响应）与 HEAD 逐字节等价；两处 `render_with_overlays`、零处 `render_incremental` 冻结断言保持。
- **G-E 可测**：核心逻辑落成纯函数状态机，QA 无需桌面会话即可独立对抗验证；GUI 冒烟仅作辅助证据。
- **G-F 守门**：基线 2558/0/6 只增不减；11 PNG 零变化；公开签名零删改；零新依赖；unsafe 白名单 25/14 不增；全中文；其它批次零夹带。

### 1.2 非目标（明确不做）

- 真标签页、标签条绘制、拖拽排序标签、窗口内分屏。
- 窗口移动/缩放的自定义交互（复用系统窗口管理器）。
- 跨窗口共享 `Session` / Cookie / 剪贴板 / localStorage / DOM 通信。
- 进程隔离、窗口崩溃隔离、窗口布局持久化与重启恢复。
- GUI 版 M5 任务中心、`TaskId` 绑定、任务时间线联动。
- OS 前台焦点强制同步（需新增 Win32 `SetForegroundWindow` 调用 → 新 unsafe，硬约束禁止；见 C3）。
- 其它批次项：X11、脚本 DOM 回灌、M7 快照编号、M8 迁移、R31/N21 真机验证、M9 云端。

---

## 2. 现状事实与代码位置（实读，不凭空设计）

### 2.1 GUI 从未消费 `WindowSet`：单窗口循环是唯一事件入口

| 事实 | 位置 |
| --- | --- |
| `run_window_loop(mut shell: BrowserShell, mut window: Window, text)`：一次 `present`，`while let Some(event) = window.poll_event()`，按 Resize/MouseMove/MouseWheel/MouseDown/Key/MouseUp 分派，仅在 `repaint` 时 `set_title` + `present` | `crates/zhulong/src/lib.rs:2561-2603` |
| `ShellCommand` 只有 `None / Repaint / Quit`；`Key::Escape → Quit` | `lib.rs:274-283,1111` |
| 所有公开入口最终都落到这**一个**函数：`run_window_or_headless_with:2441`、`run_page_or_headless:2515`、`run_window_at_with_opener:2544` | `lib.rs:2414-2558` |
| `WindowSet` 只在平台层被聚合与忽略型测试消费，GUI 零引用 | `git grep WindowSet`：`zl-platform/src/window_set.rs`、`zl-kernel/tests/window_sampling.rs`、`qa5_c_independent.rs` |
| `cursor_state`、`shell` 都是循环局部变量，天然每窗口一份（多窗口循环必须改为**按窗口存储**） | `lib.rs:2562-2563` |

### 2.2 `WindowSet` 现有能力与三个缺口

已有（**可复用，零改**）：`new/default`、`next_key`、`open`、`close`、`len/is_empty`、`window/window_mut`、`keys`；`BTreeMap<WindowKey, Window>` 按 key（创建顺序）稳定遍历，可直接当任务顺序；`open` 失败不占 key。

| 缺口 | 事实与证据 | 影响 |
| --- | --- | --- |
| **① `poll_any` 非首窗口实际阻塞** | `window_set.rs:75-92`：首窗口 `wait_event(timeout)`，其余 `window.poll_event()`；而 Win32 `poll_event` 是**阻塞式 `GetMessageW`**（`win32.rs:531-558`） | 3 个及以上窗口时，空队列的第三个窗口会让整个循环永久卡死；不可直接复用 |
| **② 没有焦点/顺序语义** | `WindowSet` 只有聚合，无 active、无 z-order、无 close 事件（`window_set.rs` 模块注释明说「窗口语义属于内核层」） | 任务条状态机必须新建在 `zhulong` 层，不能塞进平台层 |
| **③ 没有 attach/take** | 只有 `open`（内部 `Window::open`）与 `close`（Drop），无法把已创建的单个窗口纳管，也无法临时取出 | 单窗口委派旧循环再升级到多窗口时，需要**加法式**新增 `attach(window) -> WindowKey`（可取名为 `insert_existing`） |

M5 的「多窗口」**仅指 E15 的 `WindowSet` 聚合骨架 + 两条 `#[ignore]` 桌面软验收**（`window_sampling.rs:45-80`、`qa5_c_independent.rs:477-521`），与本批 GUI 多窗口不是一回事；`zhulong task` 六子命令（`task_cmd.rs:16-21`）与任务中心是 M5 任务内核，本批不接、不改、不重做。

### 2.3 Win32 消息语义：两个会直接击穿多窗口的坑

| 事实 | 位置 | 后果 |
| --- | --- | --- |
| `poll_event` 用 `GetMessageW(&mut message, null_mut(), 0, 0)`：**取的是线程队列里任意窗口的消息**，再由 `DispatchMessageW` 分发到对应 HWND 的 `State.pending` | `win32.rs:531-558` | 双窗口下只轮询 A 会漏掉 B 的事件并空等；必须按来源窗口轮询各自 `pending` |
| `wait_event` 用 `PeekMessageW(..., null_mut(), ...)`：`Duration::ZERO` 即可作为**真·非阻塞抽干全线程队列**使用 | `win32.rs:564-584` | 可作为新轮询方法的基座（`wait_event(Duration::ZERO)`），不需要新 unsafe |
| `WM_DESTROY` 里 `PostQuitMessage(0)`：**线程级 WM_QUIT**；`poll_event` / `wait_event` / `pump_messages` 见到 WM_QUIT 就把调用它们的那个 Window 标成 `closed` | `win32.rs:762-765,514-517,542-546,573-575` | 关任一窗口 → 其余窗口被误判为已关闭 → 整个循环崩塌；这是 C2 的技术根因 |
| `WM_CLOSE` 目前未处理，落 `DefWindowProcW` → 系统销毁窗口 | `win32.rs:662-767` | 需在 `window_proc` 增一条纯逻辑 arm：压 `Event::Key(Key::CloseWindow)` 并**不**交给 DefWindowProc；`WM_DESTROY` 去掉广播。每窗口构造后 `Drop` 仍走既有 `DestroyWindow`，unsafe 白名单不增 |
| `Key` 现 24 变体；`WM_KEYDOWN` 已把 Ctrl+F/D/H/L、Ctrl+=/-/0、Alt+←/→/Home 翻译为纯逻辑 arm | `zl-platform/src/lib.rs:51-100`、`win32.rs:699-739` | 新键全部追加在 `Key` **末尾**并在同一 match 内加纯逻辑 arm；`// SAFETY:` 注释数不动 |
| 非 Windows 平台 `Window::open` 恒失败，`EventSource` 恒 `None` | `zl-platform/src/stub.rs:31-73` | 多窗口真实运行只能在 Windows；QA 主判据必须是平台无关纯函数测试 |

### 2.4 不可触碰的冻结断言（QA 已上线，改错即红）

| 断言 | 位置 | 约束 |
| --- | --- | --- |
| `source.find("fn run_window_loop")` 之后至文件末尾：`render_with_overlays` 恰 **2** 次、`render_incremental` **0** 次、`Event::MouseUp` 存在 | `qa_yan_g4_overlays.rs:31-40`、`qa_yan_g7_bar.rs:262-268` | 新循环函数必须定义在 `fn run_window_loop` **之前**，且函数名**不得**以 `run_window_loop` 开头（否则 `find` 命中新函数）；新增测试放独立 `tests/` 文件 |
| `shell_source.contains("Key::Find \| Key::Bookmark \| Key::History \| Key::ZoomIn \| Key::ZoomOut \| Key::ZoomReset")` | `qa_yan_g7_bar.rs:280-283` | 六键字面序列必须原样保留；新 `Key` 变体**另起 arm**，不得拼进这串 |
| `"已拦截六键"` 计数恰 **4**；不得出现 `unreachable!` | `qa_yan_g7_bar.rs:284-286` | 新键沿用「穷尽臂返回 `ShellCommand::None`」范式，不新增第五处该注释 |
| 11 PNG SHA256、`Cargo.lock` diff 0 / `source =` 157、`// SAFETY:` 25/14、Key 旧 24 变体 / Event 6 / Cursor 2 / Display 8 / to_json 38 / TimelineKind 11 | `docs/03-progress.md:364` | 全部零漂移；Key 只允许**末尾追加** |

---

## 3. 需求池

### 3.1 P0（必须，可测可验收）

**U-G8-1 纯函数任务条状态机（可测性地基）**
- 新增 `zhulong::window_tasks` 模块（新文件、新 `pub mod` 声明为加法），提供 `TaskStrip`：以 `WindowKey` 为任务标识，维护「创建顺序 + 当前任务」。
- 操作：`open(key)`、`close(key) -> bool`、`focus(key) -> bool`、`next()`（Ctrl+Tab 循环）、`nth(n)`（Alt+N，1-based，越界返回 `None` 且状态不变）、`active()`、`keys()`、`len()`、`is_empty()`。
- **纯函数、无平台依赖、无窗口、无 unsafe**；默认最多 9 项（`MAX_TASKS = 9`，见 C5）。关闭当前项时按「后一个优先、末尾回绕到首个」选新当前；关闭非当前项保持当前；关闭最后一项后 `active() == None`。
- 验收：QA 独立集成测试覆盖循环、直达、越界、重复关、关当前/非当前、空集、上限，全部无需桌面会话。

**U-G8-2 非阻塞多窗口事件源（加法式）**
- 在 `WindowSet` 新增 `poll_any_nonblocking(timeout) -> Option<(WindowKey, Event)>`（名字可与架构确认）：首窗口 `wait_event(timeout)` 负责节流，其余窗口一律 `wait_event(Duration::ZERO)`；**不修改**既有 `poll_any` 的任何一行（C6）。
- 空集合返回 `None`；`wait_event` 在 Win32 上真实抽干线程队列，保证背景窗口事件不丢、不阻塞。
- 验收：QA 源码断言新方法内零 `poll_event()` 调用；3 窗口下模拟第三个窗口无事件时不卡死（纯逻辑层可用假事件源验证调度顺序，桌面用例登记为 ignored）。

**U-G8-3 新键与 Win32 纯逻辑翻译（旧映射逐项零改）**
- `Key` **末尾追加**：`NewWindow`、`CloseWindow`、`NextWindow`、`SwitchWindow(u8)`；旧 24 变体零 diff（C4/C5 的相关键位见下）。
- `win32.rs` 新增常量 `VK_TAB / VK_T / VK_W / VK_1..VK_9`；在既有 `WM_KEYDOWN | WM_SYSKEYDOWN` match 内追加纯逻辑 arm：`Ctrl+T → NewWindow`、`Ctrl+W → CloseWindow`、`Ctrl+Tab → NextWindow`、`Alt+1..9 → SwitchWindow(n)`；`WM_CLOSE` → `Event::Key(Key::CloseWindow)`；`WM_DESTROY` 不再 `PostQuitMessage(0)`（依赖 C2）。
- 建议把翻译抽成**无 unsafe 纯函数** `translate_key(alt, ctrl, vk) -> Option<Key>`（放在 `win32.rs`，可 `#[cfg(windows)] pub` 重导出供 QA 真值表测试）；旧 24 条映射逐条不变。
- `BrowserShell::key` 的 5 处穷尽 match 为新变体**另起 arm** 返回 `ShellCommand::None`（`CloseWindow` 例外见 U-G8-7）；六键字面串与「已拦截六键」4 处注释保持原样；零 `unreachable!`。
- 验收：QA 自造 24+4 行键位真值表，逐行与 HEAD 映射比对，旧行零差异；`// SAFETY:` 计数仍 25/14。

**U-G8-4 单窗口零回归派发（最高优先级护栏）**
- 保留 `fn run_window_loop` 的函数名、位置与既有分支结构；两处 `render_with_overlays`、零处 `render_incremental`、`Event::MouseUp` 分派一字不动。
- 新增逻辑只允许：在派发新 `Key` 前做一次「是否请求新窗口」判定；旧 24 键与全部鼠标/尺寸事件走**完全相同的原分支**。
- 无第二窗口时，公开入口仍委派该函数；`PaintStats`、标题、光标、PNG 全部与 HEAD 一致。
- 验收：QA 编译期源码断言（§2.4 四条）全绿；旧键与鼠标事件的外壳状态序列与 HEAD 逐字段相等；`window_smoke`（ignored）若手动执行仍通过。

**U-G8-5 Ctrl+T 新窗口**
- 在主循环（单/多）收到 `Key::NewWindow`：若当前任务数 < 上限，用当前窗口外壳的 `location()` 新建独立 `BrowserShell`（URL 位置用 `Session::new()` 全新网络上下文，本地文件走 `BrowserShell::open`，见 C4），并 `WindowSet::open` 一个新窗口（标题取新外壳 `title()`，尺寸取当前窗口 `client_size()`），登记进 `TaskStrip` 并成为当前任务。
- 任一失败（开窗失败/页面加载失败/达上限）不退出、不破坏现有窗口；提示文案如为中文的状态栏文本（P1 可见反馈见 U-G8-9）。
- 验收：两窗口各有独立 `BrowserShell`；新窗口历史仅 1 条、滚动为 0、缩放 100%、查找为空；原窗口状态不变；失败路径无窗口泄漏。

**U-G8-6 Ctrl+Tab / Alt+1..9 任务切换**
- `NextWindow` 调 `TaskStrip::next()`；`SwitchWindow(n)` 调 `nth(n)`；命中后更新当前任务并对目标窗口做一次 `present`（用目标外壳自身的 `render_with_overlays`），使切换立即可见。
- 切换**不**创建/销毁窗口，不重置任何外壳状态，不改标题格式；不绘制标签条（非目标）。
- 验收：`A→B→C→A` 循环、越界 `Alt+9`（仅 2 窗）无副作用、切换后 A/B 的 `zoom()/history/scroll/find` 仍各自独立。

**U-G8-7 关窗与进程退出**
- `CloseWindow`（Ctrl+W 或点 X）：只关闭事件来源窗口；`WindowSet::close(key)` + `TaskStrip::close(key)`；若还有窗口，选中的新当前任务重新 `present`，循环继续；若为空，循环返回 `Ok(())`。
- 单窗口下保留既有「Esc / X 都退出」的用户可观察结果：`BrowserShell::key(Key::CloseWindow)` 返回 `ShellCommand::Quit`，使未经多窗口循环的旧入口也能正常退出。
- `WM_QUIT` 不得再被任何窗口当作「全部关闭」信号（依赖 C2 与 U-G8-3）。
- 验收：3 窗关闭中间一个，另外 2 窗的帧与状态逐字节不变；关闭最后窗口进程正常退出、无 panic、无残留窗口。

**U-G8-8 每窗口状态隔离与按来源路由**
- 新增多窗口循环数据结构：每个条目持有 `WindowKey`、`BrowserShell`、独立 `Cursor` 状态；旧 `cursor_state` 单变量不再复用于多窗口。
- 路由规则：`Resize` 就地更新来源窗口（背景窗口尺寸变化也要正确）；`MouseDown/MouseWheel/MouseMove/MouseUp/Key` 一律只投递到来源窗口的 `BrowserShell`；窗口命令键（U-G8-5/6/7）在投递前由循环拦截。
- 重绘只针对被改动的窗口：切窗/关窗时 present 目标窗口，其余窗口保留上一帧（Win32 `State.pixels` 已保留）。
- 验收：QA 构造两外壳，A 缩放/导航/开查找/滚动，B 的 `zoom()/location()/find_state()/PaintStats` 全部保持初值；错位投递向量（键来自 B 但路由到 A）必须被源码断言 + 状态机测试证伪。

### 3.2 P1（应该，可顺带）

- **U-G8-9 中文反馈**：达上限 / 开窗失败 / 加载失败时在目标窗口状态栏写一句简体中文原因（复用 `status`，不新增用户可见英文）。
- **U-G8-10 显式多窗口入口**：新增公开入口 `run_windows_at_with_opener(...)`（加法式），供调用方直接以多窗口模式启动；默认 `open` 是否走它见 C1。
- **U-G8-11 忽略型 GUI 多窗口冒烟**：新增 `#[ignore]` 集成测试，手动执行时开两窗、present、切换、读回像素；**不纳入** 2558 基线的断言口径。
- **U-G8-12 QA 键位真值表公开钩子**：把 `translate_key` 在 `#[cfg(windows)]` 下公开（若 QA 认为源码断言足够可降 P2）。

### 3.3 P2（本批明确不做）

- **U-G8-13** OS 前台焦点同步（需新增 `SetForegroundWindow` 调用与 unsafe 白名单变更，须用户单独裁定）。
- **U-G8-14** 跨窗口会话共享、剪贴板同步、窗口布局持久化。
- **U-G8-15** 真标签页与标签条绘制。
- **U-G8-16** GUI 任务中心 / M5 `TaskId` 联动、窗口级进程隔离。

---

## 4. 设计编号映射（承接 D-184）

| 编号 | 裁定要点 |
| --- | --- |
| D-185 | 单窗口委派：保留 `run_window_loop` 原函数体；新循环函数命名 `run_window_set_loop`（**不得**以 `run_window_loop` 开头），且定义在其之前，满足 QA 源码切片断言 |
| D-186 | 平台层只做聚合：新增 `WindowSet::poll_any_nonblocking` 与 `attach`，既有 `poll_any/open/close` 零改；窗口语义（任务顺序、当前项）归 `zhulong` |
| D-187 | `TaskStrip` 纯函数状态机：`WindowKey` 作任务标识，上限 9，关当前取后一个/末尾回绕，越界无副作用；可独立 QA 测试 |
| D-188 | Win32 关窗语义：`WM_CLOSE → Key::CloseWindow`，`WM_DESTROY` 去 `PostQuitMessage`；每窗口 `Drop` 仍走原 `DestroyWindow`；unsafe 白名单不动（依赖 C2） |
| D-189 | `Key` 只末尾追加 4 变体；win32 翻译抽纯函数；六键字面串与「已拦截六键」4 处注释原样保留，新键另起 arm，零 `unreachable!` |
| D-190 | 事件按来源窗口路由，`Resize` 例外；每窗口独立 `Cursor`；背景窗口不被动重绘 |
| D-191 | 新窗口起点为当前 `Location` + 全新 `Session`（本地文件无会话）；与「跨窗口共享会话」非目标一致（依赖 C4） |
| D-192 | 退出条件：仅最后窗口关闭才结束循环；`Escape` 旧语义不变，`Ctrl+W` / X 在单窗口下仍表现为退出 |
| D-193 | 验收采用「纯函数状态机 + 键位真值表 + 源码断言」三件套；GUI 冒烟 `#[ignore]` 只作辅助证据（依赖 C7） |

---

## 5. 待确认问题（请主理人裁定）

| 编号 | 问题 | PM 建议 | 若不批准的后果 |
| --- | --- | --- | --- |
| C1 | 默认 `zhulong open` 是否启用多窗口（Ctrl+T 在默认路径可达）？ | **批准**：默认入口走统一派发，单窗口时仍委派原 `run_window_loop`，多窗口时切新循环 | 只能加 `--multi` 显式入口；Ctrl+T 对双击版不可达，功能名不副实 |
| C2 | 是否批准改 Win32 关窗语义（`WM_CLOSE` 拦截 + `WM_DESTROY` 去 `PostQuitMessage`）？ | **批准**：这是「关一个留其余」的唯一零新增 unsafe 方案 | 点 X 仍会广播线程级退出，多窗口不可交付；P0 阻塞 |
| C3 | 是否接受「逻辑切换、OS 前台焦点不同步」（Ctrl+Tab 后键盘仍落在被点中的 HWND）？ | **接受**：硬约束 unsafe 不增；P2 登记焦点同步缺口 | 若坚持真焦点，必须解禁 1 处 `SetForegroundWindow` unsafe，白名单 25→26，需用户另批 |
| C4 | 新窗口起点：当前页位置还是中文首页？ | **当前 `Location`** + 全新 `Session`（本地文件无会话），避免用户丢失上下文 | 若选首页，实现更简单但 Ctrl+T 体验偏离浏览器惯例 |
| C5 | 窗口上限与快捷键：9（Alt+1..9）还是 10（含 Alt+0）？ | **9**：纯状态机易测，少一个 VK 常量 | 选 10 需加 Alt+0 与 `SwitchWindow(10)`，状态机测试用例同步扩展 |
| C6 | `WindowSet::poll_any` 的阻塞缺陷：新增方法还是原地修？ | **新增 `poll_any_nonblocking`**：既有公开方法零改，风险最低 | 原地修会让既有 M5 ignored 用例语义变化，违反「加法式优先」 |
| C7 | QA 是否接受纯函数状态机 + 键位真值表 + 源码断言作为主判据，GUI 用例保持 ignored？ | **接受**：与 M5 E15 软验收口径一致，且不依赖桌面会话 | 若必须真机 GUI 判据，需用户提供桌面会话环境，否则本批无法 QA 结项 |
| C8 | 窗口标题是否加序号前缀（如「① 标题」）帮助识别任务？ | **不加**：保持 `shell.title()` 原样，避免改可见文案与任何标题断言 | 加前缀虽易识别，但属于新增用户可见文案，需单独确认 |

---

## 6. 特别论证一：既有单窗口行为零回归

1. **路径隔离**：`run_window_loop(shell, window, text)` 的函数体不改；两处 `render_with_overlays`（`lib.rs:2563` 首帧、`lib.rs:2599` 重绘）与零处 `render_incremental` 保持。新增的 `run_window_set_loop` 定义在其之前且函数名不以 `run_window_loop` 开头，因此 `source.find("fn run_window_loop")` 仍命中原函数，QA 的 `2 / 0 / MouseUp` 断言不受影响。
2. **输入等价**：旧 24 个 `Key` 与 Resize/MouseMove/MouseDown/MouseUp/MouseWheel 走原 match 分支；新 4 键只有在被显式按下时才被循环前置拦截，不产生 `Key::Char`、不改变 `BrowserShell` 的渲染/统计路径。
3. **输出等价**：`PaintStats` 只在 `render_incremental` 真实绘制点更新；单窗口仍只调用 `render_with_overlays`，且 `BrowserShell` 字段一个不动 → `PaintStats` 与 HEAD 逐字段相同；11 PNG 走 CLI/headless 的 `Page::paint`/`render()`，根本不经过新模块。
4. **新键对旧代码的“静默”处理**：新 `Key` 变体在 `BrowserShell::key` 的 5 处穷尽 match 中另起 arm 返回 `ShellCommand::None`（`CloseWindow` 为保持 X 退出而返 `Quit`），不插入六键数组、不新增第五处「已拦截六键」注释、不出现 `unreachable!`，因此 QA 的字符串断言与 panic 护栏全绿。
5. **唯一机制差异（需 C2）**：点 X 从「`WM_DESTROY` 广播 `WM_QUIT` → `poll_event` 返回 `None` → 循环自然结束」改为「`WM_CLOSE` → `Key::CloseWindow` → `ShellCommand::Quit` → 循环结束」。用户可观察结果一致（退出），PDF/PNG/`PaintStats` 不涉及；这条必须在 C2 裁定后实施，且 QA 需专门对抗验证单窗口 X 仍能退出。
6. **不变量**：所有新增状态（`TaskStrip`、每窗口 `Cursor`、窗口—外壳映射）都在新模块/新循环内，不写回 `BrowserShell` 既有字段，因此不存在跨窗口污染既有外壳状态的路径。

> 验收口径以「实测」为准：若上述任一断言在最终 HEAD 上变红，视为零回归失败，必须先修后交，不得改断言迁就实现。

---

## 7. 特别论证二：可测性方案（QA 如何独立对抗验证）

`window_smoke` 是 `#[ignore]`（需桌面会话），M5 的窗口采样也全是 ignored；**本批不得把 QA 结论建立在这些用例上**。三件套方案如下，全部平台无关、可在 CI 上跑。

### 7.1 主判据：纯函数状态机测试（QA 独立文件）

工程师交付 `zhulong::window_tasks::TaskStrip`（或同语义公开类型）后，QA 在 `crates/zhulong/tests/qa_yan_g8_windows.rs` **自造向量**，至少覆盖：

| 用例 | 初态 | 操作序列 | 期望 |
| --- | --- | --- | --- |
| 创建顺序 | 空 | open A, B, C | `keys() == [A,B,C]`，active=A |
| 循环切换 | A/B/C | next×3 | B→C→A，顺序不变 |
| 直达切换 | A/B/C | nth(2)、nth(9) | 前者 active=B；后者 `None` 且 active/keys 全不变 |
| 关非当前 | active=B | close(A) | active 仍 B，keys=[B,C] |
| 关当前（中间） | active=B | close(B) | active=C，keys=[A,C] |
| 关当前（末尾） | active=C | close(C) | active=A（回绕） |
| 重复关 / 空集 | 任意 | close 两次 | 第二次 `false`，计数不减、`next_key` 不受影响 |
| 关最后一个 | 仅 A | close(A) | `is_empty()`、`active()==None`、`next()` 无副作用 |
| 上限 | 9 项 | 第 10 次 open | `false`，原有 9 项与 active 全不变 |

### 7.2 状态隔离与路由对抗（无窗口）

- 用 `BrowserShell::from_page` 造两个独立外壳 A/B（不经 `Window`）。A 执行 `ZoomIn`、`navigate_to`、开查找、滚动；逐字段断言 B 的 `zoom()/location()/find_state()/scroll 可见帧/PaintStats` 等于刚构造的参考外壳。
- 用 `TaskStrip` + 一个纯路由函数（或源码断言）验证「事件来源 ≠ 当前任务时，命令键按来源处理、普通键只进来源外壳」，防止 QA 只能肉眼看窗口。
- 源码断言（QA 自造，放独立 `tests/` 文件）：新循环函数名不以 `run_window_loop` 开头；新函数内**零** `poll_event()` 调用；`render_with_overlays` 在旧函数尾段仍 2 次、`render_incremental` 0 次；六键字面串原样、`已拦截六键` 4 处、无 `unreachable!`。

### 7.3 键位真值表（Windows 上可跑，非 Windows 自动跳过）

- 若实现采纳 D-189 的纯 `translate_key(alt, ctrl, vk)`：QA 自造 28 行表，逐行断言旧 24 条映射与 HEAD 完全一致、新 4 条符合 C5；`Alt+F` 等未定义组合保持 `None`。
- 若未公开该函数：退化为源码断言 + `Key` 变体存在性断言，强度下降，QA 须在报告中标注。

### 7.4 GUI 冒烟（仅辅助，不计数）

- 保留既有 `window_smoke.rs`（ignored）；新增 `window_multi_smoke.rs`（ignored，P1）演示两窗 present / 切换 / 读回像素。
- 环境不具备桌面会话时**跳过而非失败**，不作为 `ROUTE: NoOne` 的判据；结果写入 QA 报告的「环境缺口」栏。

### 7.5 QA 独立性要求

- 测试文件名自造（建议 `qa_yan_g8_*`），样例 HTML/URL 自造，不复用工程师自测夹具；
- 必须包含**阴性对照**：例如「关闭非当前窗口不得改变当前窗口的帧」「越界 Alt+N 不得改变 active」「旧 Esc 仍退出」——只用正向用例会漏掉串窗污染；
- QA Round 1 若抓到缺陷，工程师修复后须整组复跑，不接受只补一条断言。

---

## 8. 验收口径（逐条硬门槛）

1. **基线**：`RUSTFLAGS='--cfg getrandom_backend="windows_legacy"' cargo test --workspace --offline -j 2` 实测 **≥2558 通过 / 0 失败 / 6 忽略**（只增不减，忽略项不增）；主理人在最终 HEAD 独立复跑，EXIT=0，与 QA 全量日志一致。
2. **PNG**：11 张（10 页 + m2-table）逐个 `git hash-object` 与 HEAD blob 比对全 SAME；`render_regression` 1/1 全绿；QA 新向量不新增 PNG 基线。
3. **公开接口**：既有公开签名零删改；`Key` 旧 24 变体零 diff（仅末尾追加）；`Event` 6 / `Cursor` 2 / `Display` 8 / `to_json` 38 / `TimelineKind` 11 零漂移；`WindowSet` 既有方法零改（只新增）。
4. **冻结断言**：`fn run_window_loop` 尾段 `render_with_overlays == 2`、`render_incremental == 0`、`Event::MouseUp` 存在；`Key::Find | ... | ZoomReset` 字面串原样；`已拦截六键 == 4`；新代码 `unreachable! == 0`。
5. **依赖与 unsafe**：`Cargo.lock` diff 0、`source =` 157 行；零新依赖；核心 crate `forbid(unsafe_code)` 保持；`// SAFETY:` 计数 win32 **25** / schannel **14** 不增；白名单外真 unsafe 0 处。
6. **语言**：新增源码注释、测试名、用户可见文案、文档全中文；错误提示说明理由且可区分（不支持 / 被拒绝）。
7. **范围**：其它批次零夹带——X11 / 脚本 DOM / M7 / M8 / R31 / N21 / M9 / 代理 / 标签条绘制 / M5 任务中心改动均为 0 行 diff。
8. **QA 独立对抗**：`qa_yan_g8_*` 自造向量全绿，含阴性对照；`ROUTE: NoOne` 方可结项；GUI ignored 用例结果如实登记环境缺口。
9. **交付物**：本 PRD → 架构设计（D-185…D-193）→ 实现 → 工程师自测 → QA 独立测试 → 全量日志 + PNG SHA256 清单 + 源码断言证据 → `docs/03-progress.md` 回写；PM 不写代码、不提交 git。

---

## 9. 交接备注

- 架构师需先解决 C2 与 C3（关窗语义、焦点语义），再定 `run_window_set_loop` 的精确签名；U-G8-7 在 C2 未裁定前不得开工。
- 任何「为了让测试过而改断言」的提案一律不接受；冻结断言是既有批次结项的证据链。
- 本批不新增 PNG、不改 README 渲染口径；README「窗口操作」章节可**仅追加**新快捷键说明（C1/C4 裁定后），既有条目零删改。
