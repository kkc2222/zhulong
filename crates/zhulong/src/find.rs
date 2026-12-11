//! 页面内查找：片段内子串匹配（纯函数）与查找态（无绘制、无 IO）。
//!
//! 本模块继承 `zhulong` crate 根的 `#![forbid(unsafe_code)]`。
//! 查找只做**单个文本片段内**的子串匹配：跨片段拼接属于 P2 遗留，
//! 本轮不实现；命中矩形取整个片段的页面坐标矩形，不做字节级映射。

use crate::AddressEditor;
// 产物类型由 zl-engine 统一再导出，zhulong 无需新增直接依赖。
use zl_engine::{Fragment, FragmentKind, NodeId};
use zl_geom::Rect;

/// 查询串长度上限（按字符计）；超过由状态层拦截，不重算。
pub const FIND_QUERY_MAX: usize = 256;

/// 一处命中：命中片段的 DOM 节点与**页面坐标**矩形（整片段，非字节级）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FindMatch {
    /// 命中片段对应的 DOM 节点；匿名块为 `None`。
    pub node: Option<NodeId>,
    /// 命中片段的页面坐标矩形。
    pub rect: Rect,
}

/// 纯函数：片段内子串匹配，按先序遍历顺序稳定返回。
///
/// - `query` 为空或超过 [`FIND_QUERY_MAX`] 个字符时返回空集（防御性）；
/// - ASCII 大小写不敏感（比较前转小写），中文与其它字符按原样比较；
/// - 只遍历 [`FragmentKind::Text`]，跨片段拼接不做。
pub fn collect_find_matches(fragments: &[&Fragment], query: &str) -> Vec<FindMatch> {
    if query.is_empty() || query.chars().count() > FIND_QUERY_MAX {
        return Vec::new();
    }
    let needle = query.to_ascii_lowercase();
    let mut matches = Vec::new();
    for fragment in fragments {
        if fragment.kind != FragmentKind::Text {
            continue;
        }
        if fragment.text.to_ascii_lowercase().contains(&needle) {
            matches.push(FindMatch { node: fragment.node, rect: fragment.rect });
        }
    }
    matches
}

/// 查找态：持有查询编辑器（复用 [`AddressEditor`] 的中文字符边界）与命中集。
#[derive(Debug, Clone)]
pub struct FindState {
    /// 查询串，插入符按字符下标移动。
    query: AddressEditor,
    /// 最近一次重算得到的命中集。
    matches: Vec<FindMatch>,
    /// 当前命中下标；无命中时为 0。
    current: usize,
}

impl FindState {
    /// 进入查找态：预填上次查询（首次为空），插入符在行尾。
    pub fn new(prefill: &str) -> Self {
        FindState {
            query: AddressEditor::new(prefill.to_string()),
            matches: Vec::new(),
            current: 0,
        }
    }

    /// 只读查询串。
    pub fn query(&self) -> &str {
        self.query.text()
    }

    /// 查询编辑器只读引用（供查找框绘制用）。
    pub fn editor(&self) -> &AddressEditor {
        &self.query
    }

    /// 查询编辑器可变引用（供查找态键位编辑用）。
    ///
    /// 大小写插入、中文退格与插入符边界全部由 [`AddressEditor`] 保证。
    pub fn editor_mut(&mut self) -> &mut AddressEditor {
        &mut self.query
    }

    /// 命中快照。
    pub fn matches(&self) -> &[FindMatch] {
        &self.matches
    }

    /// 当前命中下标（0 起）。
    pub fn current(&self) -> usize {
        self.current
    }

    /// 查询变更后重算：返回给外壳写状态栏的中文文案。
    ///
    /// - 空串 → “请输入查找内容”；
    /// - 超过 [`FIND_QUERY_MAX`] → “查找内容过长”，**保留原有命中集与当前项**；
    /// - 没有文本片段 → “本页没有可查找的文本”；
    /// - 无命中 → “未找到「查询串」”；有命中 → “第 1/N 项”。
    pub fn recompute(&mut self, fragments: &[&Fragment]) -> String {
        let query = self.query.text().to_string();
        if query.is_empty() {
            self.matches.clear();
            self.current = 0;
            return "请输入查找内容".to_string();
        }
        if query.chars().count() > FIND_QUERY_MAX {
            return "查找内容过长".to_string();
        }
        if !fragments.iter().any(|fragment| fragment.kind == FragmentKind::Text) {
            self.matches.clear();
            self.current = 0;
            return "本页没有可查找的文本".to_string();
        }
        self.matches = collect_find_matches(fragments, &query);
        self.current = 0;
        if self.matches.is_empty() {
            format!("未找到「{query}」")
        } else {
            format!("第 1/{} 项", self.matches.len())
        }
    }

    /// Enter／查找态再按 Ctrl+F：移到下一个命中，末尾回绕首个。
    ///
    /// 无命中时返回 `None`，不改动当前项。
    pub fn next(&mut self) -> Option<String> {
        if self.matches.is_empty() {
            return None;
        }
        self.current = (self.current + 1) % self.matches.len();
        Some(format!("第 {}/{} 项", self.current + 1, self.matches.len()))
    }

    /// 当前命中的页面坐标矩形；无命中时为 `None`。
    pub fn current_rect(&self) -> Option<Rect> {
        self.matches.get(self.current).map(|hit| hit.rect)
    }
}

/// 查找态只读快照：供 `BrowserShell::find_state()` 返回，避免暴露可变内部。
#[derive(Debug, Clone)]
pub struct FindSnapshot {
    /// 当前查询串。
    pub query: String,
    /// 命中总数。
    pub total: usize,
    /// 当前命中下标（0 起）。
    pub current: usize,
    /// 当前命中的页面坐标矩形；无命中时为 `None`。
    pub current_rect: Option<Rect>,
}
