//! 跨平台适配的静态检查护栏（架构 §3.4.6、§7.10 P08、§9.6）。
//!
//! 扫描 `crates/` 下的 Rust 源码，把「平台分支只在平台层」「`unsafe` 只在平台实现层」
//! 等约定变成可机械回归的断言。本文件实现六条规则中的 ①②④⑤⑥：
//!
//! 1. `unsafe` 边界：白名单外出现 `unsafe` 关键字即失败。
//! 2. 平台分支边界：`crates/zl-platform/src/` 外出现 `cfg(target_os/` `cfg(windows)` /
//!    `cfg(unix)` / `cfg(target_family` 即失败。
//! 3. 第三方依赖白名单：需要 `cargo metadata`，**由 CI 作业 `check-deps` 单独跑**
//!    （见 `.github/workflows/cross-platform.yml`），不在本集成测试里跑。
//! 4. 平台环境变量字面量：非 `font.rs` / `path.rs` 的生产源码出现 `"WINDIR"` 等即失败。
//! 5. 系统调用绑定边界：`extern "system"` / `extern "C"` / `#[link(name=…)]` 只许在白名单。
//! 6. `unsafe` 块的安全说明：每个 `unsafe {` 块紧邻上文必须有 `// SAFETY:`。
//!
//! 另修复 QA 实测的 G1–G5 五个漏报：跨行上下文、带空格标记、`MAIN_SEPARATOR`、
//! `windows_sys` 下划线写法、原始字符串盘符路径。
//!
//! # 两段式口径
//!
//! - 扫描仓库时排除 `tests/fixtures/`（那里是故意违规的样例，不能自己抓自己）。
//! - 测样例时把样例**内容**逐个喂给 [`scan_source`]，断言命中的编号集合包含其专属编号。
//! - 扫描器以「内容 + 路径」为输入，不自己遍历目录，样例挪位置也不会静默失效。
//!
//! # 注释与字符串处理
//!
//! 结构性规则（①②④⑥）在剥离注释与字符串后的「代码视图」上匹配，避免文档注释里的
//! `cfg(target_os = …)` 字样、`#![forbid(unsafe_code)]` 里的 `unsafe_code` 造成误报；
//! 字面量相关规则（③ 之外的环境变量、路径拼接、API 名、盘符）在保留字符串的
//! 「无注释视图」上匹配。所有注释、测试名、违规文案均为简体中文。
//!
//! # 路径拼接上下文（G1/G2/G3）的判据
//!
//! 规则文案是「**路径拼接上下文**里用了反斜杠或 .exe 字面量」。Rust 没有独立的
//! 「路径 join」语法，`.join()` 既可能是 `Path::join` 也可能是 `Vec::join`，
//! 接收者的类型在源码里静态不可判定，所以判据分三层收窄：
//!
//! - **路径类型构造器**：`Path::new` / `PathBuf::from` / `PathBuf::new` /
//!   `Path::join` / `PathBuf::join`。接收者类型就是路径类型，是最可靠的判据。
//!   标记之间允许任意空白：带空白归 G2（`Path :: new`），不带空白归 G1
//!   （`Path::new`；字面量换行到下一行也算 G1）。
//! - **方法调用 `.join(…)`**：只有方法调用形式（前面是 `.`、后面是 `(`）才算标记，
//!   再叠加「字面量**解码后**确实含反斜杠或 `.exe`」才判为路径拼接。
//! - **`MAIN_SEPARATOR`**：平台主路径分隔符，拼路径的强线索，归 G3。
//!
//! 字面量一律按**解码后**的值判定，而不是源码里的字面文本：`"\n"` 的源码文本里有
//! 反斜杠，但它的值是换行符，不是路径分隔符；`"a\\b"` 的值才是真正的反斜杠。
//!
//! 收窄后**仍然命中**：`Path::new("a\\b")`、`PathBuf::from("a\\b")`、
//! `PathBuf::new("a\\b")`、`base.join("a\\b")`、`MAIN_SEPARATOR + "sub\\dir"`。
//! 收窄后**不再命中**：`items.join("\n")`、`parts.join(", ")`——它们的接收者不是
//! 可判定的路径类型，字面量解码后也没有路径分隔符。
//!
//! # 已知边界（待加固）
//!
//! 以下三条是 QA 实测提出、主理人裁定本轮不动的观察。写在这里是为了不让后来人
//! 误以为规则已经覆盖了这些情形：
//!
//! 1. **R2 认不出否定式与组合式平台分支**：`cfg(not(target_os = "windows"))`、
//!    `cfg(any(target_os = "windows", unix))` 都不命中 R2——规则只认 `cfg(` 后面
//!    紧跟 `target_os` / `windows` / `unix` / `target_family` 的写法。
//! 2. **R6 允许 `// SAFETY:` 与 `unsafe {` 之间隔空行**：向上找注释时会跳过空行，
//!    所以「注释—空行—unsafe 块」也算「紧邻上文有说明」。
//! 3. **字面量规则对测试文件同样生效**：G1/G2/G3/G4/G5 跑在所有非白名单路径上
//!    （含 `crates/**/tests/`），只有规则 4（环境变量）限定在生产源码。
//!
//! # 已知过宽边界（待加固）
//!
//! `.join(…)` 的接收者类型要靠类型推导才能确定，静态判定需要引入完整的前端分析，
//! 本轮不做。因此「非路径集合拼接 + 路径分隔符字面量」仍会被判为 G1，例如
//! `items.join("a\\b")`。这是**过宽**（多报），不是漏报。

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

