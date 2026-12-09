//! 绘制、命中与几何查询的自由函数。
//!
//! 这一层只消费「样式文档 + 布局树」两个不可变快照，不含任何调度逻辑：
//! [`Page`](crate::Page) 与 [`StyledDocument`](crate::StyledDocument) 共用这里的实现，
//! 因此 GUI 与 Headless 走的是同一套像素口径。

use zl_css::{Overflow, Position};
use zl_geom::{Color, Rect};
use zl_layout::{ContainerScroll, Fragment, LayoutTree};
use zl_paint::{paint_tree_scrolled, paint_z, Canvas};
use zl_text::TextEngine;

use crate::styled::StyledDocument;
use crate::{Hit, Viewport};

/// 把当前视口画到画布上。
///
/// `scroll` 会被先夹到文档范围内；画布底色取根元素背景，缺省用 `background`。
pub fn paint_styled(
    styled: &StyledDocument,
    layout: &LayoutTree,
    canvas: &mut Canvas,
    scroll: (f32, f32),
    text: &dyn TextEngine,
    background: Color,
) {
    paint_styled_with_scroll(styled, layout, canvas, scroll, text, background, &ContainerScroll::new());
}

/// 带容器滚动偏移的绘制；页面级 `scroll` 语义与 [`paint_styled`] 完全一致。
pub fn paint_styled_with_scroll(
    styled: &StyledDocument,
    layout: &LayoutTree,
    canvas: &mut Canvas,
    scroll: (f32, f32),
    text: &dyn TextEngine,
    background: Color,
    container_scroll: &ContainerScroll,
) {
    let (dx, dy) = clamp_scroll(styled, layout, scroll);
    canvas.fill(styled.canvas_background(background));
    paint_tree_scrolled(layout, text, canvas, (dx, dy), container_scroll);
}

/// 视口坐标 `(x, y)` 处最上层的元素；`scroll` 按布局内容尺寸夹取。
pub fn hit_test(layout: &LayoutTree, x: f32, y: f32, scroll: (f32, f32)) -> Option<Hit> {
    hit_test_with_scroll(layout, x, y, scroll, &ContainerScroll::new())
}

/// 带容器滚动偏移的命中测试；与绘制共用同一份偏移表与同一换算公式（D-70）。
pub fn hit_test_with_scroll(
    layout: &LayoutTree,
    x: f32,
    y: f32,
    scroll: (f32, f32),
    container_scroll: &ContainerScroll,
) -> Option<Hit> {
    let (dx, dy) = clamp_layout_scroll(layout, scroll);
    // dx/dy 是「视口 = 文档 + 偏移」的偏移，每一层按自己的坐标空间换算；
    // fixed 子树会把它归零（S5）。
    hit(&layout.root.children, x, y, -dx, -dy, (0.0, 0.0), None, container_scroll)
}

/// 文档内容的总尺寸（不小于视口）。
pub fn content_size(styled: &StyledDocument, layout: &LayoutTree) -> (f32, f32) {
    let viewport = styled.viewport();
    (
        layout.content_width.max(viewport.width),
        layout.content_height.max(viewport.height),
    )
}

/// 把滚动位置夹到布局内容尺寸内。
fn clamp_layout_scroll(layout: &LayoutTree, scroll: (f32, f32)) -> (f32, f32) {
    (clamp(scroll.0, layout.content_width), clamp(scroll.1, layout.content_height))
}

/// 把滚动位置夹到视口对应的文档范围内。
pub fn clamp_scroll(
    styled: &StyledDocument,
    layout: &LayoutTree,
    scroll: (f32, f32),
) -> (f32, f32) {
    let (width, height) = content_size(styled, layout);
    let viewport: Viewport = styled.viewport();
    (
        clamp(scroll.0, width - viewport.width),
        clamp(scroll.1, height - viewport.height),
    )
}

/// 非负数夹取。
pub(crate) fn clamp(value: f32, max: f32) -> f32 {
    value.clamp(0.0, max.max(0.0))
}

