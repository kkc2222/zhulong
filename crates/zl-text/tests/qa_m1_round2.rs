//! M1「文本」Round 2 回归测试（严过关）：专门攻击 BUG-1 的修复——复合字形的深度上限与展开点数上限。
//!
//! Round 1 发现 `glyf::load` 每层都把深度归零，循环引用的复合字形会让进程栈溢出。修复后这里不再只看
//! 原用例转绿，而是换着花样再打一轮：三元环、逐个公开入口、不存在的部件、空部件、8/9 层边界、
//! 刚好不超限 / 刚好超限的 DAG、**真实系统字体的全部字形不能被新上限误伤**、随机复合图与独立推算的
//! 预期逐个比对，以及 `fill_path` 文档与行为、夹具生成器的两处修补。
//! 不变量只有一条：坏输入返回 `Err` 或空结果，**绝不 panic、绝不栈溢出**。

#![forbid(unsafe_code)]

#[path = "support/tiny_font.rs"]
#[allow(dead_code)]
mod tiny_font;

use std::sync::Arc;
use std::time::Instant;

use zl_geom::Color;
use zl_text::{FontError, Outline, PixelSink, Sfnt, TextEngine, TextStyle, TrueTypeFont, fill_path};

const TINY_TTF: &[u8] = include_bytes!("fixtures/tiny.ttf");
const BLACK: Color = Color::BLACK;
/// 与 `glyf::MAX_EXPANDED_POINTS` 相同；该常量没有从 crate 根导出，这里按文档值写死。
const MAX_EXPANDED_POINTS: usize = 65_536;

// ---------- 字节级改写辅助（与 qa_m1.rs 中的同名函数相同，两个集成测试各自独立编译） ----------

/// 把字形 `gid` 的数据替换成 `data`（不能比原来的槽位长，loca 不动；槽位先清零）。
fn replace_glyph(bytes: &[u8], gid: u16, data: &[u8]) -> Vec<u8> {
    let mut out = bytes.to_vec();
    let range = Sfnt::from_bytes(out.clone()).unwrap().glyph_range(gid).unwrap();
    assert!(data.len() <= range.len(), "字形 {gid} 的槽位只有 {} 字节，放不下 {} 字节", range.len(), data.len());
    out[range.clone()].fill(0);
    out[range.start..range.start + data.len()].copy_from_slice(data);
    out
}

fn build(glyphs: Vec<tiny_font::GlyphDef>, cmap: Vec<(u32, u16)>) -> Vec<u8> {
    // kern 故意留空：Round 1 时生成器在这里会下溢 panic（L7），顺带验证修补
    tiny_font::build(
        &tiny_font::FontSpec { units_per_em: 1000, ascender: 1200, descender: -300, line_gap: 50, family: "QA-R2".to_string(), glyphs, cmap, kern: vec![] },
        0,
    )
}

fn square() -> tiny_font::GlyphDef {
    tiny_font::GlyphDef::Simple { advance: 600, contours: vec![vec![(0, 0, true), (400, 0, true), (400, 400, true), (0, 400, true)]] }
}

fn composite(components: Vec<tiny_font::Component>) -> tiny_font::GlyphDef {
    tiny_font::GlyphDef::Composite { advance: 600, components }
}

fn part(glyph: u16) -> tiny_font::Component {
    tiny_font::Component { glyph, dx: 0, dy: 0, scale: None, point_match: None }
}

/// 字形 0：带孔的方框（.notdef）。
fn notdef() -> tiny_font::GlyphDef {
    tiny_font::GlyphDef::Simple {
        advance: 600,
        contours: vec![vec![(0, 0, true), (600, 0, true), (600, 800, true), (0, 800, true)], vec![(100, 100, true), (100, 700, true), (500, 700, true), (500, 100, true)]],
    }
}

/// 默认的 cmap：字形 g 映射到 'A' + g（g ≥ 1）。
fn letter_cmap(count: u16) -> Vec<(u32, u16)> {
    (1..count).map(|g| (0x40 + u32::from(g), g)).collect()
}

fn invalid<T>(result: Result<T, FontError>) -> String {
    match result {
        Err(FontError::Invalid(msg)) => msg,
        Err(other) => panic!("应当是 Invalid，实际是 {other:?}"),
        Ok(_) => panic!("应当被拒绝，实际被接受"),
    }
}

fn points(outline: &Outline) -> usize {
    outline.contours.iter().map(Vec::len).sum()
}

// ---------- 自写的 PixelSink：只统计墨量与 blit 次数 ----------

#[derive(Default)]
struct Grid {
    ink: f32,
    blits: usize,
}

impl PixelSink for Grid {
    fn fill_rect(&mut self, _x: f32, _y: f32, w: f32, h: f32, _color: Color) {
        self.ink += w.max(0.0) * h.max(0.0);
    }

    fn blit_mask(&mut self, mask: &[u8], _width: usize, _height: usize, _x: i32, _y: i32, _color: Color) {
        self.blits += 1;
        self.ink += mask.iter().map(|&m| f32::from(m) / 255.0).sum::<f32>();
    }
}

/// 以子进程运行另一个测试：栈溢出是 abort，catch_unwind 接不住，只能看退出码。
fn assert_child_process_succeeds(child_test: &str) {
    let exe = std::env::current_exe().unwrap();
    let output = std::process::Command::new(exe)
        .args([child_test, "--exact", "--test-threads=1"])
        .env("QA_R2_CHILD", "1")
        .output()
        .expect("启动子进程");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "子进程 {child_test} 以 {:?} 退出（栈溢出或 panic）：\n{stderr}", output.status.code());
}