/// 允许出现 `unsafe` 与系统调用绑定的平台实现层文件（相对仓库根，架构 §9.6 白名单表）。
const IMPL_WHITELIST: &[&str] = &[
    "crates/zl-platform/src/win32.rs",
    "crates/zl-platform/src/schannel.rs",
];

/// 本文件自身：它必须写出被禁的字符串才能检查它们，全部规则豁免。
const SELF_PATH: &str = "crates/zl-platform/tests/cross_platform.rs";

/// 平台层源码目录前缀：平台分支（规则 2）在此目录下允许。
const PLATFORM_SRC_PREFIX: &str = "crates/zl-platform/src/";

/// 平台环境变量字面量（规则 4）。
const ENV_LITERALS: &[&str] = &[
    "\"WINDIR\"",
    "\"LOCALAPPDATA\"",
    "\"XDG_DATA_HOME\"",
    "\"HOME\"",
    "\"SystemRoot\"",
    "\"APPDATA\"",
];

/// 平台分支标记（规则 2）。
const CFG_MARKERS: &[&str] = &[
    "target_os",
    "windows",
    "unix",
    "target_family",
];

/// Windows 专属 API 名（G4，连字符与下划线两种写法都查）。
const WINDOWS_API_MARKERS: &[&str] = &[
    "windows-sys",
    "windows_sys",
    "winapi",
    "win_api",
    "std::os::windows",
];

/// 一条违规记录。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Violation {
    /// 规则编号：`R1` `R2` `R4` `R5` `R6` 与 `G1`–`G5`。
    pub rule: &'static str,
    /// 相对仓库根的路径（样例测试传入虚拟路径）。
    pub path: String,
    /// 行号（从 1 开始）。
    pub line: usize,
    /// 违规内容的可读描述。
    pub detail: String,
}

impl std::fmt::Display for Violation {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}:{}:{} {}", self.rule, self.path, self.line, self.detail)
    }
}

/// 判断字符是否为 Rust 标识符字符（字母、数字、下划线）。
fn is_ident(ch: char) -> bool {
    ch == '_' || ch.is_alphanumeric()
}

/// 从字符序列的 `at` 处匹配一段 ASCII 文本，成功返回结束位置。
fn eat(chars: &[char], at: usize, text: &str) -> Option<usize> {
    let pattern: Vec<char> = text.chars().collect();
    if at + pattern.len() > chars.len() {
        return None;
    }
    if chars[at..at + pattern.len()] == pattern[..] {
        Some(at + pattern.len())
    } else {
        None
    }
}

/// 跳过任意空白（含换行），供跨行记号匹配使用（G1/G2）。
fn skip_ws(chars: &[char], mut at: usize) -> usize {
    while at < chars.len() && chars[at].is_whitespace() {
        at += 1;
    }
    at
}

/// 原始字符串 `r"…"` / `r#"…"#` 的井号数量；不是原始字符串前缀则返回 `None`。
fn raw_hash_count(chars: &[char], at: usize) -> Option<usize> {
    if chars.get(at) != Some(&'r') {
        return None;
    }
    let mut index = at + 1;
    let mut hashes = 0usize;
    while chars.get(index) == Some(&'#') {
        hashes += 1;
        index += 1;
    }
    if chars.get(index) == Some(&'"') {
        Some(hashes)
    } else {
        None
    }
}

/// 生成文本的视图：注释（含文档注释）总是被空格替代（保留换行），
/// 字符串/字符字面量在 `keep_strings` 为 `true` 时原样保留、否则以空格替代。
///
/// 输出与输入逐字符等长，因此字符位置可直接用于行号换算。
fn mask(text: &str, keep_strings: bool) -> Vec<char> {
    let source: Vec<char> = text.chars().collect();
    let mut output: Vec<char> = Vec::with_capacity(source.len());
    let mut index = 0usize;
    while index < source.len() {
        match source[index] {
            '/' if source.get(index + 1) == Some(&'/') => {
                // 行注释：整行（不含换行）替换为空格。
                while index < source.len() && source[index] != '\n' {
                    output.push(' ');
                    index += 1;
                }
            }
            '/' if source.get(index + 1) == Some(&'*') => {
                // 块注释：逐字符替换，换行保留。
                output.push(' ');
                output.push(' ');
                index += 2;
                while index < source.len() {
                    if source[index] == '*' && source.get(index + 1) == Some(&'/') {
                        output.push(' ');
                        output.push(' ');
                        index += 2;
                        break;
                    }
                    output.push(if source[index] == '\n' { '\n' } else { ' ' });
                    index += 1;
                }
            }
            '"' => {
                // 普通字符串：逐字符处理转义，直到闭合引号。
                output.push('"');
                index += 1;
                let mut escaped = false;
                while index < source.len() {
                    let ch = source[index];
                    output.push(if keep_strings {
                        ch
                    } else if ch == '\n' {
                        '\n'
                    } else {
                        ' '
                    });
                    index += 1;
                    if escaped {
                        escaped = false;
                        continue;
                    }
                    if ch == '\\' {
                        escaped = true;
                    } else if ch == '"' {
                        break;
                    }
                }
            }
            'r' if raw_hash_count(&source, index).is_some() => {
                // 原始字符串：原样保留前缀，内容按 keep_strings 处理，直到 " + n 个 #。
                let hashes = raw_hash_count(&source, index).expect("已确认是原始字符串前缀");
                for _ in 0..=hashes + 1 {
                    output.push(source[index]);
                    index += 1;
                }
                while index < source.len() {
                    let ch = source[index];
                    if ch == '"' {
                        let mut tail = index + 1;
                        let mut matched = true;
                        for _ in 0..hashes {
                            if source.get(tail) != Some(&'#') {
                                matched = false;
                                break;
                            }
                            tail += 1;
                        }
                        if matched {
                            for _ in index..tail {
                                output.push(if keep_strings { '"' } else { ' ' });
                            }
                            index = tail;
                            break;
                        }
                    }
                    output.push(if keep_strings {
                        ch
                    } else if ch == '\n' {
                        '\n'
                    } else {
                        ' '
                    });
                    index += 1;
                }
            }
            ch => {
                output.push(ch);
                index += 1;
            }
        }
    }
    output
}

