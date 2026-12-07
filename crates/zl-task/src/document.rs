//! 任务内的文档对象（E10）。
//!
//! 裁定 C-04 要求本 crate **不含渲染算法**：四个方法全部转发 `zl-engine`，
//! 这里只持有产物句柄（`StyledDocument` / `LayoutTree` / `Canvas`）并管理级别。

use std::fmt;
use std::sync::Arc;

use zl_engine::{Canvas, Hit, LayoutTree, Rect, StyledDocument, Viewport};
use zl_text::TextEngine;

use crate::export::Artifact;
use crate::id::DocId;
use crate::level::RenderLevel;

/// 文档查询错误。
///
/// 单独定义而不扩充 `TaskError`：批次 A 已验收的公开 API 一个不动，
/// 同时让「没有布局却查几何」有一个语义准确的错误类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocumentError {
    /// 文档还停在语义级，没有布局产物。
    NoLayout,
}

impl fmt::Display for DocumentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DocumentError::NoLayout => f.write_str("文档尚无布局，无法查询几何"),
        }
    }
}

impl std::error::Error for DocumentError {}

/// 级别变化的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LevelChange {
    /// 变化前的实际级别。
    pub from: RenderLevel,
    /// 变化后的实际级别。
    pub to: RenderLevel,
    /// 本次是否真的新做了布局。
    pub did_layout: bool,
    /// 本次是否真的新做了绘制。
    pub did_paint: bool,
}

/// 任务侧的文档对象：持有产物，不含渲染算法。
#[derive(Debug, Clone)]
pub struct Document {
    /// 文档标识。
    pub id: DocId,
    /// 文档地址。
    pub url: String,
    /// DOM 版本号（布局时刷新）。
    pub revision: u32,
    /// 解析 + 样式层（L0）。
    styled: StyledDocument,
    /// 布局层（L1）产物；Semantic 文档默认没有。
    layout: Option<Arc<LayoutTree>>,
    /// 帧（L2）产物。
    frame: Option<Arc<Canvas>>,
    /// 当前滚动位置。
    scroll: (f32, f32),
}

impl Document {
    /// 从 HTML 构造 Semantic 文档：只做解析与样式，不布局、不绘制。
    pub fn new(id: DocId, url: String, html: &[u8], viewport: Viewport) -> Document {
        Document::from_styled(id, url, StyledDocument::load(html, viewport))
    }

    /// 从 HTML 构造 Semantic 文档入口：先补全 `html>head>body` 再算样式（D-21）。
    pub fn from_html_document(id: DocId, url: String, html: &[u8], viewport: Viewport) -> Document {
        Document::from_styled(id, url, StyledDocument::load_document(html, viewport))
    }

    /// 从已有的样式文档构造（不触发布局）。
    pub fn from_styled(id: DocId, url: String, styled: StyledDocument) -> Document {
        Document {
            id,
            url,
            revision: styled.dom().revision() as u32,
            styled,
            layout: None,
            frame: None,
            scroll: (0.0, 0.0),
        }
    }

    /// 当前布局产物（没有布局时为 `None`）。
    pub fn layout(&self) -> Option<&Arc<LayoutTree>> {
        self.layout.as_ref()
    }

    /// 当前帧产物（没有绘制时为 `None`）。
    pub fn frame(&self) -> Option<&Arc<Canvas>> {
        self.frame.as_ref()
    }

    /// 样式层（供产物导出读取）。
    pub fn styled(&self) -> &StyledDocument {
        &self.styled
    }

    /// 可写 DOM；脚本写入节点后调用方应同步 `revision`。
    ///
    /// 会一并丢弃已有布局与帧，避免导出到修改前的陈旧产物；下一次提升级别时
    /// 由 `Kernel::pump` 的自然周期重新布局与绘制（Q-M6B-7）。
    pub fn dom_mut(&mut self) -> &mut zl_engine::Dom {
        self.layout = None;
        self.frame = None;
        self.styled.dom_mut()
    }

    /// DOM 写入完成后重算样式并同步修订号。
    ///
    /// 不重算的话，新插入的节点没有计算样式，布局与 PNG 仍会是旧内容。
    pub fn restyle_after_dom_edit(&mut self) {
        self.styled.restyle();
        self.revision = self.styled.dom().revision() as u32;
        self.layout = None;
        self.frame = None;
    }

    /// 按任务规格对齐视口（D-19）。视口变化时重算样式，保证 `vw/vh`
    /// 与语义提取看到的是同一份计算样式；已有布局/帧保持不变，由调用方
    /// 在步末按降级策略处置。
    pub fn set_viewport(&mut self, viewport: Viewport) {
        if self.styled.viewport() == viewport {
            return;
        }
        self.styled.set_viewport(viewport);
        self.styled.restyle();
        self.revision = self.styled.dom().revision() as u32;
    }

    /// 当前视口。
    pub fn viewport(&self) -> Viewport {
        self.styled.viewport()
    }