const DEPTH_MSG: &str = "8 层";
const POINTS_MSG: &str = "65536";

// ======================================================================
// 循环引用
// ======================================================================

mod cycles {

    use super::*;

    /// 字形 0 = .notdef，1 = ■，`chain` 里的第 i 个复合字形（编号 2+i）引用字形 `chain[i]`。
    fn cycle_font(chain: &[u16]) -> Vec<u8> {
        let mut glyphs = vec![notdef(), square()];
        for &target in chain {
            glyphs.push(composite(vec![part(target)]));
        }
        build(glyphs, letter_cmap(2 + chain.len() as u16))
    }

    /// 环上的每个字形，经所有公开入口都必须得到「报错 / 空结果」，且不影响其它字形。
    fn assert_cycle_is_rejected(chain: &[u16]) {
        let font = TrueTypeFont::from_bytes(cycle_font(chain)).expect("环不影响字体加载");
        let composites = 2..2 + chain.len() as u16;
        for gid in composites {
            let msg = invalid(font.outline(gid));
            assert!(msg.contains(DEPTH_MSG), "字形 {gid} 应按深度上限报错，实际：{msg}");
            assert!(font.rasterize(gid, 24.0, TextStyle::NORMAL).is_none(), "字形 {gid} 光栅化应为 None");
            assert!(font.rasterize(gid, 24.0, TextStyle::BOLD).is_none(), "字形 {gid} 粗体光栅化应为 None");
            let text = char::from_u32(0x40 + u32::from(gid)).unwrap().to_string();
            for styled in [false, true] {
                let mut grid = Grid::default();
                if styled {
                    font.draw_styled(&mut grid, &text, 0.0, 30.0, 24.0, BLACK, TextStyle::BOLD);
                } else {
                    font.draw(&mut grid, &text, 0.0, 30.0, 24.0, BLACK, );
                }
                assert_eq!(grid.blits, 0, "字形 {gid}（styled={styled}）不应产生任何像素");
            }
            // 步进与整形不触碰轮廓，照常工作
            assert_eq!(font.advance_units(gid), 600);
            assert_eq!(font.shape(&text, 24.0).len(), 1);
        }
        // 环之外的字形不受影响；失败的字形不进掩码缓存
        assert_eq!(font.cached_masks(), 0, "加载失败的字形不应进缓存");
        let ok = font.outline(1).expect("■ 与环无关，应能展开");
        assert_eq!(points(&ok), 4);
        let mut grid = Grid::default();
        font.draw(&mut grid, "A", 0.0, 30.0, 24.0, BLACK);
        assert!(grid.blits >= 1 && grid.ink > 0.0, "■ 应正常画出");
        assert_eq!(font.cached_masks(), 1, "只有 ■ 进了缓存");
    }

    #[test]
    fn self_reference_through_every_public_entry_point() {
        if std::env::var_os("QA_R2_CHILD").is_none() {
            assert_child_process_succeeds("cycles::self_reference_through_every_public_entry_point");
            return;
        }
        assert_cycle_is_rejected(&[2]);
    }

    #[test]
    fn mutual_reference_through_every_public_entry_point() {
        if std::env::var_os("QA_R2_CHILD").is_none() {
            assert_child_process_succeeds("cycles::mutual_reference_through_every_public_entry_point");
            return;
        }
        // 2 → 3，3 → 2
        assert_cycle_is_rejected(&[3, 2]);
    }

    #[test]
    fn three_way_cycle_through_every_public_entry_point() {
        if std::env::var_os("QA_R2_CHILD").is_none() {
            assert_child_process_succeeds("cycles::three_way_cycle_through_every_public_entry_point");
            return;
        }
        // 2 → 3 → 4 → 2
        assert_cycle_is_rejected(&[3, 4, 2]);
    }

    #[test]
    fn cycle_with_a_tail_only_rejects_the_nodes_on_and_hanging_off_the_ring() {
        if std::env::var_os("QA_R2_CHILD").is_none() {
            assert_child_process_succeeds("cycles::cycle_with_a_tail_only_rejects_the_nodes_on_and_hanging_off_the_ring");
            return;
        }
        // 2 → 3 → 4 → 2（环）；5 → 2（挂在环上的尾巴，自身不在环上，但也必须报错）；6 → 1（正常）
        assert_cycle_is_rejected(&[3, 4, 2]);
        let font = TrueTypeFont::from_bytes(cycle_font(&[3, 4, 2, 2, 1])).unwrap();
        let msg = invalid(font.outline(5));
        assert!(msg.contains(DEPTH_MSG), "挂在环上的字形 {msg}");
        assert_eq!(points(&font.outline(6).unwrap()), 4, "不碰环的字形照常展开");
        // 两个部件：一个好的 ■ + 一个指向环 → 整个字形报错，而不是只画一半
        let mut glyphs = vec![notdef(), square()];
        for &t in &[3u16, 4, 2] {
            glyphs.push(composite(vec![part(t)]));
        }
        glyphs.push(composite(vec![part(1), part(2)]));
        let font = TrueTypeFont::from_bytes(build(glyphs, letter_cmap(6))).unwrap();
        let msg = invalid(font.outline(5));
        assert!(msg.contains(DEPTH_MSG), "{msg}");
        assert!(font.rasterize(5, 24.0, TextStyle::NORMAL).is_none());
    }

