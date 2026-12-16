# 烛龙浏览器「AI 和人可以用的一期」架构设计与任务分解

| 项 | 值 |
| --- | --- |
| 文档 | `docs/34-phase1-design.md`（增量架构设计，供工程师直接实现） |
| 日期 | 2026-12-14 |
| 输入基线 | `docs/33-phase1-prd.md`（定稿）；`docs/32-windows-design.md`（D-185～D-198）；`docs/03-progress.md`（HEAD `32805ae`，基线 2617 通过 / 0 失败 / 7 忽略）；`docs/12-m8-prd.md`、`docs/13-m8-design.md` |
| 决策编号 | **D-199 ～ D-222**（承接 D-198） |
| 语言 | 简体中文；文档、注释、文案、错误提示全中文；技术标识符保留原文 |
| 纪律 | 只写签名与伪代码，不写实现代码；不改其它文件；不提交 git；任一红线变红立即停机上报，禁止改断言迁就实现 |
| 核心结论 | GUI 主线程拥有唯一 `SharedPage = Arc<Mutex<Page>>`，`Kernel` 内 `Mutex<PageRegistry>` 只存同一句柄；MCP 薄桥一请求一短连回环调用 GUI 侧同一 `dispatch`，禁止任何页面重下载/重解析 |

---

## 0. 裁定落地对照表与文档元信息

### 0.1 五条主理人裁定逐条落地（不重开）

| 编号 | 主理人裁定 | 本设计落地位置 | 可验收锚点 |
| --- | --- | --- | --- |
| Q1 | `zhulong-mcp` 保持客户端拉起的 stdio 薄桥，回环连 GUI 本地只读服务；保留 `{"command":"zhulong-mcp"}` 与同一 `dispatch`；安全边界回环 + 令牌 | §3.5 `GuiLocalService`、`BridgeContext`；§4.3 Q1 握手时序；D-200/D-201/D-213/D-215 | `zhulong-mcp` 不再作为页面数据源；`tools/call` 在 GUI 侧走 `dispatch_request_with_host`；无 GUI 时页面类工具中文报错 |
| Q2 | `page.list` P0 可枚举；`page.current` 缺省取最近活动窗口；显式 `page_id` 防串页 | §3.3 `PageRegistry::{list,current,touch}`；§5.2 活动窗口规则；D-203 | 两窗口 E1/E5，缺省 `page.current` 跟随最后活动窗口；指定 `page_id` 不随另一窗口导航变化 |
| Q3 | `page.open` 一律新开窗口并成为活动；入参无 `mode`；不打断人当前页 | §3.6 `PageOpenHost`；§4.4 `page.open` 时序；D-204 | 原窗口内容不变；新窗口可见；`page.current` 指向新窗口 |
| Q4 | 公网页面内联脚本不纳入一期；脚本站按静态可见结构验收；`main.rs:172-189` 零改 | §8 冻结清单；§9 W2/W3 结构断言；D-205 | `main.rs:172-189` 逐字节零 diff；W2/W3 只验静态 DOM 与可见区域 |
| Q5 | 真实站点不存逐字节 PNG，用语义/链接/可见区域结构断言；11 张 PNG 零变化 | §7.1；§9.6；D-206 | 不新增真实站点 PNG；既有 11 张 `git hash-object` 全 SAME |

### 0.2 三条硬约束与本期目标

| 硬约束 | 架构承诺 |
| --- | --- |
| 入口 = GUI + MCP 双通道 | 两侧共享同一页面句柄，不共享进程内可变 `Page` 副本；MCP 是薄桥 |
| 页面显示 = 修真实网页显示效果 | 修复落在 CSS 解码、at-rule、UA 表单默认、盒模型宽度，不走阅读模式 |
| AI 读取粒度 = 语义快照 + 结构化 DOM | `page.snapshot` 直接包 `extract -> to_json()`；`dom.node`/`dom.query` 直接包既有 `Dom` API |

### 0.3 一致性缺口的目标形态

```mermaid
flowchart LR
    H[人：桌面窗口] -->|地址栏/点击/F5| G[GUI 外壳 BrowserShell]
    A[AI：MCP 客户端] -->|stdio JSON-RPC| M[zhulong-mcp 薄桥]
    M -->|127.0.0.1 一请求一短连| S[GUI 本地只读服务]
    G -->|同一 SharedPage| R[(PageRegistry<br/>page_id / doc_id / revision)]
    S -->|同一 dispatch_request_with_host| R
    R --> P[zl_semantic::extract<br/>SemanticSnapshot::to_json]
    R --> D[Dom::get / path / descendants]
    P --> A
    D --> A
    R -->|同一 Dom + StyleTree| G
    X[禁止：MCP 自己 load / parse] -.-> R
```

---

## 1. 背景与目标

### 1.1 源码实读结论

| 缺口 | 实读证据 | 本期架构处置 |
| --- | --- | --- |
| G-A 三份内核 | `zhulong/src/lib.rs::Session::with_name()` 自建 `Kernel::new()`；`zl-mcp/src/main.rs:56` 自建；`zhulong/src/api_cmd.rs` 自建 | GUI 侧内核成为页面真相源持有者；MCP 侧仅保留离线兼容内核，且不得加载/解析页面；`api_cmd` 页面工具回明确错误 |
| G-B 只有字节没有页面身份 | `Kernel::load()` 返回 `LoadedDocument{bytes,final_url,content_type}`；GUI `load_location()` 再 `Page::load_with_css` | 新增 `PageRegistry`，登记 `SharedPage`、`page_id`、`doc_id`、`task_id`、落地地址与 `revision` |
| G-C AI 无法读当前页 | `snapshot.get` 需 `task_id/doc_id`；`Action::Navigate` 不挂文档 | 新增 7 个 page/dom 工具；`page.snapshot` 从共享页即时提取，不写内核快照表 |
| G-D 工具面无 page/dom | `methods()` 实测 23 项；`Dom` 无 CSS 选择器 | 追加 7 项到方法表，`tools/list` 变 30；DOM 查询只做标签/id/class/文本/路径 |
| G-E 公网脚本不执行 | `main.rs:172-189` 只对 `Location::File` 执行 boa | 零改该分支；W2/W3 按静态 DOM 验收 |
| G-F 文档口径漂移 | `README.md:248` 与 `:365-368` 矛盾 | 非本期交付，登记给主理人统一订正 |

### 1.2 目标与判据

| 目标 | 表述 | 判据 |
| --- | --- | --- |
| G1 同源 | 一个 `page_id` 对应一份 `Dom + StyleTree`，GUI 与 MCP 同 `revision` | 连读 10 次一致；GUI 导航后下一次 MCP 读取即新版本；源码无第二份页面 DOM |
| G2 能看 | W1/W2/W4/W5/W6/W8 通过；W3 按静态结构，W7 只功能验证 | 结构断言全绿，真实站点不存 PNG |
| G3 能读 | 语义八分组 + 节点回链可用 | `page.snapshot` 16 顶层键；抽查 `node.path` 可 `resolve_path` 回源 |

---

## 2. 文件清单（相对仓库根 `zhulong/`）

### 2.1 新增文件

| 路径 | 职责 |
| --- | --- |
| `crates/zl-kernel/src/page_registry.rs` | `PageId`/`PageIdentity`/`PageRecord`/`SharedPage`/`PageRegistry`/`PageError`；页面身份分配、活动页、导航更新、页面读取 helpers |
| `crates/zl-api/src/gui_service.rs` | GUI 侧回环服务：`GuiLocalService`、`GuiServiceHandshake`、握手文件读写、一次性请求泵、请求超时 |
| `crates/zl-mcp/src/bridge.rs` | `BridgeContext`、握手发现、一请求一短连、远端 `ApiResponse` 还原为 MCP `result`、无 GUI 降级 |
| `crates/zhulong/src/gui_page_host.rs` | `PageOpenHost` 实现：用已准备好的 `SharedPage` 新开窗口、创建 `BrowserShell`、返回 `WindowKey` |
| `crates/zl-kernel/tests/page_registry.rs` | 页面身份、revision 单调、导航替换、快照与 DOM 回链的纯内核测试 |
| `crates/zl-api/tests/page_tools.rs` | 方法表 30 项、7 工具正负例、权限矩阵、错误码映射 |
| `crates/zl-mcp/tests/page_tools_bridge.rs` | 用内存假 GUI 服务验证薄桥握手、转发、`isError:true`、无 GUI 页面工具报错 |
| `crates/zhulong/tests/qa_phase1_consistency.rs` | 单窗同源、多窗口不串页、`page.open` 新窗、真实站点结构断言 |

### 2.2 修改文件

