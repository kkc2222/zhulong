//! M1「文本」的 QA 独立测试（严过关）。
//!
//! 与工程师的测试互不重叠：这里专打边界与错误路径——sfnt 容器的各种截断 / 越界 / 回绕、
//! 复合字形的循环引用与深度上限、cmap 两种格式的边界码点、光栅化的退化路径、
//! `hmtx`/`kern` 的规则、`TextEngine` trait 的向后兼容，以及固定种子的随机损坏模糊测试。
//! 所有「坏输入」的期望只有一条：返回 `Err` 或安全的空结果，**绝不 panic**。

#![forbid(unsafe_code)]

#[path = "support/tiny_font.rs"]
#[allow(dead_code)]
mod tiny_font;

use std::sync::Arc;

use zl_geom::Color;
use zl_text::{
    BitmapFont, Cmap, FontError, Outline, PixelSink, Sfnt, TextEngine, TextStyle, TrueTypeFont, fill_path, hmtx_advance,
};

const TINY_TTF: &[u8] = include_bytes!("fixtures/tiny.ttf");
const BLACK: Color = Color::BLACK;

fn tiny() -> Vec<u8> {
    TINY_TTF.to_vec()
}

// ---------- 字节读写辅助 ----------

fn get_u16(bytes: &[u8], pos: usize) -> u16 {
    u16::from_be_bytes([bytes[pos], bytes[pos + 1]])
}

fn get_u32(bytes: &[u8], pos: usize) -> u32 {
    u32::from_be_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]])
}

fn put_u16(bytes: &mut [u8], pos: usize, v: u16) {
    bytes[pos..pos + 2].copy_from_slice(&v.to_be_bytes());
}

fn put_u32(bytes: &mut [u8], pos: usize, v: u32) {
    bytes[pos..pos + 4].copy_from_slice(&v.to_be_bytes());
}

fn tag_name(tag: &[u8; 4]) -> String {
    String::from_utf8_lossy(tag).into_owned()
}

/// 表目录里 `tag` 那一项在文件里的位置。
fn dir_entry(bytes: &[u8], tag: &[u8; 4]) -> usize {
    let n = get_u16(bytes, 4) as usize;
    (0..n).map(|i| 12 + i * 16).find(|&p| &bytes[p..p + 4] == tag).unwrap_or_else(|| panic!("表目录里没有 {}", tag_name(tag)))
}

fn table_offset(bytes: &[u8], tag: &[u8; 4]) -> usize {
    get_u32(bytes, dir_entry(bytes, tag) + 8) as usize
}

fn table_len(bytes: &[u8], tag: &[u8; 4]) -> usize {
    get_u32(bytes, dir_entry(bytes, tag) + 12) as usize
}

/// 改写表 `tag` 内偏移 `field` 处的一个大端 u16。
fn patch_u16(bytes: &mut [u8], tag: &[u8; 4], field: usize, v: u16) {
    let at = table_offset(bytes, tag) + field;
    put_u16(bytes, at, v);
}

/// 改写表 `tag` 内偏移 `field` 处的一个大端 u32。
fn patch_u32(bytes: &mut [u8], tag: &[u8; 4], field: usize, v: u32) {
    let at = table_offset(bytes, tag) + field;
    put_u32(bytes, at, v);
}

/// 改写表目录里 `tag` 那一项的 `field`（8 = 偏移，12 = 长度）。
fn patch_entry_u32(bytes: &mut [u8], tag: &[u8; 4], field: usize, v: u32) {
    let at = dir_entry(bytes, tag) + field;
    put_u32(bytes, at, v);
}

/// 把字形 `gid` 的数据替换成 `data`（不能比原来的槽位长，loca 不动）。
fn replace_glyph(bytes: &[u8], gid: u16, data: &[u8]) -> Vec<u8> {
    let mut out = bytes.to_vec();
    let range = Sfnt::from_bytes(out.clone()).unwrap().glyph_range(gid).unwrap();
    assert!(data.len() <= range.len(), "字形 {gid} 的槽位只有 {} 字节，放不下 {} 字节", range.len(), data.len());
    out[range.clone()].fill(0);
    out[range.start..range.start + data.len()].copy_from_slice(data);
    out
}

/// 把 cmap 表整体替换（新表不能比旧表长；目录里的长度同步改短）。
fn replace_cmap(bytes: &[u8], table: &[u8]) -> Vec<u8> {
    let mut out = bytes.to_vec();
    let (offset, len) = (table_offset(&out, b"cmap"), table_len(&out, b"cmap"));
    assert!(table.len() <= len, "新 cmap 表 {} 字节放不进旧表的 {} 字节", table.len(), len);
    out[offset..offset + table.len()].copy_from_slice(table);
    let entry = dir_entry(&out, b"cmap") + 12;
    put_u32(&mut out, entry, table.len() as u32);
    out
}

/// 用生成器定义一份字体（1000 upem）并返回字节。
fn build(glyphs: Vec<tiny_font::GlyphDef>, cmap: Vec<(u32, u16)>) -> Vec<u8> {
    tiny_font::build(
        &tiny_font::FontSpec { units_per_em: 1000, ascender: 1200, descender: -300, line_gap: 50, family: "QA".to_string(), glyphs, cmap, kern: vec![(0xFFFF, 0xFFFF, 0)] },
        0,
    )
}

fn square_contour() -> tiny_font::Contour {
    vec![(0, 0, true), (400, 0, true), (400, 400, true), (0, 400, true)]
}

fn composite(components: Vec<tiny_font::Component>) -> tiny_font::GlyphDef {
    tiny_font::GlyphDef::Composite { advance: 600, components }
}

fn part(glyph: u16) -> tiny_font::Component {
    tiny_font::Component { glyph, dx: 0, dy: 0, scale: None, point_match: None }
}

fn invalid<T>(result: Result<T, FontError>) -> String {
    match result {
        Err(FontError::Invalid(msg)) => msg,
        Err(other) => panic!("应当是 Invalid，实际是 {other:?}"),
        Ok(_) => panic!("应当被拒绝，实际被接受"),
    }
}

// ---------- 自写的 PixelSink：盒式滤波的浮点 alpha 网格 ----------

#[derive(Clone, Debug)]
struct Grid {
    w: usize,
    h: usize,
    a: Vec<f32>,
    rects: usize,
    /// 调用次数（含完全落在画布外的）。
    blits: usize,
}

impl Grid {
    fn new(w: usize, h: usize) -> Self {
        Grid { w, h, a: vec![0.0; w * h], rects: 0, blits: 0 }
    }

    /// 总墨量（alpha 之和）。
    fn ink(&self) -> f32 {
        self.a.iter().sum()
    }
}

impl PixelSink for Grid {
    fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32, _color: Color) {
        self.rects += 1;
        if !(x.is_finite() && y.is_finite() && w.is_finite() && h.is_finite()) || w <= 0.0 || h <= 0.0 {
            return;
        }
        let lo = |v: f32, limit: usize| (v.floor().max(0.0) as usize).min(limit);
        let hi = |v: f32, limit: usize| (v.ceil().max(0.0) as usize).min(limit);
        let (x0, x1, y0, y1) = (lo(x, self.w), hi(x + w, self.w), lo(y, self.h), hi(y + h, self.h));
        for py in y0..y1.max(y0) {
            for px in x0..x1.max(x0) {
                let cx = (x + w).min(px as f32 + 1.0) - x.max(px as f32);
                let cy = (y + h).min(py as f32 + 1.0) - y.max(py as f32);
                let c = (cx * cy).clamp(0.0, 1.0);
                let slot = &mut self.a[py * self.w + px];
                *slot = c + *slot * (1.0 - c);
            }
        }
    }

    fn blit_mask(&mut self, mask: &[u8], width: usize, height: usize, x: i32, y: i32, _color: Color) {
        self.blits += 1;
        assert_eq!(mask.len(), width * height, "掩码长度与宽高不符");
        for r in 0..height {
            for c in 0..width {
                let m = f32::from(mask[r * width + c]) / 255.0;
                if m <= 0.0 {
                    continue;
                }
                let (px, py) = (i64::from(x) + c as i64, i64::from(y) + r as i64);
                if px < 0 || py < 0 || px as u64 >= self.w as u64 || py as u64 >= self.h as u64 {
                    continue;
                }
                let slot = &mut self.a[py as usize * self.w + px as usize];
                *slot = m + *slot * (1.0 - m);
            }
        }
    }
}

fn ink_of(font: &TrueTypeFont, text: &str, size: f32, style: TextStyle) -> (f32, usize) {
    let mut grid = Grid::new(400, 200);
    font.draw_styled(&mut grid, text, 20.0, 150.0, size, BLACK, style);
    (grid.ink(), grid.blits)
}

// =====================================================================
// sfnt 容器
// =====================================================================

mod sfnt {

    use super::*;

    /// 把 `tiny` 两份拷贝拼成两 face 的 TTC（表偏移按 face 位置重定基）。
    fn two_face_ttc() -> Vec<u8> {
        let rebase = |tiny: &[u8], base: u32| -> Vec<u8> {
            let mut copy = tiny.to_vec();
            for i in 0..get_u16(&copy, 4) as usize {
                let at = 12 + i * 16 + 8;
                let shifted = get_u32(&copy, at) + base;
                put_u32(&mut copy, at, shifted);
            }
            copy
        };
        let tiny = tiny();
        let mut ttc = Vec::new();
        ttc.extend_from_slice(b"ttcf");
        ttc.extend_from_slice(&0x0001_0000u32.to_be_bytes());
        ttc.extend_from_slice(&2u32.to_be_bytes());
        ttc.extend_from_slice(&(20u32 + tiny.len() as u32).to_be_bytes());
        ttc.extend_from_slice(&20u32.to_be_bytes());
        ttc.extend_from_slice(&rebase(&tiny, 20));
        ttc.extend_from_slice(&rebase(&tiny, 20 + tiny.len() as u32));
        ttc
    }

    #[test]
    fn every_truncation_length_is_an_error_or_a_valid_font_never_a_panic() {
        let tiny = tiny();
        let mut accepted = Vec::new();
        for cut in 0..tiny.len() {
            let sfnt = std::panic::catch_unwind(|| Sfnt::from_bytes(tiny[..cut].to_vec())).expect("Sfnt::parse 在截断处 panic");
            let font = std::panic::catch_unwind(|| TrueTypeFont::from_bytes(tiny[..cut].to_vec())).expect("TrueTypeFont::from_bytes 在截断处 panic");
            assert_eq!(font.is_err(), sfnt.is_err(), "截断到 {cut} 字节：两个入口的判定应一致");
            match sfnt {
                Err(_) => {}
                Ok(font) => {
                    // 只允许丢掉最后一张表末尾的 4 字节对齐填充
                    assert!(cut + 4 >= tiny.len(), "截断到 {cut} 字节（原长 {}）不应还能解析", tiny.len());
                    assert_eq!(font.num_glyphs, 8);
                    accepted.push(cut);
                }
            }
        }
        assert_eq!(accepted.last().copied(), Some(tiny.len() - 1), "少一个填充字节仍应能解析：{accepted:?}");
        assert!(accepted.len() <= 3, "只允许丢掉对齐填充：{accepted:?}");
    }