/// 字符位置对应的行号表（第 i 个字符所在行）。
fn char_lines(chars: &[char]) -> Vec<usize> {
    let mut lines = Vec::with_capacity(chars.len());
    let mut line = 1usize;
    for &ch in chars {
        lines.push(line);
        if ch == '\n' {
            line += 1;
        }
    }
    lines
}

/// 在文本中查找子串，返回所有起始字符位置。
fn find_all(chars: &[char], needle: &str) -> Vec<usize> {
    let pattern: Vec<char> = needle.chars().collect();
    if pattern.is_empty() || pattern.len() > chars.len() {
        return Vec::new();
    }
    (0..=chars.len() - pattern.len())
        .filter(|&at| chars[at..at + pattern.len()] == pattern[..])
        .collect()
}

/// `unsafe` 是否作为独立关键字出现（排除 `unsafe_code` 这类标识符）。
fn is_bare_unsafe(chars: &[char], at: usize) -> bool {
    let before = at.checked_sub(1).and_then(|p| chars.get(p)).copied();
    // "unsafe" 共 6 个字符，后继字符在 at + 6；排除 unsafe_code 这类标识符。
    let after = chars.get(at + 6).copied();
    before.is_none_or(|ch| !is_ident(ch)) && after.is_none_or(|ch| !is_ident(ch))
}

/// 规则 1：`unsafe` 边界（白名单外出现 `unsafe` 关键字）。
fn scan_rule_unsafe(code: &[char], lines: &[usize], path: &str, out: &mut Vec<Violation>) {
    for at in find_all(code, "unsafe") {
        if !is_bare_unsafe(code, at) {
            continue;
        }
        out.push(Violation {
            rule: "R1",
            path: path.to_string(),
            line: lines[at],
            detail: "白名单外出现了 unsafe 关键字".to_string(),
        });
    }
}

/// 规则 2：平台分支边界（允许 `cfg (` 带空格、跨行写法）。
fn scan_rule_cfg(code: &[char], lines: &[usize], path: &str, out: &mut Vec<Violation>) {
    for at in find_all(code, "cfg") {
        if at > 0 && is_ident(code[at - 1]) {
            continue;
        }
        let mut cursor = skip_ws(code, at + 3);
        if code.get(cursor) != Some(&'(') {
            continue;
        }
        cursor = skip_ws(code, cursor + 1);
        for marker in CFG_MARKERS {
            if eat(code, cursor, marker).is_some() {
                out.push(Violation {
                    rule: "R2",
                    path: path.to_string(),
                    line: lines[at],
                    detail: format!("白名单外出现了平台分支 cfg({marker})"),
                });
                break;
            }
        }
    }
}

/// 规则 4：平台环境变量字面量。
fn scan_rule_env(view: &[char], lines: &[usize], path: &str, out: &mut Vec<Violation>) {
    for literal in ENV_LITERALS {
        for at in find_all(view, literal) {
            out.push(Violation {
                rule: "R4",
                path: path.to_string(),
                line: lines[at],
                detail: format!("生产源码里出现了平台环境变量字面量 {literal}"),
            });
        }
    }
}

/// 规则 5：系统调用绑定边界（extern 块与 link 属性）。
fn scan_rule_extern(view: &[char], lines: &[usize], path: &str, out: &mut Vec<Violation>) {
    for at in find_all(view, "extern") {
        if at > 0 && is_ident(view[at - 1]) {
            continue;
        }
        let cursor = skip_ws(view, at + 6);
        for abi in ["\"system\"", "\"C\""] {
            if eat(view, cursor, abi).is_some() {
                out.push(Violation {
                    rule: "R5",
                    path: path.to_string(),
                    line: lines[at],
                    detail: format!("白名单外出现了系统调用绑定 extern {abi}"),
                });
                break;
            }
        }
    }
    for at in find_all(view, "#[link") {
        out.push(Violation {
            rule: "R5",
            path: path.to_string(),
            line: lines[at],
            detail: "白名单外出现了 #[link(name=…)] 属性".to_string(),
        });
    }
}

