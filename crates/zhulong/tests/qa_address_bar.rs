//! QA 独立验收：地址栏可输入（聚焦、键入、光标、回车导航、Ctrl+L）。
//!
//! 断言按交互约定写，不从实现反抄结果。绘制断言用 `shell.render` 出的
//! 画布做像素检查，不依赖真实窗口。

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

use zl_geom::Color;
use zl_paint::Canvas;
use zl_platform::Key;
use zl_text::{BitmapFont, TextEngine};
use zhulong::{address_bar_rect, AddressEditor, BrowserShell, ShellCommand, TOOLBAR_HEIGHT};

const ROOT: &str = env!("CARGO_MANIFEST_DIR");

fn example(name: &str) -> PathBuf {
    Path::new(ROOT).join("../../examples").join(name)
}

fn shell() -> BrowserShell {
    BrowserShell::open(&example("index.html"), 800, 600, &BitmapFont).unwrap()
}

/// 从非编辑态聚焦地址栏（模拟鼠标点击地址栏中心）。
fn click_bar(shell: &mut BrowserShell) {
    let width = shell.page().viewport().width as u32;
    let bar = address_bar_rect(width);
    assert!(shell.mouse_down(bar.x + bar.width / 2.0, bar.y + bar.height / 2.0, &BitmapFont));
}

/// 插入符与文字的墨色。
const INK: Color = Color::rgb8(40, 40, 40);
const WHITE: Color = Color::rgb8(255, 255, 255);

fn near(a: Color, b: Color) -> bool {
    (a.r - b.r).abs() < 8.0 / 255.0 && (a.g - b.g).abs() < 8.0 / 255.0 && (a.b - b.b).abs() < 8.0 / 255.0
}

// ---------------------------------------------------------------- 聚焦

#[test]
fn qa_点击地址栏进入编辑态并预填当前位置() {
    let mut shell = shell();
    assert!(!shell.is_editing(), "初始不处于编辑态");
    click_bar(&mut shell);
    assert!(shell.is_editing(), "点击地址栏应进入编辑态");
    assert_eq!(shell.editing_text(), Some(example("index.html").display().to_string().as_str()), "编辑文本应预填当前位置");
    assert_eq!(shell.editing_caret(), Some(shell.editing_text().unwrap().chars().count()), "插入符应在行尾");
}

#[test]
fn qa_ctrl_l_清空地址栏并聚焦() {
    let mut shell = shell();
    assert_eq!(shell.key(Key::FocusAddress, &BitmapFont), ShellCommand::Repaint);
    assert!(shell.is_editing(), "Ctrl+L 应聚焦地址栏");
    assert_eq!(shell.editing_text(), Some(""), "交互约定：Ctrl+L 清空现有文本");
    assert_eq!(shell.editing_caret(), Some(0), "插入符应在行首，直接输入新地址");
    // 编辑态再按一次：重新清空，方便整行推翻重输
    shell.key(Key::Char('x'), &BitmapFont);
    shell.key(Key::FocusAddress, &BitmapFont);
    assert_eq!(shell.editing_text(), Some(""));
}

// ---------------------------------------------------------------- 键入与光标

#[test]
fn qa_键入字母数字符号与中文() {
    let mut shell = shell();
    shell.key(Key::FocusAddress, &BitmapFont);
    for ch in "a1.net/中文".chars() {
        shell.key(Key::Char(ch), &BitmapFont);
    }
    assert_eq!(shell.editing_text(), Some("a1.net/中文"));
    assert_eq!(shell.editing_caret(), Some(9), "插入符应在最后一个字符之后");
}