| 路径 | 改动范围 |
| --- | --- |
| `crates/zl-dom/src/lib.rs` | 追加 `Dom::advance_revision_to(&mut self, floor: u64)`；既有方法零改 |
| `crates/zl-kernel/src/lib.rs` | 新增 `pub mod page_registry` 与类型重导出 |
| `crates/zl-kernel/src/kernel.rs` | `Kernel` 增 `page_registry: Mutex<PageRegistry>` 与 `gui_context`；追加页面登记/读取/`prepare_page`/`commit_page` 方法；既有 `load/attach_document/semantic_snapshot` 零改 |
| `crates/zl-api/src/lib.rs` | 追加 `pub mod gui_service`；重导出 `PageOpenHost`/`GuiLocalService`/`SharedPage` 等相关类型 |
| `crates/zl-api/src/methods.rs` | 用 `api_methods_extend!` 追加 7 个 `PAGE_METHODS`；`methods()` 由 23 变 30；既有 23 项零 diff |
| `crates/zl-api/src/dispatch.rs` | 增加 `dispatch_with_host`、`dispatch_request_with_host`；保留 `dispatch`/`dispatch_request` 原签名；新增 7 个分支；`snapshot.get` 分支零改 |
| `crates/zl-api/src/local_server.rs` | 追加 `serve_one_request`（读一条、回一条、关闭），保持 `serve_tcp` 串行语义 |
| `crates/zl-api/src/line.rs` | 只读复核：`LOCAL_BIND` 与 `bind_local` 零改；不新增非回环监听 |
| `crates/zl-api/src/tokens.rs` | 只读复核：`TokenRegistry` 仍内存态、常数时间比较、`E_NO_SCOPE` 口径零改 |
| `crates/zl-api/src/errors.rs` | 只读复核：`ALL_ERROR_CODES` 仍 10 项，不新增错误码 |
| `crates/zl-mcp/src/lib.rs` | 追加 `pub mod bridge` 与重导出 |
| `crates/zl-mcp/src/main.rs` | 启动改为“发现 GUI → 薄桥；未发现 → 离线兼容”，不再为页面工具自建数据源 |
| `crates/zl-mcp/src/server.rs` | 保留 `handle_line`/`run` 原签名供测试与离线兼容；新增 `handle_line_bridge`/`run_bridge` |
| `crates/zl-mcp/src/tools.rs` | 只读复核：`tools_json(&methods())` 机械生成，不手抄 30 项 |
| `crates/zhulong/src/lib.rs` | `Session` 暴露只读 `kernel()`；`BrowserShell.page: SharedPage`；新增 `window_key/page_id` 字段；导航复用共享页；GUI 循环挂本地服务泵；外链 CSS 解码改走既有 `zl-net` 字符集入口 |
| `crates/zhulong/src/gui_page_host.rs` | 新窗口呈现器（新文件，见 2.1） |
| `crates/zhulong/src/api_cmd.rs` | 仅追加页面工具不可用的中文说明；既有 CLI 输出零漂移 |
| `crates/zhulong/Cargo.toml` | 追加内部依赖 `zl-net.workspace = true`（已在锁文件，无新第三方） |
| `crates/zl-css/src/ua.rs` | 新增**独立**表单默认样式表常量，不改 `UA_STYLESHEET` 与 18 条断言 |
| `crates/zl-css/src/parser.rs` | 新增视口感知 `parse_stylesheet_for_viewport`；既有 `parse_stylesheet` 与 `@media` 跳过测试零改 |
| `crates/zl-css/src/style.rs` | 追加 `BoxSizing` 字段/解析，默认 `content-box` |
| `crates/zl-css/src/lib.rs` | 重导出新增类型与解析入口 |
| `crates/zl-engine/src/styled.rs` | 外链样式表改用视口感知解析；计算样式时合并表单默认样式表 |
| `crates/zl-layout/src/lib.rs` | 宽度计算消费 `BoxSizing`；既有块/弹性/网格布局其它分支零改 |
| `docs/03-progress.md` | 只在实现阶段由主理人回写基线；本设计不改 |

### 2.3 读/跑但零改文件（守门面）

`crates/zhulong/src/main.rs:172-189`（Q4）、`crates/zl-semantic/SCHEMA.md`、`crates/zl-semantic/tests/snapshot_schema.rs`、`crates/zl-semantic/src/extract/mod.rs`、`crates/zl-semantic/src/locator.rs`、`crates/zl-dom/src/path.rs`、`crates/zl-engine/src/lib.rs`、`crates/zl-principal/src/token.rs`、`crates/zl-principal/src/policy.rs`、`crates/zl-platform/src/window_set.rs`、`crates/zl-platform/src/path.rs`、`crates/zhulong/tests/qa_l1_redline.rs`、`crates/zl-mcp/tests/snapshot_parity.rs`、`crates/zl-mcp/tests/mcp_tools.rs`、`examples/index.html`、`examples/m2-table.html`、11 张既有 PNG。

---

## 3. 数据结构与接口

### 3.1 共享页面类型（`zl-kernel/src/page_registry.rs`）

```rust
pub type SharedPage = std::sync::Arc<std::sync::Mutex<Page>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct PageId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageIdentity {
    pub page_id: PageId,
    pub task_id: TaskId,   // 合成任务号，仅作语义快照溯源，不进任务表
    pub doc_id: DocId,     // 合成文档号，仅作页面 DOM 身份，不进任务文档表
}

#[derive(Debug, Clone)]
pub struct PageRecord {
    pub identity: PageIdentity,
    pub requested_url: String,
    pub final_url: String,
    pub title: String,
    pub window_id: WindowKey,
    pub page: SharedPage,
    pub scroll: (f32, f32),
    pub zoom: f32,
    pub has_active_window: bool,
    pub active_tick: u64,
    pub closed: bool,
}

#[derive(Debug, Clone)]
pub enum PageError {
    NotFound(String),
    Stale(String),
    NoGui(String),
    InvalidParams(String),
    Internal(String),
}
```

`SharedPage` 的两个helper（只转发，不复制 DOM）：

```rust
impl SharedPage {
    pub fn new(page: Page) -> SharedPage;
    pub fn read<R>(&self, f: impl FnOnce(&Page) -> R) -> R;
    pub fn write<R>(&self, f: impl FnOnce(&mut Page) -> R) -> R;
}
```

**唯一所有权论证**：`Page` 只活在一个 `SharedPage` 里；`BrowserShell` 与 `PageRegistry` 各持 `Arc` 句柄，不是两份 `Page`。`Kernel` 持有 `Mutex<PageRegistry>`，所有页面工具通过 `Kernel` 的 `&self` 方法访问，因此 `Arc<Kernel>` 的现有用法、CLI 与测试线程模型均不需改造成 `Arc<Mutex<Kernel>>`。

### 3.2 `PageRegistry` 与 `Kernel` 新增签名

```rust
pub struct PageRegistry { /* 私有字段：next_page_id、records、active、gui_context 等 */ }

impl PageRegistry {
    pub fn new() -> PageRegistry;
    pub fn allocate(&mut self) -> PageIdentity;
    pub fn register(&mut self, identity: PageIdentity, page: SharedPage,
                    requested_url: String, final_url: String,
                    title: String, window_id: WindowKey) -> PageRecord;
    pub fn replace_page(&mut self, page_id: PageId, page: SharedPage,
                        final_url: String, title: String,
                        revision_floor: u64) -> Result<PageRecord, PageError>;
    pub fn retire(&mut self, page_id: PageId);
    pub fn touch(&mut self, page_id: PageId);
    pub fn set_view(&mut self, page_id: PageId, scroll: (f32, f32), zoom: f32);
    pub fn get(&self, page_id: PageId) -> Result<PageRecord, PageError>;
    pub fn current(&self) -> Result<PageRecord, PageError>;
    pub fn list(&self) -> Vec<PageRecord>;
}
```

```rust
impl Kernel {
    pub fn set_gui_context(&self, context: NetworkContextId);
    pub fn register_page(&self, page: SharedPage, requested_url: String,
                         final_url: String, title: String,
                         window_id: WindowKey) -> PageRecord;
    pub fn replace_page(&self, page_id: PageId, page: SharedPage,
                        final_url: String, title: String) -> Result<PageRecord, PageError>;
    pub fn touch_page(&self, page_id: PageId);
    pub fn set_page_view(&self, page_id: PageId, scroll: (f32, f32), zoom: f32);
    pub fn retire_page(&self, page_id: PageId);

    pub fn page_list_json(&self) -> Result<Value, PageError>;
    pub fn page_current_json(&self, page_id: Option<PageId>) -> Result<Value, PageError>;
    pub fn page_snapshot_json(&self, page_id: Option<PageId>,
                              include_hidden: bool) -> Result<Value, PageError>;
    pub fn page_links_json(&self, page_id: Option<PageId>,
                           same_origin_only: bool) -> Result<Value, PageError>;
    pub fn dom_node_json(&self, page_id: Option<PageId>, node_id: Option<u32>,
                         path: Option<Vec<PathStep>>,
                         include_children: bool) -> Result<Value, PageError>;
    pub fn dom_query_json(&self, page_id: Option<PageId>, tag: Option<String>,
                          id: Option<String>, class: Option<String>,
                          text_contains: Option<String>,
                          limit: u32) -> Result<Value, PageError>;

    pub fn prepare_page(&self, requested_url: &str, viewport: Viewport,
                        text: &dyn TextEngine) -> Result<PreparedPage, PageError>;
    pub fn commit_page(&self, prepared: PreparedPage,
                       window_id: WindowKey) -> Result<PageRecord, PageError>;
}
```

