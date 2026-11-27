//! 系统字体的发现：目录表、候选文件名表、按家族名的回退扫描（P02）。
//!
//! 这一层是**平台抽象层**（架构 §3.4 的 L2）：只写安全代码，不出现
//! `unsafe`、`extern` 与裸指针。平台相关的知识——目录约定、候选文件名——
//! 全部以**数据表**的形式写在这里，平台分支集中在一处。
//!
//! # 为什么目录表是数据而不是 `if`
//!
//! 两张表（Windows 与 Linux）**在所有平台上都编译、都可测**：`/usr/share/fonts`
//! 与 `~/.fonts` 的口径在 Windows 机器上照样能断言，Windows 的
//! `%WINDIR%\Fonts` 口径在 Linux 机器上照样能断言。真正按平台挑表的地方
//! 只有 [`system_font_dirs`] 一处。
//!
//! # 三级发现策略
//!
//! 1. **文件名候选**（[`FontLocator::locate`]）：按平台候选表在目录里找，
//!    找到就**试着加载**——加载不了就把原因带出去（`Unsupported` 表示
//!    「文件在，但内核不认识这种轮廓」，这在 Linux 上是常态）。
//! 2. **家族名回退**（[`FontLocator::locate_by_family`]）：文件名候选不靠谱
//!    时（发行版的命名不统一），读字体文件 `name` 表里的家族名来匹配。
//! 3. 两者都失败：由上层回退到内置点阵字体，并说明**到底卡在哪一步**。

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use zl_text::font::{family_names, load_font_bytes, load_font_detailed, FontLoadError};

/// Linux 与国产 OS 的字体目录表（fontconfig 的约定目录）。
///
/// `~` 会被展开成用户主目录（见 [`expand_font_dirs`]）。
pub const FONT_DIRS_LINUX: &[&str] = &[
    "/usr/share/fonts",
    "/usr/local/share/fonts",
    "/usr/share/fonts/truetype",
    "/usr/share/fonts/opentype",
    "~/.local/share/fonts",
    "~/.fonts",
];

/// Windows 的字体目录表：`(环境变量名, 相对子路径)`。
///
/// `%WINDIR%\Fonts` 与 `%LOCALAPPDATA%\Microsoft\Windows\Fonts`。
/// 环境变量缺失时对应的目录会被跳过，不会退回到硬编码的盘符路径。
pub const FONT_DIRS_WINDOWS: &[(&str, &[&str])] = &[
    ("WINDIR", &["Fonts"]),
    ("LOCALAPPDATA", &["Microsoft", "Windows", "Fonts"]),
];

/// Windows 的候选字体文件名。
///
/// 顺序有讲究：**黑体（`simhei.ttf`）排第一**——中文页面在 Windows 上一直
/// 用它，渲染基线不能变；后面是等线、微软雅黑、宋体与两个拉丁字体。
///
/// 注意：字体文件只在运行时读取，仓库里没有任何系统字体的拷贝。
pub const FONT_CANDIDATES_WINDOWS: &[&str] = &[
    "simhei.ttf",
    "Deng.ttf",
    "msyh.ttc",
    "simsun.ttc",
    "arial.ttf",
    "Arial Unicode.ttf",
];

/// Linux 与国产 OS 的候选字体文件名（架构 §5.6.2）。
///
/// 顺序有讲究：**文泉驿与 Droid Sans Fallback 排在 Noto 与思源之前**——
/// 它们是 TrueType（glyf）轮廓，当前内核能直接加载；Noto Sans CJK 与思源黑体
/// 多为 CFF（`OTTO`）轮廓，要等 P03 落地才排得上来。
pub const FONT_CANDIDATES_LINUX: &[&str] = &[
    "wqy-microhei.ttc",
    "wqy-zenhei.ttc",
    "DroidSansFallbackFull.ttf",
    "NotoSansCJK-Regular.ttc",
    "NotoSerifCJK-Regular.ttc",
    "SourceHanSansSC-Regular.otf",
    "DejaVuSans.ttf",
    "LiberationSans-Regular.ttf",
];

/// 当前平台的候选字体文件名。
#[cfg(windows)]
pub const FONT_CANDIDATES: &[&str] = FONT_CANDIDATES_WINDOWS;
#[cfg(not(windows))]
pub const FONT_CANDIDATES: &[&str] = FONT_CANDIDATES_LINUX;

/// 家族名回退用的名单。
///
/// 文件名候选找不到时，按这些家族名扫描目录里的字体文件——发行版的命名
/// 不统一（`NotoSansCJK-Regular.ttc` / `NotoSansCJKsc-Regular.otf` /
/// `SourceHanSansSC-Regular.otf`），但**家族名是稳定的**。
pub const FONT_FAMILY_NAMES: &[&str] = &[
    "思源黑体",
    "Source Han Sans",
    "Noto Sans CJK",
    "文泉驿",
    "WenQuanYi",
    "Droid Sans Fallback",
    "黑体",
    "SimHei",
    "Microsoft YaHei",
    "微软雅黑",
];

