//! T05 独立对抗向量（单窗可观察行为指纹，A4 / 批次3 指纹纪律）。
//!
//! 本文件**只用改动前后都存在的公开 API**，同一份源码可在 `32805ae` 与本期
//! HEAD 上分别 `cargo test --test qa_yan_t05_fingerprint -- --nocapture` 运行，
//! 输出逐行 diff 即「一期没有改变单窗行为」的证据。夹具刻意避开表单控件、
//! `box-sizing`、外链 CSS 与 `@media`，不与 T04 显示修复混淆。

#![forbid(unsafe_code)]

use std::path::PathBuf;

use zhulong::{BrowserShell, Location, TOOLBAR_HEIGHT};
use zl_engine::Page;
use zl_paint::Canvas;
use zl_platform::Key;
use zl_text::BitmapFont;

const W: u32 = 653;
const H: u32 = 487;

const HTML_A: &str = r#"<html><head><title>指纹甲页</title>
<style>body{font-size:15px;margin:0} .col{width:48%;display:inline-block;vertical-align:top}</style>
</head><body><div class="col"><h1>左侧标题</h1><p>左侧正文第一行，含中文标点。</p></div>
<div class="col"><h2>右侧标题</h2><p>右侧正文，两栏并列不重叠。</p></div>
<a href="fingerprint-b.html">前往乙页</a></body></html>"#;

const HTML_B: &str = r#"<html><head><title>指纹乙页</title></head>
<body><h1>乙页标题</h1><p>乙页正文段落，用于往返历史验证。</p></body></html>"#;

fn viewport(height: u32) -> zl_engine::Viewport {
    zl_engine::Viewport { width: W as f32, height: (height - TOOLBAR_HEIGHT) as f32 }
}

fn shell_a() -> BrowserShell {
    let page = Page::load(HTML_A.as_bytes(), viewport(H), &BitmapFont);
    BrowserShell::from_page(
        page,
        &Location::File(PathBuf::from("qa-t05-fingerprint-a.html")),
        W,
        H,
        None,
    )
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    for byte in bytes {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x100000001b3u64);
    }
    hash
}

fn frame_hash(canvas: &Canvas) -> u64 {
    fnv1a(&canvas.rgba8())
}

fn content_hash(canvas: &Canvas) -> u64 {
    let skip = TOOLBAR_HEIGHT as usize * canvas.width() * 4;
    fnv1a(&canvas.rgba8().into_iter().skip(skip).collect::<Vec<_>>())
}


/// 把仓库根的绝对路径归一，避免同一份源码在不同 worktree 留下环境差异。
fn norm(text: impl std::fmt::Display) -> String {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent().and_then(|p| p.parent()).expect("应能定位仓库根")
        .to_string_lossy().replace('\\', "/");
    let normalized = format!("{text}").replace('\\', "/");
    normalized.replace(&root, "<仓库根>")
}

macro_rules! emit {
    ($label:expr, $value:expr) => {
        println!("{:<38} = {:?}", $label, $value);
    };
}

