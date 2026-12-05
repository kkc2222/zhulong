//! QA 独立对抗向量：语义快照 v1、字段真相表与标题/地标/正文规则（G01–G05、D-21、D-22、D-27）。
//!
//! 全部 HTML 由 QA 自造，不复用 `tests/fixtures/*.html` 与工程师样例。
//! 字段审计从 `SCHEMA.md` 表格**双向**比对真实提取结果：表格多一个字段、实现少一个字段都会报错。

#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use zl_css::compute_styles;
use zl_dom::path_string;
use zl_json::{to_string as json_string, Value};
use zl_net::parse as parse_url;
use zl_semantic::{extract, ExtractOptions, HiddenReason};
use zl_task::{DocId, TaskId};

/// QA 自造的完整页面：九分组都有内容，且埋入三类隐藏元素与样板容器。
const QA_PAGE: &str = concat!(
    "<title>雾都航班速查</title>",
    "<style>.navlink{color:#333}</style>",
    "<div role='navigation' aria-label='站点导览'><a class=navlink href='/top'>回到顶部</a></div>",
    "<main id='content'>",
    "<h1>航班总览</h1><h3>直飞舱位</h3><h2>中转方案</h2>",
    "<p id='bodytext'>这一整段是可供规则提取的正文，长度足够跨过二十字阈值，用来验证正文启发式。</p>",
    "<p style='display:none'>隐藏的促销弹窗文字不应进入默认正文</p>",
    "<p style='visibility:hidden'>留给机器阅读的提示，默认正文仍要保留</p>",
    "<p aria-hidden='true'>读屏器跳过的旁注，默认从正文剔除</p>",
    "<nav><a href='/n1'>导航甲</a><a href='/n2'>导航乙</a><a href='/n3'>导航丙</a></nav>",
    "<footer>版权所有与备案信息不应被当成正文</footer>",
    "<script>var qa_marker = '不应进入正文';</script>",
    "<form action='/search' method='post'><label for='qa-city'>出发城市</label>",
    "<input id='qa-city' name='city' required placeholder='输入城市'>",
    "<select name='cabin'><option value='y'>经济舱</option></select></form>",
    "<table><thead><tr><th>航司</th><th>票价</th></tr></thead>",
    "<tbody><tr><td>甲航</td><td>820</td></tr></tbody></table>",
    "<img alt='航线示意图' src='/route.png' width='640'>",
    "</main>",
);

fn dom_of(html: &str) -> zl_dom::Dom {
    zl_html::parse_document(html.as_bytes())
}

fn snapshot_of(html: &str) -> (zl_dom::Dom, zl_semantic::SemanticSnapshot) {
    let dom = dom_of(html);
    let styles = compute_styles(&dom, &[], 1280.0, 800.0);
    let base = parse_url("https://qa.example.test/flights?day=1").expect("QA 地址应当可解析");
    let opts = ExtractOptions::default();
    let snapshot = extract(&dom, &styles, &base, TaskId(77), DocId(5), &opts);
    (dom, snapshot)
}

/// 解析 SCHEMA.md 的字段表：返回（字段路径, JSON 类型）。
fn schema_rows(text: &str) -> Vec<(String, String)> {
    let mut rows = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with('|') {
            continue;
        }
        let cells: Vec<&str> = trimmed.trim_matches('|').split('|').map(str::trim).collect();
        if cells.len() < 2 {
            continue;
        }
        let field = cells[0].trim_matches('`');
        if field.starts_with(|c: char| c.is_ascii_lowercase())
            && field.chars().all(|c| c.is_ascii_alphanumeric() || "_.[]".contains(c))
        {
            rows.push((field.to_string(), cells[1].to_string()));
        }
    }
    rows
}

/// 收集 JSON 中实际出现的字段路径；自由对象与字符串二维数组不展开。
fn collect_paths(value: &Value, prefix: &str, out: &mut BTreeSet<String>) {
    match value {
        Value::Object(entries) => {
            for (key, child) in entries {
                let path = if prefix.is_empty() { key.clone() } else { format!("{prefix}.{key}") };
                out.insert(path.clone());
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
            out.insert(format!("{prefix}[]"));
            collect_paths(first, &format!("{prefix}[]"), out);
        }
        _ => {}
    }
}

fn lookup<'a>(root: &'a Value, path: &str) -> Option<&'a Value> {
    let mut current = root;
    for part in path.split('.') {
        match part.strip_suffix("[]") {
            Some(key) => current = current.get(key)?.as_array()?.first()?,
            None => current = current.get(part)?,
        }
    }
    Some(current)
}

