//! P03 夹具的自检：验证**夹具自身**符合 OpenType CFF / TrueType 规范。
//!
//! 这些用例不碰 `zl-text` 的实现（实现侧的验收是另一批用例的事），
//! 只回答一个问题：交给引擎的这份字节，是不是一份合法的字体数据。
//!
//! 两条独立的证据链：
//!
//! 1. 结构侧——用独立写的最小读取器（`support/qa_m3_p03_reader.rs`）把夹具
//!    重新读一遍，检查每个结构都落在规范要求的位置与编号上；
//! 2. 几何侧——把 CFF 侧解出来的轮廓与 glyf 侧解出来的轮廓**逐段比对**，
//!    证明「同一套轮廓数据」不是嘴上说说。
//!
//! # 一处必须说清楚的事：CFF 的曲线是三次的，TrueType 的是二次的
//!
//! Type 2 charstring 的 `rrcurveto` 画的是**三次**贝塞尔（两个控制点），
//! 而 TrueType 的 `glyf` 画的是**二次**贝塞尔（一个控制点）。两者不是同一条曲线，
//! 但可以精确互转：`c1 = p0 + 2/3 (q - p0)`、`c2 = p3 + 2/3 (q - p3)`。
//!
//! 夹具的曲线数据就是照「这个换算必须整除」挑的，所以两份字体的曲线
//! **在数学上完全相同**，不是「差不多」。反向换算 `q = p0 + 3/2 (c1 - p0)`
//! 也在用例里被断言了一遍。

#[path = "support/qa_m3_p03_fixture.rs"]
mod fixture;

#[path = "support/qa_m3_p03_reader.rs"]
mod reader;

use reader::{ReadContour, ReadPoint, ReadSegment};

/// 归一化后的线段：`(终点, 控制点)`；直线没有控制点。
type Normalized = (i32, i32, Option<(i32, i32)>);

/// 一个 charstring 里出现的算子序列（只做切分，不解释）。
fn operators(program: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut index = 0usize;
    while index < program.len() {
        let b0 = program[index];
        if b0 >= 32 {
            // 操作数：按编码长度跳过。
            index += match b0 {
                28 => 3,
                29 => 5,
                32..=246 => 1,
                247..=254 => 2,
                _ => 1,
            };
            continue;
        }
        if b0 == 12 {
            out.push(12);
            index += 2;
            continue;
        }
        out.push(b0);
        index += 1;
    }
    out
}

/// 把一条轮廓归一化成「起点 + 逐段终点与控制点」。
///
/// 三次曲线段会换算成二次：控制点 `q = p0 + 3/2 (c1 - p0)`，并用第二个控制点
/// 反向验算一遍（`q = p3 + 3/2 (c2 - p3)`）——两个控制点必须给出同一个二次控制点，
/// 否则说明这条三次曲线不是某条二次曲线的精确表示。
fn normalize(contour: &ReadContour) -> (Normalized, Vec<Normalized>) {
    let mut out = Vec::new();
    let mut current = (contour.start.x, contour.start.y);
    for segment in &contour.segments {
        match segment {
            ReadSegment::Line { to } => {
                out.push((to.x, to.y, None));
                current = (to.x, to.y);
            }
            ReadSegment::Quad { control, to } => {
                out.push((to.x, to.y, Some((control.x, control.y))));
                current = (to.x, to.y);
            }
            ReadSegment::Cubic { c1, c2, to } => {
                let qx = current.0 + 3 * (c1.x - current.0) / 2;
                let qy = current.1 + 3 * (c1.y - current.1) / 2;
                let q2x = to.x + 3 * (c2.x - to.x) / 2;
                let q2y = to.y + 3 * (c2.y - to.y) / 2;
                assert_eq!((qx, qy), (q2x, q2y), "三次控制点不自洽：{c1:?} {c2:?}");
                assert_eq!((c1.x - current.0) % 2, 0, "换算必须整除");
                assert_eq!((c1.y - current.1) % 2, 0, "换算必须整除");
                out.push((to.x, to.y, Some((qx, qy))));
                current = (to.x, to.y);
            }
        }
    }
    ((contour.start.x, contour.start.y, None), out)
}