    /// 当前滚动位置。
    pub fn scroll(&self) -> (f32, f32) {
        self.scroll
    }

    /// 设置滚动位置；已有帧不变，绘制时由调用方按新位置重画。
    pub fn set_scroll(&mut self, scroll: (f32, f32)) {
        self.scroll = scroll;
    }

    /// 文档当前的实际级别：按已产生的**最高**产物派生。
    pub fn level(&self) -> RenderLevel {
        if self.frame.is_some() {
            RenderLevel::L2
        } else if self.layout.is_some() {
            RenderLevel::L1
        } else {
            RenderLevel::L0
        }
    }

    /// 只升不降地提升到目标级别。
    ///
    /// `RenderLevel::L3` 属于窗口上屏，文档对象最多做到 L2（绘制）。
    pub fn elevate(&mut self, to: RenderLevel, text: &dyn TextEngine) -> LevelChange {
        let from = self.level();
        if to <= from {
            return LevelChange { from, to: from, did_layout: false, did_paint: false };
        }
        let mut did_layout = false;
        let mut did_paint = false;
        if to >= RenderLevel::L1 {
            let _ = self.ensure_layout(text);
            did_layout = true;
        }
        if to >= RenderLevel::L2 {
            let layout = self.layout.as_ref().expect("上一步已经确保布局存在");
            let mut canvas = Canvas::new(
                self.styled.viewport().width.max(1.0) as usize,
                self.styled.viewport().height.max(1.0) as usize,
            );
            self.styled.paint(
                layout,
                &mut canvas,
                self.scroll,
                text,
                self.styled.canvas_background(zl_engine::Color::WHITE),
            );
            self.frame = Some(Arc::new(canvas));
            did_paint = true;
        }
        LevelChange { from, to: self.level(), did_layout, did_paint }
    }

    /// 没有布局就现做（R-L1-a 同步布局）。
    pub fn ensure_layout(&mut self, text: &dyn TextEngine) -> Arc<LayoutTree> {
        if let Some(layout) = &self.layout {
            return Arc::clone(layout);
        }
        let layout = Arc::new(self.styled.ensure_layout(text));
        self.revision = self.styled.dom().revision() as u32;
        self.layout = Some(Arc::clone(&layout));
        layout
    }

    /// 先把要丢弃的布局/帧**包成产物返回**（可写入时间线），再丢弃。
    ///
    /// 目标级别不低于当前级别时不做事；`L3` 与 `L2` 对文档同样表示「保留到绘制级」。
    pub fn demote(&mut self, to: RenderLevel) -> Vec<Artifact> {
        let from = self.level();
        if to >= from {
            return Vec::new();
        }
        let mut artifacts = Vec::new();
        if to < RenderLevel::L1 {
            if let Some(layout) = self.layout.take() {
                artifacts.push(Artifact::Layout {
                    doc: self.id,
                    json: layout.to_json(),
                });
            }
        }
        if to < RenderLevel::L2 {
            if let Some(frame) = self.frame.take() {
                artifacts.push(Artifact::Frame {
                    doc: self.id,
                    png: Arc::new(frame.to_png()),
                });
            }
        }
        artifacts
    }

    /// 几何查询；没有布局时返回明确错误，不 panic。
    pub fn geometry(&self) -> Result<GeometryView<'_>, DocumentError> {
        let layout = self.layout.as_ref().ok_or(DocumentError::NoLayout)?;
        Ok(GeometryView { layout, scroll: self.scroll })
    }
}

/// 几何视图：把命中测试与矩形查询收在一个只读句柄里。
#[derive(Debug, Clone, Copy)]
pub struct GeometryView<'a> {
    /// 布局树句柄。
    layout: &'a LayoutTree,
    /// 查询时使用的滚动位置。
    scroll: (f32, f32),
}

