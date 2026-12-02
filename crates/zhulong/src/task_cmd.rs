//! `zhulong task` 的六个子命令（E16）。
//!
//! 命令行是跨进程的，所以任务摘要保存在数据目录的 JSON 里；文件只存可重建
//! 任务的最小字段，不存时间线与产物。所有面向用户的输出都是简体中文。

use std::fs;
use std::path::{Path, PathBuf};

use zl_json::Value;
use zl_kernel::{Kernel, TaskSpec};
use zl_principal::{Capability, Grant, PrincipalId, PrincipalKind, Scope, TaskPolicy};
use zl_task::{Action, Goal, Mode, Step, TaskState};

/// 无子命令时打印的用法。
pub const TASK_USAGE: &str = "\
zhulong task create <名称> [--mode gui|headless|semantic] [--goal driven|script] [--principal N]
zhulong task list
zhulong task show <任务编号|T-编号>
zhulong task cancel <任务编号|T-编号>
zhulong task export <任务编号|T-编号> [--out 目录] [--force]
zhulong task run <任务编号|T-编号> [--step-file 步骤.json]
";

/// 一条可持久化的任务摘要。
#[derive(Debug, Clone, PartialEq)]
struct TaskRecord {
    id: u64,
    name: String,
    goal: Goal,
    principal: u32,
    mode: Mode,
    state: TaskState,
    policy: TaskPolicy,
    event_count: usize,
}

impl TaskRecord {
    fn to_json(&self) -> Value {
        let mut value = Value::object();
        value.insert("id", Value::Int(self.id as i64));
        value.insert("name", Value::String(self.name.clone()));
        value.insert("goal", Value::String(goal_text(self.goal.clone())));
        value.insert("principal", Value::Int(i64::from(self.principal)));
        value.insert("mode", Value::String(mode_text(self.mode).to_string()));
        value.insert("state", Value::String(state_text(self.state).to_string()));
        value.insert("allow_human_context", Value::Bool(self.policy.allow_human_context));
        value.insert("allow_look", Value::Bool(self.policy.allow_look));
        value.insert("allow_model", Value::Bool(self.policy.allow_model));
        value.insert("elevation", Value::String(match self.policy.elevation {
            zl_principal::ElevationPolicy::Auto => "自动".to_string(),
            zl_principal::ElevationPolicy::Deny => "禁止".to_string(),
        }));
        value.insert("event_count", Value::Int(self.event_count as i64));
        value
    }

    fn from_json(value: &Value) -> Result<TaskRecord, String> {
        let id = value.get("id").and_then(Value::as_i64).ok_or("任务记录缺少编号")? as u64;
        let name = value.get("name").and_then(Value::as_str).ok_or("任务记录缺少名称")?.to_string();
        let goal = parse_goal(value.get("goal").and_then(Value::as_str).unwrap_or("driven"))?;
        let principal = value.get("principal").and_then(Value::as_i64).unwrap_or(0) as u32;
        let mode = parse_mode(value.get("mode").and_then(Value::as_str).unwrap_or("gui"))?;
        let state = parse_state(value.get("state").and_then(Value::as_str).unwrap_or("排队中"))?;
        let policy = TaskPolicy {
            allow_human_context: value.get("allow_human_context").and_then(Value::as_bool).unwrap_or(false),
            allow_look: value.get("allow_look").and_then(Value::as_bool).unwrap_or(false),
            allow_model: value.get("allow_model").and_then(Value::as_bool).unwrap_or(false),
            elevation: match value.get("elevation").and_then(Value::as_str).unwrap_or("自动") {
                "禁止" => zl_principal::ElevationPolicy::Deny,
                _ => zl_principal::ElevationPolicy::Auto,
            },
        };
        let event_count = value.get("event_count").and_then(Value::as_i64).unwrap_or(0) as usize;
        Ok(TaskRecord { id, name, goal, principal, mode, state, policy, event_count })
    }
}

/// 命令分派。
pub fn run(args: &[String]) -> Result<(), String> {
    let Some((subcommand, rest)) = args.split_first() else {
        print!("{TASK_USAGE}");
        return Ok(());
    };
    match subcommand.as_str() {
        "create" => create(rest),
        "list" => list(),
        "show" => show(rest),
        "cancel" => cancel(rest),
        "export" => export(rest),
        "run" => run_task(rest),
        "--help" | "-h" | "help" => {
            print!("{TASK_USAGE}");
            Ok(())
        }
        other => Err(format!("未知的任务子命令「{other}」；可用子命令见 zhulong task --help")),
    }
}

