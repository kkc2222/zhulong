//! QA 独立对抗向量：容器滚动（L1-S01～S03）与表格像素独立复核（L1-T05）。
//! 夹具自造：容器 80×40 / 内容 300，与工程师样例（100×50 / 200）不同。
//! 像素断言只取纯色块，不拿抗锯齿文本做精确值断言。

#![forbid(unsafe_code)]

use zl_engine::{Canvas, Color, Page, Rect, Viewport};
use zl_paint::paint_tree_region_scrolled;
use zl_text::{BitmapFont, PixelSink};

fn page(html: &str) -> Page {
    Page::load(html.as_bytes(), Viewport { width: 80.0, height: 40.0 }, &BitmapFont)
}

fn node(p: &Page, id: &str) -> zl_engine::NodeId {
    p.dom().descendants(p.dom().document()).find(|&n| p.dom().id(n) == Some(id))
        .unwrap_or_else(|| panic!("没有 id={id}：\n{}", p.layout().dump()))
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.05
}

const BOX: &str = "<body style='margin:0'>\
    <div id='s' style='width:80px;height:40px;overflow:auto'>\
      <div id='t' style='height:300px;background:#ff0000'>\
        <div style='height:100px'></div>\
        <div id='g' style='height:20px;background:#00ff00'></div>\
      </div>\
    </div><div style='height:100px'></div></body>";

// ------------------------------------------------------------------ L1-S01 范围与夹取

#[test]
fn indep_s01_夹取与文档几何不变() {
    let mut p = page(BOX);
    let s = node(&p, "s");
    assert_eq!(p.scroll_range(s), ((0.0, 0.0), (0.0, 260.0)), "内容底 300 − clip 底 40 = 260");
    assert!(p.set_container_scroll(s, (0.0, 100.0)));
    assert_eq!(p.container_scroll(s), (0.0, 100.0));
    assert!(p.set_container_scroll(s, (0.0, 9999.0)));
    assert_eq!(p.container_scroll(s), (0.0, 260.0), "正向超界夹到 260");
    assert!(p.set_container_scroll(s, (0.0, -50.0)));
    assert_eq!(p.container_scroll(s), (0.0, 0.0), "负值夹到 0");
    assert!(!p.set_container_scroll(s, (50.0, 0.0)), "横向无溢出：夹到 0 与现值相同，返回 false");
    assert_eq!(p.container_scroll(s), (0.0, 0.0), "横向无溢出夹到 0");
    assert!(!p.set_container_scroll(s, (0.0, 0.0)), "无变化返回 false");

    let fresh = page(BOX);
    assert_eq!(p.content_size(), fresh.content_size(), "容器偏移不改文档尺寸");
    assert_eq!(p.clamp_scroll((0.0, 9999.0)), fresh.clamp_scroll((0.0, 9999.0)), "容器偏移不改页面级夹取");
    let frag = p.layout().fragments().into_iter().find(|f| f.node == Some(s)).unwrap();
    assert_eq!(frag.clip, Some(Rect::new(0.0, 0.0, 80.0, 40.0)), "clip 保持文档坐标");
    for f in p.layout().fragments() {
        assert!([f.rect.x, f.rect.y, f.rect.width, f.rect.height].iter().all(|v| v.is_finite()), "布局几何有限");
    }
}

#[test]
fn indep_s01_非法值与hidden_visible语义() {
    let mut p = page(BOX);
    let s = node(&p, "s");
    assert!(!p.set_container_scroll(s, (f32::NAN, f32::INFINITY)), "NaN/Inf 按 0 且无变化");
    assert_eq!(p.container_scroll(s), (0.0, 0.0));
    assert!(p.set_container_scroll(s, (f32::NAN, 90.0)));
    assert_eq!(p.container_scroll(s), (0.0, 90.0), "横向非法按 0，纵向照常");
    assert!(p.set_container_scroll(s, (f32::NEG_INFINITY, -f32::NAN)));
    assert_eq!(p.container_scroll(s), (0.0, 0.0), "负无穷/负 NaN 归 0");

    let hv = page("<body style='margin:0'>\
        <div id='h' style='width:80px;height:40px;overflow:hidden'><div style='height:300px;background:#ff0000'></div></div>\
        <div id='v' style='width:80px;height:40px;overflow:visible'><div style='height:300px'></div></div></body>");
    for id in ["h", "v"] {
        let n = node(&hv, id);
        assert_eq!(hv.scroll_range(n), ((0.0, 0.0), (0.0, 0.0)), "{id} 不可滚");
        let mut q = page("<body style='margin:0'>\
            <div id='h' style='width:80px;height:40px;overflow:hidden'><div style='height:300px'></div></div>\
            <div id='v' style='width:80px;height:40px;overflow:visible'><div style='height:300px'></div></div></body>");
        let n2 = node(&q, id);
        assert!(!q.set_container_scroll(n2, (0.0, 80.0)), "{id} 设置失败");
        assert_eq!(q.container_scroll(n2), (0.0, 0.0));
    }
}

