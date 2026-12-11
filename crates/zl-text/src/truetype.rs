//! `TrueTypeFont`：把 sfnt 容器、字形解码、cmap、kern 与覆盖率光栅化拼成一个 [`TextEngine`]。
//!
//! 性能上的关键决定：字形轮廓只在首次绘制时解析，光栅化的掩码按
//! 「字形编号 + 字号 + 子像素位置 + 是否合成加粗」缓存，之后同字号同字形的字符直接复用掩码。
//! 布局高频调用的 `advance` 不触碰光栅化，只查 cmap 与预先抽出的步进表。

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use zl_geom::Color;

use crate::cff::CffFont;
use crate::cmap::{Cmap, hmtx_advance};
use crate::glyf::{self, Outline};
use crate::gpos::GposTable;
use crate::raster::{self, Mask};
use crate::shape::{KernTable, ShapedGlyph, shaped_width};
use crate::sfnt::{Sfnt, read_u16};
use crate::{FontError, FontMetrics, FontResult, PixelSink, TextEngine, TextStyle};

/// 曲线展平容差（像素）：0.2px 在 12px 字号下肉眼已经分不出折线。
const CURVE_TOLERANCE_PX: f32 = 0.2;
/// 合成加粗的水平膨胀量（每 em），与 FreeType 的 faux bold 量级一致。
const SYNTHETIC_BOLD_EM: f32 = 1.0 / 24.0;
/// 掩码缓存条目上限；超出后整体清空，长会话不会无限增长。
const MASK_CACHE_LIMIT: usize = 8192;
/// 子像素位置的量化级数（每个轴 1/4 像素）。
const SUBPX_STEPS: f32 = 4.0;
/// 超出这个距离的绘制位置视为异常，直接跳过。
const MAX_COORDINATE: f32 = 1.0e7;

/// 掩码缓存的键。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct MaskKey {
    glyph: u16,
    /// 字号的原始位模式（f32 逐位相等即同一字号）。
    size: u32,
    /// x、y 子像素位置，各 2 位（0..4）。
    sub: u8,
    bold: bool,
}

/// 手写解析的 TrueType 字体，实现 [`TextEngine`]。
///
/// 数据由 [`Arc`] 共享：同一个 `Arc<[u8]>` 可以分别加载成多个 face（TTC），
/// 解析本身不拷贝字体字节。
#[derive(Debug)]
pub struct TrueTypeFont {
    sfnt: Sfnt,
    cmap: Cmap,
    kern: Option<KernTable>,
    /// GPOS PairPos / MarkToBase 最小子集；`None` 表示无表、坏表或无可用数据。
    gpos: Option<GposTable>,
    /// 每个字形的步进（字体单位），从 `hmtx` 一次性抽出。
    advances: Vec<u16>,
    /// CFF 轮廓（`OTTO`）；`None` 表示字体走 `glyf`/`loca`。
    cff: Option<CffFont>,
    masks: Mutex<HashMap<MaskKey, Arc<Mask>>>,
}

impl TrueTypeFont {
    /// 从文件字节加载第一个 face。文件不完整、格式不支持（CFF `OTTO`、WOFF）都返回错误而不是 panic。
    pub fn from_bytes(data: Vec<u8>) -> FontResult<Self> {
        Self::from_shared(data.into())
    }

    /// 与 [`TrueTypeFont::from_bytes`] 相同，但复用已有的共享字节。
    pub fn from_shared(data: Arc<[u8]>) -> FontResult<Self> {
        Self::from_face(data, 0)
    }

