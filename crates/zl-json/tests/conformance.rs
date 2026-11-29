//! E01 验收：自研 JSON 编解码的 RFC 8259 正反例与字节确定性。
//!
//! 正例逐组覆盖字面量、数字、字符串转义、代理对与容器；反例逐组覆盖
//! 尾随逗号、前导零、非法转义、深度上限与尾随内容。
//! 最后一组锁住「两次写出字节相同」与「键序不变」两条硬验收。

use zl_json::{parse, to_string, to_vec, ParseError, Value, MAX_DEPTH};

// ---------------- RFC 8259 正例 ----------------

#[test]
fn 空值与布尔字面量都能解析() {
    assert_eq!(parse("null").unwrap(), Value::Null);
    assert_eq!(parse("true").unwrap(), Value::Bool(true));
    assert_eq!(parse("false").unwrap(), Value::Bool(false));
}

#[test]
fn 正负整数保持整数变体() {
    assert_eq!(parse("0").unwrap(), Value::Int(0));
    assert_eq!(parse("42").unwrap(), Value::Int(42));
    assert_eq!(parse("-17").unwrap(), Value::Int(-17));
    assert_eq!(parse("-0").unwrap(), Value::Int(0));
}

#[test]
fn 浮点与指数都能解析() {
    assert_eq!(parse("1.0").unwrap(), Value::Float(1.0));
    assert_eq!(parse("-0.5").unwrap(), Value::Float(-0.5));
    assert_eq!(parse("1e3").unwrap(), Value::Float(1000.0));
    assert_eq!(parse("2.5E-2").unwrap(), Value::Float(0.025));
}