impl GeometryView<'_> {
    /// 视口坐标 `(x, y)` 处最上层的元素。
    pub fn hit(&self, x: f32, y: f32) -> Option<Hit> {
        zl_engine::hit_test(self.layout, x, y, self.scroll)
    }

    /// 某个 DOM 节点的边框盒（页面坐标）。
    pub fn rect_of(&self, node: u32) -> Option<Rect> {
        self.layout
            .fragments()
            .into_iter()
            .find(|fragment| fragment.node.map(|id| id.0) == Some(node))
            .map(|fragment| fragment.rect)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zl_engine::Page;
    use zl_text::BitmapFont;

    const HTML: &str = r#"
        <title>文档用例</title>
        <style>body{margin:0}.box{width:120px;height:40px;background:#dddddd}</style>
        <div class="box">烛龙</div>
    "#;

    fn viewport() -> Viewport {
        Viewport { width: 320.0, height: 240.0 }
    }

    fn semantic() -> Document {
        Document::new(DocId(1), "https://example.com".to_string(), HTML.as_bytes(), viewport())
    }

    #[test]
    fn 语义文档没有布局也没有帧() {
        let document = semantic();
        assert_eq!(document.level(), RenderLevel::L0);
        assert!(document.layout().is_none());
        assert!(document.frame().is_none());
    }

    #[test]
    fn ensure_layout_后布局与全量_relayout_逐节点相等() {
        let mut document = semantic();
        let layout = document.ensure_layout(&BitmapFont);
        let mut page = Page::load(HTML.as_bytes(), viewport(), &BitmapFont);
        page.relayout(&BitmapFont);
        let expected = page.layout().fragments();
        let actual = layout.fragments();
        assert_eq!(actual.len(), expected.len());
        for (left, right) in actual.iter().zip(expected.iter()) {
            assert_eq!(left.node, right.node);
            assert_eq!(left.rect, right.rect);
            assert_eq!(left.text, right.text);
            assert_eq!(left.children.len(), right.children.len());
        }
        assert_eq!(layout.dump(), page.layout().dump());
    }

    #[test]
    fn ensure_layout_重复调用返回同一份产物() {
        let mut document = semantic();
        let first = document.ensure_layout(&BitmapFont);
        let second = document.ensure_layout(&BitmapFont);
        assert!(Arc::ptr_eq(&first, &second));
    }

    #[test]
    fn demote_先返回产物再丢弃() {
        let mut document = semantic();
        let _ = document.ensure_layout(&BitmapFont);
        let _ = document.elevate(RenderLevel::L2, &BitmapFont);
        assert!(document.layout().is_some());
        assert!(document.frame().is_some());
        let artifacts = document.demote(RenderLevel::L0);
        assert_eq!(artifacts.len(), 2, "布局与帧都要先包成产物");
        assert!(artifacts.iter().any(|artifact| matches!(artifact, Artifact::Layout { .. })));
        assert!(artifacts.iter().any(|artifact| matches!(artifact, Artifact::Frame { .. })));
        assert!(document.layout().is_none());
        assert!(document.frame().is_none());
        assert_eq!(document.level(), RenderLevel::L0);
    }

    #[test]
    fn demote_到布局级只丢帧() {
        let mut document = semantic();
        let _ = document.elevate(RenderLevel::L2, &BitmapFont);
        let artifacts = document.demote(RenderLevel::L1);
        assert_eq!(artifacts.len(), 1);
        assert!(matches!(artifacts[0], Artifact::Frame { .. }));
        assert!(document.layout().is_some());
        assert!(document.frame().is_none());
    }

    #[test]
    fn elevate_只升不降() {
        let mut document = semantic();
        let first = document.elevate(RenderLevel::L1, &BitmapFont);
        assert_eq!((first.from, first.to), (RenderLevel::L0, RenderLevel::L1));
        assert!(first.did_layout && !first.did_paint);
        let second = document.elevate(RenderLevel::L0, &BitmapFont);
        assert_eq!((second.from, second.to), (RenderLevel::L1, RenderLevel::L1));
        assert!(!second.did_layout && !second.did_paint);
        assert!(document.layout().is_some());
    }

    #[test]
    fn elevate_到绘制级同时产出布局与帧() {
        let mut document = semantic();
        let change = document.elevate(RenderLevel::L2, &BitmapFont);
        assert_eq!(change.to, RenderLevel::L2);
        assert!(change.did_layout && change.did_paint);
        assert!(document.frame().is_some());
    }

    #[test]
    fn geometry_无布局时返回明确错误不panic() {
        let document = semantic();
        let error = document.geometry().expect_err("语义文档没有布局");
        assert!(error.to_string().contains("布局"), "实际文案：{error}");
    }

    #[test]
    fn geometry_有布局时可命中且能查矩形() {
        let mut document = semantic();
        let _ = document.ensure_layout(&BitmapFont);
        let geometry = document.geometry().expect("布局已存在");
        assert!(geometry.hit(10.0, 10.0).is_some());
        assert!(geometry.rect_of(0).is_some());
    }

    #[test]
    fn 转发绘制路径与_page_画出的帧一致() {
        let mut document = semantic();
        let _ = document.elevate(RenderLevel::L2, &BitmapFont);
        let frame = document.frame().expect("帧应当存在");
        let page = Page::load(HTML.as_bytes(), viewport(), &BitmapFont);
        let mut canvas = Canvas::new(320, 240);
        page.paint(&mut canvas, (0.0, 0.0), &BitmapFont, zl_engine::Color::WHITE);
        assert_eq!(frame.to_png(), canvas.to_png());
    }

    #[test]
    fn 滚动位置可设置且不影响已有产物() {
        let mut document = semantic();
        let _ = document.ensure_layout(&BitmapFont);
        let before = Arc::as_ptr(document.layout().expect("布局存在"));
        document.set_scroll((3.0, 7.0));
        assert_eq!(document.scroll(), (3.0, 7.0));
        assert_eq!(Arc::as_ptr(document.layout().expect("布局存在")), before);
    }
}