    /// 加载第 `face_index` 个 face（TTC 集合里的第几个字体；普通 TTF 只能是 0）。
    pub fn from_face(data: Arc<[u8]>, face_index: u32) -> FontResult<Self> {
        let sfnt = Sfnt::parse(data, face_index)?;
        let cmap_table = sfnt.table(b"cmap").ok_or_else(|| FontError::Invalid("缺少 cmap 表".to_string()))?;
        let cmap = Cmap::parse(cmap_table)?;
        // kern 是可选的；损坏的 kern 只当没有字距信息，不让字体加载失败
        let kern = sfnt.table(b"kern").and_then(|t| KernTable::parse(t).ok());
        // GPOS 与 kern 是独立数据；坏表在 GposTable::parse 内部降级为空表。
        let gpos = sfnt.table(b"GPOS").map(GposTable::parse).filter(|table| !table.is_empty());
        let hmtx = sfnt.table(b"hmtx").ok_or_else(|| FontError::Invalid("缺少 hmtx 表".to_string()))?;
        let advances = (0..sfnt.num_glyphs).map(|g| hmtx_advance(hmtx, sfnt.num_h_metrics, g)).collect();
        // 按 sfnt 版本选择轮廓来源：`OTTO` 走 CFF，其余走 glyf/loca。
        let cff = if sfnt.is_cff() {
            let table = sfnt.table(b"CFF ").ok_or_else(|| FontError::Invalid("缺少 CFF 表".to_string()))?;
            Some(CffFont::parse(table, sfnt.units_per_em)?)
        } else {
            None
        };
        Ok(TrueTypeFont { sfnt, cmap, kern, gpos, advances, cff, masks: Mutex::new(HashMap::new()) })
    }

    /// 读取文件并加载第一个 face。读取失败会带上路径说明。
    pub fn from_file(path: &Path) -> FontResult<Self> {
        let data = std::fs::read(path).map_err(|e| FontError::Invalid(format!("无法读取字体文件 {}：{e}", path.display())))?;
        Self::from_bytes(data)
    }

    /// 文件里有几个 face（TTC 集合可能有多个）。
    pub fn face_count(data: &[u8]) -> FontResult<u32> {
        Sfnt::face_count(data)
    }

    /// `head.unitsPerEm`。
    pub fn units_per_em(&self) -> u16 {
        self.sfnt.units_per_em
    }

    /// 字形数量。
    pub fn num_glyphs(&self) -> u16 {
        self.sfnt.num_glyphs
    }

    /// 选中的 cmap 子表格式（4 或 12）。
    pub fn cmap_format(&self) -> u16 {
        self.cmap.format()
    }

    /// 字符对应的字形编号；没有映射时为 0（`.notdef`）。公开行为保持冻结。
    pub fn glyph_index(&self, ch: char) -> u16 {
        self.cmap.glyph(ch)
    }

    /// 精确覆盖判别：码点被 cmap 覆盖且映射到非零字形。
    ///
    /// 与 [`TrueTypeFont::glyph_index`] 的公开语义不同：本方法只供链与诊断使用，
    /// 不把「未映射」和「真实映射到 `.notdef`」混为一谈。
    #[allow(dead_code)] // 保留给链与诊断；黑盒链无法向下转型时仍由 plan() 统一判别
    pub(crate) fn has_glyph(&self, ch: char) -> bool {
        self.cmap.contains(u32::from(ch))
    }

    /// 字形的步进（字体单位）。
    pub fn advance_units(&self, glyph: u16) -> u16 {
        self.advances.get(usize::from(glyph)).copied().unwrap_or(0)
    }

    /// 是否为 CFF（`OTTO`）轮廓字体。
    pub fn is_cff(&self) -> bool {
        self.cff.is_some()
    }

    /// 是否为 CID-keyed CFF 字体。
    pub fn is_cid_keyed(&self) -> bool {
        self.cff.as_ref().is_some_and(|cff| cff.is_cid_keyed())
    }

    /// CID-keyed 字体的 `ROS`（registry、ordering、supplement）；其余为 `None`。
    pub fn ros(&self) -> Option<(String, String, i32)> {
        let info = self.cff.as_ref()?.ros()?;
        Some((info.registry.clone(), info.order.clone(), info.supplement))
    }

    /// CID-keyed 字体 `ROS` 的 registry / ordering SID 与 supplement。
    pub fn ros_sids(&self) -> Option<(i32, i32, i32)> {
        let info = self.cff.as_ref()?.ros()?;
        Some((info.registry_sid, info.order_sid, info.supplement))
    }

    /// CFF 字体的字形程序数量；`glyf` 字体返回 `None`。
    pub fn cff_num_glyphs(&self) -> Option<usize> {
        self.cff.as_ref().map(|cff| cff.num_glyphs())
    }

    /// CFF 字体里 GID 对应的 CID（charset）；`glyf` 字体返回 `None`。
    pub fn cff_cid(&self, glyph: u16) -> Option<u16> {
        self.cff.as_ref()?.cid(glyph)
    }

