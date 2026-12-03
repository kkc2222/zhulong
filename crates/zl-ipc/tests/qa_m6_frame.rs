//! QA 独立对抗向量：D-15 帧头字节级验收（M6-01）。
//!
//! 与工程师的 `roundtrip.rs` 不共享向量：这里全部用**手工构造的字节流**，
//! 每个字段取互相可区分的字节值，防止「字段错位 / 端序互换仍碰巧通过」。
//! `payload_len` 不再调用 `encode` 生成，而是手写 LE 字节，独立验证编码器。

#![forbid(unsafe_code)]

use zl_ipc::frame::{
    decode, decode_header, encode, Frame, FrameError, HEADER_LEN, MAX_PAYLOAD, PROTO_MAJOR,
    PROTO_MINOR,
};

/// 手工拼一个 13 字节头 + 负载的字节流（绕开 `encode`，独立构造）。
fn craft(len: u32, major: u8, minor: u8, kind: u16, flags: u8, req_id: u32, payload: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&len.to_le_bytes());
    bytes.push(major);
    bytes.push(minor);
    bytes.extend_from_slice(&kind.to_le_bytes());
    bytes.push(flags);
    bytes.extend_from_slice(&req_id.to_le_bytes());
    bytes.extend_from_slice(payload);
    bytes
}

/// ── 1. 编码侧：13 字节头逐字段字节级断言 ──────────────────────────────

#[test]
fn 编码出的帧头恰好十三字节且每个偏移的字节可区分() {
    // kind 的两个字节、req_id 的四个字节互不相同，错位或按大端写都会失败。
    let frame = Frame {
        kind: 0xA5C3,
        flags: 0x01,
        req_id: 0x4433_2211,
        payload: b"QA".to_vec(),
    };
    let mut out = Vec::new();
    encode(&frame, &mut out);
    assert_eq!(out.len(), HEADER_LEN + 2, "帧总长必须是 13 + 负载");
    assert_eq!(out.len(), 15);
    // 偏移 0..4：payload_len = 2，小端（大端会是 0,0,0,2）。
    assert_eq!(&out[0..4], &[0x02, 0x00, 0x00, 0x00], "payload_len 必须是 u32 小端");
    // 偏移 4：proto_major；偏移 5：proto_minor。
    assert_eq!(out[4], PROTO_MAJOR);
    assert_eq!(out[5], PROTO_MINOR);
    // 偏移 6..8：kind，小端（大端会是 A5,C3）。
    assert_eq!(&out[6..8], &[0xC3, 0xA5], "kind 必须是 u16 小端");
    // 偏移 8：flags。
    assert_eq!(out[8], 0x01);
    // 偏移 9..13：req_id，小端（大端会是 44,33,22,11）。
    assert_eq!(&out[9..13], &[0x11, 0x22, 0x33, 0x44], "req_id 必须结束于偏移 13");
    // 偏移 13..：负载原样。
    assert_eq!(&out[13..], b"QA");
}

#[test]
fn 手工字节流按D15语义解码() {
    let bytes = craft(3, 1, 7, 0x1234, 0x00, 0xDEAD_BEEF, b"abc");
    let (frame, used) = decode(&bytes).expect("合法字节流应当能解码");
    assert_eq!(used, 16, "消耗字节数 = 13 头 + 3 负载");
    assert_eq!(frame.kind, 0x1234);
    assert_eq!(frame.flags, 0x00);
    assert_eq!(frame.req_id, 0xDEAD_BEEF);
    assert_eq!(frame.payload, b"abc");
}

/// ── 2. 截断帧：帧头不足 / 负载不足各有独立表现 ────────────────────────

#[test]
fn 帧头与负载截断都返回Truncated() {
    let bytes = craft(3, 1, 0, 1, 0, 1, b"abc");
    for cut in [0usize, 1, 5, 12] {
        assert_eq!(
            decode(&bytes[..cut]),
            Err(FrameError::Truncated),
            "截断到 {cut} 字节应报 Truncated"
        );
    }
    // 头齐了但负载只有 2/3。
    assert_eq!(decode(&bytes[..14]), Err(FrameError::Truncated));
    // 13 字节整头本身可解析。
    assert!(decode_header(&bytes).is_ok(), "恰好 13 字节的头应当可解析");
}

/// ── 3. 错位帧：主版本字段读出 0 / 超限首字节 ──────────────────────────