/// 规则 6：`unsafe` 块紧邻上文必须有 `// SAFETY:`。
///
/// 只处理 `unsafe {` 块（`unsafe fn` 等函数声明不算块）；向上收集紧邻的注释行，
/// 其中必须出现 `// SAFETY:`。白名单文件同样受本规则约束（验收⑦）。
fn scan_rule_safety(code: &[char], text: &str, lines: &[usize], path: &str, out: &mut Vec<Violation>) {
    let raw_lines: Vec<&str> = text.lines().collect();
    for at in find_all(code, "unsafe") {
        if !is_bare_unsafe(code, at) {
            continue;
        }
        let cursor = skip_ws(code, at + 6);
        if code.get(cursor) != Some(&'{') {
            continue;
        }
        let line = lines[at];
        // 从上一行向上找紧邻的注释块；空行跳过，遇代码行停止。
        let mut index = line.saturating_sub(1);
        let mut saw_safety = false;
        while index > 0 {
            let current = raw_lines.get(index - 1).copied().unwrap_or("").trim();
            if current.is_empty() {
                index -= 1;
                continue;
            }
            if !current.starts_with("//") {
                break;
            }
            if current.contains("SAFETY:") {
                saw_safety = true;
            }
            index -= 1;
        }
        if !saw_safety {
            out.push(Violation {
                rule: "R6",
                path: path.to_string(),
                line,
                detail: "unsafe 块的紧邻上文没有 // SAFETY: 注释".to_string(),
            });
        }
    }
}

/// `at` 处的 `join` 是否是**方法调用**：前面是 `.`、后面是 `(`。
///
/// 只有方法调用形式才算路径拼接标记：光看 `join` 三个字母会撞上函数名、字段名，
/// 更撞上 `Vec::join` 这类**非路径**拼接。
fn is_join_method_call(chars: &[char], at: usize) -> bool {
    // 标识符边界：`join` 后面不能还是标识符字符（排除 `join_all`）。
    // "join" 共 4 个字符，后继字符在 at + 4。
    if let Some(next) = chars.get(at + 4) {
        if is_ident(*next) {
            return false;
        }
    }
    // 前面必须是 `.`（允许 `base . join(...)` 这种带空格的写法）。
    let mut index = at;
    while index > 0 && chars[index - 1].is_whitespace() {
        index -= 1;
    }
    if index == 0 || chars[index - 1] != '.' {
        return false;
    }
    // 后面必须是 `(`（允许 `join (`）。
    let mut cursor = at + 4;
    while cursor < chars.len() && chars[cursor].is_whitespace() {
        cursor += 1;
    }
    chars.get(cursor) == Some(&'(')
}

/// 起始双引号之前的原始字符串前缀长度（`r` 加若干井号）；不是原始字符串则返回 0。
fn raw_prefix_len(chars: &[char], quote_at: usize) -> usize {
    let mut index = quote_at;
    while index > 0 && chars[index - 1] == '#' {
        index -= 1;
    }
    if index == 0 || chars[index - 1] != 'r' {
        return 0;
    }
    let start = index - 1;
    // 前缀不能是别的标识符的一部分（如 `foo r"…"` 里的 `r`）。
    let before = start.checked_sub(1).and_then(|p| chars.get(p)).copied();
    if before.is_some_and(is_ident) {
        return 0;
    }
    quote_at - start
}

/// 把字符串字面量的**源码内容**解码成它代表的值。
///
/// 普通字符串按 Rust 的转义规则解码（`\\`→`\`、`\n`→换行、`\t`→制表、
/// `\xNN` / `\u{…}`→对应码点…）；原始字符串（`r"…"` / `r#"…"#`）没有转义，
/// 内容原样保留。未知转义（如 `\b`）与非法码点保留反斜杠本身：这种写法编译器会拒绝，
/// 护栏宁可多看一眼，也不要把潜在的路径分隔符当成无害字符。
fn decode_literal(content: &str, raw: bool) -> String {
    if raw {
        return content.to_string();
    }
    let chars: Vec<char> = content.chars().collect();
    let mut out = String::new();
    let mut index = 0usize;
    while index < chars.len() {
        let ch = chars[index];
        if ch != '\\' {
            out.push(ch);
            index += 1;
            continue;
        }
        let Some(&next) = chars.get(index + 1) else {
            // 末尾孤立的反斜杠：原样保留。
            out.push('\\');
            break;
        };
        match next {
            'n' => out.push('\n'),
            'r' => out.push('\r'),
            't' => out.push('\t'),
            '0' => out.push('\0'),
            '\\' => out.push('\\'),
            '"' => out.push('"'),
            '\'' => out.push('\''),
            'x' => {
                // \xNN：两位十六进制。
                let end = chars.len().min(index + 4);
                let hex: String = if index + 2 <= end {
                    chars[index + 2..end].iter().collect()
                } else {
                    String::new()
                };
                if hex.len() == 2 {
                    if let Ok(value) = u32::from_str_radix(&hex, 16) {
                        if let Some(decoded) = char::from_u32(value) {
                            out.push(decoded);
                        }
                    }
                }
                index += 4;
                continue;
            }
            'u' => {
                // \u{…}：和上面的 \xNN 一样，必须把码点推入输出，
                // 否则 "\u{5c}" 解码后是空串，下游 contains('\\') 会漏报。
                let mut cursor = index + 2;
                if chars.get(cursor) == Some(&'{') {
                    cursor += 1;
                    let start = cursor;
                    while cursor < chars.len() && chars[cursor] != '}' {
                        cursor += 1;
                    }
                    let hex: String = chars[start..cursor].iter().collect();
                    let decoded = u32::from_str_radix(&hex, 16)
                        .ok()
                        .and_then(char::from_u32);
                    match decoded {
                        Some(ch) => out.push(ch),
                        // 空串、非十六进制、超出范围或落在代理区的码点：
                        // 按「未知转义」的既有口径保留反斜杠，宁可多报也不静默漏掉。
                        None => {
                            out.push('\\');
                            out.push(next);
                        }
                    }
                    index = (cursor + 1).min(chars.len());
                    continue;
                }
                out.push('\\');
                out.push(next);
                index += 2;
                continue;
            }
            _ => {
                out.push('\\');
                out.push(next);
                index += 2;
                continue;
            }
        }
        index += 2;
    }
    out
}

