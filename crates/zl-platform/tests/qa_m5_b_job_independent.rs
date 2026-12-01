//! M5 批次 B / E12 Job Object 独立验收（QA 严过关）。
//!
//! 重点核实偏差 #4：子进程终止用例的环境降级跳过是否**诚实**。
//! 本文件用公开 API 独立复现 `spawn` 的真实结果：
//! - 要么环境允许嵌套 Job：spawn 成功 → terminate 后 1 秒内子进程退出（完整路径）；
//! - 要么环境禁止嵌套：spawn 返回 `Io(错误码 5)` → 证明跳过分支由**真实 OS 限制**
//!   触发，而不是掩盖实现缺陷。
//! 两种情况都必须成立其一，绝不接受「跳过但错误码不是 5」或「静默成功却挂不住进程」。

use std::process::Command;
use std::time::{Duration, Instant};

use zl_platform::{JobLimits, JobObject, PlatformError};

/// 子进程助手：只有父测试设置环境变量时才睡 10 秒。
/// 父测试用 `--exact` 只跑这一条，避免递归拉起整个二进制。
#[test]
fn qa_job_child_sleep_helper() {
    if std::env::var_os("ZL_QA_JOB_CHILD").is_none() {
        return;
    }
    std::thread::sleep(Duration::from_secs(10));
}

fn qa_child_command() -> Command {
    let exe = std::env::current_exe().expect("要能定位当前测试程序");
    let mut command = Command::new(exe);
    command
        .env("ZL_QA_JOB_CHILD", "1")
        .args(["--exact", "qa_job_child_sleep_helper", "--nocapture"]);
    command
}

#[test]
fn qa_b3_create_job_via_public_api_ok_and_drop() {
    // B-3①：create → Ok，可 Drop（独立向量：带内存限额与 CPU 限额）。
    let limits = JobLimits {
        max_memory_bytes: Some(128 * 1024 * 1024),
        max_cpu_time: Some(Duration::from_secs(5)),
        kill_on_job_close: true,
    };
    let job = JobObject::create(limits).expect("公开 API 应能创建作业");
    drop(job);
}

#[test]
fn qa_b3_terminate_empty_job_is_idempotent() {
    let mut job = JobObject::create(JobLimits::default()).expect("创建作业");
    assert!(job.terminate().is_ok());
    assert!(job.terminate().is_ok(), "终止空作业应幂等");
}

#[test]
fn qa_b3_spawn_outcome_either_full_termination_or_genuine_error5() {
    // B-3②/偏差#4：独立复现 spawn 的真实返回值，判定跳过是否诚实。
    let mut job = JobObject::create(JobLimits::default()).expect("创建作业");
    match job.spawn(&mut qa_child_command()) {
        Ok(mut child) => {
            // 环境允许嵌套：走完整终止路径。
            assert!(
                child.try_wait().expect("能查询子进程状态").is_none(),
                "子进程应在睡眠中"
            );
            job.terminate().expect("终止作业");
            let deadline = Instant::now() + Duration::from_secs(1);
            let mut exited = false;
            while Instant::now() < deadline {
                if child.try_wait().expect("能查询子进程状态").is_some() {
                    exited = true;
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            assert!(exited, "终止后 1 秒内子进程必须退出");
        }
        Err(PlatformError::Io(message)) => {
            // 环境禁止嵌套：必须是错误码 5，且与挂载子进程有关。
            assert!(
                message.contains("错误码 5"),
                "降级跳过只允许由真实的 ERROR_ACCESS_DENIED(5) 触发：{message}"
            );
            assert!(
                message.contains("Job Object") || message.contains("子进程"),
                "错误须来自挂载子进程这一动作：{message}"
            );
        }
        Err(other) => panic!("spawn 失败但不是可识别的环境限制：{other}"),
    }
}
