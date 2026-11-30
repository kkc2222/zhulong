//! A8 / C-21 **独立**验收：`Dom::to_json` / `StyleTree::to_json` / `LayoutTree::to_json`
//! 三个序列化器的**结构等价性**交叉验证。
//!
//! # 独立性声明
//!
//! 本文件**不使用**任何被测的 `to_json` 输出来推导期望值：
//! - 「期望值」全部来自三个 crate 的**既有公开 API**（`Dom::get` / `NodeKind` /
//!   `Element` / `StyleTree::get` / `Style` / `LayoutTree` / `Fragment` / `Rect`）；
//! - 交叉验证用 **Python 标准库 `json` 模块**（一个与 `zl-json` 完全独立的实现）
//!   解析产物并逐项比对，同时核对**键序**与 **`Int` / `Float` 的区分**。
//!
//! Python 侧还额外检查：原始字节里中文是**裸 UTF-8**（不是 `\uXXXX` 转义）。
//!
//! 依据：设计文档 §5.10「导出格式 v1」的「键序 / 整数 / 浮点」三行约定，
//! 与 C-21 裁定（序列化器放在数据所在的 crate）。

use std::path::PathBuf;
use std::process::{Command, Stdio};

use zl_css::compute_styles;
use zl_dom::{Dom, Element, NodeId, NodeKind};
use zl_json::Value;
use zl_layout::layout_viewport;
use zl_text::BitmapFont;

// ===== 独立构造的 DOM（含中文、属性、嵌套、注释）=====

fn build_dom() -> Dom {
    let mut dom = Dom::new();
    let doc = dom.document();
    let html = dom.alloc(NodeKind::Element(Element {
        tag: "html".to_string(),
        attrs: vec![
            ("lang".to_string(), "zh-CN".to_string()),
            ("data-build".to_string(), "42".to_string()),
        ],
    }));
    let body = dom.alloc(NodeKind::Element(Element {
        tag: "body".to_string(),
        attrs: vec![("class".to_string(), "页面 主体".to_string())],
    }));
    let paragraph = dom.alloc(NodeKind::Element(Element {
        tag: "p".to_string(),
        attrs: vec![("id".to_string(), "简介".to_string())],
    }));
    let text = dom.alloc(NodeKind::Text("你好，世界 —— 烛龙 ✅".to_string()));
    let span = dom.alloc(NodeKind::Element(Element {
        tag: "span".to_string(),
        attrs: vec![],
    }));
    let span_text = dom.alloc(NodeKind::Text("嵌套文本".to_string()));
    let comment = dom.alloc(NodeKind::Comment("注释内容".to_string()));

    dom.append(doc, html);
    dom.append(html, body);
    dom.append(body, paragraph);
    dom.append(paragraph, text);
    dom.append(paragraph, span);
    dom.append(span, span_text);
    dom.append(body, comment);
    dom
}

// ===== 真值（全部来自既有公开 API，不经过 to_json）=====

fn dom_truth(dom: &Dom) -> Value {
    let mut nodes = Vec::new();
    for index in 0..dom.len() {
        let id = NodeId(index as u32);
        let node = dom.get(id);
        let mut entry = Value::object();
        entry.insert("index", Value::Int(index as i64));
        match &node.kind {
            NodeKind::Document => {
                entry.insert("kind", Value::String("Document".to_string()));
                entry.insert("tag", Value::Null);
                entry.insert("attrs", Value::Array(Vec::new()));
                entry.insert("text", Value::Null);
            }
            NodeKind::Element(element) => {
                entry.insert("kind", Value::String("Element".to_string()));
                entry.insert("tag", Value::String(element.tag.clone()));
                let attrs: Vec<Value> = element
                    .attrs
                    .iter()
                    .map(|(name, value)| {
                        let mut pair = Value::object();
                        pair.insert("name", Value::String(name.clone()));
                        pair.insert("value", Value::String(value.clone()));
                        pair
                    })
                    .collect();
                entry.insert("attrs", Value::Array(attrs));
                entry.insert("text", Value::Null);
            }
            NodeKind::Text(content) => {
                entry.insert("kind", Value::String("Text".to_string()));
                entry.insert("tag", Value::Null);
                entry.insert("attrs", Value::Array(Vec::new()));
                entry.insert("text", Value::String(content.clone()));
            }
            NodeKind::Comment(content) => {
                entry.insert("kind", Value::String("Comment".to_string()));
                entry.insert("tag", Value::Null);
                entry.insert("attrs", Value::Array(Vec::new()));
                entry.insert("text", Value::String(content.clone()));
            }
        }
        entry.insert(
            "parent",
            match node.parent {
                Some(parent) => Value::Int(i64::from(parent.0)),
                None => Value::Null,
            },
        );
        entry.insert(
            "children",
            Value::Array(
                node.children
                    .iter()
                    .map(|child| Value::Int(i64::from(child.0)))
                    .collect(),
            ),
        );
        nodes.push(entry);
    }
    Value::Array(nodes)
}

