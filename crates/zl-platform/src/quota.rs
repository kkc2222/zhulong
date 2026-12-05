//! 配额计量的安全抽象层（裁定 C-05）。
//!
//! 本文件位于 L2：只描述「平台能提供什么」，不碰任何系统调用、平台分支与环境变量。
//! 真正的 Win32 实现放在 `win32.rs`（L3，平台实现白名单内）；后端选择集中在
//! [`crate::quota_backend`] 一个函数里。
//!
//! 降级后端 [`UnsupportedQuota`] 也放在这里而不是 `stub.rs`：它没有任何系统调用，
//! 因此降级路径的测试在 Windows 上同样可以跑。

use std::process::{Child, Command};
use std::time::Duration;

use super::traits::PlatformError;

/// 进程内存（**估算口径**）。
///
/// M5 没有进程级硬顶（裁定 C-22），这里只提供读数供调度器在阶段边界判定。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProcessMemory {
    /// 工作集字节数。
    pub working_set: u64,
    /// 私有提交字节数（估算）。
    pub private_bytes: u64,
}

/// 作业对象的限额。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JobLimits {
    /// 内存上限（字节；`None` 表示不限）。
    pub max_memory_bytes: Option<u64>,
    /// CPU 时间上限。
    pub max_cpu_time: Option<Duration>,
    /// 关闭句柄时是否连带杀掉作业里的进程。
    pub kill_on_job_close: bool,
}

impl Default for JobLimits {
    fn default() -> JobLimits {
        JobLimits {
            max_memory_bytes: None,
            max_cpu_time: None,
            kill_on_job_close: true,
        }
    }
}

/// 平台无关的计量接口契约。
pub trait QuotaBackend: Send + Sync {
    /// 当前线程的 CPU 时间；平台不支持时返回 `None`。
    fn thread_cpu_time(&self) -> Option<Duration>;

    /// 当前进程的内存估算；平台不支持时返回 `None`。
    fn process_memory(&self) -> Option<ProcessMemory>;

    /// 创建一个作业句柄；平台不支持时返回 `Err(PlatformError::Unsupported)`。
    fn create_job(&self, limits: JobLimits) -> Result<Box<dyn Job>, PlatformError>;

    /// 安全熵源：把 `bytes` 填充为密码学安全的随机字节（N5 / H02 令牌）。
    ///
    /// 默认实现返回中文 `Unsupported`（与 R27 降级口径一致）：平台不支持时
    /// **宁可报错也不用伪随机凑数**——令牌的安全性完全取决于这里的随机质量。
    fn entropy(&self, bytes: &mut [u8]) -> Result<(), PlatformError> {
        let _ = bytes;
        Err(PlatformError::Unsupported(
            "当前平台不支持熵源（安全随机数）".to_string(),
        ))
    }
}

/// 平台无关的作业句柄契约。
pub trait Job: Send {
    /// 终止作业里的全部进程。
    fn terminate(&mut self) -> Result<(), PlatformError>;

    /// 作业的峰值内存（字节）；平台不支持时返回 `None`。
    fn peak_memory(&self) -> Option<u64>;

    /// 拉起子进程并放进作业。
    ///
    /// M5 采用「先启动、后挂载」：`std::process::Child` 不暴露主线程句柄，
    /// 做不了严格的 `CREATE_SUSPENDED → Assign → Resume` 三步。M6 的 F13
    /// 若要求脚本进程绝不逃逸，需另批批准改用 `CreateProcessW`。
    fn spawn(&mut self, command: &mut Command) -> Result<Child, PlatformError>;
}

/// 降级后端：永远回答「不支持」，且**零系统调用**。
pub struct UnsupportedQuota;

/// 降级后端的单例，供 `quota_backend()` 返回 `'static` 引用。
pub const UNSUPPORTED_QUOTA: UnsupportedQuota = UnsupportedQuota;

impl QuotaBackend for UnsupportedQuota {
    fn thread_cpu_time(&self) -> Option<Duration> {
        None
    }

    fn process_memory(&self) -> Option<ProcessMemory> {
        None
    }

    fn create_job(&self, _limits: JobLimits) -> Result<Box<dyn Job>, PlatformError> {
        Err(PlatformError::Unsupported("当前平台不支持 Job Object".to_string()))
    }
}

/// 作业对象的安全门面：对外只有安全方法，内部持有平台实现。
pub struct JobObject {
    /// 具体的平台实现。
    inner: Box<dyn Job>,
}

