//! 计算样式与层叠（cascade）。

use std::fmt;

use zl_dom::{DirtySet, Dom, NodeId};
use zl_geom::{Color, Edges};

use crate::color::color_from_value;
use crate::flex::{p_align_items, p_align_self, p_flex, p_flex_basis, p_flex_direction, p_flex_factor, p_flex_wrap, p_gap, p_justify_content, AlignItems, AlignSelf, FlexDirection, FlexWrap, JustifyContent};
use crate::parser::{parse_inline_declarations, Declaration, Rule, Stylesheet, Unit, Value};
use crate::position::{p_clear, p_float, p_insets, p_overflow, p_position, p_vertical_align, p_visibility, p_z_index, Clear, Float, Overflow, Position, VerticalAlign, Visibility};
use crate::selector::Specificity;

/// 长度：百分比留到布局阶段再根据包含块解析。
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Length {
    /// 由布局决定。
    #[default]
    Auto,
    /// 绝对像素。
    Px(f32),
    /// 相对包含块的百分比。
    Percent(f32),
}

/// 行高。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LineHeight {
    /// 由字体度量决定。
    Normal,
    /// 无单位数字，相对元素自身的 font-size（可继承）。
    Number(f32),
    /// 绝对长度。
    Px(f32),
}

/// `display`。既有六变体的名称、顺序、`#[default]` 全部零改；新变体追加末尾（C9/D-149）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Display {
    /// 行内。
    #[default]
    Inline,
    /// 块级。
    Block,
    /// 行内块。
    InlineBlock,
    /// 块级 flex 容器。
    Flex,
    /// 行内 flex 容器。
    InlineFlex,
    /// 不生成盒子。
    None,
    /// 块级 grid 容器（O-1 新增）。
    Grid,
    /// 行内 grid 容器（O-1 新增）。
    InlineGrid,
}

/// 单条显式轨道尺寸（Style 为 Copy，故定长 Copy；D-150）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TrackSize {
    /// 关键字 auto：按该轨道项的 max-content 近似求解（探测口径见设计 §6）。
    Auto,
    /// 绝对像素（解析期钳到 ≥0）。
    Px(f32),
    /// 百分数（相对网格内容宽，解析期仅存数值）。
    Percent(f32),
    /// 弹性系数：来自 `1fr`；≤0 或非有限整条忽略（解析期保证分子 >0 且 finite）。
    Fr(f32),
}

/// 显式轨道列表：定长上限 N=8；len 为有效条数（0..=8）；超过 8 条整条声明忽略（C1）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrackList {
    /// 有效轨道条数。
    pub len: usize,
    /// 定长槽位；仅前 len 项有意义，其后为 `TrackSize::Auto` 占位。
    pub slots: [TrackSize; 8],
}

impl TrackList {
    /// 空轨道列表（Style::INITIAL 默认值）。
    pub const EMPTY: TrackList = TrackList { len: 0, slots: [TrackSize::Auto; 8] };
}

/// 网格项单轴显式放置（1 基）；None 表示由自动游标决定（D-150）。
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct GridPlacement {
    /// 起始网格线（1 基）；None ⇒ 自动游标。
    pub start: Option<i16>,
    /// 跨越轨道数（≥1）；None 等价 span 1。
    pub span: Option<u16>,
}

/// `table-layout`（裁定 C1：默认 `fixed`，保留既有均分几何）。
/// 有意偏离 CSS 规范默认值 `auto`，理由见 D-133。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TableLayout {
    /// 既有均分口径：列宽 = 表格内容宽 / 列数。
    #[default]
    Fixed,
    /// 按内容测量列宽；只在作者显式声明时进入。
    Auto,
}

/// `border-collapse`（默认 `separate`，等价 HEAD 现状）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BorderCollapse {
    /// 相邻单元格各画各的边（现状）。
    #[default]
    Separate,
    /// 相邻单元格共享边合并为一条；仅处理内边。
    Collapse,
}

/// `text-align`。暂不支持 RTL，`start` 等同 `left`。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextAlign {
    /// 左对齐。
    #[default]
    Start,
    /// 居中。
    Center,
    /// 右对齐。
    End,
}

/// 边框样式。浮雕类样式（groove 等）按实线绘制。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BorderStyle {
    /// 无。
    #[default]
    None,
    /// 实线。
    Solid,
    /// 虚线。
    Dashed,
    /// 点线。
    Dotted,
}

/// `box-sizing`：宽度是否把内边距与边框算进去（T04-B3 / D-220）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BoxSizing {
    /// 默认：显式宽度只作用于内容区。
    #[default]
    ContentBox,
    /// 显式宽度包含内边距与边框，内容区相应缩小。
    BorderBox,
}

/// `white-space`。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WhiteSpace {
    /// 默认：合并空白、正常换行。
    #[default]
    Normal,
    /// 不换行。
    NoWrap,
    /// 保留空白、只在换行符处断行。
    Pre,
    /// 保留空白、正常换行。
    PreWrap,
    /// 合并空白、在换行符处断行。
    PreLine,
}

/// 一个元素层叠之后的计算样式。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Style {
    /// 盒子类型。
    pub display: Display,
    /// 文字颜色。
    pub color: Color,
    /// 背景色。
    pub background: Color,
    /// 字号（px）。
    pub font_size: f32,
    /// 字重（CSS `font-weight`，1..=1000；400 常规、700 粗体）。
    pub font_weight: u16,
    /// 行高。
    pub line_height: LineHeight,
    /// 内容宽度。
    pub width: Length,
    /// 内容高度。
    pub height: Length,
    /// 最小宽度。
    pub min_width: Length,
    /// 最大宽度。
    pub max_width: Length,
    /// 最小高度。
    pub min_height: Length,
    /// 最大高度。
    pub max_height: Length,
    /// 外边距（上右下左）。
    pub margin: Edges<Length>,
    /// 内边距。
    pub padding: Edges<Length>,
    /// 边框宽度（px）；样式为 none 时恒为 0。
    pub border_width: Edges<f32>,
    /// 边框样式。
    pub border_style: Edges<BorderStyle>,
    /// 边框颜色。
    pub border_color: Edges<Color>,
    /// 宽度计算口径；默认 `content-box`，不进 `to_json` 冻结键集。
    pub box_sizing: BoxSizing,
    /// 文本对齐。
    pub text_align: TextAlign,
    /// 空白处理。
    pub white_space: WhiteSpace,
    /// 定位方式。
    pub position: Position,
    /// 四边偏移；`auto` 表示沿用静态位置。
    pub insets: Edges<Length>,
    /// 层叠顺序；0 为默认值。
    pub z_index: i32,
    /// 行内块的垂直对齐。
    pub vertical_align: VerticalAlign,
    /// 可见性；hidden 仍占位。
    pub visibility: Visibility,
    /// 浮动方向。
    pub float: Float,
    /// 清除哪一侧的浮动。
    pub clear: Clear,
    /// 溢出裁剪。
    pub overflow: Overflow,
    /// 表格列宽策略；不继承。
    pub table_layout: TableLayout,
    /// 表格内边框合并策略；不继承。
    pub border_collapse: BorderCollapse,
    /// flex 主轴方向。
    pub flex_direction: FlexDirection,
    /// flex 是否换行。
    pub flex_wrap: FlexWrap,
    /// flex 增长因子。
    pub flex_grow: f32,
    /// flex 收缩因子。
    pub flex_shrink: f32,
    /// flex 基准尺寸。
    pub flex_basis: Length,
    /// 主轴对齐。
    pub justify_content: JustifyContent,
    /// 交叉轴对齐。
    pub align_items: AlignItems,
    /// 单个项目的交叉轴覆盖；初始值 `Auto`，不继承。
    pub align_self: AlignSelf,
    /// 项目之间的间隙。
    pub gap: f32,
    /// grid 显式列轨道；不继承。
    pub grid_template_columns: TrackList,
    /// grid 显式行轨道；不继承。
    pub grid_template_rows: TrackList,
    /// 网格项列方向显式放置；不继承。
    pub grid_column: GridPlacement,
    /// 网格项行方向显式放置；不继承。
    pub grid_row: GridPlacement,
}