fn styles_truth(dom: &Dom, styles: &zl_css::StyleTree) -> Value {
    let mut entries = Vec::new();
    for index in 0..dom.len() {
        let id = NodeId(index as u32);
        let mut entry = Value::object();
        entry.insert("index", Value::Int(index as i64));
        match styles.get(id) {
            Some(style) => {
                entry.insert("has_style", Value::Bool(true));
                entry.insert("display", Value::String(format!("{:?}", style.display)));
            }
            None => {
                entry.insert("has_style", Value::Bool(false));
                entry.insert("display", Value::Null);
            }
        }
        entries.push(entry);
    }
    Value::Array(entries)
}

fn rect_truth(rect: &zl_geom::Rect) -> Value {
    let mut out = Value::object();
    out.insert("x", Value::Float(f64::from(rect.x)));
    out.insert("y", Value::Float(f64::from(rect.y)));
    out.insert("width", Value::Float(f64::from(rect.width)));
    out.insert("height", Value::Float(f64::from(rect.height)));
    out
}

fn edges_truth(edges: &zl_geom::Edges<f32>) -> Value {
    let mut out = Value::object();
    out.insert("top", Value::Float(f64::from(edges.top)));
    out.insert("right", Value::Float(f64::from(edges.right)));
    out.insert("bottom", Value::Float(f64::from(edges.bottom)));
    out.insert("left", Value::Float(f64::from(edges.left)));
    out
}

fn fragment_truth(fragment: &zl_layout::Fragment) -> Value {
    let mut out = Value::object();
    out.insert("kind", Value::String(format!("{:?}", fragment.kind)));
    out.insert(
        "node",
        match fragment.node {
            Some(node) => Value::Int(i64::from(node.0)),
            None => Value::Null,
        },
    );
    out.insert("rect", rect_truth(&fragment.rect));
    out.insert("flow_rect", rect_truth(&fragment.flow_rect));
    out.insert("margin", edges_truth(&fragment.margin));
    out.insert("padding", edges_truth(&fragment.padding));
    out.insert("border", edges_truth(&fragment.border));
    out.insert("baseline", Value::Float(f64::from(fragment.baseline)));
    out.insert("text", Value::String(fragment.text.clone()));
    out.insert(
        "clip",
        match fragment.clip {
            Some(clip) => rect_truth(&clip),
            None => Value::Null,
        },
    );
    out.insert(
        "children",
        Value::Array(fragment.children.iter().map(fragment_truth).collect()),
    );
    out
}

fn layout_truth(tree: &zl_layout::LayoutTree) -> Value {
    let mut out = Value::object();
    out.insert("content_width", Value::Float(f64::from(tree.content_width)));
    out.insert("content_height", Value::Float(f64::from(tree.content_height)));
    out.insert("root", fragment_truth(&tree.root));
    out
}

// ===== Python 交叉验证脚本（独立实现：标准库 json 模块）=====

const PYTHON_SCRIPT: &str = r#"
import json, os, sys

root = sys.argv[1]
failures = []

def check(cond, msg):
    if not cond:
        failures.append(msg)

def load(name):
    path = os.path.join(root, name)
    with open(path, 'r', encoding='utf-8') as handle:
        return json.load(handle)

def raw(name):
    with open(os.path.join(root, name), 'rb') as handle:
        return handle.read()