/// 期望的轮廓（硬编码，不从生成器的定义里推导）。
///
/// 每项是 `(起点, 逐段终点与控制点)`。
fn expected_glyphs() -> Vec<((i32, i32), Vec<Normalized>)> {
    vec![
        // 0 `.notdef`：方框。
        (
            (60, 0),
            vec![(540, 0, None), (540, 700, None), (60, 700, None)],
        ),
        // 1 `A`：三角形。
        (
            (100, 0),
            vec![(500, 0, None), (300, 700, None)],
        ),
        // 2 `B`：中间一条二次曲线。
        (
            (100, 0),
            vec![
                (400, 0, None),
                (400, 402, Some((700, 201))),
                (100, 402, None),
            ],
        ),
        // 3 `C`：曲线画在局部子程序里。
        (
            (100, 0),
            vec![
                (500, 0, None),
                (500, 402, Some((800, 201))),
                (100, 402, None),
            ],
        ),
        // 4 `D`：曲线画在全局子程序里。
        (
            (100, 0),
            vec![
                (500, 0, None),
                (200, 402, Some((800, 201))),
                (100, 402, None),
            ],
        ),
    ]
}

/// 解析裸 CFF 夹具。
fn parsed_cff() -> reader::ReadCff {
    reader::parse_cff(&fixture::build_cid_cff()).expect("CFF 夹具应当能被独立读取器解析")
}

// ------------------------------------------------------------- 结构侧自检

#[test]
fn cff_头部是_cff1() {
    let bytes = fixture::build_cid_cff();
    assert_eq!(bytes[0], 1, "major 必须是 1");
    assert_eq!(bytes[1], 0, "minor 必须是 0");
    assert_eq!(bytes[2], 4, "hdrSize 至少 4");
}

#[test]
fn top_dict_里的算子编号符合规范() {
    let cff = parsed_cff();
    // ROS = 12 30，CIDFontVersion = 12 31，FDArray = 12 36，FDSelect = 12 37。
    assert!(cff.top_dict.iter().any(|entry| entry.op == (12, 30)), "缺少 ROS(12 30)");
    assert!(cff.top_dict.iter().any(|entry| entry.op == (12, 31)), "缺少 CIDFontVersion(12 31)");
    assert!(cff.top_dict.iter().any(|entry| entry.op == (12, 36)), "缺少 FDArray(12 36)");
    assert!(cff.top_dict.iter().any(|entry| entry.op == (12, 37)), "缺少 FDSelect(12 37)");
    assert!(cff.top_dict.iter().any(|entry| entry.op == (15, 0)), "缺少 charset(15)");
    assert!(cff.top_dict.iter().any(|entry| entry.op == (17, 0)), "缺少 CharStrings(17)");
    // 不得出现不存在的算子。
    assert!(
        !cff.top_dict.iter().any(|entry| entry.op == (12, 34)),
        "12 34 是 CIDCount，不是 CIDFontResources"
    );
}

#[test]
fn ros_指向_adobe_identity() {
    let cff = parsed_cff();
    let ros = cff.top_values((12, 30));
    assert_eq!(ros.len(), 3, "ROS 要三个操作数：registry、order、supplement");
    let registry = cff
        .strings
        .get(usize::try_from(ros[0].as_int().unwrap()).unwrap() - 391)
        .cloned()
        .unwrap_or_default();
    let order = cff
        .strings
        .get(usize::try_from(ros[1].as_int().unwrap()).unwrap() - 391)
        .cloned()
        .unwrap_or_default();
    assert_eq!(registry, "Adobe");
    assert_eq!(order, "Identity");
    assert_eq!(ros[2].as_int(), Some(0));
}

#[test]
fn 字体名在_name_index_里() {
    let cff = parsed_cff();
    assert_eq!(cff.names.len(), 1);
    assert_eq!(cff.names[0], "QaCidFixture");
}

#[test]
fn charset_的_cid_与_gid_同号() {
    let cff = parsed_cff();
    assert_eq!(cff.charset_cids.len(), 5);
    for (gid, cid) in cff.charset_cids.iter().enumerate() {
        assert_eq!(usize::from(*cid), gid, "Identity 顺序下 CID 应当等于 GID");
    }
}

#[test]
fn fdselect_是_format3_且覆盖所有字形() {
    let cff = parsed_cff();
    assert_eq!(cff.fd_select, vec![0, 0, 0, 1, 1]);
}

