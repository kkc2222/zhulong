//! 方法表宏与全部方法规格（H01 / E-A4，歧义 D 命名定稿）。
//!
//! `api_methods!` 强制每个方法**五要素齐全**——名称、参数、`scope`、
//! `effect`、`caps`——漏写任何一个键都与宏臂不匹配，**编译失败**（H01 验收）。
//! `api_methods_extend!` 是同形状的扩展表宏：T05 用它追加
//! `netctx.clone / export / import / events` 四个方法，不需要改动基础表。
//!
//! 方法名点分小写（如 `task.create`）；作用域冒分小写（如 `task:create`）；
//! MCP 工具名 = API 方法名（T04 由 `zl-mcp` 从本表生成，不手抄）。

use zl_principal::{ApprovalKind, Capability};

/// 审批种类的区别仅用于 effect；caps 指向 M5 权限矩阵的既有能力。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    /// 只读。
    Read,
    /// 改状态（可能触发既有矩阵的 NeedApproval）。
    Write,
    /// 必须经人确认的敏感动作（D-35 导出确认；T05 的 `netctx.export` 用）。
    Approval(ApprovalKind),
}

/// 一个参数的规格。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParamSpec {
    /// 参数名（snake_case）。
    pub name: &'static str,
    /// 是否必需；缺必需参数 → `E_INVALID_PARAMS`。
    pub required: bool,
    /// 中文一句话说明（E-A4 / MCP inputSchema 文本来源）。
    pub doc: &'static str,
}

/// 参数规格的便捷构造（宏登记里保持行短）。
pub const fn param(name: &'static str, required: bool, doc: &'static str) -> ParamSpec {
    ParamSpec { name, required, doc }
}

/// 一个方法的完整规格；宏强制五要素齐全，漏写编译失败。
#[derive(Debug, Clone)]
pub struct MethodSpec {
    /// 方法名（点分小写）。
    pub name: &'static str,
    /// 中文一句话说明（E-A4、MCP 描述文本来源）。
    pub doc: &'static str,
    /// 必需作用域（冒分小写，如 `task:create`）。
    pub scope: &'static str,
    /// 效果分类。
    pub effect: Effect,
    /// 对应 M5 权限矩阵的能力（可为空，如纯查询自证方法）。
    pub caps: &'static [Capability],
    /// 参数规格（五要素之一；空切片表示无参数）。
    pub params: &'static [ParamSpec],
}

/// 方法表登记宏：编译期拦截漏标（H01 验收）。
///
/// 五个键（`doc / scope / effect / caps / params`）缺一不可：漏写任一键的
/// 登记项与宏臂不匹配，直接编译失败；键序固定，避免两种书写风格并存。
macro_rules! api_methods {
    ( $( $name:literal => {
        doc: $doc:literal,
        scope: $scope:literal,
        effect: $effect:expr,
        caps: $caps:expr,
        params: $params:expr $(,)?
    } ),* $(,)? ) => {
        &[ $( MethodSpec {
            name: $name,
            doc: $doc,
            scope: $scope,
            effect: $effect,
            caps: $caps,
            params: $params,
        } ),* ]
    };
}

/// 扩展表宏（T05 的 `netctx.clone / export / import / events` 用）；
/// 与 `api_methods!` 同臂，保证扩展方法同样受五要素编译期约束。
macro_rules! api_methods_extend {
    ( $( $name:literal => {
        doc: $doc:literal,
        scope: $scope:literal,
        effect: $effect:expr,
        caps: $caps:expr,
        params: $params:expr $(,)?
    } ),* $(,)? ) => {
        &[ $( MethodSpec {
            name: $name,
            doc: $doc,
            scope: $scope,
            effect: $effect,
            caps: $caps,
            params: $params,
        } ),* ]
    };
}