impl Style {
    /// 各属性的初始值。
    pub const INITIAL: Style = Style {
        display: Display::Inline,
        color: Color::BLACK,
        background: Color::TRANSPARENT,
        font_size: 16.0,
        font_weight: 400,
        line_height: LineHeight::Normal,
        width: Length::Auto,
        height: Length::Auto,
        min_width: Length::Auto,
        max_width: Length::Auto,
        min_height: Length::Auto,
        max_height: Length::Auto,
        margin: Edges::all(Length::Px(0.0)),
        padding: Edges::all(Length::Px(0.0)),
        border_width: Edges::all(0.0),
        border_style: Edges::all(BorderStyle::None),
        border_color: Edges::all(Color::BLACK),
        box_sizing: BoxSizing::ContentBox,
        text_align: TextAlign::Start,
        white_space: WhiteSpace::Normal,
        position: Position::Static,
        insets: Edges::all(Length::Auto),
        z_index: 0,
        vertical_align: VerticalAlign::Baseline,
        visibility: Visibility::Visible,
        float: Float::None,
        clear: Clear::None,
        overflow: Overflow::Visible,
        table_layout: TableLayout::Fixed,
        border_collapse: BorderCollapse::Separate,
        flex_direction: FlexDirection::Row,
        flex_wrap: FlexWrap::Nowrap,
        flex_grow: 0.0,
        flex_shrink: 1.0,
        flex_basis: Length::Auto,
        justify_content: JustifyContent::Start,
        align_items: AlignItems::Stretch,
        align_self: AlignSelf::Auto,
        gap: 0.0,
        grid_template_columns: TrackList::EMPTY,
        grid_template_rows: TrackList::EMPTY,
        // Default::default() 非 const，INITIAL 是 const：用等价字面量（start/span 均 None）。
        grid_column: GridPlacement { start: None, span: None },
        grid_row: GridPlacement { start: None, span: None },
    };

    /// 新元素的起点：可继承属性取自父元素，其余为初始值。
    pub fn inherited(parent: Option<&Style>) -> Style {
        let mut s = Style::INITIAL;
        if let Some(p) = parent {
            s.color = p.color;
            s.font_size = p.font_size;
            s.font_weight = p.font_weight;
            s.line_height = p.line_height;
            s.text_align = p.text_align;
            s.white_space = p.white_space;
            s.visibility = p.visibility;
        }
        s
    }

    /// 是否生成盒子。
    pub fn is_rendered(&self) -> bool {
        self.display != Display::None
    }
}

impl fmt::Display for Style {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let display = match self.display {
            Display::Inline => "inline",
            Display::Block => "block",
            Display::InlineBlock => "inline-block",
            Display::Flex => "flex",
            Display::InlineFlex => "inline-flex",
            Display::None => "none",
            Display::Grid => "grid",
            Display::InlineGrid => "inline-grid",
        };
        let c = self.color;
        let b = self.background;
        write!(
            f,
            "{display}; color: #{:02x}{:02x}{:02x}; background: #{:02x}{:02x}{:02x}{:02x}; font-size: {:.1}px; font-weight: {}",
            (c.r * 255.0) as u32,
            (c.g * 255.0) as u32,
            (c.b * 255.0) as u32,
            (b.r * 255.0) as u32,
            (b.g * 255.0) as u32,
            (b.b * 255.0) as u32,
            (b.a * 255.0) as u32,
            self.font_size,
            self.font_weight
        )
    }
}

/// 每个节点（按下标）的计算样式；非元素节点为 `None`。
#[derive(Debug, Clone, Default)]
pub struct StyleTree {
    styles: Vec<Option<Style>>,
}

impl StyleTree {
    /// 元素的计算样式。
    pub fn get(&self, node: NodeId) -> Option<&Style> {
        self.styles.get(node.index()).and_then(|s| s.as_ref())
    }

    /// 节点实际使用的样式：元素用自身样式，文本节点用最近祖先元素的样式。
    pub fn effective(&self, dom: &Dom, node: NodeId) -> Option<&Style> {
        let mut cur = Some(node);
        while let Some(n) = cur {
            if let Some(s) = self.get(n) {
                return Some(s);
            }
            cur = dom.parent(n);
        }
        None
    }
}

// ---- 导出序列化（裁定 C-21：序列化器放在数据所在的 crate）----

/// 把 `f32` 转成 `f64` 最短往返字符串值，避免 `f32` 的十进制噪声。
fn json_float(value: f32) -> zl_json::Value {
    zl_json::Value::Float(f64::from(value))
}

/// 把长度写成 JSON：`auto` 为 `"auto"`，`px(v)` / `percent(v)` 为带标签的对象。
fn json_length(length: Length) -> zl_json::Value {
    use zl_json::Value;
    match length {
        Length::Auto => Value::String("auto".to_string()),
        Length::Px(value) => {
            let mut obj = Value::object();
            obj.insert("px", json_float(value));
            obj
        }
        Length::Percent(value) => {
            let mut obj = Value::object();
            obj.insert("percent", json_float(value));
            obj
        }
    }
}

/// 把四边值写成固定键序（top/right/bottom/left）的对象。
fn json_edges<T, F>(edges: &Edges<T>, mut convert: F) -> zl_json::Value
where
    F: FnMut(T) -> zl_json::Value,
    T: Copy,
{
    use zl_json::Value;
    let mut obj = Value::object();
    obj.insert("top", convert(edges.top));
    obj.insert("right", convert(edges.right));
    obj.insert("bottom", convert(edges.bottom));
    obj.insert("left", convert(edges.left));
    obj
}

/// 把颜色写成固定键序（r/g/b/a）的对象。
fn json_color(color: Color) -> zl_json::Value {
    use zl_json::Value;
    let mut obj = Value::object();
    obj.insert("r", json_float(color.r));
    obj.insert("g", json_float(color.g));
    obj.insert("b", json_float(color.b));
    obj.insert("a", json_float(color.a));
    obj
}

impl Style {
    /// 把计算样式导出为 `zl_json::Value`（键序固定，布局坐标用 `f32 → f64` 展开）。
    pub fn to_json(&self) -> zl_json::Value {
        use zl_json::Value;
        let mut out = Value::object();
        out.insert("display", Value::String(format!("{:?}", self.display)));
        out.insert("color", json_color(self.color));
        out.insert("background", json_color(self.background));
        out.insert("font_size", json_float(self.font_size));
        out.insert("font_weight", Value::Int(i64::from(self.font_weight)));
        out.insert(
            "line_height",
            match self.line_height {
                LineHeight::Normal => Value::String("normal".to_string()),
                LineHeight::Number(value) => {
                    let mut obj = Value::object();
                    obj.insert("number", json_float(value));
                    obj
                }
                LineHeight::Px(value) => {
                    let mut obj = Value::object();
                    obj.insert("px", json_float(value));
                    obj
                }
            },
        );
        out.insert("width", json_length(self.width));
        out.insert("height", json_length(self.height));
        out.insert("min_width", json_length(self.min_width));
        out.insert("max_width", json_length(self.max_width));
        out.insert("min_height", json_length(self.min_height));
        out.insert("max_height", json_length(self.max_height));
        out.insert("margin", json_edges(&self.margin, json_length));
        out.insert("padding", json_edges(&self.padding, json_length));
        out.insert("border_width", json_edges(&self.border_width, json_float));
        out.insert(
            "border_style",
            json_edges(&self.border_style, |style| Value::String(format!("{style:?}"))),
        );
        out.insert("border_color", json_edges(&self.border_color, json_color));
        out.insert("text_align", Value::String(format!("{:?}", self.text_align)));
        out.insert("white_space", Value::String(format!("{:?}", self.white_space)));
        out.insert("position", Value::String(format!("{:?}", self.position)));
        out.insert("insets", json_edges(&self.insets, json_length));
        out.insert("z_index", Value::Int(i64::from(self.z_index)));
        out.insert("vertical_align", Value::String(format!("{:?}", self.vertical_align)));
        out.insert("visibility", Value::String(format!("{:?}", self.visibility)));
        out.insert("float", Value::String(format!("{:?}", self.float)));
        out.insert("clear", Value::String(format!("{:?}", self.clear)));
        out.insert("overflow", Value::String(format!("{:?}", self.overflow)));
        out.insert("table_layout", Value::String(format!("{:?}", self.table_layout)));
        out.insert("border_collapse", Value::String(format!("{:?}", self.border_collapse)));
        out.insert("flex_direction", Value::String(format!("{:?}", self.flex_direction)));
        out.insert("flex_wrap", Value::String(format!("{:?}", self.flex_wrap)));
        out.insert("flex_grow", json_float(self.flex_grow));
        out.insert("flex_shrink", json_float(self.flex_shrink));
        out.insert("flex_basis", json_length(self.flex_basis));
        out.insert("justify_content", Value::String(format!("{:?}", self.justify_content)));
        out.insert("align_items", Value::String(format!("{:?}", self.align_items)));
        out.insert("align_self", Value::String(format!("{:?}", self.align_self)));
        out.insert("gap", json_float(self.gap));
        out
    }
}

