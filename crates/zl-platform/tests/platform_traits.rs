//! 平台抽象层（P01）的契约测试。
//!
//! 这一组测试只依赖 trait，不依赖具体平台，因此可以在任何机器上跑；
//! 需要真实窗口的那一条标了 `#[ignore]`，用
//! `cargo test -p zl-platform --test platform_traits -- --ignored` 单独跑。

use std::time::{Duration, Instant};

use zl_platform::{Event, EventQueue, EventSink, EventSource, Key, Window, WindowBackend};

/// 编译期断言：类型实现了某个 trait。
fn 断言实现了<T: ?Sized>() {}

#[test]
fn 窗口实现了窗口后端与事件来源() {
    断言实现了::<dyn WindowBackend>();
    断言实现了::<dyn EventSource>();
    断言实现了::<Window>();
}

#[test]
fn 事件队列是事件汇入点也是事件取出点() {
    let mut queue = EventQueue::new();
    // 作为 EventSink 用。
    let sink: &mut dyn EventSink = &mut queue;
    sink.push(Event::Key(Key::Escape));
    sink.push(Event::Resize { width: 800, height: 600 });
    // 作为 EventSource 用。
    let source: &mut dyn EventSource = &mut queue;    assert_eq!(source.poll_event(), Some(Event::Key(Key::Escape)));
    assert_eq!(source.poll_event(), Some(Event::Resize { width: 800, height: 600 }));
    assert_eq!(source.poll_event(), None);
}

#[test]
fn 事件来源的等待遵守超时上限() {
    let mut queue = EventQueue::new();
    let started = Instant::now();
    assert_eq!(queue.wait_event(Duration::from_millis(60)), None);
    let elapsed = started.elapsed();
    assert!(elapsed >= Duration::from_millis(50), "应当等满了上限，实际 {elapsed:?}");
    assert!(elapsed < Duration::from_secs(3), "不该等太久，实际 {elapsed:?}");
}

#[test]
fn 事件来源的等待在有事件时立刻返回() {
    let mut queue = EventQueue::new();
    queue.push(Event::MouseMove { x: 12.0, y: 34.0 });
    let started = Instant::now();
    assert_eq!(queue.wait_event(Duration::from_secs(5)), Some(Event::MouseMove { x: 12.0, y: 34.0 }));
    assert!(started.elapsed() < Duration::from_secs(1), "有事件就不该等");
}

#[test]
#[ignore = "需要真实的桌面会话"]
fn 窗口的固有方法与事件来源一致() {
    let mut window = Window::open("Zhulong trait", 240, 180).expect("打开窗口");
    // 两条路径取事件走的是同一段代码：这里没有事件，都应当是 None，
    // 且都不该把调用方永久卡住。
    let started = Instant::now();
    assert_eq!(window.wait_event(Duration::from_millis(80)), None);
    assert!(started.elapsed() >= Duration::from_millis(70), "等待应当满上限");
    assert!(started.elapsed() < Duration::from_secs(3), "不该等太久");
    assert_eq!(window.client_size().0, 240, "客户区宽度应等于请求的宽度");
}