/// 基础方法表（T02 批次：system / task / snapshot / kb / netctx.create|destroy /
/// approval 前段方法，即设计 §5.2 全量表中的 1–18 号与 23 号）。
const BASE_METHODS: &[MethodSpec] = api_methods! {
    "system.whoami" => {
        doc: "返回当前主体的身份与作用域（自证）",
        scope: "auth",
        effect: Effect::Read,
        caps: &[],
        params: &[],
    },
    "task.create" => {
        doc: "创建一个任务",
        scope: "task:create",
        effect: Effect::Write,
        caps: &[Capability::CreateTask],
        params: &[
            param("name", true, "任务名（人看的）"),
            param("mode", false, "运行模式上限：semantic / headless / gui，缺省 semantic"),
            param("priority", false, "优先级整数，数值大者优先，缺省 0"),
        ],
    },
    "task.submit" => {
        doc: "提交任务进入就绪队列",
        scope: "task:submit",
        effect: Effect::Write,
        caps: &[Capability::CreateTask],
        params: &[param("task_id", true, "任务号，形如 T-1 或整数")],
    },
    "task.step" => {
        doc: "为任务执行一步（D-40：能力判定用 StepTask）",
        scope: "task:step",
        effect: Effect::Write,
        caps: &[Capability::StepTask],
        params: &[
            param("task_id", true, "任务号，形如 T-1 或整数"),
            param("steps", false, "步定义数组，缺省执行一次 look 步"),
        ],
    },
    "task.pause" => {
        doc: "暂停一个运行中的任务",
        scope: "task:pause",
        effect: Effect::Write,
        caps: &[Capability::PauseTask],
        params: &[param("task_id", true, "任务号，形如 T-1 或整数")],
    },
    "task.resume" => {
        doc: "恢复一个已暂停的任务",
        scope: "task:resume",
        effect: Effect::Write,
        caps: &[Capability::ResumeTask],
        params: &[param("task_id", true, "任务号，形如 T-1 或整数")],
    },
    "task.cancel" => {
        doc: "取消任务",
        scope: "task:cancel",
        effect: Effect::Write,
        caps: &[Capability::CancelTask],
        params: &[param("task_id", true, "任务号，形如 T-1 或整数")],
    },
    "task.get" => {
        doc: "查询一个任务的当前信息",
        scope: "task:read",
        effect: Effect::Read,
        caps: &[],
        params: &[param("task_id", true, "任务号，形如 T-1 或整数")],
    },
    "task.list" => {
        doc: "按条件列出任务摘要",
        scope: "task:read",
        effect: Effect::Read,
        caps: &[],
        params: &[
            param("name", false, "只看名字包含这段文字的任务"),
            param("principal", false, "只看某个主体的任务（主体号）"),
        ],
    },
    "task.export" => {
        doc: "导出任务的 manifest（逐字节确定）",
        scope: "task:read",
        effect: Effect::Read,
        caps: &[],
        params: &[param("task_id", true, "任务号，形如 T-1 或整数")],
    },
    "snapshot.get" => {
        doc: "读取某任务某文档的最新语义快照",
        scope: "snapshot:read",
        effect: Effect::Read,
        caps: &[Capability::ReadSnapshot],
        params: &[
            param("task_id", true, "任务号，形如 T-1 或整数"),
            param("doc_id", false, "文档号；缺省取任务的第一份文档"),
        ],
    },
    "kb.query" => {
        doc: "查询语义知识库记录（T05 接线）",
        scope: "kb:read",
        effect: Effect::Read,
        caps: &[Capability::KbRead],
        params: &[
            param("namespace", true, "知识库命名空间"),
            param("schema", false, "按 schema 名过滤"),
            param("limit", false, "最多返回的记录数"),
        ],
    },
    "kb.insert" => {
        doc: "向知识库写入记录（T05 接线）",
        scope: "kb:write",
        effect: Effect::Write,
        caps: &[Capability::KbWrite],
        params: &[
            param("namespace", true, "知识库命名空间"),
            param("schema", true, "记录的 schema 名"),
            param("fields", true, "记录字段对象"),
        ],
    },
    "kb.update" => {
        doc: "更新知识库记录（T05 接线）",
        scope: "kb:write",
        effect: Effect::Write,
        caps: &[Capability::KbWrite],
        params: &[
            param("namespace", true, "知识库命名空间"),
            param("record_id", true, "记录号"),
            param("fields", true, "补丁字段对象"),
        ],
    },
    "kb.delete" => {
        doc: "删除知识库记录（T05 接线）",
        scope: "kb:write",
        effect: Effect::Write,
        caps: &[Capability::KbWrite],
        params: &[
            param("namespace", true, "知识库命名空间"),
            param("record_id", true, "记录号"),
        ],
    },
    "kb.export" => {
        doc: "全量导出知识库（T05 接线）",
        scope: "kb:read",
        effect: Effect::Read,
        caps: &[Capability::KbRead],
        params: &[param("namespace", true, "知识库命名空间")],
    },
    "netctx.create" => {
        doc: "创建一个网络上下文",
        scope: "netctx:create",
        effect: Effect::Write,
        caps: &[Capability::CreateContext],
        params: &[param("name", false, "上下文名；缺省按主体自动命名")],
    },
    "netctx.destroy" => {
        doc: "销毁一个网络上下文（清空存储、留墓碑、id 不复用）",
        scope: "netctx:destroy",
        effect: Effect::Write,
        caps: &[Capability::DestroyContext],
        params: &[param("context_id", true, "上下文号")],
    },
    "approval.list" => {
        doc: "列出审批记录与待裁决审批（E-A6 轮询入口）",
        scope: "approval:read",
        effect: Effect::Read,
        caps: &[],
        params: &[param("task_id", false, "只看某个任务的审批；缺省看全部")],
    },
};