#[test]
fn qa_backspace_delete_与方向键() {
    let mut shell = shell();
    shell.key(Key::FocusAddress, &BitmapFont);
    for ch in "abcd".chars() {
        shell.key(Key::Char(ch), &BitmapFont);
    }
    shell.key(Key::Left, &BitmapFont);
    shell.key(Key::Backspace, &BitmapFont);
    assert_eq!(shell.editing_text(), Some("abd"), "Backspace 删除插入符前一个字符");
    shell.key(Key::Delete, &BitmapFont);
    assert_eq!(shell.editing_text(), Some("ab"), "Delete 删除插入符后一个字符");
    shell.key(Key::Delete, &BitmapFont);
    assert_eq!(shell.editing_text(), Some("ab"), "行尾 Delete 无事可做");
    shell.key(Key::Home, &BitmapFont);
    shell.key(Key::Backspace, &BitmapFont);
    assert_eq!(shell.editing_text(), Some("ab"), "行首 Backspace 无事可做");
    shell.key(Key::Delete, &BitmapFont);
    shell.key(Key::End, &BitmapFont);
    shell.key(Key::Char('e'), &BitmapFont);
    assert_eq!(shell.editing_text(), Some("be"), "Home 后 Delete 删掉行首字符，End 后补 'e'");
}

#[test]
fn qa_编辑态下方向键与滚动键不再滚动页面() {
    // cjk.html 在 400x300 视口下确实能滚动
    let mut shell = BrowserShell::open(&example("cjk.html"), 400, 300, &BitmapFont).unwrap();
    shell.key(Key::Down, &BitmapFont);
    assert!(shell.scroll().1 > 0.0, "非编辑态 ↑↓ 仍滚动");
    click_bar(&mut shell);
    let y = shell.scroll().1;
    for key in [Key::Down, Key::Up, Key::PageDown, Key::PageUp] {
        assert_eq!(shell.key(key, &BitmapFont), ShellCommand::None, "编辑态滚动键应被吞掉");
        assert_eq!(shell.scroll().1, y, "页面滚动位置不应变化");
    }
    for key in [Key::Home, Key::End] {
        assert_eq!(shell.key(key, &BitmapFont), ShellCommand::Repaint, "编辑态 Home/End 移动插入符");
        assert_eq!(shell.scroll().1, y, "页面滚动位置不应变化");
    }
    assert!(shell.is_editing());
}

#[test]
fn qa_编辑态下退出_后退_刷新等快捷键仍可用() {
    let mut shell = shell();
    shell.navigate(&example("demo.html"), &BitmapFont, true);
    click_bar(&mut shell);
    assert_eq!(shell.key(Key::Reload, &BitmapFont), ShellCommand::Repaint, "编辑态 F5 仍可用");
    assert_eq!(shell.key(Key::Back, &BitmapFont), ShellCommand::Repaint, "编辑态 Alt+← 仍可用");
    assert_eq!(shell.path(), example("index.html"));
    assert_eq!(shell.key(Key::Escape, &BitmapFont), ShellCommand::Repaint, "编辑态 Esc 只失焦");
    assert!(!shell.is_editing());
    assert_eq!(shell.key(Key::Escape, &BitmapFont), ShellCommand::Quit, "非编辑态 Esc 仍退出程序");
}

// ---------------------------------------------------------------- 回车导航

#[test]
fn qa_回车用编辑文本导航成功后失焦() {
    let mut shell = shell();
    shell.key(Key::FocusAddress, &BitmapFont);
    let target = example("demo.html");
    for ch in target.display().to_string().chars() {
        shell.key(Key::Char(ch), &BitmapFont);
    }
    assert_eq!(shell.key(Key::Enter, &BitmapFont), ShellCommand::Repaint);
    assert_eq!(shell.path(), target, "回车应打开输入的文件");
    assert!(!shell.is_editing(), "打开成功后应失焦");
    assert_eq!(shell.status(), None, "成功后不应有错误提示");
    assert_eq!(shell.history_flags(), (true, false), "导航应压入历史栈");
}

#[test]
fn qa_回车打开失败保持编辑态并提示中文错误() {
    let mut shell = shell();
    shell.key(Key::FocusAddress, &BitmapFont);
    for ch in "不存在的页面.html".chars() {
        shell.key(Key::Char(ch), &BitmapFont);
    }
    shell.key(Key::Enter, &BitmapFont);
    let status = shell.status().unwrap_or_default();
    assert!(status.contains("无法打开"), "失败提示应是中文：{status}");
    assert!(shell.is_editing(), "打开失败应保持编辑态让用户修改");
    assert_eq!(shell.editing_text(), Some("不存在的页面.html"), "输入应原样保留");
    // 修正后再次回车：成功、失焦、提示语清掉
    while shell.editing_caret() != Some(0) {
        shell.key(Key::Backspace, &BitmapFont);
    }
    let target = example("hello.html");
    for ch in target.display().to_string().chars() {
        shell.key(Key::Char(ch), &BitmapFont);
    }
    shell.key(Key::Enter, &BitmapFont);
    assert_eq!(shell.path(), target);
    assert!(!shell.is_editing());
    assert_eq!(shell.status(), None);
}