# ---------- 1. DOM ----------
dom = load('dom.json')
truth = load('dom_truth.json')
nodes = dom['nodes']
check(len(nodes) == len(truth), 'DOM 节点数 %d != 真值 %d' % (len(nodes), len(truth)))
for got, want in zip(nodes, truth):
    where = 'node[%d]' % want['index']
    check(got['id'] == want['index'], where + ' id 不一致')
    check(got['kind'] == want['kind'], where + ' kind: %r != %r' % (got['kind'], want['kind']))
    check(got['parent'] == want['parent'], where + ' parent 不一致')
    check(got['children'] == want['children'], where + ' children 不一致')
    check(isinstance(got['id'], int) and not isinstance(got['id'], bool),
          where + ' id 必须是整数')
    if want['kind'] == 'Element':
        check(list(got.keys()) == ['id', 'kind', 'tag', 'attrs', 'parent', 'children'],
              where + ' 键序不对: %r' % (list(got.keys()),))
        check(got['tag'] == want['tag'], where + ' tag 不一致')
        got_attrs = [[a['name'], a['value']] for a in got['attrs']]
        want_attrs = [[a['name'], a['value']] for a in want['attrs']]
        check(got_attrs == want_attrs, where + ' attrs 不一致: %r != %r' % (got_attrs, want_attrs))
        for attr in got['attrs']:
            check(list(attr.keys()) == ['name', 'value'], where + ' 属性键序不对')
    elif want['kind'] in ('Text', 'Comment'):
        check(list(got.keys()) == ['id', 'kind', 'text', 'parent', 'children'],
              where + ' 键序不对: %r' % (list(got.keys()),))
        check(got['text'] == want['text'], where + ' text 不一致')
    else:
        check(list(got.keys()) == ['id', 'kind', 'parent', 'children'],
              where + ' 键序不对: %r' % (list(got.keys()),))

# 父子关系自洽：parent 的 children 必须包含本节点。
for got in nodes:
    parent = got['parent']
    if parent is None:
        continue
    check(got['id'] in nodes[parent]['children'],
          'node %d 的 parent 是 %d，但父节点的 children 里没有它' % (got['id'], parent))

# 中文必须是裸 UTF-8，不是 \uXXXX 转义。
dom_bytes = raw('dom.json')
check('你好'.encode('utf-8') in dom_bytes, 'DOM 产物里中文应当是裸 UTF-8，不是 \\uXXXX 转义')
check(b'\\u4f60' not in dom_bytes, 'DOM 产物里不应出现 \\uXXXX 转义')

# ---------- 2. Styles ----------
styles = load('styles.json')
styles_truth = load('styles_truth.json')
entries = styles['styles']
check(len(entries) == len(styles_truth),
      'styles 条目数 %d != 真值 %d' % (len(entries), len(styles_truth)))
for got, want in zip(entries, styles_truth):
    where = 'styles[%d]' % want['index']
    check(got['node'] == want['index'], where + ' node 不一致')
    check(list(got.keys()) == ['node', 'style'], where + ' 键序不对: %r' % (list(got.keys()),))
    if want['has_style']:
        check(isinstance(got['style'], dict), where + ' style 应当是对象')
        style = got['style']
        check(style['display'] == want['display'], where + ' display 不一致')
        # Int / Float 必须区分：font_weight、z_index 是整数，其余数值是浮点。
        for key in ('font_weight', 'z_index'):
            check(isinstance(style[key], int) and not isinstance(style[key], bool),
                  where + ' ' + key + ' 必须是整数，实际 %r' % (style[key],))
        for key in ('font_size', 'flex_grow', 'flex_shrink', 'gap'):
            check(isinstance(style[key], float), where + ' ' + key + ' 必须是浮点，实际 %r' % (style[key],))
        for edge in ('margin', 'padding'):
            for side in ('top', 'right', 'bottom', 'left'):
                value = style[edge][side]
                if isinstance(value, str):
                    check(value == 'auto', where + ' ' + edge + '.' + side + ' 非法: %r' % (value,))
                else:
                    check(isinstance(value, dict), where + ' ' + edge + '.' + side + ' 应当是带标签的对象')
                    check(list(value.keys()) == ['px'], where + ' ' + edge + '.' + side + ' 键序不对')
                    check(isinstance(value['px'], float), where + ' ' + edge + '.' + side + '.px 必须是浮点')
        for edge in ('border_width',):
            for side in ('top', 'right', 'bottom', 'left'):
                check(isinstance(style[edge][side], float), where + ' ' + edge + '.' + side + ' 必须是浮点')
        for color in ('color', 'background'):
            for comp in ('r', 'g', 'b', 'a'):
                check(isinstance(style[color][comp], float), where + ' ' + color + '.' + comp + ' 必须是浮点')
            check(list(style[color].keys()) == ['r', 'g', 'b', 'a'], where + ' ' + color + ' 键序不对')
    else:
        check(got['style'] is None, where + ' 非元素节点的 style 必须是 null')

