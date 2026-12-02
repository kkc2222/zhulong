//! 无头渲染器（E14）。
//!
//! 口径固定：**始终确保布局**（产物里必有布局树），**只有显式请求截图 /
//! 视觉断言时才绘制**（未请求时不产生帧）。因此 Headless 与 GUI 共用同一条
//! 样式 / 布局 / 绘制流水线，画布可以逐像素比较（M-04，口径 N9 比较内核画布）。

#![forbid(unsafe_code)]

use std::fmt;
use std::sync::Arc;

use zl_engine::Color;
use zl_task::{Document, LevelChange, RenderLevel};
use zl_text::TextEngine;

/// 一次无头渲染对视觉产物的请求。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VisualRequest {
    /// 只要布局；不绘制、不产生帧。
    LayoutOnly,
    /// 请求截图或视觉断言：布局之后还要绘制一帧。
    Screenshot,
}

/// 一次无头渲染实际做了什么。
#[derive(Debug, Clone)]
pub struct HeadlessOutcome {
    /// 本次是否真的新做了布局（已有布局时为 `false`）。
    pub did_layout: bool,
    /// 本次是否真的新做了绘制。
    pub did_paint: bool,
    /// 请求截图时产生的帧；只请求布局时为 `None`。
    pub frame: Option<zl_engine::Canvas>,
    /// 渲染结束后的文档实际级别。
    pub level: RenderLevel,
}

/// 无头渲染器：把「要不要画」这件事集中在一处。
pub struct HeadlessRenderer {
    /// 布局与绘制共用的文本引擎（夹具字体由此注入，保证两条路径同一字体）。
    text: Arc<dyn TextEngine>,
}

impl fmt::Debug for HeadlessRenderer {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("HeadlessRenderer").finish_non_exhaustive()
    }
}

impl HeadlessRenderer {
    /// 用指定文本引擎构造渲染器。
    pub fn new(text: Arc<dyn TextEngine>) -> HeadlessRenderer {
        HeadlessRenderer { text }
    }

    /// 使用的文本引擎（内核在导出等场景需要原样复用同一引擎）。
    pub fn text(&self) -> &dyn TextEngine {
        self.text.as_ref()
    }

    /// 渲染一个文档。
    ///
    /// 未请求截图时调用 `ensure_layout`，文档只到布局级；请求截图时提升到
    /// 绘制级，并把帧的快照放进结果，供 M-04 的逐像素比较使用。
    pub fn render(&self, document: &mut Document, request: VisualRequest) -> HeadlessOutcome {
        let change: LevelChange = match request {
            VisualRequest::LayoutOnly => {
                let before = document.level();
                let _ = document.ensure_layout(self.text.as_ref());
                LevelChange {
                    from: before,
                    to: document.level(),
                    did_layout: before < RenderLevel::L1,
                    did_paint: false,
                }
            }
            VisualRequest::Screenshot => document.elevate(RenderLevel::L2, self.text.as_ref()),
        };
        let frame = if request == VisualRequest::Screenshot {
            document.frame().map(|frame| (**frame).clone())
        } else {
            None
        };
        HeadlessOutcome {
            did_layout: change.did_layout || document.layout().is_some(),
            did_paint: change.did_paint,
            frame,
            level: document.level(),
        }
    }

    /// GUI 路径的同口径绘制：与 [`Self::render`] 的截图分支共用底色与滚动位置。
    ///
    /// 验收测试用它画 GUI 侧画布，避免两边各自挑选底色导致假阴性。
    pub fn paint_gui(&self, page: &zl_engine::Page) -> zl_engine::Canvas {
        let mut canvas = zl_engine::Canvas::new(
            page.viewport().width.max(1.0) as usize,
            page.viewport().height.max(1.0) as usize,
        );
        page.paint(&mut canvas, (0.0, 0.0), self.text.as_ref(), Color::WHITE);
        canvas
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zl_engine::Viewport;
    use zl_text::BitmapFont;

    fn document() -> Document {
        Document::new(
            zl_task::DocId(1),
            "about:blank".to_string(),
            b"<style>body{margin:0}div{width:40px;height:20px;background:#123456}</style><div></div>",
            Viewport { width: 200.0, height: 100.0 },
        )
    }

    #[test]
    fn 只请求布局时不会产生帧() {
        let renderer = HeadlessRenderer::new(Arc::new(BitmapFont));
        let mut document = document();
        let outcome = renderer.render(&mut document, VisualRequest::LayoutOnly);
        assert!(!outcome.did_paint);
        assert!(outcome.frame.is_none());
        assert!(document.layout().is_some(), "Headless 始终要有布局产物");
        assert!(document.frame().is_none(), "没请求截图就不能有帧产物");
    }

    #[test]
    fn 请求截图时同一视口产生确定画布() {
        let renderer = HeadlessRenderer::new(Arc::new(BitmapFont));
        let first = renderer.render(&mut document(), VisualRequest::Screenshot);
        let second = renderer.render(&mut document(), VisualRequest::Screenshot);
        assert!(first.did_paint);
        assert_eq!(first.frame.as_ref().map(|c| c.to_png()), second.frame.as_ref().map(|c| c.to_png()));
    }
}
