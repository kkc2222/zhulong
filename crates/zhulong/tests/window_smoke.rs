//! 窗口冒烟测试：真的打开一个窗口、上屏、逐像素读回比对。
//!
//! 需要有可交互的桌面会话，所以默认忽略：
//! `cargo test -p zhulong --test window_smoke -- --ignored`

use zl_engine::{Page, Viewport};
use zl_geom::Color;
use zl_paint::Canvas;
use zl_platform::Window;
use zl_text::BitmapFont;

/// 读回的像素与画布一致（系统调色板可能带来 ±2 的误差）。
fn close(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= 2)
}

#[test]
#[ignore]
fn window_shows_what_we_painted() {
    let html = br#"<style>
        html { background: #f4f1ea; }
        #a { width: 200px; height: 100px; background: #e63946; }
        #b { width: 100px; height: 100px; background: #2a9d8f; }
        p { margin: 0; color: #1d3557; }
    </style><div id="a"></div><div id="b"></div><p>Hi</p>"#;
    let (width, height) = (400u32, 300u32);
    let page = Page::load(html, Viewport { width: width as f32, height: height as f32 }, &BitmapFont);
    let mut canvas = Canvas::new(width as usize, height as usize);
    page.paint(&mut canvas, (0.0, 0.0), &BitmapFont, Color::WHITE);

    let mut window = Window::open("Zhulong smoke", width, height).expect("打开窗口");
    assert_eq!(window.client_size(), (width, height), "客户区应等于请求的尺寸");
    window.set_title("Zhulong smoke!");
    window.set_cursor(zl_platform::Cursor::Hand);
    window.set_cursor(zl_platform::Cursor::Arrow);

    let samples: Vec<(u32, u32)> = vec![(10, 10), (150, 50), (250, 150), (380, 290), (5, 5)];
    for phase in ["present", "repaint"] {
        if phase == "present" {
            window.present(&canvas);
        } else {
            // 走系统的 WM_PAINT 路径：用保留的上一帧重绘
            window.repaint();
        }
        for &(x, y) in &samples {
            let expected = canvas.get(x as usize, y as usize);
            let expected = [expected.r, expected.g, expected.b].map(|v| (v * 255.0).round() as u8);
            let got = window.read_pixel(x, y).unwrap_or_else(|| panic!("{phase}: ({x}, {y}) 读不回来"));
            assert!(close([expected[0], expected[1], expected[2]], got), "{phase}: ({x}, {y}) 画的是 {expected:?}，屏幕上是 {got:?}");
        }
    }
    assert_eq!(window.read_pixel(width, 0), None, "越界坐标返回 None");
    drop(window);
}