    /// 手写字节的最小复现（与 Round 1 报告里给工程师的完全一致）：在 tiny.ttf 的字形 3 槽位写入自引用。
    #[test]
    fn round1_minimal_reproduction_is_now_an_error() {
        if std::env::var_os("QA_R2_CHILD").is_none() {
            assert_child_process_succeeds("cycles::round1_minimal_reproduction_is_now_an_error");
            return;
        }
        let data = composite_raw(&[(0x0002, 3, [0, 0])]);
        let font = TrueTypeFont::from_bytes(replace_glyph(TINY_TTF, 3, &data)).unwrap();
        let msg = invalid(font.outline(3));
        assert!(msg.contains(DEPTH_MSG), "{msg}");
        // 引用 3 的字形 6（b）也必须报错（错误沿嵌套链传播）；与环无关的字形仍然正确
        assert!(invalid(font.outline(6)).contains(DEPTH_MSG), "b 引用了自环的 Ä");
        assert_eq!(points(&font.outline(1).unwrap()), 9, "A 有 9 个点");
        assert_eq!(points(&font.outline(5).unwrap()), 4, "a = ■ × 0.5");
    }

    /// 手写复合字形：`(flags, 部件字形, 两个字节参数)`；MORE_COMPONENTS 自动补。
    fn composite_raw(components: &[(u16, u16, [u8; 2])]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&(-1i16).to_be_bytes());
        out.extend_from_slice(&[0; 8]);
        for (i, &(flags, glyph, args)) in components.iter().enumerate() {
            let flags = if i + 1 < components.len() { flags | 0x0020 } else { flags };
            out.extend_from_slice(&flags.to_be_bytes());
            out.extend_from_slice(&glyph.to_be_bytes());
            out.extend_from_slice(&args);
        }
        out
    }
}

// ======================================================================
// 部件指向不存在 / 空字形、点匹配越界
// ======================================================================

mod parts {

    use super::*;

    fn composite_raw(components: &[(u16, u16, [u8; 2])]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&(-1i16).to_be_bytes());
        out.extend_from_slice(&[0; 8]);
        for (i, &(flags, glyph, args)) in components.iter().enumerate() {
            let flags = if i + 1 < components.len() { flags | 0x0020 } else { flags };
            out.extend_from_slice(&flags.to_be_bytes());
            out.extend_from_slice(&glyph.to_be_bytes());
            out.extend_from_slice(&args);
        }
        out
    }

    #[test]
    fn component_pointing_to_a_missing_glyph_is_an_error() {
        for missing in [8u16, 1000, 0xFFFF] {
            let data = composite_raw(&[(0x0002, missing, [0, 0])]);
            let font = TrueTypeFont::from_bytes(replace_glyph(TINY_TTF, 6, &data)).unwrap();
            let msg = invalid(font.outline(6));
            assert!(msg.contains("越界"), "部件指向不存在的字形 {missing}：{msg}");
            assert!(font.rasterize(6, 24.0, TextStyle::NORMAL).is_none());
        }
    }

    #[test]
    fn missing_glyph_in_a_nested_component_propagates_as_an_error() {
        // 字形 3（Ä）的第一个部件改成不存在的字形；字形 6（b）引用 3 → 两层之上也要报错
        let data = composite_raw(&[(0x0002, 77, [0, 0]), (0x0002, 4, [50, 200]), (0x0002, 4, [250, 200])]);
        let font = TrueTypeFont::from_bytes(replace_glyph(TINY_TTF, 3, &data)).unwrap();
        assert!(invalid(font.outline(3)).contains("越界"));
        assert!(invalid(font.outline(6)).contains("越界"), "错误要沿着嵌套链向上传播");
    }

    #[test]
    fn component_pointing_to_an_empty_glyph_renders_nothing() {
        let glyphs = vec![
            notdef(),
            square(),
            tiny_font::GlyphDef::Empty { advance: 500 },
            composite(vec![part(2)]),
            composite(vec![part(2), part(2), part(1)]),
        ];
        let font = TrueTypeFont::from_bytes(build(glyphs, vec![(0x41, 1), (0x43, 3), (0x44, 4)])).unwrap();
        let empty = font.outline(3).expect("引用空字形的复合字形是合法的（结果为空）");
        assert_eq!(empty.contours.len(), 0);
        assert!(font.rasterize(3, 24.0, TextStyle::NORMAL).is_none_or(|m| m.is_empty() || m.data.iter().all(|&v| v == 0)));
        let mut grid = Grid::default();
        font.draw(&mut grid, "C", 0.0, 30.0, 24.0, BLACK);
        assert_eq!(grid.ink, 0.0);
        assert_eq!(points(&font.outline(4).unwrap()), 4, "空部件不影响同一复合字形里的其它部件");
    }

    #[test]
    fn point_match_indices_out_of_range_are_errors() {
        // 字形 7（d，24 字节槽位）：(0,0) 点匹配但前面还没有任何点 → 复合点索引越界
        let data = composite_raw(&[(0x0000, 2, [0, 0]), (0x0000, 4, [0, 0])]);
        let font = TrueTypeFont::from_bytes(replace_glyph(TINY_TTF, 7, &data)).unwrap();
        assert!(invalid(font.outline(7)).contains("复合点索引越界"));
        // 第二个部件点匹配 (2, 99)：V 只有 6 个点，■ 只有 4 个点 → 部件点索引越界
        let data = composite_raw(&[(0x0002, 2, [0, 0]), (0x0000, 4, [2, 99])]);
        let font = TrueTypeFont::from_bytes(replace_glyph(TINY_TTF, 7, &data)).unwrap();
        assert!(invalid(font.outline(7)).contains("部件点索引越界"));
        // 正常的点匹配 (2, 0) 仍然成立：■ 的 0 号点被放到 V 的 2 号点 (1000, 700) 上
        let data = composite_raw(&[(0x0002, 2, [0, 0]), (0x0000, 4, [2, 0])]);
        let font = TrueTypeFont::from_bytes(replace_glyph(TINY_TTF, 7, &data)).unwrap();
        assert_eq!(points(&font.outline(7).unwrap()), 10);
    }
}

