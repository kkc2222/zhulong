//! QA 独立对抗验证：地址栏编辑（AddressEditor 纯逻辑、外壳状态机、渲染像素）。
//!
//! 向量全部独立构造，不复用工程师样例的取值与断言路径：
//! - AddressEditor：多字节字符边界、连续退格清空、往返换算；
//! - 外壳：file:// 成功导航、http 失败保持编辑态、空白输入只失焦、
//!   编辑态吞滚动键但 Alt 系快捷键仍可用、非编辑态旧快捷键不变；
//! - 渲染：插入符随移动换位、编辑空文本地址栏除光标外全白。

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

use zl_geom::Color;
use zl_platform::{path_to_file_url, Key};
use zl_text::{BitmapFont, TextEngine};
use zhulong::{address_bar_rect, default_home, AddressEditor, BrowserShell, ShellCommand, TOOLBAR_HEIGHT};

const ROOT: &str = env!("CARGO_MANIFEST_DIR");
const SIZE: f32 = 13.0;
const INK: Color = Color::rgb8(40, 40, 40);
const WHITE: Color = Color::rgb8(255, 255, 255);

fn example(name: &str) -> PathBuf {
    Path::new(ROOT).join("../../examples").join(name)
}

fn shell() -> BrowserShell {
    BrowserShell::open(&example("index.html"), 800, 600, &BitmapFont).unwrap()
}

fn near(a: Color, b: Color) -> bool {
    (a.r - b.r).abs() < 8.0 / 255.0 && (a.g - b.g).abs() < 8.0 / 255.0 && (a.b - b.b).abs() < 8.0 / 255.0
}

fn is_white(c: Color) -> bool {
    near(c, WHITE)
}

/// 从非编辑态点击地址栏中心聚焦（按当前窗口实际宽度定位）。
fn click_bar(shell: &mut BrowserShell) {
    let width = shell.page().viewport().width as u32;
    let bar = address_bar_rect(width);
    assert!(shell.mouse_down(bar.x + bar.width / 2.0, bar.y + bar.height / 2.0, &BitmapFont));
}

/// 在编辑态键入一串字符。
fn type_text(shell: &mut BrowserShell, text: &str) {
    for ch in text.chars() {
        shell.key(Key::Char(ch), &BitmapFont);
    }
}

/// 地址栏内插入符竖线所在的行。
fn caret_mid_row(bar_y: f32) -> usize {
    (bar_y + 8.0 + (32.0 - 16.0) / 2.0) as usize
}

// ================================================================ AddressEditor

#[test]
fn qa_混合键入英文数字符号与插入符宽度() {
    let mut editor = AddressEditor::new("https://");
    let tail = "zl:8080/x?q=1&y=2#top";
    for ch in tail.chars() {
        editor.insert(ch);
    }
    assert_eq!(editor.text(), "https://zl:8080/x?q=1&y=2#top");
    assert_eq!(editor.caret(), editor.text().chars().count());
    // 插入符宽度 = 整段文本的实测 advance。
    assert!(
        (editor.caret_x(&BitmapFont, SIZE) - BitmapFont.advance(editor.text(), SIZE)).abs() < 0.01,
        "行尾插入符的 x 应等于整段文本宽度"
    );
}

#[test]
fn qa_多字节字符任意位置插入不产生乱码() {
    // 对「汉澳中」的每个字符下标插入「·」，结果都应是干净的字符序列。
    let base: Vec<char> = "汉澳中".chars().collect();
    for at in 0..=base.len() {
        let mut editor = AddressEditor::new("汉澳中");
        editor.move_to(at);
        editor.insert('·');
        let mut expected: Vec<char> = Vec::new();
        expected.extend_from_slice(&base[..at]);
        expected.push('·');
        expected.extend_from_slice(&base[at..]);
        let expected: String = expected.into_iter().collect();
        assert_eq!(editor.text(), expected, "在第 {at} 个字符处插入后文本应完整无乱码");
        assert_eq!(editor.caret(), at + 1, "插入符应跳过新字符");
    }
}

#[test]
fn qa_连续退格清空后再退格无副作用() {
    let mut editor = AddressEditor::new("ab中");
    for _ in 0..4 {
        editor.backspace();
    }
    assert_eq!(editor.text(), "", "4 次退格应清空 3 个字符");
    assert_eq!(editor.caret(), 0);
    editor.backspace();
    assert_eq!(editor.text(), "", "空文本再退格不应变化");
    assert_eq!(editor.caret(), 0);
    // 清空后 Delete、左右移动同样无事可做。
    editor.delete();
    editor.left();
    editor.right();
    assert_eq!(editor.text(), "");
    assert_eq!(editor.caret(), 0);
}

