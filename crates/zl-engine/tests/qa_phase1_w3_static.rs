//! W3 静态门户主体夹具（T04-B2 / D-219）。
//!
//! 不依赖脚本、不联网：宽视口走视口感知文档入口后，`<head>` 资源不混入主体流，
//! 分类标题与新闻列表都有非空布局盒，静态链接数不少于 10。

use zl_engine::{StyledDocument, Viewport};
use zl_text::BitmapFont;

const PORTAL: &str = r#"
<html>
<head>
  <title>新浪网</title>
  <meta name="viewport" content="width=device-width">
  <style>.nav a { display: inline; margin-right: 8px } .main h2 { font-size: 20px }</style>
</head>
<body>
  <nav class="nav">
    <a href="/news">新闻</a><a href="/mobile">手机新浪网</a><a href="/sports">体育</a>
    <a href="/finance">财经</a><a href="/tech">科技</a><a href="/auto">汽车</a>
    <a href="/house">房产</a><a href="/game">游戏</a><a href="/ent">娱乐</a>
    <a href="/edu">教育</a><a href="/travel">旅游</a><a href="/health">健康</a>
  </nav>
  <section class="main">
    <h2>分类标题</h2>
    <ul><li>首页条目一</li><li>首页条目二</li><li>首页条目三</li></ul>
  </section>
</body>
</html>
"#;

#[test]
fn 宽视口静态分类节点渲染非空且链接不少于十条() {
    let styled = StyledDocument::load_for_viewport(
        PORTAL.as_bytes(),
        Viewport { width: 1024.0, height: 768.0 },
    );
    assert_eq!(styled.title().as_deref(), Some("新浪网"), "静态标题应可读");

    let dom = styled.dom();
    let anchors = dom
        .descendants(dom.document())
        .filter(|&node| dom.tag(node) == Some("a"))
        .count();
    assert!(anchors >= 10, "静态链接仅 {anchors} 条，应不少于 10 条");

    let layout = styled.ensure_layout(&BitmapFont);
    let visible_text: Vec<&str> = layout
        .fragments()
        .into_iter()
        .filter(|fragment| fragment.rect.width > 0.0 && fragment.rect.height > 0.0)
        .filter_map(|fragment| {
            if fragment.text.is_empty() { None } else { Some(fragment.text.as_str()) }
        })
        .collect();
    assert!(
        visible_text.iter().any(|text| text.contains("分类标题")),
        "分类标题应生成非空可见文本，实际可见文本：{visible_text:?}"
    );
    assert!(
        visible_text.iter().any(|text| text.contains("首页条目一")),
        "新闻列表应生成非空可见文本"
    );
}

#[test]
fn 窄视口保持既有片段解析口径() {
    let styled = StyledDocument::load_for_viewport(
        PORTAL.as_bytes(),
        Viewport { width: 400.0, height: 700.0 },
    );
    let dom = styled.dom();
    let anchors = dom
        .descendants(dom.document())
        .filter(|&node| dom.tag(node) == Some("a"))
        .count();
    assert!(anchors >= 10, "窄视口仍应解析出全部静态链接");
    assert!(styled.ensure_layout(&BitmapFont).content_height > 0.0);
}
