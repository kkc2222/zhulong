//! 颜色：命名颜色、十六进制、`rgb()`、`hsl()`。

use crate::parser::{Unit, Value};
use zl_geom::Color;

/// CSS 命名颜色（大小写不敏感）。
pub fn named_color(name: &str) -> Option<Color> {
    Some(Color::from_rgb24(match name {
        "aliceblue" => 0xf0f8ff,
        "antiquewhite" => 0xfaebd7,
        "aqua" => 0x00ffff,
        "aquamarine" => 0x7fffd4,
        "azure" => 0xf0ffff,
        "beige" => 0xf5f5dc,
        "bisque" => 0xffe4c4,
        "black" => 0x000000,
        "blanchedalmond" => 0xffebcd,
        "blue" => 0x0000ff,
        "blueviolet" => 0x8a2be2,
        "brown" => 0xa52a2a,
        "burlywood" => 0xdeb887,
        "cadetblue" => 0x5f9ea0,
        "chartreuse" => 0x7fff00,
        "chocolate" => 0xd2691e,
        "coral" => 0xff7f50,
        "cornflowerblue" => 0x6495ed,
        "cornsilk" => 0xfff8dc,
        "crimson" => 0xdc143c,
        "cyan" => 0x00ffff,
        "darkblue" => 0x00008b,
        "darkcyan" => 0x008b8b,
        "darkgoldenrod" => 0xb8860b,
        "darkgray" => 0xa9a9a9,
        "darkgreen" => 0x006400,
        "darkgrey" => 0xa9a9a9,
        "darkkhaki" => 0xbdb76b,
        "darkmagenta" => 0x8b008b,
        "darkolivegreen" => 0x556b2f,
        "darkorange" => 0xff8c00,
        "darkorchid" => 0x9932cc,
        "darkred" => 0x8b0000,
        "darksalmon" => 0xe9967a,
        "darkseagreen" => 0x8fbc8f,
        "darkslateblue" => 0x483d8b,
        "darkslategray" => 0x2f4f4f,
        "darkslategrey" => 0x2f4f4f,
        "darkturquoise" => 0x00ced1,
        "darkviolet" => 0x9400d3,
        "deeppink" => 0xff1493,
        "deepskyblue" => 0x00bfff,
        "dimgray" => 0x696969,
        "dimgrey" => 0x696969,
        "dodgerblue" => 0x1e90ff,
        "firebrick" => 0xb22222,
        "floralwhite" => 0xfffaf0,
        "forestgreen" => 0x228b22,
        "fuchsia" => 0xff00ff,
        "gainsboro" => 0xdcdcdc,
        "ghostwhite" => 0xf8f8ff,
        "gold" => 0xffd700,
        "goldenrod" => 0xdaa520,
        "gray" => 0x808080,
        "green" => 0x008000,
        "greenyellow" => 0xadff2f,
        "grey" => 0x808080,
        "honeydew" => 0xf0fff0,
        "hotpink" => 0xff69b4,
        "indianred" => 0xcd5c5c,
        "indigo" => 0x4b0082,
        "ivory" => 0xfffff0,
        "khaki" => 0xf0e68c,
        "lavender" => 0xe6e6fa,
        "lavenderblush" => 0xfff0f5,
        "lawngreen" => 0x7cfc00,
        "lemonchiffon" => 0xfffacd,
        "lightblue" => 0xadd8e6,
        "lightcoral" => 0xf08080,
        "lightcyan" => 0xe0ffff,
        "lightgoldenrodyellow" => 0xfafad2,
        "lightgray" => 0xd3d3d3,
        "lightgreen" => 0x90ee90,
        "lightgrey" => 0xd3d3d3,
        "lightpink" => 0xffb6c1,
        "lightsalmon" => 0xffa07a,
        "lightseagreen" => 0x20b2aa,
        "lightskyblue" => 0x87cefa,
        "lightslategray" => 0x778899,
        "lightslategrey" => 0x778899,
        "lightsteelblue" => 0xb0c4de,
        "lightyellow" => 0xffffe0,
        "lime" => 0x00ff00,
        "limegreen" => 0x32cd32,
        "linen" => 0xfaf0e6,
        "magenta" => 0xff00ff,
        "maroon" => 0x800000,
        "mediumaquamarine" => 0x66cdaa,
        "mediumblue" => 0x0000cd,
        "mediumorchid" => 0xba55d3,
        "mediumpurple" => 0x9370db,
        "mediumseagreen" => 0x3cb371,
        "mediumslateblue" => 0x7b68ee,
        "mediumspringgreen" => 0x00fa9a,
        "mediumturquoise" => 0x48d1cc,
        "mediumvioletred" => 0xc71585,
        "midnightblue" => 0x191970,
        "mintcream" => 0xf5fffa,
        "mistyrose" => 0xffe4e1,
        "moccasin" => 0xffe4b5,
        "navajowhite" => 0xffdead,
        "navy" => 0x000080,
        "oldlace" => 0xfdf5e6,
        "olive" => 0x808000,
        "olivedrab" => 0x6b8e23,
        "orange" => 0xffa500,
        "orangered" => 0xff4500,
        "orchid" => 0xda70d6,
        "palegoldenrod" => 0xeee8aa,
        "palegreen" => 0x98fb98,
        "paleturquoise" => 0xafeeee,
        "palevioletred" => 0xdb7093,
        "papayawhip" => 0xffefd5,
        "peachpuff" => 0xffdab9,
        "peru" => 0xcd853f,
        "pink" => 0xffc0cb,
        "plum" => 0xdda0dd,
        "powderblue" => 0xb0e0e6,
        "purple" => 0x800080,
        "rebeccapurple" => 0x663399,
        "red" => 0xff0000,
        "rosybrown" => 0xbc8f8f,
        "royalblue" => 0x4169e1,
        "saddlebrown" => 0x8b4513,
        "salmon" => 0xfa8072,
        "sandybrown" => 0xf4a460,
        "seagreen" => 0x2e8b57,
        "seashell" => 0xfff5ee,
        "sienna" => 0xa0522d,
        "silver" => 0xc0c0c0,
        "skyblue" => 0x87ceeb,
        "slateblue" => 0x6a5acd,
        "slategray" => 0x708090,
        "slategrey" => 0x708090,
        "snow" => 0xfffafa,
        "springgreen" => 0x00ff7f,
        "steelblue" => 0x4682b4,
        "tan" => 0xd2b48c,
        "teal" => 0x008080,
        "thistle" => 0xd8bfd8,
        "tomato" => 0xff6347,
        "turquoise" => 0x40e0d0,
        "violet" => 0xee82ee,
        "wheat" => 0xf5deb3,
        "white" => 0xffffff,
        "whitesmoke" => 0xf5f5f5,
        "yellow" => 0xffff00,
        "yellowgreen" => 0x9acd32,
        _ => return None,
    }))
}

