#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! 文本引擎。
//!
//! [`TextEngine`] 是布局（量宽）与绘制（光栅化）之间的唯一接口：
//! 两端必须使用同一个实现，否则换行位置和实际画出来的字形会对不上。
//!
//! 内置两个实现：
//! - [`BitmapFont`]：5×7 点阵字体，不依赖任何系统字体，保证在任何平台上都有可用的输出；
//! - [`TrueTypeFont`]：手写的 TrueType 解析器与覆盖率光栅化器（零第三方依赖），
//!   支持 TTC 集合、简单/复合字形、cmap 格式 4/12、`kern` 字距调整与合成加粗；
//!   `OTTO` 字体自动改走 [`cff`] 的 CFF1/CID-keyed 轮廓解析，两者共用同一套光栅化。
//!   [`FontFallbackChain`] 把多枚引擎串成按字符回退的链；字体可自带 GPOS
//!   PairPos / MarkToBase 最小子集的定位信息（GSUB 连字仍不支持）。
//!
//! 模块划分：[`sfnt`]（容器与表目录）→ [`glyf`] / [`cff`]（字形轮廓）→ [`raster`]（覆盖率掩码），
//! [`cmap`] 与 [`shape`] 负责字符到字形的映射与 `kern` 整形，[`fallback`] 负责多字体分派，
//! [`truetype`] 把它们拼成 `TextEngine`。
//!
//! [`font`] 是「一个字体文件」这一层：加载、错误分类（[`FontLoadError`]）与
//! 家族名读取（[`family_names`]）。它不关心字体从哪来——从系统目录里发现
//! 字体是平台层（`zl-platform::font`）的事。

mod bitmap;
mod cff;
mod cmap;
mod fallback;
pub mod font;
mod glyf;
mod gpos;
mod raster;
mod sfnt;
mod shape;
mod truetype;

use std::sync::Arc;
use zl_geom::Color;

pub use bitmap::BitmapFont;
pub use cmap::{Cmap, hmtx_advance};
pub use fallback::{FontFallbackChain, FontRunInfo};
pub use font::{FontLoadError, family_names, load_font_bytes, load_font_detailed};
pub use glyf::{CurvePoint, Outline, Path};
pub use raster::{Mask, dilate_h, fill_path};
pub use sfnt::{Sfnt, TableRecord};
pub use shape::{KernTable, ShapedGlyph, default_shape};
pub use truetype::TrueTypeFont;

#[cfg(test)]
#[path = "../tests/support/tiny_font.rs"]
#[allow(dead_code)]
mod tiny_font;

/// 字体加载失败的两种原因：数据本身有问题，或者是我们不支持的格式。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FontError {
    /// 文件损坏、截断或不符合规范。
    Invalid(String),
    /// 格式识别出来了但当前不支持（例如 WOFF 压缩字体）。
    Unsupported(String),
}

impl std::fmt::Display for FontError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FontError::Invalid(msg) => write!(f, "字体数据无效：{msg}"),
            FontError::Unsupported(msg) => write!(f, "字体格式暂不支持：{msg}"),
        }
    }
}

impl std::error::Error for FontError {}

/// 字体解析的结果类型。
pub type FontResult<T> = Result<T, FontError>;

/// 字体度量（px），相对给定的 font-size。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FontMetrics {
    /// 基线以上的高度。
    pub ascent: f32,
    /// 基线以下的高度。
    pub descent: f32,
    /// 行间额外间距；`line-height: normal` 即 ascent + descent + line_gap。
    pub line_gap: f32,
}

impl FontMetrics {
    /// `line-height: normal` 的行高。
    pub fn normal_line_height(&self) -> f32 {
        self.ascent + self.descent + self.line_gap
    }
}

/// 绘制文字时除字号、颜色之外的样式。
///
/// 现有的 `metrics / advance / draw` 三个方法签名不带样式，所以样式经由
/// [`TextEngine::draw_styled`] 的默认实现单独传递，老的实现不必改动。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextStyle {
    /// CSS 字重（1..=1000）。
    pub weight: u16,
}

impl TextStyle {
    /// 常规字重 400。
    pub const NORMAL: TextStyle = TextStyle { weight: 400 };
    /// 粗体字重 700。
    pub const BOLD: TextStyle = TextStyle { weight: 700 };

    /// 字重达到 600 及以上按粗体处理（与浏览器一致）。
    pub fn is_bold(&self) -> bool {
        self.weight >= 600
    }
}

/// 文字光栅化的输出目标。
pub trait PixelSink {
    /// 填充一个轴对齐矩形（可以是小数坐标，由实现决定是否抗锯齿）。
    fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: Color);

    /// 混合一张 8 位覆盖度遮罩（0 = 透明，255 = 不透明），左上角对齐到像素 (x, y)。
    fn blit_mask(&mut self, mask: &[u8], width: usize, height: usize, x: i32, y: i32, color: Color);
}

/// 字体/文本引擎。
pub trait TextEngine: Send + Sync {
    /// 给定字号下的字体度量。
    fn metrics(&self, font_size: f32) -> FontMetrics;

    /// 一段文本不换行时的排布宽度（px）。
    fn advance(&self, text: &str, font_size: f32) -> f32;

    /// 在基线位置 `(x, baseline)` 处绘制文本。
    fn draw(&self, sink: &mut dyn PixelSink, text: &str, x: f32, baseline: f32, font_size: f32, color: Color);

    /// 带样式绘制文本。默认忽略样式、直接调用 [`TextEngine::draw`]。
    // 参数数量与 `draw` 对齐再多一个样式，这是接口约定，不打包成结构体以免调用方多写一行
    #[allow(clippy::too_many_arguments)]
    fn draw_styled(&self, sink: &mut dyn PixelSink, text: &str, x: f32, baseline: f32, font_size: f32, color: Color, style: TextStyle) {
        let _ = style;
        self.draw(sink, text, x, baseline, font_size, color);
    }

    /// 整形：把一段文本拆成带位置的字形序列，默认每个字符一个字形、无字距调整\n    /// （见 [`default_shape`]）。字距调整、连字等由各引擎覆盖此方法实现。
    fn shape(&self, text: &str, font_size: f32) -> Vec<ShapedGlyph> {
        let mut buffer = [0u8; 4];
        default_shape(text, |ch| self.advance(ch.encode_utf8(&mut buffer), font_size))
    }
}

/// 共享的文本引擎句柄。
pub type SharedTextEngine = Arc<dyn TextEngine + Send + Sync>;

#[cfg(test)]
mod tests {
    use super::*;

    /// 默认 `shape()`：每个字符一个字形，步进等于单字符的 `advance`。
    #[test]
    fn default_shape_splits_per_char() {
        let font = BitmapFont;
        let glyphs = font.shape("a中", 16.0);
        assert_eq!(glyphs.len(), 2);
        assert_eq!(glyphs[0].cluster, 0);
        assert_eq!(glyphs[1].cluster, 1, "cluster 是字节偏移，'中' 从第 1 字节开始");
        assert_eq!(glyphs[1].ch, '中');
        assert_eq!(glyphs.iter().map(|g| g.advance).sum::<f32>(), font.advance("a中", 16.0));
    }
}
