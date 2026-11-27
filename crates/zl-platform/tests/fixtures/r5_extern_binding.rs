// 期望规则：R5
// 违规样例：白名单外出现系统调用绑定（规则 ⑤）。
#[link(name = "secur32")]
extern "system" {
    fn 一个不存在的系统函数() -> u32;
}