    #[test]
    fn table_directory_cut_midway_is_an_error() {
        let tiny = tiny();
        let n = get_u16(&tiny, 4) as usize;
        for entry in 0..n {
            for delta in [0, 1, 4, 8, 11, 12, 15] {
                let cut = 12 + entry * 16 + delta;
                assert!(Sfnt::from_bytes(tiny[..cut].to_vec()).is_err(), "表目录第 {entry} 项读到第 {delta} 字节被截断应报错");
            }
        }
    }

    #[test]
    fn bad_headers_and_magics_are_rejected() {
        let cases: Vec<(&[u8], bool)> = vec![
            (b"", true),
            (b"\x00", true),
            (b"\x00\x01\x00\x00", true),
            (b"\x00\x01\x00\x00\x00", true),
            (&[0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], true),
            (&[0, 1, 0, 0, 0, 0, 0x10, 0, 0, 0, 0, 0x0F, 0, 0, 0, 0, 0, 0, 0, 0], true),
            (&[0, 1, 0, 0, 0x01, 0x00, 0, 0, 0, 0, 0, 0], true),
            (&[0, 1, 0, 0, 0x10, 0x01, 0, 0, 0, 0, 0, 0], true),
            (b"true", true),
            (b"true\x00\x00\x00\x00\x00\x00\x00\x00", true),
            (b"ttcf", true),
            (b"ttcf\x00\x00\x01\x00", true),
            (b"ttcf\x00\x00\x01\x00\x00\x00\x00", true),
            (b"ttcf\x00\x00\x03\x00\x00\x00\x00\x02\x00\x00\x00\x14\x00\x00\x00\x14", true),
            (b"OTTO\x00\x00\x00\x00\x00\x00\x00\x00", false),
            (b"wOFF\x00\x00\x00\x00\x00\x00\x00\x00", false),
            (b"wOF2\x00\x00\x00\x00\x00\x00\x00\x00", false),
            (b"ttcf\x00\x00\x01\x00\x00\x00\x00\x00", true),
            (b"PK\x03\x04not a font", false),
            (b"\xDE\xAD\xBE\xEF\0\0\0\0\0\0\0\0\0\0", false),
            (b"<?xml version='1.0'?><font></font>", false),
        ];
        for (bytes, expect_invalid) in cases {
            let sfnt = Sfnt::from_bytes(bytes.to_vec());
            assert!(sfnt.is_err(), "{bytes:?} 不应被接受");
            let font = TrueTypeFont::from_bytes(bytes.to_vec());
            assert!(font.is_err(), "{bytes:?} 不应被 TrueTypeFont 接受");
            if expect_invalid {
                assert!(matches!(sfnt, Err(FontError::Invalid(_))), "{bytes:?} 是损坏数据，应是 Invalid");
                assert!(matches!(font, Err(FontError::Invalid(_))), "{bytes:?} 是损坏数据，应是 Invalid");
            } else {
                assert!(matches!(font, Err(FontError::Unsupported(_))), "{bytes:?} 是别的格式，应是 Unsupported");
            }
            // face_count 只读文件头：合法魔数但被截断的文件它仍报 1 个 face（文档如此），其余都应报错
            // 合法 TTF 魔数 → 1 个 face；ttcf 至少要有 12 字节才读得到 face 数量
            let header_ok = [b"\x00\x01\x00\x00".as_slice(), b"true".as_slice()].iter().any(|m| bytes.starts_with(m)) || (bytes.starts_with(b"ttcf") && bytes.len() >= 12);
            assert_eq!(Sfnt::face_count(bytes).is_ok(), header_ok, "{bytes:?} face_count");
            assert_eq!(TrueTypeFont::face_count(bytes).is_ok(), header_ok, "{bytes:?} face_count");
        }
    }

    #[test]
    fn units_per_em_bounds() {
        for bad in [0u16, 1, 15, 16385, 32768, 0xFFFF] {
            let mut bytes = tiny();
            patch_u16(&mut bytes, b"head", 18, bad);
            let err = invalid(Sfnt::from_bytes(bytes.clone()).map(|_| ()));
            assert!(err.contains("unitsPerEm"), "{err}");
            assert!(TrueTypeFont::from_bytes(bytes).is_err());
        }
        for good in [16u16, 1000, 2048, 16384] {
            let mut bytes = tiny();
            patch_u16(&mut bytes, b"head", 18, good);
            let font = Sfnt::from_bytes(bytes).unwrap_or_else(|e| panic!("unitsPerEm = {good} 合法：{e}"));
            assert_eq!(font.units_per_em, good);
        }
    }

    #[test]
    fn index_to_loc_format_must_be_0_or_1() {
        for bad in [-32768i16, -1, 2, 7, 32767] {
            let mut bytes = tiny();
            patch_u16(&mut bytes, b"head", 50, bad as u16);
            let err = invalid(Sfnt::from_bytes(bytes.clone()).map(|_| ()));
            assert!(err.contains("indexToLocFormat"), "{err}");
            assert!(TrueTypeFont::from_bytes(bytes).is_err());
        }
        assert_eq!(Sfnt::from_bytes(tiny()).unwrap().index_to_loc_format, 0);
        assert_eq!(Sfnt::from_bytes(tiny_font::build_tiny_with_loca_format(1)).unwrap().index_to_loc_format, 1);
        // 短格式 loca 配上长格式的数据（或反之）：解析时按长度校验能拦住一部分，取字形时拦住其余
        let mut bytes = tiny_font::build_tiny_with_loca_format(1);
        patch_u16(&mut bytes, b"head", 50, 0);
        match Sfnt::from_bytes(bytes) {
            Err(_) => {}
            Ok(font) => assert!(font.glyph_data(1).is_none() || font.glyph_data(1) != font.glyph_data(4), "格式错位后字形数据不应碰巧全部正确"),
        }
    }

    #[test]
    fn table_offset_and_length_must_not_overflow_or_exceed_file() {
        let len = tiny().len();
        let cases: Vec<(&[u8; 4], u32, u32)> = vec![
            (b"glyf", 0xFFFF_FFFF, 1),
            (b"glyf", 0x7FFF_FFFF, 0x7FFF_FFFF),
            (b"glyf", 0xFFFF_FFF0, 0x20),
            (b"glyf", 0xFFFF_FFFF, 0xFFFF_FFFF),
            (b"glyf", len as u32, 1),
            (b"glyf", len as u32 - 4, 100),
            (b"glyf", len as u32 + 1, 0),
            (b"glyf", 0, 0xFFFF_FFFF),
            (b"head", 0, 0xFFFF_FFFF),
            (b"loca", 0, u32::MAX),
            (b"hmtx", 12, 0xFFFF_FFFF),
            (b"maxp", 0, u32::MAX),
            (b"cmap", 0, u32::MAX),
            (b"kern", 0, u32::MAX),
            (b"name", 0, u32::MAX),
            (b"glyf", 0x8000_0000, 0x8000_0000),
        ];
        for (tag, offset, length) in cases {
            let mut bytes = tiny();
            let entry = dir_entry(&bytes, tag);
            put_u32(&mut bytes, entry + 8, offset);
            put_u32(&mut bytes, entry + 12, length);
            let err = invalid(Sfnt::from_bytes(bytes.clone()).map(|_| ()));
            assert!(err.contains("越界") || err.contains("截断") || err.contains("不完整"), "{tag:?} {offset}/{length}：{err}");
            assert!(TrueTypeFont::from_bytes(bytes).is_err(), "{tag:?} {offset}/{length}");
        }
        // 偏移恰好等于文件长度、长度为 0：必需表变空 → 报错；可选的 kern/name 变空 → 允许
        // `(tag, Sfnt 是否应拒绝, TrueTypeFont 是否应拒绝)`
        for (tag, sfnt_must_fail, font_must_fail) in [(b"head", true, true), (b"hhea", true, true), (b"maxp", true, true), (b"loca", true, true), (b"glyf", true, true), (b"hmtx", true, true), (b"cmap", false, true), (b"kern", false, false), (b"name", false, false)] {
            let mut bytes = tiny();
            let entry = dir_entry(&bytes, tag);
            put_u32(&mut bytes, entry + 8, len as u32);
            put_u32(&mut bytes, entry + 12, 0);
            let result = Sfnt::from_bytes(bytes.clone());
            assert_eq!(result.is_err(), sfnt_must_fail, "{tag:?} 长度为 0（Sfnt）");
            let font = TrueTypeFont::from_bytes(bytes);
            assert_eq!(font.is_err(), font_must_fail, "{tag:?} 长度为 0（TrueTypeFont）");
        }
    }

    #[test]
    fn table_declared_lengths_must_cover_their_content() {
        // head/hhea/maxp/loca/hmtx 的声明长度不足以放下必需字段
        for (tag, short) in [(b"head", 53usize), (b"hhea", 35), (b"maxp", 31), (b"loca", 17), (b"hmtx", 31)] {
            let mut bytes = tiny();
            patch_entry_u32(&mut bytes, tag, 12, short as u32);
            assert!(Sfnt::from_bytes(bytes).is_err(), "{tag:?} 声明长度 {short} 应被拒绝");
        }
        // 表数量：0、超过上限、声明了但目录读不到
        for num in [0u16, 4097, 0xFFFF, 100] {
            let mut bytes = tiny();
            put_u16(&mut bytes, 4, num);
            let err = invalid(Sfnt::from_bytes(bytes).map(|_| ()));
            if num == 100 {
                assert!(err.contains("表目录") || err.contains("越界"), "numTables = {num}：{err}");
            } else {
                assert!(err.contains("表数量"), "numTables = {num}：{err}");
            }
        }
        // 重复标签：保留先出现的那一项（这里把 kern 改名成 name，name 的偏移指向 kern 数据 → 家族名读不出但不 panic）
        let mut bytes = tiny();
        let kern_entry = dir_entry(&bytes, b"kern");
        bytes[kern_entry..kern_entry + 4].copy_from_slice(b"name");
        let font = TrueTypeFont::from_bytes(bytes).unwrap();
        let _ = font.family_name();
    }

    #[test]
    fn maxp_hhea_loca_hmtx_cross_checks() {
        // numGlyphs = 0
        let mut bytes = tiny();
        patch_u16(&mut bytes, b"maxp", 4, 0);
        assert!(invalid(Sfnt::from_bytes(bytes).map(|_| ())).contains("numGlyphs"));
        // numGlyphs 比 loca 的项数多
        let mut bytes = tiny();
        patch_u16(&mut bytes, b"maxp", 4, 9);
        assert!(invalid(Sfnt::from_bytes(bytes).map(|_| ())).contains("loca"));
        // numberOfHMetrics = 0 / 大于 numGlyphs
        for bad in [0u16, 9, 0xFFFF] {
            let mut bytes = tiny();
            patch_u16(&mut bytes, b"hhea", 34, bad);
            assert!(invalid(Sfnt::from_bytes(bytes).map(|_| ())).contains("numberOfHMetrics"));
        }
        // hmtx 声明长度不足以放下 8 项
        let mut bytes = tiny();
        patch_entry_u32(&mut bytes, b"hmtx", 12, 30);
        assert!(invalid(Sfnt::from_bytes(bytes).map(|_| ())).contains("hmtx"));
        // loca 最后一项超出 glyf
        let mut bytes = tiny();
        let loca = table_offset(&bytes, b"loca");
        put_u16(&mut bytes, loca + 8 * 2, 0x7FFF);
        assert!(invalid(Sfnt::from_bytes(bytes).map(|_| ())).contains("loca"));
        // hhea / head / maxp 版本号不对
        for (tag, version) in [(b"head", 0x0002_0000u32), (b"hhea", 0), (b"maxp", 0x0000_4000), (b"maxp", 0xDEAD_BEEF)] {
            let mut bytes = tiny();
            patch_u32(&mut bytes, tag, 0, version);
            assert!(invalid(Sfnt::from_bytes(bytes).map(|_| ())).contains("版本"), "{tag:?} 版本 {version:#x}");
        }
        // loca 中间某一项倒退：解析器只在取字形时发现，不能 panic
        let mut bytes = tiny();
        let loca = table_offset(&bytes, b"loca");
        put_u16(&mut bytes, loca + 2 * 2, 0xFFFF);
        let font = TrueTypeFont::from_bytes(bytes).unwrap();
        assert!(font.outline(2).is_err(), "倒退的 loca 项在取字形时应报错");
        assert!(font.outline(1).is_err(), "字形 1 的终点就是那项倒退的 loca");
        assert!(font.outline(4).is_ok(), "其它字形不受影响（字形 3 是引用了字形 1 的复合字形，所以也会失败）");
        assert!(font.outline(3).is_err());
        let mut grid = Grid::new(100, 50);
        font.draw(&mut grid, "AV■", 0.0, 20.0, 20.0, BLACK);
        assert_eq!(grid.blits, 1, "取不到轮廓的字形什么都不画");
        assert!((grid.ink() - 64.0).abs() < 1.0);
    }