// ======================================================================
// 深度边界与展开点数上限
// ======================================================================

mod limits {

    use super::*;

    /// 字形 0 = .notdef，1 = ■，2..=10 是链 c1 → ■，c2 → c1，…，c9 → c8（c_k 的编号是 k+1）。
    fn chain_font() -> Vec<u8> {
        let mut glyphs = vec![notdef(), square()];
        for k in 0..9 {
            glyphs.push(composite(vec![part(if k == 0 { 1 } else { k + 1 })]));
        }
        build(glyphs, letter_cmap(11))
    }

    #[test]
    fn eight_nested_composites_succeed_and_nine_fail() {
        let font = TrueTypeFont::from_bytes(chain_font()).unwrap();
        for depth in 1..=8u16 {
            let gid = depth + 1;
            let outline = font.outline(gid).unwrap_or_else(|e| panic!("{depth} 层嵌套应能展开：{e:?}"));
            assert_eq!(points(&outline), 4, "{depth} 层：展开后就是 ■ 的 4 个点");
            assert!(font.rasterize(gid, 24.0, TextStyle::NORMAL).is_some(), "{depth} 层应能光栅化");
        }
        let nine = font.outline(10).expect_err("9 层嵌套应被拒绝");
        assert!(matches!(&nine, FontError::Invalid(m) if m.contains(DEPTH_MSG)), "{nine:?}");
        assert!(font.rasterize(10, 24.0, TextStyle::NORMAL).is_none());
        // 经 draw：第 9 层的字形（'J'）没有墨，第 8 层（'I'）有墨
        let mut grid = Grid::default();
        font.draw(&mut grid, "J", 0.0, 30.0, 24.0, BLACK);
        assert_eq!(grid.ink, 0.0);
        let mut grid = Grid::default();
        font.draw(&mut grid, "I", 0.0, 30.0, 24.0, BLACK);
        assert!(grid.ink > 0.0);
        // 9 层的字形步进仍然正确（步进不触碰轮廓）
        assert_eq!(font.advance_units(10), 600);
    }

    #[test]
    fn depth_counts_only_composites_not_the_simple_leaf() {
        // 链 c1..c8 的叶子是 ■（简单字形，深度 8）→ 允许；把叶子也换成复合字形即第 9 层 → 拒绝。
        // 这正是上一条用例的 8 成功 / 9 失败，这里再确认「深度」不是按部件总数算的：
        // 一个有 300 个部件的扁平复合字形只有 1 层，必须成功。
        let glyphs = vec![notdef(), square(), composite((0..300).map(|_| part(1)).collect())];
        let font = TrueTypeFont::from_bytes(build(glyphs, vec![(0x41, 1), (0x42, 2)])).unwrap();
        assert_eq!(points(&font.outline(2).unwrap()), 1200, "300 个 ■ = 1200 个点");
    }

    #[test]
    fn any_branch_too_deep_rejects_the_whole_glyph() {
        // 链 c1..c8（字形 2..=9）。字形 10 = [c7, c7]：最深分支 2 + 7 = 9 层复合？不——10 在第 0 层，c7 在第 1 层，
        // c7 链到 c1 是第 7 层，叶子 ■ 在第 8 层 → 允许。字形 11 = [c7, c8]：c8 分支到 c1 时是第 8 层复合 → 拒绝。
        let mut glyphs = vec![notdef(), square()];
        for k in 0..8 {
            glyphs.push(composite(vec![part(if k == 0 { 1 } else { k + 1 })]));
        }
        glyphs.push(composite(vec![part(8), part(8)]));
        glyphs.push(composite(vec![part(8), part(9)]));
        let font = TrueTypeFont::from_bytes(build(glyphs, letter_cmap(12))).unwrap();
        assert_eq!(points(&font.outline(10).unwrap()), 8, "两条各 8 层的分支都允许");
        let err = font.outline(11).expect_err("有一条分支是 9 层 → 整个字形报错");
        assert!(matches!(err, FontError::Invalid(ref m) if m.contains(DEPTH_MSG)), "{err:?}");
        assert!(font.rasterize(11, 24.0, TextStyle::NORMAL).is_none());
    }

    /// 一棵每层 16 个部件的 DAG（最后一层只用 4 个，好正好卡在上限上）。字形编号固定：
    /// 1 = ■（4 点）、2 = L1（64）、3 = L2（1024）、4 = L3（16384）、5 = L4 = 4×L3（65536，刚好不超限）、
    /// 6 = L4 + 1 ■（65540，刚好超限）、7 = 16×L4（1048576）、8 = L4 + L3（81920）。
    fn dag_font() -> TrueTypeFont {
        let glyphs = vec![
            notdef(),
            square(),                                                 // 1：4 点
            composite((0..16).map(|_| part(1)).collect()),            // 2：L1 = 64
            composite((0..16).map(|_| part(2)).collect()),            // 3：L2 = 1024
            composite((0..16).map(|_| part(3)).collect()),            // 4：L3 = 16384
            composite((0..4).map(|_| part(4)).collect()),             // 5：L4 = 4×L3 = 65536（刚好不超限）
            composite((0..16).map(|_| part(4)).chain(std::iter::once(part(1))).collect()), // 6：L4 + ■ = 65540（刚好超限）
            composite((0..16).map(|_| part(5)).collect()),             // 7：16×L4 = 1048576（超限）
            composite(vec![part(5), part(4)]),                         // 8：L4 + L3 = 81920（超限）
        ];
        TrueTypeFont::from_bytes(build(glyphs, letter_cmap(9))).unwrap()
    }

