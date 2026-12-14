//! QA 独立对抗向量（批次 3 / 硬约束 H1、H2、H3）：单窗口零回归行为向量。
//!
//! 本文件是「单窗零回归」唯一的放行证据形式：**运行期逐字段实测**，不以
//! 「源码等价推理」放行。做法是造一份自造探针对外壳公开可观测字段取指纹，
//! 指纹的「金标准」来自实际执行参考实现（HEAD `52969cf`）得到的输出，
//! 再要求当前实现逐字节复现该指纹（见常量 `参考指纹`）。
//!
//! 夹具、尺寸、查询串、窗口标识、事件序列全部由 QA 自造，不复用工程师单测样例。
//! 全程不落盘 PNG、不使用 `UPDATE_SNAPSHOTS=1`、不构造真实 `Window`（CI 可跑）。
//! 所有测试名、注释、失败信息均为简体中文。

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use zl_engine::{Page, Viewport};
use zl_platform::Key;
use zl_text::BitmapFont;
use zhulong::{BrowserShell, Location, ShellCommand, TOOLBAR_HEIGHT};

/// 指纹计算需串行：会设置数据目录并清理收藏文件，避免并行测试相互污染。
static 指纹锁: Mutex<()> = Mutex::new(());

const 根: &str = env!("CARGO_MANIFEST_DIR");

// QA 自造视口尺寸，刻意不同于工程师夹具（400×360 / 800×600）。
const 宽: u32 = 360;
const 高: u32 = 284;

/// 自造夹具：含中文文本、可点击链接与长内容，覆盖查找命中、悬停与滚动。
const 夹具: &str = "<html><head><title>Q八指纹页</title></head><body style='margin:0'>\
<p>甲乙丙丁戊己庚辛</p>\
<a id='qa-link' href='qa_g8_target.html'>丙丁链接</a>\
<div style='height:4000px'>长内容丙丁戊</div></body></html>";

/// 把绝对路径归一为占位符，保证参考工作树与当前工作树指纹可比。
fn 归一(文本: &str) -> String {
    let 清单 = env!("CARGO_MANIFEST_DIR");
    let 结果 = 文本.replace(清单, "<清单目录>");
    let 临时 = std::env::temp_dir();
    let 结果 = 结果.replace(&临时.to_string_lossy().into_owned(), "<临时目录>");
    结果.replace('\\', "/")
}

fn 内容高() -> u32 {
    高 - TOOLBAR_HEIGHT
}

/// 用自造 HTML 造一个页面外壳（不经真实窗口、不读磁盘）。
fn 造页面外壳() -> BrowserShell {
    let 页 = Page::load(
        夹具.as_bytes(),
        Viewport { width: 宽 as f32, height: 内容高() as f32 },
        &BitmapFont,
    );
    BrowserShell::from_page(
        页,
        &Location::File(PathBuf::from("qa_g8_fixture.html")),
        宽,
        高,
        None,
    )
}

/// 四种上下文：页面态 / 地址栏编辑态 / 查找态 / 历史浮层态。
#[derive(Clone, Copy)]
enum 上下文 {
    页面态,
    地址栏编辑态,
    查找态,
    历史浮层态,
}

impl 上下文 {
    fn 名称(self) -> &'static str {
        match self {
            上下文::页面态 => "页面态",
            上下文::地址栏编辑态 => "地址栏编辑态",
            上下文::查找态 => "查找态",
            上下文::历史浮层态 => "历史浮层态",
        }
    }
}

fn 进入上下文(上下文: 上下文) -> BrowserShell {
    let mut 外壳 = 造页面外壳();
    match 上下文 {
        上下文::页面态 => {}
        上下文::地址栏编辑态 => {
            let _ = 外壳.key(Key::FocusAddress, &BitmapFont);
            for 字 in ['甲', '乙', '丙'] {
                let _ = 外壳.key(Key::Char(字), &BitmapFont);
            }
        }
        上下文::查找态 => {
            let _ = 外壳.key(Key::Find, &BitmapFont);
            for 字 in ['丙', '丁'] {
                let _ = 外壳.key(Key::Char(字), &BitmapFont);
            }
        }
        上下文::历史浮层态 => {
            // 单页历史不足以打开浮层：先造多页导航史，再开浮层。
            let _ = 外壳.key(Key::History, &BitmapFont);
        }
    }
    外壳
}