    #[test]
    fn ttc_face_index_and_offsets() {
        let ttc = two_face_ttc();
        assert_eq!(Sfnt::face_count(&ttc), Ok(2));
        assert_eq!(TrueTypeFont::face_count(&ttc), Ok(2));
        assert_eq!(Sfnt::parse(ttc.clone(), 1).unwrap().units_per_em, 1000);
        assert_eq!(TrueTypeFont::from_face(ttc.clone().into(), 1).unwrap().num_glyphs(), 8);
        for bad_index in [2u32, 3, 100, u32::MAX] {
            assert!(matches!(Sfnt::parse(ttc.clone(), bad_index), Err(FontError::Invalid(_))), "face {bad_index}");
            assert!(TrueTypeFont::from_face(ttc.clone().into(), bad_index).is_err());
        }
        // face 数量为 0
        let mut bad = ttc.clone();
        put_u32(&mut bad, 8, 0);
        assert!(Sfnt::parse(bad, 0).is_err());
        // 声称有 3 个 face 但没有第三个偏移
        let mut bad = ttc.clone();
        put_u32(&mut bad, 8, 3);
        assert!(Sfnt::parse(bad.clone(), 2).is_err());
        assert!(Sfnt::parse(bad, 1).is_ok(), "存在的 face 仍可取");
        // face 偏移越界 / 指向 ttcf 头 / 指向文件末尾
        let total = 20 + 2 * TINY_TTF.len();
        for offset in [0u32, 4, 8, (total - 4) as u32, total as u32, 0xFFFF_FFFF, 0x8000_0000] {
            let mut bad = ttc.clone();
            put_u32(&mut bad, 12, offset);
            assert!(Sfnt::parse(bad.clone(), 0).is_err(), "face 0 偏移 {offset}");
            assert!(TrueTypeFont::from_face(bad.into(), 0).is_err(), "face 0 偏移 {offset}");
        }
        // TTC 版本不认识
        for version in [0u32, 0x0001_0001, 0x0003_0000, 0xFFFF_FFFF] {
            let mut bad = ttc.clone();
            put_u32(&mut bad, 4, version);
            assert!(invalid(Sfnt::parse(bad, 0).map(|_| ())).contains("TTC 版本"));
        }
        // TTC 里的 face 是 CFF
        // 这个 TTC 里 face 1 在前（偏移 20）、face 0 在后
        let mut otto = ttc.clone();
        otto[20..24].copy_from_slice(b"OTTO");
        assert!(matches!(Sfnt::parse(otto.clone(), 1), Err(FontError::Unsupported(_))));
        assert!(Sfnt::parse(otto, 0).is_ok(), "另一个 face 不受影响");
    }
}

// =====================================================================
// glyf：复合字形与畸形字形
// =====================================================================

mod glyf {

    use super::*;

    const XY: u16 = 0x0002;
    const WORDS: u16 = 0x0001;
    const TWO_BY_TWO: u16 = 0x0080;
    const XY_SCALE: u16 = 0x0040;
    const UNSCALED_OFFSET: u16 = 0x1000;