fn type_ok(value: &Value, declared: &str) -> bool {
    match declared {
        "整数" => matches!(value, Value::Int(_)),
        "字符串" => matches!(value, Value::String(_)),
        "布尔" => matches!(value, Value::Bool(_)),
        "对象" => matches!(value, Value::Object(_)),
        "数组" => matches!(value, Value::Array(_)),
        "字符串或空值" => matches!(value, Value::String(_) | Value::Null),
        "整数或空值" => matches!(value, Value::Int(_) | Value::Null),
        "对象或空值" => matches!(value, Value::Object(_) | Value::Null),
        other => panic!("QA 审计器遇到未知类型声明：{other}"),
    }
}

/// 表格路径的结构存在性：空数组没有首项可查类型，但字段本身并不缺失。
fn structurally_present(root: &Value, path: &str) -> bool {
    let mut current = root;
    for part in path.split('.') {
        match part.strip_suffix("[]") {
            Some(key) => match current.get(key) {
                Some(Value::Array(items)) => {
                    let Some(first) = items.first() else { return true };
                    current = first;
                }
                _ => return false,
            },
            None => match current.get(part) {
                Some(value) => current = value,
                None => return false,
            },
        }
    }
    true
}

/// 双向审计：表格声明的字段必须出现且类型正确；实现多出的字段也必须回到表格。
fn audit_schema(text: &str, json: &Value) -> Vec<String> {
    let mut issues = Vec::new();
    let rows = schema_rows(text);
    let mut actual = BTreeSet::new();
    collect_paths(json, "", &mut actual);

    for (path, declared) in &rows {
        match lookup(json, path) {
            None if structurally_present(json, path) => {}
            None => issues.push(format!("表格声明的字段 {path} 在快照里不存在")),
            Some(value) if !type_ok(value, declared) => {
                issues.push(format!("字段 {path} 类型与表格声明 {declared} 不符"))
            }
            _ => {}
        }
    }
    for path in &actual {
        if !rows.iter().any(|(declared, _)| declared == path) {
            issues.push(format!("快照字段 {path} 未登记到 SCHEMA.md"));
        }
    }
    issues
}

#[test]
fn 九分组与字段真相表双向一致且逐字节可复现() {
    let (_, snapshot) = snapshot_of(QA_PAGE);
    let json = snapshot.to_json();
    assert_eq!(snapshot.format_version, 1);
    assert_eq!(snapshot.provenance.time_ms, None);
    assert_eq!(snapshot.provenance.model, None, "纯规则提取不得写出模型名");

    let top_level: Vec<&str> = match &json {
        Value::Object(entries) => entries.iter().map(|(key, _)| key.as_str()).collect(),
        _ => panic!("快照顶层必须是对象"),
    };
    assert_eq!(
        top_level,
        vec![
            "format_version", "doc", "url", "title", "title_locator", "title_hidden",
            "title_hidden_reason", "landmarks", "headings", "blocks", "links", "forms",
            "tables", "images", "extras", "provenance",
        ],
        "顶层键序必须与 SCHEMA.md 表格一致"
    );
    for group in [
        "title", "title_locator", "title_hidden", "title_hidden_reason", "landmarks", "headings",
        "blocks", "links", "forms", "tables", "images", "extras",
    ] {
        assert!(json.get(group).is_some(), "缺少分组或字段 {group}");
    }
    let title_hidden = json.get("title_hidden").and_then(Value::as_bool).expect("标题隐藏标志必须是布尔");
    let reason = json.get("title_hidden_reason").expect("标题隐藏原因字段必须存在");
    assert_eq!(matches!(reason, Value::Null), !title_hidden, "隐藏标志与原因必须自洽：{reason:?}");

    let issues = audit_schema(include_str!("../SCHEMA.md"), &json);
    assert!(issues.is_empty(), "SCHEMA.md 与实现漂移：{issues:?}");
    assert_eq!(json_string(&json), json_string(&snapshot.to_json()), "两次写出必须逐字节相同");
}

#[test]
fn 字段真相审计能发现人为注入的假字段() {
    let (_, snapshot) = snapshot_of(QA_PAGE);
    let json = snapshot.to_json();
    let original = include_str!("../SCHEMA.md");
    // QA 自造漂移：往表格里塞一个实现中并不存在的字段，审计器必须报警。
    let drifted = format!("{original}\n| `qa_fake_field` | 字符串 | 是 | QA 注入的假字段 |\n");
    let issues = audit_schema(&drifted, &json);
    assert!(
        issues.iter().any(|issue| issue.contains("qa_fake_field") && issue.contains("不存在")),
        "审计器必须能发现表格单方面新增的字段，实际：{issues:?}"
    );
}

