//! P08 跨平台护栏的**对抗性**独立验证。
//!
//! # 独立性口径
//!
//! 工程师的样例在 `crates/zl-platform/tests/fixtures/`（10 个 .rs + 1 个 .toml）。
//! 本文件**一个都不复用**：所有违规样例现造在 `qa_p08/qa_p08_samples.txt`，
//! 逐条喂给扫描器。这样「工程师的样例能过」不能替代「规则真的能抓到东西」。
//!
//! 样例为什么放在 `.txt` 而不是 `.rs`：护栏的「当前仓库零违规」用例会扫描
//! `crates/` 下所有 `.rs`，而 R5 / G1–G5 这几条规则跑在**保留字符串**的视图上——
//! 如果我把 `extern "system"`、`Path::new("C:\\…")` 这类违规字面量直接写进本
//! `.rs` 文件里，本文件自己就会被扫成违规。放进 `.txt`（扫描器不收）既避免了
//! 自触发，又让样例内容保持原样。
//!
//! 尤其验证三件工程师自测**没有**证明的事：
//!
//! 1. **命中集合**：一个样例同时含多种违规时，断言命中集合**包含**期望编号，
//!    并断言 R2 只命中一次——防止「靠另一条规则蒙混命中」造成假绿。
//! 2. **反向不误报**：带 `// SAFETY:` 的 unsafe 块、`forbid(unsafe_code)` 属性、
//!    文档注释里的 `cfg(target_os = …)` 字样、合规的路径拼接，都**不应**触发。
//! 3. **豁免口径正确**：`zl-platform/src/font.rs` 与 `path.rs` 里的环境变量
//!    字面量**不**触发 R4，其它生产源码里的**要**触发。
//!
//! # 本轮实测报出的两处护栏缺陷
//!
//! 文件末尾有两条断言在 P08 交付时**失败**，是 QA 报给工程师的缺陷证据：
//!
//! - **漏报**：`PathBuf::from` / `PathBuf::new` 里的反斜杠字面量**不**命中 G1，
//!   而写法几乎一样的 `Path::new` 命中——扫描器的路径拼接标记表里列了 PathBuf，
//!   但那段代码不可达。
//! - **误报**：非路径的字符串拼接（集合 `join` 一个换行符）**会**被判成 G1，
//!   护栏因此会在完全正常的代码上失败（本文件最初就踩了这个坑）。
//!
//! 两条断言表达的是规则**按其自身文案应当具备的行为**，修好后应当转绿。

#![forbid(unsafe_code)]

#[path = "cross_platform.rs"]
mod guard;

use guard::scan_source;

/// 自造样例全文。格式：`@@ 名称` 开头的一段就是该样例的源码。
const SAMPLES: &str = include_str!("qa_p08/qa_p08_samples.txt");

/// 取出一个自造样例的源码文本。
fn sample(name: &str) -> String {
    let mut current_name = "";
    let mut current = String::new();
    let mut found: Option<String> = None;
    for line in SAMPLES.lines() {
        if let Some(rest) = line.strip_prefix("@@ ") {
            if current_name == name {
                found = Some(std::mem::take(&mut current));
            }
            current_name = rest;
            current.clear();
            continue;
        }
        current.push_str(line);
        current.push('\n');
    }
    if current_name == name {
        found = Some(current);
    }
    found.unwrap_or_else(|| panic!("找不到样例 {name}"))
}

/// 命中编号集合（去重）。
fn rules_of(text: &str, path: &str) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    for hit in scan_source(text, path) {
        if !out.contains(&hit.rule) {
            out.push(hit.rule);
        }
    }
    out
}

/// 断言命中集合包含指定编号。
fn assert_hit(text: &str, path: &str, want: &str, label: &str) {
    let rules = rules_of(text, path);
    assert!(
        rules.contains(&want),
        "{label}：应命中 {want}，实际命中集合 = {rules:?}\n样例：\n{text}"
    );
}

/// 断言**不**命中指定编号。
fn assert_miss(text: &str, path: &str, unwanted: &str, label: &str) {
    let rules = rules_of(text, path);
    assert!(
        !rules.contains(&unwanted),
        "{label}：不应命中 {unwanted}，实际命中集合 = {rules:?}\n样例：\n{text}"
    );
}

