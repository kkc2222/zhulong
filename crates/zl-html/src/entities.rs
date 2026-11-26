#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! HTML 字符引用（实体）解码。

/// 命名实体表。键为小写名称（不含 `&` 与 `;`）。
fn named(name: &str) -> Option<char> {
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => '\u{a0}',
        "copy" => '\u{a9}',
        "reg" => '\u{ae}',
        "trade" => '\u{2122}',
        "hellip" => '\u{2026}',
        "mdash" => '\u{2014}',
        "ndash" => '\u{2013}',
        "lsquo" => '\u{2018}',
        "rsquo" => '\u{2019}',
        "ldquo" => '\u{201c}',
        "rdquo" => '\u{201d}',
        "sbquo" => '\u{201a}',
        "bdquo" => '\u{201e}',
        "laquo" => '\u{ab}',
        "raquo" => '\u{bb}',
        "times" => '\u{d7}',
        "divide" => '\u{f7}',
        "deg" => '\u{b0}',
        "middot" => '\u{b7}',
        "bull" => '\u{2022}',
        "euro" => '\u{20ac}',
        "pound" => '\u{a3}',
        "yen" => '\u{a5}',
        "cent" => '\u{a2}',
        "sect" => '\u{a7}',
        "para" => '\u{b6}',
        "dagger" => '\u{2020}',
        "permil" => '\u{2030}',
        "prime" => '\u{2032}',
        "larr" => '\u{2190}',
        "uarr" => '\u{2191}',
        "rarr" => '\u{2192}',
        "darr" => '\u{2193}',
        "harr" => '\u{2194}',
        "minus" => '\u{2212}',
        "ne" => '\u{2260}',
        "le" => '\u{2264}',
        "ge" => '\u{2265}',
        "infin" => '\u{221e}',
        "sum" => '\u{2211}',
        "radic" => '\u{221a}',
        "alpha" => '\u{3b1}',
        "beta" => '\u{3b2}',
        "gamma" => '\u{3b3}',
        "pi" => '\u{3c0}',
        "micro" => '\u{b5}',
        _ => return None,
    })
}

/// 不带分号也允许解码的遗留实体。
const LEGACY: &[&str] = &["amp", "lt", "gt", "quot", "nbsp", "copy", "reg"];

/// Windows-1252 对 U+0080..=U+009F 的替换表（数值字符引用）。
const WIN1252: [char; 32] = [
    '\u{20ac}', '\u{81}', '\u{201a}', '\u{192}', '\u{201e}', '\u{2026}', '\u{2020}', '\u{2021}', '\u{2c6}', '\u{2030}',
    '\u{160}', '\u{2039}', '\u{152}', '\u{8d}', '\u{17d}', '\u{8f}', '\u{90}', '\u{2018}', '\u{2019}', '\u{201c}',
    '\u{201d}', '\u{2022}', '\u{2013}', '\u{2014}', '\u{2dc}', '\u{2122}', '\u{161}', '\u{203a}', '\u{153}', '\u{9d}',
    '\u{17e}', '\u{178}',
];

fn decode_at(bytes: &[u8], i: usize) -> Option<(char, usize)> {
    debug_assert_eq!(bytes[i], b'&');
    if bytes.get(i + 1) == Some(&b'#') {
        let (radix, mut j) = match bytes.get(i + 2)? {
            b'x' | b'X' => (16, i + 3),
            _ => (10, i + 2),
        };
        let digits_start = j;
        while j < bytes.len()
            && (if radix == 16 { bytes[j].is_ascii_hexdigit() } else { bytes[j].is_ascii_digit() })
        {
            j += 1;
        }
        if j == digits_start {
            return None;
        }
        let digits = std::str::from_utf8(&bytes[digits_start..j]).ok()?;
        let value = u32::from_str_radix(digits, radix).ok()?;
        let ch = match value {
            0 => '\u{fffd}',
            0x80..=0x9f => WIN1252[(value - 0x80) as usize],
            _ => char::from_u32(value)?,
        };
        let len = j - i + usize::from(bytes.get(j) == Some(&b';'));
        return Some((ch, len));
    }

    let name_start = i + 1;
    let mut j = name_start;
    while j < bytes.len() && bytes[j].is_ascii_alphanumeric() {
        j += 1;
    }
    if j == name_start {
        return None;
    }
    let full = std::str::from_utf8(&bytes[name_start..j]).ok()?.to_ascii_lowercase();
    if bytes.get(j) == Some(&b';') {
        return named(&full).map(|c| (c, full.len() + 2));
    }
    // 不带分号：按遗留规则做最长前缀匹配
    for len in (1..=full.len()).rev() {
        if LEGACY.contains(&&full[..len]) {
            return named(&full[..len]).map(|c| (c, len + 1));
        }
    }
    None
}

/// 解码文本中的字符引用，如 `&amp;`、`&#x1F600;`。
pub fn decode_entities(s: &str) -> String {
    let Some(first) = s.find('&') else {
        return s.to_string();
    };
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    out.push_str(&s[..first]);
    let mut i = first;
    while i < bytes.len() {
        if bytes[i] != b'&' {
            let start = i;
            while i < bytes.len() && bytes[i] != b'&' {
                i += 1;
            }
            out.push_str(&s[start..i]);
            continue;
        }
        match decode_at(bytes, i) {
            Some((ch, len)) => {
                out.push(ch);
                i += len;
            }
            None => {
                out.push('&');
                i += 1;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_and_numeric() {
        assert_eq!(decode_entities("a &amp; b &lt;c&gt; &quot;d&quot; &apos;e&apos;"), "a & b <c> \"d\" 'e'");
        assert_eq!(decode_entities("&#65;&#x42;&#x1F600;"), "AB\u{1F600}");
        assert_eq!(decode_entities("&nbsp;x&yen;"), "\u{a0}x\u{a5}");
    }

    #[test]
    fn not_entities_stay() {
        assert_eq!(decode_entities("a & b &unknown; &amp"), "a & b &unknown; &");
        assert_eq!(decode_entities("Tom & Jerry &copy 2024"), "Tom & Jerry \u{a9} 2024");
        assert_eq!(decode_entities("no ampersand"), "no ampersand");
        assert_eq!(decode_entities("&#;"), "&#;");
        assert_eq!(decode_entities("&#xZZ;"), "&#xZZ;");
    }
}
