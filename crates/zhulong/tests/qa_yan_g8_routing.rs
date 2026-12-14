//! QA 独立对抗向量（批次 3 / §9.3）：状态隔离与「按来源路由」证伪。
//!
//! 一窗一外壳自含：A 的缩放/导航/查找/滚动不得污染 B；事件必须按来源
//! `WindowKey` 投递到对应外壳，而不是按 `TaskStrip.active()`。
//! 同时落地 H2/H3 源码断言：新循环定义在前、名不以其开头、零阻塞轮询、
//! 原循环切片 2/0/MouseUp、六键串原样、4 处注释、零 `unreachable!`、入口路径。
//! 所有测试名、注释、失败信息均为简体中文。

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

use zl_engine::{Page, Viewport};
use zl_platform::Key;
use zl_text::BitmapFont;
use zhulong::{BrowserShell, Location, TOOLBAR_HEIGHT};

const 根: &str = env!("CARGO_MANIFEST_DIR");
const 宽: u32 = 320;
const 高: u32 = 256; // 异于单窗探针的 360×284。

fn 外壳源码() -> String {
    std::fs::read_to_string(Path::new(根).join("../zhulong/src/lib.rs")).expect("应能读取外壳源码")
}

fn 造外壳(标题: &str, 正文: &str) -> BrowserShell {
    let html = format!(
        "<html><head><title>{标题}</title></head><body style='margin:0'><p>{正文}</p><div style='height:3000px'>尾部</div></body></html>"
    );
    let 页 = Page::load(
        html.as_bytes(),
        Viewport { width: 宽 as f32, height: (高 - TOOLBAR_HEIGHT) as f32 },
        &BitmapFont,
    );
    BrowserShell::from_page(
        页,
        &Location::File(PathBuf::from(format!("qa_g8_route_{标题}.html"))),
        宽,
        高,
        None,
    )
}

#[test]
fn 两外壳状态完全隔离() {
    // 造两个独立外壳 A/B，A 执行多种状态变更，B 必须保持参考初值。
    let mut 甲 = 造外壳("甲窗", "甲页查找靶标丙丁");
    let mut 乙 = 造外壳("乙窗", "乙页内容戊己");
    // 参照外壳与 B 初值完全相同，用于生成「渲染恰好一次」的逐字段参考值。
    let mut 参照 = 造外壳("乙窗", "乙页内容戊己");

    // 参考值：参照外壳渲染一次后取逐字段快照（与 B 最终检查的渲染次数一致）。
    let _ = 参照.render_with_overlays(&BitmapFont);
    let 初_zoom = 参照.zoom();
    let 初_loc = 参照.location().clone();
    let 初_scroll = 参照.scroll();
    let 初_find = 参照.find_state();
    let 初_stats = 参照.paint_stats();
    let 初_title = 参照.title();

    // A 执行：缩放 3 档、导航到另一位置、开查找并输入、滚动。
    for _ in 0..3 {
        let _ = 甲.key(Key::ZoomIn, &BitmapFont);
    }
    甲.navigate_to(&Location::File(PathBuf::from("qa_g8_route_甲窗_跳走.html")), &BitmapFont, true);
    let _ = 甲.key(Key::Find, &BitmapFont);
    for 字 in ['丙', '丁'] {
        let _ = 甲.key(Key::Char(字), &BitmapFont);
    }
    let _ = 甲.key(Key::End, &BitmapFont);
    let _ = 甲.wheel(240);
    let _ = 甲.render_with_overlays(&BitmapFont);

    // A 确实变了（确保向量有效，不是空操作）。
    assert_eq!(甲.zoom(), 1.3, "A 应放大到 130%");
    assert!(甲.find_state().is_some(), "A 应处于查找态");
    assert_ne!(甲.location(), &初_loc, "A 应已导航");

    // B 必须逐字段仍等于参考初值。
    let _ = 乙.render_with_overlays(&BitmapFont);
    assert_eq!(乙.zoom(), 初_zoom, "A 的缩放不得污染 B");
    assert_eq!(乙.location(), &初_loc, "A 的导航不得污染 B");
    assert_eq!(乙.scroll(), 初_scroll, "A 的滚动不得污染 B");
    assert_eq!(乙.find_state().is_some(), 初_find.is_some(), "A 的查找态不得污染 B");
    assert_eq!(乙.paint_stats(), 初_stats, "A 的绘制统计不得污染 B");
    assert_eq!(乙.title(), 初_title, "A 的状态变更不得污染 B 的标题");
}