/// 普通的生产源码路径：既不在平台层、也不在环境变量豁免名单里。
const PROD: &str = "crates/zl-text/src/qa_probe.rs";
/// 平台层源码路径。
const PLATFORM: &str = "crates/zl-platform/src/qa_probe.rs";

// ============================================================ 规则 ① unsafe 边界

#[test]
fn r1_白名单外的_unsafe_命中_r1() {
    let text = sample("s1_unsafe_block");
    assert_hit(&text, PROD, "R1", "白名单外的 unsafe 块");
    // 同一段代码放到白名单文件里，R1 不该命中（unsafe 本身在那里是允许的）。
    assert_miss(&text, "crates/zl-platform/src/win32.rs", "R1", "白名单内的 unsafe 块");
    assert_miss(&text, "crates/zl-platform/src/schannel.rs", "R1", "白名单内的 unsafe 块");
}

#[test]
fn r1_unsafe_fn_声明也算违规但_forbid_属性不算() {
    assert_hit(&sample("s2_unsafe_fn"), PROD, "R1", "unsafe fn 声明");
    // `#![forbid(unsafe_code)]` 里的 unsafe_code 是标识符，不是关键字，不该命中。
    let clean = sample("s23_clean_code");
    assert_miss(&clean, PROD, "R1", "forbid(unsafe_code) 属性");
}

// ============================================================ 规则 ② 平台分支

#[test]
fn r2_四种平台标记都命中_r2() {
    for name in ["s3_cfg_os", "s4_cfg_windows", "s5_cfg_unix", "s6_cfg_family"] {
        assert_hit(&sample(name), PROD, "R2", name);
    }
}

#[test]
fn r2_平台层豁免且文档注释不误报() {
    let text = sample("s3_cfg_os");
    // 平台层允许平台分支。
    assert_miss(&text, PLATFORM, "R2", "平台层里的平台分支");
    // 文档注释里写 `cfg(target_os = …)` 只是说明文字，不该命中。
    assert_miss(&sample("s7_cfg_in_doc"), PROD, "R2", "文档注释里的平台分支字样");
}

// ============================================================ 规则 ④ 环境变量

#[test]
fn r4_生产源码里的环境变量字面量命中_r4() {
    let text = sample("s8_env_literal");
    assert_hit(&text, PROD, "R4", "生产源码里的环境变量");
    // 三个环境变量各命中一次。
    let count = scan_source(&text, PROD).iter().filter(|hit| hit.rule == "R4").count();
    assert_eq!(count, 3, "样例里的三个环境变量应各命中一次，实际 {count} 次");
}

#[test]
fn r4_字体与路径两文件的豁免口径正确() {
    let text = sample("s8_env_literal");
    // 豁免名单里的两个文件不该命中。
    assert_miss(&text, "crates/zl-platform/src/font.rs", "R4", "font.rs 豁免");
    assert_miss(&text, "crates/zl-platform/src/path.rs", "R4", "path.rs 豁免");
    // 其它生产源码必须命中——豁免不能扩大。
    assert_hit(&text, "crates/zl-platform/src/other.rs", "R4", "平台层其它文件不豁免");
    assert_hit(&text, PROD, "R4", "zl-text 生产源码不豁免");
}

#[test]
fn r4_豁免是必要的_字体文件本身确实含环境变量() {
    // 豁免不能是空转：如果 font.rs 里根本没有环境变量字面量，豁免就没意义。
    let font_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join("font.rs");
    let text = std::fs::read_to_string(&font_path).expect("应当能读 font.rs");
    assert!(text.contains("HOME"), "font.rs 应当真的用到 HOME");
    assert!(text.contains("XDG_DATA_HOME"), "font.rs 应当真的用到 XDG_DATA_HOME");
    // 读到的真文件扫下来仍然零 R4（豁免生效）。
    let hits = scan_source(&text, "crates/zl-platform/src/font.rs");
    assert!(!hits.iter().any(|hit| hit.rule == "R4"), "font.rs 不该触发 R4：{hits:?}");
}

#[test]
fn r4_只作用于生产源码路径() {
    // 规则 4 作用于「路径含 /src/」的生产源码；测试目录不触发。
    assert_miss(&sample("s8_env_literal"), "crates/zl-text/tests/qa_probe.rs", "R4", "测试目录不触发");
}