impl StyleTree {
    /// 导出样式树为 `zl_json::Value`（按 `dom` 的节点下标顺序，非元素节点为 `null`）。
    ///
    /// `dom` 参数用于确定导出节点的数量与顺序；不导出任何全局可变状态，
    /// 因此冻结输入下两次导出逐字节相同。
    pub fn to_json(&self, dom: &Dom) -> zl_json::Value {
        use zl_json::Value;
        let mut out = Value::object();
        let mut entries = Vec::with_capacity(dom.len());
        for index in 0..dom.len() {
            let node = NodeId(index as u32);
            let style = self.styles.get(index).and_then(|slot| slot.as_ref());
            let mut entry = Value::object();
            entry.insert("node", Value::Int(index as i64));
            match style {
                Some(style) => entry.insert("style", style.to_json()),
                None => entry.insert("style", Value::Null),
            }
            // `node` 变量用于让 dom 参数参与遍历语义（保留以便未来输出节点 tag）。
            let _ = node;
            entries.push(entry);
        }
        out.insert("styles", Value::Array(entries));
        out
    }
}

/// 计算样式时需要的外部信息。
#[derive(Debug, Clone, Copy)]
pub(crate) struct Ctx {
    /// 元素自身的 font-size（用于 `em`）。
    pub font_size: f32,
    /// 父元素的 font-size（用于 font-size 自身的 `em`/`%`）。
    pub parent_font_size: f32,
    /// 父元素的 font-weight（用于 `bolder` / `lighter`）。
    pub parent_font_weight: u16,
    /// 根元素的 font-size（用于 `rem`）。
    pub root_font_size: f32,
    /// 视口宽度。
    pub viewport_w: f32,
    /// 视口高度。
    pub viewport_h: f32,
    /// 元素当前的 `color`（用于 `currentcolor`）。
    pub current_color: Color,
}

// ---------- 值解析 ----------

fn single(v: &[Value]) -> Option<&Value> {
    match v {
        [x] => Some(x),
        _ => None,
    }
}

pub(crate) fn px_length(x: &Value, em_basis: f32, percent_basis: f32, ctx: &Ctx) -> Option<f32> {
    Some(match x {
        Value::Number(n) => *n,
        Value::Dimension(n, Unit::Px) => *n,
        Value::Dimension(n, Unit::Em) => *n * em_basis,
        Value::Dimension(n, Unit::Rem) => *n * ctx.root_font_size,
        Value::Dimension(n, Unit::Percent) => *n * percent_basis / 100.0,
        Value::Dimension(n, Unit::Vw) => *n * ctx.viewport_w / 100.0,
        Value::Dimension(n, Unit::Vh) => *n * ctx.viewport_h / 100.0,
        Value::Dimension(n, Unit::Pt) => *n * 4.0 / 3.0,
        Value::Dimension(n, Unit::Pc) => *n * 16.0,
        Value::Dimension(n, Unit::Ch | Unit::Ex) => *n * em_basis * 0.5,
        _ => return None,
    })
}

fn length(x: &Value, em_basis: f32, ctx: &Ctx) -> Option<Length> {
    match x {
        Value::Dimension(n, Unit::Percent) => Some(Length::Percent(*n)),
        _ => px_length(x, em_basis, 0.0, ctx).map(Length::Px),
    }
}

fn is_keyword(x: &Value, word: &str) -> bool {
    matches!(x, Value::Ident(k) if k.eq_ignore_ascii_case(word))
}

fn p_length(v: &[Value], ctx: &Ctx) -> Option<Length> {
    let x = single(v)?;
    if is_keyword(x, "auto") || is_keyword(x, "none") {
        return Some(Length::Auto);
    }
    length(x, ctx.font_size, ctx)
}

fn p_font_size(v: &[Value], ctx: &Ctx) -> Option<f32> {
    let x = single(v)?;
    let size = match x {
        Value::Number(n) => *n,
        Value::Dimension(n, Unit::Px) => *n,
        Value::Dimension(n, Unit::Em) => *n * ctx.parent_font_size,
        Value::Dimension(n, Unit::Percent) => *n * ctx.parent_font_size / 100.0,
        Value::Dimension(n, Unit::Rem) => *n * ctx.root_font_size,
        Value::Dimension(n, Unit::Vw) => *n * ctx.viewport_w / 100.0,
        Value::Dimension(n, Unit::Vh) => *n * ctx.viewport_h / 100.0,
        Value::Dimension(n, Unit::Pt) => *n * 4.0 / 3.0,
        Value::Dimension(n, Unit::Pc) => *n * 16.0,
        Value::Dimension(n, Unit::Ch | Unit::Ex) => *n * ctx.parent_font_size * 0.5,
        Value::Ident(k) => {
            let base = ctx.root_font_size;
            match k.to_ascii_lowercase().as_str() {
                "xx-small" => base * 0.6,
                "x-small" => base * 0.75,
                "small" => base * 0.89,
                "medium" => base,
                "large" => base * 1.2,
                "x-large" => base * 1.5,
                "xx-large" => base * 2.0,
                "xxx-large" => base * 3.0,
                "smaller" => ctx.parent_font_size * 0.83,
                "larger" => ctx.parent_font_size * 1.2,
                _ => return None,
            }
        }
        _ => return None,
    };
    Some(size.max(0.0))
}

fn p_line_height(v: &[Value], ctx: &Ctx) -> Option<LineHeight> {
    let x = single(v)?;
    match x {
        Value::Number(n) => Some(LineHeight::Number(n.max(0.0))),
        // 行高的百分比相对元素自身的 font-size
        Value::Dimension(..) => px_length(x, ctx.font_size, ctx.font_size, ctx).map(|px| LineHeight::Px(px.max(0.0))),
        _ if is_keyword(x, "normal") => Some(LineHeight::Normal),
        _ => None,
    }
}

fn p_color(v: &[Value], ctx: &Ctx) -> Option<Color> {
    p_color_single(single(v)?, ctx)
}

fn p_color_single(x: &Value, ctx: &Ctx) -> Option<Color> {
    if is_keyword(x, "currentcolor") {
        return Some(ctx.current_color);
    }
    color_from_value(x)
}

fn p_margin_single(x: &Value, ctx: &Ctx) -> Option<Length> {
    if is_keyword(x, "auto") {
        return Some(Length::Auto);
    }
    length(x, ctx.font_size, ctx)
}

fn p_padding_single(x: &Value, ctx: &Ctx) -> Option<Length> {
    match length(x, ctx.font_size, ctx)? {
        Length::Px(px) => Some(Length::Px(px.max(0.0))),
        Length::Percent(p) => Some(Length::Percent(p.max(0.0))),
        Length::Auto => None,
    }
}

fn p_border_width_single(x: &Value, ctx: &Ctx) -> Option<f32> {
    if is_keyword(x, "thin") {
        return Some(1.0);
    }
    if is_keyword(x, "medium") {
        return Some(3.0);
    }
    if is_keyword(x, "thick") {
        return Some(5.0);
    }
    px_length(x, ctx.font_size, 0.0, ctx).map(|px| px.max(0.0))
}

fn p_border_style_single(x: &Value) -> Option<BorderStyle> {
    let Value::Ident(k) = x else { return None };
    Some(match k.to_ascii_lowercase().as_str() {
        "none" | "hidden" => BorderStyle::None,
        "solid" | "double" | "groove" | "ridge" | "inset" | "outset" => BorderStyle::Solid,
        "dashed" => BorderStyle::Dashed,
        "dotted" => BorderStyle::Dotted,
        _ => return None,
    })
}

fn p_display(v: &[Value], _ctx: &Ctx) -> Option<Display> {
    let x = single(v)?;
    Some(match x {
        _ if is_keyword(x, "inline") => Display::Inline,
        // O-1/D-153：grid、inline-grid 独立映射到新变体；其余关键字臂逐字保留。
        _ if is_keyword(x, "block") || is_keyword(x, "flow-root") => Display::Block,
        _ if is_keyword(x, "grid") => Display::Grid,
        _ if is_keyword(x, "flex") => Display::Flex,
        _ if is_keyword(x, "inline-flex") => Display::InlineFlex,
        // 表格布局尚未实现，先按块级排列
        _ if is_keyword(x, "list-item") || is_keyword(x, "table") || is_keyword(x, "table-caption") || is_keyword(x, "table-column-group") => Display::Block,
        _ if is_keyword(x, "inline-block") || is_keyword(x, "table-cell") => Display::InlineBlock,
        _ if is_keyword(x, "inline-grid") => Display::InlineGrid,
        _ if is_keyword(x, "none") => Display::None,
        _ => return None,
    })
}