/// 字体文件的扩展名（扫描目录时只看这些）。
const FONT_EXTENSIONS: &[&str] = &["ttf", "ttc", "otf", "otc"];

/// 字体定位器：按平台给出系统字体目录与候选策略。
pub trait FontLocator {
    /// 系统字体目录，按优先级排列。
    fn font_dirs(&self) -> Vec<PathBuf>;

    /// 在 [`FontLocator::font_dirs`] 里按候选文件名找第一个**可用**字体。
    ///
    /// **失败要带原因**，不能只回 `None`：调用方需要区分「一个候选都没见到」
    /// 与「见到了但格式不支持」——后者在 Linux 上是常态（Noto/思源是 CFF
    /// 轮廓），混成一句话会把问题掩盖掉（架构 §3.5.3 表 1、R28）。
    fn locate(&self, candidates: &[&str]) -> Result<PathBuf, FontLoadError>;

    /// 回退策略：按家族名扫描目录里的字体文件（Linux 上比文件名候选可靠）。
    fn locate_by_family(&self, families: &[&str]) -> Result<PathBuf, FontLoadError>;
}

/// 默认实现：目录表 + 文件名候选 + 家族名回退，按平台选表。
///
/// 默认用**当前平台的系统目录**；想指定别的目录（例如测试，或者宿主应用
/// 自带了字体目录）用 [`SystemFontLocator::with_dirs`]。
#[derive(Debug, Clone, Default)]
pub struct SystemFontLocator {
    /// 指定目录；`None` 表示用当前平台的系统目录。
    dirs: Option<Vec<PathBuf>>,
}

impl SystemFontLocator {
    /// 用当前平台的系统字体目录。
    pub fn new() -> SystemFontLocator {
        SystemFontLocator { dirs: None }
    }

    /// 用给定的目录（按优先级排列），不走平台默认表。
    pub fn with_dirs(dirs: Vec<PathBuf>) -> SystemFontLocator {
        SystemFontLocator { dirs: Some(dirs) }
    }
}

impl FontLocator for SystemFontLocator {
    fn font_dirs(&self) -> Vec<PathBuf> {
        match &self.dirs {
            Some(dirs) => dirs.clone(),
            None => system_font_dirs(),
        }
    }

    fn locate(&self, candidates: &[&str]) -> Result<PathBuf, FontLoadError> {
        let dirs = self.font_dirs();
        let mut unsupported: Option<FontLoadError> = None;
        let mut invalid: Option<FontLoadError> = None;
        for dir in &dirs {
            for name in candidates {
                let candidate = dir.join(name);
                if !candidate.is_file() {
                    continue;
                }
                match load_font_detailed(&candidate) {
                    Ok(_) => return Ok(candidate),
                    Err(error) => {
                        if error.is_unsupported() {
                            unsupported.get_or_insert(error);
                        } else {
                            invalid.get_or_insert(error);
                        }
                    }
                }
            }
        }
        // 一个都没见过：机器上没装这些字体。
        // 见到了但都加载不了：把「格式不支持」这个真原因带出去。
        Err(unsupported
            .or(invalid)
            .unwrap_or_else(|| FontLoadError::NotFound {
                path: probe_path(&dirs, candidates),
                message: format!("系统字体目录里没有找到候选字体（{}）", candidates.join("、")),
            }))
    }

    fn locate_by_family(&self, families: &[&str]) -> Result<PathBuf, FontLoadError> {
        let dirs = self.font_dirs();
        let mut unsupported: Option<FontLoadError> = None;
        for dir in &dirs {
            let mut files: Vec<PathBuf> = Vec::new();
            collect_font_files(dir, 0, &mut files);
            for path in files {
                let Ok(bytes) = std::fs::read(&path) else {
                    continue;
                };
                let names = family_names(&bytes);
                if !names.iter().any(|name| matches_family(name, families)) {
                    continue;
                }
                match load_font_bytes(&path, bytes) {
                    Ok(_) => return Ok(path),
                    Err(error) => {
                        if error.is_unsupported() {
                            unsupported.get_or_insert(error);
                        }
                    }
                }
            }
        }
        Err(unsupported.unwrap_or_else(|| FontLoadError::NotFound {
            path: dirs.first().cloned().unwrap_or_default(),
            message: format!("系统字体目录里没有找到家族名匹配（{}）的字体", families.join("、")),
        }))
    }
}

