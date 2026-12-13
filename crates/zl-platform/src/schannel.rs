#![allow(unsafe_code)]
//! 平台实现层：SChannel / SSPI 的 TLS 客户端后端，`unsafe` 封闭于此。
//!
//! 窗口在 `win32.rs`，TLS 在**本文件**，两者职责分开（架构 §9.6 白名单表）。
//! 本文件是 `zl-platform/src/` 下的实现层文件，因此用 `#![allow(unsafe_code)]`
//! 覆盖 crate 根的 `#![deny(unsafe_code)]`；内核其它 crate 用的
//! `#![forbid(unsafe_code)]` 是更严的口径，两者不要混淆。
//!
//! 只实现客户端握手与记录层收发：`AcquireCredentialsHandleW` 取凭据、
//! `InitializeSecurityContextW` 握手、`EncryptMessage` / `DecryptMessage`
//! 加解密 TLS 记录、`QueryContextAttributesW` 取记录尺寸上限。
//! FFI 原型与缓冲区顺序按 Microsoft Learn 的 SSPI 文档逐条核对。
//!
//! 每个 `unsafe` 块紧邻上文都有 `// SAFETY:` 注释（架构 §9.5 / §9.6 第 6 条）。
//! 非 Windows 目标编译为安全 stub，连接一律返回 `Unsupported`，
//! 因此 SChannel 的 FFI 代码不会进入 Linux 产物。

#[cfg(windows)]
mod backend {
    use std::ffi::c_void;
    use std::io::{self, Read, Write};
    use std::net::{TcpStream, ToSocketAddrs};
    use std::ptr::{null, null_mut};
    use std::time::Duration;

    use crate::traits::PlatformError;

    // SECURITY_STATUS 是 LONG（有符号 32 位）。
    const SEC_E_OK: i32 = 0;
    const SEC_I_CONTINUE_NEEDED: i32 = 0x0009_0312;
    const SEC_I_COMPLETE_NEEDED: i32 = 0x0009_0313;
    const SEC_I_COMPLETE_AND_CONTINUE: i32 = 0x0009_0314;
    const SEC_I_CONTEXT_EXPIRED: i32 = 0x0009_0317;
    const SEC_I_RENEGOTIATE: i32 = 0x0009_0321;
    const SEC_E_INCOMPLETE_MESSAGE: i32 = 0x8009_0318u32 as i32;
    const SEC_E_WRONG_PRINCIPAL: i32 = 0x8009_0322u32 as i32;
    const SEC_E_UNTRUSTED_ROOT: i32 = 0x8009_0325u32 as i32;
    const SEC_E_CERT_UNKNOWN: i32 = 0x8009_0327u32 as i32;
    const SEC_E_CERT_EXPIRED: i32 = 0x8009_0328u32 as i32;

    const SECBUFFER_VERSION: u32 = 0;
    const SECBUFFER_EMPTY: u32 = 0;
    const SECBUFFER_DATA: u32 = 1;
    const SECBUFFER_TOKEN: u32 = 2;
    const SECBUFFER_EXTRA: u32 = 5;
    const SECBUFFER_STREAM_TRAILER: u32 = 6;
    const SECBUFFER_STREAM_HEADER: u32 = 7;

    const ISC_REQ_REPLAY_DETECT: u32 = 0x0000_0004;
    const ISC_REQ_SEQUENCE_DETECT: u32 = 0x0000_0008;
    const ISC_REQ_CONFIDENTIALITY: u32 = 0x0000_0010;
    const ISC_REQ_ALLOCATE_MEMORY: u32 = 0x0000_0100;
    const ISC_REQ_STREAM: u32 = 0x0000_8000;
    const SECURITY_NATIVE_DREP: u32 = 0x0000_0010;
    const SECPKG_CRED_OUTBOUND: u32 = 0x0000_0002;
    const SECPKG_ATTR_STREAM_SIZES: u32 = 4;
    const SCHANNEL_CRED_VERSION: u32 = 4;
    const SCH_CRED_MANUAL_CRED_VALIDATION: u32 = 0x0000_0008;
    const SCH_CRED_NO_DEFAULT_CREDS: u32 = 0x0000_0010;
    const SCH_USE_STRONG_CRYPTO: u32 = 0x0040_0000;