/// 解析单条显式轨道：`auto` / `<length>`（px/%/em…，走既有 px_length 口径）/ `<number>fr`。
/// `fr` 来自 `Value::Dimension(n, Unit::Other("fr"))`；非有限或 ≤0 ⇒ None（整条忽略）。
fn p_track_size(x: &Value, ctx: &Ctx) -> Option<TrackSize> {
    if is_keyword(x, "auto") {
        return Some(TrackSize::Auto);
    }
    match x {
        // fr：走词法器既有 Unit::Other("fr")，单位名已小写化；权重须有限且 >0。
        Value::Dimension(n, Unit::Other(unit)) if unit.eq_ignore_ascii_case("fr") => {
            if n.is_finite() && *n > 0.0 {
                Some(TrackSize::Fr(*n))
            } else {
                None
            }
        }
        // 百分数：解析期仅存数值（求解期相对网格内容宽换算，见设计 §7.2）。
        Value::Dimension(n, Unit::Percent) => {
            if n.is_finite() && *n >= 0.0 {
                Some(TrackSize::Percent(*n))
            } else {
                None
            }
        }
        // 其它长度/数字（px/em/rem/vw…）：走既有 px_length 口径，钳到 ≥0。
        Value::Number(_) | Value::Dimension(..) => {
            let px = px_length(x, ctx.font_size, 0.0, ctx)?;
            if px.is_finite() {
                Some(TrackSize::Px(px.max(0.0)))
            } else {
                None
            }
        }
        _ => None,
    }
}

/// 解析显式轨道列表（`grid-template-columns` / `grid-template-rows`）。
/// 超过 8 条或任一 token 非法 ⇒ 整条返回 None（保留旧值/默认，C1）。
fn p_track_list(v: &[Value], ctx: &Ctx) -> Option<TrackList> {
    if v.is_empty() || v.len() > 8 {
        return None;
    }
    let mut slots = [TrackSize::Auto; 8];
    for (i, x) in v.iter().enumerate() {
        slots[i] = p_track_size(x, ctx)?;
    }
    Some(TrackList { len: v.len(), slots })
}

/// 从单个 Value 读取 1 基正整数（起始线或 span 计数）；0、负数、非整数、非有限 ⇒ None。
fn p_grid_line_number(x: &Value) -> Option<i16> {
    match x {
        Value::Number(n) if n.is_finite() && *n >= 1.0 && n.fract() == 0.0 && *n <= f32::from(i16::MAX) => Some(*n as i16),
        _ => None,
    }
}

/// 解析 `grid-column` / `grid-row` 的一段：`起始线` 或 `span n`（各 1~2 个 token）。
fn p_placement_part(v: &[Value]) -> Option<GridPlacement> {
    match v {
        [x] => p_grid_line_number(x).map(|start| GridPlacement { start: Some(start), span: None }),
        [word, count] if is_keyword(word, "span") => {
            let n = p_grid_line_number(count)?;
            u16::try_from(n).ok().map(|span| GridPlacement { start: None, span: Some(span) })
        }
        _ => None,
    }
}

/// 解析 `grid-column` / `grid-row`：`起始` / `span n` / `起始 / span n`（Delim('/')）。
/// P0 只接受「起始 + span n」；纯「起始 / 起始」（终止线）归 P1 ⇒ None（整条忽略）。
fn p_grid_placement(v: &[Value], _ctx: &Ctx) -> Option<GridPlacement> {
    if v.is_empty() {
        return None;
    }
    let slashes = v.iter().filter(|x| matches!(x, Value::Delim('/'))).count();
    if slashes == 0 {
        return p_placement_part(v);
    }
    if slashes != 1 {
        return None;
    }
    let slash = v.iter().position(|x| matches!(x, Value::Delim('/')))?;
    let lhs = p_placement_part(&v[..slash])?;
    let rhs = p_placement_part(&v[slash + 1..])?;
    if lhs.start.is_some() && rhs.span.is_some() {
        return Some(GridPlacement { start: lhs.start, span: rhs.span });
    }
    if lhs.span.is_some() && rhs.start.is_some() {
        return Some(GridPlacement { start: rhs.start, span: lhs.span });
    }
    None
}

/// 解析 `table-layout`：`auto` → Auto；`fixed` 与非法值 → None（沿用 INITIAL 的 Fixed）。
fn p_table_layout(v: &[Value], _ctx: &Ctx) -> Option<TableLayout> {
    let x = single(v)?;
    if is_keyword(x, "auto") {
        Some(TableLayout::Auto)
    } else if is_keyword(x, "fixed") {
        Some(TableLayout::Fixed)
    } else {
        None
    }
}

/// 解析 `border-collapse`：`collapse` → Collapse；`separate` 与非法值 → None（沿用 INITIAL 的 Separate）。
fn p_border_collapse(v: &[Value], _ctx: &Ctx) -> Option<BorderCollapse> {
    let x = single(v)?;
    if is_keyword(x, "collapse") {
        Some(BorderCollapse::Collapse)
    } else if is_keyword(x, "separate") {
        Some(BorderCollapse::Separate)
    } else {
        None
    }
}

/// 解析 `box-sizing`：只认 `border-box`，其它值沿用默认 `content-box`。
fn p_box_sizing(v: &[Value], _ctx: &Ctx) -> Option<BoxSizing> {
    let x = single(v)?;
    if is_keyword(x, "border-box") {
        Some(BoxSizing::BorderBox)
    } else if is_keyword(x, "content-box") {
        Some(BoxSizing::ContentBox)
    } else {
        None
    }
}

fn p_text_align(v: &[Value], _ctx: &Ctx) -> Option<TextAlign> {
    let x = single(v)?;
    Some(match x {
        _ if is_keyword(x, "left") || is_keyword(x, "start") => TextAlign::Start,
        _ if is_keyword(x, "center") => TextAlign::Center,
        _ if is_keyword(x, "right") || is_keyword(x, "end") => TextAlign::End,
        // justify 尚未实现，按左对齐处理
        _ if is_keyword(x, "justify") => TextAlign::Start,
        _ => return None,
    })
}

fn p_white_space(v: &[Value], _ctx: &Ctx) -> Option<WhiteSpace> {
    let x = single(v)?;
    Some(match x {
        _ if is_keyword(x, "normal") => WhiteSpace::Normal,
        _ if is_keyword(x, "nowrap") => WhiteSpace::NoWrap,
        _ if is_keyword(x, "pre") => WhiteSpace::Pre,
        _ if is_keyword(x, "pre-wrap") => WhiteSpace::PreWrap,
        _ if is_keyword(x, "pre-line") => WhiteSpace::PreLine,
        _ => return None,
    })
}

/// 1~4 个值展开为四边：`[t]` `[v h]` `[t h b]` `[t r b l]`。
fn edges<T: Copy>(v: &[Value], mut one: impl FnMut(&Value) -> Option<T>) -> Option<Edges<T>> {
    let values: Vec<T> = v.iter().filter(|x| !matches!(x, Value::Delim(_))).map(&mut one).collect::<Option<_>>()?;
    let (t, r, b, l) = match values.as_slice() {
        [a] => (*a, *a, *a, *a),
        [v, h] => (*v, *h, *v, *h),
        [t, h, b] => (*t, *h, *b, *h),
        [t, r, b, l] => (*t, *r, *b, *l),
        _ => return None,
    };
    Some(Edges::new(t, r, b, l))
}

fn p_margin(v: &[Value], ctx: &Ctx) -> Option<Edges<Length>> {
    edges(v, |x| p_margin_single(x, ctx))
}

fn p_padding(v: &[Value], ctx: &Ctx) -> Option<Edges<Length>> {
    edges(v, |x| p_padding_single(x, ctx))
}

fn p_border_width(v: &[Value], ctx: &Ctx) -> Option<Edges<f32>> {
    edges(v, |x| p_border_width_single(x, ctx))
}

fn p_border_style(v: &[Value], _ctx: &Ctx) -> Option<Edges<BorderStyle>> {
    edges(v, p_border_style_single)
}

fn p_border_color(v: &[Value], ctx: &Ctx) -> Option<Edges<Color>> {
    edges(v, |x| p_color_single(x, ctx))
}

