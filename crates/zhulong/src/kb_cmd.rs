//! `zhulong kb query/export`：中文查询与导出语义知识库（G15 / D-20）。

use std::fs::{create_dir_all, File};
use std::io::Write;
use std::path::PathBuf;

use zl_json::{to_string, Value};
use zl_kb::{export_dir, KnowledgeBase, Query};
use zl_principal::PrincipalId;
use zl_task::TaskId;

/// 无参数时打印的用法。
pub const KB_USAGE: &str = "\
zhulong kb query  --namespace <名字> [--principal 主体号] [--schema <schema>]
                  [--where 字段=值 [--where ...]] [--limit N]
                                                       中文列出符合条件的知识库记录
zhulong kb export --namespace <名字> [--principal 主体号] [--schema <schema>]
                  [--where 字段=值 [--where ...]] [--task T号] [--out 路径]
                                                       把记录导出为 JSONL（默认写到数据根的 exports 目录）
";

/// 子命令分派。
pub fn run(args: &[String]) -> Result<(), String> {
    let Some((subcommand, rest)) = args.split_first() else {
        print!("{KB_USAGE}");
        return Ok(());
    };
    match subcommand.as_str() {
        "query" => query(rest),
        "export" => export(rest),
        "--help" | "-h" => {
            print!("{KB_USAGE}");
            Ok(())
        }
        other => Err(format!("kb 子命令「{other}」未知；只支持 query 与 export")),
    }
}

/// 解析后的选项。
#[derive(Debug, Default)]
struct Options {
    namespace: Option<String>,
    principal: Option<u32>,
    schema: Option<String>,
    where_pairs: Vec<(String, String)>,
    limit: Option<usize>,
    task: Option<u64>,
    out: Option<PathBuf>,
}

fn parse_options(rest: &[String]) -> Result<Options, String> {
    let mut options = Options::default();
    let mut index = 0usize;
    while index < rest.len() {
        let argument = rest[index].as_str();
        // `--where 字段=值` 的等号属于条件本身，不能被通用 `--key=value` 解析吃掉。
        if argument.starts_with("--where") {
            let raw = if let Some(value) = argument.strip_prefix("--where=") {
                value.to_string()
            } else if let Some(value) = argument.strip_prefix("--where ") {
                value.to_string()
            } else if argument == "--where" {
                index += 1;
                rest.get(index).cloned().ok_or_else(|| "--where 需要一个值".to_string())?
            } else {
                return Err(format!("未知的 kb 选项：{argument}"));
            };
            let Some((field, value)) = raw.split_once('=') else {
                return Err(format!("--where 需要「字段=值」形式，收到「{raw}」"));
            };
            if field.is_empty() || value.is_empty() {
                return Err(format!("--where 的字段与值都不能为空：{raw}"));
            }
            options.where_pairs.push((field.to_string(), value.to_string()));
            index += 1;
            continue;
        }
        let (key, inline) = match argument.split_once('=') {
            Some((name, value)) => (name.to_string(), Some(value.to_string())),
            None => (argument.to_string(), None),
        };
        let mut take_value = || -> Result<String, String> {
            if let Some(value) = inline.clone() {
                return Ok(value);
            }
            index += 1;
            rest.get(index).cloned().ok_or_else(|| format!("{key} 需要一个值"))
        };
        match key.as_str() {
            "--namespace" => options.namespace = Some(take_value()?),
            "--principal" => {
                let raw = take_value()?;
                options.principal = Some(raw.parse::<u32>().map_err(|_| {
                    format!("--principal 需要一个非负整数主体号，收到「{raw}」")
                })?);
            }
            "--schema" => options.schema = Some(take_value()?),
            "--limit" => {
                let raw = take_value()?;
                options.limit = Some(raw.parse::<usize>().map_err(|_| {
                    format!("--limit 需要一个非负整数，收到「{raw}」")
                })?);
            }
            "--task" => {
                let raw = take_value()?;
                let digits = raw
                    .strip_prefix("T-")
                    .or_else(|| raw.strip_prefix('T'))
                    .unwrap_or(&raw);
                options.task = Some(digits.parse::<u64>().map_err(|_| {
                    format!("--task 需要形如 T-1 的任务号，收到「{raw}」")
                })?);
            }
            "--out" => options.out = Some(PathBuf::from(take_value()?)),
            _ if argument.starts_with('-') => return Err(format!("未知的 kb 选项：{argument}")),
            _ => return Err(format!("多余的参数：{argument}")),
        }
        index += 1;
    }
    if options.namespace.as_deref().is_none_or(str::is_empty) {
        return Err("请指定 --namespace（命名空间）".to_string());
    }
    Ok(options)
}