/// 路径拼接标记：返回（结束位置，是否带多余空白，编号）。
///
/// 标记分三类，详见模块文档「路径拼接上下文（G1/G2/G3）的判据」：
/// 路径类型构造器、方法调用 `.join(…)`、`MAIN_SEPARATOR`。
fn match_path_marker(chars: &[char], at: usize) -> Option<(usize, bool, &'static str)> {
    // 标识符边界：标记前不能还是标识符字符（排除 `MyPath::new` 里的 `Path`）。
    if at > 0 && is_ident(chars[at - 1]) {
        return None;
    }
    // 路径类型构造器：接收者类型就是路径类型，是最可靠的判据。
    // 候选按「长前缀优先」排列（`PathBuf` 必须排在 `Path` 前面）。
    // 注意：任何一步匹配失败都只能 `continue` 到下一个候选，不能提前 `return None`
    // ——否则后面的候选不可达（旧实现正是这样让 PathBuf 两项漏报的）。
    for (prefix, tail) in [
        ("PathBuf", "from"),
        ("PathBuf", "new"),
        ("PathBuf", "join"),
        ("Path", "new"),
        ("Path", "join"),
    ] {
        let Some(mut cursor) = eat(chars, at, prefix) else {
            continue;
        };
        let before = cursor;
        cursor = skip_ws(chars, cursor);
        let mut spaced = cursor > before;
        let Some(next) = eat(chars, cursor, "::") else {
            continue;
        };
        cursor = next;
        let before2 = cursor;
        cursor = skip_ws(chars, cursor);
        spaced |= cursor > before2;
        let Some(next) = eat(chars, cursor, tail) else {
            continue;
        };
        cursor = next;
        // 构造器带空白（`Path :: new`）归 G2，其余（含跨行取字面量）归 G1。
        return Some((cursor, spaced, "G1"));
    }
    // 方法调用 `.join(…)`：接收者类型静态不可判定，收窄到方法调用形式；
    // 是否真的算路径拼接，还要看字面量解码后有没有路径分隔符（见 `scan_path_join`）。
    if let Some(cursor) = eat(chars, at, "join") {
        if is_join_method_call(chars, at) {
            return Some((cursor, false, "G1"));
        }
    }
    // 平台主路径分隔符：拼路径的强线索。
    if let Some(cursor) = eat(chars, at, "MAIN_SEPARATOR") {
        return Some((cursor, false, "G3"));
    }
    None
}

/// 从标记之后向后找第一个双引号字符串字面量；遇语句边界则放弃。
fn find_literal_after(chars: &[char], from: usize, limit: usize) -> Option<(usize, usize)> {
    let end = (from + limit).min(chars.len());
    let mut index = from;
    while index < end {
        match chars[index] {
            ';' | '{' | '}' => return None,
            '"' => {
                let start = index;
                index += 1;
                let mut escaped = false;
                while index < chars.len() {
                    if !escaped && chars[index] == '"' {
                        return Some((start, index + 1));
                    }
                    escaped = !escaped && chars[index] == '\\';
                    index += 1;
                }
                return None;
            }
            _ => index += 1,
        }
    }
    None
}

