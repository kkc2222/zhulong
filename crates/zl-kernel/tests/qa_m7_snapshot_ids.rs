//! QA Round 2 补验：快照编号全分组回填与多任务交错不串号（D-29 / K-A2 / K-01）。
//!
//! 页面、任务交错顺序与命名空间均为 QA 自造；数据根隔离到临时目录。

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use zl_kernel::{FixedClock, Kernel, KernelConfig, Mode, TaskId, TaskSpec};
use zl_principal::PrincipalId;
use zl_task::{Action, DocId, Step};

fn data_root(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("zhulong-qa-m7-ids-{}-{}", std::process::id(), label));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    std::env::set_var("ZHULONG_DATA_DIR", &dir);
    dir
}

fn kernel(root: PathBuf) -> Kernel {
    let cfg = KernelConfig { data_root: Some(root), ..KernelConfig::default() };
    Kernel::with_config_and_clock(cfg, Arc::new(FixedClock::new(2_120_000)))
}

fn task(k: &mut Kernel, name: &str, html: &str, url: &str) -> (TaskId, DocId) {
    let id = k.create_task(
        PrincipalId::HUMAN,
        TaskSpec { name: name.to_string(), mode: Mode::Semantic, ..TaskSpec::default() },
    ).unwrap();
    let doc = k.attach_document(PrincipalId::HUMAN, id, url, html.as_bytes()).unwrap();
    k.submit_task(PrincipalId::HUMAN, id).unwrap();
    (id, doc)
}

fn step(k: &mut Kernel, id: TaskId, seq: u32) {
    k.run_step(PrincipalId::HUMAN, id, Step { seq, actions: vec![Action::Wait { ms: 0 }], template: None }).unwrap();
}

#[test]
fn 九分组非标题记录的来源也都带真实快照编号() {
    let root = data_root("全分组");
    let mut k = kernel(root.clone());
    let html = concat!(
        "<html><head><title>QA编号页</title></head><body>",
        "<nav aria-label='主导航'><a href='/qa'>问答入口</a></nav>",
        "<main><h1>航线主线</h1><p>这是一段足够长的正文，用于验证所有分组的来源都带真实快照编号。</p>",
        "<form action='/qa' method='post'><input name='q'></form>",
        "<table><thead><tr><th>航司</th></tr></thead><tbody><tr><td>甲航</td></tr></tbody></table>",
        "<img alt='示意图' src='/qa.png'>",
        "<p style='display:none'>被隐藏的额外记录</p></main></body></html>"
    );
    let (id, doc) = task(&mut k, "QA全分组编号", html, "https://qa.example.test/all-groups");
    step(&mut k, id, 4);

    let snapshot = k.semantic_snapshot(id, doc).unwrap();
    let expected = format!("snap-{}-r{}-s4", id.0, snapshot.doc.revision);
    assert_eq!(k.semantic_snapshot_id(id, doc), Some(expected.as_str()));
    assert!(!snapshot.landmarks.is_empty() && !snapshot.headings.is_empty() && !snapshot.blocks.is_empty());
    assert!(!snapshot.links.is_empty() && !snapshot.forms.is_empty() && !snapshot.tables.is_empty());
    assert!(!snapshot.images.is_empty() && !snapshot.extras.is_empty(), "夹具应覆盖全部九分组");

    let count = k.bridge_to_kb(PrincipalId::HUMAN, id, doc, "qa全分组", None).unwrap();
    let kb = zl_kb::KnowledgeBase::open(&root, PrincipalId::HUMAN, "qa全分组").unwrap();
    let records = kb.query(&zl_kb::Query::default());
    assert_eq!(records.len(), count);
    let schemas: BTreeSet<&str> = records.iter().map(|record| record.schema.as_str()).collect();
    for required in [
        "semantic.title", "semantic.landmark", "semantic.heading", "semantic.block",
        "semantic.link", "semantic.form", "semantic.table", "semantic.image", "semantic.hidden",
    ] {
        assert!(schemas.contains(required), "缺少分组记录 {required}：{schemas:?}");
    }
    for record in &records {
        assert_eq!(record.source.snapshot_id.as_deref(), Some(expected.as_str()),
            "schema {} 的记录未回链真实快照编号", record.schema);
        assert_eq!(record.source.task_id, id);
        assert_eq!(record.source.url, "https://qa.example.test/all-groups");
        assert!(!record.source.node.path.is_empty());
    }
}

