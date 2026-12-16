# 烛龙浏览器「AI 和人可以用的一期」增量 PRD

| 项 | 值 |
| --- | --- |
| 文档 | `docs/33-phase1-prd.md`（增量 PRD，供架构师直接做设计与任务分解） |
| 日期 | 2026-12-14 |
| 基线 | HEAD `32805ae`；全量测试 **2617 通过 / 0 失败 / 7 忽略**（`docs/03-progress.md` 实测口径）；本文不提交 git |
| 上游依据 | `docs/03-progress.md`（「现在能/现在不能」、M7/M8、批次 1–3）、`docs/12-m8-prd.md`、`docs/13-m8-design.md`、`README.md`，以及本文 §0 所列源码实读 |
| 语言 | 简体中文；标识符、命令与 API 名保留原文 |
| 三条硬约束 | ①入口 = GUI + MCP 双通道；②页面显示 = 修真实网页显示效果（不是阅读模式）；③AI 读取粒度 = 语义快照 + 结构化 DOM，复用 M7 快照与 M8 方法表/DOM 能力，不另起炉灶 |

---

## 0. 现状调研（只记实读与实测，不记转述）

### 0.1 现有公开 API 清单（本期必须复用的部分）

| 域 | 确切入口 | 数据形态 / 行为 | 本期复用判断 |
| --- | --- | --- | --- |
| 语义提取 | `zl_semantic::extract(&Dom, &StyleTree, &Url, TaskId, DocId, &ExtractOptions) -> SemanticSnapshot`；同族 `extract_with_model` / `extract_with_context` | 纯函数、零 I/O；`ExtractOptions` 默认剔除 `display:none`/`aria-hidden`、保留 `visibility:hidden` | **直接复用**：一期快照由它从共享 DOM 生成，不得新写提取器 |
| 语义快照 | `SemanticSnapshot::to_json() -> zl_json::Value` | 顶层 16 键，八分组 `landmarks/headings/blocks/links/forms/tables/images/extras` + `title/title_locator/doc/url/provenance`；字段真相源 `crates/zl-semantic/SCHEMA.md`，由 `tests/snapshot_schema.rs` 双向审计 | **直接复用**：一期不新增/改名快照字段，SCHEMA 零改 |
| DOM 回链 | `zl_semantic::locate(&Dom, DocId, NodeId) -> NodeLocator`；`NodeLocator{doc,node,revision,path}`；`PathStep{tag,index}` | `node` 是 arena 下标，`revision` 与 `Dom::revision()` 同口径，`path` 形如 `html>head>title[0]` | **直接复用**：AI 拿到的每条语义条目都能回链节点 |
| 路径互转 | `zl_dom::path::{node_path, resolve_path, path_string}` | `resolve_path` 按标签+同名兄弟序号回查节点 | **直接复用**：`dom.node` 工具按 path 查询 |
| DOM 查询 | `Dom::{get,attr,id,has_class,tag,text,parent,children,descendants,ancestors,to_json,revision}` | 只有按 `NodeId`、父子遍历、标签/属性/文本读取；**没有 CSS 选择器 API**（全仓 grep 无 `query_selector`） | **复用**：一期节点查询只做标签/id/class/文本/路径；选择器列 P1 |
| 页面与样式 | `Page::{from_dom, from_dom_with_css, dom, dom_mut, styles, title, relayout_dirty, set_scroll}` | `Page` 持有 `Dom + StyleTree`；GUI 的显示就来自这棵树 | **复用**：GUI 显示树即 AI 读取树，见 §3 |
| 文档挂载 | `Kernel::attach_document(who, id, url, html: &[u8]) -> DocId` | 给 Task 挂内存文档，Semantic 模式用 `Document::from_html_document` 补 `html/head/body` | **复用其文档模型**；当前只有脚本宿主/测试调用它，AI 侧无入口 |
| 快照读取 | `Kernel::semantic_snapshot(TaskId, DocId) -> Option<&SemanticSnapshot>`、`semantic_snapshots()`、`semantic_snapshot_id()` | 按 `(task,doc)` 键存最新快照，内存态、不持久化（D-29） | **复用读取语义**，但一期要支持「当前页面」定位，不能只靠 task/doc |
| 网络加载 | `Kernel::load(context, url) -> LoadedDocument{bytes, final_url, content_type}`；`DocumentLoader::load_file_url` | 只返回字节，**不含 `Dom`/`DocId`**；GUI 自己再解析成 `Page` | **复用字节来源**；一致性缺口就在这里（§0.2） |
| 本地 API | `zl_api::methods() -> Vec<MethodSpec>`（**23** 个）、`dispatch(kernel, principal, method, params)`、`dispatch_request(...)` | 方法表宏强制「名称/参数/作用域/效果/能力」五要素；TCP 只绑 `127.0.0.1`、令牌 32 字节仅内存态 | **直接复用**：新工具追加进方法表，`tools/list` 自动生成 |
| MCP 服务 | bin `zhulong-mcp`，`zhulong_mcp::server::{handle_line, run}`；`tools::tools_json` | JSON-RPC 2.0 over stdio，协议 `2024-11-05`，支持 `initialize/tools/list/tools/call/ping`；`tools/call` 走同一 `dispatch` | **直接复用传输与鉴权**，一期只扩工具面 |
| GUI 外壳 | `Session::{new,with_name,load}`、`BrowserShell::{open,open_location,from_page}`、私有 `load_location`、`run_window_loop` / `run_window_set_loop`、`address_bar.rs` | `Session` 内部 `Arc<Kernel>`；`load_location` 取字节后 `Page::load_with_css` 建页；多窗口已落地（批次 3） | **复用入口与窗口循环**；页面注册表/共享真相源由架构师定 |