/// G1/G2/G3：路径拼接上下文里的反斜杠或 .exe 字面量（跨行记号匹配）。
///
/// 判据是字面量**解码后**的值，不是源码里的字面文本：`"\n"` 的源码文本里有
/// 反斜杠，但它的值是换行符，不是路径分隔符；`"a\\b"` 的值才是真正的反斜杠。
/// 这条判据同时把「非路径的字符串拼接」挡在外面——集合拼字符串的接收者不是
/// 可判定的路径类型，字面量里也没有路径分隔符。
fn scan_path_join(view: &[char], lines: &[usize], path: &str, out: &mut Vec<Violation>) {
    for (at, _) in view.iter().enumerate() {
        let Some((end, spaced, base_rule)) = match_path_marker(view, at) else {
            continue;
        };
        let Some((start, literal_end)) = find_literal_after(view, end, 160) else {
            continue;
        };
        let source: String = view[start + 1..literal_end - 1].iter().collect();
        let content = decode_literal(&source, raw_prefix_len(view, start) > 0);
        let has_backslash = content.contains('\\');
        let has_exe = content.contains(".exe");
        if !has_backslash && !has_exe {
            continue;
        }
        // MAIN_SEPARATOR 命中 G3；带空白的标记命中 G2；其余（含跨行）命中 G1。
        let rule = if base_rule == "G3" {
            "G3"
        } else if spaced {
            "G2"
        } else {
            base_rule
        };
        out.push(Violation {
            rule,
            path: path.to_string(),
            line: lines[at],
            detail: format!("路径拼接上下文里用了反斜杠或 .exe 字面量：{content}"),
        });
    }
}

/// G4：Windows 专属 API 名（连字符 / 下划线两种写法）。
fn scan_windows_api(view: &[char], lines: &[usize], path: &str, out: &mut Vec<Violation>) {
    for marker in WINDOWS_API_MARKERS {
        for at in find_all(view, marker) {
            out.push(Violation {
                rule: "G4",
                path: path.to_string(),
                line: lines[at],
                detail: format!("出现了 Windows 专属 API 名 {marker}"),
            });
        }
    }
}

/// G5：盘符路径——普通字符串 `"C:\\` 与原始字符串 `r"C:\` 两种写法都抓。
fn scan_drive_path(view: &[char], lines: &[usize], path: &str, out: &mut Vec<Violation>) {
    // 普通字符串：源码里两个反斜杠。
    for at in find_all(view, "\"C:\\\\") {
        out.push(Violation {
            rule: "G5",
            path: path.to_string(),
            line: lines[at],
            detail: "硬编码了盘符路径（普通字符串）".to_string(),
        });
    }
    // 原始字符串：源码里一个反斜杠，r / r# / r## 前缀均可。
    for (at, _) in view.iter().enumerate() {
        let Some(hashes) = raw_hash_count(view, at) else {
            continue;
        };
        let cursor = at + 1 + hashes + 1;
        if eat(view, cursor, "C:\\").is_some() {
            out.push(Violation {
                rule: "G5",
                path: path.to_string(),
                line: lines[at],
                detail: "硬编码了盘符路径（原始字符串）".to_string(),
            });
        }
    }
}

/// 核心扫描器：按「文件内容 + 路径」返回违规列表，不遍历目录。
///
/// `path` 用于判定豁免范围（白名单、平台层、生产源码）与生成违规信息；
/// 测试把样例内容连同虚拟路径喂进来即可，不依赖样例的物理位置。
pub fn scan_source(text: &str, path: &str) -> Vec<Violation> {
    if path == SELF_PATH {
        return Vec::new();
    }
    let in_whitelist = IMPL_WHITELIST.contains(&path);
    let in_platform_src = path.starts_with(PLATFORM_SRC_PREFIX);
    let in_env_exempt = path == "crates/zl-platform/src/font.rs"
        || path == "crates/zl-platform/src/path.rs";
    let in_production_src = path.contains("/src/");

    let raw: Vec<char> = text.chars().collect();
    let lines = char_lines(&raw);
    let code = mask(text, false);
    let view = mask(text, true);
    let mut out = Vec::new();

    if !in_whitelist {
        scan_rule_unsafe(&code, &lines, path, &mut out);
        scan_rule_extern(&view, &lines, path, &mut out);
        scan_windows_api(&view, &lines, path, &mut out);
        scan_drive_path(&view, &lines, path, &mut out);
        scan_path_join(&view, &lines, path, &mut out);
    }
    if !in_platform_src {
        scan_rule_cfg(&code, &lines, path, &mut out);
    }
    if in_production_src && !in_env_exempt {
        scan_rule_env(&view, &lines, path, &mut out);
    }
    // 规则 6 不豁免白名单：win32.rs / schannel.rs 的每个 unsafe 块都必须带 SAFETY。
    scan_rule_safety(&code, text, &lines, path, &mut out);

    out.sort_by(|left, right| left.line.cmp(&right.line).then_with(|| left.rule.cmp(right.rule)));
    out
}

/// 仓库根目录。
fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("应当能定位到仓库根")
        .to_path_buf()
}

/// 收集 `crates/` 下所有 `.rs`，但排除 `tests/fixtures/`（故意违规的样例）。
fn collect_sources(root: &Path) -> Vec<PathBuf> {
    let crates_dir = root.join("crates");
    assert!(crates_dir.is_dir(), "仓库里应当有 crates 目录：{}", crates_dir.display());
    let mut out = Vec::new();
    let mut stack = vec![crates_dir];
    while let Some(dir) = stack.pop() {
        let entries = std::fs::read_dir(&dir).unwrap_or_else(|e| panic!("读不了 {}：{e}", dir.display()));
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if path.file_name().and_then(|name| name.to_str()) == Some("fixtures") {
                    continue;
                }
                stack.push(path);
            } else if path.extension().map(|ext| ext == "rs").unwrap_or(false) {
                out.push(path);
            }
        }
    }
    out.sort();
    out
}

