//! 地址栏编辑态：一段文本加一个插入符的纯逻辑。
//!
//! 不碰绘制、不碰窗口、不做导航——外壳（`BrowserShell`）负责把这些
//! 决策接到渲染与事件循环上；这个模块只回答「文本变成什么样、
//! 插入符在哪里」。插入符按**字符下标**计（`char_indices` 语义），
//! 永远落在字符边界上，对中文等多字节字符同样成立。

use zl_text::TextEngine;

/// 地址栏编辑器。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddressEditor {
    /// 编辑中的文本。
    text: String,
    /// 插入符位置（字符下标，`0..=字符数`）。
    caret: usize,
}

impl AddressEditor {
    /// 以给定初始文本进入编辑态，插入符在行尾。
    pub fn new(initial: impl Into<String>) -> AddressEditor {
        let text = initial.into();
        let caret = text.chars().count();
        AddressEditor { text, caret }
    }

    /// 当前文本。
    pub fn text(&self) -> &str {
        &self.text
    }

    /// 插入符位置（字符下标）。
    pub fn caret(&self) -> usize {
        self.caret
    }

    /// 在插入符处插入一个字符，插入符后移一位。
    pub fn insert(&mut self, ch: char) {
        let byte = self.byte_offset(self.caret);
        self.text.insert(byte, ch);
        self.caret += 1;
    }

    /// Backspace：删除插入符前一个字符；在行首无事可做。
    pub fn backspace(&mut self) {
        if self.caret == 0 {
            return;
        }
        self.caret -= 1;
        let byte = self.byte_offset(self.caret);
        self.text.remove(byte);
    }

    /// Delete：删除插入符后一个字符；在行尾无事可做。
    pub fn delete(&mut self) {
        if self.caret >= self.text.chars().count() {
            return;
        }
        let byte = self.byte_offset(self.caret);
        self.text.remove(byte);
    }

    /// ←：插入符左移一格；在行首停住。
    pub fn left(&mut self) {
        self.caret = self.caret.saturating_sub(1);
    }

    /// →：插入符右移一格；在行尾停住。
    pub fn right(&mut self) {
        self.caret = (self.caret + 1).min(self.text.chars().count());
    }

    /// Home：插入符移到行首。
    pub fn move_home(&mut self) {
        self.caret = 0;
    }

    /// End：插入符移到行尾。
    pub fn move_end(&mut self) {
        self.caret = self.text.chars().count();
    }

    /// 把插入符移到指定字符下标；越界时夹到合法范围内。
    pub fn move_to(&mut self, caret: usize) {
        self.caret = caret.min(self.text.chars().count());
    }

    /// 插入符相对**文本起点**的 x 偏移（按文本引擎实测宽度累加）。
    pub fn caret_x(&self, text: &dyn TextEngine, font_size: f32) -> f32 {
        let prefix: String = self.text.chars().take(self.caret).collect();
        text.advance(&prefix, font_size)
    }

    /// 点击定位：把相对**文本起点**的 x 偏移换算成最近的插入符位置。
    ///
    /// 点击落在某字符宽度中线以左时停在它前面，否则停在它后面；
    /// 点击超出文本末端时停在行尾。
    pub fn caret_at_x(&self, offset_x: f32, text: &dyn TextEngine, font_size: f32) -> usize {
        let mut acc = 0.0;
        let mut index = 0;
        for ch in self.text.chars() {
            let step = text.advance(&ch.to_string(), font_size);
            if offset_x < acc + step / 2.0 {
                break;
            }
            acc += step;
            index += 1;
        }
        index
    }

    /// 第 `caret` 个字符的字节偏移（一定是字符边界）。
    fn byte_offset(&self, caret: usize) -> usize {
        self.text.char_indices().nth(caret).map_or(self.text.len(), |(byte, _)| byte)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zl_text::BitmapFont;

    const SIZE: f32 = 13.0;

    #[test]
    fn 新建时插入符在行尾() {
        let editor = AddressEditor::new("examples/index.html");
        assert_eq!(editor.caret(), 19);
        let empty = AddressEditor::new("");
        assert_eq!(empty.caret(), 0);
    }

    #[test]
    fn 插入与删除按字符边界处理中文() {
        let mut editor = AddressEditor::new("中中");
        editor.left();
        editor.insert('文');
        assert_eq!(editor.text(), "中文中");
        assert_eq!(editor.caret(), 2, "插入后插入符应跳过新字符");
        editor.backspace();
        assert_eq!(editor.text(), "中中");
        assert_eq!(editor.caret(), 1);
        editor.left();
        editor.left();
        editor.backspace();
        assert_eq!(editor.text(), "中中", "行首 Backspace 无事可做");
        editor.move_end();
        editor.delete();
        assert_eq!(editor.text(), "中中", "行尾 Delete 无事可做");
        editor.left();
        editor.delete();
        assert_eq!(editor.text(), "中");
    }

    #[test]
    fn 左右移动在两端停住() {
        let mut editor = AddressEditor::new("ab");
        editor.left();
        editor.left();
        assert_eq!(editor.caret(), 0, "行首再往左应停在 0");
        editor.right();
        editor.right();
        editor.right();
        assert_eq!(editor.caret(), 2, "行尾再往右应停在末尾");
    }

    #[test]
    fn home_与_end_移动到两端() {
        let mut editor = AddressEditor::new("abc");
        editor.right();
        editor.move_home();
        assert_eq!(editor.caret(), 0);
        editor.move_end();
        assert_eq!(editor.caret(), 3);
    }

    #[test]
    fn 插入符偏移用文本引擎实测宽度() {
        let mut editor = AddressEditor::new("abc");
        assert_eq!(editor.caret_x(&BitmapFont, SIZE), BitmapFont.advance("abc", SIZE));
        editor.move_home();
        assert_eq!(editor.caret_x(&BitmapFont, SIZE), 0.0);
    }

    #[test]
    fn 点击定位落在最近字符边界() {
        let editor = AddressEditor::new("abcd");
        let step = BitmapFont.advance("a", SIZE);
        assert_eq!(editor.caret_at_x(0.0, &BitmapFont, SIZE), 0);
        assert_eq!(editor.caret_at_x(step * 0.49, &BitmapFont, SIZE), 0, "字符中线之前停在前一个边界");
        assert_eq!(editor.caret_at_x(step, &BitmapFont, SIZE), 1);
        assert_eq!(editor.caret_at_x(step * 4.0 + 100.0, &BitmapFont, SIZE), 4, "超出末端停在行尾");
    }

    #[test]
    fn insert_会位移后续字符的字节() {
        let mut editor = AddressEditor::new("ab中");
        editor.move_home();
        editor.right();
        editor.insert('x');
        assert_eq!(editor.text(), "axb中");
        editor.move_end();
        editor.backspace();
        assert_eq!(editor.text(), "axb");
    }
}
