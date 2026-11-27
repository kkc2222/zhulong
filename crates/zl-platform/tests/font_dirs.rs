//! P02 的验收：字体目录表、候选表、`~` 展开与定位器的错误分类。
//!
//! 两张平台表（Windows 与 Linux）**在所有平台上都编译、都可测**：真正按
//! 平台挑表的地方只有 `system_font_dirs()` 一处，其余全是数据。

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use zl_platform::font::{
    expand_font_dirs, linux_font_dirs_with, windows_font_dirs_with, FontLocator, SystemFontLocator,
    FONT_CANDIDATES, FONT_CANDIDATES_LINUX, FONT_CANDIDATES_WINDOWS, FONT_DIRS_LINUX,
    FONT_DIRS_WINDOWS,
};

/// 造一个「假的环境变量」取值函数。
fn fake_env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<OsString> + 'a {
    move |name| {
        pairs
            .iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| OsString::from(*value))
    }
}

/// 临时目录（测试结束自动清掉）。
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> TempDir {
        let path = std::env::temp_dir().join(format!("zhulong-p02-{tag}"));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("应当能建临时目录");
        TempDir(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn windows_目录表含_窗口字体目录() {
    // 表里有 `%WINDIR%\Fonts` 与 `%LOCALAPPDATA%\Microsoft\Windows\Fonts`。
    assert!(
        FONT_DIRS_WINDOWS.iter().any(|(var, parts)| *var == "WINDIR" && parts.contains(&"Fonts")),
        "Windows 目录表里应当有 %WINDIR%\\Fonts：{FONT_DIRS_WINDOWS:?}"
    );
    assert!(
        FONT_DIRS_WINDOWS
            .iter()
            .any(|(var, parts)| *var == "LOCALAPPDATA" && parts.contains(&"Microsoft")),
        "Windows 目录表里应当有 %LOCALAPPDATA%\\Microsoft\\Windows\\Fonts：{FONT_DIRS_WINDOWS:?}"
    );
    // 展开成实际路径。
    let dirs = windows_font_dirs_with(&fake_env(&[
        ("WINDIR", "C:/Windows"),
        ("LOCALAPPDATA", "C:/Users/u/AppData/Local"),
    ]));
    assert!(dirs.contains(&PathBuf::from("C:/Windows/Fonts")), "实际是：{dirs:?}");
    assert!(
        dirs.contains(&PathBuf::from("C:/Users/u/AppData/Local/Microsoft/Windows/Fonts")),
        "实际是：{dirs:?}"
    );
}

#[test]
fn windows_目录表缺环境变量时跳过() {
    let dirs = windows_font_dirs_with(&fake_env(&[]));
    assert!(dirs.is_empty(), "没有环境变量就不该硬编盘符路径：{dirs:?}");
}

#[test]
fn linux_目录表含_系统字体目录与用户目录() {
    assert!(FONT_DIRS_LINUX.contains(&"/usr/share/fonts"), "实际是：{FONT_DIRS_LINUX:?}");
    assert!(FONT_DIRS_LINUX.contains(&"~/.fonts"), "实际是：{FONT_DIRS_LINUX:?}");
    // fontconfig 的子目录也要在表里。
    assert!(FONT_DIRS_LINUX.contains(&"/usr/share/fonts/truetype"));
    assert!(FONT_DIRS_LINUX.contains(&"/usr/share/fonts/opentype"));

    let dirs = linux_font_dirs_with(&fake_env(&[("HOME", "/home/u")]));
    assert!(dirs.contains(&PathBuf::from("/usr/share/fonts")), "实际是：{dirs:?}");
    assert!(dirs.contains(&PathBuf::from("/home/u/.fonts")), "实际是：{dirs:?}");
    assert!(dirs.contains(&PathBuf::from("/home/u/.local/share/fonts")), "实际是：{dirs:?}");
}

#[test]
fn xdg_数据目录也算字体目录() {
    let dirs = linux_font_dirs_with(&fake_env(&[
        ("HOME", "/home/u"),
        ("XDG_DATA_HOME", "/home/u/.local/share"),
    ]));
    assert!(dirs.contains(&PathBuf::from("/home/u/.local/share/fonts")), "实际是：{dirs:?}");
}

#[test]
fn 波浪号展开正确() {
    let expanded = expand_font_dirs(&["~/.fonts", "~", "/usr/share/fonts"], Some(Path::new("/home/u")));
    assert_eq!(expanded[0], PathBuf::from("/home/u/.fonts"));
    assert_eq!(expanded[1], PathBuf::from("/home/u"));
    assert_eq!(expanded[2], PathBuf::from("/usr/share/fonts"));
    // 没有家目录时保留 `~`，不猜路径。
    let expanded = expand_font_dirs(&["~/.fonts"], None);
    assert_eq!(expanded[0], PathBuf::from("~/.fonts"));
}

#[test]
fn 候选表两个平台各含已知字体名() {
    assert!(FONT_CANDIDATES_WINDOWS.contains(&"simhei.ttf"), "Windows 表里应当有黑体");
    assert!(FONT_CANDIDATES_WINDOWS.contains(&"msyh.ttc"));
    assert!(FONT_CANDIDATES_LINUX.contains(&"wqy-microhei.ttc"), "Linux 表里应当有文泉驿");
    assert!(FONT_CANDIDATES_LINUX.contains(&"NotoSansCJK-Regular.ttc"));
    // 当前平台的候选表就是其中一张。
    assert!(
        FONT_CANDIDATES == FONT_CANDIDATES_WINDOWS || FONT_CANDIDATES == FONT_CANDIDATES_LINUX,
        "当前平台的候选表应当是两张表之一"
    );
}

#[test]
fn 候选表顺序有讲究() {
    let position = |table: &[&str], name: &str| {
        table
            .iter()
            .position(|candidate| *candidate == name)
            .unwrap_or_else(|| panic!("候选表里应当有 {name}"))
    };
    // Linux：文泉驿（TrueType 轮廓）必须排在 Noto 与思源（CFF 轮廓）前面。
    assert!(position(FONT_CANDIDATES_LINUX, "wqy-zenhei.ttc") < position(FONT_CANDIDATES_LINUX, "NotoSansCJK-Regular.ttc"));
    assert!(position(FONT_CANDIDATES_LINUX, "wqy-microhei.ttc") < position(FONT_CANDIDATES_LINUX, "NotoSansCJK-Regular.ttc"));
    assert!(position(FONT_CANDIDATES_LINUX, "wqy-microhei.ttc") < position(FONT_CANDIDATES_LINUX, "SourceHanSansSC-Regular.otf"));
    // Windows：黑体排第一，渲染基线依赖它。
    assert_eq!(FONT_CANDIDATES_WINDOWS[0], "simhei.ttf");
}

#[test]
fn locate_能区分_没找到_与_格式不支持() {
    let dir = TempDir::new("locate");
    let locator = SystemFontLocator::with_dirs(vec![dir.path().to_path_buf()]);

    // 一、一个候选文件都没见到 → 「没找到」。
    let error = locator.locate(&["nope.ttf"]).expect_err("空目录里找不到");
    assert!(error.is_not_found(), "实际是：{error}");
    assert!(!error.is_unsupported(), "「没找到」不是「格式不支持」：{error}");

    // 二、文件在，但不是字体 → 「格式不支持」（Linux 上装的是 CFF 字体时
    //    也是这一类：文件在，内核读不懂）。
    std::fs::write(dir.path().join("bogus.ttf"), b"this is not a font at all").unwrap();
    let error = locator.locate(&["bogus.ttf"]).expect_err("不是字体的文件不能算找到");
    assert!(error.is_unsupported(), "实际是：{error}");
    assert!(!error.is_not_found(), "「格式不支持」不是「没找到」：{error}");
}

#[test]
fn locate_按家族名回退能找到字体() {
    let dir = TempDir::new("family");
    // 用仓库里的夹具字体（家族名是 "Tiny"）。
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../zl-text/tests/fixtures/tiny.ttf");
    let bytes = std::fs::read(&fixture).expect("夹具字体应当存在");
    std::fs::write(dir.path().join("tiny.ttf"), &bytes).unwrap();

    let locator = SystemFontLocator::with_dirs(vec![dir.path().to_path_buf()]);
    // 文件名候选不认识这个文件名 → 走家族名回退。
    let found = locator
        .locate_by_family(&["Tiny"])
        .expect("按家族名应当能找到夹具字体");
    assert!(found.ends_with("tiny.ttf"), "实际是：{}", found.display());
    // 家族名不匹配时找不到。
    let error = locator.locate_by_family(&["不存在的家族"]).expect_err("不该找到");
    assert!(error.is_not_found(), "实际是：{error}");
}

#[test]
fn 当前平台的系统目录能列出来() {
    // 只是「不崩」：具体目录取决于机器上装了什么。
    let dirs = SystemFontLocator::new().font_dirs();
    for dir in &dirs {
        assert!(!dir.as_os_str().is_empty(), "目录不该是空串");
    }
}