/// 相对仓库根的路径（用于比对豁免名单与生成违规信息）。
fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root).unwrap_or(path).to_string_lossy().replace('\\', "/")
}

/// 样例目录：故意违规的 `.rs` 放这里，Cargo 不会把它当测试目标编译。
fn fixtures_dir(root: &Path) -> PathBuf {
    root.join("crates/zl-platform/tests/fixtures")
}

/// 从样例首行注释里解析它专属的期望规则编号。
fn expected_rule(text: &str) -> Option<&str> {
    let marker = "期望规则：";
    let line = text.lines().find(|line| line.contains(marker))?;
    let start = line.find(marker)? + marker.len();
    let rest = line[start..].trim();
    let rule = rest.split_whitespace().next()?;
    if rule.starts_with('R') || rule.starts_with('G') {
        Some(rule)
    } else {
        None
    }
}

#[test]
fn 扫描当前仓库零违规() {
    let root = repo_root();
    let mut problems = Vec::new();
    for path in collect_sources(&root) {
        let name = relative(&root, &path);
        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("读不了 {}：{e}", path.display()));
        problems.extend(scan_source(&text, &name));
    }
    assert!(
        problems.is_empty(),
        "跨平台护栏：当前仓库不应触发规则：\n{}",
        problems.iter().map(ToString::to_string).collect::<Vec<_>>().join("\n")
    );
}

#[test]
fn 六条规则与五个漏报的样例逐个命中专属编号() {
    let root = repo_root();
    let dir = fixtures_dir(&root);
    let mut checked = 0usize;
    let mut entries: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("读不了样例目录 {}：{e}", dir.display()))
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().map(|ext| ext == "rs").unwrap_or(false))
        .collect();
    entries.sort();
    for path in entries {
        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("读不了样例 {}：{e}", path.display()));
        let Some(expected) = expected_rule(&text) else {
            panic!("样例没有声明期望规则编号：{}", path.display());
        };
        // 虚拟路径放在生产源码目录下，确保规则 4 等也会生效。
        let hits = scan_source(&text, "crates/demo/src/sample.rs");
        assert!(
            hits.iter().any(|hit| hit.rule == expected),
            "样例 {} 的违规没被规则 {expected} 命中；实际命中：{hits:?}",
            path.display()
        );
        checked += 1;
    }
    // 六条规则（规则 3 的样例是 .toml，见下方测试）+ G1–G5，共 10 个 .rs 样例。
    assert_eq!(checked, 10, "RS 违规样例数量不对");
}

#[test]
fn 规则三由_ci_作业_check_deps_覆盖() {
    let root = repo_root();
    // 规则 3 需要 cargo metadata，不进集成测试；CI 配置必须体现两个作业名。
    let config = std::fs::read_to_string(root.join(".github/workflows/cross-platform.yml"))
        .expect("应当有跨平台 CI 配置");
    assert!(config.contains("check-platform:"), "CI 缺 check-platform 作业");
    assert!(config.contains("check-deps:"), "CI 缺 check-deps 作业");
    assert!(
        config.contains("cargo test --offline -p zl-platform --test cross_platform"),
        "check-platform 作业没跑本集成测试"
    );
    assert!(config.contains("Cargo.lock"), "check-deps 作业没检查依赖锁文件");

    // 违规样例本身确实含第三方依赖，作为规则 3 的反面教材。
    let sample = std::fs::read_to_string(fixtures_dir(&root).join("r3_third_party_dep.toml"))
        .expect("应当有规则 3 的违规样例");
    assert!(sample.contains("some-unapproved-crate"), "样例没有第三方依赖");
}

#[test]
fn 扫描器按内容输入且路径豁免生效() {
    let text = "fn demo() { unsafe { let _ = 1; } }\n";
    let hits = scan_source(text, "crates/demo/src/sample.rs");
    assert!(hits.iter().any(|hit| hit.rule == "R1"), "非白名单路径应命中 R1");
    let exempt = scan_source(text, "crates/zl-platform/src/win32.rs");
    assert!(!exempt.iter().any(|hit| hit.rule == "R1"), "白名单路径不应命中 R1");
}

#[test]
fn win32_与_schannel_的每个_unsafe_块都带_safety() {
    let root = repo_root();
    for name in IMPL_WHITELIST {
        let text = std::fs::read_to_string(root.join(name))
            .unwrap_or_else(|e| panic!("读不了 {name}：{e}"));
        let hits = scan_source(&text, name);
        assert!(
            hits.iter().all(|hit| hit.rule != "R6"),
            "{name} 不应有缺 SAFETY 的 unsafe 块：{hits:?}"
        );
        // 确保确实扫到了 unsafe 块，而不是空文件蒙混过关。
        let code = mask(&text, false);
        assert!(
            find_all(&code, "unsafe").iter().any(|&at| is_bare_unsafe(&code, at)),
            "{name} 应当至少有一个 unsafe 块"
        );
    }
}

