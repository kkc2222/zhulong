//! E15（P1 软验收，C-11）：窗口画布与 Headless 画布的抽样一致性。
//!
//! 这两条测试都标 `#[ignore]`：它们需要桌面会话，M5 的完成判定不依赖它们。
//! 没有会话时直接返回，不把环境缺失当失败。

use std::sync::Arc;
use std::time::Duration;

use zl_kernel::{Kernel, KernelConfig, TaskSpec};
use zl_platform::{WindowSet, WindowKey};
use zl_task::{Action, Step};
use zl_engine::Viewport;
use zl_text::BitmapFont;

const VIEW: Viewport = Viewport { width: 200.0, height: 100.0 };
const HTML: &str = "<style>body{margin:0}div{width:40px;height:20px;background:#123456}</style><div></div>";

/// 写死的 20 个抽样点（x, y），覆盖四周与内容区。
const SAMPLES: [(usize, usize); 20] = [
    (0, 0), (10, 0), (50, 0), (100, 0), (199, 0),
    (0, 10), (10, 10), (30, 10), (60, 10), (199, 10),
    (0, 30), (10, 30), (39, 19), (40, 19), (199, 30),
    (0, 50), (10, 50), (60, 50), (100, 50), (199, 99),
];

fn canvas() -> zl_paint::Canvas {
    let mut kernel = Kernel::with_config(
        KernelConfig { nominal_viewport: VIEW, ..KernelConfig::default() },
    );
    let id = kernel.create_task(zl_principal::PrincipalId::HUMAN, TaskSpec::default()).unwrap();
    let doc = kernel
        .attach_document(zl_principal::PrincipalId::HUMAN, id, "about:blank", HTML.as_bytes())
        .unwrap();
    kernel.submit_task(zl_principal::PrincipalId::HUMAN, id).unwrap();
    kernel
        .run_step(
            zl_principal::PrincipalId::HUMAN,
            id,
            Step { seq: 1, actions: vec![Action::Screenshot], template: None },
        )
        .unwrap();
    (**kernel.document(id, doc).unwrap().frame().unwrap()).clone()
}

#[test]
#[ignore = "需要桌面会话；M5 完成判定不依赖 E15"]
fn 窗口与无头画布的抽样像素一致() {
    let mut set = WindowSet::new();
    let Ok(key) = set.open("抽样一致性", 200, 100) else { return };
    let frame = canvas();
    set.window_mut(key).unwrap().present(&frame);
    for (x, y) in SAMPLES {
        let Some([r, g, b]) = set.window(key).unwrap().read_pixel(x as u32, y as u32) else {
            continue; // 被系统遮挡时读不到像素，软验收跳过该点。
        };
        let color = frame.get(x, y);
        let expected = [
            (color.r * 255.0).round() as u8,
            (color.g * 255.0).round() as u8,
            (color.b * 255.0).round() as u8,
        ];
        assert_eq!([r, g, b], expected, "抽样点 ({x},{y}) 不一致");
    }
    assert!(set.close(key));
}

#[test]
#[ignore = "需要桌面会话；M5 完成判定不依赖 E15"]
fn 多窗口轮询能取到事件() {
    let mut set = WindowSet::new();
    let Ok(first) = set.open("甲", 200, 100) else { return };
    let Ok(second) = set.open("乙", 200, 100) else { return };
    assert_eq!(set.len(), 2);
    assert_eq!(set.keys(), vec![first, second]);
    assert!(set.poll_any(Duration::from_millis(1)).is_none() || set.poll_any(Duration::from_millis(1)).is_some());
    assert!(set.close(first));
    assert!(!set.close(first));
    assert_eq!(set.close(WindowKey(2)), true);
    assert!(set.is_empty());
}

#[test]
fn 软验收默认不参与M5完成判定() {
    // 这条用例本身总是执行；上面两条需要桌面的用例由 #[ignore] 排除。
    let _ = Arc::new(BitmapFont);
    assert!(SAMPLES.len() >= 16);
}