/// `border: <width>? <style>? <color>?`，三者都补齐默认值。
// 三个槽位类型各不相同，逐个 if-let 比强行套 `?` 更清楚
#[allow(clippy::question_mark)]
fn p_border(v: &[Value], ctx: &Ctx) -> Option<(Edges<f32>, Edges<BorderStyle>, Edges<Color>)> {
    let mut width: Option<f32> = None;
    let mut style: Option<BorderStyle> = None;
    let mut color: Option<Color> = None;
    for x in v {
        if let Some(w) = p_border_width_single(x, ctx) {
            if width.replace(w).is_some() {
                return None;
            }
        } else if let Some(s) = p_border_style_single(x) {
            if style.replace(s).is_some() {
                return None;
            }
        } else if let Some(c) = p_color_single(x, ctx) {
            if color.replace(c).is_some() {
                return None;
            }
        } else {
            return None;
        }
    }
    Some((Edges::all(width.unwrap_or(3.0)), Edges::all(style.unwrap_or(BorderStyle::None)), Edges::all(color.unwrap_or(ctx.current_color))))
}

/// `font: [weight] [style] <size>[/<line-height>] [family]`
/// `font-weight`：数字 1..=1000，或 `normal` / `bold` / `bolder` / `lighter`（相对父元素）。
fn p_font_weight(v: &[Value], ctx: &Ctx) -> Option<u16> {
    let [x] = v else { return None };
    match x {
        Value::Number(n) => (1.0..=1000.0).contains(n).then(|| n.round() as u16),
        Value::Ident(k) => match k.to_ascii_lowercase().as_str() {
            "normal" => Some(400),
            "bold" => Some(700),
            // CSS Fonts 4 §4.2 的相对字重表
            "bolder" => Some(match ctx.parent_font_weight {
                100..=349 => 400,
                350..=549 => 700,
                550..=899 => 900,
                _ => 950,
            }),
            "lighter" => Some(match ctx.parent_font_weight {
                100..=549 => 100,
                550..=699 => 400,
                700..=899 => 700,
                _ => 950,
            }),
            _ => None,
        },
        _ => None,
    }
}

/// `font` 简写：可选的字重关键字 + 字号 + 可选的行高。
fn p_font(v: &[Value], ctx: &Ctx) -> Option<(f32, u16, LineHeight)> {
    let mut i = 0;
    let mut weight = None;
    while i < v.len() {
        // 字号之前允许出现 normal / bold / 数字字重
        if i + 1 < v.len() && weight.is_none() {
            if let Some(w) = p_font_weight(&v[i..i + 1], ctx) {
                weight = Some(w);
                i += 1;
                continue;
            }
        }
        if let Some(size) = p_font_size(&v[i..i + 1], ctx) {
            let mut line_height = LineHeight::Normal;
            if v.get(i + 1) == Some(&Value::Delim('/')) {
                match v.get(i + 2) {
                    Some(Value::Number(n)) => line_height = LineHeight::Number(n.max(0.0)),
                    Some(x) if is_keyword(x, "normal") => {}
                    Some(x @ Value::Dimension(..)) => line_height = LineHeight::Px(px_length(x, size, size, ctx)?.max(0.0)),
                    _ => return None,
                }
            }
            return Some((size, weight.unwrap_or(Style::INITIAL.font_weight), line_height));
        }
        i += 1;
    }
    None
}

// ---------- 属性表 ----------

macro_rules! longhands {
    ($(($name:literal, $inherited:expr, $field:ident, $parse:path));* $(;)?) => {
        /// 属性是否可继承。
        pub fn is_inherited(name: &str) -> bool {
            match name { $($name => $inherited,)* _ => false }
        }

        fn copy_field(dst: &mut Style, src: &Style, name: &str) -> bool {
            match name { $($name => { dst.$field = src.$field; true })* _ => false }
        }

        fn apply_field(dst: &mut Style, name: &str, v: &[Value], ctx: &Ctx) -> bool {
            match name { $($name => { if let Some(x) = $parse(v, ctx) { dst.$field = x; } true })* _ => false }
        }
    };
}

longhands! {
    ("display", false, display, p_display);
    ("color", true, color, p_color);
    ("background-color", false, background, p_color);
    ("font-size", true, font_size, p_font_size);
    ("font-weight", true, font_weight, p_font_weight);
    ("line-height", true, line_height, p_line_height);
    ("width", false, width, p_length);
    ("height", false, height, p_length);
    ("min-width", false, min_width, p_length);
    ("max-width", false, max_width, p_length);
    ("min-height", false, min_height, p_length);
    ("max-height", false, max_height, p_length);
    ("margin", false, margin, p_margin);
    ("padding", false, padding, p_padding);
    ("border-width", false, border_width, p_border_width);
    ("border-style", false, border_style, p_border_style);
    ("border-color", false, border_color, p_border_color);
    ("box-sizing", false, box_sizing, p_box_sizing);
    ("text-align", true, text_align, p_text_align);
    ("white-space", true, white_space, p_white_space);
    ("position", false, position, p_position);
    ("z-index", false, z_index, p_z_index);
    ("vertical-align", false, vertical_align, p_vertical_align);
    ("visibility", true, visibility, p_visibility);
    ("float", false, float, p_float);
    ("clear", false, clear, p_clear);
    ("overflow", false, overflow, p_overflow);
    ("table-layout", false, table_layout, p_table_layout);
    ("border-collapse", false, border_collapse, p_border_collapse);
    ("flex-direction", false, flex_direction, p_flex_direction);
    ("flex-wrap", false, flex_wrap, p_flex_wrap);
    ("flex-grow", false, flex_grow, p_flex_factor);
    ("flex-shrink", false, flex_shrink, p_flex_factor);
    ("flex-basis", false, flex_basis, p_flex_basis);
    ("justify-content", false, justify_content, p_justify_content);
    ("align-items", false, align_items, p_align_items);
    ("align-self", false, align_self, p_align_self);
    ("gap", false, gap, p_gap);
    ("row-gap", false, gap, p_gap);
    ("column-gap", false, gap, p_gap);
    // O-1/D-151：四个 grid 属性登记为不继承；与 compute_one 三遍层叠共用。
    ("grid-template-columns", false, grid_template_columns, p_track_list);
    ("grid-template-rows", false, grid_template_rows, p_track_list);
    ("grid-column", false, grid_column, p_grid_placement);
    ("grid-row", false, grid_row, p_grid_placement);
}

fn get4<T: Copy>(e: &Edges<T>, i: usize) -> T {
    [e.top, e.right, e.bottom, e.left][i]
}

fn set4<T>(e: &mut Edges<T>, i: usize, v: T) {
    *match i {
        0 => &mut e.top,
        1 => &mut e.right,
        2 => &mut e.bottom,
        _ => &mut e.left,
    } = v;
}

fn parse_side(name: &str) -> Option<usize> {
    Some(match name {
        "top" => 0,
        "right" => 1,
        "bottom" => 2,
        "left" => 3,
        _ => return None,
    })
}

/// 解析 `top` / `top-width` 等边名后缀，返回 (边下标, 属性类别)。
fn parse_border_side(rest: &str) -> Option<(usize, &'static str)> {
    let what = rest.strip_suffix("-width").map(|_| "width").or(rest.strip_suffix("-style").map(|_| "style")).or(rest.strip_suffix("-color").map(|_| "color"));
    let (what, side_name) = match what {
        Some(w) => (w, &rest[..rest.len() - w.len() - 1]),
        None => ("all", rest),
    };
    Some((parse_side(side_name)?, what))
}

/// 简写属性展开成的长属性。
fn shorthand_longhands(name: &str) -> Option<&'static [&'static str]> {
    Some(match name {
        "margin" => &["margin-top", "margin-right", "margin-bottom", "margin-left"],
        "padding" => &["padding-top", "padding-right", "padding-bottom", "padding-left"],
        "background" => &["background-color"],
        "font" => &["font-size", "line-height"],
        "inset" => &["top", "right", "bottom", "left"],
        "flex" => &["flex-grow", "flex-shrink", "flex-basis"],
        "flex-flow" => &["flex-direction", "flex-wrap"],
        "border" => &[
            "border-top-width", "border-top-style", "border-top-color",
            "border-right-width", "border-right-style", "border-right-color",
            "border-bottom-width", "border-bottom-style", "border-bottom-color",
            "border-left-width", "border-left-style", "border-left-color",
        ],
        "border-width" => &["border-top-width", "border-right-width", "border-bottom-width", "border-left-width"],
        "border-style" => &["border-top-style", "border-right-style", "border-bottom-style", "border-left-style"],
        "border-color" => &["border-top-color", "border-right-color", "border-bottom-color", "border-left-color"],
        "border-top" => &["border-top-width", "border-top-style", "border-top-color"],
        "border-right" => &["border-right-width", "border-right-style", "border-right-color"],
        "border-bottom" => &["border-bottom-width", "border-bottom-style", "border-bottom-color"],
        "border-left" => &["border-left-width", "border-left-style", "border-left-color"],
        _ => return None,
    })
}

