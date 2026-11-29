//! QA 独立验收 · M5 批次 A / A2 自研 JSON 编解码。
//!
//! 本文件**不复用**工程师的 `tests/conformance.rs` 任何样例：下面每条向量都是
//! QA 另行构造的。覆盖 RFC 8259 正反例、代理对、确定性、往返、深度上限与
//! 畸形/超长输入的健壮性。

use std::panic::catch_unwind;

use zl_json::{parse, to_string, to_vec, ParseError, Value, MAX_DEPTH};

// ---------------------------------------------------------------------------
// 1. RFC 8259 合法例
// ---------------------------------------------------------------------------

#[test]
fn 合法例嵌套对象与数组() {
    let text = r#"{"a":[1,{"b":[true,null,"末"]}],"c":{}}"#;
    let value = parse(text).expect("应当解析成功");
    let object = value.as_object().expect("顶层是对象");
    assert_eq!(object.len(), 2);
    assert_eq!(object[0].0, "a");
    assert_eq!(object[1].0, "c");
    let arr = object[0].1.as_array().expect("a 是数组");
    assert_eq!(arr[0], Value::Int(1));
    assert_eq!(arr[1].as_object().expect("内嵌对象").len(), 1);
    assert_eq!(object[1].1, Value::Object(vec![]));
}

#[test]
fn 合法例所有转义与代理对() {
    // 八种标准转义 + \uXXXX + \uD83D\uDE00（😀）
    let text = r#""\"\\\/\b\f\n\r\t\u4F60\u597D\uD83D\uDE00""#;
    let value = parse(text).expect("应当解析成功");
    let s = value.as_str().expect("应当是字符串");
    assert_eq!(s, "\"\\/\u{0008}\u{000C}\n\r\t你好😀");
    assert_eq!(s.chars().last(), Some('😀'));
}

#[test]
fn 合法例数字形态() {
    let cases = [
        ("0", Value::Int(0)),
        ("-0", Value::Int(0)),
        ("123", Value::Int(123)),
        ("-42", Value::Int(-42)),
        ("1e10", Value::Float(1e10)),
        ("-2.5E-3", Value::Float(-2.5e-3)),
        ("3.14159", Value::Float(3.14159)),
        ("1E+2", Value::Float(100.0)),
    ];
    for (text, expected) in cases {
        let got = parse(text).unwrap_or_else(|e| panic!("{text} 应当合法：{e}"));
        assert_eq!(got, expected, "输入 {text}");
    }
    // 超 i64 的整数按 f64 保留，仍是合法 JSON。
    assert!(matches!(parse("9223372036854775808"), Ok(Value::Float(_))));
}

#[test]
fn 合法例深度恰好128被接受() {
    let text = format!("{}0{}", "[".repeat(128), "]".repeat(128));
    let value = parse(&text).expect("深度 128 是上限内，应当接受");
    let mut cursor = &value;
    for _ in 0..128 {
        cursor = &cursor.as_array().expect("每一层都是数组")[0];
    }
    assert_eq!(cursor, &Value::Int(0));
}

#[test]
fn 合法例空白与顶层标量() {
    assert_eq!(parse(" \t\r\n null \n").expect("应当接受空白"), Value::Null);
    assert_eq!(parse("true").expect("应当接受 true"), Value::Bool(true));
    assert_eq!(parse("false").expect("应当接受 false"), Value::Bool(false));
}

// ---------------------------------------------------------------------------
// 2. RFC 8259 非法例
// ---------------------------------------------------------------------------

#[test]
fn 非法例尾随逗号与单引号与裸键() {
    for text in [r#"[1,]"#, r#"{"a":1,}"#, "['a']", "{a:1}", "{1:2}"] {
        let got = parse(text);
        assert!(got.is_err(), "非法输入不应通过：{text}");
        assert!(matches!(got, Err(ParseError::Syntax { .. })), "应当是语法错误：{text} -> {got:?}");
    }
}

