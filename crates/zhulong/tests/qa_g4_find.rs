//! 第四组自测：查找纯函数与 `FindState`（中文、大小写、空串、超长、命中矩形）。

#![forbid(unsafe_code)]

use zl_engine::{Fragment, Page, Viewport};
use zl_text::BitmapFont;
use zhulong::find::{collect_find_matches, FindState, FIND_QUERY_MAX};

fn page(html: &str) -> Page {
    Page::load(html.as_bytes(), Viewport { width: 600.0, height: 500.0 }, &BitmapFont)
}

#[test]
fn 中文命中返回整片段页面矩形() {
    let p = page("<html><body><p>烛龙浏览器很好用</p></body></html>");
    let fragments: Vec<&Fragment> = p.layout().fragments();
    let hits = collect_find_matches(&fragments, "烛龙");
    assert_eq!(hits.len(), 1, "单片段中文应恰好命中一处");
    let source = fragments.iter().find(|f| f.text.contains("烛龙")).expect("应有中文文本片段");
    assert_eq!(hits[0].rect, source.rect, "命中矩形就是整片段的页面坐标矩形");
}

#[test]
fn ascii_大小写不敏感且中文按原样() {
    let p = page("<html><body><p>Zhulong zhulong ZHULONG 烛龙</p></body></html>");
    let fragments: Vec<&Fragment> = p.layout().fragments();
    let lower = collect_find_matches(&fragments, "zhulong");
    let upper = collect_find_matches(&fragments, "ZHULONG");
    assert_eq!(lower.len(), upper.len());
    assert!(!lower.is_empty(), "大小写不同的同一串应命中同一批片段");
    assert_eq!(collect_find_matches(&fragments, "烛龙").len(), 1);
    assert!(collect_find_matches(&fragments, "烛龍").is_empty(), "繁简不做折叠");
}

#[test]
fn 空串与超长查询返回空集() {
    let p = page("<html><body><p>烛龙 zhulong</p></body></html>");
    let fragments: Vec<&Fragment> = p.layout().fragments();
    assert!(collect_find_matches(&fragments, "").is_empty());
    let long: String = "a".repeat(FIND_QUERY_MAX + 1);
    assert_eq!(long.chars().count(), 257);
    assert!(collect_find_matches(&fragments, &long).is_empty());
    let at_limit = "a".repeat(FIND_QUERY_MAX);
    assert!(collect_find_matches(&fragments, &at_limit).is_empty(), "上限内的查询正常执行，只是本页无 a");
}

#[test]
fn 多行命中保持先序遍历顺序() {
    let p = page("<html><body><p>烛龙一</p><p>无关</p><p>烛龙二</p><p>烛龙三</p></body></html>");
    let fragments: Vec<&Fragment> = p.layout().fragments();
    let hits = collect_find_matches(&fragments, "烛龙");
    assert_eq!(hits.len(), 3);
    assert!(hits[0].rect.y < hits[1].rect.y && hits[1].rect.y < hits[2].rect.y);
}

#[test]
fn 没有文本片段时给出明确状态() {
    let p = page("<html><body></body></html>");
    let fragments: Vec<&Fragment> = p.layout().fragments();
    assert!(collect_find_matches(&fragments, "烛龙").is_empty());
    let mut state = FindState::new("烛龙");
    let status = state.recompute(&fragments);
    assert_eq!(status, "本页没有可查找的文本");
    assert!(state.matches().is_empty());
}

#[test]
fn 状态机空串_无命中_循环与超长保留原命中() {
    let p = page("<html><body><p>烛龙甲</p><p>烛龙乙</p></body></html>");
    let fragments: Vec<&Fragment> = p.layout().fragments();
    let mut state = FindState::new("");
    assert!(state.query().is_empty());
    assert_eq!(state.recompute(&fragments), "请输入查找内容");

    state.editor_mut().insert('烛');
    state.editor_mut().insert('龙');
    assert_eq!(state.query(), "烛龙");
    assert_eq!(state.recompute(&fragments), "第 1/2 项");
    assert_eq!(state.matches().len(), 2);
    assert_eq!(state.next().as_deref(), Some("第 2/2 项"));
    assert_eq!(state.current(), 1);
    assert_eq!(state.next().as_deref(), Some("第 1/2 项"), "末尾应回绕到首个");
    assert_eq!(state.current(), 0);

    state.editor_mut().backspace();
    assert_eq!(state.query(), "烛", "中文退格一次删掉整字符");
    assert_eq!(state.recompute(&fragments), "第 1/2 项", "单字「烛」仍匹配两个片段");
    state.editor_mut().insert('X');
    assert_eq!(state.recompute(&fragments), "未找到「烛X」");
    assert_eq!(state.next(), None, "无命中时 Enter 不改当前项");
    state.editor_mut().backspace();
    state.editor_mut().insert('龙');
    assert_eq!(state.recompute(&fragments), "第 1/2 项");
    for _ in 0..FIND_QUERY_MAX {
        state.editor_mut().insert('a');
    }
    assert_eq!(state.query().chars().count(), FIND_QUERY_MAX + 2);
    assert_eq!(state.recompute(&fragments), "查找内容过长");
    assert_eq!(state.matches().len(), 2, "超长不重算，保留原命中");
    assert_eq!(state.current(), 0);
}
