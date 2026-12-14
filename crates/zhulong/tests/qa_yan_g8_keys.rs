//! QA 独立对抗向量（批次 3 / §9.2）：28 行键位真值表 + 变体存在性断言。
//!
//! 口径：旧 24 条 = 23 条 `WM_KEYDOWN` 映射 + `Char`（由 `WM_CHAR` 解码器产生，
//! 不在 `translate_key` 产出，单列一行标注）；新 4 条 = Ctrl+T/W/Tab 与 Alt+1..9。
//!
//! 强度说明：`translate_key` 是 `zl-platform` 私有模块内的私有纯函数，集成测试
//! 无法直接调用；因此本文件按其设计契约做**源码断言 + 变体存在性断言**，并在
//! 报告中标注「运行时真值表强度下降」。这与设计 Y-5 的降级口径一致。
//! QA 独立复算虚拟键码字面值与 match 臂，不复用工程师 `key_tests` 常量表。
//! 所有测试名、注释、失败信息均为简体中文。

#![forbid(unsafe_code)]

use std::path::Path;

use zl_platform::Key;

const 根: &str = env!("CARGO_MANIFEST_DIR");

fn win32源码() -> String {
    std::fs::read_to_string(Path::new(根).join("../zl-platform/src/win32.rs")).expect("应能读取 win32 源码")
}

fn 平台源码() -> String {
    std::fs::read_to_string(Path::new(根).join("../zl-platform/src/lib.rs")).expect("应能读取平台源码")
}

/// 仅截取 translate_key 函数体（到下一个函数定义为止），避免匹配到文件末尾单测。
fn 翻译函数体() -> String {
    let 源码 = win32源码();
    let 起 = 源码.find("fn translate_key").expect("应找到按键翻译纯函数");
    let 末 = 源码[起..]
        .find("extern \"system\" fn window_proc")
        .expect("应找到翻译函数之后的窗口过程")
        + 起;
    源码[起..末].to_string()
}

/// QA 独立复算的虚拟键码（与工程师常量表无引用关系，直接写 Windows VK 字面值）。
fn 查键名映射(组合: &str) -> Option<(&'static str, &'static str)> {
    // 返回 (平台表达式变量, 期望 Key 变体文本)。
    let 表 = [
        ("Alt+Left", "VK_LEFT", "Key::Back"),
        ("Alt+Right", "VK_RIGHT", "Key::Forward"),
        ("Alt+Home", "VK_HOME", "Key::HomePage"),
        ("Ctrl+F", "VK_F", "Key::Find"),
        ("Ctrl+D", "VK_D", "Key::Bookmark"),
        ("Ctrl+H", "VK_H", "Key::History"),
        ("Ctrl+=", "VK_OEM_PLUS", "Key::ZoomIn"),
        ("Ctrl+-", "VK_OEM_MINUS", "Key::ZoomOut"),
        ("Ctrl+0", "VK_0", "Key::ZoomReset"),
        ("Ctrl+L", "VK_L", "Key::FocusAddress"),
        ("F5", "VK_F5", "Key::Reload"),
        ("Up", "VK_UP", "Key::Up"),
        ("Down", "VK_DOWN", "Key::Down"),
        ("PgUp", "VK_PRIOR", "Key::PageUp"),
        ("PgDn", "VK_NEXT", "Key::PageDown"),
        ("Home", "VK_HOME", "Key::Home"),
        ("End", "VK_END", "Key::End"),
        ("Esc", "VK_ESCAPE", "Key::Escape"),
        ("Left", "VK_LEFT", "Key::Left"),
        ("Right", "VK_RIGHT", "Key::Right"),
        ("Enter", "VK_RETURN", "Key::Enter"),
        ("Backspace", "VK_BACK", "Key::Backspace"),
        ("Delete", "VK_DELETE", "Key::Delete"),
    ];
    表.iter()
        .find(|(名, _, _)| *名 == 组合)
        .map(|(_, 键, 变体)| (*键, *变体))
}

#[test]
fn 旧二十三条映射逐行与参考实现契约一致() {
    // 从纯函数体范围内核对每条映射，避免在别处出现相同字符串造成假阳性。
    let 函数体_持有 = 翻译函数体();
    let 函数体 = 函数体_持有.as_str();
    let 组合集 = [
        "Alt+Left", "Alt+Right", "Alt+Home", "Ctrl+F", "Ctrl+D", "Ctrl+H",
        "Ctrl+=", "Ctrl+-", "Ctrl+0", "Ctrl+L", "F5", "Up", "Down",
        "PgUp", "PgDn", "Home", "End", "Esc", "Left", "Right", "Enter",
        "Backspace", "Delete",
    ];
    assert_eq!(组合集.len(), 23, "旧映射必须恰 23 条");
    for 组合 in 组合集 {
        let (键, 变体) = 查键名映射(组合).unwrap_or_else(|| panic!("QA 真值表缺少组合 {组合}"));
        let 臂 = format!("{键}) => Some({变体})");
        assert!(
            函数体.contains(&臂),
            "旧映射 {组合} 的臂「{臂}」未在 translate_key 中找到"
        );
    }
}

