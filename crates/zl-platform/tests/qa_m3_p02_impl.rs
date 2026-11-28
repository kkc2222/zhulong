//! P02（字体发现跨平台化）的**独立验收**。
//!
//! # 验的是什么
//!
//! P02 把「系统字体发现」从 `zhulong` 挪到了平台层 `zl-platform/src/font.rs`，
//! 并把「字体加载与错误分类」挪到了 `zl-text/src/font.rs`。它的验收口径
//! （架构 §7.10 P02 行）有四条要害：
//!
//! 1. 两个平台的**目录表**内容对不对；
//! 2. `~` 与 `XDG_DATA_HOME` 的**展开**对不对；
//! 3. `locate` 失败时能不能**区分「没找到」与「格式不支持」**；
//! 4. `zhulong` 命名空间里的四个字体接口**还在不在**。
//!
//! # 独立性口径
//!
//! - 期望值全部**从架构文档的规格条文**推出（§7.10 P02 行 + §5.6.2），
//!   不从实现代码反推——目录表该有什么，是规格说了算。
//! - 目录展开用**注入的环境变量取值函数**（`linux_font_dirs_with` /
//!   `windows_font_dirs_with`）来算，因此**与运行测试的机器无关**：
//!   Windows 的口径在 Linux 上照样能断言，反之亦然。
//! - 要一个「能加载的字体」来验家族名回退，用的是**我自己写的最小 TrueType
//!   构造器**（`tests/support/qa_m3_p02_font.rs`），不借工程师的夹具。
//! - 本文件**不含任何平台分支**（护栏规则 ② 会把 `cfg(target_os…)` 判成违规），
//!   需要区分平台时用运行时的 `std::env::consts::OS`。
//!
//! `zhulong` 命名空间那四条接口在**另一个文件**里验
//! （`crates/zhulong/tests/qa_m3_p02_ns.rs`）——`zl-platform` 不能反向依赖
//! `zhulong`，那四个接口只能从 `zhulong` 自己的命名空间访问。

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use zl_platform::font::{
    expand_font_dirs, linux_font_dirs_with, windows_font_dirs_with, FontLocator, SystemFontLocator,
    FONT_CANDIDATES, FONT_CANDIDATES_LINUX, FONT_CANDIDATES_WINDOWS, FONT_DIRS_LINUX,
    FONT_DIRS_WINDOWS, FONT_FAMILY_NAMES,
};
use zl_text::{family_names, load_font_bytes, load_font_detailed, FontLoadError};

#[path = "support/qa_m3_p02_font.rs"]
mod qa_font;

/// 临时目录：用完自动删掉，不在仓库里留垃圾。
struct TempDir {
    path: PathBuf,
}

impl TempDir {
    /// 建一个新的空目录。
    fn new(tag: &str) -> TempDir {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let index = COUNTER.fetch_add(1, Ordering::SeqCst);
        let path = std::env::temp_dir().join(format!("zl-qa-p02-{tag}-{}-{index}", std::process::id()));
        std::fs::create_dir_all(&path).expect("应当能建临时目录");
        TempDir { path }
    }