/// 任务摘要文件路径；设置 `ZHULONG_DATA_DIR` 可隔离测试。
fn store_path() -> PathBuf {
    match zl_platform::data_dir() {
        Ok(dir) => dir.join("m5-tasks.json"),
        Err(_) => PathBuf::from("m5-tasks.json"),
    }
}

fn load_records() -> Result<Vec<TaskRecord>, String> {
    let path = store_path();
    if !path.is_file() {
        return Ok(Vec::new());
    }
    let text = fs::read_to_string(&path).map_err(|error| format!("无法读取 {}：{error}", path.display()))?;
    if text.trim().is_empty() {
        return Ok(Vec::new());
    }
    let value = zl_json::parse(&text).map_err(|error| format!("任务记录格式错误：{error}"))?;
    let array = value.as_array().ok_or("任务记录格式错误：顶层应当是数组")?;
    array.iter().map(TaskRecord::from_json).collect()
}

fn save_records(records: &[TaskRecord]) -> Result<(), String> {
    let path = store_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| format!("无法创建 {}：{error}", parent.display()))?;
    }
    let values: Vec<Value> = records.iter().map(TaskRecord::to_json).collect();
    let text = zl_json::to_string(&Value::Array(values));
    fs::write(&path, text).map_err(|error| format!("无法写入 {}：{error}", path.display()))
}

fn option(rest: &[String], key: &str) -> Option<String> {
    let mut index = 0;
    while index < rest.len() {
        if rest[index] == key {
            return rest.get(index + 1).cloned();
        }
        if let Some((left, right)) = rest[index].split_once('=') {
            if left == key {
                return Some(right.to_string());
            }
        }
        index += 1;
    }
    None
}

fn has_flag(rest: &[String], flag: &str) -> bool {
    rest.iter().any(|item| item == flag)
}

fn create(rest: &[String]) -> Result<(), String> {
    let name = rest
        .iter()
        .find(|item| !item.starts_with('-'))
        .cloned()
        .ok_or("请给出任务名称，例如 zhulong task create 示例")?;
    let mode = parse_mode(&option(rest, "--mode").unwrap_or_else(|| "gui".to_string()))?;
    let goal = parse_goal(&option(rest, "--goal").unwrap_or_else(|| "driven".to_string()))?;
    let principal = option(rest, "--principal")
        .map(|text| text.parse::<u32>().map_err(|_| format!("主体编号不是正整数：「{text}」")))
        .transpose()?
        .unwrap_or(0);
    let mut records = load_records()?;
    if records.iter().any(|record| record.name == name) {
        return Err(format!("已经存在同名任务「{name}」，请使用别的名称"));
    }
    // 每条 CLI 命令都会新建内核，内核 task_id 每次都从 T-1 起；持久化记录
    // 必须自己按已有记录分配单调 ID，否则连续 create 会写出多条 T-1。
    let persisted_id = records.iter().map(|record| record.id).max().unwrap_or(0) + 1;
    let mut kernel = Kernel::new();
    let spec = TaskSpec { name: name.clone(), goal: goal.clone(), mode, ..TaskSpec::default() };
    let id = if principal == 0 {
        kernel.create_task(zl_principal::PrincipalId::HUMAN, spec).map_err(|error| error.to_string())?
    } else {
        let who = kernel.create_principal(PrincipalKind::Program, &format!("程序主体{principal}"));
        kernel.grant(who, Grant { caps: vec![Capability::CreateTask], scope: Scope::OwnTask });
        kernel.create_task(who, spec).map_err(|error| error.to_string())?
    };
    kernel
        .submit_task(
            kernel.task(id).map(|view| view.principal).unwrap_or(zl_principal::PrincipalId::HUMAN),
            id,
        )
        .map_err(|error| error.to_string())?;
    let state = kernel.task(id).map(|view| view.state).unwrap_or(TaskState::Queued);
    records.push(TaskRecord {
        id: persisted_id,
        name: name.clone(),
        goal,
        principal,
        mode,
        state,
        policy: TaskPolicy::default(),
        event_count: kernel.task(id).map(|view| view.task.timeline.len()).unwrap_or(0),
    });
    save_records(&records)?;
    println!(
        "已创建 任务 T-{persisted_id}：「{name}」，模式 {}，状态 {}。",
        mode_text(mode),
        state_text(state)
    );
    Ok(())
}

