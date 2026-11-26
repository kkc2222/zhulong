//! 内置 5×7 点阵字体。
//!
//! 每个 ASCII 可打印字符用 7 行 × 5 列的点阵定义，行 0..=5 在基线以上，
//! 行 6 是下伸部。字身宽 5 个单元，步进 6 个单元；1 个单元 = font-size / 8，
//! 于是 `line-height: normal` 恰好等于 font-size。
//! 字形用点阵字符串书写（`X` 为点亮），一眼可读也便于校对。

use std::sync::OnceLock;
use zl_geom::Color;

use crate::{FontMetrics, PixelSink, TextEngine};

/// 字形列数。
const COLUMNS: usize = 5;
/// 字形行数（含下伸部）。
const ROWS: usize = 7;
/// 步进宽度（单元）。
const ADVANCE_UNITS: f32 = 6.0;
/// 1 em 对应的单元数：7 行字形 + 1 行余量。
const UNITS_PER_EM: f32 = 8.0;
/// 每行一个 `u16` 位图：第 c 位为第 c 列。
type Glyph = [u16; ROWS];

/// ASCII 32..=126 的字形，按码点顺序每行一个；每行是 7 组 5 字符的点阵行。
const GLYPHS: &str = "\
..... ..... ..... ..... ..... ..... .....
..X.. ..X.. ..X.. ..X.. ..X.. ..... ..X..
.X.X. .X.X. ..... ..... ..... ..... .....
.X.X. .X.X. XXXXX .X.X. XXXXX .X.X. .....
..X.. .XXXX X.X.. .XXX. ..X.X XXXX. ..X..
XX..X XX.X. ..X.. ..X.. .X... X..XX X..XX
.XX.. X..X. X.X.. .X... X.X.X X..X. .XX.X
..X.. ..X.. ..... ..... ..... ..... .....
...X. ..X.. .X... .X... .X... ..X.. ...X.
.X... ..X.. ...X. ...X. ...X. ..X.. .X...
..... ..X.. X.X.X .XXX. X.X.X ..X.. .....
..... ..... ..X.. ..X.. XXXXX ..X.. ..X..
..... ..... ..... ..... ..... ..X.. .X...
..... ..... ..... ..... XXXXX ..... .....
..... ..... ..... ..... ..... ..... ..X..
....X ....X ...X. ..X.. .X... X.... X....
.XXX. X...X X..XX X.X.X XX..X .XXX. .....
..X.. .XX.. ..X.. ..X.. ..X.. XXXXX .....
.XXX. X...X ....X ...X. ..X.. XXXXX .....
.XXX. X...X ....X ..XX. ....X .XXX. .....
...X. ..XX. .X.X. X..X. XXXXX ...X. .....
XXXXX X.... XXXX. ....X ....X XXXX. .....
..XX. .X... X.... XXXX. X...X .XXX. .....
XXXXX ....X ...X. ..X.. .X... .X... .....
.XXX. X...X .XXX. X...X X...X .XXX. .....
.XXX. X...X .XXXX ....X ...X. .XX.. .....
..... ..... ..... ..X.. ..... ..X.. .....
..... ..... ..... ..X.. ..... ..X.. .X...
..... ...X. ..X.. .X... .X... ..X.. ...X.
..... ..... ..... XXXXX ..... XXXXX .....
..... .X... ..X.. ...X. ...X. ..X.. .X...
.XXX. X...X ....X ...X. ..X.. ..... ..X..
.XXX. X...X X.XXX X.X.X X.X.X X.... .XXX.
..... ..X.. .X.X. X...X XXXXX X...X .....
..... XXXX. X...X XXXX. X...X XXXX. .....
..... .XXX. X...X X.... X...X .XXX. .....
..... XXXX. X...X X...X X...X XXXX. .....
..... XXXXX X.... XXXX. X.... XXXXX .....
..... XXXXX X.... XXXX. X.... X.... .....
..... .XXX. X...X X..XX X..X. .XXXX .....
..... X...X X...X XXXXX X...X X...X .....
..... XXXXX ..X.. ..X.. ..X.. XXXXX .....
..... XXXXX ...X. ...X. X..X. .XX.. .....
..... X...X X..X. XXX.. X..X. X...X .....
..... X.... X.... X.... X.... XXXXX .....
..... X...X XX.XX X.X.X X...X X...X .....
..... X...X XX..X X.X.X X..XX X...X .....
..... .XXX. X...X X...X X...X .XXX. .....
..... XXXX. X...X XXXX. X.... X.... .....
..... .XXX. X...X X...X X.X.X .XXX. .....
..... XXXX. X...X XXXX. X..X. X...X .....
..... .XXXX X.... .XXX. ....X XXXX. .....
..... XXXXX ..X.. ..X.. ..X.. ..X.. .....
..... X...X X...X X...X X...X .XXX. .....
..... X...X X...X X...X .X.X. ..X.. .....
..... X...X X...X X.X.X X.X.X .X.X. .....
..... X...X .X.X. ..X.. .X.X. X...X .....
..... X...X .X.X. ..X.. ..X.. ..X.. .....
..... XXXXX ....X ..X.. .X... XXXXX .....
.XXX. .X... .X... .X... .X... .X... .XXX.
X.... X.... .X... ..X.. ...X. ....X ....X
.XXX. ...X. ...X. ...X. ...X. ...X. .XXX.
..X.. .X.X. X...X ..... ..... ..... .....
..... ..... ..... ..... ..... ..... XXXXX
.X... ..X.. ..... ..... ..... ..... .....
..... ..... ..... .XXX. ....X .XXXX .....
X.... X.... X.... XXXX. X...X XXXX. .....
..... ..... ..... .XXX. X.... .XXX. .....
....X ....X ....X .XXXX X...X .XXXX .....
..... ..... ..... .XXX. X.XXX .XXX. .....
..XX. .X... XXXX. .X... .X... .X... .....
..... ..... ..... .XXXX X...X .XXXX ...X.
X.... X.... X.... XXXX. X...X X...X .....
..X.. ..... ..X.. .XX.. ..X.. XXXXX .....
...X. ..... ...X. ..XX. ...X. ...X. .XX..
X.... X.... X..X. X.X.. XX... X.X.. .....
.XX.. ..X.. ..X.. ..X.. ..X.. XXXXX .....
..... ..... ..... XX.X. X.X.X X.X.X .....
..... ..... ..... XXXX. X...X X...X .....
..... ..... ..... .XXX. X...X .XXX. .....
..... ..... ..... XXXX. X...X XXXX. X....
..... ..... ..... .XXXX X...X .XXXX ....X
..... ..... ..... X.XX. XX... X.... X....
..... ..... ..... .XXXX ..XX. XXXX. .....
.X... .X... XXXX. .X... .X... ..XX. .....
..... ..... ..... X...X X...X .XXXX .....
..... ..... ..... X...X .X.X. ..X.. .....
..... ..... ..... X...X X.X.X .X.X. .....
..... ..... ..... X...X .X.X. X...X .....
..... ..... ..... X...X X...X .XXXX ...X.
..... ..... ..... XXXXX .X.X. XXXXX .....
..XX. .X... .X... X.... .X... .X... ..XX.
..X.. ..X.. ..X.. ..X.. ..X.. ..X.. ..X..
.XX.. ...X. ...X. ....X ...X. ...X. .XX..
..... ..... .XX.X X.XX. ..... ..... .....
";