```rust
pub struct PreparedPage {
    pub identity: PageIdentity,
    pub page: SharedPage,
    pub requested_url: String,
    pub final_url: String,
    pub title: String,
    pub viewport: Viewport,
}
```

`prepare_page` 伪代码（不是实现代码）：

1. 从注册表取 `gui_context`；无上下文 → `PageError::NoGui("当前没有 GUI 网络上下文")`。
2. 复用 `load_location` 同一链：网络字节 → 3xx → 0 秒 meta 刷新 → 外链 CSS 解析 → `Page::load_with_css`。
3. `identity = registry.allocate()`；`shared = SharedPage::new(page)`。
4. `shared.write(|p| p.dom_mut().advance_revision_to(1))`（保证首版 revision ≥ 1）。
5. 返回 `PreparedPage`；此时**尚未登记**，窗口打开失败不会留下幽灵页。

### 3.3 页面身份、revision 与回链

| 项 | 规则 | 理由 |
| --- | --- | --- |
| `page_id` | 进程内 `u64` 单调，从 1 起，关窗不复用 | `page.list` 顺序稳定，QA 可预测 |
| `task_id` | `TaskId(0x4000_0000_0000_0000 + page_id)` | 只用语义溯源，不进任务表；不污染 `task.list`/`snapshot.get`；值在 `i64` 正数范围 |
| `doc_id` | `DocId(0x8000_0000 + page_id as u32)` | 与任务文档号空间隔离；`page_id` 上限 `0x7fff_ffff` |
| `revision` | 以 `Dom::revision()` 为唯一口径；导航/刷新替换 `Dom` 后调用 `advance_revision_to(old+1)` | 同时满足“与 `Dom` 同口径”和“严格递增” |
| `NodeLocator` | 仍由 `zl_semantic::locate` 生成，`doc` 用合成 `doc_id`，`revision` 用 `Dom::revision()` | `resolve_path` 可直接回源，不改 SCHEMA |

### 3.4 新增 7 个工具的精确契约

> 全部追加到方法表；既有 23 个工具的 `name/doc/scope/effect/caps/params` 零 diff。错误一律用既有 10 个错误码，中文文案不新增错误枚举。

| 工具 | 入参 JSON | 出参 JSON | Effect / scope / caps | 数据来源 | 主要错误 |
| --- | --- | --- | --- | --- | --- |
| `page.list` | `{}` | `[{"page_id":1,"url":"https://…","title":"…","revision":3,"doc_id":2147483649,"window_id":1}]` | `Read` / `snapshot:read` / `[]` | `PageRegistry::list` + `Dom::revision()` + `Page::title()` | `E_IO` 无 GUI；空数组表示无页面 |
| `page.current` | `{"page_id":1?}` | `{"page_id":1,"url":"…","final_url":"…","title":"…","revision":3,"viewport":{"width":1280,"height":752},"scroll":[0,0],"zoom":1.0,"has_active_window":true}` | `Read` / `snapshot:read` / `[]` | 缺省 = `PageRegistry::current()`；显式 = 指定 `page_id` | `E_NOT_FOUND` 无页面/已关窗/`page_id` 不存在 |
| `page.snapshot` | `{"page_id":1?,"include_hidden":false}` | `SemanticSnapshot::to_json()` 原样（16 顶层键） | `Read` / `snapshot:read` / `[ReadSnapshot]` | `zl_semantic::extract(shared.dom(), shared.styles(), &Url, task_id, doc_id, &opts).to_json()` | `E_NOT_FOUND`；`E_KERNEL` URL 解析失败 |
| `page.links` | `{"page_id":1?,"same_origin_only":false}` | `[{"text":"新闻","href":"https://…","same_origin":true,"rel":null,"download":null,"node":{"doc":…,"node":…,"revision":…,"path":[{"tag":"html","index":0}]}}]` | `Read` / `snapshot:read` / `[]` | `page.snapshot` 的 `links` 分组过滤，不新写提取器 | 同 `page.snapshot` |
| `dom.node` | `{"page_id":1?,"node_id":42?,"path":[{"tag":"html","index":0}]?,"include_children":true}` | `{"node":{…NodeLocator…},"revision":3,"path":[{tag,index}],"tag":"div","attrs":{"id":"x"},"text":"…","parent":{…NodeLocator…}或null,"children":[{node,tag,text}]}` | `Read` / `snapshot:read` / `[]` | `Dom::{get,attr,text,parent,children}` + `node_path`/`resolve_path`/`locate` | `E_INVALID_PARAMS` 缺 `node_id` 与 `path` 或两者同给；`E_NOT_FOUND` 节点不存在 |
| `dom.query` | `{"page_id":1?,"tag":"a"?,"id":"x"?,"class":"nav"?,"text_contains":"新闻"?,"limit":200}` | `[{"node":{…},"path":[…],"tag":"a","attrs":{…},"text":"新闻"}]` | `Read` / `snapshot:read` / `[]` | `Dom::descendants` + `tag/id/has_class/text`；无 CSS 选择器 | `E_INVALID_PARAMS` 条件全空或 `limit` 越界；结果空数组合法 |
| `page.open` | `{"url":"https://example.com"}`（**无 `mode`**） | `{"page_id":2,"url":"https://example.com","final_url":"https://example.com/","title":"Example Domain","revision":1,"window_id":2}` | `Write` / `task:create` / `[CreateTask]`（复用既有矩阵） | `Kernel::prepare_page` → `PageOpenHost::present_page` → `Kernel::commit_page` | `E_INVALID_PARAMS` URL 非法；`E_IO` 无 GUI 或开窗失败；`E_NO_SCOPE` 无作用域 |

**作用域取舍（已裁定，见 §13 U-02）**：PRD 草案写 `page:read`/`page:open`，但 `zl_principal::KNOWN_SCOPES` 实测只有 16 项且 `assert_eq!(KNOWN_SCOPES.len(), 16)`。主理人已裁定：本期为守冻结断言，**不新增 scope**：6 个读工具复用 `snapshot:read`，`page.open` 复用 `task:create + CreateTask`，权限矩阵零新增；`page:read`/`page:open` 专用作用域列 P1。工程师不得在本期改 `KNOWN_SCOPES` 或冻结断言。

### 3.5 GUI 本地服务与 MCP 薄桥

```rust
// zl-api/src/gui_service.rs
pub struct GuiServiceHandshake {
    pub version: u32,        // 恒 1
    pub port: u16,
    pub pid: u32,
    pub token_hex: String,   // 一次性交接；TokenRegistry 本身仍只在内存
}

pub struct GuiLocalService {
    listener: std::net::TcpListener,
    tokens: TokenRegistry,
    token_hex: String,
}

impl GuiLocalService {
    pub fn bind(kernel: &mut Kernel, label: &str, scopes: &[String])
        -> Result<(GuiLocalService, GuiServiceHandshake), ServerError>;
    pub fn poll_one(&mut self, kernel: &mut Kernel) -> Result<usize, ServerError>;
    pub fn port(&self) -> u16;
    pub fn shutdown(self);
}

pub fn write_handshake(handshake: &GuiServiceHandshake) -> Result<(), ServerError>;
pub fn read_handshake() -> Result<Option<GuiServiceHandshake>, ServerError>;
pub fn serve_one_request(kernel: &mut Kernel, tokens: &TokenRegistry,
                         stream: std::net::TcpStream) -> Result<(), ServerError>;
```

握手文件：`zl_platform::path::data_dir()/zhulong/gui-service.json`。环境变量覆盖：`ZHULONG_GUI_ENDPOINT=127.0.0.1:<port>`、`ZHULONG_GUI_TOKEN=<hex>`（QA 用）。主理人已裁定（§13 U-01）：文件写“临时名 → 原子改名”，薄桥读成功后删除，GUI 正常退出清理。令牌注册表仍纯内存；**一次性交接落盘 ≠ 令牌持久化**，文件仅是本进程间交接通道，不作为凭据库。

