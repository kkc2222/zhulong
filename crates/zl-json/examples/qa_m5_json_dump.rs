//! QA 交叉 oracle 工具：把 `zl_json::parse` 的结果输出为与语言无关的结构签名，
//! 供与 Python `json` 模块的独立解析结果逐项对照（比数值，不比字符串）。
//! 用法：cargo run -p zl-json --example qa_m5_json_dump -- <json文件>

use zl_json::Value;

fn signature(value: &Value, out: &mut String) {
    match value {
        Value::Null => out.push('N'),
        Value::Bool(true) => out.push_str("B:1"),
        Value::Bool(false) => out.push_str("B:0"),
        Value::Int(n) => out.push_str(&format!("I:{n}")),
        // f64 位模式：与 Python struct.pack('>d', x).hex() 可直接对照。
        Value::Float(f) => out.push_str(&format!("F:{:016x}", f.to_bits())),
        Value::String(s) => out.push_str(&format!("S:{}:{}", s.chars().count(), s)),
        Value::Array(items) => {
            out.push('A');
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push('|');
                }
                signature(item, out);
            }
            out.push(']');
        }
        Value::Object(entries) => {
            out.push('O');
            out.push('{');
            for (i, (key, item)) in entries.iter().enumerate() {
                if i > 0 {
                    out.push('|');
                }
                out.push_str(key);
                out.push('=');
                signature(item, out);
            }
            out.push('}');
        }
    }
}

fn main() {
    let path = std::env::args().nth(1).expect("用法：qa_m5_json_dump <json文件>");
    let text = std::fs::read_to_string(&path).expect("读取输入失败");
    let value = zl_json::parse(&text).expect("QA 大样例必须是合法 JSON");
    let mut out = String::new();
    signature(&value, &mut out);
    println!("{out}");
}