#[test]
fn 非法例转义与代理对() {
    for text in [
        r#""\q""#,          // 非法转义
        r#""\u12""#,        // 不足四位
        r#""\uZZZZ""#,      // 非十六进制
        r#""\uD800""#,      // 孤立高位代理
        r#""\uDC00""#,      // 孤立低位代理
        r#""\uD800\u0041""#, // 高位后面不是低位
        r#""\uD800 x""#,    // 高低位之间有空白
        r#""abc\"#,         // 字符串未闭合
    ] {
        let got = parse(text);
        assert!(got.is_err(), "非法输入不应通过：{text}");
        assert!(matches!(got, Err(ParseError::Syntax { .. })), "{text} -> {got:?}");
    }
}

#[test]
fn 非法例数字字面量() {
    for text in ["01", "-01", "1.", ".5", "+1", "NaN", "Infinity", "-Infinity", "1e", "1e+", "--1", "0x10"] {
        let got = parse(text);
        assert!(got.is_err(), "非法数字不应通过：{text}");
    }
}

#[test]
fn 非法例未闭合容器与尾随内容() {
    for text in ["[1,2", r#"{"a":1"#, "[[[]]", "[1] [2]", "nullx", "true false"] {
        let got = parse(text);
        assert!(got.is_err(), "非法输入不应通过：{text}");
    }
    // 尾随内容专门断言变体。
    assert!(matches!(parse("123 abc"), Err(ParseError::TrailingContent { offset: 4 })));
}

#[test]
fn 非法例深度129被拒且报_depth_exceeded() {
    let text = format!("{}0{}", "[".repeat(129), "]".repeat(129));
    match parse(&text) {
        Err(ParseError::DepthExceeded { limit }) => assert_eq!(limit, MAX_DEPTH),
        other => panic!("深度 129 必须被拒且给出 DepthExceeded，实际：{other:?}"),
    }
}

#[test]
fn 非法例未转义控制字符与_nul字节() {
    // 字符串中的裸控制字符（U+0001）必须拒绝。
    let with_control = format!("\"a\u{0001}b\"");
    assert!(parse(&with_control).is_err(), "未转义控制字符必须拒绝");
    // 整个输入含 NUL 字节：NUL 落在字符串外，属于非法值开头。
    let with_nul = format!("{}\0{}", "\"a\"", "");
    assert!(parse(&with_nul).is_err(), "尾随 NUL 必须拒绝");
}

#[test]
fn 非法例非法_utf8字节在入口被挡住() {
    // parse 的入参是 &str，非法 UTF-8 在系统边界就不可能被构造出来。
    // 用运行期构造的字节数组，避免编译器把字面量折叠成常量并告警。
    let bad: Vec<u8> = vec![0x22, 0xFF, 0xFE, 0x22]; // " <ff> <fe> "
    assert!(std::str::from_utf8(&bad).is_err(), "非法 UTF-8 不能转成 &str，自然无法进入解析器");
}

// ---------------------------------------------------------------------------
// 3. 确定性
// ---------------------------------------------------------------------------

#[test]
fn 确定性同一输入两次写出字节相同() {
    let text = r#"{"乙":[1,2.5,{"丙":"你好"}],"甲":null,"丁":true}"#;
    let value = parse(text).expect("应当解析成功");
    let first = to_string(&value);
    let second = to_string(&value);
    assert_eq!(first.as_bytes(), second.as_bytes());
    assert_eq!(to_vec(&value), first.as_bytes());
}

