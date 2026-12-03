//! 帧编解码（裁定 D-15：帧头严格 **13 字节**）。
//!
//! 字节布局（一切多字节整数小端，`to_le_bytes` / `from_le_bytes`，零 `unsafe`）：
//!
//! | 偏移 | 长度 | 字段 |
//! | --- | --- | --- |
//! | 0 | 4 | `payload_len: u32` |
//! | 4 | 1 | `proto_major: u8` |
//! | 5 | 1 | `proto_minor: u8` |
//! | 6 | 2 | `kind: u16` |
//! | 8 | 1 | `flags: u8`（bit0：1=二进制，0=UTF-8 JSON） |
//! | 9 | 4 | `req_id: u32`（0 保留给通知） |
//!
//! `payload_len` 超限先返回 [`FrameError::PayloadTooLarge`]，**绝不按它分配内存**。
//! 主版本 0 视作流错位（`Misaligned`），其他非 1 的主版本视作远端版本过新
//! （`VersionMismatch`，调用方应断开连接）；两者是**独立错误码**。

use std::fmt;

/// 当前协议主版本；不符即断开连接。
pub const PROTO_MAJOR: u8 = 1;
/// 当前协议次版本；握手时取两端较小值。
pub const PROTO_MINOR: u8 = 0;
/// 单帧负载上限（64 MiB）；超过则拒绝且不分配。
pub const MAX_PAYLOAD: usize = 64 << 20;
/// 帧头长度：`4 + 1 + 1 + 2 + 1 + 4 = 13`（裁定 D-15，不是 12）。
pub const HEADER_LEN: usize = 13;
/// `flags` 的 bit0：1 表示二进制负载，0 表示 UTF-8 JSON。
pub const FLAG_BINARY: u8 = 0x01;

/// 一帧：13 字节头 + 负载。
///
/// `payload_len` 不进结构体，编码时按 `payload.len()` 写出；版本由常量编码。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    /// [`crate::msg::MessageKind`] 的显式 `u16` 编号。
    pub kind: u16,
    /// `bit0` 为负载类型，其余位保留（非 0 返回 `InvalidFlags`）。
    pub flags: u8,
    /// 请求/响应关联编号；通知恒为 0。
    pub req_id: u32,
    /// 负载字节。
    pub payload: Vec<u8>,
}

/// 已解码的 13 字节帧头。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Header {
    /// 负载字节数。
    pub payload_len: u32,
    /// 主版本。
    pub proto_major: u8,
    /// 次版本。
    pub proto_minor: u8,
    /// 消息类型编号。
    pub kind: u16,
    /// 负载类型标志。
    pub flags: u8,
    /// 请求编号。
    pub req_id: u32,
}

/// 帧级错误（调用方错误，可分类处理）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameError {
    /// 帧头或负载不足，读线程应继续拼包。
    Truncated,
    /// 主版本为 0 等非法值，判定为流错位。
    Misaligned,
    /// 负载超过 [`MAX_PAYLOAD`]，未分配内存。
    PayloadTooLarge(usize),
    /// 主版本不符（远端版本过新），应断开连接。
    VersionMismatch {
        /// 对端主版本。
        got: u8,
    },
    /// 保留了未定义的标志位。
    InvalidFlags(u8),
}

impl fmt::Display for FrameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FrameError::Truncated => f.write_str("帧尚未收齐：帧头或负载不足"),
            FrameError::Misaligned => f.write_str("帧流错位：主版本字段非法（为 0）"),
            FrameError::PayloadTooLarge(bytes) => {
                write!(f, "帧负载 {bytes} 字节超过上限 {} 字节，已拒绝且未分配", MAX_PAYLOAD)
            }
            FrameError::VersionMismatch { got } => {
                write!(f, "协议主版本不符：本端为 {PROTO_MAJOR}，对端为 {got}，需要断开连接")
            }
            FrameError::InvalidFlags(flags) => {
                write!(f, "帧标志位含未定义位：0x{flags:02x}")
            }
        }
    }
}

impl std::error::Error for FrameError {}