    const HANDSHAKE_CHUNK: usize = 8 * 1024;
    const RECORD_CHUNK: usize = 16 * 1024;
    const IO_TIMEOUT: Duration = Duration::from_secs(30);

    /// `SecHandle`：`CredHandle` / `CtxtHandle` 的共同形状（两个 `ULONG_PTR`）。
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct SecHandle {
        lower: usize,
        upper: usize,
    }

    impl SecHandle {
        fn is_none(&self) -> bool {
            self.lower == 0 && self.upper == 0
        }
    }

    /// SSPI 的缓冲区描述项。
    #[repr(C)]
    struct SecBuffer {
        cb_buffer: u32,
        buffer_type: u32,
        pv_buffer: *mut c_void,
    }

    /// SSPI 的缓冲区数组描述。
    #[repr(C)]
    struct SecBufferDesc {
        ul_version: u32,
        c_buffers: u32,
        p_buffers: *mut SecBuffer,
    }

    /// `SCHANNEL_CRED`：字段顺序按 schannel.h 逐项核对（已废弃但 Win8.1+ 仍可用）。
    #[repr(C)]
    struct SchannelCred {
        dw_version: u32,
        c_creds: u32,
        pa_creds: *mut c_void,
        h_root_store: *mut c_void,
        c_mappers: u32,
        aph_mappers: *mut c_void,
        c_supported_algs: u32,
        palg_supported_algs: *mut u32,
        grbit_enabled_protocols: u32,
        dw_minimum_cipher_strength: u32,
        dw_maximum_cipher_strength: u32,
        dw_session_lifespan: u32,
        dw_flags: u32,
        dw_cred_format: u32,
    }

    /// `SecPkgContext_StreamSizes`：一条 TLS 记录的头、尾与最大明文长度。
    #[repr(C)]
    #[derive(Default)]
    struct StreamSizes {
        cb_header: u32,
        cb_trailer: u32,
        cb_maximum_message: u32,
        c_buffers: u32,
        cb_block_size: u32,
    }

    #[link(name = "secur32")]
    extern "system" {
        fn AcquireCredentialsHandleW(
            principal: *const u16,
            package: *const u16,
            credential_use: u32,
            logon_id: *mut c_void,
            auth_data: *mut c_void,
            get_key_fn: *mut c_void,
            get_key_argument: *mut c_void,
            credential: *mut SecHandle,
            expiry: *mut c_void,
        ) -> i32;
        fn InitializeSecurityContextW(
            credential: *mut SecHandle,
            context: *mut SecHandle,
            target_name: *const u16,
            context_req: u32,
            reserved1: u32,
            target_data_rep: u32,
            input: *mut SecBufferDesc,
            reserved2: u32,
            new_context: *mut SecHandle,
            output: *mut SecBufferDesc,
            context_attr: *mut u32,
            expiry: *mut c_void,
        ) -> i32;
        fn CompleteAuthToken(context: *mut SecHandle, token: *mut SecBufferDesc) -> i32;
        fn EncryptMessage(
            context: *mut SecHandle,
            quality: u32,
            message: *mut SecBufferDesc,
            sequence: u32,
        ) -> i32;
        fn DecryptMessage(
            context: *mut SecHandle,
            message: *mut SecBufferDesc,
            sequence: u32,
            quality: *mut u32,
        ) -> i32;
        fn QueryContextAttributesW(
            context: *mut SecHandle,
            attribute: u32,
            buffer: *mut c_void,
        ) -> i32;
        fn FreeCredentialsHandle(credential: *mut SecHandle) -> i32;
        fn DeleteSecurityContext(context: *mut SecHandle) -> i32;
        fn FreeContextBuffer(buffer: *mut c_void) -> i32;
    }

    /// 状态码转中文错误；未知状态码也带十六进制值，便于定位。
    fn status_error(status: i32, what: &str) -> PlatformError {
        let certificate = matches!(
            status,
            SEC_E_WRONG_PRINCIPAL | SEC_E_UNTRUSTED_ROOT | SEC_E_CERT_UNKNOWN | SEC_E_CERT_EXPIRED
        );
        let detail = if certificate {
            format!("服务器证书不被接受（SChannel 状态码 0x{:08x}）", status as u32)
        } else {
            format!("{what}失败（SChannel 状态码 0x{:08x}）", status as u32)
        };
        PlatformError::Other(detail)
    }