#[test]
fn 确定性对象键序严格保插入序而非字典序() {
    // 插入序「 zeta, alpha, 中, beta 」与字典序完全不同。
    let mut object = Value::object();
    object.insert("zeta", Value::Int(1));
    object.insert("alpha", Value::Int(2));
    object.insert("中", Value::Int(3));
    object.insert("beta", Value::Int(4));
    let written = to_string(&object);
    assert_eq!(written, r#"{"zeta":1,"alpha":2,"中":3,"beta":4}"#);

    // 解析路径也必须保留输入顺序，不能暗地里排序。
    let parsed = parse(r#"{"zeta":1,"alpha":2,"中":3,"beta":4}"#).expect("应当解析成功");
    let keys: Vec<&str> = parsed.as_object().unwrap().iter().map(|(k, _)| k.as_str()).collect();
    assert_eq!(keys, vec!["zeta", "alpha", "中", "beta"]);
    assert_eq!(to_string(&parsed), written);
}

#[test]
fn 确定性整数与浮点写出字节不同() {
    assert_eq!(to_string(&Value::Int(1)), "1");
    assert_eq!(to_string(&Value::Float(1.0)), "1.0");
    assert_ne!(to_string(&Value::Int(1)).as_bytes(), to_string(&Value::Float(1.0)).as_bytes());
    // 浮点一律带小数点或指数，避免压成整数形态。
    assert_eq!(to_string(&Value::Float(100.0)), "100.0");
    assert_eq!(to_string(&Value::Float(1e30)), "1e30");
}

// ---------------------------------------------------------------------------
// 4. 往返
// ---------------------------------------------------------------------------

#[test]
fn 往返parsetostringtoparse结构与字节均稳定() {
    let samples = [
        r#"{"a":1,"b":[2.0,-3,"四",true,null],"c":{}}"#,
        r#"["\"","\\","\n","\uD83D\uDE00",0,-0,1e-9]"#,
        r#"{"嵌套":{"层":[{"再层":"值"}]}}"#,
    ];
    for text in samples {
        let first = parse(text).unwrap_or_else(|e| panic!("{text} 应当合法：{e}"));
        let written = to_string(&first);
        let second = parse(&written).unwrap_or_else(|e| panic!("往返后应当合法：{written} -> {e}"));
        assert_eq!(first, second, "往返结构必须相等，中间串：{written}");
        assert_eq!(written, to_string(&second), "第二次写出字节必须相同");
    }
}

// ---------------------------------------------------------------------------
// 5. 对抗：超长与畸形输入不崩溃
// ---------------------------------------------------------------------------

#[test]
fn 对抗十万字符字符串不崩溃且内容完整() {
    let payload = "烛".repeat(100_000); // 30 万字节，10 万个字符
    let text = format!("\"{payload}\"");
    let value = parse(&text).expect("超长字符串应当合法");
    let got = value.as_str().expect("应当是字符串");
    assert_eq!(got.chars().count(), 100_000);
    assert_eq!(to_string(&value).len(), text.len());
}

#[test]
fn 对抗深度500被拒而不是栈溢出() {
    let text = format!("{}null{}", "[".repeat(500), "]".repeat(500));
    let result = catch_unwind(|| parse(&text));
    assert!(result.is_ok(), "深度 500 不得让进程 panic / 栈溢出");
    let err = result.unwrap().expect_err("深度 500 必须被拒绝");
    assert!(matches!(err, ParseError::DepthExceeded { .. }), "应当报深度错误，实际：{err:?}");

    // 对象形式的深度 500 同样检验。
    let text_obj = format!("{}0{}", "{\"a\":".repeat(500), "}".repeat(500));
    let result_obj = catch_unwind(|| parse(&text_obj));
    assert!(result_obj.is_ok(), "对象深度 500 不得 panic");
    assert!(result_obj.unwrap().is_err(), "对象深度 500 必须被拒绝");
}

#[test]
fn 对抗恶意转义后的多字节字符必须返回错误而非panic() {
    // \\u 后面若不是四位 ASCII 十六进制，而是一串多字节 UTF-8 字符，
    // 解析器必须返回 Syntax 错误。此例刻意让「取 4 字节」落在多字节字符中间。
    let text = "\"\\u你你好\"";
    let result = catch_unwind(|| parse(text));
    assert!(result.is_ok(), "畸形 \\u 转义不得 panic，实际发生了 panic（可能被切片在 UTF-8 字符中间）");
    assert!(matches!(result.unwrap(), Err(ParseError::Syntax { .. })), "应当返回语法错误");
}

#[test]
fn 对抗畸形输入循环不产生非法值() {
    let fuzz = [
        "", " ", "[", "]", "{", "}", ":", ",", "\\", "\"", "\"\\", "\"\\u", "\"\\u0", "[-]",
        "[,1]", "{\"\":}", "{\"\":1,,}", "{\"a\" 1}", "nul", "tru", "fals", "1..2", "1e--2",
    ];
    for text in fuzz {
        let result = catch_unwind(|| parse(text));
        assert!(result.is_ok(), "畸形输入不得 panic：{text:?}");
        let value = result.unwrap();
        assert!(value.is_err(), "畸形输入不得解析成功：{text:?}");
    }
}

// ---------------------------------------------------------------------------
// 6. Round 2 回归：QA 新造的 UTF-8 边界对抗向量（不与工程师 6 条复用）
// ---------------------------------------------------------------------------

#[test]
fn round2_新造_utf8边界对抗向量一律报错且不panic() {
    // 每条都是 QA 本轮新造；目标覆盖 \u 后跟 1/2/3/4 字节 UTF-8 字符、
    // hex 位夹杂多字节、高位代理后跟多字节、\u 处提前结束、超长输入偏移。
    let cases: Vec<(&str, String)> = vec![
        ("Post1_后跟1字节ASCII", r#""\uA""#.to_string()),
        ("Post2_后跟2字节é_落在hex第4位", r#""\u123é""#.to_string()),
        ("Post3_后跟3字节你_落在hex第2位", r#""\u12你""#.to_string()),
        ("Post4_后跟3字节你_落在hex第4位", r#""\u123你""#.to_string()),
        ("Post5_后跟4字节emoji_落在hex第2位", r#""\u1😀""#.to_string()),
        ("Post6_后跟4字节emoji_落在hex第3位", r#""\u12😀""#.to_string()),
        ("Post7_后跟4字节emoji_落在hex第4位", r#""\u123😀""#.to_string()),
        ("Mix1_hex中夹2字节é", r#""\u1é2f""#.to_string()),
        ("Mix2_hex中夹3字节你", r#""\uD你3D""#.to_string()),
        ("Mix3_hex中夹4字节emoji", r#""\uD8😀D""#.to_string()),
        ("Surr1_高位代理后跟2字节é", r#""\uD83Dé""#.to_string()),
        ("Surr2_高位代理后跟3字节你", r#""\uD83D你""#.to_string()),
        ("Surr3_高位代理后跟4字节emoji", r#""\uD83D😀""#.to_string()),
        ("End1_字符串在u处结束", r#""\u"#.to_string()),
        ("End2_字符串在1位hex后结束", r#""\uA"#.to_string()),
        ("End3_字符串在3位hex后结束", r#""\uD83"#.to_string()),
        ("Offset1_超长前缀后跟畸形u", format!("\"{}\\u你\"", "a".repeat(100_000))),
        ("Offset2_十万中文后跟畸形u", format!("\"{}\\u12😀\"", "中".repeat(100_000))),
        ("Offset3_嵌套数组末位畸形u", format!(r#"[{},"\u你"]"#, "1,".repeat(1000))),
    ];

    for (name, text) in &cases {
        let result = catch_unwind(|| parse(text));
        assert!(result.is_ok(), "{name}：不得 panic（saturating_add + [u8]::get 应当挡住）");
        let parsed = result.unwrap();
        assert!(parsed.is_err(), "{name}：畸形转义必须返回 Err，实际解析成功");
        assert!(
            matches!(parsed, Err(ParseError::Syntax { .. })),
            "{name}：应当返回 Syntax，实际：{parsed:?}"
        );
    }
}

#[test]
fn round2_修复未削弱正常路径() {
    // 合法 \uXXXX（含小写 hex、零值）与代理对仍通过。
    assert_eq!(parse(r#""\u0041""#).unwrap(), Value::String("A".to_string()));
    assert_eq!(parse(r#""\u00e9""#).unwrap(), Value::String("é".to_string()));
    assert_eq!(parse(r#""\u0000""#).unwrap(), Value::String("\0".to_string()));
    assert_eq!(parse(r#""\uD83D\uDE00""#).unwrap(), Value::String("😀".to_string()));
    assert_eq!(parse(r#""\u4F60\u597D""#).unwrap(), Value::String("你好".to_string()));

    // 边界深度 128 仍接受、129 仍拒绝。
    let d128 = format!("{}0{}", "[".repeat(128), "]".repeat(128));
    assert!(parse(&d128).is_ok(), "深度 128 应当仍接受");
    let d129 = format!("{}0{}", "[".repeat(129), "]".repeat(129));
    assert!(matches!(parse(&d129), Err(ParseError::DepthExceeded { .. })), "深度 129 应当仍拒绝");

    // 确定性写出未变。
    let value = parse(r#"{"乙":[1,2.5,{"丙":"你好😀"}],"甲":null}"#).unwrap();
    assert_eq!(to_string(&value), to_string(&value));
    assert_eq!(to_string(&Value::Int(1)), "1");
    assert_eq!(to_string(&Value::Float(1.0)), "1.0");
}