    /// CFF 字体里字形的宽度（字体单位）；`glyf` 字体返回 `None`。
    pub fn cff_glyph_width(&self, glyph: u16) -> Option<i32> {
        let cff = self.cff.as_ref()?;
        cff.glyph_width(glyph).ok().flatten()
    }

    /// CFF 字体 String INDEX 里的自定义字符串（SID 从 391 起）；`glyf` 字体返回空切片。
    pub fn cff_custom_strings(&self) -> &[String] {
        self.cff.as_ref().map_or(&[], |cff| cff.strings())
    }

    /// 字形的轮廓（字体单位，y 向上）；空字形返回空轮廓。
    ///
    /// `OTTO` 字体由 CFF 解释器生成轮廓，其余由 `glyf` 解码；两者产出同构的
    /// 二次 [`Outline`]，光栅化路径完全共用。
    pub fn outline(&self, glyph: u16) -> FontResult<Outline> {
        match &self.cff {
            Some(cff) => cff.outline(glyph),
            None => glyf::load(&self.sfnt, glyph),
        }
    }

    /// `name` 表里的字体家族名（如 `SimHei`）；没有或读不出时为 `None`。
    pub fn family_name(&self) -> Option<String> {
        let name = self.sfnt.table(b"name")?;
        let count = read_u16(name, 2)? as usize;
        let strings = read_u16(name, 4)? as usize;
        // 优先 Windows/Unicode 的 UTF-16BE 记录，其次 Apple 的 Mac Roman 记录（按 Latin-1 读）
        let mut mac: Option<&[u8]> = None;
        for i in 0..count {
            let pos = 6 + i * 12;
            let platform = read_u16(name, pos)?;
            let name_id = read_u16(name, pos + 6)?;
            if name_id != 1 {
                continue;
            }
            let length = read_u16(name, pos + 8)? as usize;
            let offset = read_u16(name, pos + 10)? as usize;
            let bytes = name.get(strings + offset..strings + offset + length)?;
            if platform == 0 || platform == 3 {
                let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|&c| u16::from_be_bytes(c)).collect();
                return Some(String::from_utf16_lossy(&units));
            }
            if platform == 1 {
                mac = mac.or(Some(bytes));
            }
        }
        mac.map(|bytes| bytes.iter().map(|&b| b as char).collect())
    }

    /// 把字形光栅化成掩码（原点在基线上的笔位置，不做子像素偏移）。病态坐标返回 `None`。
    pub fn rasterize(&self, glyph: u16, font_size: f32, style: TextStyle) -> Option<Arc<Mask>> {
        self.mask(glyph, font_size, (0, 0), style.is_bold())
    }

    /// 掩码缓存的条目数（测试与诊断用）。
    pub fn cached_masks(&self) -> usize {
        self.masks.lock().map_or(0, |m| m.len())
    }

    /// 取（必要时生成）某个字形在给定字号、子像素位置 `(x, y)`（各 0..4，即 1/4 像素）与字重下的掩码。
    fn mask(&self, glyph: u16, font_size: f32, sub: (u8, u8), bold: bool) -> Option<Arc<Mask>> {
        if !(font_size.is_finite() && font_size > 0.0) {
            return None;
        }
        let key = MaskKey { glyph, size: font_size.to_bits(), sub: sub.0 | (sub.1 << 2), bold };
        // 锁被中毒（另一线程在持锁时 panic）时缓存本身仍然结构完整，直接接管
        let mut cache = self.masks.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(mask) = cache.get(&key) {
            return Some(Arc::clone(mask));
        }
        let outline = self.outline(glyph).ok()?;
        let scale = font_size / f32::from(self.sfnt.units_per_em);
        let mut path = glyf::flatten(&outline, CURVE_TOLERANCE_PX / scale);
        let (ox, oy) = (f32::from(sub.0) / SUBPX_STEPS, f32::from(sub.1) / SUBPX_STEPS);
        for point in path.iter_mut().flatten() {
            // 字体单位 → 像素：x 向右为正，y 翻转成向下为正，原点在基线
            *point = (ox + point.0 * scale, oy - point.1 * scale);
        }
        let mut mask = raster::fill_path(&path)?;
        if bold {
            mask = raster::dilate_h(&mask, font_size * SYNTHETIC_BOLD_EM);
        }
        let mask = Arc::new(mask);
        if cache.len() >= MASK_CACHE_LIMIT {
            cache.clear();
        }
        cache.insert(key, Arc::clone(&mask));
        Some(mask)
    }

    /// 实际的绘制：按整形结果逐字形取掩码并混合到 `sink`。
    // 参数与 `TextEngine::draw_styled` 一一对应，由它直接转发
    #[allow(clippy::too_many_arguments)]
    fn render(&self, sink: &mut dyn PixelSink, text: &str, x: f32, baseline: f32, font_size: f32, color: Color, style: TextStyle) {
        if !(font_size.is_finite() && font_size > 0.0 && x.is_finite() && baseline.is_finite()) {
            return;
        }
        let mut pen = x;
        for glyph in self.shape(text, font_size) {
            let origin_x_f = pen + glyph.x_offset;
            let origin_y_f = baseline - glyph.y_offset;
            if !glyph.ch.is_whitespace() && origin_x_f.abs() < MAX_COORDINATE && origin_y_f.abs() < MAX_COORDINATE {
                let (origin_x, sub_x) = split_subpixel(origin_x_f);
                let (origin_y, sub_y) = split_subpixel(origin_y_f);
                if let Some(mask) = self.mask(glyph.glyph.unwrap_or(0), font_size, (sub_x, sub_y), style.is_bold()) {
                    if !mask.is_empty() {
                        sink.blit_mask(&mask.data, mask.width, mask.height, origin_x + mask.left, origin_y + mask.top, color);
                    }
                }
            }
            pen += glyph.advance;
        }
    }
}

