//! QA 独立 oracle · M5 A3 等价性验证工具（不是工程师样例）。
//!
//! 本工具只使用 `Page` 的 20 个公开方法，源码在改前 / 改后两个提交上**完全一样**，
//! 因此分别在两个提交上运行、逐字节 diff 输出，即可独立判定「行为零变化」。
//! 5 个 HTML 页面全部由 QA 自造，刻意覆盖中文、CSS 选择器、固定定位、浮动、内联换行。

use zl_engine::{Hit, Page, Viewport};
use zl_geom::Color;
use zl_text::BitmapFont;

/// QA 自造页面 1：中文 + CSS 类选择器 + id 选择器。
const PAGE_CN_CSS: &str = r#"
<html><head><title>QA中文标题</title>
<style>
  body { margin: 0; font-size: 16px; }
  .qa-box { background: #336699; width: 60%; height: 30px; }
  #qa-red { background: rgb(200, 30, 40); }
</style></head><body>
<div class="qa-box" id="qa-red">你好世界</div>
<p>第二行中文段落</p>
<a href="qa://one">链接一</a>
</body></html>
"#;

/// QA 自造页面 2：固定定位 + 滚动内容。
const PAGE_FIXED: &str = r#"
<html><head><title>QA固定定位</title>
<style>
  body { margin: 0; }
  .qa-fixed { position: fixed; top: 5px; left: 8px; width: 70px; height: 20px; background: #abcdef; }
  .qa-tall { height: 300px; background: #eeeeee; }
</style></head><body>
<div class="qa-fixed">固定条</div>
<div class="qa-tall">长内容</div>
<div class="qa-tall">更长内容</div>
</body></html>
"#;

/// QA 自造页面 3：浮动 + 文字环绕。
const PAGE_FLOAT: &str = r#"
<html><head><title>QA浮动</title>
<style>
  body { margin: 0; font-size: 14px; }
  .qa-left { float: left; width: 40px; height: 40px; background: #ffcc00; }
</style></head><body>
<div class="qa-left">浮</div>
<p>这是一段很长的文字用来测试浮动环绕效果一二三四五六七八九十</p>
<p>第二段文字同样很长用来测试浮动环绕效果甲乙丙丁戊己庚辛壬癸</p>
</body></html>
"#;

/// QA 自造页面 4：内联元素换行 + 链接命中。
const PAGE_INLINE: &str = r#"
<html><head><title>QA内联换行</title></head><body>
<p style="font-size: 18px">开始前<a href="qa://a">甲链接</a>中间文字<a href="qa://b">乙链接</a>结束</p>
<p>第二段落文字内容较多，应该会触发换行行为，这里继续堆一些字以确保跨行。</p>
</body></html>
"#;

/// QA 自造页面 5：根背景 + 视口单位 + 空对象边界。
const PAGE_ROOT_VW: &str = r#"
<html style="background:#f5f5f5"><head><title>QA视口单位</title>
<style>
  .qa-vw { width: 50vw; height: 40px; background: #123456; }
</style></head><body>
<div class="qa-vw"></div>
<div style="height:10px"></div>
</body></html>
"#;

fn hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

fn fmt_hit(hit: Option<Hit>) -> String {
    match hit {
        None => "None".to_string(),
        Some(h) => format!("({},{}),{},{},{}", h.node.0, h.rect.x, h.rect.y, h.rect.width, h.rect.height),
    }
}

fn dump_page(label: &str, page: &Page) {
    println!("===PAGE:{label}===");
    println!("VIEWPORT:{:?}", page.viewport());
    println!("TITLE:{:?}", page.title());
    println!("DOMDUMP:{:?}", page.dom());
    println!("LAYOUTDUMP:{}", page.layout().dump());
    println!("CONTENT:{:?}", page.content_size());
    println!("CLAMP:{:?}", page.clamp_scroll((999.0, 999.0)));
    println!("CANVASBG:{:?}", page.canvas_background(Color::WHITE));
    let snapshot = page.snapshot(&BitmapFont);
    println!("SNAPSHOT_DIM:{}x{}", snapshot.width(), snapshot.height());
    println!("SNAPSHOT_HEX:{}", hex(&snapshot.rgba8()));

    // paint 路径：视口画布逐字节。
    let mut canvas = zl_paint::Canvas::new(page.viewport().width as usize, page.viewport().height as usize);
    page.paint(&mut canvas, (0.0, 0.0), &BitmapFont, Color::WHITE);
    println!("PAINT_HEX:{}", hex(&canvas.rgba8()));

    // 命中测试与链接：固定 5x5 网格 + 几个滚动偏移。
    for scroll in [(0.0, 0.0), (0.0, 5.0), (10.0, 0.0)] {
        for y in [5.0f32, 15.0, 30.0, 60.0, 100.0] {
            for x in [5.0f32, 20.0, 50.0, 100.0, 150.0] {
                println!("HIT:{}:{}:{}:{}:{}", scroll.0, scroll.1, x, y, fmt_hit(page.hit_test(x, y, scroll)));
                println!("LINK:{}:{}:{}:{}:{:?}", scroll.0, scroll.1, x, y, page.link_at(x, y, scroll));
            }
        }
    }
}

fn main() {
    let vp = Viewport { width: 200.0, height: 150.0 };
    let pages: [(&str, &str); 5] = [
        ("中文_CSS", PAGE_CN_CSS),
        ("固定定位", PAGE_FIXED),
        ("浮动", PAGE_FLOAT),
        ("内联换行", PAGE_INLINE),
        ("视口单位_根背景", PAGE_ROOT_VW),
    ];

    for (label, html) in pages {
        dump_page(label, &Page::load(html.as_bytes(), vp, &BitmapFont));

        // 同一页面的 from_dom 路径也比对（用解析后的 DOM 再造一次）。
        let dom = zl_html::parse(html.as_bytes());
        dump_page(&format!("{label}_from_dom"), &Page::from_dom(dom, vp, &BitmapFont));

        // relayout / set_viewport / relayout_dirty / dom_mut / reload_stylesheets。
        let mut page = Page::load(html.as_bytes(), vp, &BitmapFont);
        {
            let doc = page.dom_mut();
            let document = doc.document();
            if let Some(node) = doc.descendants(document).find(|&n| doc.tag(n) == Some("body")) {
                let text = doc.alloc(zl_dom::NodeKind::Text("QA追加文字".to_string()));
                doc.append(node, text);
            }
        }
        page.reload_stylesheets();
        let dirty = page.relayout_dirty(&BitmapFont);
        println!("DIRTY:{}:{}:{}:{}", dirty.x, dirty.y, dirty.width, dirty.height);
        dump_page(&format!("{label}_dirty"), &page);

        page.set_viewport(Viewport { width: 260.0, height: 150.0 }, &BitmapFont);
        dump_page(&format!("{label}_resized"), &page);

        // set_scroll：整数滚动 + 半透明底色退化 + 原位不重绘。
        let mut canvas = zl_paint::Canvas::new(200, 150);
        page.paint(&mut canvas, (0.0, 0.0), &BitmapFont, Color::WHITE);
        let rect_scroll = page.set_scroll(&mut canvas, (0.0, 10.0), (0.0, 0.0), &BitmapFont, Color::WHITE);
        println!("SETSCROLL:{}:{}:{}:{}", rect_scroll.x, rect_scroll.y, rect_scroll.width, rect_scroll.height);
        println!("SETSCROLL_HEX:{}", hex(&canvas.rgba8()));
        let rect_noop = page.set_scroll(&mut canvas, (0.0, 10.0), (0.0, 10.0), &BitmapFont, Color::WHITE);
        println!("SETSCROLL_NOOP:{}:{}:{}:{}", rect_noop.x, rect_noop.y, rect_noop.width, rect_noop.height);

        // 全量 relayout 后再 dump 一次，覆盖 relayout 方法。
        page.relayout(&BitmapFont);
        dump_page(&format!("{label}_relayout"), &page);
    }
}