```rust
// zl-mcp/src/bridge.rs
pub struct BridgeContext {
    pub endpoint: Option<(String, u16)>,
    pub token_hex: Option<String>,
    pub offline_kernel: Option<Kernel>,   // 仅离线兼容既有 23 工具，禁止加载页面
    pub offline_tokens: TokenRegistry,
}

pub fn discover() -> Result<BridgeContext, String>;
pub fn handle_line_bridge(ctx: &mut BridgeContext, line: &str) -> Option<String>;
pub fn run_bridge(ctx: &mut BridgeContext,
                  transport: &mut dyn LineTransport) -> Result<(), ServerError>;
```

薄桥规则：

1. `initialize`/`ping`/`tools/list` 本地处理；`tools/list` 仍 `tools_json(&methods())`，实测 30 项。
2. `tools/call`：先查方法名是否 `page.*`/`dom.*`。若已连接 GUI → 一请求一短连发 `ApiRequest{id,method:name,params:arguments,token:Some(hex)}`，收 `ApiResponse` 后按既有 `tools_call` 规则包成 `content + isError`。
3. 未连接 GUI：`page.*`/`dom.*` 直接回 `isError:true`，文本 `E_IO：未连接到 GUI 本地只读服务，无法读取页面；请先启动烛龙窗口`；**不伪造空页**。
4. 未连接 GUI 的既有 23 工具：走原 `handle_line` 离线兼容内核，签名与行为不变。
5. 短连读/写超 1 MiB 仍回 `E_INVALID_PARAMS`；连接默认读超时 500 ms，写超时 500 ms。

### 3.6 `page.open` 的宿主接口

```rust
// zl-api/src/dispatch.rs
pub trait PageOpenHost {
    fn present_page(&mut self, prepared: PreparedPage)
        -> Result<WindowKey, String>;
}

pub fn dispatch_with_host(kernel: &mut Kernel, principal: PrincipalId,
                          method: &str, params: Value,
                          host: Option<&mut dyn PageOpenHost>) -> Result<Value, ApiError>;

pub fn dispatch_request_with_host(kernel: &mut Kernel,
                                  tokens: &TokenRegistry,
                                  token_hex: Option<&str>,
                                  request: &ApiRequest,
                                  host: Option<&mut dyn PageOpenHost>) -> ApiResponse;
```

`dispatch` 与 `dispatch_request` 保持原签名，内部委托 `*_with_host(..., None)`。`page.open` 在 `host=None` 时回 `E_IO：当前连接没有 GUI 页面宿主，无法打开窗口`，防止 `api_cmd` 产生只有 API 能读到的隐藏页。

### 3.7 类图（Mermaid）

```mermaid
classDiagram
    class Kernel {
        +page_registry: Mutex~PageRegistry~
        +gui_context: NetworkContextId
        +set_gui_context(context)
        +register_page(...) PageRecord
        +replace_page(...) PageRecord
        +page_snapshot_json(...) Value
        +dom_node_json(...) Value
        +prepare_page(...) PreparedPage
        +commit_page(...) PageRecord
        +load(context, url) LoadedDocument
        +semantic_snapshot(task, doc) SemanticSnapshot
    }
    class PageRegistry {
        -next_page_id: u64
        -records: BTreeMap~PageId, PageRecord~
        -active: Option~PageId~
        +allocate() PageIdentity
        +register(...) PageRecord
        +replace_page(...) PageRecord
        +retire(page_id)
        +touch(page_id)
        +current() PageRecord
        +list() Vec~PageRecord~
    }
    class PageRecord {
        +identity: PageIdentity
        +requested_url: String
        +final_url: String
        +title: String
        +window_id: WindowKey
        +page: SharedPage
        +revision: u32
    }
    class SharedPage {
        +new(page: Page) SharedPage
        +read(f) R
        +write(f) R
    }
    class Page {
        +dom() Dom
        +dom_mut() Dom
        +styles() StyleTree
        +title() String
    }
    class PageOpenHost {
        <<trait>>
        +present_page(prepared) WindowKey
    }
    class GuiLocalService {
        -listener: TcpListener
        -tokens: TokenRegistry
        +bind(...) GuiLocalService
        +poll_one(kernel) usize
        +shutdown()
    }
    class BridgeContext {
        +endpoint: Option~Address~
        +token_hex: Option~String~
        +offline_kernel: Option~Kernel~
        +discover() BridgeContext
    }
    class MethodSpec {
        +name: str
        +doc: str
        +scope: str
        +effect: Effect
        +caps: Capability
        +params: ParamSpec
    }
    Kernel "1" *-- "1" PageRegistry
    PageRegistry "1" *-- "0..*" PageRecord
    PageRecord "1" o-- "1" SharedPage
    SharedPage "1" o-- "1" Page
    Kernel ..> PageOpenHost : dispatch_with_host
    GuiLocalService ..> Kernel : dispatch_request_with_host
    BridgeContext ..> GuiLocalService : 127.0.0.1 短连
    MethodSpec "1" -- "1" Effect
```

---

## 4. 程序调用流程（Mermaid）

### 4.1 GUI 加载 → 登记 → MCP 读取

```mermaid
sequenceDiagram
    participant H as 人
    participant B as BrowserShell
    participant K as Kernel/PageRegistry
    participant P as SharedPage(Page)
    participant S as GuiLocalService
    participant M as zhulong-mcp 薄桥
    participant A as AI 客户端

    H->>B: 地址栏回车 / F5
    B->>K: prepare_page(url, viewport, text)
    K->>K: load → 3xx/meta 刷新 → 外链 CSS → Page
    K->>P: SharedPage::new(page)
    B->>K: register_page(shared, 落地地址, title, window_id)
    K->>K: 分配 page_id/task_id/doc_id；active_tick++
    A->>M: tools/call page.snapshot
    M->>S: 127.0.0.1 一请求一短连(ApiRequest+token)
    S->>K: dispatch_request_with_host(..., host)
    K->>P: extract(shared.dom(), shared.styles(), ...) → to_json()
    P-->>K: SemanticSnapshot JSON
    K-->>S: ApiResponse::Ok
    S-->>M: 一行 JSON 响应
    M-->>A: result.content[0].text, isError=false
    Note over K,P: 全程没有第二次 load、parse 或 Page::clone
```

### 4.2 Q1 握手、鉴权与失败降级

```mermaid
sequenceDiagram
    participant G as GUI 进程
    participant F as gui-service.json
    participant M as zhulong-mcp 薄桥
    participant A as AI 客户端

    G->>G: TokenRegistry::create(全量已知作用域)
    G->>G: bind_local(0) 拿临时端口，设非阻塞
    G->>F: 原子写 version/port/pid/token_hex
    A->>M: 客户端拉起(stdio, command=zhulong-mcp)
    M->>F: read_handshake()
    alt 找到握手文件且连接成功
        M->>G: 一请求一短连携带 token
        G->>G: authenticate_or_error → dispatch_request_with_host
        G-->>M: ApiResponse
        M->>F: 读成功后删除握手文件
    else 无文件/连接失败/令牌失效
        M-->>A: 页面工具 E_IO 中文错误；既有 23 工具离线兼容
        Note over M: 不创建页面 DOM、不返回空快照
    end
    G->>F: GUI 正常退出删除握手文件
```

### 4.3 `page.current` / `dom.node` 回源

```mermaid
sequenceDiagram
    participant A as AI
    participant M as 薄桥
    participant D as dispatch_with_host
    participant K as Kernel
    participant R as PageRegistry
    participant P as SharedPage/Dom

    A->>M: dom.node {path}
    M->>D: ApiRequest(page_id?, path)
    D->>D: 查表 → scope(snapshot:read) → caps
    D->>K: dom_node_json(...)
    K->>R: current() 或 get(page_id)
    R-->>K: PageRecord
    K->>P: resolve_path(dom, path) → NodeLocator
    P-->>K: tag/attrs/text/parent/children
    K-->>D: Value
    D-->>M: ApiResponse::Ok
    M-->>A: isError=false
```

### 4.4 Q3 `page.open` 新窗并成为活动

```mermaid
sequenceDiagram
    participant A as AI
    participant M as 薄桥
    participant S as GUI 服务泵
    participant D as dispatch_with_host
    participant K as Kernel
    participant H as PageOpenHost(zhulong)
    participant W as WindowSet/BrowserShell
    participant O as 人原窗口

    A->>M: tools/call page.open {url}
    M->>S: 短连 + token
    S->>D: ApiRequest
    D->>D: scope=task:create, caps=CreateTask
    D->>K: prepare_page(url, viewport, text)
    K-->>D: PreparedPage(identity, SharedPage, final_url)
    D->>H: present_page(prepared)
    H->>W: WindowSet::open(title, w, h) 新窗口
    W->>W: BrowserShell::from_shared_page(...)
    H-->>D: WindowKey
    D->>K: commit_page(prepared, window_id)
    K->>K: register + touch(新页为活动)
    D-->>S: 新页 JSON
    S-->>M-->>A: isError=false
    Note over O: 原窗口页面对象、滚动位置、历史均不变
```

