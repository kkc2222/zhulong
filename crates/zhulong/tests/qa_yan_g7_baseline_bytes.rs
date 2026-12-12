//! QA 独立对抗向量（批次 2 / U-G7-2、D-172）：默认 1.0 三入口与改动前基线逐字节。
//!
//! 本文件只用改动前后都存在的公开 API，可在 36fff6f 与 HEAD 上跑同一份代码，
//! 用 FNV 指纹锁定「缩放默认态走原路径」的构造性保证。

#![forbid(unsafe_code)]

use std::path::PathBuf;

use zl_engine::{Page, Viewport};
use zl_paint::Canvas;
use zl_text::BitmapFont;
use zhulong::{BrowserShell, Location, TOOLBAR_HEIGHT};

const W: u32 = 640;
const H: u32 = 480;

const BASE_HTML: &str = r#"<html><body style="margin:0">
<style>
  body { font-size: 14px; }
  #yard { width: 180px; height: 64px; overflow: auto; border: 2px solid #263849; }
  #yardInner { height: 320px; }
</style>
<div style="height:23px">QA 基线内容</div>
<div id="yard"><div id="yardInner"><a href="yan-base.html">基线链接</a></div></div>
<div style="height:400px">末段</div>
</body></html>"#;

fn shell() -> BrowserShell {
    let page = Page::load(
        BASE_HTML.as_bytes(),
        Viewport { width: W as f32, height: (H - TOOLBAR_HEIGHT) as f32 },
        &BitmapFont,
    );
    BrowserShell::from_page(
        page,
        &Location::File(PathBuf::from("qa-yan-g7-base.html")),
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

fn content(canvas: &Canvas) -> Vec<u8> {
    let skip = TOOLBAR_HEIGHT as usize * canvas.width() * 4;
    canvas.rgba8().into_iter().skip(skip).collect()
}

#[allow(non_snake_case)]
#[test]
fn 默认态三入口全帧指纹与改动前基线一致() {
    const BASELINE_RENDER: u64 = 10342186334485373775;
    const BASELINE_INCREMENTAL: u64 = 10342186334485373775;
    const BASELINE_OVERLAYS: u64 = 10342186334485373775;
    const BASELINE_INCREMENTAL_CONTENT: u64 = 7242687385911981102;

    let frozen = shell();
    let mut incremental = shell();
    let mut overlays = shell();
    let render = frozen.render(&BitmapFont).rgba8();
    let incremental_frame = incremental.render_incremental(&BitmapFont).rgba8();
    let overlays_frame = overlays.render_with_overlays(&BitmapFont).rgba8();

    let hashes = (
        fnv1a(&render),
        fnv1a(&incremental_frame),
        fnv1a(&overlays_frame),
        fnv1a(&content(&incremental.render_incremental(&BitmapFont))),
    );
    assert_eq!(hashes.0, BASELINE_RENDER, "render 全帧与基线逐字不等");
    assert_eq!(hashes.1, BASELINE_INCREMENTAL, "render_incremental 全帧与基线逐字不等");
    assert_eq!(hashes.2, BASELINE_OVERLAYS, "render_with_overlays 全帧与基线逐字不等");
    assert_eq!(hashes.3, BASELINE_INCREMENTAL_CONTENT, "增量内容区与基线逐字不等");
}