#[test]
fn 新四条窗口命令键按设计表落地() {
    let 源码 = 翻译函数体();
    let 函数体 = 源码.as_str();
    assert!(函数体.contains("(false, true, VK_T) => Some(Key::NewWindow)"), "Ctrl+T→NewWindow");
    assert!(函数体.contains("(false, true, VK_W) => Some(Key::CloseWindow)"), "Ctrl+W→CloseWindow");
    assert!(函数体.contains("(false, true, VK_TAB) => Some(Key::NextWindow)"), "Ctrl+Tab→NextWindow");
    assert!(
        函数体.contains("(true, _, VK_1..=VK_9) => Some(Key::SwitchWindow((vk - VK_1 + 1) as u8))"),
        "Alt+1..9→SwitchWindow(1..9) 且序号换算为 1 基"
    );
}

#[test]
fn qa复算虚拟键码字面值与设计一致() {
    let 源码 = win32源码();
    // 逐项核对 QA 独立书写的 Windows VK 值常量（不与工程师常量表共用来源）。
    let 表 = [
        ("VK_LEFT", 0x25usize), ("VK_RIGHT", 0x27), ("VK_HOME", 0x24),
        ("VK_F", 0x46), ("VK_D", 0x44), ("VK_H", 0x48),
        ("VK_OEM_PLUS", 0xBB), ("VK_OEM_MINUS", 0xBD), ("VK_0", 0x30),
        ("VK_L", 0x4C), ("VK_F5", 0x74), ("VK_UP", 0x26), ("VK_DOWN", 0x28),
        ("VK_PRIOR", 0x21), ("VK_NEXT", 0x22), ("VK_END", 0x23),
        ("VK_ESCAPE", 0x1B), ("VK_RETURN", 0x0D), ("VK_BACK", 0x08),
        ("VK_DELETE", 0x2E), ("VK_TAB", 0x09), ("VK_T", 0x54),
        ("VK_W", 0x57), ("VK_1", 0x31), ("VK_9", 0x39),
    ];
    for (名, 值) in 表 {
        let 声明 = format!("const {名}: usize = {值:#04X};");
        assert!(源码.contains(&声明), "常量 {名} 应为 {值:#04X}，声明「{声明}」未找到");
    }
}

#[test]
fn 新键变体存在且序号为1基() {
    // 变体存在性断言（新键可被构造、判别值互异）。
    let 新键 = [Key::NewWindow, Key::CloseWindow, Key::NextWindow, Key::SwitchWindow(1)];
    for (序, 键) in 新键.iter().enumerate() {
        for (序2, 键2) in 新键.iter().enumerate() {
            if 序 != 序2 {
                assert_ne!(键, 键2, "新键变体判别值必须互异");
            }
        }
    }
    assert_ne!(Key::SwitchWindow(1), Key::SwitchWindow(9), "不同序号必须可区分");
    let _ = Key::SwitchWindow(0); // 0 仅作占位：真值表保证 translate_key 不产出 0。
}

#[test]
fn 未定义组合落空且无通配吞并() {
    let 源码 = 翻译函数体();
    let 函数体 = 源码.as_str();
    // 阴性对照：Alt+F、Ctrl+Alt+T、单独 Ctrl+数字、Alt+0 均无显式臂，落 `_ => None`。
    for 禁臂 in [
        "(true, false, VK_F)",
        "(true, true, VK_T)",
        "(false, true, VK_1)",
        "(true, false, VK_0)",
    ] {
        assert!(!函数体.contains(禁臂), "未定义组合 {禁臂} 不应有显式映射臂");
    }
    assert!(函数体.contains("_ => None"), "translate_key 必须以 `_ => None` 兜底未定义组合");
}

#[test]
fn 键枚举旧二十四变体零改且仅末尾追加四个() {
    let 源码 = 平台源码();
    let 起 = 源码.find("pub enum Key").expect("应找到 Key 枚举");
    let 尾 = 源码[起..].find('}').expect("应找到枚举闭合") + 起;
    let 枚举体 = &源码[起..尾];
    for 旧变体 in [
        "Up,", "Down,", "PageUp,", "PageDown,", "Home,", "End,", "Escape,",
        "Back,", "Forward,", "Left,", "Right,", "Enter,", "Backspace,", "Delete,",
        "Char(char),", "FocusAddress,", "Reload,", "HomePage,", "Find,", "Bookmark,",
        "History,", "ZoomIn,", "ZoomOut,", "ZoomReset,",
    ] {
        assert!(枚举体.contains(旧变体), "旧 24 变体 {旧变体} 不得删改");
    }
    for 新变体 in ["NewWindow,", "CloseWindow,", "NextWindow,", "SwitchWindow(u8),"] {
        assert!(枚举体.contains(新变体), "新变体 {新变体} 必须存在");
    }
    // 新变体必须位于 ZoomReset 之后（末尾追加，判别值不变）。
    let 旧末 = 枚举体.find("ZoomReset,").expect("应找到 ZoomReset");
    let 新首 = 枚举体.find("NewWindow,").expect("应找到 NewWindow");
    assert!(新首 > 旧末, "四个新变体必须在旧 24 变体之后追加");
}