> 脚注：快照键数与分组数的计数以 `crates/zl-semantic/SCHEMA.md` 为准；本次订正不改任何字段与语义，非本期回归。

**现有 MCP 工具（实测 `tools/list` 共 23 个，名称如下）**：`system.whoami`、`task.create/submit/step/pause/resume/cancel/get/list/export`、`snapshot.get`、`kb.query/insert/update/delete/export`、`netctx.create/destroy/clone/export/import/events`、`approval.list`。**没有任何 page / dom 工具。**

### 0.2 核心一致性缺口（本期必须消除，P0）

| 编号 | 实读证据 | 现象 |
| --- | --- | --- |
| G-A | `Session::with_name()` 自造 `Kernel::new()`（`zhulong/src/lib.rs:473`）；`zhulong-mcp/src/main.rs:56` 自造 `Kernel::new()`；`zhulong/src/api_cmd.rs` 亦自造内核 | GUI、MCP、本地 API 是**三份互不相干的内核实例**，没有共享页面对象 |
| G-B | `Kernel::load()` → `LoadedDocument{bytes,final_url,content_type}`；GUI `load_location()` 拿 bytes 后 `Page::load_with_css` 再解析 | GUI 看到的 `Dom` 只活在 `BrowserShell.page` 里，**没有 `DocId`、没有 `revision` 对外暴露**，MCP 无从定位 |
| G-C | `snapshot.get` 要 `task_id` + 可选 `doc_id`；`zl-sched/src/runner.rs:179` 的 `Action::Navigate` 只写一条 `NetRequest` 事件，不挂文档；全仓 `attach_document` 只在脚本宿主与测试中调用 | AI 目前**无法让内核加载一个网页再读它**；实测 `snapshot.get {"task_id":"T-1"}` 回 `E_NOT_FOUND：任务 T-1 不存在` |
| G-D | `tools/list` 23 项无 page/dom 类；`Dom` 无 CSS 选择器 | 即使有文档，AI 也拿不到「当前页」和节点级查询 |
| G-E | `main.rs:172-189`：`--engine boa` 只在 `Location::File` 分支执行脚本；实测 `open https://www.baidu.com --engine boa` 打印「当前地址暂不执行页面脚本，仅本地文件支持该选项」 | 公网页面的脚本站显示与 AI 读取都只能基于静态 HTML；本期不作为 P0 修复（§7 Q4 已裁定） |
| G-F | `README.md:248` 说「GUI 外壳尚未消费增量 API」，`:365-368` 又说「已接通」；源码 `BrowserShell::render_incremental` 确已存在 | 文档口径漂移，**不是本期交付项**，登记给主理人统一订正 |

**目标形态（只写需求，实现方式由架构师定）：**

```mermaid
flowchart LR
    H[人：桌面窗口] -->|地址栏/点击/F5| G[GUI 外壳 BrowserShell]
    A[AI：MCP 客户端] -->|stdio JSON-RPC| M[zhulong-mcp]
    G --> S[(共享页面记录<br/>page_id / url / revision / Dom / StyleTree)]
    M --> S
    S --> P[zl_semantic::extract<br/>SemanticSnapshot::to_json]
    S --> D[Dom::get / path / descendants]
    P --> A
    D --> A
    S -->|同一 Dom 建 Page| G
```

### 0.3 本机实测证据（数字只认这次运行）