    #[test]
    fn dag_at_exactly_the_point_limit_is_accepted() {
        let font = dag_font();
        let started = Instant::now();
        for (gid, expected) in [(2u16, 64usize), (3, 1024), (4, 16384), (5, 65_536)] {
            let outline = font.outline(gid).unwrap_or_else(|e| panic!("字形 {gid} 在上限之内：{e:?}"));
            assert_eq!(points(&outline), expected, "字形 {gid}");
        }
        assert!(started.elapsed().as_secs_f32() < 5.0, "不该花这么久：{:?}", started.elapsed());
        // 光栅化 65536 个点也能完成（全是重叠的 ■：4 × 16³ = 16384 个），且结果与单个 ■ 一样是实心方块
        let mask = font.rasterize(5, 32.0, TextStyle::NORMAL).expect("应能光栅化");
        let single = font.rasterize(1, 32.0, TextStyle::NORMAL).unwrap();
        assert_eq!((mask.width, mask.height, mask.left, mask.top), (single.width, single.height, single.left, single.top));
        assert_eq!(mask.data, single.data, "16384 个重叠的 ■ 画出来应与一个 ■ 完全相同");
    }

    #[test]
    fn dag_one_point_over_the_limit_is_rejected_without_panicking() {
        let font = dag_font();
        let started = Instant::now();
        // 65540 = 65536 + 4：只多一个 ■ 就超限，必须与 100 万个点的 L5 得到同一种错误
        assert_eq!(points(&font.outline(4).unwrap()), 16_384);
        for gid in [6u16, 7, 8] {
            let msg = invalid(font.outline(gid));
            assert!(msg.contains(POINTS_MSG), "字形 {gid}：{msg}");
            assert!(font.rasterize(gid, 24.0, TextStyle::NORMAL).is_none());
            let mut grid = Grid::default();
            font.draw_styled(&mut grid, &char::from_u32(0x40 + u32::from(gid)).unwrap().to_string(), 0.0, 30.0, 24.0, BLACK, TextStyle::BOLD);
            assert_eq!(grid.blits + usize::from(grid.ink > 0.0), 0, "超限的字形不应画出任何东西");
        }
        // 超限时应在超过上限的那一层立刻停下，而不是把 100 万个点全展开完
        assert!(started.elapsed().as_secs_f32() < 5.0, "不该花这么久：{:?}", started.elapsed());
    }

    #[test]
    fn point_limit_is_per_glyph_not_global() {
        // 同一个字体里先加载超限字形再加载正常字形，互不影响；缓存里只有正常字形
        let font = dag_font();
        assert!(font.outline(6).is_err());
        assert!(font.rasterize(5, 24.0, TextStyle::NORMAL).is_some());
        assert!(font.outline(7).is_err());
        assert!(font.rasterize(1, 24.0, TextStyle::NORMAL).is_some());
        assert_eq!(font.cached_masks(), 2);
    }
}

// ======================================================================
// 真实字体：新上限不能误伤
// ======================================================================

mod real_fonts {

    use super::*;

    struct Report {
        name: String,
        glyphs: usize,
        ok: usize,
        empty: usize,
        other_errors: Vec<(u16, String)>,
        limit_errors: Vec<(u16, String)>,
        max_points: (usize, u16),
    }

    fn font_dir() -> std::path::PathBuf {
        // 系统字体目录按平台查，不写死盘符路径。
        match std::env::var_os("WINDIR").or_else(|| std::env::var_os("SystemRoot")) {
            Some(windir) => std::path::PathBuf::from(windir).join("Fonts"),
            None => std::path::PathBuf::from("/usr/share/fonts"),
        }
    }

    fn sweep(bytes: &[u8], label: &str, face: u32) -> Report {
        let font = TrueTypeFont::from_face(Arc::from(bytes), face).unwrap_or_else(|e| panic!("{label} face {face} 加载失败：{e:?}"));
        let mut r = Report {
            name: format!("{label}#{face}"),
            glyphs: usize::from(font.num_glyphs()),
            ok: 0,
            empty: 0,
            other_errors: Vec::new(),
            limit_errors: Vec::new(),
            max_points: (0, 0),
        };
        let mut ranking: Vec<(usize, u16)> = Vec::new();
        for gid in 0..font.num_glyphs() {
            match font.outline(gid) {
                Ok(o) => {
                    let n = points(&o);
                    if n == 0 {
                        r.empty += 1;
                    } else {
                        r.ok += 1;
                    }
                    if n > r.max_points.0 {
                        r.max_points = (n, gid);
                    }
                    ranking.push((n, gid));
                }
                Err(FontError::Invalid(m)) => {
                    if m.contains(POINTS_MSG) || m.contains(DEPTH_MSG) {
                        r.limit_errors.push((gid, m));
                    } else {
                        r.other_errors.push((gid, m));
                    }
                }
                Err(other) => r.other_errors.push((gid, format!("{other:?}"))),
            }
        }
        ranking.sort_by_key(|&(n, _)| std::cmp::Reverse(n));
        // 最复杂的 16 个字形再走一遍光栅化（含合成加粗与大字号）
        for &(_, gid) in ranking.iter().take(16) {
            for (size, style) in [(16.0f32, TextStyle::NORMAL), (48.0, TextStyle::BOLD)] {
                let mask = font.rasterize(gid, size, style).unwrap_or_else(|| panic!("{label} 字形 {gid}（{} 点）在 {size}px 光栅化失败", ranking[0].0));
                assert!(mask.data.iter().any(|&v| v > 0), "{label} 字形 {gid} 在 {size}px 应有墨");
            }
        }
        r
    }

