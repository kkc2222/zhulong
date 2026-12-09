//! 第一组容器滚动自测（L1-S01～S03）：内核 API、绘制/命中同源、增量等价与外壳边界。
//! 像素断言只用纯色块的 `read_pixel`，不拿抗锯齿文本做精确值断言。

#![forbid(unsafe_code)]

use zl_engine::{Canvas, Color, Page, Rect, Viewport};
use zl_paint::paint_tree_region_scrolled;
use zl_text::{BitmapFont, PixelSink};

// 用等高占位块定位绿块，避免子外边距与容器合并（B01）改变文档坐标。
const SCROLL_HTML: &str = "<body style='margin:0'>\
    <div id='s' style='width:100px;height:50px;overflow:auto'>\
      <div id='t' style='height:200px;background:#ff0000'>\
        <div style='height:80px'></div>\
        <div id='g' style='height:20px;background:#00ff00'></div>\
      </div>\
    </div><div style='height:100px'></div></body>";

fn page(html: &str) -> Page {
    Page::load(html.as_bytes(), Viewport { width: 100.0, height: 50.0 }, &BitmapFont)
}

fn node(p: &Page, id: &str) -> zl_engine::NodeId {
    p.dom().descendants(p.dom().document()).find(|&n| p.dom().id(n) == Some(id))
        .unwrap_or_else(|| panic!("没有 id={id}：\n{}", p.layout().dump()))
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.05
}

#[test]
fn l1_s01_可滚范围夹取与几何不变() {
    let mut p = page(SCROLL_HTML);
    let s = node(&p, "s");
    assert_eq!(p.scroll_range(s), ((0.0, 0.0), (0.0, 150.0)), "内容底 200 − clip 底 50 = 150");
    assert!(p.set_container_scroll(s, (0.0, 80.0)));
    assert_eq!(p.container_scroll(s), (0.0, 80.0));
    assert!(p.set_container_scroll(s, (0.0, 1000.0)));
    assert_eq!(p.container_scroll(s), (0.0, 150.0), "正向超界夹到 150");
    assert!(p.set_container_scroll(s, (0.0, -30.0)));
    assert_eq!(p.container_scroll(s), (0.0, 0.0), "负值夹到 0");
    assert!(!p.set_container_scroll(s, (0.0, 0.0)), "无变化返回 false");

    let after_size = p.content_size();
    let after_clamp = p.clamp_scroll((0.0, 1000.0));
    let fresh = page(SCROLL_HTML);
    assert_eq!(after_size, fresh.content_size(), "容器偏移不改文档尺寸");
    assert_eq!(after_clamp, fresh.clamp_scroll((0.0, 1000.0)), "容器偏移不改页面级滚动夹取");
    let (w, h) = after_size;
    assert!(near(w, 100.0) && near(h, 150.0), "页面高为容器 50 + 尾部占位 100：{w} {h}");
    assert!(near(after_clamp.1, 100.0), "页面可滚 100");
    let frag = p.layout().fragments().into_iter().find(|f| f.node == Some(s)).unwrap();
    assert_eq!(frag.clip, Some(Rect::new(0.0, 0.0, 100.0, 50.0)));
}

#[test]
fn l1_s01_hidden与visible不参与滚动() {
    let mut p = page("<body style='margin:0'><div id='h' style='width:100px;height:50px;overflow:hidden'><div style='height:200px'></div></div><div id='v' style='width:100px;height:50px;overflow:visible'><div style='height:200px'></div></div></body>");
    for id in ["h", "v"] {
        let n = node(&p, id);
        assert_eq!(p.scroll_range(n), ((0.0, 0.0), (0.0, 0.0)), "{id} 不可滚");
        assert!(!p.set_container_scroll(n, (0.0, 80.0)), "{id} 设置失败");
        assert_eq!(p.container_scroll(n), (0.0, 0.0));
    }
    let mut p = page(SCROLL_HTML);
    let s = node(&p, "s");
    assert!(!p.set_container_scroll(s, (f32::NAN, f32::INFINITY)), "非法偏移按 0 处理且无变化");
    assert_eq!(p.container_scroll(s), (0.0, 0.0));
    assert!(p.set_container_scroll(s, (f32::NAN, 80.0)));
    assert_eq!(p.container_scroll(s), (0.0, 80.0), "横向非法值按 0，纵向照常夹取");
}