命令形态：`target/release/zhulong.exe open <URL> --headless --width 640 --height 400 --out <png>`（标注 1280 的除外）。

> 表内 sha256 与截图仅为本轮**调研取证**，按 §7 Q5 裁定**不作为一期逐字节基线**；一期真实站点只保留结构断言。

| 编号 | 目标 | 网络探测 | headless 实测 | 截图 sha256 前 12 位（仅调研取证） | 人眼实际看到 |
| --- | --- | --- | --- | --- | --- |
| E1 | `https://example.com` | 200 / 577 B / 2.03 s | 退出 0，3344 ms（1280×800） | `46990c141c7f` | 标题栏 `Example Domain — https://example.com`；正文四行英文完整、居中可读 |
| E2 | `https://example.org` | 200 / 577 B / 3.01 s | 退出 0，5270 ms | `67ae84e50d48` | 同族静态页，正文可读 |
| E3 | `https://www.baidu.com` | 200 / 2443 B / 0.41 s | 退出 0，1310 ms（1280×800）；meta 刷新落到 `http://www.baidu.com/baidu.html?from=n…` | `45fbf52b8b08` | 中文标题「百度一下，你就知道」、导航「新闻 hao123 地图 视频 贴吧」、页脚可见；**搜索框区域空白、主体缺失** |
| E4 | `https://www.sina.com.cn/` | 200 / 403131 B / 0.45 s | 退出 0，768 ms | `8897083a2bbb` | 橙色顶栏与「设为首页 / 新闻 / 手机新浪网」可见，**其余大面积空白**（内容脚本驱动） |
| E5 | `https://finance.sina.com.cn/stock/hkstock/2026-12-14/doc-inkczzwq4110892.shtml` | 从新浪首页实测提取的真实链接 | 退出 0，1224 ms | `424d299ec519` | 大字标题「大模型，更残酷的一仗要来了」、面包屑「证券 › 正文」可见；**正文在首屏之下，需滚动/整篇校验** |
| E6 | `https://www.runoob.com/html/html-tutorial.html` | 200 / 85198 B / 1.00 s | 退出 0，1414 ms | `d0430dc2fa19` | 左侧「HTML 教程/简介/编辑器」目录在；**标题被拆成「菜 / 鸟教程 — 学的不仅是」，右栏文字被裁切** |
| E7 | `https://www.rust-lang.org/zh-CN/` | 200 / 18792 B / 3.98 s | 退出 0，22235 ms（1280×800） | `e5dc25bab350` | 中文导航「安装/学习/实验/工具/团队/赞助/社区/博客」纵向堆叠，**内容区几乎空、样式未还原** |
| E8 | `https://developer.mozilla.org/zh-CN/docs/Web/HTML` | 200 / 9597 B / 12.01 s（`curl` 到时仍未下完） | 退出 0，**75843 ms** | `a23a1b7f905` | 左侧导航文字纵向重叠成黑块、正文标题叠字；**太慢，不做常规定时验收** |
| E9 | `examples/m6b/js_smoke.html --engine boa` | 本地文件 | 退出 0；打印「已处理 2 段页面脚本（失败 0 段，跳过 0 段）」 | `d91760a4f339` | 「JavaScript 冒烟」「脚本写入成功」可见；证明**本地**脚本写回 DOM 可用 |
| E10 | `examples/index.html` / `examples/m2-table.html` | 本地文件 | 退出 0 | `2c99ee3ccde1` / `ff8e181c7eb5` | 固定静态夹具，中文与表格显示正常，作逐字节回归基线 |

**不可达如实登记**：`https://news.163.com/` 实测 403 / 150 B；`https://zh.wikipedia.org/wiki/浏览器` 12 s 超时返回 `000`。两者不作为一期验收目标，改用 E4/E5 的新闻页与本地夹具复现。

---

## 1. 产品定义

### 1.1 一句话交付

人在烛龙窗口里看真实网页，AI 通过 MCP 读**同一份**页面：拿标题层级、正文、链接等八分组语义快照，并可按节点查询 DOM；真实站点的显示问题在本期按 §5 清单逐项收敛。

### 1.2 产品目标（三个，正交）