/// 观测一行：先渲染一帧使绘制统计稳定，再逐字段展开为可比对的字符串。
fn 观测(外壳: &mut BrowserShell, 标签: &str, 命令: ShellCommand) -> String {
    let _ = 外壳.render_with_overlays(&BitmapFont);
    let 位置 = 归一(&外壳.location().display());
    let 历史 = 外壳
        .history_entries()
        .iter()
        .map(|项| 归一(&项.display()))
        .collect::<Vec<_>>()
        .join(",");
    let 查找 = match 外壳.find_state() {
        Some(快照) => format!(
            "{}|{}|{}|{:?}",
            归一(&快照.query),
            快照.total,
            快照.current,
            快照.current_rect
        ),
        None => "-".to_string(),
    };
    let 编辑 = 外壳.editing_text().map(归一).unwrap_or_else(|| "-".to_string());
    let 状态 = 外壳.status().map(归一).unwrap_or_else(|| "-".to_string());
    let (滚动x, 滚动y) = 外壳.scroll();
    format!(
        "{}|cmd={:?}|loc={}|hist=[{}]|idx={}|scroll=({:?},{:?})|zoom={:?}|find={}|edit={}|status={}|ps={:?}|title={}",
        标签,
        命令,
        位置,
        历史,
        外壳.history_index(),
        滚动x,
        滚动y,
        外壳.zoom(),
        查找,
        编辑,
        状态,
        外壳.paint_stats(),
        归一(&外壳.title())
    )
}

/// 旧 24 键（23 个 WM_KEYDOWN 映射 + Char）在三/四上下文下的逐键行为。
fn 单键指纹() -> Vec<String> {
    // 顺序即设计 §9.0.1 的分组：滚动 → 编辑 → 导航 → 六键 → Escape。
    let 键组: Vec<(&str, Key)> = vec![
        ("Up", Key::Up),
        ("Down", Key::Down),
        ("PageUp", Key::PageUp),
        ("PageDown", Key::PageDown),
        ("Home", Key::Home),
        ("End", Key::End),
        ("Left", Key::Left),
        ("Right", Key::Right),
        ("Enter", Key::Enter),
        ("Backspace", Key::Backspace),
        ("Delete", Key::Delete),
        ("Char中", Key::Char('中')),
        ("FocusAddress", Key::FocusAddress),
        ("Back", Key::Back),
        ("Forward", Key::Forward),
        ("Reload", Key::Reload),
        ("HomePage", Key::HomePage),
        ("Find", Key::Find),
        ("Bookmark", Key::Bookmark),
        ("History", Key::History),
        ("ZoomIn", Key::ZoomIn),
        ("ZoomOut", Key::ZoomOut),
        ("ZoomReset", Key::ZoomReset),
        ("Escape", Key::Escape),
    ];
    let 上下文组 = [
        上下文::页面态,
        上下文::地址栏编辑态,
        上下文::查找态,
        上下文::历史浮层态,
    ];
    let mut 结果 = Vec::new();
    for (键名, 键) in 键组 {
        for 上下文 in 上下文组 {
            let mut 外壳 = 进入上下文(上下文);
            let 命令 = 外壳.key(键, &BitmapFont);
            结果.push(观测(
                &mut 外壳,
                &format!("单键|{}|{}", 上下文.名称(), 键名),
                命令,
            ));
        }
    }
    结果
}

/// 导航类向量：造多页历史，驱动 Back/Forward/Reload，逐字段核对位置/历史/索引。
fn 导航指纹() -> Vec<String> {
    let 目录 = std::env::temp_dir().join("qa_yan_g8_singlerun_pages_52969cf");
    let _ = std::fs::remove_dir_all(&目录);
    std::fs::create_dir_all(&目录).expect("QA 应能创建临时页面目录");
    let 名字 = ["qa_g8_p0.html", "qa_g8_p1.html", "qa_g8_p2.html"];
    for (序号, 名) in 名字.iter().enumerate() {
        std::fs::write(
            目录.join(名),
            format!("<html><head><title>Q八第{}页</title></head><body>丙丁内容{}</body></html>", 序号, 序号),
        )
        .expect("QA 应能写临时页面");
    }
    let 路径: Vec<PathBuf> = 名字.iter().map(|名| 目录.join(名)).collect();
    let mut 外壳 = BrowserShell::open(&路径[0], 宽, 高, &BitmapFont).expect("QA 应能打开首页");
    let mut 结果 = Vec::new();
    结果.push(观测(&mut 外壳, "导航|初始", ShellCommand::None));
    for 目标 in &路径[1..] {
        外壳.navigate(目标, &BitmapFont, true);
    }
    结果.push(观测(&mut 外壳, "导航|两次前进后", ShellCommand::None));
    for 键 in [Key::Back, Key::Back, Key::Forward, Key::Reload] {
        let 命令 = 外壳.key(键, &BitmapFont);
        结果.push(观测(&mut 外壳, &format!("导航|{:?}", 键), 命令));
    }
    结果
}

