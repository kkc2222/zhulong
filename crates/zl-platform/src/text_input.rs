//! `WM_CHAR` 文本输入的纯逻辑：UTF-16 码元流 → 字符。
//!
//! 放在平台抽象层而不是 `win32.rs`，理由有二：这里**零 unsafe**、跨平台可测；
//! 代理对合并这类细节单独成模块，窗口实现层（win32）只负责调用。
//!
//! Windows 的 `WM_CHAR` 一次只送一个 UTF-16 码元：基本多文种平面（BMP）
//! 字符一次到位，增补平面字符（例如 emoji 与部分生僻汉字）拆成高低代理
//! 各送一次。[`CharDecoder`] 把高代理暂存起来，等低代理到了再合并。

/// 把 `WM_CHAR` 送来的 UTF-16 码元流合并成字符。
///
/// 解码规则：
///
/// - 高代理（U+D800..=U+DBFF）：暂存，等下一个码元；
/// - 低代理（U+DC00..=U+DFFF）：若有暂存的高代理则合并成一个字符，
///   否则是孤立的低代理，直接丢弃（残缺序列不产生字符）；
/// - 其它码元：按原样解释成字符；控制字符（含 Enter 的 `\r`、Backspace
///   的 `\x08`、Esc 的 `\x1b`）一律丢弃——这些按键已经由 `WM_KEYDOWN`
///   翻译成 [`crate::Key`] 变体，不应再以字符形式重复出现。
#[derive(Debug, Default)]
pub struct CharDecoder {
    /// 等待低代理的高代理；没有待配对码元时为 `None`。
    partial: Option<u16>,
}

impl CharDecoder {
    /// 新建解码器。
    pub fn new() -> CharDecoder {
        CharDecoder { partial: None }
    }

    /// 送入一个 UTF-16 码元；凑成一个可打印字符时返回它，否则返回 `None`。
    pub fn push(&mut self, unit: u16) -> Option<char> {
        if (0xD800..=0xDBFF).contains(&unit) {
            // 高代理：暂存。连续两个高代理说明前一个序列残缺，覆盖旧的。
            self.partial = Some(unit);
            return None;
        }
        if (0xDC00..=0xDFFF).contains(&unit) {
            // 低代理：与暂存的高代理合并；没有暂存就丢弃。
            let high = self.partial.take()?;
            let combined = 0x1_0000 + ((u32::from(high) - 0xD800) << 10) + (u32::from(unit) - 0xDC00);
            return char::from_u32(combined);
        }
        // 普通码元：先清掉可能残留的高代理（残缺序列按丢弃处理）。
        self.partial = None;
        char::from_u32(u32::from(unit)).filter(|ch| !ch.is_control())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bmp_字符与中文一次到位() {
        let mut decoder = CharDecoder::new();
        assert_eq!(decoder.push(b'a' as u16), Some('a'));
        assert_eq!(decoder.push('中' as u16), Some('中'));
        assert_eq!(decoder.push('~' as u16), Some('~'));
    }

    #[test]
    fn 增补平面字符拆成高低代理能合并() {
        // U+1D11E（音乐记号 𝄞）的 UTF-16 编码是 D834 DD1E。
        let mut decoder = CharDecoder::new();
        assert_eq!(decoder.push(0xD834), None);
        assert_eq!(decoder.push(0xDD1E), Some('\u{1D11E}'));
        // 生僻汉字 𠀀（U+20000）：D840 DC00。
        let mut decoder = CharDecoder::new();
        assert_eq!(decoder.push(0xD840), None);
        assert_eq!(decoder.push(0xDC00), Some('\u{20000}'));
    }

    #[test]
    fn 孤立代理不产生字符且不影响后续输入() {
        let mut decoder = CharDecoder::new();
        // 孤立的低代理：丢弃。
        assert_eq!(decoder.push(0xDD1E), None);
        // 残缺的高代理后面跟普通字符：高代理被丢弃，字符正常产出。
        assert_eq!(decoder.push(0xD834), None);
        assert_eq!(decoder.push(b'b' as u16), Some('b'));
    }

    #[test]
    fn 控制字符一律丢弃() {
        let mut decoder = CharDecoder::new();
        assert_eq!(decoder.push(b'\r' as u16), None, "Enter 的 WM_CHAR");
        assert_eq!(decoder.push(0x08), None, "Backspace 的 WM_CHAR");
        assert_eq!(decoder.push(b'\t' as u16), None);
        assert_eq!(decoder.push(0x1B), None, "Esc 的 WM_CHAR");
        assert_eq!(decoder.push(0x7F), None, "DEL");
        // 丢弃后解码器仍可正常工作。
        assert_eq!(decoder.push(b'c' as u16), Some('c'));
    }
}
