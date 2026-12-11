//! 字体回退链：把一组 [`SharedTextEngine`] 伪装成一个普通的 [`TextEngine`]。
//!
//! 决策只在 [`FontFallbackChain::plan`] 一处发生：`advance` / `shape` /
//! `draw_styled` 三条路径都从同一个区段表出发，杜绝量宽与绘制漂移。
//! 区段按「连续同字体」切分，段内委托字体自身的整形与绘制，段间天然没有
//! 字距（`kern` / GPOS）调整——这样单元素链与直接调用逐字节等价，跨字体
//! 也不会把 A 字体的字形编号套到 B 字体的字距表上。

use std::fmt;
use std::sync::Arc;

use zl_geom::Color;

use crate::{BitmapFont, FontMetrics, PixelSink, SharedTextEngine, ShapedGlyph, TextEngine, TextStyle};

/// 链最多保留的字体个数；超出的尾部静默截断（诊断时看 [`FontFallbackChain::len`]）。
const MAX_FONTS: usize = 8;

/// 链整形时一个「连续同字体」区段，供调用方观察字形来源。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FontRunInfo {
    /// 选中字体在链中的下标（0 = 链首）。
    pub font_index: usize,
    /// 该段在原文本中的起始字节偏移（`char_indices` 口径）。
    pub start: usize,
    /// 该段在原文本中的结束字节偏移（不含）。
    pub end: usize,
}

/// `plan()` 的内部区段：在来源信息之外携带一段独立的文本。
struct PlannedRun {
    info: FontRunInfo,
    text: String,
}

/// 单字符覆盖判别。点阵/最小引擎没有字形编号概念，保守接受。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Coverage {
    /// `Some(0)`：字体明确给出 `.notdef`，视为缺字。
    Missing,
    /// `Some(n>0)`：有真实字形。
    Present,
    /// `None` 或空整形结果：无 gid 概念，保守接受，不回退。
    NoGid,
}

impl Coverage {
    /// 这个判别结果是否足以选中当前字体。
    fn accepts(self) -> bool {
        self != Coverage::Missing
    }

    /// 从一个引擎对单字符的整形结果读出判别。
    fn of(glyphs: &[ShapedGlyph]) -> Self {
        match glyphs.first().and_then(|g| g.glyph) {
            Some(0) => Self::Missing,
            Some(_) => Self::Present,
            None => Self::NoGid,
        }
    }
}

/// 按字符回退的字体链；对上层就是一个普通的文本引擎。
///
/// 构造后字体列表不可变。全链缺字时回链首字体的 `.notdef`，与既有单字体
/// 缺字语义一致；空链会塞入一枚点阵字体，保证链永不为空。
pub struct FontFallbackChain {
    fonts: Vec<SharedTextEngine>,
    /// 构造时是否因为空链注入了点阵兜底字体。
    fallback_only: bool,
}

impl fmt::Debug for FontFallbackChain {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FontFallbackChain")
            .field("len", &self.fonts.len())
            .field("fallback_only", &self.fallback_only)
            .finish_non_exhaustive()
    }
}

impl FontFallbackChain {
    /// 构造链：按 `Arc` 身份去重、截断到 8 个、空链塞入点阵字体兜底。
    pub fn new(fonts: Vec<SharedTextEngine>) -> Self {
        let mut unique: Vec<SharedTextEngine> = Vec::with_capacity(fonts.len().min(MAX_FONTS));
        for font in fonts {
            if unique.len() >= MAX_FONTS {
                break;
            }
            if unique.iter().any(|existing| Arc::ptr_eq(existing, &font)) {
                continue;
            }
            unique.push(font);
        }
        let fallback_only = unique.is_empty();
        if fallback_only {
            unique.push(Arc::new(BitmapFont) as SharedTextEngine);
        }
        Self { fonts: unique, fallback_only }
    }

    /// 链内字体个数（1..=8，保证非空）。
    pub fn len(&self) -> usize {
        self.fonts.len()
    }

    /// 链是否为空；构造时已保证非空，保留此方法以符合常见集合约定。
    pub fn is_empty(&self) -> bool {
        self.fonts.is_empty()
    }

    /// 链是否只有兜底点阵字体（空链构造时为 `true`）。
    pub fn is_fallback_only(&self) -> bool {
        self.fallback_only
    }

