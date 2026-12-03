//! QA 独立对抗向量：M6 新 CLI 子命令与既有输出不回退（M6-18 / MG1）。
//!
//! - `zhulong webapi --list`：R-L1-a 全名单逐条可见且标注「需要布局」；
//! - `zhulong ipc --trace`：自造帧字节逐帧可读；
//! - 既有子命令行为不变：未知命令错误、无参数用法均为 M5 口径。

#![forbid(unsafe_code)]

use std::process::Command;

use zl_ipc::frame::{encode, Frame};

const EXE: &str = env!("CARGO_BIN_EXE_zhulong");

/// QA 独立转录的 R-L1-a 名单（与 docs/08-m6-prd.md §3.1 M6-08① 一致）。
const RL1A: &[&str] = &[
    "getBoundingClientRect",
    "getClientRects",
    "offsetWidth",
    "offsetHeight",
    "offsetTop",
    "offsetLeft",
    "scrollWidth",
    "scrollHeight",
    "scrollTop",
    "scrollLeft",
    "scrollX",
    "scrollY",
    "elementFromPoint",
    "scrollIntoView",
    "IntersectionObserver",
    "ResizeObserver",
    "checkVisibility",
    "Range.getBoundingClientRect",
    "Range.getClientRects",
];

fn run_cli(args: &[&str]) -> (String, Option<i32>) {
    let output = Command::new(EXE)
        .args(args)
        .output()
        .expect("zhulong 应当能启动");
    (
        format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        ),
        output.status.code(),
    )
}

#[test]
fn webapi清单逐条列出RL1A全名单并标注需要布局() {
    let (text, code) = run_cli(&["webapi", "--list"]);
    assert_eq!(code, Some(0), "webapi --list 应当成功退出");
    for name in RL1A {
        let line = text
            .lines()
            .find(|line| line.contains(name))
            .unwrap_or_else(|| panic!("清单必须列出「{name}」：\n{text}"));
        assert!(line.contains("需要布局"), "「{name}」必须标注需要布局：{line}");
        assert!(line.contains("layout-read"), "「{name}」应声明布局读能力：{line}");
    }
    // 几何 API 数量与名单一致，且清单是中文。
    let listed = text.lines().filter(|line| RL1A.iter().any(|name| line.contains(name))).count();
    assert_eq!(listed, RL1A.len(), "每个 R-L1-a 名字恰好一行");
    assert!(text.contains("绑定清单"), "清单标题应为中文：{text}");
    assert!(text.contains("R-L1-a"), "清单应说明 R-L1-a 依赖事件语义");
}

#[test]
fn webapi清单也列出非几何绑定且副作用标注中文() {
    let (text, code) = run_cli(&["webapi", "--list"]);
    assert_eq!(code, Some(0));
    assert!(text.contains("document.title"), "非几何读 API 应在清单中");
    assert!(text.contains("location.href"), "导航绑定应在清单中");
    assert!(text.contains("副作用"), "副作用应以中文标注：{text}");
    assert!(text.contains("无需布局"), "非几何绑定应标注无需布局：{text}");
}

#[test]
fn ipc追踪把自造帧逐帧打印可读() {
    // 两条自造帧：一条 ScriptEval、一条未知 kind。
    let a = Frame { kind: 3, flags: 0, req_id: 41, payload: b"{\"source\":\"STUB:one\"}".to_vec() };
    let b = Frame { kind: 200, flags: 0, req_id: 42, payload: b"{}".to_vec() };
    let mut bytes = Vec::new();
    encode(&a, &mut bytes);
    encode(&b, &mut bytes);
    let frame_file = std::env::temp_dir().join(format!("zhulong-qa-m6-trace-{}.bin", std::process::id()));
    std::fs::write(&frame_file, &bytes).expect("应当能写帧文件");

    let (text, code) = run_cli(&["ipc", "--trace", frame_file.to_string_lossy().as_ref()]);
    let _ = std::fs::remove_file(&frame_file);
    assert_eq!(code, Some(0), "ipc --trace 应当成功退出");
    assert!(text.contains("帧追踪"), "应当有中文标题：{text}");
    assert!(text.contains("ScriptEval") || text.contains("3"), "第一条帧应标出类型：{text}");
    assert!(text.contains("41"), "第一条帧应标出请求编号 41：{text}");
    assert!(text.contains("未知类型编号 200"), "未知 kind 应如实标出：{text}");
    assert!(text.contains("42"), "第二条帧应标出请求编号 42：{text}");
    assert!(text.contains("STUB:one"), "负载应可读：{text}");
}

#[test]
fn 既有CLI行为不回退未知命令与用法仍是M5口径() {
    // 未知命令：中文错误且非零退出（M1 口径）。
    let (text, code) = run_cli(&["不存在的命令"]);
    assert_ne!(code, Some(0), "未知命令必须失败");
    assert!(text.contains("未知命令"), "错误文案不回退：{text}");
    assert!(!text.contains("ipc 子命令未知选项"), "错误不应误报新子命令文案：{text}");

    // 无参数：打印用法（退出 0），用法里既有命令仍在。
    let (usage, code) = run_cli(&[]);
    assert_eq!(code, Some(0), "无参数应打印用法并成功退出");
    // 用法（M1 口径）里列出的是四条渲染类命令。
    for command in ["open", "render", "dom", "layout"] {
        assert!(usage.contains(command), "用法应仍包含既有命令 {command}：{usage}");
    }
}