---

## 5. 状态转换与并发模型

### 5.1 `page_id` / `revision` 生命周期

| 事件 | `page_id` | `doc_id/task_id` | `revision` | 注册表动作 |
| --- | --- | --- | --- | --- |
| 首次打开（人或 AI） | 新分配 | 新分配 | `advance_revision_to(1)` 后 ≥ 1 | `register`，`touch` |
| 同窗口导航/刷新/F5 | 保持 | 保持 | `replace_page` 时取旧值 +1 作为 floor，新 `Dom` 提升到 floor | `replace_page`，`touch` |
| 本地脚本写回 DOM（E9） | 保持 | 保持 | `Dom` 自身递增 | 不换句柄；下一次读取自然拿到新 `revision` |
| 公网页面脚本（Q4） | 不触发 | 不触发 | 不触发 | `main.rs:172-189` 零改，公网不执行脚本 |
| 关窗 | 标记 `closed` | 保留字段供排查 | 不再对外读 | `retire`，从 `list/current` 移除；显式读旧的 `page_id` 回 `E_NOT_FOUND` |
| GUI 退出 | 进程内 ID 全部失效 | 同左 | 同左 | 删除握手文件；薄桥下次调用回 `E_IO` |

### 5.2 活动窗口与“当前页”（Q2）

- `WindowSet` 每个窗口一个 `WindowKey`；`BrowserShell` 新增 `window_key` 与 `page_id`。
- 任一窗口收到键盘、指针、导航、刷新事件 → `Kernel::touch_page(page_id)`，把 `active_tick` 设为内核单调计数 +1。
- `PageRegistry::current()` = 未关闭记录中 `active_tick` 最大者；并列时取 `page_id` 最大者，保证确定性。
- `page.current {page_id}` 跳过活动选择，直接 `get(page_id)`，因此 US-H3 多窗口指定读取不会串页。
- `has_active_window` 表示注册记录对应的窗口是否仍存在；关窗后为 `false` 且记录不再可枚举。

### 5.3 锁顺序与线程边界

| 约束 | 规则 |
| --- | --- |
| 不在跨线程共享 `Kernel` | 实测 `Kernel: Send` 但 `!Sync`（`Cell<u32>`、`dyn Job`）；保持 `Arc<Kernel>` 仅 GUI 线程使用，不引入 `Arc<Kernel>` 跨线程 |
| 不锁两份 DOM | `SharedPage` 只有一个 `Mutex<Page>`；`PageRegistry` 与 `BrowserShell` 共享 `Arc` |
| 锁顺序 | **先 `Mutex<PageRegistry>`，取到 `PageRecord` 克隆后立即释放，再锁 `SharedPage`**；禁止 `Page → PageRegistry` 反向锁 |
| 服务泵位置 | GUI 事件循环内轮询非阻塞 listener；`serve_one_request` 有读超时，不阻塞窗口帧循环 |
| 一请求一连接 | 薄桥每次 `tools/call` 新建短连，发一行、读一行、关闭；契合 D-39 逐连接串行口径 |
| 锁中毒 | `SharedPage::read/write` 用 `unwrap_or_else(|e| e.into_inner())` 恢复，并记 `E_INTERNAL` 中文错误；不 panic |

### 5.4 无 GUI / 生命周期降级矩阵

| 场景 | 薄桥行为 |
| --- | --- |
| 握手文件不存在 | `page.*`/`dom.*` 回 `E_IO` 中文；既有 23 工具离线兼容 |
| 文件存在但连接失败 | 同上；删除陈旧握手文件，避免反复重试 |
| 令牌不匹配 | GUI 侧 `E_NO_SCOPE` 原样透传，薄桥不重试、不伪造 |
| GUI 关掉所有窗口但进程未退 | 服务泵停止，`PageRegistry` 记录全部 `closed`；页面工具 `E_NOT_FOUND` |
| GUI 进程退出 | 握手文件删除；薄桥下一请求 `E_IO` |
| MCP stdio EOF | `run_bridge` 正常返回；不留后台线程与常驻进程 |

---

## 6. 三个代码阻塞点的解法

### 阻塞点一：`Kernel: !Sync` 与 `Page` 单一所有权

**根因**：静态编译检查确认 `Kernel: Send`、`Kernel: !Sync`（`Cell<u32>` 与 `dyn Job`），`Page: Send`。因此不能用 `Arc<Kernel>` 跨线程共享；而 `BrowserShell.page` 直接持有 `Page`，源码中 `self.page` 使用约 53 处。

**解法（D-199/D-213/D-214）**：

1. `Page` 所有权移入 `SharedPage = Arc<Mutex<Page>>`；`BrowserShell` 只持句柄，约 53 处改为 `self.page.read/write(...)` 包装调用，不改渲染算法。
2. `Kernel` 增 `Mutex<PageRegistry>`，页面 API 全部 `&self`；`Session` 仍是 `Arc<Kernel>`，不引入 `Arc<Mutex<Kernel>>`。
3. GUI 服务泵在 GUI 线程内调用 `dispatch_request_with_host`，不跨线程借用内核。
4. 零新增 unsafe；`Mutex` 来自标准库；核心 crate 仍 `#![forbid(unsafe_code)]`。

### 阻塞点二：导航后 `revision` 严格递增

**根因**：`Page::load_with_css` 每次生成新 `Dom`，新树 `revision` 从分配计数重新开始，可能小于导航前；直接暴露会违反 C2“严格递增”，且 `SemanticSnapshot.doc.revision` 会随之倒退。

**解法（D-212）**：

1. `zl-dom` 追加 `pub fn advance_revision_to(&mut self, floor: u64)`：当 `self.revision < floor` 时提升到 `floor`，否则不变；既有 `Dom` 方法与断言零改。
2. `replace_page` 读取旧 `Dom::revision()` 得 `old`，新 `SharedPage` 建立后 `advance_revision_to(old + 1)`。
3. 快照仍直接取 `Dom::revision()`，因此 `page.current.revision`、`doc.revision`、`NodeLocator.revision` 三者天然一致。
4. 首版页面调用 `advance_revision_to(1)`，避免 0 版快照被误判为“未初始化”。

### 阻塞点三：`page.open` 必须同步回包又要真开窗

**根因**：`dispatch` 在 `zl-api`，窗口创建在 `zhulong`；把窗口句柄长存内核会引入生命周期与 `Send` 冲突，把请求排队又会让 MCP 拿不到同步回包。

**解法（D-204/D-216）**：

1. `Kernel::prepare_page` 先用 GUI 上下文加载/解析出 `PreparedPage`（含身份与 `SharedPage`），此时**不登记**。
2. `dispatch_with_host` 通过 `PageOpenHost::present_page` 同步调用 GUI 主线程宿主，新开窗口并创建 `BrowserShell`。
3. 开窗成功后 `Kernel::commit_page` 才登记并置活动；失败则没有任何幽灵页面，回 `E_IO` 中文。
4. `dispatch`/`dispatch_request` 原签名保留，`host=None` 时页面写工具不可用；`api_cmd` 因此不会产生隐藏页。

---

## 7. 基线保护逐环节论证

### 7.1 11 张 PNG 与视觉夹具

| 环节 | 保护方式 |
| --- | --- |
| W2 表单默认样式 | 新增独立 `FORM_DEFAULTS_STYLESHEET`，不改 `UA_STYLESHEET` 常量与 18 条断言；`examples/index.html`、`m2-table.html` 实测无 `<input>/<textarea>/<select>`，不会命中新规则 |
| W5 盒模型 | 默认 `BoxSizing::ContentBox`，只有显式 `box-sizing: border-box` 才改变宽度计算；固定夹具无该声明 |
| W6 视口感知 CSS | 仅外链样式表走 `parse_stylesheet_for_viewport`；本地固定夹具无外链 CSS，也无 `@media` |
| 外链 CSS 解码 | 只改 `decode_css` 入口，BOM/UTF-8 路径行为不变；固定夹具不发网络请求 |
| 校验命令 | 对 11 张 PNG 跑 `git hash-object`，与 HEAD blob 全 SAME；任一 DIFF 立即停机 |

### 7.2 23 个既有工具与 `snapshot.get`

