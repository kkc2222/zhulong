//! 生成测试夹具 `crates/zl-text/tests/fixtures/tiny.ttf`。
//!
//! ```text
//! cargo run -p zl-text --example gen_tiny_fixture
//! ```
//!
//! 字体由 [`tiny_font`] 按定义逐字节拼出，不含任何第三方数据；
//! `tests/fixture.rs` 会断言入库的文件与生成器的输出一致，改动定义后记得重新运行本程序。

#[path = "../tests/support/tiny_font.rs"]
#[allow(dead_code)]
mod tiny_font;

use std::path::Path;

fn main() {
    let bytes = tiny_font::build_tiny();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let path = dir.join("tiny.ttf");
    std::fs::create_dir_all(&dir).expect("创建 fixtures 目录");
    std::fs::write(&path, &bytes).unwrap_or_else(|e| panic!("无法写出 {}：{e}", path.display()));
    println!("已写出 {}（{} 字节，{} 个字形）", path.display(), bytes.len(), tiny_font::tiny_spec().glyphs.len());
}