/// 解析后的字形表。
#[derive(Debug)]
struct FontData {
    /// ASCII 32..=126 的字形，按 `c - 32` 下标。
    glyphs: Vec<Glyph>,
}

fn font_data() -> &'static FontData {
    static DATA: OnceLock<FontData> = OnceLock::new();
    DATA.get_or_init(|| {
        let glyphs: Vec<Glyph> = GLYPHS
            .lines()
            .map(|line| {
                let mut rows = [0u16; ROWS];
                let cells: Vec<&str> = line.split_whitespace().collect();
                assert_eq!(cells.len(), ROWS, "glyph must have {ROWS} rows: {line:?}");
                for (r, cell) in cells.iter().enumerate() {
                    assert_eq!(cell.len(), COLUMNS, "glyph row must have {COLUMNS} columns: {cell:?}");
                    for (c, ch) in cell.chars().enumerate() {
                        match ch {
                            'X' => rows[r] |= 1 << c,
                            '.' => {}
                            _ => panic!("unexpected glyph pixel {ch:?}"),
                        }
                    }
                }
                rows
            })
            .collect();
        assert_eq!(glyphs.len(), 95, "expected all 95 printable ASCII glyphs, got {}", glyphs.len());
        FontData { glyphs }
    })
}

fn glyph(c: char) -> Option<&'static Glyph> {
    let index = (c as u32).checked_sub(32)?;
    font_data().glyphs.get(index as usize)
}

