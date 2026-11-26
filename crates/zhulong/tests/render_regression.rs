//! 渲染回归基线（B10）：所有示例页面整页 PNG 与入库快照逐字节比较。
//!
//! 布局改动确实改变了渲染结果时，用 `UPDATE_SNAPSHOTS=1 cargo test -p zhulong --test render_regression`
//! 显式更新基线，并把变化的 PNG 一起提交。字体固定用仓库里的程序化夹具，保证跨机器结果一致。

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

use zl_engine::{Page, Viewport};
use zl_text::SharedTextEngine;
use zhulong::load_font;

const ROOT: &str = env!("CARGO_MANIFEST_DIR");

/// 参与回归的页面：M1 的三个示例 + 中文首页 + 六个 M2 展示页。
const PAGES: &[&str] = &[
    "index.html",
    "demo.html",
    "hello.html",
    "cjk.html",
    "m2-margin.html",
    "m2-position.html",
    "m2-float.html",
    "m2-flex.html",
    "m2-overflow.html",
    "m2-inline.html",
];

fn fixture_font() -> SharedTextEngine {
    let path = Path::new(ROOT).join("../zl-text/tests/fixtures/tiny.ttf");
    load_font(&path).unwrap_or_else(|e| panic!("夹具字体应能加载：{e}"))
}

fn snapshot_dir() -> PathBuf {
    Path::new(ROOT).join("tests/snapshots")
}

#[test]
fn every_example_matches_its_png_baseline() {
    let text = fixture_font();
    let update = std::env::var("UPDATE_SNAPSHOTS").as_deref() == Ok("1");
    let dir = snapshot_dir();
    if update {
        std::fs::create_dir_all(&dir).expect("创建快照目录");
    }
    for name in PAGES {
        let html = std::fs::read(Path::new(ROOT).join("../../examples").join(name)).unwrap_or_else(|e| panic!("读取 {name} 失败：{e}"));
        let page = Page::load(&html, Viewport { width: 800.0, height: 600.0 }, text.as_ref());
        let png = page.snapshot(text.as_ref()).to_png();
        let path = dir.join(format!("{name}.png"));
        if update {
            std::fs::write(&path, &png).unwrap_or_else(|e| panic!("更新 {} 失败：{e}", path.display()));
            continue;
        }
        let expected = std::fs::read(&path).unwrap_or_else(|e| panic!("缺少基线 {}（{e}），请用 UPDATE_SNAPSHOTS=1 生成", path.display()));
        assert_eq!(png, expected, "{name} 的渲染结果与基线不一致；确认改动后请更新快照");
    }
}
