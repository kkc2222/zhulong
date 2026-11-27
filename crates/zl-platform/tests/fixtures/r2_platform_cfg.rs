// 期望规则：R2
// 违规样例：平台层之外出现平台分支（规则 ②）。
#[cfg(windows)]
fn 只在_windows_编译() {}

#[cfg(target_os = "linux")]
fn 只在_linux_编译() {}
