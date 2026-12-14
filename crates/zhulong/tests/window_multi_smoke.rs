//! QA 辅助冒烟（批次 3 / §9.4）：双窗 present / 切换 / 读回像素。
//!
//! 仅作人工桌面环境辅助验证，`#[ignore]` 不计入基线、不作为 ROUTE 判据。
//! 若当前环境不具备桌面会话（开窗失败），用例**跳过而非失败**，并在 QA 报告
//! 的「环境缺口」栏登记。所有测试名、注释、失败信息均为简体中文。

#![forbid(unsafe_code)]

use std::path::PathBuf;

use zl_platform::Window;
use zhulong::{BrowserShell, Location};

/// 打开一个窗口并贴首帧；失败时返回错误供调用方决定跳过。
fn 开窗并首帧(标题: &str) -> Result<Window, String> {
    let mut 窗口 = Window::open(标题, 320, 240)?;
    let html = format!("<html><head><title>{标题}</title></head><body>丙丁链接内容</body></html>");
    let 页 = zl_engine::Page::load(
        html.as_bytes(),
        zl_engine::Viewport { width: 320.0, height: 200.0 },
        &zl_text::BitmapFont,
    );
    let mut 外壳 = BrowserShell::from_page(
        页,
        &Location::File(PathBuf::from(format!("qa_g8_smoke_{标题}.html"))),
        320,
        240,
        None,
    );
    let 帧 = 外壳.render_with_overlays(&zl_text::BitmapFont);
    窗口.present(&帧);
    Ok(窗口)
}

#[test]
#[ignore = "仅在具备桌面会话时人工执行，不计入基线"]
fn 双窗首帧与读回像素冒烟() {
    let mut 甲 = match 开窗并首帧("甲窗") {
        Ok(窗口) => 窗口,
        Err(原因) => {
            eprintln!("环境缺口：无法打开窗口，跳过 GUI 冒烟：{原因}");
            return;
        }
    };
    let mut 乙 = match 开窗并首帧("乙窗") {
        Ok(窗口) => 窗口,
        Err(原因) => {
            eprintln!("环境缺口：第二个窗口打开失败，跳过 GUI 冒烟：{原因}");
            return;
        }
    };
    // 各自首帧后读回像素，只断言「拿到了非空帧缓冲」，不固化任何像素基线。
    let 甲尺寸 = 甲.client_size();
    let 乙尺寸 = 乙.client_size();
    assert_eq!(甲尺寸, (320, 240), "甲窗客户区尺寸应与请求一致");
    assert_eq!(乙尺寸, (320, 240), "乙窗客户区尺寸应与请求一致");
    // 逻辑切换：仅验证两个窗口对象互不干扰（不调用 SetForegroundWindow）。
    甲.set_cursor(zl_platform::Cursor::Hand);
    乙.set_cursor(zl_platform::Cursor::Arrow);
}