    #[test]
    fn expanded_point_and_depth_limits_never_trip_on_system_fonts() {
        let dir = font_dir();
        let names = ["simhei.ttf", "Deng.ttf", "arial.ttf", "msyh.ttc", "simkai.ttf", "simfang.ttf", "simsun.ttf", "seguisym.ttf"];
        let mut tested = 0;
        for name in names {
            let path = dir.join(name);
            let Ok(bytes) = std::fs::read(&path) else {
                eprintln!("跳过（本机没有）：{}", path.display());
                continue;
            };
            let faces = TrueTypeFont::face_count(&bytes).unwrap_or(1);
            for face in 0..faces.min(3) {
                if TrueTypeFont::from_face(Arc::from(bytes.as_slice()), face).is_err() {
                    eprintln!("跳过 {name} face {face}（引擎不支持，例如 CFF）");
                    continue;
                }
                let r = sweep(&bytes, name, face);
                eprintln!(
                    "{}：{} 个字形，{} 个有点，{} 个空，其它错误 {}，上限误报 {}，最多点数 {}（字形 {}）",
                    r.name, r.glyphs, r.ok, r.empty, r.other_errors.len(), r.limit_errors.len(), r.max_points.0, r.max_points.1
                );
                assert!(r.limit_errors.is_empty(), "{} 被新上限误伤：{:?}（共 {} 个）", r.name, r.limit_errors.iter().take(5).collect::<Vec<_>>(), r.limit_errors.len());
                assert!(r.max_points.0 > 200, "{}：最大的字形只有 {} 个点？样本不足以说明问题", r.name, r.max_points.0);
                assert!(r.ok > 100, "{}：只有 {} 个字形有轮廓？", r.name, r.ok);
                tested += 1;
            }
        }
        assert!(tested >= 2, "本机至少应有两个可测的 TrueType 字体，实际 {tested}");
    }
}

// ======================================================================
// 定向模糊：随机复合图 vs 独立推算的预期
// ======================================================================

mod fuzz {

    use super::*;

    /// xorshift64*：零依赖的确定性 PRNG。
    struct XorShift(u64);

    impl XorShift {
        fn next(&mut self) -> u64 {
            let mut x = self.0;
            x ^= x >> 12;
            x ^= x << 25;
            x ^= x >> 27;
            self.0 = x;
            x.wrapping_mul(0x2545_F491_4F6C_DD1D)
        }

        fn below(&mut self, n: usize) -> usize {
            (self.next() % n.max(1) as u64) as usize
        }
    }

    #[derive(Clone)]
    enum Node {
        Leaf(usize),
        Composite(Vec<usize>),
    }

