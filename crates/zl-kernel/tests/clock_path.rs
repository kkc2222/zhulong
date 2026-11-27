//! 验收「全局只有一个 `Clock`」这条约定。
//!
//! 架构 §9.3：时钟是**业务抽象**，定义在存储层 `zl-netctx`；内核层
//! `zl-kernel` 只做**原样转出**，中间没有适配层、没有第二份实现。
//!
//! 期望：
//!
//! - `zl_kernel::Clock` 这个**公开路径**仍然可用（不破坏既有调用点）；
//! - `zl_kernel::Clock` 与 `zl_netctx::Clock` 是**同一个 trait**
//!   （不是两个同名 trait）；
//! - 内核与网络上下文用的是**同一个时钟对象**。

use std::sync::Arc;

use zl_kernel::{Clock, FixedClock, Kernel, SystemClock};
use zl_netctx::NetworkContext;

#[test]
fn 公开路径_可把_netctx_的_clock_当_kernel_的_clock_用() {
    // 这一行能编译，就说明两个路径指的是**同一个 trait**：
    // 如果是两个同名但独立的 trait，这里会报类型不匹配。
    fn takes(_clock: &dyn zl_netctx::Clock) {}
    let clock = SystemClock;
    takes(&clock);

    fn takes_kernel(_clock: &dyn zl_kernel::Clock) {}
    takes_kernel(&clock);
}

#[test]
fn 固定时钟的两个实现也是同一个() {
    let clock: FixedClock = zl_netctx::FixedClock::new(1_000);
    assert_eq!(clock.now_ms(), 1_000);
    assert_eq!(clock.monotonic_ns(), 1_000 * 1_000_000);
}

#[test]
fn 内核与上下文用同一个时钟对象() {
    let mut kernel = Kernel::with_clock(Arc::new(FixedClock::new(1_000)));
    let human = kernel.human();
    let id = kernel.create_context(&human, "浏览").expect("应当能创建上下文");

    let shared = kernel.context(id).expect("应当能拿到上下文");
    let guard = shared.lock().expect("锁不该中毒");
    assert_eq!(guard.now_ms(), 1_000, "上下文用的就是内核那个时钟");
    assert_eq!(guard.monotonic_ns(), 1_000 * 1_000_000);
    drop(guard);

    // 换时钟之后，已经建好的上下文也跟着换。
    kernel.set_clock(Arc::new(FixedClock::new(9_000)));
    let shared = kernel.context(id).expect("应当能拿到上下文");
    let guard = shared.lock().expect("锁不该中毒");
    assert_eq!(guard.now_ms(), 9_000, "换时钟后上下文也应当跟着换");
}

#[test]
fn 单调时钟只增不减() {
    let clock = SystemClock;
    let first = clock.monotonic_ns();
    let second = clock.monotonic_ns();
    // 用 `>=` 而不是 `>`：时钟精度可能让两次取到同一个值。
    assert!(second >= first, "单调时钟不能往回走：{first} → {second}");
}

#[test]
fn 上下文也能用同一个时钟() {
    // 上下文自己的时钟接口也是同一个 trait。
    let mut context = NetworkContext::new(
        zl_kernel::NetworkContextId(1),
        "测试",
        zl_principal::PrincipalId(1),
        zl_netctx::ContextPolicy::default(),
    );
    context.set_clock(Arc::new(FixedClock::new(3_000)));
    assert_eq!(context.now_ms(), 3_000);
    assert_eq!(context.monotonic_ns(), 3_000 * 1_000_000);
}
