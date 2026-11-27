//! 用本机系统字体做真实数据验证。字体文件只在运行时读取，不入库；
//! 文件不存在时测试跳过（输出一行说明），不算失败。

use std::path::{Path, PathBuf};
use std::time::Instant;

use zl_text::{FontError, TextEngine, TextStyle, TrueTypeFont};

/// 找系统字体目录。
///
/// Windows 用 `%WINDIR%\Fonts`；其他平台用常见的系统字体目录。
/// 这里不写死任何盘符路径，避免测试代码绑死某一个平台。
fn font_dir() -> PathBuf {
    if let Some(windir) = std::env::var_os("WINDIR").or_else(|| std::env::var_os("SystemRoot")) {
        return Path::new(&windir).join("Fonts");
    }
    for candidate in ["/usr/share/fonts", "/usr/local/share/fonts", "/Library/Fonts"] {
        let path = PathBuf::from(candidate);
        if path.is_dir() {
            return path;
        }
    }
    PathBuf::from("/usr/share/fonts")
}

fn system_font(name: &str) -> Option<PathBuf> {
    let path = font_dir().join(name);
    path.is_file().then_some(path)
}

fn load(name: &str) -> Option<TrueTypeFont> {
    let path = system_font(name)?;
    let bytes = std::fs::read(&path).ok()?;
    let font = TrueTypeFont::from_bytes(bytes).unwrap_or_else(|e| panic!("加载 {} 失败：{e}", path.display()));
    Some(font)
}

fn skip(name: &str) {
    eprintln!("跳过：本机没有 {name}");
}

#[test]
fn simhei_renders_chinese() {
    let Some(font) = load("simhei.ttf") else { return skip("simhei.ttf") };
    assert!(font.num_glyphs() > 10000, "黑体应有一万多个字形：{}", font.num_glyphs());
    assert_eq!(font.units_per_em(), 256);
    assert_ne!(font.glyph_index('中'), 0);
    assert_ne!(font.glyph_index('文'), 0);
    assert_eq!(font.glyph_index('\u{10FFFF}'), 0, "未分配码点回退 .notdef");
    let m = font.metrics(16.0);
    assert!(m.ascent > 12.0 && m.descent > 2.0, "{m:?}");
    let width = font.advance("中文渲染", 16.0);
    assert!((64.0..=70.0).contains(&width), "四个全宽字符约 64px：{width}");

    // 光栅化：'中' 在 16px 下应有合理的实心像素与边缘灰度
    let mask = font.rasterize(font.glyph_index('中'), 16.0, TextStyle::NORMAL).unwrap();
    assert!((14..=18).contains(&mask.width) && (14..=18).contains(&mask.height), "{mask:?}");
    let ink: u32 = mask.data.iter().map(|&v| u32::from(v)).sum();
    assert!(ink > 16 * 255 / 4, "墨量应超过 1/4 个字身：{ink}");
    assert!(mask.data.iter().any(|&v| (1..255).contains(&v)), "应有抗锯齿边缘");
    let family = font.family_name().unwrap_or_default();
    eprintln!("simhei：{} 个字形，家族名 {family:?}，'中' 的墨量 {ink}", font.num_glyphs());
}

#[test]
fn ttc_collection_faces() {
    let Some(path) = system_font("msyh.ttc") else { return skip("msyh.ttc") };
    let bytes = std::fs::read(&path).unwrap();
    let count = TrueTypeFont::face_count(&bytes).expect("TTC 头");
    assert!(count >= 2, "微软雅黑集合应至少有 2 个 face：{count}");
    let first = TrueTypeFont::from_face(bytes.clone().into(), 0).expect("face 0");
    let second = TrueTypeFont::from_face(bytes.clone().into(), 1).expect("face 1");
    assert_eq!(first.family_name().as_deref(), Some("Microsoft YaHei"));
    assert_eq!(second.family_name().as_deref(), Some("Microsoft YaHei UI"));
    assert!(matches!(TrueTypeFont::from_face(bytes.into(), count), Err(FontError::Invalid(_))));

    let Some(simsun) = system_font("simsun.ttc") else { return skip("simsun.ttc") };
    let bytes = std::fs::read(&simsun).unwrap();
    let font = TrueTypeFont::from_shared(bytes.into()).expect("宋体 face 0");
    assert_eq!(font.family_name().as_deref(), Some("SimSun"));
    assert_eq!(font.cmap_format(), 4);
}

#[test]
fn arial_kerning_and_ttf_outlines() {
    let Some(font) = load("arial.ttf") else { return skip("arial.ttf") };
    assert_eq!(font.family_name().as_deref(), Some("Arial"));
    // Arial 的 kern 表（格式 0，900 多对）里 A 与 V 之间是负字距：合起来比分开量窄
    let tight = font.advance("AV", 100.0);
    let apart = font.advance("A", 100.0) + font.advance("V", 100.0);
    assert!(tight < apart - 1.0, "AV 应比 A + V 窄（kern 表生效）：{tight} vs {apart}");
    let shaped = font.shape("AV", 100.0);
    assert!((shaped[0].advance - font.advance("A", 100.0)) < -1.0, "调整量记在前一个字形上");
    eprintln!("arial：AV = {tight}，A + V = {apart}");
    // 步进必须与整形结果一致，否则换行位置与绘制对不上
    let shaped: f32 = font.shape("To be, or not to be", 16.0).iter().map(|g| g.advance).sum();
    assert!((shaped - font.advance("To be, or not to be", 16.0)).abs() < 1e-3);

    let Some(deng) = load("Deng.ttf") else { return skip("Deng.ttf") };
    assert_eq!(deng.family_name().as_deref(), Some("DengXian"));
    assert_ne!(deng.glyph_index('烛'), 0);
    assert_ne!(deng.glyph_index('龙'), 0);
}

#[test]
fn truncated_font_is_an_error_not_a_panic() {
    let Some(path) = system_font("arial.ttf") else { return skip("arial.ttf") };
    let bytes = std::fs::read(path).unwrap();
    for cut in [0usize, 3, 12, 100, bytes.len() / 3, bytes.len() - 1] {
        assert!(TrueTypeFont::from_bytes(bytes[..cut].to_vec()).is_err(), "截断到 {cut} 字节应报错");
    }
    // 随机翻转表目录附近的一些字节，只能得到 Err 或能加载的字体，不能 panic
    for seed in 0..64u8 {
        let mut corrupt = bytes.clone();
        for (i, byte) in corrupt.iter_mut().take(200).enumerate() {
            *byte ^= seed.wrapping_mul(i as u8);
        }
        let _ = TrueTypeFont::from_bytes(corrupt);
    }
}

#[test]
fn chinese_page_rasterizes_quickly() {
    let Some(font) = load("simhei.ttf") else { return skip("simhei.ttf") };
    let text = "烛龙浏览器内核文本引擎性能测试，中英文混排 Zhulong renders text。";
    let started = Instant::now();
    for size in [16.0, 32.0, 48.0] {
        let _ = font.advance(text, size);
    }
    let mask = font.rasterize(font.glyph_index('龙'), 32.0, TextStyle::NORMAL).unwrap();
    let elapsed = started.elapsed();
    assert!(mask.width >= 30, "{mask:?}");
    eprintln!("simhei：量宽 + 光栅化一个 32px 字形耗时 {elapsed:?}");
    assert!(elapsed.as_secs_f64() < 2.0, "三个字号的量宽加一次光栅化应在 2 秒内：{elapsed:?}");
}