    /// 手写一个复合字形的数据：`(flags, 部件字形, 2×2 矩阵的 f2dot14, 偏移是否用 i16)`；
    /// 矩阵只在 flags 带缩放位时写入。
    fn composite_glyph(components: &[(u16, u16, [i16; 4], bool)]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&(-1i16).to_be_bytes());
        out.extend_from_slice(&[0; 8]);
        for (i, &(flags, glyph, matrix, words)) in components.iter().enumerate() {
            let mut flags = flags;
            if i + 1 < components.len() {
                flags |= 0x0020;
            }
            out.extend_from_slice(&flags.to_be_bytes());
            out.extend_from_slice(&glyph.to_be_bytes());
            if words {
                out.extend_from_slice(&[0x01, 0x90, 0, 0]);
            } else {
                out.extend_from_slice(&[0, 0]);
            }
            if flags & (0x0008 | XY_SCALE | TWO_BY_TWO) != 0 {
                let count = if flags & TWO_BY_TWO != 0 { 4 } else if flags & XY_SCALE != 0 { 2 } else { 1 };
                for v in matrix.iter().take(count) {
                    out.extend_from_slice(&v.to_be_bytes());
                }
            }
        }
        out
    }

    fn f2(v: f32) -> i16 {
        (v * 16384.0) as i16
    }

    /// 轮廓的包围盒（字体单位，y 向上）。
    fn bbox(outline: &Outline) -> (f32, f32, f32, f32) {
        let mut b = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for p in outline.contours.iter().flatten() {
            b = (b.0.min(p.x), b.1.min(p.y), b.2.max(p.x), b.3.max(p.y));
        }
        b
    }

    /// 以子进程运行另一个测试：栈溢出是 abort，catch_unwind 接不住，只能看退出码。
    fn assert_child_process_succeeds(child_test: &str) {
        let exe = std::env::current_exe().unwrap();
        let name = format!("glyf::{child_test}");
        let output = std::process::Command::new(exe)
            .args([name.as_str(), "--exact", "--test-threads=1"])
            .env("QA_M1_CHILD", "1")
            .output()
            .expect("启动子进程");
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "子进程 {child_test} 以 {:?} 退出（栈溢出或 panic）：\n{stderr}\n{stdout}", output.status.code());
    }

    /// 2 → 自己；3 → 4 → 3；5 → 6 → … → 16 → 1（12 层嵌套）。
    fn cyclic_font() -> Vec<u8> {
        let mut glyphs = vec![
            tiny_font::GlyphDef::Simple { advance: 600, contours: vec![vec![(100, -200, true), (900, -200, true), (900, 800, true), (100, 800, true)]] },
            tiny_font::GlyphDef::Simple { advance: 500, contours: vec![square_contour()] },
            composite(vec![part(1)]),
            composite(vec![part(1)]),
            composite(vec![part(1)]),
        ];
        for _ in 5..17 {
            glyphs.push(composite(vec![part(1)]));
        }
        let mut bytes = build(glyphs, vec![(0x41, 1), (0x42, 2), (0x43, 3), (0x44, 4), (0x45, 5)]);
        bytes = replace_glyph(&bytes, 2, &composite_glyph(&[(XY, 2, [0; 4], false)]));
        bytes = replace_glyph(&bytes, 3, &composite_glyph(&[(XY, 4, [0; 4], false)]));
        bytes = replace_glyph(&bytes, 4, &composite_glyph(&[(XY, 3, [0; 4], false)]));
        for gid in 5u16..17 {
            let next = if gid == 16 { 1 } else { gid + 1 };
            bytes = replace_glyph(&bytes, gid, &composite_glyph(&[(XY, next, [0; 4], false)]));
        }
        bytes
    }

    #[test]
    fn self_referencing_composite_is_an_error_not_a_stack_overflow() {
        if std::env::var_os("QA_M1_CHILD").is_none() {
            assert_child_process_succeeds("self_referencing_composite_is_an_error_not_a_stack_overflow");
            return;
        }
        let font = TrueTypeFont::from_bytes(cyclic_font()).expect("字形 2 引用自己不影响加载");
        assert_eq!(font.advance("B", 100.0), 60.0, "量宽不触碰轮廓，照常工作");
        assert!(font.outline(2).is_err(), "自引用的复合字形应报错，而不是递归到栈溢出");
        let mut grid = Grid::new(100, 100);
        font.draw(&mut grid, "B", 0.0, 50.0, 20.0, BLACK);
        assert_eq!(grid.blits, 0);
    }

    #[test]
    fn mutually_referencing_composites_are_an_error_not_a_stack_overflow() {
        if std::env::var_os("QA_M1_CHILD").is_none() {
            assert_child_process_succeeds("mutually_referencing_composites_are_an_error_not_a_stack_overflow");
            return;
        }
        let font = TrueTypeFont::from_bytes(cyclic_font()).unwrap();
        for (gid, ch) in [(3u16, 'C'), (4, 'D')] {
            assert!(font.outline(gid).is_err(), "字形 {gid} 与另一字形互相引用，应报错");
            let mut grid = Grid::new(100, 100);
            font.draw(&mut grid, &ch.to_string(), 0.0, 50.0, 20.0, BLACK);
            assert_eq!(grid.blits, 0);
        }
    }

    #[test]
    fn nesting_deeper_than_max_depth_is_rejected_through_the_public_api() {
        // 文档与 `glyf::MAX_DEPTH` 的约定：嵌套超过 8 层即报错。字形 5 → 6 → … → 16 → 1 共 12 层复合。
        let font = TrueTypeFont::from_bytes(cyclic_font()).unwrap();
        let result = font.outline(5);
        assert!(result.is_err(), "12 层嵌套的复合字形应按深度上限报错，实际得到 {} 条轮廓", result.map(|o| o.contours.len()).unwrap_or(0));
    }

    #[test]
    fn two_by_two_matrix_and_offset_scaling() {
        // ■ (0..400)² 经 [a b; c d] = [0.5 0.25; 0 0.5]：x' = 0.5x，y' = 0.25x + 0.5y → 平行四边形 (0,0)(200,100)(200,300)(0,200)
        let data = composite_glyph(&[(XY | TWO_BY_TWO, 4, [f2(0.5), f2(0.25), 0, f2(0.5)], false)]);
        let font = TrueTypeFont::from_bytes(replace_glyph(&tiny(), 1, &data)).unwrap();
        let b = bbox(&font.outline(1).unwrap());
        for (got, want) in [(b.0, 0.0), (b.1, 0.0), (b.2, 200.0), (b.3, 300.0)] {
            assert!((got - want).abs() < 1e-3, "包围盒 {b:?}");
        }
        // 显式偏移 (400, 0) 默认随矩阵缩放 → (200, 100)
        let data = composite_glyph(&[(XY | TWO_BY_TWO | WORDS, 4, [f2(0.5), f2(0.25), 0, f2(0.5)], true)]);
        let font = TrueTypeFont::from_bytes(replace_glyph(&tiny(), 1, &data)).unwrap();
        let b = bbox(&font.outline(1).unwrap());
        assert_eq!((b.0, b.1, b.2, b.3), (200.0, 100.0, 400.0, 400.0), "偏移被缩放：{b:?}");
        // UNSCALED_COMPONENT_OFFSET：偏移不随矩阵缩放 → (400, 0)
        let data = composite_glyph(&[(XY | TWO_BY_TWO | UNSCALED_OFFSET | WORDS, 4, [f2(0.5), f2(0.25), 0, f2(0.5)], true)]);
        let font = TrueTypeFont::from_bytes(replace_glyph(&tiny(), 1, &data)).unwrap();
        let b = bbox(&font.outline(1).unwrap());
        assert_eq!((b.0, b.1, b.2, b.3), (400.0, 0.0, 600.0, 300.0), "偏移不缩放：{b:?}");
        // 只有 x/y 两个缩放系数（不等）的分支
        let data = composite_glyph(&[(XY | XY_SCALE, 4, [f2(2.0), f2(0.25), 0, 0], false)]);
        let font = TrueTypeFont::from_bytes(replace_glyph(&tiny(), 1, &data)).unwrap();
        let b = bbox(&font.outline(1).unwrap());
        assert!((b.0, b.1, b.3) == (0.0, 0.0, 100.0) && (b.2 - 800.0).abs() < 0.1, "{b:?}");
        // 单个缩放系数 0.5 + 两个部件（第二部件不用矩阵）
        let data = composite_glyph(&[(XY | 0x0008 | WORDS, 4, [f2(0.5), 0, 0, 0], true), (XY | WORDS, 4, [0; 4], true)]);
        let font = TrueTypeFont::from_bytes(replace_glyph(&tiny(), 1, &data)).unwrap();
        let outline = font.outline(1).unwrap();
        assert_eq!(outline.contours.len(), 2);
        assert_eq!(bbox(&outline), (200.0, 0.0, 800.0, 400.0), "第一个部件缩放 0.5 并随矩阵偏移到 (200,0)，第二个部件原样放在 (400,0)");
    }

    #[test]
    fn degenerate_transforms_do_not_panic() {
        for (name, matrix, expect_ink) in [("零缩放", [0i16; 4], false), ("负缩放", [f2(-1.0), 0, 0, f2(-1.0)], true), ("最大缩放", [0x7FFF, 0, 0, 0x7FFF], true), ("斜切", [0, 0x4000, 0x4000, 0], true)] {
            let data = composite_glyph(&[(XY | TWO_BY_TWO, 4, matrix, false)]);
            let font = TrueTypeFont::from_bytes(replace_glyph(&tiny(), 1, &data)).unwrap();
            let mut grid = Grid::new(400, 400);
            font.draw(&mut grid, "A", 200.0, 200.0, 20.0, BLACK);
            let mask = font.rasterize(1, 20.0, TextStyle::NORMAL).unwrap_or_else(|| panic!("{name}：光栅化不应失败"));
            assert_eq!(mask.is_empty(), !expect_ink, "{name}：{mask:?}");
            assert_eq!(grid.ink() > 0.0, expect_ink, "{name}：墨量 {}", grid.ink());
            // 负缩放 / 斜切只是把轮廓反向或变形，非零环绕照样填满同样的面积
            if matches!(name, "负缩放" | "斜切") {
                let normal = ink_of(&TrueTypeFont::from_bytes(tiny()).unwrap(), "■", 20.0, TextStyle::NORMAL).0;
                assert!((grid.ink() - normal).abs() < 1.0, "{name}：面积不变 {} vs {normal}", grid.ink());
            }
        }
        // 部件字形编号越界
        let data = composite_glyph(&[(XY, 200, [0; 4], false), (XY | 0x0008, 0xFFFF, [0x4000, 0, 0, 0], false)]);
        let font = TrueTypeFont::from_bytes(replace_glyph(&tiny(), 1, &data)).unwrap();
        assert!(font.outline(1).is_err());
        // 点匹配的索引越界：第一个部件是 ■（显式偏移），第二个部件用点匹配把 (p, q) 对上
        // `(参数是否为 u16, 复合点索引, 部件点索引)`：■ 只有 4 个点，拼好的部件也只有 4 个点
        for (words, p, q) in [(false, 50u16, 0u16), (false, 0, 99), (true, 0xFFFF, 0)] {
            let mut data = composite_glyph(&[(XY, 4, [0; 4], false)]);
            data.truncate(16);
            data[10..12].copy_from_slice(&(XY | 0x0020).to_be_bytes());
            let mut second = u16::from(words).to_be_bytes().to_vec();
            second.extend_from_slice(&4u16.to_be_bytes());
            if words {
                second.extend_from_slice(&p.to_be_bytes());
                second.extend_from_slice(&q.to_be_bytes());
            } else {
                second.extend_from_slice(&[p as u8, q as u8]);
            }
            data.extend(second);
            let font = TrueTypeFont::from_bytes(replace_glyph(&tiny(), 1, &data)).unwrap();
            assert!(font.outline(1).is_err(), "点匹配 ({p}, {q}) 越界应报错");
        }
        // 点匹配落在合法范围内：正常拼出两个方框
        let mut data = composite_glyph(&[(XY, 4, [0; 4], false)]);
        data.truncate(16);
        data[10..12].copy_from_slice(&(XY | 0x0020).to_be_bytes());
        data.extend_from_slice(&[0, 0, 0, 4, 2, 0]);
        let font = TrueTypeFont::from_bytes(replace_glyph(&tiny(), 1, &data)).unwrap();
        assert_eq!(font.outline(1).unwrap().contours.len(), 2);
    }

    #[test]
    fn malformed_simple_glyphs_are_errors() {
        let base = tiny();
        // 轮廓数大得离谱 / 指令长度超出 / 标志重复次数超出点数 / 坐标数据缺失 / 终点数组不递增 / 复合部件参数不全 / 点匹配索引越界
        let cases: Vec<Vec<u8>> = vec![
            vec![0x7F, 0xFF, 0, 0, 0, 0, 0, 0, 0, 0],
            vec![0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 3, 0xFF, 0xFF],
            vec![0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 3, 0, 0, 0x08, 0xFF, 0x00],
            vec![0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 20, 0, 0],
            vec![0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 3, 0, 1],
            vec![0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 3, 0, 6, 0, 0],
            vec![0xFF, 0xFF, 0, 0, 0, 0, 0, 0, 0, 0],
            vec![0xFF, 0xFF, 0, 0, 0, 0, 0, 0, 0, 0, 0x20, 0],
            vec![0xFF, 0xFF, 0, 0, 0, 0, 0, 0, 0, 0, 0x00, 0x00, 0, 4, 50, 0],
            vec![0xFF, 0xFF, 0, 0, 0, 0, 0, 0, 0, 0, 0x00, 0x01, 0, 4, 0xFF, 0xFF, 0, 0],
            vec![0xFF, 0xFF, 0, 0, 0, 0, 0, 0, 0, 0, 0x00, 0x22, 0, 4, 0, 0, 0x00, 0x02, 0, 200, 0, 0],
            vec![0xFF, 0xFF, 0, 0, 0, 0, 0, 0, 0, 0, 0x00, 0x00, 0, 200, 0, 0],
        ];
        for (i, data) in cases.iter().enumerate() {
            let font = TrueTypeFont::from_bytes(replace_glyph(&base, 1, data)).unwrap();
            assert!(font.outline(1).is_err(), "用例 {i} {data:?} 应报错");
            let mut grid = Grid::new(100, 100);
            font.draw(&mut grid, "A", 0.0, 50.0, 20.0, BLACK);
            assert_eq!(grid.blits, 0, "用例 {i}");
            assert_eq!(font.rasterize(1, 20.0, TextStyle::NORMAL), None, "用例 {i}");
        }
        // 只有一个点的轮廓、全部重合的轮廓：合法但没有面积
        for data in [
            vec![0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x01 | 0x10 | 0x20],
            // REPEAT 的计数是「额外重复次数」：0x31 一项 + 0x08 再重复 1 次 = 3 个点
            vec![0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0x31, 0x08, 0x01, 0x00, 0x00],
        ] {
            let font = TrueTypeFont::from_bytes(replace_glyph(&base, 1, &data)).unwrap();
            let outline = font.outline(1).unwrap();
            assert!(outline.contours.iter().all(|c| c.iter().all(|p| p.x == 0.0 && p.y == 0.0)));
            assert!(font.rasterize(1, 20.0, TextStyle::NORMAL).unwrap().is_empty());
            let mut grid = Grid::new(100, 100);
            font.draw(&mut grid, "A", 0.0, 50.0, 20.0, BLACK);
            assert_eq!(grid.blits, 0, "退化的字形没有面积，不画");
        }
    }

    #[test]
    fn empty_glyph_and_notdef() {
        let bytes = build(
            vec![
                tiny_font::GlyphDef::Simple { advance: 600, contours: vec![square_contour(), vec![(100, 100, true), (100, 300, true), (300, 300, true), (300, 100, true)]] },
                tiny_font::GlyphDef::Empty { advance: 700 },
            ],
            vec![(0x41, 1), (0x20, 2), (0x4E2D, 0)],
        );
        let font = TrueTypeFont::from_bytes(bytes).unwrap();
        assert_eq!(font.outline(1).unwrap(), Outline::default(), "空字形（loca 长度 0）");
        assert!(font.rasterize(1, 20.0, TextStyle::NORMAL).unwrap().is_empty());
        assert_eq!(font.advance("A", 100.0), 70.0, "空字形只有步进");
        let mut grid = Grid::new(100, 100);
        font.draw(&mut grid, "A", 0.0, 50.0, 20.0, BLACK);
        assert_eq!(grid.blits, 0);
        assert_eq!(font.advance("中", 100.0), 60.0, ".notdef 的步进");

        // 夹具的 .notdef：带孔的方框，边框实心、中心透明
        let font = TrueTypeFont::from_bytes(tiny()).unwrap();
        let mask = font.rasterize(0, 100.0, TextStyle::NORMAL).unwrap();
        assert_eq!((mask.width, mask.height, mask.left, mask.top), (80, 100, 10, -80), "{mask:?}");
        assert_eq!(mask.coverage(40, 50), 0, "孔的中心是透明的");
        assert_eq!(mask.coverage(5, 50), 255, "左边框");
        assert_eq!(mask.coverage(40, 5), 255, "上边框");
        assert_eq!(mask.coverage(0, 0), 255, "左上角");
        assert_eq!(mask.coverage(79, 99), 255, "右下角");
        let ink: f32 = mask.data.iter().map(|&v| f32::from(v) / 255.0).sum();
        assert!((ink - 3200.0).abs() < 1.0, "边框面积 80×100 − 60×80：{ink}");
        assert!(font.outline(8).is_err(), "字形编号越界");
        assert!(font.outline(u16::MAX).is_err());
    }
}

// =====================================================================
// cmap 与 hmtx
// =====================================================================

mod cmap {

    use super::*;

    fn be16(values: &[u16]) -> Vec<u8> {
        values.iter().flat_map(|v| v.to_be_bytes()).collect()
    }