#[test]
#[allow(non_snake_case)]
fn qa_单窗行为指纹_改动前后逐行相等() {
    let mut shell = shell_a();
    emit!("01.is_hand_cursor_initial", shell.is_hand_cursor(320.0, 300.0));
    emit!("02.location", shell.location().display());
    emit!("03.path", norm(shell.path().display()));
    emit!("04.title", shell.title());
    emit!("05.scroll", shell.scroll());
    emit!("06.zoom", shell.zoom());
    emit!("07.status", shell.status().map(str::to_string));
    emit!("08.history_index", shell.history_index());
    emit!("09.history_entries", shell.history_entries().iter().map(|l| norm(l.display())).collect::<Vec<_>>());
    emit!("10.history_flags", shell.history_flags());
    emit!("11.button_at_24_20", shell.button_at(24.0, 20.0).map(|b| format!("{b:?}")));
    emit!("12.button_at_300_20", shell.button_at(300.0, 20.0).map(|b| format!("{b:?}")));
    emit!("13.dom_len", shell.page().dom().len());
    emit!("14.dom_revision", shell.page().dom().revision());
    emit!("15.dom_title", shell.page().title());
    emit!("16.dom_json_hash", fnv1a(&format!("{:?}", shell.page().dom().to_json()).into_bytes()));
    let view = shell.page().viewport();
    emit!("17.viewport", (view.width, view.height));
    emit!("18.render_frame", frame_hash(&shell.render(&BitmapFont)));
    emit!("19.render_content", content_hash(&shell.render(&BitmapFont)));
    emit!("20.incremental_frame", frame_hash(&shell.render_incremental(&BitmapFont)));
    emit!("21.overlays_frame", frame_hash(&shell.render_with_overlays(&BitmapFont)));
    emit!("22.paint_stats", format!("{:?}", shell.paint_stats()));
    emit!("23.find_state_initial", shell.find_state().map(|state| format!("{state:?}")));
    emit!("24.bookmarks_initial", shell.bookmarks().len());

    for (step, key) in [
        (25, Key::Down), (26, Key::Down), (27, Key::PageDown), (28, Key::Up),
        (29, Key::Home), (30, Key::End), (31, Key::Escape), (32, Key::Back),
        (33, Key::Forward), (34, Key::HomePage),
    ] {
        let command = shell.key(key, &BitmapFont);
        emit!(format!("{step:02}.key_{key:?}"), format!("{command:?}"));
        emit!(format!("{step:02}.key_scroll"), shell.scroll());
    }

    emit!("35.focus_address", format!("{:?}", shell.key(Key::FocusAddress, &BitmapFont)));
    emit!("36.editing_after_focus", (shell.is_editing_address(), shell.editing_text().map(norm), shell.editing_caret()));
    for (step, key) in [
        (37, Key::Char('q')), (38, Key::Char('a')), (39, Key::Left),
        (40, Key::Char('z')), (41, Key::Backspace), (42, Key::Delete), (43, Key::Right),
    ] {
        let command = shell.key(key, &BitmapFont);
        emit!(format!("{step:02}.edit_{key:?}"), format!("{command:?}"));
        emit!(format!("{step:02}.edit_text"), (shell.editing_text().map(norm), shell.editing_caret()));
    }
    emit!("44.escape_edit", format!("{:?}", shell.key(Key::Escape, &BitmapFont)));
    emit!("45.editing_after_escape", (shell.is_editing_address(), shell.editing_text().map(norm)));

    emit!("46.ctrl_f", format!("{:?}", shell.key(Key::Find, &BitmapFont)));
    emit!("47.find_after_open", shell.find_state().map(|state| format!("{state:?}")));
    emit!("48.find_char", format!("{:?}", shell.key(Key::Char('正'), &BitmapFont)));
    emit!("49.find_state_after_char", shell.find_state().map(|state| format!("{state:?}")));
    emit!("50.find_escape", format!("{:?}", shell.key(Key::Escape, &BitmapFont)));
    emit!("51.ctrl_h", format!("{:?}", shell.key(Key::History, &BitmapFont)));
    emit!("52.overlays_with_history", frame_hash(&shell.render_with_overlays(&BitmapFont)));
    emit!("53.history_escape", format!("{:?}", shell.key(Key::Escape, &BitmapFont)));
    emit!("54.ctrl_d", format!("{:?}", shell.key(Key::Bookmark, &BitmapFont)));
    emit!("55.bookmarks_after_add", shell.bookmarks().len());

    emit!("56.zoom_in", format!("{:?}", shell.key(Key::ZoomIn, &BitmapFont)));
    emit!("57.zoom_after_in", shell.zoom());
    emit!("58.zoom_out", format!("{:?}", shell.key(Key::ZoomOut, &BitmapFont)));
    emit!("59.zoom_after_out", shell.zoom());

    shell.set_pointer(320.0, 26.0);
    emit!("60.button_at_pointer", shell.button_at(320.0, 26.0).map(|b| format!("{b:?}")));
    emit!("61.mouse_down_address", shell.mouse_down(320.0, 26.0, &BitmapFont));
    emit!("62.editing_after_mouse", (shell.is_editing_address(), shell.editing_text().map(norm)));
    emit!("63.mouse_up_address", shell.mouse_up(320.0, 26.0));
    emit!("64.mouse_down_content", shell.mouse_down(320.0, 300.0, &BitmapFont));
    emit!("65.mouse_up_content", shell.mouse_up(320.0, 300.0));

    emit!("66.wheel_down", shell.wheel(120));
    emit!("67.scroll_after_down", shell.scroll());
    emit!("68.wheel_up", shell.wheel(-240));
    emit!("69.scroll_after_up", shell.scroll());

    shell.resize(721, 519, &BitmapFont);
    let resized_view = shell.page().viewport();
    emit!("70.resized_viewport", (resized_view.width, resized_view.height));
    emit!("71.resized_render", frame_hash(&shell.render(&BitmapFont)));
    emit!("72.resized_incremental", frame_hash(&shell.render_incremental(&BitmapFont)));
    shell.resize(W, H, &BitmapFont);
    emit!("73.restored_render", frame_hash(&shell.render(&BitmapFont)));

    let page_b = Page::load(HTML_B.as_bytes(), viewport(H), &BitmapFont);
    shell.navigate(
        &PathBuf::from("qa-t05-fingerprint-b.html"),
        &BitmapFont,
        true,
    );
    emit!("74.after_navigate_title", shell.title());
    emit!("75.after_navigate_location", norm(shell.location().display()));
    emit!("76.after_navigate_history", shell.history_entries().iter().map(|l| norm(l.display())).collect::<Vec<_>>());
    emit!("77.after_navigate_flags", shell.history_flags());
    emit!("78.after_navigate_render", frame_hash(&shell.render(&BitmapFont)));
    emit!("79.unused_page_b_dom_len", page_b.dom().len());

    shell.go_back(&BitmapFont);
    emit!("80.go_back_title", shell.title());
    emit!("81.after_back_title", shell.title());
    emit!("82.after_back_history_index", shell.history_index());
    shell.go_forward(&BitmapFont);
    emit!("83.go_forward_title", shell.title());
    emit!("84.after_forward_title", shell.title());
    shell.reload(&BitmapFont);
    emit!("85.reload_title", shell.title());
    emit!("86.after_reload_title", shell.title());
    emit!("87.final_render", frame_hash(&shell.render(&BitmapFont)));
    emit!("88.final_dom_revision", shell.page().dom().revision());

    assert!(!shell.title().is_empty(), "指纹流程结束仍应有标题");
    assert!(!shell.render(&BitmapFont).rgba8().is_empty(), "指纹流程结束仍应有画面");
}