#[test]
fn qa_回车空文本只失焦不导航() {
    let mut shell = shell();
    shell.key(Key::FocusAddress, &BitmapFont);
    assert_eq!(shell.key(Key::Enter, &BitmapFont), ShellCommand::Repaint);
    assert!(!shell.is_editing(), "空文本只退出编辑态");
    assert_eq!(shell.path(), example("index.html"), "不应发生导航");
}

// ---------------------------------------------------------------- 鼠标与失焦

#[test]
fn qa_点击内容区退出编辑态() {
    let mut shell = shell();
    click_bar(&mut shell);
    assert!(shell.is_editing());
    // 内容区左上角（空白，非链接）
    let repaint = shell.mouse_down(4.0, TOOLBAR_HEIGHT as f32 + 4.0, &BitmapFont);
    assert!(!shell.is_editing(), "点击页面内容区应退出编辑态");
    assert!(repaint, "失焦应触发重绘去掉插入符");
}

#[test]
fn qa_编辑态点击链接先失焦再导航() {
    let mut shell = BrowserShell::open(&example("index.html"), 800, 600, &BitmapFont).unwrap();
    click_bar(&mut shell);
    assert!(shell.is_editing());
    let (x, y) = link_center(&shell.page(), "demo.html");
    assert!(shell.mouse_down(x, y + TOOLBAR_HEIGHT as f32, &BitmapFont));
    assert!(!shell.is_editing(), "点链接应先退出编辑态");
    assert_eq!(shell.path(), example("demo.html"), "链接照常导航");
}

#[test]
fn qa_编辑态点击地址栏内部移动插入符() {
    let mut shell = shell();
    shell.key(Key::FocusAddress, &BitmapFont);
    for ch in "abcd".chars() {
        shell.key(Key::Char(ch), &BitmapFont);
    }
    shell.key(Key::Home, &BitmapFont);
    let bar = address_bar_rect(800);
    let step = BitmapFont.advance("a", 13.0);
    // 点在第一个字符右半边：插入符应移到它后面
    assert!(shell.mouse_down(bar.x + 6.0 + step * 0.75, bar.y + bar.height / 2.0, &BitmapFont));
    assert_eq!(shell.editing_caret(), Some(1));
    // 点在文本起点之前：插入符回到行首
    assert!(shell.mouse_down(bar.x + 1.0, bar.y + bar.height / 2.0, &BitmapFont));
    assert_eq!(shell.editing_caret(), Some(0));
}

#[test]
fn qa_工具栏空白区点击不误触也不聚焦() {
    let mut shell = shell();
    let bar = address_bar_rect(800);
    // 地址栏右侧之外、分隔线上方：既不是按钮也不是地址栏
    let x = bar.right() + 4.0;
    let y = TOOLBAR_HEIGHT as f32 - 3.0;
    assert!(!shell.mouse_down(x, y, &BitmapFont));
    assert!(!shell.is_editing(), "点地址栏外不应聚焦");
}

/// 找到首个 href 为指定值的 <a>，返回它边框盒中心（文档坐标）。
fn link_center(page: &zl_engine::Page, href: &str) -> (f32, f32) {
    let dom = page.dom();
    let link = dom
        .descendants(dom.document())
        .find(|&n| dom.tag(n) == Some("a") && dom.attr(n, "href") == Some(href))
        .unwrap_or_else(|| panic!("页面里没有 href={href} 的链接"));
    let frag = page
        .layout()
        .fragments()
        .into_iter()
        .find(|f| f.node == Some(link))
        .unwrap_or_else(|| panic!("链接 {href} 没有生成片段"));
    (frag.rect.x + frag.rect.width / 2.0, frag.rect.y + frag.rect.height / 2.0)
}

