//! F01 / M6-01：13 字节帧头对抗向量（裁定 D-15）。

#![forbid(unsafe_code)]

use zl_ipc::frame::{
    decode, decode_header, encode, Frame, FrameError, HEADER_LEN, MAX_PAYLOAD, PROTO_MAJOR,
    PROTO_MINOR,
};

/// 手工拼一帧原始字节，绕开 `encode` 才能构造错位/版本错误。
fn raw_header(payload_len: u32, major: u8, minor: u8, kind: u16, flags: u8, req_id: u32) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(HEADER_LEN);
    bytes.extend_from_slice(&payload_len.to_le_bytes());
    bytes.push(major);
    bytes.push(minor);
    bytes.extend_from_slice(&kind.to_le_bytes());
    bytes.push(flags);
    bytes.extend_from_slice(&req_id.to_le_bytes());
    bytes
}

#[test]
fn 帧头恰好十三字节且字段按小端排列() {
    assert_eq!(HEADER_LEN, 13, "裁定 D-15：4+1+1+2+1+4 = 13，不是 12");
    let bytes = raw_header(2, PROTO_MAJOR, PROTO_MINOR, 0x0203, 1, 0x04050607);
    assert_eq!(bytes.len(), 13);
    assert_eq!(&bytes[0..4], &2u32.to_le_bytes());
    assert_eq!(&bytes[6..8], &0x0203u16.to_le_bytes());
    assert_eq!(&bytes[9..13], &0x04050607u32.to_le_bytes());
    let header = decode_header(&bytes).expect("合法帧头应当解析成功");
    assert_eq!(header.payload_len, 2);
    assert_eq!(header.kind, 0x0203);
    assert_eq!(header.flags, 1);
    assert_eq!(header.req_id, 0x04050607);
}

#[test]
fn 同一帧两次编码逐字节相同() {
    let frame = Frame {
        kind: 3,
        flags: 0,
        req_id: 42,
        payload: br#"{"api":"getBoundingClientRect"}"#.to_vec(),
    };
    let mut first = Vec::new();
    let mut second = Vec::new();
    encode(&frame, &mut first);
    encode(&frame, &mut second);
    assert_eq!(first, second);
    let (decoded, used) = decode(&first).expect("编码后应当可解码");
    assert_eq!(used, first.len());
    assert_eq!(decoded, frame);
}

#[test]
fn 截断帧返回可区分错误码() {
    let short = raw_header(8, 1, 0, 3, 0, 1);
    assert_eq!(decode(&short[..5]), Err(FrameError::Truncated), "帧头不足 13 字节");
    assert_eq!(decode(&short), Err(FrameError::Truncated), "声明了 8 字节负载但没有给出");
}

#[test]
fn 主版本零判定为错位非零异版本为版本不符() {
    let mut misaligned = raw_header(0, 0, 0, 3, 0, 1);
    assert_eq!(decode_header(&misaligned), Err(FrameError::Misaligned));
    misaligned[4] = 2;
    assert_eq!(
        decode_header(&misaligned),
        Err(FrameError::VersionMismatch { got: 2 }),
        "主版本不符必须能与错位区分，且调用方据此断开"
    );
}

#[test]
fn 超限负载在分配前被拒绝() {
    let oversize = (MAX_PAYLOAD as u32) + 1;
    let bytes = raw_header(oversize, 1, 0, 3, 0, 1);
    assert_eq!(
        decode_header(&bytes),
        Err(FrameError::PayloadTooLarge(MAX_PAYLOAD + 1)),
        "不能按对端声明的长度分配 64MiB 以上的缓冲"
    );
    assert_eq!(
        decode(&bytes),
        Err(FrameError::PayloadTooLarge(MAX_PAYLOAD + 1))
    );
}

#[test]
fn 非法标志位有独立错误码() {
    let bytes = raw_header(0, 1, 0, 3, 0x02, 1);
    assert_eq!(decode_header(&bytes), Err(FrameError::InvalidFlags(0x02)));
}