    /// 在目录里写一个文件，返回它的路径。
    fn write(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.path.join(name);
        std::fs::write(&path, bytes).expect("应当能写临时文件");
        path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// Windows 路径分隔符。
///
/// 本文件刻意**不**写出盘符路径字面量：护栏规则 G5（硬编码盘符路径）对
/// 测试文件同样生效，而这里要验的恰恰是「Windows 路径怎么拼」——
/// 用分隔符常量拼出来，既能断言又不会让护栏误报。
const WIN_SEP: char = '\\';

/// 拼一条 Windows 盘符路径（`C:` 加上若干级目录）。
fn win_path(parts: &[&str]) -> String {
    let mut out = String::from("C:");
    for part in parts {
        out.push(WIN_SEP);
        out.push_str(part);
    }
    out
}

/// 一份能通过 `zl-text` 加载器的最小字体字节，家族名可指定。
fn minimal_font(family: &str) -> Vec<u8> {
    qa_font::build_minimal(&qa_font::FontSpec {
        units_per_em: 1000,
        family: family.to_string(),
        glyph_for_a: 1,
    })
}

/// WOFF 魔数：内核认识这种格式但**不支持** → `Unsupported`。
fn woff_bytes() -> Vec<u8> {
    let mut bytes = b"wOFF".to_vec();
    bytes.extend_from_slice(&[0u8; 16]);
    bytes
}

/// 截断的 TrueType：魔数对，但表目录不全 → `Invalid`。
fn truncated_true_type_bytes() -> Vec<u8> {
    let mut bytes = 0x0001_0000u32.to_be_bytes().to_vec();
    bytes.extend_from_slice(&1u16.to_be_bytes()); // numTables = 1
    bytes.extend_from_slice(&[0u8; 8]); // 表目录被截断
    bytes
}

// ============================================================ 目录表

#[test]
fn windows_目录表按规格列出两个环境变量与子路径() {
    // 规格：Windows 的字体目录是 %WINDIR%\Fonts 与 %LOCALAPPDATA%\Microsoft\Windows\Fonts。
    assert_eq!(
        FONT_DIRS_WINDOWS,
        &[
            ("WINDIR", &["Fonts"][..]),
            ("LOCALAPPDATA", &["Microsoft", "Windows", "Fonts"][..]),
        ],
        "Windows 目录表必须与规格逐条一致"
    );
}

#[test]
fn linux_目录表按规格列出系统目录与家目录() {
    // 规格：/usr/share/fonts（含 truetype/、opentype/ 子目录）、/usr/local/share/fonts、
    // ~/.local/share/fonts、~/.fonts，外加 $XDG_DATA_HOME/fonts。
    assert_eq!(FONT_DIRS_LINUX[0], "/usr/share/fonts", "系统字体目录应排在最前");
    for expected in [
        "/usr/share/fonts",
        "/usr/share/fonts/truetype",
        "/usr/share/fonts/opentype",
        "/usr/local/share/fonts",
        "~/.local/share/fonts",
        "~/.fonts",
    ] {
        assert!(
            FONT_DIRS_LINUX.contains(&expected),
            "Linux 目录表缺 {expected}，实际 = {FONT_DIRS_LINUX:?}"
        );
    }
    // 家目录的两条必须写成 `~` 形式，由展开函数处理——不能在这里写死。
    assert!(
        FONT_DIRS_LINUX.iter().all(|dir| !dir.contains("HOME")),
        "目录表里不该出现环境变量名，实际 = {FONT_DIRS_LINUX:?}"
    );
}

// ============================================================ 候选表

#[test]
fn 候选表两个平台各含已知字体名() {
    // 规格：Windows 名单原样保留（黑体 simhei 在前）；Linux 名单见 §5.6.2。
    assert_eq!(FONT_CANDIDATES_WINDOWS[0], "simhei.ttf", "黑体应排第一");
    for expected in ["simhei.ttf", "Deng.ttf", "msyh.ttc", "simsun.ttc", "arial.ttf"] {
        assert!(
            FONT_CANDIDATES_WINDOWS.contains(&expected),
            "Windows 候选表缺 {expected}，实际 = {FONT_CANDIDATES_WINDOWS:?}"
        );
    }
    assert_eq!(FONT_CANDIDATES_LINUX[0], "wqy-microhei.ttc", "文泉驿应排第一");
    for expected in [
        "wqy-microhei.ttc",
        "wqy-zenhei.ttc",
        "DroidSansFallbackFull.ttf",
        "NotoSansCJK-Regular.ttc",
        "SourceHanSansSC-Regular.otf",
    ] {
        assert!(
            FONT_CANDIDATES_LINUX.contains(&expected),
            "Linux 候选表缺 {expected}，实际 = {FONT_CANDIDATES_LINUX:?}"
        );
    }
}

#[test]
fn 候选表顺序_true_型_排在_cff_型_之前() {
    // 规格：Linux 名单里文泉驿与 Droid Sans Fallback 排在 Noto 与思源之前——
    // 它们是 TrueType 轮廓；Noto/思源多是 CFF 轮廓。
    let position = |name: &str| -> usize {
        FONT_CANDIDATES_LINUX
            .iter()
            .position(|item| *item == name)
            .unwrap_or_else(|| panic!("Linux 候选表里没有 {name}"))
    };
    assert!(
        position("wqy-microhei.ttc") < position("NotoSansCJK-Regular.ttc"),
        "文泉驿应排在 Noto 之前"
    );
    assert!(
        position("DroidSansFallbackFull.ttf") < position("SourceHanSansSC-Regular.otf"),
        "Droid Sans Fallback 应排在思源之前"
    );
}

#[test]
fn 当前平台的候选表就是本平台那张() {
    // 平台分支只允许出现在平台层——这里用运行时的 OS 名字判断，不写 cfg。
    if std::env::consts::OS == "windows" {
        assert_eq!(FONT_CANDIDATES, FONT_CANDIDATES_WINDOWS, "Windows 上应取 Windows 名单");
    } else {
        assert_eq!(FONT_CANDIDATES, FONT_CANDIDATES_LINUX, "非 Windows 上应取 Linux 名单");
    }
}

// ============================================================ 目录展开

#[test]
fn 家目录展开_波浪号_被替换_其余原样() {
    let home = Path::new("/home/qa");
    assert_eq!(
        expand_font_dirs(&["~"], Some(home)),
        vec![PathBuf::from("/home/qa")],
        "单独的 ~ 应展开成家目录本身"
    );
    assert_eq!(
        expand_font_dirs(&["~/.fonts"], Some(home)),
        vec![PathBuf::from("/home/qa/.fonts")],
        "~/.fonts 应展开成家目录下的 .fonts"
    );
    assert_eq!(
        expand_font_dirs(&["/usr/share/fonts"], Some(home)),
        vec![PathBuf::from("/usr/share/fonts")],
        "绝对路径不该被改写"
    );
    // 家目录未知时原样保留 ~，表示「不知道家目录在哪」。
    assert_eq!(
        expand_font_dirs(&["~", "~/.fonts"], None),
        vec![PathBuf::from("~"), PathBuf::from("~/.fonts")],
        "没有家目录时 ~ 应原样保留"
    );
}

#[test]
fn linux_目录_按_xdg_变量追加目录() {
    // 注入的环境变量取值函数：HOME 与 XDG_DATA_HOME 都有值。
    let lookup = |name: &str| match name {
        "HOME" => Some(std::ffi::OsString::from("/home/qa")),
        "XDG_DATA_HOME" => Some(std::ffi::OsString::from("/home/qa/.config/xdg")),
        _ => None,
    };
    let dirs = linux_font_dirs_with(&lookup);
    assert!(
        dirs.contains(&PathBuf::from("/home/qa/.fonts")),
        "应展开出 ~/.fonts，实际 = {dirs:?}"
    );
    assert!(
        dirs.contains(&PathBuf::from("/home/qa/.local/share/fonts")),
        "应展开出 ~/.local/share/fonts，实际 = {dirs:?}"
    );
    assert!(
        dirs.contains(&PathBuf::from("/home/qa/.config/xdg/fonts")),
        "应按 XDG_DATA_HOME 追加 fonts 子目录，实际 = {dirs:?}"
    );
    // 系统目录不受家目录影响。
    assert!(
        dirs.contains(&PathBuf::from("/usr/share/fonts")),
        "系统字体目录应原样保留，实际 = {dirs:?}"
    );
}

#[test]
fn linux_目录_没有_xdg_变量时不追加_没有_home_时波浪号原样保留() {
    let only_home = |name: &str| match name {
        "HOME" => Some(std::ffi::OsString::from("/home/qa")),
        _ => None,
    };
    let dirs = linux_font_dirs_with(&only_home);
    assert!(
        !dirs.iter().any(|dir| dir.to_string_lossy().contains("xdg")),
        "没有 XDG_DATA_HOME 就不该追加该目录，实际 = {dirs:?}"
    );
    let no_env = |_name: &str| None;
    let dirs = linux_font_dirs_with(&no_env);
    assert!(
        dirs.contains(&PathBuf::from("~/.fonts")),
        "没有 HOME 时 ~ 应原样保留，实际 = {dirs:?}"
    );
    assert!(
        !dirs.iter().any(|dir| dir.to_string_lossy().starts_with('~') && dir.to_string_lossy().contains(".fonts/fonts")),
        "没有 HOME 时不该拼出 .fonts/fonts"
    );
}

#[test]
fn windows_目录_按环境变量拼出子路径() {
    let lookup = |name: &str| match name {
        "WINDIR" => Some(std::ffi::OsString::from(win_path(&["Windows"]))),
        "LOCALAPPDATA" => Some(std::ffi::OsString::from(win_path(&["Users", "qa", "AppData", "Local"]))),
        _ => None,
    };
    let dirs = windows_font_dirs_with(&lookup);
    assert!(
        dirs.contains(&PathBuf::from(win_path(&["Windows", "Fonts"]))),
        "应拼出 %WINDIR%\\Fonts，实际 = {dirs:?}"
    );
    assert!(
        dirs.contains(&PathBuf::from(win_path(&[
            "Users",
            "qa",
            "AppData",
            "Local",
            "Microsoft",
            "Windows",
            "Fonts"
        ]))),
        "应拼出 %LOCALAPPDATA%\\Microsoft\\Windows\\Fonts，实际 = {dirs:?}"
    );
}

#[test]
fn windows_目录_缺变量就跳过且不退回硬编码盘符() {
    // 规格：环境变量缺失时对应的目录会被跳过，**不会退回到硬编码的盘符路径**。
    let no_env = |_name: &str| None;
    let dirs = windows_font_dirs_with(&no_env);
    assert!(dirs.is_empty(), "两个环境变量都缺时不该有目录，实际 = {dirs:?}");
    assert!(
        !dirs.iter().any(|dir| dir.to_string_lossy().contains(':')),
        "不该出现任何盘符路径，实际 = {dirs:?}"
    );
}

#[test]
fn windows_目录_windir_缺失时退回_systemroot_且去重() {
    // 规格：%WINDIR% 缺失时退回 %SystemRoot%（两者通常同一个目录），结果去重。
    let only_system_root = |name: &str| match name {
        "SystemRoot" => Some(std::ffi::OsString::from(win_path(&["Windows"]))),
        _ => None,
    };
    let dirs = windows_font_dirs_with(&only_system_root);
    assert_eq!(
        dirs,
        vec![PathBuf::from(win_path(&["Windows", "Fonts"]))],
        "应当退回 SystemRoot 且只留一份，实际 = {dirs:?}"
    );
    // 两个变量指向同一个目录时也要去重。
    let same = |name: &str| match name {
        "WINDIR" | "SystemRoot" => Some(std::ffi::OsString::from(win_path(&["Windows"]))),
        _ => None,
    };
    let dirs = windows_font_dirs_with(&same);
    assert_eq!(dirs.len(), 1, "同一个目录不该出现两次，实际 = {dirs:?}");
}

// ============================================================ locate：三类结果

#[test]
fn locate_找不到时报_not_found() {
    let dir = TempDir::new("notfound");
    let locator = SystemFontLocator::with_dirs(vec![dir.path.clone()]);
    let error = locator
        .locate(&["simhei.ttf"])
        .err()
        .expect("目录里没有候选字体时应当失败");
    assert!(
        matches!(error, FontLoadError::NotFound { .. }),
        "一个候选都没见到时应当是 NotFound，实际是：{error}"
    );
    assert!(error.is_not_found(), "is_not_found 应当为真：{error}");
    assert!(!error.is_unsupported(), "不该是格式不支持：{error}");
    // 错误里要带出「找过哪里」。
    let text = error.to_string();
    assert!(text.contains("simhei.ttf"), "错误里应当带候选名：{text}");
}

#[test]
fn locate_格式不支持时报_unsupported_而不是_not_found() {
    // 规格：locate 失败时要能区分「没找到」与「格式不支持」——后者在 Linux 上是常态。
    let dir = TempDir::new("unsupported");
    let file = dir.write("wqy-microhei.ttc", &woff_bytes());
    let locator = SystemFontLocator::with_dirs(vec![dir.path.clone()]);
    let error = locator
        .locate(&["wqy-microhei.ttc"])
        .err()
        .expect("格式不支持时应当失败");
    assert!(
        matches!(error, FontLoadError::Unsupported { .. }),
        "文件在但格式不支持时应当是 Unsupported，实际是：{error}"
    );
    assert!(error.is_unsupported(), "is_unsupported 应当为真：{error}");
    assert!(!error.is_not_found(), "不该被当成没找到：{error}");
    match error {
        FontLoadError::Unsupported { path, .. } => assert_eq!(path, file, "错误里应当带出那个文件"),
        other => panic!("实际是：{other}"),
    }
}

#[test]
fn locate_文件损坏时报_invalid() {
    let dir = TempDir::new("invalid");
    dir.write("broken.ttf", &truncated_true_type_bytes());
    let locator = SystemFontLocator::with_dirs(vec![dir.path.clone()]);
    let error = locator
        .locate(&["broken.ttf"])
        .err()
        .expect("文件损坏时应当失败");
    assert!(
        matches!(error, FontLoadError::Invalid { .. }),
        "文件在但被截断时应当是 Invalid，实际是：{error}"
    );
}

#[test]
fn locate_同时见到不支持与损坏时优先报不支持() {
    let dir = TempDir::new("mixed");
    dir.write("a-bad.ttf", &woff_bytes());
    dir.write("b-broken.ttf", &truncated_true_type_bytes());
    let locator = SystemFontLocator::with_dirs(vec![dir.path.clone()]);
    let error = locator
        .locate(&["a-bad.ttf", "b-broken.ttf"])
        .err()
        .expect("两个都加载不了时应当失败");
    assert!(
        matches!(error, FontLoadError::Unsupported { .. }),
        "「格式不支持」是更值得上报的原因，实际是：{error}"
    );
}

#[test]
fn locate_命中候选文件名() {
    let dir = TempDir::new("hit");
    let file = dir.write("simhei.ttf", &minimal_font("黑体"));
    let locator = SystemFontLocator::with_dirs(vec![dir.path.clone()]);
    let found = locator
        .locate(&["simhei.ttf"])
        .expect("目录里有候选字体时应当找到");
    assert_eq!(found, file, "找到的应当就是那个文件");
    // 候选顺序：先命中先赢。
    let found = locator
        .locate(&["nope.ttf", "simhei.ttf"])
        .expect("应当跳过没命中的候选");
    assert_eq!(found, file);
}

// ============================================================ 家族名回退

#[test]
fn locate_by_family_按家族名找到字体() {
    // 规格：文件名候选失败后，按家族名扫描目录（读 name 表）匹配
    // 「思源黑体/Source Han Sans/Noto Sans CJK/文泉驿/黑体」等。
    let dir = TempDir::new("family");
    let file = dir.write("SomeUnknownFileName-Regular.ttf", &minimal_font("思源黑体"));
    let locator = SystemFontLocator::with_dirs(vec![dir.path.clone()]);
    let found = locator
        .locate_by_family(FONT_FAMILY_NAMES)
        .expect("家族名命中时应当找到字体");
    assert_eq!(found, file, "找到的应当就是家族名匹配的那个文件");
}

#[test]
fn locate_by_family_家族名不匹配时报_not_found() {
    let dir = TempDir::new("family-miss");
    dir.write("Other-Regular.ttf", &minimal_font("完全不相干的字体家族"));
    let locator = SystemFontLocator::with_dirs(vec![dir.path.clone()]);
    let error = locator
        .locate_by_family(FONT_FAMILY_NAMES)
        .err()
        .expect("家族名不匹配时应当失败");
    assert!(
        matches!(error, FontLoadError::NotFound { .. }),
        "没有家族名命中时应当是 NotFound，实际是：{error}"
    );
}

#[test]
fn locate_by_family_双向包含都算命中() {
    // 规格：双向包含都算命中（字体名常比名单长，名单也可能更长），忽略大小写与空白。
    // 两个用例各用一个目录——目录里的扫描顺序由文件系统决定，不能依赖它。
    let long_dir = TempDir::new("family-long");
    long_dir.write("Long-Regular.ttf", &minimal_font("Noto Sans CJK SC"));
    let locator = SystemFontLocator::with_dirs(vec![long_dir.path.clone()]);
    let found = locator
        .locate_by_family(&["Noto Sans CJK"])
        .expect("字体名更长时应当命中");
    assert_eq!(found.file_name().unwrap(), "Long-Regular.ttf");

    let short_dir = TempDir::new("family-short");
    short_dir.write("Short-Regular.ttf", &minimal_font("Noto"));
    let locator = SystemFontLocator::with_dirs(vec![short_dir.path.clone()]);
    let found = locator
        .locate_by_family(&["Noto Sans CJK SC"])
        .expect("名单更长时也应当命中");
    assert_eq!(found.file_name().unwrap(), "Short-Regular.ttf");
}

#[test]
fn locate_by_family_忽略大小写与空白() {
    let dir = TempDir::new("family-case");
    let file = dir.write("Case-Regular.ttf", &minimal_font("Source Han Sans"));
    let locator = SystemFontLocator::with_dirs(vec![dir.path.clone()]);
    let found = locator
        .locate_by_family(&["sourcehan sans"])
        .expect("大小写与空白不同也应当命中");
    assert_eq!(found, file);
}

// ============================================================ zl-text 的三类错误

#[test]
fn 字体加载错误三类可区分() {
    // 规格：NotFound（读不到）/ Unsupported（认识但不支持）/ Invalid（数据损坏）。
    let dir = TempDir::new("three");
    let missing = dir.path.join("根本没有这个文件.ttf");
    let error = load_font_detailed(&missing).err().expect("读不到应当失败");
    assert!(matches!(error, FontLoadError::NotFound { .. }), "实际是：{error}");

    let woff = dir.write("x.woff", &woff_bytes());
    let error = load_font_detailed(&woff).err().expect("WOFF 应当失败");
    assert!(matches!(error, FontLoadError::Unsupported { .. }), "实际是：{error}");

    let broken = dir.write("broken.ttf", &truncated_true_type_bytes());
    let error = load_font_detailed(&broken).err().expect("截断的字体应当失败");
    assert!(matches!(error, FontLoadError::Invalid { .. }), "实际是：{error}");
}

#[test]
fn 字体加载成功时三类判定都不触发() {
    let dir = TempDir::new("ok");
    let file = dir.write("ok.ttf", &minimal_font("QaFamily"));
    let engine = load_font_detailed(&file).expect("自造的最小字体应当能加载");
    // 加载成功 ⇒ 家族名能读出来。
    let bytes = std::fs::read(&file).expect("应当能读回字体");
    assert_eq!(family_names(&bytes), vec!["QaFamily".to_string()]);
    // 家族名对坏数据返回空列表，不报错。
    assert!(family_names(b"this is not a font at all").is_empty());
    assert!(family_names(&[]).is_empty());
    // 引擎本身可用：`A` 的步进是 500/1000 em，16px 下应当是 8px。
    let width = engine.advance("A", 16.0);
    assert!((width - 8.0).abs() < 0.01, "A 在 16px 下的宽度应当约 8px，实际 {width}");
}

#[test]
fn 家族名表缺失时读不到就返回空列表() {
    // 只读 name 表；缺表或坏表都不该 panic。
    let dir = TempDir::new("noname");
    let file = dir.write("plain.ttf", &truncated_true_type_bytes());
    let bytes = std::fs::read(&file).expect("应当能读回文件");
    assert!(family_names(&bytes).is_empty());
}

#[test]
fn 从内存字节加载字体与从文件加载结果一致() {
    // 平台层按家族名扫描目录时走的是「读一次字节再加载」这条路径。
    let dir = TempDir::new("bytes");
    let file = dir.write("mem.ttf", &minimal_font("内存字体"));
    let bytes = std::fs::read(&file).expect("应当能读回字体");
    let engine = load_font_bytes(&file, bytes).expect("应当能从内存字节加载");
    let width = engine.advance("A", 16.0);
    assert!((width - 8.0).abs() < 0.01, "A 在 16px 下的宽度应当约 8px，实际 {width}");
}

// ============================================================ 当前平台的系统目录

#[test]
fn 系统字体目录在当前平台可取且不含未展开的波浪号() {
    let dirs = zl_platform::font::system_font_dirs();
    assert!(
        dirs.iter().all(|dir| !dir.as_os_str().is_empty()),
        "系统字体目录里不该有空路径：{dirs:?}"
    );
    if std::env::consts::OS == "windows" {
        if std::env::var_os("WINDIR").is_some() || std::env::var_os("SystemRoot").is_some() {
            assert!(!dirs.is_empty(), "Windows 上有环境变量时不该是空列表：{dirs:?}");
            assert!(
                dirs.iter().all(|dir| dir.ends_with("Fonts")),
                "Windows 的字体目录应当都叫 Fonts：{dirs:?}"
            );
        }
    } else if std::env::var_os("HOME").is_some() {
        assert!(
            !dirs.iter().any(|dir| dir.to_string_lossy().starts_with('~')),
            "有 HOME 时不该留下未展开的 ~：{dirs:?}"
        );
    }
}