/// 解析 `#rgb` / `#rgba` / `#rrggbb` / `#rrggbbaa`（不带或带 `#`）。
pub fn parse_hex(s: &str) -> Option<Color> {
    let digits = s.strip_prefix('#').unwrap_or(s);
    let expanded: String = match digits.len() {
        3 | 4 => digits.chars().flat_map(|c| [c, c]).collect(),
        6 | 8 => digits.to_string(),
        _ => return None,
    };
    if !expanded.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let value = u32::from_str_radix(&expanded, 16).ok()?;
    Some(if expanded.len() == 8 { Color::from_rgba32(value) } else { Color::from_rgb24(value) })
}

fn number_or_percent(v: &Value) -> Option<f32> {
    match v {
        Value::Number(n) => Some(*n),
        Value::Dimension(n, Unit::Percent) => Some(*n),
        _ => None,
    }
}

fn angle(v: &Value) -> Option<f32> {
    match v {
        Value::Number(n) => Some(*n),
        Value::Dimension(n, Unit::Deg) => Some(*n),
        _ => None,
    }
}

/// 由单个值 token 解析颜色。
pub fn color_from_value(v: &Value) -> Option<Color> {
    match v {
        Value::Hash(h) => parse_hex(h),
        Value::Ident(name) if name.eq_ignore_ascii_case("transparent") => Some(Color::TRANSPARENT),
        Value::Ident(name) => named_color(&name.to_ascii_lowercase()),
        Value::Function(name, args) => {
            let args: Vec<&Value> = args.iter().filter(|a| !matches!(a, Value::Delim(',') | Value::Delim('/'))).collect();
            match name.as_str() {
                "rgb" | "rgba" => {
                    if !(3..=4).contains(&args.len()) {
                        return None;
                    }
                    let channel = |v: &Value| -> Option<f32> {
                        match v {
                            Value::Ident(i) if i.eq_ignore_ascii_case("none") => Some(0.0),
                            Value::Dimension(n, Unit::Percent) => Some(n / 100.0 * 255.0),
                            Value::Number(n) => Some(*n),
                            _ => None,
                        }
                    };
                    let (r, g, b) = (channel(args[0])?, channel(args[1])?, channel(args[2])?);
                    let a = match args.get(3) {
                        None => 1.0,
                        Some(v) => match v {
                            Value::Ident(i) if i.eq_ignore_ascii_case("none") => 0.0,
                            Value::Dimension(n, Unit::Percent) => n / 100.0,
                            Value::Number(n) => *n,
                            _ => return None,
                        },
                    };
                    // 不经过 u8 量化：否则 rgba(0, 0, 0, 0.5) 的 alpha 会变成 128/255
                    let unit = |v: f32| v / 255.0;
                    Some(Color { r: unit(r.clamp(0.0, 255.0)), g: unit(g.clamp(0.0, 255.0)), b: unit(b.clamp(0.0, 255.0)), a: a.clamp(0.0, 1.0) })
                }
                "hsl" | "hsla" => {
                    if !(3..=4).contains(&args.len()) {
                        return None;
                    }
                    let h = angle(args[0])?;
                    let s = number_or_percent(args[1])?.clamp(0.0, 100.0) / 100.0;
                    let l = number_or_percent(args[2])?.clamp(0.0, 100.0) / 100.0;
                    let a = match args.get(3) {
                        None => 1.0,
                        Some(v) => number_or_percent(v)?.clamp(0.0, 1.0),
                    };
                    Some(hsl_to_rgb(h.rem_euclid(360.0), s, l).with_alpha(a))
                }
                _ => None,
            }
        }
        _ => None,
    }
}