# ---------- 3. Layout ----------
layout = load('layout.json')
layout_want = load('layout_truth.json')
check(isinstance(layout['content_width'], float), 'content_width 必须是浮点')
check(isinstance(layout['content_height'], float), 'content_height 必须是浮点')
check(abs(layout['content_width'] - layout_want['content_width']) < 1e-6,
      'content_width 不一致')
check(abs(layout['content_height'] - layout_want['content_height']) < 1e-6,
      'content_height 不一致')
check(list(layout.keys()) == ['content_width', 'content_height', 'root'],
      'layout 顶层键序不对: %r' % (list(layout.keys()),))

def compare_fragment(got, want, where):
    expected_keys = ['kind', 'node', 'rect', 'flow_rect', 'margin', 'padding',
                     'border', 'baseline', 'text', 'clip', 'children']
    check(list(got.keys()) == expected_keys, where + ' 键序不对: %r' % (list(got.keys()),))
    check(got['kind'] == want['kind'], where + ' kind 不一致')
    check(got['node'] == want['node'], where + ' node 不一致')
    check(got['text'] == want['text'], where + ' text 不一致')
    if got['node'] is not None:
        check(isinstance(got['node'], int) and not isinstance(got['node'], bool),
              where + ' node 必须是整数或 null')
    for rect in ('rect', 'flow_rect'):
        for key in ('x', 'y', 'width', 'height'):
            check(isinstance(got[rect][key], float),
                  where + ' ' + rect + '.' + key + ' 必须是浮点，实际 %r' % (got[rect][key],))
            check(abs(got[rect][key] - want[rect][key]) < 1e-6,
                  where + ' ' + rect + '.' + key + ' 不一致')
    for edges in ('margin', 'padding', 'border'):
        for side in ('top', 'right', 'bottom', 'left'):
            check(isinstance(got[edges][side], float),
                  where + ' ' + edges + '.' + side + ' 必须是浮点')
            check(abs(got[edges][side] - want[edges][side]) < 1e-6,
                  where + ' ' + edges + '.' + side + ' 不一致')
    check(isinstance(got['baseline'], float), where + ' baseline 必须是浮点')
    check(abs(got['baseline'] - want['baseline']) < 1e-6, where + ' baseline 不一致')
    check(got['clip'] == want['clip'], where + ' clip 不一致')
    check(len(got['children']) == len(want['children']),
          where + ' 子片段数量不一致')
    for index, (child_got, child_want) in enumerate(zip(got['children'], want['children'])):
        compare_fragment(child_got, child_want, where + '/children[%d]' % index)

compare_fragment(layout['root'], layout_want['root'], 'root')

# ---------- 汇总 ----------
if failures:
    for message in failures:
        print('FAIL: ' + message)
    sys.exit(1)
print('OK: dom_nodes=%d styles=%d layout_children=%d'
      % (len(nodes), len(entries), len(layout['root']['children'])))
"#;

fn scratch_dir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("zl-qa-m5-a10-json-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("建临时目录");
    dir
}

fn write_json(dir: &PathBuf, name: &str, value: &Value) {
    std::fs::write(dir.join(name), zl_json::to_vec(value)).expect("写 JSON");
}