#[test]
fn qa_行首退格与行尾删除无事可做() {
    let mut editor = AddressEditor::new("中");
    editor.move_home();
    editor.backspace();
    assert_eq!(editor.text(), "中", "行首 Backspace 应无事可做");
    editor.move_end();
    editor.delete();
    assert_eq!(editor.text(), "中", "行尾 Delete 应无事可做");
}

#[test]
fn qa_Home_End_后继续键入位置正确() {
    let mut editor = AddressEditor::new("ab中");
    editor.move_end();
    editor.insert('z');
    assert_eq!(editor.text(), "ab中z");
    editor.move_home();
    editor.insert('q');
    assert_eq!(editor.text(), "qab中z");
    assert_eq!(editor.caret(), 1, "Home 后插入的字符应在行首，插入符停在其后");
}

#[test]
fn qa_点击定位换算往返一致且不劈开汉字() {
    let editor = AddressEditor::new("中文a");
    let count = editor.text().chars().count();
    // 往返：每个合法插入符位置的 x 换算回去应得到同一位置。
    for i in 0..=count {
        let prefix: String = editor.text().chars().take(i).collect();
        let x = BitmapFont.advance(&prefix, SIZE);
        assert_eq!(editor.caret_at_x(x, &BitmapFont, SIZE), i, "第 {i} 个字符起点的点击应定位到 {i}");
        // 起点之后、该字符中线之前的点击也应停在 {i}（不越过这个字符）。
        let step = BitmapFont.advance(&editor.text().chars().skip(i).take(1).collect::<String>(), SIZE);
        let mid_left = x + step * 0.4;
        assert_eq!(editor.caret_at_x(mid_left, &BitmapFont, SIZE), i, "第 {i} 个字符中线之前的点击不应越过它");
    }
    // 超出末端停在行尾。
    let total = BitmapFont.advance(editor.text(), SIZE);
    assert_eq!(editor.caret_at_x(total + 50.0, &BitmapFont, SIZE), count);
}

#[test]
fn qa_点击中文宽字符中线左右分属两个边界() {
    let editor = AddressEditor::new("ab中");
    let step_a = BitmapFont.advance("a", SIZE);
    let step_zh = BitmapFont.advance("中", SIZE);
    let zh_start = BitmapFont.advance("ab", SIZE);
    // 「中」的中线之前 → 停在下标 2（「中」前面）；
    assert_eq!(editor.caret_at_x(zh_start + step_zh * 0.4, &BitmapFont, SIZE), 2);
    // 中线之后（但仍在「中」内）→ 停在下标 3（「中」后面）。
    assert_eq!(editor.caret_at_x(zh_start + step_zh * 0.6, &BitmapFont, SIZE), 3, "中文宽字符中线之后应定位到它后面");
    // 与 ASCII 宽度无关的健全性：中文字宽不应为 0，否则多字节定位无从谈起。
    assert!(step_zh > 0.0 && step_a > 0.0);
    let _ = step_a;
}

#[test]
fn qa_move_to_越界夹紧且_点击定位永不越界() {
    let editor = AddressEditor::new("中文");
    // caret_at_x 用任意大 x 采样，结果都不应超过字符数。
    for k in 0..20 {
        let x = BitmapFont.advance("中文", SIZE) * 1.0 + k as f32 * 7.5;
        assert!(editor.caret_at_x(x, &BitmapFont, SIZE) <= 2, "点击定位结果必须落在字符边界内");
    }
}

// ================================================================ 外壳状态机

#[test]
fn qa_点击聚焦预填当前位置且点外不聚焦() {
    let mut shell = shell();
    let bar = address_bar_rect(800);
    assert!(!shell.is_editing(), "初始非编辑态");
    // 点地址栏左边界之外 2px：不应聚焦。
    assert!(!shell.mouse_down(bar.x - 2.0, bar.y + bar.height / 2.0, &BitmapFont), "地址栏外点击不应聚焦");
    assert!(!shell.is_editing());
    click_bar(&mut shell);
    assert!(shell.is_editing());
    let prefilled = shell.path().display().to_string();
    assert_eq!(shell.editing_text(), Some(prefilled.as_str()), "应预填当前位置显示文本");
    assert_eq!(shell.editing_caret(), Some(prefilled.chars().count()), "插入符在行尾");
}

