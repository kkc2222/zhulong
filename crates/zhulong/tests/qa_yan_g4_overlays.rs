//! QA 独立对抗向量：新绘制入口接线、工具条全宽零覆盖、PaintStats、像素级浮层互斥。
//! 自造 HTML / 采样点，不复用工程师样例。

#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::sync::Mutex;

use zl_engine::{Page, Viewport};
use zl_platform::Key;
use zl_text::BitmapFont;
use zhulong::{BrowserShell, Location, ShellCommand, TOOLBAR_HEIGHT};

static QA_ENV_LOCK: Mutex<()> = Mutex::new(());

fn qa_find_shell() -> BrowserShell {
    // 自造：命中段落下移到 y=100+，避开查找框（内容区顶部 y=56..86）。
    let html = "<html><body><div style='height:100px'></div><p>山间萤火点点</p><div style='height:80px'></div><p>溪畔萤火闪烁</p></body></html>";
    let page = Page::load(html.as_bytes(), Viewport { width: 800.0, height: 552.0 }, &BitmapFont);
    BrowserShell::from_page(page, &Location::File(PathBuf::from("qa-overlay.html")), 800, 600, None)
}

fn open_find(shell: &mut BrowserShell, query: &str) {
    shell.key(Key::Find, &BitmapFont);
    for ch in query.chars() {
        shell.key(Key::Char(ch), &BitmapFont);
    }
}

#[test]
fn 窗口循环两处present都切到带叠加入口() {
    // 把源码纳入编译期断言：run_window_loop 内必须两处 render_with_overlays、零处 render_incremental。
    let source = include_str!("../src/lib.rs");
    let start = source.find("fn run_window_loop").expect("应找到 run_window_loop");
    let body = &source[start..];
    let overlays = body.matches("render_with_overlays").count();
    let frozen = body.matches("render_incremental").count();
    assert_eq!(overlays, 2, "run_window_loop 内两处 present 必须都走新入口");
    assert_eq!(frozen, 0, "run_window_loop 内不得残留 render_incremental");
}

#[test]
fn 无叠加时新入口与冻结入口逐字节相等() {
    let mut a = qa_find_shell();
    let mut b = qa_find_shell();
    let frozen = a.render_incremental(&BitmapFont).rgba8().to_vec();
    let via_entry = b.render_with_overlays(&BitmapFont).rgba8().to_vec();
    assert_eq!(frozen, via_entry, "无查找无浮层必须逐字节相等");
    assert_eq!(a.paint_stats(), b.paint_stats());
}

#[test]
fn 有叠加时工具条全宽逐像素不变() {
    let _guard = QA_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    // 两台 shell 处于完全相同的查找态：status 一致，工具栏应逐字节相同。
    let mut base_shell = qa_find_shell();
    let mut overlay_shell = qa_find_shell();
    open_find(&mut base_shell, "萤火");
    open_find(&mut overlay_shell, "萤火");
    assert_eq!(base_shell.status(), overlay_shell.status(), "前置条件：状态栏文本一致");
    assert_eq!(overlay_shell.find_state().unwrap().total, 2);

    let base = base_shell.render_incremental(&BitmapFont);
    let overlay = overlay_shell.render_with_overlays(&BitmapFont);
    for row in 0..TOOLBAR_HEIGHT as usize {
        for col in 0..base.width() {
            assert_eq!(
                base.get(col, row),
                overlay.get(col, row),
                "工具条像素 ({col},{row}) 不得被叠加层覆盖"
            );
        }
    }
}

#[test]
fn 有叠加时PaintStats口径不变() {
    let _guard = QA_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut base_shell = qa_find_shell();
    let mut overlay_shell = qa_find_shell();
    open_find(&mut base_shell, "萤火");
    open_find(&mut overlay_shell, "萤火");
    let _ = base_shell.render_incremental(&BitmapFont);
    let _ = overlay_shell.render_with_overlays(&BitmapFont);
    assert_eq!(base_shell.paint_stats(), overlay_shell.paint_stats(), "叠加层不得改变绘制统计");
}

#[test]
fn 当前命中与其余命中像素可区分() {
    let _guard = QA_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut base_shell = qa_find_shell();
    let mut overlay_shell = qa_find_shell();
    open_find(&mut base_shell, "萤火");
    open_find(&mut overlay_shell, "萤火");

    // 从自造页面的片段取两处命中矩形（文档序）。
    let rects: Vec<_> = base_shell
        .page()
        .layout()
        .fragments()
        .into_iter()
        .filter(|f| f.text.contains("萤火"))
        .map(|f| f.rect)
        .collect();
    assert_eq!(rects.len(), 2, "前置条件：两处命中片段");
    let base = base_shell.render_incremental(&BitmapFont);
    let overlay = overlay_shell.render_with_overlays(&BitmapFont);

    let mut changed = Vec::new();
    for rect in &rects {
        let x = rect.x as usize + 2;
        let y = TOOLBAR_HEIGHT as usize + rect.y as usize + 2;
        assert!(x < overlay.width() && y < overlay.height(), "采样点在帧内");
        let pixel = overlay.get(x, y);
        assert_ne!(pixel, base.get(x, y), "命中矩形内应出现高亮像素");
        changed.push(pixel);
    }
    assert_ne!(changed[0], changed[1], "当前命中与其余命中应使用不同高亮色");
}

#[test]
fn 浮层互斥r1后无浮层像素() {
    let _guard = QA_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut switched = qa_find_shell();
    switched.key(Key::History, &BitmapFont);
    assert_eq!(switched.key(Key::Find, &BitmapFont), ShellCommand::Repaint);
    assert!(switched.find_state().is_some(), "R1：Ctrl+F 后应在查找态");

    let mut reference = qa_find_shell();
    open_find(&mut reference, "");
    assert_eq!(switched.status(), reference.status(), "前置条件：status 一致");
    let a = switched.render_with_overlays(&BitmapFont).rgba8().to_vec();
    let b = reference.render_with_overlays(&BitmapFont).rgba8().to_vec();
    assert_eq!(a, b, "R1 后不得残留任何浮层像素");
}

#[test]
fn 浮层互斥r2后无高亮像素() {
    let _guard = QA_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut switched = qa_find_shell();
    open_find(&mut switched, "萤火");
    assert_eq!(switched.find_state().unwrap().total, 2);
    assert_eq!(switched.key(Key::History, &BitmapFont), ShellCommand::Repaint);
    assert!(switched.find_state().is_none(), "R2：Ctrl+H 后查找态应关闭");

    let mut reference = qa_find_shell();
    reference.key(Key::History, &BitmapFont);
    assert_eq!(switched.status(), reference.status(), "前置条件：status 一致");
    let a = switched.render_with_overlays(&BitmapFont).rgba8().to_vec();
    let b = reference.render_with_overlays(&BitmapFont).rgba8().to_vec();
    assert_eq!(a, b, "R2 后不得残留高亮或查找框像素");
}