#[test]
fn 空字符串与常见转义都能解析() {
    let value = parse(r#""\"\\\/\b\f\n\r\t""#).unwrap();
    assert_eq!(value.as_str(), Some("\"\\/\u{0008}\u{000C}\n\r\t"));
    assert_eq!(parse(r#""""#).unwrap(), Value::String(String::new()));
}

#[test]
fn unicode_转义按码点解析() {
    let value = parse(r#""\u4f60\u597d""#).unwrap();
    assert_eq!(value.as_str(), Some("你好"));
    let value = parse(r#""\u0041""#).unwrap();
    assert_eq!(value.as_str(), Some("A"));
}

#[test]
fn 代理对合成补充平面字符() {
    // U+1F600 = 高代理 D83D + 低代理 DE00。
    let value = parse(r#""\uD83D\uDE00""#).unwrap();
    assert_eq!(value.as_str(), Some("\u{1F600}"));
    let value = parse(r#""\ud83d\ude00""#).unwrap();
    assert_eq!(value.as_str(), Some("\u{1F600}"));
}

#[test]
fn 空数组与空对象都能解析() {
    assert_eq!(parse("[]").unwrap(), Value::Array(Vec::new()));
    assert_eq!(parse("{}").unwrap(), Value::Object(Vec::new()));
    assert_eq!(parse("[ ]").unwrap(), Value::Array(Vec::new()));
    assert_eq!(parse("{ }").unwrap(), Value::Object(Vec::new()));
}

#[test]
fn 数组与对象可以任意嵌套() {
    let value = parse(r#"{"a":[1,{"b":null}],"c":[]}"#).unwrap();
    let array = value.get("a").and_then(Value::as_array).expect("a 是数组");
    assert_eq!(array.len(), 2);
    let inner = array[1].as_object().expect("数组第二项是对象");
    assert_eq!(inner[0].0, "b");
    assert_eq!(inner[0].1, Value::Null);
}

#[test]
fn 对象键保持插入序() {
    let value = parse(r#"{"乙":2,"甲":1,"丙":3}"#).unwrap();
    let entries = value.as_object().expect("应当是对象");
    let keys: Vec<&str> = entries.iter().map(|(key, _)| key.as_str()).collect();
    assert_eq!(keys, vec!["乙", "甲", "丙"]);
}

#[test]
fn 四种_json_空白都被接受() {
    let value = parse(" \t\n{ \r\n \"a\" : [ 1 , 2 ] }\t").unwrap();
    assert_eq!(value.get("a").and_then(Value::as_array).unwrap().len(), 2);
}

#[test]
fn 中文与非_ascii_字符原样保留() {
    let value = parse(r#""烛龙浏览器 🌏""#).unwrap();
    assert_eq!(value.as_str(), Some("烛龙浏览器 🌏"));
}

#[test]
fn 深度恰好一百二十八层通过() {
    let text = format!("{}{}", "[".repeat(MAX_DEPTH), "]".repeat(MAX_DEPTH));
    let mut value = parse(&text).expect("128 层应当在允许范围内");
    // 128 层容器里，最外层到最内层之间有 127 次下标访问。
    for _ in 0..MAX_DEPTH - 1 {
        value = value.as_array().expect("每一层都是数组")[0].clone();
    }
    assert_eq!(value, Value::Array(Vec::new()));
}

#[test]
fn 超出_i64_的整数退化为浮点而不拒绝() {
    // RFC 8259 不限制数字精度；Value 只有 i64 / f64 两档，超出后保留浮点近似。
    let value = parse("99999999999999999999999").unwrap();
    assert!(matches!(value, Value::Float(_)));
}

// ---------------- RFC 8259 反例 ----------------

#[test]
fn 深度一百二十九层被拒() {
    let text = format!("{}{}", "[".repeat(MAX_DEPTH + 1), "]".repeat(MAX_DEPTH + 1));
    assert_eq!(parse(&text), Err(ParseError::DepthExceeded { limit: MAX_DEPTH }));
}

#[test]
fn 数组尾随逗号被拒() {
    assert!(matches!(parse("[1,]"), Err(ParseError::Syntax { .. })));
}

#[test]
fn 对象尾随逗号被拒() {
    assert!(matches!(parse(r#"{"a":1,}"#), Err(ParseError::Syntax { .. })));
}

#[test]
fn 单引号字符串被拒() {
    assert!(matches!(parse("'abc'"), Err(ParseError::Syntax { .. })));
}

#[test]
fn 未转义控制字符被拒() {
    assert!(matches!(parse("\"a\nb\""), Err(ParseError::Syntax { .. })));
}

#[test]
fn 非法转义被拒() {
    assert!(matches!(parse(r#""\q""#), Err(ParseError::Syntax { .. })));
}

#[test]
fn 孤立高代理被拒() {
    assert!(matches!(parse(r#""\uD83D""#), Err(ParseError::Syntax { .. })));
    assert!(matches!(parse(r#""\uD83D\u0041""#), Err(ParseError::Syntax { .. })));
}

#[test]
fn 孤立低代理被拒() {
    assert!(matches!(parse(r#""\uDE00""#), Err(ParseError::Syntax { .. })));
}

#[test]
fn 残缺_unicode_转义被拒() {
    assert!(matches!(parse(r#""\u12""#), Err(ParseError::Syntax { .. })));
    assert!(matches!(parse(r#""\uZZZZ""#), Err(ParseError::Syntax { .. })));
}

#[test]
fn 前导零被拒() {
    assert!(matches!(parse("01"), Err(ParseError::Syntax { .. })));
    assert!(matches!(parse("-01"), Err(ParseError::Syntax { .. })));
}

#[test]
fn 小数点后无数字被拒() {
    assert!(matches!(parse("1."), Err(ParseError::Syntax { .. })));
}

#[test]
fn 指数后无数字被拒() {
    assert!(matches!(parse("1e"), Err(ParseError::Syntax { .. })));
    assert!(matches!(parse("1e+"), Err(ParseError::Syntax { .. })));
}

#[test]
fn 加号开头被拒() {
    assert!(matches!(parse("+1"), Err(ParseError::Syntax { .. })));
}

#[test]
fn nan_与_infinity_被拒() {
    assert!(matches!(parse("NaN"), Err(ParseError::Syntax { .. })));
    assert!(matches!(parse("Infinity"), Err(ParseError::Syntax { .. })));
    assert!(matches!(parse("-Infinity"), Err(ParseError::Syntax { .. })));
}

#[test]
fn 尾随内容被拒且给出偏移() {
    assert_eq!(parse("true false"), Err(ParseError::TrailingContent { offset: 5 }));
    assert_eq!(parse("{} x"), Err(ParseError::TrailingContent { offset: 3 }));
}

#[test]
fn 空输入被拒() {
    assert!(matches!(parse(""), Err(ParseError::Syntax { .. })));
    assert!(matches!(parse("   "), Err(ParseError::Syntax { .. })));
}

#[test]
fn 未闭合数组被拒() {
    assert!(matches!(parse("[1,2"), Err(ParseError::Syntax { .. })));
}

#[test]
fn 未闭合对象被拒() {
    assert!(matches!(parse(r#"{"a":1"#), Err(ParseError::Syntax { .. })));
}

#[test]
fn 未加引号的键被拒() {
    assert!(matches!(parse("{a:1}"), Err(ParseError::Syntax { .. })));
}

#[test]
fn 键值之间缺冒号被拒() {
    assert!(matches!(parse(r#"{"a" 1}"#), Err(ParseError::Syntax { .. })));
}

#[test]
fn 缺少逗号被拒() {
    assert!(matches!(parse("[1 2]"), Err(ParseError::Syntax { .. })));
    assert!(matches!(parse(r#"{"a":1 "b":2}"#), Err(ParseError::Syntax { .. })));
}

// ---------------- 确定性写出 ----------------

#[test]
fn 两次写出字节完全相同() {
    let text = r#"{"名字":"烛龙","数字":42,"小数":1.5,"数组":[true,null,"文本"]}"#;
    let value = parse(text).unwrap();
    let first = to_string(&value);
    let second = to_string(&value);
    assert_eq!(first.as_bytes(), second.as_bytes());
    assert_eq!(first, second);
}

#[test]
fn 写出后重解析键序不变() {
    let value = parse(r#"{"丙":3,"甲":1,"乙":2}"#).unwrap();
    let written = to_string(&value);
    let reparsed = parse(&written).unwrap();
    assert_eq!(value, reparsed);
    let before: Vec<&str> = value.as_object().unwrap().iter().map(|(key, _)| key.as_str()).collect();
    let after: Vec<&str> = reparsed.as_object().unwrap().iter().map(|(key, _)| key.as_str()).collect();
    assert_eq!(before, after);
}

#[test]
fn 整数与浮点写出字节不同() {
    assert_ne!(to_string(&Value::Int(1)).as_bytes(), to_string(&Value::Float(1.0)).as_bytes());
    assert_eq!(to_string(&Value::Int(1)), "1");
    assert_eq!(to_string(&Value::Float(1.0)), "1.0");
}

#[test]
fn 浮点使用最短往返表示() {
    assert_eq!(to_string(&Value::Float(0.1)), "0.1");
    assert_eq!(to_string(&Value::Float(1e30)), "1e30");
    assert_eq!(to_string(&Value::Float(-0.0)), "-0.0");
}

#[test]
fn to_vec_与_to_string_字节一致() {
    let value = parse(r#"{"键":"值","列表":[1,2,3]}"#).unwrap();
    assert_eq!(to_vec(&value), to_string(&value).into_bytes());
}

#[test]
fn 嵌套结构的写出确定且紧凑() {
    let mut object = Value::object();
    object.insert("外", Value::Array(vec![Value::Int(1), Value::object(), Value::Bool(false)]));
    let written = to_string(&object);
    assert_eq!(written, r#"{"外":[1,{},false]}"#);
    assert_eq!(parse(&written).unwrap(), object);
}

#[test]
fn 写出不产生多余空白() {
    let value = parse("  { \"a\" : [ 1 , 2 ] }  ").unwrap();
    assert_eq!(to_string(&value), r#"{"a":[1,2]}"#);
}

#[test]
fn 解析错误文案为中文() {
    let error = parse("[1,]").unwrap_err();
    let text = error.to_string();
    assert!(text.contains("JSON 语法错误"), "实际文案：{text}");
    let error = parse("true x").unwrap_err();
    assert!(error.to_string().contains("多余内容"));
}

#[test]
fn 解析错误实现标准错误特征() {
    fn assert_error<T: std::error::Error + Send + Sync>() {}
    assert_error::<ParseError>();
}

// ---------------- 畸形 \\u 转义的 UTF-8 边界回归 ----------------

/// 用 `catch_unwind` 显式锁住「畸形输入返回 Err 而不是 panic」。
fn 不崩溃解析(text: &str) -> Result<Value, ParseError> {
    std::panic::catch_unwind(|| parse(text)).expect("解析畸形输入不应 panic")
}

#[test]
fn u_转义后紧跟两字节字符返回错误不崩溃() {
    // é 占 2 字节，`start + 4` 会落进后面的字符内部。
    assert!(matches!(不崩溃解析("\"\\ué你\""), Err(ParseError::Syntax { .. })));
}

#[test]
fn u_转义后紧跟三字节字符返回错误不崩溃() {
    // QA 的复现输入：`\u` 后直接跟中文。
    assert!(matches!(不崩溃解析("\"\\u你你好\""), Err(ParseError::Syntax { .. })));
}

#[test]
fn u_转义后紧跟四字节字符返回错误不崩溃() {
    // 一位合法十六进制后出现 4 字节 emoji，`start + 4` 落在 emoji 内部。
    assert!(matches!(不崩溃解析("\"\\ua🌏x\""), Err(ParseError::Syntax { .. })));
}

#[test]
fn u_转义后字符串提前结束返回错误不崩溃() {
    assert!(matches!(不崩溃解析("\"\\u\""), Err(ParseError::Syntax { .. })));
    assert!(matches!(不崩溃解析("\"\\u1\""), Err(ParseError::Syntax { .. })));
    assert!(matches!(不崩溃解析("\"\\u123\""), Err(ParseError::Syntax { .. })));
}

#[test]
fn 高位代理后跟多字节字符返回错误不崩溃() {
    assert!(matches!(不崩溃解析("\"\\uD83D你\""), Err(ParseError::Syntax { .. })));
    assert!(matches!(不崩溃解析("\"\\uD83D🌏\""), Err(ParseError::Syntax { .. })));
}

#[test]
fn 合法代理对仍可正常解析() {
    // 回归修复没有削弱正常路径。
    assert_eq!(不崩溃解析("\"\\uD83D\\uDE00\"").unwrap(), Value::String("\u{1F600}".to_string()));
}