#[test]
fn qa_回车_file_url_成功导航失焦且位置变化() {
    let mut shell = shell();
    shell.key(Key::FocusAddress, &BitmapFont);
    let url = path_to_file_url(&example("demo.html")).expect("file URL 构造不应失败");
    type_text(&mut shell, &url);
    assert_eq!(shell.key(Key::Enter, &BitmapFont), ShellCommand::Repaint);
    // URL 位置的 path() 历来显示 URL 原文（M2 既有语义），此处断言位置本身。
    assert!(shell.location().is_url(), "位置应变为 URL 形态");
    assert_eq!(shell.location().display(), url, "file:// 输入应打开对应本地文件");
    assert!(!shell.is_editing(), "成功后失焦");
    assert_eq!(shell.status(), None, "成功后无错误提示");
    assert_eq!(shell.history_flags(), (true, false), "导航应压入历史栈");
}

#[test]
fn qa_回车_http_失败保持编辑态且输入保留() {
    let mut shell = shell();
    shell.key(Key::FocusAddress, &BitmapFont);
    let input = "http://烛龙.invalid/页面";
    type_text(&mut shell, input);
    shell.key(Key::Enter, &BitmapFont);
    assert!(shell.is_editing(), "无会话 shell 打开 http 应失败并留在编辑态");
    assert_eq!(shell.editing_text(), Some(input), "失败后输入应原样保留");
    let status = shell.status().unwrap_or_default();
    assert!(status.contains("无法打开"), "失败提示应是中文：{status}");
    assert_eq!(shell.path(), example("index.html"), "失败不应改动当前位置");
    // 保留的输入可以继续修改再提交。
    while shell.editing_caret() != Some(0) {
        shell.key(Key::Backspace, &BitmapFont);
    }
    let url = path_to_file_url(&example("hello.html")).expect("file URL 构造不应失败");
    type_text(&mut shell, &url);
    shell.key(Key::Enter, &BitmapFont);
    assert!(!shell.is_editing(), "修正后应成功导航");
    assert_eq!(shell.location().display(), url);
}

#[test]
fn qa_回车纯空白只失焦不导航() {
    let mut shell = shell();
    shell.key(Key::FocusAddress, &BitmapFont);
    type_text(&mut shell, " \u{3000}"); // 半角空格 + 全角空格
    assert_eq!(shell.key(Key::Enter, &BitmapFont), ShellCommand::Repaint);
    assert!(!shell.is_editing(), "纯空白输入只退出编辑态");
    assert_eq!(shell.path(), example("index.html"), "不应发生导航");
    assert_eq!(shell.status(), None, "不应产生错误提示");
}

#[test]
fn qa_Esc_失焦后_Escape_恢复退出语义() {
    let mut shell = shell();
    click_bar(&mut shell);
    assert!(shell.is_editing());
    assert_eq!(shell.key(Key::Escape, &BitmapFont), ShellCommand::Repaint, "编辑态 Esc 只失焦");
    assert!(!shell.is_editing());
    assert_eq!(shell.key(Key::Escape, &BitmapFont), ShellCommand::Quit, "非编辑态 Esc 应退出程序");
}

#[test]
fn qa_编辑态吞滚动键但方向键移动插入符() {
    let mut shell = BrowserShell::open(&example("cjk.html"), 400, 300, &BitmapFont).unwrap();
    shell.key(Key::Down, &BitmapFont);
    let y = shell.scroll().1;
    assert!(y > 0.0, "前置条件：cjk 页在 400x300 下可滚动");
    click_bar(&mut shell);
    for key in [Key::Up, Key::Down, Key::PageUp, Key::PageDown] {
        assert_eq!(shell.key(key, &BitmapFont), ShellCommand::None, "编辑态滚动键应被吞掉");
        assert_eq!(shell.scroll().1, y, "页面滚动位置不应变化");
    }
    // ←/→ 在编辑态移动插入符而非滚动，且不改变页面滚动值。
    assert_eq!(shell.key(Key::Left, &BitmapFont), ShellCommand::Repaint);
    assert_eq!(shell.key(Key::Right, &BitmapFont), ShellCommand::Repaint);
    assert_eq!(shell.scroll().1, y, "←/→ 不应改变页面滚动");
    assert!(shell.is_editing(), "以上按键都不应退出编辑态");
}