// ============================================================ 规则 ⑤ 系统调用绑定

#[test]
fn r5_extern_与_link_命中_r5() {
    assert_hit(&sample("s9_sys_binding_system"), PROD, "R5", "system ABI 绑定");
    assert_hit(&sample("s10_sys_binding_c"), PROD, "R5", "C ABI 绑定");
    assert_hit(&sample("s11_sys_binding_link"), PROD, "R5", "link 属性");
}

#[test]
fn r5_白名单内不命中() {
    let text = sample("s11_sys_binding_link");
    assert_miss(&text, "crates/zl-platform/src/win32.rs", "R5", "白名单 win32.rs");
    assert_miss(&text, "crates/zl-platform/src/schannel.rs", "R5", "白名单 schannel.rs");
}

// ============================================================ 规则 ⑥ SAFETY 注释

#[test]
fn r6_unsafe_块缺_safety_注释命中_r6() {
    assert_hit(&sample("s12_unsafe_no_note"), PROD, "R6", "缺 SAFETY 的 unsafe 块");
}

#[test]
fn r6_带_safety_注释的_unsafe_块不命中_r6() {
    let text = sample("s13_unsafe_with_note");
    assert_miss(&text, PROD, "R6", "带 SAFETY 的 unsafe 块");
    // 但 R1 仍要命中——两条规则彼此独立，不能因为有 SAFETY 就放过 R1。
    assert_hit(&text, PROD, "R1", "带 SAFETY 但在白名单外仍违反 R1");
}

#[test]
fn r6_白名单文件里的_unsafe_块也必须有_safety() {
    // 规则 6 不豁免白名单：win32.rs / schannel.rs 的每个 unsafe 块都要带 SAFETY。
    let missing = sample("s12_unsafe_no_note");
    assert_hit(&missing, "crates/zl-platform/src/win32.rs", "R6", "白名单内缺 SAFETY");
    let present = sample("s13_unsafe_with_note");
    assert_miss(&present, "crates/zl-platform/src/win32.rs", "R6", "白名单内有 SAFETY");
    // R1 在白名单内不命中。
    assert_miss(&present, "crates/zl-platform/src/win32.rs", "R1", "白名单内有 SAFETY 时 R1 不命中");
}

// ============================================================ 反向验证：多违规样例

#[test]
fn 反向验证_多违规样例的命中集合包含各自编号() {
    // 一个样例塞多种违规，逐条断言编号都在命中集合里——
    // 防止「只靠某一条规则蒙混命中」的假绿。
    let text = sample("s22_mixed_violations");
    let rules = rules_of(&text, PROD);
    for want in ["R1", "R2", "R4", "R5", "R6"] {
        assert!(rules.contains(&want), "多违规样例应命中 {want}，实际 = {rules:?}");
    }
    // 文档注释里的平台分支字样没有被算成 R2：R2 只应命中真正的平台分支一次。
    let r2 = scan_source(&text, PROD).iter().filter(|hit| hit.rule == "R2").count();
    assert_eq!(r2, 1, "R2 只应命中真正的平台分支一次，实际 {r2} 次");
    // R4 也只应命中文档外那一个环境变量一次。
    let r4 = scan_source(&text, PROD).iter().filter(|hit| hit.rule == "R4").count();
    assert_eq!(r4, 1, "R4 应命中一次，实际 {r4} 次");
}

#[test]
fn 反向验证_合规代码不产生任何命中() {
    let text = sample("s23_clean_code");
    let rules = rules_of(&text, PROD);
    assert!(rules.is_empty(), "合规代码不应有任何命中，实际 = {rules:?}\n样例：\n{text}");
}

// ============================================================ G1–G5

#[test]
fn g1_路径拼接里的反斜杠命中_g1() {
    assert_hit(&sample("s14_path_backslash"), PROD, "G1", "路径拼接里的反斜杠");
}

#[test]
fn g1_跨行写法也命中() {
    assert_hit(&sample("s15_path_multiline"), PROD, "G1", "跨行的路径拼接");
}

#[test]
fn g2_标记带空格命中_g2() {
    let text = sample("s16_path_spaced");
    assert_hit(&text, PROD, "G2", "带空格的路径标记");
    // G2 与 G1 是不同编号：不能靠 G1 蒙混。
    assert_miss(&text, PROD, "G1", "带空格的标记应归 G2 而非 G1");
}