/// 跑 Python 交叉验证；返回 (是否通过, 标准输出, 标准错误)。
fn run_python(dir: &PathBuf) -> (bool, String, String) {
    let mut child = Command::new("python")
        .arg("-")
        .arg(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("找不到 python —— 交叉验证必须用独立的 json 实现，请安装 Python 3 后重跑");
    {
        use std::io::Write;
        let stdin = child.stdin.as_mut().expect("stdin");
        stdin.write_all(PYTHON_SCRIPT.as_bytes()).expect("写脚本");
    }
    let output = child.wait_with_output().expect("等 Python 退出");
    (
        output.status.success(),
        String::from_utf8_lossy(&output.stdout).to_string(),
        String::from_utf8_lossy(&output.stderr).to_string(),
    )
}

// ===== 测试 =====

#[test]
fn to_json三兄弟经Python独立交叉验证结构等价() {
    let dom = build_dom();
    let styles = compute_styles(&dom, &[], 800.0, 600.0);
    let tree = layout_viewport(&dom, &styles, 800.0, 600.0, &BitmapFont);

    let dir = scratch_dir();
    write_json(&dir, "dom.json", &dom.to_json());
    write_json(&dir, "dom_truth.json", &dom_truth(&dom));
    write_json(&dir, "styles.json", &styles.to_json(&dom));
    write_json(&dir, "styles_truth.json", &styles_truth(&dom, &styles));
    write_json(&dir, "layout.json", &tree.to_json());
    write_json(&dir, "layout_truth.json", &layout_truth(&tree));

    let (ok, stdout, stderr) = run_python(&dir);
    assert!(
        ok,
        "Python 交叉验证未通过。\n--- stdout ---\n{stdout}\n--- stderr ---\n{stderr}"
    );
    assert!(
        stdout.contains("OK:"),
        "Python 交叉验证没有给出 OK 结论：{stdout}"
    );
    println!("Python 交叉验证输出：{stdout}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn to_json两次调用字节相同_不含全局世系号() {
    let dom = build_dom();
    let first = zl_json::to_vec(&dom.to_json());
    let second = zl_json::to_vec(&dom.to_json());
    assert_eq!(first, second, "同一 DOM 两次导出必须逐字节相同");
    let text = String::from_utf8_lossy(&first).to_string();
    assert!(!text.contains("lineage"), "DOM 产物不得含全局世系号（会破坏字节确定性）");
}

#[test]
fn to_json_dom含中文属性与嵌套结构() {
    let dom = build_dom();
    let json = dom.to_json();
    let nodes = json.get("nodes").and_then(Value::as_array).expect("nodes 数组");
    assert_eq!(nodes.len(), dom.len());
    // 找到 <p> 节点，核对属性与中文。
    let paragraph = nodes
        .iter()
        .find(|node| node.get("tag") == Some(&Value::String("p".to_string())))
        .expect("应当有 p 节点");
    // 节点顺序：0=document 1=html 2=body 3=p 4=text 5=span 6=span_text 7=comment
    assert_eq!(paragraph.get("id"), Some(&Value::Int(3)));
    let attrs = paragraph.get("attrs").and_then(Value::as_array).expect("attrs");
    assert_eq!(attrs.len(), 1);
    assert_eq!(attrs[0].get("name"), Some(&Value::String("id".to_string())));
    assert_eq!(attrs[0].get("value"), Some(&Value::String("简介".to_string())));
    // 文本节点的中文保真。
    let text_node = nodes
        .iter()
        .find(|node| node.get("kind") == Some(&Value::String("Text".to_string())))
        .expect("应当有文本节点");
    assert_eq!(
        text_node.get("text"),
        Some(&Value::String("你好，世界 —— 烛龙 ✅".to_string()))
    );
}

#[test]
fn to_json_styles按节点下标顺序且非元素为null() {
    let dom = build_dom();
    let styles = compute_styles(&dom, &[], 800.0, 600.0);
    let json = styles.to_json(&dom);
    let entries = json.get("styles").and_then(Value::as_array).expect("styles 数组");
    assert_eq!(entries.len(), dom.len());
    for (index, entry) in entries.iter().enumerate() {
        assert_eq!(entry.get("node"), Some(&Value::Int(index as i64)));
    }
    // 文档根节点不是元素 → style 为 null。
    assert_eq!(entries[0].get("style"), Some(&Value::Null));
    // <html> 是元素 → 有样式，且 font_weight 是整数、font_size 是浮点。
    let html_style = entries[1].get("style").expect("html 的 style");
    assert!(html_style.get("font_weight").is_some());
    assert!(matches!(html_style.get("font_weight"), Some(Value::Int(_))));
    assert!(matches!(html_style.get("font_size"), Some(Value::Float(_))));
}

#[test]
fn to_json_layout根片段与内容尺寸() {
    let dom = build_dom();
    let styles = compute_styles(&dom, &[], 800.0, 600.0);
    let tree = layout_viewport(&dom, &styles, 800.0, 600.0, &BitmapFont);
    let json = tree.to_json();
    assert!(matches!(json.get("content_width"), Some(Value::Float(_))));
    assert!(matches!(json.get("content_height"), Some(Value::Float(_))));
    let root = json.get("root").expect("root");
    assert!(root.get("kind").is_some());
    assert!(root.get("children").and_then(Value::as_array).is_some());
    // 根片段里的矩形坐标必须是浮点（不是整数）。
    let rect = root.get("rect").expect("rect");
    assert!(matches!(rect.get("x"), Some(Value::Float(_))));
    assert!(matches!(rect.get("width"), Some(Value::Float(_))));
}