// ------------------------------------------------------------------ L1-S02 绘制/命中同源

#[test]
fn indep_s02_绘制上移裁剪与滚动条固定() {
    let mut p = page(BOX);
    let s = node(&p, "s");
    let mut before = Canvas::new(80, 40);
    p.paint(&mut before, (0.0, 0.0), &BitmapFont, Color::WHITE);
    assert_eq!(before.get(10, 10), Color::rgb8(255, 0, 0), "未滚动红底");
    assert_eq!(before.get(10, 35), Color::rgb8(255, 0, 0), "绿块在文档 y=100..120，clip 外不可见");

    p.set_container_scroll(s, (0.0, 80.0));
    let mut after = Canvas::new(80, 40);
    p.paint(&mut after, (0.0, 0.0), &BitmapFont, Color::WHITE);
    assert_eq!(after.get(10, 25), Color::rgb8(0, 255, 0), "滚动 80：绿块上移到 y=20..40");
    assert_eq!(after.get(10, 10), Color::rgb8(255, 0, 0), "绿块上方仍红");
    assert_eq!(after.get(75, 10), Color::rgb8(222, 222, 222), "滚动条 10px 灰条固定在 clip 右缘 x=70");
    assert_eq!(before.get(75, 10), Color::rgb8(222, 222, 222), "未滚动时灰条同位置（不随位移）");
    assert_eq!(after.get(69, 10), Color::rgb8(255, 0, 0), "灰条左侧内容不受影响");
}

#[test]
fn indep_s02_命中链接与绘制一致且clip外零命中() {
    let html = "<body style='margin:0'>\
        <div id='s' style='width:80px;height:40px;overflow:auto'>\
          <div id='t' style='height:300px;background:#ff0000'>\
            <div style='height:100px'></div>\
            <a href='z.html' style='display:block'><div id='g' style='height:20px;background:#00ff00'></div></a>\
          </div>\
        </div><div style='height:100px'></div></body>";
    let mut p = page(html);
    let s = node(&p, "s");
    let g = node(&p, "g");
    p.set_container_scroll(s, (0.0, 80.0));
    let mut c = Canvas::new(80, 40);
    p.paint(&mut c, (0.0, 0.0), &BitmapFont, Color::WHITE);
    assert_eq!(c.get(10, 25), Color::rgb8(0, 255, 0), "绿块可见区 y=20..40：\n{}", p.layout().dump());
    assert_eq!(p.hit_test(10.0, 25.0, (0.0, 0.0)).map(|h| h.node), Some(g), "看到=点到");
    assert_eq!(p.link_at(10.0, 25.0, (0.0, 0.0)).as_deref(), Some("z.html"), "链接一致");
    assert_ne!(p.hit_test(10.0, 41.0, (0.0, 0.0)).map(|h| h.node), Some(g), "clip 外不命中绿块");
    assert_eq!(p.link_at(10.0, 41.0, (0.0, 0.0)), None, "clip 外无链接");
}

#[test]
fn indep_s02_页面偏移与容器偏移叠加三者一致() {
    let html = "<body style='margin:0'>\
        <div id='s' style='width:80px;height:40px;overflow:auto'>\
          <div id='t' style='height:300px;background:#ff0000'>\
            <div style='height:100px'></div>\
            <a href='z.html' style='display:block'><div id='g' style='height:20px;background:#00ff00'></div></a>\
          </div>\
        </div><div style='height:100px'></div></body>";
    let mut p = page(html);
    let s = node(&p, "s");
    let g = node(&p, "g");
    p.set_container_scroll(s, (0.0, 80.0));
    let mut c = Canvas::new(80, 40);
    p.paint(&mut c, (0.0, 10.0), &BitmapFont, Color::WHITE);
    // 视口 y = 文档 y − 容器 80 − 页面 10：绿块文档 100..120 → 视口 10..30。
    assert_eq!(c.get(10, 20), Color::rgb8(0, 255, 0), "叠加后面 = doc−90");
    assert_eq!(p.hit_test(10.0, 20.0, (0.0, 10.0)).map(|h| h.node), Some(g), "叠加后命中一致");
    assert_eq!(p.link_at(10.0, 20.0, (0.0, 10.0)).as_deref(), Some("z.html"), "叠加后链接一致");
    assert_eq!(c.get(10, 35), Color::WHITE, "容器 clip 外为背景");
}

// ------------------------------------------------------------------ L1-S03 增量与边界