#[test]
fn l1_s02_绘制上移与裁剪外背景() {
    let mut p = page(SCROLL_HTML);
    let s = node(&p, "s");
    let mut before = Canvas::new(100, 120);
    p.paint(&mut before, (0.0, 0.0), &BitmapFont, Color::WHITE);
    assert_eq!(before.get(10, 10), Color::rgb8(255, 0, 0), "未滚动：红色内容");
    assert_eq!(before.get(10, 85), Color::WHITE, "未滚动：绿块虽在文档 y=80..100，但落在 clip 外不可见");

    p.set_container_scroll(s, (0.0, 80.0));
    let mut after = Canvas::new(100, 80);
    p.paint(&mut after, (0.0, 0.0), &BitmapFont, Color::WHITE);
    assert_eq!(after.get(10, 10), Color::rgb8(0, 255, 0), "滚动 80：绿块上移到 y=0..20");
    assert_eq!(after.get(10, 45), Color::rgb8(255, 0, 0), "滚动 80：clip 内仍是红底");
    assert_eq!(after.get(10, 60), Color::WHITE, "clip 外取背景色，不可见");
    assert_eq!(after.get(95, 10), Color::rgb8(222, 222, 222), "滚动条仍是 10px 灰条");
    assert_eq!(after.get(89, 30), Color::rgb8(255, 0, 0), "灰条左侧内容未受条位置影响，条固定在 x=90");
}

#[test]
fn l1_s02_命中与绘制同源() {
    let mut p = page(SCROLL_HTML);
    let s = node(&p, "s");
    let t = node(&p, "t");
    let g = node(&p, "g");
    p.set_container_scroll(s, (0.0, 80.0));
    assert_eq!(p.hit_test(10.0, 10.0, (0.0, 0.0)).map(|h| h.node), Some(g), "视口 y=10 命中绿块");
    assert_eq!(p.hit_test(10.0, 49.0, (0.0, 0.0)).map(|h| h.node), Some(t), "视口 y=49 命中红块");
    let outside = p.hit_test(10.0, 50.0, (0.0, 0.0));
    assert!(outside.map(|h| h.node) != Some(t) && outside.map(|h| h.node) != Some(g), "容器裁剪外不命中其内容");

    let html = "<body style='margin:0'><div id='s' style='width:100px;height:50px;overflow:auto'><div style='height:120px'></div><a href='go.html'><span>链接</span></a></div><div style='height:100px'></div></body>";
    let mut p = page(html);
    let s = node(&p, "s");
    p.set_container_scroll(s, (0.0, 80.0));
    assert_eq!(p.link_at(10.0, 45.0, (0.0, 0.0)).as_deref(), Some("go.html"), "链接随内容上移后可点");
    assert_eq!(p.link_at(10.0, 10.0, (0.0, 0.0)), None, "链接未滚到该点");
}

#[test]
fn l1_s02_页面滚动与容器偏移叠加() {
    let html = "<body style='margin:0'><div id='s' style='width:100px;height:50px;overflow:auto'><div id='t' style='height:300px;background:#ff0000'><div style='height:120px'></div><div id='g' style='height:20px;background:#00ff00'></div></div></div><div style='height:100px'></div></body>";
    let mut p = page(html);
    let s = node(&p, "s");
    let g = node(&p, "g");
    p.set_container_scroll(s, (0.0, 80.0));
    let mut c = Canvas::new(100, 50);
    p.paint(&mut c, (0.0, 20.0), &BitmapFont, Color::WHITE);
    assert_eq!(c.get(10, 25), Color::rgb8(0, 255, 0), "视口 = doc − 容器 80 − 页面 20");
    assert_eq!(p.hit_test(10.0, 25.0, (0.0, 20.0)).map(|h| h.node), Some(g), "绘制/命中同一结果");
}

