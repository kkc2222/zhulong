//! 烛龙浏览器内核 —— Wasm 语义提取器宿主（H05，D-30 / D-33 / D-34 / D-41）。
//!
//! 本 crate 用 `wasmi`（全仓唯一第三方依赖，D-37）解释执行预编译的 `.wasm`
//! 语义提取组件：`extract(dom_json) -> records_json`。宿主职责有三：
//!
//! 1. **白名单（D-33）**：可导入的宿主函数首版仅只读时钟
//!    `zhulong_clock_ms() -> i64`（见 [`host`]），未注册导入在加载期即拒绝
//!    （E-A2 反例），且导入面无任何 zl-kb 入口（依赖闭包保证）。
//! 2. **两级计量（D-34）**：组件级用 wasmi fuel（每条指令近似 1 fuel）+
//!    `StoreLimits` 线性内存上限，超限 → trap → 本次提取失败（任务不必然
//!    失败）；读数见 [`meter::WasmMeter`]，由内核桥接层折算进 `Task.usage`
//!    走步边界 `QuotaGuard::checkpoint`（Task 级）。
//! 3. **组件契约（§5.6）**：必需导出 `memory` / `alloc(len) -> ptr` /
//!    `extract(in_ptr, in_len) -> 输出定位`，全部为 UTF-8 JSON 经线性内存、
//!    长度对齐。多值返回形态见 [`component`] 的 ABI 说明。

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod component;
pub mod host;
pub mod meter;

use std::fmt;

use zl_task::extractor::ExtractorBinding;

pub use self::meter::{WasmLimits, WasmMeter, WasmUsage};

/// 提取器错误（全部为中文可读文案，供时间线事件与 API 错误复用）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExtractorError {
    /// 预编译组件字节读取失败（路径不存在 / 无权限）。
    Load(String),
    /// 组件编译或验证失败（不是合法 wasm）。
    InvalidWasm(String),
    /// 组件声明了白名单之外的导入（E-A2 反例；加载期即拒绝）。
    DeniedImport {
        /// 被拒的导入模块名。
        module: String,
        /// 被拒的导入项名。
        name: String,
    },
    /// 缺少必需导出（`memory` / `alloc` / `extract`）。
    MissingExport(&'static str),
    /// 导出面签名与组件契约不符（含含 `start` 段的组件）。
    InvalidAbi(String),
    /// 组件级计量超限（fuel 耗尽 / 线性内存超限，D-34 组件级）。
    Limit(String),
    /// 执行期 trap（越界访问等非计量类失败）。
    Trap(String),
    /// 输出缓冲读取失败（越界 / 非 UTF-8）。
    BadOutput(String),
}

impl fmt::Display for ExtractorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ExtractorError::Load(detail) => write!(f, "读取 wasm 组件失败：{detail}"),
            ExtractorError::InvalidWasm(detail) => write!(f, "wasm 组件编译或验证失败：{detail}"),
            ExtractorError::DeniedImport { module, name } => {
                write!(f, "组件导入了白名单之外的宿主接口（{module}/{name}），拒绝挂载")
            }
            ExtractorError::MissingExport(name) => {
                write!(f, "组件缺少必需导出「{name}」")
            }
            ExtractorError::InvalidAbi(detail) => write!(f, "组件导出面不符合契约：{detail}"),
            ExtractorError::Limit(reason) => write!(f, "组件级计量超限（{reason}），本次提取失败"),
            ExtractorError::Trap(detail) => write!(f, "组件执行 trap：{detail}"),
            ExtractorError::BadOutput(detail) => write!(f, "提取输出缓冲无效：{detail}"),
        }
    }
}

impl std::error::Error for ExtractorError {}

/// Wasm 语义提取器（设计 §5.6 的 `WasmExtractor`）。
///
/// `load` 一次、可多次 `extract`：每次提取都使用全新的 Store（fuel 预算
/// 与内存上限独立重置，D-34 组件级口径），计量读数取最近一次提取。
pub struct WasmExtractor {
    /// 内部组件（引擎 + 已验证模块 + 契约形态）。
    inner: component::Component,
    /// 最近一次提取的计量读数（E-A3）。
    last_usage: WasmUsage,
}

impl WasmExtractor {
    /// 加载并校验组件（导出面核对、导入面仅白名单，D-33）。
    ///
    /// 时钟默认取冻结值 0（恒定、可复现）；内核注入真实/冻结时钟用
    /// [`WasmExtractor::with_clock`]（D-33）。
    ///
    /// # 错误
    /// 字节读取失败 / 编译验证失败 / 白名单外导入（E-A2）/ 导出契约不符。
    pub fn load(
        spec: &ExtractorBinding,
        limits: WasmLimits,
    ) -> Result<WasmExtractor, ExtractorError> {
        let inner = component::Component::new(spec, limits, component::Component::frozen_clock())?;
        Ok(WasmExtractor { inner, last_usage: WasmUsage::default() })
    }

    /// 注入内核时钟（白名单只读时钟的取值来源；冻结时钟下测试可复现，D-33）。
    pub fn with_clock(mut self, clock: component::ClockFn) -> WasmExtractor {
        self.inner.set_clock(clock);
        self
    }

    /// 一次提取：`dom_json` 进、`records_json` 出（§5.6 组件契约）。
    ///
    /// 白名单宿主接口（只读时钟）在组件运行期间可用；fuel / 内存超限
    /// → trap → [`ExtractorError::Limit`]（D-34 组件级，任务不必然失败）。
    pub fn extract(&mut self, dom_json: &str) -> Result<String, ExtractorError> {
        // 失败也更新：fuel 烧干 / 输出校验失败的 trap 前读数必须留给桥接层，
        // 否则 wasm_meter 事件只能记 0（设计 §5.10「超限项 + 消耗值」）。
        let (result, usage) = self.inner.run(dom_json);
        self.last_usage = usage;
        result
    }

    /// 最近一次提取的计量读数（fuel 消耗、线性内存峰值），供 Task 级折算（E-A3）。
    /// 提取失败时返回 trap 前 last-known 读数，而非默认零值。
    pub fn usage(&self) -> WasmUsage {
        self.last_usage
    }

    /// 组件挂载规格（供桥接层写时间线事件时引用组件名与版本）。
    pub fn binding(&self) -> &ExtractorBinding {
        self.inner.binding()
    }
}