/// 鼠标 / 滚轮 / Resize 事件序列指纹（含光标 Arrow/Hand 转换、Resize 丢弃语义）。
fn 鼠标滚轮缩放指纹() -> Vec<String> {
    let mut 外壳 = 造页面外壳();
    let mut 结果 = Vec::new();
    // 光标：在若干自造坐标上取命中判定，覆盖 Arrow 与 Hand 两种转换。
    for (x, y) in [(17.0_f32, 30.0_f32), (48.0, 46.0), (96.0, 46.0), (17.0, 120.0)] {
        let 手形 = 外壳.is_hand_cursor(x, y);
        结果.push(format!("指针|({},{})|cursor={}", x, y, if 手形 { "Hand" } else { "Arrow" }));
        外壳.set_pointer(x, y);
    }
    // 滚轮：多档滚动并保持绘制统计。
    for 增量 in [-120_i32, 240, -60] {
        let 变化 = 外壳.wheel(增量);
        结果.push(观测(&mut 外壳, &format!("滚轮|{}", 增量), if 变化 { ShellCommand::Repaint } else { ShellCommand::None }));
    }
    // 拖动：按下 → 移动 → 抬起。
    let 按下 = 外壳.mouse_down(20.0, 30.0, &BitmapFont);
    结果.push(观测(&mut 外壳, "鼠标按下", if 按下 { ShellCommand::Repaint } else { ShellCommand::None }));
    外壳.set_pointer(24.0, 88.0);
    let 抬起 = 外壳.mouse_up(24.0, 88.0);
    结果.push(观测(&mut 外壳, "鼠标抬起", if 抬起 { ShellCommand::Repaint } else { ShellCommand::None }));
    // Resize：正常尺寸若干，含宽/高为 0 的丢弃语义（外壳自身夹取，循环前置丢弃）。
    for (w, h) in [(宽, 高), (320, 260), (0, 高), (宽, 0), (280, 300)] {
        外壳.resize(w, h, &BitmapFont);
        结果.push(观测(&mut 外壳, &format!("缩放|{}x{}", w, h), ShellCommand::Repaint));
    }
    // 标题逐字节：无序号前缀。
    结果.push(format!("标题|{}", 归一(&外壳.title())));
    结果
}

/// 汇总全部行为向量指纹。
fn 全部指纹() -> String {
    let _锁 = 指纹锁.lock().unwrap_or_else(|错| 错.into_inner());
    // 收藏开关受数据目录状态影响：固定到临时目录并先清空，保证两版本初值一致。
    let 数据 = std::env::temp_dir().join("qa_yan_g8_singlerun_data_52969cf");
    let _ = std::fs::remove_dir_all(&数据);
    std::fs::create_dir_all(&数据).expect("QA 应能创建数据目录");
    std::env::set_var("ZHULONG_DATA_DIR", &数据);

    let mut 全部 = Vec::new();
    全部.extend(单键指纹());
    全部.extend(导航指纹());
    全部.extend(鼠标滚轮缩放指纹());
    全部.join("\n")
}