| 目标 | 表述 | 可度量判据 |
| --- | --- | --- |
| G1 同源 | 一个页面只有一个可寻址真相源，GUI 显示与 MCP 读取指向同一 `Dom` 和同一 `revision` | §3 C1–C3 全绿；同一 `page_id` 两边 `revision` 相等；导航后下一次 MCP 调用即读到新版本 |
| G2 能看 | 真实网页的标题、正文、关键导航对人可见且中文可读，不再大面积空白/叠字 | §5 八项中至少六项通过（E8 因耗时只做功能不做定时判据，E4/E7 必须脱离「大面积空白」） |
| G3 能读 | AI 无需读原始 HTML 即可获得结构化语义与节点级证据，每条可回链 | `page.snapshot` 返回 v1 全字段；`dom.node`/`dom.query` 可按 `node_id` 或 `path` 命中；抽查条目的 `node.path` 能 `resolve_path` 回原节点 |

### 1.3 用户故事与验收场景

**人（GUI）**

| 编号 | 故事 | 验收场景 |
| --- | --- | --- |
| US-H1 | 作为使用桌面浏览器的人，我希望在地址栏输入真实网址就能看到标题、正文和导航，以便像用普通浏览器一样读网页 | 在窗口地址栏输入 `https://www.baidu.com` 回车 → 标题变「百度一下，你就知道」，导航与页脚可见，不再白页；输入 `https://www.runoob.com/html/html-tutorial.html` → 标题不被拆字、右栏不裁切 |
| US-H2 | 作为读中文新闻的人，我希望新闻正文页的大标题和正文能完整显示，以便不用切换到别的浏览器 | 打开 E5 文章页 → 大字标题与「证券 › 正文」可见；滚动或整篇截图能读到正文段落，中文无方框 |
| US-H3 | 作为多窗口用户，我希望对每个窗口显示的页面都能让 AI 准确读到，以便人机协作不串页 | 开两个窗口分别放 E1 与 E5；`page.list` 返回两条不同 `page_id` + `url`；对指定 `page_id` 的读取不受另一窗口导航影响 |

**AI（MCP 客户端）**

| 编号 | 故事 | 验收场景 |
| --- | --- | --- |
| US-A1 | 作为 MCP 客户端，我希望能列出烛龙当前打开的页面并读取「当前页」的语义快照，以便基于页面内容回答 | `page.list` → `page.current` → `page.snapshot`，返回的 `title/headings/blocks/links` 与人眼前页面一致，`url` 等于地址栏落地地址 |
| US-A2 | 作为 AI，我希望能按节点或路径查 DOM，以便核对快照里一句话来自哪个元素 | 取 `blocks[0].node.path` → `dom.node {path}` → 命中同一 `tag/text`；`revision` 与快照 `doc.revision` 相同 |
| US-A3 | 作为 AI，我希望打开一个网址后人和我看到的是同一页，以便协作不产生「幽灵页面」 | `page.open {url}` 后**新开一个窗口并成为活动窗口**（§7 Q3 已裁定），人当前窗口不受打断；`page.current` 的 `url/title/revision` 与新窗口标题栏一致 |
| US-A4 | 作为 AI，我只拿到只读语义数据，不因读页面触发副作用 | 一期新增工具中除 `page.open` 外全部 `Effect::Read`；未授权令牌调用返回 `E_NO_SCOPE`；MCP 错误以 `isError:true` 中文回传 |

---

## 2. MCP 工具清单（一期新增 7 个，复用既有 23 个）

> 全部追加到 `zl_api` 方法表（五要素齐全），`tools/list` 自动从 23 变成 **30**，不手抄清单；`tools/call` 继续走同一 `dispatch`。参数名草案供架构师定稿，出参中的 `node` 即 `NodeLocator` JSON。

| 工具名 | 入参草案 | 出参草案 | 效果 / 作用域 | 数据来源（复用既有 API） |
| --- | --- | --- | --- | --- |
| `page.list` | `{}` | `[{page_id,url,title,revision,doc_id,window_id}]` | 只读 / `page:read` | 共享页面注册表；`Page::title()`、`Dom::revision()`、`BrowserShell::location()` |
| `page.current` | `{page_id?}`（缺省＝最近活动窗口的页面） | `{page_id,url,final_url,title,revision,viewport,scroll,zoom,has_active_window}` | 只读 / `page:read` | 共享页面注册表 + 外壳状态；`page.list` 在 P0 内可枚举，显式 `page_id` 保证不串页（§7 Q2 已裁定） |
| `page.snapshot` | `{page_id?, include_hidden?}` | `SemanticSnapshot::to_json()` 原样：16 顶层键、八分组 | 只读 / `snapshot:read` | `zl_semantic::extract(shared_dom, shared_style, url, task_id, doc_id, opts)` → `to_json()`；**SCHEMA 零改** |
| `page.links` | `{page_id?, same_origin_only?}` | `[{text,href,same_origin,rel,download,node}]` | 只读 / `page:read` | `page.snapshot` 的 `links` 分组过滤，不新写提取逻辑 |
| `dom.node` | `{page_id?, node_id? 或 path?, include_children?}` | `{node,revision,path,tag,attrs,text,parent,children:[{node,tag,text}]}` | 只读 / `page:read` | `Dom::{get,attr,text,children,parent,to_json}` + `node_path` / `resolve_path` |
| `dom.query` | `{page_id?, tag?, id?, class?, text_contains?, limit=200}` | `[{node,path,tag,attrs,text}]` | 只读 / `page:read` | `Dom::descendants` + `tag/id/has_class/text`；**不做 CSS 选择器**（P1） |
| `page.open` | `{url}`（一律新开窗口并成为活动窗口，§7 Q3 已裁定） | `{page_id,url,final_url,title,revision,window_id}` | 改状态 / `page:open`（沿用 M5 权限矩阵，不新设审批类型） | GUI `load_location` 同一条加载链（含 meta 刷新/重定向），结果登记进共享页面注册表 |

