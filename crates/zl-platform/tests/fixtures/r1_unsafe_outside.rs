// 期望规则：R1
// 违规样例：白名单外出现 unsafe 关键字（规则 ①）。
// 本文件放在 fixtures 下，不会被 Cargo 当成测试目标编译，仅供护栏扫描器读取。
fn 故意违规() {
    let value = 1u8;
    let pointer = &value as *const u8;
    let _copied = unsafe { *pointer };
}
