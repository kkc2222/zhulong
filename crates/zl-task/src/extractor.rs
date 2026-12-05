//! 提取器挂载规格（H05/E-A1）。
//!
//! `ExtractorBinding` 定义在 `zl-task`（`TaskId` / `DocId` 所在层），随任务
//! 持久；其解释执行方在 `zl-wasm`（依赖方向：`zl-wasm → zl-task`，无环）。

/// 语义提取器挂载规格（H05）。
///
/// 任务在语义步末尾若携带本规格，内核桥接层（`zl-kernel::wasm_bridge`）会
/// 加载对应预编译组件执行一次提取，并把输出并入任务 `extras`：
/// `Source.extractor = "wasm:<name>"`、`extractor_version = version`（E-A1）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractorBinding {
    /// 组件名（人看的短名，也是 `Source.extractor = "wasm:<名>"` 里的名）。
    pub name: String,
    /// 组件版本（与 KB schema 同名不同版冲突时按 H07 拒绝挂载）。
    pub version: String,
    /// 预编译 `.wasm` 字节路径（D-41：夹具字节入库，只读加载，构建期不重编译）。
    pub wasm_path: String,
    /// 输出记录所属的 KB schema 名（K-A5：schema 校验随挂载随附）。
    pub schema_name: String,
}