#[test]
fn 主版本为零判错位且与版本不符是独立错误码() {
    let bytes = craft(3, 0, 0, 1, 0, 1, b"abc");
    assert_eq!(decode(&bytes), Err(FrameError::Misaligned));
    let newer = craft(3, 2, 0, 1, 0, 1, b"abc");
    assert_eq!(decode(&newer), Err(FrameError::VersionMismatch { got: 2 }));
    // 两个错误必须可区分（M6-01③ 的「独立错误码」）。
    assert_ne!(
        FrameError::Misaligned,
        FrameError::VersionMismatch { got: 0 },
        "错位与版本不符必须是不同的错误"
    );
}

#[test]
fn 首字节超限时不分配且不等待负载() {
    // 错位流的首字节若是 0xFF，payload_len 读出 0xFFFF_FFFF > 64 MiB：
    // 必须立即返回 PayloadTooLarge，且**只看 13 字节头**就能判定
    // （缓冲区里一个负载字节都没有——若实现试图分配/等待负载，这里会挂起或 OOM）。
    let bytes = craft(0xFFFF_FFFF, 1, 0, 1, 0, 1, &[]);
    assert_eq!(bytes.len(), HEADER_LEN);
    assert_eq!(
        decode(&bytes),
        Err(FrameError::PayloadTooLarge(0xFFFF_FFFF as usize))
    );
    // 恰好 64 MiB 是合法上限，不报超限（负载不足只会报 Truncated）。
    let edge = craft(MAX_PAYLOAD as u32, 1, 0, 1, 0, 1, &[]);
    assert!(
        matches!(decode(&edge), Err(FrameError::Truncated)),
        "恰好 64 MiB 的 payload_len 不应报 PayloadTooLarge"
    );
    // 超限一个字节即报错。
    let over = craft(MAX_PAYLOAD as u32 + 1, 1, 0, 1, 0, 1, &[]);
    assert_eq!(
        decode(&over),
        Err(FrameError::PayloadTooLarge(MAX_PAYLOAD + 1))
    );
}

/// ── 4. 保留标志位 ─────────────────────────────────────────────────────

#[test]
fn 未定义标志位被拒绝且bit0被接受() {
    let reserved = craft(0, 1, 0, 1, 0x02, 1, &[]);
    assert_eq!(decode(&reserved), Err(FrameError::InvalidFlags(0x02)));
    let mixed = craft(0, 1, 0, 1, 0x81, 1, &[]);
    assert_eq!(decode(&mixed), Err(FrameError::InvalidFlags(0x81)));
    let ok = craft(0, 1, 0, 1, 0x01, 1, &[]);
    assert!(decode(&ok).is_ok(), "bit0（二进制负载）应当被接受");
}

/// ── 5. 编码确定性 ─────────────────────────────────────────────────────

#[test]
fn 同一帧两次编码逐字节相同且追加不清空原有内容() {
    let frame = Frame { kind: 3, flags: 0, req_id: 7, payload: b"{\"qa\":true}".to_vec() };
    let mut first = Vec::new();
    let mut second = Vec::new();
    encode(&frame, &mut first);
    encode(&frame, &mut second);
    assert_eq!(first, second, "同一 Frame 编码两次必须逐字节相同");
    // 已有前缀时只追加，不覆盖。
    let mut out = "QA前缀".as_bytes().to_vec();
    let prefix_len = out.len();
    encode(&frame, &mut out);
    assert_eq!(&out[..prefix_len], "QA前缀".as_bytes());
    assert_eq!(&out[prefix_len..], &first[..]);
}

#[test]
fn 多帧连排解码各取所需() {
    let a = Frame { kind: 3, flags: 0, req_id: 1, payload: b"A".to_vec() };
    let b = Frame { kind: 5, flags: 0x01, req_id: 2, payload: b"BB".to_vec() };
    let mut stream = Vec::new();
    encode(&a, &mut stream);
    encode(&b, &mut stream);
    let (first, used) = decode(&stream).expect("第一帧应当能解出");
    assert_eq!(first, a);
    assert_eq!(used, HEADER_LEN + 1);
    let (second, rest_used) = decode(&stream[used..]).expect("第二帧应当能解出");
    assert_eq!(second, b);
    assert_eq!(rest_used, HEADER_LEN + 2);
    assert!(stream[used + rest_used..].is_empty(), "流应当恰好消费完");
}
