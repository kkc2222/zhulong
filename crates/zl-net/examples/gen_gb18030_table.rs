//! 重新生成入库的 GB18030 解码表：`cargo run -p zl-net --example gen_gb18030_table`。
//!
//! 生成器的权威数据放在 `tests/support/gb18030_gen.rs`，这里只负责把它的输出
//! 写到 `src/gb18030_table.rs`。测试 `charset_gb.rs` 会断言入库文件与生成器
//! 输出逐字节一致（架构 §9.9 约定）。

#[path = "../tests/support/gb18030_gen.rs"]
#[allow(dead_code)]
mod gen;

fn main() {
    let manifest = env!("CARGO_MANIFEST_DIR");
    let path = std::path::Path::new(manifest).join("src").join("gb18030_table.rs");
    let content = gen::generate();
    std::fs::write(&path, content.as_bytes()).unwrap_or_else(|error| {
        eprintln!("无法写入 {}：{error}", path.display());
        std::process::exit(1);
    });
    println!(
        "已生成 {}（{} 字节，校验和 0x{:08x}）",
        path.display(),
        content.len(),
        gen::checksum()
    );
}