#[test]
fn fdarray_有两个_fd_且私有字典齐全() {
    let cff = parsed_cff();
    assert_eq!(cff.fd_private.len(), 2);
    for fd in &cff.fd_private {
        assert_eq!(fd.default_width_x, Some(0), "defaultWidthX 必须在私有字典里");
        assert_eq!(fd.nominal_width_x, Some(0), "nominalWidthX 必须在私有字典里");
    }
    assert!(cff.fd_private[0].subrs.is_empty(), "FD0 没有局部子程序");
    assert_eq!(cff.fd_private[1].subrs.len(), 1, "FD1 有一个局部子程序");
}

#[test]
fn 全局子程序表里有一个子程序() {
    let cff = parsed_cff();
    assert_eq!(cff.global_subrs.len(), 1);
}

// ------------------------------------------------------- charstring 覆盖

#[test]
fn 字形二用了_rrcurveto() {
    let cff = parsed_cff();
    let ops = operators(&cff.charstrings[2]);
    assert!(ops.contains(&8), "字形 2 应当含 rrcurveto(8)，实际 {ops:?}");
}

#[test]
fn 字形三走了_callsubr() {
    let cff = parsed_cff();
    let ops = operators(&cff.charstrings[3]);
    assert!(ops.contains(&10), "字形 3 应当含 callsubr(10)，实际 {ops:?}");
    assert!(!ops.contains(&29), "字形 3 不该含 callgsubr(29)");
}

#[test]
fn 字形四走了_callgsubr() {
    let cff = parsed_cff();
    let ops = operators(&cff.charstrings[4]);
    assert!(ops.contains(&29), "字形 4 应当含 callgsubr(29)，实际 {ops:?}");
    assert!(!ops.contains(&10), "字形 4 不该含 callsubr(10)");
}

#[test]
fn 字形零只有直线() {
    let cff = parsed_cff();
    let ops = operators(&cff.charstrings[0]);
    assert!(ops.contains(&21), "字形 0 应当含 rmoveto(21)");
    assert!(ops.contains(&5), "字形 0 应当含 rlineto(5)");
    assert!(!ops.contains(&8), "字形 0 不该含 rrcurveto(8)");
    assert!(ops.contains(&14), "每个字形都要以 endchar(14) 收尾");
}

#[test]
fn 每个字形都以_endchar_收尾() {
    let cff = parsed_cff();
    for (gid, program) in cff.charstrings.iter().enumerate() {
        assert_eq!(*program.last().unwrap(), 14, "字形 {gid} 没有以 endchar 收尾");
    }
}

// ------------------------------------------------------------- 几何侧自检

#[test]
fn cff_解出来的轮廓是预期的形状() {
    let cff = parsed_cff();
    let expected = expected_glyphs();
    assert_eq!(cff.glyphs.len(), expected.len());
    for (gid, glyph) in cff.glyphs.iter().enumerate() {
        assert_eq!(glyph.contours.len(), 1, "字形 {gid} 应当只有一条轮廓");
        let (start, segments) = normalize(&glyph.contours[0]);
        assert_eq!(start, (expected[gid].0 .0, expected[gid].0 .1, None));
        assert_eq!(segments, expected[gid].1, "字形 {gid} 的轮廓不对");
    }
}

#[test]
fn cff_解出来的宽度是_600() {
    let cff = parsed_cff();
    for (gid, glyph) in cff.glyphs.iter().enumerate() {
        assert_eq!(glyph.advance, Some(600), "字形 {gid} 的宽度不对");
    }
}

#[test]
fn glyf_夹具解出来的轮廓也是预期的形状() {
    let sfnt = reader::parse_sfnt(&fixture::build_glyf_font()).expect("TTF 应当能解析");
    let glyphs = reader::parse_glyf_outlines(&sfnt).expect("glyf 应当能解析");
    let expected = expected_glyphs();
    assert_eq!(glyphs.len(), expected.len());
    for (gid, glyph) in glyphs.iter().enumerate() {
        assert_eq!(glyph.contours.len(), 1, "字形 {gid} 应当只有一条轮廓");
        let (start, segments) = normalize(&glyph.contours[0]);
        assert_eq!(start, (expected[gid].0 .0, expected[gid].0 .1, None));
        assert_eq!(segments, expected[gid].1, "字形 {gid} 的轮廓不对");
        assert_eq!(glyph.advance, Some(600), "字形 {gid} 的宽度不对");
    }
}

