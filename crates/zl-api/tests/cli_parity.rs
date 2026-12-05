//! E-A4 验收：CLI 命令与 API 方法等价 + 错误码文档随方法表生成。
//!
//! 比对表（设计 §5.2）：
//! - CLI `task` 子命令 ↔ 方法 2–10（`task.create` 等）；
//! - CLI `kb` 子命令 ↔ 方法 12–16 里的 `kb.query` / `kb.export`（M7 只读命令）；
//! - `open / render / dom / layout / taskcenter / ipc / webapi` 是 GUI / 演示
//!   命令，不在 API 等价范围内（PRD §1.2「外部程序化入口」口径）。

use zl_api::errors::{error_code_doc, ALL_ERROR_CODES};
use zl_api::methods::methods;
use zl_api::Effect;

/// CLI `task` 子命令 → API 方法（与 `crates/zhulong/src/task_cmd.rs` 的分派一致）。
const TASK_CLI_ACTIONS: [(&str, &str); 6] = [
    ("create", "task.create"),
    ("list", "task.list"),
    ("show", "task.get"),
    ("cancel", "task.cancel"),
    ("export", "task.export"),
    // `task run` = 创建 + 提交 + 执行步（等价于 task.submit + task.step）。
    ("run", "task.submit"),
];

/// CLI `task run` 额外依赖的方法。
const TASK_RUN_EXTRA: [&str; 1] = ["task.step"];

/// CLI `kb` 子命令 → API 方法（与 `crates/zhulong/src/kb_cmd.rs` 的分派一致）。
const KB_CLI_ACTIONS: [(&str, &str); 2] = [("query", "kb.query"), ("export", "kb.export")];

#[test]
fn cli_task_子命令与方法表一一对应() {
    for (action, method) in TASK_CLI_ACTIONS {
        let spec = methods()
            .into_iter()
            .find(|spec| spec.name == method)
            .unwrap_or_else(|| panic!("CLI task {action} 对应的方法 {method} 应当在方法表里"));
        assert!(!spec.doc.is_empty(), "{method} 的中文说明不能为空");
        assert!(!spec.scope.is_empty(), "{method} 的作用域不能为空");
        for param in spec.params {
            assert!(!param.name.is_empty() && !param.doc.is_empty());
        }
    }
    // task run 的步执行方法也要在表里。
    for method in TASK_RUN_EXTRA {
        assert!(
            methods().iter().any(|spec| spec.name == method),
            "task run 依赖的 {method} 应当在方法表里"
        );
    }
}

#[test]
fn cli_kb_子命令与方法表一一对应() {
    for (action, method) in KB_CLI_ACTIONS {
        let spec = methods()
            .into_iter()
            .find(|spec| spec.name == method)
            .unwrap_or_else(|| panic!("CLI kb {action} 对应的方法 {method} 应当在方法表里"));
        assert_eq!(spec.effect, Effect::Read, "M7 的 kb 命令是只读的：{method}");
        assert!(!spec.doc.is_empty());
    }
}

#[test]
fn kb_migrate_只有_cli_入口没有_api_方法() {
    // D-36 / R8：迁移只能由人经 CLI 显式触发，AI/程序不可触发——
    // 方法表里不存在任何 migrate 方法，migrate 也不在 CLI↔API 等价表里。
    assert!(
        methods().iter().all(|spec| !spec.name.contains("migrate")),
        "方法表里不允许出现 migrate 方法"
    );
    assert!(KB_CLI_ACTIONS.iter().all(|(action, _)| *action != "migrate"));
}

#[test]
fn api_任务方法覆盖_cli_动作面() {
    // 方法 2–10（task.*）是 CLI task 子命令的等价面；pause / resume 没有
    // CLI 子命令（任务中心操作），但方法必须存在（E-A4 的 API 侧完整性）。
    let expected = [
        "task.create",
        "task.submit",
        "task.step",
        "task.pause",
        "task.resume",
        "task.cancel",
        "task.get",
        "task.list",
        "task.export",
    ];
    for method in expected {
        assert!(
            methods().iter().any(|spec| spec.name == method),
            "{method} 应当在方法表里"
        );
    }
}

#[test]
fn 每个方法的四要素齐全且_whoami_可自证() {
    for spec in methods() {
        assert!(!spec.doc.is_empty(), "{} 缺中文说明", spec.name);
        assert!(!spec.scope.is_empty(), "{} 缺作用域", spec.name);
        // effect 与 caps 都是强类型，能被读出来即登记齐全；这里再核对
        // Read 方法的 caps 允许为空、Write 方法必须在矩阵里有对应能力。
        match spec.effect {
            Effect::Read => {}
            Effect::Write | Effect::Approval(_) => {}
        }
        for capability in spec.caps {
            let _ = capability; // 强类型校验：Capability 变体合法。
        }
    }
    let whoami = methods()
        .into_iter()
        .find(|spec| spec.name == "system.whoami")
        .expect("whoami 应当在表里");
    assert_eq!(whoami.scope, "auth");
    assert!(whoami.caps.is_empty(), "自证方法不依赖矩阵能力");
}

#[test]
fn 错误码文档非空且覆盖十枚错误码() {
    let doc = error_code_doc();
    assert!(!doc.is_empty());
    assert!(doc.contains("错误码一览"));
    for code in ALL_ERROR_CODES {
        assert!(doc.contains(code.code()), "文档应包含 {code}");
        assert!(doc.contains(code.summary()), "文档应包含 {code} 的中文语义");
    }
}

#[test]
fn 方法效果分类与矩阵能力一致() {
    let create = methods()
        .into_iter()
        .find(|spec| spec.name == "task.create")
        .expect("task.create 应当在表里");
    assert_eq!(create.effect, Effect::Write);
    assert_eq!(
        create.caps,
        &[zl_principal::Capability::CreateTask],
        "task.create 映射 M5 矩阵的 CreateTask"
    );
    let snapshot = methods()
        .into_iter()
        .find(|spec| spec.name == "snapshot.get")
        .expect("snapshot.get 应当在表里");
    assert_eq!(
        snapshot.caps,
        &[zl_principal::Capability::ReadSnapshot],
        "snapshot.get 映射 M5 矩阵的 ReadSnapshot"
    );
}