    /// 格式 4：`(start, end, idDelta, idRangeOffset 字节数)`，`glyphs` 是紧跟在 idRangeOffset 数组之后的 glyphIdArray。
    fn format4(segments: &[(u16, u16, u16, u16)], glyphs: &[u16]) -> Vec<u8> {
        let n = segments.len();
        let mut sub = vec![4u16, 0, 0, (n * 2) as u16, 0, 0, 0];
        sub.extend(segments.iter().map(|s| s.1));
        sub.push(0);
        sub.extend(segments.iter().map(|s| s.0));
        sub.extend(segments.iter().map(|s| s.2));
        sub.extend(segments.iter().map(|s| s.3));
        sub.extend_from_slice(glyphs);
        let mut bytes = be16(&sub);
        let length = bytes.len() as u16;
        bytes[2..4].copy_from_slice(&length.to_be_bytes());
        bytes
    }

    /// 格式 12：`(start, end, 起始字形)`。
    fn format12(groups: &[(u32, u32, u32)]) -> Vec<u8> {
        let mut out = be16(&[12, 0]);
        out.extend_from_slice(&((16 + 12 * groups.len()) as u32).to_be_bytes());
        out.extend_from_slice(&0u32.to_be_bytes());
        out.extend_from_slice(&(groups.len() as u32).to_be_bytes());
        for g in groups {
            out.extend_from_slice(&g.0.to_be_bytes());
            out.extend_from_slice(&g.1.to_be_bytes());
            out.extend_from_slice(&g.2.to_be_bytes());
        }
        out
    }

    fn cmap_table(subtables: &[(u16, u16, Vec<u8>)]) -> Vec<u8> {
        let mut out = be16(&[0, subtables.len() as u16]);
        let mut offset = 4 + 8 * subtables.len();
        let mut body = Vec::new();
        for (platform, encoding, data) in subtables {
            out.extend_from_slice(&be16(&[*platform, *encoding]));
            out.extend_from_slice(&(offset as u32).to_be_bytes());
            offset += data.len();
            body.extend_from_slice(data);
        }
        out.extend(body);
        out
    }

    /// `idRangeOffset[i]` 指向 glyphIdArray 第 `k` 项时应有的字节数。
    fn range_offset(n: usize, i: usize, k: usize) -> u16 {
        ((n - i + k) * 2) as u16
    }

    #[test]
    fn format4_segment_boundaries_surrogates_and_last_codepoint() {
        let segs = [(0x41, 0x5A, (-0x40i16) as u16, 0), (0x61, 0x7A, (-0x60i16) as u16, 0), (0xFFFF, 0xFFFF, 1, 0)];
        let cmap = Cmap::parse(&cmap_table(&[(3, 1, format4(&segs, &[]))])).unwrap();
        assert_eq!(cmap.format(), 4);
        for (code, want) in [(0x40u32, 0u16), (0x41, 1), (0x42, 2), (0x5A, 26), (0x5B, 0), (0x60, 0), (0x61, 1), (0x7A, 26), (0x7B, 0), (0xD7FF, 0), (0xD800, 0), (0xDFFF, 0), (0xE000, 0), (0xFFFE, 0), (0xFFFF, 0), (0x1_0000, 0), (0x10_FFFF, 0), (0x110000, 0), (u32::MAX, 0)] {
            assert_eq!(cmap.lookup(code), want, "U+{code:04X}");
        }
        assert_eq!(cmap.glyph('A'), 1);
        assert_eq!(cmap.glyph('z'), 26);
        assert_eq!(cmap.glyph('中'), 0);
        assert_eq!(cmap.glyph('\u{10FFFF}'), 0);
    }

    #[test]
    fn format4_id_range_offset_path_and_wrapping_delta() {
        // 用 glyphIdArray 映射 A/B/C：A → 0（保持 0）、B → 6、C → 0；idDelta = 1 时 B → 7
        let segs = [(0x41, 0x43, 0, range_offset(2, 0, 0)), (0xFFFF, 0xFFFF, 1, 0)];
        let cmap = Cmap::parse(&cmap_table(&[(3, 1, format4(&segs, &[0, 6, 0]))])).unwrap();
        assert_eq!((cmap.glyph('A'), cmap.glyph('B'), cmap.glyph('C')), (0, 6, 0));
        let segs = [(0x41, 0x43, 1, range_offset(2, 0, 0)), (0xFFFF, 0xFFFF, 1, 0)];
        let cmap = Cmap::parse(&cmap_table(&[(3, 1, format4(&segs, &[0, 6, 0]))])).unwrap();
        assert_eq!((cmap.glyph('A'), cmap.glyph('B')), (0, 7), "字形为 0 时不加 idDelta");
        // idDelta 回绕：0x41 + (-65) = 0，0x41 + (-64) = 1，0x41 + 0x7FFF 超出 u16 也回绕
        for (delta, want) in [((-65i16) as u16, 0u16), ((-64i16) as u16, 1), (0x7FFF, (0x41u16).wrapping_add(0x7FFF))] {
            let segs = [(0x41, 0x41, delta, 0), (0xFFFF, 0xFFFF, 1, 0)];
            assert_eq!(Cmap::parse(&cmap_table(&[(3, 1, format4(&segs, &[]))])).unwrap().glyph('A'), want);
        }
        // idRangeOffset 指到表外：读不到就是 0，不 panic
        let segs = [(0x41, 0x43, 0, 0x7FFF), (0xFFFF, 0xFFFF, 1, 0)];
        let cmap = Cmap::parse(&cmap_table(&[(3, 1, format4(&segs, &[0, 6]))])).unwrap();
        assert_eq!((cmap.glyph('A'), cmap.glyph('B'), cmap.glyph('C')), (0, 0, 0));
    }

    #[test]
    fn format12_bmp_and_non_bmp_codepoints() {
        let groups = [(0x41u32, 0x5Au32, 1u32), (0x4E2D, 0x4E2E, 100), (0x1_F600, 0x1_F64F, 1000), (0x10_FFFF, 0x10_FFFF, 5)];
        let cmap = Cmap::parse(&cmap_table(&[(3, 10, format12(&groups))])).unwrap();
        assert_eq!(cmap.format(), 12);
        for (code, want) in [(0x40u32, 0u16), (0x41, 1), (0x5A, 26), (0x5B, 0), (0x4E2C, 0), (0x4E2D, 100), (0x4E2E, 101), (0x4E2F, 0), (0x1_F5FF, 0), (0x1_F600, 1000), (0x1_F64F, 1079), (0x1_F650, 0), (0x10_FFFE, 0), (0x10_FFFF, 5), (0x110000, 0), (u32::MAX, 0)] {
            assert_eq!(cmap.lookup(code), want, "U+{code:04X}");
        }
        assert_eq!(cmap.glyph('中'), 100);
        assert_eq!(cmap.glyph('😀'), 1000);
        assert_eq!(cmap.glyph('\u{10FFFF}'), 5);
        // 组内字形编号超出 u16：回退 0
        let groups = [(0x41u32, 0x5Au32, 0xFFF0u32)];
        let cmap = Cmap::parse(&cmap_table(&[(3, 10, format12(&groups))])).unwrap();
        assert_eq!((cmap.lookup(0x41), cmap.lookup(0x50), cmap.lookup(0x51), cmap.lookup(0x5A)), (0xFFF0, 0xFFFF, 0, 0));
    }

    #[test]
    fn malformed_cmap_tables_are_errors() {
        let good4 = format4(&[(0x41, 0x41, 0, 0), (0xFFFF, 0xFFFF, 1, 0)], &[]);
        let good12 = format12(&[(0x41, 0x5A, 1)]);
        // 头都不全 / 版本不对 / 记录数与数据不符
        for bytes in [vec![], vec![0], vec![0, 0, 0, 1], vec![0, 1, 0, 0, 0, 0], vec![0, 0, 0, 2, 0, 3, 0, 1, 0, 0, 0, 12], vec![0, 0, 0, 1, 0, 3, 0, 1, 0, 0, 0, 99]] {
            assert!(Cmap::parse(&bytes).is_err(), "{bytes:?}");
        }
        // 子表偏移指向表外 / 平台不认识 / 没有格式 4/12 → Unsupported
        assert!(matches!(Cmap::parse(&[0, 0, 0, 1, 0, 3, 0, 1, 0, 0, 0x7F, 0xFF, 0, 4]), Err(FontError::Unsupported(_))));
        assert!(matches!(Cmap::parse(&[0, 0, 0, 1, 1, 0, 0, 0, 0, 0, 0, 12, 0, 4]), Err(FontError::Unsupported(_))));
        assert!(matches!(Cmap::parse(&[0, 0, 0, 1, 0, 3, 0, 1, 0, 0, 0, 12, 0, 6]), Err(FontError::Unsupported(_))), "格式 6 不支持");
        // 格式 4：segCountX2 为 0 / 奇数 / 与长度矛盾 / 声明长度超出表
        let mut m = good4.clone();
        m[6..8].copy_from_slice(&0u16.to_be_bytes());
        assert!(Cmap::parse(&cmap_table(&[(3, 1, m)])).is_err(), "segCountX2 = 0");
        let mut m = good4.clone();
        m[6..8].copy_from_slice(&3u16.to_be_bytes());
        assert!(Cmap::parse(&cmap_table(&[(3, 1, m)])).is_err(), "segCountX2 为奇数");
        let mut m = good4.clone();
        m[2..4].copy_from_slice(&0xFFFFu16.to_be_bytes());
        assert!(Cmap::parse(&cmap_table(&[(3, 1, m)])).is_err(), "length 超出表");
        let mut m = good4.clone();
        m[6..8].copy_from_slice(&40u16.to_be_bytes());
        assert!(Cmap::parse(&cmap_table(&[(3, 1, m)])).is_err(), "segCount 超出表");
        // 格式 12：length / numGroups 超出表
        let mut m = good12.clone();
        m[4..8].copy_from_slice(&0xFFFF_FFFFu32.to_be_bytes());
        assert!(Cmap::parse(&cmap_table(&[(3, 10, m)])).is_err());
        let mut m = good12.clone();
        m[12..16].copy_from_slice(&100u32.to_be_bytes());
        assert!(Cmap::parse(&cmap_table(&[(3, 10, m)])).is_err());
        // 评分最高的子表坏了：整个字体被拒绝，不回退到次优子表（记录既定行为）
        let mut broken = good12.clone();
        broken[12..16].copy_from_slice(&100u32.to_be_bytes());
        assert!(Cmap::parse(&cmap_table(&[(0, 3, good4), (3, 10, broken)])).is_err());
    }

    #[test]
    fn format12_font_end_to_end() {
        // 把夹具的 cmap 换成格式 12，让 😀（非 BMP）与 中（BMP）都映射到字形 4（■）
        let sub = format12(&[(0x41, 0x41, 1), (0x56, 0x56, 2), (0x4E2D, 0x4E2D, 4), (0x1_F600, 0x1_F600, 4)]);
        let font = TrueTypeFont::from_bytes(replace_cmap(&tiny(), &cmap_table(&[(3, 10, sub)]))).unwrap();
        assert_eq!(font.cmap_format(), 12);
        assert_eq!((font.glyph_index('A'), font.glyph_index('V')), (1, 2));
        assert_eq!(font.glyph_index('中'), 4);
        assert_eq!(font.glyph_index('😀'), 4);
        assert_eq!(font.glyph_index('\u{10FFFF}'), 0);
        let mut grid = Grid::new(100, 100);
        font.draw(&mut grid, "中😀", 0.0, 50.0, 20.0, BLACK);
        assert_eq!(grid.blits, 2, "BMP 与非 BMP 字符都画出方框");
        assert!((grid.ink() - 128.0).abs() < 1.0, "两个 8×8 的实心方框：{}", grid.ink());
    }