**不变口径**：`snapshot.get(task_id, doc_id)` 继续保留，语义与 M8 完全一致（E-A5 双通道逐字节相等不回退）；新增工具不修改任何既有工具的参数或返回值。

---

## 3. 一致性需求（P0 核心，只写需求，不写实现）

| 编号 | 需求 | 验收判据 |
| --- | --- | --- |
| C1 | 每个已打开页面有唯一可寻址标识 `page_id`，GUI 显示与 MCP 读取必须指向同一份 `Dom + StyleTree`；禁止 MCP 侧重新下载、重新解析页面另存一份 | 对同一 `page_id` 连读 10 次 `page.snapshot` + `dom.node`，与 GUI 当前标题/正文逐字段一致；源码与运行时均有「不存在第二份页面 DOM」的证据 |
| C2 | 页面对外暴露 `url`（落地地址）、`title`、`revision`（与 `Dom::revision()` 同口径）；导航、刷新、脚本写回 DOM 后 `revision` 必须变化 | 打开 → F5 → 再读，`revision` 严格递增；`url` 与地址栏一致（meta 刷新落地地址口径保持） |
| C3 | 不缓存旧快照：人在 GUI 完成一次导航后，AI 的下一次读取即拿到新 `revision` 的快照，无需重启服务 | 自动化串联 GUI 导航 + MCP 读取，连续 5 轮全部命中新版本，零「读到上一页」 |
| C4 | AI 发起的 `page.open` 必须**新开一个窗口并成为活动窗口**（§7 Q3 已裁定），不打断人原窗口，不得产生只有 AI 能读到的隐藏页面 | `page.open` 后新窗口截图可见该页、人原窗口内容不变；`page.current` 与新窗口标题栏一致 |
| C5 | 新工具全部进方法表走同一 `dispatch`；读工具 `Effect::Read`；令牌仅内存态、TCP 仅回环、无第三方依赖、unsafe 白名单不扩 | 方法表五要素测试全绿；无令牌/缺作用域 → `E_NO_SCOPE`；`Cargo.lock` `source =` 行数与双闭包不变；SAFETY 仍 25/14 |
| C6 | 页面未打开、已关闭、`page_id` 不存在、`revision` 过期时返回明确中文错误，不得返回空快照或伪造节点 | 负例各 1 例：`E_NOT_FOUND` / 过期提示；`isError:true`；不出现空 `title` 冒充成功 |
| C7 | 一期不引入新快照 schema：`page.snapshot` 的键集/键序与 `SCHEMA.md` 完全一致 | `tests/snapshot_schema.rs` 零改全绿；M8 快照双通道逐字节一致回归保持 |

```mermaid
sequenceDiagram
    participant H as 人
    participant G as GUI 窗口
    participant S as 共享页面记录
    participant A as AI/MCP
    H->>G: 地址栏输入 / 点击链接 / F5
    G->>S: 加载并登记（page_id, url, revision, Dom, StyleTree）
    A->>S: page.current / page.snapshot / dom.node
    S-->>A: 同一 Dom 提取的八分组快照 + NodeLocator
    A->>S: page.open(url)
    S->>G: 在人眼前打开同一页面
    Note over S: 两侧 never 各自再解析一份 DOM
```

---

## 4. 需求池

### 4.1 P0 —— 一期必须交付且可验收