    /// 按规范独立推算字形 `g` 在深度 `depth` 的展开结果：点数，或超限原因。
    /// 与实现无关，只看图的结构：复合字形只允许出现在第 0..=7 层；一个复合字形展开后不得超过上限。
    fn expected(graph: &[Node], g: usize, depth: u32) -> Result<usize, &'static str> {
        match &graph[g] {
            Node::Leaf(n) => Ok(*n),
            Node::Composite(children) => {
                if depth >= 8 {
                    return Err(DEPTH_MSG);
                }
                let mut total = 0;
                for &c in children {
                    total += expected(graph, c, depth + 1)?;
                    if total > MAX_EXPANDED_POINTS {
                        return Err(POINTS_MSG);
                    }
                }
                Ok(total)
            }
        }
    }

    /// 随机生成 12 个字形的复合图：3 个简单字形 + 8 个复合字形。`dag_only` 时部件只指向更小的编号（不成环，
    /// 用来多接一些点数超限的样本）；否则约一成半的部件随便指（可能成环）。
    fn random_font(rng: &mut XorShift, dag_only: bool) -> (Vec<u8>, Vec<Node>) {
        const FIRST: usize = 4;
        const LAST: usize = 12;
        let mut glyphs = vec![notdef(), square()];
        // 两个多边形（4096 / 1024 个点）：让叶子足够「重」，随机 DAG 才容易撞到 65536 点的上限
        let ngon = |n: usize, radius: f64| -> tiny_font::Contour {
            (0..n)
                .map(|i| {
                    let a = i as f64 * std::f64::consts::TAU / n as f64;
                    ((a.cos() * radius).round() as i16, (a.sin() * radius).round() as i16 + 1500, true)
                })
                .collect()
        };
        glyphs.push(tiny_font::GlyphDef::Simple { advance: 600, contours: vec![ngon(4096, 1200.0)] });
        glyphs.push(tiny_font::GlyphDef::Simple { advance: 600, contours: vec![ngon(1024, 600.0)] });
        let mut graph = vec![Node::Leaf(8), Node::Leaf(4), Node::Leaf(4096), Node::Leaf(1024)];
        // 生成器会为算包围盒把复合字形完整展开（循环引用要展开到 16 层），随机图会让它指数爆炸；
        // 所以规格里所有部件都先指向字形 1（展开很便宜），生成之后再改写 glyf 里的部件字形编号。
        // 每个部件在槽位里占 6 字节：flags(2) 字形编号(2) 参数(2)，编号在偏移 10 + 6·i + 2。
        let mut plans = Vec::new();
        for g in FIRST..LAST {
            // 每个复合字形 1..=5 个部件
            let targets: Vec<usize> = (0..1 + rng.below(5))
                .map(|_| if dag_only || rng.below(20) < 17 { 1 + rng.below(g - 1) } else { 1 + rng.below(LAST - 1) })
                .collect();
            glyphs.push(composite(targets.iter().map(|_| part(1)).collect()));
            graph.push(Node::Composite(targets.clone()));
            plans.push((g, targets));
        }
        let mut bytes = build(glyphs, letter_cmap(LAST as u16));
        for (g, targets) in plans {
            let range = Sfnt::from_bytes(bytes.clone()).unwrap().glyph_range(g as u16).unwrap();
            assert_eq!(range.len(), 10 + 6 * targets.len(), "每个部件 6 字节");
            for (i, &t) in targets.iter().enumerate() {
                let at = range.start + 10 + 6 * i + 2;
                bytes[at..at + 2].copy_from_slice(&(t as u16).to_be_bytes());
            }
        }
        (bytes, graph)
    }

    #[test]
    fn random_composite_graphs_match_an_independent_oracle() {
        let mut rng = XorShift(0xA24B_AED4_7635_9E1F);
        let (mut ok, mut depth_err, mut points_err) = (0, 0, 0);
        // 前 120 个字体允许成环（主要打深度上限与循环引用），后 40 个是纯 DAG（主要打点数上限）
        for i in 0..160 {
            let (bytes, graph) = random_font(&mut rng, i >= 120);
            let font = TrueTypeFont::from_bytes(bytes).unwrap_or_else(|e| panic!("第 {i} 个随机字体加载失败：{e:?}"));
            // 把所有「展开后不超过 8192 点」的字形连成一段文字整体绘制（含合成加粗）；大字形只逐个光栅化
            let text: String = (1..graph.len())
                .filter(|&g| matches!(expected(&graph, g, 0), Ok(n) if n > 0 && n <= 8192))
                .filter_map(|g| char::from_u32(0x40 + g as u32))
                .collect();
            let mut grid = Grid::default();
            font.draw_styled(&mut grid, &text, 2.5, 60.0, 20.0, BLACK, TextStyle::BOLD);
            font.draw(&mut grid, &text, 2.5, 60.0, 20.0, BLACK);
            assert!(grid.ink.is_finite() && grid.ink >= 0.0);
            for g in 1..graph.len() {
                let context = || format!("第 {i} 个随机字体，字形 {g}，图 {:?}", (0..graph.len()).map(|k| match &graph[k] { Node::Leaf(n) => format!("{k}:{n}点"), Node::Composite(c) => format!("{k}→{c:?}") }).collect::<Vec<_>>());
                match expected(&graph, g, 0) {
                    Ok(n) => {
                        let outline = font.outline(g as u16).unwrap_or_else(|e| panic!("按规范应得到 {n} 个点，实际报错 {e:?}；{}", context()));
                        assert_eq!(points(&outline), n, "{}", context());
                        if n > 0 && (n <= 8192 || i % 10 == 0) {
                            // 大字形的光栅化是 O(行数 × 边数)，只抽样做，免得整条用例跑几分钟
                            assert!(font.rasterize(g as u16, 20.0, TextStyle::NORMAL).is_some(), "{}", context());
                        }
                        ok += 1;
                    }
                    Err(reason) => {
                        let msg = invalid(font.outline(g as u16));
                        assert!(msg.contains(reason), "按规范应因「{reason}」报错，实际「{msg}」；{}", context());
                        assert!(font.rasterize(g as u16, 20.0, TextStyle::NORMAL).is_none(), "{}", context());
                        if reason == DEPTH_MSG {
                            depth_err += 1;
                        } else {
                            points_err += 1;
                        }
                    }
                }
            }
        }
        eprintln!("随机复合图：{ok} 个字形展开成功，{depth_err} 个因深度上限报错，{points_err} 个因点数上限报错");
        assert!(ok > 1000 && depth_err > 100 && points_err > 20, "样本要同时覆盖成功、深度超限、点数超限三种情况：{ok}/{depth_err}/{points_err}");
    }

    #[test]
    fn self_referencing_glyph_survives_byte_level_corruption_fuzz() {
        // 从一个自引用字形出发随机翻转字节：无论翻成什么，都不能 panic / 栈溢出
        let glyphs = vec![notdef(), square(), composite(vec![part(2)]), composite(vec![part(1), part(2)])];
        let original = build(glyphs, letter_cmap(4));
        let mut rng = XorShift(0x5EED_1D93_CAFE_B0BA);
        let mut loaded = 0;
        for i in 0..400 {
            let mut data = original.clone();
            for _ in 0..1 + rng.below(8) {
                let at = rng.below(data.len());
                data[at] ^= 1u8 << rng.below(8);
            }
            let font = match TrueTypeFont::from_bytes(data) {
                Ok(f) => f,
                Err(_) => continue,
            };
            loaded += 1;
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                for gid in 0..font.num_glyphs() {
                    let _ = font.outline(gid);
                    let _ = font.rasterize(gid, 20.0, TextStyle::BOLD);
                }
                let mut grid = Grid::default();
                font.draw(&mut grid, "ABCD", 0.0, 30.0, 20.0, BLACK);
            }));
            assert!(result.is_ok(), "第 {i} 次迭代 panic");
        }
        eprintln!("自引用字体损坏模糊：400 次迭代，{loaded} 个仍能加载");
        assert!(loaded > 0);
    }
}