/// 收集所有 fixed 子树（含后代）的文档矩形。
pub(crate) fn fixed_region(tree: &LayoutTree) -> Rect {
    fn walk(fragment: &Fragment, inside_fixed: bool, out: &mut Rect) {
        let inside_fixed = inside_fixed || fragment.style.position == Position::Fixed;
        if inside_fixed {
            *out = out.union(fragment.rect);
        }
        for child in &fragment.children {
            walk(child, inside_fixed, out);
        }
    }
    let mut out = Rect::ZERO;
    walk(&tree.root, false, &mut out);
    out
}

/// 把任意矩形 clamp 到视口内；超出部分直接丢弃，不 wrap。
pub(crate) fn viewport_outside(rect: Rect, viewport: Rect) -> Rect {
    let x = rect.x.max(viewport.x);
    let y = rect.y.max(viewport.y);
    let right = rect.right().min(viewport.right());
    let bottom = rect.bottom().min(viewport.bottom());
    Rect::new(x, y, (right - x).max(0.0), (bottom - y).max(0.0))
}

/// 命中顺序与 `zl_paint::paint_children` 严格相反：层级降序、同层树序倒序（S10）。
/// `x/y` 是视口坐标，`dx/dy` 是页面平移，`view` 是「−Σ祖先容器偏移」；fixed 子树归零（S5）。
/// `clip` 与 `view` 处在同一坐标系（偏移后的文档坐标），被祖先裁剪挡住的点直接跳过（B07）。
// 命中递归的x/y、页面平移、容器视图偏移与裁剪盒各自独立，合成结构体没有额外收益。
#[allow(clippy::too_many_arguments)]
fn hit(
    children: &[Fragment],
    x: f32,
    y: f32,
    dx: f32,
    dy: f32,
    view: (f32, f32),
    clip: Option<Rect>,
    container_scroll: &ContainerScroll,
) -> Option<Hit> {
    let (space_x, space_y) = (x - dx - view.0, y - dy - view.1);
    if let Some(c) = clip {
        if space_x < c.x || space_y < c.y || space_x >= c.right() || space_y >= c.bottom() {
            return None;
        }
    }
    let mut indices: Vec<usize> = (0..children.len()).collect();
    indices.sort_by_key(|&i| std::cmp::Reverse((paint_z(&children[i]), i as i64)));
    for i in indices {
        let fragment = &children[i];
        if fragment.style.visibility == zl_css::Visibility::Hidden {
            continue;
        }
        let fixed = fragment.style.position == Position::Fixed;
        let (ivx, ivy) = if fixed { (0.0, 0.0) } else { view };
        let (tdx, tdy) = if fixed { (0.0, 0.0) } else { (dx, dy) };
        let (fx, fy) = (x - tdx - ivx, y - tdy - ivy);
        // 裁剪盒与 rect 一样留在文档坐标：doc = viewport − tx − view。
        let nested_clip = match (clip, fragment.clip) {
            (Some(a), Some(b)) => Some(intersect_rect(a, b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };
        if let Some(c) = nested_clip {
            if fx < c.x || fy < c.y || fx >= c.right() || fy >= c.bottom() {
                continue;
            }
        }
        let scrolled = if !fixed && fragment.clip.is_some() && matches!(fragment.style.overflow, Overflow::Scroll | Overflow::Auto) {
            fragment.node.and_then(|n| container_scroll.get(&n)).copied()
        } else {
            None
        };
        let (child_view, child_clip) = match scrolled {
            Some((cx, cy)) => ((view.0 - cx, view.1 - cy), nested_clip.map(|c| c.translate(cx, cy))),
            None => (view, nested_clip),
        };
        let child_view = if fixed { (0.0, 0.0) } else { child_view };
        if let Some(found) = hit(&fragment.children, x, y, tdx, tdy, child_view, child_clip, container_scroll) {
            return Some(found);
        }
        let Some(node) = fragment.node else { continue };
        let rect = fragment.rect;
        if rect.width > 0.0
            && rect.height > 0.0
            && fx >= rect.x
            && fx < rect.right()
            && fy >= rect.y
            && fy < rect.bottom()
        {
            return Some(Hit { node, rect });
        }
    }
    None
}

/// 两个文档坐标矩形的交集。
fn intersect_rect(a: Rect, b: Rect) -> Rect {
    let x = a.x.max(b.x);
    let y = a.y.max(b.y);
    Rect::new(
        x,
        y,
        (a.right().min(b.right()) - x).max(0.0),
        (a.bottom().min(b.bottom()) - y).max(0.0),
    )
}