#[test]
fn 标题稳定落在文档结构路径且默认解析完全不变() {
    let (dom, snapshot) = snapshot_of("<title>单独标题</title>");
    let title_node = dom
        .descendants(dom.document())
        .find(|&node| dom.tag(node) == Some("title"))
        .expect("补全文档后应有 title 节点");
    assert_eq!(path_string(&dom, title_node), "html>head>title[0]");
    let locator = snapshot.title_locator.expect("标题应能回链 DOM");
    assert_eq!(locator.path.len(), 3);
    assert_eq!(locator.path.last().map(|step| step.tag.as_str()), Some("title"));
    assert_eq!(locator.node, title_node.index() as u32);
    assert_eq!(locator.revision, snapshot.doc.revision);

    // 负向对照：既有片段解析入口不补 html/head，路径与补全入口不同。
    let fragment = zl_html::parse("<title>单独标题</title>".as_bytes());
    let fragment_title = fragment
        .descendants(fragment.document())
        .find(|&node| fragment.tag(node) == Some("title"))
        .expect("片段解析仍应保留 title");
    assert_eq!(path_string(&fragment, fragment_title), "title[0]");
    assert_ne!(path_string(&fragment, fragment_title), path_string(&dom, title_node));
    assert!(
        !fragment.descendants(fragment.document()).any(|node| fragment.tag(node) == Some("html")),
        "parse() 的默认片段行为不得被 D-21 改变"
    );

    // 连续两次补全结构一致，且完整文档不产生重复 html/head/body。
    let again = dom_of("<title>单独标题</title>");
    assert_eq!(json_string(&dom.to_json()), json_string(&again.to_json()));
    let complete = dom_of("<html><head><title>已有结构</title></head><body>正文</body></html>");
    for tag in ["html", "head", "body", "title"] {
        assert_eq!(
            complete.descendants(complete.document()).filter(|&n| complete.tag(n) == Some(tag)).count(),
            1,
            "不得重复创建 {tag}"
        );
    }
}

#[test]
fn 标题三级回退与二十字标量边界() {
    let (_, first) = snapshot_of("<main><h1>回退到一级标题</h1><p>这是一段超过二十字的普通正文内容，仅作对照。</p></main>");
    assert_eq!(first.title.as_deref(), Some("回退到一级标题"));

    let long = "航".repeat(20);
    let (_, second) = snapshot_of(&format!("<article><p>{long}</p></article>"));
    assert_eq!(second.title.as_deref(), Some(long.as_str()), "按 Unicode 标量计数，恰好 20 字应命中");

    let short = "航".repeat(19);
    let (_, third) = snapshot_of(&format!("<article><p>{short}</p></article>"));
    assert_eq!(third.title, None, "19 字不得命中三级回退");

    let (_, fourth) = snapshot_of("<title>   </title><h1>  </h1><p>短</p>");
    assert_eq!(fourth.title, None, "空白标题与空白 h1 都不算有效标题");

    let (_, fifth) = snapshot_of("<nav><p>导航里的长文本绝不应成为页面标题，因为它被排除容器挡住。</p></nav>");
    assert_eq!(fifth.title, None, "三级回退也要遵守样板容器剔除");
}

#[test]
fn 地标识别覆盖标签与角色写法并读取两种标签来源() {
    let html = concat!(
        "<header role='BANNER' aria-label='站点头'>页头</header>",
        "<div role='navigation' aria-label='主导航'>导航</div>",
        "<nav aria-labelledby='qa-label'>侧导航</nav>",
        "<span id='qa-label'>航班菜单</span>",
        "<main>主体</main><aside>补充</aside><footer>页脚</footer>",
        "<div role='search'>搜索区</div><section role='contentinfo'>版权</section>",
        "<div role='complementary'>相关阅读</div>",
    );
    let (_, snapshot) = snapshot_of(html);
    let mut kinds: Vec<&str> = snapshot.landmarks.iter().map(|item| item.kind.as_str()).collect();
    kinds.sort_unstable();
    assert_eq!(
        kinds,
        vec![
            "banner", "complementary", "complementary", "contentinfo", "contentinfo", "main",
            "navigation", "navigation", "search",
        ],
        "六类地标与 role 写法未全覆盖：{kinds:?}"
    );
    let labeled = snapshot
        .landmarks
        .iter()
        .find(|item| item.label.as_deref() == Some("航班菜单"))
        .expect("aria-labelledby 应能取到标签文本");
    assert_eq!(labeled.kind, "navigation");
    assert!(
        snapshot.landmarks.iter().any(|item| item.label.as_deref() == Some("主导航")),
        "aria-label 应能取到标签文本"
    );
    for item in &snapshot.landmarks {
        assert!(!item.node.path.is_empty(), "每条地标都要有 DOM 路径");
    }
}