/// 扩展方法表（T05 批次：设计 §5.2 全量表中的 19–22 号）。
const EXTENDED_METHODS: &[MethodSpec] = api_methods_extend! {
    "netctx.clone" => {
        doc: "克隆一个网络上下文（Cookie 连同分区键一并复制，N-A4）",
        scope: "netctx:create",
        effect: Effect::Write,
        caps: &[Capability::CreateContext],
        params: &[
            param("context_id", true, "要克隆的上下文号"),
            param("name", true, "新上下文名（同主体内唯一）"),
        ],
    },
    "netctx.export" => {
        doc: "导出一个网络上下文为 JSON（D-35：必经人确认后执行）",
        scope: "netctx:export",
        effect: Effect::Approval(ApprovalKind::ExportNetworkContext),
        caps: &[],
        params: &[
            param("context_id", true, "要导出的上下文号"),
            param("task_id", true, "审批锚点任务号（导出动作挂在它的审批日志上）"),
        ],
    },
    "netctx.import" => {
        doc: "从导出的 JSON 导入一个新网络上下文",
        scope: "netctx:create",
        effect: Effect::Write,
        caps: &[Capability::CreateContext],
        params: &[
            param("data", true, "netctx.export 导出的 JSON 对象（或其字符串形式）"),
            param("name", false, "新上下文名；缺省为「原名-导入」"),
        ],
    },
    "netctx.events" => {
        doc: "读取网络上下文的事件日志（JSON Lines，N-A4）",
        scope: "netctx:read",
        effect: Effect::Read,
        caps: &[],
        params: &[
            param("context_id", true, "上下文号"),
            param("out", false, "落盘路径；缺省写到数据根的 exports/netctx/ 目录"),
        ],
    },
};

/// 一期新增的页面 / DOM 方法表（D-210：追加到 `api_methods_extend!`，不动既有表）。
///
/// 作用域按主理人裁定 U-02 复用既有 16 项：6 个读工具 `snapshot:read`，
/// `page.open` `task:create + CreateTask`；专用 `page:read`/`page:open` 列 P1。
const PAGE_METHODS: &[MethodSpec] = api_methods_extend! {
    "page.list" => {
        doc: "列出当前已打开的页面（未关窗）",
        scope: "snapshot:read",
        effect: Effect::Read,
        caps: &[],
        params: &[],
    },
    "page.current" => {
        doc: "读取当前活动页；显式 page_id 时读取指定页面",
        scope: "snapshot:read",
        effect: Effect::Read,
        caps: &[],
        params: &[param("page_id", false, "页面号；缺省取最近活动窗口的页面")],
    },
    "page.snapshot" => {
        doc: "从共享页即时提取语义快照（九分组，不缓存）",
        scope: "snapshot:read",
        effect: Effect::Read,
        caps: &[Capability::ReadSnapshot],
        params: &[
            param("page_id", false, "页面号；缺省取当前页"),
            param("include_hidden", false, "是否把隐藏节点也计入正文，缺省 false"),
        ],
    },
    "page.links" => {
        doc: "读取页面链接分组，可按同源过滤",
        scope: "snapshot:read",
        effect: Effect::Read,
        caps: &[],
        params: &[
            param("page_id", false, "页面号；缺省取当前页"),
            param("same_origin_only", false, "只返回同源链接，缺省 false"),
        ],
    },
    "dom.node" => {
        doc: "按节点号或路径读取 DOM 节点与回链信息",
        scope: "snapshot:read",
        effect: Effect::Read,
        caps: &[],
        params: &[
            param("page_id", false, "页面号；缺省取当前页"),
            param("node_id", false, "arena 节点号；与 path 必须恰好给一个"),
            param("path", false, "元素路径数组，每项含 tag 与 index"),
            param("include_children", false, "是否附带直接子节点摘要，缺省 true"),
        ],
    },
    "dom.query" => {
        doc: "按标签、id、class 或文本查询 DOM（不支持 CSS 选择器）",
        scope: "snapshot:read",
        effect: Effect::Read,
        caps: &[],
        params: &[
            param("page_id", false, "页面号；缺省取当前页"),
            param("tag", false, "按标签名过滤"),
            param("id", false, "按 id 属性过滤"),
            param("class", false, "按 class 过滤"),
            param("text_contains", false, "按节点文本包含过滤"),
            param("limit", false, "最多返回条数，缺省 200"),
        ],
    },
    "page.open" => {
        doc: "加载网址并新开一个窗口成为活动页（不打断人当前页）",
        scope: "task:create",
        effect: Effect::Write,
        caps: &[Capability::CreateTask],
        params: &[param("url", true, "要打开的网址；本工具没有 mode 参数")],
    },
};