    /// 只接受 `SEC_E_OK`，其余转错误。
    fn expect_ok(status: i32, what: &str) -> Result<(), PlatformError> {
        if status == SEC_E_OK {
            Ok(())
        } else {
            Err(status_error(status, what))
        }
    }

    /// 平台错误转 I/O 错误，供 `Read` / `Write` 使用。
    fn to_io(error: PlatformError) -> io::Error {
        io::Error::other(error.to_string())
    }

    /// UTF-8 主机名转 SSPI 需要的 UTF-16（以 0 结尾）。
    fn to_utf16(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// 走一次握手步骤；返回 SSPI 状态码，输出 token 写进 `output`。
    ///
    /// 使用 `ISC_REQ_ALLOCATE_MEMORY` 让 SSPI 分配输出 token，
    /// 调用方必须用 `FreeContextBuffer` 释放，不能自己 free。
    fn handshake_step(
        credential: &mut SecHandle,
        context: &mut SecHandle,
        target: &[u16],
        input: Option<&[u8]>,
        output: &mut Vec<u8>,
    ) -> Result<i32, PlatformError> {
        let mut input_buffers = [SecBuffer { cb_buffer: 0, buffer_type: SECBUFFER_TOKEN, pv_buffer: null_mut() }];
        if let Some(bytes) = input {
            input_buffers[0].cb_buffer = bytes.len() as u32;
            input_buffers[0].pv_buffer = bytes.as_ptr() as *mut c_void;
        }
        let mut input_desc = SecBufferDesc {
            ul_version: SECBUFFER_VERSION,
            c_buffers: 1,
            p_buffers: input_buffers.as_mut_ptr(),
        };
        let mut output_buffers = [SecBuffer { cb_buffer: 0, buffer_type: SECBUFFER_TOKEN, pv_buffer: null_mut() }];
        let mut output_desc = SecBufferDesc {
            ul_version: SECBUFFER_VERSION,
            c_buffers: 1,
            p_buffers: output_buffers.as_mut_ptr(),
        };
        let mut new_context = SecHandle { lower: 0, upper: 0 };
        let mut attributes = 0u32;
        let context_ptr: *mut SecHandle = if context.is_none() { null_mut() } else { context };
        let flags = ISC_REQ_REPLAY_DETECT
            | ISC_REQ_SEQUENCE_DETECT
            | ISC_REQ_CONFIDENTIALITY
            | ISC_REQ_ALLOCATE_MEMORY
            | ISC_REQ_STREAM;
        // SAFETY: 所有指针都指向本函数栈上仍然存活的对象：credential/context 是
        // 调用方持有的有效句柄，target 是以 0 结尾的 UTF-16 切片，两个描述项
        // 分别指向长度 1 的局部数组；输入字节在调用期间不变，输出由 SSPI 写。
        let status = unsafe {
            InitializeSecurityContextW(
                credential,
                context_ptr,
                target.as_ptr(),
                flags,
                0,
                SECURITY_NATIVE_DREP,
                if input.is_some() { &mut input_desc } else { null_mut() },
                0,
                &mut new_context,
                &mut output_desc,
                &mut attributes,
                null_mut(),
            )
        };
        if status == SEC_E_OK || status == SEC_I_CONTINUE_NEEDED
            || status == SEC_I_COMPLETE_NEEDED || status == SEC_I_COMPLETE_AND_CONTINUE
        {
            if !new_context.is_none() {
                *context = new_context;
            }
            if output_buffers[0].cb_buffer > 0 && !output_buffers[0].pv_buffer.is_null() {
                // SAFETY: SSPI 在本调用中写入 cb_buffer 个字节到它分配的缓冲区，
                // 指针非空且长度由 SSPI 保证，切片只在该 unsafe 块内使用。
                let token = unsafe {
                    std::slice::from_raw_parts(
                        output_buffers[0].pv_buffer as *const u8,
                        output_buffers[0].cb_buffer as usize,
                    )
                };
                output.clear();
                output.extend_from_slice(token);
                // SAFETY: 该缓冲区由 ISC_REQ_ALLOCATE_MEMORY 要求 SSPI 分配，
                // FreeContextBuffer 是 SSPI 规定的唯一释放途径，且只释放一次。
                unsafe {
                    FreeContextBuffer(output_buffers[0].pv_buffer);
                }
            }
            if status == SEC_I_COMPLETE_NEEDED || status == SEC_I_COMPLETE_AND_CONTINUE {
                // SAFETY: context 已是本连接的有效安全上下文，output_desc 指向
                // 本函数栈上有效的 SecBufferDesc，CompleteAuthToken 只原地改写它。
                unsafe {
                    CompleteAuthToken(context, &mut output_desc);
                }
            }
        }
        Ok(status)
    }

    /// 再读一段握手数据追加到 `pending`；对端提前关闭视为错误。
    fn read_handshake_bytes(
        tcp: &mut TcpStream,
        pending: &mut Vec<u8>,
    ) -> Result<(), PlatformError> {
        let mut chunk = [0u8; HANDSHAKE_CHUNK];
        let count = tcp.read(&mut chunk).map_err(|e| PlatformError::Io(e.to_string()))?;
        if count == 0 {
            return Err(PlatformError::Io("TLS 握手期间连接被对端关闭".to_string()));
        }
        pending.extend_from_slice(&chunk[..count]);
        Ok(())
    }

    /// 取出 `pending` 中所有完整的 TLS 记录，没收全的尾部留在原处。
    ///
    /// 一次 TCP 读常常只拿到半条证书记录；ISC 只接受完整记录，喂半条会被
    /// 判成非法 token。记录头固定 5 字节（类型 1 + 版本 2 + 长度 2），
    /// 长度不含头。
    fn take_complete_records(pending: &mut Vec<u8>) -> Vec<u8> {
        let mut end = 0usize;
        while end + 5 <= pending.len() {
            let payload = u16::from_be_bytes([pending[end + 3], pending[end + 4]]) as usize;
            let record_end = end + 5 + payload;
            if record_end > pending.len() {
                break;
            }
            end = record_end;
        }
        if end == 0 {
            return Vec::new();
        }
        let complete = pending[..end].to_vec();
        pending.drain(..end);
        complete
    }

    /// 完成握手的加密流；明文与密文各自暂存，避免 `Read` 只返回半条记录。
    pub struct SchannelStream {
        tcp: TcpStream,
        credential: SecHandle,
        context: SecHandle,
        sizes: StreamSizes,
        target_name: String,
        read_buf: Vec<u8>,
        plain_buf: Vec<u8>,
        plain_pos: usize,
        eof: bool,
    }

    impl SchannelStream {
        /// 后端没有协商 ALPN，恒为 `None`。
        pub fn alpn(&self) -> Option<&str> {
            None
        }

        /// 处理对端发起的重协商：把 token 喂回 SSPI，并发送回应 token。
        fn renegotiate(&mut self, token: &[u8]) -> Result<(), PlatformError> {
            let target = to_utf16(&self.target_name);
            let mut output = Vec::new();
            let status = handshake_step(
                &mut self.credential,
                &mut self.context,
                &target,
                Some(token),
                &mut output,
            )?;
            if status != SEC_E_OK && status != SEC_I_CONTINUE_NEEDED {
                return Err(status_error(status, "TLS 重协商"));
            }
            if !output.is_empty() {
                self.tcp.write_all(&output).map_err(|e| PlatformError::Io(e.to_string()))?;
            }
            Ok(())
        }
    }

    impl Read for SchannelStream {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if buf.is_empty() {
                return Ok(0);
            }
            loop {
                if self.plain_pos < self.plain_buf.len() {
                    let take = buf.len().min(self.plain_buf.len() - self.plain_pos);
                    buf[..take].copy_from_slice(&self.plain_buf[self.plain_pos..self.plain_pos + take]);
                    self.plain_pos += take;
                    return Ok(take);
                }
                self.plain_buf.clear();
                self.plain_pos = 0;
                if self.read_buf.is_empty() {
                    if self.eof {
                        return Ok(0);
                    }
                    let mut chunk = [0u8; RECORD_CHUNK];
                    let count = self.tcp.read(&mut chunk)?;
                    if count == 0 {
                        self.eof = true;
                        return Ok(0);
                    }
                    self.read_buf.extend_from_slice(&chunk[..count]);
                }
                let total = self.read_buf.len();
                let read_ptr = self.read_buf.as_mut_ptr();
                // SChannel 的流式解密要求 4 个缓冲区：一个 SECBUFFER_DATA 装密文，
                // 其余三个 SECBUFFER_EMPTY 留给输出（明文 / 额外字节 / 令牌）。
                let mut buffers = [
                    SecBuffer { cb_buffer: total as u32, buffer_type: SECBUFFER_DATA, pv_buffer: read_ptr as *mut c_void },
                    SecBuffer { cb_buffer: 0, buffer_type: SECBUFFER_EMPTY, pv_buffer: null_mut() },
                    SecBuffer { cb_buffer: 0, buffer_type: SECBUFFER_EMPTY, pv_buffer: null_mut() },
                    SecBuffer { cb_buffer: 0, buffer_type: SECBUFFER_EMPTY, pv_buffer: null_mut() },
                ];
                let mut desc = SecBufferDesc {
                    ul_version: SECBUFFER_VERSION,
                    c_buffers: 4,
                    p_buffers: buffers.as_mut_ptr(),
                };
                let mut quality = 0u32;
                let context_ptr: *mut SecHandle = &mut self.context;
                // SAFETY: context 已完成握手且由本流独占；desc 指向栈上四个有效
                // SecBuffer；buffer[0] 的指针来自本流持有的 read_buf，长度等于
                // 其当前长度，DecryptMessage 只会原地改写这段内存。
                let status = unsafe {
                    DecryptMessage(context_ptr, &mut desc, 0, &mut quality)
                };
                // 输出缓冲区按 BufferType 区分，先把裸指针和长度存下来，
                // 再动 self.read_buf，避免边借边改。
                let data = find_buffer(&buffers, SECBUFFER_DATA);
                let plain_ptr = data.map(|entry| entry.pv_buffer as *const u8);
                let plain_len = data.map(|entry| entry.cb_buffer as usize).unwrap_or(0);
                let extra = find_buffer(&buffers, SECBUFFER_EXTRA)
                    .map(|entry| entry.cb_buffer as usize)
                    .unwrap_or(0);
                let token = find_buffer(&buffers, SECBUFFER_TOKEN);
                let token_ptr = token.map(|entry| entry.pv_buffer as *const u8);
                let token_len = token.map(|entry| entry.cb_buffer as usize).unwrap_or(0);
                match status {
                    SEC_E_OK => {
                        if plain_len > 0 {
                            if let Some(ptr) = plain_ptr {
                                // SAFETY: DecryptMessage 在该缓冲区写入了 plain_len
                                // 字节明文，指针与长度都由 SSPI 返回，此处只读一次。
                                let plain = unsafe {
                                    std::slice::from_raw_parts(ptr, plain_len)
                                };
                                self.plain_buf.extend_from_slice(plain);
                            }
                        }
                        let consumed = total.saturating_sub(extra.min(total));
                        let rest = if consumed < self.read_buf.len() {
                            self.read_buf[consumed..].to_vec()
                        } else {
                            Vec::new()
                        };
                        self.read_buf.clear();
                        self.read_buf.extend_from_slice(&rest);
                        if self.plain_buf.is_empty() {
                            if self.eof && self.read_buf.is_empty() {
                                return Ok(0);
                            }
                            continue;
                        }
                        let take = buf.len().min(self.plain_buf.len());
                        buf[..take].copy_from_slice(&self.plain_buf[..take]);
                        self.plain_pos = take;
                        return Ok(take);
                    }
                    SEC_E_INCOMPLETE_MESSAGE => {
                        let mut chunk = [0u8; RECORD_CHUNK];
                        let count = self.tcp.read(&mut chunk)?;
                        if count == 0 {
                            return Err(io::Error::new(
                                io::ErrorKind::UnexpectedEof,
                                "TLS 记录不完整，连接已被对端关闭",
                            ));
                        }
                        self.read_buf.extend_from_slice(&chunk[..count]);
                        continue;
                    }
                    SEC_I_RENEGOTIATE => {
                        let renegotiation = if token_len > 0 {
                            token_ptr.and_then(|ptr| {
                                if ptr.is_null() {
                                    None
                                } else {
                                    // SAFETY: SSPI 在输出缓冲区里写回了 token_len
                                    // 字节重协商令牌，指针非空，此处只读一次。
                                    let bytes = unsafe {
                                        std::slice::from_raw_parts(ptr, token_len)
                                    };
                                    Some(bytes.to_vec())
                                }
                            }).unwrap_or_default()
                        } else {
                            Vec::new()
                        };
                        let consumed = total.saturating_sub(extra.min(total));
                        let rest = if consumed < self.read_buf.len() {
                            self.read_buf[consumed..].to_vec()
                        } else {
                            Vec::new()
                        };
                        self.read_buf.clear();
                        self.read_buf.extend_from_slice(&rest);
                        if !renegotiation.is_empty() {
                            self.renegotiate(&renegotiation).map_err(to_io)?;
                        }
                        continue;
                    }
                    SEC_I_CONTEXT_EXPIRED => {
                        self.eof = true;
                        return Ok(0);
                    }
                    other => return Err(to_io(status_error(other, "SChannel 解密"))),
                }
            }
        }
    }

