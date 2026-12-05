//! 宿主函数白名单（D-33）。
//!
//! 首版仅注册**只读时钟** `zhulong_clock_ms() -> i64` 一项：组件读内核注入
//! 的时钟做计时/采样，冻结时钟下测试可复现。**无任何 zl-kb 入口**——白名单
//! 是硬边界，未注册导入在组件加载期即被拒绝（E-A2 反例）。

/// 白名单导入的模块名。
pub const CLOCK_MODULE: &str = "zhulong";

/// 白名单导入的函数名：`clock_ms() -> i64`（只读，无副作用）。
pub const CLOCK_FUNC: &str = "clock_ms";

/// 未注册导入的拒绝记录（E-A2 反例数据，供时间线事件 `category="wasm_denied"`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeniedImport {
    /// 被拒的导入模块名。
    pub module: String,
    /// 被拒的导入项名。
    pub name: String,
}

/// 宿主函数注册表（D-33 首版）。
///
/// 首版注册表是**编译期常量**（仅只读时钟一项），因此只提供静态核对入口；
/// 后续里程碑扩表时再改为实例化注册表。
pub struct HostWhitelist;

impl HostWhitelist {
    /// 白名单全部条目（模块名, 函数名）。
    pub const ITEMS: [(&'static str, &'static str); 1] = [(CLOCK_MODULE, CLOCK_FUNC)];

    /// 核对一个导入是否落在白名单内；未注册 → [`DeniedImport`]（E-A2）。
    pub fn check_import(module: &str, name: &str) -> Result<(), DeniedImport> {
        if Self::ITEMS.iter().any(|(m, n)| *m == module && *n == name) {
            Ok(())
        } else {
            Err(DeniedImport { module: module.to_string(), name: name.to_string() })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{HostWhitelist, CLOCK_FUNC, CLOCK_MODULE};

    #[test]
    fn 白名单内导入放行() {
        assert!(HostWhitelist::check_import(CLOCK_MODULE, CLOCK_FUNC).is_ok());
    }

    #[test]
    fn 白名单外导入拒绝并携带定位信息() {
        let denied = HostWhitelist::check_import("env", "kb_read").unwrap_err();
        assert_eq!(denied.module, "env");
        assert_eq!(denied.name, "kb_read");
        // 模块名对但函数名不在白名单同样拒绝（D-33 只有一项）。
        assert!(HostWhitelist::check_import(CLOCK_MODULE, "kb_read").is_err());
    }
}