/// HSL → sRGB。`h` 为角度（度），`s`、`l` 取 0..=1。
pub fn hsl_to_rgb(h: f32, s: f32, l: f32) -> Color {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = h / 60.0;
    let x = c * (1.0 - (hp.rem_euclid(2.0) - 1.0).abs());
    let (r1, g1, b1) = match hp as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    Color { r: r1 + m, g: g1 + m, b: b1 + m, a: 1.0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse_inline_declarations;

    fn color_of(src: &str) -> Option<Color> {
        let decls = parse_inline_declarations(src);
        match decls[0].value.as_slice() {
            [v] => color_from_value(v),
            _ => None,
        }
    }

    #[test]
    fn hex_forms() {
        assert_eq!(parse_hex("#ff0000"), Some(Color::rgb8(255, 0, 0)));
        assert_eq!(parse_hex("abc"), Some(Color::rgb8(170, 187, 204)));
        assert_eq!(parse_hex("#12"), None);
        assert_eq!(parse_hex("#zzzzzz"), None);
    }

    #[test]
    fn named_and_functions() {
        assert_eq!(color_of("x: red"), Some(Color::rgb8(255, 0, 0)));
        assert_eq!(color_of("x: ReD"), Some(Color::rgb8(255, 0, 0)));
        assert_eq!(color_of("x: rgb(0, 128, 255)"), Some(Color::rgb8(0, 128, 255)));
        assert_eq!(color_of("x: rgba(0,0,0,0.5)").map(|c| c.a), Some(0.5));
        assert_eq!(color_of("x: #0f0"), Some(Color::rgb8(0, 255, 0)));
        assert_eq!(color_of("x: transparent").map(|c| c.a), Some(0.0));
        assert_eq!(color_of("x: hsl(0, 100%, 50%)"), Some(Color::rgb8(255, 0, 0)));
        assert_eq!(color_of("x: hsl(120deg, 100%, 50%)"), Some(Color::rgb8(0, 255, 0)));
        assert_eq!(color_of("x: hsl(240, 100%, 50%)"), Some(Color::rgb8(0, 0, 255)));
        // 中灰是精确的 0.5，而不是 128/255
        assert_eq!(color_of("x: hsl(180, 0%, 50%)"), Some(Color { r: 0.5, g: 0.5, b: 0.5, a: 1.0 }));
        assert_eq!(color_of("x: notacolor"), None);
    }
}
