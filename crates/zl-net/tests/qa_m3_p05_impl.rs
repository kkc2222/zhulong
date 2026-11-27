//! P05（GB18030/GBK 解码）实现侧独立验收：只走 `zl-net` 公开 API。
//!
//! # 期望值来源（独立性口径）
//!
//! 本文件不 `use` 工程师的 `tests/support/gb18030_gen.rs`、也不复用其
//! `tests/charset_gb.rs` 的任何向量。所有期望字节与码点在编写时经**独立参考**
//! 核对过：
//!
//! - 四字节序列用 Python 标准库 `gb18030` codec 反查（`chr(cp).encode("gb18030")`），
//!   并按国标线性公式 `((a*10+c)*126+d)*10+e` 与区间 `(189000, 0x10000, 0x100000)`
//!   独立算出码点，两者一致才写进来；
//! - 容错期望按 WHATWG/国标口径逐字节推导：截断、孤立尾字节、四字节中途断流
//!   各吞掉已匹配的字节并只替换一个 U+FFFD；
//! - 双字节「中文」`D6 D0 CE C4` 是 GB2312 的基本区常用字，Python 与国标一致。
//!
//! 这样即使工程师的生成表写错，本文件也会独立报出来，而不是跟着一起错。

use std::panic::{AssertUnwindSafe, catch_unwind};

use zl_net::{
    Charset, content_type_charset, decode, decode_checked, decode_content_type,
    decode_content_type_checked, parse_charset,
};

// ------------------------------------------------------------------ 双字节

#[test]
fn gbk_双字节_中文_正确解码() {
    // D6 D0 = 中，CE C4 = 文（GB2312 基本区，独立核对过）。
    let bytes = [0xd6, 0xd0, 0xce, 0xc4];
    for charset in [Charset::Gbk, Charset::Gb18030] {
        assert_eq!(decode(&bytes, &charset), "中文", "{charset:?} 宽容入口");
        assert_eq!(decode_checked(&bytes, &charset).unwrap(), "中文", "{charset:?} 严格入口");
    }
    // 单字与别名入口。
    assert_eq!(decode(&[0xd6, 0xd0], &Charset::Gbk), "中");
    assert_eq!(decode(&[0xd6, 0xd0], &Charset::Gb18030), "中");
}

// ------------------------------------------------------------------ 四字节

#[test]
fn gb18030_四字节序列解出对应汉字() {
    // 每条期望码点都独立核过：Python gb18030 codec 与国标线性公式双向一致。
    // U+10000 → 90 30 81 30：linear = ((15*10+0)*126+0)*10+0 = 189000 → 0x10000 + 0
    // U+20000 → 95 32 82 36：linear = ((20*10+2)*126+1)*10+6 = 254536 → 0x10000 + 65536
    // U+1F600 → 94 39 FC 36：linear = ((19*10+9)*126+123)*10+6 = 251976 → 0x10000 + 62976
    let cases: [(&[u8], char); 3] = [
        (&[0x90, 0x30, 0x81, 0x30], '\u{10000}'),
        (&[0x95, 0x32, 0x82, 0x36], '\u{20000}'),
        (&[0x94, 0x39, 0xfc, 0x36], '\u{1f600}'),
    ];
    for (bytes, expected) in cases {
        assert_eq!(decode(bytes, &Charset::Gb18030), expected.to_string(), "四字节 {bytes:02x?}");
        assert_eq!(
            decode_checked(bytes, &Charset::Gb18030).unwrap(),
            expected.to_string(),
            "严格入口四字节 {bytes:02x?}"
        );
        // 四字节是 GB18030 对 GBK 的扩展，但 Gbk 变体共用同一解码器。
        assert_eq!(decode(bytes, &Charset::Gbk), expected.to_string(), "Gbk 走同一解码器");
    }
}

#[test]
fn gb18030_四字节与后续字节拼接不串位() {
    // 四字节 + ASCII + 双字节，验证解码器推进指针正确。
    let bytes = [
        0x90, 0x30, 0x81, 0x30, // U+10000
        0x41, // 'A'
        0xd6, 0xd0, // 中
    ];
    assert_eq!(decode(&bytes, &Charset::Gb18030), format!("{}\u{41}中", '\u{10000}'));
}

// ------------------------------------------------------------------ charset 别名

#[test]
fn gb2312_别名走gb18030解码器() {
    // parse_charset 的别名族。
    for name in ["gb2312", "GB2312", "cp936", "ms936", "x-gbk"] {
        assert_eq!(parse_charset(name), Charset::Gbk, "别名 {name}");
    }
    assert_eq!(parse_charset("gb18030"), Charset::Gb18030);

    // content_type 入口：charset=gb2312 现在解出真中文，而不是空/报错。
    let ct = "text/html; charset=gb2312";
    assert_eq!(content_type_charset(ct), Charset::Gbk);
    assert_eq!(decode_content_type(ct, &[0xd6, 0xd0, 0xce, 0xc4]), "中文");
    assert_eq!(
        decode_content_type_checked(ct, &[0xd6, 0xd0, 0xce, 0xc4]).unwrap(),
        "中文",
        "checked 入口不再返回 Unsupported"
    );
    // 四字节扩展也应能从 content_type 路径解出。
    assert_eq!(
        decode_content_type("text/html; charset=gb18030", &[0x90, 0x30, 0x81, 0x30]),
        "\u{10000}".to_string()
    );
}

// ------------------------------------------------------------------ 容错