fn list() -> Result<(), String> {
    let records = load_records()?;
    if records.is_empty() {
        println!("当前没有任务。");
        return Ok(());
    }
    println!("任务列表（共 {} 条）：", records.len());
    for record in &records {
        println!(
            "T-{:<4}  {}  {}  主体 {}  {}  {} 条事件",
            record.id,
            record.name,
            mode_text(record.mode),
            record.principal,
            state_text(record.state),
            record.event_count
        );
    }
    Ok(())
}

fn show(rest: &[String]) -> Result<(), String> {
    let text = positional(rest).ok_or("请给出要查看的任务编号，例如 zhulong task show T-1")?;
    let id = parse_id(&text)?;
    let record = find_record(id)?;
    println!("任务 T-{}：{}", record.id, record.name);
    println!("目标：{}", goal_text(record.goal));
    println!("主体编号：{}", record.principal);
    println!("运行模式：{}", mode_text(record.mode));
    println!("当前状态：{}", state_text(record.state));
    println!("时间线事件数：{}", record.event_count);
    Ok(())
}

fn cancel(rest: &[String]) -> Result<(), String> {
    let text = positional(rest).ok_or("请给出要取消的任务编号，例如 zhulong task cancel T-1")?;
    let id = parse_id(&text)?;
    let mut records = load_records()?;
    let Some(index) = records.iter().position(|record| record.id == id) else {
        return Err(format!("任务 T-{id}：没有找到这个任务"));
    };
    if records[index].state.is_terminal() {
        let state = state_text(records[index].state);
        return Err(format!("任务 T-{id} 已经处于「{state}」终态，不能再次取消"));
    }
    records[index].state = TaskState::Cancelled;
    records[index].event_count += 1;
    save_records(&records)?;
    println!("任务 T-{id} 已取消。");
    Ok(())
}

fn export(rest: &[String]) -> Result<(), String> {
    let text = positional(rest).ok_or("请给出要导出的任务编号，例如 zhulong task export T-1")?;
    let id = parse_id(&text)?;
    let record = find_record(id)?;
    let mut kernel = Kernel::new();
    let who = restore_principal(&mut kernel, &record);
    let task_id = kernel
        .create_task(who, TaskSpec {
            name: record.name.clone(),
            goal: record.goal.clone(),
            mode: record.mode,
            principal: who,
            ..TaskSpec::default()
        })
        .map_err(|error| format!("任务 T-{id}：{error}"))?;
    let mut bundle = kernel.export_task(task_id).map_err(|error| format!("任务 T-{id}：{error}"))?;
    // 内核 task_id 在每条 CLI 命令里都从 1 起；用户看到的是持久化的 T-编号。
    // 只覆写清单里的身份字段，导出格式 v1 的其它结构与键序保持不变。
    replace_int_field(&mut bundle.manifest, "task_id", id as i64);
    if let Value::Object(entries) = &mut bundle.manifest {
        if let Some((_, task)) = entries.iter_mut().find(|(name, _)| name == "task") {
            replace_int_field(task, "id", id as i64);
        }
    }
    // `write_to` 写出的是 files[] 里的字节，不是 manifest 字段；两者必须同步。
    let manifest_bytes = zl_json::to_vec(&bundle.manifest);
    if let Some(file) = bundle.files.iter_mut().find(|file| file.path == "manifest.json") {
        file.bytes = manifest_bytes;
    }
    let start = bundle.manifest.get("kernel_start_id").and_then(Value::as_i64).unwrap_or(1);
    let directory = option(rest, "--out")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(format!("exports/T-{id}-{start}")));
    if directory.exists() && has_flag(rest, "--force") {
        fs::remove_dir_all(&directory)
            .map_err(|error| format!("无法清理导出目录 {}：{error}", directory.display()))?;
    }
    bundle.write_to(&directory).map_err(|error| format!("任务 T-{id}：{error}"))?;
    println!("任务 T-{id} 已导出到 {}（{} 个文件）。", directory.display(), bundle.files.len());
    Ok(())
}

