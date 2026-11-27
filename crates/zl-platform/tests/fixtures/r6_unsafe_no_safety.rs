// 期望规则：R6
// 违规样例：unsafe 块紧邻上文没有 // SAFETY: 注释（规则 ⑥）。
fn 故意违规() {
    let value = 1u8;
    let pointer = &value as *const u8;
    unsafe { let _ = *pointer; }
}