/// 把 `src` 上的某个长属性复制到 `dst`（用于 inherit / initial）。
fn copy_longhand(dst: &mut Style, src: &Style, name: &str) -> bool {
    if copy_field(dst, src, name) {
        return true;
    }
    if let Some(side) = parse_side(name) {
        set4(&mut dst.insets, side, get4(&src.insets, side));
        return true;
    }
    if let Some(side) = name.strip_prefix("margin-").and_then(parse_side) {
        set4(&mut dst.margin, side, get4(&src.margin, side));
        return true;
    }
    if let Some(side) = name.strip_prefix("padding-").and_then(parse_side) {
        set4(&mut dst.padding, side, get4(&src.padding, side));
        return true;
    }
    if let Some((side, what)) = name.strip_prefix("border-").and_then(parse_border_side) {
        match what {
            "width" => set4(&mut dst.border_width, side, get4(&src.border_width, side)),
            "style" => set4(&mut dst.border_style, side, get4(&src.border_style, side)),
            _ => set4(&mut dst.border_color, side, get4(&src.border_color, side)),
        }
        return true;
    }
    false
}

fn set<T>(slot: &mut T, value: Option<T>) {
    if let Some(v) = value {
        *slot = v;
    }
}

/// 应用 `margin-*` / `padding-*` / `border-*` 单边长属性。
fn apply_side(dst: &mut Style, name: &str, v: &[Value], ctx: &Ctx) -> bool {
    if let Some(side) = parse_side(name) {
        if let Some(l) = crate::position::p_inset(v, ctx) {
            set4(&mut dst.insets, side, l);
        }
        return true;
    }
    if let Some(side) = name.strip_prefix("margin-").and_then(parse_side) {
        if let [x] = v {
            if let Some(l) = p_margin_single(x, ctx) {
                set4(&mut dst.margin, side, l);
            }
        }
        return true;
    }
    if let Some(side) = name.strip_prefix("padding-").and_then(parse_side) {
        if let [x] = v {
            if let Some(l) = p_padding_single(x, ctx) {
                set4(&mut dst.padding, side, l);
            }
        }
        return true;
    }
    if let Some((side, what)) = name.strip_prefix("border-").and_then(parse_border_side) {
        match what {
            "all" => {
                if let Some((w, s, c)) = p_border(v, ctx) {
                    set4(&mut dst.border_width, side, w.top);
                    set4(&mut dst.border_style, side, s.top);
                    set4(&mut dst.border_color, side, c.top);
                }
            }
            "width" => {
                if let [x] = v {
                    if let Some(w) = p_border_width_single(x, ctx) {
                        set4(&mut dst.border_width, side, w);
                    }
                }
            }
            "style" => {
                if let [x] = v {
                    if let Some(s) = p_border_style_single(x) {
                        set4(&mut dst.border_style, side, s);
                    }
                }
            }
            _ => {
                if let [x] = v {
                    if let Some(c) = p_color_single(x, ctx) {
                        set4(&mut dst.border_color, side, c);
                    }
                }
            }
        }
        return true;
    }
    false
}

/// 应用简写属性；返回 `false` 表示这不是简写属性。
fn apply_shorthand(dst: &mut Style, name: &str, v: &[Value], ctx: &Ctx) -> bool {
    match name {
        "margin" => set(&mut dst.margin, p_margin(v, ctx)),
        "padding" => set(&mut dst.padding, p_padding(v, ctx)),
        "border" => {
            if let Some((w, s, c)) = p_border(v, ctx) {
                dst.border_width = w;
                dst.border_style = s;
                dst.border_color = c;
            }
        }
        "background" => {
            // 取值里能解析为颜色的那一个；`none` / 图片都视为没有背景色
            match v.iter().find_map(|x| p_color_single(x, ctx)) {
                Some(c) => dst.background = c,
                None if v.iter().any(|x| is_keyword(x, "none") || is_keyword(x, "transparent")) => dst.background = Color::TRANSPARENT,
                _ => {}
            }
        }
        "font" => {
            if let Some((size, weight, line_height)) = p_font(v, ctx) {
                dst.font_size = size;
                dst.font_weight = weight;
                dst.line_height = line_height;
            }
        }
        "inset" => set(&mut dst.insets, p_insets(v, ctx)),
        "flex" => {
            if let Some((grow, shrink, basis)) = p_flex(v, ctx) {
                dst.flex_grow = grow;
                dst.flex_shrink = shrink;
                dst.flex_basis = basis;
            }
        }
        "flex-flow" => {
            for x in v {
                let one = std::slice::from_ref(x);
                if let Some(d) = p_flex_direction(one, ctx) {
                    dst.flex_direction = d;
                } else if let Some(w) = p_flex_wrap(one, ctx) {
                    dst.flex_wrap = w;
                }
            }
        }
        _ => return apply_side(dst, name, v, ctx),
    }
    true
}

/// 应用一条声明到计算样式上（按层叠顺序依次调用，后应用的覆盖先应用的）。
fn apply_declaration(dst: &mut Style, parent: Option<&Style>, decl: &Declaration, ctx: &Ctx) {
    let name = decl.property.as_str();

    // 全局关键字：inherit / initial / unset / revert
    if let [Value::Ident(keyword)] = decl.value.as_slice() {
        let reset = match keyword.to_ascii_lowercase().as_str() {
            "inherit" => Some(true),
            "initial" => Some(false),
            "unset" | "revert" | "revert-layer" => Some(is_inherited(name)),
            _ => None,
        };
        if let Some(inherit) = reset {
            let initial = Style::INITIAL;
            let src: &Style = if inherit { parent.unwrap_or(&initial) } else { &initial };
            match shorthand_longhands(name) {
                Some(longhands) => {
                    for l in longhands {
                        copy_longhand(dst, src, l);
                    }
                }
                None => {
                    copy_longhand(dst, src, name);
                }
            }
            return;
        }
    }

    if !apply_shorthand(dst, name, &decl.value, ctx) {
        apply_field(dst, name, &decl.value, ctx);
    }
}

// ---------- 层叠 ----------

#[derive(Clone, Copy)]
struct Candidate<'a> {
    priority: u8,
    specificity: Specificity,
    order: u32,
    decl: &'a Declaration,
}

/// 单节点的完整层叠计算：全量与增量共用，杜绝两套算法漂移。
///
/// 保持三遍顺序（font-size → color → 其余）、`Ctx` 组装与边框宽度归零。
fn compute_one(
    dom: &Dom,
    node: NodeId,
    parent: Option<&Style>,
    rules: &[&Rule],
    root_font_size: f32,
    viewport_w: f32,
    viewport_h: f32,
) -> Style {
    let Some(el) = dom.element(node) else { return Style::inherited(parent) };
    let mut style = Style::inherited(parent);

    let mut candidates: Vec<Candidate<'_>> = Vec::new();
    for (order, rule) in rules.iter().enumerate() {
        let mut best: Option<Specificity> = None;
        for sel in &rule.selectors {
            if sel.matches(dom, node) {
                let s = sel.specificity();
                best = Some(best.map_or(s, |b| b.max(s)));
            }
        }
        if let Some(specificity) = best {
            for decl in &rule.declarations {
                candidates.push(Candidate { priority: u8::from(decl.important) * 2, specificity, order: order as u32, decl });
            }
        }
    }
    let inline_decls;
    if let Some(inline) = el.attr("style") {
        inline_decls = parse_inline_declarations(inline);
        for decl in &inline_decls {
            candidates.push(Candidate { priority: 1 + u8::from(decl.important) * 2, specificity: Specificity::INLINE, order: u32::MAX, decl });
        }
    }
    candidates.sort_by_key(|c| (c.priority, c.specificity, c.order));

    let mut ctx = Ctx {
        font_size: style.font_size,
        parent_font_size: style.font_size,
        parent_font_weight: style.font_weight,
        root_font_size,
        viewport_w,
        viewport_h,
        current_color: style.color,
    };

    // 第一遍只算 font-size：其它属性里的 em 依赖它
    for c in &candidates {
        if matches!(c.decl.property.as_str(), "font-size" | "font") {
            apply_declaration(&mut style, parent, c.decl, &ctx);
        }
    }
    // 第二遍算 color：border-color 等的 currentcolor 依赖它
    for c in &candidates {
        if c.decl.property == "color" {
            apply_declaration(&mut style, parent, c.decl, &ctx);
        }
    }
    ctx.font_size = style.font_size;
    ctx.current_color = style.color;
    for c in &candidates {
        if !matches!(c.decl.property.as_str(), "font-size" | "font" | "color") {
            apply_declaration(&mut style, parent, c.decl, &ctx);
        }
    }

    // 边框样式为 none 时，宽度恒为 0
    if style.border_style.top == BorderStyle::None {
        style.border_width.top = 0.0;
    }
    if style.border_style.right == BorderStyle::None {
        style.border_width.right = 0.0;
    }
    if style.border_style.bottom == BorderStyle::None {
        style.border_width.bottom = 0.0;
    }
    if style.border_style.left == BorderStyle::None {
        style.border_width.left = 0.0;
    }
    style
}