#[test]
fn 豁免名单里的文件确实存在() {
    let root = repo_root();
    for name in IMPL_WHITELIST {
        assert!(root.join(name).is_file(), "豁免文件不存在：{name}");
    }
    assert!(root.join(SELF_PATH).is_file(), "本测试文件应在预期路径");
}

#[test]
fn fixtures_目录下没有_main_rs() {
    // 若误建 main.rs，Cargo 会把整个 fixtures 目录当成测试目标，故意违规的样例就会被编译。
    let root = repo_root();
    let dir = fixtures_dir(&root);
    assert!(!dir.join("main.rs").exists(), "fixtures 目录下不许有 main.rs");
    assert!(dir.is_dir(), "样例目录应当存在：{}", dir.display());
}

// ============================================================ 路径拼接判据的回归
//
// 下面几条锁住 QA 实测报出的两处缺陷的修法：
// 1. `PathBuf::from` / `PathBuf::new` 必须与 `Path::new` 同等命中 G1
//    （旧实现的标记表里列了它们，但前缀匹配后提前 `return None`，那两项不可达）。
// 2. 非路径的字符串拼接不得命中路径拼接规则
//    （旧的 `join` 是无条件标记，加上按源码文本判反斜杠，`"\n"` 会被误判）。

/// 样例源码：路径类型构造器里的反斜杠字面量。
fn 构造器样例(标记: &str) -> String {
    format!("fn p() {{ let _ = {标记}(\"a\\\\b\"); }}")
}

#[test]
fn pathbuf_写法与_path_new_同等命中_g1() {
    for marker in ["Path::new", "PathBuf::from", "PathBuf::new"] {
        let text = 构造器样例(marker);
        let hits = scan_source(&text, "crates/demo/src/sample.rs");
        assert!(
            hits.iter().any(|hit| hit.rule == "G1"),
            "{marker} 里的反斜杠应命中 G1，实际命中：{hits:?}\n样例：\n{text}"
        );
    }
}

#[test]
fn 带空白的构造器归_g2_而不是_g1() {
    for marker in ["Path :: new", "PathBuf :: from", "PathBuf :: new"] {
        let text = 构造器样例(marker);
        let hits = scan_source(&text, "crates/demo/src/sample.rs");
        assert!(
            hits.iter().any(|hit| hit.rule == "G2"),
            "{marker} 应命中 G2，实际命中：{hits:?}\n样例：\n{text}"
        );
        assert!(
            !hits.iter().any(|hit| hit.rule == "G1"),
            "{marker} 不该命中 G1，实际命中：{hits:?}\n样例：\n{text}"
        );
    }
}

#[test]
fn 真正的路径_join_仍然命中_g1() {
    // `join` 收窄到方法调用形式后，真正的路径拼接不能被一起收掉。
    let text = "fn p() { let _ = base.join(\"a\\\\b\"); }";
    let hits = scan_source(text, "crates/demo/src/sample.rs");
    assert!(
        hits.iter().any(|hit| hit.rule == "G1"),
        "base.join(\"a\\\\b\") 应命中 G1，实际命中：{hits:?}\n样例：\n{text}"
    );
}

#[test]
fn 非路径的字符串拼接不命中路径拼接规则() {
    // `"\n"` 的源码文本里有反斜杠，但解码后是换行符，不是路径分隔符。
    for text in [
        "fn p() { let _ = items.join(\"\\n\"); }",
        "fn p() { let _ = parts.join(\", \"); }",
    ] {
        let hits = scan_source(text, "crates/demo/src/sample.rs");
        assert!(
            hits.is_empty(),
            "非路径的字符串拼接不该命中任何规则，实际命中：{hits:?}\n样例：\n{text}"
        );
    }
}

#[test]
fn 主分隔符仍然命中_g3() {
    let text = "fn p() { let _ = MAIN_SEPARATOR + \"sub\\\\dir\"; }";
    let hits = scan_source(text, "crates/demo/src/sample.rs");
    assert!(
        hits.iter().any(|hit| hit.rule == "G3"),
        "MAIN_SEPARATOR 应命中 G3，实际命中：{hits:?}\n样例：\n{text}"
    );
    assert!(
        !hits.iter().any(|hit| hit.rule == "G1"),
        "MAIN_SEPARATOR 应归 G3 而非 G1，实际命中：{hits:?}\n样例：\n{text}"
    );
}

#[test]
fn unicode_转义的反斜杠也应命中_g1() {
    // `\u{…}` 与 `\xNN` 都是 Rust 的转义写法，解码后是同一个字符，口径必须一致。
    // 最后一项顺带锁住「转义后面还有路径文本」的场景。
    for escape in ["\\u{5c}", "\\u{5C}", "\\u{005c}", "\\x5c", "\\u{5c}tool"] {
        let text = format!("fn p() {{ let _ = Path::new(\"{escape}\"); }}");
        let hits = scan_source(&text, "crates/demo/src/sample.rs");
        assert!(
            hits.iter().any(|hit| hit.rule == "G1"),
            "{escape} 解码后是反斜杠，应命中 G1，实际命中：{hits:?}\n样例：\n{text}"
        );
    }
}