/// 全部方法规格（基础表 + 扩展表 + 一期页面表）。
pub fn methods() -> Vec<MethodSpec> {
    BASE_METHODS
        .iter()
        .chain(EXTENDED_METHODS.iter())
        .chain(PAGE_METHODS.iter())
        .cloned()
        .collect()
}

/// 按名称查方法规格。
pub fn lookup_method(name: &str) -> Option<MethodSpec> {
    methods().into_iter().find(|spec| spec.name == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 方法表登记齐全且五要素无空缺() {
        let specs = methods();
        // 既有基础表 19 个 + 扩展表 4 个 + 一期页面表 7 个 = 30。
        assert_eq!(specs.len(), 30, "实际方法：{:?}", specs.iter().map(|s| s.name).collect::<Vec<_>>());
        for spec in &specs {
            assert!(!spec.name.is_empty());
            assert!(!spec.doc.is_empty(), "{} 的 doc 不能为空", spec.name);
            assert!(!spec.scope.is_empty(), "{} 的 scope 不能为空", spec.name);
            for param in spec.params {
                assert!(!param.name.is_empty());
                assert!(!param.doc.is_empty());
            }
        }
    }

    #[test]
    fn 方法名点分小写且作用域冒分小写() {
        for spec in methods() {
            assert!(
                spec.name.chars().all(|c| c.is_ascii_lowercase() || c == '.' || c.is_ascii_digit()),
                "方法名必须点分小写：{}",
                spec.name
            );
            assert!(
                spec.name.contains('.') && !spec.name.starts_with('.'),
                "方法名必须带命名空间点：{}",
                spec.name
            );
            assert!(
                spec.scope.chars().all(|c| c.is_ascii_lowercase() || c == ':' || c.is_ascii_digit()),
                "作用域必须冒分小写：{}",
                spec.scope
            );
        }
    }

    #[test]
    fn 作用域都在已知清单内() {
        for spec in methods() {
            assert!(
                zl_principal::KNOWN_SCOPES.contains(&spec.scope),
                "{} 的作用域 {} 不在签发清单里",
                spec.name,
                spec.scope
            );
        }
    }

    #[test]
    fn 查表命中与未命中() {
        assert!(lookup_method("task.create").is_some());
        assert!(lookup_method("kb.query").is_some());
        assert!(lookup_method("netctx.clone").is_some(), "clone 属 T05 扩展表");
        assert!(lookup_method("netctx.export").is_some(), "export 属 T05 扩展表");
        assert!(lookup_method("netctx.import").is_some(), "import 属 T05 扩展表");
        assert!(lookup_method("netctx.events").is_some(), "events 属 T05 扩展表");
        assert!(lookup_method("kb.migrate").is_none(), "D-36：方法表里没有任何 migrate 方法");
        assert!(lookup_method("不存在的方法").is_none());
    }

    #[test]
    fn 步任务方法映射到_d40_新能力() {
        let spec = lookup_method("task.step").expect("task.step 应当在表里");
        assert_eq!(spec.caps, &[Capability::StepTask]);
        assert_eq!(spec.scope, "task:step");
    }
}