    /// 唯一决策点：把文本切成连续同字体的区段。
    ///
    /// 逐字符按链顺序试：字形编号非零即选中；`Some(0)` 继续试下一个；
    /// `None`（点阵/最小引擎）保守接受。全链都缺字时落在链首。
    fn plan(&self, text: &str, font_size: f32) -> Vec<PlannedRun> {
        let mut runs: Vec<PlannedRun> = Vec::new();
        for (start, ch) in text.char_indices() {
            let end = start + ch.len_utf8();
            let piece = &text[start..end];
            let mut chosen = 0usize;
            for (index, font) in self.fonts.iter().enumerate() {
                if Coverage::of(&font.shape(piece, font_size)).accepts() {
                    chosen = index;
                    break;
                }
            }
            match runs.last_mut() {
                Some(run) if run.info.font_index == chosen => {
                    run.info.end = end;
                    run.text.push(ch);
                }
                _ => runs.push(PlannedRun {
                    info: FontRunInfo { font_index: chosen, start, end },
                    text: piece.to_string(),
                }),
            }
        }
        runs
    }

    /// 加法式只读：暴露每段字形的字体来源，不触碰 `ShapedGlyph` 字段集合。
    pub fn font_runs(&self, text: &str, font_size: f32) -> Vec<FontRunInfo> {
        self.plan(text, font_size).into_iter().map(|run| run.info).collect()
    }
}

impl TextEngine for FontFallbackChain {
    fn metrics(&self, font_size: f32) -> FontMetrics {
        // 布局度量固定取链首，保证多字体链不会悄悄改变行高。
        self.fonts[0].metrics(font_size)
    }

    fn advance(&self, text: &str, font_size: f32) -> f32 {
        if !font_size.is_finite() || font_size <= 0.0 {
            return 0.0;
        }
        self.plan(text, font_size)
            .iter()
            .map(|run| self.fonts[run.info.font_index].advance(&run.text, font_size))
            .sum()
    }

    fn draw(&self, sink: &mut dyn PixelSink, text: &str, x: f32, baseline: f32, font_size: f32, color: Color) {
        self.draw_styled(sink, text, x, baseline, font_size, color, TextStyle::NORMAL);
    }

    fn draw_styled(
        &self,
        sink: &mut dyn PixelSink,
        text: &str,
        x: f32,
        baseline: f32,
        font_size: f32,
        color: Color,
        style: TextStyle,
    ) {
        if !(font_size.is_finite() && font_size > 0.0 && x.is_finite() && baseline.is_finite()) {
            return;
        }
        let mut pen = x;
        for run in self.plan(text, font_size) {
            let font = &self.fonts[run.info.font_index];
            font.draw_styled(sink, &run.text, pen, baseline, font_size, color, style);
            pen += font.advance(&run.text, font_size);
        }
    }

    fn shape(&self, text: &str, font_size: f32) -> Vec<ShapedGlyph> {
        if !font_size.is_finite() || font_size <= 0.0 {
            return Vec::new();
        }
        let mut out = Vec::new();
        for run in self.plan(text, font_size) {
            let start = run.info.start;
            for mut glyph in self.fonts[run.info.font_index].shape(&run.text, font_size) {
                glyph.cluster += start;
                out.push(glyph);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chain_is_never_empty_and_deduplicates_by_arc_identity() {
        let tiny = Arc::new(BitmapFont) as SharedTextEngine;
        let same = Arc::clone(&tiny);
        let other = Arc::new(BitmapFont) as SharedTextEngine;
        let empty = FontFallbackChain::new(Vec::new());
        assert_eq!(empty.len(), 1);
        assert!(empty.is_fallback_only());
        let deduped = FontFallbackChain::new(vec![Arc::clone(&tiny), same, Arc::clone(&other)]);
        assert_eq!(deduped.len(), 2, "第三个 Arc 是不同身份，不去重");
        assert!(!deduped.is_fallback_only());
        let many: Vec<SharedTextEngine> = (0..12).map(|_| Arc::new(BitmapFont) as SharedTextEngine).collect();
        assert_eq!(FontFallbackChain::new(many).len(), MAX_FONTS);
    }

    #[test]
    fn coverage_distinguishes_notdef_from_missing_gid() {
        let glyph = |gid: Option<u16>| ShapedGlyph { cluster: 0, ch: '中', glyph: gid, advance: 1.0, x_offset: 0.0, y_offset: 0.0 };
        assert_eq!(Coverage::of(&[glyph(Some(0))]), Coverage::Missing);
        assert_eq!(Coverage::of(&[glyph(Some(4))]), Coverage::Present);
        assert_eq!(Coverage::of(&[glyph(None)]), Coverage::NoGid);
        assert_eq!(Coverage::of(&[]), Coverage::NoGid);
        assert!(!Coverage::Missing.accepts());
    }
}
