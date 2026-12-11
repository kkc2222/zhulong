//! QA 独立对抗向量（纯函数）：查找匹配的自造 HTML 夹具。
//! 本文件所有夹具、数据与断言均由 QA 自行构造，不复用工程师 `qa_g4_*.rs` 的任何样例。
//! 覆盖：中文命中数/rect 与文档序、ASCII 大小写、空串、超长(>256)、不存在、
//! 跨内联标签不命中（C4 收窄）、超长不 panic、查询变更重置 current。

#![forbid(unsafe_code)]

use zl_engine::{Page, Viewport};
use zl_text::BitmapFont;
use zhulong::find::{collect_find_matches, FindState, FIND_QUERY_MAX};

/// QA 自造页面：三段「萤火」分布在不同标签，另含英文大小写变体与无关段。
fn qa_page() -> Page {
    let html = concat!(
        "<html><body>",
        "<section><p>甲页萤火照夜</p></section>",
        "<section><div>无关噪声</div></section>",
        "<section><p>乙页 Firefly</p></section>",
        "<section><p>再一篇 firefly 小记</p></section>",
        "<section><p style='margin-top:64px'>丙页萤火点点</p></section>",
        "<section><p>丁页萤火将尽</p></section>",
        "</body></html>",
    );
    Page::load(html.as_bytes(), Viewport { width: 720.0, height: 560.0 }, &BitmapFont)
}

#[test]
fn 中文命中三段按先序且矩形等于源片段() {
    let page = qa_page();
    let fragments: Vec<_> = page.layout().fragments();
    let hits = collect_find_matches(&fragments, "萤火");
    assert_eq!(hits.len(), 3, "自造页面应有三处片段内中文命中");

    let source: Vec<_> = fragments
        .iter()
        .filter(|f| f.text.contains("萤火"))
        .collect();
    assert_eq!(source.len(), 3);
    for (hit, fragment) in hits.iter().zip(source.iter()) {
        assert_eq!(hit.rect, fragment.rect, "命中矩形应等于整片段页面坐标矩形");
    }
    assert!(
        hits[0].rect.y < hits[1].rect.y && hits[1].rect.y < hits[2].rect.y,
        "命中必须按 fragments 先序稳定排列，实际 y: {:?}",
        hits.iter().map(|h| h.rect.y).collect::<Vec<_>>()
    );
}

#[test]
fn ascii大小写折叠但繁简与异体不折叠() {
    let page = qa_page();
    let fragments: Vec<_> = page.layout().fragments();
    // 自造夹具里 Firefly 与 firefly 是两个不同片段。
    let lower = collect_find_matches(&fragments, "firefly");
    let upper = collect_find_matches(&fragments, "FIREFLY");
    let mixed = collect_find_matches(&fragments, "FiReFlY");
    assert_eq!(lower.len(), upper.len(), "大小写变体命中数应一致");
    assert_eq!(lower.len(), mixed.len());
    assert_eq!(lower.len(), 2, "两处英文片段各命中一次");
    // 中文按原样，不做繁简折叠（「萤」不等于「螢」）。
    assert!(collect_find_matches(&fragments, "螢火").is_empty(), "繁简不折叠");
}

#[test]
fn 空串不存在的查询与超长查询都返回空集() {
    let page = qa_page();
    let fragments: Vec<_> = page.layout().fragments();
    assert!(collect_find_matches(&fragments, "").is_empty(), "空串返回空集");
    assert!(collect_find_matches(&fragments, "绝对不存在的词").is_empty(), "不存在返回空集");

    let too_long: String = "萤".repeat(FIND_QUERY_MAX + 1);
    assert_eq!(too_long.chars().count(), 257);
    assert!(collect_find_matches(&fragments, &too_long).is_empty(), "超长防御性返回空集");
    let at_limit: String = "萤".repeat(FIND_QUERY_MAX);
    assert!(collect_find_matches(&fragments, &at_limit).is_empty(), "恰好 256 字符不触发超长拦截，本页无匹配");
}

#[test]
fn 内联标签拆开的词不命中_C4收窄() {
    // 自造被 span 拆开的词：布局层切成两个 Text 片段（探针已确认）。
    let page = Page::load(
        "<html><body><p>旁白萤<span>火</span>掠影</p></body></html>".as_bytes(),
        Viewport { width: 720.0, height: 560.0 },
        &BitmapFont,
    );
    let fragments: Vec<_> = page.layout().fragments();
    let text_fragments: Vec<_> = fragments.iter().filter(|f| f.text.contains('萤') || f.text.contains('火')).collect();
    assert!(text_fragments.len() >= 2, "前置条件：内联标签确实切出两个 Text 片段");
    assert!(collect_find_matches(&fragments, "萤火").is_empty(), "C4 收窄：跨片段不得命中");
    // 片段内单字仍应命中。
    assert_eq!(collect_find_matches(&fragments, "萤").len(), 1);
}

#[test]
fn 空片段集合与正则元字符都按字面处理() {
    let empty: Vec<&zl_engine::Fragment> = Vec::new();
    assert!(collect_find_matches(&empty, "萤火").is_empty(), "空片段集合返回空集");

    let page = Page::load(
        "<html><body><p>字面 a.c 与 abc 并存</p></body></html>".as_bytes(),
        Viewport { width: 720.0, height: 560.0 },
        &BitmapFont,
    );
    let fragments: Vec<_> = page.layout().fragments();
    // a.c 与 abc 在同一片段，整片段命中一次；换成只出现在正则含义里的串做反证。
    assert_eq!(collect_find_matches(&fragments, "a.c").len(), 1, "按字面子串匹配，不做正则解释");
    assert!(collect_find_matches(&fragments, "a+c").is_empty(), "正则量词应按字面处理，不误命中");
}

#[test]
fn 查询变更后当前项回到零而超长保留原命中() {
    let page = qa_page();
    let fragments: Vec<_> = page.layout().fragments();
    let mut state = FindState::new("萤火");
    assert_eq!(state.recompute(&fragments), "第 1/3 项");
    assert_eq!(state.next().as_deref(), Some("第 2/3 项"));
    assert_eq!(state.current(), 1);

    // 查询变更（删掉一个字仍命中）应重置 current=0。
    state.editor_mut().backspace();
    assert_eq!(state.query(), "萤");
    state.recompute(&fragments);
    assert_eq!(state.current(), 0, "查询变更后 current 必须回到 0");

    // 超长只提示、不重算，保留命中数与当前项。
    state.editor_mut().insert('火');
    state.recompute(&fragments);
    assert_eq!(state.current(), 0);
    state.next();
    assert_eq!(state.current(), 1);
    for _ in 0..FIND_QUERY_MAX {
        state.editor_mut().insert('x');
    }
    assert_eq!(state.query().chars().count(), FIND_QUERY_MAX + 2);
    assert_eq!(state.recompute(&fragments), "查找内容过长");
    assert_eq!(state.matches().len(), 3, "超长不重算，命中集保持");
    assert_eq!(state.current(), 1, "超长不重置当前项");
}