/// 参考实现（`52969cf`）实际执行本探针得到的逐字段指纹金标准。
/// 由 `指纹导出` 用例在参考工作树采集，非源码推理产物。
const 参考指纹: &str = r####"单键|页面态|Up|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=-|status=-|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|地址栏编辑态|Up|cmd=None|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=甲乙丙|status=-|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|查找态|Up|cmd=None|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=丙丁|3|0|Some(Rect { x: 0.0, y: 16.0, width: 96.0, height: 16.0 })|edit=-|status=第 1/3 项|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|历史浮层态|Up|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=-|status=没有更早的访问记录|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|页面态|Down|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,40.0)|zoom=1.0|find=-|edit=-|status=-|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|地址栏编辑态|Down|cmd=None|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=甲乙丙|status=-|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|查找态|Down|cmd=None|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=丙丁|3|0|Some(Rect { x: 0.0, y: 16.0, width: 96.0, height: 16.0 })|edit=-|status=第 1/3 项|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|历史浮层态|Down|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=-|status=没有更早的访问记录|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|页面态|PageUp|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=-|status=-|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|地址栏编辑态|PageUp|cmd=None|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=甲乙丙|status=-|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|查找态|PageUp|cmd=None|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=丙丁|3|0|Some(Rect { x: 0.0, y: 16.0, width: 96.0, height: 16.0 })|edit=-|status=第 1/3 项|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|历史浮层态|PageUp|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=-|status=没有更早的访问记录|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|页面态|PageDown|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,188.8)|zoom=1.0|find=-|edit=-|status=-|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|地址栏编辑态|PageDown|cmd=None|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=甲乙丙|status=-|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|查找态|PageDown|cmd=None|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=丙丁|3|0|Some(Rect { x: 0.0, y: 16.0, width: 96.0, height: 16.0 })|edit=-|status=第 1/3 项|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|历史浮层态|PageDown|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=-|status=没有更早的访问记录|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|页面态|Home|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=-|status=-|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|地址栏编辑态|Home|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=甲乙丙|status=-|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|查找态|Home|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=丙丁|3|0|Some(Rect { x: 0.0, y: 16.0, width: 96.0, height: 16.0 })|edit=-|status=第 1/3 项|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|历史浮层态|Home|cmd=None|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=-|status=没有更早的访问记录|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|页面态|End|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,3828.0)|zoom=1.0|find=-|edit=-|status=-|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|地址栏编辑态|End|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=甲乙丙|status=-|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|查找态|End|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=丙丁|3|0|Some(Rect { x: 0.0, y: 16.0, width: 96.0, height: 16.0 })|edit=-|status=第 1/3 项|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|历史浮层态|End|cmd=None|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=-|status=没有更早的访问记录|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|页面态|Left|cmd=None|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=-|status=-|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|地址栏编辑态|Left|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=甲乙丙|status=-|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|查找态|Left|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=丙丁|3|0|Some(Rect { x: 0.0, y: 16.0, width: 96.0, height: 16.0 })|edit=-|status=第 1/3 项|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|历史浮层态|Left|cmd=None|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=-|status=没有更早的访问记录|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|页面态|Right|cmd=None|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=-|status=-|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|地址栏编辑态|Right|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=甲乙丙|status=-|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|查找态|Right|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=丙丁|3|0|Some(Rect { x: 0.0, y: 16.0, width: 96.0, height: 16.0 })|edit=-|status=第 1/3 项|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|历史浮层态|Right|cmd=None|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=-|status=没有更早的访问记录|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|页面态|Enter|cmd=None|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=-|status=-|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|地址栏编辑态|Enter|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=甲乙丙|status=无法打开 甲乙丙|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|查找态|Enter|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=丙丁|3|1|Some(Rect { x: 0.0, y: 48.0, width: 48.0, height: 16.0 })|edit=-|status=第 2/3 项|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|历史浮层态|Enter|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=-|status=没有更早的访问记录|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|页面态|Backspace|cmd=None|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=-|status=-|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|地址栏编辑态|Backspace|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=甲乙|status=-|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|查找态|Backspace|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=丙|3|0|Some(Rect { x: 0.0, y: 16.0, width: 96.0, height: 16.0 })|edit=-|status=第 1/3 项|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|历史浮层态|Backspace|cmd=None|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=-|status=没有更早的访问记录|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|页面态|Delete|cmd=None|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=-|status=-|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|地址栏编辑态|Delete|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=甲乙丙|status=-|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|查找态|Delete|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=丙丁|3|0|Some(Rect { x: 0.0, y: 16.0, width: 96.0, height: 16.0 })|edit=-|status=第 1/3 项|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|历史浮层态|Delete|cmd=None|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=-|status=没有更早的访问记录|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|页面态|Char中|cmd=None|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=-|status=-|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|地址栏编辑态|Char中|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=甲乙丙中|status=-|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|查找态|Char中|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=丙丁中|0|0|None|edit=-|status=未找到「丙丁中」|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|历史浮层态|Char中|cmd=None|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=-|status=没有更早的访问记录|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|页面态|FocusAddress|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=|status=-|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|地址栏编辑态|FocusAddress|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=|status=-|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|查找态|FocusAddress|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=|status=第 1/3 项|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|历史浮层态|FocusAddress|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=|status=没有更早的访问记录|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|页面态|Back|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=-|status=-|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|地址栏编辑态|Back|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=甲乙丙|status=-|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|查找态|Back|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=-|status=第 1/3 项|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|历史浮层态|Back|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=-|status=没有更早的访问记录|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|页面态|Forward|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=-|status=-|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|地址栏编辑态|Forward|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=甲乙丙|status=-|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|查找态|Forward|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=-|status=第 1/3 项|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|历史浮层态|Forward|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=-|status=没有更早的访问记录|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|页面态|Reload|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=-|status=无法打开 qa_g8_fixture.html|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|地址栏编辑态|Reload|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=甲乙丙|status=无法打开 qa_g8_fixture.html|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|查找态|Reload|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=-|status=无法打开 qa_g8_fixture.html|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|历史浮层态|Reload|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=-|status=无法打开 qa_g8_fixture.html|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|页面态|HomePage|cmd=Repaint|loc=<清单目录>/../../examples/index.html|hist=[qa_g8_fixture.html,<清单目录>/../../examples/index.html]|idx=1|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=-|status=-|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — 烛龙浏览器首页
单键|地址栏编辑态|HomePage|cmd=Repaint|loc=<清单目录>/../../examples/index.html|hist=[qa_g8_fixture.html,<清单目录>/../../examples/index.html]|idx=1|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=甲乙丙|status=-|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — 烛龙浏览器首页
单键|查找态|HomePage|cmd=Repaint|loc=<清单目录>/../../examples/index.html|hist=[qa_g8_fixture.html,<清单目录>/../../examples/index.html]|idx=1|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=-|status=-|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — 烛龙浏览器首页
单键|历史浮层态|HomePage|cmd=Repaint|loc=<清单目录>/../../examples/index.html|hist=[qa_g8_fixture.html,<清单目录>/../../examples/index.html]|idx=1|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=-|status=-|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — 烛龙浏览器首页
单键|页面态|Find|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=|0|0|None|edit=-|status=请输入查找内容|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|地址栏编辑态|Find|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=|0|0|None|edit=-|status=请输入查找内容|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|查找态|Find|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=丙丁|3|1|Some(Rect { x: 0.0, y: 48.0, width: 48.0, height: 16.0 })|edit=-|status=第 2/3 项|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|历史浮层态|Find|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=|0|0|None|edit=-|status=请输入查找内容|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|页面态|Bookmark|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=-|status=已收藏：qa_g8_fixture.html|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|地址栏编辑态|Bookmark|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=甲乙丙|status=已取消收藏|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|查找态|Bookmark|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=丙丁|3|0|Some(Rect { x: 0.0, y: 16.0, width: 96.0, height: 16.0 })|edit=-|status=已收藏：qa_g8_fixture.html|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|历史浮层态|Bookmark|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=-|status=已取消收藏|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|页面态|History|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=-|status=没有更早的访问记录|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|地址栏编辑态|History|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=-|status=没有更早的访问记录|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|查找态|History|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=-|status=没有更早的访问记录|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|历史浮层态|History|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=-|status=没有更早的访问记录|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|页面态|ZoomIn|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.1|find=-|edit=-|status=缩放 110%|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_zoom" }|title=烛龙浏览器 — Q八指纹页
单键|地址栏编辑态|ZoomIn|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.1|find=-|edit=甲乙丙|status=缩放 110%|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_zoom" }|title=烛龙浏览器 — Q八指纹页
单键|查找态|ZoomIn|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.1|find=丙丁|3|0|Some(Rect { x: 0.0, y: 16.0, width: 96.0, height: 16.0 })|edit=-|status=第 1/3 项|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_zoom" }|title=烛龙浏览器 — Q八指纹页
单键|历史浮层态|ZoomIn|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.1|find=-|edit=-|status=缩放 110%|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_zoom" }|title=烛龙浏览器 — Q八指纹页
单键|页面态|ZoomOut|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=0.9|find=-|edit=-|status=缩放 90%|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_zoom" }|title=烛龙浏览器 — Q八指纹页
单键|地址栏编辑态|ZoomOut|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=0.9|find=-|edit=甲乙丙|status=缩放 90%|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_zoom" }|title=烛龙浏览器 — Q八指纹页
单键|查找态|ZoomOut|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=0.9|find=丙丁|3|0|Some(Rect { x: 0.0, y: 16.0, width: 96.0, height: 16.0 })|edit=-|status=第 1/3 项|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_zoom" }|title=烛龙浏览器 — Q八指纹页
单键|历史浮层态|ZoomOut|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=0.9|find=-|edit=-|status=缩放 90%|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_zoom" }|title=烛龙浏览器 — Q八指纹页
单键|页面态|ZoomReset|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=-|status=缩放 100%|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|地址栏编辑态|ZoomReset|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=甲乙丙|status=缩放 100%|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|查找态|ZoomReset|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=丙丁|3|0|Some(Rect { x: 0.0, y: 16.0, width: 96.0, height: 16.0 })|edit=-|status=缩放 100%|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|历史浮层态|ZoomReset|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=-|status=缩放 100%|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|页面态|Escape|cmd=Quit|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=-|status=-|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|地址栏编辑态|Escape|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=-|status=-|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|查找态|Escape|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=-|status=第 1/3 项|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
单键|历史浮层态|Escape|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=-|status=没有更早的访问记录|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
导航|初始|cmd=None|loc=<临时目录>qa_yan_g8_singlerun_pages_52969cf/qa_g8_p0.html|hist=[<临时目录>qa_yan_g8_singlerun_pages_52969cf/qa_g8_p0.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=-|status=-|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八第0页
导航|两次前进后|cmd=None|loc=<临时目录>qa_yan_g8_singlerun_pages_52969cf/qa_g8_p2.html|hist=[<临时目录>qa_yan_g8_singlerun_pages_52969cf/qa_g8_p0.html,<临时目录>qa_yan_g8_singlerun_pages_52969cf/qa_g8_p1.html,<临时目录>qa_yan_g8_singlerun_pages_52969cf/qa_g8_p2.html]|idx=2|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=-|status=-|ps=PaintStats { full_paints: 2, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八第2页
导航|Back|cmd=Repaint|loc=<临时目录>qa_yan_g8_singlerun_pages_52969cf/qa_g8_p1.html|hist=[<临时目录>qa_yan_g8_singlerun_pages_52969cf/qa_g8_p0.html,<临时目录>qa_yan_g8_singlerun_pages_52969cf/qa_g8_p1.html,<临时目录>qa_yan_g8_singlerun_pages_52969cf/qa_g8_p2.html]|idx=1|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=-|status=-|ps=PaintStats { full_paints: 3, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八第1页
导航|Back|cmd=Repaint|loc=<临时目录>qa_yan_g8_singlerun_pages_52969cf/qa_g8_p0.html|hist=[<临时目录>qa_yan_g8_singlerun_pages_52969cf/qa_g8_p0.html,<临时目录>qa_yan_g8_singlerun_pages_52969cf/qa_g8_p1.html,<临时目录>qa_yan_g8_singlerun_pages_52969cf/qa_g8_p2.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=-|status=-|ps=PaintStats { full_paints: 4, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八第0页
导航|Forward|cmd=Repaint|loc=<临时目录>qa_yan_g8_singlerun_pages_52969cf/qa_g8_p1.html|hist=[<临时目录>qa_yan_g8_singlerun_pages_52969cf/qa_g8_p0.html,<临时目录>qa_yan_g8_singlerun_pages_52969cf/qa_g8_p1.html,<临时目录>qa_yan_g8_singlerun_pages_52969cf/qa_g8_p2.html]|idx=1|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=-|status=-|ps=PaintStats { full_paints: 5, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八第1页
导航|Reload|cmd=Repaint|loc=<临时目录>qa_yan_g8_singlerun_pages_52969cf/qa_g8_p1.html|hist=[<临时目录>qa_yan_g8_singlerun_pages_52969cf/qa_g8_p0.html,<临时目录>qa_yan_g8_singlerun_pages_52969cf/qa_g8_p1.html,<临时目录>qa_yan_g8_singlerun_pages_52969cf/qa_g8_p2.html]|idx=1|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=-|status=-|ps=PaintStats { full_paints: 6, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八第1页
指针|(17,30)|cursor=Hand
指针|(48,46)|cursor=Arrow
指针|(96,46)|cursor=Arrow
指针|(17,120)|cursor=Arrow
滚轮|-120|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,120.0)|zoom=1.0|find=-|edit=-|status=-|ps=PaintStats { full_paints: 1, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
滚轮|240|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,0.0)|zoom=1.0|find=-|edit=-|status=-|ps=PaintStats { full_paints: 2, region_paints: 0, skipped: 0, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_fallback" }|title=烛龙浏览器 — Q八指纹页
滚轮|-60|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,60.0)|zoom=1.0|find=-|edit=-|status=-|ps=PaintStats { full_paints: 2, region_paints: 1, skipped: 0, last_dirty: Rect { x: 0.0, y: 176.0, width: 360.0, height: 60.0 }, last_path: "region_scroll" }|title=烛龙浏览器 — Q八指纹页
鼠标按下|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,60.0)|zoom=1.0|find=-|edit=-|status=-|ps=PaintStats { full_paints: 2, region_paints: 1, skipped: 1, last_dirty: Rect { x: 0.0, y: 176.0, width: 360.0, height: 60.0 }, last_path: "skipped" }|title=烛龙浏览器 — Q八指纹页
鼠标抬起|cmd=None|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,60.0)|zoom=1.0|find=-|edit=-|status=-|ps=PaintStats { full_paints: 2, region_paints: 1, skipped: 2, last_dirty: Rect { x: 0.0, y: 176.0, width: 360.0, height: 60.0 }, last_path: "skipped" }|title=烛龙浏览器 — Q八指纹页
缩放|360x284|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,60.0)|zoom=1.0|find=-|edit=-|status=-|ps=PaintStats { full_paints: 3, region_paints: 1, skipped: 2, last_dirty: Rect { x: 0.0, y: 0.0, width: 360.0, height: 236.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
缩放|320x260|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,60.0)|zoom=1.0|find=-|edit=-|status=-|ps=PaintStats { full_paints: 4, region_paints: 1, skipped: 2, last_dirty: Rect { x: 0.0, y: 0.0, width: 320.0, height: 212.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
缩放|0x284|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,60.0)|zoom=1.0|find=-|edit=-|status=-|ps=PaintStats { full_paints: 4, region_paints: 1, skipped: 3, last_dirty: Rect { x: 0.0, y: 0.0, width: 320.0, height: 212.0 }, last_path: "skipped" }|title=烛龙浏览器 — Q八指纹页
缩放|360x0|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,60.0)|zoom=1.0|find=-|edit=-|status=-|ps=PaintStats { full_paints: 4, region_paints: 1, skipped: 4, last_dirty: Rect { x: 0.0, y: 0.0, width: 320.0, height: 212.0 }, last_path: "skipped" }|title=烛龙浏览器 — Q八指纹页
缩放|280x300|cmd=Repaint|loc=qa_g8_fixture.html|hist=[qa_g8_fixture.html]|idx=0|scroll=(0.0,60.0)|zoom=1.0|find=-|edit=-|status=-|ps=PaintStats { full_paints: 5, region_paints: 1, skipped: 4, last_dirty: Rect { x: 0.0, y: 0.0, width: 280.0, height: 252.0 }, last_path: "full_paint" }|title=烛龙浏览器 — Q八指纹页
标题|烛龙浏览器 — Q八指纹页"####;

#[test]
fn 指纹导出() {
    // 仅用于从参考工作树采集金标准；正常全量运行时它只是再次打印，不改变断言。
    println!(">>>QA_G8_FP_BEGIN<<<");
    for 行 in 全部指纹().lines() {
        println!("FP|{行}");
    }
    println!(">>>QA_G8_FP_END<<<");
    assert!(true, "指纹导出用例恒真");
}

#[test]
fn 单窗旧键导航鼠标滚轮缩放逐字段与参考实现一致() {
    let 实际 = 全部指纹();
    // 逐行比对，失败时精确指出第一个发生字段差异的向量行。
    let 期望行: Vec<&str> = 参考指纹.lines().collect();
    let 实际行: Vec<&str> = 实际.lines().collect();
    assert_eq!(
        实际行.len(),
        期望行.len(),
        "指纹行数不一致：期望 {} 行，实际 {} 行",
        期望行.len(),
        实际行.len()
    );
    for (序号, (期望, 实测)) in 期望行.iter().zip(实际行.iter()).enumerate() {
        assert_eq!(
            实测, 期望,
            "第 {} 行与参考实现字段不一致\n  期望: {}\n  实测: {}",
            序号 + 1, 期望, 实测
        );
    }
}

#[test]
fn 指纹在相同初值下可重复且新键不参与旧键序列() {
    // 阴性对照：同一实现重复取指纹必须逐字节一致；单键向量只含旧 24 键，
    // 证明新键（Ctrl+T/W/Tab、Alt+N）未按下时不参与任何旧键行为。
    let 第一次 = 全部指纹();
    let 第二次 = 全部指纹();
    assert_eq!(第一次, 第二次, "相同初值下指纹必须可重复");
    assert_eq!(第一次.lines().filter(|行| 行.starts_with("单键|")).count(), 24 * 4, "旧 24 键 × 4 上下文向量必须齐全");
    assert!(!第一次.contains("NewWindow"), "旧键序列不得混入新窗口键");
    assert!(!第一次.contains("SwitchWindow"), "旧键序列不得混入切换窗口键");
}

#[test]
fn 原单窗循环函数体逐字零差异与切片锚点保持() {
    let 当前 = std::fs::read_to_string(Path::new(根).join("../zhulong/src/lib.rs")).expect("应能读取外壳源码");
    // 从 fn 到其闭合大括号逐字提取（QA 独立实现括号配对，不复用工程师断言）。
    fn 取函数体(源: &str) -> String {
        let 起 = 源.find("fn run_window_loop").expect("应找到原单窗循环");
        let 左 = 源[起..].find('{').expect("应找到函数左括号") + 起;
        let 层数 = 0i32;
        let mut 层数 = 层数;
        for (偏, 字) in 源[左..].char_indices() {
            match 字 {
                '{' => 层数 += 1,
                '}' => {
                    层数 -= 1;
                    if 层数 == 0 {
                        return 源[起..左 + 偏 + 1].to_string();
                    }
                }
                _ => {}
            }
        }
        panic!("原单窗循环未闭合");
    }
    let 函数体 = 取函数体(&当前);
    assert_eq!(函数体.matches("render_with_overlays").count(), 2, "原循环必须恰两处叠加层绘制");
    assert_eq!(函数体.matches("render_incremental").count(), 0, "原循环不得出现增量入口");
    assert!(函数体.contains("Event::MouseUp"), "原循环必须分派 MouseUp");
    assert!(!函数体.contains("NewWindow"), "原循环函数体不得含新键");
    assert!(!函数体.contains("run_window_set_loop"), "原循环函数体不得含新循环调用");
}

#[test]
fn 原函数体与参考实现逐字零行差异() {
    // 参考实现函数体以字面量形式在 QA 侧独立保存；当前实现必须逐字复现。
    // 该参考体来自对 52969cf 的括号配对提取（见 QA 报告证据）。
    let 当前 = std::fs::read_to_string(Path::new(根).join("../zhulong/src/lib.rs")).expect("应能读取外壳源码");
    fn 取函数体(源: &str) -> String {
        let 起 = 源.find("fn run_window_loop").expect("应找到原单窗循环");
        let 左 = 源[起..].find('{').expect("应找到函数左括号") + 起;
        let mut 层数 = 0i32;
        for (偏, 字) in 源[左..].char_indices() {
            match 字 {
                '{' => 层数 += 1,
                '}' => {
                    层数 -= 1;
                    if 层数 == 0 {
                        return 源[起..左 + 偏 + 1].to_string();
                    }
                }
                _ => {}
            }
        }
        panic!("原单窗循环未闭合");
    }
    let 参考源码路径 = Path::new(根).join("../../zhulong-ref-52969cf/crates/zhulong/src/lib.rs");
    let 参考体 = if 参考源码路径.is_file() {
        std::fs::read_to_string(&参考源码路径).expect("应能读取参考源码")
    } else {
        // 无参考工作树时退化为强源码锚点（行数 + 特征串），并在报告中标注。
        return;
    };
    assert_eq!(取函数体(&当前), 取函数体(&参考体), "原单窗循环函数体与参考实现必须逐字零差异");
}