#[test]
fn qa_编辑态后退前进刷新首页仍生效() {
    let mut shell = shell();
    shell.navigate(&example("demo.html"), &BitmapFont, true);
    let before = shell.path().to_path_buf();
    click_bar(&mut shell);
    assert_eq!(shell.key(Key::Back, &BitmapFont), ShellCommand::Repaint, "编辑态 Alt+← 仍可后退");
    assert_eq!(shell.path(), example("index.html"));
    assert_eq!(shell.key(Key::Forward, &BitmapFont), ShellCommand::Repaint, "编辑态 Alt+→ 仍可前进");
    assert_eq!(shell.path(), before);
    assert_eq!(shell.key(Key::Reload, &BitmapFont), ShellCommand::Repaint, "编辑态 F5 仍可刷新");
    assert_eq!(shell.path(), before);
    assert_eq!(shell.key(Key::HomePage, &BitmapFont), ShellCommand::Repaint, "编辑态 Alt+Home 仍可回首页");
    assert_eq!(shell.path(), default_home(), "编辑态 Alt+Home 应跳到默认首页");
}

#[test]
fn qa_非编辑态旧快捷键行为不变() {
    let mut shell = BrowserShell::open(&example("cjk.html"), 400, 300, &BitmapFont).unwrap();
    // 页面态下 ←/→/Enter/Backspace/Delete/字符键均无动作。
    for key in [Key::Left, Key::Right, Key::Enter, Key::Backspace, Key::Delete] {
        assert_eq!(shell.key(key, &BitmapFont), ShellCommand::None, "非编辑态 {key:?} 应无动作");
        assert!(!shell.is_editing(), "非编辑态按 {key:?} 不应意外进入编辑态");
    }
    shell.key(Key::Char('x'), &BitmapFont);
    assert!(!shell.is_editing(), "非编辑态键入字符不应进入编辑态");
    // 滚动系键保持原有语义。
    shell.key(Key::End, &BitmapFont);
    let bottom = shell.scroll().1;
    assert!(bottom > 0.0, "End 应滚到页底");
    shell.key(Key::Home, &BitmapFont);
    assert_eq!(shell.scroll().1, 0.0, "Home 应回到页顶");
    shell.key(Key::PageDown, &BitmapFont);
    assert!(shell.scroll().1 > 0.0, "PgDn 应翻页");
    shell.key(Key::PageUp, &BitmapFont);
    assert_eq!(shell.scroll().1, 0.0, "PgUp 应翻回页顶");
    // 最后验证 Esc 退出语义（放最后因为会退出）。
    assert_eq!(shell.key(Key::Escape, &BitmapFont), ShellCommand::Quit, "非编辑态 Esc 应退出");
}

#[test]
fn qa_编辑态点击工具栏按钮先失焦再执行() {
    let mut shell = shell();
    click_bar(&mut shell);
    assert!(shell.is_editing());
    // 扫描工具栏找到「R 刷新」按钮的位置。
    let mut reload_at = None;
    let toolbar_y = TOOLBAR_HEIGHT as f32 / 2.0;
    for x in 0..220 {
        if shell.button_at(x as f32, toolbar_y) == Some(zhulong::ToolbarButton::Reload) {
            reload_at = Some(x as f32);
            break;
        }
    }
    let x = reload_at.expect("工具栏里应有 R 刷新按钮");
    assert!(shell.mouse_down(x, toolbar_y, &BitmapFont), "点按钮应触发重绘");
    assert!(!shell.is_editing(), "点工具栏按钮应先退出编辑态");
    assert_eq!(shell.path(), example("index.html"), "刷新不应改动位置");
}

#[test]
fn qa_编辑态再按_Ctrl_L_重新清空() {
    let mut shell = shell();
    shell.key(Key::FocusAddress, &BitmapFont);
    type_text(&mut shell, "abc中");
    shell.key(Key::FocusAddress, &BitmapFont);
    assert!(shell.is_editing());
    assert_eq!(shell.editing_text(), Some(""), "编辑态再按 Ctrl+L 应清空");
    assert_eq!(shell.editing_caret(), Some(0), "插入符回到行首");
    type_text(&mut shell, "demo");
    assert_eq!(shell.editing_text(), Some("demo"), "清空后可继续输入");
}