| 编号 | 需求 | 验收判据 |
| --- | --- | --- |
| P0-1 | 实现 §3 C1–C7 的一致性需求 | C1–C7 全部通过；QA 用独立向量验证「MCP 读的是 GUI 那份 DOM」 |
| P0-2 | GUI 打开真实网页的路径继续可用（3xx、0 秒 meta 刷新、外链 CSS、中文 GB18030） | E3 落地地址与标题正确；`crates/zhulong/tests/redirect_follow.rs` 全绿 |
| P0-3 | 新增 §2 的 7 个 MCP 工具，方法表 23→30，`tools/list` 自动生成 | 实测 `tools/list` 恰 30 项且与方法表逐项一致；7 个工具各有正例与负例 |
| P0-4 | `page.snapshot` 直接产出 M7 v1 八分组快照，条目带 `NodeLocator` | 字段与 `SCHEMA.md` 双向审计一致；抽查 3 条 `node.path` 能 `resolve_path` 回源节点 |
| P0-5 | `dom.node` / `dom.query` 支持 `node_id`、`path`、标签/id/class/文本查询 | 每类查询正负例各 1；无 CSS 选择器不误报为支持 |
| P0-6 | §5 清单中 E1、E3、E4、E5、E6、E7 六项显示问题收敛，中文可读 | 每项「人看到」与「AI 读到」两列判据按**结构断言**全绿（语义字段/链接数/可见区域）；真实站点不存逐字节 PNG（§7 Q5 已裁定） |
| P0-7 | E9 本地脚本夹具保持可用（脚本写回 DOM 后 AI 读到「脚本写入成功」） | `--engine boa` 日志 0 失败；`page.snapshot.blocks` 含脚本写入文本 |
| P0-8 | 权限与传输沿用 M8：只读工具零副作用、令牌内存态、TCP 回环、异步审批不变 | 作用域矩阵测试全绿；`snapshot.get` 双通道逐字节一致回归保持 |
| P0-9 | 回归守门 | 全量测试 ≥2617 通过 / 0 失败 / 忽略不增；既有 11 张 PNG `git hash-object` 与 HEAD blob 全 SAME；既有 CLI 输出零漂移 |

### 4.2 P1 —— 明确延后，不阻塞一期结项

| 编号 | 需求 | 延后理由 |
| --- | --- | --- |
| P1-1 | URL 页面执行内联脚本（让 `--engine boa` 对公网页面生效） | 涉及脚本进程对共享页面的写回与权限面，先解决同源一致性 |
| P1-2 | `dom.query` 支持 CSS 选择器子集 | 现无选择器引擎，先交付标签/id/class/路径查询满足读取粒度 |
| P1-3 | M7 快照编号持久化与历史步回链（D-29 遗留） | 一期只读当前页，不需要历史版本 |
| P1-4 | `page.screenshot` / 视觉差异工具 | 一期 AI 读取粒度限定语义 + DOM，不含图像 |
| P1-5 | MDN 类重文档站加载耗时优化（E8 实测 75.8 s） | 先修显示错乱；性能需独立基线 |
| P1-6 | 外部脚本 `src` 真实加载、`@import` / 复杂 `@media`、字体回退链自动装配 | 既有登记遗留，非本期验收目标 |
| P1-7 | H07-b 迁移执行框架、H05-b 宿主白名单扩展（M8 遗留） | 与页面读取闭环无关 |

### 4.3 P2 —— 更远期，不在一期完成判定内

| 编号 | 需求 |
| --- | --- |
| P2-1 | M9 云端：节点注册 / Task 迁移 / 分布式调度 |
| P2-2 | MCP 远程传输（HTTP/SSE）与非回环 API 暴露 |
| P2-3 | GPU 合成、硬件加速绘制 |
| P2-4 | 完整 ES 兼容与 Test262 全量、重框架页面流畅 |
| P2-5 | 真标签页与每标签进程隔离 |
| P2-6 | 多用户协作、云端同步、快照跨设备共享 |
| P2-7 | grid 的 `repeat()`/`minmax()`/命名区域/隐式轨道/subgrid 等新 CSS 特性 |

---

## 5. 真实网页验收清单（人 + AI 双视角）

> 全部用 §0.3 的实测命令复现；「期望」是可判定的验收目标，不是当前实况。E8 因 75.8 s 只做功能验证，不计入 P0 六项通过率。
> 按 §7 Q5 裁定：真实站点**只做结构断言**（语义字段、链接数、可见区域），不存逐字节 PNG；按 §7 Q4 裁定：W2/W3 的脚本站只按**静态可见结构**验收。

