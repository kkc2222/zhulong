//! 垂直外边距合并（CSS 2.1 §8.3.1）。
//!
//! 只有相邻块级盒子的垂直外边距会合并：正边距取最大，负边距取最小，
//! 正负混合时「最大正数 + 最小负数」。行内、行内块、浮动、绝对定位盒子不参与。

/// 合并两个垂直外边距。
///
/// ```
/// use zl_layout::margin::collapse;
/// assert_eq!(collapse(16.0, 16.0), 16.0);
/// assert_eq!(collapse(16.0, 8.0), 16.0);
/// assert_eq!(collapse(-5.0, -8.0), -8.0);
/// assert_eq!(collapse(16.0, -5.0), 11.0);
/// ```
pub fn collapse(a: f32, b: f32) -> f32 {
    let positive = a.max(0.0).max(b.max(0.0));
    let negative = a.min(0.0).min(b.min(0.0));
    positive + negative
}

#[cfg(test)]
mod tests {
    use super::collapse;

    #[test]
    fn collapse_follows_css_rules() {
        assert_eq!(collapse(16.0, 16.0), 16.0, "兄弟盒子 16+16 合并为 16");
        assert_eq!(collapse(16.0, 24.0), 24.0);
        assert_eq!(collapse(-4.0, -9.0), -9.0, "两个负数取更小的那个");
        assert_eq!(collapse(20.0, -5.0), 15.0);
        assert_eq!(collapse(0.0, 7.0), 7.0);
        assert_eq!(collapse(0.0, 0.0), 0.0);
    }
}