/// 把像素位置拆成整数部分与量化到 1/4 像素的子像素部分 `(0..4)`。
/// 例如 `3.9` 四舍五入到 `(4, 0)`，`-0.3` 到 `(-1, 3)`。
fn split_subpixel(v: f32) -> (i32, u8) {
    let floor = v.floor();
    let steps = ((v - floor) * SUBPX_STEPS).round() as i32;
    if steps >= SUBPX_STEPS as i32 { (floor as i32 + 1, 0) } else { (floor as i32, steps as u8) }
}

impl TextEngine for TrueTypeFont {
    fn metrics(&self, font_size: f32) -> FontMetrics {
        let scale = font_size / f32::from(self.sfnt.units_per_em);
        let (mut ascent, mut descent) = (f32::from(self.sfnt.ascender), -f32::from(self.sfnt.descender));
        if ascent + descent <= 0.0 {
            // hhea 度量缺失或损坏的字体：退回常规的经验比例
            (ascent, descent) = (0.8 * f32::from(self.sfnt.units_per_em), 0.2 * f32::from(self.sfnt.units_per_em));
        }
        FontMetrics { ascent: ascent * scale, descent: descent * scale, line_gap: f32::from(self.sfnt.line_gap.max(0)) * scale }
    }

    fn advance(&self, text: &str, font_size: f32) -> f32 {
        let scale = font_size / f32::from(self.sfnt.units_per_em);
        // 快路径只在「没有 PairPos、也没有 kern」或单字符时成立；否则
        // 量宽必须走 shape()，否则 GPOS 字距不会生效（设计 D-104）。
        let no_pair = self.gpos.as_ref().is_none_or(|g| !g.has_pair());
        let no_kern = self.kern.as_ref().is_none_or(|k| k.is_empty());
        if (no_pair && no_kern) || text.chars().take(2).count() < 2 {
            return text.chars().map(|ch| f32::from(self.advance_units(self.cmap.glyph(ch))) * scale).sum();
        }
        shaped_width(&self.shape(text, font_size))
    }

    fn draw(&self, sink: &mut dyn PixelSink, text: &str, x: f32, baseline: f32, font_size: f32, color: Color) {
        self.render(sink, text, x, baseline, font_size, color, TextStyle::NORMAL);
    }

    fn draw_styled(&self, sink: &mut dyn PixelSink, text: &str, x: f32, baseline: f32, font_size: f32, color: Color, style: TextStyle) {
        self.render(sink, text, x, baseline, font_size, color, style);
    }