/// 对整棵 DOM 做样式计算。
///
/// 层叠顺序见 [`compute_one`]；先序遍历保证父元素先于子元素完成计算。
pub fn compute_styles(dom: &Dom, author: &[Stylesheet], viewport_w: f32, viewport_h: f32) -> StyleTree {
    // UA 样式表排在所有作者样式之前；`ua` 必须留在作用域内，`rules` 借它。
    let ua = crate::ua::ua_stylesheet();
    let form = crate::ua::form_stylesheet();
    let mut rules: Vec<&Rule> = ua.rules.iter().collect();
    rules.extend(form.rules.iter());
    for sheet in author {
        rules.extend(sheet.rules.iter());
    }
    let mut styles: Vec<Option<Style>> = vec![None; dom.len()];
    let mut root_font_size = Style::INITIAL.font_size;

    for node in dom.descendants(dom.document()) {
        if dom.element(node).is_none() {
            continue;
        }
        let parent: Option<Style> = dom.parent(node).and_then(|p| styles[p.index()]);
        let style = compute_one(dom, node, parent.as_ref(), &rules, root_font_size, viewport_w, viewport_h);
        if parent.is_none() {
            root_font_size = style.font_size;
        }
        styles[node.index()] = Some(style);
    }
    StyleTree { styles }
}

