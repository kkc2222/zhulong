//! K-01：从 `SCHEMA.md` 表格生成断言，防止字段真相来源与实现漂移。

#![forbid(unsafe_code)]

use zl_json::Value;
use zl_semantic::{
    Block, BlockKind, DocRef, ExtraRecord, Field, Form, Heading, HiddenReason, Image, Landmark, Link, NodeLocator,
    PathStep, Provenance, SemanticSnapshot, Source, Table,
};
use zl_task::{DocId, TaskId};

/// 读取 `SCHEMA.md` 的字段表，返回（字段路径，JSON 类型）。
fn schema_rows() -> Vec<(String, String)> {
    include_str!("../SCHEMA.md")
        .lines()
        .filter_map(|line| {
            if !line.trim_start().starts_with('|') {
                return None;
            }
            let cells: Vec<&str> = line.trim().trim_matches('|').split('|').map(str::trim).collect();
            if cells.len() < 2 {
                return None;
            }
            let path = cells[0].trim_matches('`');
            if !path.chars().next().is_some_and(|c| c.is_ascii_lowercase()) {
                return None;
            }
            if !path.chars().all(|c| {
                c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '.' | '[' | ']')
            }) {
                return None;
            }
            Some((path.to_string(), cells[1].to_string()))
        })
        .collect()
}

/// 按路径取值；`[]` 表示取数组首项。
fn resolve<'a>(root: &'a Value, path: &str) -> Option<&'a Value> {
    let mut current = root;
    for segment in path.split('.') {
        match segment.strip_suffix("[]") {
            Some(key) => current = current.get(key)?.as_array()?.first()?,
            None => current = current.get(segment)?,
        }
    }
    Some(current)
}

/// 校验 `SCHEMA.md` 中声明的 JSON 类型。
fn type_matches(value: &Value, declared: &str) -> bool {
    match declared {
        "整数" => matches!(value, Value::Int(_)),
        "字符串" => matches!(value, Value::String(_)),
        "布尔" => matches!(value, Value::Bool(_)),
        "对象" => matches!(value, Value::Object(_)),
        "数组" => matches!(value, Value::Array(_)),
        "字符串或空值" => matches!(value, Value::String(_) | Value::Null),
        "整数或空值" => matches!(value, Value::Int(_) | Value::Null),
        "对象或空值" => matches!(value, Value::Object(_) | Value::Null),
        other => panic!("SCHEMA.md 使用了未知类型 {other}"),
    }
}

/// 收集 JSON 中实际出现的全部字段路径；自由字段与字符串二维数组不展开。
fn collect_paths(value: &Value, prefix: &str, out: &mut Vec<String>) {
    match value {
        Value::Object(entries) => {
            for (key, child) in entries {
                let path = if prefix.is_empty() { key.clone() } else { format!("{prefix}.{key}") };
                out.push(path.clone());
                if path == "extras[].fields" {
                    continue;
                }
                collect_paths(child, &path, out);
            }
        }
        Value::Array(items) => {
            let Some(first) = items.first() else { return };
            if matches!(first, Value::Array(_)) {
                return;
            }
            let path = format!("{prefix}[]");
            out.push(path.clone());
            collect_paths(first, &path, out);
        }
        _ => {}
    }
}

fn locator(node: u32) -> NodeLocator {
    NodeLocator {
        doc: DocId(3),
        node,
        revision: 7,
        path: vec![
            PathStep { tag: "html".to_string(), index: 0 },
            PathStep { tag: "head".to_string(), index: 0 },
            PathStep { tag: "title".to_string(), index: 0 },
        ],
    }
}

