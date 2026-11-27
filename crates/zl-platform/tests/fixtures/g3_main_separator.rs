// 期望规则：G3
// 违规样例：用 std::path::MAIN_SEPARATOR 拼路径（G3 新增的路径拼接标记）。
fn 故意违规() {
    let _path = format!("a{}b", std::path::MAIN_SEPARATOR) + "c:\\temp";
}