/// 内置 5×7 点阵字体。等宽，只覆盖 ASCII；其它字符画成空心的「豆腐块」。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BitmapFont;

impl TextEngine for BitmapFont {
    fn metrics(&self, font_size: f32) -> FontMetrics {
        let unit = font_size / UNITS_PER_EM;
        // 上下各留半个单元：ascent + descent = 8 个单元 = font-size
        FontMetrics { ascent: 6.5 * unit, descent: 1.5 * unit, line_gap: 0.0 }
    }

    fn advance(&self, text: &str, font_size: f32) -> f32 {
        text.chars().count() as f32 * ADVANCE_UNITS * (font_size / UNITS_PER_EM)
    }

    fn draw(&self, sink: &mut dyn PixelSink, text: &str, x: f32, baseline: f32, font_size: f32, color: Color) {
        let unit = font_size / UNITS_PER_EM;
        let step = ADVANCE_UNITS * unit;
        // 行 0..=5 在基线以上，行 6 在基线以下
        let top = baseline - 6.0 * unit;
        let mut cursor = x;
        for ch in text.chars() {
            match glyph(ch) {
                Some(rows) => {
                    for (r, bits) in rows.iter().enumerate() {
                        for c in 0..COLUMNS {
                            if bits & (1 << c) != 0 {
                                sink.fill_rect(cursor + c as f32 * unit, top + r as f32 * unit, unit, unit, color);
                            }
                        }
                    }
                }
                None if ch.is_whitespace() => {}
                None => {
                    // 缺字：空心方框
                    sink.fill_rect(cursor, top, 5.0 * unit, unit, color);
                    sink.fill_rect(cursor, top + 6.0 * unit, 5.0 * unit, unit, color);
                    sink.fill_rect(cursor, top + unit, unit, 5.0 * unit, color);
                    sink.fill_rect(cursor + 4.0 * unit, top + unit, unit, 5.0 * unit, color);
                }
            }
            cursor += step;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 记录所有绘制调用次数的输出目标。
    #[derive(Default)]
    struct Counter(usize);

    impl PixelSink for Counter {
        fn fill_rect(&mut self, _: f32, _: f32, _: f32, _: f32, _: Color) {
            self.0 += 1;
        }
        fn blit_mask(&mut self, _: &[u8], _: usize, _: usize, _: i32, _: i32, _: Color) {
            self.0 += 1;
        }
    }

    #[test]
    fn table_is_complete() {
        // 初始化过程本身会校验形状与数量；这里再抽查几个字形
        let a = glyph('A').unwrap();
        let lit: u32 = a.iter().map(|r| r.count_ones()).sum();
        assert_eq!(lit, 12, "'A' has 12 lit pixels");
        assert!(glyph(' ').unwrap().iter().all(|r| *r == 0), "space is blank");
        assert_eq!(glyph('~').unwrap()[2], 0b10110, "~ is drawn on row 2");
        assert!(glyph('中').is_none());
    }

    #[test]
    fn metrics_and_advance() {
        let font = BitmapFont;
        let m = font.metrics(16.0);
        assert_eq!((m.ascent * 2.0, m.descent * 2.0), (26.0, 6.0));
        assert_eq!(m.normal_line_height(), 16.0);
        assert_eq!(font.advance("abc", 16.0), 36.0);
        assert_eq!(font.advance("hello", 8.0), 30.0);
    }

    #[test]
    fn draw_emits_one_rect_per_lit_pixel() {
        let font = BitmapFont;
        let mut sink = Counter::default();
        font.draw(&mut sink, "A", 0.0, 20.0, 16.0, Color::BLACK);
        assert_eq!(sink.0, 12);
        let mut sink = Counter::default();
        font.draw(&mut sink, " ", 0.0, 20.0, 16.0, Color::BLACK);
        assert_eq!(sink.0, 0, "space draws nothing");
        let mut sink = Counter::default();
        font.draw(&mut sink, "中", 0.0, 20.0, 16.0, Color::BLACK);
        assert_eq!(sink.0, 4, "missing glyph draws a hollow box");
    }
}