#[test]
fn indep_s03_仅改偏移无脏区且局部重绘逐像素相等() {
    let mut p = page(BOX);
    let s = node(&p, "s");
    p.set_container_scroll(s, (0.0, 80.0));
    assert_eq!(p.relayout_dirty(&BitmapFont), Rect::ZERO, "仅改偏移不触发重排");
    assert_eq!(p.container_scroll(s), (0.0, 80.0), "空转重排不清偏移");

    let mut full = Canvas::new(80, 40);
    p.paint(&mut full, (0.0, 0.0), &BitmapFont, Color::WHITE);
    let mut partial = full.clone();
    let band = Rect::new(0.0, 0.0, 80.0, 40.0);
    partial.fill_rect(band.x, band.y, band.width, band.height, Color::WHITE);
    let scrolls = [(s, (0.0, 80.0))].into_iter().collect();
    let painted = paint_tree_region_scrolled(p.layout(), &BitmapFont, &mut partial, (0.0, 0.0), band, &scrolls);
    assert!(near(painted.width, 80.0) && near(painted.height, 40.0));
    assert_eq!(partial.rgba8(), full.rgba8(), "局部重绘与全量逐像素相等，无残影/二次合成变暗");
}

#[test]
fn indep_s03_整数与亚像素set_scroll均无鬼影() {
    for (label, dy) in [("整数", 10.0f32), ("亚像素", 7.5f32)] {
        let mut p = page(BOX);
        let s = node(&p, "s");
        p.set_container_scroll(s, (0.0, 90.0));
        let mut full = Canvas::new(80, 40);
        p.paint(&mut full, (0.0, dy), &BitmapFont, Color::WHITE);

        let mut inc = Canvas::new(80, 40);
        p.paint(&mut inc, (0.0, 0.0), &BitmapFont, Color::WHITE);
        let dirty = p.set_scroll(&mut inc, (0.0, dy), (0.0, 0.0), &BitmapFont, Color::WHITE);
        assert!(dirty.height > 0.0, "{label} 脏区非空");
        assert_eq!(inc.rgba8(), full.rgba8(), "{label} 偏移与全量逐像素相等，无鬼影/无二次变暗");
    }
}

#[test]
fn indep_s03_嵌套容器按node单层滚动() {
    let html = "<body style='margin:0'>\
        <div id='outer' style='width:80px;height:40px;overflow:auto'>\
          <div id='inner' style='width:70px;height:30px;overflow:auto'>\
            <div id='t' style='height:300px;background:#ff0000'></div>\
          </div><div style='height:100px'></div>\
        </div><div style='height:100px'></div></body>";
    let mut p = page(html);
    let outer = node(&p, "outer");
    let inner = node(&p, "inner");
    assert!(p.set_container_scroll(outer, (0.0, 5.0)));
    assert!(p.set_container_scroll(inner, (0.0, 15.0)));
    assert_eq!(p.container_scroll(outer), (0.0, 5.0));
    assert_eq!(p.container_scroll(inner), (0.0, 15.0), "两节点独立，不串联事件");
    let mut c = Canvas::new(80, 40);
    p.paint(&mut c, (0.0, 0.0), &BitmapFont, Color::WHITE);
    assert_eq!(c.get(10, 5), Color::rgb8(255, 0, 0), "嵌套内容仍可见");
    for f in p.layout().fragments() {
        assert!([f.rect.x, f.rect.y, f.rect.width, f.rect.height].iter().all(|v| v.is_finite()), "嵌套偏移后几何有限");
    }
}

// ------------------------------------------------------------------ L1-T05 表格像素独立复核

#[test]
fn indep_t05_表格四色单元格像素与dump() {
    let html = "<body style='margin:0'><table style='width:240px'><tr>\
        <td style='background:#ff0000'>A</td><td style='background:#00ff00'>B</td>\
        <td style='background:#0000ff'>C</td><td style='background:#ffff00'>D</td>\
        </tr></table></body>";
    let p = Page::load(html.as_bytes(), Viewport { width: 240.0, height: 60.0 }, &BitmapFont);
    let dump = p.layout().dump();
    assert!(dump.contains("table") && dump.contains("row") && dump.contains("cell"), "dump 含表格角色：\n{dump}");
    for f in p.layout().fragments() {
        assert!([f.rect.x, f.rect.y, f.rect.width, f.rect.height].iter().all(|v| v.is_finite()), "表格几何有限");
    }
    let mut c = Canvas::new(240, 60);
    p.paint(&mut c, (0.0, 0.0), &BitmapFont, Color::WHITE);
    assert_eq!(c.get(10, 5), Color::rgb8(255, 0, 0), "第 1 列红");
    assert_eq!(c.get(70, 5), Color::rgb8(0, 255, 0), "第 2 列绿");
    assert_eq!(c.get(130, 5), Color::rgb8(0, 0, 255), "第 3 列蓝");
    assert_eq!(c.get(190, 5), Color::rgb8(255, 255, 0), "第 4 列黄");
}