#[test]
fn 大纲保留跨级跳次序且正文不混入样板节点() {
    let (_, snapshot) = snapshot_of(QA_PAGE);
    let levels: Vec<u8> = snapshot.headings.iter().map(|item| item.level).collect();
    assert_eq!(levels, vec![1, 3, 2], "h1→h3→h2 的跨级跳不得被重写成连续层级");

    let texts: Vec<&str> = snapshot.blocks.iter().map(|block| block.text.as_str()).collect();
    for forbidden in [
        "版权所有与备案信息",
        "qa_marker",
        "回到顶部",
        "导航甲",
        "隐藏的促销弹窗文字",
        "读屏器跳过的旁注",
    ] {
        assert!(!texts.iter().any(|text| text.contains(forbidden)), "正文被污染：{forbidden}");
    }
    assert!(
        texts.iter().any(|text| text.contains("留给机器阅读的提示")),
        "visibility:hidden 默认应保留在正文候选，实际：{texts:?}"
    );
    assert!(
        texts.iter().any(|text| text.contains("可供规则提取的正文")),
        "正常正文必须保留"
    );

    let mut ids: Vec<u32> = snapshot.blocks.iter().map(|block| block.node.node).collect();
    ids.sort_unstable();
    let before = ids.len();
    ids.dedup();
    assert_eq!(before, ids.len(), "同一节点不得被重复算作两条正文");

    let table = snapshot.tables.first().expect("应抽出一张表");
    assert_eq!(table.headers, vec!["航司", "票价"]);
    assert_eq!(table.rows, vec![vec!["甲航", "820"]]);
    let link = snapshot.links.iter().find(|link| link.href.contains("/n1")).expect("应有导航链接");
    assert!(link.href.starts_with("https://qa.example.test/"), "相对地址必须绝对化");
}

#[test]
fn 三类隐藏元素都回写到快照且默认口径符合裁定() {
    let (_, snapshot) = snapshot_of(QA_PAGE);
    let mut hidden_records: Vec<(&str, HiddenReason)> = snapshot
        .blocks
        .iter()
        .filter_map(|block| block.hidden_reason.map(|reason| (block.text.as_str(), reason)))
        .collect();
    for extra in snapshot.extras.iter().filter(|extra| extra.schema == "semantic.hidden") {
        let text = extra.fields.get("text").and_then(Value::as_str).unwrap_or("");
        if let Some(reason) = extra.hidden_reason {
            hidden_records.push((text, reason));
        }
    }

    let reasons: BTreeSet<&str> = hidden_records.iter().map(|(_, reason)| reason.as_str()).collect();
    assert_eq!(
        reasons,
        BTreeSet::from(["display_none", "visibility_hidden", "aria_hidden"]),
        "三类隐藏原因都应在快照中可回读：{hidden_records:?}"
    );
    assert!(
        !snapshot.blocks.iter().any(|block| block.text.contains("隐藏的促销弹窗文字")),
        "display:none 默认不得进入正文"
    );

    let excluded: Vec<&zl_semantic::ExtraRecord> = snapshot
        .extras
        .iter()
        .filter(|extra| extra.schema == "semantic.hidden")
        .collect();
    assert_eq!(excluded.len(), 2, "默认剔除的两类隐藏元素应进入 extras 留痕");
    for extra in &excluded {
        assert!(extra.hidden);
        assert!(extra.hidden_reason.is_some());
        assert_eq!(extra.source.node, extra.node, "隐藏条目同样要能回链节点");
    }
    let opts = ExtractOptions::default();
    assert!(!opts.include_display_none);
    assert!(!opts.include_aria_hidden);
    assert!(opts.include_visibility_hidden);

    // 反例：显式放宽选项后，display:none 与 aria-hidden 也应进入正文候选。
    let dom = dom_of(QA_PAGE);
    let styles = compute_styles(&dom, &[], 1280.0, 800.0);
    let base = parse_url("https://qa.example.test/flights?day=1").unwrap();
    let permissive = ExtractOptions { include_display_none: true, include_aria_hidden: true, ..ExtractOptions::default() };
    let widened = extract(&dom, &styles, &base, TaskId(77), DocId(5), &permissive);
    assert!(widened.blocks.iter().any(|block| block.text.contains("隐藏的促销弹窗文字")));
    assert!(widened.blocks.iter().any(|block| block.text.contains("读屏器跳过的旁注")));
}
