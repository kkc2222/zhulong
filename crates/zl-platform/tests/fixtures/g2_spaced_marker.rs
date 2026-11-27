// 期望规则：G2
// 违规样例：路径拼接标记带空格（G2 记号匹配允许任意空白）。
// 旧护栏用精确子串 "Path::new("，因此漏掉 "Path :: new"。
fn 故意违规() {
    let _path = Path :: new ("sub\\dir");
}