| 编号 | 目标（类型） | 期望 AI 读到（`page.snapshot` / `dom.query`） | 期望人看到（窗口/截图） | 一期通过判据 |
| --- | --- | --- | --- | --- |
| W1 | `https://example.com`（纯静态英文） | `title="Example Domain"`；`blocks` 含四行说明；`links` 含 `Learn more` 绝对地址 | 标题栏正确；正文四行居中可读；链接可点击 | 与 E1 现有实况一致即通过，作为**结构**不回归基线（不存 PNG） |
| W2 | `https://www.baidu.com/`（中文 + meta 刷新 + 脚本站） | `title="百度一下，你就知道"`；`links` 含新闻/hao123/地图/视频/贴吧；`url` 为落地地址而非初始 https | 标题、导航与页脚中文可读；**搜索框区域不再空白**（至少出现可见输入框轮廓或占位文字） | 标题/落地地址/链接三项与 DOM 一致；静态 DOM 中存在输入框节点且可见区域非空（不存 PNG 基线） |
| W3 | `https://www.sina.com.cn/`（中文门户/脚本驱动） | `title="新浪网"`；`links` 至少含「新闻」「手机新浪网」及 10 条以上首页条目链接 | 顶栏与导航可见；**主体不再大面积空白**，至少有分类标题或新闻列表 | 链接数 ≥10 且能在 `dom.query` 中按标签命中；静态 DOM 中存在分类标题/列表节点（不存 PNG 基线） |
| W4 | E5 新浪财经文章页（新闻正文） | `headings` 含「大模型，更残酷的一仗要来了」；`blocks` 含面包屑与 ≥1 段正文；`links` 含站内导航 | 大字标题完整不拆字；滚动或整篇截图可见正文段落，中文无方框 | 标题与正文在快照和人眼两侧同时出现 |
| W5 | `https://www.runoob.com/html/html-tutorial.html`（中文文档站） | `title` 以 `HTML 教程` 开头；`headings` 含「HTML 教程（HTML5 标准）」；`links` 含左侧目录条目 ≥8 条 | 标题不再拆成「菜/鸟教程」；左右两栏文字不被裁切、不重叠 | 快照标题连续；DOM 文本节点连续且两栏布局区域不重叠（目视核对，不存 PNG） |
| W6 | `https://www.rust-lang.org/zh-CN/`（文档站/外链样式） | `title="Rust 程序设计语言"`；`links` 含安装/学习/实验/工具/团队/赞助/社区/博客；`blocks` 含 ≥1 段正文 | 导航与正文有基本排版（不再纵向堆成一列且内容区全空） | 8 条导航链接全部可读；正文首段可见 |
| W7 | `https://developer.mozilla.org/zh-CN/docs/Web/HTML`（重文档站） | `title` 以 `HTML` 开头；`headings` 含页面主标题与 ≥1 个二级标题；`blocks` 含正文段 | 左侧导航不再叠成黑块；正文标题不叠字 | **功能验证通过即可，耗时不设 P0 门槛**（实测 75.8 s，列 P1-5） |
| W8 | `examples/m6b/js_smoke.html`（本地脚本夹具） | `title="脚本冒烟夹具"`；`blocks` 含「本页含两段内联脚本…」与「脚本写入成功」 | 两段文字清晰可见；脚本写回结果在页面上 | 与 E9 实测一致即通过；证明共享 DOM 包含脚本写回后的节点 |

**固定回归夹具（唯一允许新增的视觉 PNG 基线，§7 Q5 已裁定）**：`examples/index.html`（中文静态首页）、`examples/m2-table.html`（表格）保持逐字节 PNG 基线，用于确认「修真实网站」没有破坏既有渲染（对应 P0-9）；真实站点一律不存 PNG。

---

## 6. 非目标（明确不做）

| 编号 | 本期不做 | 说明 |
| --- | --- | --- |
| N1 | 阅读模式 / 正文重写 / AI 摘要替代页面显示 | 二期硬约束②是修真实网页显示，不是换一种呈现 |
| N2 | 完整 ES 兼容与 Test262 全量 | 沿用 M6B 口径；重框架页面不承诺 |
| N3 | GPU 合成与硬件加速 | 继续软件光栅化 |
| N4 | grid 之外的 CSS 新特性大扩展（`repeat()`/`minmax()`/命名区域/subgrid 等） | 列 P2，不在一期收敛 |
| N5 | M9 云端：节点注册、任务迁移、分布式调度 | 未开工，本期不动 |
| N6 | 多用户协作、云端同步、跨设备会话 | 无服务端形态 |
| N7 | 真标签页与每标签进程隔离 | 现有多窗口（批次 3）保持，不升级为标签体系 |
| N8 | 代理、非回环 MCP/API 暴露、远程 AI 客户端 | 本机回环是既定安全边界（D-32） |
| N9 | 新第三方依赖、扩大 unsafe 白名单 | 双闭包（wasmi ∪ boa）与 SAFETY 25/14 不变 |
| N10 | 国产 OS / CFF 中文字体真机验证与 G11 真实大模型 | 本机无对应环境（R31/N21），不以夹具冒充真机 |

