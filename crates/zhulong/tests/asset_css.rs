#![forbid(unsafe_code)]

//! 外链样式表（`<link rel="stylesheet">`）的加载口径。
//!
//! 目标：真实站点常见的「HTML 带一份外链 CSS」能生效，且外链失败不影响页面打开。
//! 网络部分打在本机 `TcpListener` 上，**不访问外网**。

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::thread;

use zl_text::BitmapFont;
use zhulong::{BrowserShell, Location, Session};

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("zhulong-css-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("建临时目录");
    dir
}

/// 断言页面里 `#id` 的文字颜色是 `want`（r/g/b 按 0..=1）。
fn assert_color(page: &zl_engine::Page, id: &str, want: (f32, f32, f32)) {
    let dom = page.dom();
    let node = dom
        .descendants(dom.document())
        .find(|&n| dom.id(n) == Some(id))
        .unwrap_or_else(|| panic!("没有 id={id}"));
    let color = page.styles().get(node).expect("节点应当有计算样式").color;
    assert_eq!((color.r, color.g, color.b), want, "颜色不对：{id}");
}

const HTML: &str = "<html><head><link rel=\"stylesheet\" href=\"site.css\"></head>\
<body><p id=\"a\">正文</p></body></html>";
const CSS: &str = "p { color: #ff0000; }";

#[test]
fn 本地页面的外链样式表按相对目录加载() {
    let dir = temp_dir("local");
    std::fs::write(dir.join("site.css"), CSS).unwrap();
    std::fs::write(dir.join("index.html"), HTML).unwrap();
    let shell = BrowserShell::open(&dir.join("index.html"), 400, 300, &BitmapFont).expect("页面应当能打开");
    assert_color(&shell.page(), "a", (1.0, 0.0, 0.0));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn 外链取不到时页面照常打开() {
    let dir = temp_dir("missing");
    std::fs::write(dir.join("index.html"), HTML).unwrap();
    let shell = BrowserShell::open(&dir.join("index.html"), 400, 300, &BitmapFont)
        .expect("缺一份 CSS 不该让页面打不开");
    // 退回默认文字色（UA 的黑色），且没有任何错误提示。
    assert_color(&shell.page(), "a", (0.0, 0.0, 0.0));
    assert!(shell.status().is_none(), "不该把缺 CSS 报成加载失败：{:?}", shell.status());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn 层叠顺序按文档先后链接在style之后则style胜出() {
    let dir = temp_dir("order");
    std::fs::write(dir.join("site.css"), "p { color: #ff0000; }").unwrap();
    // 先 link 再 style：同特指度时后者胜。
    std::fs::write(
        dir.join("index.html"),
        "<html><head><link rel=\"stylesheet\" href=\"site.css\"><style>p{color:#0000ff}</style></head>\
         <body><p id=\"a\">正文</p></body></html>",
    )
    .unwrap();
    let shell = BrowserShell::open(&dir.join("index.html"), 400, 300, &BitmapFont).unwrap();
    assert_color(&shell.page(), "a", (0.0, 0.0, 1.0));

    // 反过来：style 在前，link 在后，外链胜。
    std::fs::write(
        dir.join("index.html"),
        "<html><head><style>p{color:#0000ff}</style><link rel=\"stylesheet\" href=\"site.css\"></head>\
         <body><p id=\"a\">正文</p></body></html>",
    )
    .unwrap();
    let shell = BrowserShell::open(&dir.join("index.html"), 400, 300, &BitmapFont).unwrap();
    assert_color(&shell.page(), "a", (1.0, 0.0, 0.0));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn 纯打印媒体与禁用链接不参与屏幕渲染() {
    let dir = temp_dir("media");
    std::fs::write(dir.join("site.css"), "p { color: #ff0000; }").unwrap();
    std::fs::write(
        dir.join("index.html"),
        "<html><head>\
         <link rel=\"stylesheet\" href=\"site.css\" media=\"print\">\
         <link rel=\"stylesheet\" href=\"site.css\" disabled>\
         </head><body><p id=\"a\">正文</p></body></html>",
    )
    .unwrap();
    let shell = BrowserShell::open(&dir.join("index.html"), 400, 300, &BitmapFont).unwrap();
    assert_color(&shell.page(), "a", (0.0, 0.0, 0.0));
    let _ = std::fs::remove_dir_all(&dir);
}

/// 只回固定路由的本机服务器：`routes` 是 (路径, 正文)。
fn spawn_routes(routes: &'static [(&'static str, &'static str)]) -> (String, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("监听本机端口");
    let port = listener.local_addr().unwrap().port();
    let handle = thread::spawn(move || {
        for incoming in listener.incoming() {
            let Ok(mut stream) = incoming else { continue };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut request_line = String::new();
            let _ = reader.read_line(&mut request_line);
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" || line == "\n" {
                    break;
                }
            }
            let path = request_line.split_whitespace().nth(1).unwrap_or("/");
            let body = routes
                .iter()
                .find(|(route, _)| *route == path)
                .map(|(_, body)| *body)
                .unwrap_or("<html><body>404</body></html>");
            let content_type = if path.ends_with(".css") { "text/css; charset=utf-8" } else { "text/html; charset=utf-8" };
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Type: {content_type}\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
        }
    });
    (format!("http://127.0.0.1:{port}"), handle)
}

#[test]
fn 网址页面的外链样式表经会话加载相对地址() {
    static ROUTES: &[(&str, &str)] = &[("/page.html", HTML), ("/site.css", CSS)];
    let (base, _handle) = spawn_routes(ROUTES);
    let shell = BrowserShell::open_location(
        &Location::Url(format!("{base}/page.html")),
        400,
        300,
        &BitmapFont,
        Some(Session::new()),
    )
    .expect("网址页面应当能打开");
    assert_color(&shell.page(), "a", (1.0, 0.0, 0.0));
    assert!(shell.page().title().is_none(), "测试页面没有 title");
}