    /// 按 BufferType 找出 SSPI 写回的那一项。
    fn find_buffer(buffers: &[SecBuffer; 4], buffer_type: u32) -> Option<&SecBuffer> {
        buffers.iter().find(|entry| entry.buffer_type == buffer_type)
    }

    impl Write for SchannelStream {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            if buf.is_empty() {
                return Ok(0);
            }
            let limit = self.sizes.cb_maximum_message as usize;
            if limit == 0 {
                return Err(io::Error::other("SChannel 没有给出最大消息长度"));
            }
            let chunk = buf.len().min(limit);
            let header = self.sizes.cb_header as usize;
            let trailer = self.sizes.cb_trailer as usize;
            let mut framed = vec![0u8; header + chunk + trailer];
            framed[header..header + chunk].copy_from_slice(&buf[..chunk]);
            let base = framed.as_mut_ptr();
            // SAFETY: header + chunk + trailer 正好等于 framed.len()，
            // 两个偏移都落在这一次分配内，不会产生越界指针。
            let (data_ptr, trailer_ptr) = unsafe {
                (base.add(header), base.add(header + chunk))
            };
            let mut buffers = [
                SecBuffer { cb_buffer: header as u32, buffer_type: SECBUFFER_STREAM_HEADER, pv_buffer: base as *mut c_void },
                SecBuffer { cb_buffer: chunk as u32, buffer_type: SECBUFFER_DATA, pv_buffer: data_ptr as *mut c_void },
                SecBuffer { cb_buffer: trailer as u32, buffer_type: SECBUFFER_STREAM_TRAILER, pv_buffer: trailer_ptr as *mut c_void },
                SecBuffer { cb_buffer: 0, buffer_type: SECBUFFER_EMPTY, pv_buffer: null_mut() },
            ];
            let mut desc = SecBufferDesc {
                ul_version: SECBUFFER_VERSION,
                c_buffers: 4,
                p_buffers: buffers.as_mut_ptr(),
            };
            let context_ptr: *mut SecHandle = &mut self.context;
            // SAFETY: context 已完成握手且由本流独占；desc 指向栈上四个有效
            // SecBuffer；三个数据指针都落在 framed 这一次分配内，且顺序符合
            // SSPI 文档（HEADER → DATA → TRAILER → EMPTY）。
            let status = unsafe {
                EncryptMessage(context_ptr, 0, &mut desc, 0)
            };
            expect_ok(status, "SChannel 加密").map_err(to_io)?;
            let used = buffers[0].cb_buffer as usize
                + buffers[1].cb_buffer as usize
                + buffers[2].cb_buffer as usize;
            self.tcp.write_all(&framed[..used])?;
            Ok(chunk)
        }