---

## 7. 主理人裁定（已拍板，不再重开）

> 本轮由主理人统一裁定。以下五条为**主理人已裁定、不再重开**的最终口径，架构与验收一律照此执行。

| 编号 | 议题 | 主理人裁定 | 落地要求（已生效） |
| --- | --- | --- | --- |
| Q1 | MCP 是常驻服务还是随用随起 | **裁定①：主理人已裁定、不再重开** | `zhulong-mcp` 保持客户端拉起的 stdio 薄桥，回环连接 GUI 暴露的本地**只读服务**；保留现有 `{"command":"zhulong-mcp"}` 接入配置与同一 `dispatch`，安全边界仍是回环 + 内存令牌。不做 GUI 内嵌 MCP、不做独立常驻桥接进程 |
| Q2 | 多窗口下「当前页」指哪个 | **裁定③：主理人已裁定、不再重开** | `page.list` 在 P0 内提供可枚举性；`page.current` 缺省取最近活动窗口；显式 `page_id` 保证 US-H3 不串页 |
| Q3 | AI 调 `page.open` 时人眼前如何呈现 | **裁定②：主理人已裁定、不再重开** | 新开一个窗口并成为活动窗口，不打断人正在看的页面，满足 C4；不做替换当前窗口、不做后台隐藏页 |
| Q4 | 公网页面内联脚本是否纳入一期 | **裁定②：主理人已裁定、不再重开** | 公网页面内联脚本**不纳入一期**，脚本站按静态可见结构验收（W2/W3 保持静态可见口径）；P1-1 维持延后 |
| Q5 | 真实站点是否存逐字节 PNG 基线 | **主理人修正原推荐：主理人已裁定、不再重开** | 真实站点**不存逐字节 PNG**，改用语义字段/链接数/可见区域等**结构断言**；视觉 PNG 基线只给本地固定夹具（`examples/index.html`、`m2-table.html` 等）；既有 11 张 PNG 仍逐字节零变化。理由：真实网站频繁改版，逐字节 PNG 基线会不断失效、制造假红 |

---

## 8. 完成判定与移交清单

**一期结项条件（全部可验）**

1. §3 C1–C7、§4.1 P0-1～P0-9 全绿；§5 八项中 W1、W2、W4、W5、W6、W8 六项通过（W3 按链接数与静态 DOM 分类节点做结构判定，W7 只做功能验证）。
2. `tools/list` 实测 30 项；7 个新工具各经 MCP 端到端调用，成功与失败回包均符合 §2/§3 C6；MCP 形态为**客户端拉起的 stdio 薄桥 + 回环只读服务**、保留 `{"command":"zhulong-mcp"}` 接入与同一 `dispatch`（§7 Q1 已裁定）；`page.open` 实测**新开窗口并成为活动窗口**、原窗口不变（§7 Q3 已裁定）。
3. 全量 `cargo test --workspace --offline` ≥2617 通过 / 0 失败 / 忽略不增；QA 独立对抗向量另计且 `ROUTE: NoOne`。
4. 既有 11 张 PNG 与新站点结构断言分离，前者逐字节零变化；不新增真实站点 PNG 基线（§7 Q5 已裁定）；CLI 既有子命令输出零漂移。
5. `Cargo.lock` `source =` 行数与双闭包不变；unsafe 白名单 25/14 不变；无新增第三方依赖。

**给架构师的移交重点**

- §7 Q1～Q5 均已由主理人裁定、不再重开：按 stdio 薄桥 + 回环只读服务画共享页面记录与服务边界；`page.list` 可枚举 + 缺省活动窗口；`page.open` 新开窗口；公网脚本不纳入；真实站点只做结构断言。
- 「同一份 DOM」是需求红线；实现可用共享注册表、内核句柄或进程内通道，但不接受「MCP 重新下载再解析」的捷径。
- 快照与 DOM 查询必须直接包 `zl_semantic::extract` 与 `Dom` 既有 API；`SCHEMA.md` 与 23 个既有工具不得改签名。
- 真实网页修复按 §5 逐项列出触及的 CSS/布局/字体边界，避免把 E8 的性能问题混进显示修复批次。