fn run_task(rest: &[String]) -> Result<(), String> {
    let text = positional(rest).ok_or("请给出要执行的任务编号，例如 zhulong task run T-1")?;
    let id = parse_id(&text)?;
    let record = find_record(id)?;
    let steps = match option(rest, "--step-file") {
        Some(path) => parse_steps(&fs::read_to_string(&path).map_err(|error| {
            format!("无法读取步骤文件 {}：{error}", Path::new(&path).display())
        })?)?,
        None => vec![Step { seq: 1, actions: vec![Action::Look], template: None }],
    };
    let mut kernel = Kernel::new();
    let who = restore_principal(&mut kernel, &record);
    let task_id = kernel
        .create_task(who, TaskSpec {
            name: record.name.clone(),
            goal: record.goal.clone(),
            mode: record.mode,
            principal: who,
            ..TaskSpec::default()
        })
        .map_err(|error| format!("任务 T-{id}：{error}"))?;
    kernel.submit_task(who, task_id).map_err(|error| format!("任务 T-{id}：{error}"))?;
    let mut count = 0usize;
    for step in steps {
        kernel.run_step(who, task_id, step).map_err(|error| format!("任务 T-{id}：{error}"))?;
        count += 1;
    }
    let state = kernel.task(task_id).map(|view| view.state).unwrap_or(TaskState::Failed);
    let mut records = load_records()?;
    if let Some(item) = records.iter_mut().find(|item| item.id == id) {
        item.state = state;
        item.event_count += count;
    }
    save_records(&records)?;
    println!("任务 T-{id} 执行了 {count} 步，当前状态 {}。", state_text(state));
    Ok(())
}

fn positional(rest: &[String]) -> Option<String> {
    rest.iter().find(|item| !item.starts_with('-')).cloned()
}

fn parse_id(text: &str) -> Result<u64, String> {
    let digits = text
        .strip_prefix("T-")
        .or_else(|| text.strip_prefix("t-"))
        .unwrap_or(text);
    digits.parse::<u64>().map_err(|_| format!("任务编号不是正整数：「{text}」"))
}

fn find_record(id: u64) -> Result<TaskRecord, String> {
    load_records()?
        .into_iter()
        .find(|record| record.id == id)
        .ok_or_else(|| format!("任务 T-{id}：没有找到这个任务"))
}

/// 按持久化记录还原任务主体。
///
/// CLI 是跨进程的，导出 / 执行时会新建临时内核；记录里的 `principal` 是命令行
/// 传入的主体编号，必须重新登记成程序主体并授予它创建任务的显式能力，
/// 否则重建出的 TaskSpec 会错误地落回人主体。
fn restore_principal(kernel: &mut Kernel, record: &TaskRecord) -> PrincipalId {
    if record.principal == 0 {
        return PrincipalId::HUMAN;
    }
    let who = kernel.create_principal(PrincipalKind::Program, &format!("程序主体{}", record.principal));
    kernel.grant(who, Grant { caps: vec![Capability::CreateTask], scope: Scope::OwnTask });
    who
}

/// 覆写 JSON 对象里的一个整数字段，保持键序且不产生重复键（导出格式 v1 不变）。
fn replace_int_field(value: &mut Value, key: &str, number: i64) {
    if let Value::Object(entries) = value {
        if let Some((_, slot)) = entries.iter_mut().find(|(name, _)| name == key) {
            *slot = Value::Int(number);
        }
    }
}

fn mode_text(mode: Mode) -> &'static str {
    mode.label()
}

fn state_text(state: TaskState) -> &'static str {
    state.label()
}

fn goal_text(goal: Goal) -> String {
    match goal {
        Goal::Driven => "人机协同".to_string(),
        Goal::Script => "脚本自动".to_string(),
        Goal::Natural => "自然语言".to_string(),
    }
}

fn parse_goal(text: &str) -> Result<Goal, String> {
    match text {
        "driven" | "人机协同" => Ok(Goal::Driven),
        "script" | "脚本自动" => Ok(Goal::Script),
        "natural" | "自然语言" => Ok(Goal::Natural),
        other => Err(format!("不支持的目标「{other}」，可用 driven 或 script")),
    }
}