impl JobObject {
    /// 创建作业。平台不支持时返回 `Err(PlatformError::Unsupported)`。
    pub fn create(limits: JobLimits) -> Result<JobObject, PlatformError> {
        JobObject::from_backend(crate::quota_backend(), limits)
    }

    /// 用指定后端创建作业（测试可在 Windows 上直接驱动降级后端）。
    pub fn from_backend(
        backend: &dyn QuotaBackend,
        limits: JobLimits,
    ) -> Result<JobObject, PlatformError> {
        let inner = backend.create_job(limits)?;
        Ok(JobObject { inner })
    }

    /// 终止作业里的全部进程。
    pub fn terminate(&mut self) -> Result<(), PlatformError> {
        self.inner.terminate()
    }

    /// 作业的峰值内存（字节）。
    pub fn peak_memory(&self) -> Option<u64> {
        self.inner.peak_memory()
    }

    /// 拉起子进程并放进作业。
    pub fn spawn(&mut self, command: &mut Command) -> Result<Child, PlatformError> {
        self.inner.spawn(command)
    }
}

/// 当前线程的 CPU 时间；本函数是安全签名，平台分支在后端选择处收口。
pub fn thread_cpu_time() -> Option<Duration> {
    crate::quota_backend().thread_cpu_time()
}

/// 当前进程的内存估算；本函数是安全签名，平台分支在后端选择处收口。
pub fn process_memory() -> Option<ProcessMemory> {
    crate::quota_backend().process_memory()
}

/// 安全熵源（E12 预留项补齐，H02 令牌 / N5 的唯一随机来源）。
///
/// 本函数是安全签名：把 `bytes` 填充为密码学安全的随机字节，平台分支在
/// 后端选择处收口（Windows 走 `win32.rs` 的 `SystemFunction036`，
/// 非 Windows 降级后端明确返回中文 `Unsupported`）。
pub fn entropy(bytes: &mut [u8]) -> Result<(), PlatformError> {
    crate::quota_backend().entropy(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 降级后端不提供线程_cpu_时间() {
        let backend = UnsupportedQuota;
        assert_eq!(backend.thread_cpu_time(), None);
        let _ = thread_cpu_time();
    }

    #[test]
    fn 降级后端不提供进程内存() {
        let backend = UnsupportedQuota;
        assert_eq!(backend.process_memory(), None);
        let _ = process_memory();
    }

    #[test]
    fn 降级后端创建作业返回不支持且文案为中文() {
        let error = JobObject::from_backend(&UnsupportedQuota, JobLimits::default())
            .err()
            .expect("降级后端应当不支持");
        let text = error.to_string();
        assert!(matches!(error, PlatformError::Unsupported(_)));
        assert!(text.contains("当前平台不支持 Job Object"), "实际文案：{text}");
    }

    #[test]
    fn 降级后端熵源返回中文不支持() {
        let mut bytes = [0u8; 32];
        let error = UNSUPPORTED_QUOTA
            .entropy(&mut bytes)
            .err()
            .expect("降级后端不应当提供熵源");
        assert!(matches!(error, PlatformError::Unsupported(_)), "实际错误：{error:?}");
        let text = error.to_string();
        assert!(text.contains("不支持熵源"), "实际文案：{text}");
        assert!(
            bytes.iter().all(|&byte| byte == 0),
            "降级后端不得用伪随机凑数，缓冲区应保持原样"
        );
    }

    #[test]
    fn 安全熵源签名可在不写平台分支的测试里调用() {
        // Windows 上走真熵源应当成功；非 Windows 上返回中文 Unsupported，
        // 两种结果都证明「平台分支只在后端选择处收口」。
        let mut bytes = [0u8; 16];
        let _ = entropy(&mut bytes);
    }

    #[test]
    fn unsupported_quota_自身也返回中文不支持() {
        let result = UNSUPPORTED_QUOTA.create_job(JobLimits::default());
        let error = result.err().expect("降级后端应当不支持");
        assert!(error.to_string().contains("不支持"));
    }

    #[test]
    fn 作业限额缺省值符合裁定() {
        let limits = JobLimits::default();
        assert_eq!(limits.max_memory_bytes, None);
        assert_eq!(limits.max_cpu_time, None);
        assert!(limits.kill_on_job_close);
    }

    #[test]
    fn 安全签名可在不写任何平台分支的测试里调用() {
        let _cpu: Option<Duration> = thread_cpu_time();
        let _memory: Option<ProcessMemory> = process_memory();
    }
}