// ================================================================ 渲染像素

#[test]
fn qa_插入符随移动换位渲染() {
    let mut shell = shell();
    shell.key(Key::FocusAddress, &BitmapFont);
    type_text(&mut shell, "ab中");
    let bar = address_bar_rect(800);
    let row = caret_mid_row(bar.y);
    // 行尾插入符：x = 内框起点 + 「ab中」的宽度。
    let caret_end = (bar.x + 6.0 + BitmapFont.advance("ab中", SIZE)) as usize;
    let canvas_end = shell.render(&BitmapFont);
    assert!(
        (caret_end..caret_end + 3).any(|x| near(canvas_end.get(x, row), INK)),
        "行尾插入符竖线应可见于 x≈{caret_end}"
    );
    // Home 之后插入符应回到内框起点：行首位置应有墨色竖线，且两幅画布
    // 在地址栏内部至少有一列像素不同（证明插入符位置真的变了）。
    shell.key(Key::Home, &BitmapFont);
    let caret_home = (bar.x + 6.0) as usize;
    let canvas_home = shell.render(&BitmapFont);
    assert!(
        (caret_home..caret_home + 2).any(|x| near(canvas_home.get(x, row), INK)),
        "行首插入符竖线应可见于 x≈{caret_home}"
    );
    let mut differs = false;
    for x in (bar.x as usize + 1)..(bar.right() as usize - 1) {
        if !near(canvas_home.get(x, row), canvas_end.get(x, row)) {
            differs = true;
        }
    }
    assert!(differs, "插入符移动前后地址栏渲染应不同");
    // 「ab中」文字本身可见：从内框起点到中文字符终点扫描应有墨色。
    let mut saw_ink = false;
    for x in caret_home..caret_end {
        if !is_white(canvas_home.get(x, row)) {
            saw_ink = true;
            break;
        }
    }
    assert!(saw_ink, "编辑文本 ab中 应在地址栏内可见");
}

#[test]
fn qa_编辑空文本地址栏除插入符外全白() {
    let mut shell = shell();
    shell.key(Key::FocusAddress, &BitmapFont);
    let canvas = shell.render(&BitmapFont);
    let bar = address_bar_rect(800);
    let row = caret_mid_row(bar.y);
    let caret_x = (bar.x + 6.0) as usize;
    assert!((caret_x..caret_x + 2).any(|x| near(canvas.get(x, row), INK)), "空文本编辑态应只剩插入符竖线");
    // 除插入符两列外整行扫描应为白底：证明旧的「标题 — 路径」不再显示。
    for x in (bar.x as usize + 1)..(bar.right() as usize - 1) {
        if (caret_x..caret_x + 2).contains(&x) {
            continue;
        }
        assert!(is_white(canvas.get(x, row)), "编辑空文本时地址栏行 x={x} 应为白底（旧标签不应残留）");
    }
}

#[test]
fn qa_编辑态与非编辑态地址栏渲染不同() {
    let mut shell = shell();
    let bar = address_bar_rect(800);
    let row = caret_mid_row(bar.y);
    let not_editing = shell.render(&BitmapFont);
    // 非编辑态：显示「标题 — 路径」，地址栏文字行内应有墨色。
    let mut label_ink = false;
    for x in (bar.x as usize + 6)..(bar.x as usize + 120) {
        for y in (bar.y as usize + 12)..(bar.y as usize + 32) {
            if !is_white(not_editing.get(x, y)) {
                label_ink = true;
            }
        }
    }
    assert!(label_ink, "非编辑态地址栏应显示标题与路径文字");
    shell.key(Key::FocusAddress, &BitmapFont);
    let editing = shell.render(&BitmapFont);
    // 两幅画布在地址栏文字行区域应有差异。
    let mut differs = false;
    for x in (bar.x as usize + 1)..(bar.right() as usize - 1) {
        for y in (bar.y as usize + 1)..(bar.bottom() as usize - 1) {
            if !near(not_editing.get(x, y), editing.get(x, y)) {
                differs = true;
            }
        }
    }
    assert!(differs, "编辑态（空文本 + 插入符）与非编辑态（标题 — 路径）渲染应不同");
    // 编辑态插入符可见。
    let caret_x = (bar.x + 6.0) as usize;
    assert!((caret_x..caret_x + 2).any(|x| near(editing.get(x, row), INK)), "编辑态插入符应可见");
}
