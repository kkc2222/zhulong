// 期望规则：R4
// 违规样例：生产源码里出现平台环境变量字面量（规则 ④）。
fn 故意违规() -> Option<std::ffi::OsString> {
    std::env::var_os("WINDIR")
}