/// 家族名是否命中候选名单。
///
/// 双向包含都算命中：字体名常常比名单长（`Noto Sans CJK SC` 对
/// `Noto Sans CJK`），反过来名单也可能更长。比较时忽略大小写与空白。
fn matches_family(name: &str, families: &[&str]) -> bool {
    let name = normalize_family(name);
    families.iter().any(|wanted| {
        let wanted = normalize_family(wanted);
        !wanted.is_empty() && (name.contains(&wanted) || wanted.contains(&name))
    })
}

/// 家族名归一：去掉空白、统一小写。
fn normalize_family(text: &str) -> String {
    text.chars().filter(|ch| !ch.is_whitespace()).flat_map(|ch| ch.to_lowercase()).collect()
}

/// 递归收集目录里的字体文件（最多下钻三层）。
fn collect_font_files(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > 3 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            collect_font_files(&path, depth + 1, out);
            continue;
        }
        let is_font = path
            .extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| FONT_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
            .unwrap_or(false);
        if is_font {
            out.push(path);
        }
    }
}

/// 造一个「探针路径」：第一个目录 + 第一个候选文件名。
///
/// 只是为了让「没找到」这个错误也能带一个可读的路径。
fn probe_path(dirs: &[PathBuf], candidates: &[&str]) -> PathBuf {
    let name = candidates.first().copied().unwrap_or_default();
    match dirs.first() {
        Some(dir) => dir.join(name),
        None => PathBuf::from(name),
    }
}

/// 把目录表里的 `~` 展开成用户主目录。
///
/// - `~` 与 `~/…` → `home`（`home` 为 `None` 时原样保留 `~`，表示「不知道
///   用户的家目录在哪」）；
/// - 其余路径原样保留。
pub fn expand_font_dirs(dirs: &[&str], home: Option<&Path>) -> Vec<PathBuf> {
    dirs.iter().map(|dir| expand_one(dir, home)).collect()
}

/// 展开一个目录项里的 `~`。
fn expand_one(dir: &str, home: Option<&Path>) -> PathBuf {
    let Some(home) = home else {
        return PathBuf::from(dir);
    };
    if dir == "~" {
        return home.to_path_buf();
    }
    match dir.strip_prefix("~/") {
        Some(rest) => home.join(rest),
        None => PathBuf::from(dir),
    }
}

/// Linux 与国产 OS 的字体目录（`~` 已展开）。
///
/// 环境变量缺失时对应的目录会被跳过。
pub fn linux_font_dirs() -> Vec<PathBuf> {
    linux_font_dirs_with(&|name| std::env::var_os(name))
}

/// 用给定的环境变量取值函数算 Linux 的字体目录（测试用）。
pub fn linux_font_dirs_with(lookup: &dyn Fn(&str) -> Option<OsString>) -> Vec<PathBuf> {
    let home = lookup("HOME").map(PathBuf::from);
    let xdg = lookup("XDG_DATA_HOME").map(PathBuf::from);
    let mut dirs = expand_font_dirs(FONT_DIRS_LINUX, home.as_deref());
    if let Some(xdg) = xdg {
        dirs.push(xdg.join("fonts"));
    }
    dirs
}

/// Windows 的字体目录。
///
/// `%WINDIR%` 缺失时退回 `%SystemRoot%`（两者通常指向同一个目录，
/// 所以结果里去重）。
pub fn windows_font_dirs() -> Vec<PathBuf> {
    windows_font_dirs_with(&|name| std::env::var_os(name))
}

/// 用给定的环境变量取值函数算 Windows 的字体目录（测试用）。
pub fn windows_font_dirs_with(lookup: &dyn Fn(&str) -> Option<OsString>) -> Vec<PathBuf> {
    let windir = lookup("WINDIR").or_else(|| lookup("SystemRoot"));
    let mut dirs: Vec<PathBuf> = Vec::new();
    for (name, parts) in FONT_DIRS_WINDOWS {
        let base = match *name {
            "WINDIR" => windir.clone(),
            other => lookup(other),
        };
        let Some(base) = base else {
            continue;
        };
        let mut path = PathBuf::from(base);
        for part in *parts {
            path.push(part);
        }
        if !dirs.contains(&path) {
            dirs.push(path);
        }
    }
    dirs
}

/// 当前平台的系统字体目录（按优先级）。
///
/// 平台分支集中在这一个函数里：Windows 走 [`windows_font_dirs`]，
/// Linux 与国产 OS（统信 UOS、麒麟 Kylin、openEuler、Anolis、Deepin 等
/// 都是 Linux 内核）走 [`linux_font_dirs`]。
pub fn system_font_dirs() -> Vec<PathBuf> {
    #[cfg(windows)]
    {
        windows_font_dirs()
    }
    #[cfg(not(windows))]
    {
        linux_font_dirs()
    }
}