#[test]
fn cff_与_glyf_的轮廓逐段一致() {
    // 这是「同一套轮廓数据」的核心断言：两份字体的同一个字，画的是同一条曲线。
    let otto = reader::parse_sfnt(&fixture::build_otto_font()).expect("OTTO 应当能解析");
    let cff = reader::parse_cff(otto.table("CFF ").expect("OTTO 里要有 CFF 表")).expect("CFF 应当能解析");
    let ttf = reader::parse_sfnt(&fixture::build_glyf_font()).expect("TTF 应当能解析");
    let glyf_glyphs = reader::parse_glyf_outlines(&ttf).expect("glyf 应当能解析");

    assert_eq!(cff.glyphs.len(), glyf_glyphs.len());
    for (gid, (cff_glyph, glyf_glyph)) in cff.glyphs.iter().zip(glyf_glyphs.iter()).enumerate() {
        assert_eq!(
            cff_glyph.contours.len(),
            glyf_glyph.contours.len(),
            "字形 {gid} 的轮廓条数不一致"
        );
        for (index, (cff_contour, glyf_contour)) in
            cff_glyph.contours.iter().zip(glyf_glyph.contours.iter()).enumerate()
        {
            assert_eq!(
                normalize(cff_contour),
                normalize(glyf_contour),
                "字形 {gid} 第 {index} 条轮廓不一致"
            );
        }
        assert_eq!(cff_glyph.advance, glyf_glyph.advance, "字形 {gid} 的宽度不一致");
    }
}

#[test]
fn cff_侧的曲线确实是三次的() {
    // 防止「把二次曲线直接当成三次写出去」这种错误悄悄混过去。
    let cff = parsed_cff();
    let mut cubic_count = 0;
    for glyph in &cff.glyphs {
        for contour in &glyph.contours {
            for segment in &contour.segments {
                if let ReadSegment::Cubic { c1, c2, .. } = segment {
                    cubic_count += 1;
                    assert_ne!(c1, c2, "两个控制点不该重合");
                }
            }
        }
    }
    assert_eq!(cubic_count, 3, "三个字形各有一条曲线");
}

#[test]
fn 展开后的轮廓与生成器的定义一致() {
    // 生成器自己的展开结果（glyf 侧没有子程序，必须展开）与硬编码的期望一致。
    let spec = fixture::qa_p03_spec();
    let expected = expected_glyphs();
    for (gid, glyph) in spec.glyphs.iter().enumerate() {
        let contour = &glyph.contours[0];
        let expanded = fixture::expand_segments(&spec, spec.glyph_fd[gid], &contour.segments);
        let mut segments: Vec<Normalized> = Vec::new();
        for segment in expanded {
            match segment {
                fixture::Segment::Line { to } => segments.push((to.x, to.y, None)),
                fixture::Segment::Quad { control, to } => {
                    segments.push((to.x, to.y, Some((control.x, control.y))))
                }
                fixture::Segment::CallLocalSubr { .. } | fixture::Segment::CallGlobalSubr { .. } => {
                    panic!("展开之后不该再有子程序调用")
                }
            }
        }
        assert_eq!(contour.start.x, expected[gid].0 .0);
        assert_eq!(contour.start.y, expected[gid].0 .1);
        assert_eq!(segments, expected[gid].1, "字形 {gid} 展开后的线段不对");
    }
}

// ------------------------------------------------------------- 变体与容器

#[test]
fn 带_font_matrix_的变体也能解析且轮廓相同() {
    let variant = fixture::build_cid_cff_with_font_matrix();
    let cff = reader::parse_cff(&variant).expect("变体应当能解析");
    let font_matrix = cff.top_values((12, 7));
    assert_eq!(font_matrix.len(), 6, "FontMatrix 要六个操作数");
    assert_eq!(font_matrix[0], reader::DictValue::Real(0.001));
    assert_eq!(font_matrix[3], reader::DictValue::Real(0.001));

    let plain = parsed_cff();
    assert_eq!(cff.glyphs.len(), plain.glyphs.len());
    for (gid, (a, b)) in cff.glyphs.iter().zip(plain.glyphs.iter()).enumerate() {
        assert_eq!(a.contours, b.contours, "变体字形 {gid} 的轮廓变了");
    }
}