- `methods.rs` 只追加 `PAGE_METHODS`；`BASE_METHODS`、`EXTENDED_METHODS` 逐字节零 diff；测试从 23 改 30 只改一处断言。
- `dispatch.rs` 的 `snapshot.get` 分支保持 `kernel.semantic_snapshot(id, doc).to_json()`，不接页面注册表、不缓存、不格式化。
- `crates/zl-mcp/tests/snapshot_parity.rs` 零改；MCP 与本地 API 仍逐字节一致。
- `page.snapshot` 是**新分支**，与 `snapshot.get` 同提取器但不共用缓存；两者互不改写。

### 7.3 `SCHEMA.md` 与语义冻结

> 计数脚注：**计数以冻结的 `SCHEMA.md` 为准，非本期回归**；快照顶层键 16 个、分组 8 个（`landmarks/headings/blocks/links/forms/tables/images/extras`）。本文已按该冻结口径统一计数。

- `zl_semantic::extract`、`SemanticSnapshot::to_json()`、`NodeLocator::to_json()` 零改。
- `page.links` 只过滤 `links` 分组，不改字段名/键序；`rel`/`download` 缺失写 `null` 但不新增键。
- `tests/snapshot_schema.rs` 零改且全绿；`ALL_ERROR_CODES` 仍 10 项。

### 7.4 依赖、unsafe、CLI 与测试基线

| 红线 | 论证 |
| --- | --- |
| `Cargo.lock source = 157` | 只增加workspace内部依赖 `zl-net`（已在锁文件），无新第三方、无新 source 行 |
| unsafe 白名单 | win32 25 / schannel 14 零改；新代码全在 `forbid(unsafe_code)` crate 内 |
| 核心 crate | `zl-kernel/zl-dom/zl-api/zl-mcp/zl-css/zl-layout/zl-engine` 仍 `#![forbid(unsafe_code)]` |
| CLI 输出零漂移 | `page.open` 是 MCP/API 工具，不给 `zhulong` 主 CLI 新增子命令；`api_cmd` 只在页面工具调用时追加中文错误说明 |
| 全量基线 | `cargo test --workspace --offline` ≥2617 通过 / 0 失败 / 忽略不增；QA 向量另计 |

### 7.5 阶段门

任一红线变红（PNG DIFF、23 工具漂移、SCHEMA 漂移、source 行变化、SAFETY 数变化、基线下降）立即停机，保留现场并 SendMessage 上报主理人；**禁止改断言、删测试、换夹具来“修绿”**。

---

## 8. 冻结清单（零 diff API 与锚点）

| 锚点 | 冻结内容 |
| --- | --- |
| `main.rs:172-189` | boa 脚本分支逐字节零改；公网仍打印“当前地址暂不执行页面脚本，仅本地文件支持该选项” |
| `crates/zl-semantic/SCHEMA.md` | 零改；16 顶层键、八分组、NodeLocator 四键固定 |
| `zl_semantic::extract` 与 `to_json` | 签名、键序、默认值零改 |
| `snapshot.get` 分支 | 仍读 `kernel.semantic_snapshot(...)`，双通道逐字节一致 |
| 既有 23 工具 | 名称、参数、scope、effect、caps、返回形态零改 |
| `KNOWN_SCOPES` | 仍 16 项；`assert_eq!(KNOWN_SCOPES.len(), 16)` 零改 |
| `ALL_ERROR_CODES` | 仍 10 项；不新增 `E_*` |
| `TokenRegistry` | 内存态、常数时间比较、`authenticate_or_error` 口径零改 |
| `bind_local`/`LOCAL_BIND` | 仅 `127.0.0.1` |
| `serve_tcp` | 逐连接串行 D-39 口径零改 |
| `Dom` 既有方法 | 只追加 `advance_revision_to`，不改 `revision()`/`alloc`/`append` 等 |
| `UA_STYLESHEET` | 18 条断言零改；默认表单样式另设常量 |
| `parse_stylesheet` | 行为与 `@media` 跳过测试零改；新函数另设入口 |
| 11 张 PNG | 逐字节零变化 |
| `Cargo.lock` | `source =` 行数 157，双闭包不变 |
| unsafe 白名单 | win32 25 / schannel 14 |

---

## 9. QA 移交判据（自造向量清单）

### 9.1 单窗同源（C1/C2/C3）

| 向量 | 步骤 | 期望 |
| --- | --- | --- |
| A1 | 打开 E1 → `page.current` → `page.snapshot` ×10 → `dom.node` ×10 | `page_id` 一致；`revision` 与快照 `doc.revision` 相等；标题/正文逐字段一致 |
| A2 | 打开 → F5 → 再读 | `revision` 严格递增；`url` 与地址栏一致；无“读到上一页” |
| A3 | 连续 5 轮 GUI 导航 + MCP 读取 | 5/5 命中新版本；服务不重启 |
| A4 | 检查源码与运行日志 | 无 MCP 侧 `load`/`parse`/`Page::load_with_css` 调用；无 `Page::clone()` |

### 9.2 多窗口不串页（Q2/US-H3）

- 开两个窗口：E1 与 E5；`page.list` 返回两条不同 `page_id/url/window_id`。
- 先点 E1 窗口，`page.current` 缺省指向 E1；再点 E5 窗口，缺省指向 E5。
- 显式 `page.current {page_id:E1}` 后再导航 E5，返回仍为 E1 的 `title/revision`。

### 9.3 7 工具正负例

| 工具 | 正例 | 负例 |
| --- | --- | --- |
| `page.list` | 两窗口返回 2 条 | 无 GUI → `E_IO` |
| `page.current` | 缺省 + 显式各 1 | 不存在 `page_id` → `E_NOT_FOUND` |
| `page.snapshot` | 16 顶层键；抽查 3 条 `node.path` 可 `resolve_path` | 关窗后 → `E_NOT_FOUND`；无 `snapshot:read` → `E_NO_SCOPE` |
| `page.links` | `same_origin_only=true/false` 各 1 | 页面无链接 → `[]` 且 `isError=false` |
| `dom.node` | `node_id` 与 `path` 各 1；`include_children=true` | 两者同给/都不给 → `E_INVALID_PARAMS`；坏 path → `E_NOT_FOUND` |
| `dom.query` | `tag/id/class/text_contains` 四类各 1 | 条件全空 → `E_INVALID_PARAMS`；`limit=0` → `E_INVALID_PARAMS` |
| `page.open` | 新窗口可见、原窗口不变、`page.current` 指向新页 | 无 `task:create` → `E_NO_SCOPE`；无 GUI → `E_IO`；坏 URL → `E_INVALID_PARAMS` |

### 9.4 Q1 薄桥对抗

- `{"command":"zhulong-mcp"}` 原样配置可连；`initialize` 协议 `2024-11-05`。
- 删除握手文件后启动：`page.snapshot` 回中文 `E_IO`，**不返回空快照**；`task.create` 离线兼容仍成功。
- 伪造错误令牌：`E_NO_SCOPE` 原样透传；不重试、不降级为本地读。
- 打开两个薄桥并发请求：GUI 服务逐连接串行回包，无交叉串页。

### 9.5 `page.open` 与 Q3

- 人窗口放 E1，AI 调 `page.open {url:E5}`；截图/结构断言显示人原窗口仍是 E1，新窗口是 E5，`page.current` 指向新窗口。
- `page.open` 入参多给 `mode` → `E_INVALID_PARAMS`，证明无 mode。

### 9.6 真实站点结构断言（Q5，不存 PNG）

| 编号 | 结构判据（全部从 `page.snapshot`/`dom.query` 读） |
| --- | --- |
| W1 | `title="Example Domain"`；四段正文；`Learn more` 绝对链接 |
| W2 | 落地地址是 `http://www.baidu.com/baidu.html?...`；导航 5 链接；静态 DOM 中存在 `input`，可见区域非空（输入框轮廓或占位文字） |
| W3 | `links ≥10` 且含「新闻」「手机新浪网」；静态 DOM 中存在分类标题/列表节点；不要求脚本生成内容 |
| W4 | `headings` 含「大模型，更残酷的一仗要来了」；面包屑与 ≥1 段正文；DOM 文本节点连续 |
| W5 | `title` 以 `HTML 教程` 开头；`headings` 含「HTML 教程（HTML5 标准）」；目录链接 ≥8；标题文本节点不被拆成两节点；两栏区域不重叠 |
| W6 | 8 条导航链接全部可读；`blocks` 含正文首段；导航容器与正文容器水平区域分离 |
| W7 | 只做功能验证：`title` 以 `HTML` 开头、有主标题与二级标题；75.8 s 耗时不设 P0 门槛 |
| W8 | 本地 boa 夹具：`blocks` 含「脚本写入成功」；日志 0 失败 |

### 9.7 红线守门命令（实现阶段执行）

```text
git hash-object examples/index.html examples/m2-table.html …（11 张）→ 与 HEAD blob 全 SAME
cargo test --workspace --offline                    → ≥2617 通过 / 0 失败 / 忽略不增
grep -c '^source =' Cargo.lock                      → 157
SAFETY 注释计数                                     → win32 25 / schannel 14
tools/list                                          → 恰 30 项，与方法表逐项一致
snapshot.get 双通道逐字节一致回归                    → 保持
```