/// 增量样式：只重算 `dirty.roots` 的子树，其余槽位从 `prev` 原样复制。
///
/// `author` 与视口是层叠的必要输入，不能省略。祖先选择器与继承的影响通过「把脏节点
/// 作为子树根、重算其全部后代」覆盖；脱离新树文档的槽位一律写 `None`。
pub fn compute_styles_dirty(
    dom: &Dom,
    prev: &StyleTree,
    dirty: &DirtySet,
    author: &[Stylesheet],
    viewport_w: f32,
    viewport_h: f32,
) -> StyleTree {
    // 视口、样式表集合、根元素与跨世系变化由调用方折成 `dirty.all`。
    if dirty.all || prev.styles.len() > dom.len() {
        return compute_styles(dom, author, viewport_w, viewport_h);
    }
    let ua = crate::ua::ua_stylesheet();
    let form = crate::ua::form_stylesheet();
    let mut rules: Vec<&Rule> = ua.rules.iter().collect();
    rules.extend(form.rules.iter());
    for sheet in author {
        rules.extend(sheet.rules.iter());
    }
    let mut styles: Vec<Option<Style>> = vec![None; dom.len()];
    for (i, slot) in styles.iter_mut().enumerate().take(prev.styles.len()) {
        *slot = prev.styles[i];
    }
    // 旧树里挂接、新树里已摘链的槽位不能沿用旧样式（全量计算会给它们 None）。
    let attached: Vec<bool> = {
        let mut flags = vec![false; dom.len()];
        for node in dom.descendants(dom.document()) {
            flags[node.index()] = true;
        }
        flags
    };
    for (i, flag) in attached.iter().enumerate() {
        if !flag {
            styles[i] = None;
        }
    }

    let mut root_font_size = Style::INITIAL.font_size;
    for node in dom.descendants(dom.document()) {
        if dom.element(node).is_none() {
            continue;
        }
        let parent: Option<Style> = dom.parent(node).and_then(|p| styles[p.index()]);
        let root_element = parent.is_none();
        // 根元素变脏会影响 rem 与整棵树的继承起点：直接降级。
        if root_element && dirty.covers(dom, node) {
            return compute_styles(dom, author, viewport_w, viewport_h);
        }
        let style = if dirty.covers(dom, node) || styles[node.index()].is_none() {
            compute_one(dom, node, parent.as_ref(), &rules, root_font_size, viewport_w, viewport_h)
        } else {
            // 未被标脏的祖先，其自身属性、祖先链、规则集与视口均未变，沿用旧值安全。
            styles[node.index()].expect("已在上面的条件里排除 None")
        };
        if root_element {
            root_font_size = style.font_size;
        }
        styles[node.index()] = Some(style);
    }
    StyleTree { styles }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse_stylesheet;
    use zl_dom::NodeKind;
    use zl_html::parse;

    /// 解析 HTML + CSS，返回文档里第一个 `.target` 元素的计算样式。
    fn style_of(html: &str, css: &str) -> Style {
        let dom = parse(html.as_bytes());
        let sheet = parse_stylesheet(css);
        let tree = compute_styles(&dom, std::slice::from_ref(&sheet), 800.0, 600.0);
        dom.descendants(dom.document())
            .find(|&n| dom.element(n).is_some_and(|e| e.has_class("target")))
            .and_then(|n| tree.get(n).copied())
            .expect("no .target element")
    }

    #[test]
    fn font_weight_parsing_inheritance_and_shorthand() {
        assert_eq!(style_of("<p class='target'>x</p>", "").font_weight, 400, "初始值 400");
        assert_eq!(style_of("<p class='target'>x</p>", ".target { font-weight: bold }").font_weight, 700);
        assert_eq!(style_of("<p class='target'>x</p>", ".target { font-weight: 300 }").font_weight, 300);
        assert_eq!(style_of("<p class='target'>x</p>", ".target { font-weight: 0 }").font_weight, 400, "超出 1..1000 的值不合法");
        assert_eq!(style_of("<p class='target'>x</p>", ".target { font: bold 20px/1.4 serif }").font_weight, 700, "font 简写带字重");
        assert_eq!(style_of("<p class='target'>x</p>", ".target { font: 20px serif }").font_weight, 400, "font 简写缺省字重为 normal");
        // 可继承；bolder/lighter 相对父元素
        let dom = parse(b"<div style='font-weight: 300'><p class='target'>x</p><p class='target' style='font-weight: bolder'>y</p></div>");
        let sheet = parse_stylesheet(".target { font-weight: inherit }");
        let tree = compute_styles(&dom, std::slice::from_ref(&sheet), 800.0, 600.0);
        let weights: Vec<u16> = dom.descendants(dom.document()).filter_map(|n| tree.get(n).map(|s| s.font_weight)).collect();
        assert_eq!(weights, [300, 300, 400], "bolder 相对 300 是 400：{weights:?}");
        assert_eq!(style_of("<p class='target'>x</p>", ".target { font-weight: LIGHTER }").font_weight, 100);
        assert!(!is_inherited("font-size") || is_inherited("font-weight"));
    }

    #[test]
    fn source_order_and_specificity() {
        // 特指度相同：后出现的胜出
        let s = style_of("<p class='target'>x</p>", "p.target { color: red } p { color: blue } p.target { color: green }");
        assert_eq!(s.color, Color::rgb8(0, 128, 0));
        // 特指度更高：先出现也胜出
        let s = style_of("<p class='target'>x</p>", "p.target { color: red } p { color: blue }");
        assert_eq!(s.color, Color::rgb8(255, 0, 0));
        // 后代选择器回溯：.a 与 .b 不必是直接父子
        let s = style_of("<div class='a'><section><p class='target'>x</p></section></div>", ".a > p { color: blue } .a .target { color: red }");
        assert_eq!(s.color, Color::rgb8(255, 0, 0), "descendant matches, child does not");
    }

    #[test]
    fn important_and_inline() {
        let s = style_of("<p class='target'>x</p>", "p { color: red !important } .target { color: blue }");
        assert_eq!(s.color, Color::rgb8(255, 0, 0), "!important beats specificity");
        let s = style_of("<p class='target' style='color: green'>x</p>", ".target { color: red } p#q { color: blue }");
        assert_eq!(s.color, Color::rgb8(0, 128, 0), "inline beats any selector");
        let s = style_of("<p class='target' style='color: green'>x</p>", "p { color: red !important }");
        assert_eq!(s.color, Color::rgb8(255, 0, 0), "!important rule beats normal inline");
        let s = style_of("<p class='target' style='color: green !important'>x</p>", "p { color: red !important }");
        assert_eq!(s.color, Color::rgb8(0, 128, 0), "!important inline beats everything");
    }

    #[test]
    fn inheritance_and_relative_units() {
        // rem 相对根元素（<html>，16px）的字号，而不是某个祖先的字号
        let s = style_of(
            "<html><body><div style='font-size: 20px; color: red'><p class='target' style='margin-top: 1em; padding-left: 50%; width: 3rem; line-height: 1.5'>x</p></div></body></html>",
            "",
        );
        assert_eq!(s.color, Color::rgb8(255, 0, 0), "color is inherited");
        assert_eq!(s.margin.top, Length::Px(20.0), "em resolves against own font-size");
        assert_eq!(s.padding.left, Length::Percent(50.0), "percent is resolved at layout time");
        assert_eq!(s.width, Length::Px(48.0), "rem resolves against the root font-size (16px)");
        assert_eq!(s.line_height, LineHeight::Number(1.5));
        // margin 不继承
        assert_eq!(s.margin.left, Length::Px(0.0));
    }

    #[test]
    fn ua_stylesheet_applies() {
        let s = style_of("<p class='target'>x</p>", "");
        assert_eq!(s.display, Display::Block);
        assert_eq!(s.margin.top, Length::Px(16.0), "p {{ margin: 1em 0 }}");
        let s = style_of("<span class='target'>x</span>", "");
        assert_eq!(s.display, Display::Inline);
        let s = style_of("<p class='target' style='display: none'>x</p>", "");
        assert!(!s.is_rendered());
    }

    #[test]
    fn shorthands_override_in_source_order() {
        let s = style_of("<p class='target'>x</p>", ".target { border: 1px solid red; border-top-color: blue; margin: 10px 20px; margin-left: 4px }");
        assert_eq!(s.border_width, Edges::all(1.0));
        assert_eq!(s.border_color.top, Color::rgb8(0, 0, 255));
        assert_eq!(s.border_color.left, Color::rgb8(255, 0, 0));
        assert_eq!(s.margin, Edges::new(Length::Px(10.0), Length::Px(20.0), Length::Px(10.0), Length::Px(4.0)));
        // 样式为 none 的边，宽度归零
        let s = style_of("<p class='target'>x</p>", ".target { border: 2px solid; border-left-style: none }");
        assert_eq!(s.border_width.left, 0.0);
        assert_eq!(s.border_width.top, 2.0);
    }

    #[test]
    fn unsupported_selectors_never_match() {
        let s = style_of("<a class='target'>x</a>", "a:hover { color: red } a::before { color: blue } span + a { color: green }");
        assert_eq!(s.color, Color::BLACK);
    }

    #[test]
    fn invalid_values_are_ignored() {
        let s = style_of("<p class='target' style='color: notacolor; margin: 1px bogus; width: 10px; height: rainbow'>x</p>", "");
        assert_eq!(s.color, Color::BLACK);
        // 无效的 margin 声明被忽略，保留 UA 的 p { margin: 1em 0 }
        let ua_p_margin = Edges::new(Length::Px(16.0), Length::Px(0.0), Length::Px(16.0), Length::Px(0.0));
        assert_eq!(s.margin, ua_p_margin);
        assert_eq!(s.width, Length::Px(10.0));
        assert_eq!(s.height, Length::Auto);
    }

    // ---------- D02：增量样式对照 ----------

    /// 对同一份 DOM 做四类变更，逐节点断言增量样式与全量样式完全相同。
    fn assert_incremental_matches(html: &str, css: &str, mutate: impl FnOnce(&mut Dom)) {
        let sheet = parse_stylesheet(css);
        let sheets = std::slice::from_ref(&sheet);
        let mut next = parse(html.as_bytes());
        let prev_dom = next.clone();
        let prev_styles = compute_styles(&prev_dom, sheets, 800.0, 600.0);
        mutate(&mut next);
        let edit = next.diff(&prev_dom);
        let dirty = DirtySet::from_edit(&prev_dom, &next, &edit);
        let full = compute_styles(&next, sheets, 800.0, 600.0);
        let incremental = compute_styles_dirty(&next, &prev_styles, &dirty, sheets, 800.0, 600.0);
        for i in 0..next.len() {
            let id = NodeId(i as u32);
            assert_eq!(incremental.get(id).copied(), full.get(id).copied(), "节点 {id:?} 的样式不一致");
        }
    }

    #[test]
    fn incremental_style_matches_ancestor_selector_change() {
        assert_incremental_matches(
            "<div class='a'><section><p class='target'>x</p></section></div><div class='b'><p class='target'>y</p></div>",
            ".a .target { color: red } .b .target { color: blue }",
            |dom| {
                let id = dom.descendants(dom.document()).find(|&n| dom.has_class(n, "a")).unwrap();
                dom.set_attr(id, "class", "c".into());
            },
        );
    }

    #[test]
    fn incremental_style_matches_inheritance_and_units() {
        assert_incremental_matches(
            "<html><body><div style='font-size:20px; color:red'><p class='target' style='width:3rem; padding-left:1em; border-color:currentcolor'>x</p></div></body></html>",
            ".target { font-weight: bold !important; line-height: 1.4 }",
            |dom| {
                let id = dom.descendants(dom.document()).find(|&n| dom.attr(n, "id") == Some("wrap")).unwrap_or_else(|| {
                    dom.descendants(dom.document()).find(|&n| dom.attr(n, "style") == Some("font-size:20px; color:red")).unwrap()
                });
                dom.set_attr(id, "style", "font-size:32px; color:blue".into());
            },
        );
    }

    #[test]
    fn incremental_style_matches_text_insert_and_detach() {
        assert_incremental_matches("<div><p class='target'>旧</p><p>尾</p></div>", "", |dom| {
            let id = dom.descendants(dom.document()).find(|&n| dom.text(n) == Some("旧")).unwrap();
            dom.set_text(id, "新".into());
        });
        assert_incremental_matches("<div><p class='target'>旧</p><p>尾</p></div>", "", |dom| {
            let doc = dom.document();
            let text = dom.alloc(NodeKind::Text("插入".into()));
            let p = dom.descendants(doc).find(|&n| dom.has_class(n, "target")).unwrap();
            dom.append(p, text);
        });
        assert_incremental_matches("<div><p class='target'>旧</p><p>尾</p></div>", "", |dom| {
            let text = dom.descendants(dom.document()).find(|&n| dom.text(n) == Some("尾")).unwrap();
            dom.detach(text);
        });
    }

    #[test]
    fn incremental_style_matches_inline_important_and_rem() {
        assert_incremental_matches(
            "<html style='font-size:20px'><p class='target' style='color:green !important'>x</p><section><span class='target'>y</span></section></html>",
            "p { color: red } .target { margin: 1rem; color: blue !important } span.target { color: black }",
            |dom| {
                let id = dom.descendants(dom.document()).find(|&n| dom.has_class(n, "target")).unwrap();
                dom.set_attr(id, "style", "color:purple; width:2rem".into());
            },
        );
    }

    #[test]
    fn style_to_json_键序固定且同输入字节相同() {
        let a = Style::INITIAL.to_json();
        let b = Style::INITIAL.to_json();
        assert_eq!(zl_json::to_string(&a), zl_json::to_string(&b));
        assert_eq!(a.get("display"), Some(&zl_json::Value::String("Inline".to_string())));
        assert!(a.get("margin").is_some());
        assert!(a.get("flex_grow").is_some());
    }

    #[test]
    fn style_tree_to_json_按节点顺序且非元素为null() {
        let (dom, styles) = super::tests::sample_style_tree();
        let json = styles.to_json(&dom);
        let entries = json.get("styles").and_then(zl_json::Value::as_array).expect("styles 数组");
        assert_eq!(entries.len(), dom.len());
        assert_eq!(entries[0].get("node"), Some(&zl_json::Value::Int(0)));
        assert_eq!(entries[0].get("style"), Some(&zl_json::Value::Null), "文档根不产生样式");
    }

    /// 构造一个最小样式树供导出测试使用。
    fn sample_style_tree() -> (Dom, StyleTree) {
        let dom = zl_html::parse("<html><p>hi</p></html>".as_bytes());
        let styles = compute_styles(&dom, &[], 800.0, 600.0);
        (dom, styles)
    }
}