    #[test]
    fn glyph_ids_beyond_num_glyphs_are_harmless() {
        let bytes = build(
            vec![
                tiny_font::GlyphDef::Simple { advance: 600, contours: vec![square_contour(), vec![(100, 100, true), (100, 300, true), (300, 300, true), (300, 100, true)]] },
                tiny_font::GlyphDef::Simple { advance: 600, contours: vec![square_contour()] },
                tiny_font::GlyphDef::Empty { advance: 300 },
            ],
            vec![(0x41, 1), (0x42, 200), (0x43, 0xFFFF)],
        );
        let font = TrueTypeFont::from_bytes(bytes).unwrap();
        assert_eq!(font.glyph_index('B'), 200, "cmap 原样给出越界的字形编号");
        assert_eq!(font.advance_units(200), 0);
        assert!(font.outline(200).is_err());
        assert_eq!(font.advance("A", 100.0), 60.0);
        assert_eq!(font.advance("ABC", 100.0), 60.0, "越界字形按 0 步进，不 panic");
        let mut grid = Grid::new(100, 100);
        font.draw(&mut grid, "ABC", 0.0, 50.0, 20.0, BLACK);
        assert_eq!(grid.blits, 1, "只有 'A' 画得出来");
        assert!((grid.ink() - 64.0).abs() < 1.0);
    }

    #[test]
    fn hmtx_glyphs_after_number_of_h_metrics_reuse_the_last_advance() {
        let mut bytes = tiny();
        let hhea = table_offset(&bytes, b"hhea");
        put_u16(&mut bytes, hhea + 34, 2);
        let font = TrueTypeFont::from_bytes(bytes).unwrap();
        assert_eq!((font.advance_units(0), font.advance_units(1)), (600, 1000));
        for g in 2..8 {
            assert_eq!(font.advance_units(g), 1000, "字形 {g} 沿用最后一项的步进");
        }
        assert_eq!(font.advance("a", 1000.0), 1000.0, "原来是 250");
        assert_eq!(font.advance_units(8), 0, "越界字形为 0");
        assert_eq!(hmtx_advance(&[0x01, 0x90, 0, 0], 1, 5), 400);
        assert_eq!(hmtx_advance(&[], 1, 0), 0);
        assert_eq!(hmtx_advance(&[0x01, 0x90, 0, 0, 0x02, 0x00], 2, 1), 0x0200);
    }

    #[test]
    fn kerning_applies_to_adjacent_pairs_only() {
        let font = TrueTypeFont::from_bytes(tiny()).unwrap();
        assert_ne!(font.advance("AV", 1000.0), font.advance("VA", 1000.0), "AV 与 VA 的字距不同");
        assert_eq!(font.advance("AV", 1000.0), 1850.0);
        assert_eq!(font.advance("VA", 1000.0), 2000.0);
        assert_eq!(font.advance("AVA", 1000.0), 2850.0);
        assert_eq!(font.advance("AAV", 1000.0), 2850.0, "只有相邻的 A V 被调整");
        assert_eq!(font.advance("A V", 1000.0), 2600.0, "隔着一个字符（这里是 .notdef）不调整");
        assert_eq!(font.advance("A\r\nV", 1000.0), 3200.0, "隔着一个字符（这里是 .notdef）不调整");
        let shaped: Vec<f32> = font.shape("AVAV", 1000.0).iter().map(|g| g.advance).collect();
        assert_eq!(shaped, [850.0, 1000.0, 850.0, 1000.0]);
        assert!((font.advance("AVAV", 1000.0) - shaped.iter().sum::<f32>()).abs() < 1e-6, "步进与整形结果一致");
        // 多个子表相加、逆向的 VA 不调整
        let mut table = Vec::new();
        table.extend_from_slice(&[0, 0, 0, 2]);
        for _ in 0..2 {
            table.extend_from_slice(&[0, 0, 0, 20, 0x00, 0x01, 0, 1, 0, 6, 0, 0, 0, 0]);
            table.extend_from_slice(&[0, 1, 0, 2, 0xFF, 0x6A]);
        }
        let kern = zl_text::KernTable::parse(&table).unwrap();
        assert_eq!(kern.adjust(1, 2), -300, "两张子表的值相加");
        assert_eq!(kern.adjust(2, 1), 0);
        // kern 表损坏：当作没有字距，字体照常加载
        let mut bytes = tiny();
        let (offset, len) = (table_offset(&bytes, b"kern"), table_len(&bytes, b"kern"));
        bytes[offset..offset + len].fill(0xFF);
        let font = TrueTypeFont::from_bytes(bytes).unwrap();
        assert_eq!(font.advance("AV", 1000.0), 2000.0);
    }
}

// =====================================================================
// 光栅化
// =====================================================================

mod raster {

    use super::*;
    use zl_text::{Mask, dilate_h};

    fn square(x0: f32, y0: f32, x1: f32, y1: f32) -> Vec<(f32, f32)> {
        vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)]
    }

    fn total(mask: &Mask) -> f32 {
        mask.data.iter().map(|&v| f32::from(v) / 255.0).sum()
    }

    #[test]
    fn fifty_percent_coverage_is_128_in_both_axes_and_on_diagonals() {
        for path in [square(0.0, 0.0, 0.5, 1.0), square(0.5, 0.0, 1.0, 1.0), square(0.0, 0.0, 1.0, 0.5), square(0.0, 0.5, 1.0, 1.0), square(0.25, 0.0, 0.75, 1.0), square(0.0, 0.25, 1.0, 0.75)] {
            let mask = fill_path(&[path]).unwrap();
            assert_eq!((mask.width, mask.height), (1, 1));
            assert_eq!(mask.data[0], 128, "{mask:?}");
        }
        // 对角线把单位像素分成两半：4 个采样行的覆盖长度 0.125/0.375/0.625/0.875 平均正好一半
        let tri = vec![(0.0, 0.0), (1.0, 0.0), (1.0, 1.0)];
        assert_eq!(fill_path(&[tri]).unwrap().data, [128]);
        // 平移 1000 像素后结果相同（不依赖原点附近的浮点精度）
        let mask = fill_path(&[square(1000.5, 1000.0, 1001.0, 1001.0)]).unwrap();
        assert_eq!((mask.left, mask.top, mask.data[0]), (1000, 1000, 128));
    }

    #[test]
    fn zero_area_and_degenerate_paths_yield_empty_masks() {
        for path in [
            vec![],
            vec![vec![(0.0, 0.0)]],
            vec![vec![(0.0, 0.0), (1.0, 0.0)]],
            vec![vec![(0.0, 0.0), (1.0, 0.0), (2.0, 0.0)]],                // 共线
            vec![vec![(3.0, 3.0), (3.0, 3.0), (3.0, 3.0)]],                // 重合点
            vec![vec![(0.0, 5.0), (10.0, 5.0), (10.0, 5.0), (0.0, 5.0)]], // 零高
            vec![vec![(0.0, 0.0), (0.0, 0.0), (1.0, 1.0)]],                // 两点重合
            vec![square(2.0, 2.0, 2.0, 2.0)],
            vec![square(0.0, 0.0, 0.0, 5.0)], // 零宽
        ] {
            // 零宽 / 零高的路径返回 None 而不是空掩码（与文档「退化时返回空掩码」略有出入，绘制结果相同）
            let mask = fill_path(&path).unwrap_or_else(Mask::empty);
            assert!(mask.is_empty() || total(&mask) == 0.0, "{path:?} → {mask:?}");
        }
    }

    #[test]
    fn single_pixel_high_and_wide_paths() {
        let mask = fill_path(&[square(0.0, 0.0, 3.0, 1.0)]).unwrap();
        assert_eq!((mask.width, mask.height, mask.data.as_slice()), (3, 1, [255, 255, 255].as_slice()));
        let mask = fill_path(&[square(0.0, 0.0, 1.0, 3.0)]).unwrap();
        assert_eq!((mask.width, mask.height), (1, 3));
        assert_eq!(mask.data, [255, 255, 255]);
        // 0.25 像素高：4 个采样行命中 1 个 → 64
        let mask = fill_path(&[square(0.0, 0.0, 4.0, 0.25)]).unwrap();
        assert_eq!(mask.data, [64, 64, 64, 64]);
        // 比 1/4 像素还细、又正好落在采样行之间的横线：有外接框但覆盖为 0（记录既定行为：竖向 4 级采样）
        let mask = fill_path(&[square(0.0, 0.0, 4.0, 0.1)]).unwrap();
        assert_eq!((mask.width, mask.height), (4, 1));
        assert_eq!(total(&mask), 0.0);
        // 0.3 像素高只命中 1 个采样行 → 按 0.25 计（竖直方向 4 级量化的既定行为）
        let mask = fill_path(&[square(0.0, 0.0, 4.0, 0.3)]).unwrap();
        assert_eq!(mask.data, [64, 64, 64, 64]);
    }

    #[test]
    fn winding_direction_does_not_matter_for_nonzero_fill() {
        let cw = fill_path(&[square(0.0, 0.0, 4.0, 3.0)]).unwrap();
        let ccw = fill_path(&[square(0.0, 0.0, 4.0, 3.0).into_iter().rev().collect()]).unwrap();
        assert_eq!(cw, ccw);
        assert!(cw.data.iter().all(|&v| v == 255));
        // 带孔：外圈顺时针、内圈逆时针；整体反过来方向也一样
        let hole = [square(0.0, 0.0, 3.0, 3.0), square(1.0, 1.0, 2.0, 2.0).into_iter().rev().collect()];
        let hole_rev = [square(0.0, 0.0, 3.0, 3.0).into_iter().rev().collect(), square(1.0, 1.0, 2.0, 2.0)];
        let a = fill_path(&[hole[0].clone(), hole[1].clone()]).unwrap();
        let b = fill_path(&[hole_rev[0].clone(), hole_rev[1].clone()]).unwrap();
        assert_eq!(a, b);
        assert_eq!(a.data, [255, 255, 255, 255, 0, 255, 255, 255, 255]);
        // 同向嵌套：非零规则下不挖洞
        let same = [square(0.0, 0.0, 3.0, 3.0), square(1.0, 1.0, 2.0, 2.0)];
        assert!(fill_path(&[same[0].clone(), same[1].clone()]).unwrap().data.iter().all(|&v| v == 255));
        // 孔在轮廓列表里排在外圈之前：顺序无关
        let reordered = [hole[1].clone(), hole[0].clone()];
        assert_eq!(fill_path(&[reordered[0].clone(), reordered[1].clone()]).unwrap(), a);
    }

    #[test]
    fn overlapping_shapes_are_not_double_blended() {
        let path = [square(0.0, 0.0, 2.0, 2.0), square(1.0, 1.0, 3.0, 3.0)];
        let mask = fill_path(&[path[0].clone(), path[1].clone()]).unwrap();
        assert_eq!((mask.width, mask.height), (3, 3));
        assert_eq!(mask.data, [255, 255, 0, 255, 255, 255, 0, 255, 255]);
        assert_eq!(total(&mask), 7.0);
    }

    #[test]
    fn self_intersecting_bowtie_fills_both_lobes_only() {
        // A(0,0) → B(4,4) → C(4,0) → D(0,4)：左右两瓣绕数相反（各 ±1），上下两个三角形绕数为 0
        let bowtie = vec![(0.0, 0.0), (4.0, 4.0), (4.0, 0.0), (0.0, 4.0)];
        let mask = fill_path(std::slice::from_ref(&bowtie)).unwrap();
        assert_eq!((mask.width, mask.height), (4, 4));
        assert!((total(&mask) - 8.0).abs() < 0.05, "两瓣面积各 4：{}", total(&mask));
        assert_eq!((mask.coverage(1, 0), mask.coverage(2, 0)), (0, 0), "底部三角形不填");
        assert_eq!((mask.coverage(1, 3), mask.coverage(2, 3)), (0, 0), "顶部三角形不填");
        assert_eq!((mask.coverage(0, 3), mask.coverage(3, 0)), (128, 128), "上下两个角被对角线平分");
        assert_eq!((mask.coverage(0, 1), mask.coverage(0, 2)), (255, 255), "左瓣");
        assert_eq!((mask.coverage(3, 1), mask.coverage(3, 2)), (255, 255), "右瓣");
        for (x, y) in [(0, 0), (3, 3), (2, 1), (1, 2), (1, 1), (2, 2)] {
            assert_eq!(mask.coverage(x, y), 128, "({x},{y}) 被对角线平分");
        }
        // 与转置后的路径结果互为转置（x/y 对称）
        let transposed = fill_path(&[bowtie.iter().map(|&(x, y)| (y, x)).collect()]).unwrap();
        for y in 0..4 {
            for x in 0..4 {
                assert_eq!(mask.coverage(x, y), transposed.coverage(y, x));
            }
        }
    }

    #[test]
    fn negative_and_fractional_coordinates() {
        let mask = fill_path(&[square(-2.5, -2.5, -0.5, -0.5)]).unwrap();
        assert_eq!((mask.left, mask.top, mask.width, mask.height), (-3, -3, 3, 3));
        // coverage() 的参数是相对掩码左上角的列/行，不是绝对像素坐标
        assert_eq!((mask.coverage(0, 0), mask.coverage(2, 2), mask.coverage(1, 1)), (64, 64, 255));
        assert_eq!(mask.data, [64, 128, 64, 128, 255, 128, 64, 128, 64]);
        let mask = fill_path(&[square(0.5, 0.25, 1.5, 1.25)]).unwrap();
        assert_eq!((mask.left, mask.top, mask.width, mask.height), (0, 0, 2, 2));
        assert_eq!((mask.coverage(0, 0), mask.coverage(1, 0), mask.coverage(0, 1), mask.coverage(1, 1)), (96, 96, 32, 32));
        // 全在原点左上方
        let mask = fill_path(&[square(-10.0, -10.0, -7.0, -9.0)]).unwrap();
        assert_eq!((mask.left, mask.top, mask.width, mask.height, mask.data.as_slice()), (-10, -10, 3, 1, [255, 255, 255].as_slice()));
    }

    #[test]
    fn non_finite_and_oversized_inputs_are_rejected_not_panics() {
        assert!(fill_path(&[vec![(0.0, 0.0), (f32::NAN, 1.0), (1.0, 1.0)]]).is_none());
        assert!(fill_path(&[vec![(0.0, 0.0), (1.0, f32::INFINITY), (1.0, 1.0)]]).is_none());
        assert!(fill_path(&[vec![(0.0, 0.0), (f32::NEG_INFINITY, 1.0), (1.0, 1.0)]]).is_none());
        assert!(fill_path(&[square(0.0, 0.0, 1e9, 1.0)]).is_none());
        assert!(fill_path(&[square(-1e9, -1e9, 1e9, 1e9)]).is_none());
        assert!(fill_path(&[square(0.0, 0.0, f32::MAX, 1.0)]).is_none());
        assert!(fill_path(&[square(0.0, 0.0, f32::MAX, f32::MAX)]).is_none());
        assert!(fill_path(&[square(0.0, 0.0, 4096.0, 4096.0)]).is_none(), "超过总像素上限");
        assert!(fill_path(&[square(0.0, 0.0, 4097.0, 1.0)]).is_none(), "单边超过上限");
        assert!(fill_path(&[square(0.0, 0.0, 4095.0, 1.0)]).is_some());
    }

    #[test]
    fn dilation_edges() {
        let mask = Mask { width: 2, height: 1, left: 0, top: 0, data: vec![255, 128] };
        assert_eq!(dilate_h(&mask, f32::NAN), mask);
        assert_eq!(dilate_h(&mask, -1.0), mask);
        assert_eq!(dilate_h(&mask, 0.0), mask);
        // 12px 字号的膨胀量正好 0.5：两侧各扩 0.5 像素
        // 像素值当作像素中心上的采样、按线性插值取窗口内最大值：中间那个 128 的边缘被插值放大（记录既定行为）
        let half = dilate_h(&mask, 0.5);
        assert_eq!((half.data[0], half.data[1], half.data[3]), (128, 255, 64));
        assert!((128..=255).contains(&half.data[2]), "{half:?}");
        assert_eq!((dilate_h(&mask, 0.5).width, dilate_h(&mask, 0.5).left), (4, -1));
        let wide = dilate_h(&mask, 2.5);
        assert_eq!((wide.width, wide.left, wide.height), (8, -3, 1));
        assert!(wide.data.iter().all(|&v| v > 0));
        let mut huge = mask.clone();
        huge.width = 4096;
        huge.data = vec![255; 4096];
        let wide = dilate_h(&huge, 1.0);
        assert_eq!((wide.width, wide.left), (4098, -1));
        assert!(wide.data.iter().all(|&v| v == 255));
    }
}

