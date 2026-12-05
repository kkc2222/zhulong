//! 方法表 → `tools/list` 的 `inputSchema` 生成（E-A5 前半）。
//!
//! MCP 工具名 = API 方法名（歧义 D 命名定稿）；描述文本简体中文；
//! `inputSchema` 从方法表的参数规格机械生成，**不手抄**——方法表改了
//! 工具清单自动跟着改。

use zl_api::MethodSpec;
use zl_json::Value;

/// 把方法表全部转成 MCP `tools` 数组（`tools/list` 的 `result.tools`）。
pub fn tools_json(specs: &[MethodSpec]) -> Value {
    Value::Array(specs.iter().map(tool_json).collect())
}

/// 一个方法 → 一个 MCP 工具描述。
fn tool_json(spec: &MethodSpec) -> Value {
    let mut tool = Value::object();
    tool.insert("name", Value::String(spec.name.to_string()));
    tool.insert("description", Value::String(format!("{}（效果：{}）", spec.doc, effect_label(spec))));
    tool.insert("inputSchema", input_schema(spec));
    tool
}

/// 效果分类的中文标签（供 AI 客户端判断只读 / 副作用）。
fn effect_label(spec: &MethodSpec) -> &'static str {
    match spec.effect {
        zl_api::Effect::Read => "只读",
        zl_api::Effect::Write => "改状态",
        zl_api::Effect::Approval(_) => "需人审批",
    }
}

/// 参数规格 → `inputSchema`（type: object + properties + required）。
fn input_schema(spec: &MethodSpec) -> Value {
    let mut schema = Value::object();
    schema.insert("type", Value::String("object".to_string()));
    let mut properties = Value::object();
    let mut required: Vec<Value> = Vec::new();
    for param in spec.params {
        let mut property = Value::object();
        property.insert("description", Value::String(param.doc.to_string()));
        properties.insert(param.name, property);
        if param.required {
            required.push(Value::String(param.name.to_string()));
        }
    }
    schema.insert("properties", properties);
    schema.insert("required", Value::Array(required));
    schema
}

#[cfg(test)]
mod tests {
    use super::*;
    use zl_api::methods;

    #[test]
    fn 工具清单与方法表一一对应() {
        let tools = tools_json(&methods());
        let entries = tools.as_array().expect("应当是数组");
        assert_eq!(entries.len(), methods().len(), "工具数与方法数一致");
        for (tool, spec) in entries.iter().zip(methods().iter()) {
            assert_eq!(tool.get("name").and_then(Value::as_str), Some(spec.name));
            assert!(!tool.get("description").and_then(Value::as_str).unwrap_or("").is_empty());
        }
    }

    #[test]
    fn input_schema_标注必需参数() {
        let tools = tools_json(&methods());
        let create = tools
            .as_array()
            .expect("应当是数组")
            .iter()
            .find(|tool| tool.get("name").and_then(Value::as_str) == Some("task.create"))
            .expect("task.create 应当在清单里");
        let schema = create.get("inputSchema").expect("应当有 inputSchema");
        assert_eq!(schema.get("type").and_then(Value::as_str), Some("object"));
        let required: Vec<&str> = schema
            .get("required")
            .and_then(Value::as_array)
            .map(|values| values.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        assert_eq!(required, vec!["name"], "实际 required：{required:?}");
        assert!(schema.get("properties").expect("应当有 properties").get("name").is_some());
    }
}