fn parse_mode(text: &str) -> Result<Mode, String> {
    match text.to_ascii_lowercase().as_str() {
        "gui" => Ok(Mode::Gui),
        "headless" => Ok(Mode::Headless),
        "semantic" => Ok(Mode::Semantic),
        other => Err(format!("不支持的运行模式「{other}」，可用 gui / headless / semantic")),
    }
}

fn parse_state(text: &str) -> Result<TaskState, String> {
    match text {
        "排队中" => Ok(TaskState::Queued),
        "运行中" => Ok(TaskState::Running),
        "已完成" => Ok(TaskState::Succeeded),
        "待审批" => Ok(TaskState::WaitingApproval),
        "已失败" => Ok(TaskState::Failed),
        "已暂停" => Ok(TaskState::Paused),
        "已取消" => Ok(TaskState::Cancelled),
        "已拒绝" => Ok(TaskState::Rejected),
        other => Err(format!("未知的任务状态「{other}」")),
    }
}

/// 从 JSON 数组解析步定义。
///
/// 每条形如 `{"seq":1,"actions":[{"kind":"look"},{"kind":"click","x":4,"y":5}]}`。
fn parse_steps(text: &str) -> Result<Vec<Step>, String> {
    let value = zl_json::parse(text).map_err(|error| format!("步骤文件解析失败：{error}"))?;
    let array = value.as_array().ok_or("步骤文件顶层必须是数组")?;
    array
        .iter()
        .enumerate()
        .map(|(index, item)| parse_step(item, index + 1))
        .collect()
}

fn parse_step(item: &Value, fallback_seq: usize) -> Result<Step, String> {
    let seq = item.get("seq").and_then(Value::as_i64).unwrap_or(fallback_seq as i64) as u32;
    let actions = item
        .get("actions")
        .and_then(Value::as_array)
        .ok_or_else(|| format!("第 {seq} 步缺少动作数组"))?
        .iter()
        .map(parse_action)
        .collect::<Result<Vec<Action>, String>>()?;
    Ok(Step { seq, actions, template: None })
}

fn parse_action(item: &Value) -> Result<Action, String> {
    let kind = item.get("kind").and_then(Value::as_str).ok_or("动作缺少 kind 字段")?;
    match kind {
        "look" => Ok(Action::Look),
        "screenshot" => Ok(Action::Screenshot),
        "navigate" => Ok(Action::Navigate {
            url: item.get("url").and_then(Value::as_str).unwrap_or_default().to_string(),
        }),
        "type" => Ok(Action::Type {
            text: item.get("text").and_then(Value::as_str).unwrap_or_default().to_string(),
        }),
        "wait" => Ok(Action::Wait {
            ms: item.get("ms").and_then(Value::as_i64).unwrap_or(0).max(0) as u64,
        }),
        "click" => Ok(Action::Click {
            x: number(item, "x"),
            y: number(item, "y"),
        }),
        _ => Err(format!("不支持的动作「{kind}」")),
    }
}

fn number(item: &Value, key: &str) -> f32 {
    match item.get(key) {
        Some(Value::Int(value)) => *value as f32,
        Some(Value::Float(value)) => *value as f32,
        _ => 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 任务编号支持两种写法() {
        assert_eq!(parse_id("T-12"), Ok(12));
        assert_eq!(parse_id("7"), Ok(7));
        assert!(parse_id("abc").is_err());
    }

    #[test]
    fn 步骤文件可解析四种动作() {
        let text = r#"[{"seq":1,"actions":[{"kind":"look"},{"kind":"click","x":4,"y":5},{"kind":"type","text":"甲"},{"kind":"wait","ms":0}]}]"#;
        let steps = parse_steps(text).expect("应当能解析");
        assert_eq!(steps.len(), 1);
        assert_eq!(steps[0].actions.len(), 4);
        assert_eq!(steps[0].actions[0], Action::Look);
    }

    #[test]
    fn 目标与模式文案可往返() {
        for goal in [Goal::Driven, Goal::Script, Goal::Natural] {
            assert_eq!(parse_goal(&goal_text(goal.clone())), Ok(goal));
        }
        for mode in [Mode::Gui, Mode::Headless, Mode::Semantic] {
            assert_eq!(parse_mode(mode_text(mode)), Ok(mode));
        }
    }
}
