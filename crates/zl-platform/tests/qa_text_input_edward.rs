//! QA 独立对抗验证：`CharDecoder`（WM_CHAR 码元流解码）。
//!
//! 向量全部独立构造，不复用 `text_input.rs` 内置单测的取值：
//! 代理对选用 U+1F600（😀）、U+20BB7（𠮷），控制字符覆盖
//! `\r`/`\t`/`\x1B`/`\x7F`/`\x08`，另加全码元域扫描防 panic。

#![forbid(unsafe_code)]

use zl_platform::CharDecoder;

#[test]
fn qa_合法代理对合并为增补平面字符() {
    // 😀 = U+1F600，UTF-16 是 D83D DE00。
    let mut d = CharDecoder::new();
    assert_eq!(d.push(0xD83D), None, "高代理先到，暂不产出");
    assert_eq!(d.push(0xDE00), Some('\u{1F600}'), "低代理到位后合并");
    // 𠮷 = U+20BB7（「吉」的异体字），UTF-16 是 D842 DFB7。
    let mut d = CharDecoder::new();
    assert_eq!(d.push(0xD842), None);
    assert_eq!(d.push(0xDFB7), Some('\u{20BB7}'));
}

#[test]
fn qa_孤立低代理不产生字符且不影响后续() {
    let mut d = CharDecoder::new();
    assert_eq!(d.push(0xDE00), None, "没有暂存高代理的低代理应丢弃");
    assert_eq!(d.push(b'a' as u16), Some('a'), "丢弃后解码器仍正常");
}

#[test]
fn qa_孤立高代理被丢弃且不污染下一个合法对() {
    let mut d = CharDecoder::new();
    assert_eq!(d.push(0xD83D), None);
    // 高代理之后来了普通字符：残缺序列整体丢弃，字符正常产出。
    assert_eq!(d.push(b'a' as u16), Some('a'));
    // 再来一对合法代理：不受前面的残渣影响。
    assert_eq!(d.push(0xD83D), None);
    assert_eq!(d.push(0xDE00), Some('\u{1F600}'));
}

#[test]
fn qa_连续两个高代理取后者配对() {
    let mut d = CharDecoder::new();
    assert_eq!(d.push(0xD800), None);
    assert_eq!(d.push(0xD83D), None, "第二个高代理覆盖第一个残缺序列");
    assert_eq!(d.push(0xDE00), Some('\u{1F600}'), "应与第二个高代理合并");
}

#[test]
fn qa_控制字符按文档丢弃() {
    let mut d = CharDecoder::new();
    assert_eq!(d.push(b'\r' as u16), None, "Enter 的 WM_CHAR");
    assert_eq!(d.push(b'\t' as u16), None);
    assert_eq!(d.push(0x1B), None, "Esc 的 WM_CHAR");
    assert_eq!(d.push(0x7F), None, "DEL");
    assert_eq!(d.push(0x08), None, "Backspace 的 WM_CHAR");
    assert_eq!(d.push(b'z' as u16), Some('z'), "丢弃后仍可正常输入");
}

#[test]
fn qa_完整中英文混合串按_utf16_码元流解码() {
    // 直接把整句编码成 UTF-16 码元流灌进去，模拟真实 WM_CHAR 序列。
    let source = "https://zhulong.dev/搜索?q=𠮷#中";
    let mut d = CharDecoder::new();
    let out: String = source.encode_utf16().filter_map(|u| d.push(u)).collect();
    assert_eq!(out, source, "码元流解码应无损还原原文");
}

#[test]
fn qa_全码元域扫描不出代理字符也不恐慌() {
    // 对 u16 全域逐个喂给同一个解码器：无论顺序如何都不应 panic，
    // 也绝不应产出代理区字符或控制字符。
    let mut d = CharDecoder::new();
    for unit in 0u16..=u16::MAX {
        if let Some(ch) = d.push(unit) {
            assert!(!ch.is_control(), "码元 {unit:#06X} 不应产出控制字符 {ch:?}");
            assert!(
                !(0xD800u32..=0xDFFF).contains(&(ch as u32)),
                "码元 {unit:#06X} 不应产出代理区字符"
            );
        }
    }
}