        fn flush(&mut self) -> io::Result<()> {
            self.tcp.flush()
        }
    }

    impl Drop for SchannelStream {
        fn drop(&mut self) {
            // SAFETY: 本流独占这两个句柄，且 Drop 只会运行一次；句柄非零表示
            // SSPI 确实分配过资源，DeleteSecurityContext 是唯一释放途径。
            unsafe {
                if !self.context.is_none() {
                    DeleteSecurityContext(&mut self.context);
                }
                // SAFETY: 同上，凭据句柄由本流在 connect 中取得，尚未释放。
                if !self.credential.is_none() {
                    FreeCredentialsHandle(&mut self.credential);
                }
            }
        }
    }

    /// SChannel 提供者（Windows）。
    #[derive(Debug, Clone, Copy)]
    pub struct SchannelProvider {
        skip_certificate_validation: bool,
    }

    impl Default for SchannelProvider {
        fn default() -> SchannelProvider {
            SchannelProvider::new()
        }
    }

    /// 单个候选地址最多等多久再判「这个地址不通」。
    ///
    /// `TcpStream::connect(&[..])` 用系统默认超时逐条串行尝试：一个被挡住的地址
    /// 就要等二十来秒，域名又有 2 条 AAAA + 2 条 A，用户只会看到浏览器「假死」。
    const CONNECT_PER_ADDRESS: Duration = Duration::from_secs(4);

    /// 依次尝试每个地址建立 TCP（IPv4 优先），全部失败时返回最后一条错误。
    fn connect_first(addresses: &[std::net::SocketAddr]) -> io::Result<TcpStream> {
        let mut ordered = addresses.to_vec();
        // 桌面机器多数没有可用 IPv6 出口，先试 v6 往往白等一轮。
        ordered.sort_by_key(|address| address.is_ipv6());
        let mut last: Option<io::Error> = None;
        for address in &ordered {
            match TcpStream::connect_timeout(address, CONNECT_PER_ADDRESS) {
                Ok(stream) => return Ok(stream),
                Err(error) => last = Some(error),
            }
        }
        Err(last.unwrap_or_else(|| io::Error::new(io::ErrorKind::AddrNotAvailable, "没有可用的地址")))
    }

    impl SchannelProvider {
        /// 生产入口：由 SChannel 按系统信任链校验服务器证书。
        pub fn new() -> SchannelProvider {
            SchannelProvider { skip_certificate_validation: false }
        }

        /// **仅供本地自签证书握手验收**：关闭服务器证书链校验。
        ///
        /// 这个构造口只给 `#[ignore]` 的手工测试用；生产路径必须走 [`Self::new`]，
        /// 否则中间人攻击无法被察觉。
        pub fn for_local_test() -> SchannelProvider {
            SchannelProvider { skip_certificate_validation: true }
        }

        /// 后端名字。
        pub fn name(&self) -> &'static str {
            "SChannel"
        }

        /// 与 `host:port` 建立 TLS 连接并完成握手。
        pub fn connect(&self, host: &str, port: u16) -> Result<SchannelStream, PlatformError> {
            if host.is_empty() {
                return Err(PlatformError::Other("TLS 目标主机名不能为空".to_string()));
            }
            let addresses: Vec<_> = (host, port)
                .to_socket_addrs()
                .map_err(|e| PlatformError::Io(format!("解析 TLS 目标失败：{e}")))?
                .collect();
            if addresses.is_empty() {
                return Err(PlatformError::Io("TLS 目标没有解析出任何地址".to_string()));
            }
            let mut tcp = connect_first(&addresses)
                .map_err(|e| PlatformError::Io(format!("连接 TLS 目标失败：{e}")))?;
            tcp.set_read_timeout(Some(IO_TIMEOUT)).map_err(|e| PlatformError::Io(e.to_string()))?;
            tcp.set_write_timeout(Some(IO_TIMEOUT)).map_err(|e| PlatformError::Io(e.to_string()))?;

            let mut flags = SCH_USE_STRONG_CRYPTO | SCH_CRED_NO_DEFAULT_CREDS;
            if self.skip_certificate_validation {
                flags |= SCH_CRED_MANUAL_CRED_VALIDATION;
            }
            let mut cred = SchannelCred {
                dw_version: SCHANNEL_CRED_VERSION,
                c_creds: 0,
                pa_creds: null_mut(),
                h_root_store: null_mut(),
                c_mappers: 0,
                aph_mappers: null_mut(),
                c_supported_algs: 0,
                palg_supported_algs: null_mut(),
                grbit_enabled_protocols: 0,
                dw_minimum_cipher_strength: 0,
                dw_maximum_cipher_strength: 0,
                dw_session_lifespan: 0,
                dw_flags: flags,
                dw_cred_format: 0,
            };
            let package = to_utf16("SCHANNEL");
            let mut credential = SecHandle { lower: 0, upper: 0 };
            // SAFETY: package 是以 0 结尾的 UTF-16 常量；cred 是本函数栈上的
            // 有效结构体；credential 是本地句柄，AcquireCredentialsHandleW
            // 会写入它；其余参数按要求传空。
            let status = unsafe {
                AcquireCredentialsHandleW(
                    null(),
                    package.as_ptr(),
                    SECPKG_CRED_OUTBOUND,
                    null_mut(),
                    &mut cred as *mut SchannelCred as *mut c_void,
                    null_mut(),
                    null_mut(),
                    &mut credential,
                    null_mut(),
                )
            };
            expect_ok(status, "获取 SChannel 凭据")?;

            let target = to_utf16(host);
            let mut context = SecHandle { lower: 0, upper: 0 };
            let mut pending: Vec<u8> = Vec::new();
            let mut output: Vec<u8> = Vec::new();
            let mut first = true;
            loop {
                let input = if first {
                    // 第一步没有服务器输入：让 SSPI 产出 ClientHello。
                    first = false;
                    None
                } else {
                    // 只喂完整记录；残帧留在 pending 里，读够后下一次再拼。
                    loop {
                        let complete = take_complete_records(&mut pending);
                        if !complete.is_empty() {
                            break Some(complete);
                        }
                        read_handshake_bytes(&mut tcp, &mut pending)?;
                    }
                };
                let status = handshake_step(
                    &mut credential, &mut context, &target, input.as_deref(), &mut output,
                )?;
                if !output.is_empty() {
                    tcp.write_all(&output).map_err(|e| PlatformError::Io(e.to_string()))?;
                    output.clear();
                }
                match status {
                    SEC_E_OK => break,
                    SEC_I_CONTINUE_NEEDED | SEC_I_COMPLETE_NEEDED | SEC_I_COMPLETE_AND_CONTINUE
                    | SEC_E_INCOMPLETE_MESSAGE => continue,
                    other => return Err(status_error(other, "TLS 握手")),
                }
            }

            let mut sizes = StreamSizes::default();
            // SAFETY: context 已由握手成功建立，是本连接的有效安全上下文；
            // sizes 是栈上有效的结构体，QueryContextAttributesW 只写入它。
            let status = unsafe {
                QueryContextAttributesW(
                    &mut context,
                    SECPKG_ATTR_STREAM_SIZES,
                    &mut sizes as *mut StreamSizes as *mut c_void,
                )
            };
            expect_ok(status, "查询 SChannel 流参数")?;
            if sizes.cb_maximum_message == 0 {
                return Err(PlatformError::Io("SChannel 报告的最大消息长度为 0".to_string()));
            }

            Ok(SchannelStream {
                tcp,
                credential,
                context,
                sizes,
                read_buf: Vec::new(),
                plain_buf: Vec::new(),
                plain_pos: 0,
                eof: false,
                target_name: host.to_string(),
            })
        }
    }
}