#[test]
fn otto_容器的表齐备() {
    let bytes = fixture::build_otto_font();
    let sfnt = reader::parse_sfnt(&bytes).expect("OTTO 应当能解析");
    assert_eq!(sfnt.sfnt_version, 0x4F54_544F, "sfntVersion 必须是 'OTTO'");
    for tag in ["CFF ", "cmap", "head", "hhea", "hmtx", "maxp", "name", "post", "OS/2"] {
        assert!(sfnt.tables.contains_key(tag), "OTTO 里缺少 {tag} 表");
    }
    assert!(!sfnt.tables.contains_key("glyf"), "OTTO 不该有 glyf 表");
}

#[test]
fn ttf_容器的表齐备() {
    let bytes = fixture::build_glyf_font();
    let sfnt = reader::parse_sfnt(&bytes).expect("TTF 应当能解析");
    assert_eq!(sfnt.sfnt_version, 0x0001_0000);
    for tag in ["cmap", "glyf", "head", "hhea", "hmtx", "loca", "maxp", "name", "post", "OS/2"] {
        assert!(sfnt.tables.contains_key(tag), "TTF 里缺少 {tag} 表");
    }
    assert!(!sfnt.tables.contains_key("CFF "), "TTF 不该有 CFF 表");
}

#[test]
fn 两份字体的_upem_与_cmap_一致() {
    let otto = reader::parse_sfnt(&fixture::build_otto_font()).expect("OTTO 应当能解析");
    let ttf = reader::parse_sfnt(&fixture::build_glyf_font()).expect("TTF 应当能解析");
    let otto_head = otto.table("head").expect("OTTO 里要有 head");
    let ttf_head = ttf.table("head").expect("TTF 里要有 head");
    let otto_upem = u16::from_be_bytes([otto_head[18], otto_head[19]]);
    let ttf_upem = u16::from_be_bytes([ttf_head[18], ttf_head[19]]);
    assert_eq!(otto_upem, 1000);
    assert_eq!(ttf_upem, otto_upem, "两份字体的 upem 必须一致，否则像素不可能一致");
    assert_eq!(otto.table("cmap").unwrap(), ttf.table("cmap").unwrap(), "两份字体的 cmap 必须一致");
    assert_eq!(otto.table("hmtx").unwrap(), ttf.table("hmtx").unwrap(), "两份字体的 hmtx 必须一致");
}

#[test]
fn 夹具的坐标都在字体范围内() {
    // 所有点都必须落在 0..=upem 的范围里，方便 16.16 定长数精确表示。
    let spec = fixture::qa_p03_spec();
    for (gid, glyph) in spec.glyphs.iter().enumerate() {
        for contour in &glyph.contours {
            let mut points = vec![contour.start];
            for segment in fixture::expand_segments(&spec, spec.glyph_fd[gid], &contour.segments) {
                match segment {
                    fixture::Segment::Line { to } => points.push(to),
                    fixture::Segment::Quad { control, to } => {
                        points.push(control);
                        points.push(to);
                    }
                    fixture::Segment::CallLocalSubr { .. } | fixture::Segment::CallGlobalSubr { .. } => {}
                }
            }
            for point in points {
                assert!(
                    (0..=1000).contains(&point.x) && (0..=1000).contains(&point.y),
                    "字形 {gid} 的点 {point:?} 越界"
                );
            }
        }
    }
}

#[test]
fn 生成器的坐标是整数() {
    // TrueType 的 glyf 用 i16，CFF 用整数增量：坐标必须是整数。
    let point = fixture::Point::new(1, 2);
    assert_eq!((point.x, point.y), (1, 2));
    assert_eq!(std::mem::size_of::<fixture::Point>(), 8);
}

#[test]
fn 读取器读出来的点都是整数坐标() {
    let cff = parsed_cff();
    for glyph in &cff.glyphs {
        for contour in &glyph.contours {
            for segment in &contour.segments {
                for point in segment_points(segment) {
                    assert!(point.x.abs() < 100_000 && point.y.abs() < 100_000);
                }
            }
        }
    }
}

/// 取出一段线段上涉及的所有点。
fn segment_points(segment: &ReadSegment) -> Vec<ReadPoint> {
    match segment {
        ReadSegment::Line { to } => vec![*to],
        ReadSegment::Quad { control, to } => vec![*control, *to],
        ReadSegment::Cubic { c1, c2, to } => vec![*c1, *c2, *to],
    }
}