    fn shape(&self, text: &str, font_size: f32) -> Vec<ShapedGlyph> {
        let scale = font_size / f32::from(self.sfnt.units_per_em);
        let mut out: Vec<ShapedGlyph> = Vec::with_capacity(text.len());
        for (cluster, ch) in text.char_indices() {
            let glyph = self.cmap.glyph(ch);
            let advance = f32::from(self.advance_units(glyph)) * scale;
            let previous_glyph = out.last().and_then(|g| g.glyph).filter(|&gid| gid != 0);

            // 同一字形对二选一：GPOS PairPos 命中就用它，旧 kern 让位；
            // 未命中时旧 kern 仍可用。两者永不双算（设计 D-96）。
            let pair_adjust = if glyph == 0 {
                None
            } else {
                previous_glyph.and_then(|prev| self.gpos.as_ref()?.pair(prev, glyph))
            };
            if let Some(previous) = out.last_mut() {
                if let Some(prev_gid) = previous.glyph {
                    if let Some(value) = pair_adjust {
                        previous.advance += f32::from(value) * scale;
                    } else if let Some(kern) = &self.kern {
                        // kern 格式 0：调整量记在前一个字形的步进上（冻结实现）
                        previous.advance += kern.adjust(prev_gid, glyph) as f32 * scale;
                    }
                }
            }

            // MarkToBase：用既有 x_offset / y_offset 承载锚点差，
            // 只处理紧邻的 base-mark 对；.notdef 不参与定位。
            let mut x_offset = 0.0;
            let mut y_offset = 0.0;
            if glyph != 0 {
                if let (Some(gpos), Some(prev_gid)) = (self.gpos.as_ref(), previous_glyph) {
                    if let (Some((base_x, base_y)), Some((mark_x, mark_y))) =
                        (gpos.base_anchor(prev_gid), gpos.mark_anchor(glyph))
                    {
                        let base_advance = f32::from(self.advance_units(prev_gid)) * scale;
                        x_offset = (f32::from(base_x) - f32::from(mark_x)) * scale - base_advance;
                        y_offset = (f32::from(base_y) - f32::from(mark_y)) * scale;
                    }
                }
            }
            out.push(ShapedGlyph { cluster, ch, glyph: Some(glyph), advance, x_offset, y_offset });
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sfnt::read_u32;

    fn tiny() -> TrueTypeFont {
        TrueTypeFont::from_bytes(crate::tiny_font::build_tiny()).expect("加载夹具")
    }

    /// 记录每次 `blit_mask` 的位置与掩码的总覆盖度。
    #[derive(Default)]
    struct Recorder(Vec<(i32, i32, usize, usize, f32)>);

    impl PixelSink for Recorder {
        fn fill_rect(&mut self, _: f32, _: f32, _: f32, _: f32, _: Color) {}
        fn blit_mask(&mut self, mask: &[u8], width: usize, height: usize, x: i32, y: i32, _: Color) {
            self.0.push((x, y, width, height, mask.iter().map(|&m| f32::from(m)).sum::<f32>() / 255.0));
        }
    }

    #[test]
    fn loads_tiny_fixture() {
        let font = tiny();
        assert_eq!(font.units_per_em(), 1000);
        assert_eq!(font.num_glyphs(), 8);
        assert_eq!(font.family_name().as_deref(), Some("Tiny"));
        assert_eq!(font.glyph_index('Ä'), 3);
        assert_eq!(font.glyph_index('中'), 0, "缺字回退 .notdef");
        assert!(font.has_glyph('A'));
        assert!(!font.has_glyph('中'), "内部精确判别：公开 glyph_index 行为不变");
        assert_eq!(font.advance_units(5), 250);
        let m = font.metrics(1000.0);
        assert_eq!((m.ascent, m.descent, m.line_gap), (1200.0, 300.0, 50.0));
        assert_eq!(font.metrics(10.0).normal_line_height(), 15.5);
    }

    #[test]
    fn rejects_unsupported_and_broken_fonts() {
        let otto = b"OTTO\x00\x00\x00\x00".to_vec();
        assert!(matches!(TrueTypeFont::from_bytes(otto), Err(FontError::Unsupported(_))));
        assert!(matches!(TrueTypeFont::from_bytes(Vec::new()), Err(FontError::Invalid(_))));
        let tiny = crate::tiny_font::build_tiny();
        assert!(TrueTypeFont::from_bytes(tiny[..tiny.len() / 2].to_vec()).is_err());
        assert_eq!(TrueTypeFont::face_count(&tiny), Ok(1));
        let err = TrueTypeFont::from_file(Path::new("不存在的字体.ttf")).unwrap_err();
        assert!(err.to_string().contains("无法读取字体文件"), "{err}");
    }

    #[test]
    fn advance_with_and_without_kerning() {
        let font = tiny();
        assert_eq!(font.advance("AV", 1000.0), 1850.0, "A V 有 -150 的字距");
        assert_eq!(font.advance("VA", 1000.0), 2000.0);
        assert_eq!(font.advance("A", 1000.0), 1000.0);
        assert_eq!(font.advance("中", 1000.0), 600.0, ".notdef 的步进");
        assert_eq!(font.advance("AV", 100.0), 185.0);
        let shaped = font.shape("AV", 1000.0);
        assert_eq!(shaped.iter().map(|g| g.glyph).collect::<Vec<_>>(), [Some(1), Some(2)]);
        assert_eq!(shaped.iter().map(|g| g.advance).collect::<Vec<_>>(), [850.0, 1000.0]);
        assert_eq!((shaped[1].cluster, shaped[1].ch), (1, 'V'));
    }

    #[test]
    fn draw_blits_mask_at_baseline_origin() {
        let font = tiny();
        let mut sink = Recorder::default();
        // '■' 占 (0,0)-(400,400)：字号 10 → 0..4 × 基线上方 4px，全是实心
        font.draw(&mut sink, "■", 0.0, 10.0, 10.0, Color::BLACK);
        assert_eq!(sink.0.len(), 1);
        assert_eq!((sink.0[0].0, sink.0[0].1), (0, 6), "左边 0，顶在基线上方 4px");
        assert_eq!((sink.0[0].2, sink.0[0].3), (4, 4));
        assert_eq!(sink.0[0].4, 16.0);
        assert_eq!(font.cached_masks(), 1);

        // 空白不绘制；缺字画 .notdef；子像素位置不同的同一个字形各占一个缓存条目
        let mut sink = Recorder::default();
        font.draw(&mut sink, " 中", 0.0, 10.0, 10.0, Color::BLACK);
        assert_eq!(sink.0.len(), 1, "空格不绘制，'中' 画 .notdef");
        font.draw(&mut sink, "■", 0.25, 10.0, 10.0, Color::BLACK);
        assert_eq!(sink.0.len(), 2);
        assert_eq!(font.cached_masks(), 3);
        // 异常参数直接忽略
        font.draw(&mut sink, "■", f32::NAN, 10.0, 10.0, Color::BLACK);
        font.draw(&mut sink, "■", 0.0, 10.0, 0.0, Color::BLACK);
        assert_eq!(sink.0.len(), 2);
    }

    #[test]
    fn synthetic_bold_widens_glyph() {
        let font = tiny();
        let normal = font.rasterize(4, 10.0, TextStyle::NORMAL).unwrap();
        let bold = font.rasterize(4, 10.0, TextStyle { weight: 600 }).unwrap();
        assert!(bold.width > normal.width, "加粗后更宽：{} vs {}", bold.width, normal.width);
        assert!(bold.left < normal.left);
        assert_eq!(bold.height, normal.height);
        assert_eq!(font.rasterize(4, 0.0, TextStyle::NORMAL), None);
    }

    #[test]
    fn subpixel_split() {
        assert_eq!(split_subpixel(3.0), (3, 0));
        assert_eq!(split_subpixel(3.1), (3, 0));
        assert_eq!(split_subpixel(3.2), (3, 1));
        assert_eq!(split_subpixel(3.4), (3, 2));
        assert_eq!(split_subpixel(3.9), (4, 0));
        assert_eq!(split_subpixel(-0.3), (-1, 3));
    }

    #[test]
    fn name_table_reader_bounds() {
        let font = tiny();
        assert!(read_u32(font.sfnt.data(), 0).is_some());
        assert!(read_u16(font.sfnt.data(), usize::MAX).is_none());
    }
}
