//! 与 `zl-paint::Canvas` 合成：掩码经 `blit_mask` 混合后的颜色是否正确。
//!
//! 这是开发期的循环依赖（`zl-paint` 依赖 `zl-text`），只在 `dev-dependencies` 里出现，不影响发布依赖图。

use zl_geom::Color;
use zl_paint::Canvas;
use zl_text::{TextEngine, TextStyle, TrueTypeFont};

fn tiny() -> TrueTypeFont {
    TrueTypeFont::from_bytes(include_bytes!("fixtures/tiny.ttf").to_vec()).expect("加载夹具")
}

/// 画布上一行像素的 RGB 字节。
fn row(canvas: &Canvas, y: usize) -> Vec<[u8; 3]> {
    (0..canvas.width()).map(|x| canvas.get(x, y)).map(|c| [c.r, c.g, c.b].map(|v| (v * 255.0).round() as u8)).collect()
}

#[test]
fn coverage_blends_with_background() {
    let font = tiny();
    let mut canvas = Canvas::new(12, 12);
    canvas.fill(Color::WHITE);
    // '■' 是 400×400 单位的实心方块：字号 4 → 1.6px，基线 4 → 覆盖 x 0..1.6、y 2.4..4
    font.draw(&mut canvas, "■", 0.0, 4.0, 4.0, Color::BLACK);
    let rows: Vec<Vec<[u8; 3]>> = (0..6).map(|y| row(&canvas, y)).collect();
    assert_eq!(rows[0][0], [255, 255, 255], "方块上方是背景");
    assert_eq!(rows[3][0], [0, 0, 0], "方块内部是纯黑");
    // x 方向解析精确：像素 1 覆盖 60% → 覆盖度 153 → 灰 255 − 153 = 102
    assert_eq!(rows[3][1][0], 102, "x 边缘 60%：{rows:?}");
    // y 方向 4 个采样行：像素行 2 只命中 2 个 → 128 → 灰 127
    assert_eq!(rows[2][0][0], 127, "y 边缘一半：{rows:?}");
    assert_eq!(rows[2][1][0], 178, "两个方向都部分覆盖：{rows:?}");
    assert_eq!(rows[4][0], [255, 255, 255], "基线以下是背景");
}

#[test]
fn synthetic_bold_has_more_ink() {
    let font = tiny();
    let ink = |style: TextStyle| -> f32 {
        let mut canvas = Canvas::new(40, 40);
        font.draw_styled(&mut canvas, "AV", 2.0, 30.0, 20.0, Color::BLACK, style);
        (0..40).flat_map(|y| (0..40).map(move |x| (x, y))).map(|(x, y)| canvas.get(x, y).a).sum::<f32>() * 255.0
    };
    let normal = ink(TextStyle::NORMAL);
    let bold = ink(TextStyle::BOLD);
    assert!(bold > normal * 1.1, "加粗后墨量应增加：{bold} vs {normal}");
    // 通过 trait 对象调用默认实现也不会改变行为
    let engine: &dyn zl_text::TextEngine = &font;
    let mut canvas = Canvas::new(40, 40);
    engine.draw_styled(&mut canvas, "AV", 2.0, 30.0, 20.0, Color::BLACK, TextStyle::BOLD);
    assert!(canvas.get(0, 0).a < 0.01);
    let shaped: Vec<Option<u16>> = engine.shape("AV", 20.0).iter().map(|g| g.glyph).collect();
    assert_eq!(shaped, [Some(1), Some(2)]);
}