### 9.8 结项路由

只有上述全部通过，且 QA 明确给出 **`ROUTE: NoOne`**，才允许结项；任何 `ROUTE` 非 `NoOne` 都回退到对应任务修复，不接受“已知问题放行”。

---

## 10. 任务分解（按依赖顺序，T01～T05）

> 阶段门：每个任务结束都跑 §9.7 红线；任一变红立即停机上报，禁止改断言迁就实现。

### T01 — 项目基础设施与共享页面内核契约（P0，无依赖）

**源文件**：`crates/zhulong/Cargo.toml`、`crates/zl-dom/src/lib.rs`、`crates/zl-kernel/src/lib.rs`、`crates/zl-kernel/src/kernel.rs`、`crates/zl-kernel/src/page_registry.rs`、`crates/zl-api/src/lib.rs`、`crates/zl-api/src/gui_service.rs`、`crates/zhulong/src/gui_page_host.rs`（骨架）。

**自检查点**：

- `SharedPage`/`PageId`/`PageRegistry` 签名与 §3.1 一致；`Kernel: Send` 静态断言仍通过。
- `advance_revision_to` 既有 `Dom` 测试全绿；`Cargo.lock source=157` 不变。
- 方法表仍是 23（本任务不新增工具）；红线全绿。

### T02 — API 方法表、分发与 MCP 薄桥（P0，依赖 T01）

**源文件**：`crates/zl-api/src/methods.rs`、`crates/zl-api/src/dispatch.rs`、`crates/zl-api/src/local_server.rs`、`crates/zl-api/src/gui_service.rs`、`crates/zl-mcp/src/lib.rs`、`crates/zl-mcp/src/main.rs`、`crates/zl-mcp/src/server.rs`、`crates/zl-mcp/src/bridge.rs`。

**自检查点**：

- `tools/list` 恰 30；既有 23 项逐项 diff 为零。
- `dispatch_request_with_host` 与 `dispatch_request` 在 `host=None` 时对既有 23 工具结果逐字节一致。
- 无 GUI 时 `page.snapshot` 回 `E_IO` 中文；`task.create` 离线兼容仍成功。
- `serve_one_request` 超时与超长行行为符合 §3.5；无令牌一律 `E_NO_SCOPE`。

### T03 — GUI 共享页面集成与 `page.open` 呈现（P0，依赖 T01、T02）

**源文件**：`crates/zhulong/src/lib.rs`、`crates/zhulong/src/gui_page_host.rs`、`crates/zhulong/src/api_cmd.rs`、`crates/zhulong/src/main.rs:172-189`（只读复核）、`crates/zhulong/tests/qa_phase1_consistency.rs`。

**自检查点**：

- `BrowserShell` 的 `self.page` 全部改走 `SharedPage::read/write`，渲染产物与改造前一致（11 PNG SAME）。
- GUI 导航/刷新后 MCP 下一次读取命中新 `revision`，连续 5/5。
- `page.open` 新窗并活动，原窗口不变；`api_cmd` 不产生隐藏页。
- `main.rs:172-189` `git diff` 为空。

### T04 — 真实网页显示修复四批次（P0，依赖 T01）

**源文件**：`crates/zl-css/src/ua.rs`、`crates/zl-css/src/parser.rs`、`crates/zl-css/src/style.rs`、`crates/zl-css/src/lib.rs`、`crates/zl-engine/src/styled.rs`、`crates/zl-layout/src/lib.rs`、`crates/zl-css/tests`、`crates/zl-layout/tests`、`crates/zhulong/tests/qa_phase1_consistency.rs`（结构断言段）。

**四个可独立验收批次**：

| 批次 | 目标 | 修改层 | 独立自检 | PNG 保护 |
| --- | --- | --- | --- | --- |
| B1 | W2 搜索框可见 | `ua.rs` 新增独立表单默认样式表；计算样式合并 | 自造 `<input type=text>` 夹具：有边框/背景/最小尺寸；W2 静态 input 可见区域非空 | 不改 `UA_STYLESHEET` 18 条；固定夹具无 input |
| B2 | W3 静态主体不空白 | `zl-engine/src/styled.rs` 视口感知解析入口；不靠脚本 | 静态分类节点渲染非空；`links ≥10` | 本地夹具无外链 CSS/@media |
| B3 | W5 标题不拆字、右栏不裁 | `zl-css/style.rs` 增 `BoxSizing`；`zl-layout/lib.rs` 宽度扣除 padding/border | 自造 `box-sizing:border-box; width:100%; padding:…` 夹具；标题单节点连续、两栏不重叠 | 默认 `content-box`，固定夹具无 box-sizing |
| B4 | W6 导航横排、正文非空 | `zl-css/parser.rs` 新增 `parse_stylesheet_for_viewport`（仅处理简单 `min/max-width`，复杂 @media 仍 P1）；`zhulong` 外链 CSS 解码走 `zl-net` 既有字符集入口 | 构造含 `@media (min-width:768px)` 的本地 CSS 夹具；导航容器水平排布、正文可见 | `parse_stylesheet` 与 `@media` 跳过测试零改；本地 PNG 夹具不触发新路径 |

**自检查点**：四个批次分别提交前跑 11 PNG SAME；任一 DIFF 只回退该批次，不影响其它批次。

### T05 — QA 全量回归、红线守门与移交（P0，依赖 T02、T03、T04）

**源文件**：`crates/zl-kernel/tests/page_registry.rs`、`crates/zl-api/tests/page_tools.rs`、`crates/zl-mcp/tests/page_tools_bridge.rs`、`crates/zhulong/tests/qa_phase1_consistency.rs`、`docs/03-progress.md`（由主理人回写）。

**自检查点**：§9 全部向量；`ROUTE: NoOne`；全量 ≥2617/0/7；红线逐项截图/日志归档。

### 10.1 任务依赖图（Mermaid）

```mermaid
graph TD
    T01[T01 基础设施与共享页面契约] --> T02[T02 API 方法表与 MCP 薄桥]
    T01 --> T03[T03 GUI 共享页面与 page.open]
    T01 --> T04[T04 真实网页显示四批次]
    T02 --> T05[T05 QA 全量守门与移交]
    T03 --> T05
    T04 --> T05
```

---

## 11. 决策编号清单（D-199 ～ D-222）

