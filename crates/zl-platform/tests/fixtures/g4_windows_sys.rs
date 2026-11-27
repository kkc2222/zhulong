// 期望规则：G4
// 违规样例：Windows 专属 API 的下划线写法（G4）。
// 旧护栏只查连字符 "windows-sys"，漏掉 Rust 里实际使用的 "windows_sys"。
fn 故意违规() -> usize {
    let _ = windows_sys::Win32::Foundation::TRUE;
    1
}