#[test]
fn 两个语义任务交错多步桥接时编号按任务文档各自归属() {
    let root = data_root("交错编号");
    let mut k = kernel(root.clone());
    let first_html = "<html><head><title>甲页面标题</title></head><body><main><h1>甲航线</h1><p>甲任务的独立正文内容用于验证编号不串线。</p></main></body></html>";
    let second_html = "<html><head><title>乙页面标题</title></head><body><main><h1>乙航线</h1><p>乙任务的独立正文内容用于验证编号不串线。</p></main></body></html>";
    let (first, first_doc) = task(&mut k, "QA编号甲", first_html, "https://qa.example.test/first");
    let (second, second_doc) = task(&mut k, "QA编号乙", second_html, "https://qa.example.test/second");

    // 交错执行：甲1 → 乙1 → 甲2 → 乙2 → 甲3。
    step(&mut k, first, 1);
    step(&mut k, second, 1);
    step(&mut k, first, 2);
    step(&mut k, second, 2);
    step(&mut k, first, 3);
    // 交错桥接到同一个命名空间，最容易暴露按全局编号串号的问题。
    let first_count = k.bridge_to_kb(PrincipalId::HUMAN, first, first_doc, "qa交错", None).unwrap();
    let second_count = k.bridge_to_kb(PrincipalId::HUMAN, second, second_doc, "qa交错", None).unwrap();
    assert!(first_count > 0 && second_count > 0);

    let first_id = k.semantic_snapshot_id(first, first_doc).unwrap().to_string();
    let second_id = k.semantic_snapshot_id(second, second_doc).unwrap().to_string();
    assert!(first_id.contains(&format!("snap-{}-r", first.0)), "甲编号应带甲任务号：{first_id}");
    assert!(second_id.contains(&format!("snap-{}-r", second.0)), "乙编号应带乙任务号：{second_id}");
    assert_ne!(first_id, second_id, "两任务步号不同，编号必须不同");
    assert_eq!(k.semantic_snapshot_id(first, second_doc), None, "不得把别的任务文档编号串给甲");
    assert_eq!(k.semantic_snapshot_id(second, first_doc), None, "不得把别的任务文档编号串给乙");

    let kb = zl_kb::KnowledgeBase::open(&root, PrincipalId::HUMAN, "qa交错").unwrap();
    let records = kb.query(&zl_kb::Query::default());
    assert_eq!(records.len(), first_count + second_count);
    let mut by_snapshot: BTreeMap<&str, Vec<&zl_kb::Record>> = BTreeMap::new();
    for record in &records {
        let snapshot_id = record.source.snapshot_id.as_deref().expect("每条记录都要带编号");
        by_snapshot.entry(snapshot_id).or_default().push(record);
    }
    assert_eq!(by_snapshot.keys().copied().collect::<BTreeSet<_>>(), BTreeSet::from([first_id.as_str(), second_id.as_str()]));
    for record in by_snapshot.get(first_id.as_str()).unwrap() {
        assert_eq!(record.source.task_id, first);
        assert_eq!(record.source.url, "https://qa.example.test/first");
    }
    for record in by_snapshot.get(second_id.as_str()).unwrap() {
        assert_eq!(record.source.task_id, second);
        assert_eq!(record.source.url, "https://qa.example.test/second");
    }

    // 乙再跑一步后只更新乙的编号；甲保留 s3，互不覆盖。
    step(&mut k, second, 3);
    let updated_second = k.semantic_snapshot_id(second, second_doc).unwrap().to_string();
    assert!(updated_second.ends_with("-s3"), "乙的新编号应反映新步号：{updated_second}");
    assert_eq!(k.semantic_snapshot_id(first, first_doc), Some(first_id.as_str()));
    k.bridge_to_kb(PrincipalId::HUMAN, second, second_doc, "qa交错", None).unwrap();
    let kb = zl_kb::KnowledgeBase::open(&root, PrincipalId::HUMAN, "qa交错").unwrap();
    assert!(kb.query(&zl_kb::Query::default()).iter().any(|record| record.source.snapshot_id.as_deref() == Some(updated_second.as_str())));
}