/// 只解析 13 字节帧头并校验，**不读取负载**。
///
/// 读线程先用它拿到 `payload_len`，再做上限判断，最后才分配负载缓冲。
pub fn decode_header(buf: &[u8]) -> Result<Header, FrameError> {
    if buf.len() < HEADER_LEN {
        return Err(FrameError::Truncated);
    }
    let header = Header {
        payload_len: u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]),
        proto_major: buf[4],
        proto_minor: buf[5],
        kind: u16::from_le_bytes([buf[6], buf[7]]),
        flags: buf[8],
        req_id: u32::from_le_bytes([buf[9], buf[10], buf[11], buf[12]]),
    };
    if header.proto_major == 0 {
        return Err(FrameError::Misaligned);
    }
    if header.proto_major != PROTO_MAJOR {
        return Err(FrameError::VersionMismatch { got: header.proto_major });
    }
    if header.flags & !FLAG_BINARY != 0 {
        return Err(FrameError::InvalidFlags(header.flags));
    }
    if header.payload_len as usize > MAX_PAYLOAD {
        return Err(FrameError::PayloadTooLarge(header.payload_len as usize));
    }
    Ok(header)
}

/// 解码一帧，返回 `(帧, 消耗字节数)`。
///
/// 帧头校验先于负载长度判断；负载不足时返回 [`FrameError::Truncated`]，
/// 由调用方继续拼包。
pub fn decode(buf: &[u8]) -> Result<(Frame, usize), FrameError> {
    let header = decode_header(buf)?;
    let total = HEADER_LEN + header.payload_len as usize;
    if buf.len() < total {
        return Err(FrameError::Truncated);
    }
    let payload = buf[HEADER_LEN..total].to_vec();
    Ok((
        Frame {
            kind: header.kind,
            flags: header.flags,
            req_id: header.req_id,
            payload,
        },
        total,
    ))
}

/// 把一帧追加到 `out`：13 字节小端头 + 负载。
///
/// 同一 `Frame` 连续编码两次结果逐字节相同。调用方应先确认
/// `frame.payload.len() <= MAX_PAYLOAD`（传输层 `send` 已做该检查）。
pub fn encode(frame: &Frame, out: &mut Vec<u8>) {
    let payload_len = frame.payload.len() as u32;
    out.extend_from_slice(&payload_len.to_le_bytes());
    out.push(PROTO_MAJOR);
    out.push(PROTO_MINOR);
    out.extend_from_slice(&frame.kind.to_le_bytes());
    out.push(frame.flags);
    out.extend_from_slice(&frame.req_id.to_le_bytes());
    out.extend_from_slice(&frame.payload);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 帧头恰好十三字节且偏移正确() {
        let frame = Frame {
            kind: 0x0203,
            flags: FLAG_BINARY,
            req_id: 0x04050607,
            payload: vec![0xaa, 0xbb],
        };
        let mut bytes = Vec::new();
        encode(&frame, &mut bytes);
        assert_eq!(bytes.len(), HEADER_LEN + 2);
        assert_eq!(&bytes[0..4], &2u32.to_le_bytes());
        assert_eq!(bytes[4], PROTO_MAJOR);
        assert_eq!(bytes[5], PROTO_MINOR);
        assert_eq!(&bytes[6..8], &0x0203u16.to_le_bytes());
        assert_eq!(bytes[8], FLAG_BINARY);
        assert_eq!(&bytes[9..13], &0x04050607u32.to_le_bytes());
        assert_eq!(&bytes[13..], &[0xaa, 0xbb]);
    }

    #[test]
    fn 同一帧两次编码逐字节相同() {
        let frame = Frame { kind: 3, flags: 0, req_id: 7, payload: b"{\"a\":1}".to_vec() };
        let mut first = Vec::new();
        let mut second = Vec::new();
        encode(&frame, &mut first);
        encode(&frame, &mut second);
        assert_eq!(first, second);
        let (decoded, used) = decode(&first).expect("应当能解码");
        assert_eq!(used, first.len());
        assert_eq!(decoded, frame);
    }
}