#[cfg(not(windows))]
mod backend {
    use std::io::{self, Read, Write};

    use crate::traits::PlatformError;

    /// 非 Windows 上的 SChannel 提供者桩：一律返回 `Unsupported`。
    #[derive(Debug, Clone, Copy)]
    pub struct SchannelProvider;

    impl Default for SchannelProvider {
        fn default() -> SchannelProvider {
            SchannelProvider::new()
        }
    }

    impl SchannelProvider {
        /// 非 Windows 上没有任何 TLS 后端。
        pub fn new() -> SchannelProvider {
            SchannelProvider
        }

        /// 非 Windows 上没有可验收的 SChannel 后端。
        pub fn for_local_test() -> SchannelProvider {
            SchannelProvider
        }

        /// 后端名字。
        pub fn name(&self) -> &'static str {
            "不支持"
        }

        /// 恒返回 `Unsupported`，不会尝试连接。
        pub fn connect(&self, _host: &str, _port: u16) -> Result<SchannelStream, PlatformError> {
            Err(PlatformError::Unsupported("当前平台暂不支持 TLS（SChannel 仅 Windows 可用）".to_string()))
        }
    }

    /// 非 Windows 上的占位流；不可构造，方法只为保持类型完整。
    #[derive(Debug)]
    pub struct SchannelStream;

    impl SchannelStream {
        /// 没有协商 ALPN。
        pub fn alpn(&self) -> Option<&str> {
            None
        }
    }

    impl Read for SchannelStream {
        fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::new(io::ErrorKind::Unsupported, "当前平台暂不支持 TLS"))
        }
    }

    impl Write for SchannelStream {
        fn write(&mut self, _buf: &[u8]) -> io::Result<usize> {
            Err(io::Error::new(io::ErrorKind::Unsupported, "当前平台暂不支持 TLS"))
        }

        fn flush(&mut self) -> io::Result<()> {
            Err(io::Error::new(io::ErrorKind::Unsupported, "当前平台暂不支持 TLS"))
        }
    }
}

pub use backend::{SchannelProvider, SchannelStream};
