//! wasmi 组件装载与执行（H05 的解释执行方）。
//!
//! ## 组件契约（§5.6，D-42 修订后）与 ABI 形态
//!
//! 必需导出：`memory`、`alloc(len: i32) -> i32`（供宿主写输入缓冲）、
//! `extract(in_ptr: i32, in_len: i32) -> i64`。
//!
//! 返回值是**单 i64 打包**（裁定 D-42）：高 32 位 = 输出指针、低 32 位 =
//! 输出长度，即 `(out_ptr << 32) | out_len`（两值均按 u32 语义解释）。
//! 修订依据（工程师 T04 实证）：wasm32-unknown-unknown 稳定工具链下
//! `extern "C" fn extract(i32,i32) -> (i32,i32)` 被 rustc 降级为 sret 隐藏
//! 指针约定（rust-lang/rust#90130 未落地稳定版），原「多值返回」设计与
//! D-41「rustc 一次性编译夹具」无法同时满足。宿主读输出前做越界校验
//! （§5.6）。

use std::sync::Arc;
use std::time::Instant;

use wasmi::core::TrapCode;
use wasmi::{Caller, Config, Engine, Linker, Module, Store, StoreLimits, StoreLimitsBuilder};

use crate::host::{HostWhitelist, CLOCK_FUNC, CLOCK_MODULE};
use crate::meter::{WasmLimits, WasmUsage};
use crate::ExtractorError;
use zl_task::extractor::ExtractorBinding;

/// 内核注入时钟：返回当前「毫秒」读数（冻结时钟下恒定，D-33）。
pub type ClockFn = Arc<dyn Fn() -> i64 + Send + Sync>;

/// D-42 输出定位打包：`(out_ptr << 32) | out_len`（两值均按 u32 语义解释）。
///
/// 这是宿主与组件之间**显式稳定的 ABI 约定**（不依赖 rustc 对元组返回的
/// 内部 sret 形态）；组件侧用同一公式打包，宿主侧用 [`unpack_output`] 解包。
pub fn pack_output(out_ptr: u32, out_len: u32) -> i64 {
    (((out_ptr as u64) << 32) | (out_len as u64)) as i64
}

/// D-42 输出定位解包：见 [`pack_output`]。
pub fn unpack_output(packed: i64) -> (u32, u32) {
    let packed = packed as u64;
    ((packed >> 32) as u32, packed as u32)
}

/// 实例化期 `Store` 数据：资源限制器（D-34 组件级内存上限）。
struct StoreData {
    /// 每次提取独立构建的线性内存 / 实例限额。
    limits: StoreLimits,
}

/// 已通过加载期校验的 wasm 组件（引擎 + 模块 + 契约形态）。
pub(crate) struct Component {
    /// wasmi 引擎（fuel 计量开启，D-34）。
    engine: Engine,
    /// 已验证模块（导入面已核对白名单、导出面已核对契约）。
    module: Module,
    /// 挂载规格（组件名 / 版本 / schema 名，供桥接层写事件）。
    binding: ExtractorBinding,
    /// 组件级限额（D-34）。
    limits: WasmLimits,
    /// 内核注入时钟（D-33）。
    clock: ClockFn,
}

impl Component {
    /// 加载、验证并校验组件契约（导入面白名单 + 导出面签名）。
    pub fn new(
        spec: &ExtractorBinding,
        limits: WasmLimits,
        clock: ClockFn,
    ) -> Result<Component, ExtractorError> {
        let bytes = std::fs::read(&spec.wasm_path).map_err(|error| {
            ExtractorError::Load(format!("{}：{error}", spec.wasm_path))
        })?;
        let mut config = Config::default();
        // D-34 组件级：fuel 计量是防死循环的守门手段（每条指令近似 1 fuel）。
        config.consume_fuel(true);
        let engine = Engine::new(&config);
        let module = Module::new(&engine, &bytes)
            .map_err(|error| ExtractorError::InvalidWasm(format!("{error}")))?;

        // E-A2：导入面逐一核对白名单；未注册导入 → 加载期即拒绝。
        // Linker 只定义白名单项，双重保证（§5.6）。
        for import in module.imports() {
            HostWhitelist::check_import(import.module(), import.name()).map_err(|denied| {
                ExtractorError::DeniedImport { module: denied.module, name: denied.name }
            })?;
        }

        // 导出面核对：memory / alloc / extract，一个都不能少、签名必须对。
        let mut memory_seen = false;
        let mut alloc_params: Option<usize> = None;
        let mut alloc_results: Option<usize> = None;
        let mut extract_params: Option<usize> = None;
        let mut extract_results: Option<usize> = None;
        for export in module.exports() {
            match export.name() {
                "memory" => {
                    if !matches!(export.ty(), wasmi::ExternType::Memory(_)) {
                        return Err(ExtractorError::InvalidAbi(
                            "导出「memory」必须是线性内存".to_string(),
                        ));
                    }
                    memory_seen = true;
                }
                "alloc" => {
                    let wasmi::ExternType::Func(func) = export.ty() else {
                        return Err(ExtractorError::InvalidAbi(
                            "导出「alloc」必须是函数".to_string(),
                        ));
                    };
                    alloc_params = Some(func.params().len());
                    alloc_results = Some(func.results().len());
                }
                "extract" => {
                    let wasmi::ExternType::Func(func) = export.ty() else {
                        return Err(ExtractorError::InvalidAbi(
                            "导出「extract」必须是函数".to_string(),
                        ));
                    };
                    extract_params = Some(func.params().len());
                    extract_results = Some(func.results().len());
                }
                _ => {}
            }
        }
        if !memory_seen {
            return Err(ExtractorError::MissingExport("memory"));
        }
        let (alloc_params, alloc_results) = match (alloc_params, alloc_results) {
            (Some(p), Some(r)) => (p, r),
            _ => return Err(ExtractorError::MissingExport("alloc")),
        };
        if (alloc_params, alloc_results) != (1, 1) {
            return Err(ExtractorError::InvalidAbi(
                "导出「alloc」的签名不符（应为 alloc(len: i32) -> i32）".to_string(),
            ));
        }
        let (extract_params, extract_results) = match (extract_params, extract_results) {
            (Some(p), Some(r)) => (p, r),
            _ => return Err(ExtractorError::MissingExport("extract")),
        };
        if (extract_params, extract_results) != (2, 1) {
            return Err(ExtractorError::InvalidAbi(
                "导出「extract」的签名不符（应为 \
                 extract(in_ptr: i32, in_len: i32) -> i64，D-42 单 i64 打包返回）"
                    .to_string(),
            ));
        }

        Ok(Component { engine, module, binding: spec.clone(), limits, clock })
    }