// =====================================================================
// TextEngine trait 兼容性、合成加粗、绘制健壮性
// =====================================================================

mod engine {

    use super::*;

    /// 只实现三个老方法的最小引擎：新方法必须都有默认实现，否则这里编译不过。
    struct Minimal;

    impl TextEngine for Minimal {
        fn metrics(&self, font_size: f32) -> zl_text::FontMetrics {
            zl_text::FontMetrics { ascent: font_size, descent: 0.0, line_gap: 0.0 }
        }
        fn advance(&self, text: &str, font_size: f32) -> f32 {
            text.chars().count() as f32 * font_size
        }
        fn draw(&self, sink: &mut dyn PixelSink, text: &str, x: f32, baseline: f32, font_size: f32, color: Color) {
            for (i, _) in text.chars().enumerate() {
                sink.fill_rect(x + i as f32 * font_size, baseline - font_size, font_size, font_size, color);
            }
        }
    }

    #[test]
    fn old_implementations_keep_compiling_and_defaults_delegate() {
        let minimal = Minimal;
        let engine: &dyn TextEngine = &minimal;
        let mut grid = Grid::new(40, 40);
        engine.draw_styled(&mut grid, "ab", 0.0, 20.0, 10.0, BLACK, TextStyle::BOLD);
        assert_eq!(grid.rects, 2, "默认 draw_styled 直接转给 draw");
        assert!((grid.ink() - 200.0).abs() < 1e-3);
        let shaped = engine.shape("a中", 10.0);
        assert_eq!(shaped.len(), 2);
        assert_eq!((shaped[1].cluster, shaped[1].ch), (1, '中'));
        assert!(shaped.iter().all(|g| g.glyph.is_none()));
        assert_eq!(shaped.iter().map(|g| g.advance).sum::<f32>(), engine.advance("a中", 10.0));
        assert_eq!(engine.metrics(10.0).normal_line_height(), 10.0);
    }

    #[test]
    fn both_engines_work_as_trait_objects_and_across_threads() {
        let engines: Vec<Box<dyn TextEngine>> = vec![Box::new(TrueTypeFont::from_bytes(tiny()).unwrap()), Box::new(BitmapFont)];
        for engine in &engines {
            let mut grid = Grid::new(200, 100);
            engine.draw_styled(&mut grid, "AV 中", 0.0, 50.0, 20.0, BLACK, TextStyle::NORMAL);
            assert!(grid.ink() > 0.0);
            assert!(engine.advance("AV 中", 20.0) > 0.0);
            assert_eq!(engine.shape("AV 中", 20.0).len(), 4);
            assert!(engine.metrics(20.0).ascent > 0.0);
        }
        let shared: zl_text::SharedTextEngine = Arc::new(TrueTypeFont::from_bytes(tiny()).unwrap());
        let bitmap: Arc<dyn TextEngine + Send + Sync> = Arc::new(BitmapFont);
        let handles: Vec<std::thread::JoinHandle<f32>> = [shared, bitmap]
            .into_iter()
            .map(|engine| std::thread::spawn(move || engine.advance("AV", 12.0) + engine.metrics(12.0).ascent))
            .collect();
        for handle in handles {
            handle.join().unwrap();
        }
    }

    #[test]
    fn synthetic_bold_adds_ink_without_changing_advance() {
        let font = TrueTypeFont::from_bytes(tiny()).unwrap();
        for text in ["A", "■", "AV", "Äbd", "A 中"] {
            let (normal, n_blits) = ink_of(&font, text, 20.0, TextStyle::NORMAL);
            let (bold, b_blits) = ink_of(&font, text, 20.0, TextStyle::BOLD);
            assert!(bold > normal * 1.05, "{text}：加粗后墨量应增加，{bold} vs {normal}");
            assert!(bold < normal * 2.0, "{text}：膨胀量是每 em 1/24，不应翻倍：{bold} vs {normal}");
            assert_eq!(n_blits, b_blits);
            // 既定行为：advance 没有样式参数，合成加粗只做水平膨胀、不改步进，所以加粗文本不会更宽
            assert!((font.shape(text, 20.0).iter().map(|g| g.advance).sum::<f32>() - font.advance(text, 20.0)).abs() < 1e-6);
        }
        // 600 是分界：599 不加粗，600 加粗
        let (w599, _) = ink_of(&font, "A", 20.0, TextStyle { weight: 599 });
        let (w400, _) = ink_of(&font, "A", 20.0, TextStyle::NORMAL);
        let (w600, _) = ink_of(&font, "A", 20.0, TextStyle { weight: 600 });
        assert_eq!(w599, w400);
        assert!(w600 > w400);
        // 点阵字体的默认 draw_styled 忽略样式
        let mut a = Grid::new(100, 100);
        let mut b = Grid::new(100, 100);
        BitmapFont.draw_styled(&mut a, "AV", 0.0, 50.0, 20.0, BLACK, TextStyle::NORMAL);
        BitmapFont.draw_styled(&mut b, "AV", 0.0, 50.0, 20.0, BLACK, TextStyle::BOLD);
        assert_eq!(a.ink(), b.ink());
        // 通过 trait 对象调用加粗：走 TrueTypeFont 的覆盖实现
        let engine: &dyn TextEngine = &font;
        let mut grid = Grid::new(400, 200);
        engine.draw_styled(&mut grid, "AV", 20.0, 150.0, 20.0, BLACK, TextStyle::BOLD);
        assert!(grid.ink() > ink_of(&font, "AV", 20.0, TextStyle::NORMAL).0);
        // 老接口 draw 等价于常规字重
        let mut grid = Grid::new(400, 200);
        engine.draw(&mut grid, "AV", 20.0, 150.0, 20.0, BLACK);
        assert_eq!(grid.ink(), ink_of(&font, "AV", 20.0, TextStyle::NORMAL).0);
    }