#[test]
fn l1_s03_仅改偏移无脏区且局部重绘逐像素相等() {
    let mut p = page(SCROLL_HTML);
    let s = node(&p, "s");
    p.set_container_scroll(s, (0.0, 80.0));
    assert_eq!(p.relayout_dirty(&BitmapFont), Rect::ZERO, "仅改容器偏移不触发重排");
    assert_eq!(p.container_scroll(s), (0.0, 80.0), "空转重排不清偏移");

    let mut full = Canvas::new(100, 50);
    p.paint(&mut full, (0.0, 0.0), &BitmapFont, Color::WHITE);
    let mut partial = full.clone();
    let band = Rect::new(0.0, 0.0, 100.0, 50.0);
    partial.fill_rect(band.x, band.y, band.width, band.height, Color::WHITE);
    let scrolls = [(s, (0.0, 80.0))].into_iter().collect();
    let painted = paint_tree_region_scrolled(p.layout(), &BitmapFont, &mut partial, (0.0, 0.0), band, &scrolls);
    assert!(near(painted.width, 100.0) && near(painted.height, 50.0));
    assert_eq!(partial.rgba8(), full.rgba8(), "局部重绘与全量逐像素相等，无残影/二次合成变暗");
}

#[test]
fn l1_s03_set_scroll与全量绘制逐像素相等() {
    let mut p = page(SCROLL_HTML);
    let s = node(&p, "s");
    p.set_container_scroll(s, (0.0, 80.0));
    let mut full = Canvas::new(100, 50);
    p.paint(&mut full, (0.0, 10.0), &BitmapFont, Color::WHITE);

    let mut incremental = Canvas::new(100, 50);
    p.paint(&mut incremental, (0.0, 0.0), &BitmapFont, Color::WHITE);
    let dirty = p.set_scroll(&mut incremental, (0.0, 10.0), (0.0, 0.0), &BitmapFont, Color::WHITE);
    assert!(dirty.height > 0.0);
    assert_eq!(incremental.rgba8(), full.rgba8(), "页面级整数滚动快路径与容器偏移叠加后仍等价");

    let mut sub_full = Canvas::new(100, 50);
    p.paint(&mut sub_full, (0.0, 7.5), &BitmapFont, Color::WHITE);
    let mut sub = Canvas::new(100, 50);
    p.paint(&mut sub, (0.0, 0.0), &BitmapFont, Color::WHITE);
    p.set_scroll(&mut sub, (0.0, 7.5), (0.0, 0.0), &BitmapFont, Color::WHITE);
    assert_eq!(sub.rgba8(), sub_full.rgba8(), "亚像素页面滚动退化为全量，仍等价");
}

#[test]
fn l1_s03_重排后清除失效节点偏移() {
    let mut p = page(SCROLL_HTML);
    let s = node(&p, "s");
    p.set_container_scroll(s, (0.0, 80.0));
    p.dom_mut().detach(s);
    p.relayout(&BitmapFont);
    assert_eq!(p.container_scroll(s), (0.0, 0.0), "节点离开布局树后偏移被清除");
}

#[test]
fn l1_s01_嵌套容器按节点单层滚动() {
    let html = "<body style='margin:0'><div id='outer' style='width:100px;height:50px;overflow:auto'><div id='inner' style='width:90px;height:40px;overflow:auto'><div id='t' style='height:200px;background:#ff0000'></div></div><div style='height:100px'></div></div><div style='height:100px'></div></body>";
    let mut p = page(html);
    let outer = node(&p, "outer");
    let inner = node(&p, "inner");
    p.set_container_scroll(outer, (0.0, 10.0));
    p.set_container_scroll(inner, (0.0, 20.0));
    assert_eq!(p.container_scroll(outer), (0.0, 10.0));
    assert_eq!(p.container_scroll(inner), (0.0, 20.0), "两个节点各自独立，不串联事件");
    let mut c = Canvas::new(100, 50);
    p.paint(&mut c, (0.0, 0.0), &BitmapFont, Color::WHITE);
    assert_eq!(c.get(10, 5), Color::rgb8(255, 0, 0), "内容仍可见且几何有限");
}