#[test]
fn gb系_容错_截断与孤立尾字节不panic() {
    // 每条都用 catch_unwind 包住，确保「不 panic」这条硬要求。
    let cases: &[(&str, &[u8], &str)] = &[
        ("截断的双字节首字节", &[0xd6], "\u{fffd}"),
        ("孤立 0x80", &[0x80], "\u{fffd}"),
        ("孤立 0xff", &[0xff], "\u{fffd}"),
        ("首字节合法尾字节非法 0x7f", &[0x81, 0x7f], "\u{fffd}\u{7f}"),
        ("ASCII 夹坏字节", &[0x61, 0xff, 0x62], "a\u{fffd}b"),
        ("0x7f 夹在中间", &[0xd6, 0x7f, 0xd0], "\u{fffd}\u{7f}\u{fffd}"),
    ];
    for (label, bytes, expected) in cases {
        let bytes = *bytes;
        for charset in [Charset::Gbk, Charset::Gb18030] {
            let result = catch_unwind(AssertUnwindSafe(|| decode(bytes, &charset)));
            let text = result.unwrap_or_else(|_| panic!("{label} 不该 panic"));
            assert_eq!(text, *expected, "{label} / {charset:?}");
            // 严格入口的容错路径同样不 panic、不报错。
            let checked = catch_unwind(AssertUnwindSafe(|| decode_checked(bytes, &charset)));
            assert_eq!(checked.unwrap().unwrap(), *expected, "{label} 严格入口 / {charset:?}");
        }
    }
}

#[test]
fn gb18030_四字节断流容错不panic() {
    // 四字节各阶段的截断：已匹配的字节一并吞掉，只替换一个 U+FFFD。
    // 期望按 WHATWG GBK decoder 的「restore the byte to the byte stream」口径：
    // 第三/第四字节非法时吞掉前面已匹配的字节，把当前字节退回重解。
    // 注意 Python errors='replace' 在这两条上口径不同（它吞得更少），不能照抄。
    //   90 30 41 30 → U+FFFD + 'A'(0x41) + '0'(0x30)
    //   90 30 81 41 → U+FFFD + 'A'(0x41)
    let cases: &[(&str, &[u8], &str)] = &[
        ("四字节只有 2 字节", &[0x90, 0x30], "\u{fffd}"),
        ("四字节只有 3 字节", &[0x90, 0x30, 0x81], "\u{fffd}"),
        ("四字节第三字节非法", &[0x90, 0x30, 0x41, 0x30], "\u{fffd}A0"),
        ("四字节第四字节非法", &[0x90, 0x30, 0x81, 0x41], "\u{fffd}A"),
    ];
    for (label, bytes, expected) in cases {
        let bytes = *bytes;
        let result = catch_unwind(AssertUnwindSafe(|| decode(bytes, &Charset::Gb18030)));
        let text = result.unwrap_or_else(|_| panic!("{label} 不该 panic"));
        assert_eq!(text, *expected, "{label}");
    }
}

#[test]
fn utf8的中文字节按gb18030解出乱码而非替换符() {
    // 这是任务书点名的第 3 条复核点。UTF-8 的「中文」= E4 B8 AD E6 96 87，
    // 按 GB18030 逐字节解得 涓(U+6D93) 枃(U+6783)，中间的 AD E6 96 落进
    // 四字节候选但因第四字节非法退回成一个 PUA 码点 U+E15F。
    // 我用 Python 标准库 gb18030 codec 与独立解析入库表两种办法核过，
    // 两者都得到下面这个精确串——不是 U+FFFD，也不是「中文」。
    let decoded = decode("中文".as_bytes(), &Charset::Gb18030);
    assert_eq!(decoded, "\u{6d93}\u{e15f}\u{6783}", "UTF-8 字节按 GB18030 应得乱码，不是替换符");
    assert!(!decoded.contains('\u{fffd}'), "这条路径不该走替换符");
    assert_ne!(decoded, "中文", "P05 后不再有 UTF-8 回退带来的假「中文」");
}

// ------------------------------------------------------------------ 能力翻转

#[test]
fn gb系_is_supported_翻_true_而其它未实现字符集仍false() {
    for charset in [Charset::Gb18030, Charset::Gbk] {
        assert!(charset.is_recognized(), "{charset:?} 应被认识");
        assert!(charset.is_supported(), "{charset:?} 现在应能解码");
        assert!(!charset.is_reserved(), "{charset:?} 不再是预留位");
    }
    // 别名解析出来的实例也应有同样的能力标记。
    for name in ["gb18030", "gbk", "gb2312", "cp936", "ms936", "x-gbk"] {
        let charset = parse_charset(name);
        assert!(charset.is_supported(), "{name} 解析结果应能解码");
        assert!(!charset.is_reserved(), "{name} 解析结果不是预留位");
    }
    // 其它未实现的东亚字符集仍是「认识但不支持」：构造 Unsupported 变体。
    for name in ["shift_jis", "big5", "euc-jp"] {
        let charset = Charset::Unsupported(name.to_string());
        assert!(!charset.is_supported(), "{name} 不该被标成支持");
        assert!(!charset.is_recognized(), "{name} 不该被标成认识");
        assert!(decode_checked(b"abc", &charset).is_err(), "{name} 的 checked 入口应报错");
    }
    // parse_charset 对这些名字确实给出 Unsupported。
    assert!(matches!(parse_charset("shift_jis"), Charset::Unsupported(_)));
    assert!(matches!(parse_charset("big5"), Charset::Unsupported(_)));
}

// ------------------------------------------------------------------ ASCII 直通

#[test]
fn ascii_在gb系两个入口都直通且content_type亦然() {
    for charset in [Charset::Gbk, Charset::Gb18030] {
        assert_eq!(decode_checked(b"abc", &charset).unwrap(), "abc");
        assert_eq!(decode(b"abc", &charset), "abc");
    }
    assert_eq!(decode_content_type_checked("text/html; charset=gb2312", b"abc").unwrap(), "abc");
}