fn build_query(options: &Options) -> Query {
    let mut query = Query::default();
    if let Some(schema) = &options.schema {
        query = query.with_schema(schema);
    }
    for (field, value) in &options.where_pairs {
        query = query.with_eq(field, parse_value(value));
    }
    if let Some(limit) = options.limit {
        query = query.with_limit(limit);
    }
    query
}

/// CLI 输入的值先按整数、布尔、字符串依次解释，避免把数字条件写成字符串。
fn parse_value(raw: &str) -> Value {
    if let Ok(number) = raw.parse::<i64>() {
        return Value::Int(number);
    }
    match raw {
        "true" | "是" => Value::Bool(true),
        "false" | "否" => Value::Bool(false),
        _ => Value::String(raw.to_string()),
    }
}

fn display_value(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Bool(true) => "是".to_string(),
        Value::Bool(false) => "否".to_string(),
        Value::Null => "空".to_string(),
        other => to_string(other),
    }
}

fn query(rest: &[String]) -> Result<(), String> {
    let options = parse_options(rest)?;
    let root = zl_platform::data_dir().map_err(|error| error.to_string())?;
    let who = PrincipalId::new(options.principal.unwrap_or(0));
    let namespace = options.namespace.as_deref().unwrap_or_default();
    let kb = KnowledgeBase::open(&root, who, namespace).map_err(|error| error.to_string())?;
    let records = kb.query(&build_query(&options));
    println!("知识库查询结果（命名空间「{namespace}」，共 {} 条）：", records.len());
    if records.is_empty() {
        println!("  没有符合条件的记录。");
    }
    for record in records {
        println!("  记录 {} / schema {} / 版本 {}", record.id, record.schema, record.schema_version);
        for (key, value) in record.fields.as_object().unwrap_or(&[]) {
            println!("    {key}：{}", display_value(value));
        }
        println!(
            "    来源：任务 {} / 快照 {} / 节点 {}",
            record.source.task_id.0,
            record.source.snapshot_id.clone().unwrap_or_else(|| "未编号".to_string()),
            record.source.node.node,
        );
    }
    Ok(())
}

fn export(rest: &[String]) -> Result<(), String> {
    let options = parse_options(rest)?;
    let root = zl_platform::data_dir().map_err(|error| error.to_string())?;
    let who = PrincipalId::new(options.principal.unwrap_or(0));
    let namespace = options.namespace.as_deref().unwrap_or_default();
    let kb = KnowledgeBase::open(&root, who, namespace).map_err(|error| error.to_string())?;
    let records = kb.query(&build_query(&options));
    let task = TaskId(options.task.unwrap_or(0));
    let directory = export_dir(&root, task);
    create_dir_all(&directory)
        .map_err(|error| format!("无法创建导出目录 {}：{error}", directory.display()))?;
    let path = options.out.unwrap_or_else(|| directory.join(format!("{namespace}.jsonl")));
    let mut file = File::create(&path)
        .map_err(|error| format!("无法写入 {}：{error}", path.display()))?;
    for record in &records {
        writeln!(file, "{}", to_string(&record.to_json()))
            .map_err(|error| format!("无法写入 {}：{error}", path.display()))?;
    }
    println!("已导出 {} 条记录到 {}。", records.len(), path.display());
    Ok(())
}