    #[test]
    fn drawing_with_absurd_parameters_is_a_no_op() {
        let font = TrueTypeFont::from_bytes(tiny()).unwrap();
        let mut grid = Grid::new(300, 300);
        for (x, baseline, size) in [
            (f32::NAN, 10.0, 10.0),
            (0.0, f32::NAN, 10.0),
            (0.0, 10.0, f32::NAN),
            (f32::INFINITY, 10.0, 10.0),
            (0.0, f32::NEG_INFINITY, 10.0),
            (0.0, 10.0, f32::INFINITY),
            (0.0, 10.0, f32::NEG_INFINITY),
            (0.0, 10.0, 0.0),
            (0.0, 10.0, -5.0),
            (0.0, 10.0, 1e-9),
            (0.0, 10.0, 1e9),
            (1e8, 10.0, 10.0),
            (0.0, 1e8, 10.0),
        ] {
            font.draw(&mut grid, "AV■ 中", x, baseline, size, BLACK);
            font.draw_styled(&mut grid, "AV■ 中", x, baseline, size, BLACK, TextStyle::BOLD);
            let _ = font.advance("AV", size);
            let _ = font.shape("AV", size);
            let _ = font.metrics(size);
        }
        assert_eq!(grid.ink(), 0.0, "退化字号、非有限坐标、超出 1e7 的一律不画");
        // 1e6 以内的大坐标：会尝试绘制，画布外被裁掉
        for x in [1e6, -1e6] {
            let mut grid = Grid::new(300, 300);
            font.draw(&mut grid, "A", x, 150.0, 20.0, BLACK);
            assert_eq!(grid.ink(), 0.0);
        }
        assert_eq!(font.rasterize(0, f32::NAN, TextStyle::NORMAL), None);
        assert_eq!(font.rasterize(0, f32::INFINITY, TextStyle::NORMAL), None);
        assert_eq!(font.rasterize(0, 0.0, TextStyle::NORMAL), None);
        assert!(font.rasterize(u16::MAX, 20.0, TextStyle::NORMAL).is_none());
        let metrics = font.metrics(0.0);
        assert_eq!((metrics.ascent, metrics.descent, metrics.line_gap), (0.0, 0.0, 0.0));
        assert_eq!(font.advance("", 20.0), 0.0);
        assert!(font.shape("", 20.0).is_empty());
    }

    #[test]
    fn whitespace_draws_nothing_and_missing_glyphs_draw_notdef() {
        let font = TrueTypeFont::from_bytes(tiny()).unwrap();
        for text in ["", " ", "\t\n\r", "\u{85}\u{A0}\u{3000}"] {
            let mut grid = Grid::new(300, 300);
            font.draw(&mut grid, text, 0.0, 150.0, 20.0, BLACK);
            assert_eq!(grid.blits, 0, "{text:?} 是空白");
        }
        for text in ["中", "\0\u{7F}", "😀"] {
            let mut grid = Grid::new(300, 300);
            font.draw(&mut grid, text, 0.0, 150.0, 20.0, BLACK);
            assert_eq!(grid.blits, text.chars().count(), "{text:?} 每个缺字画一个 .notdef");
        }
    }

    #[test]
    fn drawing_at_every_subpixel_position_and_size() {
        let font = TrueTypeFont::from_bytes(tiny()).unwrap();
        let mut reference_ink = Vec::new();
        for size in [5.0f32, 7.5, 12.0, 16.0, 33.0, 100.0] {
            let mut reference = Grid::new(800, 400);
            font.draw(&mut reference, "AVÄbd 中■", 0.0, 300.0, size, BLACK);
            reference_ink.push((size, reference.ink()));
            for step in 0..8 {
                let offset = step as f32 * 0.125;
                let mut grid = Grid::new(800, 400);
                font.draw(&mut grid, "AVÄbd 中■", offset, 300.0 + offset, size, BLACK);
                assert!(grid.ink() > 0.0);
                // 同一串字在不同子像素位置的墨量应当接近（只是平移）
                assert!((grid.ink() - reference.ink()).abs() < reference.ink() * 0.08 + 1.0, "字号 {size} 偏移 {offset}：{} vs {}", grid.ink(), reference.ink());
            }
        }
        assert!(reference_ink.windows(2).all(|w| w[1].1 > w[0].1), "字号越大墨量越多：{reference_ink:?}");
        let cached = font.cached_masks();
        assert!(cached > 100 && cached <= 8192, "不同字号与子像素位置各自缓存：{cached}");
    }

    #[test]
    fn mask_cache_is_bounded() {
        let font = TrueTypeFont::from_bytes(tiny()).unwrap();
        for i in 0..8300u32 {
            assert!(font.rasterize(4, 1.0 + i as f32 * 0.01, TextStyle::NORMAL).is_some());
        }
        let cached = font.cached_masks();
        assert!(cached > 0 && cached <= 8192, "缓存超过 8192 条后整体清空：{cached}");
        assert!(font.rasterize(4, 20.0, TextStyle::NORMAL).is_some(), "清空后仍能继续光栅化");
    }

    #[test]
    fn draw_and_advance_agree_for_every_glyph() {
        let font = TrueTypeFont::from_bytes(tiny()).unwrap();
        // 绘制位置 = 前面字形的步进之和：对每个字符单独画，再对比整串画出来的墨量
        let text = "AVAV Äbd■ 中";
        let whole = ink_of(&font, text, 20.0, TextStyle::NORMAL).0;
        let mut sum = 0.0;
        for (i, ch) in text.char_indices() {
            let x = font.advance(&text[..i], 20.0);
            let mut grid = Grid::new(400, 200);
            font.draw(&mut grid, &ch.to_string(), 20.0 + x, 150.0, 20.0, BLACK);
            sum += grid.ink();
        }
        // 字形之间没有重叠，所以总量应基本相等（舍入到 1/4 像素的差异允许 2%）
        assert!((whole - sum).abs() < whole * 0.02 + 1.0, "{whole} vs {sum}");
    }
}

// =====================================================================
// 模糊测试：固定种子的随机字节翻转与截断
// =====================================================================

mod fuzz {

    use super::*;

    /// xorshift64*：零依赖的确定性 PRNG。
    struct XorShift(u64);

    impl XorShift {
        fn next(&mut self) -> u64 {
            let mut x = self.0;
            x ^= x >> 12;
            x ^= x << 25;
            x ^= x >> 27;
            self.0 = x;
            x.wrapping_mul(0x2545_F491_4F6C_DD1D)
        }

        fn below(&mut self, n: usize) -> usize {
            (self.next() % n.max(1) as u64) as usize
        }
    }

    const TEXTS: [&str; 6] = ["AV 中", "Äbd¥ 中文", "A", "😀 \u{10FFFF}", "The quick brown fox", "ＡＶ，。"];

    /// 对一个加载成功的字体把各种路径都走一遍：量宽、整形、绘制、逐字形光栅化。
    fn exercise(font: &TrueTypeFont) {
        for text in TEXTS {
            for size in [8.0f32, 16.0, 33.0, 200.0] {
                let mut grid = Grid::new(400, 300);
                font.draw(&mut grid, text, 3.25, 250.5, size, BLACK);
                font.draw_styled(&mut grid, text, 3.25, 250.5, size, BLACK, TextStyle::BOLD);
                let width = font.advance(text, size);
                let shaped: f32 = font.shape(text, size).iter().map(|g| g.advance).sum();
                assert!(width.is_finite() && width >= 0.0, "步进应是非负有限数：{width}");
                assert!((width - shaped).abs() < 1e-3 * size.max(1.0), "{text:?}@{size}：advance {width} 与 shape {shaped} 不一致");
                assert!(grid.ink().is_finite() && grid.ink() >= 0.0);
                let _ = font.metrics(size);
                let _ = font.family_name();
            }
        }
        let glyphs = usize::from(font.num_glyphs());
        let sample: Vec<u16> = (0..glyphs.min(48)).map(|g| g as u16).chain((glyphs.saturating_sub(16)..glyphs).map(|g| g as u16)).collect();
        for gid in sample {
            let _ = font.outline(gid);
            let _ = font.rasterize(gid, 16.0, TextStyle::NORMAL);
        }
    }

    fn fuzz(name: &str, original: &[u8], iterations: usize, max_flips: usize, seed: u64, truncate_percent: usize) -> (usize, usize) {
        let mut rng = XorShift(seed);
        let (mut accepted, mut rejected) = (0, 0);
        for i in 0..iterations {
            let mut data = original.to_vec();
            let flips = 1 + rng.below(max_flips);
            for _ in 0..flips {
                let at = rng.below(data.len());
                data[at] ^= 1u8 << rng.below(8);
            }
            let mut note = String::new();
            if rng.below(100) < truncate_percent {
                let cut = rng.below(data.len() + 1);
                data.truncate(cut);
                note = format!("，截断到 {cut} 字节");
            }
            let context = || format!("{name} 第 {i} 次迭代（种子 {seed}，翻转 {flips} 字节{note}）");
            let sfnt = std::panic::catch_unwind(|| Sfnt::from_bytes(data.clone())).unwrap_or_else(|e| panic!("Sfnt::parse panic：{}：{e:?}", context()));
            let font = std::panic::catch_unwind(|| TrueTypeFont::from_bytes(data)).unwrap_or_else(|e| panic!("TrueTypeFont::from_bytes panic：{}：{e:?}", context()));
            let _ = sfnt;
            match font {
                Err(_) => rejected += 1,
                Ok(font) => {
                    accepted += 1;
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| exercise(&font))).unwrap_or_else(|e| panic!("已加载的损坏字体在使用时 panic：{}：{e:?}", context()));
                }
            }
        }
        eprintln!("{name}：{iterations} 次迭代，{accepted} 个仍能加载，{rejected} 个被拒绝");
        (accepted, rejected)
    }

    #[test]
    fn corrupted_tiny_fixture_never_panics() {
        let (accepted, rejected) = fuzz("tiny.ttf 损坏", TINY_TTF, 600, 24, 0x9E37_79B9_7F4A_7C15, 50);
        assert!(accepted > 0 && rejected > 0, "模糊测试既要碰到能加载的也要碰到被拒绝的：{accepted}/{rejected}");
    }

    #[test]
    fn corrupted_real_font_never_panics() {
        // 系统字体目录按平台查，不写死盘符路径。
        let font_dir = match std::env::var_os("WINDIR").or_else(|| std::env::var_os("SystemRoot")) {
            Some(windir) => std::path::PathBuf::from(windir).join("Fonts"),
            None => std::path::PathBuf::from("/usr/share/fonts"),
        };
        let path = font_dir.join("simhei.ttf");
        let Ok(bytes) = std::fs::read(&path) else {
            eprintln!("跳过：本机没有 {}", path.display());
            return;
        };
        let (accepted, rejected) = fuzz("simhei.ttf 损坏", &bytes, 200, 64, 0xD1B5_4A32_D192_ED03, 30);
        assert!(accepted > 0 && rejected > 0, "{accepted}/{rejected}");
    }

    #[test]
    fn random_garbage_never_panics() {
        let mut rng = XorShift(0x1234_5678_9ABC_DEF0);
        let mut accepted = 0;
        for i in 0..300 {
            let len = rng.below(2000);
            let data: Vec<u8> = (0..len).map(|_| (rng.next() >> 24) as u8).collect();
            let result = std::panic::catch_unwind(|| TrueTypeFont::from_bytes(data)).unwrap_or_else(|e| panic!("随机垃圾第 {i} 次 panic：{e:?}"));
            if let Ok(font) = result {
                accepted += 1;
                exercise(&font);
            }
        }
        assert_eq!(accepted, 0, "随机字节不应拼出合法字体");
    }
}