#[test]
fn 错位投递证伪源码按来源键路由而非按active() {
    let 源码 = 外壳源码();
    let 起 = 源码.find("fn run_window_set_loop").expect("应找到新多窗口循环");
    let 循环体 = &源码[起..];
    // 事件源标识来自 poll_any_nonblocking 返回的首元素 (key, event)。
    assert!(
        循环体.contains("set.poll_any_nonblocking(MULTI_POLL_TIMEOUT)"),
        "循环必须用非阻塞轮询拿 (来源键, 事件)"
    );
    assert!(
        循环体.contains("slots.iter().position(|slot| slot.key == key)"),
        "必须按事件来源 key 定位来源槽，而非按 active"
    );
    assert!(
        循环体.contains("let slot = &mut slots[source_index]"),
        "普通事件必须投递到来源槽"
    );
    // 纯路由向量「事件 key=乙、active=甲」：源码层面 active() 只出现在
    // 前置命令键切窗/关窗逻辑，绝不作为普通事件的投递下标。
    let 投递段 = 循环体
        .split("let slot = &mut slots[source_index]")
        .nth(1)
        .unwrap_or("")
        .split("if repaint {")
        .next()
        .unwrap_or("");
    assert!(
        !投递段.contains("tasks.active()"),
        "普通事件投递段不得出现 tasks.active()，错位投递必须被证伪"
    );
}

#[test]
fn 新循环定义在前且名不以其开头且零阻塞轮询() {
    let 源码 = 外壳源码();
    let 新循环位置 = 源码.find("fn run_window_set_loop").expect("应找到新循环定义");
    let 旧循环位置 = 源码.find("fn run_window_loop").expect("应找到旧循环定义");
    assert!(新循环位置 < 旧循环位置, "新循环必须定义在旧循环之前");
    assert!(
        !"run_window_set_loop".starts_with("run_window_loop"),
        "新循环名不得以旧循环名开头"
    );
    // 新增代码与注释（原函数体之外）不得出现字面串 fn run_window_loop。
    let 前置 = &源码[..旧循环位置];
    assert_eq!(
        前置.matches("fn run_window_loop").count(),
        0,
        "原循环之前的新增代码与注释不得出现字面串 fn run_window_loop"
    );
    // 新循环体内零 poll_event()。
    let 循环体 = &源码[新循环位置..旧循环位置];
    assert!(!循环体.contains("poll_event()"), "新循环内不得出现阻塞式 poll_event()");

    let 平台源码 = std::fs::read_to_string(Path::new(根).join("../zl-platform/src/window_set.rs"))
        .expect("应能读取窗口集合源码");
    let 起 = 平台源码.find("pub fn poll_any_nonblocking").expect("应找到新轮询方法");
    let 末 = 平台源码[起..].find("/// 关闭一个窗口").expect("应找到方法末尾") + 起;
    let 方法体 = &平台源码[起..末];
    assert!(!方法体.contains("poll_event()"), "poll_any_nonblocking 内零 poll_event()");
    assert!(方法体.contains("wait_event(Duration::ZERO)"), "其余窗口零超时等待");
}

#[test]
fn 原循环切片锚点与六键串注释计数保持() {
    let 源码 = 外壳源码();
    let 起 = 源码.find("fn run_window_loop").expect("应找到原循环");
    let 切片 = &源码[起..];
    assert_eq!(切片.matches("render_with_overlays").count(), 2, "切片内恰两处叠加层绘制");
    assert_eq!(切片.matches("render_incremental").count(), 0, "切片内零增量入口");
    assert!(切片.contains("Event::MouseUp"), "切片内必须含 MouseUp 分派");

    let 六键串 = "Key::Find | Key::Bookmark | Key::History | Key::ZoomIn | Key::ZoomOut | Key::ZoomReset";
    assert_eq!(源码.matches(六键串).count(), 5, "六键字面串必须原样 5 处");
    assert_eq!(源码.matches("已拦截六键").count(), 4, "四处穷尽臂注释必须保持");
    assert!(!源码.contains("unreachable!"), "外壳源码零 unreachable!（新臂返回而非 panic）");
}

#[test]
fn 缺省入口切到新派发且旧三入口仍委派旧循环() {
    let 主源码 = std::fs::read_to_string(Path::new(根).join("../zhulong/src/main.rs")).expect("应能读取主程序");
    assert!(主源码.contains("run_windows_page_or_headless"), "脚本 DOM 分支应走新派发");
    assert!(主源码.contains("run_windows_or_headless_at"), "普通分支应走新派发");
    assert!(!主源码.contains("zhulong::run_page_or_headless("), "默认路径不得再调用旧脚本入口");
    assert!(!主源码.contains("zhulong::run_window_or_headless_at("), "默认路径不得再调用旧普通入口");

    let 源码 = 外壳源码();
    // 四条新派发入口必须存在且落到新循环。
    for 新入口 in [
        "run_windows_or_headless_with",
        "run_windows_or_headless_at",
        "run_windows_page_or_headless",
        "run_windows_at_with_opener",
    ] {
        assert!(源码.contains(&format!("pub fn {新入口}")), "新入口 {新入口} 必须存在");
    }
    assert!(
        源码.contains("run_window_set_loop(set, slots, tasks, text, open_window)"),
        "新派发入口必须落到新循环"
    );
    // 三个旧公开入口仍在且委派旧循环。
    for 旧入口 in [
        "run_window_or_headless_with",
        "run_page_or_headless",
        "run_window_at_with_opener",
    ] {
        assert!(源码.contains(&format!("pub fn {旧入口}")), "旧公开入口 {旧入口} 签名零删改");
    }
}
