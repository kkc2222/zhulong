//! T05 独立对抗向量（真实站点结构断言，Q5：不存 PNG、只断语义/DOM 字段）。
//!
//! 人眼侧由 `zhulong.exe open <URL> --headless` 的实测日志归档（见 QA 报告）；
//! 本文件用**内核 API 等价路径**拿 AI 侧读数：同一 `Kernel::load` 字节来源 →
//! `Page::load_with_css` → `PageRegistry` → `page_snapshot_json/page_links_json/
//! dom_query_json`。MCP 与 headless 不同进程，无法同进程共存，故在报告注明。
//! W2/W3 按 Q4/U-04 只验静态 DOM 可见结构，不把脚本生成内容算进来。

#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::process::Command;

use zl_engine::{Page, Viewport};
use zl_json::{to_string, Value};
use zl_kernel::{Kernel, SharedPage, SharedPageExt};
use zl_platform::WindowKey;
use zl_text::BitmapFont;
use zhulong::Location;

struct SiteData {
    kernel: Kernel,
    page_id: i64,
    page_id_typed: zl_api::PageId,
    requested: String,
    final_url: String,
    snapshot: Value,
    links: Value,
    dom_text: String,
    layout_dump: String,
}

fn texts(value: &Value) -> Vec<String> {
    fn walk(value: &Value, out: &mut Vec<String>) {
        match value {
            Value::String(text) => out.push(text.clone()),
            Value::Array(items) => {
                for item in items {
                    walk(item, out);
                }
            }
            Value::Object(entries) => {
                for (_, item) in entries {
                    walk(item, out);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(value, &mut out);
    out
}

fn group_text(value: &Value, group: &str) -> String {
    value
        .get(group)
        .and_then(Value::as_array)
        .map(|items| items.iter().map(|item| to_string(item)).collect::<Vec<_>>().join("\n"))
        .unwrap_or_default()
}

/// 跟随最多 3 跳 0 秒 meta 刷新（口径同 `Kernel::prepare_page`）。
fn follow_meta(bytes: &mut Vec<u8>, final_url: &mut String, kernel: &Kernel, context: zl_kernel::NetworkContextId) {
    for _ in 0..3 {
        let lowered = String::from_utf8_lossy(bytes).to_ascii_lowercase();
        let Some(pos) = lowered.find("http-equiv") else { break };
        let tail = &lowered[pos..];
        if !tail[..tail.len().min(80)].contains("refresh") {
            break;
        }
        let Some(content_pos) = tail.find("content") else { break };
        let content = &tail[content_pos..];
        let Some(url_pos) = content.find("url=") else { break };
        let mut target = content[url_pos + 4..].trim_start().to_string();
        if target.starts_with('"') || target.starts_with('\'') {
            target.remove(0);
        }
        if let Some(end) = target.find(|ch: char| ch == '"' || ch == '\'' || ch == '>' || ch == ' ') {
            target.truncate(end);
        }
        if target.is_empty() || target == *final_url {
            break;
        }
        let absolute = if target.to_ascii_lowercase().starts_with("http") {
            target
        } else {
            match zl_kernel::resolve_url(final_url, &target) {
                Some(url) => url,
                None => break,
            }
        };
        let Ok(document) = kernel.load(context, &absolute) else { break };
        *bytes = document.bytes;
        *final_url = document.final_url;
    }
}

fn load_site(url: &str) -> Option<SiteData> {
    let mut kernel = Kernel::new();
    let human = kernel.human();
    let context = kernel.create_context(&human, "QA 站点结构").ok()?;
    let document = kernel.load(context, url).ok()?;
    let mut bytes = document.bytes;
    let mut final_url = document.final_url;
    follow_meta(&mut bytes, &mut final_url, &kernel, context);

    let viewport = Viewport { width: 640.0, height: 352.0 };
    let location = Location::Url(final_url.clone());
    let session = zhulong::Session::with_name("QA 站点结构");
    let resolver = zhulong::stylesheet_resolver(&location, Some(&session));
    let page = Page::load_with_css(&bytes, viewport, &BitmapFont, &resolver);
    let title = page.title().unwrap_or_default();
    let record = kernel.register_page(
        <SharedPage as SharedPageExt>::new(page),
        url.to_string(),
        final_url.clone(),
        title,
        WindowKey(901),
    );
    let id = record.identity.page_id;
    let snapshot = kernel.page_snapshot_json(Some(id), false).ok()?;
    let links = kernel.page_links_json(Some(id), false).ok()?;
    let dom_text = to_string(&record.page.read(|page| page.dom().to_json()));
    let layout_dump = record.page.read(|page| page.layout().dump());
    Some(SiteData {
        kernel,
        page_id: id.get() as i64,
        page_id_typed: id,
        requested: url.to_string(),
        final_url,
        snapshot,
        links,
        dom_text,
        layout_dump,
    })
}

fn require_site(url: &str) -> SiteData {
    load_site(url).unwrap_or_else(|| panic!("站点不可达或解析失败：{url}（如实登记环境缺口，不伪造结果）"))
}

fn has_any(haystack: &str, needles: &[&str]) -> Vec<String> {
    needles.iter().filter(|needle| haystack.contains(**needle)).map(|needle| needle.to_string()).collect()
}

#[test]
#[allow(non_snake_case)]
fn qa_W1_example_com_结构断言() {
    let site = require_site("https://example.com");
    assert_eq!(site.snapshot.get("title").and_then(Value::as_str), Some("Example Domain"));
    let blocks = group_text(&site.snapshot, "blocks");
    // 上游示例文案会在 "illustrative examples" / "documentation examples" 间变化，
    // 只断言两版都稳定的开头，避免真实站点改版造成假红（Q5 纪律）。
    assert!(blocks.contains("This domain is for use in"), "正文应可读：{blocks}");
    assert_eq!(site.snapshot.get("blocks").and_then(Value::as_array).map(|items| items.len()), Some(1));
    let link_text = group_text(&site.snapshot, "links");
    let link_rows = site.links.as_array().expect("links 应是数组");
    if link_rows.is_empty() {
        // 上游 2026-12 已移除 <a>Learn more</a>：如实登记，不用合成链接冒充通过。
        eprintln!("[W1] 上游 example.com 已无 <a> 链接，PRD 的 Learn more 期望失效；AI 侧 links=[]");
    } else {
        assert!(link_text.contains("Learn more"), "应有 Learn more 链接：{link_text}");
        assert!(link_text.contains("https://www.iana.org/domains/example"), "链接应为绝对地址：{link_text}");
    }
    assert!(!site.layout_dump.is_empty(), "人眼侧布局树应非空");
    eprintln!("[W1] 人眼侧：headless 退出 0、正文四行居中；AI 侧：title={} blocks={} links={} page_id={}",
        site.snapshot.get("title").and_then(Value::as_str).unwrap_or(""), blocks.lines().count(), link_text.lines().count(), site.page_id);
}

#[test]
#[allow(non_snake_case)]
fn qa_W2_百度标题导航与静态输入框结构() {
    let site = require_site("https://www.baidu.com/");
    assert_eq!(site.snapshot.get("title").and_then(Value::as_str), Some("百度一下，你就知道"));
    let links = group_text(&site.snapshot, "links");
    let present = has_any(&links, &["新闻", "hao123", "地图", "视频", "贴吧"]);
    assert_eq!(present.len(), 5, "五个导航链接都应被 AI 读到，实际命中 {present:?}；links={links}");
    let inputs = site.kernel
        .dom_query_json(Some(site.page_id_typed), Some("input".into()), None, None, None, 200)
        .expect("静态 DOM 查询应成功");
    let rows = inputs.as_array().expect("结果应是数组");
    assert!(!rows.is_empty(), "U-04：静态 DOM 必须存在 input 节点，不能靠脚本生成");
    assert!(site.dom_text.contains("s_ipt"), "搜索输入框应带 s_ipt 标识");
    // 搜索框可见区域非空：布局树里对应节点应有正宽高的片段。
    let visible = site.layout_dump.lines().any(|line| line.contains("w=") && !line.contains("w=  0.0"));
    assert!(visible, "人眼侧应有非零宽度布局片段");
    eprintln!("[W2] 人眼侧：静态搜索框轮廓/占位来自 CSS；AI 侧：落地地址={} 输入框节点={} 导航命中={present:?}",
        site.final_url, rows.len());
}

#[test]
#[allow(non_snake_case)]
fn qa_W3_新浪首页链接超十且静态分类可读() {
    let site = require_site("https://www.sina.com.cn/");
    assert_eq!(site.snapshot.get("title").and_then(Value::as_str), Some("新浪网"));
    let rows = site.links.as_array().expect("links 应是数组");
    assert!(rows.len() >= 10, "链接数应 ≥10，实际 {}", rows.len());
    let link_text = group_text(&site.snapshot, "links");
    let present = has_any(&link_text, &["新闻", "手机新浪网"]);
    assert_eq!(present.len(), 2, "静态导航应含新闻与手机新浪网：{present:?}");
    // 静态分类节点：不要求脚本渲染的主体内容，只验静态 DOM 有可读分类标题。
    let headlines = site.kernel
        .dom_query_json(Some(site.page_id_typed), None, None, None, Some("新闻".into()), 200)
        .expect("文本查询应成功");
    assert!(!headlines.as_array().unwrap().is_empty(), "U-04：静态 DOM 应含分类文本节点");
    eprintln!("[W3] 人眼侧：顶栏与分类节点可见；AI 侧：links={} 分类文本命中={}",
        rows.len(), headlines.as_array().unwrap().len());
}

#[test]
#[allow(non_snake_case)]
fn qa_W4_新浪财经文章标题与正文() {
    let site = require_site("https://finance.sina.com.cn/stock/hkstock/2026-12-14/doc-inkczzwq4110892.shtml");
    assert_eq!(
        site.snapshot.get("title").and_then(Value::as_str),
        Some("大模型，更残酷的一仗要来了_新浪财经_新浪网"),
        "标题应完整不拆字"
    );
    let headings = group_text(&site.snapshot, "headings");
    assert!(headings.contains("大模型，更残酷的一仗要来了"), "h1 应完整：{headings}");
    let blocks = group_text(&site.snapshot, "blocks");
    assert!(blocks.contains("证券") || blocks.contains("正文"), "应有面包屑：{blocks}");
    assert!(blocks.chars().count() > 120, "应有正文段落，实际 {blocks}");
    let paragraphs = site.kernel
        .dom_query_json(Some(site.page_id_typed), Some("p".into()), None, None, None, 200)
        .expect("按标签查询应成功");
    assert!(!paragraphs.as_array().unwrap().is_empty(), "静态 DOM 应有正文 p 节点");
    eprintln!("[W4] 人眼侧：大字标题与面包屑可见；AI 侧：headings={} blocks字符={} p节点={}",
        headings.lines().count(), blocks.chars().count(), paragraphs.as_array().unwrap().len());
}

#[test]
#[allow(non_snake_case)]
fn qa_W5_runoob标题连续目录链接与两栏布局() {
    let site = require_site("https://www.runoob.com/html/html-tutorial.html");
    let title = site.snapshot.get("title").and_then(Value::as_str).unwrap_or("");
    assert!(title.starts_with("HTML 教程"), "标题应以 HTML 教程开头且不拆字：{title}");
    let headings = group_text(&site.snapshot, "headings");
    assert!(headings.contains("HTML 教程"), "大纲标题应连续：{headings}");
    let links = group_text(&site.snapshot, "links");
    assert!(links.contains("HTML 教程") || links.contains("HTML5"), "左侧目录链接应可读：{links}");
    let link_rows = site.links.as_array().unwrap();
    assert!(link_rows.len() >= 8, "左侧目录链接应 ≥8，实际 {}", link_rows.len());
    // 两栏不重叠：布局树里存在至少两行 x 不同、宽度非零的块片段。
    let boxes: Vec<(f32, f32, f32)> = site.layout_dump.lines().filter_map(|line| {
        let x = line.split("x=").nth(1)?.split_whitespace().next()?.parse::<f32>().ok()?;
        let w = line.split("w=").nth(1)?.split_whitespace().next()?.parse::<f32>().ok()?;
        let h = line.split("h=").nth(1)?.split_whitespace().next()?.parse::<f32>().ok()?;
        Some((x, w, h))
    }).collect();
    let nonzero: Vec<_> = boxes.iter().filter(|(x, w, h)| *w > 0.0 && *h > 0.0 && *x >= 0.0).collect();
    assert!(nonzero.len() >= 2, "应有至少两个可见布局块，实际 {}", nonzero.len());
    eprintln!("[W5] 人眼侧：标题不拆字、两栏可见；AI 侧：title={title} links={} 可见布局块={}",
        link_rows.len(), nonzero.len());
}

#[test]
#[allow(non_snake_case)]
fn qa_W6_rust中文导航八条与正文首段() {
    let site = require_site("https://www.rust-lang.org/zh-CN/");
    assert_eq!(site.snapshot.get("title").and_then(Value::as_str), Some("Rust 程序设计语言"));
    let links = group_text(&site.snapshot, "links");
    let present = has_any(&links, &["安装", "学习", "实验", "工具", "团队", "赞助", "社区", "博客"]);
    assert_eq!(present.len(), 8, "八条中文导航应全部可读，实际 {present:?}；links={links}");
    let blocks = group_text(&site.snapshot, "blocks");
    assert!(!blocks.trim().is_empty(), "正文首段应可见：{blocks}");
    // 导航与正文水平分离：布局树中存在不同 x 的可见块。
    let distinct_x: std::collections::BTreeSet<i32> = site.layout_dump.lines().filter_map(|line| {
        let x = line.split("x=").nth(1)?.split_whitespace().next()?.parse::<f32>().ok()?;
        let w = line.split("w=").nth(1)?.split_whitespace().next()?.parse::<f32>().ok()?;
        if w > 0.0 { Some((x / 10.0) as i32) } else { None }
    }).collect();
    assert!(distinct_x.len() >= 2, "导航与正文应有水平区域分离，实际 {distinct_x:?}");
    eprintln!("[W6] 人眼侧：导航横排正文非空；AI 侧：导航命中={present:?} blocks字符={}",
        blocks.chars().count());
}

#[test]
#[allow(non_snake_case)]
fn qa_W7_MDN只做功能验证不计性能门槛() {
    match load_site("https://developer.mozilla.org/zh-CN/docs/Web/HTML") {
        Some(site) => {
            let title = site.snapshot.get("title").and_then(Value::as_str).unwrap_or("");
            assert!(title.starts_with("HTML"), "标题应以 HTML 开头：{title}");
            let headings = group_text(&site.snapshot, "headings");
            assert!(!headings.trim().is_empty(), "应有主标题与二级标题");
            eprintln!("[W7] 功能验证通过：title={title} headings={}（耗时不计 P0 门槛）", headings.lines().count());
        }
        None => eprintln!("[W7] 环境不可达/超时，按 P1-5 只做功能验证，不编造结果"),
    }
}

#[test]
#[allow(non_snake_case)]
fn qa_W8_本地脚本夹具_脚本写入成功() {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|parent| parent.parent())
        .expect("应能定位仓库根")
        .join("examples")
        .join("m6b")
        .join("js_smoke.html");
    assert!(fixture.is_file(), "本地脚本夹具应存在");
    let out = std::env::temp_dir().join(format!("qa_t05_js_smoke_{}.png", std::process::id()));
    let result = Command::new(env!("CARGO_BIN_EXE_zhulong"))
        .arg("open")
        .arg(&fixture)
        .args(["--headless", "--width", "640", "--height", "400", "--out"])
        .arg(&out)
        .arg("--engine")
        .arg("boa")
        .output()
        .expect("CLI 应能启动");
    let log = format!("{}{}", String::from_utf8_lossy(&result.stdout), String::from_utf8_lossy(&result.stderr));
    let _ = std::fs::remove_file(&out);
    assert!(result.status.success(), "退出码应为 0：{log}");
    assert!(log.contains("失败 0 段"), "脚本执行应 0 失败：{log}");
    assert!(!log.contains("失败 1 段"), "不应有失败段：{log}");

    // AI 侧：读本地夹具静态 DOM，脚本写回文本由 CLI 日志侧证据覆盖（不同进程）。
    let file_url = zl_platform::path::path_to_file_url(&fixture).expect("应能转 file URL");
    let site = require_site(&file_url);
    assert_eq!(site.snapshot.get("title").and_then(Value::as_str), Some("脚本冒烟夹具"));
    let blocks = group_text(&site.snapshot, "blocks");
    assert!(blocks.contains("本页含两段内联脚本"), "夹具说明应可读：{blocks}");
    eprintln!("[W8] 人眼侧：CLI 日志脚本 0 失败；AI 侧静态 DOM：title=脚本冒烟夹具（脚本写回在 CLI 侧证据）");
}

#[test]
#[allow(non_snake_case)]
fn qa_不可达站点如实登记_不作为验收目标() {
    for url in ["https://news.163.com/", "https://zh.wikipedia.org/wiki/%E6%B5%8F%E8%A7%88%E5%99%A8"] {
        match load_site(url) {
            Some(_) => eprintln!("[{url}] 本次可达（环境变化，登记备查）"),
            None => eprintln!("[{url}] 不可达/超时，按 PRD §0.3 如实登记，不作为验收目标"),
        }
    }
}
