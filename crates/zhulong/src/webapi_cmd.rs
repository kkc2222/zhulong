//! `zhulong webapi --list`：中文列出绑定的 `needs / effect / caps`（M6-18 P1）。

use zl_webapi::registry::describe_bindings;

/// 无参数时打印的用法。
pub const WEBAPI_USAGE: &str = "\
zhulong webapi --list
                                                       中文列出全部 Web API 绑定的 needs / effect / caps
";

/// 命令分派。
pub fn run(args: &[String]) -> Result<(), String> {
    let Some((flag, _)) = args.split_first() else {
        print!("{WEBAPI_USAGE}");
        return Ok(());
    };
    match flag.as_str() {
        "--list" => {
            println!("Web API 绑定清单（共 {} 条）：", describe_bindings().len());
            for line in describe_bindings() {
                println!("  {line}");
            }
            println!("说明：needs=需要布局的 API 在调用时会先向内核查询布局，并留下 R-L1-a 依赖事件。");
            Ok(())
        }
        "--help" | "-h" => {
            print!("{WEBAPI_USAGE}");
            Ok(())
        }
        other => Err(format!("webapi 子命令未知选项：{other}；请使用 --list")),
    }
}