#[test]
fn g3_主分隔符命中_g3() {
    let text = sample("s17_main_separator");
    assert_hit(&text, PROD, "G3", "主分隔符");
    assert_miss(&text, PROD, "G1", "主分隔符应归 G3 而非 G1");
}

#[test]
fn g4_windows_专属_api_名命中_g4() {
    let text = sample("s18_api_name");
    assert_hit(&text, PROD, "G4", "Windows 专属 API 名");
    // 五个标记各命中一次（含连字符与下划线两种写法）。
    let count = scan_source(&text, PROD).iter().filter(|hit| hit.rule == "G4").count();
    assert_eq!(count, 5, "五个专属 API 名应各命中一次，实际 {count} 次");
}

#[test]
fn g5_盘符路径两种写法都命中() {
    assert_hit(&sample("s19_drive_plain"), PROD, "G5", "普通字符串盘符");
    assert_hit(&sample("s20_drive_raw"), PROD, "G5", "原始字符串盘符");
    assert_hit(&sample("s21_drive_raw_hash"), PROD, "G5", "带井号原始字符串盘符");
}

#[test]
fn g_规则不误报_普通路径拼接是合法的() {
    // 不含反斜杠也不含 .exe 的路径拼接是合法的，不该命中 G1/G2/G3/G5。
    let text = sample("s23_clean_code");
    for rule in ["G1", "G2", "G3", "G5"] {
        assert_miss(&text, PROD, rule, "合法路径拼接");
    }
}

// ============================================================ 零误报：当前仓库

#[test]
fn 当前仓库扫下来零违规() {
    // 自己遍历 crates/ 下的 .rs（排除 tests/fixtures —— 那里是故意违规的样例）。
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(std::path::Path::parent)
        .expect("应当能定位仓库根")
        .to_path_buf();
    let mut sources = Vec::new();
    let mut stack = vec![root.join("crates")];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if path.file_name().and_then(|n| n.to_str()) == Some("fixtures") {
                    continue;
                }
                stack.push(path);
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                sources.push(path);
            }
        }
    }
    assert!(!sources.is_empty(), "应当收集到源码");
    let mut all: Vec<String> = Vec::new();
    for path in &sources {
        let Ok(text) = std::fs::read_to_string(path) else {
            continue;
        };
        let relative = path.strip_prefix(&root).unwrap_or(path).to_string_lossy().replace('\\', "/");
        for hit in scan_source(&text, &relative) {
            all.push(hit.to_string());
        }
    }
    // 逐条拼接而不是 join：避免本文件自己触发护栏的「路径拼接 + 反斜杠」规则。
    let mut report = String::new();
    for item in &all {
        report.push_str(item);
        report.push('\n');
    }
    assert!(all.is_empty(), "当前仓库不应有违规，实际：\n{report}");
}

// ============================================================ QA 实测出的两处护栏缺陷
//
// 以下两条断言表达的是**规则按其自身文案应当具备的行为**，不是当前实现的现状。
// 它们在 P08 交付时**失败**——这是 QA 报给工程师的缺陷的可复现证据，修好后应当转绿。

#[test]
fn g1_路径拼接的_pathbuf_写法应与_path_new_同等命中() {
    // 「路径拼接上下文里用了反斜杠」这条规则对 `Path::new` 生效，
    // 对 `PathBuf::from` / `PathBuf::new` 也应当同等生效——
    // 扫描器的路径拼接标记表里本来就列了这两条。
    assert_hit(&sample("s24_pathbuf_from"), PROD, "G1", "PathBuf::from 里的反斜杠");
    assert_hit(&sample("s25_pathbuf_new"), PROD, "G1", "PathBuf::new 里的反斜杠");
}

#[test]
fn g1_非路径的字符串拼接不应被当成路径拼接() {
    // 规则文案是「路径拼接上下文里用了反斜杠或 .exe 字面量」。
    // 集合拼字符串不是路径拼接，"\n" 里的反斜杠也不是路径分隔符，不该命中 G1。
    let text = sample("s26_join_newline");
    let rules = rules_of(&text, PROD);
    assert!(
        rules.is_empty(),
        "非路径的字符串拼接不该被判成路径拼接，实际命中集合 = {rules:?}\n样例：\n{text}"
    );
}