| 编号 | 决策 | 取舍理由 |
| --- | --- | --- |
| D-199 | 共享页面真相源放在 `zl-kernel::page_registry`，`PageRegistry` 外壳用 `Mutex` | `zl-kernel` 已依赖 `zl-engine/zl-semantic/zl-net`，无需新增 crate 依赖；`&self` 页面 API 适配现有 `Arc<Kernel>` |
| D-200 | `SharedPage = Arc<Mutex<Page>>`，`BrowserShell` 与注册表共享句柄 | 避免复制 `Dom/StyleTree`；`Arc<Mutex<Page>>` 是 `Send`，不破坏 `Kernel: Send` 与既有测试线程 |
| D-201 | GUI 本地服务在 GUI 事件循环内轮询，不另起线程持有 `Kernel` | 实测 `Kernel: !Sync`；跨线程 `Arc<Kernel>` 不可行；GUI 线程内天然串行、无数据竞争 |
| D-202 | 一请求一短连，`serve_one_request` 读一条回一条 | 契合 D-39 逐连接串行；避免长连接阻塞 GUI 帧循环；实现简单、无新依赖 |
| D-203 | 握手文件放 `data_dir()/zhulong/gui-service.json`，环境变量可覆盖，读后删除 | 保留 `{"command":"zhulong-mcp"}` 原样接入；QA 可用环境变量确定性注入；不给 CLI 加新子命令 |
| D-204 | 令牌注册表仍内存态，握手文件只做一次性交接 | 主理人已裁定 U-01：不实现常驻凭据库；一次性交接落盘 ≠ 令牌持久化；文件临时名→原子改名→薄桥读后删除→GUI 退出清理 |
| D-205 | 无 GUI 时页面类工具回 `E_IO` 中文，既有 23 工具保留离线兼容内核 | 既不伪造空页，也不破坏既有 23 工具无 GUI 时的行为；离线内核禁止加载页面 |
| D-206 | `page.current` 缺省取 `active_tick` 最大者，显式 `page_id` 优先 | 落实 Q2；并列用 `page_id` 最大者保证确定性，便于 QA 复现 |
| D-207 | `page.open` 走 `prepare_page → PageOpenHost → commit_page` | 同步回包与真开窗兼顾；开窗失败不留幽灵页；不向内核长存窗口句柄 |
| D-208 | 页面身份用合成 `task_id/doc_id` 高半区 | 不进任务表/文档表，`task.list`/`snapshot.get` 行为零改；`NodeLocator` 仍可回链 |
| D-209 | 用 `Dom::advance_revision_to` 保证导航 revision 严格递增 | 不改变 `Dom::revision()` 语义；快照revision与节点回链天然一致 |
| D-210 | 新增 7 工具追加到 `api_methods_extend!`，`methods()` 23→30 | 五要素编译期约束继续生效；`tools/list` 机械生成，不手抄 |
| D-211 | 6 个读工具复用 `snapshot:read`，`page.open` 复用 `task:create + CreateTask` | 主理人已裁定 U-02：不碰 `KNOWN_SCOPES.len()==16` 冻结断言；权限矩阵零新增；专用 scope 列 P1 |
| D-212 | 错误只用既有 10 码，页面错误由 `PageError` 映射 | 不新增 `E_*`；MCP 错误仍 `isError:true` 中文 |
| D-213 | `dispatch`/`dispatch_request` 原签名保留，新增 `*_with_host` | 既有测试与离线兼容零改；`host=None` 时写工具不可用 |
| D-214 | `page.snapshot` 直接 `extract -> to_json()`，不写内核快照表 | M7 语义冻结；`SCHEMA.md` 零改；避免“缓存旧快照” |
| D-215 | `page.links` 只过滤快照 `links` 分组 | 不新写链接提取器；字段与 `NodeLocator` 完全一致 |
| D-216 | `dom.node`/`dom.query` 只包 `Dom` 既有 API，不支持 CSS 选择器 | P1 延后；`path` 用 `{tag,index}` 数组，与快照 `NodeLocator.path` 同形 |
| D-217 | GUI 服务接受方法表全部方法，但页面面只增 7 项 | 主理人已裁定 U-03：“只读”仅指页面数据面；6 个页面读工具 `Effect::Read`，`page.open` 唯一写；既有 23 工具行为零改 |
| D-218 | W2 用独立表单默认样式表，不改 `UA_STYLESHEET` 18 条断言 | 守既有断言；固定夹具无表单控件，PNG 安全 |
| D-219 | W3/W6 用视口感知 `parse_stylesheet_for_viewport`，仅处理简单宽度媒体条件 | 不碰 `parse_stylesheet` 与复杂 `@media`（P1）；外链样式才走新入口 |
| D-220 | W5 增 `BoxSizing`，默认 `content-box` | 修真实站宽度溢出但不改旧夹具；布局改动局限在宽度计算 |
| D-221 | 外链 CSS 解码复用 `zl-net` 既有字符集入口 | 零新依赖；修复中文 GB18030 CSS 失真；UTF-8 路径行为不变 |
| D-222 | 真实站点只存结构断言，PNG 基线仅本地固定夹具 | 落实 Q5；避免真实站点改版造成假红 |

---

## 12. 共享知识（工程师与 QA 共同遵守）

1. **语言**：所有新增注释、错误文案、测试名、文档均简体中文；标识符保留 `page_id`、`SharedPage` 等原文。
2. **唯一真相源**：同一 `page_id` 只有一个 `SharedPage`；禁止 `Page::clone()`、禁止 MCP 调 `Kernel::load`、禁止为页面另建 `Kernel`。
3. **revision 口径**：`page.current.revision == page.snapshot.doc.revision == NodeLocator.revision`；三者都来自 `Dom::revision()`。
4. **锁顺序**：`PageRegistry → Page`；取到 `PageRecord` 后立刻释放注册表锁再锁页面；禁止反向。
5. **同一 dispatch**：所有工具（含新增 7 项）经 `dispatch_with_host`；`tools/list` 只从 `methods()` 生成。
6. **错误口径**：只用既有 10 个 `ApiErrorCode`；MCP 错误文本 `code：中文说明`，`isError:true`。
7. **权限口径**：页面读工具 `snapshot:read`；`page.open` `task:create + CreateTask`；不新增 scope、不新增审批类型。
8. **Q4 纪律**：公网页面脚本不执行；`main.rs:172-189` 零 diff；W2/W3 按静态可见结构验收。
9. **Q5 纪律**：真实站点不存 PNG；结构断言只写语义字段/链接数/可见区域；11 张既有 PNG 逐字节 SAME。
10. **红线优先**：任一红线变红立即停机上报；禁止改断言、删测试、换基线迁就实现。
11. **事务分离**：本设计与实现分开提交由主理人处理；工程师不自行 commit。
12. **结项路由**：只有 QA 给出 `ROUTE: NoOne` 才结项。

---

## 13. 主理人裁定与知悉项

> U-01～U-04 与 U-08 已由主理人拍板，均为**已裁定**，不再重开；U-05～U-07 为知悉项，不是待办裁定请求。全文其它位置的“已裁定”表述以本节为准。

| 编号 | 事项 | 主理人裁定 / 知悉口径 | 理由与落地约束 | 状态 |
| --- | --- | --- | --- | --- |
| U-01 | “内存令牌”与 `{"command":"zhulong-mcp"}` 交接冲突 | **批准一次性握手文件**：令牌注册表仍纯内存；握手文件只做进程间一次性交接，`token_hex` 写临时名 → 原子改名 → 薄桥读后删除 → GUI 退出清理 | `{"command":"zhulong-mcp"}` 是用户已定接入口径，改 env 会破坏它；落盘窗口极短、在用户目录、非网络暴露，安全边界仍守回环 + 内存注册表。**一次性交接落盘 ≠ 令牌持久化** | 已裁定（不再重开） |
| U-02 | PRD 草案 `page:read`/`page:open` 与 `KNOWN_SCOPES.len()==16` 冲突 | **批准复用作用域**：6 个读工具复用 `snapshot:read`，`page.open` 复用 `task:create + CreateTask`；不新增 scope、不碰 `KNOWN_SCOPES.len()==16` 冻结断言、权限矩阵零新增 | 冻结红线优先于命名洁癖；`page:read`/`page:open` 专用作用域列 P1 | 已裁定（不再重开） |
| U-03 | Q1“只读服务”与既有 23 工具含写工具冲突 | **批准“只读”仅指页面数据面**：GUI 本地服务接受全部 30 方法以保既有 23 工具行为零改；页面面 6 个读工具 `Effect::Read` + `page.open` 唯一写 | 全服务只读会让既有写工具在 GUI 模式变更行为，是更大的回归；不额外开放新的 GUI 控制面 | 已裁定（不再重开） |
| U-04 | Q4 静态验收与 W2/W3“搜索框/主体不空白”张力 | **批准静态验收口径**：只验静态 DOM 中输入框/分类节点与可见区域，不要求脚本渲染内容；静态 DOM 无目标节点时按 C6 如实报结构缺失，不伪造快照 | 这是 Q4 不纳入脚本的必然结果，判据要诚实；不得用空快照或合成节点冒充通过；W6 人眼侧排版结项口径见 U-08 | 已裁定（不再重开） |
| U-05 | `Kernel: !Sync` | 保持 GUI 单线程服务泵；不跨线程共享 `Arc<Kernel>` | 实测 `Cell<u32>` 与 `dyn Job` 阻止跨线程共享；未来若需要多线程 API 需另立议题 | 知悉项（非本期待办） |
| U-06 | 复杂 `@media` / `@import` / 字体回退链 | 列 P1；本期只做简单宽度媒体条件与中文 CSS 解码 | W6 若仍因脚本/复杂媒体不达标，按已裁定的 U-04 静态结构口径处理；具体结项口径见 U-08 | 知悉项（非本期待办） |
| U-07 | `README.md` G-F 口径漂移 | **主理人已订正 `README:248`**，非本设计交付项 | 避免工程师把文档订正混入一期实现提交 | 已订正（知悉项） |
| U-08 | W6 人眼侧排版未达标的结项口径（U-04/U-06 补充裁定） | **主理人裁定**：W6 人眼侧排版（rust-lang 导航仍竖排、正文空，根因是站点 CSS 用 `rem/em` 单位与 `screen and` 前缀 `@media`，`media_width_matches` 仅支持 `px`/无单位）按 U-06/U-04 静态结构口径计通过、不判新 Bug、不阻断结项；严格人眼排版达标列 P1 | 复杂 `@media` 是 U-06 已裁定 P1；Q4 公网脚本不纳入；W6 AI 侧八条导航与正文全命中、headless 退出 0；不得为一期临时扩大范围动已冻结的 `parse_stylesheet` | 已裁定（不再重开） |

---

**设计结束。U-01～U-04 与 U-08 已裁定并落定，U-05～U-07 为知悉项；实现与验收按 §10 任务顺序及 §13 结项口径执行，并遵守 §7.5 阶段门。**
