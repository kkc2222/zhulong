//! 表格独立 PNG 基线（D-59）：夹具不进十页 `PAGES`，快照放 `tests/snapshots/layout_l1/`。
//!
//! 首次生成：`UPDATE_SNAPSHOTS=1 cargo test -p zhulong --test qa_l1_table_snapshot`；
//! 之后不带该环境变量逐字节比较，避免表格需求混入 B10 十页基线数量。

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

use zl_engine::{Page, Viewport};
use zl_text::SharedTextEngine;
use zhulong::load_font;

const ROOT: &str = env!("CARGO_MANIFEST_DIR");

fn fixture_font() -> SharedTextEngine {
    let path = Path::new(ROOT).join("../zl-text/tests/fixtures/tiny.ttf");
    load_font(&path).unwrap_or_else(|e| panic!("夹具字体应能加载：{e}"))
}

fn snapshot_path() -> PathBuf {
    Path::new(ROOT).join("tests/snapshots/layout_l1/m2-table.png")
}

#[test]
fn table_page_matches_its_independent_png_baseline() {
    let text = fixture_font();
    let html = std::fs::read(Path::new(ROOT).join("../../examples/m2-table.html"))
        .unwrap_or_else(|e| panic!("读取表格夹具失败：{e}"));
    let page = Page::load(&html, Viewport { width: 800.0, height: 600.0 }, text.as_ref());
    let png = page.snapshot(text.as_ref()).to_png();
    let path = snapshot_path();
    if std::env::var("UPDATE_SNAPSHOTS").as_deref() == Ok("1") {
        std::fs::create_dir_all(path.parent().unwrap()).expect("创建表格快照目录");
        std::fs::write(&path, &png).unwrap_or_else(|e| panic!("生成表格基线失败：{e}"));
        return;
    }
    let expected = std::fs::read(&path)
        .unwrap_or_else(|e| panic!("缺少表格基线 {}（{e}），请用 UPDATE_SNAPSHOTS=1 一次性生成", path.display()));
    assert_eq!(png, expected, "表格渲染与独立基线不一致");
}
