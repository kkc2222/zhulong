//! 滚动条滑块的纯几何与命中判定（外壳交互叠加层，U-G7-3）。
//!
//! 这里只处理竖向滚动条。所有矩形都是**视口坐标的逻辑像素**：未加工具栏高度，
//! 未做缩放换算。绘制与命中必须共用本模块的同一份矩形，保证「点到即所见」。

use zl_geom::Rect;

/// 滑块最小长度（逻辑像素）；短于此按轨道全长处理。
const THUMB_MIN_LEN: f32 = 12.0;
/// 点击轨道一次翻页的比例，与页面态 PageUp 的 0.8 同口径。
const TRACK_PAGE_RATIO: f32 = 0.8;

/// 命中滚动条的哪一段。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ScrollbarPart {
    /// 滑块本体。
    Thumb,
    /// 滑块之前的轨道（点击向上翻页）。
    TrackBefore,
    /// 滑块之后的轨道（点击向下翻页）。
    TrackAfter,
}

/// 一次命中的完整信息；`bar` / `thumb` 均为视口坐标的逻辑像素。
#[derive(Debug, Clone, Copy)]
pub(crate) struct ScrollbarHit {
    /// 被点击的可滚容器。
    pub(crate) node: zl_engine::NodeId,
    /// 命中的是滑块还是前后轨道。
    pub(crate) part: ScrollbarPart,
    /// 灰条占位矩形。
    pub(crate) bar: Rect,
    /// 当前滚动量对应的滑块矩形。
    pub(crate) thumb: Rect,
}

/// 拖动锚点：窗口坐标按下点 + 逻辑滚动基线。
#[derive(Debug, Clone, Copy)]
pub(crate) struct ScrollDrag {
    /// 正在拖动的容器。
    pub(crate) node: zl_engine::NodeId,
    /// 按下点相对滑块顶部的逻辑像素偏移。
    pub(crate) grab_dy: f32,
    /// 按下时该容器的滚动量。
    pub(crate) start_scroll_y: f32,
    /// 按下时的窗口 y（屏幕像素）。
    pub(crate) start_pointer_y: f32,
}

/// 求滑块矩形：长度按视口与内容比例收缩，位置按当前滚动量线性插值。
pub(crate) fn thumb_rect(bar: Rect, max_scroll: f32, current_scroll: f32) -> Rect {
    let view = bar.height.max(0.0);
    let len = if max_scroll <= 0.0 || !max_scroll.is_finite() || view <= 0.0 {
        view
    } else {
        (view * view / (view + max_scroll)).clamp(THUMB_MIN_LEN.min(view), view)
    };
    let current = clamp_scroll_y(current_scroll, max_scroll);
    let y = if max_scroll <= 0.0 || !max_scroll.is_finite() {
        bar.y
    } else {
        bar.y + (view - len) * (current / max_scroll)
    };
    Rect::new(bar.x, y, bar.width, len)
}

/// 判定逻辑视口坐标点落在滑块 / 前轨道 / 后轨道；条外返回 `None`。
pub(crate) fn classify_hit(bar: Rect, thumb: Rect, x: f32, y: f32) -> Option<ScrollbarPart> {
    if bar.width <= 0.0 || bar.height <= 0.0 {
        return None;
    }
    if x < bar.x || x >= bar.right() || y < bar.y || y >= bar.bottom() {
        return None;
    }
    if y >= thumb.y && y < thumb.bottom() {
        Some(ScrollbarPart::Thumb)
    } else if y < thumb.y {
        Some(ScrollbarPart::TrackBefore)
    } else {
        Some(ScrollbarPart::TrackAfter)
    }
}

/// 点击轨道一次的翻页步长（逻辑像素）。
pub(crate) fn track_page_step(bar: Rect) -> f32 {
    bar.height * TRACK_PAGE_RATIO
}

/// 容器滚动量夹取到 `[0, max_scroll]`；非有限值一律回 0。
pub(crate) fn clamp_scroll_y(value: f32, max_scroll: f32) -> f32 {
    if !value.is_finite() || !max_scroll.is_finite() || max_scroll <= 0.0 {
        return 0.0;
    }
    value.clamp(0.0, max_scroll)
}