// ======================================================================
// fill_path 文档与行为、夹具生成器的修补
// ======================================================================

mod raster_and_fixture {

    use super::*;

    #[test]
    fn fill_path_degenerate_inputs_match_the_documentation() {
        // 「路径为空或只有水平边（没有面积）时返回空掩码」
        assert!(fill_path(&[]).unwrap().is_empty());
        assert!(fill_path(&[vec![]]).unwrap().is_empty());
        assert!(fill_path(&[vec![(0.0, 0.0), (10.0, 0.0)]]).unwrap().is_empty(), "不足 3 个点的轮廓被跳过");
        assert!(fill_path(&[vec![(0.0, 0.0), (10.0, 0.0), (20.0, 0.0)]]).unwrap().is_empty(), "只有水平边");
        assert!(fill_path(&[vec![(0.0, 5.0), (10.0, 5.0), (10.0, 5.0), (0.0, 5.0)]]).unwrap().is_empty());
        // 「外接框退化成零宽/零高、坐标不是有限数、或超过上限时返回 None」
        assert!(fill_path(&[vec![(5.0, 0.0), (5.0, 10.0), (5.0, 5.0)]]).is_none(), "零宽");
        assert!(fill_path(&[vec![(0.0, 0.0), (10.0, 0.0), (f32::NAN, 10.0)]]).is_none(), "NaN");
        assert!(fill_path(&[vec![(0.0, 0.0), (10.0, 0.0), (f32::INFINITY, 10.0)]]).is_none(), "无穷");
        assert!(fill_path(&[vec![(0.0, 0.0), (5000.0, 0.0), (0.0, 10.0)]]).is_none(), "超过 MAX_SIDE");
        // 正常路径不受影响
        let mask = fill_path(&[vec![(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 4.0)]]).unwrap();
        assert_eq!((mask.width, mask.height), (4, 4));
        assert!(mask.data.iter().all(|&v| v == 255));
    }

    #[test]
    fn generator_accepts_an_empty_kern_table() {
        fn two_glyphs() -> Vec<tiny_font::GlyphDef> {
            vec![notdef(), square()]
        }
        // Round 1：kern 为空时 `(6*n - sr)` usize 下溢 panic。现在应生成合法字体，且没有字距调整。
        let no_kern = build(two_glyphs(), vec![(0x41, 1)]);
        let with_kern = tiny_font::build(
            &tiny_font::FontSpec { units_per_em: 1000, ascender: 1200, descender: -300, line_gap: 50, family: "QA-R2".to_string(), glyphs: two_glyphs(), cmap: vec![(0x41, 1)], kern: vec![(0xFFFF, 0xFFFF, -64)] },
            0,
        );
        for bytes in [&no_kern, &with_kern] {
            let font = TrueTypeFont::from_bytes(bytes.clone()).unwrap();
            assert_eq!(points(&font.outline(1).unwrap()), 4);
            assert!((font.advance("AA", 20.0) - 24.0).abs() < 1e-3, "两个字形各 600/1000 em");
        }
        // no_kern 的 kern 子表 nPairs = 0（文件头 4 字节 + 子表头 14 字节，nPairs 在偏移 10）
        let sfnt = Sfnt::from_bytes(no_kern.clone()).unwrap();
        let kern = sfnt.table(b"kern").unwrap();
        assert_eq!(kern.len(), 18);
        assert_eq!(u16::from_be_bytes([kern[10], kern[11]]), 0, "nPairs = 0");
    }

    #[test]
    fn generator_handles_cyclic_and_over_deep_specs() {
        // 生成器自己不再无限递归：循环引用、12 层嵌套的规格都能生成（引擎随后会拒绝这些字形）
        let mut glyphs = vec![notdef(), square()];
        // 5 → 1，6 → 5，…，13 → 12（字形 13 是 9 层）；2 → 2（自环）；3 → 4 → 3（互环）
        for g in 2..14 {
            glyphs.push(composite(vec![part(if g <= 5 { 1 } else { g - 1 })]));
        }
        glyphs[2] = composite(vec![part(2)]);
        glyphs[3] = composite(vec![part(4)]);
        glyphs[4] = composite(vec![part(3)]);
        let bytes = build(glyphs, letter_cmap(14));
        let font = TrueTypeFont::from_bytes(bytes).unwrap();
        assert!(invalid(font.outline(2)).contains(DEPTH_MSG));
        assert!(invalid(font.outline(3)).contains(DEPTH_MSG));
        assert!(invalid(font.outline(13)).contains(DEPTH_MSG), "9 层");
        assert_eq!(points(&font.outline(12).unwrap()), 4, "8 层的链能展开");
    }

    #[test]
    fn generator_still_reproduces_the_fixture_byte_for_byte() {
        // L7 的改动不能改变夹具文件本身
        assert_eq!(tiny_font::build_tiny().as_slice(), TINY_TTF, "gen_tiny_fixture 的输出与 tests/fixtures/tiny.ttf 不一致（{} 字节）", TINY_TTF.len());
    }
}
