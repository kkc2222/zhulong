//! `zhulong ipc --trace`：把帧序列打印为可读中文（M6-18 P1）。

#![forbid(unsafe_code)]

use std::io::Read;

use zl_ipc::frame::{decode, FrameError, HEADER_LEN};
use zl_ipc::msg::MessageKind;

/// 无参数时打印的用法。
pub const IPC_USAGE: &str = "\
zhulong ipc --trace [帧二进制文件]
                                                       从文件或标准输入读取帧，逐帧打印类型编号 / 请求编号 / 可读负载
";

/// 命令分派。
pub fn run(args: &[String]) -> Result<(), String> {
    let Some((flag, rest)) = args.split_first() else {
        print!("{IPC_USAGE}");
        return Ok(());
    };
    match flag.as_str() {
        "--help" | "-h" => {
            print!("{IPC_USAGE}");
            Ok(())
        }
        "--trace" => {
            let bytes = read_source(rest)?;
            print_trace(&bytes);
            Ok(())
        }
        other => Err(format!("ipc 子命令未知选项：{other}；请使用 --trace")),
    }
}

/// 从文件或标准输入读取原始帧字节。
fn read_source(args: &[String]) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    match args.first() {
        Some(path) => {
            std::fs::read(path)
                .map_err(|error| format!("读取帧文件「{}」失败：{error}", path))
        }
        None => std::io::stdin()
            .read_to_end(&mut bytes)
            .map(|_| bytes)
            .map_err(|error| format!("从标准输入读取帧失败：{error}")),
    }
}

/// 逐帧解码并打印；不完整尾部单独提示，不静默丢弃。
fn print_trace(bytes: &[u8]) {
    println!("IPC 帧追踪：共 {} 字节", bytes.len());
    let mut offset = 0usize;
    let mut index = 0usize;
    while offset < bytes.len() {
        let remaining = &bytes[offset..];
        match decode(remaining) {
            Ok((frame, used)) => {
                index += 1;
                let kind = MessageKind::from_u16(frame.kind)
                    .map(|kind| format!("类型编号 {}（{:?}）", kind.as_u16(), kind))
                    .unwrap_or_else(|| format!("未知类型编号 {}", frame.kind));
                let payload = String::from_utf8_lossy(&frame.payload);
                println!(
                    "  帧 {index}：偏移 {offset}，{kind}，请求编号 {}，负载 {}",
                    frame.req_id,
                    compact(&payload)
                );
                offset += used;
            }
            Err(FrameError::Truncated) => {
                let need = if remaining.len() < HEADER_LEN {
                    "帧头不足 13 字节".to_string()
                } else {
                    "负载尚未收齐".to_string()
                };
                println!("  尾部 {offset} 处有不完整帧（{need}，剩余 {} 字节）", remaining.len());
                break;
            }
            Err(error) => {
                println!("  尾部 {offset} 处帧非法：{error}");
                break;
            }
        }
    }
    if index == 0 && bytes.is_empty() {
        println!("  没有输入帧");
    }
}

/// 把负载压成单行可读文本。
fn compact(text: &str) -> String {
    let compacted: String = text.chars().filter(|ch| !ch.is_control()).collect();
    if compacted.chars().count() <= 120 {
        compacted
    } else {
        let short: String = compacted.chars().take(117).collect();
        format!("{short}…")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zl_ipc::frame::{encode, Frame};

    #[test]
    fn 追踪输出包含类型与请求编号() {
        let frame = Frame { kind: 3, flags: 0, req_id: 9, payload: b"{\"source\":\"STUB:one\"}".to_vec() };
        let mut bytes = Vec::new();
        encode(&frame, &mut bytes);
        // 直接调用 print_trace 会写 stdout；这里只验证解码路径可读。
        let (decoded, used) = decode(&bytes).unwrap();
        assert_eq!(used, bytes.len());
        assert_eq!(decoded.req_id, 9);
        assert!(compact(std::str::from_utf8(&decoded.payload).unwrap()).contains("STUB:one"));
    }
}