// ---------------------------------------------------------------- 绘制

#[test]
fn qa_编辑态插入符在画面上可见() {
    let mut shell = shell();
    // Ctrl+L 清空聚焦：地址栏里只有插入符一条竖线
    shell.key(Key::FocusAddress, &BitmapFont);
    let canvas = shell.render(&BitmapFont);
    let bar = address_bar_rect(800);
    // 插入符在文本起点处：bar.x + 6，竖线宽 2px
    let caret_col = (bar.x + 6.0) as usize;
    let mid_row = (bar.y + 8.0 + (bar.height - 16.0) / 2.0) as usize;
    let column_dark = (caret_col..caret_col + 2).any(|x| near(canvas.get(x, mid_row), INK));
    assert!(column_dark, "插入符竖线应可见：列 {caret_col}..{caret_col}+2 行 {mid_row}");
    // 旁边没有文字，应为白底（证明画的是光标而不是文本）
    assert!(near(canvas.get(caret_col + 30, mid_row), WHITE), "编辑文本为空时旁边应是白底");
}

#[test]
fn qa_编辑态键入文字与插入符同步可见() {
    let mut shell = shell();
    shell.key(Key::FocusAddress, &BitmapFont);
    shell.key(Key::Char('h'), &BitmapFont);
    shell.key(Key::Char('i'), &BitmapFont);
    let canvas = shell.render(&BitmapFont);
    let bar = address_bar_rect(800);
    // 插入符应在 "hi" 之后
    let caret_x = bar.x + 6.0 + BitmapFont.advance("hi", 13.0);
    let mid_row = (bar.y + 8.0 + (bar.height - 16.0) / 2.0) as usize;
    let column_dark = (caret_x as usize..caret_x as usize + 3).any(|x| near(canvas.get(x, mid_row), INK));
    assert!(column_dark, "键入后插入符应跟随移动到 x≈{caret_x}");
}

#[test]
fn qa_编辑态失败提示语与编辑文本同屏() {
    let mut shell = shell();
    // 先制造一条失败提示
    shell.key(Key::FocusAddress, &BitmapFont);
    for ch in "不存在.html".chars() {
        shell.key(Key::Char(ch), &BitmapFont);
    }
    shell.key(Key::Enter, &BitmapFont);
    assert!(shell.status().is_some());
    let canvas = shell.render(&BitmapFont);
    let bar = address_bar_rect(800);
    // 编辑文本在左侧：文字行范围内应有墨色像素（空心方框也是墨色）
    assert!(any_ink(&canvas, (bar.x + 6.0) as usize, (bar.x + 60.0) as usize, (bar.y + 12.0) as usize, (bar.y + 32.0) as usize), "左侧应有编辑文本");
}

#[test]
fn qa_非编辑态地址栏显示内容与旧版一致() {
    let shell = shell();
    let canvas = shell.render(&BitmapFont);
    let bar = address_bar_rect(800);
    // 地址栏底色仍是白色、边框里应有「标题 — 路径」文字（扫描文字行范围找墨色像素）
    assert!(any_ink(&canvas, (bar.x + 6.0) as usize, (bar.x + 60.0) as usize, (bar.y + 12.0) as usize, (bar.y + 32.0) as usize), "非编辑态地址栏应显示文字");
}

/// 区域内是否存在墨色像素（排除白底）。
fn any_ink(canvas: &Canvas, x0: usize, x1: usize, y0: usize, y1: usize) -> bool {
    for y in y0..y1 {
        for x in x0..x1 {
            if !near(canvas.get(x, y), WHITE) {
                return true;
            }
        }
    }
    false
}

#[test]
fn qa_address_editor_独立可用() {
    // AddressEditor 是纯逻辑模块，单独验收一遍增删移动
    let mut editor = AddressEditor::new("abc");
    editor.left();
    editor.insert('中');
    assert_eq!(editor.text(), "ab中c");
    editor.backspace();
    assert_eq!(editor.text(), "abc");
    assert_eq!(editor.caret(), 2);
    editor.delete();
    assert_eq!(editor.text(), "ab");
    assert_eq!(editor.caret(), 2);
}