    /// 冻结时钟（恒 0）：缺省注入源，保证无内核时钟时提取也可复现（D-33）。
    pub fn frozen_clock() -> ClockFn {
        Arc::new(|| 0)
    }

    /// 更换内核注入时钟（D-33）。
    pub fn set_clock(&mut self, clock: ClockFn) {
        self.clock = clock;
    }

    /// 挂载规格（组件名 / 版本 / schema 名）。
    pub fn binding(&self) -> &ExtractorBinding {
        &self.binding
    }

    /// 一次提取：`dom_json` 进、`records_json` 出；返回输出与组件级计量读数。
    ///
    /// 每次提取使用全新 `Store`：fuel 预算与内存上限独立重置（D-34 组件级）。
    /// **返回值恒带 `WasmUsage`**：失败路径也带回 trap 前 last-known fuel 读数，
    /// 供桥接层写 `wasm_meter` 事件的「超限项 + 消耗值」（设计 §5.10）。
    pub fn run(&self, dom_json: &str) -> (Result<String, ExtractorError>, WasmUsage) {
        let start = Instant::now();
        let mut store = Store::new(
            &self.engine,
            StoreData {
                limits: StoreLimitsBuilder::new()
                    .memory_size(self.limits.memory_limit_bytes as usize)
                    .memories(1)
                    .instances(1)
                    // 内存增长超限直接 trap（D-34 组件级），而非返回 -1。
                    .trap_on_grow_failure(true)
                    .build(),
            },
        );
        store.limiter(|data: &mut StoreData| &mut data.limits);
        let (result, memory_bytes) = match store.set_fuel(self.limits.fuel_limit) {
            Err(error) => (
                Err(ExtractorError::Limit(format!("fuel 预算设置失败：{error}"))),
                0u64,
            ),
            Ok(()) => self.execute(&mut store, dom_json),
        };

        // trap 前盘点：OutOfFuel 时 remaining 通常为 0，消耗即等于整份预算；
        // 非 fuel 类失败同样带回已烧掉的量，绝不再返回 0 冒充「没有消耗」。
        let fuel_consumed = store
            .get_fuel()
            .map(|remaining| self.limits.fuel_limit.saturating_sub(remaining))
            .unwrap_or(self.limits.fuel_limit);
        let usage = WasmUsage { fuel_consumed, memory_bytes };
        let _ = start; // 墙钟由桥接层用线程 CPU 口径注入（诚实标注见 meter.rs）
        (result, usage)
    }