/// 构造一个每组都有数据的快照，便于表格逐项解析。
fn sample_snapshot() -> SemanticSnapshot {
    let node = locator(12);
    let mut fields = Value::object();
    fields.insert("价格", Value::Int(1280));
    fields.insert("币种", Value::String("元".to_string()));

    SemanticSnapshot {
        format_version: 1,
        doc: DocRef { task_id: TaskId(7), doc_id: DocId(3), revision: 7 },
        url: "https://example.test/flights".to_string(),
        title: Some("航班列表".to_string()),
        title_locator: Some(node.clone()),
        title_hidden: true,
        title_hidden_reason: Some(HiddenReason::VisibilityHidden),
        landmarks: vec![Landmark {
            kind: "navigation".to_string(),
            label: Some("主导航".to_string()),
            node: node.clone(),
            hidden: false,
            hidden_reason: None,
        }],
        headings: vec![Heading {
            level: 1,
            text: "航班列表".to_string(),
            node: node.clone(),
            hidden: false,
            hidden_reason: None,
        }],
        blocks: vec![Block {
            kind: BlockKind::Paragraph,
            text: "今天有折扣".to_string(),
            level: Some(2),
            node: node.clone(),
            hidden: false,
            hidden_reason: None,
        }],
        links: vec![Link {
            text: "详情".to_string(),
            href: "https://example.test/detail".to_string(),
            same_origin: true,
            rel: "nofollow".to_string(),
            download: false,
            node: node.clone(),
            hidden: false,
            hidden_reason: None,
        }],
        forms: vec![Form {
            action: "/search".to_string(),
            method: "get".to_string(),
            fields: vec![Field {
                name: "city".to_string(),
                field_type: "select".to_string(),
                required: true,
                placeholder: None,
                autocomplete: Some("address-level2".to_string()),
                label: Some("城市".to_string()),
                options: vec![("sh".to_string(), "上海".to_string())],
                node: node.clone(),
                hidden: true,
                hidden_reason: Some(HiddenReason::AriaHidden),
            }],
            node: node.clone(),
            hidden: false,
            hidden_reason: None,
        }],
        tables: vec![Table {
            headers: vec!["航班".to_string()],
            rows: vec![vec!["MU5101".to_string()]],
            node: node.clone(),
            hidden: false,
            hidden_reason: None,
        }],
        images: vec![Image {
            alt: "广告".to_string(),
            src: "https://example.test/a.png".to_string(),
            width: Some("320".to_string()),
            height: None,
            loading: Some("lazy".to_string()),
            needs_paint: false,
            node: node.clone(),
            hidden: false,
            hidden_reason: None,
        }],
        extras: vec![ExtraRecord {
            schema: "flight.price".to_string(),
            fields,
            source: Source {
                task_id: TaskId(7),
                snapshot_id: Some("snap-7-r7-s2".to_string()),
                url: "https://example.test/flights".to_string(),
                node: node.clone(),
                extractor: "rule".to_string(),
                extractor_version: "1.0.0".to_string(),
            },
            node: node.clone(),
            hidden: true,
            hidden_reason: Some(HiddenReason::DisplayNone),
        }],
        provenance: Provenance {
            extractor: "rule".to_string(),
            extractor_version: "1.0.0".to_string(),
            model: None,
            time_ms: None,
        },
    }
}

#[test]
fn 快照字段与文档表格逐项一致() {
    let rows = schema_rows();
    assert!(rows.len() > 100, "SCHEMA.md 表格行数异常：{}", rows.len());

    let json = sample_snapshot().to_json();
    let expected_top: Vec<String> = rows
        .iter()
        .filter(|(path, _)| !path.contains('.') && !path.contains('['))
        .map(|(path, _)| path.clone())
        .collect();
    let actual_top: Vec<String> = json
        .as_object()
        .expect("顶层必须是对象")
        .iter()
        .map(|(key, _)| key.clone())
        .collect();
    assert_eq!(actual_top, expected_top, "顶层键序必须与 SCHEMA.md 一致");

    for (path, declared) in &rows {
        let value = resolve(&json, path).unwrap_or_else(|| panic!("SCHEMA.md 声明的字段 {path} 不存在"));
        assert!(type_matches(value, declared), "字段 {path} 的类型应为 {declared}");
    }

    let mut actual_paths = Vec::new();
    collect_paths(&json, "", &mut actual_paths);
    actual_paths.sort();
    let mut expected_paths: Vec<String> = rows.iter().map(|(path, _)| path.clone()).collect();
    expected_paths.sort();
    assert_eq!(actual_paths, expected_paths, "JSON 中存在表格未声明或表格中存在实现缺失的字段");
}

#[test]
fn 同一快照两次序列化字节相同() {
    let snapshot = sample_snapshot();
    assert_eq!(zl_json::to_string(&snapshot.to_json()), zl_json::to_string(&snapshot.to_json()));
}

#[test]
fn 版本与测试时间字段符合约定() {
    let json = sample_snapshot().to_json();
    assert_eq!(json.get("format_version"), Some(&Value::Int(1)));
    let provenance = json.get("provenance").expect("应当有溯源分组");
    assert_eq!(provenance.get("time_ms"), Some(&Value::Null));
    assert_eq!(provenance.get("model"), Some(&Value::Null));
}

#[test]
fn 九个分组每条数据都带定位() {
    let json = sample_snapshot().to_json();
    for group in ["landmarks", "headings", "blocks", "links", "forms", "tables", "images", "extras"] {
        let entries = json.get(group).and_then(Value::as_array).unwrap_or_else(|| panic!("{group} 应当是数组"));
        assert!(!entries.is_empty(), "{group} 样例不应为空");
        for entry in entries {
            let node = entry.get("node").unwrap_or_else(|| panic!("{group} 的每条数据都要有 node"));
            assert!(node.get("doc").is_some(), "{group} 的定位缺少 doc");
            assert!(node.get("node").is_some(), "{group} 的定位缺少 node");
            assert!(node.get("revision").is_some(), "{group} 的定位缺少 revision");
            assert!(node.get("path").is_some(), "{group} 的定位缺少 path");
        }
    }
}