    /// 在已设好 fuel 的 `Store` 内执行完整调用链；恒返回内存读数（失败亦返回当前峰值）。
    fn execute(
        &self,
        store: &mut Store<StoreData>,
        dom_json: &str,
    ) -> (Result<String, ExtractorError>, u64) {
        let mut memory_bytes = 0u64;
        let outcome = (|| -> Result<String, ExtractorError> {
            // Linker 只定义白名单项（§5.6）：加载期已核对 + 实例化期兜底。
            let mut linker: Linker<StoreData> = Linker::new(&self.engine);
            let clock = self.clock.clone();
            linker
                .func_wrap(CLOCK_MODULE, CLOCK_FUNC, move |_caller: Caller<'_, StoreData>| -> i64 {
                    clock()
                })
                .map_err(|error| {
                    ExtractorError::InvalidAbi(format!("白名单宿主接口定义失败：{error}"))
                })?;

            let pre = linker
                .instantiate(&mut *store, &self.module)
                .map_err(|error| ExtractorError::Trap(format!("组件实例化失败：{error}")))?;
            // 含 start 段的组件拒绝实例化（宿主不执行未经契约声明的入口）。
            let instance = pre.ensure_no_start(&mut *store).map_err(|error| {
                ExtractorError::InvalidAbi(format!("组件含 start 段，拒绝实例化：{error}"))
            })?;

            let memory = instance
                .get_memory(&*store, "memory")
                .ok_or(ExtractorError::MissingExport("memory"))?;
            memory_bytes = memory.data(&*store).len() as u64;
            let alloc = instance
                .get_typed_func::<i32, i32>(&*store, "alloc")
                .map_err(|_| {
                    ExtractorError::InvalidAbi(
                        "导出「alloc」的签名不符（应为 alloc(len: i32) -> i32）".to_string(),
                    )
                })?;

            // 写输入缓冲：alloc → 拷入（§5.6）。
            let input = dom_json.as_bytes();
            let in_ptr = self.map_call_error(
                alloc.call(&mut *store, input.len() as i32),
                "alloc",
            )?;
            if in_ptr < 0 {
                return Err(ExtractorError::BadOutput(format!(
                    "组件 alloc 返回了负地址（{in_ptr}）"
                )));
            }
            memory
                .write(&mut *store, in_ptr as usize, input)
                .map_err(|error| ExtractorError::BadOutput(format!("写输入缓冲失败：{error}")))?;

            // 调 extract（D-42）：单 i64 打包返回——高 32 位 = 输出指针、低 32 位 =
            // 输出长度（均按 u32 语义解释）。
            let extract = instance
                .get_typed_func::<(i32, i32), i64>(&*store, "extract")
                .map_err(|_| {
                    ExtractorError::InvalidAbi(
                        "导出「extract」签名不符（应为 extract(i32, i32) -> i64）".to_string(),
                    )
                })?;
            let packed = self.map_call_error(
                extract.call(&mut *store, (in_ptr, input.len() as i32)),
                "extract",
            )?;
            let (out_ptr, out_len) = unpack_output(packed);

            // 宿主读输出前做越界校验（§5.6），再读出 UTF-8 JSON。
            // 输出长度上限沿用 §9 口径：out_len 受线性内存上限
            // （StoreLimits.memory_limit_bytes，D-34 组件级）天然约束，
            // 越界一律拒绝，不再另设限额。
            // out_len == 0 表示空输出（组件没有产出记录）。
            memory_bytes = memory.data(&*store).len() as u64;
            let out_len = out_len as usize;
            let out_ptr = out_ptr as usize;
            if out_len > 0 && out_ptr.saturating_add(out_len) > memory_bytes as usize {
                return Err(ExtractorError::BadOutput(format!(
                    "输出缓冲越界（out_ptr={out_ptr}, out_len={out_len}, 内存大小={memory_bytes}）"
                )));
            }
            let mut output = vec![0u8; out_len];
            memory
                .read(&*store, out_ptr, &mut output)
                .map_err(|error| ExtractorError::BadOutput(format!("读输出缓冲失败：{error}")))?;
            String::from_utf8(output)
                .map_err(|_| ExtractorError::BadOutput("提取输出不是合法 UTF-8".to_string()))
        })();
        (outcome, memory_bytes)
    }

    /// 调用错误映射：fuel 耗尽 / 内存超限 → [`ExtractorError::Limit`]（D-34
    /// 组件级），其余 trap → [`ExtractorError::Trap`]。
    fn map_call_error<T>(
        &self,
        result: Result<T, wasmi::Error>,
        what: &str,
    ) -> Result<T, ExtractorError> {
        result.map_err(|error| {
            match error.as_trap_code() {
                Some(TrapCode::OutOfFuel) => {
                    ExtractorError::Limit(format!("fuel 耗尽（{what} 中止）"))
                }
                Some(TrapCode::MemoryOutOfBounds) => {
                    ExtractorError::Limit(format!("线性内存超限（{what} 中止）"))
                }
                // StoreLimits 拦下的内存增长不带 trap code，消息固定为
                // 「growth operation limited」——同样归入组件级计量超限（D-34）。
                _ if error.to_string().contains("growth operation limited") => {
                    ExtractorError::Limit(format!("线性内存超限（{what} 中止）"))
                }
                _ => ExtractorError::Trap(format!("{what} 执行失败：{error}")),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{pack_output, unpack_output};

    #[test]
    fn 打包解包往返() {
        for (ptr, len) in [(0u32, 0u32), (1, 1), (0x7FFF_FFFF, 12_345)] {
            assert_eq!(unpack_output(pack_output(ptr, len)), (ptr, len));
        }
    }

    #[test]
    fn 高位指针经_i64_负数域往返不变() {
        // out_ptr 最高位为 1 时 packed 的 i64 形态是负数：按位往返必须不变。
        let packed = pack_output(0xFFFF_0000, 0x1234);
        assert!(packed < 0, "高 32 位有效时 i64 形态应为负数");
        assert_eq!(unpack_output(packed), (0xFFFF_0000, 0x1234));
    }
}
